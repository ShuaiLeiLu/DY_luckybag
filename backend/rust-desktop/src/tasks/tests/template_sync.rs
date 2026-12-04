use std::sync::atomic::{AtomicBool, Ordering};

use axum::{response::Html, routing::get};
use tokio::{
    sync::mpsc,
    time::{Instant, timeout_at},
};

use super::*;

const SYNC: &str = "/api/manager/syncLiveTemplate";

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn template_sync_wakes_an_in_flight_no_match() {
    sync_while_assigning(StatusCode::OK).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn template_sync_wakes_an_in_flight_retryable_assignment() {
    sync_while_assigning(StatusCode::SERVICE_UNAVAILABLE).await;
}

#[tokio::test]
async fn template_sync_rejects_stale_failed_and_invalid_wakes() {
    let arrived = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let server = Server::run(auth().route(
        SYNC,
        post({
            let arrived = arrived.clone();
            let release = release.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                authorize(&headers);
                assert_eq!(body["taskId"], 201);
                let (arrived, release) = (arrived.clone(), release.clone());
                async move {
                    let (status, updated) = match body["templateId"].as_i64().unwrap() {
                        17 => {
                            arrived.notify_one();
                            release.notified().await;
                            (StatusCode::OK, json!([201]))
                        }
                        18 => (StatusCode::CONFLICT, json!([201])),
                        19 => (StatusCode::OK, json!([201, "invalid"])),
                        20 => (StatusCode::OK, json!([201])),
                        other => panic!("unexpected fixture template {other}"),
                    };
                    (
                        status,
                        Json(json!({"code":status.as_u16(),"data":{"updated":updated}})),
                    )
                }
            }
        }),
    ))
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let previous = workspace.session_generation().unwrap();
    let request = tokio::spawn({
        let workspace = workspace.clone();
        async move {
            workspace
                .request("syncLiveTemplate", &json!({"taskId":201,"templateId":17}))
                .await
        }
    });
    timeout(Duration::from_secs(2), arrived.notified())
        .await
        .unwrap();
    login(&workspace).await;
    let current = workspace.session_generation().unwrap();
    assert_ne!(current, previous);
    let jobs = workspace
        .tasks
        .enqueue(current, 0, vec![member(201, 1)])
        .unwrap();
    let wake = jobs[0].match_changed.subscribe();
    release.notify_one();
    assert_eq!(
        timeout(Duration::from_secs(2), request)
            .await
            .unwrap()
            .unwrap()
            .code,
        409
    );
    assert!(!wake.has_changed().unwrap());

    for (template, expected_code, changed) in [(18, 409, false), (19, 200, false), (20, 200, true)]
    {
        let reply = workspace
            .request(
                "syncLiveTemplate",
                &json!({"taskId":201,"templateId":template}),
            )
            .await;
        assert_eq!(reply.code, expected_code);
        assert_eq!(wake.has_changed().unwrap(), changed, "template {template}");
    }
}

