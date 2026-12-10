use std::{future, sync::Arc};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::watch;

use crate::{bitbrowser, browser, client::Workspace, collection, tasks};

#[derive(Clone)]
pub struct DocumentLifetime(watch::Sender<bool>);

impl Default for DocumentLifetime {
    fn default() -> Self {
        Self(watch::channel(false).0)
    }
}

impl DocumentLifetime {
    pub fn committed(&self) {
        // Publish a new document version while the workbench window is open.
        self.0.send_if_modified(|closed| !*closed);
    }

    pub fn close(&self) {
        self.0.send_replace(true);
    }

    pub fn capture(&self) -> Option<DocumentCall> {
        let receiver = self.0.subscribe();
        if *receiver.borrow() {
            return None;
        }
        Some(DocumentCall(receiver))
    }
}

#[derive(Clone)]
pub struct DocumentCall(watch::Receiver<bool>);

tokio::task_local! {
    static DOCUMENT_CALL: DocumentCall;
}

impl DocumentCall {
    pub fn is_current(&self) -> bool {
        matches!(self.0.has_changed(), Ok(false))
    }

    pub async fn left(mut self) {
        let _ = self.0.changed().await;
    }

    pub async fn run<T>(self, call: impl Future<Output = T>) -> T {
        DOCUMENT_CALL.scope(self, call).await
    }
}

pub(crate) fn document_is_current() -> bool {
    DOCUMENT_CALL
        .try_with(DocumentCall::is_current)
        .unwrap_or(true)
}

pub(crate) async fn document_left() {
    match DOCUMENT_CALL.try_with(Clone::clone) {
        Ok(document) => document.left().await,
        Err(_) => future::pending().await,
    }
}

pub fn trusted_page(page: &str) -> bool {
    matches!(
        page,
        "http://mygo.localhost/"
            | "http://mygo.localhost/index.html"
            | "mygo://localhost/"
            | "mygo://localhost/index.html"
    )
}

#[derive(Deserialize)]
pub struct Call {
    pub page: String,
    pub id: u64,
    pub method: String,
    pub args: Vec<Value>,
}

impl Call {
    pub fn parse(source: &str, message: &str) -> Option<Self> {
        if !trusted_page(source) {
            return None;
        }
        let call: Self = serde_json::from_str(message).ok()?;
        (call.page.len() == 32
            && call.page.bytes().all(|byte| byte.is_ascii_hexdigit())
            && call.id > 0
            && call.id < (1 << 53)
            && call.method.starts_with("Workspace."))
        .then_some(call)
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Reply {
    pub code: u16,
    #[serde(
        default,
        deserialize_with = "default_when_null",
        skip_serializing_if = "String::is_empty"
    )]
    pub message: String,
    #[serde(default)]
    pub data: Value,
    #[serde(
        default,
        deserialize_with = "default_when_null",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub retryable: bool,
}

pub(crate) fn default_when_null<'de, T: Deserialize<'de> + Default, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

impl Reply {
    pub fn error(code: u16, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: Value::Null,
            retryable: matches!(code, 500 | 502..=504),
        }
    }

    pub fn data(data: Value) -> Self {
        Self {
            data,
            ..Self::error(200, "")
        }
    }
}

