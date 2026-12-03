use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Value, json};

const AWARD: &str = r"获得[\t\n\f\r \p{Z}]*[0-9]+[\t\n\f\r \p{Z}]*钻(?:石)?";
const GIFTS: [&str; 3] = ["送小心心", "送人气票", "送灯牌"];
const TICKET_SENT: &str = "本小时已送人气票";
const MAX_PRIZE: i64 = 1_000_000_000;

static COST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:花费|消耗)[\t\n\f\r ]*([0-9]+)[\t\n\f\r ]*钻(?:石)?").unwrap()
});
static PAYMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"送出[\t\n\f\r ]*1[\t\n\f\r ]*个(?s:.*?)需要支付[\t\n\f\r ]*1[\t\n\f\r ]*钻[，,][\t\n\f\r ]*确定支付吗[？?]").unwrap()
});
static LIKES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"点赞0*[1-9][0-9]*次抢红包").unwrap());
static SENDER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^【.*?】的").unwrap());
static PRIZE_COUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"红包([0-9]+)").unwrap());
static PRIZE_VALUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"价值([0-9]+)").unwrap());
static COPIES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"共([0-9]+)份").unwrap());
static PANEL_MINUTES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]+)分([0-9]+)秒").unwrap());
static PANEL_SECONDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9]+)秒").unwrap());
static DRAW_CLOCKS: LazyLock<[Regex; 4]> = LazyLock::new(|| {
    [
        r"([0-9]+)[\t\n\f\r \p{Z}]*分[\t\n\f\r \p{Z}]*([0-9]+)[\t\n\f\r \p{Z}]*秒",
        r"([0-9]{1,2}):([0-9]{2})",
        r"([0-9]+)[\t\n\f\r \p{Z}]*秒",
        r"^[\t\n\f\r \p{Z}]*([0-9]+)[\t\n\f\r \p{Z}]*$",
    ]
    .map(|pattern| Regex::new(pattern).unwrap())
});
static DIAMOND_RECEIPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^获得[\t\n\f\r \p{Z}]*([0-9]+)[\t\n\f\r \p{Z}]*钻(?:石)?$").unwrap()
});
static ACCOUNT_RECEIPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^(?:(?:{AWARD}|获得)[\t\n\f\r \p{{Z}}]*)?([0-9]+)[\t\n\f\r \p{{Z}}]*钻[\t\n\f\r \p{{Z}}]*已放入[账帐]户(?:[\t\n\f\r \p{{Z}}]*{AWARD})?$"
    )).unwrap()
});
static GIFT_RECEIPT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^已抢到(?:([0-9]+)个)?([^奖励\n]+?)奖励已放入礼物背包$").unwrap()
});

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::tasks::runner) enum PanelError {
    LikesPending,
    TypeUnconfirmed,
    CostUnconfirmed,
    TooEarly,
    Expired,
}

impl PanelError {
    pub(in crate::tasks::runner) fn message(self) -> &'static str {
        match self {
            Self::LikesPending => "当前红包仍要求点赞",
            Self::TypeUnconfirmed => "面板未确认当前红包类型",
            Self::CostUnconfirmed => "领取前未能确认当前红包的消耗条件",
            Self::TooEarly => "红包面板剩余时间超过模板上限",
            Self::Expired => "红包面板显示活动已过期",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in crate::tasks::runner) struct Participation<'a> {
    pub(in crate::tasks::runner) subtype: &'a str,
    pub(in crate::tasks::runner) spend_diamonds: i64,
    pub(in crate::tasks::runner) prize_count: i64,
    pub(in crate::tasks::runner) copies_count: i64,
}

pub(in crate::tasks::runner) fn participation<'a>(
    parts: &[&str],
    mut subtype: &'a str,
    max_remaining: Option<f64>,
) -> Result<Participation<'a>, PanelError> {
    let joined = parts.concat();
    let cleaned = SENDER.replace(deduplicate(joined.trim()), "");
    let text = cleaned.trim();
    if text.contains("红包已过期") {
        return Err(PanelError::Expired);
    }
    if max_remaining.is_some_and(|maximum| panel_remaining_seconds(text) > maximum) {
        return Err(PanelError::TooEarly);
    }
    if LIKES.is_match(text) {
        return Err(PanelError::LikesPending);
    }
    if matches!(subtype, "like_diamond" | "common_diamond" | "common_gift") {
        if text.is_empty() || text.contains("团粉红包") || text.contains("人气红包") {
            return Err(PanelError::TypeUnconfirmed);
        }
        subtype = if text.contains("红包价值") {
            "common_gift"
        } else {
            "common_diamond"
        };
    }
    let read_count = |captures: Option<regex::Captures<'_>>| {
        captures.map_or(Ok(0), |captured| {
            captured[1].parse().map_err(|_| PanelError::CostUnconfirmed)
        })
    };
    let prize_count = read_count(
        PRIZE_VALUE
            .captures(text)
            .or_else(|| PRIZE_COUNT.captures(text)),
    )?;
    let copies_count = if matches!(subtype, "popular_gift" | "fansclub_gift") {
        0
    } else {
        read_count(COPIES.captures(text))?
    };
    let (required, already) = match subtype {
        "heart_diamond" => ("送小心心", ""),
        "popular_gift" => ("送人气票", TICKET_SENT),
        "fansclub_gift" => ("送灯牌", "今日已送过灯牌"),
        _ => ("", TICKET_SENT),
    };
    let without_already = if !already.is_empty() && text.contains(already) {
        Some(text.replace(already, ""))
    } else {
        None
    };
    let conditions = without_already.as_deref().unwrap_or(text);
    if GIFTS
        .iter()
        .any(|gift| *gift != required && conditions.contains(gift))
    {
        return Err(PanelError::CostUnconfirmed);
    }
    let needs_gift = !required.is_empty() && conditions.contains(required);
    let can_skip_gift = required.is_empty()
        || subtype == "fansclub_gift" && without_already.is_some() && !needs_gift;
    let spend_diamonds = if can_skip_gift && !COST.is_match(text) {
        0
    } else if needs_gift && one_diamond_quote(text) {
        1
    } else {
        return Err(PanelError::CostUnconfirmed);
    };
    Ok(Participation {
        subtype,
        spend_diamonds,
        prize_count,
        copies_count,
    })
}

