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
        "http://mygo.localhost/" | "http://mygo.localhost/index.html"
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
            | "Workspace.StopLiveLotteryTask"
            | "Workspace.StopAllLiveLotteryTasks"
            | "Workspace.StopSelectedLiveLotteryTasks"
            | "Workspace.LiveTaskConcurrency"
            | "Workspace.SetLiveTaskConcurrency",
            _,
        ) => Reply::error(400, "桌面命令参数无效"),
        _ => Reply::error(503, "此桌面命令尚未迁移"),
    }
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