pub async fn invoke(workspace: &Arc<Workspace>, call: &Call) -> Reply {
    match (call.method.as_str(), call.args.as_slice()) {
        ("Workspace.Request", [Value::String(action), payload]) => {
            workspace.request(action, payload).await
        }
        ("Workspace.LiveLotteryRunStatus", []) => workspace.run_status().await,
        ("Workspace.StartBoundLiveTasks", [Value::Array(accounts)]) => {
            tasks::start_bound(workspace, accounts).await
        }
        (
            "Workspace.StartLiveTasksUsingGroupCollection",
            [
                Value::Array(accounts),
                Value::String(kind),
                Value::Array(cookies),
            ],
        ) => collection::start_with_group(workspace, accounts, kind, cookies).await,
        (
            "Workspace.StartLiveTasksUsingGroupCollection",
            [Value::Array(accounts), Value::String(kind), Value::Null],
        ) => collection::start_with_group(workspace, accounts, kind, &[]).await,
        ("Workspace.LotteryCollectionStatus", []) => workspace.collection.status(workspace, false),
        ("Workspace.StartLotteryCollection", [Value::Array(cookies)]) => {
            collection::start_manual(workspace, cookies)
        }
        ("Workspace.StartLotteryCollection", [Value::Null]) => {
            collection::start_manual(workspace, &[])
        }
        ("Workspace.CheckLotteryCookies", [Value::Array(cookies)]) => {
            collection::check_cookies(workspace, cookies).await
        }
        ("Workspace.CheckLotteryCookies", [Value::Null]) => {
            collection::check_cookies(workspace, &[]).await
        }
        ("Workspace.ImportCollectionCookiesFromGroups", [Value::Array(groups)]) => {
            collection::import_cookies(workspace, groups).await
        }
        ("Workspace.ImportCollectionCookiesFromGroups", [Value::Null]) => {
            collection::import_cookies(workspace, &[]).await
        }
        ("Workspace.StopLotteryCollection", []) => workspace.collection.status(workspace, true),
        ("Workspace.SetLotteryCollectionThreadCount", [value]) if value.is_number() => workspace
            .collection
            .threads(workspace, value.as_f64().unwrap_or(1.0)),
        ("Workspace.SetLotteryCollectionScope", [Value::String(scope)]) => {
            workspace.collection.scope(workspace, scope)
        }
        ("Workspace.SetScheduledCollectionCookies", [Value::Array(cookies)]) => {
            tasks::set_collection_cookies(workspace, cookies)
        }
        ("Workspace.SetScheduledCollectionCookies", [Value::Null]) => {
            tasks::set_collection_cookies(workspace, &[])
        }
        ("Workspace.TakeAutoImportedCollectionCookies", []) => {
            collection::take_auto_imported_cookies(workspace)
        }
        ("Workspace.StopLiveLotteryTask", [id]) if id.is_i64() => {
            tasks::stop_task(workspace, id.as_i64().unwrap_or_default()).await
        }
        ("Workspace.StopAllLiveLotteryTasks", []) => tasks::stop_all(workspace).await,
        ("Workspace.StopSelectedLiveLotteryTasks", [batch, Value::Array(windows)])
            if batch.is_i64() =>
        {
            tasks::stop_selected(workspace, batch.as_i64().unwrap_or_default(), windows).await
        }
        ("Workspace.CheckBrowserRuntime", []) => bitbrowser::status(workspace, None).await,
        ("Workspace.CheckBrowserApiStatus", [draft]) if draft.is_object() => {
            bitbrowser::status(workspace, Some(draft)).await
        }
        ("Workspace.SyncBrowserCatalog", []) => bitbrowser::sync(workspace).await,
        ("Workspace.ClearExceptionTags", []) => bitbrowser::clear_exception_tags(workspace).await,
        ("Workspace.ArrangeAccountWindows", [layout]) if layout.is_object() => {
            browser::arrange(workspace, layout).await
        }
        ("Workspace.ReadAccountBackpack", [window]) if window.is_i64() => {
            browser::read_backpack(workspace, window.as_i64().unwrap()).await
        }
        (
            "Workspace.ClearBackpackGifts",
            [window, Value::String(input), names, Value::Bool(close)],
        ) if window.is_i64() && (names.is_array() || names.is_null()) => {
            browser::clear_backpack(
                workspace,
                window.as_i64().unwrap(),
                input,
                names.as_array().map_or(&[], Vec::as_slice),
                *close,
            )
            .await
        }
        ("Workspace.RemoveTaskWindows", [Value::Array(windows)]) => {
            browser::remove_task_windows(workspace, windows).await
        }
        ("Workspace.OpenAccountBrowser", [window]) if window.is_i64() => {
            browser::open(workspace, window.as_i64().unwrap_or_default(), None).await
        }
        (
            method @ ("Workspace.OpenAccountPage" | "Workspace.OpenAccountRoom"),
            [window, Value::String(url)],
        ) if window.is_i64() => {
            let page = Some((url.as_str(), method == "Workspace.OpenAccountRoom"));
            browser::open(workspace, window.as_i64().unwrap_or_default(), page).await
        }
        ("Workspace.LiveTaskConcurrency", []) => workspace.task_concurrency(),
        ("Workspace.SetLiveTaskConcurrency", [value]) if value.is_number() => {
            workspace
                .set_task_concurrency(value.as_f64().unwrap_or_default())
                .await
        }
        ("Workspace.CheckBeijingTime", []) => check_beijing_time(workspace).await,
        ("Workspace.RestoreRememberedPassword", [Value::String(user), Value::String(cipher)]) => {
            #[cfg(windows)]
            if let Ok(password) = crate::password::recover(user, cipher) {
                return Reply::data(Value::String(password));
            }
            #[cfg(not(windows))]
            let _ = (user, cipher);
            Reply::error(422, "无法恢复记住的密码")
        }
        ("Workspace.GetAd", []) => get_ad(workspace).await,
        ("Workspace.SetWindowAutoArrangeConfig", [config]) if config.is_object() => {
            set_window_auto_arrange_config(workspace, config)
        }
        ("Workspace.GetGiftImages", [Value::Array(ids)]) => get_gift_images(workspace, ids).await,
        (
            "Workspace.Request"
            | "Workspace.CheckBrowserRuntime"
            | "Workspace.CheckBrowserApiStatus"
            | "Workspace.SyncBrowserCatalog"
            | "Workspace.ClearExceptionTags"
            | "Workspace.ArrangeAccountWindows"
            | "Workspace.ReadAccountBackpack"
            | "Workspace.ClearBackpackGifts"
            | "Workspace.RemoveTaskWindows"
            | "Workspace.OpenAccountBrowser"
            | "Workspace.OpenAccountPage"
            | "Workspace.OpenAccountRoom"
            | "Workspace.LiveLotteryRunStatus"
            | "Workspace.StartBoundLiveTasks"
            | "Workspace.StartLiveTasksUsingGroupCollection"
            | "Workspace.LotteryCollectionStatus"
            | "Workspace.StartLotteryCollection"
            | "Workspace.CheckLotteryCookies"
            | "Workspace.ImportCollectionCookiesFromGroups"
            | "Workspace.StopLotteryCollection"
            | "Workspace.SetLotteryCollectionThreadCount"
            | "Workspace.SetLotteryCollectionScope"
            | "Workspace.SetScheduledCollectionCookies"
            | "Workspace.TakeAutoImportedCollectionCookies"
            | "Workspace.StopLiveLotteryTask"
            | "Workspace.StopAllLiveLotteryTasks"
            | "Workspace.StopSelectedLiveLotteryTasks"
            | "Workspace.LiveTaskConcurrency"
            | "Workspace.SetLiveTaskConcurrency"
            | "Workspace.CheckBeijingTime"
            | "Workspace.GetAd"
            | "Workspace.RestoreRememberedPassword"
            | "Workspace.SetWindowAutoArrangeConfig"
            | "Workspace.GetGiftImages",
            _,
        ) => Reply::error(400, "桌面命令参数无效"),
        _ => Reply::error(503, "此桌面命令尚未迁移"),
    }
}

