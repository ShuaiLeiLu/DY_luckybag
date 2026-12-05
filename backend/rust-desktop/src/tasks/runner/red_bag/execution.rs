use tokio::time::{Instant, sleep_until};

use super::*;
use crate::browser::{LotteryEvent, LotteryObservation, LotteryResponse, RedBagPanel, RedBagRoom};
use crate::tasks::runner::{
    room::{Observed, Outcome, Round, Stage, VERIFICATION_MESSAGE},
    *,
};

const POLL: Duration = Duration::from_millis(150);
const DRAW_POLL: Duration = Duration::from_millis(250);
const CHANGED: &str = "抢包后未能核对当前红包";
const NO_DRAW: &str = "未在当前红包面板确认开奖";

#[derive(Debug)]
enum Fault {
    Changed,
    Stop,
    Verification,
    Balance,
    Preparation(Outcome),
    Unconfirmed(&'static str),
}

struct Seen {
    detail: Detail,
    revision: u64,
}

struct Worker<'a, 'round> {
    round: &'a mut Round<'round>,
    browser: &'a RedBagRoom,
    observation: &'a mut LotteryObservation,
    cancelled: &'a mut watch::Receiver<bool>,
    stage: Stage,
    expiry: Instant,
    snapshot_deadline: Option<i64>,
    temporary_deadline: Option<Instant>,
    latest: Option<Seen>,
    watch_draw: bool,
    draw_changed: bool,
    draw_cleared: bool,
}

fn from_millis(epoch: i64) -> Instant {
    Instant::now() + Duration::from_millis(epoch.saturating_sub(now_millis()).max(0) as u64)
}

impl Round<'_> {
    pub(in crate::tasks::runner) async fn observe_red_bag(
        &mut self,
        browser: RedBagRoom,
        cancelled: &mut watch::Receiver<bool>,
        observation: &mut LotteryObservation,
    ) -> Observed {
        let mut worker = Worker {
            browser: &browser,
            observation,
            cancelled,
            stage: Stage::Waiting,
            expiry: from_millis(self.room.end_time.saturating_mul(1000)),
            snapshot_deadline: self.state.deadline(),
            temporary_deadline: None,
            latest: None,
            watch_draw: false,
            draw_changed: false,
            draw_cleared: false,
            round: self,
        };
        match worker.execute().await {
            Ok(draw) => {
                let mut fields = worker.round.identity();
                fields["receiptSource"] = json!("dom");
                fields["retryReceipt"] = json!(true);
                if let Some(prize) = draw.prize {
                    fields["prize"] = prize;
                }
                Observed::Draw(draw.status, fields)
            }
            Err(Fault::Verification) => Observed::Exception("verification", VERIFICATION_MESSAGE),
            Err(Fault::Balance) => Observed::Exception("insufficientBalance", ""),
            Err(Fault::Preparation(outcome)) => Observed::Finished(outcome),
            Err(Fault::Unconfirmed(reason)) => Observed::Unconfirmed(worker.stage, reason),
            Err(Fault::Changed) => {
                let reason = match worker.stage {
                    Stage::Waiting => "领取前红包或面板已更换",
                    Stage::Prepared => CHANGED,
                    Stage::Joined => NO_DRAW,
                };
                Observed::Unconfirmed(worker.stage, reason)
            }
            Err(Fault::Stop) => Observed::Finished(Outcome::Stopped),
        }
    }
}

impl<'a, 'round> Worker<'a, 'round> {
    fn deadline(&self, until: Instant) -> Instant {
        effective_deadline(self.round.work, self.snapshot_deadline)
            .into_iter()
            .map(from_millis)
            .chain(self.temporary_deadline)
            .fold(until, Instant::min)
    }

    fn active(&self) -> Result<(), Fault> {
        if !current(self.round.workspace, self.round.work, self.cancelled)
            || schedule_expired(self.round.work, self.snapshot_deadline)
        {
            return Err(Fault::Stop);
        }
        if !self.observation.in_room() {
            return Err(Fault::Changed);
        }
        Ok(())
    }

