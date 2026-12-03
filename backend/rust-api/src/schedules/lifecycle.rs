use std::{collections::HashMap, time::Duration};

use chrono::{DateTime, NaiveDate, TimeDelta, Timelike, Utc};
use sqlx::{PgConnection, PgPool, Postgres};

use crate::BEIJING;
use crate::reply::ApiError;
use crate::task_creation::{self, ScheduleRun, Window};
use crate::task_stop::{self, Scope};

use super::mutation::{PLAN_COLUMNS, Plan};
use super::notices::{self, NoticePlan};
use super::{DISPATCH_SECONDS, HEARTBEAT_SECONDS, day, lock};

fn local_minute(now: DateTime<Utc>) -> i16 {
    (now.with_timezone(&BEIJING).num_seconds_from_midnight() / 60) as i16
}

pub(super) fn bounds(now: DateTime<Utc>, start: i16, end: i16) -> (DateTime<Utc>, DateTime<Utc>) {
    let mut start_day = day(now);
    if end <= start && local_minute(now) < end {
        start_day = start_day.pred_opt().expect("yesterday");
    }
    bounds_for_day(start_day, start, end)
}

fn bounds_for_day(start_day: NaiveDate, start: i16, end: i16) -> (DateTime<Utc>, DateTime<Utc>) {
    let at = |date: NaiveDate, minute: i16| {
        date.and_hms_opt((minute / 60) as u32, (minute % 60) as u32, 0)
            .expect("validated schedule time")
            .and_local_timezone(BEIJING)
            .single()
            .expect("fixed time zone")
            .to_utc()
    };
    let end_day = if end > start {
        start_day
    } else {
        start_day.succ_opt().expect("tomorrow")
    };
    (at(start_day, start), at(end_day, end))
}

pub(crate) async fn monitor(pool: PgPool, mut previous: DateTime<Utc>) {
    let mut interval = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_secs(1),
        Duration::from_secs(1),
    );
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        let now = Utc::now();
        match tokio::time::timeout(Duration::from_secs(8), tick(&pool, Some(previous), now)).await {
            Ok(Ok(())) => previous = now,
            Ok(Err(error)) => tracing::warn!(%error,"schedule reconciliation failed"),
            Err(_) => tracing::warn!("schedule reconciliation timed out"),
        }
    }
}

