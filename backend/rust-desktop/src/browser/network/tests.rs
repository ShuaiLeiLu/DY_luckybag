use super::*;

fn observer(lottery: Option<&str>) -> (Network, mpsc::Receiver<LotteryEvent>) {
    let (tx, rx) = mpsc::channel(4);
    let mut network = Network::default();
    network
        .watch(
            "frame",
            Watch::new(
                "page",
                Url::parse("https://fixture.test/177").unwrap(),
                "456",
                lottery,
                tx,
            ),
        )
        .unwrap();
    network.navigated(
        "frame",
        &json!("https://fixture.test/177/?entry=work"),
        true,
        true,
    );
    (network, rx)
}

fn request(url: String, method: &str) -> Value {
    json!({"frame":{"guid":"frame"},"url":url,"method":method,"resourceType":"fetch"})
}

fn response(service_worker: bool) -> Value {
    json!({"request":{"guid":"request"},"status":200,"fromServiceWorker":service_worker,
        "timing":{"startTime":1796204894001.5}})
}

fn finish(network: &mut Network, page: &str) {
    network.finished(
        &json!({"page":{"guid":page},"request":{"guid":"request"},"response":{"guid":"response"}}),
    );
}

#[test]
fn matches_only_current_room_frame_and_exact_lottery_network_events() {
    let (mut network, mut rx) = observer(Some("9007199254740997"));
    for origin in [
        "https://cross-origin.test",
        "https://fixture.test:222",
        "http://fixture.test",
        "https://user@fixture.test",
    ] {
        let init = request(format!("{origin}{DETAIL}?room_id=456"), "GET");
        network.created("request", Some("Request"), &init);
        network.created("response", Some("Response"), &response(false));
        finish(&mut network, "page");
        assert!(rx.try_recv().is_err());
    }
    let target = format!("https://fixture.test{DRAW}?room_id=456&lottery_id=9007199254740997");
    for (wrong, page, service_worker) in [
        (format!("{target}&room_id=456"), "page", false),
        (target.replace("0997", "0998"), "page", false),
        (target.clone(), "other-page", false),
        (target.clone(), "page", true),
    ] {
        network.created("request", Some("Request"), &request(wrong, "GET"));
        network.created("response", Some("Response"), &response(service_worker));
        finish(&mut network, page);
        assert!(rx.try_recv().is_err());
    }
    let init = request(target, "GET");
    for (key, value) in [
        ("redirectedFrom", json!({"guid":"different"})),
        ("resourceType", json!("image")),
        ("frame", json!({"guid":"iframe"})),
    ] {
        let mut rejected = init.clone();
        rejected[key] = value;
        network.created("request", Some("Request"), &rejected);
        network.created("response", Some("Response"), &response(false));
        finish(&mut network, "page");
        assert!(rx.try_recv().is_err());
    }
    network.created("request", Some("Request"), &init);
    network.created("response", Some("Response"), &response(false));
    finish(&mut network, "page");
    let LotteryEvent::Response(receipt) = rx.try_recv().unwrap() else {
        panic!("expected draw response");
    };
    assert_eq!(receipt.kind, LotteryReply::Draw);
    assert_eq!(receipt.started_ms, 1796204894001);
}

#[test]
fn verifies_the_join_form_and_drops_watches_when_the_user_leaves() {
    let (mut network, mut rx) = observer(Some("9007199254740997"));
    let url = format!("https://fixture.test{JOIN}");
    for invalid in [
        "lottery_id=9007199254740998&condition_type=6",
        "lottery_id=9007199254740997&condition_type=8",
        "lottery_id=9007199254740997&condition_type=6&condition_type=8",
    ] {
        let mut init = request(url.clone(), "POST");
        init["postData"] = json!(STANDARD.encode(invalid));
        network.created("request", Some("Request"), &init);
        network.created("response", Some("Response"), &response(false));
        finish(&mut network, "page");
        assert!(rx.try_recv().is_err());
    }
    let mut init = request(url, "POST");
    init["postData"] = json!(STANDARD.encode("lottery_id=9007199254740997&condition_type=%36"));
    network.created("request", Some("Request"), &init);
    network.created("response", Some("Response"), &response(false));
    finish(&mut network, "page");
    assert!(
        matches!(rx.try_recv().unwrap(), LotteryEvent::Response(receipt) if receipt.kind == LotteryReply::Joined)
    );
    network.created("request", Some("Request"), &init);
    network.navigated("frame", &json!("https://fixture.test/178"), true, true);
    assert!(matches!(rx.try_recv().unwrap(), LotteryEvent::LeftRoom));
    assert!(!network.in_room("frame"));
    assert!(network.requests.is_empty());
    finish(&mut network, "page");
    assert!(rx.try_recv().is_err());
}