pub(in crate::tasks::runner) fn gift_confirmation_matches(text: &str, gift: &str) -> bool {
    if text.contains("红包已过期")
        || GIFTS
            .iter()
            .any(|other| *other != gift && text.contains(other.trim_start_matches('送')))
    {
        return false;
    }
    if gift != "送灯牌" && text.contains("需要支付") {
        PAYMENT.is_match(text) && (!COST.is_match(text) || one_diamond_quote(text))
    } else {
        text.contains(gift) && one_diamond_quote(text)
    }
}

fn one_diamond_quote(text: &str) -> bool {
    let mut quotes = COST.captures_iter(text).peekable();
    quotes.peek().is_some() && quotes.all(|quote| &quote[1] == "1")
}

fn panel_remaining_seconds(text: &str) -> f64 {
    if let Some(parts) = PANEL_MINUTES.captures(text) {
        clock_number(&parts[1]) * 60.0 + clock_number(&parts[2])
    } else {
        PANEL_SECONDS
            .captures(text)
            .map_or(0.0, |parts| clock_number(&parts[1]))
    }
}

pub(in crate::tasks::runner) fn draw_delay_seconds(clock: &str) -> f64 {
    for pattern in &*DRAW_CLOCKS {
        if let Some(parts) = pattern.captures(clock) {
            let value = clock_number(&parts[1]);
            return parts.get(2).map_or(value, |seconds| {
                value * 60.0 + clock_number(seconds.as_str())
            }) + 5.0;
        }
    }
    5.0
}

fn clock_number(digits: &str) -> f64 {
    digits.parse().unwrap_or_default()
}

fn deduplicate(text: &str) -> &str {
    if let Some((left, right)) = text.split_at_checked(text.len() / 2)
        && left == right
    {
        return left;
    }
    text
}

#[derive(Debug, Eq, PartialEq)]
pub(in crate::tasks::runner) struct Draw {
    pub(in crate::tasks::runner) status: &'static str,
    pub(in crate::tasks::runner) prize: Option<Value>,
}

pub(in crate::tasks::runner) fn decode_draw(parts: &[&str]) -> Option<Draw> {
    let mut joined = String::new();
    for part in parts {
        joined.push_str(part.trim());
    }
    let mut text = deduplicate(&joined).trim();
    for title in ["钻石红包", "礼物红包"] {
        if let Some(remainder) = text.strip_prefix(title) {
            text = remainder.trim();
        }
    }
    for caption in ["查看礼物", "直播间红包"] {
        if let Some(remainder) = text.strip_suffix(caption) {
            text = remainder.trim();
        }
    }
    if matches!(text, "未中奖" | "感谢参与未中奖") {
        return Some(Draw {
            status: "lost",
            prize: None,
        });
    }
    if let Some(remainder) = text.strip_prefix("恭喜中奖") {
        text = remainder.trim();
    }
    // An explicit account credit takes precedence over the displayed award amount.
    if let Some(captured) = ACCOUNT_RECEIPT
        .captures(text)
        .or_else(|| DIAMOND_RECEIPT.captures(text))
        && let Some(quantity) = prize_quantity(&captured[1])
    {
        return Some(Draw {
            status: "won",
            prize: Some(json!({"kind":"diamond","quantity":quantity})),
        });
    }
    let gift = GIFT_RECEIPT.captures(text)?;
    let name = gift[2].trim();
    let quantity = gift
        .get(1)
        .map_or(Some(1), |value| prize_quantity(value.as_str()))?;
    if name.is_empty() || name.chars().count() > 160 || name.contains('\0') {
        return None;
    }
    let prize = if name == "钻石" {
        json!({"kind":"diamond","quantity":quantity})
    } else {
        json!({"kind":"gift","name":name,"quantity":quantity})
    };
    Some(Draw {
        status: "won",
        prize: Some(prize),
    })
}

fn prize_quantity(text: &str) -> Option<i64> {
    text.parse()
        .ok()
        .filter(|number| (1..=MAX_PRIZE).contains(number))
}
