use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgConnection;

use crate::account::Session;
use crate::notifications::{self, AccountAlert};
use crate::observations;
use crate::reply::ApiError;
use crate::task_runtime::Task;
use crate::{App, Fields};

use super::{Event, Update, conflict, settlement};

const MUTED_STOP: &str = "账号已禁言，已停止任务并保留窗口";
const MUTED_CLOSE: &str = "账号已禁言，触发停止任务并关闭窗口";
const START_FAILURE: &str = "启动连接浏览器失败：";

pub(super) async fn apply(
    db: &mut PgConnection,
    username: &str,
    task: &mut Task,
    request: &Update<'_>,
    now: DateTime<Utc>,
) -> Result<bool, ApiError> {
    match request.event {
        Event::Assigned => {
            let current = task.status == "waiting"
                && task.phase_matches(request.input)
                && task.revision_matches(request.input);
            let assignment = task
                .assignment
                .as_mut()
                .filter(|assignment| {
                    current
                        && !assignment.settled
                        && key_matches(request.input, &assignment.key)
                        && assignment.end_time > now.timestamp()
                })
                .ok_or_else(conflict)?;
            assignment.accepted = true;
            task.message.clear();
            if let Some(progress) = &mut task.progress {
                progress.match_message.clear();
            }
        }
        Event::Next => {
            if task.status != "waiting" {
                return Err(conflict());
            }
            if let Some(assignment) = task
                .assignment
                .as_ref()
                .filter(|assignment| !assignment.settled)
            {
                if !request.message.is_empty()
                    && assignment.accepted
                    && key_matches(request.input, &assignment.key)
                {
                    task.message = request.message.into();
                }
                task.assignment = None;
            }
            task.advance(now)?;
        }
        Event::Verification | Event::MissingLottery => {
            if !task.phase_matches(request.input) || !task.revision_matches(request.input) {
                return Err(conflict());
            }
            let (setting, reason) = if request.event == Event::Verification {
                ("captchaAction", "直播间出现滑块验证")
            } else {
                ("missingLotteryAction", "直播间看不到福袋图标")
            };
            let mode = action(db, username, setting).await?;
            if task.status != "waiting" {
                if task.activity.as_deref() != Some(request.activity)
                    || !matches!(task.status.as_str(), "prepared" | "joined")
                {
                    return Err(conflict());
                }
                settlement::abandon(db, task, now).await?;
            }
            if mode == "ignore" {
                task.assignment = None;
                task.release();
                task.message = format!("{reason}，跳过当前活动并继续分房");
            } else {
                let keep = mode == "stop";
                stop(
                    task,
                    now,
                    !keep,
                    format!(
                        "{reason}，已停止任务并{}窗口",
                        if keep { "保留" } else { "关闭" }
                    ),
                );
            }
        }
        Event::InsufficientBalance => balance(db, username, task, request, now).await?,
        Event::AccountMuted => {
            if task.status == "failed" && matches!(task.message.as_str(), MUTED_STOP | MUTED_CLOSE)
            {
                task.close_browser = task.message == MUTED_CLOSE;
                return Ok(false);
            }
            if task.status != "waiting" {
                return Err(conflict());
            }
            let mode = action(db, username, "mutedAccountAction").await?;
            if mode == "ignore" {
                return Ok(false);
            }
            let keep = mode == "stop";
            stop(
                task,
                now,
                !keep,
                if keep { MUTED_STOP } else { MUTED_CLOSE }.into(),
            );
            return Ok(true);
        }
        Event::BrowserStartError => {
            let failure = format!("{START_FAILURE}{}", request.message);
            if task.status == "failed" && task.message == failure {
                task.close_browser = true;
                return Ok(false);
            }
            if task.status != "waiting"
                || !task.phase_matches(request.input)
                || !task.revision_matches(request.input)
            {
                return Err(conflict());
            }
            task.assignment = None;
            if task.deadline.is_some() {
                task.retry_seconds = (5 << (request.failures - 1).min(4)).min(60);
                task.message = format!("启动连接浏览器失败，{}秒后重试", task.retry_seconds);
            } else {
                let retry = sqlx::query_scalar::<_, bool>(
                    "select (value->'retryOnStartBrowserError') is distinct from 'false'::jsonb from diagnostics where username=$1",
                ).bind(username).fetch_optional(db).await?.unwrap_or(true);
                if retry {
                    task.retry_seconds = 3;
                    task.message = format!("开窗失败，重新排队：{}", request.message);
                } else {
                    stop(task, now, true, failure);
                }
            }
        }
        _ => unreachable!("attempt updates have a separate handler"),
    }
    Ok(false)
}

