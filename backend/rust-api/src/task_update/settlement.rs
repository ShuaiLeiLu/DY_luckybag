use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, types::Json};

use crate::feishu;
use crate::notifications::{STORE_KEY, webhook};
use crate::numbers::truthy;
use crate::reply::ApiError;
use crate::room_criteria::optional;
use crate::task_progress::after;
use crate::task_runtime::Task;

use super::{Event, Receipt, Update, conflict, digest, valid_text};

static GIFT_PRICES: LazyLock<HashMap<String, i64>> =
    LazyLock::new(|| serde_json::from_str(crate::db::GIFT_PRICES).expect("embedded gift prices"));

pub(super) struct Prize {
    kind: &'static str,
    name: String,
    quantity: i64,
    gift_unit: Option<i64>,
}

impl Prize {
    pub(super) fn read(value: &Value) -> Option<Self> {
        let quantity = value["quantity"]
            .as_i64()
            .filter(|quantity| (0..=1_000_000_000).contains(quantity))?;
        let kind = match value["kind"].as_str()? {
            "diamond" => {
                return Some(Self {
                    kind: "diamond",
                    name: "钻石".into(),
                    quantity,
                    gift_unit: None,
                });
            }
            "item" if quantity > 0 => "item",
            "gift" if quantity > 0 => "gift",
            _ => return None,
        };
        let name = value["name"].as_str()?.trim();
        if name.is_empty() || !valid_text(name, 160) {
            return None;
        }
        let gift_unit = (kind == "gift")
            .then(|| GIFT_PRICES.get(name).copied())
            .flatten();
        Some(Self {
            kind,
            name: name.into(),
            quantity,
            gift_unit,
        })
    }

    fn valid_for(&self, kind: &str) -> bool {
        self.kind == "diamond"
            || matches!((self.kind, kind), ("item", "lottery") | ("gift", "redBag"))
    }
}

pub(super) async fn stored_receipt(
    db: &mut PgConnection,
    owner: i64,
    task: &Task,
    request: &Update<'_>,
) -> Result<bool, ApiError> {
    let Some(hash) = request.receipt.hash else {
        return Ok(false);
    };
    if request.event == Event::Joined && task.status != "joined" {
        return Ok(false);
    }
    Ok(sqlx::query_scalar(
        "select exists(select 1 from live_lottery_attempts where user_id=$1 and window_id=$2 and task_id=$3
         and activity_id=$4 and status=$5 and task_type=$7
         and case when $5='joined' then joined_receipt_hash else settled_receipt_hash end=$6)",
    ).bind(owner).bind(task.window).bind(task.id).bind(request.activity).bind(request.status)
     .bind(hash.as_slice()).bind(task.receipt_kind()).fetch_one(db).await?)
}

