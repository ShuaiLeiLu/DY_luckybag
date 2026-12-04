use std::{
    sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{extract::Path, response::Html, routing::get};

use super::*;

const ROOM: &str = "456";
const ACTIVITY: &str = "9007199254741001";
const KEY: &str = "red-bag-fixture";
const DETAIL: &str = "/webcast/luckybox/box/list/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    Free,
    Heart,
    Ticket,
    FansClub,
    Balance,
    ChangedFrame,
    NoCountdown,
    Likes,
    TemplateChanged,
    SlowReceipt,
    LegacyRest,
    TrackedRest,
}

impl Case {
    fn subtype(self) -> &'static str {
        match self {
            Case::Heart | Case::Balance => "heart_diamond",
            Case::Ticket => "popular_gift",
            Case::FansClub => "fansclub_gift",
            Case::Likes => "like_diamond",
            _ => "common_diamond",
        }
    }

    fn extra(self) -> (&'static str, i32) {
        match self {
            Case::Heart | Case::Balance => ("钻石红包", 9),
            Case::Ticket => ("礼物红包", 1),
            Case::FansClub => ("礼物红包", 2),
            Case::Likes => ("钻石红包", 7),
            _ => ("钻石红包", -1),
        }
    }

    fn paid(self) -> bool {
        matches!(
            self,
            Case::Heart | Case::Balance | Case::Ticket | Case::FansClub
        )
    }
}

