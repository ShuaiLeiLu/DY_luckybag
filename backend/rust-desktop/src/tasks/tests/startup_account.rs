use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{extract::Path, http::Uri, routing::get};

use super::*;

#[derive(Default)]
struct Calls {
    endpoint: Mutex<Vec<String>>,
    operation: Mutex<Vec<String>>,
    sounds: AtomicUsize,
    started: Notify,
    release: Notify,
    completed: Notify,
}

#[derive(Clone, Copy)]
enum Profile {
    Muted,
    Anonymous,
    Refused,
    Pending,
}

async fn platform(profile: Profile, calls: Arc<Calls>) -> Server {
    Server::run(
        Router::new()
            .route("/", get(|| async { "local account fixture" }))
            .route("/aweme/v1/web/user/profile/self/", get({
                let calls = calls.clone();
                move |uri: Uri| {
                    assert!(uri.query().is_none());
                    calls.endpoint.lock().unwrap().push("legacy".into());
                    let calls = calls.clone();
                    async move {
                        match profile {
                            Profile::Muted => (StatusCode::OK, Json(json!({"status_code":0,"user":{
                                "id_str":"7", "user_ban_info":"{\"communication_ban\":94608001}"
                            }}))),
                            Profile::Anonymous => (StatusCode::OK, Json(json!({"status_code":8}))),
                            Profile::Refused => (StatusCode::TOO_MANY_REQUESTS, Json(json!({}))),
                            Profile::Pending => {
                                struct Done(Arc<Calls>);
                                impl Drop for Done {
                                    fn drop(&mut self) {
                                        self.0.completed.notify_one();
                                    }
                                }
                                let _done = Done(calls.clone());
                                calls.started.notify_one();
                                calls.release.notified().await;
                                (StatusCode::OK, Json(json!({"status_code":8})))
                            }
                        }
                    }
                }
            }))
            .route("/webcast/user/me/", get(move |uri: Uri| {
                assert!(uri.query().is_some_and(|query| query.starts_with("aid=6383&")));
                calls.endpoint.lock().unwrap().push("modern".into());
                async { Json(json!({"status_code":0,"data":{"is_anonymous":true}})) }
            })),
    ).await
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_stops_a_pending_startup_check_without_reporting_or_matching() {
    let calls = Arc::new(Calls::default());
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let api = api(calls.clone(), "ignore", "lottery", bit.address()).await;
    let platform = platform(Profile::Pending, calls.clone()).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.tasks.set_test_home(platform.url("/"));
    workspace.browsers = Arc::new(temp.pool());
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    assert_eq!(
        call(
            &workspace,
            "StartBoundLiveTasks",
            vec![json!([{"windowId":1,"templateId":9}])]
        )
        .await
        .code,
        200
    );
    timeout(Duration::from_secs(5), calls.started.notified())
        .await
        .unwrap();
    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    assert_eq!(page_count(&workspace, FIRST).await, 0);
    calls.release.notify_one();
    timeout(Duration::from_secs(5), calls.completed.notified())
        .await
        .unwrap();
    assert!(calls.operation.lock().unwrap().is_empty());
    assert_eq!(*calls.endpoint.lock().unwrap(), ["legacy"]);
    assert_eq!(calls.sounds.load(Ordering::Relaxed), 0);
    workspace.close_browsers().await;
}

async fn api(
    calls: Arc<Calls>,
    action: &'static str,
    kind: &'static str,
    provider: std::net::SocketAddrV4,
) -> Server {
    Server::run(auth().route("/api/{*path}", post(move |Path(path): Path<String>, headers: HeaderMap, Json(body): Json<Value>| {
        authorize(&headers);
        let status = json!({"id":201,"windowId":1,"templateId":9,"taskType":kind,"status":"waiting"});
        let data = match path.as_str() {
            "browser/openAccountBrowser" => json!({"externalId":FIRST}),
            "database/jsondb/get" => json!({
                "host": provider.ip().to_string(),
                "port": provider.port().to_string(),
                "token": "provider-test-token"
            }),
            "manager/startBoundLiveTasks" | "manager/startLiveLotteryBatch" => {
                json!({"tasks":[status.clone()]})
            }
            "manager/liveLotteryStatus" => status.clone(),
            "manager/liveAccountObserved" => {
                assert_eq!(body["id"], 201);
                assert_eq!(body["includeStopAction"], true);
                let observation = body["status"].as_str().unwrap();
                calls.operation.lock().unwrap().push(observation.into());
                if observation == "offline" && action == "stop-close" {
                    json!({"firstOffline":true,"stopAction":"stop-close"})
                } else {
                    json!({"firstOffline":false})
                }
            }
            "manager/liveLotteryUpdate" => {
                assert_eq!(body, json!({"id":201,"status":"accountMuted","mutedDays":94608001.0/86_400.0}));
                calls.operation.lock().unwrap().push("mute".into());
                if action == "ignore" {
                    status
                } else {
                    json!({"id":201,"status":"failed","closeBrowser":action == "stop-close"})
                }
            }
            "manager/assignRoom" => {
                calls.operation.lock().unwrap().push("assign".into());
                json!({"requestId":"1","status":"NO_MATCH"})
            }
            "notifications/sounds/get" => {
                calls.sounds.fetch_add(1, Ordering::Relaxed);
                json!({"playErrorSound":false})
            }
            "diagnostics/get" | "manager/stopTask" => json!({}),
            other => panic!("unexpected startup request {other}"),
        };
        async move { Json(json!({"code":200,"data":data})) }
    }))).await
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_checks_startup_identity_and_mute_actions_before_matching() {
    for (profile, kind, action, operations, endpoints, sounds, pages) in [
        (
            Profile::Muted,
            "lottery",
            "stop",
            &(["online", "mute"])[..],
            &(["legacy"])[..],
            1,
            1,
        ),
        (
            Profile::Muted,
            "redBag",
            "stop-close",
            &["online", "mute"],
            &["legacy"],
            1,
            0,
        ),
        (
            Profile::Muted,
            "redBag",
            "ignore",
            &["online", "mute", "assign"],
            &["legacy"],
            0,
            1,
        ),
        (
            Profile::Anonymous,
            "lottery",
            "stop-close",
            &["offline"],
            &["legacy", "modern"],
            1,
            0,
        ),
        (
            Profile::Refused,
            "lottery",
            "ignore",
            &["assign"],
            &["legacy"],
            0,
            1,
        ),
    ] {
        let calls = Arc::new(Calls::default());
        let temp = Temp::new();
        let bit = FakeBitBrowser::start(&temp).await;
        let api = api(calls.clone(), action, kind, bit.address()).await;
        let platform = platform(profile, calls.clone()).await;
        let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
        workspace.tasks.set_test_home(platform.url("/"));
        workspace.browsers = Arc::new(temp.pool());
        let workspace = Arc::new(workspace);
        login(&workspace).await;
        let reply = call(
            &workspace,
            "StartBoundLiveTasks",
            vec![json!([{"windowId":1,"templateId":9}])],
        )
        .await;
        assert_eq!(reply.code, 200, "{reply:?}");
        wait_for(|| calls.operation.lock().unwrap().len() >= operations.len()).await;
        if action != "ignore" {
            wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
            wait_for(|| calls.sounds.load(Ordering::Relaxed) >= sounds).await;
        } else {
            assert_eq!(workspace.tasks.state.lock().unwrap().work.len(), 1);
        }
        assert_eq!(
            calls.operation.lock().unwrap().as_slice(),
            operations,
            "{kind} {action}"
        );
        assert_eq!(calls.endpoint.lock().unwrap().as_slice(), endpoints);
        assert_eq!(calls.sounds.load(Ordering::Relaxed), sounds);
        assert_eq!(page_count(&workspace, FIRST).await, pages);
        workspace.close_browsers().await;
    }
}
