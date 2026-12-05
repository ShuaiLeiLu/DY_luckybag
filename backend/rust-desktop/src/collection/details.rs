use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize, Serializer, ser::Error};
use serde_json::{Number, Value, value::RawValue};

const MAX_SAFE_INTEGER: i64 = (1 << 53) - 1;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Activities {
    #[serde(rename = "lotteryList", skip_serializing_if = "Vec::is_empty")]
    pub(crate) lotteries: Vec<Lottery>,
    #[serde(rename = "redBagList", skip_serializing_if = "Vec::is_empty")]
    pub(crate) red_bags: Vec<RedBag>,
}

impl Activities {
    pub(crate) fn count(&self) -> usize {
        self.lotteries.len() + self.red_bags.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.count() == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RoomEntry {
    pub(crate) room_id: String,
    pub(crate) online_total: Value,
}

impl RoomEntry {
    pub(crate) fn viewer_count(&self, feed: Option<&Self>) -> Option<i64> {
        count(&self.online_total).or_else(|| {
            let feed = feed.filter(|candidate| candidate.room_id == self.room_id)?;
            count(&feed.online_total)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Lottery {
    #[serde(rename = "lotteryId")]
    pub(crate) id: String,
    pub(crate) web_rid: String,
    pub(crate) room_id: String,
    pub(crate) end_time: i64,
    pub(crate) lucky_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) online_total: Option<i64>,
    #[serde(rename = "type")]
    pub(crate) kind: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) join_total: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) prize_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) average: Option<i64>,
    pub(crate) lottery_name: String,
    #[serde(rename = "lotteryType")]
    pub(crate) prize_type: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) start_time: Option<i64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) conditions: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RedBag {
    #[serde(rename = "redBagId")]
    pub(crate) id: String,
    pub(crate) web_rid: String,
    pub(crate) room_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) start_time: Option<i64>,
    pub(crate) end_time: i64,
    #[serde(rename = "type")]
    pub(crate) kind: i32,
    #[serde(rename = "redBagSubType")]
    pub(crate) sub_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) online_total: Option<i64>,
    pub(crate) prize_count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) copies_count: Option<i64>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "serialize_average"
    )]
    pub(crate) average_diamond: Option<f64>,
}

fn serialize_average<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    let Some(value) = value else {
        return serializer.serialize_none();
    };
    if (0.0..=MAX_SAFE_INTEGER as f64).contains(value) && value.fract() == 0.0 {
        return serializer.serialize_i64(*value as i64);
    }
    // The rounded original JSON value uses the shortest decimal representation.
    value
        .to_string()
        .parse::<Number>()
        .map_err(S::Error::custom)?
        .serialize(serializer)
}

pub(crate) fn valid_room_id(id: &str) -> bool {
    (1..=20).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit())
}

pub(crate) fn numeric_id(value: &Value) -> Option<&str> {
    let id = match value {
        Value::String(id) => id,
        Value::Number(number) if number.as_str() != "0" => number.as_str(),
        _ => return None,
    };
    valid_room_id(id).then_some(id)
}

#[derive(Deserialize)]
pub(super) struct ActivityReply<'a> {
    pub(super) status_code: i64,
    #[serde(borrow)]
    pub(super) data: Option<&'a RawValue>,
}

#[cfg(test)]
fn successful_data(body: &[u8]) -> Option<&RawValue> {
    let reply: ActivityReply<'_> = serde_json::from_slice(body).ok()?;
    (reply.status_code == 0).then_some(reply.data).flatten()
}

#[cfg(test)]
pub(crate) fn decode_room_entry(body: &[u8]) -> Option<RoomEntry> {
    let mut payload: Value = serde_json::from_str(successful_data(body)?.get()).ok()?;
    let [room] = payload.get_mut("data")?.as_array_mut()?.as_mut_slice() else {
        return None;
    };
    let room_id = numeric_id(&room["id_str"])?.to_owned();
    Some(RoomEntry {
        room_id,
        online_total: room["user_count"].take(),
    })
}

