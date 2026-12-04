use std::{collections::BTreeMap, sync::LazyLock};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value, value::RawValue};

#[derive(Deserialize)]
struct WalletReply<'a> {
    status_code: Value,
    #[serde(borrow)]
    data: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
struct WalletData {
    #[serde(default)]
    diamond: Value,
}

fn object<'a, T: Deserialize<'a>>(body: &'a [u8]) -> Option<T> {
    if !body.trim_ascii_start().starts_with(b"{") {
        return None;
    }
    serde_json::from_slice(body).ok()
}

fn optional_object<'a, T: Deserialize<'a> + Default>(value: Option<&'a RawValue>) -> Option<T> {
    match value {
        Some(raw) => object(raw.get().as_bytes()),
        None => Some(T::default()),
    }
}

fn number_text(value: &Value) -> Option<&str> {
    match value {
        Value::Number(number) => Some(number.as_str()),
        Value::String(text) if text == text.trim() => serde_json::from_str::<Number>(text)
            .ok()
            .map(|_| text.as_str()),
        _ => None,
    }
}

fn finite(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|number| number.is_finite())
}

pub(super) fn wallet_balance(body: &[u8]) -> Option<String> {
    let reply: WalletReply<'_> = object(body)?;
    if reply.status_code.as_i64() != Some(0)
        && reply.status_code.as_str() != Some("0")
        && reply.status_code.as_bool() != Some(false)
    {
        return None;
    }
    let amount = optional_object::<WalletData>(reply.data)?.diamond;
    if let Some(whole) = number_text(&amount)
        .and_then(|text| text.parse::<i64>().ok())
        .filter(|&value| value >= 0)
    {
        return Some(whole.to_string());
    }
    if amount == true {
        return Some("1".into());
    }
    let amount = match amount.as_array().map(Vec::as_slice) {
        Some([single]) => single,
        _ => &amount,
    };
    let fallback = match amount {
        Value::String(text) => {
            let text = text.trim();
            serde_json::from_str::<Number>(text).ok().map(|_| text)
        }
        _ => number_text(amount),
    };
    Some(
        fallback
            .filter(|text| finite(text).is_some())
            .unwrap_or("0")
            .into(),
    )
}

#[derive(Deserialize)]
struct InventoryReply<'a> {
    status_code: i64,
    #[serde(borrow)]
    prop_lists: Option<&'a RawValue>,
    #[serde(borrow)]
    data: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
struct InventoryData<'a> {
    #[serde(borrow)]
    prop_lists: Option<&'a RawValue>,
    #[serde(borrow)]
    prop_list: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct InventoryItem<'a> {
    prop_id: Value,
    prop_def_id: Value,
    name: Value,
    description: Value,
    count: Value,
    next_expire: Value,
    icon: Option<String>,
    #[serde(borrow)]
    gift: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct InventoryItemGift<'a> {
    id: Value,
    name: Value,
    diamond_count: Value,
    icon: Option<String>,
    image_url: Option<String>,
    #[serde(borrow)]
    image: Option<&'a RawValue>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct InventoryGift {
    key: String,
    name: String,
    count: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    diamond_count: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    prop_def_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    gift_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    next_expire: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    image_list: Vec<String>,
}

fn inventory_number(value: &Value) -> f64 {
    if value == true {
        1.0
    } else {
        number_text(value).and_then(finite).unwrap_or_default()
    }
}

fn inventory_id(value: &Value) -> &str {
    if let Some(id) = value.as_str() {
        return id;
    }
    number_text(value)
        .filter(|raw| finite(raw).is_some_and(|number| number != 0.0))
        .unwrap_or_default()
}

