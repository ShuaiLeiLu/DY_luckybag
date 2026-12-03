use std::sync::LazyLock;

use serde_json::{Value, json};

use crate::Fields;
use crate::numbers::{choice, js_number, truthy};

static DEFAULTS: LazyLock<Fields> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../data/legacy_task_template_defaults.json"
    ))
    .expect("bundled template defaults")
});

const ALIASES: &[(i32, &[(&str, &str)])] = &[
    (
        1,
        &[
            ("spendDiamondLimit", "smallSpendDiamondLimit"),
            ("cycleLargeSpendDiamondLimit", "cycleSmallSpendDiamondLimit"),
        ],
    ),
    (
        2,
        &[
            ("hitRate", "largeHitRate"),
            ("secondInspect", "largeSecondInspect"),
            ("smallMiniMumPackageSize", "largeMiniMumPackageSize"),
            ("smallLimitOnlineTotal", "largeLimitOnlineTotal"),
            ("smallRemainTimeSeconds", "largeRemainTimeSeconds"),
            ("smallRemainMinTimeSeconds", "largeRemainMinTimeSeconds"),
            ("smallRemainMaxTimeSeconds", "largeRemainMaxTimeSeconds"),
        ],
    ),
    (
        7,
        &[
            ("hitRate", "lasLargeHitRate"),
            ("secondInspect", "lasLargeSecondInspect"),
            ("spendDiamondLimit", "lasLargeSpendDiamondLimit"),
            ("smallLimitOnlineTotal", "lasLimitOnlineTotal"),
            ("smallRemainTimeSeconds", "lasRemainTimeSeconds"),
            ("smallRemainMinTimeSeconds", "lasRemainMinTimeSeconds"),
            ("smallRemainMaxTimeSeconds", "lasRemainMaxTimeSeconds"),
        ],
    ),
    (
        8,
        &[
            ("hitRate", "lapHitRate"),
            ("secondInspect", "lapSecondInspect"),
            ("spendDiamondLimit", "lapSpendDiamondLimit"),
            ("cycleWinStop", "lapWinStop"),
            ("smallLimitOnlineTotal", "lapLimitOnlineTotal"),
            ("smallRemainTimeSeconds", "lapRemainTimeSeconds"),
            ("smallRemainMinTimeSeconds", "lapRemainMinTimeSeconds"),
            ("smallRemainMaxTimeSeconds", "lapRemainMaxTimeSeconds"),
        ],
    ),
];

pub(crate) fn legacy_template(value: Value, standalone: bool) -> Value {
    let Value::Object(mut config) = value else {
        return value;
    };
    let mode = config
        .get("mode")
        .and_then(Value::as_object)
        .and_then(|field| field.get("value"));
    let version = numeric(config.get("taskModelVersion")).unwrap_or(f64::NAN);
    if mode.is_none() && !matches!(version, 1.0 | 2.0 | 3.0 | 4.0) {
        return Value::Object(config);
    }
    let mode_number = mode.and_then(Value::as_f64).unwrap_or_default();
    let alias = mode
        .and_then(Value::as_str)
        .and_then(|text| {
            text.parse::<i32>()
                .ok()
                .filter(|code| code.to_string() == text)
        })
        .or_else(|| (mode_number.fract() == 0.0).then_some(mode_number as i32));
    if standalone {
        let mut base = DEFAULTS.clone();
        base.append(&mut config);
        config = base;
    }
    if !matches!(version, 2.0 | 3.0 | 4.0 | 5.0) {
        if let Some((_, fields)) = ALIASES.iter().find(|(code, _)| Some(*code) == alias) {
            for &(target, source) in *fields {
                let source = value_at(&config, source);
                let copied = ["enabled", "value"].map(|member| source.get(member).cloned());
                if let Some(destination) = config.get_mut(target).and_then(Value::as_object_mut) {
                    for (member, value) in ["enabled", "value"].into_iter().zip(copied) {
                        if let Some(value) = value {
                            destination.insert(member.to_owned(), value);
                        }
                    }
                }
            }
        }
        if matches!(mode_number, 1.0 | 3.0 | 5.0 | 6.0 | 7.0)
            && let Some(average) = config
                .get_mut("averageDiamondSize")
                .and_then(Value::as_object_mut)
        {
            average.insert("enabled".into(), Value::Bool(false));
        }
    }
    let red_bag = value_at(&config, "taskType")
        .get("value")
        .and_then(Value::as_str)
        == Some("redBag")
        || mode_number == 4.0;
    config.insert(
        "taskType".into(),
        json!({"value": if red_bag { "redBag" } else { "lottery" }}),
    );
    normalize_rest(&mut config, version);
    normalize_lottery(&mut config, red_bag);
    normalize_packet(&mut config);
    normalize_wait(&mut config);
    config.insert("taskModelVersion".into(), json!(5));

    Value::Object(
        DEFAULTS
            .iter()
            .map(|(key, fallback)| {
                let value = config
                    .remove(key)
                    .filter(|value| !fallback.is_object() || value.is_object());
                let mut value = value.unwrap_or_else(|| fallback.clone());
                if let Some(label) = fallback.get("label")
                    && let Some(field) = value.as_object_mut()
                {
                    field.insert("label".into(), label.clone());
                }
                (key.clone(), value)
            })
            .collect(),
    )
}

