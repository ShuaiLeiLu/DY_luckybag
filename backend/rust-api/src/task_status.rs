use axum::http::StatusCode;
use chrono::Utc;
use serde_json::Value;
use sqlx::{Acquire, PgConnection};

use crate::account::Session;
use crate::browser::positive_id;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::task_progress::{TaskWithProgress, task_with_progress};
use crate::{App, Fields, schedules, task_creation, task_runtime, task_update};

fn invalid_id() -> ApiError {
    ApiError::bad_request("直播任务编号无效")
}

async fn read(
    db: &mut PgConnection,
    owner: i64,
    id: Option<i64>,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_as::<_, TaskWithProgress>(
        "select jsonb_strip_nulls(jsonb_build_object(
             'id',l.id,'windowId',l.window_id,'templateId',l.template_id,'status',l.status,
             'activityId',l.activity_id,'webRid',l.web_rid,'endTime',l.end_time,
             'joined',l.joined_at is not null,'message',nullif(l.message,''),'batchId',l.batch_id,
             'taskType',l.task_type,'restTaskType',nullif(l.rest_template#>>'{config,taskType,value}',''),
             'scheduleDeadline',rtrim(rtrim(to_char(l.schedule_deadline at time zone 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US'),'0'),'.')||'Z',
             'offlineStopAction',nullif(l.account_offline_stop_action,''),
             'lotteryParticipationCount',0,'winningCount',0,'totalDiamonds',0,'spendDiamond',0,
             'redBagParticipationCount',0,'redBagWinningCount',0,'redBagTotalDiamonds',0,'redBagSpendDiamond',0
         )), l.progress
         from live_lottery_tasks l where l.user_id=$1 and l.id=coalesce($2::bigint,(
             select recent.id from live_lottery_tasks recent where recent.user_id=$1
             order by recent.id desc nulls last limit 1
         ))",
    ).bind(owner).bind(id).fetch_optional(db).await?
        .map(task_with_progress).transpose()
}

pub(crate) async fn status(app: &App, session: &Session, input: Fields) -> ApiResult {
    let id = input
        .get("id")
        .filter(|value| !value.is_null())
        .map(|value| positive_id(value).ok_or_else(invalid_id))
        .transpose()?;
    let mut db = app.db.acquire().await?;
    if let Some(id) =
        id.filter(|_| input.get("scheduleWorkerStarted").and_then(Value::as_bool) == Some(true))
    {
        let mut tx = db.begin().await?;
        schedules::confirm_started(&mut tx, session, id).await?;
        tx.commit().await?;
    }
    let task = read(&mut db, session.id, id).await?;
    Ok(Reply::data(task.unwrap_or(Value::Null)))
}

pub(crate) async fn stop(app: &App, session: &Session, input: Fields) -> ApiResult {
    task_creation::mode(&input)?;
    let id = input
        .get("id")
        .and_then(positive_id)
        .ok_or_else(invalid_id)?;
    let mut tx = app.db.begin().await?;
    let mut task = task_runtime::lock(&mut tx, session.id, id)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "直播任务不存在"))?;
    task.validate_config()?;
    let now = Utc::now();
    if task.is_active() {
        let has_active_attempt = task.status != "waiting";
        task.status = "stopped".into();
        task.active_rest = None;
        task.pending.clear();
        task.finish_rest(now);
        if has_active_attempt {
            task_update::stop_attempt(&mut tx, &task, now).await?;
        }
        task.clear_activity();
    }
    task.save(&mut tx, session.id, now).await?;
    tx.commit().await?;
    Ok(Reply::data(task.json()))
}
