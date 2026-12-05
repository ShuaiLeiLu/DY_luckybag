mod participation;

use participation::{Next, POLL, Participation};
use sha2::{Digest, Sha256};

use super::room::{Observed, Outcome, Round, Stage, VERIFICATION_MESSAGE};
use super::*;
use crate::browser::{
    LotteryDraw, LotteryEvent, LotteryObservation, LotteryReply, LotteryResponse,
};

#[derive(Default)]
struct PanelReceipt {
    loss_until: Option<i64>,
    prize_until: Option<i64>,
    result: Option<(&'static str, Value, i64)>,
}

impl PanelReceipt {
    fn observe(&mut self, panel: LotteryDraw, now: i64, until: i64) {
        if self.result.is_some() || !panel.current {
            return;
        }
        let loss_until = *self.loss_until.get_or_insert(now + 3000);
        if panel.lost && !panel.won {
            self.result = Some(("lost", Value::Null, (now + 5000).min(until)));
        } else if panel.won && !panel.lost && now >= loss_until {
            let prize_until = *self.prize_until.get_or_insert(now + 3000);
            let prize = if let Some(name) = panel.item {
                Some(json!({"kind":"item","name":name,"quantity":1}))
            } else if now >= prize_until || now >= until {
                panel
                    .diamonds
                    .map(|count| json!({"kind":"diamond","quantity":count}))
                    .or_else(|| (now >= prize_until + 3000 || now >= until).then_some(Value::Null))
            } else {
                None
            };
            if let Some(prize) = prize {
                self.result = Some(("won", prize, (now + 5000).min(until)));
            }
        }
    }
}

impl Round<'_> {
    pub(super) async fn observe(
        &mut self,
        cancelled: &mut watch::Receiver<bool>,
        observation: &mut LotteryObservation,
    ) -> Observed {
        let end = self.room.end_time.saturating_mul(1000);
        let mut stage = Stage::Waiting;
        let fans_club = self.room.fans_club_lottery();
        let Ok(mut participation) = Participation::new(self.assignment, fans_club, now_millis())
        else {
            return Observed::Finished(Outcome::Unobserved("参与等待的时间范围无效"));
        };
        let mut snapshot_deadline = self.state.deadline();
        let mut temporary_deadline = None;
        let mut detail = None;
        let mut joined_at = None;
        let mut pending_join = None;
        let mut pending_draw = None;
        let mut draw_at = end;
        let mut pinned_panel = false;
        let mut panel_receipt = PanelReceipt::default();
        let mut inspect_at = tokio::time::Instant::now();
        while current(self.workspace, self.work, cancelled) {
            let now = now_millis();
            let cutoff = if stage == Stage::Joined { draw_at } else { end };
            let cutoff = cutoff.saturating_add(stage.grace());
            let task_deadline = effective_deadline(self.work, snapshot_deadline);
            let stop_at = task_deadline
                .into_iter()
                .chain(temporary_deadline)
                .fold(cutoff, i64::min);
            let left = Duration::from_millis(stop_at.saturating_sub(now).max(0) as u64);
            if left.is_zero() {
                if task_deadline.is_some_and(|deadline| deadline <= now) {
                    return Observed::Finished(Outcome::Stopped);
                }
                if temporary_deadline.is_some_and(|deadline| deadline <= now) {
                    let reason = match stage {
                        Stage::Joined => "未在当前福袋面板确认开奖",
                        _ if participation.clicked_at.is_some() => "检查参与状态失败",
                        _ => "参与前房间或福袋已更换",
                    };
                    return Observed::Unconfirmed(stage, reason);
                }
                return Observed::Unconfirmed(stage, "活动结束");
            }
            if now >= draw_at
                && stage == Stage::Joined
                && detail.is_some_and(|revision| observation.current_detail(revision))
                && let Some((status, fields)) = pending_draw.take()
            {
                return Observed::Draw(status, fields);
            }
            if stage == Stage::Joined && now >= draw_at && tokio::time::Instant::now() >= inspect_at
            {
                inspect_at = tokio::time::Instant::now() + Duration::from_millis(250);
                if observation
                    .panel()
                    .await
                    .is_some_and(|panel| panel.verification)
                {
                    return Observed::Exception("verification", VERIFICATION_MESSAGE);
                }
                if pinned_panel
                    && detail.is_some_and(|revision| observation.current_detail(revision))
                    && let Some(panel) = observation.draw().await.filter(|draw| draw.current)
                {
                    panel_receipt.observe(panel, now, cutoff);
                    if let Some((status, prize, _)) =
                        panel_receipt.result.take_if(|entry| now >= entry.2)
                    {
                        let mut fields = self.identity();
                        fields["receiptSource"] = json!("dom");
                        fields["retryReceipt"] = json!(true);
                        if !prize.is_null() {
                            fields["prize"] = prize;
                        }
                        return Observed::Draw(status, fields);
                    }
                }
            }
            if stage != Stage::Joined && tokio::time::Instant::now() >= inspect_at {
                let next = if now >= participation.ready_at() {
                    if let Some(panel) = observation.panel().await {
                        participation
                            .step(
                                observation,
                                panel,
                                detail,
                                stage == Stage::Prepared,
                                || {
                                    effective_deadline(self.work, snapshot_deadline)
                                        .into_iter()
                                        .chain(temporary_deadline)
                                        .fold(end, i64::min)
                                },
                                now,
                            )
                            .await
                    } else {
                        Next::Wait
                    }
                } else {
                    Next::Wait
                };
                if self.work.schedule.is_some() && schedule_expired(self.work, snapshot_deadline) {
                    return Observed::Finished(Outcome::Stopped);
                }
                inspect_at = tokio::time::Instant::now() + POLL;
                match next {
                    Next::Wait => {}
                    Next::Verification => {
                        return Observed::Exception("verification", VERIFICATION_MESSAGE);
                    }
                    Next::Missing => {
                        diag::record(format!(
                            "lot_missing task={} web_rid={} activity={}",
                            self.work.member.id, self.room.web_rid, self.room.lottery_id
                        ));
                        return Observed::Exception("missingLottery", "直播间看不到福袋图标");
                    }
                    Next::InsufficientBalance => {
                        return Observed::Exception("insufficientBalance", "");
                    }
                    Next::Skip(reason) => {
                        diag::record(format!(
                            "lot_skip task={} web_rid={} activity={} detail={detail:?} reason={reason}",
                            self.work.member.id, self.room.web_rid, self.room.lottery_id
                        ));
                        return Observed::Unconfirmed(stage, reason);
                    }
                    Next::Prepare { spend_diamond } => {
                        let mut fields = self.identity();
                        if !self.assignment.assignment_key.is_empty() {
                            fields["assignmentKey"] = json!(self.assignment.assignment_key);
                        }
                        if fans_club {
                            fields["fansClubLottery"] = json!(true);
                        }
                        if spend_diamond {
                            fields["spendDiamonds"] = json!(1);
                        }
                        let reply = match self.prepare(cancelled, fields).await {
                            Ok(reply) => reply,
                            Err(outcome) => return Observed::Finished(outcome),
                        };
                        if let Some(deadline) = reply.data.get("scheduleDeadline") {
                            snapshot_deadline = deadline.as_str().and_then(clock_millis);
                        }
                        temporary_deadline = self.temporary_deadline(&reply);
                        stage = Stage::Prepared;
                        inspect_at = tokio::time::Instant::now();
                    }
                    Next::Joined(at) => {
                        joined_at.get_or_insert(at);
                    }
                }
            }
            if stage == Stage::Prepared
                && let Some(observed) = joined_at
                && detail.is_some_and(|revision| observation.current_detail(revision))
            {
                let now = now_millis();
                if temporary_deadline.is_some_and(|deadline| deadline <= now) {
                    continue;
                }
                let fields = if pending_join.is_some() {
                    pending_join.clone()
                } else if participation.clicked_at.is_none()
                    || now >= observed.saturating_add(8000).min(end)
                {
                    if observed >= end {
                        return Observed::Unconfirmed(
                            stage,
                            "福袋截止后出现参与标记，缺少截止前的参与回执",
                        );
                    }
                    let mut fields = self.identity();
                    fields["receiptSource"] = json!("dom");
                    fields["joinedObservedAt"] = json!(observed);
                    fields["retryReceipt"] = json!(true);
                    Some(fields)
                } else {
                    None
                };
                if let Some(fields) = fields {
                    pinned_panel = observation
                        .capture_joined_panel(fields["receiptSource"] == "platform")
                        .await;
                    if !detail.is_some_and(|revision| observation.current_detail(revision)) {
                        continue;
                    }
                    if !pinned_panel && fields["receiptSource"] == "dom" {
                        return Observed::Unconfirmed(stage, "确认参与时福袋面板已更换");
                    }
                    draw_at = participation.draw_read_at(observed, end);
                    self.send_join(fields, snapshot_deadline).await;
                    stage = Stage::Joined;
                    continue;
                }
            }
            let now_tick = tokio::time::Instant::now();
            let until_inspection = if stage == Stage::Joined && now < draw_at {
                Duration::from_millis(draw_at.saturating_sub(now) as u64)
            } else {
                inspect_at.saturating_duration_since(now_tick)
            };
            let event = tokio::select! {
                biased;
                _ = cancelled.wait_for(|stop| *stop) => return Observed::Finished(Outcome::Stopped),
                _ = schedule_ended(self.work, snapshot_deadline), if self.work.schedule.is_some() => return Observed::Finished(Outcome::Stopped),
                event = timeout(left.min(until_inspection), observation.next()) => event,
            };
            let response = match event {
                Ok(Some(LotteryEvent::Response(response))) => response,
                Ok(Some(LotteryEvent::LeftRoom) | None) => {
                    let reason = match stage {
                        Stage::Waiting => "直播间已切换或活动已结束",
                        Stage::Prepared if participation.clicked_at.is_some() => "检查参与状态失败",
                        Stage::Prepared => "参与前房间或福袋已更换",
                        Stage::Joined => "未在当前福袋面板确认开奖",
                    };
                    return Observed::Unconfirmed(stage, reason);
                }
                Err(_) => continue,
            };
            if response.started_ms < self.started_ms {
                continue;
            }
            match response.kind {
                LotteryReply::Detail => {
                    let body = read_body(observation, &response, cancelled)
                        .await
                        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                        .filter(|body| body["status_code"] == 0);
                    let info = body
                        .as_ref()
                        .map(|body| &body["data"]["lottery_info"])
                        .filter(|info| matches_activity_info(info, self.room));
                    let club = info.and_then(fans_club_conditions);
                    if stage != Stage::Joined
                        && club.is_some_and(|club| club != fans_club)
                        && observation.current_detail(response.revision)
                    {
                        let message = if stage == Stage::Waiting {
                            "当前福袋与模板选择的类型不符"
                        } else {
                            "参与前未能确认当前福袋类型"
                        };
                        return Observed::Unconfirmed(stage, message);
                    }
                    let matching = if stage == Stage::Joined {
                        info.is_some()
                    } else {
                        club == Some(fans_club)
                    };
                    let cleared = stage == Stage::Joined
                        && response.started_ms >= end
                        && body
                            .as_ref()
                            .and_then(|body| body["data"].get("lottery_info"))
                            .is_some_and(Value::is_null);
                    detail = (matching || cleared).then_some(response.revision);
                    diag::record(format!(
                        "lot_detail task={} web_rid={} activity={} rev={} matching={matching} cleared={cleared} club={club:?} expected_fans={fans_club}",
                        self.work.member.id,
                        self.room.web_rid,
                        self.room.lottery_id,
                        response.revision
                    ));
                    if stage == Stage::Waiting
                        && body.is_some()
                        && info.is_none()
                        && observation.current_detail(response.revision)
                    {
                        return Observed::Unconfirmed(stage, "当前直播间福袋已结束或已更换");
                    }
                    if stage == Stage::Joined && !matching && !cleared {
                        return Observed::Unconfirmed(stage, "未在当前福袋面板确认开奖");
                    }
                }
                LotteryReply::Joined
                    if stage == Stage::Prepared
                        && response.started_ms < end
                        && participation
                            .clicked_at
                            .is_some_and(|clicked| response.started_ms >= clicked)
                        && pending_join.is_none() =>
                {
                    let Some(bytes) = read_body(observation, &response, cancelled).await else {
                        continue;
                    };
                    if valid_join(&bytes) {
                        let mut fields = self.platform_receipt(&bytes);
                        fields["joinedObservedAt"] = json!(response.started_ms);
                        pending_join = Some(fields);
                    }
                }
                LotteryReply::Draw if stage != Stage::Waiting && pending_draw.is_none() => {
                    let Some(bytes) = read_body(observation, &response, cancelled).await else {
                        continue;
                    };
                    if let Some(draw) = decode_draw(&bytes, self.room) {
                        let mut fields = self.platform_receipt(&bytes);
                        if let Some(prize) = draw.prize {
                            fields["prize"] = prize;
                        }
                        pending_draw = Some((draw.status, fields));
                    }
                }
                _ => {}
            }
        }
        Observed::Finished(Outcome::Stopped)
    }

