mod arrangement;
mod backpack;
mod cookies;
mod driver;
mod network;
mod red_bag;
mod round_window;
mod runtime_bundle;
pub use runtime_bundle::runtime_preparations;
mod scheduled;

use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Mutex as AsyncMutex;

use crate::{
    Reply, Workspace, bitbrowser, bridge,
    client::{BodyError, read_body},
};
pub(crate) use arrangement::arrange;
pub(crate) use backpack::{clear_backpack, read_backpack};
pub(crate) use cookies::{
    AccountCookies, account_cookies, bitbrowser_account_cookie, bitbrowser_account_cookie_detail,
};
use driver::{CLOSE_TIMEOUT, Driver, PAGE_TIMEOUT, START_TIMEOUT, guid};
pub(crate) use network::{
    CollectionObservation, CollectionReply, CollectionResponse, account_status,
    account_status_from_value,
};
pub(crate) use network::{
    LotteryControl, LotteryDraw, LotteryEvent, LotteryObservation, LotteryPanel, LotteryReply,
    LotteryResponse,
};
pub(crate) use red_bag::{RedBagPanel, RedBagRoom, RedBagRoomState};
pub(crate) use scheduled::{ScheduledSources, scheduled_account};

pub(crate) const LIVE_HOME: &str = "https://live.douyin.com/";
const EARLY_VIDEO_PAUSE: &str = include_str!("browser/media-early.js");
const RUNTIME_VERSION: &str = "1.61.1";
const BACKGROUND_ARGS: [&str; 3] = [
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
];

#[derive(Clone)]
struct Runtime {
    storage: PathBuf,
    bundle: PathBuf,
    driver_dir: PathBuf,
    browser_dir: PathBuf,
    node: PathBuf,
    headless: bool,
}

fn storage_root() -> Option<PathBuf> {
    #[cfg(windows)]
    let cache = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let cache = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Caches"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")));
    cache
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("ZhisuanLocal"))
}
impl Runtime {
    fn local(storage: PathBuf) -> Self {
        let bundle = storage.join("PlaywrightRuntime").join(RUNTIME_VERSION);
        let name = if cfg!(windows) { "node.exe" } else { "node" };
        let (driver_dir, browser_dir) = runtime_bundle::directories(&bundle, name);
        let node = driver_dir.join(name);
        Self {
            storage,
            bundle,
            driver_dir,
            browser_dir,
            node,
            headless: false,
        }
    }

    fn browsers(&self) -> PathBuf {
        self.browser_dir.clone()
    }

    async fn start(&self, closed: impl Fn() + Send + 'static) -> Result<Driver, Reply> {
        let cli = self.driver_dir.join("package/cli.js");
        if !runtime_bundle::usable_file(&cli) || !runtime_bundle::usable_file(&self.node) {
            let missing = if runtime_bundle::usable_file(&self.node) {
                &cli
            } else {
                &self.node
            };
            runtime_bundle::DRIVER
                .prepare(&self.bundle, missing)
                .await
                .map_err(runtime_install_error)?;
        }
        if !(runtime_bundle::usable_file(&self.node) && runtime_bundle::usable_file(&cli)) {
            return Err(runtime_unavailable());
        }
        Driver::start(&self.node, &cli, &self.browsers(), closed)
            .await
            .map_err(|_| runtime_unavailable())
    }

    fn profile_directory(&self, id: &str, create: bool) -> Option<PathBuf> {
        let root = self.storage.join("PlaywrightProfiles");
        let path = root.join(id);
        if create {
            std::fs::create_dir_all(&root).ok()?;
        }
        let storage = self.storage.canonicalize().ok()?;
        let canonical_root = root.canonicalize().ok()?;
        if !plain_directory(&root) || canonical_root.parent() != Some(storage.as_path()) {
            return None;
        }
        if create {
            match std::fs::create_dir(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return None,
            }
        }
        (plain_directory(&path)
            && path.canonicalize().ok()?.parent() == Some(canonical_root.as_path()))
        .then_some(path)
    }

    fn has_chromium(&self, executable: &Path) -> bool {
        let Ok(root) = self.browsers().canonicalize() else {
            return false;
        };
        let Ok(executable) = executable.canonicalize() else {
            return false;
        };
        executable.is_file()
            && executable
                .strip_prefix(root)
                .ok()
                .and_then(|relative| relative.components().next())
                .and_then(|component| component.as_os_str().to_str())
                .is_some_and(|directory| directory.starts_with("chromium-"))
    }
}

