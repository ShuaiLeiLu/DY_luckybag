use serde_json::Value;

use crate::bag_round::{self, Slot};
use crate::numbers::{choice, js_number, truthy};

const DIAMOND_TYPES: &[&str] = &["common_diamond", "heart_diamond", "like_diamond"];
const GIFT_TYPES: &[&str] = &["common_gift", "popular_gift", "fansclub_gift"];

#[derive(Default)]
pub(crate) struct Range {
    min: Option<f64>,
    max: Option<f64>,
}

impl Range {
    fn valid(&self) -> bool {
        [self.min, self.max]
            .into_iter()
            .flatten()
            .all(|v| v.is_finite() && v >= 0.0)
            && !matches!((self.min, self.max), (Some(min),Some(max)) if min > max)
    }

    fn setting(setting: &Value) -> Self {
        if truthy(&setting["enabled"]) {
            Self {
                min: optional(&setting["value"]),
                max: optional(&setting["max"]),
            }
        } else {
            Self::default()
        }
    }

    pub(crate) fn test(&self, value: Option<f64>) -> Option<bool> {
        match value {
            Some(value) => Some(
                self.min.is_none_or(|min| value >= min) && self.max.is_none_or(|max| value <= max),
            ),
            None if self.min.is_none() && self.max.is_none() => Some(true),
            None => None,
        }
    }
}

pub(crate) enum Filters {
    Lottery {
        club: Option<bool>,
        online: Range,
        probability: Range,
        lucky: Range,
        average: Range,
    },
    RedBag {
        type_id: Option<i32>,
        subtypes: Vec<&'static str>,
        total: Range,
        copies: Range,
        average: Range,
    },
}

pub(crate) struct Criteria {
    pub(crate) kind: &'static str,
    pub(crate) min_remaining: f64,
    pub(crate) max_remaining: f64,
    pub(crate) filters: Filters,
    pub(crate) room_limit: i64,
    pub(crate) adjusted: bool,
    pub(crate) smart: bool,
    pub(crate) random: bool,
    pub(crate) thousand: bool,
}

pub(crate) fn kind(config: &Value) -> Option<&'static str> {
    match config["taskType"]["value"].as_str() {
        Some("lottery") => Some("lottery"),
        Some("redBag") => Some("redBag"),
        _ => None,
    }
}

pub(crate) fn red_bag_kind(name: &str) -> Option<i32> {
    if DIAMOND_TYPES.contains(&name) {
        Some(1)
    } else if GIFT_TYPES.contains(&name) {
        Some(2)
    } else {
        None
    }
}

pub(crate) fn red_bag_subtypes(range: &Value, subtypes: &Value) -> Vec<&'static str> {
    let mut chosen = Vec::new();
    if let Some(values) = choice(subtypes).as_array() {
        for name in values.iter().filter_map(Value::as_str) {
            if let Some(&known) = DIAMOND_TYPES
                .iter()
                .chain(GIFT_TYPES)
                .find(|&&known| known == name)
                && !chosen.contains(&known)
            {
                chosen.push(known);
            }
        }
    }
    if chosen.is_empty() {
        let mode = choice(range).as_str();
        if mode != Some("gift") {
            chosen.extend_from_slice(DIAMOND_TYPES);
        }
        if matches!(mode, Some("gift" | "all")) {
            chosen.extend_from_slice(GIFT_TYPES);
        }
    }
    chosen
}

pub(crate) fn optional(value: &Value) -> Option<f64> {
    if value.is_null() || value == "" {
        None
    } else {
        js_number(value)
    }
}

fn read_number(setting: &Value) -> Option<f64> {
    setting.get("value").and_then(js_number)
}

fn enabled_number(setting: &Value) -> Option<f64> {
    truthy(&setting["enabled"]).then(|| read_number(setting).unwrap_or(f64::NAN))
}

fn remaining(config: &Value, prefix: &str, default_max: f64) -> Option<(f64, f64)> {
    if !truthy(&config[format!("{prefix}RemainTimeSeconds")]["enabled"]) {
        return Some((40.0, default_max));
    }
    let minimum = read_number(&config[format!("{prefix}RemainMinTimeSeconds")])?;
    let maximum = read_number(&config[format!("{prefix}RemainMaxTimeSeconds")])?;
    (minimum >= 0.0 && maximum >= minimum).then_some((minimum, maximum))
}

