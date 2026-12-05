use std::collections::{HashMap, HashSet};

use serde::Deserialize;
use serde_json::{Value, json, value::RawValue};
use sqlx::{FromRow, PgConnection, types::Json};

use crate::room_criteria::{Criteria, Filters};

type RoomRow = (
    String,
    Option<String>,
    String,
    i64,
    Option<i64>,
    Option<i64>,
    Option<f64>,
    Option<f64>,
    Option<Json<Box<RawValue>>>,
);

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct StoredMetrics<'a> {
    #[serde(borrow, rename = "type")]
    category: Option<&'a RawValue>,
    #[serde(borrow)]
    join_total: Option<&'a RawValue>,
    #[serde(borrow)]
    prize_count: Option<&'a RawValue>,
    #[serde(borrow)]
    average: Option<&'a RawValue>,
    #[serde(borrow)]
    average_diamond: Option<&'a RawValue>,
    #[serde(borrow)]
    copies_count: Option<&'a RawValue>,
    #[serde(borrow)]
    red_bag_sub_type: Option<&'a RawValue>,
}

struct MatchMetrics {
    total: i64,
    prize_count: Option<f64>,
    copies: Option<f64>,
    probability: Option<f64>,
    average: Option<f64>,
    subtype: Option<String>,
}

pub(super) struct Room {
    pub(super) web: String,
    pub(super) internal: Option<String>,
    pub(super) id: String,
    pub(super) end: i64,
    online: Option<i64>,
    lucky: Option<i64>,
    pub(super) category: Option<f64>,
    probability: Option<f64>,
    details: Option<Box<RawValue>>,
    metrics: MatchMetrics,
}

pub(super) async fn read(
    db: &mut PgConnection,
    owner: i64,
    now: i64,
    criteria: &Criteria,
) -> Result<Vec<Room>, sqlx::Error> {
    let (min, max) = bounds(criteria, criteria.adjusted);
    let min = now
        .saturating_add(min.ceil() as i64)
        .max(now.saturating_add(1));
    let max = now.saturating_add(max.floor() as i64);
    sqlx::query(
        "select web_rid,room_id,activity_id,end_time,online_total,lucky_count,lottery_type,hit_rate,
             case when kind='redBag' then red_bag else lottery_metrics end
         from collected_bag_rooms where user_id=$1 and kind=$2 and end_time between $3 and $4
           and ($5::double precision is null or hit_rate is null or hit_rate >= $5)",
    )
    .bind(owner)
    .bind(criteria.kind)
    .bind(min)
    .bind(max)
    // Missing stored rates can still be derived from the collected participation count.
    .bind(criteria.minimum_collected_hit_rate())
    .try_map(|row| {
        Room::from_row(RoomRow::from_row(&row)?, criteria.kind).map_err(|source| sqlx::Error::ColumnDecode {
            index: "activity metrics".into(),
            source: Box::new(source),
        })
    })
    .fetch_all(db)
    .await
}

