mod control;
mod prepare;
mod settlement;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;

use crate::account::Session;
use crate::browser::{lock_owner, positive_id};
use crate::reply::{ApiError, ApiResult, Reply};
use crate::room_criteria;
use crate::task_runtime;
use crate::{App, Fields};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Event {
    Prepared,
    Assigned,
    Next,
    Joined,
    Lost,
    Won,
    Unconfirmed,
    Failed,
    Verification,
    MissingLottery,
    InsufficientBalance,
    BrowserStartError,
    AccountMuted,
}

impl Event {
    fn read(value: &str) -> Option<Self> {
        Some(match value {
            "prepared" => Self::Prepared,
            "assigned" => Self::Assigned,
            "next" => Self::Next,
            "joined" => Self::Joined,
            "lost" => Self::Lost,
            "won" => Self::Won,
            "unconfirmed" => Self::Unconfirmed,
            "failed" => Self::Failed,
            "verification" => Self::Verification,
            "missingLottery" => Self::MissingLottery,
            "insufficientBalance" => Self::InsufficientBalance,
            "browserStartError" => Self::BrowserStartError,
            "accountMuted" => Self::AccountMuted,
            _ => return None,
        })
    }

    fn is_receipt(self) -> bool {
        matches!(
            self,
            Self::Joined | Self::Lost | Self::Won | Self::Unconfirmed
        )
    }
}

#[derive(Default)]
struct Receipt {
    source: &'static str,
    platform: Option<[u8; 32]>,
    hash: Option<[u8; 32]>,
}

pub(crate) async fn stop_attempt(
    db: &mut PgConnection,
    task: &task_runtime::Task,
    now: DateTime<Utc>,
) -> Result<(), ApiError> {
    settlement::save_attempt(db, task, now, None, &Receipt::default()).await
}

struct Update<'a> {
    input: &'a Fields,
    id: i64,
    status: &'a str,
    event: Event,
    message: &'a str,
    activity: &'a str,
    failures: i64,
    observed: Option<DateTime<Utc>>,
    receipt: Receipt,
    prize: Option<settlement::Prize>,
}

fn text(field: Option<&Value>) -> &str {
    field.and_then(Value::as_str).unwrap_or_default()
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.contains('\0') && value.chars().take(max + 1).count() <= max
}

fn digest(value: &impl Serialize) -> [u8; 32] {
    let serialized = serde_json::to_string(value).expect("serialize JSON or history");
    // Existing receipts were hashed with Go's JSON string escaping.
    let mut hash = Sha256::new();
    let mut previous = 0;
    for (offset, character) in serialized.match_indices(['&', '<', '>', '\u{2028}', '\u{2029}']) {
        hash.update(&serialized.as_bytes()[previous..offset]);
        hash.update(match character {
            "&" => b"\\u0026",
            "<" => b"\\u003c",
            ">" => b"\\u003e",
            "\u{2028}" => b"\\u2028",
            _ => b"\\u2029",
        });
        previous = offset + character.len();
    }
    hash.update(&serialized.as_bytes()[previous..]);
    hash.finalize().into()
}

fn parse_hash(value: &Value) -> Option<[u8; 32]> {
    let bytes = value.as_str()?.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut hash = [0; 32];
    for (destination, pair) in hash.iter_mut().zip(bytes.as_chunks::<2>().0) {
        *destination = (char::from(pair[0]).to_digit(16)? as u8) << 4
            | char::from(pair[1]).to_digit(16)? as u8;
    }
    Some(hash)
}