pub(crate) async fn tick(
    db: &PgPool,
    last: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let mut tx = db.begin().await?;
    lock(&mut tx).await?;
    let start_day = day(now);
    let due = sqlx::query_as::<Postgres, Plan>(&format!(
        "select {PLAN_COLUMNS} from local_task_schedules s
         where s.enabled and s.start_minute<=$1 and not exists (
             select 1 from local_task_schedule_runs r
             where r.schedule_id=s.id and r.run_day=$2 and not r.superseded
         ) order by s.id"
    ))
    .bind(local_minute(now))
    .bind(start_day)
    .fetch_all(&mut *tx)
    .await?;
    let within_clock_gap = last.filter(|last| now - *last <= TimeDelta::seconds(65));
    let plans: Vec<_> = due
        .into_iter()
        .map(|plan| {
            let (window_start, deadline) = bounds(now, plan.start, plan.end);
            let starting =
                within_clock_gap.is_some_and(|last| last <= window_start) && now < deadline;
            (plan, deadline, starting)
        })
        .collect();
    let mut owners: Vec<_> = plans
        .iter()
        .filter_map(|(plan, _, starting)| starting.then_some(plan.owner))
        .collect();
    owners.sort_unstable();
    owners.dedup();
    // Follow task mutations by locking owners before finish_due locks their task rows.
    let usernames: HashMap<i64, String> = if owners.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as(
            "select id,username from users where id=any($1) order by id for no key update",
        )
        .bind(&owners)
        .fetch_all(&mut *tx)
        .await?
        .into_iter()
        .collect()
    };
    finish_due(&mut tx, last.is_none(), now).await?;
    for (plan, deadline, starting) in plans {
        if starting {
            let username = usernames.get(&plan.owner).ok_or(sqlx::Error::RowNotFound)?;
            start(&mut tx, &plan, username, start_day, now, deadline).await?;
        } else {
            let message = if last.is_none() {
                "启动时已错过开始时间"
            } else {
                "休眠或时间跳变错过开始时间，本时段已跳过"
            };
            write_skipped(&mut tx, plan.id, start_day, deadline, message).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn finish_due(db: &mut PgConnection, boot: bool, now: DateTime<Utc>) -> Result<(), ApiError> {
    type Due = (
        i64,
        i64,
        DateTime<Utc>,
        Option<DateTime<Utc>>,
        Option<DateTime<Utc>>,
    );
    let stale = now - TimeDelta::seconds(HEARTBEAT_SECONDS);
    let runs = sqlx::query_as::<_, Due>(
        "select r.id,s.user_id,r.deadline_at,r.live_dispatch_until,r.live_seen_at
         from local_task_schedule_runs r join local_task_schedules s on s.id=r.schedule_id
         where r.state='running' and ($2 or r.deadline_at<=$1 or r.live_dispatch_until is null
             or (r.live_seen_at is null and r.live_dispatch_until<=$1) or r.live_seen_at<=$3
             or not exists(select 1 from live_lottery_tasks l
                 where l.schedule_run_id=r.id and l.status in ('waiting','prepared','joined')))
         order by r.id",
    )
    .bind(now)
    .bind(boot)
    .bind(stale)
    .fetch_all(&mut *db)
    .await?;
    for (run, owner, deadline, dispatch, seen) in runs {
        let (state, message) = if boot {
            ("interrupted", "程序已重启，本时段不自动恢复")
        } else if seen.is_none() && dispatch.is_some_and(|time| time <= now) {
            ("skipped", "桌面未接收直播计划，本时段已跳过")
        } else if deadline <= now {
            ("completed", "已到定时结束时间")
        } else if seen.is_some_and(|time| time <= stale) {
            ("interrupted", "桌面连接已中断，本时段已停止")
        } else {
            ("completed", "本时段任务已结束")
        };
        finish(db, owner, run, state, message, now).await?;
        if state == "completed"
            && let Some(seen) = seen.filter(|time| *time > stale)
        {
            sqlx::query(
                "update local_task_schedule_runs set live_cleanup_until=$2
                where id=$1 and live_wait_for_worker_stop and live_session_hash is not null",
            )
            .bind(run)
            .bind(seen + TimeDelta::seconds(HEARTBEAT_SECONDS))
            .execute(&mut *db)
            .await?;
        }
    }
    Ok(())
}

pub(super) async fn close(
    db: &mut PgConnection,
    owner: i64,
    schedule: i64,
    message: &str,
    now: DateTime<Utc>,
) -> Result<Option<i64>, ApiError> {
    let run = sqlx::query_scalar(
        "select id from local_task_schedule_runs where schedule_id=$1 and state='running'",
    )
    .bind(schedule)
    .fetch_optional(&mut *db)
    .await?;
    if let Some(run) = run {
        finish(db, owner, run, "completed", message, now).await?;
    }
    Ok(run)
}

pub(super) async fn finish(
    db: &mut PgConnection,
    owner: i64,
    run: i64,
    state: &str,
    message: &str,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    task_stop::stop_at(db, owner, Scope::Schedule(run), now).await?;
    let result = sqlx::query(
        "update local_task_schedule_runs set state=$2,message=$3 where id=$1 and state='running'",
    )
    .bind(run)
    .bind(state)
    .bind(message)
    .execute(&mut *db)
    .await?;
    if result.rows_affected() != 0 {
        notices::queue_finished(db, owner, run, state, message, now).await?;
    }
    Ok(())
}

pub(super) async fn start(
    db: &mut PgConnection,
    plan: &Plan,
    username: &str,
    run_day: NaiveDate,
    now: DateTime<Utc>,
    deadline: DateTime<Utc>,
) -> Result<(), ApiError> {
    let template = plan.template(db, username).await?;
    let mut notice = NoticePlan::new(
        plan,
        template
            .as_ref()
            .map(|template| template.name.as_str())
            .unwrap_or("-"),
    );
    let Some(template) = template else {
        return skip(db, plan, run_day, deadline, now, &notice, "任务模板不存在").await;
    };
    let Some(kind) = template.kind() else {
        return skip(
            db,
            plan,
            run_day,
            deadline,
            now,
            &notice,
            "定时任务只支持福袋或红包模板",
        )
        .await;
    };
    if let Err(reason) = template.validate(kind, true) {
        return skip(db, plan, run_day, deadline, now, &notice, reason).await;
    }
    if plan.browser_groups.is_empty() {
        return skip(
            db,
            plan,
            run_day,
            deadline,
            now,
            &notice,
            "直播定时任务需要本机账号分组",
        )
        .await;
    }
    let groups=sqlx::query_as::<_,(String,bool)>(
        "select g.name,exists(select 1 from browser_windows b where b.user_id=g.user_id and b.group_id=g.id)
         from unnest($2::bigint[]) with ordinality as selected(id,position)
         join browser_groups g on g.user_id=$1 and g.id=selected.id order by selected.position",
    ).bind(plan.owner).bind(&plan.browser_groups).fetch_all(&mut *db).await?;
    if groups.len() != plan.browser_groups.len() {
        return skip(
            db,
            plan,
            run_day,
            deadline,
            now,
            &notice,
            "存在不可用的账号分组，请重新选择",
        )
        .await;
    }
    notice.groups = groups
        .into_iter()
        .filter_map(|(name, has_windows)| has_windows.then_some(name))
        .collect();
    if notice.groups.is_empty() {
        return skip(
            db,
            plan,
            run_day,
            deadline,
            now,
            &notice,
            "所选分组没有账号窗口",
        )
        .await;
    }
    let windows = sqlx::query_as::<_, (i64, String, bool)>(
        "select b.id,b.name,not exists(select 1 from live_lottery_tasks l where l.user_id=b.user_id
             and l.window_id=b.id and l.status in ('waiting','prepared','joined'))
         from unnest($2::bigint[]) with ordinality as selected(id,position)
         join browser_windows b on b.user_id=$1 and b.group_id=selected.id
         order by selected.position,b.id for key share of b",
    )
    .bind(plan.owner)
    .bind(&plan.browser_groups)
    .fetch_all(&mut *db)
    .await?;
    let selected: Vec<_> = windows
        .into_iter()
        .filter_map(|(id, name, available)| {
            if !available {
                notice.unavailable += 1;
                return None;
            }
            Some(Window {
                id,
                name,
                template: None,
            })
        })
        .collect();
    if selected.is_empty() {
        return skip(
            db,
            plan,
            run_day,
            deadline,
            now,
            &notice,
            "所选分组当前没有可运行的账号窗口",
        )
        .await;
    }
    notice.window_count = selected.len() as i64;
    let id=sqlx::query_scalar(
        "insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message,live_dispatch_until,live_notify_plan)
         values($1,$2,$3,'running','等待桌面接收直播计划',$4,$5) returning id",
    ).bind(plan.id).bind(run_day).bind(deadline).bind(now+TimeDelta::seconds(DISPATCH_SECONDS))
      .bind(sqlx::types::Json(notice)).fetch_one(&mut *db).await?;
    task_creation::insert_scheduled(
        db,
        plan.owner,
        username,
        &selected,
        &template,
        now,
        ScheduleRun { id, deadline },
    )
    .await?;
    Ok(())
}

async fn skip(
    db: &mut PgConnection,
    plan: &Plan,
    run_day: NaiveDate,
    deadline: DateTime<Utc>,
    now: DateTime<Utc>,
    notice: &NoticePlan,
    reason: &str,
) -> Result<(), ApiError> {
    let run = write_skipped(db, plan.id, run_day, deadline, reason).await?;
    notices::queue_started(db, plan.owner, run, notice, now, reason).await?;
    Ok(())
}

pub(super) async fn write_skipped(
    db: &mut PgConnection,
    schedule: i64,
    run_day: NaiveDate,
    deadline: DateTime<Utc>,
    reason: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message)
         values($1,$2,$3,'skipped',$4) returning id",
    )
    .bind(schedule)
    .bind(run_day)
    .bind(deadline)
    .bind(reason)
    .fetch_one(db)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_overnight_window_keeps_its_original_start_day() {
        let now = "2026-12-01T16:30:00Z".parse().unwrap();
        let (start, end) = bounds(now, 1380, 75);
        assert_eq!(
            start,
            "2026-12-01T15:00:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert_eq!(
            end,
            "2026-12-01T17:15:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert_ne!(day(start), day(end));
        let (_, shortened) = bounds_for_day(day(start), 1380, 15);
        assert_eq!(
            shortened,
            "2026-12-01T16:15:00Z".parse::<DateTime<Utc>>().unwrap()
        );
        assert!(shortened < now);
    }
}