fn integer(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) if text.trim() == text => text.parse::<Number>().ok()?.as_i64(),
        _ => None,
    }
}

fn count(value: &Value) -> Option<i64> {
    integer(value).filter(|&number| number >= 0)
}

fn optional_count(value: &Value) -> Option<i64> {
    if value.is_null() {
        Some(0)
    } else {
        count(value)
    }
}

// An explicitly null copies field and an omitted one have different averages in the original.
fn present_raw<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<&'de RawValue>, D::Error> {
    <&RawValue>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
struct LotteryDetails<'a> {
    #[serde(default)]
    lottery_id_str: Value,
    #[serde(default)]
    lottery_id: Value,
    draw_time: Value,
    #[serde(borrow)]
    conditions: &'a RawValue,
    #[serde(default, borrow, deserialize_with = "present_raw")]
    lucky_count: Option<&'a RawValue>,
    #[serde(default)]
    candidate_num: Value,
    #[serde(default)]
    prize_count: Value,
    #[serde(default)]
    start_time: Value,
    #[serde(default)]
    prize_info: Value,
}

#[derive(Deserialize)]
struct LotteryEnvelope<'a> {
    #[serde(borrow)]
    lottery_info: LotteryDetails<'a>,
}

fn lottery_kind(conditions: &RawValue) -> Option<i32> {
    let conditions: Vec<Option<Value>> = serde_json::from_str(conditions.get()).ok()?;
    let mut seen = 0;
    for condition in conditions.into_iter().flatten() {
        seen |= match condition["type"].as_f64() {
            Some(3.0) => 1,
            Some(6.0) => 2,
            Some(7.0) => 4,
            Some(8.0) => 8,
            _ => return None,
        };
    }
    (seen != 0).then_some(if seen == 3 { 3 } else { 8 })
}

#[cfg(test)]
pub(crate) fn decode_lottery(
    body: &[u8],
    web_rid: &str,
    entry: &RoomEntry,
    feed: Option<&RoomEntry>,
    minimum_end: i64,
) -> Option<Lottery> {
    decode_lottery_data(successful_data(body)?, web_rid, entry, feed, minimum_end)
}

fn lottery_id_from_details(lottery_id_str: &Value, lottery_id: &Value) -> Option<String> {
    match lottery_id_str {
        Value::String(id)
            if !id.is_empty()
                && id.trim() == id
                && !id.contains('\0')
                && id.chars().count() <= 120 =>
        {
            Some(id.clone())
        }
        id @ Value::Number(_) => Some(numeric_id(id)?.to_owned()),
        Value::Null => Some(numeric_id(lottery_id)?.to_owned()),
        _ => None,
    }
}

pub(super) fn diagnose_lottery_drop(data: &RawValue, minimum_end: i64) -> &'static str {
    let raw = data.get().trim();
    if raw == "{}" || raw == "null" {
        return "empty_data";
    }
    let Ok(LotteryEnvelope {
        lottery_info: details,
    }) = serde_json::from_str::<LotteryEnvelope<'_>>(raw)
    else {
        return "missing_lottery_info";
    };
    if lottery_id_from_details(&details.lottery_id_str, &details.lottery_id).is_none() {
        return "invalid_id";
    }
    if integer(&details.draw_time)
        .filter(|&end| end > 0 && end >= minimum_end)
        .is_none()
    {
        return "expired_or_under_60s";
    }
    if lottery_kind(details.conditions).is_none() {
        return "unsupported_conditions";
    }
    "invalid_lucky_count"
}