impl<'a> Update<'a> {
    fn parse(input: &'a Fields) -> Result<Self, ApiError> {
        let invalid = || ApiError::bad_request("直播任务状态无效");
        let id = input.get("id").and_then(positive_id).ok_or_else(invalid)?;
        let status = text(input.get("status"));
        let event = Event::read(status).ok_or_else(invalid)?;
        let message = text(input.get("message"));
        if !valid_text(message, 240) {
            return Err(invalid());
        }
        let mut request = Self {
            input,
            id,
            status,
            event,
            message,
            activity: text(input.get("activityId")),
            failures: 0,
            observed: None,
            receipt: Receipt::default(),
            prize: None,
        };
        if event == Event::Prepared {
            return Ok(request);
        }
        if event == Event::AccountMuted
            && input
                .get("mutedDays")
                .and_then(room_criteria::optional)
                .is_none_or(|days| days == 0.0)
        {
            return Err(ApiError::bad_request("禁言时长无效"));
        }
        if event == Event::BrowserStartError {
            request.failures = input
                .get("browserStartFailureCount")
                .and_then(positive_id)
                .filter(|_| !message.is_empty())
                .ok_or_else(|| ApiError::bad_request("浏览器启动失败报告无效"))?;
        }
        let retry = input.get("retryReceipt") == Some(&Value::Bool(true));
        if event.is_receipt() {
            request.receipt.source = match input.get("receiptSource") {
                None => "dom",
                Some(value) if value == "dom" => "dom",
                Some(value) if value == "platform" => "platform",
                _ => return Err(ApiError::bad_request("活动回执来源无效")),
            };
            request.receipt.platform = match input.get("platformReceiptHash") {
                None if request.receipt.source == "dom" => None,
                Some(value) if request.receipt.source == "platform" => Some(
                    parse_hash(value).ok_or_else(|| ApiError::bad_request("活动平台回执无效"))?,
                ),
                _ => return Err(ApiError::bad_request("活动平台回执无效")),
            };
            if retry {
                request.receipt.hash = Some(digest(input));
            }
        }
        if let Some(value) = input.get("prize").filter(|value| !value.is_null()) {
            request.prize = Some(
                settlement::Prize::read(value)
                    .filter(|_| event == Event::Won)
                    .ok_or_else(|| ApiError::bad_request("活动中奖明细无效"))?,
            );
        }
        if let Some(value) = input
            .get("joinedObservedAt")
            .filter(|value| !value.is_null())
        {
            request.observed = Some(
                positive_id(value)
                    .and_then(DateTime::from_timestamp_millis)
                    .filter(|_| event == Event::Joined && retry)
                    .ok_or_else(|| ApiError::bad_request("参与确认时间无效"))?,
            );
        }
        Ok(request)
    }
}

fn conflict() -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        "直播任务已停止、状态已变更或活动已失效",
    )
}

pub(crate) async fn update(app: &App, user: &Session, input: Fields) -> ApiResult {
    let request = Update::parse(&input)?;
    if request.event == Event::Prepared {
        return prepare::prepare(app, user, &request).await;
    }
    let mut tx = app.db.begin().await?;
    if request.event == Event::Won {
        lock_owner(&mut tx, user.id).await?;
    }
    let mut task = task_runtime::lock(&mut tx, user.id, request.id)
        .await?
        .ok_or_else(conflict)?;
    task.validate_config()?;
    let now = Utc::now();
    if settlement::stored_receipt(&mut tx, user.id, &task, &request).await? {
        tx.commit().await?;
        return Ok(Reply::data(task.json()));
    }
    if task.ended_at(now) || (request.receipt.source == "platform" && !task.receipt_matches(&input))
    {
        return Err(conflict());
    }
    let mut applied_mute = false;
    let win = match request.event {
        Event::Assigned
        | Event::Next
        | Event::Verification
        | Event::MissingLottery
        | Event::InsufficientBalance
        | Event::BrowserStartError
        | Event::AccountMuted => {
            applied_mute =
                control::apply(&mut tx, &user.username, &mut task, &request, now).await?;
            None
        }
        _ => settlement::apply(&mut tx, user.id, &mut task, &request, now).await?,
    };
    task.save(&mut tx, user.id, now).await?;
    tx.commit().await?;
    control::alerts(app, user, &task, request.event, applied_mute, now).await;
    if let Some(win) = win {
        let (pool, username) = (app.db.clone(), user.username.clone());
        tokio::spawn(async move { settlement::notify_win(&pool, &username, win).await });
    }
    Ok(Reply::data(task.json()))
}

fn flagged(message: &'static str, field: &'static str) -> ApiError {
    ApiError::new(StatusCode::CONFLICT, message).with_data(json!({ (field): true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_digest_matches_the_go_encoder_with_large_numbers_and_escaped_strings() {
        let payload: Fields =
            serde_json::from_str(r#"{"n":9007199254740993123,"a":"<&>\u2028\u2029"}"#).unwrap();
        let expected = json!("b58eaf84a8da760b29e963f9b7d0a1e47771063c7bafefd9626e4c7ad33a4aa0");
        assert_eq!(Some(digest(&payload)), parse_hash(&expected));
    }
}
