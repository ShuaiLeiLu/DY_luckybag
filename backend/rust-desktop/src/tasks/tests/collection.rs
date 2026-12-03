use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::browser::tests::{collection_home, page_count};
use axum::{http::Uri, response::Html, routing::get};

use super::*;

mod group_modes;
mod group_sources;
mod scheduled;

const FEED: &str = "/webcast/feed/";
const ACCOUNT: &str = "/webcast/user/me/";
const ENTRY: &str = "/webcast/room/web/enter/";
const LOTTERY: &str = "/webcast/lottery/melon/lottery_info/";
const RED: &str = "/webcast/luckybox/box/list/";

#[derive(Default)]
struct Fixture {
    account_reads: AtomicUsize,
    first_account_entered: Notify,
    release_first_account: Option<Notify>,
    anonymous_account: bool,
    feed_status: Option<StatusCode>,
    reject_start: bool,
    launches: AtomicUsize,
    rooms: AtomicUsize,
    uploads: Mutex<Vec<Value>>,
    ready: Notify,
}

async fn workbench(fixture: Arc<Fixture>) -> Server {
    Server::run(
        auth()
            .route("/api/manager/getGroupList", post(|| async {
                Json(json!({"code":200,"data":[{"id":1,"windows":[{"id":1}]}]}))
            }))
            .route("/api/browser/openAccountBrowser", post(|Json(input): Json<Value>| async move {
                assert_eq!(input["windowId"], 1);
                Json(json!({"code":200,"data":{"profileId":FIRST}}))
            }))
            .route("/api/manager/liveCollectionScope", post(|Json(input): Json<Value>| async move {
                assert_eq!(input["taskType"], "bound");
                assert_eq!(input["accounts"][0]["windowId"], 1);
                Json(json!({"code":200,"data":{"scope":"all"}}))
            }))
            .route("/api/manager/startLiveLotteryBatch", post({
                let fixture = fixture.clone();
                move || {
                    assert_eq!(fixture.account_reads.load(Ordering::Relaxed), 1);
                    fixture.launches.fetch_add(1, Ordering::Relaxed);
                    let rejected = fixture.reject_start;
                    async move {
                        if rejected {
                            return (StatusCode::CONFLICT, Json(json!({"code":409,"message":"任务状态已变更"})));
                        }
                        let mut task = accounts()[0].clone();
                        task["restTaskType"] = json!("redBag");
                        (StatusCode::OK, Json(json!({"code":200,"data":{"tasks":[task]}})))
                    }
                }
            }))
            .route("/api/manager/liveLotteryStatus", post(|| async {
                let mut task = running(201);
                task["restTaskType"] = json!("redBag");
                Json(json!({"code":200,"data":task}))
            }))
            .route("/api/manager/assignRoom", post(|| async {
                Json(json!({"code":200,"data":{
                    "requestId":"1","status":"NO_MATCH","closeBrowserWhenNoMatch":true
                }}))
            }))
            .route("/api/manager/stopTask", post(|| async { Json(json!({"code":200})) }))
            .route("/api/v2/checkLiveRoom", post(|Json(input): Json<Value>| async move {
                assert_eq!(input, json!({"lotteryWebRidList":["177","178"],"redBagWebRidList":["177"],"requireExecutionDetails":true}));
                Json(json!({"code":200,"data":{"lotteryWebRidList":["177"],"redBagWebRidList":["177"]}}))
            }))
            .route("/api/v2/addLiveRoom", post(move |Json(input): Json<Value>| {
                let mut uploads = fixture.uploads.lock().unwrap();
                uploads.push(input);
                fixture.ready.notify_one();
                async { Json(json!({"code":200})) }
            })),
    ).await
}

