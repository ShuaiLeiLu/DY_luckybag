mod wire;

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::bag_round::{Plan, Round, Slot};
use crate::numbers::{choice, js_number, js_number_with_infinity, truthy};
use crate::room_criteria;

pub(crate) use wire::{
    TaskWithProgress, format_time, progress_has_offsets, progress_value, read_progress,
    task_with_progress,
};

fn zero(value: &i64) -> bool {
    *value == 0
}
fn no(value: &bool) -> bool {
    !*value
}

#[derive(Default, Clone, Copy, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct AccountUsage {
    #[serde(skip_serializing_if = "zero")]
    joined: i64,
    #[serde(skip_serializing_if = "zero")]
    wins: i64,
    #[serde(skip_serializing_if = "zero")]
    active_ms: i64,
}
#[derive(Default, Clone, Copy, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct KindUsage {
    #[serde(flatten)]
    account: AccountUsage,
    #[serde(skip_serializing_if = "zero")]
    round_elapsed_ms: i64,
    #[serde(skip_serializing_if = "zero")]
    round_joined: i64,
    #[serde(skip_serializing_if = "zero")]
    round_wins: i64,
    #[serde(skip_serializing_if = "zero")]
    consecutive_loss: i64,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct RestTotals {
    task_type: String,
    current: AccountUsage,
    #[serde(skip_serializing_if = "Option::is_none")]
    other_kind: Option<AccountUsage>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Fill {
    pub(crate) task_type: String,
    pub(crate) template_name: String,
    #[serde(serialize_with = "wire::serialize_time")]
    started_at: Option<DateTime<Utc>>,
    #[serde(serialize_with = "wire::serialize_time")]
    round_started: Option<DateTime<Utc>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "wire::serialize_time"
    )]
    pub(crate) blocked_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "zero")]
    round_revision: i64,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "wire::serialize_time"
    )]
    accounted_at: Option<DateTime<Utc>>,
    joined: i64,
    wins: i64,
    #[serde(skip_serializing_if = "zero")]
    active_ms: i64,
    #[serde(skip_serializing_if = "zero")]
    round_elapsed_ms: i64,
    round_joined: i64,
    round_wins: i64,
    #[serde(skip_serializing_if = "zero")]
    round_diamond_budget_used: i64,
    #[serde(skip_serializing_if = "zero")]
    round_red_bag_diamond_budget_used: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bag_round: Option<Round>,
    consecutive_loss: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    other_kind: Option<KindUsage>,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Progress {
    joined: i64,
    wins: i64,
    pub(crate) rounds: i64,
    round_joined: i64,
    round_wins: i64,
    #[serde(skip_serializing_if = "zero")]
    diamond_budget_used: i64,
    #[serde(skip_serializing_if = "zero")]
    round_diamond_budget_used: i64,
    #[serde(skip_serializing_if = "zero")]
    red_bag_diamond_budget_used: i64,
    #[serde(skip_serializing_if = "zero")]
    round_red_bag_diamond_budget_used: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) bag_round: Option<Round>,
    consecutive_loss: i64,
    active_ms: i64,
    #[serde(serialize_with = "wire::serialize_time")]
    round_started: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "zero")]
    round_elapsed_ms: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    account_baseline: Option<AccountUsage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    other_kind: Option<KindUsage>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "wire::serialize_time"
    )]
    pub(crate) resume_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "no")]
    rest_close_browser: bool,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "wire::serialize_time"
    )]
    pub(crate) after_draw_until: Option<DateTime<Utc>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "wire::serialize_time"
    )]
    rest_started_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "zero")]
    pub(crate) template_revision: i64,
    #[serde(skip_serializing_if = "no")]
    pub(crate) join_limit_after_next: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) last_result: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) match_message: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub(crate) reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) fill: Option<Fill>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_fill: Option<RestTotals>,
    #[serde(skip_serializing_if = "zero")]
    temporary_joined: i64,
    #[serde(skip_serializing_if = "zero")]
    temporary_wins: i64,
}

