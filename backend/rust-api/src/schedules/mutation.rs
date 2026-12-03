use std::collections::HashSet;

use axum::http::StatusCode;
use chrono::{DateTime, Timelike, Utc};
use serde_json::Value;
use sqlx::{PgConnection, Postgres, Row, postgres::PgRow};

use crate::account::Session;
use crate::browser::positive_id;
use crate::notifications::time_of_day;
use crate::reply::{ApiError, ApiResult};
use crate::{App, Fields, task_creation};

use super::{day, lifecycle, list, lock};

pub(super) const PLAN_COLUMNS: &str = "id,user_id,name,group_ids,browser_group_ids,template_id,template_ref,start_minute,end_minute,enabled,revision,execution";

pub(super) struct Plan {
    pub(super) id: i64,
    pub(super) owner: i64,
    pub(super) name: String,
    pub(super) groups: Vec<String>,
    pub(super) browser_groups: Vec<i64>,
    pub(super) template: i64,
    template_ref: String,
    pub(super) start: i16,
    pub(super) end: i16,
    pub(super) enabled: bool,
    revision: i32,
    execution: String,
}

impl<'r> sqlx::FromRow<'r, PgRow> for Plan {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            owner: row.try_get("user_id")?,
            name: row.try_get("name")?,
            groups: row.try_get("group_ids")?,
            browser_groups: row.try_get("browser_group_ids")?,
            template: row.try_get("template_id")?,
            template_ref: row.try_get("template_ref")?,
            start: row.try_get("start_minute")?,
            end: row.try_get("end_minute")?,
            enabled: row.try_get("enabled")?,
            revision: row.try_get("revision")?,
            execution: row.try_get("execution")?,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Save,
    Enable,
    Remove,
}

impl Plan {
    fn parse(owner: i64, input: &Fields) -> Result<Self, ApiError> {
        let get = |key| input.get(key).unwrap_or(&Value::Null);
        let browser_groups = if let Some(value) = input.get("browserGroupIds") {
            let items = value
                .as_array()
                .filter(|values| !values.is_empty() && get("groupIds").is_null())
                .ok_or_else(|| ApiError::bad_request("请选择至少一个账号分组"))?;
            let mut ids = Vec::new();
            let mut seen = HashSet::new();
            for item in items {
                let id =
                    positive_id(item).ok_or_else(|| ApiError::bad_request("账号分组编号无效"))?;
                if seen.insert(id) {
                    ids.push(id);
                }
            }
            ids
        } else {
            Vec::new()
        };
        if !get("execution").is_null() && get("execution") != "live" {
            return Err(ApiError::bad_request("请选择有效的执行方式"));
        }
        let name = get("name").as_str().unwrap_or_default().trim();
        if name.is_empty() || name.contains('\0') || name.chars().take(61).count() > 60 {
            return Err(ApiError::bad_request("任务名称需为 1 至 60 个字符"));
        }
        let groups = if let Some(items) = get("groupIds").as_array() {
            let mut seen = HashSet::new();
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|group| !group.is_empty() && !group.contains('\0') && seen.insert(*group))
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        if groups.is_empty() && browser_groups.is_empty() {
            return Err(ApiError::bad_request("请至少选择一个分组"));
        }
        let minute = |value| {
            time_of_day(get(value))
                .map(|time| (time.num_seconds_from_midnight() / 60) as i16)
                .ok_or_else(|| ApiError::bad_request("时间必须为 HH:mm，范围为 00:00 至 23:59"))
        };
        let start = minute("startTime")?;
        let end = minute("endTime")?;
        if start == end {
            return Err(ApiError::bad_request("开始时间和结束时间不能相同"));
        }
        let template = positive_id(get("templateId"))
            .ok_or_else(|| ApiError::bad_request("请选择已保存的任务模板"))?;
        Ok(Self {
            id: 0,
            owner,
            name: name.into(),
            groups,
            browser_groups,
            template,
            template_ref: String::new(),
            start,
            end,
            enabled: get("enabled") != false,
            revision: 1,
            execution: "live".into(),
        })
    }

    pub(super) async fn template(
        &self,
        db: &mut PgConnection,
        username: &str,
    ) -> Result<Option<task_creation::Template>, sqlx::Error> {
        if self.template == 0 && self.template_ref.is_empty() {
            return Ok(None);
        }
        task_creation::read_template(db, username, self.template, &self.template_ref).await
    }

    pub(super) fn live(&self) -> bool {
        self.execution == "live"
    }

    fn same_configuration(&self, previous: &Self) -> bool {
        fn same<T: PartialEq>(a: &[T], b: &[T]) -> bool {
            a.len() == b.len() && a.iter().all(|item| b.contains(item))
        }
        self.template == previous.template
            && self.template_ref == previous.template_ref
            && self.execution == previous.execution
            && same(&self.groups, &previous.groups)
            && same(&self.browser_groups, &previous.browser_groups)
    }
}

