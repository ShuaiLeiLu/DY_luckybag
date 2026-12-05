mod matching;

use axum::http::StatusCode;
use chrono::Utc;
use serde_json::{Value, json};
use sqlx::{Acquire, PgConnection, types::Json};

use crate::account::Session;
use crate::browser::positive_id;
use crate::collection::requested_rooms;
use crate::numbers::{js_number_with_infinity, truthy};
use crate::reply::{ApiError, ApiResult, Reply};
use crate::room_criteria::{self, Criteria};
use crate::task_progress::{Progress, read_progress};
use crate::task_runtime::{self, Assignment, Snapshot};
use crate::{App, Fields, task_creation};

struct MatchTask {
    kind: String,
    template: i64,
    config: Value,
    progress: Option<Progress>,
    rest: Option<Snapshot>,
    assignment: Option<Assignment>,
}

struct RoomRequest<'a> {
    window: i64,
    template: i64,
    skipped: Vec<&'a str>,
    live: Option<i64>,
    tracking: bool,
}

pub(crate) async fn assign(app: &App, user: &Session, input: Fields) -> ApiResult {
    let get = |key| input.get(key).unwrap_or(&Value::Null);
    let bad = || ApiError::bad_request("请选择账号窗口和任务模板");
    let window = positive_id(get("windowId")).ok_or_else(bad)?;
    let template = positive_id(get("templateId")).ok_or_else(bad)?;
    let skipped = requested_rooms(
        input
            .get("skippedActivityIds")
            .filter(|value| !value.is_null()),
    )
    .map_err(|_| ApiError::bad_request("跳过的活动编号无效"))?;
    let mut db = app.db.acquire().await?;
    if !sqlx::query_scalar::<_, bool>(
        "select exists(select 1 from browser_windows where id=$1 and user_id=$2)",
    )
    .bind(window)
    .bind(user.id)
    .fetch_one(&mut *db)
    .await?
    {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "账号窗口不存在"));
    }
    let live = input
        .get("liveTaskId")
        .filter(|value| !value.is_null())
        .map(|value| positive_id(value).ok_or_else(|| ApiError::bad_request("直播任务编号无效")))
        .transpose()?;
    let tracking = live.is_some() && get("trackAssignment") == true;
    let request = RoomRequest {
        window,
        template,
        skipped,
        live,
        tracking,
    };
    if tracking {
        let mut tx = db.begin().await?;
        let reply = assign_room(&mut tx, user, &input, request).await?;
        tx.commit().await?;
        return Ok(reply);
    }
    assign_room(&mut db, user, &input, request).await
}

