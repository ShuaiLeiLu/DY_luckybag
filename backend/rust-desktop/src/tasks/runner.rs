mod account;
mod diag;
mod lottery;
mod red_bag;

pub(crate) use diag::record as diag_record;
mod room;

use std::time::{SystemTime, UNIX_EPOCH};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::DateTime;
use tokio::time::timeout;

use super::*;
use crate::browser::{RoomNavigationError, TaskPage};
use account::TaskBrowser;

const RECHECK: Duration = Duration::from_secs(5);
const RETRY_MIN: Duration = Duration::from_secs(5);
const MAX_RETRY: Duration = Duration::from_secs(30);

pub(super) async fn execute(workspace: Arc<Workspace>, work: Arc<Work>, account: AccountTarget) {
    let mut cancelled = work.cancel.subscribe();
    let mut page = None;
    if permit(&work, None).await {
        run(&workspace, &work, &account, &mut cancelled, &mut page).await;
    }
    if let Some(mut browser) = page {
        browser.stop_observing().await;
        match browser.action_on_exit(&workspace, &work).await {
            Some(OfflineAction::StopClose) => {
                if !workspace
                    .browsers
                    .close_round_window(&workspace, work.key.0, &account, Some(&browser.page))
                    .await
                    && !browser.keep_page_on_exit
                {
                    browser.page.close().await;
                }
            }
            None if !browser.keep_page_on_exit => browser.page.close().await,
            Some(OfflineAction::Stop) | None => (),
        }
    }
    workspace.tasks.finish(work.key);
    workspace
        .tasks
        .stop_collection_when_empty(&workspace, work.key.0);
}