fn plain_directory(path: &Path) -> bool {
    let Ok(entry) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if entry.file_attributes() & 0x400 != 0 {
            // FILE_ATTRIBUTE_REPARSE_POINT
            return false;
        }
    }
    entry.is_dir() && !entry.is_symlink()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    #[serde(default)]
    profile_id: String,
    #[serde(default)]
    external_id: String,
    #[serde(default)]
    seq: i32,
}

impl Account {
    fn profile(self) -> Result<Profile, Reply> {
        let external = self.external_id.trim();
        if !external.is_empty() {
            return Ok(Profile::BitBrowser(external.into()));
        }
        if self.profile_id.len() == 36
            && self.profile_id.bytes().enumerate().all(|(index, byte)| {
                if matches!(index, 8 | 13 | 18 | 23) {
                    byte == b'-'
                } else {
                    byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
                }
            })
        {
            return Ok(Profile::Local(self.profile_id));
        }
        Err(invalid_profile())
    }
}

#[derive(Clone, Hash, Eq, PartialEq)]
enum Profile {
    Local(String),
    BitBrowser(String),
}

struct Opened {
    generation: u64,
    window: Window,
    driver: Arc<Driver>,
    context: String,
    close_target: Option<String>,
    provider: Option<Provider>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Window {
    id: i64,
    seq: i32,
}

pub(crate) struct AccountTarget {
    profile: Profile,
    window: Window,
}

#[derive(Debug)]
pub(crate) struct OpenError {
    pub(crate) reply: Reply,
    pub(crate) retryable: bool,
}

impl OpenError {
    fn from_driver(cause: driver::Error, reply: Reply) -> Self {
        Self {
            reply,
            retryable: cause.retryable_start(),
        }
    }
}

impl From<Reply> for OpenError {
    fn from(reply: Reply) -> Self {
        Self {
            reply,
            retryable: false,
        }
    }
}

impl From<OpenError> for Reply {
    fn from(error: OpenError) -> Self {
        error.reply
    }
}

fn transient_start_message(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    [
        "timeout",
        "timed out",
        "econnrefused",
        "econnreset",
        "socket hang up",
        "websocket",
        "err_timed_out",
    ]
    .iter()
    .any(|pattern| message.contains(pattern))
}

fn transient_http_open(error: &reqwest::Error) -> bool {
    use std::{error::Error, io::ErrorKind};

    error.is_timeout()
        || std::iter::successors(error.source(), |cause| (*cause).source()).any(|cause| {
            cause.downcast_ref::<std::io::Error>().is_some_and(|cause| {
                matches!(
                    cause.kind(),
                    ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset | ErrorKind::TimedOut
                )
            })
        })
}

impl AccountTarget {
    pub(crate) fn same_profile(&self, other: &Self) -> bool {
        self.profile == other.profile
    }

    pub(crate) fn bitbrowser_id(&self) -> Option<&str> {
        match &self.profile {
            Profile::BitBrowser(id) => Some(id),
            Profile::Local(_) => None,
        }
    }
}

#[derive(Clone)]
pub(crate) struct TaskPage {
    driver: Arc<Driver>,
    id: String,
    context: String,
    provider: Option<Provider>,
}

#[derive(Debug)]
pub(crate) enum RoomNavigationError {
    HttpStatus,
    Navigation,
}

impl TaskPage {
    pub(crate) fn is_open(&self) -> bool {
        self.driver.contains(&self.id)
    }

    pub(crate) fn is_blank(&self) -> bool {
        self.driver.page_is_blank(&self.id)
    }

    pub(crate) fn is_available(&self) -> bool {
        self.driver.page_is_available(&self.id)
    }

    pub(crate) fn unavailable(&self) -> impl Future<Output = ()> + use<> {
        let lifetime = self.driver.watch_page(&self.id);
        async move {
            if let Some(mut lifetime) = lifetime {
                let _ = lifetime.changed().await;
            }
        }
    }

    pub(crate) async fn open_waiting_home(&self, url: &str) {
        if navigate(
            &self.driver,
            &self.id,
            url,
            Duration::from_secs(8),
            "commit",
        )
        .await
        .code
            == 200
        {
            self.bring_to_front().await;
        }
    }

    async fn bring_to_front(&self) {
        let _ = self
            .driver
            .call(&self.id, "bringToFront", json!({}), CLOSE_TIMEOUT)
            .await;
    }

