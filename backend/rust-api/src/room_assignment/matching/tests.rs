use super::*;

fn candidate(id: &str, kind: &str, details: &str) -> Room {
    let row = (
        "7".into(),
        Some("71".into()),
        id.into(),
        10_000,
        None,
        Some(3),
        Some(3.0),
        None,
        Some(Json(serde_json::from_str(details).unwrap())),
    );
    Room::from_row(row, kind).unwrap()
}

#[test]
fn lottery_ranking_keeps_integer_precision_and_preserves_response_only_details() {
    let lower = candidate("a", "lottery", r#"{"prizeCount":9007199254740992}"#);
    let higher = candidate(
        "z",
        "lottery",
        r#"{"joinTotal":6,"prizeCount":9007199254740993,"lotteryName":"",
            "conditions":[{"id":9007199254740993,"message":"原样返回"}]}"#,
    );
    let criteria = Criteria::read(&json!({"taskType":{"value":"lottery"}}), None).unwrap();
    assert_eq!(
        best(&criteria, [&lower, &higher].into_iter()).unwrap().id,
        "z"
    );
    assert_eq!(higher.metrics.probability, Some(0.5));
    assert_eq!(
        higher.metrics.average,
        Some(9_007_199_254_740_993_i64 as f64 / 3.0)
    );
    let description = higher.json("lottery").unwrap();
    assert!(description.get("hitRate").is_none());
    assert!(description.get("average").is_none());
    assert!(description.get("lotteryName").is_none());
    assert_eq!(
        description["conditions"],
        json!([{"id":9_007_199_254_740_993_i64,"message":"原样返回"}])
    );
}

#[test]
fn legacy_red_bag_metrics_keep_fractional_and_wrong_type_fields_distinct() {
    let valid = candidate(
        "red",
        "redBag",
        r#"{"type":2,"redBagSubType":"common\u005fgift","prizeCount":18.5,
            "copiesCount":3,"averageDiamond":6.17}"#,
    );
    assert_eq!(valid.category, Some(2.0));
    assert_eq!(valid.subtype(), Some("common_gift"));
    assert_eq!(valid.metrics.total, 0);
    assert_eq!(valid.metrics.prize_count, Some(18.5));
    assert_eq!(valid.metrics.copies, Some(3.0));
    assert_eq!(valid.metrics.average, Some(6.17));
    assert_eq!(valid.json("redBag").unwrap()["prizeCount"], 18.5);

    let malformed = candidate(
        "old",
        "redBag",
        r#"{"type":"2","redBagSubType":true,"prizeCount":"18.5","copiesCount":null,
            "averageDiamond":1e400}"#,
    );
    let array = candidate("array", "redBag", r#"[2, 6, 18, 6, 6, 3, "common_gift"]"#);
    for legacy in [&malformed, &array] {
        assert_eq!(legacy.category, Some(3.0));
        assert_eq!(legacy.subtype(), None);
        assert_eq!(legacy.metrics.prize_count, None);
        assert_eq!(legacy.metrics.copies, None);
        assert_eq!(legacy.metrics.average, None);
    }
    assert_eq!(malformed.json("redBag").unwrap()["prizeCount"], "18.5");
    assert!(array.json("redBag").unwrap().get("redBagSubType").is_none());
}

fn lottery_room(id: &str, end: i64, prize: i64, join_total: i64) -> Room {
    let details = json!({
        "prizeCount": prize,
        "joinTotal": join_total,
        "average": prize as f64 / 3.0,
    })
    .to_string();
    let row = (
        format!("web_{id}"),
        Some(format!("room_{id}")),
        id.into(),
        end,
        Some(100),
        Some(3),
        Some(3.0),
        None,
        Some(Json(serde_json::from_str(&details).unwrap())),
    );
    Room::from_row(row, "lottery").unwrap()
}

#[test]
fn adjusted_fallback_prefers_in_window_then_nearest_remaining_time_over_far_rooms() {
    let now = 10_000;
    let config = json!({
        "taskType": {"value": "lottery"},
        "lotteryBagScope": {"value": "freeOnly"},
        "lotteryRange": {"value": "small"},
        "smallRemainTimeSeconds": {"enabled": true, "value": 90},
        "smallRemainMinTimeSeconds": {"enabled": true, "value": 70},
        "smallRemainMaxTimeSeconds": {"enabled": true, "value": 120},
        "hitRate": {"enabled": true, "value": 0.05},
        "allowAdjustment": {"enabled": true}
    });
    let criteria = Criteria::read(&config, Some("freeOnly")).unwrap();

    // Neither passes strict hitRate >= 0.05 (3/1000 = 0.003), so adjusted runs.
    // Even though `far` has much higher prizeCount, `in_window` (95s) must win over `far` (475s).
    let far = lottery_room("far", now + 475, 500, 1000);
    let in_window = lottery_room("in_window", now + 95, 30, 1000);
    match select(&criteria, &[far, in_window], now) {
        Outcome::Matched(room, true) => assert_eq!(room.id, "in_window"),
        _ => panic!("expected adjusted in-window match"),
    }

    // When no room is inside 70..120s, nearest ring (135s -> 15s outside) beats far (475s).
    let far = lottery_room("far", now + 475, 500, 1000);
    let near = lottery_room("near", now + 135, 30, 1000);
    match select(&criteria, &[far, near], now) {
        Outcome::Matched(room, true) => assert_eq!(room.id, "near"),
        _ => panic!("expected adjusted nearest-ring match"),
    }
}
