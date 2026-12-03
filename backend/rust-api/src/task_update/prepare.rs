use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgConnection;

use crate::account::Session;
use crate::bag_round::Plan;
use crate::browser::positive_id;
use crate::collection::{exact_count, room_id};
use crate::numbers::{choice, js_number, truthy};
use crate::reply::{ApiError, ApiResult, Reply};
use crate::room_criteria::{Criteria, optional, red_bag_subtypes};
use crate::task_runtime::{self, Task};
use crate::{App, Fields};

use super::{Update, conflict, digest, flagged, text, valid_text};

struct Preparation<'a> {
    activity: &'a str,
    web: &'a str,
    room: &'a str,
    expiry: i64,
    cost: i32,
    hash: Option<[u8; 32]>,
}

impl<'a> Preparation<'a> {
    fn read(input: &'a Fields) -> Result<Self, ApiError> {
        let invalid = || ApiError::bad_request("活动编号或房间资料无效");
        let activity = input
            .get("activityId")
            .and_then(room_id)
            .ok_or_else(invalid)?;
        let web = input.get("webRid").and_then(room_id).ok_or_else(invalid)?;
        let room = input.get("roomId").and_then(room_id).ok_or_else(invalid)?;
        let expiry = input
            .get("endTime")
            .and_then(positive_id)
            .ok_or_else(invalid)?;
        let cost = match input.get("spendDiamonds").filter(|value| !value.is_null()) {
            None => 0,
            Some(value) if positive_id(value) == Some(1) => 1,
            _ => return Err(ApiError::bad_request("活动登记只接受明确的 1 钻消耗")),
        };
        let hash = input
            .get("preparationKey")
            .filter(|value| !value.is_null())
            .map(|value| {
                if !value
                    .as_str()
                    .is_some_and(|key| !key.is_empty() && valid_text(key, 96))
                {
                    return Err(ApiError::bad_request("活动登记凭据无效"));
                }
                Ok(digest(input))
            })
            .transpose()?;
        Ok(Self {
            activity,
            web,
            room,
            expiry,
            cost,
            hash,
        })
    }
}

pub(super) async fn prepare(app: &App, user: &Session, request: &Update<'_>) -> ApiResult {
    let registration = Preparation::read(request.input)?;
    let mut tx = app.db.begin().await?;
    let mut task = task_runtime::lock(&mut tx, user.id, request.id)
        .await?
        .ok_or_else(conflict)?;
    task.validate_config()?;
    let now = Utc::now();
    if task.status == "prepared"
        && let Some(hash) = registration.hash
    {
        let same: bool = sqlx::query_scalar(
            "select exists(select 1 from live_lottery_attempts where user_id=$1 and window_id=$2 and task_id=$3
             and task_type=$4 and activity_id=$5 and status='prepared' and preparation_hash=$6)",
        ).bind(user.id).bind(task.window).bind(task.id).bind(task.receipt_kind()).bind(registration.activity)
         .bind(hash.as_slice()).fetch_one(&mut *tx).await?;
        if same {
            tx.commit().await?;
            return Ok(Reply::data(task.json()));
        }
    }
    if task.status != "waiting" || task.ended_at(now) {
        return Err(conflict());
    }
    if !task.phase_matches(request.input) || !task.revision_matches(request.input) {
        return Err(template_changed());
    }
    let key = request
        .input
        .get("assignmentKey")
        .filter(|value| !value.is_null());
    let ready = if let Some(assignment) = &task.assignment {
        if !assignment.accepted
            || assignment.settled
            || key.and_then(Value::as_str) != Some(assignment.key.as_str())
            || assignment.activity_id != registration.activity
            || assignment.web_rid != registration.web
            || assignment.room_id != registration.room
            || assignment.end_time != registration.expiry
        {
            return Err(template_changed());
        }
        if task.filling() {
            task.advance_current_fill(now)
        } else {
            task.advance_current(now) && task.phase_matches(request.input)
        }
    } else {
        if key.is_some() {
            return Err(template_changed());
        }
        task.advance(now)?
            && task.phase_matches(request.input)
            && task.revision_matches(request.input)
    };
    if !ready {
        task.save(&mut tx, user.id, now).await?;
        tx.commit().await?;
        return Err(
            ApiError::new(StatusCode::CONFLICT, "直播任务正在休息或已完成").with_data(task.json()),
        );
    }
    record(
        &mut tx,
        user.id,
        &mut task,
        request.input,
        registration,
        now,
    )
    .await?;
    task.save(&mut tx, user.id, now).await?;
    tx.commit().await?;
    Ok(Reply::data(task.json()))
}

