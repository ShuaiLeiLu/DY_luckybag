use std::collections::HashSet;
use std::net::Ipv6Addr;
use std::time::Duration;

use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::{Client, Url};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    Reply, Workspace,
    client::{BodyError, read_body},
};

const GROUPS: &str = "/group/list";
const WINDOWS: &str = "/browser/list";
pub(crate) const CONFIG: &str = "browser_api_config";
const PAGE_SIZE: usize = 100;
const MAX_PAGES: usize = 200;
pub(crate) const TIMEOUT: Duration = Duration::from_secs(15);
const PROBE_TIMEOUT: Duration = Duration::from_millis(2500);
const EXCEPTION_TAGS: [(&str, &str, &str); 5] = [
    ("captcha", "滑块验证", "tagOnCaptcha"),
    ("muted", "账号禁言", "tagOnMutedAccount"),
    ("offline", "账号掉线", "tagOnOffline"),
    ("missingLottery", "看不到福袋", "tagOnMissingLottery"),
    (
        "insufficientBalance",
        "余额不足",
        "tagOnInsufficientBalance",
    ),
];
const EXCEPTION_TAG_COLOR: &str = "#E60E0E";

#[derive(Default, Deserialize)]
#[serde(default)]
struct Config {
    host: String,
    port: String,
    token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CatalogPage<T> {
    list: Option<Vec<Option<T>>>,
    total_num: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowserGroup {
    id: Option<String>,
    group_name: Option<String>,
    #[serde(rename = "browserCount")]
    _browser_count: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BrowserWindow {
    id: Option<String>,
    name: Option<String>,
    seq: Option<i64>,
    #[serde(rename = "groupId")]
    _group_id: Option<String>,
    #[serde(rename = "groupName")]
    _group_name: Option<String>,
}

impl Config {
    fn empty(&self) -> bool {
        [self.host.as_str(), self.port.as_str(), self.token.as_str()]
            .iter()
            .all(|field| field.trim().is_empty())
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Endpoint {
    origin: Url,
    token: String,
}

pub(crate) struct PostError {
    pub(crate) message: String,
    pub(crate) transport: Option<reqwest::Error>,
}

impl From<&str> for PostError {
    fn from(message: &str) -> Self {
        Self {
            message: message.into(),
            transport: None,
        }
    }
}

impl From<PostError> for String {
    fn from(error: PostError) -> Self {
        error.message
    }
}

impl Endpoint {
    fn new(host: &str, port: u16, token: &str) -> Result<Self, &'static str> {
        let host = host.trim().trim_end_matches('/');
        let host = host
            .strip_prefix("http://")
            .or_else(|| host.strip_prefix("https://"))
            .unwrap_or(host);
        let host = if host.is_empty() { "127.0.0.1" } else { host };
        let ipv6 = host.parse::<Ipv6Addr>().ok();
        let address = ipv6.map_or_else(
            || format!("http://{host}:{port}"),
            |ip| format!("http://[{ip}]:{port}"),
        );
        let origin = Url::parse(&address).map_err(|_| "浏览器 API 主机地址无效")?;
        if origin.host().is_none()
            || origin.path() != "/"
            || origin.port_or_known_default() != Some(port)
            || origin.query().is_some()
            || origin.fragment().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
            || host.contains(['/', '@', '?', '#', '\\', '%'])
        {
            return Err("浏览器 API 主机地址无效");
        }
        Ok(Self {
            origin,
            token: token.trim().into(),
        })
    }

    fn base_url(&self) -> &str {
        self.origin.as_str().trim_end_matches('/')
    }

    pub(crate) async fn post(
        &self,
        client: &Client,
        path: &str,
        payload: &Value,
        timeout: Duration,
    ) -> Result<Value, PostError> {
        Ok(self
            .post_data(client, path, payload, timeout)
            .await?
            .unwrap_or_default())
    }

    async fn post_data(
        &self,
        client: &Client,
        path: &str,
        payload: &Value,
        timeout: Duration,
    ) -> Result<Option<Value>, PostError> {
        let mut request = client
            .post(self.origin.join(path).expect("fixed BitBrowser API path"))
            .timeout(timeout)
            .json(payload);
        if !self.token.is_empty() {
            request = request.header("x-api-key", &self.token);
        }
        let response = request.send().await.map_err(|error| PostError {
            message: "无法连接浏览器控制接口".into(),
            transport: Some(error),
        })?;
        let status = response.status();
        let body = read_body(response).await.map_err(|error| PostError {
            message: "浏览器控制接口响应无效".into(),
            transport: match error {
                BodyError::TooLarge => None,
                BodyError::Transport(error) => Some(error),
            },
        })?;
        let mut data: Value =
            serde_json::from_slice(&body).map_err(|_| "浏览器控制接口响应无效")?;
        let Some(data) = data.as_object_mut() else {
            return Err("浏览器控制接口响应无效".into());
        };
        if status != reqwest::StatusCode::OK || data.get("success") == Some(&Value::Bool(false)) {
            let message = ["msg", "message"]
                .into_iter()
                .find_map(|key| {
                    data.get(key)
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|message| !message.is_empty())
                })
                .unwrap_or(if status == reqwest::StatusCode::OK {
                    "浏览器控制接口返回失败"
                } else {
                    "浏览器控制接口请求失败"
                });
            let message = if self.token.is_empty() {
                message.into()
            } else {
                message.replace(&self.token, "••••")
            };
            let message = if status == reqwest::StatusCode::OK {
                message
            } else {
                format!("{message} (HTTP {})", status.as_u16())
            };
            return Err(PostError {
                message,
                transport: None,
            });
        }
        Ok(data.remove("data"))
    }

    pub(crate) fn debug_url(&self, input: &str, schemes: &[&str]) -> Option<Url> {
        let url = Url::parse(input).ok()?;
        let host = url.host_str()?;
        let local = host.eq_ignore_ascii_case("localhost")
            || host
                .trim_matches(['[', ']'])
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        (schemes.contains(&url.scheme())
            && url.port().is_some()
            && url.username().is_empty()
            && url.password().is_none()
            && url.fragment().is_none()
            && (local || url.host() == self.origin.host()))
        .then_some(url)
    }

    async fn tags(&self, client: &Client) -> Option<Vec<Value>> {
        match self
            .post(client, "/browserTag/list", &json!({}), TIMEOUT)
            .await
            .ok()?
        {
            Value::Array(tags) => Some(tags),
            Value::Object(mut wrapped) => match wrapped.remove("list") {
                Some(Value::Array(tags)) => Some(tags),
                _ => None,
            },
            _ => None,
        }
    }

    async fn pages<T: DeserializeOwned>(
        &self,
        client: &Client,
        path: &str,
        mut body: Value,
        record_id: fn(&T) -> Option<&str>,
    ) -> Result<Vec<T>, String> {
        let invalid = || {
            if path == GROUPS {
                "比特浏览器分组列表格式无效"
            } else {
                "比特浏览器窗口列表格式无效"
            }
        };
        let mut found = Vec::new();
        let mut seen = HashSet::new();
        body["pageSize"] = json!(PAGE_SIZE);
        for page in 0..MAX_PAGES {
            body["page"] = json!(page);
            let data = self
                .post_data(client, path, &body, TIMEOUT)
                .await?
                .ok_or_else(invalid)?;
            let result: Option<CatalogPage<T>> =
                serde_json::from_value(data).map_err(|_| invalid())?;
            let Some(result) = result else {
                break;
            };
            let list = result.list.unwrap_or_default();
            let page_size = list.len();
            let previous = found.len();
            for item in list.into_iter().flatten() {
                if let Some(id) = record_id(&item).map(str::trim).filter(|id| !id.is_empty())
                    && seen.insert(id.to_owned())
                {
                    found.push(item);
                }
            }
            let complete = result
                .total_num
                .is_some_and(|total| total > 0 && found.len() as i64 >= total);
            if page_size < PAGE_SIZE || found.len() == previous || complete {
                break;
            }
        }
        Ok(found)
    }
}

fn port(raw: &str) -> Option<u16> {
    let raw = raw.trim();
    if raw.starts_with('0') || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u16>().ok().filter(|port| *port > 0)
}

fn default_ports() -> Vec<u16> {
    let mut ports = Vec::with_capacity(5);
    if let Some(folder) = std::env::var_os("APPDATA") {
        let folder = std::path::PathBuf::from(folder);
        for name in [
            "bitbrowser/port",
            "bitbrowser/local_api_port",
            "BitBrowser/port",
        ] {
            if let Ok(file) = std::fs::File::open(folder.join(name)) {
                use std::io::Read;
                let mut text = String::new();
                if file.take(32).read_to_string(&mut text).is_ok() {
                    ports.extend(port(&text));
                }
            }
        }
    }
    ports.extend([54345, 54442]);
    let mut seen = HashSet::new();
    ports.retain(|port| seen.insert(*port));
    ports
}

async fn probe(client: &Client, config: &Config) -> (Option<Endpoint>, Value) {
    let configured = !config.port.trim().is_empty();
    let unavailable = |message: &str| json!({"available":false,"baseUrl":"","configured":configured,"message":message});
    let ports = if configured {
        let Some(port) = port(&config.port) else {
            return (None, unavailable("端口格式无效，请输入 1–65535 的端口号"));
        };
        vec![port]
    } else {
        default_ports()
    };
    let mut last = String::new();
    for port in ports {
        let endpoint = match Endpoint::new(&config.host, port, &config.token) {
            Ok(endpoint) => endpoint,
            Err(message) => return (None, unavailable(message)),
        };
        match endpoint
            .post(
                client,
                GROUPS,
                &json!({"page":0,"pageSize":1,"all":true}),
                PROBE_TIMEOUT,
            )
            .await
        {
            Ok(_) => {
                let status = json!({"available":true,"baseUrl":endpoint.base_url(),"configured":configured,"message":"连接成功"});
                return (Some(endpoint), status);
            }
            Err(error) => last = error.message,
        }
    }
    if !configured && !last.to_ascii_lowercase().contains("token") {
        last = "未检测到运行中的比特浏览器 Local API（默认端口 54345）".into();
    }
    (None, unavailable(&last))
}

async fn read_config(workspace: &Workspace, generation: u64) -> Result<Config, Reply> {
    let reply = workspace
        .send(
            "/api/database/jsondb/get",
            &json!({"key":CONFIG}),
            Duration::from_secs(5),
            Some(generation),
        )
        .await;
    if reply.code != 200 {
        return Err(reply);
    }
    Ok(serde_json::from_value(reply.data).unwrap_or_default())
}

pub(crate) async fn save_config(workspace: &Workspace, payload: &Value) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let _change = workspace.browser_connection_changes.lock().await;
    let reply = workspace
        .send(
            "/api/database/jsondb/set",
            payload,
            Duration::from_secs(5),
            Some(generation),
        )
        .await;
    if reply.code == 200
        && let Err(reply) = workspace.with_browser_endpoint(generation, |endpoint| *endpoint = None)
    {
        return reply;
    }
    reply
}

async fn probe_saved(
    workspace: &Workspace,
    generation: u64,
) -> Result<(Option<Endpoint>, Value), Reply> {
    let config = read_config(workspace, generation).await?;
    workspace.with_browser_endpoint(generation, |_| ())?;
    let (endpoint, status) = probe(&workspace.client, &config).await;
    workspace.with_browser_endpoint(generation, |saved| *saved = endpoint.clone())?;
    Ok((endpoint, status))
}

pub(crate) async fn browser_endpoint(
    workspace: &Workspace,
    generation: u64,
) -> Result<Endpoint, Reply> {
    if let Some(endpoint) = workspace.with_browser_endpoint(generation, |saved| saved.clone())? {
        return Ok(endpoint);
    }
    let _change = workspace.browser_connection_changes.lock().await;
    if let Some(endpoint) = workspace.with_browser_endpoint(generation, |saved| saved.clone())? {
        return Ok(endpoint);
    }
    let (endpoint, _) = probe_saved(workspace, generation).await?;
    endpoint.ok_or_else(|| {
        Reply::error(
            503,
            "比特浏览器 Local API 未连接，请先启动比特浏览器并在「浏览器 API 配置」中检查连接",
        )
    })
}

pub(crate) async fn tag_exception_window(
    workspace: &Workspace,
    generation: u64,
    endpoint: &Endpoint,
    external_id: &str,
    reason: &str,
) {
    let Some((_, name, setting)) = EXCEPTION_TAGS.iter().find(|entry| entry.0 == reason) else {
        return;
    };
    let external_id = external_id.trim();
    if external_id.is_empty() || workspace.session_generation().ok() != Some(generation) {
        return;
    }
    let diagnostics = workspace
        .send(
            "/api/diagnostics/get",
            &json!({}),
            Duration::from_secs(3),
            Some(generation),
        )
        .await;
    if diagnostics.code == 200 && diagnostics.data[*setting] == false {
        return;
    }
    let tag_window = async {
        if workspace.session_generation().ok()? != generation {
            return None;
        }
        let client = &workspace.client;
        let tags = endpoint.tags(client).await?;
        let id = if let Some(id) = exception_tag_id(&tags, name) {
            id.to_owned()
        } else {
            if workspace.session_generation().ok()? != generation {
                return None;
            }
            let created = endpoint
                .post(
                    client,
                    "/browserTag/create",
                    &json!({"tagName": name, "tagColor": EXCEPTION_TAG_COLOR}),
                    TIMEOUT,
                )
                .await
                .ok()?;
            if let Some(id) = created["id"]
                .as_str()
                .or_else(|| created.as_str())
                .map(str::trim)
                .filter(|id| !id.is_empty())
            {
                id.to_owned()
            } else {
                exception_tag_id(&endpoint.tags(client).await?, name)?.to_owned()
            }
        };
        if workspace.session_generation().ok()? != generation {
            return None;
        }
        endpoint
            .post(
                client,
                "/browserTag/updateRelation",
                &json!({"browserId": external_id, "addTagIds": [id], "removeTagIds": []}),
                TIMEOUT,
            )
            .await
            .ok()
    };
    let _ = tokio::time::timeout(Duration::from_secs(8), tag_window).await;
}

fn exception_tag_id<'a>(tags: &'a [Value], name: &str) -> Option<&'a str> {
    tags.iter().find_map(|tag| {
        let id = tag["id"].as_str()?.trim();
        let tag_name = tag["tagName"].as_str()?.trim();
        (tag_name == name && !id.is_empty()).then_some(id)
    })
}

