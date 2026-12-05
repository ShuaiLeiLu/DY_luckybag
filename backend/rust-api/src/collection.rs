use std::collections::HashSet;

use chrono::Utc;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::types::Json;

use crate::account::Session;
use crate::numbers::js_number;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

const UPSERT: &str = include_str!("../data/upsert_collected_rooms.sql");
const CHECK: &str = include_str!("../data/check_collected_rooms.sql");
const MINIMUM_REMAINING_SECONDS: i64 = 60;

#[derive(Serialize)]
struct Room<'a> {
    kind: &'static str,
    activity_id: &'a str,
    web_rid: &'a str,
    end_time: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    room_id: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    online_total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lucky_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lottery_type: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hit_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    lottery_metrics: Option<Fields>,
    #[serde(skip_serializing_if = "Option::is_none")]
    red_bag: Option<Fields>,
}

fn optional<'a>(fields: &'a Fields, name: &str) -> Option<&'a Value> {
    fields.get(name).filter(|value| !value.is_null())
}

pub(crate) fn room_id(value: &Value) -> Option<&str> {
    let id = if let Some(number) = value.as_number() {
        let id = number.as_str();
        if id == "0" || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        id
    } else {
        value.as_str()?
    };
    (!id.trim().is_empty() && !id.contains('\0') && id.chars().take(121).count() <= 120)
        .then_some(id)
}

pub(crate) fn exact_count(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|&number| number >= 0)
}

fn read_count(value: Option<&Value>, name: &str) -> Result<Option<i64>, ApiError> {
    value
        .map(|value| {
            exact_count(value)
                .ok_or_else(|| ApiError::bad_request(format!("{name} 必须是非负整数")))
        })
        .transpose()
}

fn read_nonnegative_number(value: &Value, name: &str) -> Result<f64, ApiError> {
    value
        .as_f64()
        .filter(|number| number.is_finite() && *number >= 0.0)
        .ok_or_else(|| ApiError::bad_request(format!("{name} 必须是非负数")))
}

fn lottery_metrics(fields: &Fields) -> Result<Option<Fields>, ApiError> {
    let mut details = Fields::new();
    if let Some(conditions) = fields.get("conditions").and_then(Value::as_str)
        && !conditions.is_empty()
        && !conditions.contains('\0')
    {
        details.insert("conditions".to_owned(), json!(conditions));
    }
    if let Some(value) = optional(fields, "lotteryName") {
        let name = value
            .as_str()
            .filter(|name| !name.contains('\0') && name.chars().take(161).count() <= 160)
            .ok_or_else(|| ApiError::bad_request("lotteryName 必须是有效的奖品名称"))?;
        if !name.is_empty() {
            details.insert("lotteryName".to_owned(), json!(name));
        }
    }
    for name in [
        "joinTotal",
        "prizeCount",
        "average",
        "lotteryType",
        "startTime",
    ] {
        if let Some(count) = read_count(optional(fields, name), name)? {
            details.insert(name.to_owned(), json!(count));
        }
    }
    Ok((!details.is_empty()).then_some(details))
}

fn red_bag_metrics(fields: &Fields) -> Result<Option<Fields>, ApiError> {
    let mut details = Fields::new();
    let kind = optional(fields, "type")
        .map(|value| match js_number(value) {
            Some(1.0) => Ok(1),
            Some(2.0) => Ok(2),
            _ => Err(ApiError::bad_request("type 必须是钻石或礼物红包类型")),
        })
        .transpose()?;
    if let Some(kind) = kind {
        details.insert("type".to_owned(), json!(kind));
    }
    if let Some(subtype) = optional(fields, "redBagSubType") {
        let expected = subtype
            .as_str()
            .and_then(crate::room_criteria::red_bag_kind);
        if expected.is_none() || expected != kind {
            return Err(ApiError::bad_request("redBagSubType 需要对应的红包类型"));
        }
        details.insert("redBagSubType".to_owned(), subtype.clone());
    }
    for (key, value) in [
        (
            "copiesCount",
            optional(fields, "copiesCount").or_else(|| optional(fields, "luckyCount")),
        ),
        ("prizeCount", optional(fields, "prizeCount")),
        ("startTime", optional(fields, "startTime")),
    ] {
        if let Some(count) = read_count(value, key)? {
            details.insert(key.to_owned(), json!(count));
        }
    }
    if let Some(value) = optional(fields, "averageDiamond").or_else(|| optional(fields, "average"))
    {
        details.insert(
            "averageDiamond".to_owned(),
            json!(read_nonnegative_number(value, "averageDiamond")?),
        );
    }
    Ok((!details.is_empty()).then_some(details))
}