    pub(crate) async fn navigate(
        &self,
        url: &str,
        timeout: Duration,
        pause_video: bool,
    ) -> Result<(), RoomNavigationError> {
        let init_script = if pause_video {
            self.driver
                .call(
                    &self.id,
                    "addInitScript",
                    json!({"source":EARLY_VIDEO_PAUSE}),
                    CLOSE_TIMEOUT,
                )
                .await
                .ok()
        } else {
            None
        };
        let result = navigation_status(&self.driver, &self.id, url, timeout, "load").await;
        if let Some(disposable) = init_script
            .as_ref()
            .and_then(|value| guid(value, "disposable").ok())
        {
            let _ = self
                .driver
                .call(disposable, "dispose", json!({}), CLOSE_TIMEOUT)
                .await;
        }
        match result {
            Ok(Some(status)) if status >= 400 => Err(RoomNavigationError::HttpStatus),
            Ok(_) => {
                self.bring_to_front().await;
                Ok(())
            }
            Err(_) => Err(RoomNavigationError::Navigation),
        }
    }

    pub(crate) async fn close(self) {
        if self.is_open() {
            // The driver may acknowledge the request before reporting the page's
            // lifecycle event. Subscribe before sending, and share one deadline.
            let unavailable = self.unavailable();
            let _ = tokio::time::timeout(CLOSE_TIMEOUT, async {
                if self
                    .driver
                    .call(&self.id, "close", json!({}), CLOSE_TIMEOUT)
                    .await
                    .is_ok()
                {
                    unavailable.await;
                }
            })
            .await;
        }
    }

    pub(crate) async fn observe_lottery(
        &self,
        destination: Url,
        room: &str,
        activity: &str,
    ) -> Option<network::LotteryObservation> {
        self.driver
            .observe_lottery(&self.id, destination, room, activity)
            .await
    }

    pub(crate) async fn observe_red_bag(
        &self,
        destination: Url,
        room: &str,
    ) -> Option<network::LotteryObservation> {
        self.driver
            .observe_red_bag(&self.id, destination, room)
            .await
    }

    pub(crate) async fn observe_account(&self, destination: Url) -> Option<CollectionObservation> {
        self.driver.observe_account(&self.id, destination).await
    }

    pub(crate) async fn has_verification_iframe(&self) -> bool {
        const VERIFY: &str = r#"() => !!document.querySelector('iframe[src^="https://rmc.bytedance.com/verifycenter/captcha/v2"]')"#;
        let Some(frame) = self.driver.string(&self.id) else {
            return false;
        };
        let Ok(result) = self
            .driver
            .call(
                &frame,
                "evaluateExpression",
                json!({"expression":VERIFY,"isFunction":true,"arg":{"value":{"v":"undefined"},"handles":[]}}),
                Duration::from_secs(1),
            )
            .await
        else {
            return false;
        };
        result["value"]["b"] == true
    }

    pub(crate) async fn context_get(&self, endpoint: &Url, body_limit: usize) -> Option<Vec<u8>> {
        self.context_get_with_headers(endpoint, &[], body_limit, Duration::from_secs(6))
            .await
    }

    pub(crate) async fn context_get_with_headers(
        &self,
        endpoint: &Url,
        headers: &[(&str, &str)],
        body_limit: usize,
        timeout: Duration,
    ) -> Option<Vec<u8>> {
        let request = self.driver.string(&self.context)?;
        let header_list: Vec<Value> = headers
            .iter()
            .map(|(name, value)| json!({"name": name, "value": value}))
            .collect();
        let timeout_ms = timeout.as_millis().clamp(1000, 30_000) as u64;
        let params = json!({
            "url": endpoint.as_str(),
            "method": "GET",
            "headers": header_list,
            "maxRedirects": 0,
            "timeout": timeout_ms,
        });
        let driver = self.driver.clone();
        tokio::spawn(async move {
            let result = driver
                .call(
                    &request,
                    "fetch",
                    params,
                    Duration::from_millis(timeout_ms + 1000),
                )
                .await
                .ok()?;
            let response = &result["response"];
            let fetch_uid = response["fetchUid"].as_str()?;
            let key = json!({"fetchUid": fetch_uid});
            let status = response["status"].as_u64();
            let body = if status == Some(200) {
                driver
                    .call(
                        &request,
                        "fetchResponseBody",
                        key.clone(),
                        Duration::from_secs(2),
                    )
                    .await
                    .ok()
            } else {
                None
            };
            let _ = driver
                .call(&request, "disposeAPIResponse", key, CLOSE_TIMEOUT)
                .await;
            body.as_ref()
                .and_then(|value| value["binary"].as_str())
                .filter(|text| text.len() <= body_limit.div_ceil(3) * 4)
                .and_then(|text| STANDARD.decode(text).ok())
                .filter(|bytes| bytes.len() <= body_limit)
        })
        .await
        .ok()?
    }