async fn check_beijing_time(workspace: &Workspace) -> Reply {
    const PRIMARY: &str = "https://f.m.suning.com/api/ct.do";
    const FALLBACK: &str = "http://quan.suning.com/getSysTime.do";
    let timeout = std::time::Duration::from_secs(4);
    if let Ok(resp) = workspace
        .client
        .get(PRIMARY)
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(timeout)
        .send()
        .await
        && resp.status().is_success()
        && let Ok(body) = resp.json::<Value>().await
        && let Some(ms) = body
            .get("currentTime")
            .and_then(|v| v.as_i64().or_else(|| v.as_str()?.parse().ok()))
    {
        return Reply::data(serde_json::json!({ "serverTime": ms }));
    }
    if let Ok(resp) = workspace
        .client
        .get(FALLBACK)
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(timeout)
        .send()
        .await
        && resp.status().is_success()
        && let Ok(body) = resp.json::<Value>().await
        && let Some(raw) = body.get("sysTime2").and_then(Value::as_str)
        && let Ok(naive) = chrono::NaiveDateTime::parse_from_str(raw.trim(), "%Y-%m-%d %H:%M:%S")
        && let Some(offset) = chrono::FixedOffset::east_opt(8 * 3600)
        && let Some(dt) = naive.and_local_timezone(offset).single()
    {
        return Reply::data(serde_json::json!({ "serverTime": dt.timestamp_millis() }));
    }
    Reply::error(502, "无法获取到北京时间")
}

async fn get_ad(workspace: &Workspace) -> Reply {
    let Ok(generation) = workspace.session_generation() else {
        return Reply::data(serde_json::json!([]));
    };
    let reply = workspace
        .send(
            "/api/database/jsondb/get",
            &serde_json::json!({ "key": "ad_list" }),
            std::time::Duration::from_secs(4),
            Some(generation),
        )
        .await;
    if reply.code == 200 && reply.data.is_array() {
        Reply::data(reply.data)
    } else {
        Reply::data(serde_json::json!([]))
    }
}

fn set_window_auto_arrange_config(workspace: &Workspace, config: &Value) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(generation) => generation,
        Err(reply) => return reply,
    };
    workspace
        .browsers
        .set_auto_arrange_config(generation, config);
    Reply::data(serde_json::json!({ "ok": true }))
}

fn gift_image_cache() -> &'static tokio::sync::Mutex<std::collections::HashMap<String, String>> {
    static CACHE: std::sync::OnceLock<
        tokio::sync::Mutex<std::collections::HashMap<String, String>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| tokio::sync::Mutex::new(std::collections::HashMap::new()))
}