async fn assign_room(
    db: &mut PgConnection,
    user: &Session,
    input: &Fields,
    request: RoomRequest<'_>,
) -> ApiResult {
    let RoomRequest {
        window,
        template,
        skipped,
        live,
        tracking,
    } = request;
    let get = |key| input.get(key).unwrap_or(&Value::Null);
    if tracking {
        sqlx::query(
            "select pg_advisory_xact_lock(hashtextextended('live-lottery-assign:'||$1::bigint::text,0))",
        )
        .bind(user.id)
        .execute(&mut *db)
        .await?;
    }
    let mut previous_match_message = None;
    let (config, scope) = if let Some(task) = live {
        let task = read_task(db, user.id, window, task, tracking)
            .await?
            .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "直播任务已停止或状态已变化"))?;
        let now = Utc::now();
        let progress = task.progress.as_ref();
        let rest_time = progress.and_then(|progress| progress.resume_at);
        let fill = progress.and_then(|progress| progress.fill.as_ref());
        let filling = rest_time.is_some() && fill.is_some();
        let phase = get("phase").as_str().unwrap_or_default();
        let requested_kind = get("taskType").as_str().unwrap_or_default();
        let correct_phase = if filling {
            phase == "rest" && fill.is_some_and(|fill| fill.task_type == requested_kind)
        } else {
            matches!(phase, "" | "main")
                && (requested_kind.is_empty() || requested_kind == task.kind)
        };
        let revision = progress.map_or(0, |progress| progress.template_revision);
        let revision_matches = if revision != 0 {
            positive_id(get("templateRevision")) == Some(revision)
        } else {
            get("templateRevision").is_null()
        };
        if progress
            .and_then(|progress| progress.after_draw_until)
            .is_some_and(|at| at > now)
            || task.assignment.is_some_and(|assignment| {
                assignment.accepted && assignment.end_time > now.timestamp()
            })
            || task.template != template
            || !correct_phase
            || !revision_matches
            || rest_time
                .is_some_and(|end| fill.is_none_or(|fill| fill.blocked_at.is_some()) || end <= now)
        {
            return Ok(Reply::data(
                json!({"requestId":window.to_string(),"status":"NO_MATCH"}),
            ));
        }
        if !task.config.is_object() {
            return Err(ApiError::bad_request("任务模板数据无效"));
        }
        let chosen = if filling && let Some(rest) = task.rest {
            if !rest.config.is_object() {
                return Err(ApiError::bad_request("临时模板数据无效"));
            }
            rest.config
        } else {
            task.config
        };
        let mut scope = progress
            .filter(|_| room_criteria::kind(&chosen) == Some("lottery"))
            .map(|progress| progress.lottery_scope(&chosen, filling));
        if scope == Some("all") && get("fansClubLottery") != true {
            scope = Some("freeOnly");
        }
        previous_match_message = task.progress.map(|progress| progress.match_message);
        (chosen, scope)
    } else {
        let template = task_creation::read_template(db, &user.username, template, "")
            .await?
            .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "任务模板不存在"))?;
        if !template.config.is_object() {
            return Err(ApiError::bad_request("任务模板数据无效"));
        }
        (template.config, None)
    };
    let mut output =
        json!({"requestId":window.to_string(),"status":"NO_MATCH","autoPauseLive":false});
    let criteria = Criteria::read(&config, scope);
    let error = match &criteria {
        None => Some("本机暂不能判定该模板的首轮筛选条件"),
        Some(criteria)
            if live.is_some()
                && criteria.club() == Some(true)
                && get("fansClubLottery") != true =>
        {
            Some("粉丝团福袋自动参与需要新版桌面程序")
        }
        _ => None,
    };
    if let Some(error) = error {
        output["status"] = json!("ERROR");
        output["message"] = json!(error);
        output["retryable"] = json!(false);
        return Ok(Reply::data(output));
    }
    let criteria = criteria.expect("validated room criteria");
    let now = Utc::now();
    let mut rooms = matching::read(db, user.id, now.timestamp(), &criteria).await?;
    let skipped: std::collections::HashSet<_> = skipped.into_iter().collect();
    rooms.retain(|room| !skipped.contains(room.id.as_str()));
    if live.is_some() {
        rooms.retain(|room| {
            room.internal.is_some()
                && (criteria.kind != "redBag"
                    || (room.category.is_some()
                        && (get("redBagSpend") == true
                            || !matches!(
                                room.subtype(),
                                Some("heart_diamond" | "popular_gift" | "fansclub_gift")
                            ))))
        });
        matching::filter_used(db, &mut rooms, user.id, window, now.timestamp(), &criteria).await?;
    }
    let outcome = matching::select(&criteria, &rooms, now.timestamp());
    match outcome {
        matching::Outcome::Missing(message) => {
            output["message"] = json!(message);
            if live.is_some()
                && sqlx::query_scalar::<_, bool>(
                    "select value->'closeBrowserWhenNoMatch' is not distinct from 'true'::jsonb
                     from diagnostics where username=$1",
                )
                .bind(&user.username)
                .fetch_optional(&mut *db)
                .await?
                .unwrap_or_default()
            {
                output["closeBrowserWhenNoMatch"] = json!(true);
            }
            if let Some(task) = live.filter(|_| {
                tracking
                    && previous_match_message
                        .as_deref()
                        .is_some_and(|old| old != message)
            }) {
                sqlx::query("update live_lottery_tasks set progress=jsonb_set(progress,'{matchMessage}',to_jsonb($2::text))
                             where id=$1 and progress->>'matchMessage' is distinct from $2")
                     .bind(task).bind(message).execute(&mut *db).await?;
            }
        }
        matching::Outcome::Matched(room, adjusted) => {
            output["status"] = json!(if adjusted {
                "ADJUSTED_MATCH"
            } else {
                "STRICT_MATCH"
            });
            output["room"] = room
                .json(criteria.kind)
                .map_err(|_| ApiError::unavailable())?;
            add_settings(
                &mut output,
                &config,
                db,
                &user.username,
                &criteria,
                room.category,
            )
            .await?;
            if let Some(task) = live.filter(|_| tracking) {
                let mut bytes = [0_u8; 16];
                getrandom::fill(&mut bytes).map_err(|_| ApiError::unavailable())?;
                let key = bytes
                    .iter()
                    .fold(String::with_capacity(32), |mut key, byte| {
                        use std::fmt::Write;
                        write!(&mut key, "{byte:02x}").expect("writing to a string");
                        key
                    });
                let assignment = json!({"key":key,"activityId":room.id,"webRid":room.web,
                    "roomId":room.internal,"endTime":room.end});
                sqlx::query("update live_lottery_tasks set match_assignment=$2 where id=$1")
                    .bind(task)
                    .bind(assignment)
                    .execute(&mut *db)
                    .await?;
                output["assignmentKey"] = json!(key);
            }
        }
    }
    Ok(Reply::data(output))
}