    pub(crate) fn tag_exception(
        &self,
        workspace: &Arc<Workspace>,
        generation: u64,
        tag: &'static str,
    ) {
        if let Some(provider) = self.provider.clone() {
            let workspace = Arc::clone(workspace);
            tokio::spawn(async move {
                bitbrowser::tag_exception_window(
                    &workspace,
                    generation,
                    &provider.endpoint,
                    &provider.id,
                    tag,
                )
                .await;
            });
        }
    }
}

impl Opened {
    async fn disconnect(&self) -> bool {
        let Some(target) = self.close_target.as_deref() else {
            return true;
        };
        !self.driver.contains(target)
            || self
                .driver
                .call(target, "close", json!({}), CLOSE_TIMEOUT)
                .await
                .is_ok()
            || !self.driver.contains(target)
    }

    async fn close(&self) -> bool {
        let close_provider = async {
            if let Some(provider) = &self.provider {
                Some(provider.close().await)
            } else {
                None
            }
        };
        let (disconnected, provider_closed) =
            futures_util::future::join(self.disconnect(), close_provider).await;
        provider_closed.unwrap_or(disconnected)
    }

    async fn open_page(&self, new_tab: bool, start: bool, url: &str) -> Reply {
        let existing = (start || !new_tab)
            .then(|| self.driver.first_page(&self.context))
            .flatten();
        let created = existing.is_none();
        let page = match existing {
            Some(page) => page,
            None => match self.driver.new_page(&self.context).await {
                Ok(page) => page,
                Err(_) => return navigation_failed(),
            },
        };
        if new_tab || start || created {
            let result = navigate(&self.driver, &page, url, Duration::from_secs(8), "commit").await;
            if result.code != 200 {
                return result;
            }
        }
        if self
            .driver
            .call(&page, "bringToFront", json!({}), CLOSE_TIMEOUT)
            .await
            .is_err()
        {
            return Reply::data(json!({
                "success":true,"focused":false,"focusError":"浏览器页面已打开，但置前台失败"
            }));
        }
        opened_successfully()
    }
}

async fn navigate(
    driver: &Driver,
    page: &str,
    url: &str,
    timeout: Duration,
    wait_until: &str,
) -> Reply {
    match navigation_status(driver, page, url, timeout, wait_until).await {
        Ok(Some(status)) if status >= 400 => {
            Reply::error(502, format!("直播间返回 HTTP {status}，未加载到有效页面"))
        }
        Ok(_) => Reply::data(Value::Null),
        Err(reply) => reply,
    }
}

async fn navigation_status(
    driver: &Driver,
    page: &str,
    url: &str,
    timeout: Duration,
    wait_until: &str,
) -> Result<Option<u64>, Reply> {
    let Some(frame) = driver.string(page) else {
        return Err(navigation_failed());
    };
    let Ok(result) = driver
        .call(
            &frame,
            "goto",
            json!({"url":url,"waitUntil":wait_until,"timeout":timeout.as_millis()}),
            timeout + Duration::from_secs(2),
        )
        .await
    else {
        return Err(navigation_failed());
    };
    Ok(guid(&result, "response")
        .ok()
        .and_then(|id| driver.status(id)))
}

type Slot = Arc<AsyncMutex<Option<Opened>>>;

#[derive(Default)]
struct Profiles {
    stopped: bool,
    slots: HashMap<(i64, Profile), Slot>,
    arrangement: arrangement::Registry,
}

impl Profiles {
    fn key(&self, profile: &Profile, generation: u64) -> Option<(i64, Profile)> {
        let owner = self.arrangement.owner_for(generation)?;
        (!self.stopped).then(|| (owner, profile.clone()))
    }
}

#[derive(Default)]
pub(crate) struct Pool {
    runtime: Option<Runtime>,
    driver: AsyncMutex<Option<Arc<Driver>>>,
    profiles: Mutex<Profiles>,
    automatic: Mutex<arrangement::Automatic>,
    arranging: AsyncMutex<()>,
}

impl Pool {
    pub(crate) fn local() -> Self {
        let runtime = storage_root().map(Runtime::local);
        Self {
            runtime,
            ..Self::default()
        }
    }

    async fn driver(self: &Arc<Self>) -> Result<Arc<Driver>, Reply> {
        let runtime = self.runtime.as_ref().ok_or_else(runtime_unavailable)?;
        let mut driver = self.driver.lock().await;
        if let Some(driver) = driver.as_ref().filter(|driver| driver.alive()) {
            return Ok(driver.clone());
        }
        let pool = Arc::downgrade(self);
        let started = Arc::new(
            runtime
                .start(move || {
                    if let Some(pool) = pool.upgrade() {
                        pool.windows_changed();
                    }
                })
                .await?,
        );
        *driver = Some(started.clone());
        Ok(started)
    }

