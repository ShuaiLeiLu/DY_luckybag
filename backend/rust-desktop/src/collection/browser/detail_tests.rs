use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderMap, StatusCode, Uri},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use serde_json::{Value, json};
use tokio::time::timeout;

use crate::browser::{
    self,
    tests::{FIRST, Server, Temp, collection_home, login},
};

use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Detail {
    Available,
    Fallback,
    Unverified,
    Rejected,
    Unauthorized,
    Limited,
    Redirect,
    Challenge,
}

struct Fixture {
    detail: Detail,
    lottery_requests: AtomicUsize,
    bag_requests: AtomicUsize,
    room_visits: AtomicUsize,
    redirect_visits: AtomicUsize,
    allow_room: Notify,
}

fn lottery() -> Json<Value> {
    Json(json!({"status_code":0,"data":{"lottery_info":{
        "lottery_id_str":"2001","draw_time":minimum_end()+120,"conditions":[{"type":3}],
        "lucky_count":5,"prize_count":60
    }}}))
}

fn red_bag() -> Json<Value> {
    Json(json!({"status_code":0,"data":[{
        "box_id_str":"2002","send_time":minimum_end()*1000,"delay_time":180,
        "diamond_count":108,"business_type":2,"title":"钻石红包",
        "biz_extra":"{\"tags\":[\"first\",\"second\",\"6份\"]}"
    }]}))
}

fn assert_direct_request(uri: &Uri, headers: &HeaderMap) {
    assert_eq!(
        uri.query(),
        Some(format!("{DETAIL_QUERY}&room_id=456").as_str())
    );
    assert!(
        headers["cookie"]
            .to_str()
            .unwrap()
            .contains("sessionid=collection-fixture")
    );
    assert!(!headers.contains_key("authorization"));
}

async fn lottery_detail(
    State(fixture): State<Arc<Fixture>>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    if uri.query() == Some("room_id=456") {
        return lottery().into_response();
    }
    fixture.lottery_requests.fetch_add(1, Ordering::Relaxed);
    assert_direct_request(&uri, &headers);
    match fixture.detail {
        Detail::Unauthorized => StatusCode::UNAUTHORIZED.into_response(),
        Detail::Redirect => Redirect::temporary("/fixture/redirect").into_response(),
        Detail::Challenge => {
            Html("<!doctype html><title>fixture challenge</title>").into_response()
        }
        Detail::Rejected => Json(json!({"status_code":23})).into_response(),
        _ => lottery().into_response(),
    }
}

async fn bag_detail(State(fixture): State<Arc<Fixture>>, uri: Uri, headers: HeaderMap) -> Response {
    if uri.query() == Some("room_id=456") {
        return red_bag().into_response();
    }
    fixture.bag_requests.fetch_add(1, Ordering::Relaxed);
    assert_direct_request(&uri, &headers);
    match fixture.detail {
        Detail::Limited => StatusCode::TOO_MANY_REQUESTS.into_response(),
        Detail::Fallback => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        _ => red_bag().into_response(),
    }
}

async fn site(fixture: Arc<Fixture>) -> Server {
    Server::run(Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{"userName":"fixture","userId":1,"session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}}))
        }))
        .route("/", get(|| async { collection_home("<!doctype html>") }))
        .route("/177", get(|State(fixture): State<Arc<Fixture>>| async move {
            fixture.room_visits.fetch_add(1, Ordering::Relaxed);
            if fixture.detail == Detail::Fallback {
                fixture.allow_room.notified().await;
            }
            Html(format!("<!doctype html><script>fetch('/webcast/room/web/enter/?web_rid=177'); fetch('{LOTTERY_DETAIL}?room_id=456'); fetch('{RED_BAG_DETAIL}?room_id=456');</script>"))
        }))
        .route("/webcast/room/web/enter/", get(|| async {
            Json(json!({"status_code":0,"data":{"data":[{"id_str":"456","user_count":51}]}}))
        }))
        .route(LOTTERY_DETAIL, get(lottery_detail))
        .route(RED_BAG_DETAIL, get(bag_detail))
        .route("/fixture/redirect", get(|State(fixture): State<Arc<Fixture>>| async move {
            fixture.redirect_visits.fetch_add(1, Ordering::Relaxed);
            StatusCode::OK
        }))
        .with_state(fixture)
    ).await
}