impl Room {
    fn from_row(row: RoomRow, kind: &str) -> Result<Self, serde_json::Error> {
        let (web, internal, id, end, online, lucky, category, probability, details) = row;
        let details = details.map(|Json(details)| details);
        let stored: StoredMetrics<'_> = match details.as_deref().map(RawValue::get) {
            Some(raw) if raw.starts_with('{') => serde_json::from_str(raw)?,
            _ => StoredMetrics::default(),
        };
        let integer = |value: Option<&RawValue>| value?.get().parse::<i64>().ok();
        let decimal = |value: Option<&RawValue>| {
            value?
                .get()
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
        };
        let prize_count = integer(stored.prize_count);
        let red_bag = kind == "redBag";
        let category = if red_bag {
            decimal(stored.category).or(category)
        } else {
            category
        };
        let estimated_probability = probability.or_else(|| {
            let (lucky, count) = (lucky?, integer(stored.join_total)?);
            Some(if lucky <= 0 {
                0.0
            } else if count <= 0 {
                1.0
            } else {
                (lucky as f64 / count as f64).min(1.0)
            })
        });
        let average = if red_bag {
            decimal(stored.average_diamond)
        } else {
            decimal(stored.average).or_else(|| {
                let (prize, lucky) = (prize_count?, lucky?);
                Some(if prize > 0 && lucky > 0 {
                    prize as f64 / lucky as f64
                } else {
                    0.0
                })
            })
        };
        let metrics = MatchMetrics {
            total: prize_count.unwrap_or_default(),
            prize_count: decimal(stored.prize_count),
            copies: decimal(stored.copies_count),
            probability: estimated_probability,
            average,
            subtype: stored
                .red_bag_sub_type
                .and_then(|value| serde_json::from_str::<String>(value.get()).ok())
                .filter(|subtype| !subtype.is_empty()),
        };
        Ok(Self {
            web,
            internal,
            id,
            end,
            online,
            lucky,
            category,
            probability,
            details,
            metrics,
        })
    }

    pub(super) fn subtype(&self) -> Option<&str> {
        self.metrics.subtype.as_deref()
    }

    pub(super) fn json(&self, kind: &str) -> Result<Value, serde_json::Error> {
        // Decode response-only fields only for the selected room.
        let details: Value = self
            .details
            .as_deref()
            .map(|raw| serde_json::from_str(raw.get()))
            .transpose()?
            .unwrap_or_default();
        let mut result = json!({"webRid":self.web,"endTime":self.end});
        result[if kind == "redBag" {
            "redBagId"
        } else {
            "lotteryId"
        }] = json!(self.id);
        for (name, value) in [
            ("roomId", json!(self.internal)),
            ("onlineTotal", json!(self.online)),
            ("luckyCount", json!(self.lucky)),
            ("type", json!(self.category)),
            ("hitRate", json!(self.probability)),
        ] {
            if !value.is_null() {
                result[name] = value;
            }
        }
        let fields: &[&str] = if kind == "redBag" {
            &[
                "redBagSubType",
                "copiesCount",
                "prizeCount",
                "averageDiamond",
            ]
        } else {
            &[
                "joinTotal",
                "prizeCount",
                "average",
                "lotteryName",
                "lotteryType",
                "startTime",
                "conditions",
            ]
        };
        for &field in fields {
            if !details[field].is_null() && details[field] != "" {
                result[field] = details[field].clone();
            }
        }
        Ok(result)
    }

    fn tests(&self, criteria: &Criteria) -> [Option<bool>; 5] {
        match &criteria.filters {
            Filters::Lottery {
                club,
                online,
                probability,
                lucky,
                average,
            } => [
                club.map_or(Some(true), |club| {
                    self.category.map(|category| (category == 8.0) == club)
                }),
                online.test(self.online.map(|count| count as f64)),
                probability.test(self.metrics.probability),
                lucky.test(self.lucky.map(|count| count as f64)),
                average.test(self.metrics.average),
            ],
            Filters::RedBag {
                type_id,
                subtypes,
                total,
                copies,
                average,
            } => [
                self.category
                    .map(|category| type_id.is_none_or(|id| f64::from(id) == category)),
                self.subtype().map(|subtype| subtypes.contains(&subtype)),
                total.test(self.metrics.prize_count),
                copies.test(self.metrics.copies),
                average.test(self.metrics.average),
            ],
        }
    }

    fn adjusted_core(&self, criteria: &Criteria) -> bool {
        match &criteria.filters {
            Filters::Lottery { club, .. } => club.is_none_or(|club| {
                self.category
                    .is_some_and(|category| (category == 8.0) == club)
            }),
            Filters::RedBag {
                type_id, subtypes, ..
            } => {
                self.category
                    .is_some_and(|category| type_id.is_none_or(|id| f64::from(id) == category))
                    && self
                        .subtype()
                        .is_some_and(|subtype| subtypes.contains(&subtype))
            }
        }
    }
}

fn bounds(criteria: &Criteria, adjusted: bool) -> (f64, f64) {
    if adjusted {
        (
            criteria.min_remaining.min(25.0),
            criteria.max_remaining.max(600.0),
        )
    } else {
        (criteria.min_remaining, criteria.max_remaining)
    }
}

pub(super) async fn filter_used(
    db: &mut PgConnection,
    rooms: &mut Vec<Room>,
    owner: i64,
    window: i64,
    now: i64,
    criteria: &Criteria,
) -> Result<(), sqlx::Error> {
    if rooms.is_empty() {
        return Ok(());
    }
    let room_ids: Vec<_> = rooms
        .iter()
        .map(|room| room.web.as_str())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let attempts = sqlx::query_as::<_, (String, i64, String, String)>(
        "select web_rid,window_id,task_type,activity_id from live_lottery_attempts
         where user_id=$1 and end_time>$2 and (window_id=$3 or web_rid=any($4))",
    )
    .bind(owner)
    .bind(now)
    .bind(window)
    .bind(&room_ids)
    .fetch_all(&mut *db)
    .await?;
    let assigned = sqlx::query_as::<_, (String, i64)>(
        "select match_assignment->>'webRid',window_id from live_lottery_tasks
         where user_id=$1 and window_id<>$3 and status in ('waiting','prepared','joined')
           and match_assignment is not null
           and coalesce((match_assignment->>'settled')::boolean,false)=false
           and (match_assignment->>'endTime')::bigint>$2
           and match_assignment->>'webRid'=any($4)",
    )
    .bind(owner)
    .bind(now)
    .bind(window)
    .bind(&room_ids)
    .fetch_all(&mut *db)
    .await?;
    let mut own = HashSet::new();
    let mut occupied: HashMap<&str, HashSet<i64>> = HashMap::new();
    for (web, used, kind, id) in &attempts {
        if *used == window {
            if kind == criteria.kind {
                own.insert(id.as_str());
            }
        } else {
            occupied.entry(web).or_default().insert(*used);
        }
    }
    for (web, used) in &assigned {
        occupied.entry(web.as_str()).or_default().insert(*used);
    }
    rooms.retain(|room| {
        !own.contains(room.id.as_str())
            && occupied
                .get(room.web.as_str())
                .is_none_or(|set| (set.len() as i64) < criteria.room_limit)
    });
    Ok(())
}