    pub(crate) async fn shutdown(&self) {
        let slots: Vec<_> = {
            let mut profiles = self.profiles.lock().unwrap();
            profiles.stopped = true;
            profiles.arrangement = arrangement::Registry::default();
            profiles.slots.drain().map(|(_, slot)| slot).collect()
        };
        self.automatic.lock().unwrap().clear();
        let _arranging = self.arranging.lock().await;
        let mut closes: FuturesUnordered<_> = slots
            .into_iter()
            .map(|slot| async move {
                let mut opened = slot.lock().await;
                if let Some(browser) = opened.take() {
                    browser.close().await;
                }
            })
            .collect();
        while closes.next().await.is_some() {}
        self.driver.lock().await.take();
    }

    async fn close_window(
        self: &Arc<Self>,
        workspace: &Workspace,
        generation: u64,
        profile: &Profile,
    ) -> bool {
        if !self.active(workspace, generation) {
            return false;
        }
        if let Some(slot) = self.existing_slot(profile, generation) {
            let mut opened = slot.lock().await;
            if !self.active(workspace, generation) {
                return false;
            }
            if self
                .resume_opened(workspace, generation, &mut opened)
                .await
                .is_err()
                || !self.active(workspace, generation)
            {
                return false;
            }
            if let Some(browser) = opened.take() {
                return browser.close().await;
            }
        }
        if let Profile::BitBrowser(id) = profile
            && let Ok(provider) = Provider::load(workspace, generation, id).await
            && self.active(workspace, generation)
        {
            return provider.close().await;
        }
        true
    }

    fn slot(&self, profile: &Profile, generation: u64) -> Result<Slot, Reply> {
        let mut profiles = self.profiles.lock().unwrap();
        let key = profiles
            .key(profile, generation)
            .ok_or_else(session_changed)?;
        Ok(profiles.slots.entry(key).or_default().clone())
    }

    fn existing_slot(&self, profile: &Profile, generation: u64) -> Option<Slot> {
        let profiles = self.profiles.lock().unwrap();
        let key = profiles.key(profile, generation)?;
        profiles.slots.get(&key).cloned()
    }

    async fn resume_opened(
        self: &Arc<Self>,
        workspace: &Workspace,
        generation: u64,
        opened: &mut Option<Opened>,
    ) -> Result<(), Reply> {
        let Some(browser) = opened.as_mut() else {
            return Ok(());
        };
        if !browser.driver.contains(&browser.context) {
            // The original desktop discarded disconnected handles before reopening a profile.
            *opened = None;
            return Ok(());
        }
        if browser.generation == generation {
            return Ok(());
        }
        if let Some(previous) = &browser.provider {
            let provider = Provider::load(workspace, generation, &previous.id).await?;
            if !self.active(workspace, generation) {
                return Err(session_changed());
            }
            if provider.endpoint != previous.endpoint {
                opened.take().unwrap().disconnect().await;
                return Ok(());
            }
            browser.provider = Some(provider);
        }
        browser.generation = generation;
        self.windows_changed();
        Ok(())
    }

    pub(crate) async fn task_page(
        self: &Arc<Self>,
        workspace: &Workspace,
        generation: u64,
        account: &AccountTarget,
    ) -> Result<TaskPage, OpenError> {
        self.profile_page(workspace, generation, account).await
    }

    async fn profile_page(
        self: &Arc<Self>,
        workspace: &Workspace,
        generation: u64,
        account: &AccountTarget,
    ) -> Result<TaskPage, OpenError> {
        self.remember_window(generation, &account.profile, account.window);
        let slot = self.slot(&account.profile, generation)?;
        let mut opened = slot.lock().await;
        if !self.active(workspace, generation) {
            return Err(session_changed().into());
        }
        self.resume_opened(workspace, generation, &mut opened)
            .await?;
        let mut started = opened.is_none();
        if started {
            *opened = Some(
                self.start(
                    workspace,
                    generation,
                    account.profile.clone(),
                    account.window,
                )
                .await?,
            );
        }
        if !self.active(workspace, generation) {
            if started {
                opened.take().unwrap().close().await;
            }
            return Err(session_changed().into());
        }
        let id = {
            let browser = opened.as_ref().unwrap();
            if started && let Some(page) = browser.driver.first_page(&browser.context) {
                Ok(page)
            } else {
                browser.driver.new_page(&browser.context).await
            }
        };
        let id = match id {
            Ok(id) => id,
            Err(_) if !started => {
                // An existing CDP-attached browser may have exited after its last tab closed;
                // discard the stale handle and reopen cleanly once.
                opened.take().unwrap().close().await;
                if !self.active(workspace, generation) {
                    return Err(session_changed().into());
                }
                started = true;
                let fresh = self
                    .start(
                        workspace,
                        generation,
                        account.profile.clone(),
                        account.window,
                    )
                    .await?;
                let id = if let Some(page) = fresh.driver.first_page(&fresh.context) {
                    page
                } else {
                    match fresh.driver.new_page(&fresh.context).await {
                        Ok(page) => page,
                        Err(cause) => {
                            fresh.close().await;
                            return Err(OpenError::from_driver(cause, navigation_failed()));
                        }
                    }
                };
                *opened = Some(fresh);
                id
            }
            Err(cause) => {
                opened.take().unwrap().close().await;
                return Err(OpenError::from_driver(cause, navigation_failed()));
            }
        };
        let browser = opened.as_mut().unwrap();
        let driver = browser.driver.clone();
        if !self.active(workspace, generation) {
            if started {
                opened.take().unwrap().close().await;
            } else {
                let _ = driver.call(&id, "close", json!({}), CLOSE_TIMEOUT).await;
            }
            return Err(session_changed().into());
        }
        let identified = browser.window.id == 0 && account.window.id > 0;
        if identified {
            browser.window = account.window;
        }
        let page = TaskPage {
            driver,
            id,
            context: browser.context.clone(),
            provider: browser.provider.clone(),
        };
        drop(opened);
        if identified || (started && account.window.id > 0) {
            self.windows_changed();
        }
        Ok(page)
    }