    fn platform_receipt(&self, bytes: &[u8]) -> Value {
        let mut receipt = self.identity();
        receipt["receiptSource"] = json!("platform");
        receipt["platformReceiptHash"] = json!(format!("{:x}", Sha256::digest(bytes)));
        receipt["retryReceipt"] = json!(true);
        receipt
    }
}

async fn read_body(
    observation: &LotteryObservation,
    response: &LotteryResponse,
    cancelled: &mut watch::Receiver<bool>,
) -> Option<Vec<u8>> {
    tokio::select! {
        biased;
        _ = cancelled.wait_for(|stop| *stop) => None,
        body = observation.body(response) => body,
    }
}

fn integer(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_str()?.parse().ok())
}

fn matches_id(value: &Value, wanted: &str) -> bool {
    match value {
        Value::String(value) => value == wanted,
        Value::Number(value) => value.as_str() == wanted,
        _ => false,
    }
}

fn room_matches(info: &Value, room: &Room) -> bool {
    ["room_id", "room_id_str"]
        .into_iter()
        .all(|field| info[field].is_null() || matches_id(&info[field], &room.room_id))
}

fn matches_activity_info(info: &Value, room: &Room) -> bool {
    matches_id(&info["lottery_id_str"], &room.lottery_id)
        && integer(&info["draw_time"]) == Some(room.end_time)
        && room_matches(info, room)
}