fn rooms(input: &Fields, earliest_end: i64) -> Result<Vec<Room<'_>>, ApiError> {
    let mut rooms = Vec::new();
    for (list, kind, id_key) in [
        ("lotteryList", "lottery", "lotteryId"),
        ("redBagList", "redBag", "redBagId"),
    ] {
        let Some(items) = optional(input, list) else {
            continue;
        };
        let items = items
            .as_array()
            .ok_or_else(|| ApiError::bad_request(format!("{list} 必须是数组")))?;
        let invalid = || {
            ApiError::bad_request(format!(
                "{list} 中的记录需要活动 ID、房间 ID 和秒级结束时间"
            ))
        };
        let mut seen = HashSet::with_capacity(items.len());
        for item in items {
            let fields = item.as_object().ok_or_else(invalid)?;
            let activity_id = fields.get(id_key).and_then(room_id).ok_or_else(invalid)?;
            let web_rid = fields.get("webRid").and_then(room_id).ok_or_else(invalid)?;
            let end_time = fields
                .get("endTime")
                .and_then(exact_count)
                .filter(|&time| time > 0)
                .ok_or_else(invalid)?;
            if !seen.insert(activity_id) || end_time < earliest_end {
                continue;
            }
            let room_id = optional(fields, "roomId")
                .map(|value| {
                    room_id(value).ok_or_else(|| ApiError::bad_request("roomId 必须是房间 ID"))
                })
                .transpose()?;
            let online_total = read_count(optional(fields, "onlineTotal"), "onlineTotal")?;
            let mut room = Room {
                kind,
                activity_id,
                web_rid,
                end_time,
                room_id,
                online_total,
                lucky_count: None,
                lottery_type: None,
                hit_rate: None,
                lottery_metrics: None,
                red_bag: None,
            };
            if kind == "redBag" {
                room.red_bag = red_bag_metrics(fields)?;
            } else {
                room.lucky_count = read_count(optional(fields, "luckyCount"), "luckyCount")?;
                room.lottery_type = optional(fields, "type")
                    .map(|value| {
                        js_number(value)
                            .ok_or_else(|| ApiError::bad_request("type 必须是有效的福袋类型"))
                    })
                    .transpose()?;
                room.hit_rate = optional(fields, "hitRate")
                    .map(|value| read_nonnegative_number(value, "hitRate"))
                    .transpose()?;
                room.lottery_metrics = lottery_metrics(fields)?;
            }
            rooms.push(room);
        }
    }
    Ok(rooms)
}

