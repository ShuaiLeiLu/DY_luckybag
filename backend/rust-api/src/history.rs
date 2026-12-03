mod reports;

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::postgres::PgArguments;
use sqlx::{Arguments, Encode, PgConnection, Postgres, Type};

use crate::BEIJING;
use crate::account::Session;
use crate::browser::positive_id;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Daily,
    Winning,
    Gift,
}

const WINDOW_NAME: DetailFilter = ("windowName", false, &["legacy_details->>'window_name'"]);
type DetailFilter = (&'static str, bool, &'static [&'static str]);

impl Kind {
    fn parse(value: &Value) -> Result<Self, ApiError> {
        match value.as_str() {
            Some("daily") => Ok(Self::Daily),
            Some("winning") => Ok(Self::Winning),
            Some("gift") => Ok(Self::Gift),
            _ => Err(invalid_filter()),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Winning => "winning",
            Self::Gift => "gift",
        }
    }

    fn filters(self) -> &'static [DetailFilter] {
        match self {
            Self::Daily => &[
                ("accountCode", false, &["legacy_details->>'account_code'"]),
                (
                    "accountNickName",
                    true,
                    &["legacy_details->>'account_nickname'"],
                ),
            ],
            Self::Winning => &[
                ("taskType", false, &["legacy_details->>'task_type'"]),
                (
                    "keyword",
                    true,
                    &[
                        "coalesce(legacy_details->>'prize_name',item)",
                        "legacy_details->>'room_title'",
                        "legacy_details->>'anchor_name'",
                    ],
                ),
            ],
            Self::Gift => &[
                ("accountCode", false, &["legacy_details->>'account_code'"]),
                (
                    "giftName",
                    true,
                    &["coalesce(legacy_details->>'gift_name',item)"],
                ),
                (
                    "keyword",
                    true,
                    &[
                        "coalesce(legacy_details->>'gift_name',item)",
                        "legacy_details->>'room_title'",
                        "legacy_details->>'anchor_name'",
                        "legacy_details->>'room_id'",
                        "legacy_details->>'web_rid'",
                    ],
                ),
                (
                    "roomKeyword",
                    true,
                    &[
                        "legacy_details->>'room_title'",
                        "legacy_details->>'anchor_name'",
                        "legacy_details->>'web_rid'",
                        "legacy_details->>'room_id'",
                    ],
                ),
                ("roomId", false, &["legacy_details->>'room_id'"]),
                ("webRid", false, &["legacy_details->>'web_rid'"]),
            ],
        }
    }
}

struct History {
    kind: Kind,
    filter: String,
    arguments: PgArguments,
    page: i64,
    page_size: i64,
    by_account: bool,
    ordering: String,
}

fn invalid_filter() -> ApiError {
    ApiError::bad_request("无效的历史筛选条件")
}

fn valid_text(text: &str) -> bool {
    !text.contains('\0') && text.chars().take(121).count() <= 120
}

fn date_filter(value: &Value) -> Result<Option<NaiveDate>, ApiError> {
    if value.is_null() || value == "" {
        return Ok(None);
    }
    let value = value
        .as_str()
        .filter(|date| date.len() == 10)
        .ok_or_else(|| ApiError::bad_request("日期须使用 YYYY-MM-DD 格式"))?;
    let date = value
        .parse::<NaiveDate>()
        .ok()
        .filter(|date| {
            (1970..9999).contains(&date.year()) && date.format("%Y-%m-%d").to_string() == value
        })
        .ok_or_else(|| ApiError::bad_request("无效的历史筛选日期"))?;
    Ok(Some(date))
}

fn beijing_midnight(day: NaiveDate) -> DateTime<Utc> {
    day.and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(BEIJING)
        .unwrap()
        .to_utc()
}

fn optional_id(
    value: &Value,
    fallback: i64,
    valid: impl Fn(i64) -> bool,
    message: &'static str,
) -> Result<i64, ApiError> {
    if value.is_null() {
        return Ok(fallback);
    }
    positive_id(value)
        .filter(|&id| valid(id))
        .ok_or_else(|| ApiError::bad_request(message))
}

fn groups(value: &Value) -> Result<Vec<String>, ApiError> {
    let invalid = || ApiError::bad_request("分组列表无效");
    if value.is_null() {
        return Ok(Vec::new());
    }
    let array = value.as_array().ok_or_else(invalid)?;
    let mut groups = Vec::with_capacity(array.len());
    for item in array {
        let name = item
            .as_str()
            .filter(|name| valid_text(name))
            .ok_or_else(invalid)?;
        if !name.is_empty() {
            groups.push(name.to_owned());
        }
    }
    Ok(groups)
}

impl History {
    fn parse(input: &Fields, owner: i64) -> Result<Self, ApiError> {
        let get = |key| input.get(key).unwrap_or(&Value::Null);
        let page = optional_id(get("page"), 1, |id| id <= 100_000, "无效的页码")?;
        let page_size = optional_id(
            get("pageSize"),
            25,
            |size| matches!(size, 10 | 20 | 25 | 50 | 100),
            "无效的每页条数",
        )?;
        let kind = Kind::parse(get("kind"))?;
        let group = get("group").as_str().unwrap_or_default().trim();
        if !valid_text(group) {
            return Err(invalid_filter());
        }
        let start = date_filter(get("from"))?;
        let through = date_filter(get("through"))?;
        if matches!((start, through), (Some(start), Some(through)) if start > through) {
            return Err(ApiError::bad_request("结束日期不能早于开始日期"));
        }
        let groups = groups(get("groupNames"))?;
        let by_account = get("granularity")
            .as_str()
            .is_some_and(|value| value.trim() == "account");
        let order = reports::daily_order(get("sortField"), get("sortOrder"), by_account);

        let relation = if kind == Kind::Daily {
            "local_daily_history"
        } else {
            "local_history"
        };
        let mut query = Self {
            kind,
            filter: format!("from {relation} where user_id=$1 and kind=$2"),
            arguments: PgArguments::default(),
            page,
            page_size,
            by_account,
            ordering: order,
        };
        query.add(owner)?;
        query.add(kind.as_str())?;
        if !groups.is_empty() {
            let parameter = query.add(groups)?;
            query
                .filter
                .push_str(&format!(" and group_name=any(${parameter})"));
        } else if !group.is_empty() {
            query.predicate("group_name", "=", group.to_owned())?;
        }
        if let Some(start) = start {
            query.predicate("occurred_at", ">=", beijing_midnight(start))?;
        }
        if let Some(through) = through {
            query.predicate(
                "occurred_at",
                "<",
                beijing_midnight(through.succ_opt().expect("bounded through date")),
            )?;
        }

        for &(key, partial, columns) in std::iter::once(&WINDOW_NAME).chain(kind.filters()) {
            let value = get(key);
            if value.is_null() {
                continue;
            }
            let text = value
                .as_str()
                .map(str::trim)
                .filter(|text| valid_text(text))
                .ok_or_else(invalid_filter)?;
            if text.is_empty() {
                continue;
            }
            let parameter = query.add(if partial {
                format!("%{text}%")
            } else {
                text.to_owned()
            })?;
            let operator = if partial { "ilike" } else { "=" };
            let conditions: Vec<String> = columns
                .iter()
                .map(|column| format!("({column}) {operator} ${parameter}"))
                .collect();
            query.filter.push_str(" and (");
            query.filter.push_str(&conditions.join(" or "));
            query.filter.push(')');
        }
        Ok(query)
    }

    fn add<'q, T: Encode<'q, Postgres> + Type<Postgres> + 'q>(
        &mut self,
        value: T,
    ) -> Result<usize, ApiError> {
        self.arguments
            .add(value)
            .map_err(|_| ApiError::unavailable())?;
        Ok(self.arguments.len())
    }

    fn predicate<'q, T: Encode<'q, Postgres> + Type<Postgres> + 'q>(
        &mut self,
        field: &str,
        operator: &str,
        value: T,
    ) -> Result<(), ApiError> {
        let position = self.add(value)?;
        self.filter
            .push_str(&format!(" and {field}{operator}${position}"));
        Ok(())
    }

    fn paging(&self) -> Result<(String, PgArguments), ApiError> {
        let mut args = self.arguments.clone();
        args.add(self.page_size)
            .map_err(|_| ApiError::unavailable())?;
        args.add(self.offset())
            .map_err(|_| ApiError::unavailable())?;
        Ok((
            format!(" limit ${} offset ${}", args.len() - 1, args.len()),
            args,
        ))
    }

    fn offset(&self) -> i64 {
        (self.page - 1) * self.page_size
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    kind: String,
    occurred_at: DateTime<Utc>,
    group: String,
    item: String,
    quantity: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    legacy_details: Option<Value>,
}