pub(crate) async fn clear_exception_tags(workspace: &Workspace) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let cleared = workspace
        .send(
            "/api/browser/clearExceptionTags",
            &json!({}),
            Duration::from_secs(5),
            Some(generation),
        )
        .await;
    if cleared.code != 200 {
        return cleared;
    }
    let removed = tokio::time::timeout(
        Duration::from_secs(45),
        remove_bitbrowser_tags(workspace, generation),
    )
    .await
    .ok()
    .flatten()
    .unwrap_or_default();
    workspace.current_reply(
        generation,
        Reply::data(json!({"implemented":true,"removed":removed})),
    )
}

async fn remove_bitbrowser_tags(workspace: &Workspace, generation: u64) -> Option<usize> {
    let endpoint = browser_endpoint(workspace, generation).await.ok()?;
    let tags = endpoint.tags(&workspace.client).await?;
    let mut seen = HashSet::new();
    let ids: Vec<_> = tags
        .iter()
        .filter_map(|tag| {
            let name = tag["tagName"].as_str()?.trim();
            let id = tag["id"].as_str()?.trim();
            (EXCEPTION_TAGS.iter().any(|entry| entry.1 == name)
                && !id.is_empty()
                && seen.insert(id))
            .then_some(id)
        })
        .collect();
    if !ids.is_empty() && workspace.session_generation().ok()? == generation {
        endpoint
            .post(
                &workspace.client,
                "/browserTag/delete",
                &json!({"ids":ids}),
                TIMEOUT,
            )
            .await
            .ok()?;
        return Some(ids.len());
    }
    Some(0)
}