pub(super) fn inventory(body: &[u8], now: i64) -> Option<Vec<InventoryGift>> {
    let reply: InventoryReply<'_> = object(body)?;
    if reply.status_code != 0 {
        return None;
    }
    let data = optional_object::<InventoryData<'_>>(reply.data)?;
    let Some(list) = data.prop_lists.or(data.prop_list).or(reply.prop_lists) else {
        return Some(Vec::new());
    };
    let Ok(items) = serde_json::from_str::<Vec<&RawValue>>(list.get()) else {
        return Some(Vec::new());
    };
    let mut gifts = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        let Some(item) = object::<InventoryItem<'_>>(item.get().as_bytes()) else {
            continue;
        };
        let (count, expires) = (
            inventory_number(&item.count),
            inventory_number(&item.next_expire),
        );
        if count <= 0.0 || (expires != 0.0 && expires <= now as f64) {
            continue;
        }
        let Some(gift) = optional_object::<InventoryItemGift<'_>>(item.gift) else {
            continue;
        };
        let name = [&item.name, &gift.name, &item.description]
            .into_iter()
            .find_map(|value| match value {
                Value::String(name) if !name.is_empty() => Some(name.trim()),
                Value::Number(number) if inventory_number(value) != 0.0 => Some(number.as_str()),
                Value::Bool(true) => Some("true"),
                _ => None,
            })
            .unwrap_or("未知道具");
        let (prop_id, prop_def_id) = (inventory_id(&item.prop_id), inventory_id(&item.prop_def_id));
        let key = if !prop_id.is_empty() {
            prop_id.into()
        } else if !prop_def_id.is_empty() {
            prop_def_id.into()
        } else {
            format!("{name}-{index}")
        };
        let diamond_count = number_text(&gift.diamond_count)
            .filter(|raw| finite(raw).is_some_and(|number| number >= 0.0))
            .map(str::to_owned);
        let mut image_list: Vec<String> = optional_object::<ClearImage>(gift.image)
            .and_then(|img| img.url_list)
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .map(|url| url.trim().to_owned())
            .filter(|url| url.starts_with("https://") || url.starts_with("http://"))
            .collect();
        if image_list.is_empty() {
            for fallback in [gift.image_url, gift.icon, item.icon].into_iter().flatten() {
                let url = fallback.trim();
                if url.starts_with("https://") || url.starts_with("http://") {
                    image_list.push(url.to_owned());
                    break;
                }
            }
        }
        gifts.push(InventoryGift {
            key,
            name: name.into(),
            count: count.to_string(),
            diamond_count,
            prop_def_id: prop_def_id.into(),
            gift_id: inventory_id(&gift.id).into(),
            next_expire: (expires != 0.0).then_some(expires),
            image_list,
        });
    }
    Some(gifts)
}

#[derive(Deserialize)]
struct ClearReply<'a> {
    #[serde(borrow)]
    data: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
struct ClearData<'a> {
    #[serde(borrow)]
    prop_lists: Option<Vec<Option<&'a RawValue>>>,
}

#[derive(Default, Deserialize)]
struct ClearItem<'a> {
    name: Option<String>,
    count: Option<i64>,
    next_expire: Option<i64>,
    prop_def_id: Option<String>,
    icon: Option<String>,
    #[serde(borrow)]
    gift: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
struct ClearItemGift<'a> {
    id: Option<String>,
    name: Option<String>,
    #[serde(default)]
    diamond_count: Value,
    icon: Option<String>,
    image_url: Option<String>,
    #[serde(borrow)]
    image: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
struct ClearImage {
    url_list: Option<Vec<Option<String>>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ClearGift {
    pub(super) name: String,
    pub(super) qty: i64,
    pub(super) next_expire: i64,
    pub(super) prop_def_id: String,
    pub(super) diamond_count: f64,
    pub(super) diamond_source: &'static str,
    pub(super) gift_id: String,
    pub(super) image_url: String,
}

pub(super) fn clear_gifts(body: &[u8]) -> Option<Vec<ClearGift>> {
    let Some(reply) = object::<ClearReply<'_>>(body) else {
        return serde_json::from_slice::<Option<&RawValue>>(body)
            .ok()?
            .is_none()
            .then(Vec::new);
    };
    let items = optional_object::<ClearData<'_>>(reply.data)?
        .prop_lists
        .unwrap_or_default();
    let mut gifts = Vec::with_capacity(items.len());
    for item in items {
        let item = optional_object::<ClearItem<'_>>(item)?;
        let gift = optional_object::<ClearItemGift<'_>>(item.gift)?;
        let diamond = gift
            .diamond_count
            .as_f64()
            .or_else(|| finite(gift.diamond_count.as_str()?.trim()))
            .filter(|&value| value.is_finite() && value > 0.0);
        let image_url = match optional_object::<ClearImage>(gift.image)?
            .url_list
            .and_then(|urls| urls.into_iter().next())
        {
            Some(first) => first.unwrap_or_default(),
            None => [gift.image_url, gift.icon, item.icon]
                .into_iter()
                .flatten()
                .find(|image| !image.is_empty())
                .unwrap_or_default(),
        };
        let prop_def_id = item.prop_def_id.unwrap_or_default();
        gifts.push(ClearGift {
            name: item
                .name
                .filter(|name| !name.is_empty())
                .or(gift.name)
                .unwrap_or_default(),
            qty: item.count.unwrap_or_default(),
            next_expire: item.next_expire.unwrap_or_default(),
            gift_id: gift
                .id
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| prop_def_id.clone()),
            prop_def_id,
            diamond_count: diamond.unwrap_or_default(),
            diamond_source: if diamond.is_some() { "api" } else { "unknown" },
            image_url,
        });
    }
    Some(gifts)
}