type HistoryRow = (String, DateTime<Utc>, String, String, i64, Option<Value>);

impl From<HistoryRow> for Record {
    fn from((kind, occurred_at, group, item, quantity, legacy_details): HistoryRow) -> Self {
        Self {
            kind,
            occurred_at,
            group,
            item,
            quantity,
            legacy_details,
        }
    }
}

async fn records(
    db: &mut PgConnection,
    query: &str,
    args: PgArguments,
) -> Result<Vec<Record>, ApiError> {
    let rows = sqlx::query_as_with::<_, HistoryRow, _>(query, args)
        .fetch_all(db)
        .await?;
    Ok(rows.into_iter().map(Record::from).collect())
}

pub(crate) async fn list(app: &App, session: &Session, input: Fields) -> ApiResult {
    let query = History::parse(&input, session.id)?;
    if query.kind == Kind::Daily {
        return Ok(Reply::data(reports::daily(&app.db, &query).await?));
    }
    let mut tx = app
        .db
        .begin_with("begin isolation level repeatable read read only")
        .await?;
    let result = other(&mut tx, &query).await?;
    tx.commit().await?;
    Ok(Reply::data(result))
}

async fn other(db: &mut PgConnection, query: &History) -> Result<Value, ApiError> {
    let filter = &query.filter;
    let (total, quantity, gifts, wins) = match query.kind {
        Kind::Gift => {
            let (total, quantity, statistics) = reports::gift_statistics(db, query).await?;
            (total, quantity, statistics, Value::Null)
        }
        Kind::Winning => {
            let (total, quantity, overview) = reports::winning_overview(db, query).await?;
            (total, quantity, Value::Null, overview)
        }
        Kind::Daily => unreachable!("daily history uses a separate view"),
    };
    let rows = if query.offset() >= total {
        Vec::new()
    } else {
        let (paging, args) = query.paging()?;
        records(
            db, &format!("select kind,occurred_at,group_name,item,quantity,legacy_details {filter} order by occurred_at desc,id desc{paging}"), args,
        ).await?
    };
    Ok(json!({
        "records":rows,"total":total,"quantity":quantity,"page":query.page,"pageSize":query.page_size,
        "giftStatistics":gifts,"winningOverview":wins,
    }))
}