pub(crate) async fn status(workspace: &Workspace, draft: Option<&Value>) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let draft = match draft
        .map(|draft| serde_json::from_value::<Config>(draft.clone()))
        .transpose()
    {
        Ok(value) => value.filter(|config| !config.empty()),
        Err(_) => return Reply::error(400, "浏览器 API 配置无效"),
    };
    let status = if let Some(draft) = draft {
        probe(&workspace.client, &draft).await.1
    } else {
        let _change = workspace.browser_connection_changes.lock().await;
        match probe_saved(workspace, generation).await {
            Ok((_, status)) => status,
            Err(reply) => return reply,
        }
    };
    workspace.current_reply(generation, Reply::data(status))
}

pub(crate) async fn sync(workspace: &Workspace) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let _change = workspace.catalog_changes.lock().await;
    let (endpoint, status) = {
        let _change = workspace.browser_connection_changes.lock().await;
        match probe_saved(workspace, generation).await {
            Ok(probe) => probe,
            Err(reply) => return reply,
        }
    };
    let synced = endpoint.is_some();
    let reply = if let Some(endpoint) = endpoint {
        let groups = match collect_groups(&workspace.client, &endpoint).await {
            Ok(groups) => groups,
            Err(message) => return workspace.current_reply(generation, Reply::error(502, message)),
        };
        workspace
            .send(
                "/api/browser/syncCatalog",
                &json!({"groups":groups}),
                TIMEOUT,
                Some(generation),
            )
            .await
    } else {
        workspace
            .send(
                "/api/manager/getGroupList",
                &json!({}),
                Duration::from_secs(5),
                Some(generation),
            )
            .await
    };
    if reply.code != 200 {
        return reply;
    }
    workspace
        .browsers
        .remember_external_windows(generation, &reply.data);
    workspace.current_reply(
        generation,
        Reply::data(json!({
            "synced": synced,
            "available": status["available"],
            "baseUrl": status["baseUrl"],
            "message": status["message"],
            "groups": reply.data,
        })),
    )
}