async fn record(
    db: &mut PgConnection,
    owner: i64,
    task: &mut Task,
    input: &Fields,
    registration: Preparation<'_>,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    if registration.expiry <= now.timestamp() {
        return Err(conflict());
    }
    let kind = task.effective_kind().to_owned();
    let scope = task.scope();
    let config = task.effective_config();
    let club = kind == "lottery" && input.get("fansClubLottery") == Some(&Value::Bool(true));
    if kind == "lottery"
        && ((club && matches!(scope, None | Some("freeOnly")))
            || (!club && scope == Some("fansClubOnly")))
    {
        return Err(
            if task.progress.is_some() && Plan::read(config).scope == "all" {
                template_changed()
            } else {
                conflict()
            },
        );
    }
    if (task.batch.is_some() || task.deadline.is_some()) && Criteria::read(config, scope).is_none()
    {
        return Err(conflict());
    }
    let room_limit = js_number(choice(&config["maxAccountsPerRoom"]))
        .map_or(1, |limit| limit.round().clamp(1.0, 20.0) as i64);
    let subtype: String = sqlx::query_scalar(
        "select coalesce(red_bag->>'redBagSubType','') from collected_bag_rooms
         where user_id=$1 and kind=$6 and activity_id=$2 and web_rid=$3 and room_id=$4 and end_time=$5
         and ((kind='lottery' and lottery_type=$7) or (kind='redBag' and red_bag->>'type' in ('1','2')))",
    ).bind(owner).bind(registration.activity).bind(registration.web).bind(registration.room).bind(registration.expiry)
     .bind(&kind).bind(if club { 8f64 } else { 3f64 }).fetch_optional(&mut *db).await?.ok_or_else(conflict)?;
    let can_spend = if kind == "redBag" {
        validate_red_bag(config, input, &subtype, registration.cost)?
    } else {
        club
    };
    if registration.cost > 0 {
        if !can_spend || task.progress.is_none() {
            return Err(conflict());
        }
        let config = config.clone();
        let filling = task.filling();
        let progress = task.progress.as_mut().expect("continuous task");
        if progress.spending_limit(&config, &kind, filling).is_some() {
            return Err(conflict());
        }
        let (total, round) = progress.spend(&kind, filling);
        *total += i64::from(registration.cost);
        *round += i64::from(registration.cost);
    }
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('live-lottery-room:'||$1::bigint::text||':'||$2::text,0))")
        .bind(owner).bind(registration.web).execute(&mut *db).await?;
    let (usage, duplicate): (i64, bool) = sqlx::query_as(
        "select count(distinct window_id) filter (where window_id<>$4),
         coalesce(bool_or(window_id=$4 and activity_id=$5 and task_type=$6),false)
         from live_lottery_attempts where user_id=$1 and web_rid=$2 and end_time>$3",
    )
    .bind(owner)
    .bind(registration.web)
    .bind(now.timestamp())
    .bind(task.window)
    .bind(registration.activity)
    .bind(&kind)
    .fetch_one(&mut *db)
    .await?;
    if duplicate {
        return Err(duplicate_activity());
    }
    if usage >= room_limit {
        return Err(flagged("直播间已达到账号数上限", "roomFull"));
    }
    let inserted = sqlx::query(
        "insert into live_lottery_attempts(task_id,user_id,window_id,task_type,activity_id,web_rid,room_id,end_time,status,
         updated_at,window_name,group_name,authorized_diamond_cost,preparation_hash)
         select $1,w.user_id,w.id,$4,$5,$6,$7,$8,'prepared',$9,w.name,g.name,$10,$11
         from browser_windows w join browser_groups g on g.id=w.group_id and g.user_id=w.user_id
         where w.user_id=$2 and w.id=$3",
    ).bind(task.id).bind(owner).bind(task.window).bind(&kind).bind(registration.activity).bind(registration.web)
     .bind(registration.room).bind(registration.expiry).bind(now).bind(registration.cost)
     .bind(registration.hash.as_ref().map(<[u8; 32]>::as_slice)).execute(db).await
     .map_err(|error| {
         if error.as_database_error().is_some_and(|error| error.is_unique_violation()) {
             duplicate_activity()
         } else {
             error.into()
         }
     })?;
    if inserted.rows_affected() != 1 {
        return Err(conflict());
    }
    task.status = "prepared".into();
    task.message.clear();
    task.activity = Some(registration.activity.into());
    task.web = Some(registration.web.into());
    task.room = Some(registration.room.into());
    task.end = Some(registration.expiry);
    task.activity_kind = Some(kind);
    Ok(())
}