#[derive(Deserialize)]
struct ConsumeReply<'a> {
    #[serde(default)]
    status_code: Value,
    msg_id: Option<String>,
    #[serde(borrow)]
    data: Option<&'a RawValue>,
}

#[derive(Default, Deserialize)]
struct ConsumeData {
    result: Option<bool>,
    msg_id: Option<String>,
}

#[derive(Default)]
pub(super) struct ConsumeReceipt {
    pub(super) confirmed: bool,
    pub(super) stock_out: bool,
    pub(super) msg_id: String,
}

pub(super) fn consume(body: &[u8]) -> ConsumeReceipt {
    let Some(reply) = object::<ConsumeReply<'_>>(body) else {
        return ConsumeReceipt::default();
    };
    let status = match &reply.status_code {
        Value::Number(number) => number.as_f64().map(|code| code as i64),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    let Some(data) = optional_object::<ConsumeData>(reply.data) else {
        return ConsumeReceipt::default();
    };
    ConsumeReceipt {
        confirmed: data.result.unwrap_or_default(),
        stock_out: status == Some(90501),
        msg_id: data
            .msg_id
            .filter(|id| !id.is_empty())
            .or(reply.msg_id)
            .unwrap_or_default(),
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct ClearRoom {
    room_title: String,
    anchor_name: String,
    source: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClearRecord {
    gift_id: String,
    gift_name: String,
    gift_image: String,
    unit_diamond: f64,
    value_source: &'static str,
    msg_id: String,
    sent_at: i64,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ClearResult {
    success: bool,
    clicked_count: usize,
    click_count: usize,
    unconfirmed_count: usize,
    stock_out_count: usize,
    sent_by_gift: BTreeMap<String, usize>,
    sent_value_by_gift: BTreeMap<String, f64>,
    sent_diamond_total: f64,
    unknown_value_count: usize,
    sent_records: Vec<ClearRecord>,
    room: ClearRoom,
    pub(super) api_gifts: Option<Vec<ClearGift>>,
    pub(super) reason: &'static str,
}

static ANCHOR_TITLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.+?)(正在直播|的直播间|直播间| - 抖音|－抖音)").unwrap());

impl ClearResult {
    pub(super) fn new(title: String) -> Self {
        let anchor_name = ANCHOR_TITLE
            .captures(&title)
            .map(|parts| parts[1].trim().to_owned())
            .unwrap_or_default();
        Self {
            room: ClearRoom {
                room_title: title,
                anchor_name,
                source: "title",
            },
            reason: "done",
            ..Self::default()
        }
    }

    pub(super) fn prepare_totals(&mut self) {
        for gift in self.api_gifts.iter().flatten() {
            self.sent_by_gift.entry(gift.name.clone()).or_default();
            self.sent_value_by_gift
                .entry(gift.name.clone())
                .or_default();
        }
    }

    pub(super) fn record(
        &mut self,
        gift: &ClearGift,
        receipt: Option<ConsumeReceipt>,
        sent_at_ms: i64,
    ) -> bool {
        if receipt.is_some() {
            self.click_count += 1;
        }
        let receipt = receipt.unwrap_or_default();
        if receipt.stock_out {
            self.stock_out_count += 1;
            return false;
        }
        if !receipt.confirmed {
            self.unconfirmed_count += 1;
            return false;
        }
        *self
            .sent_by_gift
            .get_mut(&gift.name)
            .expect("gift count initialized") += 1;
        *self
            .sent_value_by_gift
            .get_mut(&gift.name)
            .expect("gift value initialized") += gift.diamond_count;
        self.sent_diamond_total += gift.diamond_count;
        if gift.diamond_source == "unknown" {
            self.unknown_value_count += 1;
        }
        self.sent_records.push(ClearRecord {
            gift_id: gift.gift_id.clone(),
            gift_name: gift.name.clone(),
            gift_image: gift.image_url.clone(),
            unit_diamond: gift.diamond_count,
            value_source: gift.diamond_source,
            msg_id: receipt.msg_id,
            sent_at: sent_at_ms,
        });
        true
    }

    pub(super) fn finish(&mut self) {
        self.clicked_count = self
            .click_count
            .saturating_sub(self.unconfirmed_count)
            .saturating_sub(self.stock_out_count);
        self.success = self.reason == "done";
    }
}

#[cfg(test)]
mod tests;