    async fn open(
        self: &Arc<Self>,
        workspace: &Workspace,
        generation: u64,
        profile: Profile,
        window: Window,
        url: &str,
        new_tab: bool,
    ) -> Reply {
        let slot = match self.slot(&profile, generation) {
            Ok(slot) => slot,
            Err(reply) => return reply,
        };
        let mut opened = slot.lock().await;
        if !self.active(workspace, generation) {
            return session_changed();
        }
        if new_tab && let Profile::BitBrowser(id) = &profile {
            let provider = match Provider::load(workspace, generation, id).await {
                Ok(provider) => provider,
                Err(reply) => return reply,
            };
            if !self.active(workspace, generation) {
                return session_changed();
            }
            let reply = match provider.open(Some(url)).await {
                Ok(data) => match provider.debug_endpoint(&data, false).await {
                    Ok(_) => opened_successfully(),
                    Err(error) => error.reply,
                },
                Err(error) => error.reply,
            };
            return if self.active(workspace, generation) {
                reply
            } else {
                session_changed()
            };
        }
        if let Err(reply) = self.resume_opened(workspace, generation, &mut opened).await {
            return reply;
        }
        let start = opened.is_none();
        if start {
            match self.start(workspace, generation, profile, window).await {
                Ok(browser) => *opened = Some(browser),
                Err(error) => return workspace.current_reply(generation, error.reply),
            }
        }
        let reply = if self.active(workspace, generation) {
            opened
                .as_ref()
                .unwrap()
                .open_page(new_tab, start, url)
                .await
        } else {
            session_changed()
        };
        if !self.active(workspace, generation) {
            if start {
                opened.take().unwrap().close().await;
            }
            return session_changed();
        }
        let browser = opened.as_mut().unwrap();
        let changed = start || browser.window != window;
        browser.window = window;
        drop(opened);
        if changed {
            self.windows_changed();
        }
        reply
    }

    fn active(&self, workspace: &Workspace, generation: u64) -> bool {
        bridge::document_is_current()
            && workspace.session_generation().ok() == Some(generation)
            && !self.profiles.lock().unwrap().stopped
    }