#[test]
fn red_bag_matches_only_the_original_get_in_the_watched_room_and_frame() {
    let (mut network, mut rx) = observer(None);
    let target = format!("https://fixture.test{RED_BAG_DETAIL}?room_id=456");
    let start = now_millis() as f64 + 1000.5;
    let reply = json!({"request":{"guid":"request"},"status":200,"fromServiceWorker":false,
        "timing":{"startTime":start}});
    let send = |network: &mut Network, init: &Value, page: &str| {
        network.created("request", Some("Request"), init);
        network.created("response", Some("Response"), &reply);
        finish(network, page);
    };
    for rejected in [
        target.replace("fixture.test", "cross-origin.test"),
        target.replace("https://", "http://"),
        target.replace("fixture.test", "fixture.test:222"),
        target.replace("fixture.test", "user@fixture.test"),
        target.replace("=456", "=457"),
        format!("{target}&room_id=456"),
        target.replace(RED_BAG_DETAIL, DETAIL),
        target.replace(RED_BAG_DETAIL, &format!("/other{RED_BAG_DETAIL}")),
    ] {
        send(&mut network, &request(rejected, "GET"), "page");
        assert!(rx.try_recv().is_err());
    }
    send(&mut network, &request(target.clone(), "POST"), "page");
    assert!(rx.try_recv().is_err());
    let init = request(target, "GET");
    send(&mut network, &init, "other-page");
    assert!(rx.try_recv().is_err());
    for (key, value) in [
        ("redirectedFrom", json!({"guid":"different"})),
        ("serviceWorker", json!({"guid":"worker"})),
        ("resourceType", json!("image")),
        ("frame", json!({"guid":"iframe"})),
    ] {
        let mut rejected = init.clone();
        rejected[key] = value;
        send(&mut network, &rejected, "page");
        assert!(rx.try_recv().is_err());
    }
    send(&mut network, &init, "page");
    let LotteryEvent::Response(detail) = rx.try_recv().unwrap() else {
        panic!("expected red bag detail");
    };
    assert_eq!(detail.kind, LotteryReply::Detail);
    assert_eq!(detail.started_ms, start as i64);
    assert_eq!(detail.response.as_deref(), Some("response"));
    assert!(network.current_detail("frame", detail.revision));
}

#[test]
fn red_bag_uses_newest_request_start_and_invalidates_detail_when_the_document_changes() {
    let (mut network, mut rx) = observer(None);
    let init = request(
        format!("https://fixture.test{RED_BAG_DETAIL}?room_id=456"),
        "GET",
    );
    let epoch = now_millis() as f64;
    let send =
        |network: &mut Network, start: f64, status: u16, service_worker: bool| {
            network.created("request", Some("Request"), &init);
            network.created("response", Some("Response"), &json!({
            "request":{"guid":"request"}, "status":status, "fromServiceWorker":service_worker,
            "timing":{"startTime":start},
        }));
            finish(network, "page");
        };
    let mut read = || match rx.try_recv().unwrap() {
        LotteryEvent::Response(response) => response,
        LotteryEvent::LeftRoom => panic!("expected red bag detail"),
    };
    send(&mut network, epoch + 5.75, 200, false);
    let first = read();
    send(&mut network, epoch + 5.25, 200, false);
    let late = read();
    assert_eq!(late.started_ms, first.started_ms);
    assert!(!network.current_detail("frame", late.revision));
    assert!(network.current_detail("frame", first.revision));

    send(&mut network, epoch + 7.0, 500, false);
    let failed = read();
    assert!(failed.response.is_none());
    assert!(!network.current_detail("frame", first.revision));
    assert!(network.current_detail("frame", failed.revision));
    send(&mut network, epoch + 8.0, 200, true);
    let from_worker = read();
    assert!(from_worker.response.is_none());
    assert!(!network.current_detail("frame", failed.revision));
    assert!(network.current_detail("frame", from_worker.revision));

    send(&mut network, epoch - 60_000.0, 200, false);
    assert!(rx.try_recv().is_err());
    network.created("request", Some("Request"), &init);
    let same_url = json!("https://fixture.test/177/?entry=work");
    network.navigated("frame", &same_url, false, true);
    assert!(network.in_room("frame"));
    // Same-document history.replaceState to the same room must not drop the watcher.
    network.navigated("frame", &same_url, true, false);
    assert!(network.in_room("frame"));
    assert!(rx.try_recv().is_err());
    // A real document reload (newDocument present) still triggers LeftRoom.
    network.navigated("frame", &same_url, true, true);
    assert!(matches!(rx.try_recv().unwrap(), LotteryEvent::LeftRoom));
    assert!(!network.current_detail("frame", from_worker.revision));
    assert!(!network.in_room("frame"));
    assert!(network.requests.is_empty());
}

