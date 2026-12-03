use axum::http::StatusCode;
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{Value, json};

use crate::account::Session;
use crate::browser::positive_id;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::task_progress::{progress_value, read_progress};
use crate::{App, Fields, notifications};

type TaskRow = (
    i64,
    String,
    String,
    Option<DateTime<Utc>>,
    Option<String>,
    Option<DateTime<Utc>>,
    i64,
    Option<i64>,
    String,
    Option<Value>,
);

fn report(offline: bool, action: &str, include_action: bool) -> Reply {
    if !include_action {
        return Reply::data(json!(offline));
    }
    let mut data = json!({"firstOffline":offline});
    if !action.is_empty() {
        data["stopAction"] = json!(action);
    }
    Reply::data(data)
}

fn ended() -> ApiError {
    ApiError::new(StatusCode::CONFLICT, "直播任务已结束或状态已变更")
}

pub(crate) async fn observe(app: &App, user: &Session, input: Fields) -> ApiResult {
    let now = Utc::now();
    let invalid = || ApiError::bad_request("账号状态观察无效");
    let id = input.get("id").and_then(positive_id).ok_or_else(invalid)?;
    let observed = input
        .get("observedAt")
        .and_then(positive_id)
        .filter(|&time| time <= (now + TimeDelta::minutes(5)).timestamp_micros())
        .ok_or_else(invalid)?;
    let offline = match input.get("status").and_then(Value::as_str) {
        Some("offline") => true,
        Some("online") => false,
        _ => return Err(invalid()),
    };
    let include = input.get("includeStopAction").and_then(Value::as_bool) == Some(true);
    let mut tx = app.db.begin().await?;
    let (window,status,kind,deadline,activity,joined,seen,mut since,prior_action,progress)=
        sqlx::query_as::<_,TaskRow>(
            "select window_id,status,task_type,schedule_deadline,activity_id,joined_at,
                account_profile_observed_at,account_offline_since,account_offline_stop_action,progress
             from live_lottery_tasks where user_id=$1 and id=$2 for update",
        ).bind(user.id).bind(id).fetch_optional(&mut *tx).await?.ok_or_else(ended)?;
    if status == "failed" && !prior_action.is_empty() && offline && since == Some(observed) {
        tx.commit().await?;
        return Ok(report(true, &prior_action, include));
    }
    if !matches!(status.as_str(), "waiting" | "prepared" | "joined")
        || deadline.is_some_and(|deadline| deadline <= now)
    {
        return Err(ended());
    }
    let mut action = "";
    let fresh = observed > seen;
    if fresh {
        if !offline {
            since = None;
        } else if since.is_none() {
            since = Some(observed);
            let requested: Option<String> = sqlx::query_scalar(
                "select coalesce(value->>'offlineAction','') from diagnostics where username=$1",
            )
            .bind(&user.username)
            .fetch_optional(&mut *tx)
            .await?;
            action = match requested.as_deref() {
                Some("ignore") => "",
                Some("stop") => "stop",
                _ => "stop-close",
            };
            if !action.is_empty() {
                let message = if action == "stop" {
                    "直播间账号已掉线，已停止任务并保留窗口"
                } else {
                    "直播间账号已掉线，已停止任务并关闭窗口"
                };
                if let Some(activity) = activity.filter(|_| status != "waiting") {
                    let changed=sqlx::query(
                        "update live_lottery_attempts a set status='unconfirmed',joined_at=$3,updated_at=$4,
                            settled_receipt_hash=null,settled_receipt_source='',settled_platform_receipt_hash=null
                         from live_lottery_tasks l where l.id=$1 and a.task_id=l.id and a.activity_id=$2
                            and a.task_type=coalesce(l.active_activity_kind,l.task_type) and a.status in ('prepared','joined')",
                    ).bind(id).bind(activity).bind(joined).bind(now).execute(&mut *tx).await?;
                    if changed.rows_affected() != 1 {
                        return Err(ApiError::unavailable());
                    }
                }
                let progress = close_progress(progress, &kind, &status, now)?;
                sqlx::query(
                    "update live_lottery_tasks set status='failed',message=$2,progress=$3,
                     activity_id=null,web_rid=null,room_id=null,end_time=null,active_activity_kind=null,
                     active_rest_template=null,pending_template_sync=null,match_assignment=null,updated_at=$4 where id=$1",
                ).bind(id).bind(message).bind(progress).bind(now).execute(&mut *tx).await?;
            }
        }
        sqlx::query(
            "update live_lottery_tasks set account_profile_observed_at=$2,account_offline_since=$3,account_offline_stop_action=$4 where id=$1",
        ).bind(id).bind(observed).bind(since).bind(action).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    let first = offline && since == Some(observed) && (fresh || seen == observed);
    if first && fresh {
        if set_tag(app, &user.username, window, "offline", "tagOnOffline")
            .await
            .is_err()
        {
            tracing::warn!(window, "failed to store account offline tag");
        }
        if let Some(observed) = DateTime::from_timestamp_micros(observed) {
            let app = app.clone();
            let (owner, username) = (user.id, user.username.clone());
            tokio::spawn(async move {
                notifications::notify_account(
                    &app.db,
                    owner,
                    &username,
                    window,
                    observed,
                    notifications::AccountAlert::Offline,
                )
                .await
            });
        }
    }
    Ok(report(first, action, include))
}

fn close_progress(
    stored: Option<Value>,
    kind: &str,
    status: &str,
    now: DateTime<Utc>,
) -> Result<Option<Value>, sqlx::Error> {
    let mut stored = stored.unwrap_or_default();
    let Some(mut progress) = read_progress(&mut stored)? else {
        return Ok(None);
    };
    if status != "waiting" {
        progress.last_result = "unconfirmed".into();
    }
    progress.finish_rest(kind, now);
    Ok(Some(progress_value(&progress, &stored)))
}

pub(crate) async fn set_tag(
    app: &App,
    username: &str,
    window: i64,
    tag: &str,
    setting: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into json_store(username,store_key,value)
         select $1,'exceptionTags',jsonb_build_object($2::text,jsonb_build_array($3::text))
         where (select value->$4::text from diagnostics where username=$1) is distinct from 'false'::jsonb
         on conflict(username,store_key) do update set value=case
             when jsonb_typeof(json_store.value)<>'object' then excluded.value
             when jsonb_typeof(json_store.value->$2)='array' and (json_store.value->$2) ? $3 then json_store.value
             when jsonb_typeof(json_store.value->$2)='array'
                 then jsonb_set(json_store.value,array[$2::text],(json_store.value->$2)||jsonb_build_array($3::text),true)
             else jsonb_set(json_store.value,array[$2::text],jsonb_build_array($3::text),true)
         end,updated_at=now()",
    ).bind(username).bind(window.to_string()).bind(tag).bind(setting).execute(&app.db).await?;
    Ok(())
}