async fn website(fixture: Arc<Fixture>, rate_limited: bool) -> Server {
    let feed_status = fixture.feed_status;
    Server::run(Router::new()
        .route("/", get(|| async {
            collection_home(format!(r#"<!doctype html><a href="/177">房间</a><script>
              fetch('{ACCOUNT}'); fetch('{FEED}');
            </script>"#))
        }))
        .route(ACCOUNT, get({
            let fixture = fixture.clone();
            move |uri: Uri, headers: HeaderMap| {
                let fixture = fixture.clone();
                async move {
                    let active = uri.query().is_some();
                    if active {
                        assert!(uri.query().unwrap().contains("aid=6383"));
                        assert!(headers["cookie"].to_str().unwrap().contains("sessionid=collection-fixture"));
                        assert_eq!(headers["x-secsdk-csrf-token"], "collection-csrf");
                        assert!(!headers.contains_key("authorization"));
                        if fixture.account_reads.fetch_add(1, Ordering::Relaxed) == 0 {
                            fixture.first_account_entered.notify_one();
                            if let Some(release) = &fixture.release_first_account {
                                release.notified().await;
                            }
                        }
                    }
                    if active && rate_limited { return (StatusCode::TOO_MANY_REQUESTS, Json(json!({}))); }
                    (StatusCode::OK, Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":active && fixture.anonymous_account}})))
                }
            }
        }))
        .route(FEED, get(move || async move {
            if let Some(status) = feed_status { return (status, Json(json!({}))); }
            let row = |id, room, red| json!({"data":{"id_str":room,"user_count":"83","owner":{"web_rid":id},
                "others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":true,"has_ongoing_lucky_money":red}}}});
            (StatusCode::OK, Json(json!({"status_code":0,"data":[row("177","999",true),row("178","234",false)]})))
        }))
        .route("/177", get({
            let fixture = fixture.clone();
            move || {
                fixture.rooms.fetch_add(1, Ordering::Relaxed);
                async { Html(format!(r#"<!doctype html><meta http-equiv="Content-Security-Policy" content="frame-src 'self'">
                <iframe src="/foreign"></iframe>
                <button class="redpacket-short-touch" onclick="fetch('{RED}?room_id=456')">红包</button>
                <script>
                    fetch('{LOTTERY}?room_id=999');
                    fetch('{LOTTERY}?room_id=456');
                    setTimeout(() => fetch('{ENTRY}?web_rid=177'), 150);
                </script>"#)) }
            }
        }))
        .route("/178", get({
            let fixture = fixture.clone();
            move || {
                fixture.rooms.fetch_add(100, Ordering::Relaxed);
                async { Html("<main>查重已排除</main>") }
            }
        }))
        .route("/foreign", get(|| async {
            Html(format!("<script>fetch('{LOTTERY}?room_id=456&foreign=1');</script>"))
        }))
        .route(ENTRY, get(|| async {
            Json(json!({"status_code":0,"data":{"data":[{"id_str":"456","user_count":"90"}]}}))
        }))
        .route(LOTTERY, get(|uri: Uri| async move {
            if uri.query().is_some_and(|query| query.starts_with("aid=")) {
                return Json(json!({"status_code":0,"data":{}}));
            }
            let end = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 180;
            let id = if uri.query() == Some("room_id=456") { "9007199254740999" } else { "1" };
            Json(json!({"status_code":0,"data":{"lottery_info":{
                "lottery_id_str":id,"draw_time":end,"lucky_count":4,"candidate_num":"12","prize_count":10,
                "prize_info":{"name":"合成奖品","type":2},"conditions":[{"type":3},{"type":6}]
            }}}))
        }))
        .route(RED, get(|uri: Uri| async move {
            if uri.query().is_some_and(|query| query.starts_with("aid=")) {
                return Json(json!({"status_code":0,"data":[]}));
            }
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
            let packet = json!({"box_id_str":"9007199254740998","send_time":(now * 1000).to_string(),
                "delay_time":180,"diamond_count":108,"title":"钻石红包","business_type":2,
                "biz_extra":r#"{"tags":["first","second","13份","27份"]}"#});
            Json(json!({"status_code":0,"data":[packet.clone(),packet]}))
        }))).await
}

async fn setup_capture(
    fixture: Fixture,
    rate_limited: bool,
) -> (Arc<Fixture>, Arc<Workspace>, Temp, Server, Server) {
    let fixture = Arc::new(fixture);
    let api = workbench(Arc::clone(&fixture)).await;
    let site = website(Arc::clone(&fixture), rate_limited).await;
    let temp = Temp::new();
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    (fixture, workspace, temp, api, site)
}

async fn start_collection(workspace: &Arc<Workspace>) -> Reply {
    call(
        workspace,
        "StartLiveTasksUsingGroupCollection",
        vec![
            json!([{"windowId":1,"templateId":9}]),
            json!("bound"),
            json!([]),
        ],
    )
    .await
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_collects_the_confirmed_room_and_submits_only_uncollected_activities() {
    let (fixture, workspace, _temp, _api, _site) = setup_capture(Fixture::default(), false).await;
    let status = call(
        &workspace,
        "SetLotteryCollectionThreadCount",
        vec![json!(1.2)],
    )
    .await;
    assert_eq!(status.data["threadCount"], 1.2);
    let started = start_collection(&workspace).await;
    assert_eq!(started.code, 200, "{started:?}");
    timeout(Duration::from_secs(7), fixture.ready.notified())
        .await
        .unwrap();
    let uploads = fixture.uploads.lock().unwrap().clone();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0]["lotteryList"].as_array().unwrap().len(), 1);
    assert_eq!(
        uploads[0]["lotteryList"][0]["lotteryId"],
        "9007199254740999"
    );
    assert_eq!(uploads[0]["lotteryList"][0]["roomId"], "456");
    assert_eq!(uploads[0]["lotteryList"][0]["onlineTotal"], 90);
    assert_eq!(uploads[0]["redBagList"].as_array().unwrap().len(), 1);
    assert_eq!(uploads[0]["redBagList"][0]["redBagId"], "9007199254740998");
    assert_eq!(fixture.rooms.load(Ordering::Relaxed), 1);
    timeout(Duration::from_secs(3), async {
        loop {
            let state = call(&workspace, "LotteryCollectionStatus", vec![]).await;
            if state.data["submitted"] == 2 {
                assert_eq!(state.data["status"], "running");
                assert_eq!(state.data["checked"], 1);
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(
        call(
            &workspace,
            "SetLotteryCollectionThreadCount",
            vec![json!(2)]
        )
        .await
        .code,
        409
    );
    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    timeout(Duration::from_secs(5), async {
        loop {
            if call(&workspace, "LotteryCollectionStatus", vec![])
                .await
                .data["status"]
                == "stopped"
            {
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    let scope = call(&workspace, "SetLotteryCollectionScope", vec![json!("all")]).await;
    assert_eq!(scope.data["scope"], "all");
    let manual = call(&workspace, "StartLotteryCollection", vec![json!([])]).await;
    assert_eq!(manual.data["status"], "running");
    assert!(manual.data["automatic"].is_null());
    timeout(Duration::from_secs(12), fixture.ready.notified())
        .await
        .unwrap();
    assert_eq!(fixture.uploads.lock().unwrap().len(), 2);
    assert_eq!(fixture.launches.load(Ordering::Relaxed), 1);
    assert_eq!(
        call(&workspace, "StopLotteryCollection", vec![]).await.data["status"],
        "stopping"
    );
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_stops_collection_on_platform_denial_before_starting_a_task() {
    let (fixture, workspace, _temp, _api, _site) = setup_capture(Fixture::default(), true).await;
    let rejected = start_collection(&workspace).await;
    assert_eq!(rejected.code, 424, "{rejected:?}");
    assert!(rejected.message.contains("平台限制"));
    assert_eq!(fixture.launches.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.rooms.load(Ordering::Relaxed), 0);
    assert!(fixture.uploads.lock().unwrap().is_empty());
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_rejects_an_anonymous_account_before_the_first_room_scan() {
    let (fixture, workspace, _temp, _api, _site) = setup_capture(
        Fixture {
            anonymous_account: true,
            ..Fixture::default()
        },
        false,
    )
    .await;
    let reply = start_collection(&workspace).await;
    assert_eq!(
        (reply.code, reply.message.as_str()),
        (
            424,
            "所选账号窗口未能启动采集。所选分组没有已登录抖音的采集窗口。"
        )
    );
    assert_eq!(fixture.account_reads.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.launches.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.rooms.load(Ordering::Relaxed), 0);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_stops_waiting_for_account_confirmation_without_launching_a_task() {
    let (fixture, workspace, _temp, _api, _site) = setup_capture(
        Fixture {
            release_first_account: Some(Notify::new()),
            ..Fixture::default()
        },
        false,
    )
    .await;
    let launching = tokio::spawn({
        let workspace = workspace.clone();
        async move { start_collection(&workspace).await }
    });
    timeout(
        Duration::from_secs(6),
        fixture.first_account_entered.notified(),
    )
    .await
    .unwrap();
    let stopped = call(&workspace, "StopLotteryCollection", vec![]).await;
    assert_eq!(stopped.data["status"], "stopping");
    let reply = timeout(Duration::from_secs(2), launching)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.code, 409);
    fixture.release_first_account.as_ref().unwrap().notify_one();
    timeout(Duration::from_secs(4), async {
        while call(&workspace, "LotteryCollectionStatus", vec![])
            .await
            .data["status"]
            != "stopped"
        {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(fixture.launches.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.rooms.load(Ordering::Relaxed), 0);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_cancels_an_unaccepted_group_collector_when_the_start_call_is_dropped() {
    exercise_cancelled_group_start(false).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_document_replacement_cancels_group_start_before_handoff() {
    exercise_cancelled_group_start(true).await;
}

async fn exercise_cancelled_group_start(reload: bool) {
    let (fixture, workspace, _temp, _api, _site) = setup_capture(
        Fixture {
            release_first_account: Some(Notify::new()),
            ..Fixture::default()
        },
        false,
    )
    .await;
    let generation = workspace.session_generation().unwrap();
    let account = crate::browser::scheduled_account(&workspace, 1, FIRST, "", 0).unwrap();
    let original = workspace
        .browsers
        .task_page(&workspace, generation, &account)
        .await
        .unwrap();
    let documents = crate::DocumentLifetime::default();
    let launching = tokio::spawn({
        let workspace = workspace.clone();
        let document = documents.capture().unwrap();
        async move { document.run(start_collection(&workspace)).await }
    });
    timeout(
        Duration::from_secs(6),
        fixture.first_account_entered.notified(),
    )
    .await
    .unwrap();
    assert_eq!(page_count(&workspace, FIRST).await, 2);
    if reload {
        documents.committed();
        let reply = timeout(Duration::from_secs(2), launching)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(reply.code, 409, "{reply:?}");
    } else {
        launching.abort();
        assert!(launching.await.unwrap_err().is_cancelled());
    }

    timeout(Duration::from_secs(3), async {
        while call(&workspace, "LotteryCollectionStatus", vec![])
            .await
            .data["status"]
            != "stopped"
        {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the provisional collector remained active after the start call was dropped");
    fixture.release_first_account.as_ref().unwrap().notify_one();
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    assert!(original.is_open());
    assert_eq!(fixture.launches.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.rooms.load(Ordering::Relaxed), 0);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_keeps_the_accepted_group_collector_when_the_task_request_fails() {
    let (fixture, workspace, _temp, _api, _site) = setup_capture(
        Fixture {
            reject_start: true,
            feed_status: Some(StatusCode::SERVICE_UNAVAILABLE),
            ..Fixture::default()
        },
        false,
    )
    .await;
    let reply = start_collection(&workspace).await;
    assert_eq!(
        (reply.code, reply.message.as_str()),
        (409, "任务状态已变更")
    );
    assert_eq!(fixture.launches.load(Ordering::Relaxed), 1);
    let status = call(&workspace, "LotteryCollectionStatus", vec![]).await;
    assert_eq!(status.data["status"], "running");
    assert_eq!(status.data["accountSession"], "online");
    let reply = call(&workspace, "StopLotteryCollection", vec![]).await;
    assert_eq!(reply.data["status"], "stopping");
    workspace.close_browsers().await;
}