#[test]
fn red_bag_cannot_authorize_a_claim_if_buffered_details_were_missed() {
    let (mut network, mut rx) = observer(None);
    let init = request(
        format!("https://fixture.test{RED_BAG_DETAIL}?room_id=456"),
        "GET",
    );
    for offset in 0..5 {
        let mut reply = response(false);
        reply["timing"]["startTime"] = json!(now_millis() + offset);
        network.created("request", Some("Request"), &init);
        network.created("response", Some("Response"), &reply);
        finish(&mut network, "page");
    }
    let LotteryEvent::Response(old) = rx.try_recv().unwrap() else {
        panic!("expected a queued detail");
    };
    assert!(!network.in_room("frame"));
    assert!(!network.current_detail("frame", old.revision));
}

fn collection_observer(mode: CollectionMode) -> (Network, mpsc::Receiver<CollectionResponse>) {
    let (tx, rx) = mpsc::channel(4);
    let mut network = Network::default();
    network
        .watch_collection(
            "frame",
            CollectionWatch::new(
                "page",
                Url::parse("https://fixture.test/177").unwrap(),
                mode,
                tx,
            ),
        )
        .unwrap();
    (network, rx)
}

fn backpack_request(path: &str, method: &str) -> Value {
    let mut init = request(format!("https://fixture.test{path}"), method);
    init["headers"] = json!([{"name":"Referer","value":"https://fixture.test/177?from=fixture"}]);
    init
}

fn collection_response(status: u16, start: i64) -> Value {
    json!({"request":{"guid":"request"},"status":status,"fromServiceWorker":false,
        "timing":{"startTime":start}})
}

fn finish_collection(network: &mut Network, init: &Value, reply: &Value, page: &str) {
    network.created("request", Some("Request"), init);
    network.created("response", Some("Response"), reply);
    finish(network, page);
}