fn value_at<'a>(config: &'a Fields, key: &str) -> &'a Value {
    config.get(key).unwrap_or(&Value::Null)
}

fn field<'a>(config: &'a Fields, key: &str) -> &'a Value {
    let value = value_at(config, key);
    if value.is_object() {
        value
    } else {
        &Value::Null
    }
}

fn take_field(config: &mut Fields, key: &str) -> Fields {
    match config.remove(key) {
        Some(Value::Object(field)) => field,
        _ => Fields::new(),
    }
}

fn choice_or<'a>(value: &'a Value, fallback: &'a str, choices: &[&str]) -> &'a str {
    choice(value)
        .as_str()
        .filter(|value| choices.contains(value))
        .unwrap_or(fallback)
}

fn numeric(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    // The legacy rest setting treats infinity as a supplied value and clamps it to zero.
    match value.as_str() {
        Some(s) if s.trim() == "Infinity" || s.trim() == "+Infinity" => Some(f64::INFINITY),
        Some(s) if s.trim() == "-Infinity" => Some(f64::NEG_INFINITY),
        _ => js_number(value),
    }
}

fn nonnegative(value: Option<f64>) -> f64 {
    value
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or_default()
}

fn numeric_value(value: f64) -> Value {
    if value.fract() == 0.0 && value >= i64::MIN as f64 && value < i64::MAX as f64 {
        json!(value as i64)
    } else {
        json!(value)
    }
}

fn normalize_rest(config: &mut Fields, version: f64) {
    let stop = field(config, "stopRest");
    let rest = stop.is_object().then(|| {
        if stop["enabled"] == false {
            0.0
        } else {
            nonnegative(numeric(stop.get("value")))
        }
    });
    for key in [
        "cycleSingleAccountDurationRest",
        "cycleParticipationCountRest",
        "cycleWinStopRest",
        "cycleNoWinCountRest",
    ] {
        let fallback = rest.unwrap_or_else(|| DEFAULTS[key]["value"].as_f64().unwrap_or_default());
        let field = field(config, key);
        if version < 4.0 || field.is_null() {
            config.insert(
                key.into(),
                json!({"enabled": true, "value": numeric_value(fallback)}),
            );
        } else {
            let mut field = take_field(config, key);
            let amount = field
                .get("value")
                .filter(|value| !value.is_null())
                .and_then(|value| numeric(Some(value)))
                .unwrap_or(fallback);
            field.insert("value".into(), numeric_value(nonnegative(Some(amount))));
            config.insert(key.into(), Value::Object(field));
        }
    }
    let current = field(config, "cycleRestType");
    let mut rest_type = if version < 4.0 || current.is_null() {
        Fields::from_iter([
            ("enabled".into(), Value::Bool(true)),
            (
                "value".into(),
                field(config, "stopRestType")["value"].clone(),
            ),
        ])
    } else {
        take_field(config, "cycleRestType")
    };
    let kind = match numeric(rest_type.get("value")) {
        Some(1.0) => 1,
        Some(3.0) => 3,
        _ => 2,
    };
    rest_type.insert("value".into(), json!(kind));
    config.insert("cycleRestType".into(), Value::Object(rest_type));

    let mut rest_template = if field(config, "cycleRestTaskTemplateId").is_null() {
        Fields::from_iter([("enabled".into(), Value::Bool(true))])
    } else {
        take_field(config, "cycleRestTaskTemplateId")
    };
    if rest_template
        .get("value")
        .is_none_or(|value| !truthy(value))
    {
        rest_template.insert("value".into(), json!(""));
    }
    config.insert(
        "cycleRestTaskTemplateId".into(),
        Value::Object(rest_template),
    );
}

