mod daily;

pub(crate) use daily::{activate_daily, run_daily};

use chrono::{DateTime, NaiveTime, Utc};
use serde_json::{Value, json};
use sqlx::PgConnection;

use crate::BEIJING;
use crate::account::Session;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

pub(crate) const STORE_KEY: &str = "notification_settings";
const SOUND_KEYS: [&str; 2] = ["playWinSound", "playErrorSound"];
const BOOLEAN_KEYS: [&str; 11] = [
    "notifyLotteryWin",
    "notifyRedBagWin",
    "notifyOnCaptcha",
    "notifyOnOffline",
    "notifyOnMuted",
    "notifyOnMissingLottery",
    "notifyOnInsufficientBalance",
    "notifyOnScheduleStart",
    "notifyOnScheduleEnd",
    "notifyOnScheduleEndStatistics",
    "dailyReportEnabled",
];
const TEXT_KEYS: [&str; 3] = ["feishuWebhook", "dailyReportTime", "dailyReportRange"];

macro_rules! settings_fields {
    ($before:literal, $after:literal) => {
        concat!(
            $before,
            r#"(select to_jsonb(settings) from jsonb_to_record(
                    case when jsonb_typeof(value)='object' then value else '{}'::jsonb end
                ) as settings(
                    enabled jsonb, "playWinSound" jsonb, "playErrorSound" jsonb,
                    "notifyLotteryWin" jsonb, "notifyRedBagWin" jsonb, "notifyOnCaptcha" jsonb,
                    "notifyOnOffline" jsonb, "notifyOnMuted" jsonb, "notifyOnMissingLottery" jsonb,
                    "notifyOnInsufficientBalance" jsonb, "notifyOnScheduleStart" jsonb,
                    "notifyOnScheduleEnd" jsonb, "notifyOnScheduleEndStatistics" jsonb,
                    "dailyReportEnabled" jsonb, "dailyReportTime" jsonb, "dailyReportRange" jsonb,
                    "feishuWebhook" jsonb
                ))"#,
            $after
        )
    };
}

pub(crate) fn time_of_day(value: &Value) -> Option<NaiveTime> {
    let value = value.as_str()?;
    let [h1, h2, b':', m1, m2] = value.as_bytes() else {
        return None;
    };
    if ![h1, h2, m1, m2].into_iter().all(u8::is_ascii_digit) {
        return None;
    }
    let decimal = |first: u8, last: u8| u32::from((first - b'0') * 10 + last - b'0');
    NaiveTime::from_hms_opt(decimal(*h1, *h2), decimal(*m1, *m2), 0)
}

