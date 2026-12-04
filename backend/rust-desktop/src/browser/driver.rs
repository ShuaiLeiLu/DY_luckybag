use std::{
    collections::HashMap,
    io,
    num::NonZeroI64,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
    sync::{mpsc, oneshot, watch},
    task::JoinHandle,
    time::timeout,
};

use super::network::{
    CollectionMode, CollectionObservation, CollectionResponse, CollectionWatch, LotteryObservation,
    Network, Watch,
};
use reqwest::Url;

const FRAME_LIMIT: usize = 16 << 20;
const QUEUE_SIZE: usize = 64;
pub(super) const START_TIMEOUT: Duration = Duration::from_secs(17);
pub(super) const PAGE_TIMEOUT: Duration = Duration::from_secs(10);
pub(super) const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    Closed,
    Timeout,
    Transient,
    Command,
}

impl Error {
    pub(super) fn retryable_start(self) -> bool {
        matches!(self, Self::Timeout | Self::Transient)
    }
}

type Result<T> = std::result::Result<T, Error>;
type Pending = oneshot::Sender<Result<Value>>;

#[derive(Default)]
struct Object {
    parent: String,
    children: Vec<String>,
    property: Value,
    page: bool,
    unavailable: bool,
    page_lifetime: Option<watch::Sender<()>>,
    context: bool,
    frame_navigation: Option<NonZeroI64>,
}

#[derive(Default)]
struct State {
    closed: bool,
    pending: HashMap<u64, Pending>,
    objects: HashMap<String, Object>,
    tabs: HashMap<String, Vec<String>>,
    network: Network,
}

impl State {
    fn pages(&self, context: &str) -> impl Iterator<Item = &String> {
        self.tabs.get(context).into_iter().flatten()
    }

    fn page_is_blank(&self, page: &str) -> bool {
        self.objects
            .get(page)
            .and_then(|page| page.property.as_str())
            .and_then(|frame| self.objects.get(frame))
            .is_some_and(|frame| frame.property == "about:blank")
    }

    fn page_is_available(&self, page: &str) -> bool {
        self.objects
            .get(page)
            .is_some_and(|object| object.page && !object.unavailable)
    }

    fn watch_page(&mut self, page: &str) -> Option<watch::Receiver<()>> {
        let object = self.objects.get_mut(page)?;
        if !object.page || object.unavailable {
            return None;
        }
        Some(
            object
                .page_lifetime
                .get_or_insert_with(|| watch::channel(()).0)
                .subscribe(),
        )
    }