async fn collect_groups(client: &Client, endpoint: &Endpoint) -> Result<Vec<Value>, String> {
    let groups = endpoint
        .pages(
            client,
            GROUPS,
            json!({"all":true}),
            |group: &BrowserGroup| group.id.as_deref(),
        )
        .await
        .map_err(|error| format!("获取比特浏览器分组列表失败：{error}"))?;
    stream::iter(groups.into_iter().map(|group| async move {
        let id = group
            .id
            .as_deref()
            .expect("catalog pages require an ID")
            .trim();
        let name = group.group_name.unwrap_or_default();
        let windows = endpoint
            .pages(
                client,
                WINDOWS,
                json!({"groupId":id}),
                |window: &BrowserWindow| window.id.as_deref(),
            )
            .await
            .map_err(|error| format!("获取分组「{name}」窗口列表失败：{error}"))?;
        let windows: Vec<_> = windows
            .into_iter()
            .map(|window| {
                json!({
                    "externalId":window.id.as_deref().expect("catalog pages require an ID").trim(),
                    "name":window.name.unwrap_or_default(),
                    "seq":window.seq.unwrap_or_default(),
                })
            })
            .collect();
        Ok(json!({"externalId":id,"name":name,"windows":windows}))
    }))
    .buffered(8)
    .try_collect()
    .await
}

#[cfg(test)]
mod tests;
