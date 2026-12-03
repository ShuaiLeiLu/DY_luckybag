use std::collections::BTreeMap;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

use crate::account::Session;
use crate::browser::positive_id;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::task_creation::{Template, read_template, rest_template};
use crate::task_runtime::{self, Change, Task};
use crate::{App, Fields};

const INVALID_SELECTION: &str = "请选择直播任务和已保存的模板";

#[derive(Default, Serialize)]
struct ResultList {
    updated: Vec<i64>,
    queued: Vec<i64>,
    skipped: Vec<Failure>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Failure {
    task_id: i64,
    code: u16,
    message: String,
}

#[derive(Clone, Copy)]
enum Target {
    Main,
    Rest(Option<i64>),
}

pub(crate) async fn sync(app: &App, user: &Session, input: Fields) -> ApiResult {
    let template_id = input.get("templateId").and_then(positive_id);
    if let Some(revision) = input
        .get("boundTemplateRevision")
        .filter(|value| !value.is_null())
    {
        let invalid = || ApiError::bad_request("请提供已保存的模板及版本");
        let id = template_id.ok_or_else(invalid)?;
        let revision = positive_id(revision).ok_or_else(invalid)?;
        if ["tasks", "taskId", "target", "restCycle"]
            .iter()
            .any(|field| input.get(*field).is_some_and(|value| !value.is_null()))
        {
            return Err(invalid());
        }
        return sync_bound(app, user, id, revision).await;
    }

    let id = template_id.ok_or_else(|| ApiError::bad_request(INVALID_SELECTION))?;
    let (targets, batch) =
        selections(&input).ok_or_else(|| ApiError::bad_request(INVALID_SELECTION))?;
    let change = {
        let mut db = app.db.acquire().await?;
        let template = read_template(&mut db, &user.username, id, "")
            .await?
            .ok_or_else(missing_template)?;
        new_change(&mut db, &user.username, template).await?
    };
    let mut result = ResultList::default();
    for (id, target) in targets {
        let mut tx = app.db.begin().await?;
        let outcome = match task_runtime::lock(&mut tx, user.id, id).await? {
            Some(mut task) => {
                task.validate_config()?;
                let now = Utc::now();
                match apply(&mut task, change.clone(), target, now) {
                    Ok(queued) => {
                        task.save(&mut tx, user.id, now).await?;
                        tx.commit().await?;
                        Ok(queued)
                    }
                    Err(error) => Err(error),
                }
            }
            None => Err(ApiError::new(StatusCode::NOT_FOUND, "直播任务不存在")),
        };
        match outcome {
            Ok(true) => result.queued.push(id),
            Ok(false) => result.updated.push(id),
            Err(error) if batch && error.status().is_client_error() => {
                result.skipped.push(Failure {
                    task_id: id,
                    code: error.status().as_u16(),
                    message: error.message().to_owned(),
                });
            }
            Err(error) => return Err(error),
        }
    }
    Ok(Reply::data(json!(result)))
}

fn selections(input: &Fields) -> Option<(BTreeMap<i64, Target>, bool)> {
    if let Some(rows) = input.get("tasks").filter(|value| !value.is_null()) {
        if ["taskId", "target", "restCycle"]
            .iter()
            .any(|field| input.get(*field).is_some_and(|value| !value.is_null()))
        {
            return None;
        }
        let rows = rows.as_array()?;
        let mut seen = BTreeMap::new();
        for row in rows {
            let id = positive_id(&row["id"])?;
            let cycle = if row["restCycle"].is_null() {
                None
            } else {
                Some(positive_id(&row["restCycle"])?)
            };
            if seen.insert(id, cycle).is_some_and(|prior| prior != cycle) {
                return None;
            }
        }
        return (!seen.is_empty()).then(|| {
            let targets = seen
                .into_iter()
                .map(|(id, cycle)| {
                    (
                        id,
                        cycle.map_or(Target::Main, |number| Target::Rest(Some(number))),
                    )
                })
                .collect();
            (targets, true)
        });
    }
    let id = input.get("taskId").and_then(positive_id)?;
    let target = match input
        .get("target")
        .filter(|value| !value.is_null())
        .map(Value::as_str)
    {
        None | Some(Some("main")) => Target::Main,
        Some(Some("rest")) => {
            let cycle = input
                .get("restCycle")
                .filter(|value| !value.is_null())
                .map(|value| positive_id(value).unwrap_or(0));
            Target::Rest(cycle)
        }
        _ => return None,
    };
    Some((BTreeMap::from([(id, target)]), false))
}

async fn sync_bound(app: &App, user: &Session, id: i64, revision: i64) -> ApiResult {
    let mut tx = app.db.begin().await?;
    let (name, config, current): (String, Value, i32) = sqlx::query_as(
        "select name,payload,revision from task_templates where id=$1 and username=$2 for share",
    )
    .bind(id)
    .bind(&user.username)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(missing_template)?;
    if i64::from(current) != revision {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "模板已经更新，请刷新后再同步",
        ));
    }
    let ids: Vec<i64> = sqlx::query_scalar(
        "select id from live_lottery_tasks where user_id=$1 and progress is not null
         and status in ('waiting','prepared','joined')
         and (template_id=$2 or pending_template_sync @> jsonb_build_array(jsonb_build_object('template',jsonb_build_object('id',$2::bigint))))
         order by id",
    ).bind(user.id).bind(id).fetch_all(&mut *tx).await?;
    let mut result = ResultList::default();
    if !ids.is_empty() {
        let change =
            new_change(&mut tx, &user.username, Template::read((id, name, config))).await?;
        for task_id in ids {
            let Some(mut task) = task_runtime::lock(&mut tx, user.id, task_id).await? else {
                continue;
            };
            let bound = task
                .pending
                .iter()
                .rev()
                .find(|change| change.rest_cycle.is_none())
                .map_or(task.template, |change| change.template.id);
            if bound != id || task.progress.is_none() {
                continue;
            }
            task.validate_config()?;
            let now = Utc::now();
            let queued = match apply(&mut task, change.clone(), Target::Main, now) {
                Ok(queued) => queued,
                Err(error) if error.status() == StatusCode::CONFLICT => continue,
                Err(error) => return Err(error),
            };
            task.save(&mut tx, user.id, now).await?;
            if queued {
                result.queued.push(task_id);
            } else {
                result.updated.push(task_id);
            }
        }
    }
    tx.commit().await?;
    Ok(Reply::data(json!(result)))
}