    fn receive(&mut self, message: &Value) -> bool {
        if let Some(id) = message["id"].as_u64() {
            if let Some(sender) = self.pending.remove(&id) {
                let result = if message["error"].is_null() {
                    Ok(message["result"].clone())
                } else if message["error"]["error"]["message"]
                    .as_str()
                    .is_some_and(super::transient_start_message)
                {
                    Err(Error::Transient)
                } else {
                    Err(Error::Command)
                };
                let _ = sender.send(result);
            }
            return false;
        }
        let Some(parent) = message["guid"].as_str() else {
            return false;
        };
        let params = &message["params"];
        match message["method"].as_str() {
            Some("__create__") => {
                let Some(id) = params["guid"].as_str() else {
                    return false;
                };
                let initializer = &params["initializer"];
                let kind = params["type"].as_str();
                self.network.created(id, kind, initializer);
                if kind == Some("Request") {
                    return false;
                }
                let property = match kind {
                    Some("Playwright") => &initializer["chromium"]["guid"],
                    Some("BrowserType") => &initializer["executablePath"],
                    Some("BrowserContext") => &initializer["requestContext"]["guid"],
                    Some("Page") => &initializer["mainFrame"]["guid"],
                    Some("Frame") => &initializer["url"],
                    Some("Response") => &initializer["status"],
                    _ => &Value::Null,
                };
                self.objects.insert(
                    id.into(),
                    Object {
                        parent: parent.into(),
                        property: property.clone(),
                        page: kind == Some("Page"),
                        context: kind == Some("BrowserContext"),
                        ..Object::default()
                    },
                );
                if let Some(owner) = self.objects.get_mut(parent) {
                    owner.children.push(id.into());
                }
            }
            Some("__adopt__") => {
                let Some(id) = params["guid"].as_str() else {
                    return false;
                };
                if let Some(object) = self.objects.get_mut(id) {
                    let former = std::mem::replace(&mut object.parent, parent.into());
                    let page = object.page;
                    self.unlink(&former, id);
                    if page {
                        self.remove_tab(&former, id);
                    }
                    if let Some(owner) = self.objects.get_mut(parent) {
                        owner.children.push(id.into());
                    }
                }
            }
            Some("__dispose__") => {
                self.network.forget(parent);
                let Some(object) = self.objects.remove(parent) else {
                    return false;
                };
                let mut context_closed = object.context;
                self.unlink(&object.parent, parent);
                if object.page {
                    self.remove_tab(&object.parent, parent);
                }
                if object.context {
                    self.tabs.remove(parent);
                }
                let mut children = object.children;
                while let Some(child) = children.pop() {
                    if let Some(object) = self.objects.remove(&child) {
                        self.network.forget(&child);
                        if object.context {
                            self.tabs.remove(&child);
                        }
                        context_closed |= object.context;
                        children.extend(object.children);
                    }
                }
                return context_closed;
            }
            Some("page") => {
                // Playwright publishes ordinary tabs separately from background Page objects.
                if let Ok(page) = guid(params, "page")
                    && self
                        .objects
                        .get(parent)
                        .is_some_and(|object| object.context)
                    && self
                        .objects
                        .get(page)
                        .is_some_and(|object| object.page && object.parent == parent)
                {
                    self.tabs
                        .entry(parent.into())
                        .or_default()
                        .push(page.into());
                }
            }
            Some("requestFinished") => self.network.finished(params),
            Some("requestFailed") => self.network.failed(params),
            Some(event @ ("close" | "crash")) => {
                if let Some(page) = self.objects.get_mut(parent).filter(|object| object.page) {
                    page.unavailable = true;
                    page.page_lifetime = None;
                    if event == "close"
                        && let Some(tabs) = self.tabs.get_mut(&page.parent)
                    {
                        tabs.retain(|id| id != parent);
                    }
                    if let Some(frame) = page.property.as_str() {
                        self.network.forget_collections(frame);
                    }
                }
            }
            Some("frameDetached") => {
                if let Ok(frame) = guid(params, "frame")
                    && let Some(object) = self.objects.get_mut(frame)
                {
                    object.frame_navigation = None;
                }
            }
            Some("navigated") => {
                let successful = params["error"].is_null();
                let new_document = !params["newDocument"].is_null();
                if successful && let Some(frame) = self.objects.get_mut(parent) {
                    if new_document {
                        frame.frame_navigation = NonZeroI64::new(now_millis());
                    }
                    frame.property = params["url"].clone();
                }
                self.network
                    .navigated(parent, &params["url"], successful, new_document);
            }
            _ => {}
        }
        false
    }

    fn unlink(&mut self, parent: &str, child: &str) {
        if let Some(owner) = self.objects.get_mut(parent)
            && let Some(index) = owner.children.iter().position(|id| id == child)
        {
            owner.children.remove(index);
        }
    }

    fn remove_tab(&mut self, context: &str, page: &str) {
        if let Some(tabs) = self.tabs.get_mut(context) {
            tabs.retain(|id| id != page);
        }
    }

    fn close(&mut self) {
        self.closed = true;
        self.objects.clear();
        self.tabs.clear();
        self.network = Network::default();
        for (_, sender) in self.pending.drain() {
            let _ = sender.send(Err(Error::Closed));
        }
    }
}

type Shared = Arc<Mutex<State>>;

struct Request<'a>(&'a Shared, u64);

impl Drop for Request<'_> {
    fn drop(&mut self) {
        self.0.lock().unwrap().pending.remove(&self.1);
    }
}

pub(super) struct Driver {
    state: Shared,
    tx: mpsc::Sender<Vec<u8>>,
    next_id: AtomicU64,
    reader: JoinHandle<()>,
    writer: JoinHandle<()>,
    _child: Child,
    pub(super) chromium: String,
    pub(super) executable: PathBuf,
}

impl Driver {
    pub(super) fn page_is_available(&self, page: &str) -> bool {
        self.state.lock().unwrap().page_is_available(page)
    }

    pub(super) fn watch_page(&self, page: &str) -> Option<watch::Receiver<()>> {
        self.state.lock().unwrap().watch_page(page)
    }

    pub(super) async fn observe_backpack(
        self: &Arc<Self>,
        page: &str,
        destination: Url,
    ) -> Option<CollectionObservation> {
        self.observe_collection_mode(page, destination, CollectionMode::Backpack)
            .await
    }

