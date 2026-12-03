use std::{
    collections::{HashSet, VecDeque},
    io::{self, Write},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use tokio::sync::{Mutex as AsyncMutex, Notify, watch};

use super::details::Activities;
use crate::Workspace;

const PATH: &str = "/api/v2/addLiveRoom";
const MAX_REQUEST_BYTES: usize = 1 << 20;
const MIN_REMAINING_SECONDS: i64 = 60;
const RETRY_INTERVAL: Duration = Duration::from_secs(41);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const LOTTERY_FIELD: &[u8] = br#""lotteryList":["#;
const RED_BAG_FIELD: &[u8] = br#""redBagList":["#;

#[derive(Default)]
pub(crate) struct UploadQueue {
    pending: Mutex<Pending>,
    ready: Notify,
    consumer: AsyncMutex<()>,
}

impl UploadQueue {
    pub(crate) fn add(&self, activities: Activities) {
        let mut pending = self.pending.lock().unwrap();
        for lottery in activities.lotteries {
            pending.lotteries.push(
                &lottery,
                &lottery.id,
                &lottery.web_rid,
                &lottery.room_id,
                lottery.end_time,
            );
        }
        for bag in activities.red_bags {
            pending
                .red_bags
                .push(&bag, &bag.id, &bag.web_rid, &bag.room_id, bag.end_time);
        }
        drop(pending);
        self.ready.notify_one();
    }
}

struct Record {
    id: Arc<str>,
    room: String,
    end_time: i64,
    encoded: Option<Vec<u8>>,
}

impl Record {
    fn len(&self) -> usize {
        self.encoded.as_ref().map_or(0, Vec::len)
    }
}

#[derive(Default)]
struct Lane {
    records: VecDeque<Record>,
    ids: HashSet<Arc<str>>,
    encoded_bytes: usize,
}

impl Lane {
    fn push(
        &mut self,
        item: &impl Serialize,
        id: &str,
        web_rid: &str,
        room_id: &str,
        end_time: i64,
    ) {
        if self.ids.contains(id) {
            return;
        }
        let id: Arc<str> = id.into();
        let room = if web_rid.is_empty() { room_id } else { web_rid };
        let record = Record {
            id: Arc::clone(&id),
            room: room.to_owned(),
            end_time,
            encoded: encode(item),
        };
        self.encoded_bytes += record.len();
        self.ids.insert(id);
        self.records.push_back(record);
    }

    fn expire(&mut self, minimum_end: i64) {
        self.records.retain(|record| {
            if record.end_time >= minimum_end {
                return true;
            }
            self.ids.remove(&record.id);
            self.encoded_bytes -= record.len();
            false
        });
    }

    fn remove_prefix(&mut self, count: usize) -> usize {
        let mut rooms = HashSet::new();
        for record in self.records.drain(..count) {
            self.ids.remove(&record.id);
            self.encoded_bytes -= record.len();
            if !record.room.is_empty() {
                rooms.insert(record.room);
            }
        }
        rooms.len()
    }

    fn write_prefix(&self, field: &[u8], count: usize, payload: &mut Vec<u8>) {
        if count == 0 {
            return;
        }
        payload.extend_from_slice(field);
        for (index, record) in self.records.iter().take(count).enumerate() {
            if index != 0 {
                payload.push(b',');
            }
            payload.extend_from_slice(record.encoded.as_deref().expect("validated upload row"));
        }
        payload.push(b']');
    }
}

#[derive(Default)]
struct Pending {
    lotteries: Lane,
    red_bags: Lane,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counts {
    lotteries: usize,
    red_bags: usize,
}

enum Batch {
    Empty,
    Unserializable,
    Oversized(Counts),
    Upload(Counts, Vec<u8>),
}

impl Pending {
    fn prepare(&mut self, minimum_end: i64) -> Batch {
        self.lotteries.expire(minimum_end);
        self.red_bags.expire(minimum_end);
        let mut counts = Counts {
            lotteries: self.lotteries.records.len(),
            red_bags: self.red_bags.records.len(),
        };
        if counts.lotteries + counts.red_bags == 0 {
            return Batch::Empty;
        }
        if self
            .lotteries
            .records
            .iter()
            .chain(&self.red_bags.records)
            .any(|record| record.encoded.is_none())
        {
            return Batch::Unserializable;
        }
        let field_len = |field: &[u8], count: usize, size: usize| {
            if count == 0 {
                0
            } else {
                field.len() + size + count
            }
        };
        let mut lottery_bytes = self.lotteries.encoded_bytes;
        let mut red_bag_bytes = self.red_bags.encoded_bytes;
        let length = loop {
            let length = 2
                + field_len(LOTTERY_FIELD, counts.lotteries, lottery_bytes)
                + field_len(RED_BAG_FIELD, counts.red_bags, red_bag_bytes)
                + usize::from(counts.lotteries != 0 && counts.red_bags != 0);
            if length <= MAX_REQUEST_BYTES {
                break length;
            }
            if counts.lotteries + counts.red_bags == 1 {
                return Batch::Oversized(counts);
            }
            if counts.lotteries >= counts.red_bags {
                let keep = counts.lotteries / 2;
                lottery_bytes -= self
                    .lotteries
                    .records
                    .range(keep..counts.lotteries)
                    .map(Record::len)
                    .sum::<usize>();
                counts.lotteries = keep;
            } else {
                let keep = counts.red_bags / 2;
                red_bag_bytes -= self
                    .red_bags
                    .records
                    .range(keep..counts.red_bags)
                    .map(Record::len)
                    .sum::<usize>();
                counts.red_bags = keep;
            }
        };
        let mut payload = Vec::with_capacity(length);
        payload.push(b'{');
        self.lotteries
            .write_prefix(LOTTERY_FIELD, counts.lotteries, &mut payload);
        if counts.lotteries != 0 && counts.red_bags != 0 {
            payload.push(b',');
        }
        self.red_bags
            .write_prefix(RED_BAG_FIELD, counts.red_bags, &mut payload);
        payload.push(b'}');
        Batch::Upload(counts, payload)
    }

    fn remove_prefix(&mut self, counts: Counts) -> (usize, usize) {
        // Only the uploader removes prefixes. Producers append while a request is in flight.
        (
            self.lotteries.remove_prefix(counts.lotteries),
            self.red_bags.remove_prefix(counts.red_bags),
        )
    }
}

struct GoCollectionJson;

impl serde_json::ser::Formatter for GoCollectionJson {
    fn write_string_fragment<W: Write + ?Sized>(
        &mut self,
        writer: &mut W,
        text: &str,
    ) -> io::Result<()> {
        let mut start = 0;
        for (offset, character) in text.char_indices() {
            let escaped = match character {
                '<' => br"\u003c",
                '>' => br"\u003e",
                '&' => br"\u0026",
                '\u{2028}' => br"\u2028",
                '\u{2029}' => br"\u2029",
                _ => continue,
            };
            writer.write_all(&text.as_bytes()[start..offset])?;
            writer.write_all(escaped)?;
            start = offset + character.len_utf8();
        }
        writer.write_all(&text.as_bytes()[start..])
    }

    fn write_f64<W: Write + ?Sized>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        // Collected red-bag averages are rounded, and Go writes them without a decimal suffix.
        if value.fract() == 0.0 && value.abs() < 1e21 {
            write!(writer, "{value}")
        } else {
            serde_json::ser::CompactFormatter.write_f64(writer, value)
        }
    }
}

fn encode(item: &impl Serialize) -> Option<Vec<u8>> {
    let mut encoded = Vec::new();
    item.serialize(&mut serde_json::Serializer::with_formatter(
        &mut encoded,
        GoCollectionJson,
    ))
    .ok()?;
    Some(encoded)
}

fn active(workspace: &Workspace, generation: u64, stop: &watch::Receiver<bool>) -> bool {
    !*stop.borrow() && workspace.session_generation().ok() == Some(generation)
}

async fn cancelled(stop: &mut watch::Receiver<bool>) {
    let _ = stop.wait_for(|closed| *closed).await;
}

pub(crate) async fn run(
    workspace: &Workspace,
    generation: u64,
    queue: &UploadQueue,
    stop: &mut watch::Receiver<bool>,
    progress: impl FnMut(usize, usize, usize),
) -> Result<(), String> {
    upload(workspace, generation, queue, stop, progress, RETRY_INTERVAL).await
}

async fn upload(
    workspace: &Workspace,
    generation: u64,
    queue: &UploadQueue,
    stop: &mut watch::Receiver<bool>,
    mut progress: impl FnMut(usize, usize, usize),
    retry_interval: Duration,
) -> Result<(), String> {
    let _consumer = tokio::select! {
        biased;
        _ = cancelled(stop) => return Ok(()),
        lock = queue.consumer.lock() => lock,
    };
    while active(workspace, generation, stop) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let batch = queue
            .pending
            .lock()
            .unwrap()
            .prepare(now.saturating_add(MIN_REMAINING_SECONDS));
        let (counts, payload) = match batch {
            Batch::Empty => {
                tokio::select! {
                    biased;
                    _ = cancelled(stop) => break,
                    _ = queue.ready.notified() => continue,
                }
            }
            Batch::Unserializable => return Err("无法保存采集的直播活动".into()),
            Batch::Oversized(counts) => {
                queue.pending.lock().unwrap().remove_prefix(counts);
                eprintln!(
                    "collection upload skipped one activity: 单条采集活动超过本机接口请求上限"
                );
                continue;
            }
            Batch::Upload(counts, payload) => (counts, payload),
        };
        let reply = tokio::select! {
            biased;
            _ = cancelled(stop) => return Ok(()),
            reply = workspace.send_json(PATH, payload, REQUEST_TIMEOUT, Some(generation)) => reply,
        };
        if !active(workspace, generation, stop) {
            return Ok(());
        }
        if reply.code == 200 {
            let (lottery_rooms, red_bag_rooms) =
                queue.pending.lock().unwrap().remove_prefix(counts);
            progress(0, lottery_rooms, red_bag_rooms);
        } else if !reply.retryable {
            return Err(reply.message);
        } else {
            tokio::select! {
                biased;
                _ = cancelled(stop) => return Ok(()),
                _ = tokio::time::sleep(retry_interval) => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