#[test]
fn account_observer_follows_the_task_tab_and_rejects_other_pages_and_documents() {
    let (mut network, mut activity) = observer(Some("567"));
    let (tx, mut account) = mpsc::channel(4);
    let handle = tx.downgrade();
    network
        .watch_collection(
            "frame",
            CollectionWatch::new(
                "page",
                Url::parse("https://fixture.test/").unwrap(),
                CollectionMode::Account,
                tx,
            ),
        )
        .unwrap();
    let profile = request(
        "https://fixture.test/aweme/v1/web/user/profile/self/".into(),
        "GET",
    );
    let mut reply = collection_response(200, now_millis() + 1_000);
    let fractional = reply["timing"]["startTime"].as_i64().unwrap() as f64 + 0.5;
    reply["timing"]["startTime"] = json!(fractional);
    finish_collection(&mut network, &profile, &reply, "page");
    assert!(account.try_recv().is_err());
    network.navigated("frame", &json!("https://fixture.test/177"), true, true);
    assert!(network.collection_document("frame", CollectionMode::Account, &handle, 1));
    for (key, value) in [
        ("frame", json!({"guid":"child"})),
        (
            "url",
            json!("https://other.test/aweme/v1/web/user/profile/self/"),
        ),
        ("method", json!("POST")),
        ("redirectedFrom", json!({"guid":"old"})),
        ("resourceType", json!("document")),
    ] {
        let mut wrong = profile.clone();
        wrong[key] = value;
        finish_collection(&mut network, &wrong, &reply, "page");
        assert!(account.try_recv().is_err());
    }
    let mut worker = reply.clone();
    worker["fromServiceWorker"] = json!(true);
    finish_collection(&mut network, &profile, &worker, "page");
    finish_collection(&mut network, &profile, &reply, "other-page");
    assert!(account.try_recv().is_err());

    finish_collection(&mut network, &profile, &reply, "page");
    let received = account.try_recv().unwrap();
    assert_eq!(received.kind, CollectionReply::Profile);
    assert_eq!(received.started_micros, (fractional * 1000.0) as i64);
    assert!(network.in_room("frame"));
    network.created("request", Some("Request"), &profile);
    network.created("response", Some("Response"), &reply);
    network.navigated("frame", &json!("https://fixture.test/home"), true, true);
    assert!(matches!(
        activity.try_recv().unwrap(),
        LotteryEvent::LeftRoom
    ));
    assert!(!network.collection_document("frame", CollectionMode::Account, &handle, 1));
    assert!(network.collection_document("frame", CollectionMode::Account, &handle, 2));
    finish(&mut network, "page");
    assert!(account.try_recv().is_err());
    finish_collection(&mut network, &profile, &reply, "page");
    assert_eq!(account.try_recv().unwrap().kind, CollectionReply::Profile);
    network.navigated("frame", &json!("https://other.test/home"), true, true);
    finish_collection(&mut network, &profile, &reply, "page");
    assert!(account.try_recv().is_err());
}

#[test]
fn account_and_listing_observers_survive_each_others_cleanup() {
    let mut network = Network::default();
    let home = Url::parse("https://fixture.test/").unwrap();
    let (account_sender, mut account) = mpsc::channel(4);
    let account_handle = account_sender.downgrade();
    network
        .watch_collection(
            "frame",
            CollectionWatch::new(
                "page",
                home.clone(),
                CollectionMode::Account,
                account_sender,
            ),
        )
        .unwrap();
    let (feed_sender, mut feed) = mpsc::channel(4);
    let feed_handle = feed_sender.downgrade();
    network
        .watch_collection(
            "frame",
            CollectionWatch::new(
                "page",
                home.clone(),
                CollectionMode::Activities,
                feed_sender,
            ),
        )
        .unwrap();

    let mut feed_request = request("https://fixture.test/webcast/feed/".into(), "GET");
    feed_request["headers"] = json!([{"name":"Referer","value":home.as_str()}]);
    let account_request = request("https://fixture.test/webcast/user/me/".into(), "GET");
    let reply = collection_response(200, now_millis() + 1_000);
    network.navigated("frame", &json!(home.as_str()), true, true);
    finish_collection(&mut network, &feed_request, &reply, "page");
    finish_collection(&mut network, &account_request, &reply, "page");
    assert_eq!(account.try_recv().unwrap().kind, CollectionReply::Account);
    assert_eq!(feed.try_recv().unwrap().kind, CollectionReply::Feed);
    assert!(account.try_recv().is_err());
    assert!(feed.try_recv().is_err());

    network.created("request", Some("Request"), &account_request);
    network.created("response", Some("Response"), &reply);
    assert!(network.collection_awaiting("frame", CollectionMode::Account, &account_handle));
    assert!(!network.collection_awaiting("frame", CollectionMode::Activities, &feed_handle));
    network.remove_collection("frame", CollectionMode::Activities, &feed_handle);
    assert!(network.watching("frame"));
    finish(&mut network, "page");
    assert_eq!(account.try_recv().unwrap().kind, CollectionReply::Account);
    assert!(feed.is_closed());

    let (replacement_sender, mut replacement) = mpsc::channel(4);
    let replacement_handle = replacement_sender.downgrade();
    network
        .watch_collection(
            "frame",
            CollectionWatch::new(
                "page",
                home.clone(),
                CollectionMode::Activities,
                replacement_sender,
            ),
        )
        .unwrap();
    network.remove_collection("frame", CollectionMode::Activities, &feed_handle);
    network.navigated("frame", &json!(home.as_str()), true, true);
    assert!(!network.collection_document("frame", CollectionMode::Account, &account_handle, 1));
    assert!(network.collection_document("frame", CollectionMode::Account, &account_handle, 2));
    assert!(network.collection_active("frame", CollectionMode::Activities, &replacement_handle));
    network.created("request", Some("Request"), &feed_request);
    network.created("response", Some("Response"), &reply);
    network.remove_collection("frame", CollectionMode::Account, &account_handle);
    assert!(network.watching("frame"));
    finish(&mut network, "page");
    assert_eq!(replacement.try_recv().unwrap().kind, CollectionReply::Feed);
    assert!(account.is_closed());
    network.forget_collections("frame");
    assert!(!network.watching("frame"));
    assert!(replacement.is_closed());
}