    pub(super) async fn observe_account(
        self: &Arc<Self>,
        page: &str,
        destination: Url,
    ) -> Option<CollectionObservation> {
        self.observe_collection_mode(page, destination, CollectionMode::Account)
            .await
    }

    async fn observe_collection_mode(
        self: &Arc<Self>,
        page: &str,
        destination: Url,
        mode: CollectionMode,
    ) -> Option<CollectionObservation> {
        let frame = self.string(page)?;
        let (sender, receiver) = mpsc::channel(16);
        let handle = sender.downgrade();
        let subscribed = {
            let mut state = self.state.lock().unwrap();
            if !state.page_is_available(page) || !state.objects.contains_key(&frame) {
                return None;
            }
            let subscribed = state.network.watching(&frame);
            state.network.watch_collection(
                &frame,
                CollectionWatch::new(page, destination, mode, sender),
            )?;
            subscribed
        };
        let observer = CollectionObservation::new(
            Arc::clone(self),
            page.into(),
            frame,
            mode,
            handle,
            receiver,
        );
        if !subscribed {
            self.lottery_subscription(page, true).await.ok()?;
        }
        Some(observer)
    }

    pub(super) fn collection_active(
        &self,
        frame: &str,
        mode: CollectionMode,
        handle: &mpsc::WeakSender<CollectionResponse>,
    ) -> bool {
        self.state
            .lock()
            .unwrap()
            .network
            .collection_active(frame, mode, handle)
    }

    pub(super) fn collection_document(
        &self,
        frame: &str,
        mode: CollectionMode,
        handle: &mpsc::WeakSender<CollectionResponse>,
        document: u64,
    ) -> bool {
        self.state
            .lock()
            .unwrap()
            .network
            .collection_document(frame, mode, handle, document)
    }

    pub(super) fn remove_collection_watch(
        &self,
        frame: &str,
        mode: CollectionMode,
        handle: &mpsc::WeakSender<CollectionResponse>,
    ) {
        self.state
            .lock()
            .unwrap()
            .network
            .remove_collection(frame, mode, handle);
    }

    pub(super) async fn observe_lottery(
        self: &Arc<Self>,
        page: &str,
        destination: Url,
        room: &str,
        activity: &str,
    ) -> Option<LotteryObservation> {
        self.observe_activity(page, destination, room, Some(activity))
            .await
    }

    pub(super) async fn observe_red_bag(
        self: &Arc<Self>,
        page: &str,
        destination: Url,
        room: &str,
    ) -> Option<LotteryObservation> {
        self.observe_activity(page, destination, room, None).await
    }

    async fn observe_activity(
        self: &Arc<Self>,
        page: &str,
        destination: Url,
        room: &str,
        lottery: Option<&str>,
    ) -> Option<LotteryObservation> {
        let frame = self.string(page)?;
        let (sender, receiver) = mpsc::channel(if lottery.is_some() { 16 } else { 32 });
        let subscribed = {
            let mut state = self.state.lock().unwrap();
            if state.closed || !state.objects.contains_key(&frame) {
                return None;
            }
            let subscribed = state.network.watching(&frame);
            state
                .network
                .watch(&frame, Watch::new(page, destination, room, lottery, sender))?;
            subscribed
        };
        let observation = LotteryObservation::new(self.clone(), page.into(), frame, receiver);
        if !subscribed {
            self.lottery_subscription(page, true).await.ok()?;
        }
        Some(observation)
    }

    pub(super) fn remove_lottery_watch(&self, frame: &str) {
        self.state.lock().unwrap().network.remove_activity(frame);
    }

    pub(super) fn lottery_in_room(&self, frame: &str) -> bool {
        self.state.lock().unwrap().network.in_room(frame)
    }

    pub(super) fn lottery_current_detail(&self, frame: &str, revision: u64) -> bool {
        self.state
            .lock()
            .unwrap()
            .network
            .current_detail(frame, revision)
    }

    pub(super) fn frame_navigated_at(&self, frame: &str) -> Option<i64> {
        Some(
            self.state
                .lock()
                .unwrap()
                .objects
                .get(frame)?
                .frame_navigation?
                .get(),
        )
    }

    pub(super) async fn disable_finished_if_idle(&self, page: &str, frame: &str) {
        let idle = {
            let state = self.state.lock().unwrap();
            state.objects.contains_key(page) && !state.network.watching(frame)
        };
        if idle {
            let _ = self.lottery_subscription(page, false).await;
        }
    }