    async fn receive(&mut self, response: LotteryResponse) {
        if response.started_ms < self.round.started_ms {
            diag::record(format!(
                "rb_detail_stale task={} web_rid={} started={} round_started={}",
                self.round.work.member.id,
                self.round.room.web_rid,
                response.started_ms,
                self.round.started_ms
            ));
            return;
        }
        let room = self.round.room;
        let detail = self
            .observation
            .body(&response)
            .await
            .map_or(Detail::Unknown, |body| {
                decode_detail(
                    &body,
                    &room.red_bag_id,
                    room.end_time,
                    self.round.started_ms / 1000,
                )
            });
        diag::record(format!(
            "rb_detail task={} web_rid={} rev={} detail={detail:?} expected_subtype={}",
            self.round.work.member.id, room.web_rid, response.revision, room.red_bag_sub_type
        ));
        if self.watch_draw {
            match detail {
                Detail::Matched(_) => {}
                Detail::Empty if response.started_ms >= room.end_time.saturating_mul(1000) => {
                    self.draw_cleared = true;
                }
                _ => self.draw_changed = true,
            }
        }
        if response.revision != 0
            && self
                .latest
                .as_ref()
                .is_none_or(|seen| seen.revision <= response.revision)
        {
            self.latest = Some(Seen {
                detail,
                revision: response.revision,
            });
        }
    }

    async fn room_state(&mut self) -> Result<crate::browser::RedBagRoomState, Fault> {
        self.active()?;
        while let Some(event) = self.observation.try_next() {
            match event {
                LotteryEvent::Response(reply) => self.receive(reply).await,
                LotteryEvent::LeftRoom => return Err(Fault::Changed),
            }
        }
        let state = self.browser.snapshot().await.ok_or(Fault::Changed)?;
        if state.verification {
            return Err(Fault::Verification);
        }
        self.active()?;
        Ok(state)
    }

    fn current_detail(&self) -> Option<&Seen> {
        self.latest.as_ref().filter(|seen| {
            matches!(seen.detail, Detail::Matched(Some(subtype)) if subtype == self.round.room.red_bag_sub_type)
                && self.observation.current_detail(seen.revision)
        })
    }

    fn click_deadline(&self, until: Instant) -> Option<Instant> {
        let deadline = self.deadline(until);
        (self.active().is_ok() && Instant::now() < deadline && self.current_detail().is_some())
            .then_some(deadline)
    }

    async fn hold(&mut self, until: Instant) -> Result<(), Fault> {
        let until = self.temporary_deadline.map_or(until, |end| until.min(end));
        tokio::select! {
            biased;
            _ = self.cancelled.wait_for(|stop| *stop) => return Err(Fault::Stop),
            _ = schedule_ended(self.round.work, self.snapshot_deadline) => return Err(Fault::Stop),
            _ = sleep_until(until) => {}
        }
        self.active()
    }

    async fn poll(&mut self, until: Instant, interval: Duration) -> Result<(), Fault> {
        let until = self.deadline(until).min(Instant::now() + interval);
        let event = tokio::select! {
            biased;
            _ = self.cancelled.wait_for(|stop| *stop) => return Err(Fault::Stop),
            _ = schedule_ended(self.round.work, self.snapshot_deadline) => return Err(Fault::Stop),
            event = timeout(until.saturating_duration_since(Instant::now()), self.observation.next()) => event,
        };
        match event {
            Ok(Some(LotteryEvent::Response(reply))) => self.receive(reply).await,
            Ok(Some(LotteryEvent::LeftRoom) | None) => return Err(Fault::Changed),
            Err(_) => {}
        }
        self.active()
    }

