use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};

use crate::browser::tests::{Server, login};

use super::*;

fn room(web: Value, id: Value, lottery: Value, red_bag: Value) -> Value {
    json!({"data":{
        "id_str":id, "user_count":"12", "owner":{"web_rid":web},
        "others":{"web_enter_benefit_point_data":{
            "has_ongoing_lottery":lottery, "has_ongoing_lucky_money":red_bag
        }}
    }})
}

fn body(status: Option<i64>, data: Value) -> (Rooms, bool) {
    let mut feed = json!({"data":data});
    if let Some(status) = status {
        feed["status_code"] = json!(status);
    }
    decode_feed(feed.to_string().as_bytes())
}

#[test]
fn decodes_feed_containers_in_numeric_order_and_preserves_exact_ids() {
    let large: Value = serde_json::from_str("90071992547410171234").unwrap();
    let lottery = room(json!("111"), large, json!(true), json!(0));
    let red_bag = room(json!(333), json!("444"), json!("0"), json!("active"));
    for data in [
        json!([lottery.clone(), red_bag.clone()]),
        json!({"10":red_bag,"2":lottery,"+0":room(json!("555"),json!("556"),json!(true),json!(true))}),
        json!({"data":{"10":red_bag,"2":lottery},"0":room(json!("555"),json!("556"),json!(true),json!(true))}),
        json!({"data":"unsupported","10":red_bag,"2":lottery}),
    ] {
        let (rooms, marked) = body(Some(0), data);
        assert!(marked);
        let items = rooms.into_work_items();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].web_rid, "111");
        assert_eq!(items[0].kinds, Kinds::LOTTERY);
        assert_eq!(
            items[0].feed_entry.as_ref().unwrap().room_id,
            "90071992547410171234"
        );
        assert_eq!(
            items[0].feed_entry.as_ref().unwrap().online_total,
            json!("12")
        );
        assert_eq!(items[1].web_rid, "333");
        assert_eq!(items[1].kinds, Kinds::BOTH);
        assert_eq!(items[1].feed_entry.as_ref().unwrap().room_id, "444");
    }
}