async fn sync_while_assigning(first_code: StatusCode) {
    let (assignments, mut received) = mpsc::unbounded_channel();
    let first_replies = Arc::new(Semaphore::new(0));
    let synced = Arc::new(AtomicBool::new(false));
    let tasks = json!([
        {"id":201,"windowId":1,"templateId":9,"taskType":"lottery"},
        {"id":202,"windowId":2,"templateId":9,"taskType":"lottery"},
        {"id":203,"windowId":3,"templateId":9,"taskType":"lottery"}
    ]);
    let selection = json!([{"windowId":1},{"windowId":2},{"windowId":3}]);
    let requested_sync = json!({"tasks":[{"id":201},{"id":202},{"id":203}],"templateId":17});
    let synced_tasks = json!({"updated":[201],"queued":[202],
        "skipped":[{"taskId":203,"code":409,"message":"直播任务已结束或不支持运行中同步"}]});
    let status_for = |id: i64, refreshed| {
        let (template, revision) = if refreshed { (17, 6) } else { (9, 5) };
        json!({"id":id,"windowId":id - 200,"templateId":template,"taskType":"lottery",
               "status":"waiting","progress":{"templateRevision":revision}})
    };
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let server = Server::run(auth_with_provider(bit.address())
        .route("/", get(|| async { Html("<!doctype html><title>任务</title>") }))
        .route("/api/browser/openAccountBrowser", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            authorize(&headers);
            let window = body["windowId"].as_i64().unwrap();
            let profile = format!("00000000-0000-0000-0000-{window:012}");
            Json(json!({"code":200,"data":{"externalId":profile}}))
        }))
        .route("/api/manager/startLiveLotteryBatch", post({
            let selection = selection.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                authorize(&headers);
                assert_eq!(body, json!({"windowTemplates":true,"accounts":selection}));
                let tasks = tasks.clone();
                async move { Json(json!({"code":200,"data":{"batchId":100,"tasks":tasks}})) }
            }
        }))
        .route("/api/manager/liveLotteryStatus", post({
            let synced = synced.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                authorize(&headers);
                let id = body["id"].as_i64().unwrap();
                let row = status_for(id, id == 201 && synced.load(Ordering::Acquire));
                async move { Json(json!({"code":200,"data":row})) }
            }
        }))
        .route("/api/manager/liveLotteryUpdate", post({
            let synced = synced.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                authorize(&headers);
                assert_eq!(body["status"], "next");
                let id = body["id"].as_i64().unwrap();
                let row = status_for(id, id == 201 && synced.load(Ordering::Acquire));
                async move { Json(json!({"code":200,"data":row})) }
            }
        }))
        .route("/api/manager/assignRoom", post({
            let first_replies = first_replies.clone();
            let retry_after_sync = Arc::new(AtomicBool::new(first_code == StatusCode::SERVICE_UNAVAILABLE));
            move |headers: HeaderMap, Json(body): Json<Value>| {
                authorize(&headers);
                let window = body["windowId"].as_i64().unwrap();
                assert_eq!(body["liveTaskId"], window + 200);
                assert_eq!(body["trackAssignment"], true);
                let first = body["templateRevision"] == 5;
                let code = if first || retry_after_sync.swap(false, Ordering::Relaxed) {
                    first_code
                } else {
                    StatusCode::OK
                };
                let first_replies = first_replies.clone();
                assignments.send((body, Instant::now())).unwrap();
                async move {
                    if first {
                        first_replies.acquire().await.unwrap().forget();
                    }
                    (code, Json(json!({"code":code.as_u16(),"data":{
                        "requestId":window.to_string(),"status":"NO_MATCH"
                    }})))
                }
            }
        }))
        .route(SYNC, post({
            let requested_sync = requested_sync.clone();
            let synced_tasks = synced_tasks.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                authorize(&headers);
                assert_eq!(body, requested_sync);
                synced.store(true, Ordering::Release);
                let result = synced_tasks.clone();
                async move { Json(json!({"code":200,"data":result})) }
            }
        }))
        .route("/api/manager/stopTask", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            authorize(&headers);
            assert_eq!(body["mode"], "liveLottery");
            assert!(matches!(body["id"].as_i64(), Some(202 | 203)));
            Json(json!({"code":200}))
        }))
        .route("/api/manager/stopLiveLotteryBatch", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            authorize(&headers);
            assert_eq!(body, json!({"batchId":100}));
            Json(json!({"code":200}))
        }))).await;
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(server.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    workspace.tasks.configure(generation, 3.0);
    assert_eq!(
        call(&workspace, "StartBoundLiveTasks", vec![selection])
            .await
            .code,
        200
    );

    let mut started = Vec::new();
    for _ in 0..3 {
        let (probe, _) = timeout(Duration::from_secs(12), received.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(probe["templateId"], 9);
        assert_eq!(probe["templateRevision"], 5);
        started.push(probe["windowId"].as_i64().unwrap());
    }
    started.sort_unstable();
    assert_eq!(started, [1, 2, 3]);

    let sync = call(
        &workspace,
        "Request",
        vec![json!("syncLiveTemplate"), requested_sync],
    )
    .await;
    assert_eq!(sync.code, 200);
    assert_eq!(sync.data, synced_tasks);
    first_replies.add_permits(3);

    let (updated, updated_at) = timeout(Duration::from_secs(2), received.recv())
        .await
        .expect("the updated worker waited for the polling interval")
        .unwrap();
    assert_eq!(updated["windowId"], 1);
    assert_eq!(updated["templateId"], 17);
    assert_eq!(updated["templateRevision"], 6);
    assert!(
        timeout(Duration::from_millis(200), received.recv())
            .await
            .is_err()
    );

    if first_code == StatusCode::SERVICE_UNAVAILABLE {
        for id in [202, 203] {
            assert_eq!(
                call(&workspace, "StopLiveLotteryTask", vec![json!(id)])
                    .await
                    .code,
                200
            );
        }
        let (retry, retry_at) = timeout_at(updated_at + Duration::from_secs(8), received.recv())
            .await
            .expect("the revised task kept the previous retry delay")
            .unwrap();
        assert_eq!(retry["windowId"], 1);
        assert_eq!(retry["templateId"], 17);
        assert_eq!(retry["templateRevision"], 6);
        assert!(retry_at - updated_at >= Duration::from_millis(4500));
    }

    timeout(Duration::from_secs(2), async {
        assert_eq!(
            call(&workspace, "StopAllLiveLotteryTasks", vec![])
                .await
                .code,
            200
        );
        wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    })
    .await
    .expect("the room matching wait outlived stop");
    assert!(received.try_recv().is_err());
    workspace.close_browsers().await;
}