fn normalize_lottery(config: &mut Fields, red_bag: bool) {
    if !truthy(value_at(config, "allowAdjustment")) {
        config.insert("allowAdjustment".into(), json!({"enabled": false}));
    }
    let order = choice(value_at(config, "selectLiveRoom"));
    let order = if js_number(order) == Some(2.0) { 2 } else { 1 };
    let enabled = field(config, "selectLiveRoom")["enabled"] != false;
    config.insert(
        "selectLiveRoom".into(),
        json!({"enabled": enabled, "value": order}),
    );
    let default_join = if field(config, "smartSelectJoinCount")["enabled"] == true {
        "smart"
    } else {
        "fixed"
    };
    let join = choice_or(
        value_at(config, "joinCountMode"),
        default_join,
        &["fixed", "smart"],
    );
    config.insert("joinCountMode".into(), json!({"value": join}));
    let limit = nonnegative(js_number(choice(value_at(config, "maxAccountsPerRoom"))));
    config.insert(
        "maxAccountsPerRoom".into(),
        json!({"value": limit.round().clamp(1.0, 20.0) as i32}),
    );
    let scope = [
        "joinFansClub",
        "smallJoinFansClub",
        "physicalJoinFansClub",
        "commandJoinFansClub",
        "lasLargeJoinFansClub",
        "lapJoinFansClub",
    ]
    .into_iter()
    .find(|key| !value_at(config, key).is_null())
    .filter(|key| field(config, key)["enabled"] == false)
    .map_or("all", |_| "freeOnly");
    let scope = choice_or(
        value_at(config, "lotteryBagScope"),
        scope,
        &["all", "fansClubOnly", "freeOnly"],
    );
    config.insert("lotteryBagScope".into(), json!({"value": scope}));

    let probability = field(config, "secondInspect");
    let threshold = |key, fallback| {
        let value = nonnegative(numeric(probability.get(key)));
        if value > 0.0 {
            value.clamp(0.01, 0.99)
        } else {
            fallback
        }
    };
    let legacy = threshold("value", 0.05);
    config.insert("secondInspect".into(), json!({
        "enabled": probability["enabled"] != false, "free": threshold("free", legacy), "paid": threshold("paid", legacy),
    }));

    let packets = field(config, "smallMiniMumPackageSize");
    let finite = |key| {
        packets
            .get(key)
            .filter(|value| !value.is_null() && *value != "")
            .and_then(js_number)
            .map(|value| value.floor().max(0.0))
    };
    let default_count = finite("value").unwrap_or_else(|| {
        DEFAULTS["smallMiniMumPackageSize"]["free"]
            .as_f64()
            .unwrap_or_default()
    });
    config.insert("smallMiniMumPackageSize".into(), json!({
        "enabled": packets["enabled"] == true, "free": numeric_value(finite("free").unwrap_or(default_count)),
        "paid": numeric_value(finite("paid").unwrap_or(default_count)),
    }));
    for key in ["cycleSingleAccountDuration", "cycleParticipationCount"] {
        let field = field(config, key);
        let baseline = &DEFAULTS[key];
        let (mut free, mut paid) = (numeric(baseline.get("free")), numeric(baseline.get("paid")));
        let old = nonnegative(numeric(field.get("value")));
        if field.get("free").is_none() && old > 0.0 {
            (free, paid) = (Some(old), Some(0.0));
        }
        if !field["free"].is_null() {
            free = numeric(field.get("free"));
        }
        if !field["paid"].is_null() {
            paid = numeric(field.get("paid"));
        }
        config.insert(key.into(), json!({
            "enabled": field["enabled"] != false, "free": numeric_value(nonnegative(free).round()),
            "paid": numeric_value(if red_bag { 0.0 } else { nonnegative(paid).round() }),
        }));
    }
    let strategy = choice_or(
        value_at(config, "bagMixStrategy"),
        "freeFirst",
        &["freeFirst", "paidFirst", "ratio", "pattern"],
    );
    config.insert("bagMixStrategy".into(), json!({"value": strategy}));
    let mut pattern = String::new();
    pattern_text(choice(value_at(config, "bagMixPattern")), &mut pattern);
    let pattern: String = pattern
        .replace("免费", "F")
        .replace("付费", "P")
        .replace('免', "F")
        .replace('付', "P")
        .chars()
        .filter_map(|ch| match ch {
            'F' | 'f' => Some('F'),
            'P' | 'p' => Some('P'),
            _ => None,
        })
        .take(32)
        .collect();
    config.insert(
        "bagMixPattern".into(),
        json!({"value": if pattern.is_empty() { "FFFP" } else { &pattern }}),
    );

    let average = field(config, "averageDiamondSize");
    let range = value_at(config, "lotteryRange");
    let default_range = if !range.is_object()
        && truthy(&average["enabled"])
        && numeric(average.get("value")).is_some_and(|value| value > 10.0)
    {
        "large"
    } else {
        "all"
    };
    let range_choice =
        choice_or(range, default_range, &["all", "small", "large", "custom"]).to_owned();
    let mut field = take_field(config, "lotteryRange");
    field.insert("value".into(), json!(range_choice));
    config.insert("lotteryRange".into(), Value::Object(field));
    for key in ["minAverageDiamond", "maxAverageDiamond"] {
        let raw = value_at(config, key);
        let value = choice(raw);
        let number = (!value.is_null() && value != "")
            .then(|| js_number(value))
            .flatten();
        let mut setting = take_field(config, key);
        if let Some(value) = number {
            setting.insert(
                "value".into(),
                numeric_value(value.clamp(0.0, 1_000_000.0).round()),
            );
        } else {
            setting
                .entry("value")
                .or_insert_with(|| DEFAULTS[key]["value"].clone());
        }
        config.insert(key.into(), Value::Object(setting));
    }
}

