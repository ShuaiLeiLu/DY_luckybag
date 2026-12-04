use serde_json::{Value, json};

use super::*;

const ACTIVITY: &str = "90071992547409931509";
const END_TIME: i64 = 1_700_000_180;
const SINCE: i64 = 1_700_000_060;

fn packet(id: Value, title: &str, tab: Value) -> Value {
    json!({
        "box_id_str":id,"box_id":2400,"title":title,"send_time":"1700000000123","delay_time":180,
        "diamond_count":108,"biz_extra":json!({"box_tab_type":tab,"tags":[]}).to_string()
    })
}

fn detail(rows: &[Value]) -> Detail {
    let body = json!({"status_code":0,"data":rows});
    decode_detail(body.to_string().as_bytes(), ACTIVITY, END_TIME, SINCE)
}

#[test]
fn red_bag_detail_requires_the_exact_id_time_and_one_active_packet() {
    let exact: Value = serde_json::from_str(ACTIVITY).unwrap();
    let target = packet(exact, "钻石红包", Value::Null);
    assert_eq!(
        detail(std::slice::from_ref(&target)),
        Detail::Matched(Some("common_diamond"))
    );
    assert_eq!(
        detail(&[target.clone(), target.clone()]),
        Detail::Matched(Some("common_diamond"))
    );
    let mut earlier = packet(json!("1234"), "钻石红包", Value::Null);
    earlier["delay_time"] = json!(15);
    assert_eq!(
        detail(&[earlier, target.clone()]),
        Detail::Matched(Some("common_diamond"))
    );

    let active = packet(json!("1234"), "礼物红包", json!([[2]]));
    assert_eq!(
        detail(&[target.clone(), active.clone()]),
        Detail::Matched(Some("common_diamond"))
    );
    assert_eq!(
        detail(&[active, target.clone()]),
        Detail::Matched(Some("common_diamond"))
    );
    let mut other_time = target.clone();
    other_time["delay_time"] = json!(181);
    assert_eq!(detail(&[other_time]), Detail::Unknown);

    let mut malformed = target;
    for invalid in [
        json!(0),
        json!(true),
        json!(1.5),
        Value::Null,
        json!([ACTIVITY]),
    ] {
        malformed["box_id_str"] = invalid;
        assert_eq!(detail(std::slice::from_ref(&malformed)), Detail::Unknown);
    }
    malformed["box_id_str"] = json!(ACTIVITY);
    malformed["diamond_count"] = json!("9223372036854775808");
    assert_eq!(detail(&[malformed]), Detail::Unknown);

    assert_eq!(detail(&[]), Detail::Empty);
    assert_eq!(
        decode_detail(
            br#"{"status_code":0,"data":null}"#,
            ACTIVITY,
            END_TIME,
            SINCE
        ),
        Detail::Unknown
    );
    assert_eq!(
        decode_detail(br#"{"status_code":1,"data":[]}"#, ACTIVITY, END_TIME, SINCE),
        Detail::Unknown
    );
}

#[test]
fn red_bag_detail_preserves_original_gift_and_diamond_subtypes() {
    for (title, tab, expected) in [
        ("钻石红包", json!(""), "common_diamond"),
        ("钻石红包", json!(["\u{feff}0x7 "]), "like_diamond"),
        ("钻石红包", json!([[9]]), "heart_diamond"),
        ("礼物红包", Value::Null, "common_gift"),
        ("礼物红包", json!(true), "popular_gift"),
        ("礼物红包", json!("2.0"), "fansclub_gift"),
    ] {
        let row = packet(json!(ACTIVITY), title, tab);
        assert_eq!(detail(&[row]), Detail::Matched(Some(expected)));
    }
    let bad = packet(json!(ACTIVITY), "礼物红包", json!([true]));
    assert_eq!(detail(&[bad]), Detail::Matched(None));
    let conflicting = [
        packet(json!(ACTIVITY), "钻石红包", json!(7)),
        packet(json!(ACTIVITY), "钻石红包", json!(9)),
    ];
    assert_eq!(detail(&conflicting), Detail::Matched(None));
}

#[test]
fn red_bag_panel_distinguishes_completed_conditions_from_required_actions() {
    for (condition, expected) in [
        ("已完成点赞本小时已送人气票", None),
        ("点赞0次抢红包今日已送过灯牌", None),
        (
            "本小时已送人气票送人气票花费1钻",
            Some(PanelError::CostUnconfirmed),
        ),
        ("今日已送过灯牌送灯牌", Some(PanelError::CostUnconfirmed)),
        (
            "本小时已送人气票点赞4次抢红包",
            Some(PanelError::LikesPending),
        ),
        ("点赞0001次抢红包", Some(PanelError::LikesPending)),
        ("红包已过期", Some(PanelError::Expired)),
        ("团粉红包", Some(PanelError::TypeUnconfirmed)),
        (
            "消耗9223372036854775808钻",
            Some(PanelError::CostUnconfirmed),
        ),
    ] {
        let got = participation(
            &["红包100", "共2份", "30秒", condition],
            "like_diamond",
            Some(30.0),
        );
        if let Some(error) = expected {
            assert_eq!(got, Err(error), "{condition}");
        } else {
            assert_eq!(
                got,
                Ok(Participation {
                    subtype: "common_diamond",
                    spend_diamonds: 0,
                    prize_count: 100,
                    copies_count: 2,
                }),
                "{condition}"
            );
        }
    }
    assert_eq!(
        participation(&["红包价值108共18份1分2秒"], "common_gift", Some(61.0)),
        Err(PanelError::TooEarly),
    );
    assert_eq!(PanelError::Expired.message(), "红包面板显示活动已过期");
    assert_eq!(
        participation(
            &[
                "【红包100】的红包价值108共18份",
                "【红包100】的红包价值108共18份"
            ],
            "common_diamond",
            None
        ),
        Ok(Participation {
            subtype: "common_gift",
            spend_diamonds: 0,
            prize_count: 108,
            copies_count: 18
        }),
    );
    assert_eq!(
        participation(&["红包9223372036854775808共1份"], "common_diamond", None),
        Err(PanelError::CostUnconfirmed),
    );
}

#[test]
fn red_bag_paid_actions_require_the_original_exact_one_diamond_quote() {
    for (subtype, text, count, copies) in [
        ("heart_diamond", "红包100共2份送小心心花费1钻", 100, 2),
        (
            "popular_gift",
            "人气红包价值120共6份送人气票消耗 1 钻石",
            120,
            0,
        ),
        ("fansclub_gift", "团粉红包价值80共5份送灯牌花费1钻", 80, 0),
    ] {
        assert_eq!(
            participation(&[text], subtype, None),
            Ok(Participation {
                subtype,
                spend_diamonds: 1,
                prize_count: count,
                copies_count: copies,
            }),
            "{text}"
        );
    }
    assert_eq!(
        participation(
            &["团粉红包价值80共5份今日已送过灯牌"],
            "fansclub_gift",
            None
        )
        .unwrap()
        .spend_diamonds,
        0,
    );
    for text in [
        "红包100送小心心",
        "红包100送小心心花费01钻",
        "红包100送小心心花费10钻",
        "红包100送小心心花费1钻消耗2钻",
        "红包100送小心心花费1钻本小时已送人气票",
    ] {
        assert_eq!(
            participation(&[text], "heart_diamond", None),
            Err(PanelError::CostUnconfirmed),
            "{text}"
        );
    }
    for (text, gift, expected) in [
        (
            "送出 1 个小心心\n需要支付 1 钻， 确定支付吗？",
            "送小心心",
            true,
        ),
        ("送出1个人气票需要支付1钻,确定支付吗?", "送人气票", true),
        ("送小心心花费1钻", "送小心心", true),
        ("送灯牌消耗 1 钻", "送灯牌", true),
        ("送出1个灯牌需要支付1钻,确定支付吗?", "送灯牌", false),
        (
            "送出1个小心心需要支付1钻,确定支付吗? 消耗10钻",
            "送小心心",
            false,
        ),
        ("送出1个人气票需要支付1钻,确定支付吗?", "送小心心", false),
        ("送出1个小心心需要支付2钻,确定支付吗?", "送小心心", false),
        ("送小心心花费1钻红包已过期", "送小心心", false),
    ] {
        assert_eq!(gift_confirmation_matches(text, gift), expected, "{text}");
    }
}

#[test]
fn red_bag_draw_delay_matches_the_original_visible_countdown() {
    for (clock, expected) in [
        ("00:00", 5.0),
        ("00:04", 9.0),
        ("01:10", 75.0),
        ("1:07", 72.0),
        ("2分5秒", 130.0),
        ("8秒", 13.0),
        (" 9 ", 14.0),
        ("倒计时 00:09", 14.0),
        ("开奖 9", 5.0),
        ("0:4", 5.0),
        ("00:90", 95.0),
        ("00:04.3", 9.0),
        ("5 秒", 10.0),
        ("1分 5秒", 70.0),
        ("2分", 5.0),
        ("1:02:03", 67.0),
        ("-8秒", 13.0),
        ("2分\u{a0}5\u{3000}秒", 130.0),
    ] {
        assert_eq!(draw_delay_seconds(clock), expected, "{clock}");
    }
}

#[test]
fn red_bag_draw_recognizes_only_a_terminal_receipt_from_the_panel() {
    for (text, qty) in [
        ("7钻已放入账户", 7),
        ("恭喜中奖 23 钻\t已放入帐户", 23),
        ("恭喜中奖\u{a0}22\u{a0}钻\u{3000}已放入账户", 22),
        ("获得\t12\t钻石", 12),
        ("恭喜中奖获得7钻已放入账户", 7),
        ("钻石红包恭喜中奖获得8钻7钻已放入账户直播间红包", 7),
        ("7钻已放入账户获得8钻", 7),
        ("恭喜中奖 获得 7 钻石 7 钻 已放入帐户", 7),
        ("已抢到2个钻石奖励已放入礼物背包", 2),
        ("钻石红包恭喜中奖获得7钻", 7),
        ("恭喜中奖获得7钻直播间红包", 7),
    ] {
        assert_eq!(
            decode_draw(&[text]),
            Some(Draw {
                status: "won",
                prize: Some(json!({"kind":"diamond","quantity":qty})),
            }),
            "{text}"
        );
    }
    let gifts = [
        ("已抢到2个小心心奖励已放入礼物背包", 2),
        ("恭喜中奖\u{3000}已抢到2个小心心奖励已放入礼物背包", 2),
        (
            "礼物红包恭喜中奖已抢到2个小心心奖励已放入礼物背包查看礼物",
            2,
        ),
        ("已抢到小心心奖励已放入礼物背包", 1),
    ];
    for (text, qty) in gifts {
        assert_eq!(
            decode_draw(&[text]),
            Some(Draw {
                status: "won",
                prize: Some(json!({"kind":"gift","name":"小心心","quantity":qty})),
            }),
            "{text}"
        );
    }
    assert_eq!(
        decode_draw(&[
            " 钻石红包 ",
            " 感谢参与 ",
            "未中奖",
            "钻石红包感谢参与未中奖"
        ]),
        Some(Draw {
            status: "lost",
            prize: None
        }),
    );
    for text in [
        "7钻",
        "预计7钻已放入账户",
        "0钻已放入账户",
        "1000000001钻已放入账户",
        "7钻已放入账户9钻已放入账户",
        "钻石红包预计7钻已放入账户",
        "礼物红包已抢到2个小心心奖励已放入礼物背包已抢到3个玫瑰奖励已放入礼物背包查看礼物",
        "已抢到0个小心心奖励已放入礼物背包",
        "已抢到小\0心心奖励已放入礼物背包",
    ] {
        assert_eq!(decode_draw(&[text]), None, "{text}");
    }
}
