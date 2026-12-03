mod sync;

use std::collections::{HashMap, HashSet};

use axum::http::StatusCode;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

use crate::account::Session;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

pub(crate) use sync::sync_catalog;

const TAGS_KEY: &str = "exceptionTags";

pub(crate) fn positive_id(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|&id| id > 0)
}

pub(crate) fn distinct_ids(value: &Value) -> Option<Vec<i64>> {
    let values = value.as_array().filter(|values| !values.is_empty())?;
    let mut seen = HashSet::with_capacity(values.len());
    values
        .iter()
        .map(|value| positive_id(value).filter(|&id| seen.insert(id)))
        .collect()
}

pub(crate) async fn lock_owner(db: &mut PgConnection, id: i64) -> Result<(), sqlx::Error> {
    sqlx::query_scalar::<_, i64>("select id from users where id=$1 for no key update")
        .bind(id)
        .fetch_one(db)
        .await?;
    Ok(())
}

pub(crate) async fn list(app: &App, session: &Session) -> ApiResult {
    let mut connection = app.db.acquire().await?;
    let output = groups(&mut connection, session).await?;
    drop(connection);
    Reply::serialized(&output)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    #[serde(skip_serializing_if = "Option::is_none")]
    external_id: Option<String>,
    id: i64,
    name: String,
    windows: Vec<Window>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Window {
    exception_tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    external_id: Option<String>,
    id: i64,
    lottery_participation_count: u8,
    name: String,
    red_bag_participation_count: u8,
    red_bag_spend_diamond: u8,
    red_bag_total_diamonds: u8,
    red_bag_winning_count: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    seq: Option<i32>,
    spend_diamond: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    template_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    template_name: Option<String>,
    total_diamonds: u8,
    wallet_diamonds: String,
    winning_count: u8,
}

type GroupRow = (
    i64,
    Option<String>,
    String,
    Option<i64>,
    Option<String>,
    Option<i32>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
);

async fn groups(db: &mut PgConnection, session: &Session) -> Result<Vec<Group>, ApiError> {
    let tags =
        sqlx::query_scalar("select value from json_store where username=$1 and store_key=$2")
            .bind(&session.username)
            .bind(TAGS_KEY)
            .fetch_optional(&mut *db)
            .await?;
    let mut tags = tags.map(normalize_tags).unwrap_or_default();
    let rows = sqlx::query_as::<_, GroupRow>(
        "select g.id,g.external_id,g.name,b.id,b.external_id,b.seq,b.name,t.id,t.name,b.wallet_diamonds::text
         from browser_groups g left join browser_windows b on b.user_id=g.user_id and b.group_id=g.id
         left join task_templates t on t.id=b.task_template_id and t.username=$2
         where g.user_id=$1 order by g.name,g.id,b.seq,b.name,b.id",
    ).bind(session.id).bind(&session.username).fetch_all(db).await?;
    let mut groups = Vec::new();
    let mut previous = None;
    for (
        id,
        external,
        name,
        window,
        external_window,
        seq,
        window_name,
        template,
        template_name,
        wallet,
    ) in rows
    {
        if previous != Some(id) {
            groups.push(Group {
                external_id: external.filter(|external| !external.is_empty()),
                id,
                name,
                windows: Vec::new(),
            });
            previous = Some(id);
        }
        if let Some(window) = window {
            groups
                .last_mut()
                .expect("group for every window")
                .windows
                .push(Window {
                    exception_tags: tags.remove(&window).unwrap_or_default(),
                    external_id: external_window.filter(|external| !external.is_empty()),
                    id: window,
                    lottery_participation_count: 0,
                    name: window_name.unwrap_or_default(),
                    red_bag_participation_count: 0,
                    red_bag_spend_diamond: 0,
                    red_bag_total_diamonds: 0,
                    red_bag_winning_count: 0,
                    seq: seq.filter(|&value| value != 0),
                    spend_diamond: 0,
                    template_id: template,
                    template_name,
                    total_diamonds: 0,
                    wallet_diamonds: wallet.unwrap_or_else(|| "0".to_owned()),
                    winning_count: 0,
                });
        }
    }
    Ok(groups)
}

fn normalize_tags(value: Value) -> HashMap<i64, Vec<String>> {
    let Ok(Some(raw)) =
        serde_json::from_value::<Option<HashMap<String, Option<Vec<Option<String>>>>>>(value)
    else {
        return HashMap::new();
    };
    raw.into_iter()
        .filter_map(|(id, tags)| {
            let id = id.parse::<i64>().ok().filter(|&id| id > 0)?;
            let mut accepted = Vec::new();
            for tag in tags.into_iter().flatten().flatten() {
                if matches!(
                    tag.as_str(),
                    "captcha" | "muted" | "offline" | "missingLottery" | "insufficientBalance"
                ) && !accepted.contains(&tag)
                {
                    accepted.push(tag);
                }
            }
            Some((id, accepted))
        })
        .collect()
}

pub(crate) async fn bind_template(app: &App, session: &Session, fields: Fields) -> ApiResult {
    let invalid = || ApiError::bad_request("请选择任务模板和账号窗口");
    let template = fields
        .get("templateId")
        .and_then(positive_id)
        .ok_or_else(invalid)?;
    let windows = fields
        .get("windowIds")
        .and_then(distinct_ids)
        .ok_or_else(invalid)?;
    let mut tx = app.db.begin().await?;
    lock_owner(&mut tx, session.id).await?;
    let result = sqlx::query(
        "update browser_windows set task_template_id=$3 where user_id=$1 and id=any($2)
         and exists (select 1 from task_templates where username=$4 and id=$3)",
    )
    .bind(session.id)
    .bind(&windows)
    .bind(template)
    .bind(&session.username)
    .execute(&mut *tx)
    .await?;
    if result.rows_affected() != windows.len() as u64 {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "任务模板或账号窗口不存在",
        ));
    }
    tx.commit().await?;
    Ok(Reply::data(Value::Null))
}

