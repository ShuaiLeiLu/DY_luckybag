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