    async fn start(
        self: &Arc<Self>,
        workspace: &Workspace,
        generation: u64,
        profile: Profile,
        window: Window,
    ) -> Result<Opened, OpenError> {
        let driver = self.driver().await?;
        if !self.active(workspace, generation) {
            return Err(session_changed().into());
        }
        match profile {
            Profile::Local(id) => {
                let runtime = self.runtime.as_ref().ok_or_else(runtime_unavailable)?;
                runtime_bundle::BROWSERS
                    .prepare(&runtime.bundle, &driver.executable)
                    .await
                    .map_err(runtime_install_error)?;
                if !runtime.has_chromium(&driver.executable) {
                    return Err(runtime_unavailable().into());
                }
                let directory = runtime
                    .profile_directory(&id, true)
                    .ok_or_else(|| Reply::error(500, "无法使用本机浏览器资料目录"))?;
                let params = json!({
                    "userDataDir":directory,"headless":runtime.headless,"channel":"chromium",
                    "args":BACKGROUND_ARGS,"timeout":15000
                });
                let result = driver
                    .call(
                        &driver.chromium,
                        "launchPersistentContext",
                        params,
                        START_TIMEOUT,
                    )
                    .await
                    .map_err(|cause| {
                        OpenError::from_driver(
                            cause,
                            Reply::error(500, "无法打开 Playwright Chromium 窗口"),
                        )
                    })?;
                let context = guid(&result, "context")
                    .map_err(|_| runtime_unavailable())?
                    .to_owned();
                Ok(Opened {
                    generation,
                    window,
                    driver,
                    close_target: Some(context.clone()),
                    context,
                    provider: None,
                })
            }
            Profile::BitBrowser(id) => {
                let provider = Provider::load(workspace, generation, &id).await?;
                if !self.active(workspace, generation) {
                    return Err(session_changed().into());
                }
                let data = provider.open(None).await?;
                let endpoint = match provider.debug_endpoint(&data, true).await {
                    Ok(endpoint) => endpoint,
                    Err(reply) => {
                        provider.close().await;
                        return Err(reply);
                    }
                };
                let mut opened = Opened {
                    generation,
                    window,
                    driver,
                    context: String::new(),
                    close_target: None,
                    provider: Some(provider),
                };
                let connected = if self.active(workspace, generation) {
                    opened.connect(endpoint).await
                } else {
                    Err(session_changed().into())
                };
                if let Err(reply) = connected {
                    opened.close().await;
                    return Err(reply);
                }
                Ok(opened)
            }
        }
    }
}

impl Opened {
    async fn connect(&mut self, endpoint: Url) -> Result<(), OpenError> {
        let connect_error = || Reply::error(502, "无法连接比特浏览器窗口");
        let result = self
            .driver
            .call(
                &self.driver.chromium,
                "connectOverCDP",
                json!({"endpointURL":endpoint.as_str(),"timeout":15000}),
                START_TIMEOUT,
            )
            .await
            .map_err(|cause| OpenError::from_driver(cause, connect_error()))?;
        let browser = guid(&result, "browser").map_err(|_| connect_error())?;
        self.close_target = Some(browser.into());
        self.context = match guid(&result, "defaultContext") {
            Ok(context) => context.into(),
            Err(_) => {
                let result = self
                    .driver
                    .call(browser, "newContext", json!({}), PAGE_TIMEOUT)
                    .await
                    .map_err(|cause| OpenError::from_driver(cause, connect_error()))?;
                guid(&result, "context")
                    .map_err(|_| connect_error())?
                    .into()
            }
        };
        Ok(())
    }
}

#[derive(Clone)]
struct Provider {
    endpoint: bitbrowser::Endpoint,
    client: Client,
    id: String,
}

impl Provider {
    async fn load(workspace: &Workspace, generation: u64, id: &str) -> Result<Self, Reply> {
        let endpoint = bitbrowser::browser_endpoint(workspace, generation).await?;
        Ok(Self {
            endpoint,
            client: workspace.client.clone(),
            id: id.into(),
        })
    }

    async fn open(&self, destination: Option<&str>) -> Result<Value, OpenError> {
        let mut payload =
            json!({"id":self.id,"queue":true,"ignoreDefaultUrls":true,"args":BACKGROUND_ARGS});
        if let Some(destination) = destination {
            payload["newPageUrl"] = json!(destination);
        }
        self.endpoint
            .post(
                &self.client,
                "/browser/open",
                &payload,
                Duration::from_secs(30),
            )
            .await
            .map_err(|error| OpenError {
                retryable: error.transport.as_ref().is_some_and(transient_http_open)
                    || transient_start_message(&error.message),
                reply: Reply::error(502, format!("比特浏览器打开窗口失败：{}", error.message)),
            })
    }

    async fn debug_endpoint(&self, data: &Value, discover: bool) -> Result<Url, OpenError> {
        let bad_address =
            || OpenError::from(Reply::error(502, "比特浏览器未返回有效的调试连接地址"));
        if let Some(raw) = data["ws"]
            .as_str()
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
            && let Some(ws) = self.endpoint.debug_url(raw, &["ws", "wss"])
        {
            return Ok(ws);
        }
        let raw = data["http"]
            .as_str()
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
            .ok_or_else(bad_address)?;
        let raw = if raw.contains("://") {
            raw.to_owned()
        } else {
            format!("http://{raw}")
        };
        let http = self
            .endpoint
            .debug_url(&raw, &["http", "https"])
            .ok_or_else(bad_address)?;
        if !discover {
            return Ok(http);
        }
        let url = http.join("/json/version").map_err(|_| bad_address())?;
        let response = self
            .client
            .get(url)
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .map_err(|cause| OpenError {
                retryable: transient_http_open(&cause),
                ..bad_address()
            })?
            .error_for_status()
            .map_err(|_| bad_address())?;
        let body = read_body(response).await.map_err(|cause| OpenError {
            retryable: matches!(cause, BodyError::Transport(cause) if transient_http_open(&cause)),
            ..bad_address()
        })?;
        let info: Value = serde_json::from_slice(&body).map_err(|_| bad_address())?;
        info["webSocketDebuggerUrl"]
            .as_str()
            .and_then(|raw| self.endpoint.debug_url(raw, &["ws", "wss"]))
            .ok_or_else(bad_address)
    }