pub(super) fn decode_lottery_data(
    data: &RawValue,
    web_rid: &str,
    entry: &RoomEntry,
    feed: Option<&RoomEntry>,
    minimum_end: i64,
) -> Option<Lottery> {
    let LotteryEnvelope {
        lottery_info: details,
    } = serde_json::from_str(data.get()).ok()?;
    let id = lottery_id_from_details(&details.lottery_id_str, &details.lottery_id)?;
    let end_time = integer(&details.draw_time).filter(|&end| end > 0 && end >= minimum_end)?;
    let kind = lottery_kind(details.conditions)?;
    let lucky_count = match details.lucky_count.map(RawValue::get) {
        None | Some("null" | "\"\"" | "false") => 0,
        Some(raw) => count(&serde_json::from_str(raw).ok()?)?,
    };
    let prize_count = optional_count(&details.prize_count);
    let average = prize_count.and_then(|prizes| {
        if details.lucky_count.is_none() || prizes == 0 {
            Some(0)
        } else if lucky_count > 0 {
            let threshold = lucky_count / 2 + lucky_count % 2;
            Some(prizes / lucky_count + i64::from(prizes % lucky_count >= threshold))
        } else {
            None
        }
    });
    let name = details.prize_info["name"]
        .as_str()
        .filter(|name| {
            !name.trim().is_empty() && name.chars().count() <= 160 && !name.contains('\0')
        })
        .unwrap_or("未知奖品");
    let prize_type = count(&details.prize_info["type"])
        .filter(|&kind| kind > 0)
        .unwrap_or(1);
    Some(Lottery {
        id,
        web_rid: web_rid.into(),
        room_id: entry.room_id.clone(),
        end_time,
        lucky_count,
        online_total: entry.viewer_count(feed),
        kind,
        join_total: optional_count(&details.candidate_num),
        prize_count,
        average,
        lottery_name: name.into(),
        prize_type,
        start_time: count(&details.start_time),
        conditions: details.conditions.get().into(),
    })
}

#[cfg(test)]
pub(crate) fn decode_red_bags(
    body: &[u8],
    web_rid: &str,
    entry: &RoomEntry,
    feed: Option<&RoomEntry>,
    minimum_end: i64,
) -> Vec<RedBag> {
    successful_data(body).map_or_else(Vec::new, |data| {
        decode_red_bags_data(data, web_rid, entry, feed, minimum_end)
    })
}

pub(super) fn decode_red_bags_data(
    data: &RawValue,
    web_rid: &str,
    entry: &RoomEntry,
    feed: Option<&RoomEntry>,
    minimum_end: i64,
) -> Vec<RedBag> {
    let Ok(rows): Result<Vec<Value>, _> = serde_json::from_str(data.get()) else {
        return Vec::new();
    };
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    let online_total = entry.viewer_count(feed);
    for row in &rows {
        let Some(extra) = row["biz_extra"]
            .as_str()
            .and_then(|value| serde_json::from_str::<Value>(value).ok())
            .filter(Value::is_object)
        else {
            return Vec::new();
        };
        let Some((kind, sub_type)) = red_bag_kind(&row["title"], &extra["box_tab_type"]) else {
            continue;
        };
        let Some(tags) = extra.get("tags").filter(|value| !value.is_null()) else {
            return Vec::new();
        };
        let Some(id) = numeric_id(&row["box_id_str"]) else {
            continue;
        };
        let Some((start_time, end_time)) =
            red_bag_times(row).filter(|&(_, end)| end >= minimum_end)
        else {
            continue;
        };
        let Some(prize_count) = optional_count(&row["diamond_count"]) else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        // 1:1 with original worker.jsc getRedBagInfo: bizExtra.tags[item.business_type]
        // works on both JSON objects (e.g. {"775":"616"} on live Douyin) and JSON arrays.
        let copies_count = red_bag_tag_value(tags, &row["business_type"]).and_then(copies);
        let average_diamond = copies_count
            .filter(|&copies| copies > 0)
            .map(|copies| (prize_count as f64 / copies as f64).round());
        result.push(RedBag {
            id: id.into(),
            web_rid: web_rid.into(),
            room_id: entry.room_id.clone(),
            start_time: Some(start_time),
            end_time,
            kind,
            sub_type: sub_type.into(),
            prize_count,
            online_total,
            copies_count,
            average_diamond,
        });
    }
    result
}

fn red_bag_times(row: &Value) -> Option<(i64, i64)> {
    let start = integer(&row["send_time"])? / 1000;
    let delay = match &row["delay_time"] {
        Value::Null => 0,
        Value::Number(number) => number.as_i64()?,
        _ => return None,
    };
    if start <= 0 {
        return None;
    }
    let end = start.checked_add(delay).map(|end| end.max(0))?;
    Some((start, end))
}

