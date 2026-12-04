use std::sync::atomic::AtomicBool;

use axum::http::HeaderValue;

use super::*;

const SCHEDULE: i64 = 5;
const FIRST_RUN: usize = 31;
const DISPATCH: &str = "/api/taskSchedules/liveDispatch";
const STOPPED_RUN: &str = "x-zhisuan-stopped-schedule-run";

struct ScheduleFixture {
    run: AtomicUsize,
    red_bag_rest: AtomicBool,
    profiles: Value,
    external_profiles: Value,
    worker_started: Notify,
    worker_visible: Notify,
}

async fn schedule_api(
    schedule: Arc<ScheduleFixture>,
    collection: Arc<Fixture>,
    provider: std::net::SocketAddrV4,
) -> Server {
    Server::run(
        auth_with_provider(provider)
            .route(
                DISPATCH,
                post({
                    let schedule = schedule.clone();
                    move |headers: HeaderMap, Json(input): Json<Value>| {
                        authorize(&headers);
                        assert_eq!(input["waitForWorkerStart"], true);
                        let run = schedule.run.load(Ordering::Acquire);
                        let tasks = if run == 0 {
                            json!([])
                        } else {
                            if input["activeWorkerRuns"] == json!([run]) {
                                schedule.worker_visible.notify_one();
                            }
                            json!([{
                                "id":170 + run,"windowId":1,"templateId":9,"taskType":"lottery",
                                "externalId":FIRST,"collectionProfileIds":schedule.profiles,
                                "collectionExternalIds":schedule.external_profiles,
                                "scheduleId":SCHEDULE,"scheduleRunId":run,
                                "scheduleDeadline":"2099-12-31T23:59:59Z","status":"waiting"
                            }])
                        };
                        async move { Json(json!({"code":200,"data":tasks})) }
                    }
                }),
            )
            .route(
                "/api/manager/liveLotteryStatus",
                post({
                    let schedule = schedule.clone();
                    move |headers: HeaderMap, Json(input): Json<Value>| {
                        authorize(&headers);
                        if input["scheduleWorkerStarted"] == true {
                            schedule.worker_started.notify_one();
                        }
                        let rest = schedule.red_bag_rest.load(Ordering::Acquire);
                        async move {
                            Json(json!({"code":200,"data":{
                                "id":input["id"],"windowId":1,"templateId":9,
                                "taskType":"lottery","status":"waiting",
                                "restTaskType":rest.then_some("redBag")
                            }}))
                        }
                    }
                }),
            )
            .route(
                "/api/manager/assignRoom",
                post(|headers: HeaderMap| async move {
                    authorize(&headers);
                    Json(json!({"code":200,"data":{
                        "requestId":"1","status":"NO_MATCH","closeBrowserWhenNoMatch":true
                    }}))
                }),
            )
            .route(
                "/api/taskSchedules/remove",
                post({
                    move |headers: HeaderMap, Json(input): Json<Value>| {
                        authorize(&headers);
                        assert_eq!(input, json!({"id":SCHEDULE}));
                        let run = schedule.run.swap(0, Ordering::AcqRel);
                        let value = HeaderValue::from_str(&run.to_string()).unwrap();
                        async move {
                            (
                                [(STOPPED_RUN, value)],
                                Json(json!({"code":200,"data":{"removed":true}})),
                            )
                        }
                    }
                }),
            )
            .route(
                "/api/v2/checkLiveRoom",
                post(|headers: HeaderMap, Json(input): Json<Value>| async move {
                    authorize(&headers);
                    assert_eq!(input["lotteryWebRidList"], json!(["177", "178"]));
                    Json(json!({"code":200,"data":{"lotteryWebRidList":["177"]}}))
                }),
            )
            .route(
                "/api/v2/addLiveRoom",
                post(move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    collection.uploads.lock().unwrap().push(input);
                    collection.ready.notify_one();
                    async { Json(json!({"code":200})) }
                }),
            ),
    )
    .await
}