pub(crate) fn webhook(value: &Value) -> Option<&str> {
    let address = value.as_str()?.trim();
    if address.is_empty() {
        return Some(address);
    }
    let (scheme, suffix) = address.split_once("://")?;
    let token = suffix.strip_prefix("open.feishu.cn/open-apis/bot/v2/hook/")?;
    (scheme.eq_ignore_ascii_case("https")
        && (1..=512).contains(&token.len())
        && token
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_' || ch == b'-'))
    .then_some(address)
}

fn settings_view(stored: &Value) -> Value {
    let mut settings = Fields::new();
    for key in SOUND_KEYS {
        settings.insert(
            key.to_owned(),
            json!(stored[key].as_bool().unwrap_or(false)),
        );
    }
    let legacy_schedule = stored["enabled"].as_bool().unwrap_or(false);
    for key in BOOLEAN_KEYS {
        let migrate_schedule = matches!(key, "notifyOnScheduleStart" | "notifyOnScheduleEnd");
        if stored[key]
            .as_bool()
            .unwrap_or(migrate_schedule && legacy_schedule)
        {
            settings.insert(key.to_owned(), Value::Bool(true));
        }
    }
    for key in TEXT_KEYS {
        if let Some(text) = stored[key].as_str().filter(|text| !text.is_empty()) {
            settings.insert(key.to_owned(), json!(text));
        }
    }
    Value::Object(settings)
}

fn parse_patch(mut input: Fields) -> Result<(Fields, bool), ApiError> {
    let mut settings = Fields::new();
    for key in SOUND_KEYS {
        let value = input
            .remove(key)
            .filter(Value::is_boolean)
            .ok_or_else(|| ApiError::bad_request("提示音开关必须是布尔值"))?;
        settings.insert(key.to_owned(), value);
    }
    if let Some(value) = input.get("feishuWebhook") {
        let value = webhook(value)
            .ok_or_else(|| ApiError::bad_request("请填写有效的飞书机器人 Webhook 地址"))?;
        settings.insert("feishuWebhook".to_owned(), json!(value));
    }
    for key in BOOLEAN_KEYS {
        if let Some(value) = input.remove(key) {
            if !value.is_boolean() {
                return Err(ApiError::bad_request("通知开关必须是布尔值"));
            }
            settings.insert(key.to_owned(), value);
        }
    }
    if let Some(value) = input.remove("dailyReportTime") {
        if time_of_day(&value).is_none() {
            return Err(ApiError::bad_request("飞书日报时间须使用 HH:mm 格式"));
        }
        settings.insert("dailyReportTime".to_owned(), value);
    }
    if let Some(value) = input.remove("dailyReportRange") {
        if !matches!(
            value.as_str(),
            Some("today" | "yesterday" | "last3Days" | "last7Days")
        ) {
            return Err(ApiError::bad_request("飞书日报统计范围无效"));
        }
        settings.insert("dailyReportRange".to_owned(), value);
    }
    let rearm = [
        "feishuWebhook",
        "dailyReportEnabled",
        "dailyReportTime",
        "dailyReportRange",
    ]
    .into_iter()
    .any(|key| settings.contains_key(key));
    Ok((settings, rearm))
}

fn next_daily_slot(now: DateTime<Utc>, settings: &Value) -> Option<DateTime<Utc>> {
    if settings["dailyReportEnabled"] != true
        || webhook(&settings["feishuWebhook"]).is_none_or(str::is_empty)
    {
        return None;
    }
    let time = time_of_day(&settings["dailyReportTime"])
        .unwrap_or_else(|| NaiveTime::from_hms_opt(20, 0, 0).expect("valid default report time"));
    let local = now.with_timezone(&BEIJING);
    let date = if local.time() < time {
        local.date_naive()
    } else {
        local.date_naive().succ_opt()?
    };
    Some(
        date.and_time(time)
            .and_local_timezone(BEIJING)
            .single()?
            .to_utc(),
    )
}

async fn arm_daily(
    db: &mut PgConnection,
    owner: i64,
    stored: &Value,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    if let Some(next) = next_daily_slot(now, stored) {
        sqlx::query(
            "insert into local_feishu_daily_schedules(user_id,next_run_at) values ($1,$2)
             on conflict(user_id) do update set next_run_at=excluded.next_run_at",
        )
        .bind(owner)
        .bind(next)
        .execute(db)
        .await?;
    } else {
        sqlx::query("update local_feishu_daily_schedules set next_run_at=null where user_id=$1 and next_run_at is not null")
            .bind(owner).execute(db).await?;
    }
    Ok(())
}

pub(crate) async fn get(app: &App, session: &Session, include_feishu: bool) -> ApiResult {
    if !include_feishu {
        let (win, error) = sqlx::query_as::<_, (bool, bool)>(
            "select coalesce(value->'playWinSound'='true'::jsonb,false),
                    coalesce(value->'playErrorSound'='true'::jsonb,false)
             from json_store where username=$1 and store_key=$2",
        )
        .bind(&session.username)
        .bind(STORE_KEY)
        .fetch_optional(&app.db)
        .await?
        .unwrap_or_default();
        return Ok(Reply::data(
            json!({"playWinSound":win,"playErrorSound":error}),
        ));
    }
    let stored = sqlx::query_scalar(settings_fields!(
        "select ",
        " from json_store where username=$1 and store_key=$2"
    ))
    .bind(&session.username)
    .bind(STORE_KEY)
    .fetch_optional(&app.db)
    .await?;
    Ok(Reply::data(settings_view(&stored.unwrap_or_default())))
}

pub(crate) async fn set(app: &App, session: &Session, input: Fields) -> ApiResult {
    let (patch, rearm) = parse_patch(input)?;
    let mut tx = app.db.begin().await?;
    let stored = sqlx::query_scalar(settings_fields!(
        "insert into json_store(username,store_key,value) values($1,$2,$3)
         on conflict(username,store_key) do update set
             value=(case when jsonb_typeof(json_store.value)='object' then json_store.value else '{}'::jsonb end)
                   ||excluded.value,updated_at=now()
         returning ",
        ""
    ))
    .bind(&session.username)
    .bind(STORE_KEY)
    .bind(Value::Object(patch))
    .fetch_one(&mut *tx)
    .await?;
    if rearm {
        arm_daily(&mut tx, session.id, &stored, Utc::now()).await?;
    }
    tx.commit().await?;
    Ok(Reply::data(settings_view(&stored)))
}

pub(crate) enum AccountAlert {
    Offline,
    Captcha,
    Muted,
    MissingLottery,
    InsufficientBalance,
}

impl AccountAlert {
    fn content(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Offline => (
                "notifyOnOffline",
                "账号掉线提醒",
                "账号登录态可能失效，请检查",
            ),
            Self::Captcha => (
                "notifyOnCaptcha",
                "窗口验证码提醒",
                "检测到验证码，需要人工处理",
            ),
            Self::Muted => ("notifyOnMuted", "账号禁言提醒", "账号已禁言"),
            Self::MissingLottery => (
                "notifyOnMissingLottery",
                "看不到福袋提醒",
                "直播间看不到福袋图标，请检查账号或窗口",
            ),
            Self::InsufficientBalance => (
                "notifyOnInsufficientBalance",
                "钻石余额不足提醒",
                "参与付费福袋/红包时钻石余额不足，请及时充值",
            ),
        }
    }
}