fn template_changed() -> ApiError {
    flagged("直播任务的模板或阶段已改变", "templateChanged")
}

fn duplicate_activity() -> ApiError {
    flagged("此账号窗口已有该活动的执行记录", "duplicate")
}

fn validate_red_bag(
    config: &Value,
    input: &Fields,
    stored: &str,
    cost: i32,
) -> Result<bool, ApiError> {
    let requested = text(input.get("redBagSubType"));
    let panel = input.get("redBagPanel");
    let spend = matches!(stored, "heart_diamond" | "popular_gift" | "fansclub_gift");
    if requested.is_empty() {
        return if spend || panel.is_some() {
            Err(conflict())
        } else {
            Ok(false)
        };
    }
    let allowed = red_bag_subtypes(&config["redBagRange"], &config["redBagSubTypes"]);
    let reclassified = matches!(stored, "like_diamond" | "common_diamond" | "common_gift")
        && matches!(requested, "common_diamond" | "common_gift")
        && cost == 0
        && panel.is_some()
        && allowed.contains(&stored);
    if !allowed.contains(&requested)
        || (requested != stored && !reclassified)
        || panel.is_some_and(|panel| !matches_panel(config, requested, panel))
    {
        return Err(conflict());
    }
    Ok(spend)
}

fn matches_panel(config: &Value, subtype: &str, panel: &Value) -> bool {
    let Some(panel) = panel.as_object() else {
        return false;
    };
    let count = |field| match panel.get(field).filter(|value| !value.is_null()) {
        None => Some(0.0),
        Some(value) => exact_count(value).map(|count| count as f64),
    };
    let outside = |value, setting: &Value| {
        truthy(&setting["enabled"])
            && (optional(&setting["value"]).is_some_and(|min| value < min)
                || optional(&setting["max"]).is_some_and(|max| value > max))
    };
    let Some(total) = count("prizeCount") else {
        return false;
    };
    if outside(total, &config["redBagTotalDiamonds"]) {
        return false;
    }
    if matches!(subtype, "popular_gift" | "fansclub_gift") {
        return true;
    }
    let Some(copies) = count("copiesCount") else {
        return false;
    };
    let setting = &config["redBagCopiesCount"];
    if truthy(&setting["enabled"]) && optional(&setting["value"]).is_some_and(|min| copies < min) {
        return false;
    }
    total == 0.0 || copies == 0.0 || !outside(total / copies, &config["redBagSingleAverageFilter"])
}
