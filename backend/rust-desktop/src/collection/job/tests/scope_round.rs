use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    extract::{Path, State},
    http::{StatusCode, Uri},
    routing::get,
};
use tokio::sync::{Notify, mpsc};

use crate::browser::tests::{FIRST, call, collection_home};

use super::*;

#[derive(Default)]
struct Fixture {
    visits: AtomicUsize,
    sign_out: [Notify; 2],
    sign_in: [Notify; 2],
    second_feed_started: Notify,
    release_second_feed: Notify,
}

async fn wait_for_account_session(workspace: &Arc<Workspace>, expected: &str) {
    timeout(Duration::from_secs(8), async {
        loop {
            let status = call(workspace, "LotteryCollectionStatus", vec![]).await;
            assert_eq!(status.data["status"], "running", "{status:?}");
            if status.data["accountSession"] == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("collector did not report account session {expected}"));
}

async fn reconnect(workspace: &Arc<Workspace>, fixture: &Fixture, index: usize) {
    fixture.sign_out[index].notify_one();
    wait_for_account_session(workspace, "offline").await;
    fixture.sign_in[index].notify_one();
    wait_for_account_session(workspace, "online").await;
}

async fn next_room_check(room_checks: &mut mpsc::UnboundedReceiver<Value>) -> Value {
    timeout(Duration::from_secs(20), room_checks.recv())
        .await
        .expect("collector did not check live rooms")
        .unwrap()
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_scope_changes_wait_for_next_collection_round() {
    let fixture = Arc::new(Fixture::default());
    let (checks, mut room_checks) = mpsc::unbounded_channel();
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
                "/",
                get(|State(fixture): State<Arc<Fixture>>| async move {
                    let visit = fixture.visits.fetch_add(1, Ordering::Relaxed);
                    collection_home(format!(
                        r#"<!doctype html><script>
                            fetch('/webcast/user/me/');
                            fetch('/webcast/feed/?visit={visit}');
                            if ({visit} === 1 || {visit} === 2) {{
                                (async () => {{
                                    await fetch('/fixture/sign-out/{visit}');
                                    await fetch('/aweme/v1/web/user/profile/self/?online=false');
                                    await fetch('/fixture/sign-in/{visit}');
                                    await fetch('/aweme/v1/web/user/profile/self/?online=true');
                                }})();
                            }}
                        </script>"#,
                    ))
                }),
            )
            .route(
                "/fixture/sign-out/{visit}",
                get(|State(fixture): State<Arc<Fixture>>, Path(visit): Path<usize>| async move {
                    fixture.sign_out[visit - 1].notified().await;
                    StatusCode::NO_CONTENT
                }),
            )
            .route(
                "/fixture/sign-in/{visit}",
                get(|State(fixture): State<Arc<Fixture>>, Path(visit): Path<usize>| async move {
                    fixture.sign_in[visit - 1].notified().await;
                    StatusCode::NO_CONTENT
                }),
            )
            .route(
                "/aweme/v1/web/user/profile/self/",
                get(|uri: Uri| async move {
                    let user = match uri.query() {
                        Some("online=true") => json!({"fixture":true}),
                        Some("online=false") => Value::Null,
                        _ => panic!("unexpected fixture profile request: {uri}"),
                    };
                    Json(json!({"status_code":0,"user":user}))
                }),
            )
            .route(
                "/webcast/user/me/",
                get(|| async {
                    Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":false}}))
                }),
            )
            .route(
                "/webcast/feed/",
                get(|State(fixture): State<Arc<Fixture>>, uri: Uri| async move {
                    if uri.query() == Some("visit=2") {
                        fixture.second_feed_started.notify_one();
                        fixture.release_second_feed.notified().await;
                    }
                    Json(json!({"status_code":0,"data":[
                        {"data":{"id_str":"456","owner":{"web_rid":"177"},"others":{
                            "web_enter_benefit_point_data":{"has_ongoing_lottery":true}
                        }}},
                        {"data":{"id_str":"457","owner":{"web_rid":"178"},"others":{
                            "web_enter_benefit_point_data":{"has_ongoing_lucky_money":true}
                        }}}
                    ]}))
                }),
            )
            .route(
                "/api/v2/checkLiveRoom",
                post(move |Json(input): Json<Value>| {
                    let _ = checks.send(input);
                    async { Json(json!({"code":200,"data":{"lotteryWebRidList":[],"redBagWebRidList":[]}})) }
                }),
            )
            .with_state(fixture.clone()),
    )
    .await;
    let temp = Temp::new();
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

    let scope = call(
        &workspace,
        "SetLotteryCollectionScope",
        vec![json!("lottery")],
    )
    .await;
    assert_eq!(scope.data["scope"], "lottery", "{scope:?}");
    let start = call(&workspace, "StartLotteryCollection", vec![json!([])]).await;
    assert_eq!(start.code, 200, "{start:?}");
    let lottery_check = json!({
        "lotteryWebRidList":["177"],"redBagWebRidList":[],"requireExecutionDetails":true
    });
    assert_eq!(next_room_check(&mut room_checks).await, lottery_check);

    reconnect(&workspace, &fixture, 0).await;
    timeout(
        Duration::from_secs(8),
        fixture.second_feed_started.notified(),
    )
    .await
    .expect("second round did not start discovering live rooms");
    let scope = call(
        &workspace,
        "SetLotteryCollectionScope",
        vec![json!("redBag")],
    )
    .await;
    assert_eq!(scope.data["scope"], "redBag", "{scope:?}");
    let status = call(&workspace, "LotteryCollectionStatus", vec![]).await;
    assert_eq!(status.data["scope"], "redBag", "{status:?}");
    fixture.release_second_feed.notify_one();
    assert_eq!(next_room_check(&mut room_checks).await, lottery_check);

    reconnect(&workspace, &fixture, 1).await;
    assert_eq!(
        next_room_check(&mut room_checks).await,
        json!({"lotteryWebRidList":[],"redBagWebRidList":["178"],"requireExecutionDetails":true})
    );

    let stop = call(&workspace, "StopLotteryCollection", vec![]).await;
    assert_eq!(stop.code, 200, "{stop:?}");
    timeout(Duration::from_secs(5), async {
        while call(&workspace, "LotteryCollectionStatus", vec![])
            .await
            .data["status"]
            != "stopped"
        {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("collector did not stop");
    assert!(original.is_open());
    workspace.close_browsers().await;
}