impl Criteria {
    pub(crate) fn read(config: &Value, scope: Option<&str>) -> Option<Self> {
        let kind = kind(config)?;
        let filters = if kind == "lottery" {
            let club = match scope {
                Some("freeOnly") => Some(false),
                Some("fansClubOnly") => Some(true),
                Some(_) => None,
                None => Some(bag_round::Plan::read(config).first_slot()? == Slot::Paid),
            };
            let average = match choice(&config["lotteryRange"]).as_str() {
                Some("small") => Range {
                    min: None,
                    max: Some(10.0),
                },
                Some("large") => Range {
                    min: Some(11.0),
                    max: None,
                },
                Some("custom") => Range {
                    min: optional(&config["minAverageDiamond"]["value"]),
                    max: optional(&config["maxAverageDiamond"]["value"]),
                },
                _ => Range::default(),
            };
            let packages = &config["smallMiniMumPackageSize"];
            let lucky = Range {
                min: truthy(&packages["enabled"]).then(|| {
                    let key = if club == Some(true) { "paid" } else { "free" };
                    optional(&packages[key])
                        .or_else(|| read_number(packages))
                        .unwrap_or(2.0)
                        .floor()
                        .max(0.0)
                }),
                max: None,
            };
            let online = Range {
                min: None,
                max: enabled_number(&config["smallLimitOnlineTotal"]),
            };
            let probability = Range {
                min: enabled_number(&config["hitRate"]),
                max: None,
            };
            if ![&average, &online, &probability, &lucky]
                .into_iter()
                .all(Range::valid)
            {
                return None;
            }
            Filters::Lottery {
                club,
                online,
                probability,
                lucky,
                average,
            }
        } else {
            let copies = Range {
                min: enabled_number(&config["redBagCopiesCount"]).filter(|value| !value.is_nan()),
                max: None,
            };
            let total = Range::setting(&config["redBagTotalDiamonds"]);
            let average = Range::setting(&config["redBagSingleAverageFilter"]);
            if ![&copies, &total, &average].into_iter().all(Range::valid) {
                return None;
            }
            let subtypes = red_bag_subtypes(&config["redBagRange"], &config["redBagSubTypes"]);
            let type_id = red_bag_kind(subtypes[0])
                .filter(|id| subtypes.iter().all(|name| red_bag_kind(name) == Some(*id)));
            Filters::RedBag {
                type_id,
                subtypes,
                total,
                copies,
                average,
            }
        };
        let (min_remaining, max_remaining) = if kind == "lottery" {
            remaining(config, "small", 600.0)?
        } else {
            remaining(config, "redBag", 300.0)?
        };
        let room_limit = js_number(choice(&config["maxAccountsPerRoom"]))
            .unwrap_or(1.0)
            .round()
            .clamp(1.0, 20.0) as i64;
        let smart = match choice(&config["joinCountMode"]).as_str() {
            Some("smart") => true,
            Some("fixed") => false,
            _ => truthy(&config["smartSelectJoinCount"]["enabled"]),
        };
        Some(Self {
            kind,
            min_remaining,
            max_remaining,
            filters,
            room_limit,
            adjusted: truthy(&config["allowAdjustment"]["enabled"]),
            smart,
            random: config["selectLiveRoom"]["value"].as_f64() == Some(2.0),
            thousand: truthy(&config["priorityOneThousand"]["enabled"]),
        })
    }

    pub(crate) fn club(&self) -> Option<bool> {
        match self.filters {
            Filters::Lottery { club, .. } => club,
            _ => None,
        }
    }

    pub(crate) fn minimum_collected_hit_rate(&self) -> Option<f64> {
        match &self.filters {
            Filters::Lottery { probability, .. } if !self.adjusted => probability.min,
            _ => None,
        }
    }
}

pub(crate) fn valid_template(
    config: &Value,
    desired_kind: &str,
    continuous: bool,
) -> Result<(), &'static str> {
    let criteria = Criteria::read(config, None)
        .filter(|criteria| criteria.kind == desired_kind)
        .ok_or("请选择与直播任务类型对应的模板")?;
    if !continuous && criteria.club() == Some(true) {
        return Err("请选择首轮为免费福袋的模板");
    }
    Ok(())
}
