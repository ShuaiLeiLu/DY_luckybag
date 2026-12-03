use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::numbers::{choice, js_number_with_infinity};

#[derive(Copy, Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Slot {
    Free,
    Paid,
}

#[derive(Clone, Default, Debug, Deserialize, Serialize)]
#[serde(default)]
pub(crate) struct Round {
    #[serde(rename = "bagSlot")]
    slot: Option<Slot>,
    #[serde(rename = "bagSlotCursor")]
    cursor: i64,
    #[serde(rename = "bagSlotSeed")]
    seed: i64,
    #[serde(rename = "bagFreeRunTime")]
    free_ms: i64,
    #[serde(rename = "bagPaidRunTime")]
    paid_ms: i64,
    #[serde(rename = "bagFreeCount")]
    free_count: i64,
    #[serde(rename = "bagPaidCount")]
    paid_count: i64,
}

enum Mix {
    FreeFirst,
    PaidFirst,
    Ratio([f64; 2]),
    Pattern(Vec<Slot>),
}

pub(crate) struct Plan {
    pub(crate) scope: &'static str,
    time: Option<[Option<f64>; 2]>,
    count: Option<[Option<f64>; 2]>,
    mix: Mix,
}

impl Plan {
    pub(crate) fn read(config: &Value) -> Self {
        let scope = match choice(&config["lotteryBagScope"]).as_str() {
            Some("freeOnly") => "freeOnly",
            Some("fansClubOnly") => "fansClubOnly",
            _ => "all",
        };
        let time = budget(&config["cycleSingleAccountDuration"], 60_000.0);
        let count = budget(&config["cycleParticipationCount"], 1.0);
        let mix = match choice(&config["bagMixStrategy"]).as_str() {
            Some("paidFirst") => Mix::PaidFirst,
            Some("ratio") => Mix::Ratio(weights(count.or(time))),
            Some("pattern") => Mix::Pattern(pattern(choice(&config["bagMixPattern"]))),
            _ => Mix::FreeFirst,
        };
        Self {
            scope,
            time,
            count,
            mix,
        }
    }

    fn allowed(&self, slot: Slot) -> bool {
        match slot {
            Slot::Free => self.scope != "fansClubOnly",
            Slot::Paid => self.scope != "freeOnly",
        }
    }

    pub(crate) fn limit(
        &self,
        slot: Slot,
        used_time: i64,
        used_count: i64,
    ) -> Option<&'static str> {
        let index = usize::from(slot == Slot::Paid);
        if self
            .time
            .and_then(|limit| limit[index])
            .is_some_and(|limit| used_time as f64 >= limit)
        {
            Some("duration")
        } else if self
            .count
            .and_then(|limit| limit[index])
            .is_some_and(|limit| used_count as f64 >= limit)
        {
            Some("participation")
        } else {
            None
        }
    }

    pub(crate) fn first_slot(&self) -> Option<Slot> {
        Round::default().advance(self, 0, 0).0
    }

    pub(crate) fn has_budget(&self) -> bool {
        self.time.is_some() || self.count.is_some()
    }
}

impl Round {
    pub(crate) fn slot(&self) -> Option<Slot> {
        self.slot
    }

    pub(crate) fn set_slot(&mut self, slot: Slot) {
        self.slot = Some(slot);
    }

    pub(crate) fn seeded() -> Result<Self, getrandom::Error> {
        let seed = i64::from(getrandom::u32()? % (u32::MAX - 1)).max(1);
        Ok(Self {
            seed,
            ..Self::default()
        })
    }