pub(super) async fn apply(
    db: &mut PgConnection,
    owner: i64,
    task: &mut Task,
    request: &Update<'_>,
    now: DateTime<Utc>,
) -> Result<Option<WinNotice>, ApiError> {
    let ended_rest = task.filling()
        && !task.finishes_assigned_rest()
        && task
            .progress
            .as_ref()
            .and_then(|progress| progress.resume_at)
            .is_some_and(|resume| now >= resume);
    let (status, message, prize) =
        if ended_rest && matches!(request.event, Event::Won | Event::Lost) {
            ("unconfirmed", "临时模板时段已结束", None)
        } else {
            (request.status, request.message, request.prize.as_ref())
        };
    let joined = if let Some(observed) = request.observed {
        verify_join(db, task, request, observed, now).await?;
        observed
    } else {
        now
    };
    let allowed = if status == "failed" {
        task.status == "waiting" && task.revision_matches(request.input)
    } else {
        let activity_matches =
            task.progress.is_none() || task.activity.as_deref() == Some(request.activity);
        activity_matches
            && (!ended_rest || status == "unconfirmed")
            && match status {
                "joined" => {
                    task.status == "prepared"
                        && task.end.is_some_and(|end| joined.timestamp() < end)
                }
                "lost" | "won" => {
                    task.status == "joined" && task.end.is_some_and(|end| now.timestamp() >= end)
                }
                "unconfirmed" => matches!(task.status.as_str(), "prepared" | "joined"),
                _ => false,
            }
    };
    if !allowed
        || !task.phase_matches(request.input)
        || prize.is_some_and(|prize| !prize.valid_for(task.receipt_kind()))
    {
        return Err(conflict());
    }

    task.status = status.into();
    task.message = message.into();
    if status == "failed" {
        if task.filling() {
            task.status = "waiting".into();
            task.progress
                .as_mut()
                .and_then(|progress| progress.fill.as_mut())
                .expect("active temporary template")
                .blocked_at = Some(now);
            return Ok(None);
        }
        task.pending.clear();
    }
    if status == "joined" {
        task.joined = Some(joined);
    }
    save_attempt(db, task, now, prize, &request.receipt).await?;
    let notice = if status == "won" {
        record_win(db, owner, task, now, prize, request.receipt.source).await?
    } else {
        None
    };
    if task.progress.is_none() {
        return Ok(notice);
    }
    match status {
        "joined" => task.progress.as_mut().unwrap().confirm(&task.kind),
        "won" | "lost" => {
            let wait = wait_millis(task.response_config()?);
            let progress = task.progress.as_mut().unwrap();
            progress.settle(&task.kind, status);
            progress.join_limit_after_next = false;
            if let Some(assignment) = &mut task.assignment {
                assignment.settled = true;
            }
            task.release();
            if wait > 0 {
                let mut until = after(now, wait);
                if let Some(deadline) = task.deadline {
                    until = until.min(deadline);
                }
                if task.filling() && !task.finishes_assigned_rest() {
                    until = until.min(
                        task.progress
                            .as_ref()
                            .and_then(|progress| progress.resume_at)
                            .unwrap(),
                    );
                }
                task.progress.as_mut().unwrap().after_draw_until = Some(until);
            } else {
                task.advance(now)?;
            }
        }
        "unconfirmed" => {
            task.assignment = None;
            task.progress.as_mut().unwrap().settle(&task.kind, status);
            task.release();
            task.advance(now)?;
        }
        _ => {}
    }
    Ok(notice)
}

fn wait_millis(config: &Value) -> i64 {
    if !truthy(&config["afterDrawWaitDuration"]["enabled"]) {
        return 0;
    }
    const MAX: f64 = (i64::MAX / 1_000_000_000) as f64;
    let seconds = |field, default| {
        optional(&config[field]["value"])
            .filter(|seconds| *seconds > 0.0 && *seconds <= MAX)
            .unwrap_or(default)
    };
    let min = seconds("afterDrawWaitMinDuration", 5.0);
    let max = seconds("afterDrawWaitMaxDuration", 10.0);
    let random = (getrandom::u64().unwrap_or_default() >> 11) as f64 / (1u64 << 53) as f64;
    ((min + (random * (max - min + 1.0)).floor()).min(MAX) * 1000.0) as i64
}

async fn verify_join(
    db: &mut PgConnection,
    task: &Task,
    request: &Update<'_>,
    observed: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    if task.status != "prepared"
        || !task.receipt_matches(request.input)
        || observed > now
        || task.end.is_none_or(|end| observed.timestamp() >= end)
    {
        return Err(conflict());
    }
    let prepared: DateTime<Utc> = sqlx::query_scalar(
        "select updated_at from live_lottery_attempts where task_id=$1 and activity_id=$2 and task_type=$3 and status='prepared'",
    ).bind(task.id).bind(&task.activity).bind(task.receipt_kind()).fetch_optional(db).await?.ok_or_else(conflict)?;
    if observed.timestamp_millis() < prepared.timestamp_millis() {
        return Err(conflict());
    }
    Ok(())
}