#[test]
fn backpack_observes_only_the_visible_page_routes_after_navigation() {
    let (mut network, mut rx) = collection_observer(CollectionMode::Backpack);
    let started = now_millis() + 1_000;
    let reply = collection_response(200, started);
    let wallet = backpack_request("/webcast/wallet/info/", "GET");
    finish_collection(&mut network, &wallet, &reply, "page");
    assert!(rx.try_recv().is_err());
    network.navigated("frame", &json!("https://fixture.test/177/"), true, true);
    // Same-document history.replaceState on the same room must not clear the backpack watcher.
    network.navigated(
        "frame",
        &json!("https://fixture.test/177/?spa=1"),
        true,
        false,
    );

    for (path, method, kind) in [
        (
            "/webcast/wallet/info/?webcast=fixture",
            "GET",
            CollectionReply::Wallet,
        ),
        ("/webcast/props/mine/", "GET", CollectionReply::Backpack),
        (
            "/webcast/props/consume/",
            "POST",
            CollectionReply::BackpackConsume,
        ),
    ] {
        let init = backpack_request(path, method);
        finish_collection(&mut network, &init, &reply, "page");
        let received = rx.try_recv().unwrap();
        assert_eq!(received.kind, kind);
        assert_eq!(received.started_ms(), started);
        assert_eq!(received.status, Some(200));
        assert!(received.room.is_none());
        assert!(rx.try_recv().is_err());
    }

    let (mut activities, mut activity_rx) = collection_observer(CollectionMode::Activities);
    activities.navigated("frame", &json!("https://fixture.test/177"), true, true);
    finish_collection(&mut activities, &wallet, &reply, "page");
    assert!(activity_rx.try_recv().is_err());
    let entry = backpack_request("/webcast/room/web/enter/?web_rid=177", "GET");
    finish_collection(&mut network, &entry, &reply, "page");
    assert!(rx.try_recv().is_err());
    finish_collection(&mut activities, &entry, &reply, "page");
    assert_eq!(activity_rx.try_recv().unwrap().kind, CollectionReply::Entry);
}

#[test]
fn backpack_rejects_other_pages_methods_origins_workers_and_stale_responses() {
    let (mut network, mut rx) = collection_observer(CollectionMode::Backpack);
    network.navigated("frame", &json!("https://fixture.test/177"), true, true);
    let started = now_millis() + 1_000;
    let reply = collection_response(200, started);
    let init = backpack_request("/webcast/props/consume/", "POST");
    for (key, value) in [
        (
            "url",
            json!("https://different.test/webcast/props/consume/"),
        ),
        (
            "url",
            json!("https://fixture.test:222/webcast/props/consume/"),
        ),
        ("url", json!("http://fixture.test/webcast/props/consume/")),
        (
            "url",
            json!("https://user@fixture.test/webcast/props/consume/"),
        ),
        (
            "url",
            json!("https://fixture.test/elsewhere/webcast/props/consume/"),
        ),
        ("frame", json!({"guid":"iframe"})),
        ("headers", json!([])),
        (
            "headers",
            json!([{"name":"Referer","value":"https://fixture.test/178"}]),
        ),
        ("resourceType", json!("image")),
        ("method", json!("GET")),
        ("redirectedFrom", json!({"guid":"redirected"})),
        ("serviceWorker", json!({"guid":"worker"})),
    ] {
        let mut rejected = init.clone();
        rejected[key] = value;
        finish_collection(&mut network, &rejected, &reply, "page");
        assert!(rx.try_recv().is_err(), "accepted {key}={}", rejected[key]);
    }
    let mut from_worker = reply.clone();
    from_worker["fromServiceWorker"] = json!(true);
    for invalid in [
        collection_response(302, started),
        collection_response(200, 1),
        from_worker,
    ] {
        finish_collection(&mut network, &init, &invalid, "page");
        assert!(rx.try_recv().is_err(), "accepted response {invalid}");
    }
    finish_collection(&mut network, &init, &reply, "other-page");
    assert!(rx.try_recv().is_err());
    network.created("request", Some("Request"), &init);
    network.created("response", Some("Response"), &reply);
    network.navigated("frame", &json!("https://fixture.test/178"), true, true);
    finish(&mut network, "page");
    assert!(rx.try_recv().is_err());
    assert!(!network.watching("frame"));
}