pub(crate) async fn open_profile(app: &App, session: &Session, fields: Fields) -> ApiResult {
    let id = fields
        .get("windowId")
        .and_then(positive_id)
        .ok_or_else(|| ApiError::bad_request("请选择要打开的浏览器窗口"))?;
    let (profile, external, seq) = sqlx::query_as::<_, (String, Option<String>, i32)>(
        "select profile_id::text,external_id,seq from browser_windows where user_id=$1 and id=$2",
    )
    .bind(session.id)
    .bind(id)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "没有找到对应的分组或窗口"))?;
    let mut result = json!({ "profileId": profile });
    if let Some(external) = external.filter(|external| !external.is_empty()) {
        result["externalId"] = json!(external);
    }
    if seq > 0 {
        result["seq"] = json!(seq);
    }
    Ok(Reply::data(result))
}

pub(crate) async fn update_wallet(app: &App, session: &Session, fields: Fields) -> ApiResult {
    let id = fields
        .get("windowId")
        .and_then(positive_id)
        .ok_or_else(|| ApiError::bad_request("请选择账号窗口"))?;
    let amount = fields
        .get("diamonds")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|amount| !amount.is_empty())
        .unwrap_or("0");
    let update = sqlx::query(
        "update browser_windows set wallet_diamonds=$3::text::numeric where user_id=$1 and id=$2",
    )
    .bind(session.id)
    .bind(id)
    .bind(amount)
    .execute(&app.db)
    .await?;
    if update.rows_affected() == 0 {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "没有找到对应的账号窗口",
        ));
    }
    Ok(Reply::data(Value::Null))
}

pub(crate) async fn clear_tags(app: &App, session: &Session) -> ApiResult {
    sqlx::query("delete from json_store where username=$1 and store_key=$2")
        .bind(&session.username)
        .bind(TAGS_KEY)
        .execute(&app.db)
        .await?;
    Ok(Reply::data(Value::Null))
}