pub(super) async fn abandon(
    db: &mut PgConnection,
    task: &mut Task,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    task.status = "unconfirmed".into();
    save_attempt(db, task, now, None, &Receipt::default()).await?;
    if let Some(progress) = &mut task.progress {
        progress.settle(&task.kind, "unconfirmed");
    }
    Ok(())
}

pub(super) async fn save_attempt(
    db: &mut PgConnection,
    task: &Task,
    now: DateTime<Utc>,
    prize: Option<&Prize>,
    receipt: &Receipt,
) -> Result<(), ApiError> {
    let Some(activity) = &task.activity else {
        return Ok(());
    };
    let rows = sqlx::query(
        "update live_lottery_attempts set status=$3,joined_at=$4,updated_at=$5,
         prize_kind=coalesce($6,prize_kind),prize_quantity=coalesce($7,prize_quantity),gift_unit_diamond=coalesce($8,gift_unit_diamond),
         joined_receipt_hash=case when $3='joined' then $10 else joined_receipt_hash end,
         settled_receipt_hash=case when $3 in ('won','lost','unconfirmed') then $10 else settled_receipt_hash end,
         joined_receipt_source=case when $3='joined' then $11 else joined_receipt_source end,
         settled_receipt_source=case when $3 in ('won','lost','unconfirmed') then $11 else settled_receipt_source end,
         joined_platform_receipt_hash=case when $3='joined' then $12 else joined_platform_receipt_hash end,
         settled_platform_receipt_hash=case when $3 in ('won','lost','unconfirmed') then $12 else settled_platform_receipt_hash end
         where task_id=$1 and activity_id=$2 and task_type=$9",
    ).bind(task.id).bind(activity).bind(&task.status).bind(task.joined).bind(now)
     .bind(prize.map(|prize| prize.kind)).bind(prize.map(|prize| prize.quantity)).bind(prize.and_then(|prize| prize.gift_unit))
     .bind(task.receipt_kind()).bind(receipt.hash.as_ref().map(<[u8; 32]>::as_slice)).bind(receipt.source)
     .bind(receipt.platform.as_ref().map(<[u8; 32]>::as_slice)).execute(db).await?.rows_affected();
    if rows == 1 {
        Ok(())
    } else {
        Err(ApiError::unavailable())
    }
}

pub(super) struct WinNotice {
    red_bag: bool,
    window: i64,
    name: String,
    award: Option<(String, i64)>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryRecord<'a> {
    kind: &'static str,
    occurred_at: String,
    group: &'a str,
    item: &'a str,
    quantity: i64,
    legacy_details: Value,
}