pub(crate) async fn add(app: &App, session: &Session, input: Fields) -> ApiResult {
    let now = Utc::now().timestamp();
    let rooms = rooms(&input, now + MINIMUM_REMAINING_SECONDS)?;
    let mut tx = app.db.begin().await?;
    sqlx::query("delete from collected_bag_rooms where user_id=$1 and end_time<=$2")
        .bind(session.id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
    if !rooms.is_empty() {
        sqlx::query(UPSERT)
            .bind(session.id)
            .bind(Json(rooms))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(Reply::data(Value::Null))
}

pub(crate) fn requested_rooms(input: Option<&Value>) -> Result<Vec<&str>, ApiError> {
    let invalid = || ApiError::bad_request("房间列表必须是有效的房间 ID 数组");
    let Some(input) = input else {
        return Ok(Vec::new());
    };
    let values = input.as_array().ok_or_else(invalid)?;
    let mut seen = HashSet::with_capacity(values.len());
    let mut rooms = Vec::new();
    for value in values {
        let id = room_id(value).ok_or_else(invalid)?;
        if seen.insert(id) {
            rooms.push(id);
        }
    }
    Ok(rooms)
}

pub(crate) async fn check(app: &App, session: &Session, input: Fields) -> ApiResult {
    let lotteries = requested_rooms(optional(&input, "lotteryWebRidList"))?;
    let red_bags = requested_rooms(optional(&input, "redBagWebRidList"))?;
    let require_details = input
        .get("requireExecutionDetails")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut needed_lotteries = Vec::new();
    let mut needed_red_bags = Vec::new();
    if !(lotteries.is_empty() && red_bags.is_empty()) {
        for (kind, id) in sqlx::query_as::<_, (String, String)>(CHECK)
            .bind(session.id)
            .bind(lotteries)
            .bind(red_bags)
            .bind(Utc::now().timestamp())
            .bind(require_details)
            .fetch_all(&app.db)
            .await?
        {
            if kind == "lottery" {
                needed_lotteries.push(id);
            } else {
                needed_red_bags.push(id);
            }
        }
    }
    Ok(Reply::data(json!({
        "lotteryWebRidList": needed_lotteries, "redBagWebRidList": needed_red_bags,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_preserves_large_ids_and_expiry_and_first_duplicate_behavior() {
        let input = serde_json::from_str(r#"{
            "lotteryList": [
                {"lotteryId":"old", "webRid":"old", "endTime":999, "roomId": true},
                {"lotteryId":"old", "webRid":"old", "endTime":2000},
                {"lotteryId":12345678901234567890123, "webRid":8, "endTime":"1000", "type":"0x8",
                 "hitRate":0.4,"luckyCount":"2", "onlineTotal":0, "joinTotal":3, "conditions":"message"}
            ],
            "redBagList": [
                {"redBagId":"bag","webRid":"r","startTime":1820,"endTime":2000, "type":[2], "redBagSubType":"common_gift",
                 "copiesCount":null, "luckyCount":"3", "average":0.5, "prizeCount":10}
            ]
        }"#).unwrap();
        let result = rooms(&input, 1000).ok().unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].activity_id, "12345678901234567890123");
        assert_eq!(result[0].lottery_type, Some(8.0));
        assert_eq!(result[0].hit_rate, Some(0.4));
        assert_eq!(result[0].lucky_count, Some(2));
        assert_eq!(result[0].lottery_metrics.as_ref().unwrap()["joinTotal"], 3);
        assert_eq!(result[1].red_bag.as_ref().unwrap()["startTime"], 1820);
        assert_eq!(result[1].red_bag.as_ref().unwrap()["copiesCount"], 3);
        assert_eq!(result[1].red_bag.as_ref().unwrap()["averageDiamond"], 0.5);
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            json!([
                {
                    "kind":"lottery","activity_id":"12345678901234567890123","web_rid":"8","end_time":1000,
                    "online_total":0,"lucky_count":2,"lottery_type":8.0,"hit_rate":0.4,
                    "lottery_metrics":{"joinTotal":3,"conditions":"message"}
                },
                {
                    "kind":"redBag","activity_id":"bag","web_rid":"r","end_time":2000,
                    "red_bag":{"type":2,"redBagSubType":"common_gift","startTime":1820,"copiesCount":3,"averageDiamond":0.5,"prizeCount":10}
                }
            ])
        );
    }

    #[test]
    fn rejects_invalid_records_and_returns_distinct_requested_ids_in_input_order() {
        let expected = json!(["2", 1, "2", 3]);
        assert_eq!(
            requested_rooms(Some(&expected)).ok().unwrap(),
            ["2", "1", "3"]
        );
        for invalid in [
            json!([0]),
            json!([1.0]),
            json!(["x\0x"]),
            json!([true]),
            json!({}),
        ] {
            assert!(requested_rooms(Some(&invalid)).is_err());
        }
        for invalid in [
            json!({"lotteryList": {}}),
            json!({"lotteryList": [{"webRid":"r","lotteryId":"l","endTime":1000,"hitRate":"0.5"}]}),
            json!({"redBagList": [{"webRid":"r","redBagId":"b","endTime":1000,"type":2,"redBagSubType":"common_diamond"}]}),
        ] {
            assert!(rooms(invalid.as_object().unwrap(), 901).is_err());
        }
    }
}
