use serde_json::json;

use super::*;

#[test]
fn combined_wallet_preserves_original_balance_shapes_and_exact_integer() {
    for (body, expected) in [
        (
            r#"{"status_code":0,"data":{"diamond":9007199254740993}}"#,
            Some("9007199254740993"),
        ),
        (r#"{"status_code":"0","data":{"diamond":81}}"#, Some("81")),
        (
            r#"{"status_code":false,"data":{"diamond":2.75}}"#,
            Some("2.75"),
        ),
        (
            r#"{"status_code":0,"data":{"diamond":"2.75"}}"#,
            Some("2.75"),
        ),
        (r#"{"status_code":0,"data":{"diamond":" 81 "}}"#, Some("81")),
        (r#"{"status_code":0,"data":{"diamond":-3}}"#, Some("-3")),
        (r#"{"status_code":0,"data":{"diamond":true}}"#, Some("1")),
        (r#"{"status_code":0,"data":{"diamond":[81]}}"#, Some("81")),
        (
            r#"{"status_code":0,"data":{"diamond":[" 2.50 "]}}"#,
            Some("2.50"),
        ),
        (r#"{"status_code":0,"data":{"diamond":[true]}}"#, Some("0")),
        (
            r#"{"status_code":0,"data":{"diamond":["bad",1]}}"#,
            Some("0"),
        ),
        (r#"{"status_code":0,"data":{"diamond":"x"}}"#, Some("0")),
        (r#"{"status_code":0,"data":{"diamond":null}}"#, Some("0")),
        (r#"{"status_code":0,"data":{}}"#, Some("0")),
        (r#"{"status_code":0,"data":null}"#, Some("0")),
        (r#"{"status_code":0,"data":[]}"#, None),
        (r#"[0,{"diamond":7}]"#, None),
        (r#"{"status_code":0.0,"data":{"diamond":7}}"#, None),
        (r#"{"status_code":" 0 ","data":{"diamond":7}}"#, None),
        (r#"{"status_code":true,"data":{}}"#, None),
        (r#"{"status_code":10001,"data":{}}"#, None),
        (r#"{"data":{}}"#, None),
    ] {
        assert_eq!(
            wallet_balance(body.as_bytes()).as_deref(),
            expected,
            "{body}"
        );
    }
}

#[test]
fn inventory_preserves_exact_ids_order_and_expiration_boundaries() {
    let body = br#"{"status_code":0,"data":{"prop_lists":[
        {"name":"  first  ","count":2,"prop_id":24,"prop_def_id":90071992547409931,
         "next_expire":1900000000,"gift":{"id":90071992547409932,"diamond_count":7}},
        {"name":"expiry-boundary","count":3,"next_expire":"1800000000"},
        {"name":"invalid-expiry","count":1,"next_expire":-1},
        {"name":"out-of-stock","count":0},
        {"name":"malformed-quantity","count":"NaN"},
        {"count":"4","next_expire":0,"gift":{"name":"second","diamond_count":"0"}},
        {"count":1.5,"description":"third","gift":{"price":99}},
        {"count":1},
        {"name":"duplicate","count":true,"prop_id":"0","prop_def_id":"90071992547409931","gift":{"id":"199"}},
        {"name":"duplicate","count":2,"prop_id":0,"prop_def_id":"90071992547409931","gift":{"id":"199"}}
    ]}}"#;
    let gifts = inventory(body, 1_800_000_000).unwrap();
    let value = serde_json::to_value(gifts).unwrap();
    let gifts = value.as_array().unwrap();
    assert_eq!(gifts.len(), 6);
    assert_eq!(
        gifts
            .iter()
            .map(|row| row["key"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "24",
            "second-5",
            "third-6",
            "未知道具-7",
            "0",
            "90071992547409931"
        ]
    );
    assert_eq!(gifts[0]["name"], "first");
    assert_eq!(gifts[0]["propDefId"], "90071992547409931");
    assert_eq!(gifts[0]["giftId"], "90071992547409932");
    assert_eq!(gifts[0]["diamondCount"], "7");
    assert_eq!(gifts[0]["nextExpire"].as_f64(), Some(1_900_000_000.0));
    assert_eq!(gifts[1]["diamondCount"], "0");
    assert!(gifts[1].get("nextExpire").is_none());
    assert_eq!(gifts[2]["count"], "1.5");
    assert!(gifts[2].get("diamondCount").is_none());
    assert_eq!(gifts[4]["count"], "1");
}

#[test]
fn inventory_resolves_original_list_precedence_and_invalid_envelopes() {
    let item = |id| format!(r#"[{{"prop_id":{id},"name":"gift","count":1}}]"#);
    let (plural, singular, root) = (item(24), item(25), item(26));
    for (fields, key) in [
        (
            format!(
                r#""data":{{"prop_lists":{plural},"prop_list":{singular}}},"prop_lists":{root}"#
            ),
            Some("24"),
        ),
        (
            format!(r#""data":{{"prop_lists":null,"prop_list":{singular}}},"prop_lists":{root}"#),
            Some("25"),
        ),
        (format!(r#""prop_lists":{root}"#), Some("26")),
        (format!(r#""prop_list":{root}"#), None),
        (
            format!(r#""data":{{"prop_lists":[],"prop_list":{singular}}},"prop_lists":{root}"#),
            None,
        ),
        (
            format!(
                r#""data":{{"prop_lists":{{"bad":true}},"prop_list":{singular}}},"prop_lists":{root}"#
            ),
            None,
        ),
        (format!(r#""prop_lists":"bad","prop_list":{root}"#), None),
    ] {
        let body = format!(r#"{{"status_code":0,{fields}}}"#);
        let gifts = inventory(body.as_bytes(), 1_800_000_000).unwrap();
        assert_eq!(gifts.first().map(|gift| gift.key.as_str()), key, "{body}");
    }
    for body in [
        r#"{"status_code":1,"prop_lists":[]}"#,
        r#"{"status_code":"0","prop_lists":[]}"#,
        r#"{"status_code":0,"data":false}"#,
        r#"{"status_code":0,"data":[[]]}"#,
        r#"[0,[]]"#,
        r#"{"prop_lists":[]}"#,
        "<html></html>",
    ] {
        assert!(
            inventory(body.as_bytes(), 1_800_000_000).is_none(),
            "{body}"
        );
    }
}

#[test]
fn clearing_uses_original_diamond_price_identity_and_image_priority() {
    let body = br#"{"data":{"prop_lists":[
        {"name":"","count":2,"prop_def_id":"90071992547409931","next_expire":42,"icon":"item-icon",
         "gift":{"name":"fallback","diamond_count":" 5.5 ","icon":"gift-icon","image_url":"gift-url",
         "image":{"url_list":["first","second"]}}},
        {"name":"given","count":0,"prop_def_id":"other","gift":{"name":"ignored","id":"90071992547409932",
         "diamond_count":0,"image_url":"gift-url","icon":"gift-icon"}},
        {"name":"unknown","count":1,"icon":"item-icon","gift":{"diamond":7,"icon":"gift-icon"}},
        {"name":"negative","count":1,"icon":"item-icon","gift":{"diamond_count":-1}},
        {"name":"bad","count":1,"gift":{"diamond_count":"abc"}},
        {"name":"none","count":1,"gift":{"diamond_count":null}},
        {"name":"number","count":1,"gift":{"diamond_count":5}},
        {"name":"empty-photo","gift":{"image_url":"ignored","image":{"url_list":[null]}}}
    ]}}"#;
    let gifts = clear_gifts(body).unwrap();
    assert_eq!(
        gifts
            .iter()
            .map(|gift| gift.image_url.as_str())
            .collect::<Vec<_>>(),
        [
            "first",
            "gift-url",
            "gift-icon",
            "item-icon",
            "",
            "",
            "",
            ""
        ],
    );
    assert_eq!(gifts[0].name, "fallback");
    assert_eq!(gifts[0].gift_id, "90071992547409931");
    assert_eq!(gifts[0].qty, 2);
    assert_eq!(gifts[0].next_expire, 42);
    assert_eq!(gifts[1].gift_id, "90071992547409932");
    assert_eq!(gifts[1].name, "given");
    assert_eq!(gifts[1].qty, 0);
    assert_eq!(
        gifts
            .iter()
            .map(|gift| (gift.diamond_count, gift.diamond_source))
            .collect::<Vec<_>>(),
        [
            (5.5, "api"),
            (0.0, "unknown"),
            (0.0, "unknown"),
            (0.0, "unknown"),
            (0.0, "unknown"),
            (0.0, "unknown"),
            (5.0, "api"),
            (0.0, "unknown")
        ]
    );
    assert!(clear_gifts(b"null").unwrap().is_empty());
    assert!(clear_gifts(br#"{"data":{"prop_lists":[{"count":"2"}]}}"#).is_none());
    assert!(clear_gifts(br#"{"data":{"prop_lists":[["name",2]]}}"#).is_none());
    assert!(clear_gifts(br#"{"data":{"prop_lists":[{"gift":{"image":[["photo"]]}}]}}"#).is_none());
    assert!(clear_gifts(br#"{"data":[[]]}"#).is_none());
    assert!(clear_gifts(br#"[{"prop_lists":[]}]"#).is_none());
}

#[test]
fn consume_uses_original_stock_out_codes_and_message_precedence() {
    for (body, wanted) in [
        (
            r#"{"data":{"result":true,"msg_id":"m9"},"msg_id":"ignored"}"#,
            (true, false, "m9"),
        ),
        (
            r#"{"data":{"result":true},"msg_id":"top"}"#,
            (true, false, "top"),
        ),
        (
            r#"{"status_code":90501,"data":{"result":true}}"#,
            (true, true, ""),
        ),
        (
            r#"{"status_code":" 90501 ","data":{"result":false}}"#,
            (false, true, ""),
        ),
        (
            r#"{"status_code":90501.9,"data":{"result":false}}"#,
            (false, true, ""),
        ),
        (
            r#"{"status_code":10001,"data":{"result":false}}"#,
            (false, false, ""),
        ),
        (r#"{"data":{"result":"true"}}"#, (false, false, "")),
        (r#"{"data":[true,"forged"]}"#, (false, false, "")),
        (r#"[0,"forged",{"result":true}]"#, (false, false, "")),
        ("{", (false, false, "")),
    ] {
        let result = consume(body.as_bytes());
        assert_eq!(
            (result.confirmed, result.stock_out, result.msg_id.as_str()),
            wanted,
            "{body}",
        );
    }
}

#[test]
fn clear_totals_only_count_confirmed_receipts_and_keep_the_original_attempt_counts() {
    let gifts = clear_gifts(
        br#"{"data":{"prop_lists":[
        {"name":"decimal","count":2,"gift":{"id":"one","diamond_count":"5.5"}},
        {"name":"unknown","count":4,"gift":{"id":"two"}},
        {"name":"not-selected","count":1}
    ]}}"#,
    );
    let mut result = ClearResult::new("  测试主播 的直播间".into());
    assert!(serde_json::to_value(&result).unwrap()["apiGifts"].is_null());
    result.api_gifts = gifts;
    result.prepare_totals();
    let gifts = result.api_gifts.take().unwrap();
    let receipt = |message| ConsumeReceipt {
        confirmed: true,
        stock_out: false,
        msg_id: message,
    };
    assert!(result.record(&gifts[0], Some(receipt("d1".into())), 1000));
    assert!(result.record(&gifts[0], Some(receipt("d2".into())), 2000));
    assert!(result.record(&gifts[1], Some(receipt("u1".into())), 3000));
    assert!(!result.record(
        &gifts[1],
        Some(consume(br#"{"status_code":90501,"data":{"result":true}}"#)),
        4000
    ));
    assert!(!result.record(&gifts[1], Some(ConsumeReceipt::default()), 5000));
    assert!(!result.record(&gifts[1], None, 6000));
    result.api_gifts = Some(gifts);
    result.finish();
    let value = serde_json::to_value(result).unwrap();
    assert_eq!(value["success"], true);
    assert_eq!(value["reason"], "done");
    assert_eq!(
        value["room"],
        json!({"roomTitle":"  测试主播 的直播间","anchorName":"测试主播","source":"title"})
    );
    assert_eq!(value["clickCount"], 5);
    assert_eq!(value["clickedCount"], 2);
    assert_eq!(value["unconfirmedCount"], 2);
    assert_eq!(value["stockOutCount"], 1);
    assert_eq!(value["unknownValueCount"], 1);
    assert_eq!(value["sentDiamondTotal"].as_f64(), Some(11.0));
    assert_eq!(
        value["sentByGift"],
        json!({"decimal":2,"unknown":1,"not-selected":0})
    );
    assert_eq!(value["sentValueByGift"]["not-selected"].as_f64(), Some(0.0));
    assert_eq!(value["sentRecords"][0]["msgId"], "d1");
    assert_eq!(value["sentRecords"][0]["sentAt"], 1000);
    assert_eq!(value["sentRecords"][2]["valueSource"], "unknown");
    assert_eq!(value["sentRecords"].as_array().unwrap().len(), 3);
}
