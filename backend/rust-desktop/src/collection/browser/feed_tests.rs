use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    routing::{get, post},
};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::browser::{
    self,
    tests::{FIRST, Server, Temp, collection_home, login},
};

use super::*;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Feed {
    Missing,
    Delayed,
    Failed,
    Limited,
    Unauthorized,
}

struct Fixture {
    feed: Feed,
    visits: AtomicUsize,
    requests: AtomicUsize,
    requested: Notify,
    release: Notify,
}

async fn site(fixture: Arc<Fixture>) -> Server {
    Server::run(Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{"userName":"fixture","userId":1,"session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}}))
        }))
        .route("/", get(|State(fixture): State<Arc<Fixture>>| async move {
            let visit = fixture.visits.fetch_add(1, Ordering::Relaxed);
            let script = match fixture.feed {
                Feed::Failed | Feed::Unauthorized if visit > 0 => "fetch('/webcast/feed/');",
                Feed::Delayed if visit > 0 => "fetch('/fixture/wait').then(() => fetch('/webcast/feed/'));",
                _ => "",
            };
            collection_home(format!("<!doctype html><script>{script}</script>"))
        }))
        .route("/fixture/wait", get(|State(fixture): State<Arc<Fixture>>| async move {
            fixture.requested.notified().await;
            StatusCode::NO_CONTENT
        }))
        .route("/webcast/user/me/", get(|| async {
            Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":false}}))
        }))
        .route("/webcast/feed/", get(|State(fixture): State<Arc<Fixture>>, uri: Uri, headers: HeaderMap| async move {
            if let Some(query) = uri.query() {
                assert!(query.contains("aid=6383"));
                assert!(query.contains("custom_count=8"));
                assert!(query.contains("action_type=loadmore"));
                assert!(!headers.contains_key("authorization"));
                assert!(headers["cookie"].to_str().unwrap().contains("sessionid=collection-fixture"));
                fixture.requests.fetch_add(1, Ordering::Release);
                match fixture.feed {
                    Feed::Missing => (StatusCode::OK, fallback_body()),
                    Feed::Delayed => {
                        fixture.requested.notify_one();
                        fixture.release.notified().await;
                        (StatusCode::OK, fallback_body())
                    }
                    Feed::Limited => (StatusCode::TOO_MANY_REQUESTS, Json(Value::Null)),
                    Feed::Failed | Feed::Unauthorized => (StatusCode::INTERNAL_SERVER_ERROR, Json(Value::Null)),
                }
            } else if fixture.feed == Feed::Failed {
                (StatusCode::SERVICE_UNAVAILABLE, Json(Value::Null))
            } else if fixture.feed == Feed::Unauthorized {
                (StatusCode::UNAUTHORIZED, Json(Value::Null))
            } else {
                (StatusCode::OK, Json(json!({"status_code":0,"data":[entry("178", Some("457"))]})))
            }
        }))
        .with_state(fixture)
    ).await
}

fn entry(room: &str, identity: Option<&str>) -> Value {
    json!({"data":{"id_str":identity,"owner":{"web_rid":room},"others":{
        "web_enter_benefit_point_data":{"has_ongoing_lottery":true}
    }}})
}

fn fallback_body() -> Json<Value> {
    Json(json!({"status_code":0,"data":[
        entry("177", Some("456")), entry("183", None),
        entry("184", Some("461")), entry("184", Some("462")),
    ]}))
}

async fn discover_feed(feed: Feed) -> Result<Vec<String>, &'static str> {
    let fixture = Arc::new(Fixture {
        feed,
        visits: AtomicUsize::new(0),
        requests: AtomicUsize::new(0),
        requested: Notify::new(),
        release: Notify::new(),
    });
    let server = site(fixture.clone()).await;
    let home = Url::parse(&server.url("/")).unwrap();
    let temp = Temp::new();
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let target = browser::scheduled_account(&workspace, 1, FIRST, "", 0).unwrap();
    let page = workspace
        .browsers
        .collection_page(&workspace, generation, &target)
        .await
        .unwrap();
    let mut account = CollectionAccount::observe(&page, &home, Arc::new(Notify::new()))
        .await
        .unwrap();
    account.confirm(&page, &home).await.unwrap();
    assert_eq!(fixture.requests.load(Ordering::Acquire), 0);
    let started = Instant::now();
    let result = timeout(
        Duration::from_secs(16),
        discover(&page, &home, &mut account.state),
    )
    .await
    .unwrap();
    if feed != Feed::Unauthorized {
        assert!(started.elapsed() >= FEED_WINDOW);
    }
    fixture.release.notify_one();
    assert_eq!(
        fixture.requests.load(Ordering::Acquire),
        usize::from(matches!(
            feed,
            Feed::Missing | Feed::Delayed | Feed::Limited
        ))
    );
    workspace.close_browsers().await;
    result.map(|rooms| {
        rooms
            .into_work_items()
            .into_iter()
            .map(|item| {
                assert!(item.feed_entry.is_some());
                item.web_rid
            })
            .collect()
    })
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_requests_the_fallback_feed_and_keeps_only_verified_rooms() {
    assert_eq!(discover_feed(Feed::Missing).await.unwrap(), ["177"]);
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_prefers_the_page_feed_when_it_arrives_during_fallback() {
    assert_eq!(discover_feed(Feed::Delayed).await.unwrap(), ["178"]);
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_does_not_submit_a_second_feed_query_after_an_observed_failure() {
    assert_eq!(discover_feed(Feed::Failed).await, Err(DISCOVERY_RETRY));
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_stops_discovery_at_a_limit_on_the_fallback_feed() {
    assert_eq!(discover_feed(Feed::Limited).await, Err(RATE_LIMITED));
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_stops_after_the_page_feed_refuses_access_without_requesting_fallback() {
    assert_eq!(discover_feed(Feed::Unauthorized).await, Err(ACCESS_DENIED));
}