    async fn close(&self) -> bool {
        self.endpoint
            .post(
                &self.client,
                "/browser/close",
                &json!({"id":self.id}),
                Duration::from_secs(10),
            )
            .await
            .is_ok()
    }
}

pub(crate) async fn open(
    workspace: &Workspace,
    window_id: i64,
    page: Option<(&str, bool)>,
) -> Reply {
    open_with_home(workspace, window_id, page, LIVE_HOME).await
}

async fn open_with_home(
    workspace: &Workspace,
    window_id: i64,
    page: Option<(&str, bool)>,
    home: &str,
) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(generation) => generation,
        Err(reply) => return reply,
    };
    let (profile, window) = match owned_profile(workspace, generation, window_id).await {
        Ok(account) => account,
        Err(reply) => return reply,
    };
    let url = match page {
        Some((input, room)) => {
            let input = input.trim();
            let valid_scheme = input.split_once("://").is_some_and(|(scheme, _)| {
                scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
            });
            if !valid_scheme {
                let name = if room { "直播间" } else { "页面" };
                return Reply::error(400, format!("{name}地址需要以 http:// 或 https:// 开头"));
            }
            input
        }
        None => home,
    };
    workspace
        .browsers
        .open(workspace, generation, profile, window, url, page.is_some())
        .await
}

async fn owned_profile(
    workspace: &Workspace,
    generation: u64,
    window_id: i64,
) -> Result<(Profile, Window), Reply> {
    if window_id <= 0 {
        return Err(Reply::error(400, "账号窗口编号无效"));
    }
    let reply = workspace
        .send(
            "/api/browser/openAccountBrowser",
            &json!({"windowId":window_id}),
            Duration::from_secs(5),
            Some(generation),
        )
        .await;
    if reply.code != 200 {
        return Err(reply);
    }
    let Ok(account) = serde_json::from_value::<Account>(reply.data) else {
        return Err(invalid_profile());
    };
    let window = Window {
        id: window_id,
        seq: account.seq,
    };
    let profile = account.profile()?;
    workspace
        .browsers
        .remember_window(generation, &profile, window);
    Ok((profile, window))
}

pub(crate) async fn task_account(
    workspace: &Workspace,
    generation: u64,
    id: i64,
) -> Result<AccountTarget, Reply> {
    let (profile, window) = owned_profile(workspace, generation, id).await?;
    Ok(AccountTarget { profile, window })
}

pub(crate) async fn remove_task_windows(workspace: &Workspace, windows: &[Value]) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(generation) => generation,
        Err(reply) => return reply,
    };
    let Some(ids) = windows
        .iter()
        .map(Value::as_i64)
        .collect::<Option<Vec<_>>>()
    else {
        return Reply::error(400, "账号窗口编号无效");
    };
    let _control = workspace.tasks.change.lock().await;
    if let Err(reply) = crate::tasks::stop_windows(workspace, generation, &ids).await {
        return reply;
    }
    let cleanup_failed = futures_util::stream::iter(ids)
        .map(|id| async move {
            let Ok((profile, _)) = owned_profile(workspace, generation, id).await else {
                return false;
            };
            workspace
                .browsers
                .close_window(workspace, generation, &profile)
                .await
        })
        .buffer_unordered(16)
        .fold(false, |failed, closed| async move { failed || !closed })
        .await;
    workspace.current_reply(
        generation,
        Reply::data(json!({"cleanupFailed":cleanup_failed})),
    )
}

fn invalid_profile() -> Reply {
    Reply::error(502, "本地服务返回了无效的浏览器资料编号")
}

fn runtime_unavailable() -> Reply {
    Reply::error(
        503,
        "Playwright 运行时未就绪，请运行离线包中的 start-offline.ps1 安装运行时",
    )
}

fn runtime_install_error(err: std::io::Error) -> Reply {
    Reply::error(
        503,
        format!("无法准备浏览器运行时，请重试或使用完整包：{err}"),
    )
}

fn navigation_failed() -> Reply {
    Reply::error(502, "Playwright 已打开浏览器，但直播页面暂未加载")
}

fn opened_successfully() -> Reply {
    Reply::data(json!({"success":true,"focused":true}))
}

fn session_changed() -> Reply {
    Reply::error(409, "本地会话已变更，请重试")
}

#[cfg(test)]
pub(crate) mod tests;