async fn collect_details(detail: Detail) -> (Activities, Option<&'static str>, [usize; 3]) {
    let fixture = Arc::new(Fixture {
        detail,
        lottery_requests: AtomicUsize::new(0),
        bag_requests: AtomicUsize::new(0),
        room_visits: AtomicUsize::new(0),
        redirect_visits: AtomicUsize::new(0),
        allow_room: Notify::new(),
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
    page.load_background(&home, Duration::from_secs(8))
        .await
        .unwrap();
    let work = RoomWork {
        web_rid: "177".into(),
        kinds: Kinds::BOTH,
        feed_entry: (detail != Detail::Unverified).then(|| RoomEntry {
            room_id: "456".into(),
            online_total: json!(42),
        }),
    };
    let mut activities = Activities::default();
    let mut checked = 0;
    let (_stop, mut cancelled) = watch::channel(false);
    let error = timeout(
        Duration::from_secs(20),
        collect(
            &workspace,
            generation,
            (&home, &[&page]),
            vec![work],
            1,
            &mut cancelled,
            |items, completed| {
                if !completed {
                    assert_eq!(items.lotteries.len(), 1);
                    assert!(items.red_bags.is_empty());
                    fixture.allow_room.notify_one();
                }
                activities.lotteries.extend(items.lotteries);
                activities.red_bags.extend(items.red_bags);
                checked += usize::from(completed);
            },
        ),
    )
    .await
    .unwrap()
    .err();
    assert_eq!(
        checked,
        usize::from(error.is_none() || !activities.is_empty())
    );
    workspace.close_browsers().await;
    assert_eq!(fixture.redirect_visits.load(Ordering::Relaxed), 0);
    let requests = [
        &fixture.lottery_requests,
        &fixture.bag_requests,
        &fixture.room_visits,
    ];
    (
        activities,
        error,
        requests.map(|count| count.load(Ordering::Relaxed)),
    )
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_reads_both_details_without_opening_a_verified_room() {
    let (activities, error, requests) = collect_details(Detail::Available).await;
    assert_eq!(error, None);
    assert_eq!(requests, [1, 1, 0]);
    assert_eq!(activities.count(), 2);
    assert_eq!(activities.lotteries[0].web_rid, "177");
    assert_eq!(activities.lotteries[0].room_id, "456");
    assert_eq!(activities.lotteries[0].online_total, Some(42));
    assert_eq!(activities.red_bags[0].room_id, "456");
    assert_eq!(activities.red_bags[0].online_total, Some(42));
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_only_observes_the_missing_kind_when_a_verified_room_is_opened() {
    let (activities, error, requests) = collect_details(Detail::Fallback).await;
    assert_eq!(error, None);
    assert_eq!(requests, [1, 1, 1]);
    assert_eq!(activities.count(), 2);
    assert_eq!(activities.lotteries[0].online_total, Some(42));
    assert_eq!(activities.red_bags[0].online_total, Some(51));
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_opens_unverified_rooms_before_reading_details() {
    let (activities, error, requests) = collect_details(Detail::Unverified).await;
    assert_eq!(error, None);
    assert_eq!(requests, [0, 0, 1]);
    assert_eq!(activities.count(), 2);
    assert_eq!(activities.lotteries[0].online_total, Some(51));
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_skips_the_rejected_kind_and_reads_the_other_kind() {
    let (activities, error, requests) = collect_details(Detail::Rejected).await;
    assert_eq!(error, None);
    assert_eq!(requests, [1, 1, 0]);
    assert!(activities.lotteries.is_empty());
    assert_eq!(activities.red_bags.len(), 1);
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_does_not_retry_explicit_detail_denials_in_the_room_page() {
    for detail in [Detail::Unauthorized, Detail::Redirect, Detail::Challenge] {
        let (activities, error, requests) = collect_details(detail).await;
        assert_eq!(error, Some(ACCESS_DENIED));
        assert_eq!(requests, [1, 0, 0]);
        assert!(activities.is_empty());
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_preserves_confirmed_details_read_before_a_rate_limit() {
    let (activities, error, requests) = collect_details(Detail::Limited).await;
    assert_eq!(error, Some(RATE_LIMITED));
    assert_eq!(requests, [1, 1, 0]);
    assert_eq!(activities.lotteries.len(), 1);
    assert!(activities.red_bags.is_empty());
}