    pub(crate) fn advance(
        &mut self,
        plan: &Plan,
        time: i64,
        count: i64,
    ) -> (Option<Slot>, Option<&'static str>) {
        let seed = self.seed.max(1) % i64::from(u32::MAX);
        self.seed = seed.max(1);
        if plan.time.is_none() && plan.count.is_none() {
            self.slot = Some(if plan.allowed(Slot::Free) {
                Slot::Free
            } else {
                Slot::Paid
            });
            return (self.slot, None);
        }
        let mut reason = None;
        if let Some(previous) = self.slot {
            let (elapsed, joined, other_elapsed, other_joined) = match previous {
                Slot::Free => (
                    &mut self.free_ms,
                    &mut self.free_count,
                    self.paid_ms,
                    self.paid_count,
                ),
                Slot::Paid => (
                    &mut self.paid_ms,
                    &mut self.paid_count,
                    self.free_ms,
                    self.free_count,
                ),
            };
            let actual_time = (*elapsed).max(time.saturating_sub(other_elapsed));
            let actual_count = (*joined).max(count.saturating_sub(other_joined));
            let step = cursor_step(&plan.mix, self.cursor);
            if plan.allowed(previous) {
                reason = plan.limit(previous, actual_time, actual_count);
                let rotates = matches!(plan.mix, Mix::Ratio(_) | Mix::Pattern(_));
                if reason.is_none() && (!rotates || actual_count.saturating_sub(*joined) < step) {
                    return (self.slot, None);
                }
            }
            *elapsed = actual_time;
            *joined = actual_count;
            self.cursor = self.cursor.saturating_add(step);
        }
        self.slot = self.choose(plan, seed as u32);
        if self.slot.is_none() && reason.is_none() {
            reason = Some(if plan.time.is_some() {
                "duration"
            } else {
                "participation"
            });
        }
        (self.slot, reason)
    }

    fn choose(&self, plan: &Plan, seed: u32) -> Option<Slot> {
        let free = plan.allowed(Slot::Free)
            && plan
                .limit(Slot::Free, self.free_ms, self.free_count)
                .is_none();
        let paid = plan.allowed(Slot::Paid)
            && plan
                .limit(Slot::Paid, self.paid_ms, self.paid_count)
                .is_none();
        match (free, paid) {
            (false, false) => None,
            (true, false) => Some(Slot::Free),
            (false, true) => Some(Slot::Paid),
            (true, true) => match &plan.mix {
                Mix::FreeFirst => Some(Slot::Free),
                Mix::PaidFirst => Some(Slot::Paid),
                Mix::Pattern(pattern) => Some(pattern[pattern_index(self.cursor, pattern)]),
                Mix::Ratio(fallback) => {
                    let remaining = |index, used| {
                        plan.count
                            .and_then(|values| values[index])
                            .map_or(0.0, |limit: f64| (limit - used as f64).round().max(0.0))
                    };
                    let free = remaining(0, self.free_count);
                    let paid = remaining(1, self.paid_count);
                    let [free, paid] = if free + paid == 0.0 {
                        *fallback
                    } else {
                        [free, paid]
                    };
                    Some(if ratio_draw(self.cursor, seed) * (free + paid) < paid {
                        Slot::Paid
                    } else {
                        Slot::Free
                    })
                }
            },
        }
    }
}

fn budget(config: &Value, scale: f64) -> Option<[Option<f64>; 2]> {
    (config["enabled"] == true).then(|| {
        ["free", "paid"].map(|key| {
            let value = js_number_with_infinity(&config[key])
                .unwrap_or_default()
                .max(0.0)
                * scale;
            value.is_finite().then_some(value)
        })
    })
}

fn weights(basis: Option<[Option<f64>; 2]>) -> [f64; 2] {
    let Some([Some(free), Some(paid)]) = basis else {
        return [1.0, 1.0];
    };
    let free = free.round();
    let paid = paid.round();
    if free == 0.0 || paid == 0.0 {
        return [1.0, 1.0];
    }
    let (mut divisor, mut remainder) = (free, paid);
    while remainder != 0.0 {
        (divisor, remainder) = (remainder, divisor % remainder);
    }
    let free = free / divisor;
    let paid = paid / divisor;
    let largest = free.max(paid);
    if largest > 99.0 {
        let scale = 99.0 / largest;
        [
            (free * scale).round().max(1.0),
            (paid * scale).round().max(1.0),
        ]
    } else {
        [free, paid]
    }
}