async fn record_win(
    db: &mut PgConnection,
    owner: i64,
    task: &Task,
    now: DateTime<Utc>,
    prize: Option<&Prize>,
    receipt_source: &str,
) -> Result<Option<WinNotice>, ApiError> {
    let (Some(activity), Some(web)) = (&task.activity, &task.web) else {
        return Err(ApiError::unavailable());
    };
    let kind = task.receipt_kind();
    let (name, group): (String, String) = sqlx::query_as(
        "select coalesce(window_name,''),coalesce(group_name,'') from live_lottery_attempts where user_id=$1
         and task_id=$2 and activity_id=$3 and task_type=$4",
    ).bind(owner).bind(task.id).bind(activity).bind(kind).fetch_optional(&mut *db).await?.unwrap_or_default();
    let red_bag = kind == "redBag";
    let notice = WinNotice {
        red_bag,
        window: task.window,
        name: name.clone(),
        award: prize.map(|prize| (prize.name.clone(), prize.quantity)),
    };
    if !red_bag && receipt_source == "platform" && prize.is_none() {
        return Ok(Some(notice));
    }
    let (source, prefix) = if red_bag {
        ("liveRedBag", "live-red-bag")
    } else {
        ("liveLottery", "live-lottery")
    };
    let key = format!("{prefix}:{}:{activity}", task.window);
    let mut details = json!({"source":source,"task_type":kind,"task_id":task.id,"window_id":task.window,
        "detail_key":key,"activity_id":activity,"web_rid":web,"room_id":task.room,"win_time":now.timestamp_millis()});
    if !name.is_empty() {
        details["window_name"] = json!(name);
    }
    if !group.is_empty() {
        details["group_name"] = json!(group);
    }
    let (item, quantity) = prize
        .map(|prize| (prize.name.as_str(), prize.quantity))
        .unwrap_or(if red_bag {
            ("红包中奖", 0)
        } else {
            ("未知物品", 1)
        });
    if !red_bag || prize.is_some() {
        details["prize_name"] = json!(item);
        details["prize_count"] = json!(quantity);
    }
    if let Some(prize) = prize {
        details["prize_kind"] = json!(prize.kind);
        if let Some(unit) = prize.gift_unit {
            details["gift_unit_diamond"] = json!(unit);
            details["diamond_equivalent"] = json!(unit * quantity);
        }
    }
    let occurred =
        DateTime::from_timestamp_micros(now.timestamp_micros()).expect("current microsecond");
    let record = HistoryRecord {
        kind: "winning",
        occurred_at: occurred.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        group: &group,
        item,
        quantity,
        legacy_details: details,
    };
    let fingerprint = digest(&record);
    let inserted = sqlx::query(
        "insert into local_history(user_id,kind,fingerprint,occurred_at,group_name,item,quantity,legacy_details)
         select $1,'winning',$2,$3,$4,$5,$6,$7 where not exists (
            select 1 from local_history where user_id=$1 and kind='winning'
            and jsonb_typeof(legacy_details->'detail_key')='string' and md5(legacy_details->>'detail_key')=md5($8)
            and (legacy_details->>'detail_key') collate \"C\"=$8
         ) on conflict(user_id,kind,fingerprint) do nothing",
    ).bind(owner).bind(fingerprint.as_slice()).bind(occurred).bind(&group).bind(item).bind(quantity)
     .bind(Json(record.legacy_details)).bind(key).execute(db).await?.rows_affected();
    Ok((inserted == 1).then_some(notice))
}

pub(super) async fn notify_win(pool: &PgPool, username: &str, notice: WinNotice) {
    let operation = async {
        let settings: Option<Value> = sqlx::query_scalar(
            "select value from json_store where username=$1 and store_key=$2 and value->$3::text='true'::jsonb",
        ).bind(username).bind(STORE_KEY).bind(if notice.red_bag { "notifyRedBagWin" } else { "notifyLotteryWin" })
         .fetch_optional(pool).await?;
        if let Some(settings) = settings
            && let Some(address) =
                webhook(&settings["feishuWebhook"]).filter(|address| !address.is_empty())
        {
            let activity = if notice.red_bag { "红包" } else { "福袋" };
            let window = if notice.name.is_empty() {
                format!("窗口编号 {}", notice.window)
            } else {
                format!(
                    "{}（编号 {}）",
                    feishu::literal(&notice.name),
                    notice.window
                )
            };
            let (name, count) = notice.award.unwrap_or_else(|| ("未知奖品".into(), 0));
            let text = format!(
                "{activity}中奖通知\n窗口：{window}\n奖品：{} × {count}",
                feishu::literal(&name)
            );
            if !feishu::post(address, &text).await {
                tracing::warn!(window = notice.window, "Feishu win notice failed");
            }
        }
        Ok::<_, sqlx::Error>(())
    };
    if !matches!(
        tokio::time::timeout(std::time::Duration::from_secs(5), operation).await,
        Ok(Ok(()))
    ) {
        tracing::warn!(
            window = notice.window,
            "Feishu win notice could not be processed"
        );
    }
}