pub(super) enum Outcome<'a> {
    Matched(&'a Room, bool),
    Missing(&'static str),
}

pub(super) fn select<'a>(criteria: &Criteria, rooms: &'a [Room], now: i64) -> Outcome<'a> {
    let in_range = |room: &Room, adjusted| {
        let (min, max) = bounds(criteria, adjusted);
        let seconds = room.end.saturating_sub(now) as f64;
        min <= seconds && seconds <= max
    };
    let mut uncertain = false;
    let strict = rooms
        .iter()
        .filter(|room| in_range(room, false))
        .filter(|room| {
            let verdict = room.tests(criteria);
            if verdict.contains(&Some(false)) {
                return false;
            }
            if verdict.contains(&None) {
                uncertain = true;
                return false;
            }
            true
        });
    if let Some(room) = best(criteria, strict) {
        return Outcome::Matched(room, false);
    }
    if uncertain {
        return Outcome::Missing("活动详情缺少本次筛选所需数据");
    }
    if criteria.adjusted {
        if let Some(room) = best(
            criteria,
            rooms
                .iter()
                .filter(|room| in_range(room, false) && room.adjusted_core(criteria)),
        ) {
            return Outcome::Matched(room, true);
        }
        let adjusted: Vec<_> = rooms
            .iter()
            .filter(|room| in_range(room, true) && room.adjusted_core(criteria))
            .collect();
        if let Some(min_ring) = adjusted
            .iter()
            .map(|room| distance_ring(criteria, room, now))
            .min()
            && let Some(room) = best(
                criteria,
                adjusted
                    .into_iter()
                    .filter(|room| distance_ring(criteria, room, now) == min_ring),
            )
        {
            return Outcome::Matched(room, true);
        }
    }
    Outcome::Missing(if criteria.smart {
        "暂无严格匹配候选，智能进房人数规则待验证"
    } else {
        "暂无符合条件的直播间"
    })
}

fn distance_ring(criteria: &Criteria, room: &Room, now: i64) -> i64 {
    let seconds = room.end.saturating_sub(now) as f64;
    let outside = if seconds < criteria.min_remaining {
        criteria.min_remaining - seconds
    } else if seconds > criteria.max_remaining {
        seconds - criteria.max_remaining
    } else {
        0.0
    };
    (outside / 30.0).ceil() as i64
}

fn best<'a>(criteria: &Criteria, candidates: impl Iterator<Item = &'a Room>) -> Option<&'a Room> {
    if criteria.random {
        let mut candidates: Vec<_> = candidates.collect();
        if candidates.len() < 2 {
            return candidates.first().copied();
        }
        if criteria.thousand && candidates.iter().any(|room| room.metrics.total >= 1000) {
            candidates.retain(|room| room.metrics.total >= 1000);
        }
        let count = candidates.len() as u64;
        let residue = u64::MAX % count;
        let index = loop {
            match getrandom::u64() {
                Ok(value) if value < u64::MAX - residue => break value % count,
                Ok(_) => continue,
                Err(_) => break 0,
            }
        };
        return candidates.get(index as usize).copied();
    }
    candidates.max_by(|first, second| {
        first
            .metrics
            .total
            .cmp(&second.metrics.total)
            .then_with(|| {
                first
                    .metrics
                    .probability
                    .unwrap_or(-1.0)
                    .total_cmp(&second.metrics.probability.unwrap_or(-1.0))
            })
            .then_with(|| {
                first
                    .metrics
                    .average
                    .unwrap_or(-1.0)
                    .total_cmp(&second.metrics.average.unwrap_or(-1.0))
            })
            .then_with(|| second.end.cmp(&first.end))
            .then_with(|| second.id.cmp(&first.id))
    })
}

#[cfg(test)]
mod tests;
