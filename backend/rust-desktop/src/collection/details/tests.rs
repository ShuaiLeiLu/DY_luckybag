use serde_json::json;

use super::*;

const WEB: &str = "1001";
const ROOM: &str = "90071992547409931501";
const ACTIVITY: &str = "90071992547409931502";
const END: i64 = 1_700_000_180;
const MINIMUM: i64 = 1_700_000_060;

fn entry(online_total: Value) -> RoomEntry {
    RoomEntry {
        room_id: ROOM.into(),
        online_total,
    }
}

fn lottery_row() -> Value {
    json!({
        "lottery_id_str": serde_json::from_str::<Value>(ACTIVITY).unwrap(),
        "draw_time": END, "lucky_count": 4, "candidate_num": "12", "prize_count": 10,
        "prize_info": {"name":"示例奖品","type":"2"}, "start_time": "1700000000",
        "conditions": [{"type":3},null,{"type":6}],
    })
}

fn lottery(item: &Value) -> Option<Lottery> {
    let body = json!({"status_code":0,"data":{"lottery_info":item}});
    decode_lottery(
        body.to_string().as_bytes(),
        WEB,
        &entry(json!("83")),
        None,
        MINIMUM,
    )
}

fn packet(id: Value, title: &str, business_type: Value, extra: Value) -> Value {
    json!({
        "box_id_str": id, "send_time": "1700000000123", "delay_time": 180, "diamond_count": 108,
        "title": title, "business_type": business_type, "biz_extra": extra.to_string(),
    })
}

fn normal_packet(id: Value) -> Value {
    packet(
        id,
        "钻石红包",
        json!(2),
        json!({"tags":["first","second","13份","27份"]}),
    )
}

fn packets(rows: &[Value]) -> Vec<RedBag> {
    let body = json!({"status_code":0,"data":rows});
    decode_red_bags(
        body.to_string().as_bytes(),
        WEB,
        &entry(json!("83")),
        None,
        MINIMUM,
    )
}

#[test]
fn only_one_successful_room_can_supply_identity_and_matching_feed_can_supply_viewer_count() {
    let body =
        r#"{"status_code":0,"data":{"data":[{"id_str":90071992547409931501,"user_count":"83"}]}}"#;
    let room = decode_room_entry(body.as_bytes()).unwrap();
    assert_eq!(room.room_id, ROOM);
    assert_eq!(room.viewer_count(Some(&entry(json!("91")))), Some(83));
    let empty = entry(Value::Null);
    assert_eq!(empty.viewer_count(Some(&entry(json!("91")))), Some(91));
    assert_eq!(
        empty.viewer_count(Some(&RoomEntry {
            room_id: "4".into(),
            online_total: json!(91)
        })),
        None
    );
    assert_eq!(
        entry(json!(0)).viewer_count(Some(&entry(json!(91)))),
        Some(0)
    );

    for invalid in [
        r#"{"status_code":1,"data":{"data":[{"id_str":"1"}]}}"#,
        r#"{"data":{"data":[{"id_str":"1"}]}}"#,
        r#"{"status_code":"0","data":{"data":[{"id_str":"1"}]}}"#,
        r#"{"status_code":0,"data":{"data":[{"id_str":0}]}}"#,
        r#"{"status_code":0,"data":{"data":[{"id_str":"not a room"}]}}"#,
        r#"{"status_code":0,"data":{"data":[{"id_str":"1"},{"id_str":"1"}]}}"#,
        r#"{"status_code":0,"data":{"data":[]}}"#,
    ] {
        assert!(decode_room_entry(invalid.as_bytes()).is_none(), "{invalid}");
    }
    assert_eq!(numeric_id(&json!("0042")), Some("0042"));
    assert_eq!(numeric_id(&json!("0")), Some("0"));
    assert_eq!(numeric_id(&json!(1.5)), None);
    assert!(
        entry(json!("9223372036854775808"))
            .viewer_count(None)
            .is_none()
    );
}