struct Fixture {
    case: Case,
    end: AtomicI64,
    calls: Mutex<Vec<Value>>,
    controls: Mutex<Vec<String>>,
    finished: Notify,
    draw_disappeared: AtomicBool,
    join_retries: AtomicUsize,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

fn task(status: &str) -> Value {
    let mut task =
        json!({"id":201,"windowId":1,"templateId":9,"taskType":"redBag","status":status});
    if status == "waiting" {
        task["progress"] = json!({"templateRevision":1});
    }
    task
}

impl Fixture {
    fn task(&self, status: &str) -> Value {
        let mut task = task(status);
        if matches!(self.case, Case::LegacyRest | Case::TrackedRest) {
            let resume =
                chrono::DateTime::from_timestamp(self.end.load(Ordering::Relaxed) - 2, 0).unwrap();
            task["progress"] = json!({
                "templateRevision":1,"resumeAt":resume.to_rfc3339(),"fill":{"taskType":"redBag"}
            });
        }
        task
    }
}

async fn api(fixture: Arc<Fixture>, provider: std::net::SocketAddrV4) -> Server {
    Server::run(auth_with_provider(provider)
        .route("/api/browser/openAccountBrowser", post(|| async {
            Json(json!({"code":200,"data":{"externalId":FIRST}}))
        }))
        .route("/api/manager/startLiveLotteryBatch", post({
            let fixture = fixture.clone();
            move || {
                let remaining = if fixture.case.paid() { 11 } else { 7 };
                fixture.end.store(now_ms() / 1000 + remaining, Ordering::Relaxed);
                async { Json(json!({"code":200,"data":{"tasks":[task("waiting")]}})) }
            }
        }))
        .route("/api/manager/liveLotteryStatus", post({
            let fixture = fixture.clone();
            move || async move { Json(json!({"code":200,"data":fixture.task("waiting")})) }
        }))
        .route("/api/manager/assignRoom", post({
            let fixture = fixture.clone();
            move |Json(body): Json<Value>| {
                assert_eq!(body["taskType"], "redBag");
                assert_eq!(body["redBagSpend"], true);
                let template_changed = fixture.case == Case::TemplateChanged
                    && fixture.calls.lock().unwrap().last().is_some_and(|body| body["status"] == "prepared");
                let mut data = if template_changed {
                    assert!(body.get("skippedActivityIds").is_none());
                    fixture.finished.notify_one();
                    json!({"requestId":"1","status":"NO_MATCH"})
                } else if body["skippedActivityIds"].is_array() {
                    assert_eq!(fixture.case, Case::Likes);
                    assert_eq!(body["skippedActivityIds"], json!([ACTIVITY]));
                    fixture.finished.notify_one();
                    json!({"requestId":"1","status":"NO_MATCH"})
                } else {
                    json!({"requestId":"1","status":"STRICT_MATCH","assignmentKey":KEY,
                        "redBagFindTimeoutSeconds":3, "room":{
                            "webRid":"177","roomId":ROOM,"redBagId":ACTIVITY,
                            "redBagSubType":fixture.case.subtype(),"endTime":fixture.end.load(Ordering::Relaxed)
                        }})
                };
                if fixture.case == Case::LegacyRest {
                    data.as_object_mut().unwrap().remove("assignmentKey");
                }
                async move { Json(json!({"code":200,"data":data})) }
            }
        }))
        .route("/api/manager/liveLotteryUpdate", post({
            let fixture = fixture.clone();
            move |Json(body): Json<Value>| {
                let stage = body["status"].as_str().unwrap();
                assert_eq!(body["taskType"], "redBag");
                if !matches!(stage, "assigned" | "next") {
                    assert_eq!(body["activityId"], ACTIVITY);
                    assert_eq!(body["roomId"], ROOM);
                    assert_eq!(body["endTime"], fixture.end.load(Ordering::Relaxed));
                }
                let response = match stage {
                    "next" => fixture.task("waiting"),
                    "assigned" => {
                        assert_eq!(body["assignmentKey"], KEY);
                        fixture.task("waiting")
                    }
                    "prepared" => {
                        if fixture.case == Case::LegacyRest {
                            assert!(body["assignmentKey"].is_null());
                        } else {
                            assert_eq!(body["assignmentKey"], KEY);
                        }
                        assert_eq!(body["redBagSubType"], fixture.case.subtype());
                        let copies = if matches!(fixture.case, Case::Ticket | Case::FansClub) { 0 } else { 2 };
                        assert_eq!(body["redBagPanel"], json!({"prizeCount":10,"copiesCount":copies}));
                        assert_eq!(body["spendDiamonds"], if fixture.case.paid() { json!(1) } else { Value::Null });
                        fixture.task("prepared")
                    }
                    "joined" => {
                        assert_eq!(body["receiptSource"], "dom");
                        let observed = body["joinedObservedAt"].as_i64().unwrap();
                        assert!(observed > 0 && observed < fixture.end.load(Ordering::Relaxed) * 1000);
                        assert!(body["platformReceiptHash"].is_null());
                        task("joined")
                    }
                    "won" => {
                        assert_eq!(body["receiptSource"], "dom");
                        assert_eq!(body["prize"], json!({"kind":"diamond","quantity":7}));
                        task("completed")
                    }
                    "insufficientBalance" => task("failed"),
                    "unconfirmed" => task("completed"),
                    other => panic!("unexpected update {other}"),
                };
                let terminal = matches!(stage, "won" | "insufficientBalance" | "unconfirmed");
                let template_changed = stage == "prepared" && fixture.case == Case::TemplateChanged;
                let retry = stage == "joined" && fixture.case == Case::SlowReceipt
                    && !fixture.draw_disappeared.load(Ordering::Acquire);
                if retry {
                    fixture.join_retries.fetch_add(1, Ordering::Relaxed);
                } else if stage != "next" {
                    fixture.calls.lock().unwrap().push(body);
                }
                if terminal {
                    fixture.finished.notify_one();
                }
                async move {
                    if template_changed {
                        (StatusCode::CONFLICT, Json(json!({"code":409,"data":{"templateChanged":true}})))
                    } else if retry {
                        (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code":503})))
                    } else {
                        (StatusCode::OK, Json(json!({"code":200,"data":response})))
                    }
                }
            }
        }))
        .route("/api/notifications/sounds/get", post(|| async {
            Json(json!({"code":200,"data":{"playWinSound":false,"playErrorSound":false}}))
        }))
        .route("/api/manager/stopTask", post(|| async { Json(json!({"code":200})) }))).await
}

async fn site(fixture: Arc<Fixture>) -> Server {
    let app = Router::new()
        .route("/177", get(|| async {
            Html(format!(r#"<!doctype html>
            <meta http-equiv="Content-Security-Policy" content="frame-src 'self'">
            <button class="redpacket-short-touch" onclick="openPanel()">红包</button>
            <div id="short_touch_land_redpacket_land"><iframe id="packet" src="/packet" hidden></iframe></div>
            <div id="RightPanelLayout"><iframe id="club" src="/club" hidden></iframe></div>
            <div id="recharge-web"></div>
            <script>
            async function openPanel() {{
                await fetch('/fixture/icon', {{method: 'POST'}});
                document.querySelector('#packet').hidden = false;
                await fetch('{DETAIL}?room_id={ROOM}');
            }}
            function clearActivity() {{
                return fetch('{DETAIL}?room_id={ROOM}&draw=1');
            }}
            </script>"#))
        }))
        .route("/packet", get({
            let fixture = fixture.clone();
            move || {
                let end = fixture.end.load(Ordering::Relaxed) * 1000;
                let case = fixture.case;
                let conditions = match case {
                    Case::Heart | Case::Balance => "送小心心 花费1钻",
                    Case::Ticket => "人气红包 送人气票 花费1钻",
                    Case::FansClub => "团粉红包 送灯牌 花费1钻",
                    Case::Likes => "点赞3次抢红包",
                    _ => "",
                };
                let confirmation = if case == Case::Ticket {
                    "送出 1 个 人气票 需要支付1钻，确定支付吗？"
                } else {
                    "送小心心 花费1钻"
                };
                let club = case == Case::FansClub;
                let balance = case == Case::Balance;
                let changed = case == Case::ChangedFrame;
                let no_countdown = case == Case::NoCountdown;
                let dialog = matches!(case, Case::Heart | Case::Ticket);
                let clear_detail = case == Case::Free;
                let slow_receipt = case == Case::SlowReceipt;
                async move { Html(format!(r#"<!doctype html>
                    <section class="scale_container">
                        <raw-text>红包10</raw-text><raw-text>共2份</raw-text>
                        <raw-text id="conditions">{conditions}</raw-text>
                        <x-view class="snatch_button_container" accessibility-label="抢" user-interaction-enabled="true" onclick="claim()">抢</x-view>
                        <x-view class="count_down_canvas_container_exp" hidden>0秒</x-view>
                        <lynx-wrapper hidden>{confirmation}<button onclick="gift()" class="root-button-area-right-container">确定</button></lynx-wrapper>
                    </section>
                    <script>
                    const until = {end};
                    const button = document.querySelector('.snatch_button_container');
                    const panel = document.querySelector('.scale_container');
                    let clubSent = false;
                    async function claim() {{
                        await fetch('/fixture/claim', {{method: 'POST'}});
                        if ({balance}) {{
                            parent.document.querySelector('#recharge-web').textContent = '钻石余额不足';
                        }} else if ({changed}) {{
                            location.replace('/replaced');
                        }} else if ({club} && !clubSent) {{
                            parent.document.querySelector('#club').hidden = false;
                            button.hidden = true;
                        }} else if ({dialog}) {{
                            document.querySelector('lynx-wrapper').hidden = false;
                            button.hidden = true;
                        }} else {{
                            joined();
                        }}
                    }}
                    async function gift() {{
                        await fetch('/fixture/gift', {{method: 'POST'}});
                        document.querySelector('lynx-wrapper').hidden = true;
                        joined();
                    }}
                    window.markClubSent = () => {{
                        clubSent = true;
                        document.querySelector('#conditions').textContent = '团粉红包 今日已送过灯牌';
                        button.hidden = false;
                    }};
                    function joined() {{
                        if (!{no_countdown}) {{
                            document.querySelector('.count_down_canvas_container_exp').hidden = false;
                        }}
                        setTimeout(async () => {{
                            panel.innerHTML = '<raw-text>获得7钻石</raw-text>';
                            if ({clear_detail}) await parent.clearActivity();
                            if ({slow_receipt}) {{
                                await new Promise(resolve => setTimeout(resolve, 3500));
                                panel.innerHTML = '';
                                location.replace('/draw-disappeared');
                            }}
                        }}, Math.max(0, until + 100 - Date.now()));
                    }}
                    </script>"#)) }
            }
        }))
        .route("/draw-disappeared", get({
            let fixture = fixture.clone();
            move || {
                fixture.draw_disappeared.store(true, Ordering::Release);
                async { Html("<main>The drawing is over</main>") }
            }
        }))
        .route("/replaced", get(|| async {
            Html(r#"<div class="scale_container"><raw-text>获得99钻石</raw-text></div>"#)
        }))
        .route("/club", get(|| async {
            Html(r#"<!doctype html><div class="user-after-content"><div class="task-list">
              <div>送灯牌 花费1钻 <button class="item-right-btn-text" onclick="complete()">完成任务</button></div>
            </div></div><script>
            async function complete() {
                await fetch('/fixture/club', {method: 'POST'});
                parent.document.querySelector('#packet').contentWindow.markClubSent();
            }
            </script>"#)
        }))
        .route("/fixture/{event}", post({
            let fixture = fixture.clone();
            move |Path(event): Path<String>| {
                let calls = fixture.calls.lock().unwrap();
                if event == "icon" && fixture.case == Case::LegacyRest {
                    assert!(calls.is_empty());
                } else {
                    let expected = if event == "icon" { "assigned" } else { "prepared" };
                    assert_eq!(calls.last().unwrap()["status"], expected);
                }
                fixture.controls.lock().unwrap().push(event);
                async { StatusCode::NO_CONTENT }
            }
        }))
        .route(DETAIL, get(move |uri: axum::http::Uri| {
            let data = if uri.query().unwrap().contains("draw=1") {
                json!([])
            } else {
                let (title, tab) = fixture.case.extra();
                let send_time = (fixture.end.load(Ordering::Relaxed) - 20) * 1000;
                let tab = (tab >= 0).then_some(tab);
                json!([{"box_id_str":ACTIVITY,"send_time":send_time.to_string(),"delay_time":20,
                    "title":title,"biz_extra":json!({"box_tab_type":tab}).to_string()}])
            };
            async move { Json(json!({"status_code":0,"data":data})) }
        }));
    Server::run(app).await
}

async fn run(case: Case, expected_updates: &[&str], expected_controls: &[&str]) {
    let fixture = Arc::new(Fixture {
        case,
        end: AtomicI64::new(0),
        calls: Mutex::new(Vec::new()),
        controls: Mutex::new(Vec::new()),
        finished: Notify::new(),
        draw_disappeared: AtomicBool::new(false),
        join_retries: AtomicUsize::new(0),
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
    let response = call(
        &workspace,
        "StartBoundLiveTasks",
        vec![json!([{"windowId":1,"templateId":9}])],
    )
    .await;
    assert_eq!(response.code, 200, "{case:?} {response:?}");
    assert!(
        timeout(
            Duration::from_secs(if case == Case::SlowReceipt { 25 } else { 16 }),
            fixture.finished.notified()
        )
        .await
        .is_ok(),
        "{case:?} stalled: {:?}, controls: {:?}",
        *fixture.calls.lock().unwrap(),
        *fixture.controls.lock().unwrap()
    );
    if matches!(case, Case::Likes | Case::TemplateChanged) {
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
        usize::from(case == Case::Balance)
    );
    let calls = fixture.calls.lock().unwrap().clone();
    let actual = calls
        .iter()
        .map(|body| body["status"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(actual, expected_updates, "{case:?}");
    assert_eq!(
        *fixture.controls.lock().unwrap(),
        expected_controls,
        "{case:?}"
    );
    if case == Case::NoCountdown {
        assert_eq!(
            calls[2]["message"],
            "未看到抢包后的倒计时，当前红包面板显示中奖"
        );
    }
    if case == Case::SlowReceipt {
        assert!(fixture.draw_disappeared.load(Ordering::Acquire));
        assert!(fixture.join_retries.load(Ordering::Relaxed) > 0);
    }
    if case == Case::LegacyRest {
        assert_eq!(calls.last().unwrap()["message"], "未在当前红包面板确认开奖");
    }
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_respects_the_original_temporary_red_bag_round_deadline() {
    run(
        Case::LegacyRest,
        &["prepared", "joined", "unconfirmed"],
        &["icon", "claim"],
    )
    .await;
    run(
        Case::TrackedRest,
        &["assigned", "prepared", "joined", "won"],
        &["icon", "claim"],
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_observes_the_transient_red_bag_draw_during_participation_retries() {
    run(
        Case::SlowReceipt,
        &["assigned", "prepared", "joined", "won"],
        &["icon", "claim"],
    )
    .await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn real_chromium_red_bag_records_only_confirmed_claims_and_keeps_the_original_panel() {
    run(
        Case::Free,
        &["assigned", "prepared", "joined", "won"],
        &["icon", "claim"],
    )
    .await;
    run(
        Case::ChangedFrame,
        &["assigned", "prepared", "unconfirmed"],
        &["icon", "claim"],
    )
    .await;
    run(
        Case::NoCountdown,
        &["assigned", "prepared", "unconfirmed"],
        &["icon", "claim"],
    )
    .await;
    run(Case::Likes, &["assigned"], &["icon"]).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn real_chromium_red_bag_stays_eligible_when_preparation_conflicts_with_a_new_template() {
    run(Case::TemplateChanged, &["assigned", "prepared"], &["icon"]).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn real_chromium_red_bag_confirms_original_one_diamond_gifts_and_balance_exactly_once() {
    for case in [Case::Heart, Case::Ticket] {
        run(
            case,
            &["assigned", "prepared", "joined", "won"],
            &["icon", "claim", "gift"],
        )
        .await;
    }
    run(
        Case::FansClub,
        &["assigned", "prepared", "joined", "won"],
        &["icon", "claim", "club", "claim"],
    )
    .await;
    run(
        Case::Balance,
        &["assigned", "prepared", "insufficientBalance"],
        &["icon", "claim"],
    )
    .await;
}
