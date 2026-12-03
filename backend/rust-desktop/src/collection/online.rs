use std::{sync::LazyLock, time::Duration};

use futures_util::{StreamExt, stream};
use regex::Regex;
use reqwest::{Client, Url, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    sync::{Mutex, watch},
    time::{Instant, MissedTickBehavior, interval_at},
};

use crate::{Workspace, browser::LIVE_HOME};

const PERIOD: Duration = Duration::from_secs(30);
const CONFIG_TTL: Duration = Duration::from_secs(5 * 60);
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const REGISTER: &str = "https://ttwid.bytedance.com/ttwid/union/register/";
const ROOM: &str = "https://live.douyin.com/webcast/room/web/enter/";
const CONFIG: &str = "/api/v2/client-config";
const TARGETS: &str = "/api/v2/live-room/online/targets";
const REPORT: &str = "/api/v2/live-room/online/report";

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(USER_AGENT)
        .build()
        .expect("online refresh HTTP client")
});
static DISPLAY_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([0-9]+(?:\.[0-9]+)?)([wW万亿])?$").expect("online display count pattern")
});

pub(super) struct Refresh {
    enabled: bool,
    concurrency: usize,
    last_config: Option<Instant>,
    visitor: Option<String>,
}

impl Default for Refresh {
    fn default() -> Self {
        Self {
            enabled: true,
            concurrency: 10,
            last_config: None,
            visitor: None,
        }
    }
}

struct Source<'a> {
    client: &'a Client,
    register: &'a str,
    room: &'a str,
}

pub(super) async fn run(
    workspace: &Workspace,
    generation: u64,
    refresh: &Mutex<Refresh>,
    stop: watch::Receiver<bool>,
) {
    let source = Source {
        client: &CLIENT,
        register: REGISTER,
        room: ROOM,
    };
    run_with(workspace, generation, refresh, stop, &source).await;
}

async fn run_with(
    workspace: &Workspace,
    generation: u64,
    refresh: &Mutex<Refresh>,
    mut stop: watch::Receiver<bool>,
    source: &Source<'_>,
) {
    let mut timer = interval_at(Instant::now() + PERIOD, PERIOD);
    timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            _ = stop.wait_for(|stopped| *stopped) => return,
            _ = timer.tick() => {}
        }
        if workspace.session_generation().ok() != Some(generation) {
            return;
        }
        tokio::select! {
            biased;
            _ = stop.wait_for(|stopped| *stopped) => return,
            _ = async { refresh.lock().await.tick(workspace, generation, source).await } => {}
        }
    }
}

impl Refresh {
    async fn tick(&mut self, workspace: &Workspace, generation: u64, source: &Source<'_>) {
        let now = Instant::now();
        if self
            .last_config
            .is_none_or(|at| now.duration_since(at) >= CONFIG_TTL)
        {
            self.last_config = Some(now);
            if let Some(config) = workspace
                .online_request(generation, CONFIG, &json!({}))
                .await
                && let Some(settings) = config["onlineRefresh"].as_object()
            {
                self.enabled = settings.get("enabled") != Some(&Value::Bool(false));
                if let Some(value) = settings
                    .get("concurrency")
                    .and_then(number)
                    .filter(|&value| value.is_finite() && value > 0.0)
                {
                    self.concurrency = value.floor().clamp(1.0, 20.0) as usize;
                }
            }
        }
        if !self.enabled {
            return;
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Targets {
            web_rids: Option<Vec<Option<String>>>,
        }
        let Some(targets) = workspace
            .online_request(generation, TARGETS, &json!({}))
            .await
            .and_then(|data| serde_json::from_value::<Targets>(data).ok())
            .and_then(|data| data.web_rids)
            .filter(|targets| !targets.is_empty())
        else {
            return;
        };

        if self.visitor.is_none() {
            self.visitor = source.register().await;
        }
        let Some(visitor) = self.visitor.as_deref() else {
            return;
        };
        let mut samples = source.fetch(&targets, visitor, self.concurrency).await;
        if samples.is_empty()
            && let Some(fresh) = source.register().await
        {
            let visitor = self.visitor.insert(fresh);
            samples = source.fetch(&targets, visitor, self.concurrency).await;
        }
        if !samples.is_empty() {
            workspace
                .online_request(generation, REPORT, &json!({"items":samples}))
                .await;
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Sample<'a> {
    web_rid: &'a str,
    online_total: i64,
}

impl Source<'_> {
    async fn register(&self) -> Option<String> {
        let response = self
            .client
            .post(self.register)
            .json(&json!({
                "region":"cn", "aid":1768, "needFid":false, "service":"www.ixigua.com",
                "migrate_info":{"ticket":"","source":"node"}, "cbUrlProtocol":"https", "union":true,
            }))
            .send()
            .await
            .ok()?;
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .find_map(|field| {
                let (name, value) = field.to_str().ok()?.split(';').next()?.split_once('=')?;
                let value = value.trim();
                let value = value
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .unwrap_or(value);
                (name.trim() == "ttwid" && !value.is_empty()).then(|| value.to_owned())
            })
    }

    async fn fetch<'a>(
        &self,
        targets: &'a [Option<String>],
        visitor: &str,
        concurrency: usize,
    ) -> Vec<Sample<'a>> {
        let mut requests = stream::iter(0..targets.len())
            .map(|index| async move {
                let web_rid = targets[index].as_deref().unwrap_or_default();
                (index, self.fetch_room(web_rid, visitor).await)
            })
            .buffer_unordered(concurrency);
        let mut slots: Vec<_> = (0..targets.len()).map(|_| None).collect();
        while let Some((index, sample)) = requests.next().await {
            slots[index] = sample;
        }
        slots.into_iter().flatten().collect()
    }