fn fans_club_conditions(info: &Value) -> Option<bool> {
    let conditions = info["conditions"].as_array()?;
    let mut seen = 0;
    for condition in conditions.iter().filter(|condition| !condition.is_null()) {
        seen |= match condition["type"].as_f64() {
            Some(3.0) => 1,
            Some(6.0) => 2,
            Some(7.0) => 4,
            Some(8.0) => 8,
            _ => return None,
        };
    }
    (seen != 0).then_some(seen != 3)
}

fn valid_join(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes).is_ok_and(|value| {
        value["status_code"].as_i64() == Some(0)
            && value["extra"]["now"].as_i64().is_some_and(|now| now > 0)
    })
}

struct Draw {
    status: &'static str,
    prize: Option<Value>,
}

fn decode_draw(bytes: &[u8], room: &Room) -> Option<Draw> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let data = &value["data"];
    let info = &data["lottery_info"];
    let drawn = integer(&info["real_draw_time"])?;
    let observed = value["extra"]["now"].as_i64()?;
    if value["status_code"].as_i64() != Some(0)
        || !matches_id(&info["lottery_id"], &room.lottery_id)
        || !room_matches(info, room)
        || drawn < room.end_time
        || observed / 1000 < drawn
        || !info["draw_time"].is_null()
            && !integer(&info["draw_time"]).is_some_and(|time| time == 0 || time == room.end_time)
    {
        return None;
    }
    let lucky = data.get("user_lucky_info")?;
    if lucky.is_null() || lucky == false || lucky == 0 || lucky == "" {
        return Some(Draw {
            status: "lost",
            prize: None,
        });
    }
    let quantity =
        integer(&lucky["grant_count"]).filter(|count| (1..=1_000_000_000).contains(count));
    let prize = match lucky["prize_type"].as_f64()? {
        1.0 => quantity.map(|count| json!({"kind":"diamond","quantity":count})),
        2.0 => {
            let name = info["prize_info"]["name"].as_str()?.trim();
            quantity
                .filter(|_| {
                    !name.is_empty()
                        && !name.contains('\0')
                        && name.chars().take(161).count() <= 160
                })
                .map(|count| json!({"kind":"item","name":name,"quantity":count}))
        }
        _ => return None,
    };
    Some(Draw {
        status: "won",
        prize,
    })
}

#[cfg(test)]
mod tests;