pub(crate) fn elapsed(start: Option<DateTime<Utc>>, now: DateTime<Utc>) -> i64 {
    start
        .filter(|time| !(time.timestamp() == -62_135_596_800 && time.timestamp_subsec_nanos() == 0))
        .map_or(0, |time| (now - time).num_milliseconds().max(0))
}

pub(crate) fn after(now: DateTime<Utc>, millis: i64) -> DateTime<Utc> {
    now.checked_add_signed(TimeDelta::milliseconds(millis))
        .unwrap_or(DateTime::<Utc>::MAX_UTC)
}

fn round_minutes(config: &Value, key: &str) -> f64 {
    let setting = &config[key];
    if !truthy(&setting["enabled"]) {
        return f64::INFINITY;
    }
    js_number_with_infinity(&setting["free"]).unwrap_or_default()
}

fn reached(setting: &Value, value: i64) -> bool {
    truthy(&setting["enabled"])
        && setting
            .get("value")
            .and_then(js_number)
            .is_some_and(|limit| value as f64 >= limit)
}

fn all_costly(kind: &str, config: &Value) -> bool {
    if kind != "redBag" {
        return Plan::read(config).scope == "fansClubOnly";
    }
    let Some(values) = choice(&config["redBagSubTypes"]).as_array() else {
        return false;
    };
    let mut defined = values.iter().filter(|value| truthy(value)).peekable();
    defined.peek().is_some()
        && defined.all(|value| {
            matches!(
                value.as_str(),
                Some("heart_diamond" | "like_diamond" | "popular_gift" | "fansclub_gift")
            )
        })
}

fn round_end(
    config: &Value,
    kind: &str,
    usage: KindUsage,
    bag: &mut Option<Round>,
    paid_blocked: bool,
) -> Option<&'static str> {
    let elapsed = usage.round_elapsed_ms;
    let joined = usage.round_joined;
    let stop = if kind == "redBag" {
        if joined as f64 >= round_minutes(config, "cycleParticipationCount") {
            Some("participation")
        } else if elapsed as f64 >= round_minutes(config, "cycleSingleAccountDuration") * 60_000.0 {
            Some("duration")
        } else {
            None
        }
    } else {
        let mut plan = Plan::read(config);
        if plan.scope == "all" || bag.is_some() {
            if plan.scope == "all" && paid_blocked {
                plan.scope = "freeOnly";
            }
            if bag.is_none() {
                *bag = Some(Round::seeded().unwrap_or_default());
            }
            let (next, reason) = bag.as_mut().unwrap().advance(&plan, elapsed, joined);
            if next.is_none() { reason } else { None }
        } else {
            plan.limit(
                if plan.scope == "fansClubOnly" {
                    Slot::Paid
                } else {
                    Slot::Free
                },
                elapsed,
                joined,
            )
        }
    };
    stop.or_else(|| {
        if reached(&config["cycleWinStop"], usage.round_wins) {
            Some("winCount")
        } else if reached(&config["cycleNoWinCount"], usage.consecutive_loss) {
            Some("noWinCount")
        } else {
            None
        }
    })
}

fn rest_setting(config: &Value, reason: &str) -> (i64, bool) {
    let key = match reason {
        "duration" => "cycleSingleAccountDurationRest",
        "participation" => "cycleParticipationCountRest",
        "winCount" => "cycleWinStopRest",
        "noWinCount" => "cycleNoWinCountRest",
        _ => return (0, false),
    };
    let setting = &config[key];
    let minutes = if truthy(&setting["enabled"]) {
        room_criteria::optional(&setting["value"])
            .unwrap_or_default()
            .max(0.)
    } else {
        0.
    };
    (
        (minutes * 60_000.0).min((i64::MAX / 1_000_000) as f64) as i64,
        setting.is_object(),
    )
}