    async fn fetch_room<'a>(&self, web_rid: &'a str, visitor: &str) -> Option<Sample<'a>> {
        let mut room = Url::parse(self.room).ok()?;
        room.query_pairs_mut().extend_pairs([
            ("aid", "6383"),
            ("app_name", "douyin_web"),
            ("live_id", "1"),
            ("device_platform", "web"),
            ("language", "zh-CN"),
            ("enter_from", "link_share"),
            ("cookie_enabled", "true"),
            ("screen_width", "1920"),
            ("screen_height", "1080"),
            ("browser_language", "zh-CN"),
            ("browser_platform", "Win32"),
            ("browser_name", "Chrome"),
            ("browser_version", "143.0.0.0"),
            ("os_name", "Windows"),
            ("os_version", "10"),
            ("web_rid", web_rid),
        ]);
        let response = self
            .client
            .get(room)
            .header(header::REFERER, LIVE_HOME)
            .header(header::COOKIE, format!("ttwid={visitor}"))
            .send()
            .await
            .ok()?;
        let bytes = response.bytes().await.ok()?;
        Some(Sample {
            web_rid,
            online_total: sample_count(&bytes)?,
        })
    }
}

fn sample_count(body: &[u8]) -> Option<i64> {
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        status_code: Value,
        data: Option<Data>,
    }
    #[derive(Deserialize)]
    struct Data {
        data: Option<Vec<Option<Room>>>,
    }
    #[derive(Deserialize)]
    struct Room {
        #[serde(default)]
        status: Value,
        room_view_stats: Option<ViewStats>,
    }
    #[derive(Deserialize)]
    struct ViewStats {
        #[serde(default)]
        is_hidden: Value,
        #[serde(default)]
        display_value: Value,
    }
    let response: Response = serde_json::from_slice(body).ok()?;
    if response.status_code != false && number(&response.status_code) != Some(0.0) {
        return None;
    }
    let mut rooms = response.data?.data?.into_iter();
    let room = rooms.next()??;
    let views = room.room_view_stats?;
    let hidden = match &views.is_hidden {
        Value::Null => false,
        Value::Bool(hidden) => *hidden,
        Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Value::String(text) => !text.is_empty(),
        _ => true,
    };
    if number(&room.status) != Some(2.0) || hidden {
        return None;
    }
    display_count(&views.display_value)
}

fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

fn display_count(value: &Value) -> Option<i64> {
    let count = match value {
        Value::Number(number) => number.as_f64()?,
        Value::String(text) => {
            let text: String = text
                .chars()
                .filter(|&ch| {
                    !(matches!(ch, ',' | '+' | '\u{feff}')
                        || (ch != '\u{85}' && ch.is_whitespace()))
                })
                .collect();
            let parts = DISPLAY_NUMBER.captures(&text)?;
            let multiplier = match parts.get(2).map(|part| part.as_str()) {
                Some("亿") => 100_000_000.0,
                Some("万" | "w" | "W") => 10_000.0,
                _ => 1.0,
            };
            parts[1].parse::<f64>().ok()? * multiplier
        }
        _ => return None,
    };
    (0.0..i64::MAX as f64)
        .contains(&count)
        .then(|| count.round() as i64)
}

#[cfg(test)]
mod tests;
