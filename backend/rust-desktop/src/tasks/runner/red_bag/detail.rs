use serde_json::{Number, Value};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::tasks::runner) enum Detail {
    Unknown,
    Empty,
    Matched(Option<&'static str>),
}

pub(in crate::tasks::runner) fn decode_detail(
    body: &[u8],
    activity_id: &str,
    end_time: i64,
    since: i64,
) -> Detail {
    let Ok(reply) = serde_json::from_slice::<Value>(body) else {
        return Detail::Unknown;
    };
    if reply["status_code"].as_i64() != Some(0) {
        return Detail::Unknown;
    }
    let Some(rows) = reply["data"].as_array() else {
        return Detail::Unknown;
    };
    if rows.is_empty() {
        return Detail::Empty;
    }

    let mut matched = None;
    for row in rows {
        let Some(packet) = Packet::read(row) else {
            return Detail::Unknown;
        };
        if packet.end_time < since {
            continue;
        }
        if packet.id != activity_id || packet.end_time != end_time {
            return Detail::Unknown;
        }
        let subtype = packet.subtype();
        matched = Some(match matched {
            None => subtype,
            Some(previous) if previous == subtype => previous,
            Some(_) => None,
        });
    }
    matched.map_or(Detail::Unknown, Detail::Matched)
}

struct Packet<'a> {
    id: &'a str,
    end_time: i64,
    title: &'a str,
    extra: &'a str,
}

impl<'a> Packet<'a> {
    fn read(row: &'a Value) -> Option<Self> {
        if !row.is_null() && !row.is_object() {
            return None;
        }
        let id = match &row["box_id_str"] {
            Value::Null => "",
            Value::String(id) => id,
            Value::Number(id)
                if id.as_str() != "0"
                    && id.as_str().len() <= 20
                    && id.as_str().bytes().all(|byte| byte.is_ascii_digit()) =>
            {
                id.as_str()
            }
            _ => return None,
        };
        let sent = wire_integer(&row["send_time"]).ok()?.unwrap_or(0) / 1000;
        let delay = match &row["delay_time"] {
            Value::Null => 0,
            value => value.as_i64()?,
        };
        let end_time = if sent > 0 {
            sent.checked_add(delay).unwrap_or(0).max(0)
        } else {
            0
        };
        if !row["diamond_count"].is_null()
            && !matches!(wire_integer(&row["diamond_count"]), Ok(Some(_)))
        {
            return None;
        }
        let text = |key| match &row[key] {
            Value::Null => Some(""),
            value => value.as_str(),
        };
        Some(Self {
            id,
            end_time,
            title: text("title")?,
            extra: text("biz_extra")?,
        })
    }

    fn subtype(&self) -> Option<&'static str> {
        let extra: Value = serde_json::from_str(self.extra).ok()?;
        if !extra.is_object() {
            return None;
        }
        match (self.title, tab_type(&extra["box_tab_type"])) {
            ("钻石红包", -1) => Some("common_diamond"),
            ("钻石红包", 7) => Some("like_diamond"),
            ("钻石红包", 9) => Some("heart_diamond"),
            ("礼物红包", -1) => Some("common_gift"),
            ("礼物红包", 1) => Some("popular_gift"),
            ("礼物红包", 2) => Some("fansclub_gift"),
            _ => None,
        }
    }
}

fn wire_integer(input: &Value) -> Result<Option<i64>, ()> {
    match input {
        Value::Null => Ok(None),
        Value::Number(number) => Ok(number.as_i64()),
        Value::String(value) if value.trim() == value => value
            .parse::<Number>()
            .map(|number| number.as_i64())
            .map_err(|_| ()),
        _ => Err(()),
    }
}

fn tab_type(mut input: &Value) -> i32 {
    match input {
        Value::Null => return -1,
        Value::String(value) if value.is_empty() => return -1,
        Value::Bool(true) => return 1,
        _ => {}
    }
    while let Value::Array(items) = input {
        let [only] = items.as_slice() else { return 0 };
        input = only;
    }
    let number = match input {
        Value::String(value) => string_number(value),
        _ => input.as_f64(),
    };
    match number {
        Some(1.0) => 1,
        Some(2.0) => 2,
        Some(7.0) => 7,
        Some(9.0) => 9,
        _ => 0,
    }
}

fn string_number(value: &str) -> Option<f64> {
    let value = value.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
    if value.contains('_') {
        return None;
    }
    if let Some((prefix, digits)) = value.split_at_checked(2) {
        let radix = match prefix {
            "0x" | "0X" => 16,
            "0b" | "0B" => 2,
            "0o" | "0O" => 8,
            _ => 0,
        };
        if radix != 0 && !digits.is_empty() && !digits.starts_with(['+', '-']) {
            return u64::from_str_radix(digits, radix)
                .ok()
                .map(|number| number as f64);
        }
    }
    if value.contains(['x', 'X', 'p', 'P']) {
        return None;
    }
    value.parse().ok()
}
