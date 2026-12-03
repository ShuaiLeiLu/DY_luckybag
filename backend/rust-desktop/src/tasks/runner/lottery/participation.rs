use super::*;
use crate::browser::{LotteryControl, LotteryPanel};

pub(super) const POLL: Duration = Duration::from_millis(150);
const PANEL_LOAD_MS: i64 = 5000;
const REOPEN_WAIT_MS: i64 = 1500;
const PARTICIPATE_WAIT_MS: i64 = 30_000;
const SAMPLE_WAIT_MS: i64 = 700;
const ENROLL_CHECK_MS: i64 = 2000;

#[derive(Default)]
struct Stats {
    countdown: Option<i64>,
    participants: Option<i64>,
    bags: Option<i64>,
}

fn stats(text: &str) -> Stats {
    let mut stats = Stats::default();
    for line in text.lines().map(str::trim) {
        if stats.countdown.is_none()
            && let Some((minutes, seconds)) = line.split_once(':')
            && (1..=2).contains(&minutes.len())
            && seconds.len() == 2
            && let Some(minutes) = digits(minutes)
            && let Some(seconds) = digits(seconds)
            && seconds < 60
        {
            stats.countdown = Some(minutes * 60 + seconds);
        }
        for (label, count) in [
            ("人已参加", &mut stats.participants),
            ("个福袋", &mut stats.bags),
        ] {
            if count.is_none()
                && let Some(prefix) = line.strip_suffix(label)
            {
                *count =
                    digits(prefix.trim_end_matches(|c: char| c.is_whitespace() || c == '\u{feff}'));
            }
        }
    }
    stats
}

fn digits(input: &str) -> Option<i64> {
    (!input.is_empty() && input.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| input.parse().ok())
        .flatten()
}

pub(super) enum Next {
    Wait,
    Prepare { spend_diamond: bool },
    Joined(i64),
    Verification,
    InsufficientBalance,
    Missing,
    Skip(&'static str),
}

#[derive(Clone, Copy)]
enum Enrollment {
    Pending,
    Waiting { clicked: i64, checked: bool },
}

pub(super) struct Participation {
    before: i64,
    precise: Option<i64>,
    minimum: Option<f64>,
    fans_club: bool,
    check_balance: bool,
    enrollment: Option<Enrollment>,
    icon_wait: i64,
    icon_deadline: Option<i64>,
    last_icon: Option<i64>,
    icon_clicks: u8,
    ready_until: Option<i64>,
    samples: Vec<(i64, i64, Stats)>,
    sample_after: i64,
    sample_attempts: u8,
    participation_after: Option<i64>,
    pub(super) clicked_at: Option<i64>,
    reopened_at: Option<i64>,
}

impl Participation {
    pub(super) fn new(assignment: &Assignment, fans_club: bool, now: i64) -> Result<Self, ()> {
        let before = sample_seconds(assignment.before_join_wait)?.unwrap_or_default();
        let precise = sample_seconds(assignment.precise_second_join)?;
        Ok(Self {
            before: now.saturating_add(before.saturating_mul(1000)),
            precise,
            minimum: assignment.second_inspect_minimum,
            fans_club,
            check_balance: !assignment.disable_balance_check,
            enrollment: None,
            icon_wait: if assignment.lottery_find_timeout_seconds > 0 {
                assignment.lottery_find_timeout_seconds.saturating_mul(1000)
            } else {
                10_000
            },
            icon_deadline: None,
            last_icon: None,
            icon_clicks: 0,
            ready_until: None,
            samples: Vec::with_capacity(3),
            sample_after: 0,
            sample_attempts: 0,
            participation_after: None,
            clicked_at: None,
            reopened_at: None,
        })
    }

    pub(super) fn ready_at(&self) -> i64 {
        self.before
    }

    pub(super) fn draw_read_at(&self, confirmed: i64, end: i64) -> i64 {
        let estimate = self
            .samples
            .get(self.samples.len() / 2)
            .map_or(end, |(seconds, at, _)| {
                at.saturating_add(seconds.saturating_mul(1000))
            });
        let draw = if estimate > confirmed {
            estimate
        } else {
            confirmed.saturating_add(300_000)
        };
        draw.saturating_add(5000).max(end)
    }