async fn setup(
    collection: Arc<Fixture>,
    detail: FakeBitBrowserDetail,
    profiles: Value,
    external_profiles: Value,
) -> (
    Arc<ScheduleFixture>,
    Arc<FakeBitBrowserDetail>,
    Arc<Workspace>,
    Temp,
    FakeBitBrowser,
    Server,
    Server,
) {
    let schedule = Arc::new(ScheduleFixture {
        run: AtomicUsize::new(FIRST_RUN),
        red_bag_rest: AtomicBool::new(false),
        profiles,
        external_profiles,
        worker_started: Notify::new(),
        worker_visible: Notify::new(),
    });
    let detail = Arc::new(detail);
    let temp = Temp::new();
    let bit = FakeBitBrowser::with_detail(&temp, Arc::clone(&detail)).await;
    let api = schedule_api(schedule.clone(), collection.clone(), bit.address()).await;
    let site = website(collection).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    (schedule, detail, workspace, temp, bit, api, site)
}

async fn scheduled_cookies(workspace: &Arc<Workspace>, cookies: Value) {
    assert_eq!(
        call(workspace, "SetScheduledCollectionCookies", vec![cookies])
            .await
            .code,
        200
    );
}

async fn remove_schedule(workspace: &Arc<Workspace>) {
    let reply = call(
        workspace,
        "Request",
        vec![json!("removeTaskSchedule"), json!({"id":SCHEDULE})],
    )
    .await;
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(reply.data, json!({"removed":true}));
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
}

