use std::{
    collections::{HashMap, HashSet},
    ops::{BitAnd, BitOr},
    time::Duration,
};

use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};

use crate::{Reply, Workspace};

#[cfg(test)]
use super::details::valid_room_id;
use super::details::{RoomEntry, numeric_id};

const CHECK_ROOMS: &str = "/api/v2/checkLiveRoom";
const MAX_FEED_DEPTH: usize = 128;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Kinds(u8);

impl Kinds {
    pub(crate) const NONE: Self = Self(0);
    pub(crate) const LOTTERY: Self = Self(1);
    pub(crate) const RED_BAG: Self = Self(2);
    pub(crate) const BOTH: Self = Self(Self::LOTTERY.0 | Self::RED_BAG.0);

    pub(crate) fn contains(self, other: Self) -> bool {
        self & other == other
    }

    pub(crate) fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl BitAnd for Kinds {
    type Output = Self;

    fn bitand(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

impl BitOr for Kinds {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[derive(Default)]
pub(crate) struct Rooms {
    lottery: Vec<String>,
    red_bag: Vec<String>,
    entries: HashMap<String, RoomEntry>,
    conflicts: HashSet<String>,
}

pub(crate) struct RoomWork {
    pub(crate) web_rid: String,
    pub(crate) kinds: Kinds,
    pub(crate) feed_entry: Option<RoomEntry>,
}

impl Rooms {
    #[cfg(test)]
    pub(crate) fn from_visible_links(links: Vec<String>) -> Self {
        let mut lottery = Vec::new();
        extend_unique(
            &mut lottery,
            links.into_iter().filter(|id| valid_room_id(id)).collect(),
        );
        Self {
            red_bag: lottery.clone(),
            lottery,
            ..Self::default()
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.lottery.is_empty() && self.red_bag.is_empty()
    }

    pub(crate) fn retain_kinds(&mut self, kinds: Kinds) {
        if !kinds.contains(Kinds::LOTTERY) {
            self.lottery.clear();
        }
        if !kinds.contains(Kinds::RED_BAG) {
            self.red_bag.clear();
        }
    }

    pub(super) fn retain_verified_entries(&mut self) {
        self.lottery.retain(|id| self.entries.contains_key(id));
        self.red_bag.retain(|id| self.entries.contains_key(id));
    }

    #[cfg(test)]
    pub(crate) fn merge(&mut self, next: Self) {
        extend_unique(&mut self.lottery, next.lottery);
        extend_unique(&mut self.red_bag, next.red_bag);
        for id in next.conflicts {
            self.reject(id);
        }
        for (id, entry) in next.entries {
            self.add_entry(id, entry);
        }
    }

    fn reject(&mut self, id: String) {
        self.entries.remove(&id);
        self.conflicts.insert(id);
    }

    fn add_entry(&mut self, id: String, entry: RoomEntry) {
        if self.conflicts.contains(&id) {
            return;
        }
        if let Some(previous) = self.entries.get(&id) {
            if previous.room_id != entry.room_id {
                self.reject(id);
            }
        } else {
            self.entries.insert(id, entry);
        }
    }

    pub(crate) fn into_work_items(mut self) -> Vec<RoomWork> {
        let mut work: Vec<RoomWork> = Vec::with_capacity(self.lottery.len() + self.red_bag.len());
        let mut indexes = HashMap::with_capacity(work.capacity());
        for (rooms, kind) in [
            (&self.lottery, Kinds::LOTTERY),
            (&self.red_bag, Kinds::RED_BAG),
        ] {
            for id in rooms {
                if let Some(index) = indexes.get(id).copied() {
                    let item: &mut RoomWork = &mut work[index];
                    item.kinds = item.kinds | kind;
                } else {
                    indexes.insert(id, work.len());
                    work.push(RoomWork {
                        web_rid: id.clone(),
                        kinds: kind,
                        feed_entry: self.entries.remove(id),
                    });
                }
            }
        }
        work
    }

    pub(crate) async fn uncollected(
        &self,
        workspace: &Workspace,
        generation: u64,
    ) -> Result<Self, Reply> {
        let reply = workspace
            .send(
                CHECK_ROOMS,
                &json!({
                    "lotteryWebRidList": self.lottery,
                    "redBagWebRidList": self.red_bag,
                    "requireExecutionDetails": true
                }),
                Duration::from_secs(5),
                Some(generation),
            )
            .await;
        let retry = || Reply::error(503, "直播活动查重暂时不可用");
        if reply.retryable {
            return Err(retry());
        }
        if reply.code != 200 {
            return Err(reply);
        }
        let results = serde_json::from_value::<Option<CheckedRooms>>(reply.data)
            .map_err(|_| retry())?
            .unwrap_or_default();
        Ok(Self {
            lottery: restrict(&self.lottery, results.lottery),
            red_bag: restrict(&self.red_bag, results.red_bag),
            entries: self.entries.clone(),
            ..Self::default()
        })
    }
}

#[cfg(test)]
fn extend_unique(target: &mut Vec<String>, incoming: Vec<String>) {
    if incoming.is_empty() {
        return;
    }
    let new = {
        let mut seen: HashSet<&str> = HashSet::with_capacity(target.len() + incoming.len());
        seen.extend(target.iter().map(String::as_str));
        incoming
            .iter()
            .map(|id| seen.insert(id))
            .collect::<Vec<_>>()
    };
    target.extend(
        incoming
            .into_iter()
            .zip(new)
            .filter_map(|(id, add)| add.then_some(id)),
    );
}

#[derive(Default, Deserialize)]
struct CheckedRooms {
    #[serde(rename = "lotteryWebRidList")]
    lottery: Option<Vec<Option<String>>>,
    #[serde(rename = "redBagWebRidList")]
    red_bag: Option<Vec<Option<String>>>,
}

fn restrict(requested: &[String], pending: Option<Vec<Option<String>>>) -> Vec<String> {
    let pending: HashSet<String> = pending.into_iter().flatten().flatten().collect();
    requested
        .iter()
        .filter(|id| pending.contains(*id))
        .cloned()
        .collect()
}

#[derive(Deserialize)]
struct FeedEnvelope<'a> {
    status_code: Option<i64>,
    #[serde(borrow)]
    data: Option<&'a RawValue>,
}

#[derive(Deserialize)]
struct FeedRow {
    data: Option<FeedRoom>,
}

#[derive(Deserialize)]
struct FeedRoom {
    #[serde(default)]
    id_str: Value,
    #[serde(default)]
    user_count: Value,
    owner: Option<Owner>,
    others: Option<Others>,
}

#[derive(Deserialize)]
struct Owner {
    #[serde(default)]
    web_rid: Value,
}

#[derive(Deserialize)]
struct Others {
    web_enter_benefit_point_data: Option<Benefit>,
}

#[derive(Default, Deserialize)]
struct Benefit {
    #[serde(default)]
    has_ongoing_lottery: Value,
    #[serde(default)]
    has_ongoing_lucky_money: Value,
}

#[cfg(test)]
pub(crate) fn decode_feed(body: &[u8]) -> (Rooms, bool) {
    let (rooms, _scanned, marked) = decode_feed_inner(body);
    (rooms, marked)
}

pub(crate) fn decode_feed_with_count(body: &[u8]) -> (Rooms, usize, bool) {
    let Ok(reply) = serde_json::from_slice::<FeedEnvelope<'_>>(body) else {
        return (Rooms::default(), 0, false);
    };
    if reply.status_code.is_some_and(|code| code != 0) {
        return (Rooms::default(), 0, false);
    }
    let Some(rows) = reply.data.and_then(|data| feed_rows(data, 0)) else {
        return (Rooms::default(), 0, false);
    };
    let scanned = rows.len();
    let (rooms, _, _) = decode_feed_rows(reply.status_code, rows);
    (rooms, scanned, true)
}

#[cfg(test)]
fn decode_feed_inner(body: &[u8]) -> (Rooms, usize, bool) {
    let Ok(reply) = serde_json::from_slice::<FeedEnvelope<'_>>(body) else {
        return (Rooms::default(), 0, false);
    };
    if reply.status_code.is_some_and(|code| code != 0) {
        return (Rooms::default(), 0, false);
    }
    let Some(rows) = reply.data.and_then(|data| feed_rows(data, 0)) else {
        return (Rooms::default(), 0, false);
    };
    decode_feed_rows(reply.status_code, rows)
}

fn decode_feed_rows(status_code: Option<i64>, rows: Vec<&RawValue>) -> (Rooms, usize, bool) {
    let scanned = rows.len();
    let mut seen_lottery = HashSet::with_capacity(rows.len());
    let mut seen_red_bag = HashSet::with_capacity(rows.len());
    let mut rooms = Rooms::default();
    let mut marked = false;
    for row in rows {
        let Ok(FeedRow { data: Some(room) }) = serde_json::from_str::<FeedRow>(row.get()) else {
            continue;
        };
        let owner = room
            .owner
            .as_ref()
            .map_or(&Value::Null, |owner| &owner.web_rid);
        let (Ok(room_id), Ok(web_rid)) = (room_id(&room.id_str), room_id(owner)) else {
            continue;
        };
        let benefit = room
            .others
            .and_then(|other| other.web_enter_benefit_point_data)
            .unwrap_or_default();
        marked |=
            !benefit.has_ongoing_lottery.is_null() || !benefit.has_ongoing_lucky_money.is_null();
        let Some(web_rid) = web_rid else {
            continue;
        };
        if let (Some(0), Some(room_id)) = (status_code, room_id) {
            rooms.add_entry(
                web_rid.to_owned(),
                RoomEntry {
                    room_id: room_id.to_owned(),
                    online_total: room.user_count,
                },
            );
        }
        if active(&benefit.has_ongoing_lottery) && seen_lottery.insert(web_rid.to_owned()) {
            rooms.lottery.push(web_rid.to_owned());
        }
        if active(&benefit.has_ongoing_lucky_money) && seen_red_bag.insert(web_rid.to_owned()) {
            rooms.red_bag.push(web_rid.to_owned());
        }
    }
    (rooms, scanned, marked)
}

fn room_id(value: &Value) -> Result<Option<&str>, ()> {
    match value {
        Value::Null => Ok(None),
        Value::String(_) => Ok(numeric_id(value)),
        Value::Number(_) => numeric_id(value).map(Some).ok_or(()),
        _ => Err(()),
    }
}

fn feed_rows(data: &RawValue, depth: usize) -> Option<Vec<&RawValue>> {
    let raw = data.get().trim();
    match raw.as_bytes().first()? {
        b'n' if raw == "null" => Some(Vec::new()),
        b'[' => serde_json::from_str(raw).ok(),
        b'{' if depth < MAX_FEED_DEPTH => {
            let mut fields: HashMap<String, &RawValue> = serde_json::from_str(raw).ok()?;
            if let Some(nested) = fields
                .remove("data")
                .and_then(|nested| feed_rows(nested, depth + 1))
                && !nested.is_empty()
            {
                return Some(nested);
            }
            let mut items = fields
                .into_iter()
                .filter_map(|(index, value)| {
                    if !index.bytes().all(|byte| byte.is_ascii_digit()) {
                        return None;
                    }
                    Some((index.parse::<u64>().ok()?, value))
                })
                .collect::<Vec<_>>();
            items.sort_unstable_by_key(|(index, _)| *index);
            Some(items.into_iter().map(|(_, value)| value).collect())
        }
        _ => None,
    }
}

fn active(flag: &Value) -> bool {
    match flag {
        Value::Bool(value) => *value,
        Value::String(value) => !value.is_empty(),
        Value::Number(value) => value.as_f64().is_some_and(|value| value != 0.0),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