impl AccountUsage {
    fn stop_reason(
        self,
        config: &Value,
        baseline: Option<Self>,
        ignore_join_limit: bool,
    ) -> Option<&'static str> {
        let baseline = baseline.unwrap_or_default();
        if !ignore_join_limit
            && reached(
                &config["participationCount"],
                self.joined.saturating_sub(baseline.joined),
            )
        {
            return Some("accountParticipation");
        }
        if truthy(&config["singleAccountDuration"]["enabled"])
            && config["singleAccountDuration"]["value"]
                .as_number()
                .and_then(|n| n.as_f64())
                .or_else(|| {
                    config["singleAccountDuration"]
                        .get("value")
                        .and_then(js_number)
                })
                .is_some_and(|minutes| {
                    self.active_ms.saturating_sub(baseline.active_ms) as f64 >= minutes * 60_000.0
                })
        {
            return Some("accountDuration");
        }
        reached(&config["winStop"], self.wins.saturating_sub(baseline.wins))
            .then_some("accountWins")
    }
}

pub(crate) enum Availability {
    Ready,
    Resting,
    Completed,
}

impl Progress {
    pub(crate) fn spend(&mut self, kind: &str, rest: bool) -> (&mut i64, &mut i64) {
        if kind == "redBag" {
            (
                &mut self.red_bag_diamond_budget_used,
                if rest {
                    &mut self
                        .fill
                        .as_mut()
                        .expect("temporary activity")
                        .round_red_bag_diamond_budget_used
                } else {
                    &mut self.round_red_bag_diamond_budget_used
                },
            )
        } else {
            (
                &mut self.diamond_budget_used,
                if rest {
                    &mut self
                        .fill
                        .as_mut()
                        .expect("temporary activity")
                        .round_diamond_budget_used
                } else {
                    &mut self.round_diamond_budget_used
                },
            )
        }
    }
    pub(crate) fn spending_limit(
        &self,
        config: &Value,
        kind: &str,
        rest: bool,
    ) -> Option<&'static str> {
        if kind == "lottery" && choice(&config["lotteryBagScope"]) == "freeOnly" {
            return None;
        }
        let fill = rest.then(|| self.fill.as_ref().expect("temporary activity"));
        let (total, round, total_key, round_key) = if kind == "redBag" {
            (
                self.red_bag_diamond_budget_used,
                fill.map_or(self.round_red_bag_diamond_budget_used, |fill| {
                    fill.round_red_bag_diamond_budget_used
                }),
                "redBagSpendDiamondLimit",
                "cycleRedBagSpendDiamondLimit",
            )
        } else {
            (
                self.diamond_budget_used,
                fill.map_or(self.round_diamond_budget_used, |fill| {
                    fill.round_diamond_budget_used
                }),
                "spendDiamondLimit",
                "cycleLargeSpendDiamondLimit",
            )
        };
        for (key, reason, used) in [
            (total_key, "diamondBudget", total),
            (round_key, "roundDiamondBudget", round),
        ] {
            let setting = &config[key];
            if truthy(&setting["enabled"])
                && room_criteria::optional(&setting["value"])
                    .is_none_or(|cap| used as f64 + 1.0 > cap)
            {
                return Some(reason);
            }
        }
        None
    }

    pub(crate) fn lottery_scope(&self, config: &Value, filling: bool) -> &'static str {
        let plan = Plan::read(config);
        if plan.scope != "all" {
            return plan.scope;
        }
        if self.spending_limit(config, "lottery", filling).is_some() {
            return "freeOnly";
        }
        if !plan.has_budget() {
            return "all";
        }
        let round = if filling {
            &self.fill.as_ref().expect("temporary activity").bag_round
        } else {
            &self.bag_round
        };
        let slot = round
            .as_ref()
            .and_then(Round::slot)
            .or_else(|| round.clone().unwrap_or_default().advance(&plan, 0, 0).0);
        if slot == Some(Slot::Paid) {
            "fansClubOnly"
        } else {
            "freeOnly"
        }
    }
    fn other(&mut self) -> &mut KindUsage {
        self.other_kind.get_or_insert_default()
    }
    pub(crate) fn confirm(&mut self, main: &str) {
        if let Some(fill) = self.fill.as_mut() {
            fill.joined += 1;
            fill.round_joined += 1;
            self.temporary_joined += 1;
            if fill.task_type == main {
                self.joined += 1;
            } else {
                self.other().account.joined += 1;
            }
        } else {
            self.joined += 1;
            self.round_joined += 1;
        }
    }
    pub(crate) fn settle(&mut self, main: &str, result: &str) {
        self.last_result = result.into();
        if let Some(fill) = self.fill.as_mut() {
            if result == "won" {
                fill.wins += 1;
                fill.round_wins += 1;
                fill.consecutive_loss = 0;
                self.temporary_wins += 1;
                if fill.task_type == main {
                    self.wins += 1;
                } else {
                    self.other().account.wins += 1;
                }
            } else if result == "lost" {
                fill.consecutive_loss += 1;
            }
        } else if result == "won" {
            self.wins += 1;
            self.round_wins += 1;
            self.consecutive_loss = 0;
        } else if result == "lost" {
            self.consecutive_loss += 1;
        }
    }
    fn usage(&self, extra: i64) -> KindUsage {
        KindUsage {
            account: AccountUsage {
                joined: self.joined,
                wins: self.wins,
                active_ms: self.active_ms.saturating_add(extra),
            },
            round_elapsed_ms: self.round_elapsed_ms.saturating_add(extra),
            round_joined: self.round_joined,
            round_wins: self.round_wins,
            consecutive_loss: self.consecutive_loss,
        }
    }
    pub(crate) fn advance(
        &mut self,
        config: &Value,
        kind: &str,
        now: DateTime<Utc>,
    ) -> Availability {
        if let Some(resume) = self.resume_at {
            if now < resume {
                return Availability::Resting;
            }
            self.resume_at = None;
            self.rest_close_browser = false;
            self.rest_started_at = None;
            self.round_started = Some(now);
            self.reason.clear();
        }
        let elapsed = elapsed(self.round_started, now);
        let usage = self.usage(elapsed);
        if let Some(reason) =
            usage
                .account
                .stop_reason(config, self.account_baseline, self.join_limit_after_next)
        {
            self.reason = reason.into();
            self.active_ms = usage.account.active_ms;
            return Availability::Completed;
        }
        let spend = self.spending_limit(config, kind, false);
        let reason = spend.filter(|_| all_costly(kind, config));
        if reason == Some("diamondBudget") {
            self.reason = "diamondBudget".into();
            self.active_ms = usage.account.active_ms;
            return Availability::Completed;
        }
        let Some(reason) =
            reason.or_else(|| round_end(config, kind, usage, &mut self.bag_round, spend.is_some()))
        else {
            return Availability::Ready;
        };
        self.active_ms = usage.account.active_ms;
        self.rounds += 1;
        self.reason = reason.into();
        if !config["cycleCount"].is_object() {
            return Availability::Completed;
        }
        if reached(&config["cycleCount"], self.rounds) {
            self.reason = "cycleCount".into();
            return Availability::Completed;
        }
        let (mut rest, _) = rest_setting(config, reason);
        self.rest_close_browser =
            rest > 0 && js_number(&config["cycleRestType"]["value"]) == Some(2.0);
        if rest > 0 {
            self.rest_started_at = Some(now);
        } else if self.round_joined == 0 && usage.round_elapsed_ms < 3000 {
            rest = 3000;
        }
        self.resume_at = Some(after(now, rest));
        self.round_joined = 0;
        self.round_wins = 0;
        self.round_diamond_budget_used = 0;
        self.round_red_bag_diamond_budget_used = 0;
        self.bag_round = None;
        self.consecutive_loss = 0;
        self.round_elapsed_ms = 0;
        if let Some(other) = self.other_kind.as_mut() {
            *other = KindUsage {
                account: other.account,
                ..KindUsage::default()
            };
        }
        Availability::Resting
    }
    pub(crate) fn has_configured_rest(&self, config: &Value) -> bool {
        rest_setting(config, &self.reason).0 > 0
    }
    pub(crate) fn advance_fill(
        &mut self,
        kind: &str,
        name: &str,
        config: &Value,
        now: DateTime<Utc>,
    ) -> bool {
        if self.fill.is_none() {
            let (current, other) = self.last_fill.take().map_or((None, None), |last| {
                if last.task_type == kind {
                    (Some(last.current), last.other_kind)
                } else {
                    (last.other_kind, Some(last.current))
                }
            });
            let saved = current.unwrap_or_default();
            self.fill = Some(Fill {
                task_type: kind.into(),
                template_name: name.into(),
                started_at: Some(now),
                round_started: Some(now),
                joined: saved.joined,
                wins: saved.wins,
                active_ms: saved.active_ms,
                other_kind: other.map(|account| KindUsage {
                    account,
                    ..KindUsage::default()
                }),
                ..Fill::default()
            });
        }
        if self.fill.as_ref().unwrap().blocked_at.is_some() {
            return false;
        }
        let spend = self.spending_limit(config, kind, true);
        let fill = self.fill.as_mut().unwrap();
        if kind == "lottery" && spend == Some("diamondBudget") && all_costly(kind, config) {
            fill.blocked_at = Some(now);
            return false;
        }
        let usage = fill.usage(now);
        if round_end(config, kind, usage, &mut fill.bag_round, spend.is_some()).is_some() {
            fill.round_started = Some(now);
            fill.round_joined = 0;
            fill.round_wins = 0;
            fill.consecutive_loss = 0;
            fill.round_elapsed_ms = 0;
            fill.round_diamond_budget_used = 0;
            fill.round_red_bag_diamond_budget_used = 0;
            fill.bag_round = None;
            if let Some(other) = fill.other_kind.as_mut() {
                *other = KindUsage {
                    account: other.account,
                    ..KindUsage::default()
                };
            }
            let spend = self.spending_limit(config, kind, true);
            let fill = self.fill.as_mut().unwrap();
            if round_end(
                config,
                kind,
                KindUsage::default(),
                &mut fill.bag_round,
                spend.is_some(),
            )
            .is_some()
            {
                fill.blocked_at = Some(now);
                return false;
            }
            fill.round_revision += 1;
        }
        true
    }
    fn credit_fill(&mut self, main: &str, now: DateTime<Utc>) {
        if let Some(fill) = self.fill.as_mut() {
            let through = fill.through(self.resume_at.map_or(now, |end| now.min(end)));
            let start = fill.accounted_at.or(fill.started_at);
            if start.is_some_and(|start| start >= through) {
                return;
            }
            let ms = elapsed(start, through);
            let same = fill.task_type == main;
            fill.accounted_at = Some(through);
            if same {
                self.active_ms = self.active_ms.saturating_add(ms);
            } else {
                let other = self.other();
                other.account.active_ms = other.account.active_ms.saturating_add(ms);
            }
        }
    }
    pub(crate) fn close_fill(&mut self, main: &str, now: DateTime<Utc>) {
        self.credit_fill(main, now);
        if let Some(fill) = self.fill.take() {
            let end = fill.through(self.resume_at.map_or(now, |end| now.min(end)));
            self.last_fill = Some(RestTotals {
                current: fill.usage(end).account,
                task_type: fill.task_type,
                other_kind: fill.other_kind.map(|other| other.account),
            });
        }
    }
    pub(crate) fn finish_rest(&mut self, main: &str, now: DateTime<Utc>) {
        self.close_fill(main, now);
        self.resume_at = None;
        self.rest_started_at = None;
        self.after_draw_until = None;
        self.rest_close_browser = false;
    }
    pub(crate) fn switch_main(&mut self, main: &str, now: DateTime<Utc>) {
        self.credit_fill(main, now);
        let previous = self.usage(if self.resume_at.is_none() {
            elapsed(self.round_started, now)
        } else {
            0
        });
        let next = self.other_kind.replace(previous).unwrap_or_default();
        self.joined = next.account.joined;
        self.wins = next.account.wins;
        self.active_ms = next.account.active_ms;
        self.round_elapsed_ms = next.round_elapsed_ms;
        self.round_joined = next.round_joined;
        self.round_wins = next.round_wins;
        self.consecutive_loss = next.consecutive_loss;
        self.round_started = Some(now);
        self.account_baseline = Some(next.account);
    }
    pub(crate) fn switch_fill(&mut self, main: &str, kind: &str, name: &str, now: DateTime<Utc>) {
        self.credit_fill(main, now);
        let fill = self.fill.as_mut().expect("temporary task in progress");
        if fill.task_type != kind {
            let latest = fill.usage(fill.through(now));
            let prior = fill.other_kind.replace(latest).unwrap_or_default();
            fill.joined = prior.account.joined;
            fill.wins = prior.account.wins;
            fill.active_ms = prior.account.active_ms;
            fill.round_elapsed_ms = prior.round_elapsed_ms;
            fill.round_joined = prior.round_joined;
            fill.round_wins = prior.round_wins;
            fill.consecutive_loss = prior.consecutive_loss;
            fill.task_type = kind.into();
            fill.reset_time(now);
        } else if fill.blocked_at.is_some() {
            let latest = fill.usage(fill.through(now));
            fill.active_ms = latest.account.active_ms;
            fill.round_elapsed_ms = latest.round_elapsed_ms;
            fill.reset_time(now);
        }
        fill.template_name = name.into();
    }
    pub(crate) fn reschedule_rest(&mut self, previous: &Value, next: &Value, now: DateTime<Utc>) {
        if let Some(resume) = self.resume_at.filter(|time| *time > now) {
            let (old, _) = rest_setting(previous, &self.reason);
            if self.rest_started_at.is_none() && old > 0 {
                self.rest_started_at = Some(after(resume, -old));
            }
            let (duration, configured) = rest_setting(next, &self.reason);
            if configured && let Some(started) = self.rest_started_at {
                self.resume_at = Some(if duration == 0 {
                    now
                } else {
                    after(started, duration)
                });
            }
        }
    }
}