async fn permit(work: &Work, snapshot: Option<i64>) -> bool {
    let permit = tokio::select! {
        biased;
        _ = schedule_ended(work, snapshot) => return false,
        permit = work.ready.acquire() => permit,
    };
    match permit {
        Ok(permit) if !*work.cancel.borrow() && !schedule_expired(work, snapshot) => {
            permit.forget();
            true
        }
        _ => false,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    id: i64,
    template_id: Option<i64>,
    status: String,
    task_type: String,
    rest_task_type: Option<String>,
    schedule_deadline: Option<String>,
    progress: Option<Progress>,
    #[serde(default)]
    browser_retry_seconds: u64,
    #[serde(default)]
    close_browser: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    #[serde(default)]
    template_revision: i64,
    after_draw_until: Option<String>,
    resume_at: Option<String>,
    #[serde(default)]
    rest_close_browser: bool,
    fill: Option<Fill>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fill {
    task_type: String,
    blocked_at: Option<String>,
    #[serde(default)]
    round_revision: i64,
}

impl Status {
    fn read(value: Value, work: &Work) -> Option<Self> {
        let state: Self = serde_json::from_value(value).ok()?;
        (state.id == work.member.id && known_kind(&state.task_type)).then_some(state)
    }

    fn revision(&self) -> Option<i64> {
        self.progress
            .as_ref()
            .map(|progress| progress.template_revision)
            .filter(|revision| *revision > 0)
    }

    fn scope(&self) -> (&'static str, &str) {
        if let Some(fill) = self
            .progress
            .as_ref()
            .filter(|progress| progress.resume_at.is_some())
            .and_then(|progress| progress.fill.as_ref())
        {
            ("rest", &fill.task_type)
        } else {
            ("main", &self.task_type)
        }
    }

    fn assignment_request(&self, work: &Work, skipped: &[&str]) -> Value {
        let mut request = json!({
            "windowId":work.member.window_id,"templateId":work.member.template_id,
            "fansClubLottery":true,"redBagSpend":true
        });
        if let Some(progress) = &self.progress {
            let (phase, kind) = self.scope();
            if let Some(template) = self.template_id.filter(|id| *id > 0) {
                request["templateId"] = json!(template);
            }
            request["liveTaskId"] = json!(self.id);
            request["trackAssignment"] = json!(true);
            request["phase"] = json!(phase);
            request["taskType"] = json!(kind);
            if progress.template_revision != 0 {
                request["templateRevision"] = json!(progress.template_revision);
            }
        }
        if !skipped.is_empty() {
            request["skippedActivityIds"] = json!(skipped);
        }
        request
    }

    fn collection_kinds(&self, phase: &str, kind: &str) -> Kinds {
        let mut kinds = task_collection_kinds(&self.task_type, self.rest_task_type.as_deref());
        if phase == "rest" {
            kinds = kinds | task_collection_kinds(kind, None);
        }
        kinds
    }

    fn deadline(&self) -> Option<i64> {
        self.schedule_deadline.as_deref().and_then(clock_millis)
    }

    fn remaining(&self, work: &Work) -> Option<Duration> {
        effective_deadline(work, self.deadline()).map(until_millis)
    }

    fn rest_remaining(&self) -> Option<Duration> {
        clock_wait(self.progress.as_ref()?.resume_at.as_deref())
    }

    fn recheck_delay(&self) -> Duration {
        self.rest_remaining().map_or(RECHECK, |rest| {
            rest.clamp(Duration::from_millis(100), RECHECK)
        })
    }
}

fn known_kind(kind: &str) -> bool {
    matches!(kind, "lottery" | "redBag")
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn clock_wait(at: Option<&str>) -> Option<Duration> {
    clock_millis(at?).map(until_millis)
}

fn clock_millis(at: &str) -> Option<i64> {
    Some(DateTime::parse_from_rfc3339(at).ok()?.timestamp_millis())
}

fn room_wait(end: i64) -> Duration {
    until_millis(end.saturating_mul(1000))
}

fn until_millis(at: i64) -> Duration {
    Duration::from_millis(at.saturating_sub(now_millis()).max(0) as u64)
}

fn effective_deadline(work: &Work, fallback: Option<i64>) -> Option<i64> {
    work.schedule
        .as_ref()
        .and_then(|schedule| *schedule.deadline.borrow())
        .or(fallback)
}

fn schedule_expired(work: &Work, fallback: Option<i64>) -> bool {
    effective_deadline(work, fallback).is_some_and(|at| at <= now_millis())
}

async fn schedule_ended(work: &Work, fallback: Option<i64>) {
    async fn sleep_until_deadline(at: Option<i64>) {
        if let Some(at) = at {
            let remaining = until_millis(at);
            if !remaining.is_zero() {
                tokio::time::sleep(remaining).await;
            }
        } else {
            std::future::pending().await
        }
    }

    let Some(schedule) = &work.schedule else {
        return sleep_until_deadline(fallback).await;
    };
    let mut updated = schedule.deadline.subscribe();
    loop {
        let at = (*updated.borrow_and_update()).or(fallback);
        tokio::select! {
            biased;
            _ = updated.changed() => {}
            _ = sleep_until_deadline(at) => {
                if schedule_expired(work, fallback) {
                    return;
                }
            }
        }
    }
}

async fn wait(
    work: &Work,
    cancelled: &mut watch::Receiver<bool>,
    duration: Duration,
    snapshot: Option<i64>,
) -> bool {
    tokio::select! {
        biased;
        _ = schedule_ended(work, work.schedule.as_ref().and(snapshot)) => false,
        _ = cancelled.wait_for(|cancel| *cancel) => false,
        _ = tokio::time::sleep(duration) => true,
    }
}

async fn wait_for_match(
    work: &Work,
    cancelled: &mut watch::Receiver<bool>,
    changed: &mut watch::Receiver<()>,
    duration: Duration,
    snapshot: Option<i64>,
) -> bool {
    tokio::select! {
        biased;
        elapsed = wait(work, cancelled, duration, snapshot) => elapsed,
        changed = changed.changed() => changed.is_ok(),
    }
}

fn current(workspace: &Workspace, work: &Work, cancelled: &watch::Receiver<bool>) -> bool {
    !*cancelled.borrow()
        && !schedule_expired(work, None)
        && workspace.session_generation().ok() == Some(work.key.0)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Assignment {
    request_id: String,
    status: String,
    #[serde(default)]
    assignment_key: String,
    #[serde(default)]
    room_load_timeout_seconds: u64,
    #[serde(default)]
    lottery_find_timeout_seconds: i64,
    #[serde(default)]
    red_bag_find_timeout_seconds: i64,
    before_join_wait: Option<TimingRange>,
    precise_second_join: Option<TimingRange>,
    second_inspect_minimum: Option<f64>,
    red_bag_panel_max_remaining: Option<f64>,
    lottery_scope: Option<String>,
    #[serde(default)]
    auto_pause_live: bool,
    #[serde(default)]
    disable_balance_check: bool,
    #[serde(default)]
    close_browser_when_no_match: bool,
    #[serde(default)]
    close_browser_after_bag_open: bool,
    #[serde(default)]
    message: String,
    retryable: Option<bool>,
    room: Option<Room>,
}

#[derive(Clone, Copy, Deserialize)]
struct TimingRange {
    minimum: i64,
    maximum: i64,
}

fn sample_seconds(range: Option<TimingRange>) -> Result<Option<i64>, ()> {
    let Some(range) = range else {
        return Ok(None);
    };
    if range.minimum < 0 || range.maximum < 0 {
        return Err(());
    }
    let random = (getrandom::u64().unwrap_or_default() >> 11) as f64 / (1u64 << 53) as f64;
    let width = range.maximum as f64 - range.minimum as f64 + 1.0;
    Ok(Some(
        range
            .minimum
            .saturating_add((random * width).floor() as i64),
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Room {
    web_rid: String,
    end_time: i64,
    #[serde(default)]
    room_id: String,
    #[serde(rename = "type", default, deserialize_with = "lottery_type")]
    lottery_type: Option<f64>,
    #[serde(default)]
    lottery_id: String,
    #[serde(default)]
    red_bag_id: String,
    #[serde(default)]
    red_bag_sub_type: String,
}

fn lottery_type<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Option<f64>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum WireNumber {
        Number(f64),
        Text(String),
    }

    match Option::<WireNumber>::deserialize(value)? {
        None => Ok(None),
        Some(WireNumber::Number(number)) => Ok(Some(number)),
        Some(WireNumber::Text(number)) => serde_json::from_str(&number)
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

impl Room {
    fn fans_club_lottery(&self) -> bool {
        self.lottery_type == Some(8.0)
    }

    fn activity_id(&self) -> &str {
        if self.lottery_id.is_empty() {
            &self.red_bag_id
        } else {
            &self.lottery_id
        }
    }
}

fn is_live_room_id(value: &str) -> bool {
    (1..=20).contains(&value.len()) && value.bytes().all(|byte| byte.is_ascii_digit())
}

impl Assignment {
    fn retryable_error(&self) -> bool {
        self.status == "ERROR"
            && self.retryable.unwrap_or(!matches!(
                self.message.as_str(),
                "本机暂不能判定该模板的首轮筛选条件" | "粉丝团福袋自动参与需要新版桌面程序"
            ))
    }

    fn read(value: Value, window: i64) -> Option<Self> {
        let mut assignment: Self = serde_json::from_value(value).ok()?;
        if assignment.request_id != window.to_string() {
            return None;
        }
        match assignment.status.as_str() {
            "NO_MATCH" | "ERROR" => Some(assignment),
            "STRICT_MATCH" | "ADJUSTED_MATCH" => {
                let room = assignment.room.as_ref()?;
                if room.lottery_id.is_empty() == room.red_bag_id.is_empty()
                    || room.end_time <= 0
                    || !is_live_room_id(&room.web_rid)
                {
                    return None;
                }
                if !room.lottery_id.is_empty() {
                    let message = match (
                        assignment.lottery_scope.as_deref(),
                        room.fans_club_lottery(),
                    ) {
                        (Some("freeOnly"), true) => "匹配结果不是免费福袋，已忽略",
                        (Some("fansClubOnly"), false) => "匹配结果不是付费福袋，已忽略",
                        _ => return Some(assignment),
                    };
                    assignment.room = None;
                    assignment.status = "NO_MATCH".into();
                    assignment.message = message.into();
                    assignment.close_browser_when_no_match = false;
                }
                Some(assignment)
            }
            _ => None,
        }
    }
}

async fn run(
    workspace: &Arc<Workspace>,
    work: &Arc<Work>,
    account: &AccountTarget,
    cancelled: &mut watch::Receiver<bool>,
    page: &mut Option<TaskBrowser>,
) {
    let mut backoff = RETRY_MIN;
    let mut last_match_revision = 0;
    let mut match_changed = work.match_changed.subscribe();
    let mut starts_failed = 0;
    let mut closed_for_no_match = false;
    let mut skipped = HashMap::<(String, String), i64>::new();
    let mut match_notice: Option<(&str, String)> = None;
    let mut close_after_wait = false;
    let mut yielded_slot = false;
    let mut last_phase = "";
    let mut last_fill_round = 0;
    let mut snapshot = None;
    let mut status_input = json!({"id":work.member.id});
    if work
        .schedule
        .as_ref()
        .is_some_and(|schedule| schedule.run_id > 0)
    {
        status_input["scheduleWorkerStarted"] = json!(true);
    }
    while current(workspace, work, cancelled) {
        match_changed.mark_unchanged();
        let result = workspace
            .send(
                "/api/manager/liveLotteryStatus",
                &status_input,
                API_TIMEOUT,
                Some(work.key.0),
            )
            .await;
        if result.retryable {
            if !wait(work, cancelled, RECHECK, snapshot).await {
                return;
            }
            continue;
        }
        status_input
            .as_object_mut()
            .unwrap()
            .remove("scheduleWorkerStarted");
        let Some(mut state) = Status::read(result.data, work)
            .filter(|state| result.code == 200 && state.status == "waiting")
        else {
            return;
        };
        snapshot = state.deadline();
        if state
            .remaining(work)
            .is_some_and(|remaining| remaining.is_zero())
        {
            return;
        }
        if let Some(after_draw) = state
            .progress
            .as_ref()
            .and_then(|progress| clock_wait(progress.after_draw_until.as_deref()))
            .filter(|remaining| !remaining.is_zero())
        {
            if !wait(work, cancelled, after_draw, snapshot).await {
                return;
            }
            continue;
        }
        if state.progress.is_some() {
            let fields = match &match_notice {
                Some((message, key)) if !key.is_empty() => {
                    json!({"message":message,"assignmentKey":key})
                }
                Some((message, _)) => json!({"message":message}),
                None => json!({}),
            };
            let next = update(workspace, work, cancelled, &state, "next", fields).await;
            if next.retryable {
                if !wait(work, cancelled, RECHECK, snapshot).await {
                    return;
                }
                continue;
            }
            match_notice = None;
            let Some(updated) = Status::read(next.data, work).filter(|state| {
                next.code == 200 && state.status == "waiting" && state.progress.is_some()
            }) else {
                return;
            };
            state = updated;
            snapshot = state.deadline();
            if state
                .progress
                .as_ref()
                .and_then(|progress| clock_wait(progress.after_draw_until.as_deref()))
                .is_some_and(|remaining| !remaining.is_zero())
            {
                continue;
            }
            if std::mem::take(&mut close_after_wait)
                && let Some(browser) = page.as_ref()
            {
                workspace
                    .browsers
                    .close_round_window(workspace, work.key.0, account, Some(&browser.page))
                    .await;
            }
        }
        if let Some(progress) = &state.progress
            && progress
                .fill
                .as_ref()
                .is_none_or(|fill| fill.blocked_at.is_some())
            && progress.resume_at.is_some()
        {
            if progress.fill.is_none() && !yielded_slot {
                if progress.rest_close_browser {
                    close_round(workspace, work, account, page).await;
                }
                workspace.tasks.yield_slot(work.key);
                yielded_slot = true;
            }
            if !wait(work, cancelled, state.recheck_delay(), snapshot).await {
                return;
            }
            continue;
        }
        if !current(workspace, work, cancelled) {
            return;
        }
        if let Some(progress) = &state.progress
            && last_match_revision != progress.template_revision
        {
            last_match_revision = progress.template_revision;
            backoff = RETRY_MIN;
        }
        let (phase, kind) = state.scope();
        workspace
            .tasks
            .set_collection_kinds(work.key, state.collection_kinds(phase, kind));
        let fill_round = state
            .progress
            .as_ref()
            .and_then(|progress| progress.fill.as_ref())
            .filter(|_| phase == "rest")
            .map_or(0, |fill| fill.round_revision);
        let phase_changed = !last_phase.is_empty() && last_phase != phase;
        let new_fill_round =
            last_phase == "rest" && phase == "rest" && last_fill_round != fill_round;
        if yielded_slot || phase_changed || new_fill_round {
            if last_phase == "rest" && phase == "main" {
                close_round(workspace, work, account, page).await;
            }
            if !workspace.tasks.requeue(work, phase == "rest")
                || !permit(work, work.schedule.as_ref().and(snapshot)).await
            {
                return;
            }
            yielded_slot = false;
            last_phase = phase;
            last_fill_round = fill_round;
            continue;
        }
        last_phase = phase;
        last_fill_round = fill_round;
        if !known_kind(kind) {
            let _ = update(
                workspace,
                work,
                cancelled,
                &state,
                "failed",
                json!({"message":"临时任务类型无效"}),
            )
            .await;
            return;
        }
        if page.is_none() && !closed_for_no_match {
            match open_task_browser(
                workspace,
                work,
                account,
                cancelled,
                &state,
                &mut starts_failed,
                page,
            )
            .await
            {
                Ok(()) => (),
                Err(BrowserStart::Recheck) => continue,
                Err(BrowserStart::Yielded) => {
                    yielded_slot = true;
                    continue;
                }
                Err(BrowserStart::Stop) => return,
            }
        }
        if !current(workspace, work, cancelled) {
            return;
        }
        let now = now_millis() / 1000;
        skipped.retain(|_, deadline| *deadline > now);
        let skipped_ids: Vec<_> = skipped
            .keys()
            .filter(|(skipped_kind, _)| skipped_kind == kind)
            .map(|(_, id)| id.as_str())
            .collect();
        let assigned = workspace
            .send(
                "/api/manager/assignRoom",
                &state.assignment_request(work, &skipped_ids),
                API_TIMEOUT,
                Some(work.key.0),
            )
            .await;
        if !current(workspace, work, cancelled) {
            return;
        }
        let assignment = Assignment::read(assigned.data, work.member.window_id);
        if assigned.retryable
            || assigned.code == 200 && assignment.as_ref().is_none_or(Assignment::retryable_error)
        {
            let delay = if phase == "rest" {
                state
                    .rest_remaining()
                    .map_or(backoff, |rest| backoff.min(rest))
            } else {
                backoff
            };
            if !wait_for_match(work, cancelled, &mut match_changed, delay, snapshot).await {
                return;
            }
            backoff = (backoff * 2).min(MAX_RETRY);
            continue;
        }
        backoff = RETRY_MIN;
        let Some(assignment) = assignment.filter(|_| assigned.code == 200) else {
            let failure = update(
                workspace,
                work,
                cancelled,
                &state,
                "failed",
                json!({"message":"无法读取直播分房结果"}),
            )
            .await;
            if failure.code == 409 {
                continue;
            }
            return;
        };
        if assignment.status == "ERROR" {
            let failure = update(
                workspace,
                work,
                cancelled,
                &state,
                "failed",
                json!({"message":assignment.message}),
            )
            .await;
            if failure.code == 409 || phase == "rest" {
                continue;
            }
            return;
        }
        let Some(room) = assignment
            .room
            .as_ref()
            .filter(|_| assignment.status != "NO_MATCH")
        else {
            if assignment.close_browser_when_no_match && page.is_some() {
                close_round(workspace, work, account, page).await;
                closed_for_no_match = page.is_none();
            } else if let Some(browser) = page.as_mut()
                && !browser.waiting_home_opened
                && browser.page.is_blank()
            {
                browser.waiting_home_opened = true;
                tokio::select! {
                    biased;
                    _ = cancelled.wait_for(|stop| *stop) => return,
                    _ = schedule_ended(work, work.schedule.as_ref().and(snapshot)) => return,
                    () = browser.page.open_waiting_home(workspace.tasks.home()) => (),
                }
            }
            if !wait_for_match(
                work,
                cancelled,
                &mut match_changed,
                state.recheck_delay(),
                snapshot,
            )
            .await
            {
                return;
            }
            continue;
        };
        if (kind == "lottery" && room.lottery_id.is_empty())
            || (kind == "redBag" && room.red_bag_id.is_empty())
        {
            let _ = update(
                workspace,
                work,
                cancelled,
                &state,
                "failed",
                json!({"message":"分配的活动与任务类型不一致"}),
            )
            .await;
            return;
        }
        if page.is_none() {
            match open_task_browser(
                workspace,
                work,
                account,
                cancelled,
                &state,
                &mut starts_failed,
                page,
            )
            .await
            {
                Ok(()) => (),
                Err(BrowserStart::Recheck) => continue,
                Err(BrowserStart::Yielded) => {
                    yielded_slot = true;
                    continue;
                }
                Err(BrowserStart::Stop) => return,
            }
        }
        closed_for_no_match = false;
        if !current(workspace, work, cancelled) {
            continue;
        }
        if !assignment.assignment_key.is_empty() {
            let accepted = update(
                workspace,
                work,
                cancelled,
                &state,
                "assigned",
                json!({"assignmentKey":assignment.assignment_key}),
            )
            .await;
            if accepted.code == 409 || accepted.retryable {
                continue;
            }
            if accepted.code != 200 || !current(workspace, work, cancelled) {
                return;
            }
        }
        let browser = page.as_mut().unwrap();
        if (!browser.page.is_open() || browser.navigation_failed)
            && let Err(error) = browser
                .replace_page(workspace, work, account, cancelled)
                .await
        {
            let failed = update(
                workspace,
                work,
                cancelled,
                &state,
                "failed",
                json!({"message":error.message}),
            )
            .await;
            if failed.code == 409 {
                continue;
            }
            return;
        }
        let mut outcome = show_room(
            workspace,
            work,
            cancelled,
            &state,
            &browser.page,
            &assignment,
            room,
        )
        .await;
        if matches!(outcome, RoomOutcome::NavigationFailed)
            && current(workspace, work, cancelled)
            && !room_wait(room.end_time).is_zero()
            && browser
                .replace_page(workspace, work, account, cancelled)
                .await
                .is_ok()
        {
            outcome = show_room(
                workspace,
                work,
                cancelled,
                &state,
                &browser.page,
                &assignment,
                room,
            )
            .await;
        }
        match outcome {
            RoomOutcome::Continue => {}
            RoomOutcome::CloseRound {
                waiting,
                after_wait,
            } => {
                if after_wait {
                    close_after_wait = true;
                } else if let Some(browser) = page.as_ref() {
                    workspace
                        .browsers
                        .close_round_window(workspace, work.key.0, account, Some(&browser.page))
                        .await;
                }
                if !waiting {
                    return;
                }
            }
            RoomOutcome::Skip(_) | RoomOutcome::NavigationFailed => {
                skipped.insert(
                    (kind.to_owned(), room.activity_id().to_owned()),
                    room.end_time,
                );
                let message = match outcome {
                    RoomOutcome::Skip(message) => message,
                    _ => {
                        browser.navigation_failed = true;
                        "直播间跳转失败，更换直播间"
                    }
                };
                if !message.is_empty() {
                    match_notice = Some((message, assignment.assignment_key));
                }
            }
            RoomOutcome::Stop => return,
            RoomOutcome::KeepWindow => {
                browser.keep_page_on_exit = true;
                return;
            }
            RoomOutcome::CloseWindow => {
                close_round(workspace, work, account, page).await;
                return;
            }
        }
    }
}

enum BrowserStart {
    Recheck,
    Yielded,
    Stop,
}

async fn open_task_browser(
    workspace: &Arc<Workspace>,
    work: &Arc<Work>,
    account: &AccountTarget,
    cancelled: &mut watch::Receiver<bool>,
    state: &Status,
    failures: &mut i64,
    page: &mut Option<TaskBrowser>,
) -> Result<(), BrowserStart> {
    let mut delays = [Duration::from_secs(10), Duration::from_secs(20)].into_iter();
    let error = loop {
        if !current(workspace, work, cancelled) {
            return Err(BrowserStart::Stop);
        }
        let opened = workspace
            .browsers
            .task_page(workspace, work.key.0, account)
            .await;
        if !current(workspace, work, cancelled) {
            if let Ok(page) = opened {
                page.close().await;
            }
            return Err(BrowserStart::Stop);
        }
        let error = match opened {
            Ok(opened) => {
                let browser = TaskBrowser::observe(workspace, work, opened).await;
                let ready = browser
                    .check_startup(workspace, work, cancelled, state)
                    .await;
                *page = Some(browser);
                return ready.then_some(()).ok_or(BrowserStart::Stop);
            }
            Err(error) => error,
        };
        if !error.retryable {
            break error.reply;
        }
        let Some(delay) = delays.next() else {
            break error.reply;
        };
        if !wait(work, cancelled, delay, state.deadline()).await {
            return Err(BrowserStart::Stop);
        }
    };
    *failures += 1;
    let fields = json!({
        "browserStartFailureCount":failures,"message":error.message
    });
    let reply = loop {
        let report = update(
            workspace,
            work,
            cancelled,
            state,
            "browserStartError",
            fields.clone(),
        )
        .await;
        if !report.retryable || !wait(work, cancelled, RECHECK, state.deadline()).await {
            break report;
        }
    };
    if !current(workspace, work, cancelled) {
        return Err(BrowserStart::Stop);
    }
    if reply.code == 409 {
        return Err(BrowserStart::Recheck);
    }
    let Some(status) = Status::read(reply.data, work).filter(|_| reply.code == 200) else {
        return Err(BrowserStart::Stop);
    };
    if status.status == "waiting" && status.browser_retry_seconds > 0 {
        workspace.tasks.yield_slot(work.key);
        if wait(
            work,
            cancelled,
            Duration::from_secs(status.browser_retry_seconds),
            status.deadline(),
        )
        .await
        {
            return Err(BrowserStart::Yielded);
        }
    } else if status.close_browser {
        workspace
            .browsers
            .close_round_window(workspace, work.key.0, account, None)
            .await;
    }
    Err(BrowserStart::Stop)
}

async fn close_round(
    workspace: &Workspace,
    work: &Work,
    account: &AccountTarget,
    page: &mut Option<TaskBrowser>,
) {
    if let Some(open) = page.as_ref()
        && workspace
            .browsers
            .close_round_window(workspace, work.key.0, account, Some(&open.page))
            .await
    {
        if let Some(mut browser) = page.take() {
            browser.stop_observing().await;
        }
        work.account.lock().unwrap().online = None;
    }
}

enum RoomOutcome {
    Continue,
    CloseRound { waiting: bool, after_wait: bool },
    Skip(&'static str),
    NavigationFailed,
    Stop,
    KeepWindow,
    CloseWindow,
}

async fn show_room(
    workspace: &Arc<Workspace>,
    work: &Work,
    cancelled: &mut watch::Receiver<bool>,
    state: &Status,
    page: &TaskPage,
    assignment: &Assignment,
    room: &Room,
) -> RoomOutcome {
    if !current(workspace, work, cancelled) {
        return RoomOutcome::Stop;
    }
    let delay = state
        .remaining(work)
        .unwrap_or(Duration::MAX)
        .min(room_wait(room.end_time));
    let red_bag = !room.red_bag_id.is_empty();
    if delay.is_zero()
        || !is_live_room_id(&room.room_id)
        || (red_bag && !is_live_room_id(&room.red_bag_id))
    {
        return RoomOutcome::Skip("");
    }
    let url = format!("{}{}", workspace.tasks.home, room.web_rid);
    let Ok(destination) = reqwest::Url::parse(&url) else {
        return RoomOutcome::Skip("");
    };
    let observation = if red_bag {
        page.observe_red_bag(destination.clone(), &room.room_id)
            .await
    } else {
        page.observe_lottery(destination.clone(), &room.room_id, &room.lottery_id)
            .await
    };
    if let Some(mut observation) = observation {
        let load_timeout = Duration::from_secs(if assignment.room_load_timeout_seconds == 0 {
            30
        } else {
            assignment.room_load_timeout_seconds
        })
        .min(if work.schedule.is_some() {
            room_wait(room.end_time)
        } else {
            delay
        });
        let started_ms = now_millis();
        diag::record(format!(
            "room_start task={} kind={} web_rid={} room_id={} activity={} subtype={} end={} rem_s={}",
            work.member.id,
            if red_bag { "redBag" } else { "lottery" },
            room.web_rid,
            room.room_id,
            room.activity_id(),
            room.red_bag_sub_type,
            room.end_time,
            room.end_time.saturating_sub(started_ms / 1000)
        ));
        // The page is closed on cancellation, including a navigation already sent to Chromium.
        let result = tokio::select! {
            biased;
            _ = cancelled.wait_for(|stop| *stop) => return RoomOutcome::Stop,
            _ = schedule_ended(work, state.deadline()), if work.schedule.is_some() => return RoomOutcome::Stop,
            result = page.navigate(&url, load_timeout, assignment.auto_pause_live) => result,
        };
        if result.is_ok() {
            diag::record(format!(
                "room_loaded task={} web_rid={} elapsed_ms={}",
                work.member.id,
                room.web_rid,
                now_millis().saturating_sub(started_ms)
            ));
            let () = tokio::select! {
                biased;
                _ = cancelled.wait_for(|stop| *stop) => return RoomOutcome::Stop,
                _ = schedule_ended(work, state.deadline()), if work.schedule.is_some() => return RoomOutcome::Stop,
                result = observation.pause_video(assignment.auto_pause_live) => result,
            };
            let (join, participation) = tokio::sync::oneshot::channel::<room::JoinReceipt<'_>>();
            let mut round = room::Round {
                workspace,
                work,
                state,
                room,
                assignment,
                started_ms,
                page,
                join: Some(join),
            };
            let (observed, saved) = tokio::join!(
                async {
                    let result = if red_bag {
                        if let Some(browser) = page.red_bag_room(&destination).await {
                            round
                                .observe_red_bag(browser, cancelled, &mut observation)
                                .await
                        } else {
                            room::Observed::Finished(room::Outcome::Unobserved("未打开红包面板"))
                        }
                    } else {
                        round.observe(cancelled, &mut observation).await
                    };
                    // An activity that never joined leaves no receipt to send.
                    drop(round.join.take());
                    result
                },
                async {
                    let Ok(receipt) = participation.await else {
                        return Ok(None);
                    };
                    let (mut cancelled, mut sending) =
                        (work.cancel.subscribe(), work.cancel.subscribe());
                    tokio::select! {
                        biased;
                        _ = cancelled.wait_for(|stop| *stop) => Err(()),
                        _ = schedule_ended(work, receipt.deadline), if work.schedule.is_some() => Err(()),
                        reply = update(workspace, work, &mut sending, state, "joined", receipt.fields) => Ok(Some(reply.code == 200)),
                    }
                },
            );
            let outcome = match saved {
                Ok(saved) => round.finish(cancelled, observed, saved).await,
                Err(()) => room::Outcome::Stopped,
            };
            observation.stop().await;
            return match outcome {
                room::Outcome::Recorded { waiting: false, .. } | room::Outcome::Stopped => {
                    RoomOutcome::Stop
                }
                room::Outcome::Recorded { skip: true, .. } => RoomOutcome::Skip(""),
                room::Outcome::Recorded { .. } | room::Outcome::Rematch => RoomOutcome::Continue,
                room::Outcome::CloseRound {
                    waiting,
                    after_wait,
                } => RoomOutcome::CloseRound {
                    waiting,
                    after_wait,
                },
                room::Outcome::CloseWindow => RoomOutcome::CloseWindow,
                room::Outcome::KeepWindow => RoomOutcome::KeepWindow,
                room::Outcome::Unobserved(reason) => {
                    diag::record(format!(
                        "room_skip task={} web_rid={} activity={} reason={reason} elapsed_ms={}",
                        work.member.id,
                        room.web_rid,
                        room.activity_id(),
                        now_millis().saturating_sub(started_ms)
                    ));
                    let message = if matches!(
                        reason,
                        "多次点击福袋后容器仍未出现，更换直播间"
                            | "点击红包失败，更换直播间"
                            | "多次点击红包后仍未出现，更换直播间"
                    ) {
                        reason
                    } else {
                        ""
                    };
                    RoomOutcome::Skip(message)
                }
            };
        }
        observation.stop().await;
        if matches!(result, Err(RoomNavigationError::Navigation)) {
            return RoomOutcome::NavigationFailed;
        }
    }
    RoomOutcome::Skip("")
}

async fn update(
    workspace: &Workspace,
    work: &Work,
    cancelled: &mut watch::Receiver<bool>,
    state: &Status,
    status: &str,
    mut fields: Value,
) -> Reply {
    fields["id"] = json!(work.member.id);
    fields["status"] = json!(status);
    if fields["message"].is_null() {
        fields["message"] = json!("");
    }
    let (phase, kind) = state.scope();
    fields["phase"] = json!(phase);
    fields["taskType"] = json!(kind);
    if matches!(
        status,
        "assigned"
            | "prepared"
            | "failed"
            | "verification"
            | "insufficientBalance"
            | "browserStartError"
    ) && let Some(revision) = state.revision()
    {
        fields["templateRevision"] = json!(revision);
    }
    if status == "prepared" {
        let mut nonce = [0; 16];
        if getrandom::fill(&mut nonce).is_err() {
            return Reply::error(500, "本机未能登记待参与活动");
        }
        fields["preparationKey"] = json!(URL_SAFE_NO_PAD.encode(nonce));
    }
    let retry = matches!(
        status,
        "assigned" | "prepared" | "joined" | "won" | "lost" | "unconfirmed"
    );
    let mut backoff = Duration::from_millis(250);
    loop {
        if !current(workspace, work, cancelled) {
            return session_changed();
        }
        let reply = workspace
            .send(
                "/api/manager/liveLotteryUpdate",
                &fields,
                API_TIMEOUT,
                Some(work.key.0),
            )
            .await;
        if !retry || !reply.retryable || !wait(work, cancelled, backoff, state.deadline()).await {
            return reply;
        }
        backoff = (backoff * 2).min(RECHECK);
    }
}