fn missing_template() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "模板不存在")
}

async fn new_change(
    db: &mut PgConnection,
    username: &str,
    template: Template,
) -> Result<Change, ApiError> {
    if !template
        .kind()
        .is_some_and(|kind| template.validate(kind, true).is_ok())
    {
        return Err(ApiError::bad_request(
            "请选择可连续执行的免费福袋或红包模板",
        ));
    }
    let future_rest = rest_template(db, username, &template.config)
        .await?
        .map(Into::into);
    Ok(Change {
        template: template.into(),
        future_rest,
        rest_cycle: None,
        before_assignment: false,
    })
}

fn apply(
    task: &mut Task,
    mut change: Change,
    target: Target,
    now: DateTime<Utc>,
) -> Result<bool, ApiError> {
    let Some(progress) = task
        .progress
        .as_ref()
        .filter(|_| task.is_active() && !task.ended_at(now))
    else {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "直播任务已结束或不支持运行中同步",
        ));
    };
    if let Target::Rest(cycle) = target {
        if !task.filling()
            || progress.resume_at.is_none_or(|resume| now >= resume)
            || cycle.is_some_and(|cycle| progress.rounds != cycle)
        {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                "当前临时模板时段已改变",
            ));
        }
        change.rest_cycle = Some(progress.rounds);
        change.future_rest = None;
    }
    task.pending
        .retain(|pending| pending.rest_cycle.is_none() != change.rest_cycle.is_none());
    change.before_assignment = task
        .assignment
        .as_ref()
        .is_some_and(|assignment| !assignment.accepted);
    task.pending.push(change);
    let queued = task.status != "waiting" || task.assignment.is_some() || task.after_draw(now);
    if !queued {
        task.advance(now)?;
    }
    Ok(queued)
}