    async fn open_panel(&mut self) -> Result<RedBagPanel<'a>, Fault> {
        let browser = self.browser;
        let configured = self.round.assignment.red_bag_find_timeout_seconds;
        let icon_wait = Duration::from_secs(if configured > 0 { configured } else { 10 } as u64);
        for attempt in 0..3 {
            let mut reveal = within(self.expiry, icon_wait);
            loop {
                let live = self.room_state().await?;
                if live.shell_visible
                    && let Some(panel) = browser.capture_panel().await
                    && panel.read().await.is_some_and(|panel| panel.visible)
                {
                    return Ok(panel);
                }
                if Instant::now() >= reveal {
                    diag::record(format!(
                        "rb_open_timeout task={} web_rid={} attempt={attempt} icon={} shell_visible={} verif={}",
                        self.round.work.member.id,
                        self.round.room.web_rid,
                        live.icon,
                        live.shell_visible,
                        live.verification
                    ));
                    return Err(Fault::Unconfirmed("未打开红包面板"));
                }
                if attempt == 0 && live.shell_visible {
                    break;
                }
                if live.icon {
                    if !self.browser.click_icon(self.deadline(reveal)).await {
                        self.room_state().await?;
                        return Err(Fault::Unconfirmed("点击红包失败，更换直播间"));
                    }
                    break;
                }
                self.poll(reveal, POLL).await?;
            }
            reveal = self.expiry.min(Instant::now() + Duration::from_secs(5));
            loop {
                self.room_state().await?;
                if let Some(panel) = browser.capture_panel().await
                    && panel.read().await.is_some_and(|panel| panel.visible)
                {
                    return Ok(panel);
                }
                if Instant::now() >= reveal {
                    break;
                }
                self.poll(reveal, POLL).await?;
            }
            if attempt < 2 {
                self.hold(self.expiry.min(Instant::now() + Duration::from_secs(2)))
                    .await?;
            }
        }
        Err(Fault::Unconfirmed("多次点击红包后仍未出现，更换直播间"))
    }

    fn terms(&self, parts: &[String]) -> Result<Participation<'round>, PanelError> {
        let parts = parts.iter().map(String::as_str).collect::<Vec<_>>();
        participation(
            &parts,
            &self.round.room.red_bag_sub_type,
            self.round.assignment.red_bag_panel_max_remaining,
        )
    }

    async fn ready_to_prepare(
        &mut self,
        initial: RedBagPanel<'a>,
    ) -> Result<(RedBagPanel<'a>, Participation<'round>), Fault> {
        let browser = self.browser;
        let marker_until = self.expiry.min(Instant::now() + Duration::from_secs(10));
        let mut ready_until = None;
        let mut replacement = None;
        let mut last_claim_count = 0usize;
        let mut last_claim_visible = false;
        let mut last_parts: Vec<String> = Vec::new();
        let mut last_terms_err: Option<PanelError> = None;
        let mut last_trial_failed = false;
        loop {
            self.room_state().await?;
            let mut state = replacement.as_ref().unwrap_or(&initial).read().await;
            if state.is_none() {
                replacement = browser.capture_panel().await;
                if let Some(panel) = &replacement {
                    state = panel.read().await;
                }
            }
            let panel = replacement.as_ref().unwrap_or(&initial);
            if let Some(state) = state {
                last_claim_count = state.claim_count;
                last_claim_visible = state.claim_visible;
                last_parts = state.parts.clone();
                if state.claim_count == 0
                    && state.parts.iter().any(|part| part.contains("红包已抢光"))
                {
                    diag::record(format!(
                        "rb_sold_out task={} web_rid={} parts={:?}",
                        self.round.work.member.id, self.round.room.web_rid, state.parts
                    ));
                    return Err(Fault::Unconfirmed("红包已抢光"));
                }
                if state.claim_count >= 1 {
                    let until = *ready_until.get_or_insert_with(|| {
                        self.expiry.min(Instant::now() + Duration::from_secs(10))
                    });
                    if state.claim_visible && self.current_detail().is_some() {
                        match self.terms(&state.parts) {
                            Ok(terms) => {
                                if panel
                                    .trial_claim(until.min(Instant::now() + DRAW_POLL))
                                    .await
                                {
                                    self.room_state().await?;
                                    let current = panel.read().await.ok_or(Fault::Changed)?;
                                    if self.current_detail().is_none()
                                        || !current.claim_visible
                                        || self.terms(&current.parts) != Ok(terms)
                                    {
                                        return Err(Fault::Changed);
                                    }
                                    if current.countdown.is_some()
                                        || panel_draw(&current.parts).is_some()
                                    {
                                        return Err(Fault::Unconfirmed(
                                            "红包面板已有倒计时或开奖提示",
                                        ));
                                    }
                                    diag::record(format!(
                                        "rb_ready task={} web_rid={} terms={terms:?}",
                                        self.round.work.member.id, self.round.room.web_rid
                                    ));
                                    return Ok((replacement.unwrap_or(initial), terms));
                                }
                                last_trial_failed = true;
                            }
                            Err(
                                error @ (PanelError::Expired
                                | PanelError::TooEarly
                                | PanelError::LikesPending),
                            ) => {
                                diag::record(format!(
                                    "rb_terms_reject task={} web_rid={} err={error:?} parts={:?}",
                                    self.round.work.member.id, self.round.room.web_rid, state.parts
                                ));
                                return Err(Fault::Unconfirmed(error.message()));
                            }
                            Err(error) => {
                                last_terms_err = Some(error);
                            }
                        }
                    }
                }
            }
            let until = ready_until.unwrap_or(marker_until);
            if Instant::now() >= until {
                let reason = if ready_until.is_some() {
                    "未核对到可领取的同一红包"
                } else {
                    "未找到当前红包的领取控件"
                };
                diag::record(format!(
                    "rb_ready_timeout task={} web_rid={} reason={reason} claim_count={last_claim_count} claim_visible={last_claim_visible} has_detail={} latest={:?} terms_err={last_terms_err:?} trial_failed={last_trial_failed} parts={last_parts:?}",
                    self.round.work.member.id,
                    self.round.room.web_rid,
                    self.current_detail().is_some(),
                    self.latest
                        .as_ref()
                        .map(|seen| (seen.revision, seen.detail))
                ));
                return Err(Fault::Unconfirmed(reason));
            }
            self.poll(until, POLL).await?;
        }
    }

    async fn execute(&mut self) -> Result<Draw, Fault> {
        let room = self.round.room;
        if ![room.room_id.as_str(), room.red_bag_id.as_str()]
            .into_iter()
            .all(|id| (1..=20).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return Err(Fault::Unconfirmed("红包已结束或缺少活动编号"));
        }
        let delay = sample_seconds(self.round.assignment.before_join_wait)
            .map_err(|_| Fault::Unconfirmed("领取前等待结束时活动已不可用"))?
            .unwrap_or_default()
            .max(0) as u64;
        self.hold(within(self.expiry, Duration::from_secs(delay)))
            .await?;
        if Instant::now() >= self.expiry {
            return Err(Fault::Unconfirmed("领取前等待结束时活动已不可用"));
        }
        let initial = self.open_panel().await?;
        let (panel, terms) = self.ready_to_prepare(initial).await?;
        self.prepare(terms).await?;
        self.claim(&panel, terms).await?;
        let read_at = self.joined(&panel).await?;
        self.read_result(&panel, read_at).await
    }

    async fn prepare(&mut self, terms: Participation<'_>) -> Result<(), Fault> {
        self.active()?;
        let mut fields = self.round.identity();
        if !self.round.assignment.assignment_key.is_empty() {
            fields["assignmentKey"] = json!(self.round.assignment.assignment_key);
        }
        fields["redBagSubType"] = json!(terms.subtype);
        fields["redBagPanel"] =
            json!({"prizeCount":terms.prize_count,"copiesCount":terms.copies_count});
        if terms.spend_diamonds > 0 {
            fields["spendDiamonds"] = json!(terms.spend_diamonds);
        }
        let result = self
            .round
            .prepare(self.cancelled, fields)
            .await
            .map_err(Fault::Preparation)?;
        self.stage = Stage::Prepared;
        if let Some(deadline) = result.data.get("scheduleDeadline") {
            self.snapshot_deadline = deadline.as_str().and_then(clock_millis);
        }
        self.temporary_deadline = self.round.temporary_deadline(&result).map(from_millis);
        Ok(())
    }

    async fn claim(
        &mut self,
        panel: &RedBagPanel<'_>,
        terms: Participation<'_>,
    ) -> Result<(), Fault> {
        let live = self.room_state().await?;
        let state = panel.read().await.ok_or(Fault::Changed)?;
        if self.current_detail().is_none()
            || Instant::now() >= self.deadline(self.expiry)
            || !state.claim_visible
            || state.countdown.is_some()
            || panel_draw(&state.parts).is_some()
        {
            return Err(Fault::Unconfirmed("领取前红包或面板已更换"));
        }
        let current_terms = self
            .terms(&state.parts)
            .map_err(|error| Fault::Unconfirmed(error.message()))?;
        if current_terms != terms {
            return Err(Fault::Unconfirmed(PanelError::CostUnconfirmed.message()));
        }
        let gift = match (terms.spend_diamonds, terms.subtype) {
            (1, "heart_diamond") => Some("送小心心"),
            (1, "popular_gift") => Some("送人气票"),
            _ => None,
        };
        if gift.is_some() && state.confirmation_count != 0 {
            return Err(Fault::Unconfirmed("抢包前已有送礼确认控件"));
        }
        let club = terms.spend_diamonds == 1
            && terms.subtype == "fansclub_gift"
            && live.fans_club_frames == 0;
        self.active()?;
        if !panel.click_claim(|| self.click_deadline(self.expiry)).await {
            self.room_state().await?;
            diag::record(format!(
                "rb_claim_click_failed task={} web_rid={}",
                self.round.work.member.id, self.round.room.web_rid
            ));
            return Err(Fault::Unconfirmed("红包领取控件未完成点击"));
        }
        diag::record(format!(
            "rb_claim_clicked task={} web_rid={} spend={}",
            self.round.work.member.id, self.round.room.web_rid, terms.spend_diamonds
        ));
        self.after_click(panel, Duration::from_secs(1), terms.spend_diamonds == 1)
            .await?;
        if gift.is_some() || club {
            self.finish_gift(panel, terms, gift).await?;
        }
        self.room_state().await?;
        self.watch_draw = true;
        Ok(())
    }

    async fn after_click(
        &mut self,
        panel: &RedBagPanel<'_>,
        duration: Duration,
        balance: bool,
    ) -> Result<(), Fault> {
        self.hold(within(self.expiry, duration)).await?;
        let state = self.room_state().await?;
        if self.current_detail().is_none()
            || Instant::now() >= self.deadline(self.expiry)
            || panel.read().await.is_none()
        {
            return Err(Fault::Changed);
        }
        if balance && !self.round.assignment.disable_balance_check && state.insufficient_balance {
            return Err(Fault::Balance);
        }
        Ok(())
    }

    async fn finish_gift(
        &mut self,
        panel: &RedBagPanel<'_>,
        terms: Participation<'_>,
        gift: Option<&'static str>,
    ) -> Result<(), Fault> {
        let payment = within(self.expiry, Duration::from_secs(8));
        let find = if gift.is_some() {
            within(payment, Duration::from_secs(2))
        } else {
            payment
        };
        let mut club_sent = false;
        while Instant::now() < self.deadline(find) {
            self.room_state().await?;
            let state = panel.read().await.ok_or(Fault::Changed)?;
            if self.current_detail().is_none() {
                return Err(Fault::Changed);
            }
            if state.countdown.is_some() {
                break;
            }
            if let Some(gift) = gift {
                if state
                    .confirmation_text
                    .as_deref()
                    .is_some_and(|text| gift_confirmation_matches(text, gift))
                    && let Some(control) = panel.confirmation().await
                    && gift_confirmation_matches(&control.text, gift)
                {
                    self.active()?;
                    if self.current_detail().is_some()
                        && control.click(|| self.click_deadline(payment)).await
                    {
                        self.after_click(panel, Duration::from_secs(2), true)
                            .await?;
                    }
                    break;
                }
            } else if !club_sent {
                if let Some(control) = panel.fans_club_gift().await
                    && gift_confirmation_matches(&control.text, "送灯牌")
                {
                    self.active()?;
                    club_sent = self.current_detail().is_some()
                        && control.click(|| self.click_deadline(payment)).await;
                    if !club_sent {
                        break;
                    }
                    self.after_click(panel, Duration::from_secs(2), true)
                        .await?;
                }
            } else if state.claim_visible
                && self.terms(&state.parts).is_ok_and(|current| {
                    current.spend_diamonds == 0
                        && current.subtype == terms.subtype
                        && current.prize_count == terms.prize_count
                })
            {
                self.active()?;
                if self.current_detail().is_some()
                    && panel
                        .click_claim_with_timeout(Duration::from_secs(2), || {
                            self.click_deadline(payment)
                        })
                        .await
                {
                    self.after_click(panel, Duration::from_secs(1), false)
                        .await?;
                }
                break;
            }
            self.poll(find, POLL).await?;
        }
        Ok(())
    }

    async fn joined(&mut self, panel: &RedBagPanel<'_>) -> Result<Instant, Fault> {
        let mut until = within(self.expiry, Duration::from_secs(3));
        let mut found = false;
        loop {
            if Instant::now() >= self.deadline(until) {
                return self.no_countdown(panel).await;
            }
            self.room_state().await?;
            let state = panel.read().await.ok_or(Fault::Changed)?;
            if self.current_detail().is_none() {
                return Err(Fault::Changed);
            }
            if !found && state.countdown_present {
                found = true;
                until = within(self.expiry, Duration::from_secs(3));
            }
            if let Some(clock) = state.countdown {
                let now = now_millis();
                if now >= self.round.room.end_time.saturating_mul(1000)
                    || Instant::now() >= self.deadline(self.expiry)
                {
                    return Err(Fault::Unconfirmed("确认参与时红包或面板已更换"));
                }
                self.active()?;
                let end = self.expiry + Duration::from_secs(20);
                let delay = draw_delay_seconds(&clock)
                    .min(end.saturating_duration_since(Instant::now()).as_secs_f64());
                let read_at = (Instant::now() + Duration::from_secs_f64(delay)).max(self.expiry);
                let mut fields = self.round.identity();
                fields["receiptSource"] = json!("dom");
                fields["joinedObservedAt"] = json!(now);
                fields["retryReceipt"] = json!(true);
                self.round.send_join(fields, self.snapshot_deadline).await;
                self.stage = Stage::Joined;
                return Ok(read_at);
            }
            self.poll(until, POLL).await?;
        }
    }

    async fn no_countdown(&mut self, panel: &RedBagPanel<'_>) -> Result<Instant, Fault> {
        let read_at = Instant::now() + Duration::from_secs(5);
        if read_at >= self.expiry && read_at < self.deadline(self.expiry + Duration::from_secs(20))
        {
            self.hold(read_at).await?;
            self.room_state().await?;
            if !self.draw_changed
                && let Some(state) = panel.read().await
                && let Some(draw) = panel_draw(&state.parts)
            {
                return Err(Fault::Unconfirmed(if draw.status == "won" {
                    "未看到抢包后的倒计时，当前红包面板显示中奖"
                } else {
                    "未看到抢包后的倒计时，当前红包面板显示未中奖"
                }));
            }
        }
        Err(Fault::Unconfirmed("未在当前红包看到抢包后的倒计时"))
    }

    async fn read_result(
        &mut self,
        panel: &RedBagPanel<'_>,
        read_at: Instant,
    ) -> Result<Draw, Fault> {
        let until = self.expiry + Duration::from_secs(20);
        while Instant::now() < self.deadline(until) {
            self.room_state().await?;
            if self.draw_changed {
                break;
            }
            let state = panel.read().await.ok_or(Fault::Changed)?;
            if Instant::now() >= read_at
                && Instant::now() < self.deadline(until)
                && self
                    .latest
                    .as_ref()
                    .is_some_and(|seen| self.observation.current_detail(seen.revision))
                && (self.draw_cleared
                    || self
                        .latest
                        .as_ref()
                        .is_some_and(|seen| matches!(seen.detail, Detail::Matched(_))))
                && let Some(draw) = panel_draw(&state.parts)
            {
                return Ok(draw);
            }
            self.poll(until, DRAW_POLL).await?;
        }
        Err(Fault::Unconfirmed(NO_DRAW))
    }
}

fn within(until: Instant, duration: Duration) -> Instant {
    Instant::now()
        .checked_add(duration)
        .map_or(until, |at| at.min(until))
}

fn panel_draw(parts: &[String]) -> Option<Draw> {
    let parts = parts.iter().map(String::as_str).collect::<Vec<_>>();
    decode_draw(&parts)
}