    pub(super) async fn step(
        &mut self,
        observation: &LotteryObservation,
        panel: LotteryPanel,
        revision: Option<u64>,
        prepared: bool,
        deadline: impl Fn() -> i64,
        now: i64,
    ) -> Next {
        if panel.verification {
            return Next::Verification;
        }
        if now < self.before {
            return Next::Wait;
        }
        let eligible = revision.is_some_and(|revision| observation.current_detail(revision));
        if prepared {
            return self
                .after_prepare(
                    observation,
                    panel,
                    revision.filter(|_| eligible),
                    deadline,
                    now,
                )
                .await;
        }
        if !panel.visible {
            if self
                .last_icon
                .is_some_and(|last| now.saturating_sub(last) < PANEL_LOAD_MS + 2000)
            {
                return Next::Wait;
            }
            if self.icon_clicks == 3 {
                return Next::Skip("多次点击福袋后容器仍未出现，更换直播间");
            }
            let find = *self
                .icon_deadline
                .get_or_insert_with(|| now.saturating_add(self.icon_wait));
            if now >= find {
                return Next::Missing;
            }
            if panel.icon {
                let clicked = observation
                    .click(LotteryControl::Icon, None, || deadline().min(find))
                    .await;
                if clicked {
                    self.last_icon = Some(now);
                    self.icon_clicks += 1;
                    self.icon_deadline = None;
                } else if observation
                    .panel()
                    .await
                    .is_some_and(|panel| panel.verification)
                {
                    return Next::Verification;
                } else {
                    return Next::Missing;
                }
            }
            return Next::Wait;
        }
        let ready_until = *self.ready_until.get_or_insert(now + PARTICIPATE_WAIT_MS);
        if now >= ready_until {
            return Next::Skip("未核对到可参与的同一福袋");
        }
        if !eligible || panel.draw {
            return if eligible && panel.draw {
                Next::Skip("面板仍显示上一轮开奖")
            } else {
                Next::Wait
            };
        }
        if self.participation_after.is_none() && now >= self.sample_after {
            let snapshot = stats(&panel.text);
            if let Some(countdown) = snapshot.countdown {
                self.samples.push((countdown, now, snapshot));
            }
            self.sample_attempts += 1;
            self.sample_after = now + SAMPLE_WAIT_MS;
            if self.sample_attempts == 3 {
                if self.samples.is_empty() {
                    return Next::Skip("未获取到当前福袋的倒计时");
                }
                self.samples.sort_by_key(|sample| sample.0);
                let (seconds, at, stats) = &self.samples[self.samples.len() / 2];
                if !panel.joined
                    && let (Some(min), Some(bags), Some(participants)) =
                        (self.minimum, stats.bags, stats.participants)
                    && bags > 0
                    && participants > 0
                    && (bags as f64 / participants as f64) < min
                {
                    return Next::Skip("福袋面板概率低于二次筛选阈值");
                }
                let target = self
                    .precise
                    .filter(|_| !panel.joined)
                    .map_or(now, |target| {
                        let age = now.saturating_sub(*at) / 1000;
                        now.saturating_add(
                            seconds
                                .saturating_sub(age)
                                .saturating_sub(target)
                                .saturating_sub(1)
                                .max(0)
                                .saturating_mul(1000),
                        )
                    });
                self.participation_after = Some(target);
                if target > now {
                    self.ready_until = Some(target.saturating_add(PARTICIPATE_WAIT_MS));
                }
            }
        }
        if self.participation_after.is_some_and(|target| now >= target) {
            if panel.join || panel.joined {
                return Next::Prepare {
                    spend_diamond: false,
                };
            }
            if self.fans_club && observation.enrollment_visible().await {
                self.enrollment = Some(Enrollment::Pending);
                return Next::Prepare {
                    spend_diamond: true,
                };
            }
        }
        Next::Wait
    }

    async fn after_prepare(
        &mut self,
        observation: &LotteryObservation,
        panel: LotteryPanel,
        revision: Option<u64>,
        deadline: impl Fn() -> i64,
        now: i64,
    ) -> Next {
        let Some(revision) = revision else {
            return Next::Wait;
        };
        if let Some(enrollment) = self.enrollment {
            match enrollment {
                Enrollment::Pending => {
                    if now >= deadline() || panel.joined || panel.join {
                        return Next::Skip("未完成已登记的粉丝团加入操作");
                    }
                    if observation.enroll(revision, &deadline).await {
                        self.enrollment = Some(Enrollment::Waiting {
                            clicked: now_millis(),
                            checked: false,
                        });
                        self.last_icon = None;
                        return Next::Wait;
                    }
                    return if observation
                        .panel()
                        .await
                        .is_some_and(|panel| panel.verification)
                    {
                        Next::Verification
                    } else {
                        Next::Skip("未完成已登记的粉丝团加入操作")
                    };
                }
                Enrollment::Waiting { clicked, checked } => {
                    let enrollment_end = clicked.saturating_add(PARTICIPATE_WAIT_MS);
                    let until = || deadline().min(enrollment_end);
                    if now >= until() {
                        return Next::Skip("加入后未看到当前福袋的评论参与控件");
                    }
                    if now < clicked.saturating_add(ENROLL_CHECK_MS) {
                        return Next::Wait;
                    }
                    if !checked {
                        if self.check_balance && panel.insufficient_balance {
                            return Next::InsufficientBalance;
                        }
                        self.enrollment = Some(Enrollment::Waiting {
                            clicked,
                            checked: true,
                        });
                    }
                    if !panel.join {
                        if !panel.visible
                            && panel.icon
                            && self.last_icon.is_none_or(|at| now >= at + PANEL_LOAD_MS)
                        {
                            self.last_icon = Some(now);
                            observation
                                .click(LotteryControl::Icon, Some(revision), until)
                                .await;
                        }
                        return Next::Wait;
                    }
                    self.enrollment = None;
                }
            }
        }
        if let Some(clicked_at) = self.clicked_at {
            if now < clicked_at + REOPEN_WAIT_MS {
                return Next::Wait;
            }
            if self.reopened_at.is_none() {
                if !observation
                    .click(LotteryControl::Icon, Some(revision), &deadline)
                    .await
                {
                    return if observation
                        .panel()
                        .await
                        .is_some_and(|panel| panel.verification)
                    {
                        Next::Verification
                    } else {
                        Next::Skip("检查参与状态失败")
                    };
                }
                self.reopened_at = Some(now_millis());
                return Next::Wait;
            }
            if panel.joined {
                return Next::Joined(now);
            }
            if self
                .reopened_at
                .is_some_and(|reopened| now >= reopened + PANEL_LOAD_MS)
            {
                return Next::Skip("检查参与状态失败");
            }
            return Next::Wait;
        }
        if panel.joined {
            return Next::Joined(now);
        }
        if now >= deadline() {
            return Next::Skip("点击参与福袋失败");
        }
        if panel.join {
            if observation
                .click(LotteryControl::Join, Some(revision), deadline)
                .await
            {
                self.clicked_at = Some(now);
            } else if observation
                .panel()
                .await
                .is_some_and(|panel| panel.verification)
            {
                return Next::Verification;
            } else {
                return Next::Skip("点击参与福袋失败");
            }
        }
        Next::Wait
    }
}