    async fn lottery_subscription(&self, page: &str, enabled: bool) -> Result<Value> {
        self.call(
            page,
            "updateSubscription",
            json!({"event":"requestFinished","enabled":enabled}),
            CLOSE_TIMEOUT,
        )
        .await
    }

    pub(super) async fn start(
        node: &Path,
        cli: &Path,
        browsers: &Path,
        closed: impl Fn() + Send + 'static,
    ) -> Result<Self> {
        let mut command = Command::new(node);
        command
            .arg(cli)
            .arg("run-driver")
            .env("PLAYWRIGHT_BROWSERS_PATH", browsers)
            .env_remove("PLAYWRIGHT_CLI_PATH")
            .env_remove("PLAYWRIGHT_NODEJS_PATH")
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn().map_err(|_| Error::Closed)?;
        let mut stdout = child.stdout.take().ok_or(Error::Closed)?;
        let mut stdin = child.stdin.take().ok_or(Error::Closed)?;
        let state = Shared::default();
        let (tx, mut rx) = mpsc::channel::<Vec<u8>>(QUEUE_SIZE);
        let reader_state = state.clone();
        let reader = tokio::spawn(async move {
            let mut frame = Vec::new();
            while let Ok(length) = stdout.read_u32_le().await {
                let length = length as usize;
                if length > FRAME_LIMIT {
                    break;
                }
                frame.resize(length, 0);
                if stdout.read_exact(&mut frame).await.is_err() {
                    break;
                }
                let Ok(message) = serde_json::from_slice(&frame) else {
                    break;
                };
                let context_closed = reader_state.lock().unwrap().receive(&message);
                if context_closed {
                    closed();
                }
            }
            reader_state.lock().unwrap().close();
            closed();
        });
        let writer_state = state.clone();
        let writer = tokio::spawn(async move {
            while let Some(frame) = rx.recv().await {
                let write = async {
                    stdin.write_u32_le(frame.len() as u32).await?;
                    stdin.write_all(&frame).await?;
                    Ok::<(), io::Error>(())
                };
                if write.await.is_err() {
                    break;
                }
            }
            writer_state.lock().unwrap().close();
        });
        let mut driver = Self {
            state,
            next_id: AtomicU64::new(1),
            tx,
            reader,
            writer,
            _child: child,
            chromium: String::new(),
            executable: PathBuf::new(),
        };
        let result = driver
            .call(
                "",
                "initialize",
                json!({"sdkLanguage":"javascript"}),
                Duration::from_secs(5),
            )
            .await?;
        let playwright = guid(&result, "playwright")?;
        driver.chromium = driver.string(playwright).ok_or(Error::Command)?;
        driver.executable = driver
            .string(&driver.chromium)
            .ok_or(Error::Command)?
            .into();
        Ok(driver)
    }

    pub(super) async fn call(
        &self,
        object: &str,
        method: &str,
        params: Value,
        deadline: Duration,
    ) -> Result<Value> {
        timeout(deadline, async {
            let permit = self.tx.reserve().await.map_err(|_| Error::Closed)?;
            let id = self.next_id.fetch_add(1, Ordering::Relaxed);
            let frame = serde_json::to_vec(
                &json!({"id":id,"guid":object,"method":method,"params":params,"metadata":{"internal":true}}),
            )
            .map_err(|_| Error::Command)?;
            if frame.len() > FRAME_LIMIT {
                return Err(Error::Command);
            }
            let (sender, receiver) = oneshot::channel();
            {
                let mut state = self.state.lock().unwrap();
                if state.closed {
                    return Err(Error::Closed);
                }
                state.pending.insert(id, sender);
            }
            let _request = Request(&self.state, id);
            permit.send(frame);
            receiver.await.map_err(|_| Error::Closed)?
        })
        .await
        .unwrap_or(Err(Error::Timeout))
    }

    pub(super) fn alive(&self) -> bool {
        !self.state.lock().unwrap().closed
    }

    pub(super) fn contains(&self, object: &str) -> bool {
        self.state.lock().unwrap().objects.contains_key(object)
    }

    pub(super) fn page_is_blank(&self, page: &str) -> bool {
        self.state.lock().unwrap().page_is_blank(page)
    }

