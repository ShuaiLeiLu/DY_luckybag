use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::browser::tests::{FakeBitBrowserDetail, page_count};
use axum::{http::Uri, routing::get};

use super::*;

mod group_modes;
mod group_sources;
mod scheduled;

const FEED: &str = "/webcast/feed/";
const LOTTERY: &str = "/webcast/lottery/melon/lottery_info/";
const RED: &str = "/webcast/luckybox/box/list/";
const TEST_COOKIE: &str = "sessionid=collection-fixture; msToken=collection-ms-token";

fn test_cookie_entries() -> Value {
    json!([
        {"name":"sessionid","value":"collection-fixture","domain":".douyin.com"},
        {"name":"msToken","value":"collection-ms-token","domain":".douyin.com"}
    ])
}

#[derive(Default)]
struct Fixture {
    feed_status: Option<StatusCode>,
    reject_start: bool,
    launches: AtomicUsize,
    rooms: AtomicUsize,
    uploads: Mutex<Vec<Value>>,
    ready: Notify,
}

async fn workbench(fixture: Arc<Fixture>, provider: std::net::SocketAddrV4) -> Server {
    Server::run(
        auth_with_provider(provider)
            .route(
                "/api/manager/getGroupList",
                post(|| async {
                    Json(json!({"code":200,"data":[{"id":1,"windows":[{"id":1}]}]}))
                }),
            )
            .route(
                "/api/browser/openAccountBrowser",
                post(|Json(input): Json<Value>| async move {
                    assert_eq!(input["windowId"], 1);
                    Json(json!({"code":200,"data":{"externalId":FIRST}}))
                }),
            )
            .route(
                "/api/manager/liveCollectionScope",
                post(|Json(input): Json<Value>| async move {
                    assert_eq!(input["taskType"], "bound");
                    assert_eq!(input["accounts"][0]["windowId"], 1);
                    Json(json!({"code":200,"data":{"scope":"all"}}))
                }),
            )
            .route(
                "/api/manager/startLiveLotteryBatch",
                post({
                    let fixture = fixture.clone();
                    move || {
                        fixture.launches.fetch_add(1, Ordering::Relaxed);
                        let rejected = fixture.reject_start;
                        async move {
                            if rejected {
                                return (
                                    StatusCode::CONFLICT,
                                    Json(json!({"code":409,"message":"任务状态已变更"})),
                                );
                            }
                            let mut task = accounts()[0].clone();
                            task["restTaskType"] = json!("redBag");
                            (
                                StatusCode::OK,
                                Json(json!({"code":200,"data":{"tasks":[task]}})),
                            )
                        }
                    }
                }),
            )
            .route(
                "/api/manager/liveLotteryStatus",
                post(|| async {
                    let mut task = running(201);
                    task["restTaskType"] = json!("redBag");
                    Json(json!({"code":200,"data":task}))
                }),
            )
            .route(
                "/api/manager/assignRoom",
                post(|| async {
                    Json(json!({"code":200,"data":{
                        "requestId":"1","status":"NO_MATCH","closeBrowserWhenNoMatch":true
                    }}))
                }),
            )
            .route(
                "/api/manager/stopTask",
                post(|| async { Json(json!({"code":200})) }),
            )
            .route(
                "/api/v2/checkLiveRoom",
                post(|Json(input): Json<Value>| async move {
                    assert_eq!(
                        input,
                        json!({"lotteryWebRidList":["177","178"],"redBagWebRidList":["177"],"requireExecutionDetails":true})
                    );
                    Json(json!({"code":200,"data":{"lotteryWebRidList":["177"],"redBagWebRidList":["177"]}}))
                }),
            )
            .route(
                "/api/v2/addLiveRoom",
                post(move |Json(input): Json<Value>| {
                    let mut uploads = fixture.uploads.lock().unwrap();
                    uploads.push(input);
                    fixture.ready.notify_one();
                    async { Json(json!({"code":200})) }
                }),
            ),
    )
    .await
}

async fn website(fixture: Arc<Fixture>) -> Server {
    let feed_status = fixture.feed_status;
    Server::run(
        Router::new()
            .route(
                FEED,
                get(move |headers: HeaderMap| async move {
                    assert!(
                        headers["cookie"]
                            .to_str()
                            .unwrap()
                            .contains("sessionid=collection-fixture")
                    );
                    assert!(!headers.contains_key("authorization"));
                    if let Some(status) = feed_status {
                        return (status, Json(json!({})));
                    }
                    let row = |id, room, red| {
                        json!({"data":{"id_str":room,"user_count":"90","owner":{"web_rid":id},
                            "others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":true,"has_ongoing_lucky_money":red}}}})
                    };
                    (
                        StatusCode::OK,
                        Json(json!({"status_code":0,"data":[row("177","456",true),row("178","234",false)]})),
                    )
                }),
            )
            .route(
                LOTTERY,
                get({
                    let fixture = fixture.clone();
                    move |uri: Uri| {
                        let query = uri.query().unwrap_or_default();
                        assert!(query.contains("room_id=456"));
                        assert!(query.contains("query_from=1"));
                        assert!(query.contains("a_bogus="));
                        fixture.rooms.fetch_add(1, Ordering::Relaxed);
                        async move {
                            let end = SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .unwrap()
                                .as_secs()
                                + 180;
                            Json(json!({"status_code":0,"data":{"lottery_info":{
                                "lottery_id_str":"9007199254740999","draw_time":end,"lucky_count":4,"candidate_num":"12","prize_count":10,
                                "prize_info":{"name":"合成奖品","type":2},"conditions":[{"type":3},{"type":6}]
                            }}}))
                        }
                    }
                }),
            )
            .route(
                RED,
                get(|uri: Uri| async move {
                    let query = uri.query().unwrap_or_default();
                    assert!(query.contains("room_id=456"));
                    assert!(!query.contains("a_bogus="));
                    let now = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap()
                        .as_secs();
                    let packet = json!({"box_id_str":"9007199254740998","send_time":(now * 1000).to_string(),
                        "delay_time":180,"diamond_count":108,"title":"钻石红包","business_type":2,
                        "biz_extra":r#"{"tags":["first","second","13份","27份"]}"#});
                    Json(json!({"status_code":0,"data":[packet.clone(),packet]}))
                }),
            ),
    )
    .await
}