#[test]
fn lottery_payload_keeps_original_metrics_subtype_and_precise_conditions() {
    let body = r#"{"status_code":0,"data":{"lottery_info":{
        "lottery_id_str": 90071992547409931502, "draw_time":"1700000180","lucky_count":4,
        "candidate_num":"12","prize_count":10,"start_time":"1700000000",
        "prize_info":{"name":"示例奖品","type":"2"},"conditions":[ {"type":3}, null, {"type":6} ]
    }}}"#;
    let record = decode_lottery(
        body.as_bytes(),
        WEB,
        &entry(Value::Null),
        Some(&entry(json!(83))),
        MINIMUM,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(record).unwrap(),
        json!({
            "lotteryId":ACTIVITY,"webRid":WEB,"roomId":ROOM,"endTime":END,"luckyCount":4,
            "onlineTotal":83,"type":3,"joinTotal":12,"prizeCount":10,"average":3,
            "lotteryName":"示例奖品","lotteryType":2,"startTime":1700000000,
            "conditions":"[ {\"type\":3}, null, {\"type\":6} ]",
        })
    );
    let mut row = lottery_row();
    row["conditions"] = json!([{"type":8}, {"type":6}]);
    row["prize_info"] = json!({"name":" ","type":-1});
    row["start_time"] = json!(-1);
    let record = lottery(&row).unwrap();
    assert_eq!(record.kind, 8);
    assert_eq!(
        (
            record.lottery_name.as_str(),
            record.prize_type,
            record.start_time
        ),
        ("未知奖品", 1, None)
    );
}

#[test]
fn lottery_distinguishes_zero_missing_and_unparseable_values_and_rejects_invalid_ids() {
    let mut row = lottery_row();
    row["prize_count"] = json!(21);
    row.as_object_mut().unwrap().remove("lucky_count");
    assert_eq!(lottery(&row).unwrap().average, Some(0));
    for copies in [Value::Null, json!(""), json!(false), json!(0), json!("0")] {
        row["lucky_count"] = copies;
        let record = lottery(&row).unwrap();
        assert_eq!((record.lucky_count, record.average), (0, None));
    }
    row["prize_count"] = json!(0);
    assert_eq!(lottery(&row).unwrap().average, Some(0));
    row["prize_count"] = json!("invalid");
    row["candidate_num"] = json!(-1);
    let record = lottery(&row).unwrap();
    assert_eq!(
        (record.prize_count, record.join_total, record.average),
        (None, None, None)
    );
    for invalid in [
        json!("not a number"),
        json!(true),
        json!(1.5),
        json!("9223372036854775808"),
    ] {
        row["lucky_count"] = invalid;
        assert!(lottery(&row).is_none());
    }
    let row = lottery_row();
    for (field, value) in [
        ("lottery_id_str", json!(" bad")),
        ("lottery_id_str", json!("bad\0id")),
        ("lottery_id_str", json!(0)),
        ("lottery_id_str", json!("长".repeat(121))),
        ("draw_time", json!(MINIMUM - 1)),
        ("conditions", json!([])),
        ("conditions", json!([null])),
        ("conditions", json!([{"type":5}])),
        ("conditions", json!([{"type":"3"}])),
    ] {
        let mut invalid = row.clone();
        invalid[field] = value;
        assert!(lottery(&invalid).is_none(), "{invalid}");
    }
    let mut boundary = row;
    boundary["draw_time"] = json!(MINIMUM);
    boundary["lottery_id_str"] = json!("legacy-activity");
    assert_eq!(lottery(&boundary).unwrap().id, "legacy-activity");

    let mut fallback = lottery_row();
    fallback.as_object_mut().unwrap().remove("lottery_id_str");
    fallback["lottery_id"] = json!("888000111222");
    assert_eq!(lottery(&fallback).unwrap().id, "888000111222");

    let raw_empty = RawValue::from_string("{}".into()).unwrap();
    assert_eq!(diagnose_lottery_drop(&raw_empty, MINIMUM), "empty_data");
    let raw_expired = RawValue::from_string(
        json!({"lottery_info": {"lottery_id_str": "1", "draw_time": MINIMUM - 1, "conditions": [{"type": 3}]}}).to_string(),
    )
    .unwrap();
    assert_eq!(
        diagnose_lottery_drop(&raw_expired, MINIMUM),
        "expired_or_under_60s"
    );
    let raw_cond = RawValue::from_string(
        json!({"lottery_info": {"lottery_id_str": "1", "draw_time": END, "conditions": [{"type": 99}]}}).to_string(),
    )
    .unwrap();
    assert_eq!(
        diagnose_lottery_drop(&raw_cond, MINIMUM),
        "unsupported_conditions"
    );
}