#[test]
fn backpack_retains_explicit_denial_when_the_response_body_fails() {
    let (mut network, mut rx) = collection_observer(CollectionMode::Backpack);
    network.navigated("frame", &json!("https://fixture.test/177"), true, true);
    let init = backpack_request("/webcast/props/consume/", "POST");
    let started = now_millis() + 1_000;
    network.created("request", Some("Request"), &init);
    network.created(
        "response",
        Some("Response"),
        &collection_response(403, started),
    );
    network.failed(&json!({"page":{"guid":"page"},"request":{"guid":"request"}}));
    let denied = rx.try_recv().unwrap();
    assert_eq!(denied.started_ms(), started);
    assert_eq!(denied.status, Some(403));
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_backpack_observes_the_main_frame_and_limits_response_bodies() {
    use std::time::Duration;

    use crate::browser::{
        scheduled_account,
        tests::{FIRST, FakeBitBrowser, Server, Temp, login, setup},
    };
    use axum::{Router, http::Uri, response::Html, routing::get};

    let site = Server::run(
        Router::new()
            .route(
                "/177",
                get(|| async {
                    Html(
                        r#"<!doctype html><iframe src="/frame"></iframe><script>
                        fetch('/webcast/wallet/info/');
                        fetch('/webcast/wallet/info/?oversized=1');
                        </script>"#,
                    )
                }),
            )
            .route(
                "/frame",
                get(|| async {
                    Html(r#"<script>fetch('/webcast/wallet/info/?frame=1');</script>"#)
                }),
            )
            .route(
                "/webcast/wallet/info/",
                get(|uri: Uri| async move {
                    match uri.query() {
                        Some("oversized=1") => "x".repeat((64 << 10) + 1),
                        Some("frame=1") => "wrong frame".into(),
                        _ => r#"{"fixture":1}"#.into(),
                    }
                }),
            ),
    )
    .await;
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let (workspace, _api) = setup(Some(temp.runtime()), Some(bit.address())).await;
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let account = scheduled_account(&workspace, 1, FIRST, FIRST, 0).unwrap();
    let page = workspace
        .browsers
        .task_page(&workspace, generation, &account)
        .await
        .unwrap();
    let destination = Url::parse(&site.url("/177")).unwrap();
    let mut watch = page
        .driver
        .observe_backpack(&page.id, destination.clone())
        .await
        .unwrap();
    page.navigate(destination.as_str(), Duration::from_secs(5), false)
        .await
        .unwrap();
    let mut bodies = Vec::new();
    for _ in 0..2 {
        let event = tokio::time::timeout(Duration::from_secs(3), watch.next())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(event.kind, CollectionReply::Wallet);
        assert!(event.started_ms() > 0);
        bodies.push(watch.body(&event).await);
    }
    assert!(bodies.contains(&Some(br#"{"fixture":1}"#.to_vec())));
    assert!(bodies.contains(&None));
    assert!(
        tokio::time::timeout(Duration::from_millis(200), watch.next())
            .await
            .is_err()
    );
    watch.stop().await;
    workspace.close_browsers().await;
}