pub(crate) async fn change(app: &App, user: &Session, action: Action, fields: Fields) -> ApiResult {
    let now = Utc::now();
    let id = fields
        .get("id")
        .filter(|value| !value.is_null())
        .map(|id| positive_id(id).ok_or_else(|| ApiError::bad_request("无效的计划编号")))
        .transpose()?;
    if action != Action::Save && id.is_none() {
        return Err(ApiError::bad_request("无效的计划编号"));
    }

    let mut tx = app.db.begin().await?;
    lock(&mut tx).await?;
    let previous = if let Some(id) = id {
        Some(
            sqlx::query_as::<Postgres, Plan>(&format!(
                "select {PLAN_COLUMNS} from local_task_schedules where id=$1 and user_id=$2"
            ))
            .bind(id)
            .bind(user.id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "计划不存在"))?,
        )
    } else {
        None
    };

    let stopped = match action {
        Action::Remove => {
            let id = id.expect("validated schedule id");
            crate::browser::lock_owner(&mut tx, user.id).await?;
            let stopped = lifecycle::close(&mut tx, user.id, id, "计划已删除", now).await?;
            sqlx::query("delete from local_task_schedules where id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
            stopped
        }
        Action::Enable => {
            let enabled = fields
                .get("enabled")
                .and_then(Value::as_bool)
                .ok_or_else(|| ApiError::bad_request("无效的启用设置"))?;
            let mut plan = previous.expect("existing plan");
            if enabled == plan.enabled {
                None
            } else {
                crate::browser::lock_owner(&mut tx, user.id).await?;
                plan.enabled = enabled;
                if enabled {
                    validate(&mut tx, user, &plan).await?;
                }
                store(&mut tx, &mut plan).await?;
                apply(&mut tx, user, &plan, None, now).await?
            }
        }
        Action::Save => {
            if let Some(previous) = &previous
                && fields.get("revision").and_then(positive_id)
                    != Some(i64::from(previous.revision))
            {
                return Err(ApiError::new(
                    StatusCode::CONFLICT,
                    "计划已变更，请重新打开编辑",
                ));
            }
            let mut plan = Plan::parse(user.id, &fields)?;
            crate::browser::lock_owner(&mut tx, user.id).await?;
            if let Some(previous) = &previous {
                plan.id = previous.id;
                plan.enabled = previous.enabled;
                if fields.get("execution").is_none_or(Value::is_null) {
                    plan.execution.clone_from(&previous.execution);
                }
                if !previous.template_ref.is_empty()
                    && previous
                        .template(&mut tx, &user.username)
                        .await?
                        .is_some_and(|template| template.id == plan.template)
                {
                    plan.template = previous.template;
                    plan.template_ref.clone_from(&previous.template_ref);
                }
            }
            validate(&mut tx, user, &plan).await?;
            store(&mut tx, &mut plan).await?;
            apply(&mut tx, user, &plan, previous.as_ref(), now).await?
        }
    };
    tx.commit().await?;
    Ok(list(app, user).await?.with_stopped_run(stopped))
}

async fn store(db: &mut PgConnection, plan: &mut Plan) -> Result<(), sqlx::Error> {
    if plan.id == 0 {
        plan.id=sqlx::query_scalar(
            "insert into local_task_schedules(user_id,name,group_ids,template_id,start_minute,end_minute,enabled,browser_group_ids,execution)
             values($1,$2,$3,$4,$5,$6,$7,$8,$9) returning id",
        ).bind(plan.owner).bind(&plan.name).bind(&plan.groups).bind(plan.template).bind(plan.start).bind(plan.end)
          .bind(plan.enabled).bind(&plan.browser_groups).bind(&plan.execution).fetch_one(db).await?;
    } else {
        sqlx::query(
            "update local_task_schedules set name=$2,group_ids=$3,template_id=$4,start_minute=$5,end_minute=$6,
             enabled=$7,template_ref=$8,browser_group_ids=$9,execution=$10,revision=revision+1 where id=$1",
        ).bind(plan.id).bind(&plan.name).bind(&plan.groups).bind(plan.template).bind(plan.start).bind(plan.end)
          .bind(plan.enabled).bind(&plan.template_ref).bind(&plan.browser_groups).bind(&plan.execution).execute(db).await?;
    }
    Ok(())
}

async fn validate(db: &mut PgConnection, user: &Session, plan: &Plan) -> Result<(), ApiError> {
    let template = plan
        .template(db, &user.username)
        .await?
        .ok_or_else(|| ApiError::bad_request("任务模板不存在"))?;
    let kind = template
        .kind()
        .ok_or_else(|| ApiError::bad_request("定时任务只支持福袋或红包模板"))?;
    if plan.live() {
        if plan.browser_groups.is_empty() {
            return Err(ApiError::bad_request("直播定时任务需要本机账号分组"));
        }
        template
            .validate(kind, true)
            .map_err(ApiError::bad_request)?;
    }
    if !plan.browser_groups.is_empty() {
        let count: i64 = sqlx::query_scalar(
            "select count(*) from browser_groups where user_id=$1 and id=any($2)",
        )
        .bind(user.id)
        .bind(&plan.browser_groups)
        .fetch_one(&mut *db)
        .await?;
        if count != plan.browser_groups.len() as i64 {
            return Err(ApiError::bad_request("存在不可用的账号分组，请重新选择"));
        }
    }
    if plan.enabled {
        let conflicts=sqlx::query_as::<_,(String,i16,i16)>(
            "select name,start_minute,end_minute from local_task_schedules where user_id=$1 and enabled and id<>$2
             and (group_ids&&$3 or browser_group_ids&&$4) order by id",
        ).bind(user.id).bind(plan.id).bind(&plan.groups).bind(&plan.browser_groups).fetch_all(db).await?;
        if let Some((name, _, _)) = conflicts
            .into_iter()
            .find(|&(_, start, end)| overlap(plan.start, plan.end, start, end))
        {
            return Err(ApiError::new(
                StatusCode::CONFLICT,
                format!("与“{name}”的分组运行时段重叠"),
            ));
        }
    }
    Ok(())
}