fn pattern_text(value: &Value, output: &mut String) {
    match value {
        Value::String(text) => output.push_str(text),
        Value::Array(tokens) => tokens.iter().for_each(|token| pattern_text(token, output)),
        _ => (),
    }
}

fn normalize_packet(config: &mut Fields) {
    let range_choice = choice_or(
        value_at(config, "redBagRange"),
        "diamond",
        &["all", "diamond", "gift"],
    )
    .to_owned();
    let mut range = take_field(config, "redBagRange");
    range.insert("value".into(), json!(&range_choice));
    config.insert("redBagRange".into(), Value::Object(range));
    let options = json!(crate::room_criteria::red_bag_subtypes(
        value_at(config, "redBagRange"),
        value_at(config, "redBagSubTypes"),
    ));
    let mut field = take_field(config, "redBagSubTypes");
    field.insert("value".into(), options);
    config.insert("redBagSubTypes".into(), Value::Object(field));
    let mut copies = take_field(config, "redBagCopiesCount");
    let enabled = copies.get("enabled").is_some_and(|value| value == true);
    let amount = nonnegative(numeric(copies.get("value"))).floor().max(1.0);
    copies.insert("enabled".into(), json!(enabled));
    copies.insert("value".into(), numeric_value(amount));
    config.insert("redBagCopiesCount".into(), Value::Object(copies));
}

fn normalize_wait(config: &mut Fields) {
    let mut wait = take_field(config, "beforeJoinWait");
    let enabled = wait.get("enabled").is_some_and(|value| value == true);
    wait.insert("enabled".into(), json!(enabled));
    config.insert("beforeJoinWait".into(), Value::Object(wait));
    let bounds = ["beforeJoinWaitMinSeconds", "beforeJoinWaitMaxSeconds"];
    let [start, end] = bounds.map(|key| {
        numeric(field(config, key).get("value"))
            .filter(|value| value.is_finite())
            .unwrap_or_else(|| DEFAULTS[key]["value"].as_f64().unwrap_or_default())
            .floor()
            .clamp(0.0, 60.0)
    });
    for (key, value) in bounds.into_iter().zip([start.min(end), start.max(end)]) {
        let mut field = take_field(config, key);
        field.insert("value".into(), numeric_value(value));
        config.insert(key.into(), Value::Object(field));
    }
}
