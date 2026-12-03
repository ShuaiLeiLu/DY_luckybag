use axum::http::StatusCode;
use chrono::Utc;
use serde_json::{Map, Value, json};
use sqlx::PgConnection;

use crate::account::Session;
use crate::browser::{distinct_ids, lock_owner, positive_id};
use crate::reply::{ApiError, ApiResult, Reply};
use crate::task_progress::{TaskWithProgress, task_with_progress};
use crate::task_stop::{self, Scope};
use crate::{App, BEIJING, Fields};

async fn read(
    db: &mut PgConnection,
    owner: i64,
    schedule: Option<i64>,
    batch: Option<i64>,
) -> Result<Vec<Value>, sqlx::Error> {
    let tasks = sqlx::query_as::<_, TaskWithProgress>(include_str!("live_runs.sql"))
        .bind(owner)
        .bind(schedule)
        .bind(Utc::now().with_timezone(&BEIJING).date_naive())
        .bind(batch)
        .fetch_all(db)
        .await?;
    tasks.into_iter().map(task_with_progress).collect()
}

pub(crate) fn response(tasks: Vec<Value>) -> Value {
    let Some(first) = tasks.first() else {
        return Value::Null;
    };
    let shared = first["batchId"]
        .as_i64()
        .filter(|id| tasks.iter().all(|task| task["batchId"] == *id));
    let mut run = Map::new();
    if let Some(batch) = shared {
        run.insert("batchId".into(), batch.into());
    }
    run.insert("tasks".into(), Value::Array(tasks));
    Value::Object(run)
}

pub(crate) async fn status(app: &App, session: &Session, input: Fields) -> ApiResult {
    let schedule = input
        .get("scheduleId")
        .filter(|value| !value.is_null())
        .map(|value| positive_id(value).ok_or_else(|| ApiError::bad_request("无效的计划编号")))
        .transpose()?;
    let mut connection = app.db.acquire().await?;
    let tasks = read(&mut connection, session.id, schedule, None).await?;
    Ok(Reply::data(response(tasks)))
}

pub(crate) async fn stop_windows(app: &App, session: &Session, input: Fields) -> ApiResult {
    let windows = input
        .get("windowIds")
        .and_then(distinct_ids)
        .ok_or_else(|| ApiError::bad_request("请先勾选要移除的窗口"))?;
    let mut tx = app.db.begin().await?;
    lock_owner(&mut tx, session.id).await?;
    let owned: i64 = sqlx::query_scalar(
        "with selected as (
             select id from browser_windows where user_id=$1 and id=any($2) for key share
         ) select count(*) from selected",
    )
    .bind(session.id)
    .bind(&windows)
    .fetch_one(&mut *tx)
    .await?;
    if owned != windows.len() as i64 {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "所选账号窗口不存在"));
    }
    let stopped = task_stop::stop(&mut tx, session.id, Scope::Windows(&windows)).await?;
    tx.commit().await?;
    Ok(Reply::data(json!({ "taskIds": stopped })))
}

pub(crate) async fn stop_batch(
    app: &App,
    session: &Session,
    input: Fields,
    selected: bool,
) -> ApiResult {
    let windows = if selected {
        Some(
            input
                .get("windowIds")
                .and_then(distinct_ids)
                .ok_or_else(|| ApiError::bad_request("请选择有效的账号窗口"))?,
        )
    } else {
        None
    };
    let batch = input
        .get("batchId")
        .and_then(positive_id)
        .ok_or_else(|| ApiError::bad_request("批量直播任务编号无效"))?;
    let mut tx = app.db.begin().await?;
    if let Some(windows) = &windows {
        let owned: i64 = sqlx::query_scalar(
            "select count(distinct window_id) from live_lottery_tasks where user_id=$1 and batch_id=$2 and window_id=any($3)",
        ).bind(session.id).bind(batch).bind(windows).fetch_one(&mut *tx).await?;
        if owned != windows.len() as i64 {
            return Err(ApiError::new(
                StatusCode::NOT_FOUND,
                "所选窗口不在此批直播任务中",
            ));
        }
    }
    task_stop::stop(
        &mut tx,
        session.id,
        Scope::Batch {
            id: batch,
            windows: windows.as_deref(),
        },
    )
    .await?;
    let tasks = read(&mut tx, session.id, None, Some(batch)).await?;
    if tasks.is_empty() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "批量直播任务不存在"));
    }
    tx.commit().await?;
    Ok(Reply::data(response(tasks)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_response_preserves_task_order_and_only_reports_a_shared_batch() {
        let first = json!({"id":1,"batchId":9007199254740993_i64,"progress":{"joined":1}});
        let second = json!({"id":2,"batchId":9007199254740993_i64});
        let other = json!({"id":3,"batchId":2});
        let unbatched = json!({"id":4});

        assert_eq!(response(vec![]), Value::Null);
        assert_eq!(
            response(vec![first.clone(), second.clone()]),
            json!({"batchId":9007199254740993_i64,"tasks":[first,second]})
        );
        assert_eq!(
            response(vec![second.clone(), other.clone()]),
            json!({"tasks":[second,other]})
        );
        assert_eq!(
            response(vec![second.clone(), unbatched.clone()]),
            json!({"tasks":[second,unbatched]})
        );
    }
}