fn overlap(a_start: i16, a_end: i16, b_start: i16, b_end: i16) -> bool {
    fn segments(start: i16, end: i16) -> [(i16, i16); 2] {
        if start < end {
            [(start, end), (0, 0)]
        } else {
            [(start, 1440), (0, end)]
        }
    }
    segments(a_start, a_end)
        .into_iter()
        .filter(|(a, b)| a < b)
        .any(|(a, b)| {
            segments(b_start, b_end)
                .into_iter()
                .filter(|(c, d)| c < d)
                .any(|(c, d)| a < d && c < b)
        })
}

async fn apply(
    db: &mut PgConnection,
    user: &Session,
    plan: &Plan,
    previous: Option<&Plan>,
    now: DateTime<Utc>,
) -> Result<Option<i64>, ApiError> {
    let (start, deadline) = lifecycle::bounds(now, plan.start, plan.end);
    let in_window = start <= now && now < deadline;
    let changed =
        previous.is_some_and(|previous| previous.start != plan.start || previous.end != plan.end);
    let run_day = day(now);
    let current=sqlx::query_as::<_,(i64,String)>(
        "select id,state from local_task_schedule_runs where schedule_id=$1 and run_day=$2 and not superseded
         order by (legacy_id is null and state<>'skipped') desc,
           (legacy_id is null),legacy_created_at desc nulls last,id desc limit 1",
    ).bind(plan.id).bind(run_day).fetch_optional(&mut *db).await?;
    if !plan.enabled {
        let stopped = lifecycle::close(db, user.id, plan.id, "计划已禁用", now).await?;
        if changed && current.is_some() {
            supersede(db, plan.id, run_day).await?;
        }
        return Ok(stopped);
    }
    let mut stopped = None;
    if let Some((id, state)) = current {
        if state == "running" {
            if previous.is_none_or(|previous| plan.same_configuration(previous)) {
                sqlx::query("update local_task_schedule_runs set deadline_at=$2 where id=$1")
                    .bind(id)
                    .bind(deadline)
                    .execute(&mut *db)
                    .await?;
                sqlx::query("update live_lottery_tasks set schedule_deadline=$2 where schedule_run_id=$1 and status in ('waiting','prepared','joined')")
                    .bind(id).bind(deadline).execute(&mut *db).await?;
                if now >= deadline {
                    lifecycle::finish(db, user.id, id, "completed", "已到定时结束时间", now)
                        .await?;
                    return Ok(Some(id));
                }
                return Ok(None);
            }
            lifecycle::finish(
                db,
                user.id,
                id,
                "completed",
                "计划配置已更新，按新配置重启",
                now,
            )
            .await?;
            stopped = Some(id);
        }
        if stopped.is_none()
            && !changed
            && !(in_window && matches!(state.as_str(), "skipped" | "interrupted"))
        {
            return Ok(None);
        }
        supersede(db, plan.id, run_day).await?;
    }
    if in_window {
        lifecycle::start(db, plan, &user.username, run_day, now, deadline).await?;
    } else if changed && now >= deadline {
        lifecycle::write_skipped(
            db,
            plan.id,
            run_day,
            deadline,
            "修改后的时段今日已结束，明天生效",
        )
        .await?;
    }
    Ok(stopped)
}

async fn supersede(
    db: &mut PgConnection,
    id: i64,
    day: chrono::NaiveDate,
) -> Result<(), sqlx::Error> {
    sqlx::query("update local_task_schedule_runs set superseded=true where schedule_id=$1 and run_day=$2 and not superseded")
        .bind(id).bind(day).execute(db).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Plan, overlap};

    #[test]
    fn schedule_validation_checks_browser_groups_before_execution() {
        let input = serde_json::json!({"browserGroupIds":null,"execution":"other"});
        let result = Plan::parse(1, input.as_object().unwrap());
        assert!(matches!(result, Err(error) if error.message() == "请选择至少一个账号分组"));
    }

    #[test]
    fn overnight_ranges_conflict_on_both_sides_but_share_endpoints() {
        assert!(overlap(1380, 75, 60, 120));
        assert!(overlap(1380, 75, 1360, 1400));
        assert!(overlap(1320, 60, 1410, 80));
        assert!(!overlap(1380, 75, 75, 1380));
        assert!(!overlap(300, 420, 420, 480));
        assert!(!overlap(1380, 0, 0, 30));
    }
}