impl Fill {
    fn through(&self, now: DateTime<Utc>) -> DateTime<Utc> {
        self.blocked_at.map_or(now, |blocked| now.min(blocked))
    }
    fn usage(&self, now: DateTime<Utc>) -> KindUsage {
        KindUsage {
            account: AccountUsage {
                joined: self.joined,
                wins: self.wins,
                active_ms: self.active_ms.saturating_add(elapsed(self.started_at, now)),
            },
            round_elapsed_ms: self
                .round_elapsed_ms
                .saturating_add(elapsed(self.round_started, now)),
            round_joined: self.round_joined,
            round_wins: self.round_wins,
            consecutive_loss: self.consecutive_loss,
        }
    }
    fn reset_time(&mut self, now: DateTime<Utc>) {
        self.started_at = Some(now);
        self.round_started = Some(now);
        self.blocked_at = None;
        self.accounted_at = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn closing_rest_credits_the_original_kind_through_resume_and_ignores_zero_time() {
        let now: DateTime<Utc> = "2026-12-01T00:00:04Z".parse().unwrap();
        let mut stored = json!({
            "activeMs":1,
            "resumeAt":"2026-12-01T00:00:02Z",
            "fill":{"taskType":"lottery","startedAt":"2026-12-01T00:00:00Z"}
        });
        let mut progress = read_progress(&mut stored).unwrap().unwrap();
        progress.finish_rest("lottery", now);
        let response = json!(progress);
        assert_eq!(response["activeMs"], 2001);
        assert_eq!(response["lastFill"]["current"]["activeMs"], 2000);
        assert!(response.get("resumeAt").is_none());

        let mut stored = json!({"fill":{"taskType":"redBag","startedAt":"0001-01-01T00:00:00Z"}});
        let mut progress = read_progress(&mut stored).unwrap().unwrap();
        progress.finish_rest("lottery", now);
        let response = json!(progress);
        assert_eq!(response["activeMs"], 0);
        assert_eq!(response["otherKind"], json!({}));
        assert_eq!(response["lastFill"]["current"], json!({}));
    }

    #[test]
    fn original_red_bag_budget_honors_positive_and_negative_infinity() {
        let usage = KindUsage::default();
        let limit = |key: &str, free: Value| {
            let config = json!({(key): {"enabled":true, "free":free}});
            round_end(&config, "redBag", usage, &mut None, false)
        };
        assert_eq!(limit("cycleParticipationCount", json!("Infinity")), None);
        assert_eq!(
            limit("cycleSingleAccountDuration", json!(["Infinity"])),
            None
        );
        assert_eq!(
            limit("cycleParticipationCount", json!("-Infinity")),
            Some("participation")
        );
        assert_eq!(
            limit("cycleSingleAccountDuration", json!("invalid")),
            Some("duration")
        );
    }
}