fn collect_gift_images_from_value(
    value: &Value,
    target: &mut std::collections::HashMap<String, String>,
) {
    let Some(gifts) = value.as_array() else {
        return;
    };
    for gift in gifts {
        let id = gift.get("id").and_then(|v| {
            v.as_i64().map(|n| n.to_string()).or_else(|| {
                v.as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
        });
        let Some(id) = id else {
            continue;
        };
        let url = gift
            .pointer("/image/url_list/0")
            .or_else(|| gift.pointer("/icon/url_list/0"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"));
        if let Some(url) = url {
            target.entry(id).or_insert_with(|| url.to_owned());
        }
    }
}

async fn get_gift_images(workspace: &Workspace, ids: &[Value]) -> Reply {
    let requested: Vec<String> = ids
        .iter()
        .filter_map(|v| {
            v.as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        })
        .collect();
    if requested.is_empty() {
        return Reply::data(serde_json::json!({}));
    }
    let mut cache = gift_image_cache().lock().await;
    if cache.is_empty() {
        const URL: &str = "https://live.douyin.com/webcast/gift/base/list/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web";
        if let Ok(resp) = workspace
            .client
            .get(URL)
            .header(reqwest::header::ACCEPT, "application/json")
            .timeout(std::time::Duration::from_secs(5))
            .send()
            .await
            && resp.status().is_success()
            && let Ok(body) = resp.json::<Value>().await
            && let Some(data) = body.get("data")
        {
            if let Some(gifts) = data.get("gifts") {
                collect_gift_images_from_value(gifts, &mut cache);
            }
            if let Some(pages) = data.get("pages").and_then(Value::as_array) {
                for page in pages {
                    if let Some(gifts) = page.get("gifts") {
                        collect_gift_images_from_value(gifts, &mut cache);
                    }
                }
            }
        }
    }
    let mut result = serde_json::Map::new();
    for id in requested {
        if let Some(url) = cache.get(&id) {
            result.insert(id, Value::String(url.clone()));
        }
    }
    Reply::data(Value::Object(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_new_document_expires_queued_calls_and_background_work_keeps_its_own_lifetime() {
        let documents = DocumentLifetime::default();
        let old = documents.capture().unwrap();
        assert!(old.is_current());
        documents.committed();
        assert!(!old.is_current());
        tokio::time::timeout(std::time::Duration::from_secs(1), old.clone().left())
            .await
            .unwrap();
        old.run(async {
            assert!(!document_is_current());
            assert!(tokio::spawn(async { document_is_current() }).await.unwrap());
        })
        .await;
        assert!(documents.capture().unwrap().is_current());
    }

    #[tokio::test]
    async fn a_closed_window_expires_its_last_document_and_declines_further_calls() {
        let documents = DocumentLifetime::default();
        let last = documents.capture().unwrap();
        documents.close();
        documents.committed();
        assert!(documents.capture().is_none());
        assert!(!last.is_current());
        tokio::time::timeout(std::time::Duration::from_secs(1), last.left())
            .await
            .unwrap();
    }

    #[test]
    fn ipc_accepts_only_the_local_main_document_and_safe_request_ids() {
        let message = r#"{"page":"0123456789abcdef0123456789abcdef","id":1,"method":"Workspace.Request","args":["listTemplates",{}]}"#;
        let call = Call::parse("http://mygo.localhost/index.html", message).unwrap();
        assert_eq!(call.id, 1);
        for source in [
            "https://example.test/index.html",
            "http://mygo.localhost.example.test/index.html",
            "http://mygo.localhost:8788/index.html",
            "http://mygo.localhost/frame.html",
            "http://mygo.localhost/index.html?x",
            "http://mygo.localhost/index.html#x",
        ] {
            assert!(Call::parse(source, message).is_none());
        }
        for bad in [
            message.replace("Workspace.Request", "Other.Request"),
            message.replace("0123456789abcdef0123456789abcdef", "short"),
            message.replace("\"id\":1", "\"id\":0"),
            message.replace("\"id\":1", "\"id\":9007199254740992"),
            format!("{message} {{}}"),
        ] {
            assert!(Call::parse("http://mygo.localhost/", &bad).is_none());
        }
    }

    #[tokio::test]
    async fn oversized_local_request_reaches_the_original_body_limit_and_returns_an_error() {
        let input = serde_json::json!({
            "page":"0123456789abcdef0123456789abcdef",
            "id":1,
            "method":"Workspace.Request",
            "args":["setValue",{"key":"sample","value":"x".repeat((1 << 20) + 2048)}],
        });
        let call = Call::parse("http://mygo.localhost/index.html", &input.to_string()).unwrap();
        let workspace = Arc::new(Workspace::local(String::new()).unwrap());
        let reply = invoke(&workspace, &call).await;
        assert_eq!(reply.code, 400);
        assert_eq!(reply.message, "请求数据无效或超过 1 MiB");
    }
}