fn pattern(value: &Value) -> Vec<Slot> {
    let mut slots = Vec::new();
    if let Some(text) = value.as_str() {
        let text = text.to_ascii_lowercase();
        let mut left = text.as_str();
        while !left.is_empty() && slots.len() < 32 {
            if let Some((token, slot)) = [
                ("free", Slot::Free),
                ("paid", Slot::Paid),
                ("pay", Slot::Paid),
                ("vip", Slot::Paid),
                ("f", Slot::Free),
                ("p", Slot::Paid),
                ("免费", Slot::Free),
                ("付费", Slot::Paid),
            ]
            .into_iter()
            .find(|(token, _)| left.starts_with(token))
            {
                slots.push(slot);
                left = &left[token.len()..];
            } else {
                left = &left[left.chars().next().expect("nonempty pattern").len_utf8()..];
            }
        }
    } else if let Some(tokens) = value.as_array() {
        for mut token in tokens {
            while let Some([one]) = token.as_array().map(Vec::as_slice) {
                token = one;
            }
            let slot = match token.as_str().map(str::trim) {
                Some("free" | "f" | "F" | "免费") => Slot::Free,
                Some("paid" | "p" | "P" | "付费") => Slot::Paid,
                _ => continue,
            };
            slots.push(slot);
            if slots.len() == 32 {
                break;
            }
        }
    }
    if slots.is_empty() {
        vec![Slot::Free, Slot::Free, Slot::Free, Slot::Paid]
    } else {
        slots
    }
}

fn pattern_index(cursor: i64, pattern: &[Slot]) -> usize {
    cursor.rem_euclid(pattern.len() as i64) as usize
}

fn cursor_step(mix: &Mix, cursor: i64) -> i64 {
    let Mix::Pattern(pattern) = mix else { return 1 };
    let start = pattern_index(cursor, pattern);
    let initial = pattern[start];
    (0..pattern.len())
        .take_while(|&offset| pattern[(start + offset) % pattern.len()] == initial)
        .count() as i64
}

fn ratio_draw(cursor: i64, seed: u32) -> f64 {
    // This multiplication is rounded as a JavaScript number before truncation.
    let product = (f64::from(cursor as u32) + 1.0) * 2_654_435_761.0;
    let hash = product as u64 as u32 ^ seed;
    let hash = (hash ^ (hash >> 15)).wrapping_mul(2_246_822_507);
    let hash = (hash ^ (hash >> 13)).wrapping_mul(3_266_489_909);
    let hash = hash ^ (hash >> 16);
    let value = hash.wrapping_add(0x6d2b79f5);
    let value = (value ^ (value >> 15)).wrapping_mul(value | 1);
    let value = value ^ value.wrapping_add((value ^ (value >> 7)).wrapping_mul(value | 61));
    f64::from(value ^ (value >> 14)) / 4_294_967_296.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pattern_tracks_the_actual_slot_and_budgets() {
        let template = json!({"bagMixStrategy":"pattern","bagMixPattern":"免费 free paid","cycleParticipationCount":{"enabled":true,"free":2,"paid":1}});
        let plan = Plan::read(&template);
        let mut state = Round::default();
        assert_eq!(state.advance(&plan, 0, 0), (Some(Slot::Free), None));
        assert_eq!(state.advance(&plan, 4, 1), (Some(Slot::Free), None));
        assert_eq!(
            state.advance(&plan, 8, 2),
            (Some(Slot::Paid), Some("participation"))
        );
        assert_eq!(state.advance(&plan, 9, 3), (None, Some("participation")));
        assert_eq!(state.free_count, 2);
        assert_eq!(state.paid_count, 1);
    }

    #[test]
    fn defaults_to_free_when_no_budget_rotates_the_slot() {
        let plan = Plan::read(&json!({"bagMixStrategy":"paidFirst"}));
        assert_eq!(plan.first_slot(), Some(Slot::Free));
        let paid = Plan::read(&json!({"lotteryBagScope":"fansClubOnly"}));
        assert_eq!(paid.first_slot(), Some(Slot::Paid));
        let budget =
            Plan::read(&json!({"cycleSingleAccountDuration":{"enabled":true,"free":0,"paid":"0"}}));
        assert_eq!(budget.first_slot(), None);
    }

    #[test]
    fn original_lottery_budget_keeps_positive_infinity_and_clamps_negative() {
        let setting: Value =
            serde_json::from_str(r#"{"enabled":true,"free":["Infinity"],"paid":-1e400}"#).unwrap();
        assert_eq!(budget(&setting, 1.0), Some([None, Some(0.0)]));
        let setting: Value =
            serde_json::from_str(r#"{"enabled":true,"free":1e400,"paid":"inf"}"#).unwrap();
        assert_eq!(budget(&setting, 1.0), Some([None, Some(0.0)]));
    }
}