pub(crate) async fn notify_account(
    db: &sqlx::PgPool,
    owner: i64,
    username: &str,
    window: i64,
    at: DateTime<Utc>,
    alert: AccountAlert,
) {
    let (setting, headline, status) = alert.content();
    let operation = async {
        let row = sqlx::query_as::<_, (Value, Option<String>, Option<String>)>(
            "select s.value,b.name,g.name from json_store s
             left join browser_windows b on b.user_id=$1 and b.id=$3
             left join browser_groups g on g.user_id=b.user_id and g.id=b.group_id
             where s.username=$2 and s.store_key=$4 and s.value->$5::text='true'::jsonb",
        )
        .bind(owner)
        .bind(username)
        .bind(window)
        .bind(STORE_KEY)
        .bind(setting)
        .fetch_optional(db)
        .await?;
        if let Some((settings, name, group)) = row
            && let Some(address) =
                webhook(&settings["feishuWebhook"]).filter(|address| !address.is_empty())
        {
            let title = match name.filter(|name| !name.is_empty()) {
                Some(name) => format!("{}（编号 {window}）", crate::feishu::literal(&name)),
                None => format!("编号 {window}"),
            };
            let group = group
                .filter(|group| !group.is_empty())
                .unwrap_or_else(|| "-".to_owned());
            let text = format!(
                "{headline}\n发生时间：{}\n窗口：{title}\n分组：{}\n状态：{status}",
                at.with_timezone(&BEIJING).format("%Y/%-m/%-d %H:%M:%S"),
                crate::feishu::literal(&group)
            );
            if !crate::feishu::post(address, &text).await {
                tracing::warn!(
                    window,
                    "Feishu account notice did not receive a successful receipt"
                );
            }
        }
        Ok::<_, sqlx::Error>(())
    };
    if !matches!(
        tokio::time::timeout(std::time::Duration::from_secs(5), operation).await,
        Ok(Ok(()))
    ) {
        tracing::warn!(window, "Feishu account notice could not be processed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn official_hook_and_next_report_slot_match_the_local_contract() {
        let valid = "https://open.feishu.cn/open-apis/bot/v2/hook/synthetic-hook";
        assert_eq!(webhook(&json!(format!(" {valid} "))), Some(valid));
        assert_eq!(webhook(&json!("")), Some(""));
        for invalid in [
            valid.replace("https:", "http:"),
            valid.replace(".cn", ".cn.invalid"),
            valid.replace(".cn", ".cn:443"),
            valid.replace("synthetic-hook", "a%2fb"),
            valid.replace("open.feishu.cn", "open.feishu.cn@127.0.0.1"),
            format!("{valid}?"),
            format!("{valid}#"),
        ] {
            assert!(webhook(&json!(invalid)).is_none());
        }
        let settings =
            json!({"feishuWebhook":valid, "dailyReportEnabled":true,"dailyReportTime":"08:00"});
        let now: DateTime<Utc> = "2026-12-01T23:59:59Z".parse().unwrap();
        assert_eq!(
            next_daily_slot(now, &settings).unwrap().to_rfc3339(),
            "2026-12-02T00:00:00+00:00"
        );
        let on_slot: DateTime<Utc> = "2026-12-02T00:00:00Z".parse().unwrap();
        assert_eq!(
            next_daily_slot(on_slot, &settings).unwrap().to_rfc3339(),
            "2026-12-03T00:00:00+00:00"
        );
        for invalid in ["8:00", "24:00", "00:60", "00:01:00", " 08:00"] {
            assert!(time_of_day(&json!(invalid)).is_none());
        }
    }
}