#[test]
fn red_packets_keep_exact_identity_expiry_both_tag_columns_and_the_first_valid_duplicate() {
    let exact: Value = serde_json::from_str(ACTIVITY).unwrap();
    let mut invalid = normal_packet(exact.clone());
    invalid["diamond_count"] = json!(-1);
    let head = normal_packet(exact);
    let mut duplicate = normal_packet(json!(ACTIVITY));
    duplicate["diamond_count"] = json!(99);
    let gift = packet(
        json!("2400"),
        "礼物红包",
        json!(["3"]),
        json!({"box_tab_type":[[2]],
        "tags":["first","second","13份","27份"]}),
    );
    let activities = Activities {
        red_bags: packets(&[invalid, head, duplicate, gift]),
        ..Activities::default()
    };
    assert_eq!(activities.count(), 2);
    assert!(!activities.is_empty());
    assert!(Activities::default().is_empty());
    let payload = serde_json::to_value(&activities).unwrap();
    assert!(payload.get("lotteryList").is_none());
    assert_eq!(
        payload["redBagList"][0],
        json!({
            "redBagId":ACTIVITY,"webRid":WEB,"roomId":ROOM,"startTime":1700000000,"endTime":END,
            "type":1,"redBagSubType":"common_diamond","onlineTotal":83,"prizeCount":108,
            "copiesCount":13,"averageDiamond":8,
        })
    );
    assert_eq!(payload["redBagList"][1]["redBagSubType"], "fansclub_gift");
    assert_eq!(payload["redBagList"][1]["copiesCount"], 27);
    assert_eq!(payload["redBagList"][1]["averageDiamond"], 4);
}

#[test]
fn red_packet_ignores_expired_or_invalid_rows_but_discards_malformed_metadata_as_a_batch() {
    let mut old = normal_packet(json!("1018"));
    old["delay_time"] = json!(59);
    let mut overflow = normal_packet(json!("1017"));
    overflow["delay_time"] = json!(i64::MAX);
    let mut boundary = normal_packet(json!("1016"));
    boundary["send_time"] = json!(MINIMUM * 1000 + 19);
    boundary["delay_time"] = json!(0);
    let mut malformed_count = normal_packet(json!("1015"));
    malformed_count["diamond_count"] = json!(1.75);
    let mut negative_delay = normal_packet(json!("1014"));
    negative_delay["send_time"] = json!((MINIMUM + 3) * 1000);
    negative_delay["delay_time"] = json!(-3);
    let records = packets(&[old, overflow, boundary, malformed_count, negative_delay]);
    assert_eq!(
        records
            .iter()
            .map(|packet| packet.id.as_str())
            .collect::<Vec<_>>(),
        ["1016", "1014"]
    );
    assert!(records.iter().all(|packet| packet.end_time == MINIMUM));

    for malformed in [
        Value::Null,
        json!({"biz_extra":"null"}),
        json!({"title":"其他","biz_extra":"{"}),
        json!({"title":"钻石红包","biz_extra":{}}),
        packet(json!("1020"), "钻石红包", json!(2), json!({})),
        packet(json!("1019"), "钻石红包", json!(2), json!({"tags":null})),
    ] {
        assert!(
            packets(&[
                normal_packet(json!("1019")),
                malformed,
                normal_packet(json!("1021"))
            ])
            .is_empty()
        );
    }
    let unknown = packet(
        json!("1020"),
        "钻石红包",
        json!(2),
        json!({"box_tab_type":77}),
    );
    let empty_tags = packet(json!("1021"), "钻石红包", json!(2), json!({"tags":[]}));
    let records = packets(&[normal_packet(json!("1019")), unknown, empty_tags]);
    assert_eq!(records.len(), 2);
    assert_eq!(
        (records[1].copies_count, records[1].average_diamond),
        (None, None)
    );
}