async fn setup_capture(
    fixture: Fixture,
    detail: FakeBitBrowserDetail,
) -> (
    Arc<Fixture>,
    Arc<FakeBitBrowserDetail>,
    Arc<Workspace>,
    Temp,
    FakeBitBrowser,
    Server,
    Server,
) {
    let fixture = Arc::new(fixture);
    let detail = Arc::new(detail);
    let temp = Temp::new();
    let bit = FakeBitBrowser::with_detail(&temp, Arc::clone(&detail)).await;
    let api = workbench(Arc::clone(&fixture), bit.address()).await;
    let site = website(Arc::clone(&fixture)).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    (fixture, detail, workspace, temp, bit, api, site)
}

fn collection_detail(cookie: Value, release_first: Option<Notify>) -> FakeBitBrowserDetail {
    FakeBitBrowserDetail {
        default_cookie: cookie,
        release_first,
        ..FakeBitBrowserDetail::default()
    }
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
    let (fixture, _detail, workspace, _temp, _bit, _api, _site) = setup_capture(
        Fixture::default(),
        collection_detail(test_cookie_entries(), None),
    )
    .await;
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
                assert!(state.data["checked"].as_u64().unwrap_or(0) >= 1);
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
    let manual = call(
        &workspace,
        "StartLotteryCollection",
        vec![json!([TEST_COOKIE])],
    )
    .await;
    assert_eq!(manual.code, 200, "{manual:?}");
    assert_eq!(manual.data["status"], "running");
    assert!(manual.data["automatic"].is_null());
    timeout(Duration::from_secs(7), fixture.ready.notified())
        .await
        .unwrap();
    assert!(fixture.uploads.lock().unwrap().len() >= 2);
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
    let (fixture, _detail, workspace, _temp, _bit, _api, _site) = setup_capture(
        Fixture {
            feed_status: Some(StatusCode::TOO_MANY_REQUESTS),
            ..Fixture::default()
        },
        collection_detail(test_cookie_entries(), None),
    )
    .await;
    let started = start_collection(&workspace).await;
    assert_eq!(started.code, 200, "{started:?}");
    timeout(Duration::from_secs(7), async {
        loop {
            let status = call(&workspace, "LotteryCollectionStatus", vec![]).await;
            if status.data["status"] == "failed" {
                assert!(status.data["message"].as_str().unwrap().contains("拒绝"));
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(fixture.rooms.load(Ordering::Relaxed), 0);
    assert!(fixture.uploads.lock().unwrap().is_empty());
    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_rejects_an_anonymous_account_before_the_first_room_scan() {
    let (fixture, detail, workspace, _temp, _bit, _api, _site) =
        setup_capture(Fixture::default(), collection_detail(json!(""), None)).await;
    let reply = start_collection(&workspace).await;
    assert_eq!(
        (reply.code, reply.message.as_str()),
        (
            424,
            "所选账号窗口未能启动采集。所选比特浏览器分组没有可用 Cookie，请先在比特窗口中登录抖音或手动导入 CK。"
        )
    );
    assert_eq!(detail.reads.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.launches.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.rooms.load(Ordering::Relaxed), 0);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_stops_waiting_for_account_confirmation_without_launching_a_task() {
    let (fixture, detail, workspace, _temp, _bit, _api, _site) = setup_capture(
        Fixture::default(),
        collection_detail(test_cookie_entries(), Some(Notify::new())),
    )
    .await;
    let launching = tokio::spawn({
        let workspace = workspace.clone();
        async move { start_collection(&workspace).await }
    });
    timeout(Duration::from_secs(6), detail.first_entered.notified())
        .await
        .unwrap();
    let stopped = call(&workspace, "StopLotteryCollection", vec![]).await;
    assert_eq!(stopped.data["status"], "stopping");
    let reply = timeout(Duration::from_secs(2), launching)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.code, 409);
    detail.release_first.as_ref().unwrap().notify_one();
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
    let (fixture, detail, workspace, _temp, _bit, _api, _site) = setup_capture(
        Fixture::default(),
        collection_detail(test_cookie_entries(), Some(Notify::new())),
    )
    .await;
    let generation = workspace.session_generation().unwrap();
    let account = crate::browser::scheduled_account(&workspace, 1, FIRST, FIRST, 0).unwrap();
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
    timeout(Duration::from_secs(6), detail.first_entered.notified())
        .await
        .unwrap();
    assert_eq!(page_count(&workspace, FIRST).await, 1);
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
    detail.release_first.as_ref().unwrap().notify_one();
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    assert!(original.is_open());
    assert_eq!(fixture.launches.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.rooms.load(Ordering::Relaxed), 0);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_keeps_the_accepted_group_collector_when_the_task_request_fails() {
    let (fixture, _detail, workspace, _temp, _bit, _api, _site) = setup_capture(
        Fixture {
            reject_start: true,
            feed_status: Some(StatusCode::SERVICE_UNAVAILABLE),
            ..Fixture::default()
        },
        collection_detail(test_cookie_entries(), None),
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
