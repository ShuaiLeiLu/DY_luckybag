use axum::{
    extract::State as FixtureState,
    http::{StatusCode, Uri},
    routing::get,
};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{
    sync::{Notify, mpsc},
    time::{Instant, sleep_until, timeout_at},
};

use crate::browser::tests::{FIRST, collection_home, page_count};

use super::*;

#[derive(Default)]
struct AccountChanges {
    visits: AtomicUsize,
    sign_out: Notify,
    sign_in: Notify,
    stale_started: Notify,
    stale_release: Notify,
    stale_arrived: Notify,
}

async fn wait_for_account_session(workspace: &Workspace, wanted: &str) {
    timeout(Duration::from_secs(5), async {
        loop {
            let state = workspace.collection.status(workspace, false).data;
            assert_eq!(state["status"], "running");
            if state["accountSession"] == wanted {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("collector did not report {wanted}"));
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_collection_waits_for_sign_in_and_resumes_on_a_passive_profile_response() {
    let changes = Arc::new(AccountChanges::default());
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
                get(|FixtureState(changes): FixtureState<Arc<AccountChanges>>| async move {
                    let scan = changes.visits.fetch_add(1, Ordering::Relaxed) == 1;
                    collection_home(format!(
                        r#"<!doctype html><script>
                            fetch('/webcast/user/me/');
                            fetch('/webcast/feed/');
                            if ({scan}) {{
                                fetch('/aweme/v1/web/user/profile/self/?online=stale')
                                    .then(response => response.json())
                                    .then(() => fetch('/fixture/stale-arrived'));
                                (async () => {{
                                    await fetch('/fixture/allow-sign-out');
                                    await fetch('/aweme/v1/web/user/profile/self/?online=false');
                                    await fetch('/fixture/allow-sign-in');
                                    await fetch('/aweme/v1/web/user/profile/self/?online=true');
                                }})();
                            }}
                        </script>"#,
                    ))
                }),
            )
            .route(
                "/fixture/allow-sign-out",
                get(|FixtureState(changes): FixtureState<Arc<AccountChanges>>| async move {
                    changes.sign_out.notified().await;
                    StatusCode::NO_CONTENT
                }),
            )
            .route(
                "/fixture/allow-sign-in",
                get(|FixtureState(changes): FixtureState<Arc<AccountChanges>>| async move {
                    changes.sign_in.notified().await;
                    StatusCode::NO_CONTENT
                }),
            )
            .route(
                "/fixture/stale-arrived",
                get(|FixtureState(changes): FixtureState<Arc<AccountChanges>>| async move {
                    changes.stale_arrived.notify_one();
                    StatusCode::NO_CONTENT
                }),
            )
            .route(
                "/aweme/v1/web/user/profile/self/",
                get(|FixtureState(changes): FixtureState<Arc<AccountChanges>>, uri: Uri| async move {
                    let online = match uri.query() {
                        Some("online=stale") => {
                            changes.stale_started.notify_one();
                            changes.stale_release.notified().await;
                            true
                        }
                        Some("online=true") => true,
                        Some("online=false") => false,
                        _ => panic!("unexpected fixture profile request: {uri}"),
                    };
                    let user = if online { json!({"fixture":true}) } else { Value::Null };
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
                get(|| async {
                    Json(json!({"status_code":0,"data":[{"data":{
                        "id_str":"456","owner":{"web_rid":"177"},
                        "others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":true}}
                    }}]}))
                }),
            )
            .route(
                "/api/v2/checkLiveRoom",
                post(move |Json(input): Json<Value>| {
                    assert_eq!(input["lotteryWebRidList"], json!(["177"]));
                    let _ = checks.send(Instant::now());
                    async { Json(json!({"code":200,"data":{"lotteryWebRidList":[]}})) }
                }),
            )
            .with_state(changes.clone()),
    )
    .await;
    let temp = Temp::new();
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.set_test_home(server.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let target = browser::scheduled_account(&workspace, 1, FIRST, "", 0).unwrap();
    let job = workspace
        .collection
        .state
        .lock()
        .unwrap()
        .begin(Kinds::LOTTERY, true);
    let (ready, startup) = oneshot::channel();
    let collector = tokio::spawn(run(
        workspace.clone(),
        generation,
        job.clone(),
        Sources::Group(vec![target]),
        Some(ready),
    ));
    timeout(Duration::from_secs(25), startup)
        .await
        .expect("listing did not start")
        .unwrap()
        .unwrap();
    wait_for_account_session(&workspace, "online").await;
    let first_check = timeout(Duration::from_secs(9), room_checks.recv())
        .await
        .expect("collector did not check its first room")
        .unwrap();
    let page = job.group_sources.lock().unwrap()[0].page.clone();

    timeout(Duration::from_secs(5), changes.stale_started.notified())
        .await
        .expect("older profile request was not started");
    changes.sign_out.notify_one();
    wait_for_account_session(&workspace, "offline").await;
    assert!(page.is_open());
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    changes.stale_release.notify_one();
    timeout(Duration::from_secs(5), changes.stale_arrived.notified())
        .await
        .expect("browser did not receive the older profile response");
    let offline_until =
        (first_check + Duration::from_secs(7)).max(Instant::now() + Duration::from_millis(350));
    tokio::select! {
        check = room_checks.recv() => panic!("collector checked a room while offline: {check:?}"),
        () = sleep_until(offline_until) => {}
    }
    assert_eq!(
        workspace.collection.status(&workspace, false).data["accountSession"],
        "offline"
    );

    changes.sign_in.notify_one();
    wait_for_account_session(&workspace, "online").await;
    timeout_at(first_check + Duration::from_secs(25), room_checks.recv())
        .await
        .expect("collector did not resume before the normal 30-second round")
        .unwrap();
    assert!(page.is_open());
    assert_eq!(page_count(&workspace, FIRST).await, 1);

    job.stop();
    timeout(Duration::from_secs(3), collector)
        .await
        .expect("collector did not stop")
        .unwrap();
    let state = workspace.collection.status(&workspace, false).data;
    assert_eq!(state["status"], "stopped");
    assert!(state["accountSession"].is_null());
    assert!(job.group_sources.lock().unwrap().is_empty());
    assert!(!page.is_open());
    workspace.close_browsers().await;
}