    pub(super) fn string(&self, object: &str) -> Option<String> {
        let state = self.state.lock().unwrap();
        Some(state.objects.get(object)?.property.as_str()?.to_owned())
    }

    pub(super) fn status(&self, object: &str) -> Option<u64> {
        self.state
            .lock()
            .unwrap()
            .objects
            .get(object)?
            .property
            .as_u64()
    }

    pub(super) fn first_page(&self, context: &str) -> Option<String> {
        self.state.lock().unwrap().pages(context).next().cloned()
    }

    pub(super) async fn new_page(&self, context: &str) -> Result<String> {
        let result = self
            .call(context, "newPage", json!({}), PAGE_TIMEOUT)
            .await?;
        Ok(guid(&result, "page")?.to_owned())
    }

    #[cfg(test)]
    pub(super) fn page_ids(&self, context: &str) -> Vec<String> {
        self.state.lock().unwrap().pages(context).cloned().collect()
    }

    #[cfg(test)]
    pub(super) fn page_count(&self, context: &str) -> usize {
        self.state.lock().unwrap().pages(context).count()
    }
}

impl Drop for Driver {
    fn drop(&mut self) {
        self.reader.abort();
        self.writer.abort();
    }
}

pub(super) fn guid<'a>(message: &'a Value, key: &str) -> Result<&'a str> {
    message[key]["guid"].as_str().ok_or(Error::Command)
}

pub(super) fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[test]
fn frame_navigation_timestamp_tracks_successful_events_until_detachment() {
    let mut state = State::default();
    state.receive(&json!({"guid":"page","method":"__create__","params":{
        "guid":"child","type":"Frame","initializer":{}
    }}));
    assert_eq!(state.objects["child"].frame_navigation, None);
    let mut event = json!({"guid":"child","method":"navigated","params":{"url":"about:blank","newDocument":{},"error":"fixture"}});
    state.receive(&event);
    assert_eq!(state.objects["child"].frame_navigation, None);
    event["params"].as_object_mut().unwrap().remove("error");
    let before = now_millis();
    state.receive(&event);
    let first_nav = state.objects["child"].frame_navigation.unwrap();
    assert!((before..=now_millis()).contains(&first_nav.get()));
    // Same-document history.replaceState/pushState omits newDocument and keeps the document timestamp intact.
    state.receive(
        &json!({"guid":"child","method":"navigated","params":{"url":"https://live.douyin.com/177"}}),
    );
    assert_eq!(state.objects["child"].frame_navigation, Some(first_nav));
    assert_eq!(
        state.objects["child"].property,
        json!("https://live.douyin.com/177")
    );
    state.receive(
        &json!({"guid":"page","method":"frameDetached","params":{"frame":{"guid":"child"}}}),
    );
    assert_eq!(state.objects["child"].frame_navigation, None);
}

#[cfg(test)]
#[test]
fn lists_announced_tabs_in_order_and_removes_closed_tabs_before_disposal() {
    let mut state = State::default();
    for (parent, id, kind) in [
        ("browser", "context", "BrowserContext"),
        ("browser", "other", "BrowserContext"),
        ("context", "z-first", "Page"),
        ("context", "background", "Page"),
        ("context", "frame", "Frame"),
        ("other", "different", "Page"),
        ("context", "a-second", "Page"),
    ] {
        state.receive(&json!({"guid":parent,"method":"__create__","params":{
            "guid":id,"type":kind,"initializer":{}
        }}));
    }
    state.receive(&json!({"guid":"context","method":"backgroundPage","params":{"page":{"guid":"background"}}}));
    for id in ["a-second", "z-first"] {
        state.receive(&json!({"guid":"context","method":"page","params":{"page":{"guid":id}}}));
    }
    assert_eq!(
        state
            .pages("context")
            .map(String::as_str)
            .collect::<Vec<_>>(),
        ["a-second", "z-first"]
    );
    state.receive(&json!({"guid":"a-second","method":"crash","params":{}}));
    assert_eq!(
        state.pages("context").next().map(String::as_str),
        Some("a-second")
    );
    state.receive(&json!({"guid":"a-second","method":"close","params":{}}));
    assert!(state.objects.contains_key("a-second"));
    assert_eq!(
        state.pages("context").next().map(String::as_str),
        Some("z-first")
    );
    state.receive(&json!({"guid":"z-first","method":"__dispose__","params":{}}));
    assert_eq!(state.pages("context").count(), 0);
    assert_eq!(state.pages("unregistered").count(), 0);
}