#[test]
fn tracks_marker_presence_and_requires_success_to_use_room_identity() {
    for (status, marked, kinds, has_identity) in [
        (Some(0), true, Kinds::LOTTERY, true),
        (None, true, Kinds::LOTTERY, false),
        (Some(3), false, Kinds::LOTTERY & Kinds::RED_BAG, false),
    ] {
        let (rooms, got_marker) = body(
            status,
            json!([room(json!("111"), json!("222"), json!(true), json!(false))]),
        );
        assert_eq!(got_marker, marked);
        let items = rooms.into_work_items();
        assert_eq!(items.is_empty(), kinds.is_empty());
        if let Some(item) = items.first() {
            assert_eq!(item.kinds, kinds);
            assert_eq!(item.feed_entry.is_some(), has_identity);
        }
    }
    let (rooms, marked) = body(
        Some(0),
        json!([
            room(json!("111"), json!("222"), json!(false), json!("")),
            room(json!("333"), json!("444"), json!(null), json!(null))
        ]),
    );
    assert!(marked);
    assert!(rooms.is_empty());

    let (rooms, marked) = body(
        Some(0),
        json!([
            room(json!(0), json!("222"), json!(true), json!(true)),
            room(json!("333"), json!(false), json!(true), json!(true))
        ]),
    );
    assert!(!marked);
    assert!(rooms.is_empty());
    assert!(!decode_feed(br#"{"status_code":"0","data":[]}"#).1);
    assert!(!decode_feed(b"malformed incoming document").1);
}

#[test]
fn merges_kind_lists_in_order_and_never_reuses_conflicting_feed_entries() {
    let (mut rooms, _) = body(
        Some(0),
        json!([
            room(json!("111"), json!("222"), json!(true), json!(false)),
            room(json!("333"), json!("444"), json!(false), json!(true)),
            room(json!("444"), json!("555"), json!(false), json!(true))
        ]),
    );
    let (more, _) = body(
        Some(0),
        json!([
            room(json!("111"), json!("223"), json!(true), json!(true)),
            room(json!("555"), json!("666"), json!(true), json!(false)),
            room(json!("333"), json!("444"), json!(true), json!(true))
        ]),
    );
    rooms.merge(more);
    let (older, _) = body(
        Some(0),
        json!([room(json!("111"), json!("222"), json!(true), json!(true))]),
    );
    rooms.merge(older);
    let items = rooms.into_work_items();
    assert_eq!(
        items
            .iter()
            .map(|item| (item.web_rid.as_str(), item.kinds))
            .collect::<Vec<_>>(),
        [
            ("111", Kinds::BOTH),
            ("555", Kinds::LOTTERY),
            ("333", Kinds::BOTH),
            ("444", Kinds::RED_BAG)
        ]
    );
    assert!(items[0].feed_entry.is_none());
    assert_eq!(items[2].feed_entry.as_ref().unwrap().room_id, "444");

    let mut visible =
        Rooms::from_visible_links(["42", "invalid", "17", "42"].map(str::to_owned).into());
    visible.retain_kinds(Kinds::RED_BAG);
    assert_eq!(
        visible
            .into_work_items()
            .iter()
            .map(|item| (item.web_rid.as_str(), item.kinds))
            .collect::<Vec<_>>(),
        [("42", Kinds::RED_BAG), ("17", Kinds::RED_BAG)]
    );
}

#[tokio::test]
async fn uses_local_check_to_keep_only_requested_kinds_in_original_order() {
    let calls = Arc::new(AtomicUsize::new(0));
    let server = Server::run(
        Router::new()
            .route(
                "/api/user/login",
                post(|| async {
                    Json(json!({"code":200,"data":{"userName":"user01","userId":1,
                    "session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","expireTime":5}}))
                }),
            )
            .route(
                CHECK_ROOMS,
                post({
                    let calls = Arc::clone(&calls);
                    move |headers: HeaderMap, Json(input): Json<Value>| {
                        let number = calls.fetch_add(1, Ordering::Relaxed);
                        async move {
                            assert_eq!(
                                headers["authorization"],
                                "Bearer AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                            );
                            assert_eq!(
                                input,
                                json!({
                                    "lotteryWebRidList":["111","222","333"],
                                    "redBagWebRidList":["222","333"],
                                    "requireExecutionDetails":true
                                })
                            );
                            match number {
                                0 => (
                                    StatusCode::OK,
                                    Json(json!({"code":200,"data":{
                                        "lotteryWebRidList":["333","111","999","333",null],
                                        "redBagWebRidList":["222","111"]
                                    }})),
                                ),
                                1 => (
                                    StatusCode::OK,
                                    Json(json!({"code":200,"data":{"lotteryWebRidList":[123]}})),
                                ),
                                2 => (
                                    StatusCode::SERVICE_UNAVAILABLE,
                                    Json(json!({"code":503,"message":"retry"})),
                                ),
                                _ => (
                                    StatusCode::FORBIDDEN,
                                    Json(json!({"code":403,"message":"denied"})),
                                ),
                            }
                        }
                    }
                }),
            ),
    )
    .await;
    let workspace = Workspace::connect(server.0, String::new()).unwrap();
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let (rooms, _) = body(
        Some(0),
        json!([
            room(json!("111"), json!("511"), json!(true), json!(false)),
            room(json!("222"), json!("522"), json!(true), json!(true)),
            room(json!("333"), json!("533"), json!(true), json!(true))
        ]),
    );
    let items = rooms
        .uncollected(&workspace, generation)
        .await
        .unwrap()
        .into_work_items();
    let selected: Vec<_> = items
        .iter()
        .map(|item| {
            (
                item.web_rid.as_str(),
                item.kinds,
                item.feed_entry.as_ref().unwrap().room_id.as_str(),
            )
        })
        .collect();
    assert_eq!(
        selected,
        [
            ("111", Kinds::LOTTERY, "511"),
            ("333", Kinds::LOTTERY, "533"),
            ("222", Kinds::RED_BAG, "522")
        ]
    );
    for expected in [503, 503, 403] {
        let Err(reply) = rooms.uncollected(&workspace, generation).await else {
            panic!("local check should have failed");
        };
        assert_eq!(reply.code, expected);
        assert_eq!(reply.retryable, expected == 503);
        assert_eq!(
            reply.message,
            if expected == 503 {
                "直播活动查重暂时不可用"
            } else {
                "denied"
            }
        );
    }
    let Err(stale) = rooms.uncollected(&workspace, generation + 1).await else {
        panic!("unexpected stale generation");
    };
    assert_eq!(stale.code, 409);
    assert_eq!(calls.load(Ordering::Relaxed), 4);
}