fn red_bag_kind(title: &Value, tab: &Value) -> Option<(i32, &'static str)> {
    let number = match tab {
        Value::Null => -1.0,
        Value::String(text) if text.is_empty() => -1.0,
        Value::Bool(true) => 1.0,
        _ => match unwrap_single(tab) {
            Value::String(text) => string_number(text)?,
            number => number.as_f64()?,
        },
    };
    match (title.as_str()?, number) {
        ("钻石红包", -1.0) if tab.is_null() || tab.as_str() == Some("") => {
            Some((1, "common_diamond"))
        }
        ("钻石红包", 7.0) => Some((1, "like_diamond")),
        ("钻石红包", 9.0) => Some((1, "heart_diamond")),
        ("礼物红包", -1.0) if tab.is_null() || tab.as_str() == Some("") => {
            Some((2, "common_gift"))
        }
        ("礼物红包", 1.0) => Some((2, "popular_gift")),
        ("礼物红包", 2.0) => Some((2, "fansclub_gift")),
        _ => None,
    }
}

pub(crate) fn unwrap_single(mut value: &Value) -> &Value {
    while let Some([item]) = value.as_array().map(Vec::as_slice) {
        value = item;
    }
    value
}

pub(crate) fn string_number(value: &str) -> Option<f64> {
    let value = value.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
    if let Some((prefix, digits)) = value.split_at_checked(2) {
        let radix = match prefix {
            "0x" | "0X" => 16,
            "0b" | "0B" => 2,
            "0o" | "0O" => 8,
            _ => 0,
        };
        if radix != 0 {
            if digits.starts_with(['+', '-']) {
                return None;
            }
            return u64::from_str_radix(digits, radix)
                .ok()
                .map(|number| number as f64);
        }
    }
    if value.contains(['_', 'x', 'X', 'p', 'P']) {
        return None;
    }
    value.parse().ok()
}

fn red_bag_tag_key(value: &Value) -> Option<String> {
    match unwrap_single(value) {
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                Some(int.to_string())
            } else if let Some(uint) = number.as_u64() {
                Some(uint.to_string())
            } else {
                number
                    .as_f64()
                    .filter(|n| n.is_finite() && n.fract() == 0.0)
                    .map(|n| format!("{n:.0}"))
            }
        }
        Value::String(text) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

fn red_bag_tag_value<'a>(tags: &'a Value, business_type: &Value) -> Option<&'a Value> {
    let key = red_bag_tag_key(business_type)?;
    match tags {
        Value::Object(map) => map.get(&key),
        Value::Array(items) => {
            let index = key.parse::<usize>().ok()?;
            if index.to_string() != key {
                return None;
            }
            items.get(index)
        }
        _ => None,
    }
}

fn copies(value: &Value) -> Option<i64> {
    let parse = |text: &str| {
        let text = text.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
        let text = text.strip_prefix('+').unwrap_or(text);
        let (text, radix) = text
            .strip_prefix("0x")
            .or_else(|| text.strip_prefix("0X"))
            .map_or((text, 10), |hex| (hex, 16));
        let end = text
            .find(|ch: char| !ch.is_ascii_digit() && !(radix == 16 && ch.is_ascii_hexdigit()))
            .unwrap_or(text.len());
        i64::from_str_radix(&text[..end], radix).ok()
    };
    let copies = match unwrap_single(value) {
        Value::String(text) => parse(text)?,
        value => {
            let number = value
                .as_f64()
                .filter(|number| number.is_finite() && *number >= 0.0)?;
            // Numbers outside these decimal bounds are rendered in scientific notation before parsing.
            if number != 0.0 && !(1e-6..1e21).contains(&number) {
                parse(&format!("{number:e}"))?
            } else {
                number.trunc() as i64
            }
        }
    };
    (copies <= MAX_SAFE_INTEGER).then_some(copies)
}

#[cfg(test)]
mod tests;
