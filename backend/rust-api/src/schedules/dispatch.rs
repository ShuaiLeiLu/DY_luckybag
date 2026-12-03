use chrono::{TimeDelta, Utc};
use serde_json::Value;
use sqlx::PgConnection;

use crate::account::Session;
use crate::browser::positive_id;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

use super::notices::{self, NoticePlan};
use super::{HEARTBEAT_SECONDS, lock};

pub(crate) async fn claim(app: &App, session: &Session, input: Fields) -> ApiResult {
    let invalid = || ApiError::bad_request("工作线程运行列表无效");
    let workers = input
        .get("activeWorkerRuns")
        .map(|value| {
            value
                .as_array()
                .ok_or_else(invalid)?
                .iter()
                .map(|value| positive_id(value).ok_or_else(invalid))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let wait = input.get("waitForWorkerStart").and_then(Value::as_bool) == Some(true);
    let mut tx = app.db.begin().await?;
    lock(&mut tx).await?;
    let now = Utc::now();
    let stale = now - TimeDelta::seconds(HEARTBEAT_SECONDS);
    let token = session.token_hash.as_slice();
    let reports_workers = workers.is_some();
    if let Some(workers) = workers {
        let until = now + TimeDelta::seconds(HEARTBEAT_SECONDS);
        sqlx::query(
            "update local_task_schedule_runs r set live_cleanup_until=case when r.id=any($3) then $4::timestamptz end
             from local_task_schedules s where s.id=r.schedule_id and s.user_id=$1 and r.live_session_hash=$2 and r.live_cleanup_until>$5",
        ).bind(session.id).bind(token).bind(&workers).bind(until).bind(now).execute(&mut *tx).await?;
        sqlx::query(
            "update local_schedule_feishu_notices set cleanup_deadline=case when run_id=any($3) then $4::timestamptz end
             where user_id=$1 and cleanup_session_hash=$2 and cleanup_deadline is not null",
        ).bind(session.id).bind(token).bind(&workers).bind(until).execute(&mut *tx).await?;
    }
    let starting=sqlx::query_as::<_,(i64,Option<Value>)>(
        "with eligible as (
             select r.id,r.live_session_hash is null and not $5::boolean as legacy_start
             from local_task_schedule_runs r join local_task_schedules s on s.id=r.schedule_id
             where s.user_id=$1 and r.state='running' and r.deadline_at>$3 and r.live_dispatch_until is not null
               and ((r.live_session_hash is null and r.live_dispatch_until>$3) or
                    (r.live_session_hash=$2 and r.live_seen_at>$4))
         ) update local_task_schedule_runs r set
               live_started_at=case when e.legacy_start then $3 else r.live_started_at end,
               live_wait_for_worker_stop=r.live_wait_for_worker_stop or $6::boolean,live_session_hash=$2,live_seen_at=$3,message=''
         from eligible e where r.id=e.id returning r.id,case when e.legacy_start then r.live_notify_plan end",
    ).bind(session.id).bind(token).bind(now).bind(stale).bind(wait).bind(reports_workers).fetch_all(&mut *tx).await?;
    for (id, plan) in starting {
        if let Some(plan) = NoticePlan::read(plan)? {
            notices::queue_started(&mut tx, session.id, id, &plan, now, "").await?;
        }
    }
    let tasks = sqlx::query_scalar::<_, Value>(include_str!("dispatch.sql"))
        .bind(session.id)
        .bind(token)
        .bind(stale)
        .bind(now)
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Reply::data(Value::Array(tasks)))
}

pub(crate) async fn confirm_started(
    db: &mut PgConnection,
    session: &Session,
    id: i64,
) -> Result<(), sqlx::Error> {
    lock(db).await?;
    let now = Utc::now();
    let started = sqlx::query_as::<_, (i64, Option<Value>)>(
        "update local_task_schedule_runs r set live_started_at=$4 from live_lottery_tasks l
         where l.id=$1 and l.user_id=$2 and l.schedule_run_id=r.id and l.status='waiting'
           and r.live_session_hash=$3 and r.state='running' and r.live_started_at is null
           and r.deadline_at>$4 and r.live_seen_at>$5 returning r.id,r.live_notify_plan",
    )
    .bind(id)
    .bind(session.id)
    .bind(session.token_hash.as_slice())
    .bind(now)
    .bind(now - TimeDelta::seconds(HEARTBEAT_SECONDS))
    .fetch_optional(&mut *db)
    .await?;
    if let Some((run, stock)) = started
        && let Some(plan) = NoticePlan::read(stock)?
    {
        notices::queue_started(db, session.id, run, &plan, now, "").await?;
    }
    Ok(())
}
