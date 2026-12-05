use super::*;

fn room() -> Room {
    Room {
        web_rid: "177".into(),
        room_id: "456".into(),
        lottery_id: "99007199254740993001".into(),
        end_time: 1796206000,
        lottery_type: Some(3.0),
        red_bag_id: String::new(),
        red_bag_sub_type: String::new(),
    }
}

#[test]
fn recognizes_only_matching_free_lottery_details_and_successful_join_responses() {
    let room = room();
    let original: Value = serde_json::from_slice(
        br#"{"data":{"lottery_info":{
        "lottery_id_str":99007199254740993001,"room_id":"456","draw_time":"1796206000",
        "conditions":[null,{"type":3},{"type":6}]
    }}}"#,
    )
    .unwrap();
    let eligible = |info: &Value| {
        matches_activity_info(info, &room) && fans_club_conditions(info) == Some(false)
    };
    let info = &original["data"]["lottery_info"];
    assert!(eligible(info));
    for (field, other) in [
        ("lottery_id_str", json!("99007199254740993002")),
        ("room_id", json!("457")),
        ("draw_time", json!(1796205999)),
        ("conditions", json!([{"type":3},{"type":6},{"type":8}])),
        ("conditions", json!([{"type":3}])),
    ] {
        let mut changed = info.clone();
        changed[field] = other;
        assert!(!eligible(&changed));
    }
    assert!(valid_join(
        br#"{"status_code":0,"extra":{"now":1796205999000}}"#
    ));
    for bad in [
        br#"{"status_code":4,"extra":{"now":1}}"#.as_slice(),
        br#"{"status_code":0,"extra":{"now":0}}"#,
        br#"{"extra":{"now":1}}"#,
    ] {
        assert!(!valid_join(bad));
    }
}

#[test]
fn classifies_the_same_free_and_fans_club_conditions_as_the_original() {
    for (conditions, expected) in [
        (json!([null,{"type":6},{"type":3},{"type":6}]), Some(false)),
        (json!([{"type":3}]), Some(true)),
        (json!([{"type":7}]), Some(true)),
        (json!([{"type":8},{"type":6},{"type":3}]), Some(true)),
        (json!([{"type":8},{"type":9}]), None),
        (json!([null]), None),
        (Value::Null, None),
    ] {
        assert_eq!(
            fans_club_conditions(&json!({"conditions":conditions})),
            expected
        );
    }
}

#[test]
fn prefers_a_loss_first_and_waits_for_the_item_before_reading_a_diamond_prize() {
    let panel = |won, lost, diamonds| LotteryDraw {
        current: true,
        joined: true,
        won,
        lost,
        item: None,
        diamonds,
    };
    let mut draw = PanelReceipt::default();
    draw.observe(panel(true, true, None), 0, 20_000);
    assert!(draw.result.is_none());
    draw.observe(panel(true, false, Some(37)), 2999, 20_000);
    assert!(draw.result.is_none());
    draw.observe(panel(true, false, Some(37)), 3000, 20_000);
    assert!(draw.result.is_none());
    draw.observe(panel(true, false, Some(37)), 6000, 20_000);
    assert_eq!(
        draw.result,
        Some(("won", json!({"kind":"diamond","quantity":37}), 11000))
    );

    let mut draw = PanelReceipt::default();
    draw.observe(panel(false, true, None), 1000, 20_000);
    assert_eq!(draw.result, Some(("lost", Value::Null, 6000)));
}

#[test]
fn decodes_exact_lottery_ids_and_never_interprets_missing_or_early_results_as_a_loss() {
    let room = room();
    let raw = r#"{"status_code":0,"extra":{"now":1796206000001},"data":{
        "lottery_info":{"lottery_id":99007199254740993001,"room_id":456,"draw_time":1796206000,
        "real_draw_time":1796206000,"prize_info":{"name":"  测试奖品  "}},
        "user_lucky_info":{"prize_type":1,"grant_count":"37"}
    }}"#
    .as_bytes();
    let won = decode_draw(raw, &room).unwrap();
    assert_eq!(won.status, "won");
    assert_eq!(won.prize, Some(json!({"kind":"diamond","quantity":37})));
    let mut value: Value = serde_json::from_slice(raw).unwrap();
    value["data"]["user_lucky_info"]["prize_type"] = json!(2);
    assert_eq!(
        decode_draw(&serde_json::to_vec(&value).unwrap(), &room)
            .unwrap()
            .prize,
        Some(json!({"kind":"item","name":"测试奖品","quantity":37}))
    );
    value["data"]["user_lucky_info"] = Value::Null;
    assert_eq!(
        decode_draw(&serde_json::to_vec(&value).unwrap(), &room)
            .unwrap()
            .status,
        "lost"
    );
    let mut early = value.clone();
    early["extra"]["now"] = json!(1796205999999i64);
    assert!(decode_draw(&serde_json::to_vec(&early).unwrap(), &room).is_none());
    let mut wrong_draw = value.clone();
    wrong_draw["data"]["lottery_info"]["draw_time"] = json!(1796206100);
    assert!(decode_draw(&serde_json::to_vec(&wrong_draw).unwrap(), &room).is_none());
    let mut wrong_room = value.clone();
    wrong_room["data"]["lottery_info"]["room_id_str"] = json!("457");
    assert!(decode_draw(&serde_json::to_vec(&wrong_room).unwrap(), &room).is_none());
    value["data"]
        .as_object_mut()
        .unwrap()
        .remove("user_lucky_info");
    assert!(decode_draw(&serde_json::to_vec(&value).unwrap(), &room).is_none());
}

#[test]
fn classifies_room_lottery_state_1_to_1_with_original() {
    assert_eq!(
        classify_room_lottery_state(br#"{"status_code":0,"data":{"lottery_info":{}}}"#),
        RoomLotteryState::Active
    );
    assert_eq!(
        classify_room_lottery_state(br#"{"status_code":0,"data":{}}"#),
        RoomLotteryState::Active
    );
    assert_eq!(
        classify_room_lottery_state(
            r#"{"status_code":4033230,"data":{"prompts":"系统升级中，暂不支持"}}"#.as_bytes()
        ),
        RoomLotteryState::None {
            status_code: 4033230,
            prompts: "系统升级中，暂不支持".into(),
        }
    );
    assert_eq!(
        classify_room_lottery_state(br#"{"status_code":4001,"data":{}}"#),
        RoomLotteryState::None {
            status_code: 4001,
            prompts: String::new(),
        }
    );
    assert_eq!(
        classify_room_lottery_state(br#"not json"#),
        RoomLotteryState::Unknown
    );
    assert_eq!(
        classify_room_lottery_state(br#"{"data":{}}"#),
        RoomLotteryState::Unknown
    );
}

#[test]
fn matches_activity_info_falls_back_to_numeric_lottery_id() {
    let room = room();
    let fallback = json!({
        "lottery_id": "99007199254740993001",
        "room_id": "456",
        "draw_time": 1796206000
    });
    assert!(matches_activity_info(&fallback, &room));
}
