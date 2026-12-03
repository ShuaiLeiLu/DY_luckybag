use axum::routing::get;
use tokio::{sync::Notify, time::sleep};

use crate::browser::tests::{FIRST, call, collection_home, page_count};

use super::*;

async fn wait_until_online(workspace: &Workspace, automatic: bool) {
    timeout(Duration::from_secs(15), async {
        loop {
            let status = workspace.collection.status(workspace, false).data;
            assert_ne!(status["status"], "failed", "{status}");
            if status["accountSession"] == "online" {
                assert_eq!(status["status"], "running");
                assert_eq!(status["sourceCount"], 1);
                assert_eq!(status["automatic"].as_bool(), automatic.then_some(true));
                return;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the collector did not become ready");
}

async fn exercise_handoff(manual: bool) {
    let temp = Temp::new();
    let worker_checked = Arc::new(Notify::new());
    let (worker_stopped, _) = watch::channel(false);
    let server = Server::run(
        Router::new()
            .route(
                "/api/user/login",
                post(|| async {
                    Json(json!({"code":200,"data":{
                        "userName":"user01","userId":1,"expireTime":5,
                        "session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                    }}))
                }),
            )
            .route(
                "/api/browser/openAccountBrowser",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body["windowId"], 1);
                    Json(json!({"code":200,"data":{"profileId":FIRST}}))
                }),
            )
            .route(
                "/api/manager/startLiveLotteryBatch",
                post(|Json(body): Json<Value>| async move {
                    assert_eq!(body, json!({"windowTemplates":true,"accounts":[{"windowId":1,"templateId":9}]}));
                    Json(json!({"code":200,"data":{"tasks":[{
                        "id":201,"windowId":1,"templateId":9,"taskType":"lottery"
                    }]}}))
                }),
            )
            .route("/api/manager/liveLotteryStatus", post({
                let worker_checked = Arc::clone(&worker_checked);
                let worker_stopped = worker_stopped.clone();
                move |Json(body): Json<Value>| {
                    assert_eq!(body["id"], 201);
                    let mut stop = worker_stopped.subscribe();
                    worker_checked.notify_one();
                    async move {
                        stop.wait_for(|stopped| *stopped).await.unwrap();
                        Json(json!({"code":200,"data":{
                            "id":201,"windowId":1,"templateId":9,"taskType":"lottery","status":"stopped"
                        }}))
                    }
                }
            }))
            .route("/api/manager/stopTask", post(move |Json(body): Json<Value>| {
                assert_eq!(body, json!({"mode":"liveLottery","id":201}));
                worker_stopped.send_replace(true);
                async { Json(json!({"code":200})) }
            }))
            .route("/", get(|| async {
                collection_home("<!doctype html><script>fetch('/webcast/user/me/');fetch('/webcast/feed/');</script>")
            }))
            .route("/webcast/user/me/", get(|| async {
                Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":false}}))
            }))
            .route("/webcast/feed/", get(|| async {
                Json(json!({"status_code":0,"data":[{"data":{
                    "id_str":"456","owner":{"web_rid":"177"},
                    "others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":false}}
                }}]}))
            })),
    )
    .await;
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.set_test_home(server.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let account = browser::scheduled_account(&workspace, 1, FIRST, "", 0).unwrap();
    let original = workspace
        .browsers
        .task_page(&workspace, generation, &account)
        .await
        .unwrap();
    assert_eq!(page_count(&workspace, FIRST).await, 1);

    let manual_job = if manual {
        let reply = call(&workspace, "StartLotteryCollection", vec![json!([])]).await;
        assert_eq!(reply.code, 200, "{reply:?}");
        wait_until_online(&workspace, false).await;
        workspace.collection.state.lock().unwrap().job.clone()
    } else {
        None
    };
    let started = call(
        &workspace,
        "StartBoundLiveTasks",
        vec![json!([{"windowId":1,"templateId":9}])],
    )
    .await;
    assert_eq!(started.code, 200, "{started:?}");
    timeout(Duration::from_secs(5), worker_checked.notified())
        .await
        .expect("the local worker did not check task status");
    wait_until_online(&workspace, !manual).await;
    assert_eq!(page_count(&workspace, FIRST).await, 2);
    assert!(original.is_available());

    let stopped = call(&workspace, "StopAllLiveLotteryTasks", vec![]).await;
    assert_eq!(stopped.data, json!({"stopped":true}));
    timeout(Duration::from_secs(4), async {
        while workspace.tasks.window_busy(generation, 1) {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the local worker did not stop");

    if let Some(manual_job) = manual_job {
        wait_until_online(&workspace, false).await;
        assert!(Arc::ptr_eq(
            workspace
                .collection
                .state
                .lock()
                .unwrap()
                .job
                .as_ref()
                .unwrap(),
            &manual_job
        ));
        assert_eq!(page_count(&workspace, FIRST).await, 2);
        let reply = call(&workspace, "StopLotteryCollection", vec![]).await;
        assert_eq!(reply.code, 200, "{reply:?}");
    }
    timeout(Duration::from_secs(4), async {
        loop {
            if workspace.collection.status(&workspace, false).data["status"] == "stopped" {
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the collector did not stop");
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    assert!(original.is_available());
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn direct_task_start_collects_in_an_open_profile_until_tasks_stop() {
    exercise_handoff(false).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn direct_task_start_and_stop_keep_the_existing_manual_collector() {
    exercise_handoff(true).await;
}
