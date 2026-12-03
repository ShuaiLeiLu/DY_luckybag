use axum::http::StatusCode;
use axum::routing::get;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::{sync::Notify, task::JoinHandle};

use crate::browser::tests::{FIRST, SECOND, collection_home, page_count};

use super::*;

#[derive(Default)]
struct Lookup {
    started: Notify,
    release: Notify,
    error: Option<&'static str>,
}

#[derive(Default)]
struct RefreshCalls {
    targets: AtomicUsize,
    requested: Notify,
}

async fn start_fixture(
    temp: &Temp,
    profiles: &[&str],
    lookup: Option<Arc<Lookup>>,
    refresh: Option<Arc<RefreshCalls>>,
) -> (Arc<Workspace>, Server, Arc<Job>, JoinHandle<()>) {
    let has_activity = lookup.is_some();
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
                get(|| async {
                    collection_home(concat!(
                        "<!doctype html><script>",
                        "fetch('/webcast/user/me/');fetch('/webcast/feed/');",
                        "</script>"
                    ))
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
                get(move || async move {
                    Json(json!({"status_code":0,"data":[{"data":{
                        "id_str":"456","owner":{"web_rid":"177"},
                        "others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":has_activity}}
                    }}]}))
                }),
            )
            .route(
                "/api/v2/checkLiveRoom",
                post(move |Json(input): Json<Value>| {
                    let lookup = lookup.clone();
                    async move {
                        let lookup = lookup.expect("the idle fixture has no rooms to check");
                        assert_eq!(input["lotteryWebRidList"], json!(["177"]));
                        lookup.started.notify_one();
                        lookup.release.notified().await;
                        if let Some(message) = lookup.error {
                            return (StatusCode::FORBIDDEN, Json(json!({"code":403,"message":message})));
                        }
                        (StatusCode::OK, Json(json!({"code":200,"data":{"lotteryWebRidList":[]}})))
                    }
                }),
            )
            .route(
                "/api/v2/client-config",
                post(|| async { Json(json!({"code":200,"data":{"onlineRefresh":{"enabled":true}}})) }),
            )
            .route(
                "/api/v2/live-room/online/targets",
                post(move || {
                    let refresh = refresh.clone();
                    async move {
                        if let Some(refresh) = refresh {
                            refresh.targets.fetch_add(1, Ordering::Relaxed);
                            refresh.requested.notify_one();
                        }
                        Json(json!({"code":200,"data":{"webRids":[]}}))
                    }
                }),
            ),
    )
    .await;
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.set_test_home(server.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let targets = profiles
        .iter()
        .enumerate()
        .map(|(index, profile)| {
            browser::scheduled_account(&workspace, index as i64 + 1, profile, "", 0).unwrap()
        })
        .collect();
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
        Sources::Group(targets),
        Some(ready),
    ));
    timeout(Duration::from_secs(25), startup)
        .await
        .expect("listings did not start")
        .unwrap()
        .unwrap();
    assert_eq!(
        job.status.lock().unwrap().source_count,
        Some(profiles.len())
    );
    (workspace, server, job, collector)
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_collection_stops_only_when_the_last_listing_closes() {
    let temp = Temp::new();
    let (workspace, _server, job, mut collector) =
        start_fixture(&temp, &[FIRST, SECOND], None, None).await;
    let [first, second]: [TaskPage; 2] = job
        .group_sources
        .lock()
        .unwrap()
        .iter()
        .map(|source| source.page.clone())
        .collect::<Vec<_>>()
        .try_into()
        .ok()
        .unwrap();
    let generation = workspace.session_generation().unwrap();
    let account = browser::scheduled_account(&workspace, 1, FIRST, "", 0).unwrap();
    let other_page = workspace
        .browsers
        .task_page(&workspace, generation, &account)
        .await
        .unwrap();

    first.close().await;
    assert!(second.is_open());
    assert!(
        timeout(Duration::from_millis(250), &mut collector)
            .await
            .is_err()
    );
    assert_eq!(
        workspace.collection.status(&workspace, false).data["status"],
        "running"
    );

    second.close().await;
    timeout(Duration::from_secs(3), collector)
        .await
        .expect("collector waited for its next scan after all listings closed")
        .unwrap();
    assert_eq!(
        workspace.collection.status(&workspace, false).data["status"],
        "stopped"
    );
    assert!(job.group_sources.lock().unwrap().is_empty());
    assert!(other_page.is_open());
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    assert_eq!(page_count(&workspace, SECOND).await, 0);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_collection_cancels_a_pending_room_lookup_when_the_last_listing_closes() {
    let temp = Temp::new();
    let lookup = Arc::new(Lookup::default());
    let (workspace, _server, job, collector) =
        start_fixture(&temp, &[FIRST], Some(lookup.clone()), None).await;
    timeout(Duration::from_secs(9), lookup.started.notified())
        .await
        .expect("collector did not begin its room lookup");
    let page = job.group_sources.lock().unwrap()[0].page.clone();
    page.close().await;

    let finished = timeout(Duration::from_secs(2), collector).await;
    lookup.release.notify_one();
    finished
        .expect("collector did not cancel its ongoing room lookup")
        .unwrap();
    assert_eq!(
        workspace.collection.status(&workspace, false).data["status"],
        "stopped"
    );
    assert!(job.group_sources.lock().unwrap().is_empty());
    assert_eq!(page_count(&workspace, FIRST).await, 0);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_collection_exposes_the_original_room_lookup_error() {
    let temp = Temp::new();
    let lookup = Arc::new(Lookup {
        error: Some("当前账户无法查询直播间"),
        ..Lookup::default()
    });
    let (workspace, _server, job, collector) =
        start_fixture(&temp, &[FIRST], Some(lookup.clone()), None).await;
    timeout(Duration::from_secs(9), lookup.started.notified())
        .await
        .unwrap();
    lookup.release.notify_one();
    timeout(Duration::from_secs(3), collector)
        .await
        .unwrap()
        .unwrap();
    let status = workspace.collection.status(&workspace, false);
    assert_eq!(status.data["status"], "failed");
    assert_eq!(status.data["message"], "当前账户无法查询直播间");
    assert!(job.group_sources.lock().unwrap().is_empty());
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_refreshes_online_counts_only_during_the_collection_job() {
    let temp = Temp::new();
    let refresh = Arc::new(RefreshCalls::default());
    let (workspace, _server, _job, collector) =
        start_fixture(&temp, &[FIRST], None, Some(refresh.clone())).await;
    assert_eq!(refresh.targets.load(Ordering::Relaxed), 0);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(30)).await;
    tokio::time::resume();
    timeout(Duration::from_secs(5), refresh.requested.notified())
        .await
        .unwrap();
    assert_eq!(refresh.targets.load(Ordering::Relaxed), 1);
    assert_eq!(
        workspace.collection.status(&workspace, true).data["status"],
        "stopping"
    );
    timeout(Duration::from_secs(4), collector)
        .await
        .unwrap()
        .unwrap();
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(90)).await;
    tokio::time::resume();
    assert_eq!(refresh.targets.load(Ordering::Relaxed), 1);
    workspace.close_browsers().await;
}