async fn read_task(
    db: &mut PgConnection,
    owner: i64,
    window: i64,
    id: i64,
    track: bool,
) -> Result<Option<MatchTask>, sqlx::Error> {
    if track {
        return Ok(task_runtime::lock(db, owner, id)
            .await?
            .filter(|task| {
                task.window == window && task.status == "waiting" && !task.ended_at(Utc::now())
            })
            .and_then(|task| {
                Some(MatchTask {
                    kind: task.kind,
                    template: task.template,
                    config: task.config?,
                    progress: task.progress,
                    rest: task.active_rest.or(task.rest),
                    assignment: task.assignment,
                })
            }));
    }
    type Untracked = (
        String,
        i64,
        Value,
        Option<Value>,
        Option<Json<Option<Snapshot>>>,
        Option<Json<Option<Snapshot>>>,
    );
    let row = sqlx::query_as::<_, Untracked>(
        "select task_type,template_id,config,progress,rest_template,active_rest_template
         from live_lottery_tasks where user_id=$1 and window_id=$2 and id=$3 and status='waiting'
           and config is not null and (schedule_deadline is null or schedule_deadline>statement_timestamp())"
    )
        .bind(owner)
        .bind(window)
        .bind(id)
        .fetch_optional(db)
        .await?;
    row.map(|(kind, template, config, progress, rest, active)| {
        Ok(MatchTask {
            kind,
            template,
            config,
            progress: read_progress(&mut progress.unwrap_or_default())?,
            rest: active
                .and_then(|json| json.0)
                .or_else(|| rest.and_then(|json| json.0)),
            assignment: None,
        })
    })
    .transpose()
}

async fn add_settings(
    output: &mut Value,
    config: &Value,
    db: &mut PgConnection,
    username: &str,
    criteria: &Criteria,
    category: Option<f64>,
) -> Result<(), sqlx::Error> {
    const MAX_SECS: i64 = i64::MAX / 1_000_000_000;
    let read_seconds = |value: &Value| {
        value
            .as_i64()
            .or_else(|| value.as_str()?.parse::<i64>().ok())
    };
    let timing = |enabled: &str, min: &str, max: &str| {
        if !truthy(&config[enabled]["enabled"]) {
            return None;
        }
        let bound = |key: &str| {
            read_seconds(&config[key]["value"]).filter(|&number| (0..=MAX_SECS).contains(&number))
        };
        Some(match (bound(min), bound(max)) {
            (Some(minimum), Some(maximum)) => json!({"minimum":minimum,"maximum":maximum}),
            _ => json!({"minimum":-1,"maximum":-1}),
        })
    };
    if let Some(wait) = timing(
        "beforeJoinWait",
        "beforeJoinWaitMinSeconds",
        "beforeJoinWaitMaxSeconds",
    ) {
        output["beforeJoinWait"] = wait;
    }
    let (load, find, balance) = if criteria.kind == "lottery" {
        output["lotteryScope"] = json!(match criteria.club() {
            Some(true) => "fansClubOnly",
            Some(false) => "freeOnly",
            None => "all",
        });
        if let Some(wait) = timing(
            "preciseSecondJoin",
            "preciseMinSecondJoin",
            "preciseMaxSecondJoin",
        ) {
            output["preciseSecondJoin"] = wait;
        }
        let settings = &config["secondInspect"];
        if truthy(&settings["enabled"]) {
            let kind = if category == Some(8.0) {
                "paid"
            } else {
                "free"
            };
            let minimum = room_criteria::optional(&settings[kind])
                .filter(|minimum| *minimum > 0.)
                .or_else(|| room_criteria::optional(&settings["value"]))
                .unwrap_or_default()
                .max(0.);
            output["secondInspectMinimum"] = json!(minimum);
        }
        (
            "lotteryRoomLoadTimeoutSeconds",
            "lotteryFindTimeoutSeconds",
            "insufficientBalanceAction",
        )
    } else {
        let setting = &config["redBagGrabFirst"];
        if truthy(&setting["enabled"])
            && let Some(max) = setting
                .get("value")
                .and_then(js_number_with_infinity)
                .map(|max| {
                    if max == f64::NEG_INFINITY {
                        -f64::MAX
                    } else {
                        max
                    }
                })
                .filter(|max| max.is_finite())
        {
            output["redBagPanelMaxRemaining"] = json!(max);
        }
        (
            "redBagRoomLoadTimeoutSeconds",
            "redBagFindTimeoutSeconds",
            "redBagInsufficientBalanceAction",
        )
    };
    let (load_seconds, find_seconds, auto_pause, close_after_draw, disable_balance) =
        sqlx::query_as::<_, (Option<Value>, Option<Value>, bool, bool, bool)>(
            "select value->$2::text,value->$3::text,
                    value->'autoPauseLive' is distinct from 'false'::jsonb,
                    value->'closeBrowserAfterBagOpen' is not distinct from 'true'::jsonb,
                    value->$4::text is not distinct from '\"off\"'::jsonb
             from diagnostics where username=$1",
        )
        .bind(username)
        .bind(load)
        .bind(find)
        .bind(balance)
        .fetch_optional(db)
        .await?
        .unwrap_or((None, None, true, false, false));
    for (item, target) in [
        (load_seconds, "roomLoadTimeoutSeconds"),
        (find_seconds, find),
    ] {
        if let Some(value) = item
            .as_ref()
            .and_then(Value::as_i64)
            .filter(|value| *value > 0)
        {
            output[target] = json!(value);
        }
    }
    output["autoPauseLive"] = json!(auto_pause);
    if close_after_draw {
        output["closeBrowserAfterBagOpen"] = json!(true);
    }
    if disable_balance {
        output["disableBalanceCheck"] = json!(true);
    }
    Ok(())
}