#[test]
fn red_packet_tag_counts_follow_decimal_scientific_and_hexadecimal_forms() {
    for (tag, amount, average) in [
        (json!([13]), Some(13), Some(8.0)),
        (json!([["13份"]]), Some(13), Some(8.0)),
        (json!(2.5), Some(2), Some(54.0)),
        (json!(1e21), Some(1), Some(108.0)),
        (json!(0.0000007), Some(7), Some(15.0)),
        (json!(1000000), Some(1_000_000), Some(0.0)),
        (json!("\u{feff}+0xa份"), Some(10), Some(11.0)),
        (json!("0份"), Some(0), None),
        (Value::Null, None, None),
        (json!("-13份"), None, None),
        (json!("9007199254740992份"), None, None),
    ] {
        let row = packet(
            json!(ACTIVITY),
            "钻石红包",
            json!(2),
            json!({"tags":["a","b",tag]}),
        );
        let records = packets(&[row]);
        assert_eq!(
            (records[0].copies_count, records[0].average_diamond),
            (amount, average),
            "{tag}"
        );
    }
    for (title, tab, subtype) in [
        ("钻石红包", json!(""), "common_diamond"),
        ("钻石红包", json!([[" 0x7 "]]), "like_diamond"),
        ("钻石红包", json!("9.0"), "heart_diamond"),
        ("礼物红包", Value::Null, "common_gift"),
        ("礼物红包", json!(true), "popular_gift"),
        ("礼物红包", json!([2]), "fansclub_gift"),
    ] {
        let row = packet(
            json!(ACTIVITY),
            title,
            json!(2),
            json!({"box_tab_type":tab,"tags":[]}),
        );
        assert_eq!(packets(&[row])[0].sub_type, subtype);
    }
    for (business_type, expected) in [
        (json!(0), None),
        (json!(1), None),
        (json!(2), Some(2)),
        (json!(3), Some(3)),
    ] {
        let row = packet(
            json!(ACTIVITY),
            "钻石红包",
            business_type.clone(),
            json!({"tags":["a","b","2份","3份"]}),
        );
        assert_eq!(packets(&[row])[0].copies_count, expected, "{business_type}");
    }
    let idx_row = packet(
        json!(ACTIVITY),
        "钻石红包",
        json!(1),
        json!({"tags":["5份","12份","2份","3份"]}),
    );
    let idx_records = packets(&[idx_row]);
    assert_eq!(
        (idx_records[0].copies_count, idx_records[0].average_diamond),
        (Some(12), Some(9.0))
    );
    for (business_type, tags, expected_copies, expected_avg) in [
        (
            json!(775),
            json!({"775": "616", "2": "20"}),
            Some(616),
            Some(3.0),
        ),
        (json!(775), json!({"775": 616}), Some(616), Some(3.0)),
        (json!("775"), json!({"775": "616"}), Some(616), Some(3.0)),
        (json!(775), json!({"776": "616"}), None, None),
    ] {
        let mut live_row = packet(
            json!(ACTIVITY),
            "钻石红包",
            business_type.clone(),
            json!({"tags": tags}),
        );
        live_row["diamond_count"] = json!(1999);
        let decoded = packets(&[live_row]);
        assert_eq!(
            (decoded[0].copies_count, decoded[0].average_diamond),
            (expected_copies, expected_avg),
            "{business_type}"
        );
    }
    for unsupported in [json!("02"), json!([2, 3]), Value::Null] {
        let row = packet(
            json!(ACTIVITY),
            "钻石红包",
            unsupported,
            json!({"tags":["a","b","2份","3份"]}),
        );
        assert_eq!(packets(&[row])[0].copies_count, None);
    }
    let mut large = packet(
        json!(ACTIVITY),
        "钻石红包",
        json!(2),
        json!({"tags":["a","b","1份"]}),
    );
    large["diamond_count"] = json!(i64::MAX);
    let payload = serde_json::to_value(&packets(&[large])[0]).unwrap();
    let encoded_average = payload["averageDiamond"].as_number().unwrap();
    assert_eq!(encoded_average.as_f64(), Some(i64::MAX as f64));
    assert!(
        encoded_average
            .as_u64()
            .is_some_and(|amount| amount > i64::MAX as u64)
    );
}
