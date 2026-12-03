use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgConnection, types::Json};

use crate::task_progress::{progress_value, read_progress};

type LockedTask = (i64, String, Option<DateTime<Utc>>, Option<Value>);

pub(crate) enum Scope<'a> {
    Session(Option<&'a [u8]>),
    Windows(&'a [i64]),
    Schedule(i64),
    Batch { id: i64, windows: Option<&'a [i64]> },
}

pub(crate) async fn stop_members(
    db: &mut PgConnection,
    owner: i64,
    session_hash: Option<&[u8]>,
) -> Result<(), sqlx::Error> {
    stop(db, owner, Scope::Session(session_hash)).await?;
    Ok(())
}

pub(crate) async fn stop(
    db: &mut PgConnection,
    owner: i64,
    scope: Scope<'_>,
) -> Result<Vec<i64>, sqlx::Error> {
    stop_at(db, owner, scope, Utc::now()).await
}

pub(crate) async fn stop_at(
    db: &mut PgConnection,
    owner: i64,
    scope: Scope<'_>,
    time: DateTime<Utc>,
) -> Result<Vec<i64>, sqlx::Error> {
    let (session_hash, batch, windows, schedule) = match scope {
        Scope::Session(hash) => (hash, None, None, None),
        Scope::Windows(windows) => (None, None, Some(windows), None),
        Scope::Batch { id, windows } => (None, Some(id), windows, None),
        Scope::Schedule(run) => (None, None, None, Some(run)),
    };
    let tasks = sqlx::query_as::<_, LockedTask>(
        "select id,task_type,schedule_deadline,progress
         from live_lottery_tasks
         where user_id=$1 and ($2::bytea is null or manual_session_hash=$2)
           and ($3::bigint is null or batch_id=$3)
           and ($4::bigint[] is null or window_id=any($4))
           and ($5::bigint is null or schedule_run_id=$5)
           and status in ('waiting','prepared','joined') order by id for update",
    )
    .bind(owner)
    .bind(session_hash)
    .bind(batch)
    .bind(windows)
    .bind(schedule)
    .fetch_all(&mut *db)
    .await?;
    if tasks.is_empty() {
        return Ok(Vec::new());
    }

    let mut ids = Vec::with_capacity(tasks.len());
    let mut rewritten_ids = Vec::new();
    let mut rewritten_progress = Vec::new();
    for (id, kind, deadline, progress) in tasks {
        ids.push(id);
        if let Some(mut stored) = progress
            && let Some(mut progress) = read_progress(&mut stored)?
            && progress.fill.is_some()
        {
            progress.finish_rest(&kind, deadline.map_or(time, |end| end.min(time)));
            rewritten_ids.push(id);
            rewritten_progress.push(Json(progress_value(&progress, &stored)));
        }
    }
    sqlx::query(
        "with rewritten as (
             select * from unnest($3::bigint[],$4::jsonb[]) as r(id,progress)
         ), active as materialized (
             select l.id,l.activity_id,coalesce(l.active_activity_kind,l.task_type) as activity_kind,r.progress
             from live_lottery_tasks l left join rewritten r on r.id=l.id where l.id=any($1)
         ), stopped as (
             update live_lottery_tasks l
             set status='stopped',activity_id=null,web_rid=null,room_id=null,end_time=null,
                 active_activity_kind=null,
                 progress=coalesce(active.progress,
                     l.progress-'resumeAt'-'restStartedAt'-'fill'-'afterDrawUntil'-'restCloseBrowser'),
                 active_rest_template=null,pending_template_sync=null,match_assignment=null,updated_at=$2
             from active where l.id=active.id
             returning active.id,active.activity_id,active.activity_kind
         )
         update live_lottery_attempts a set status='stopped',updated_at=$2
         from stopped s where a.task_id=s.id and a.activity_id=s.activity_id and a.task_type=s.activity_kind
           and a.status in ('prepared','joined')",
    )
    .bind(&ids)
    .bind(time)
    .bind(rewritten_ids)
    .bind(rewritten_progress)
    .execute(db)
    .await?;
    Ok(ids)
}
