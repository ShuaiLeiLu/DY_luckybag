use std::{
    sync::atomic::{AtomicBool, AtomicI64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{http::Uri, response::Html, routing::get};
use sha2::{Digest, Sha256};

use super::*;

const ACTIVITY: &str = "9007199254740997";
const JOIN_BODY: &str = r#"{"status_code":0,"extra":{"now":1}}"#;
const KEY: &str = "fixture-assignment";
const DETAILS: &str = "/webcast/lottery/melon/lottery_info/";
const JOIN: &str = "/webcast/lottery/melon/update_user_condition/";
const DRAW: &str = "/webcast/lottery/melon/check_user_right/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClubCase {
    NewMember,
    ExistingMember,
    BalanceStop,
    BalanceClose,
    BalanceIgnore,
    BalanceOff,
    RegistrationRejected,
    RegistrationChanged,
    RegistrationPaused,
    RegistrationPhaseChanged,
    RegistrationRevisionChanged,
    RegistrationFailed,
    DeadlinePassed,
    DrawRejected,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

#[derive(Default)]
struct Fixture {
    end: AtomicI64,
    room_loaded_ms: AtomicI64,
    leave: AtomicBool,
    verification: AtomicBool,
    skip_by_probability: AtomicBool,
    dom_only: AtomicBool,
    slow_participation_receipt: bool,
    reject_join: bool,
    tracked_rest: Option<bool>,
    draw_disappeared: AtomicBool,
    club: Option<ClubCase>,
    enrolled_at: AtomicI64,
    clicks: Mutex<Vec<&'static str>>,
    calls: Mutex<Vec<Value>>,
    terminal: Notify,
    sound_settings_requested: Notify,
    close_after_draw: bool,
    draw_wait_end: AtomicI64,
    rematched: Notify,
}

impl Fixture {
    fn end(&self) -> i64 {
        self.end.load(Ordering::Relaxed)
    }

    fn assignment_end(&self) -> i64 {
        let current = self.end();
        if current > 0 {
            return current;
        }
        let end = now_ms() / 1000
            + if self.club.is_some() || self.reject_join || self.tracked_rest.is_some() {
                12
            } else {
                9
            };
        match self
            .end
            .compare_exchange(0, end, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => end,
            Err(current) => current,
        }
    }

    fn timed_participation(&self) -> bool {
        self.club.is_none()
            && !self.leave.load(Ordering::Relaxed)
            && !self.verification.load(Ordering::Relaxed)
            && !self.skip_by_probability.load(Ordering::Relaxed)
            && !self.dom_only.load(Ordering::Relaxed)
            && self.tracked_rest.is_none()
    }

    fn status(&self) -> &'static str {
        match self
            .calls
            .lock()
            .unwrap()
            .last()
            .and_then(|body| body["status"].as_str())
        {
            Some("prepared")
                if !matches!(
                    self.club,
                    Some(
                        ClubCase::RegistrationRejected
                            | ClubCase::RegistrationChanged
                            | ClubCase::RegistrationPaused
                            | ClubCase::RegistrationPhaseChanged
                            | ClubCase::RegistrationRevisionChanged
                            | ClubCase::RegistrationFailed
                    )
                ) =>
            {
                "prepared"
            }
            Some("joined")
                if self.slow_participation_receipt
                    && !self.draw_disappeared.load(Ordering::Acquire) =>
            {
                "prepared"
            }
            Some("joined") if self.reject_join => "prepared",
            Some("joined") => "joined",
            Some("won") if self.close_after_draw => "waiting",
            Some("won" | "lost" | "unconfirmed") => "completed",
            Some("verification") => "failed",
            Some("insufficientBalance") if self.club != Some(ClubCase::BalanceIgnore) => "failed",
            _ => "waiting",
        }
    }

    fn draw(&self, activity: &str, correct_time: bool) -> Value {
        let end = self.end();
        json!({
            "status_code":0,"extra":{"now":end * 1000 + if correct_time { 800 } else { -200 }},
            "data":{"lottery_info":{"lottery_id":activity.parse::<u64>().unwrap(),"room_id_str":"456",
                "draw_time":end,"real_draw_time":end},
                "user_lucky_info":{"prize_type":1,"grant_count":"37"}}
        })
    }

    fn draw_progress(&self) -> Value {
        let until =
            chrono::DateTime::from_timestamp_millis(self.draw_wait_end.load(Ordering::Relaxed))
                .unwrap();
        json!({"lastResult":"won","afterDrawUntil":until.to_rfc3339()})
    }

    fn task(&self, status: &str) -> Value {
        let mut task = running(201);
        task["status"] = json!(status);
        if self.tracked_rest.is_some() {
            let resume = chrono::DateTime::from_timestamp(self.assignment_end() - 2, 0).unwrap();
            task["progress"] =
                json!({"resumeAt":resume.to_rfc3339(),"fill":{"taskType":"lottery"}});
        }
        task
    }
}

async fn site(fixture: Arc<Fixture>) -> Server {
    Server::run(Router::new()
        .route("/177", get({
            let fixture = fixture.clone();
            move || {
                fixture.room_loaded_ms.store(now_ms(), Ordering::Relaxed);
                let end_ms = fixture.end() * 1000;
                let leave = fixture.leave.load(Ordering::Relaxed);
                let verification = fixture.verification.load(Ordering::Relaxed);
                let dom_only = fixture.dom_only.load(Ordering::Relaxed);
                let slow_receipt = fixture.slow_participation_receipt;
                let enroll = fixture.club.is_some() && fixture.club != Some(ClubCase::ExistingMember);
                let balance = matches!(fixture.club, Some(ClubCase::BalanceStop | ClubCase::BalanceClose | ClubCase::BalanceIgnore | ClubCase::BalanceOff));
                let join_hidden = if enroll { "hidden" } else { "" };
                let enroll_controls = if enroll {
                    r#"<button id="enroll" aria-label="加入粉丝团（1 钻石）" onclick="enroll()">加入</button>
                    <button onclick="fetch('/fixture/wrong-price', {method:'POST'})">加入粉丝团 10 钻</button>"#
                } else { "" };
                async move { Html(format!(r#"
                  <meta http-equiv="Content-Security-Policy" content="frame-src 'none'">
                  <button class="dVxrjT_h" onclick="openPanel()">福袋</button>
                  <div id="lottery_close_cotainer" hidden>
                    <div id="countdown">00:09</div>
                    <div>30人已参加</div>
                    <div>4个福袋</div>
                    {enroll_controls}
                    <button id="join" {join_hidden} onclick="participate()">一键发评论参与福袋</button>
                    <div id="joined" hidden>已参与</div>
                  </div>
                  <div id="recharge-web"></div>
                  <script>
                  const expires = {end_ms};
                  const panel = document.querySelector('#lottery_close_cotainer');
                  setInterval(() => {{
                    const seconds = Math.max(0, Math.ceil((expires - Date.now()) / 1000));
                    document.querySelector('#countdown').textContent = '00:' + String(seconds).padStart(2, '0');
                  }}, 100);
                  if ({verification}) {{
                    const challenge = document.createElement('iframe');
                    challenge.src = 'https://rmc.bytedance.com/verifycenter/captcha/v2';
                    document.body.append(challenge);
                  }}
                  async function openPanel() {{
                    await fetch('/fixture/icon', {{ method: 'POST' }});
                    panel.hidden = false;
                    await fetch('{DETAILS}?room_id=999');
                    await fetch('{DETAILS}?room_id=456');
                  }}
                  async function enroll() {{
                    await fetch('/fixture/enroll', {{ method: 'POST' }});
                    document.querySelector('#enroll').hidden = true;
                    document.querySelector('#join').hidden = false;
                    if ({balance}) {{
                      document.querySelector('#recharge-web').textContent = '余额不足，请先充值';
                    }} else {{
                      panel.hidden = true;
                    }}
                  }}
                  async function participate() {{
                    await fetch('/fixture/click', {{ method: 'POST' }});
                    if ({leave}) {{
                      location.replace('/left');
                      return;
                    }}
                    panel.hidden = true;
                    document.querySelector('#join').hidden = true;
                    document.querySelector('#joined').hidden = false;
                    if ({dom_only}) {{
                      await new Promise(resolve => setTimeout(resolve, expires + 40 - Date.now()));
                      const loss = document.createElement('div');
                      loss.textContent = '没抽中福袋';
                      panel.append(loss);
                      if ({slow_receipt}) {{
                        await new Promise(resolve => setTimeout(resolve, 13500));
                        loss.remove();
                        location.replace('/draw-disappeared');
                      }}
                      return;
                    }}
                    fetch('{JOIN}', {{ method: 'POST', body: 'condition_type=6&lottery_id=23' }});
                    fetch('{JOIN}', {{ method: 'POST', body: 'condition_type=6&lottery_id={ACTIVITY}' }});
                    await fetch('{DRAW}?room_id=456&lottery_id={ACTIVITY}&early=1');
                    await new Promise(resolve => setTimeout(resolve, expires + 40 - Date.now()));
                    await fetch('{DRAW}?room_id=999&lottery_id={ACTIVITY}');
                    await fetch('{DRAW}?room_id=456&lottery_id={ACTIVITY}');
                  }}
                </script>"#)) }
            }
        }))
        .route("/left", get(|| async { Html("<main>Different document</main>") }))
        .route("/draw-disappeared", get({
            let fixture = fixture.clone();
            move || {
                fixture.draw_disappeared.store(true, Ordering::Release);
                async { Html("<main>The drawing is over</main>") }
            }
        }))
        .route("/fixture/icon", post({
            let fixture = fixture.clone();
            move || {
                let mut clicks = fixture.clicks.lock().unwrap();
                if clicks.is_empty() && fixture.timed_participation() {
                    let loaded = fixture.room_loaded_ms.load(Ordering::Relaxed);
                    assert!(now_ms() - loaded >= 1000);
                }
                clicks.push("icon");
                async { StatusCode::NO_CONTENT }
            }
        }))
        .route("/fixture/click", post({
            let fixture = fixture.clone();
            move || {
                assert_eq!(fixture.status(), "prepared");
                if matches!(fixture.club, Some(ClubCase::NewMember | ClubCase::BalanceOff)) {
                    let enrolled = fixture.enrolled_at.load(Ordering::Relaxed);
                    assert!(enrolled > 0 && now_ms() - enrolled >= 2000);
                }
                if fixture.timed_participation() {
                    let remaining = fixture.end() * 1000 - now_ms();
                    assert!((1..=5_000).contains(&remaining), "clicked with {remaining} ms remaining");
                }
                fixture.clicks.lock().unwrap().push("join");
                async { StatusCode::NO_CONTENT }
            }
        }))
        .route("/fixture/enroll", post({
            let fixture = fixture.clone();
            move || {
                assert_eq!(fixture.status(), "prepared");
                let mut clicks = fixture.clicks.lock().unwrap();
                assert_eq!(*clicks, ["icon"]);
                clicks.push("enroll");
                fixture.enrolled_at.store(now_ms(), Ordering::Relaxed);
                async { StatusCode::NO_CONTENT }
            }
        }))
        .route("/fixture/wrong-price", post({
            let fixture = fixture.clone();
            move || {
                fixture.clicks.lock().unwrap().push("wrong price");
                async { StatusCode::NO_CONTENT }
            }
        }))
        .route(DETAILS, get({
            let fixture = fixture.clone();
            move || {
                let end = fixture.end();
                let conditions = if fixture.club.is_some() { json!([{"type":8}]) } else { json!([{"type":3},{"type":6}]) };
                async move { Json(json!({"status_code":0,"data":{"lottery_info":{
                    "lottery_id_str":ACTIVITY,"room_id_str":"456","draw_time":end,"conditions":conditions
                }}})) }
            }
        }))
        .route(JOIN, post({
            let fixture = fixture.clone();
            move |body: String| {
                assert!(fixture.clicks.lock().unwrap().contains(&"join"));
                assert!(body.ends_with(ACTIVITY) || body.ends_with("=23"));
                async { JOIN_BODY }
            }
        }))
        .route(DRAW, get(move |uri: Uri| {
            let body = fixture.draw(ACTIVITY, !uri.query().unwrap_or_default().contains("early=1"));
            async move { Json(body) }
        }))).await
}

async fn api(fixture: Arc<Fixture>, provider: std::net::SocketAddrV4) -> Server {
    Server::run(auth_with_provider(provider)
        .route("/api/browser/openAccountBrowser", post(|| async {
            Json(json!({"code":200,"data":{"externalId":FIRST}}))
        }))
        .route("/api/manager/startLiveLotteryBatch", post({
            let fixture = fixture.clone();
            move || {
                fixture.end.store(0, Ordering::Relaxed);
                async { Json(json!({"code":200,"data":{"tasks":[accounts()[0].clone()]}})) }
            }
        }))
        .route("/api/manager/liveLotteryStatus", post({
            let fixture = fixture.clone();
            move || {
                let reject = fixture.reject_join && fixture.room_loaded_ms.load(Ordering::Relaxed) > 0;
                let mut task = fixture.task(fixture.status());
                if fixture.close_after_draw && fixture.calls.lock().unwrap().last().is_some_and(|body| body["status"] == "won") {
                    task["progress"] = fixture.draw_progress();
                }
                async move {
                    if reject {
                        (StatusCode::CONFLICT, Json(json!({"code":409})))
                    } else {
                        (StatusCode::OK, Json(json!({"code":200,"data":task})))
                    }
                }
            }
        }))
        .route("/api/manager/assignRoom", post({
            let fixture = fixture.clone();
            move |Json(body): Json<Value>| {
                assert_eq!(body["fansClubLottery"], true);
                let end = fixture.assignment_end();
                let skip = fixture.skip_by_probability.load(Ordering::Relaxed);
                let last = fixture.calls.lock().unwrap().last().map(|body| body["status"].clone());
                let matched = if last.as_ref().is_some_and(|stage| stage == "prepared")
                    && matches!(fixture.club, Some(ClubCase::RegistrationChanged | ClubCase::RegistrationPaused |
                        ClubCase::RegistrationPhaseChanged | ClubCase::RegistrationRevisionChanged))
                {
                    assert!(body.get("skippedActivityIds").is_none());
                    fixture.terminal.notify_one();
                    json!({"requestId":"1","status":"NO_MATCH"})
                } else if fixture.close_after_draw && last.as_ref().is_some_and(|stage| stage == "next") {
                    fixture.rematched.notify_one();
                    json!({"requestId":"1","status":"NO_MATCH"})
                } else if let Some(ids) = body["skippedActivityIds"].as_array() {
                    assert!(skip || matches!(fixture.club, Some(ClubCase::RegistrationRejected | ClubCase::BalanceIgnore)));
                    assert_eq!(*ids, [json!(ACTIVITY)]);
                    fixture.terminal.notify_one();
                    json!({"requestId":"1","status":"NO_MATCH"})
                } else if now_ms() >= end * 1000 {
                    json!({"requestId":"1","status":"NO_MATCH"})
                } else {
                    let mut assigned = json!({
                        "requestId":"1","status":"STRICT_MATCH","assignmentKey":KEY,
                        "secondInspectMinimum":if skip { 0.2 } else { 0.1 },
                        "room":{"webRid":"177","roomId":"456","lotteryId":ACTIVITY,"endTime":end,"type":if fixture.club.is_some() { 8 } else { 3 }}
                    });
                    if fixture.tracked_rest == Some(false) {
                        assigned.as_object_mut().unwrap().remove("assignmentKey");
                    }
                    if fixture.timed_participation() {
                        assigned["preciseSecondJoin"] = json!({"minimum":4,"maximum":4});
                        assigned["beforeJoinWait"] = json!({"minimum":1,"maximum":1});
                    }
                    if fixture.club.is_some() {
                        assigned["lotteryScope"] = json!("fansClubOnly");
                        assigned["disableBalanceCheck"] = json!(fixture.club == Some(ClubCase::BalanceOff));
                    }
                    if fixture.close_after_draw {
                        assigned["closeBrowserAfterBagOpen"] = json!(true);
                    }
                    assigned
                };
                async move { Json(json!({"code":200,"data":matched})) }
            }
        }))
        .route("/api/manager/liveLotteryUpdate", post({
            let fixture = fixture.clone();
            move |Json(body): Json<Value>| {
                let stage = body["status"].as_str().unwrap();
                if matches!(stage, "assigned" | "prepared") && fixture.tracked_rest != Some(false) {
                    assert_eq!(body["assignmentKey"], KEY);
                } else {
                    assert!(body["assignmentKey"].is_null());
                }
                if !matches!(stage, "assigned" | "next" | "failed") {
                    assert_eq!(body["activityId"], ACTIVITY, "unexpected update body: {body}");
                    assert_eq!(body["roomId"], "456");
                    assert_eq!(body["webRid"], "177");
                    assert_eq!(body["endTime"], fixture.end());
                }
                if stage == "prepared" {
                    let prepared = body["preparationKey"].as_str().unwrap();
                    assert_ne!(prepared, KEY);
                    assert_eq!(prepared.len(), 22);
                    if fixture.club.is_some() {
                        assert_eq!(body["fansClubLottery"], true);
                    } else {
                        assert!(body["fansClubLottery"].is_null());
                    }
                    if fixture.club.is_none() || fixture.club == Some(ClubCase::ExistingMember) {
                        assert!(body["spendDiamonds"].is_null());
                    } else {
                        assert_eq!(body["spendDiamonds"], 1);
                    }
                }
                if stage == "joined" {
                    let observed = body["joinedObservedAt"].as_i64().unwrap();
                    assert!(observed > 0 && observed < fixture.end() * 1000);
                    if fixture.dom_only.load(Ordering::Relaxed) {
                        assert_eq!(body["receiptSource"], "dom");
                        assert!(body["platformReceiptHash"].is_null());
                    } else {
                        assert_eq!(body["platformReceiptHash"], format!("{:x}", Sha256::digest(JOIN_BODY)));
                    }
                }
                if stage == "won" {
                    let expected_draw = serde_json::to_vec(&fixture.draw(ACTIVITY, true)).unwrap();
                    assert_eq!(body["platformReceiptHash"], format!("{:x}", Sha256::digest(expected_draw)));
                    assert_eq!(body["prize"], json!({"kind":"diamond","quantity":37}));
                }
                let mut calls = fixture.calls.lock().unwrap();
                let retry_stage = stage == "joined" || (stage == "prepared" && fixture.timed_participation());
                let retry = if stage == "joined" && fixture.slow_participation_receipt {
                    !fixture.draw_disappeared.load(Ordering::Acquire)
                } else {
                    retry_stage && !calls.iter().any(|seen| seen["status"] == stage)
                };
                let rejected = (stage == "prepared" && fixture.club == Some(ClubCase::RegistrationRejected))
                    || (stage == "joined" && fixture.reject_join);
                let changed = stage == "prepared" && fixture.club == Some(ClubCase::RegistrationChanged);
                let registration_failed = stage == "prepared" && fixture.club == Some(ClubCase::RegistrationFailed);
                let draw_rejected = stage == "won" && fixture.club == Some(ClubCase::DrawRejected);
                let progress_conflict = if stage == "prepared" {
                    match fixture.club {
                        Some(ClubCase::RegistrationPaused) => Some(json!({"resumeAt":"2099-01-01T00:00:00Z"})),
                        Some(ClubCase::RegistrationPhaseChanged) => Some(json!({
                            "resumeAt":"2099-01-01T00:00:00Z", "fill":{"taskType":"redBag"}
                        })),
                        Some(ClubCase::RegistrationRevisionChanged) => Some(json!({"templateRevision":2})),
                        _ => None,
                    }
                } else {
                    None
                };
                let deadline = stage == "prepared" && fixture.club == Some(ClubCase::DeadlinePassed);
                let balance = stage == "insufficientBalance";
                let ignore_balance = fixture.club == Some(ClubCase::BalanceIgnore);
                let complete_early = stage == "joined" && !retry
                    && matches!(fixture.club, Some(ClubCase::ExistingMember | ClubCase::BalanceOff));
                let terminal = matches!(stage, "won" | "lost" | "unconfirmed" | "verification" | "failed")
                    || balance && !ignore_balance || deadline || complete_early;
                let task_status = match stage {
                    "assigned" | "next" => "waiting",
                    "won" if fixture.close_after_draw => "waiting",
                    "won" | "lost" | "unconfirmed" => "completed",
                    "verification" => "failed",
                    "insufficientBalance" if ignore_balance => "waiting",
                    "insufficientBalance" => "failed",
                    other => other,
                };
                let mut task = fixture.task(task_status);
                if stage == "won" && fixture.club == Some(ClubCase::NewMember) {
                    task["progress"] = json!({"lastResult":"won"});
                }
                if stage == "won" && fixture.close_after_draw {
                    fixture.draw_wait_end.store(now_ms() + 2500, Ordering::Relaxed);
                    task["progress"] = fixture.draw_progress();
                }
                if stage == "next" && fixture.close_after_draw {
                    assert!(now_ms() >= fixture.draw_wait_end.load(Ordering::Relaxed));
                    task["progress"] = json!({"lastResult":"won"});
                }
                if balance {
                    task["closeBrowser"] = json!(fixture.club == Some(ClubCase::BalanceClose));
                }
                if deadline {
                    task["scheduleDeadline"] = json!("2000-01-01T00:00:00Z");
                }
                if stage == "failed" {
                    assert_eq!(fixture.club, Some(ClubCase::RegistrationFailed));
                    assert_eq!(body["message"], "本机未能登记待参与活动");
                }
                if stage != "next" || fixture.tracked_rest.is_none() {
                    calls.push(body);
                }
                drop(calls);
                if terminal {
                    fixture.terminal.notify_one();
                }
                async move {
                    if rejected || draw_rejected {
                        (StatusCode::CONFLICT, Json(json!({"code":409})))
                    } else if changed {
                        (StatusCode::CONFLICT, Json(json!({"code":409,"data":{"templateChanged":true}})))
                    } else if let Some(progress) = progress_conflict {
                        (StatusCode::CONFLICT, Json(json!({"code":409,"data":{"id":201,"progress":progress}})))
                    } else if registration_failed {
                        (StatusCode::BAD_REQUEST, Json(json!({"code":400})))
                    } else if retry {
                        (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code":503})))
                    } else {
                        (StatusCode::OK, Json(json!({"code":200,"data":task})))
                    }
                }
            }
        }))
        .route("/api/notifications/sounds/get", post({
            let fixture = fixture.clone();
            move || {
                assert!(fixture.tracked_rest.is_some() || fixture.close_after_draw || matches!(fixture.club, Some(ClubCase::NewMember | ClubCase::BalanceStop | ClubCase::BalanceClose)) || fixture.verification.load(Ordering::Relaxed));
                fixture.sound_settings_requested.notify_one();
                async { Json(json!({"code":200,"data":{"playWinSound":false,"playErrorSound":false}})) }
            }
        }))
        .route("/api/manager/stopTask", post(|| async { Json(json!({"code":200})) }))).await
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_respects_the_original_temporary_lottery_round_deadline() {
    for tracked in [false, true] {
        let fixture = Arc::new(Fixture {
            tracked_rest: Some(tracked),
            ..Fixture::default()
        });
        let temp = Temp::new();
        let bit = FakeBitBrowser::start(&temp).await;
        let api = api(fixture.clone(), bit.address()).await;
        let site = site(fixture.clone()).await;
        let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
        workspace.browsers = Arc::new(temp.pool());
        workspace.tasks.home = Cow::Owned(site.url("/"));
        let workspace = Arc::new(workspace);
        login(&workspace).await;
        let started = call(
            &workspace,
            "StartBoundLiveTasks",
            vec![json!([{"windowId":1,"templateId":9}])],
        )
        .await;
        assert_eq!(started.code, 200);
        timeout(Duration::from_secs(23), fixture.terminal.notified())
            .await
            .unwrap();
        wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
        {
            let calls = fixture.calls.lock().unwrap();
            let (result, participation) = calls.split_last().unwrap();
            assert_eq!(result["phase"], "rest");
            assert_eq!(participation.last().unwrap()["status"], "joined");
            if tracked {
                assert_eq!(participation[0]["status"], "assigned");
                assert_eq!(result["status"], "won", "{calls:?}");
            } else {
                assert_eq!(participation[0]["status"], "prepared");
                assert_eq!(result["status"], "unconfirmed", "{calls:?}");
                assert_eq!(result["message"], "未在当前福袋面板确认开奖");
            }
        }
        workspace.close_browsers().await;
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_finishes_the_round_when_the_local_api_rejects_participation() {
    let fixture = Arc::new(Fixture {
        reject_join: true,
        ..Fixture::default()
    });
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let api = api(fixture.clone(), bit.address()).await;
    let site = site(fixture.clone()).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let started = call(
        &workspace,
        "StartBoundLiveTasks",
        vec![json!([{"windowId":1,"templateId":9}])],
    )
    .await;
    assert_eq!(started.code, 200);
    timeout(Duration::from_secs(24), fixture.terminal.notified())
        .await
        .unwrap();
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    {
        let calls = fixture.calls.lock().unwrap();
        let stages: Vec<_> = calls
            .iter()
            .map(|body| body["status"].as_str().unwrap())
            .collect();
        assert_eq!(
            stages,
            ["assigned", "prepared", "prepared", "joined", "unconfirmed"]
        );
        let result = calls.last().unwrap();
        assert_eq!(result["message"], "本机未能保存参与确认");
        assert!(result["prize"].is_null());
    }
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_observes_the_transient_lottery_draw_during_participation_retries() {
    let fixture = Arc::new(Fixture {
        dom_only: AtomicBool::new(true),
        slow_participation_receipt: true,
        ..Fixture::default()
    });
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let api = api(fixture.clone(), bit.address()).await;
    let site = site(fixture.clone()).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let result = call(
        &workspace,
        "StartBoundLiveTasks",
        vec![json!([{"windowId":1,"templateId":9}])],
    )
    .await;
    assert_eq!(result.code, 200, "{result:?}");
    timeout(Duration::from_secs(35), fixture.terminal.notified())
        .await
        .unwrap();
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    assert!(fixture.draw_disappeared.load(Ordering::Acquire));
    {
        let calls = fixture.calls.lock().unwrap();
        let (result, registration) = calls.split_last().unwrap();
        assert_eq!(result["status"], "lost", "{calls:?}");
        assert_eq!(result["receiptSource"], "dom");
        assert!(registration.len() > 3);
        for retry in &registration[2..] {
            assert_eq!(retry["status"], "joined");
            assert_eq!(*retry, registration[2]);
        }
    }
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn real_chromium_joins_after_registration_and_rechecks_the_badge_before_settlement() {
    let fixture = Arc::new(Fixture::default());
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let api = api(fixture.clone(), bit.address()).await;
    let site = site(fixture.clone()).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    for (leave, verification, skip, dom_only) in [
        (false, false, false, false),
        (true, false, false, false),
        (false, false, true, false),
        (false, false, false, true),
        (false, true, false, false),
    ] {
        fixture.leave.store(leave, Ordering::Relaxed);
        fixture.verification.store(verification, Ordering::Relaxed);
        fixture.skip_by_probability.store(skip, Ordering::Relaxed);
        fixture.dom_only.store(dom_only, Ordering::Relaxed);
        fixture.calls.lock().unwrap().clear();
        fixture.clicks.lock().unwrap().clear();
        let result = call(
            &workspace,
            "StartBoundLiveTasks",
            vec![json!([{"windowId":1,"templateId":9}])],
        )
        .await;
        assert_eq!(result.code, 200, "{result:?}");
        assert!(
            timeout(Duration::from_secs(35), fixture.terminal.notified())
                .await
                .is_ok(),
            "receipt state stalled: {:?}",
            *fixture.calls.lock().unwrap()
        );
        if skip {
            assert_eq!(
                call(&workspace, "StopAllLiveLotteryTasks", vec![])
                    .await
                    .code,
                200
            );
        }
        wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
        assert_eq!(
            page_count(&workspace, FIRST).await,
            usize::from(verification)
        );
        let calls = fixture.calls.lock().unwrap();
        let status = calls
            .iter()
            .map(|body| body["status"].as_str().unwrap())
            .collect::<Vec<_>>();
        if verification {
            assert_eq!(status, ["assigned", "verification"]);
            assert_eq!(calls[1]["message"], "直播间出现滑块验证，请检查账号窗口。");
            assert!(fixture.clicks.lock().unwrap().is_empty());
        } else if skip {
            assert_eq!(status, ["assigned"]);
            assert_eq!(*fixture.clicks.lock().unwrap(), ["icon"]);
        } else if leave {
            assert_eq!(*fixture.clicks.lock().unwrap(), ["icon", "join"]);
            assert_eq!(status, ["assigned", "prepared", "unconfirmed"]);
            assert_eq!(calls[2]["message"], "检查参与状态失败");
            assert!(calls[2]["platformReceiptHash"].is_null());
        } else {
            assert_eq!(*fixture.clicks.lock().unwrap(), ["icon", "join", "icon"]);
            if dom_only {
                assert_eq!(status, ["assigned", "prepared", "joined", "joined", "lost"]);
                assert_eq!(calls[2], calls[3]);
                assert_eq!(calls[4]["receiptSource"], "dom");
                assert_eq!(calls[4]["retryReceipt"], true);
            } else {
                assert_eq!(
                    status,
                    [
                        "assigned", "prepared", "prepared", "joined", "joined", "won"
                    ]
                );
                assert_eq!(calls[1], calls[2]);
                assert_eq!(calls[3], calls[4]);
                assert_eq!(calls[5]["receiptSource"], "platform");
                assert_eq!(calls[5]["retryReceipt"], true);
            }
        }
    }
    workspace.close_browsers().await;
}

async fn run_club_case(
    case: ClubCase,
    expected_statuses: &[&str],
    expected_clicks: &[&str],
    pages: usize,
) {
    let fixture = Arc::new(Fixture {
        club: Some(case),
        ..Fixture::default()
    });
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let api = api(fixture.clone(), bit.address()).await;
    let site = site(fixture.clone()).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let started = call(
        &workspace,
        "StartBoundLiveTasks",
        vec![json!([{"windowId":1,"templateId":9}])],
    )
    .await;
    assert_eq!(started.code, 200, "{case:?}: {started:?}");
    assert!(
        timeout(Duration::from_secs(23), fixture.terminal.notified())
            .await
            .is_ok(),
        "{case:?} stalled: {:?}, clicks: {:?}",
        *fixture.calls.lock().unwrap(),
        *fixture.clicks.lock().unwrap()
    );
    if matches!(
        case,
        ClubCase::ExistingMember
            | ClubCase::BalanceOff
            | ClubCase::BalanceIgnore
            | ClubCase::RegistrationRejected
            | ClubCase::RegistrationChanged
            | ClubCase::RegistrationPaused
            | ClubCase::RegistrationPhaseChanged
            | ClubCase::RegistrationRevisionChanged
    ) {
        assert_eq!(
            call(&workspace, "StopAllLiveLotteryTasks", vec![])
                .await
                .code,
            200
        );
    }
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    if matches!(
        case,
        ClubCase::NewMember | ClubCase::BalanceStop | ClubCase::BalanceClose
    ) {
        assert!(
            timeout(
                Duration::from_secs(3),
                fixture.sound_settings_requested.notified()
            )
            .await
            .is_ok(),
            "{case:?} did not read the notification sound settings"
        );
    }
    assert_eq!(page_count(&workspace, FIRST).await, pages, "{case:?}");
    let calls = fixture.calls.lock().unwrap().clone();
    let status = calls
        .iter()
        .map(|body| body["status"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(status, expected_statuses, "{case:?}");
    assert_eq!(*fixture.clicks.lock().unwrap(), expected_clicks, "{case:?}");
    if matches!(
        case,
        ClubCase::BalanceStop | ClubCase::BalanceClose | ClubCase::BalanceIgnore
    ) {
        assert!(now_ms() - fixture.enrolled_at.load(Ordering::Relaxed) >= 2000);
        assert!(calls.last().unwrap()["joinedObservedAt"].is_null());
    }
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn real_chromium_registers_one_diamond_before_enrolling_and_joins_as_a_member_without_spending()
 {
    run_club_case(
        ClubCase::NewMember,
        &["assigned", "prepared", "joined", "joined", "won"],
        &["icon", "enroll", "icon", "join", "icon"],
        0,
    )
    .await;
    run_club_case(
        ClubCase::ExistingMember,
        &["assigned", "prepared", "joined", "joined"],
        &["icon", "join", "icon"],
        0,
    )
    .await;
    run_club_case(
        ClubCase::BalanceOff,
        &["assigned", "prepared", "joined", "joined"],
        &["icon", "enroll", "join", "icon"],
        0,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn real_chromium_preserves_paid_balance_actions_and_never_clicks_on_a_rejected_or_expired_registration()
 {
    for (case, pages) in [
        (ClubCase::BalanceStop, 1),
        (ClubCase::BalanceClose, 0),
        (ClubCase::BalanceIgnore, 0),
    ] {
        run_club_case(
            case,
            &["assigned", "prepared", "insufficientBalance"],
            &["icon", "enroll"],
            pages,
        )
        .await;
    }
    for case in [ClubCase::RegistrationRejected, ClubCase::DeadlinePassed] {
        run_club_case(case, &["assigned", "prepared"], &["icon"], 0).await;
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_keeps_live_activities_eligible_after_template_and_rest_conflicts() {
    for case in [
        ClubCase::RegistrationChanged,
        ClubCase::RegistrationPaused,
        ClubCase::RegistrationPhaseChanged,
        ClubCase::RegistrationRevisionChanged,
    ] {
        run_club_case(case, &["assigned", "prepared"], &["icon"], 0).await;
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_reports_registration_failure_and_stops_when_the_draw_is_rejected() {
    run_club_case(
        ClubCase::RegistrationFailed,
        &["assigned", "prepared", "failed"],
        &["icon"],
        0,
    )
    .await;
    run_club_case(
        ClubCase::DrawRejected,
        &["assigned", "prepared", "joined", "joined", "won"],
        &["icon", "enroll", "icon", "join", "icon"],
        0,
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn closes_the_original_browser_after_the_draw_wait_and_before_matching_again() {
    let fixture = Arc::new(Fixture {
        close_after_draw: true,
        ..Fixture::default()
    });
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let api = api(fixture.clone(), bit.address()).await;
    let site = site(fixture.clone()).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.tasks.home = Cow::Owned(site.url("/"));
    workspace.browsers = Arc::new(temp.pool());
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let start = call(
        &workspace,
        "StartBoundLiveTasks",
        vec![json!([{"windowId":1,"templateId":9}])],
    )
    .await;
    assert_eq!(start.code, 200);
    timeout(Duration::from_secs(20), fixture.terminal.notified())
        .await
        .unwrap();
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    timeout(Duration::from_secs(8), fixture.rematched.notified())
        .await
        .unwrap();
    assert_eq!(page_count(&workspace, FIRST).await, 0);
    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    workspace.close_browsers().await;
}