fn key_matches(input: &Fields, key: &str) -> bool {
    input.get("assignmentKey").and_then(Value::as_str) == Some(key)
}

fn stop(task: &mut Task, now: DateTime<Utc>, close: bool, message: String) {
    task.status = "failed".into();
    task.message = message;
    task.close_browser = close;
    task.active_rest = None;
    task.pending.clear();
    task.finish_rest(now);
}

async fn action(db: &mut PgConnection, username: &str, field: &str) -> Result<String, sqlx::Error> {
    Ok(sqlx::query_scalar(
        "select coalesce(value->>$2::text,'') from diagnostics where username=$1",
    )
    .bind(username)
    .bind(field)
    .fetch_optional(db)
    .await?
    .unwrap_or_default())
}

async fn balance(
    db: &mut PgConnection,
    username: &str,
    task: &mut Task,
    request: &Update<'_>,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    let kind = task.receipt_kind().to_owned();
    if task.status != "prepared"
        || task.progress.is_none()
        || !matches!(kind.as_str(), "lottery" | "redBag")
        || !task.phase_matches(request.input)
        || !task.revision_matches(request.input)
        || !task.receipt_matches(request.input)
    {
        return Err(conflict());
    }
    let red_bag = kind == "redBag";
    let (field, reason) = if red_bag {
        ("redBagInsufficientBalanceAction", "参与付费红包余额不足")
    } else {
        ("insufficientBalanceAction", "参与付费福袋余额不足")
    };
    let mode = action(db, username, field).await?;
    let updated = sqlx::query(
        "update live_lottery_attempts set status='unconfirmed',updated_at=$3 where task_id=$1 and activity_id=$2 and task_type=$4
         and status='prepared' and authorized_diamond_cost=1 and confirmed_diamond_cost=0",
    ).bind(task.id).bind(&task.activity).bind(now).bind(&kind).execute(db).await?.rows_affected();
    if updated != 1 {
        return Err(conflict());
    }
    let filling = task.filling();
    let progress = task.progress.as_mut().expect("continuous paid task");
    let (total, round) = progress.spend(&kind, filling);
    *total = (*total - 1).max(0);
    *round = (*round - 1).max(0);
    progress.settle(&kind, "unconfirmed");
    task.assignment = None;
    task.release();
    match mode.as_str() {
        "ignore" | "off" => {
            task.message = if red_bag {
                "钻石余额不足，更换红包直播间".into()
            } else {
                format!("{reason}，已按「不处理」继续任务")
            }
        }
        "stop" => stop(task, now, false, format!("{reason}，已停止任务并保留窗口")),
        _ => stop(task, now, true, format!("{reason}，触发停止任务并关闭窗口")),
    }
    Ok(())
}

pub(super) async fn alerts(
    app: &App,
    user: &Session,
    task: &Task,
    event: Event,
    applied_mute: bool,
    now: DateTime<Utc>,
) {
    let failed = task.status == "failed";
    let (tag, setting, alert, send) = match event {
        Event::Verification => ("captcha", "tagOnCaptcha", AccountAlert::Captcha, failed),
        Event::MissingLottery => (
            "missingLottery",
            "tagOnMissingLottery",
            AccountAlert::MissingLottery,
            failed,
        ),
        Event::InsufficientBalance if failed => (
            "insufficientBalance",
            "tagOnInsufficientBalance",
            AccountAlert::InsufficientBalance,
            true,
        ),
        Event::AccountMuted if applied_mute => {
            ("muted", "tagOnMutedAccount", AccountAlert::Muted, true)
        }
        _ => return,
    };
    if observations::set_tag(app, &user.username, task.window, tag, setting)
        .await
        .is_err()
    {
        tracing::warn!(
            window = task.window,
            tag,
            "failed to store account exception tag"
        );
    }
    if send {
        let (pool, owner, username, window) =
            (app.db.clone(), user.id, user.username.clone(), task.window);
        tokio::spawn(async move {
            notifications::notify_account(&pool, owner, &username, window, now, alert).await
        });
    }
}