async fn reached(event: &Notify, name: &str) {
    timeout(Duration::from_secs(12), event.notified())
        .await
        .unwrap_or_else(|_| panic!("fixture did not reach {name}"));
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_scheduled_collection_uses_the_listed_profile_and_removes_only_automatic_collection()
 {
    let collection = Arc::new(Fixture::default());
    let (schedule, detail, workspace, _temp, _bit, _api, _site) = setup(
        collection.clone(),
        collection_detail(test_cookie_entries(), Some(Notify::new())),
        json!([SECOND]),
        json!([SECOND]),
    )
    .await;
    scheduled_cookies(&workspace, json!([])).await;
    reached(
        &detail.first_entered,
        "the bitbrowser cookie detail request",
    )
    .await;
    reached(
        &schedule.worker_started,
        "the worker acknowledgement with cookie extraction still pending",
    )
    .await;
    assert!(collection.uploads.lock().unwrap().is_empty());
    detail.release_first.as_ref().unwrap().notify_one();

    reached(&collection.ready, "the scheduled room upload").await;
    let uploads = collection.uploads.lock().unwrap().clone();
    assert_eq!(uploads.len(), 1);
    assert_eq!(uploads[0]["lotteryList"].as_array().unwrap().len(), 1);
    assert_eq!(uploads[0]["lotteryList"][0]["roomId"], "456");
    assert_eq!(
        uploads[0]["lotteryList"][0]["lotteryId"],
        "9007199254740999"
    );
    assert!(uploads[0]["redBagList"].is_null());
    let active = call(&workspace, "LotteryCollectionStatus", vec![]).await;
    assert_eq!(active.data["status"], "running");
    assert_eq!(active.data["automatic"], true);
    assert_eq!(active.data["scope"], "lottery");
    let preference = call(
        &workspace,
        "SetLotteryCollectionScope",
        vec![json!("redBag")],
    )
    .await;
    assert_eq!(preference.code, 200);
    assert_eq!(preference.data["scope"], "lottery");
    schedule.red_bag_rest.store(true, Ordering::Release);
    timeout(Duration::from_secs(12), async {
        loop {
            let status = call(&workspace, "LotteryCollectionStatus", vec![]).await;
            if status.data["scope"] == "all" {
                assert_eq!(status.data["status"], "running");
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the scheduled rest kind did not expand collection scope");

    remove_schedule(&workspace).await;
    timeout(Duration::from_secs(5), async {
        loop {
            let status = call(&workspace, "LotteryCollectionStatus", vec![]).await;
            if status.data["status"] == "stopped" {
                assert_eq!(status.data["scope"], "redBag");
                break;
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the last run did not stop automatic collection");

    call(
        &workspace,
        "SetLotteryCollectionScope",
        vec![json!("lottery")],
    )
    .await;
    let manual = call(
        &workspace,
        "StartLotteryCollection",
        vec![json!([TEST_COOKIE])],
    )
    .await;
    assert_eq!(manual.code, 200, "{manual:?}");
    assert_eq!(manual.data["status"], "running");
    assert!(manual.data["automatic"].is_null());
    reached(&collection.ready, "the manual room upload").await;
    schedule.run.store(FIRST_RUN + 1, Ordering::Release);
    scheduled_cookies(&workspace, json!([])).await;
    reached(&schedule.worker_started, "the next scheduled worker").await;
    remove_schedule(&workspace).await;
    let remaining = call(&workspace, "LotteryCollectionStatus", vec![]).await;
    assert_eq!(remaining.data["status"], "running");
    assert!(remaining.data["automatic"].is_null());
    assert_eq!(detail.reads.load(Ordering::Acquire), 1);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_scheduled_worker_keeps_running_when_the_local_collector_is_unavailable() {
    for (profiles, external_profiles, cookies, expected_failure) in [
        (json!([]), json!([]), json!([]), None),
        (
            json!([FIRST, SECOND]),
            json!(["fixture-provider", ""]),
            json!([]),
            Some("所选比特浏览器分组没有可用 Cookie，请先在比特窗口中登录抖音或手动导入 CK。"),
        ),
    ] {
        let collection = Arc::new(Fixture::default());
        let (schedule, _detail, workspace, _temp, _bit, _api, _site) = setup(
            collection.clone(),
            collection_detail(json!(""), None),
            profiles,
            external_profiles,
        )
        .await;
        scheduled_cookies(&workspace, cookies).await;
        reached(
            &schedule.worker_started,
            "the independently scheduled worker",
        )
        .await;
        reached(
            &schedule.worker_visible,
            "the next dispatch with the scheduled worker",
        )
        .await;
        if let Some(message) = expected_failure {
            timeout(Duration::from_secs(5), async {
                loop {
                    let status = call(&workspace, "LotteryCollectionStatus", vec![]).await;
                    if status.data["status"] == "failed" {
                        assert_eq!(status.data["message"], message);
                        break;
                    }
                    sleep(Duration::from_millis(25)).await;
                }
            })
            .await
            .expect("the collector must publish its startup failure");
        } else {
            let status = call(&workspace, "LotteryCollectionStatus", vec![]).await;
            assert_eq!(status.data["status"], "idle");
        }
        assert!(collection.uploads.lock().unwrap().is_empty());
        remove_schedule(&workspace).await;
        workspace.close_browsers().await;
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_scheduled_collection_stops_at_an_explicit_access_denial() {
    let collection = Arc::new(Fixture {
        feed_status: Some(StatusCode::TOO_MANY_REQUESTS),
        ..Fixture::default()
    });
    let (schedule, _detail, workspace, _temp, _bit, _api, _site) = setup(
        collection.clone(),
        collection_detail(test_cookie_entries(), None),
        json!([FIRST, SECOND]),
        json!([FIRST, SECOND]),
    )
    .await;
    scheduled_cookies(&workspace, json!([])).await;
    reached(
        &schedule.worker_started,
        "the independently scheduled worker",
    )
    .await;
    timeout(Duration::from_secs(12), async {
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
    .expect("explicit denial must finish the collector");
    reached(
        &schedule.worker_visible,
        "the worker after collection stopped",
    )
    .await;
    assert!(collection.uploads.lock().unwrap().is_empty());
    remove_schedule(&workspace).await;
    workspace.close_browsers().await;
}
