use std::{
    net::{Ipv4Addr, SocketAddrV4},
    sync::atomic::{AtomicUsize, Ordering},
};

use axum::{
    Json, Router,
    http::HeaderMap,
    http::StatusCode,
    routing::{get, post},
};
use tokio::{
    net::TcpListener,
    sync::Notify,
    task::JoinHandle,
    time::{sleep, timeout},
};

use super::*;
use crate::{Call, invoke};

pub(crate) const FIRST: &str = "00000000-0000-0000-0000-000000000001";
pub(crate) const SECOND: &str = "00000000-0000-0000-0000-000000000002";
const TOKEN: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

static TEMP_ID: AtomicUsize = AtomicUsize::new(0);

#[test]
fn saved_browser_slots_are_only_reused_by_their_own_account_and_current_session() {
    let pool = Arc::new(Pool::default());
    let profile = Profile::BitBrowser("same-external-id".into());
    pool.set_arrangement(1, Some(11), None);
    let original = pool.slot(&profile, 1).unwrap();

    pool.set_arrangement(2, None, None);
    assert!(pool.slot(&profile, 2).is_err());
    assert!(pool.existing_slot(&profile, 1).is_none());

    pool.set_arrangement(3, Some(22), None);
    assert!(pool.existing_slot(&profile, 3).is_none());
    let other = pool.slot(&profile, 3).unwrap();
    assert!(!Arc::ptr_eq(&other, &original));

    pool.set_arrangement(4, Some(11), None);
    let reopened = pool.existing_slot(&profile, 4).unwrap();
    assert!(Arc::ptr_eq(&reopened, &original));
}

pub(crate) struct Temp(pub(super) PathBuf);

impl Temp {
    pub(crate) fn new() -> Self {
        loop {
            let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("zhisuan-browser-{}-{id}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => panic!("{error}"),
            }
        }
    }

    pub(super) fn runtime(&self) -> Runtime {
        let bundle = PathBuf::from(
            std::env::var_os("ZHISUAN_BROWSER_TEST_ROOT")
                .expect("set ZHISUAN_BROWSER_TEST_ROOT to a Playwright 1.61.1 runtime"),
        );
        Runtime {
            storage: self.0.clone(),
            headless: true,
            driver_dir: bundle.join("driver"),
            browser_dir: bundle.join("browsers"),
            bundle,
            node: std::env::var_os("ZHISUAN_BROWSER_TEST_NODE")
                .expect("set ZHISUAN_BROWSER_TEST_NODE to the Playwright Node executable")
                .into(),
        }
    }

    pub(crate) fn pool(&self) -> Pool {
        Pool {
            runtime: Some(self.runtime()),
            ..Pool::default()
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct Server(pub(crate) SocketAddrV4, JoinHandle<()>);

impl Server {
    pub(crate) async fn run(app: Router) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let std::net::SocketAddr::V4(address) = listener.local_addr().unwrap() else {
            unreachable!()
        };
        Self(
            address,
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() }),
        )
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.0)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.1.abort();
    }
}

static TEST_CHROME: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

async fn resolve_test_chrome(temp: &Temp) -> PathBuf {
    if let Some(path) = TEST_CHROME.get() {
        return path.clone();
    }
    let bootstrap = temp.runtime().start(|| {}).await.unwrap();
    let chrome = bootstrap.executable.clone();
    drop(bootstrap);
    let _ = TEST_CHROME.set(chrome.clone());
    chrome
}

async fn spawn_isolated_chromium(
    executable: &std::path::Path,
    profile: &std::path::Path,
) -> (tokio::process::Child, u16) {
    let _ = std::fs::create_dir_all(profile);
    let active_port = profile.join("DevToolsActivePort");
    let _ = std::fs::remove_file(&active_port);
    let child = tokio::process::Command::new(executable)
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--remote-debugging-address=127.0.0.1",
            "--remote-debugging-port=0",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("about:blank")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let port = timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&active_port)
                && let Some(port) = text.lines().next().and_then(|line| line.parse().ok())
            {
                break port;
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("isolated Chromium did not publish its loopback CDP port");
    let probe = Client::builder().no_proxy().build().unwrap();
    let targets_url = format!("http://127.0.0.1:{port}/json/list");
    let _ = timeout(Duration::from_secs(5), async {
        loop {
            if let Ok(resp) = probe.get(&targets_url).send().await
                && let Ok(list) = resp.json::<Vec<Value>>().await
                && list.iter().any(|t| t["type"] == "page")
            {
                break;
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await;
    (child, port)
}

pub(crate) struct FakeBitBrowserDetail {
    pub(crate) cookies: HashMap<String, Value>,
    pub(crate) default_cookie: Value,
    pub(crate) reads: AtomicUsize,
    pub(crate) first_entered: Notify,
    pub(crate) release_first: Option<Notify>,
}

impl Default for FakeBitBrowserDetail {
    fn default() -> Self {
        Self {
            cookies: HashMap::new(),
            default_cookie: json!([{"name":"inventory_fixture","value":"confirmed"}]),
            reads: AtomicUsize::new(0),
            first_entered: Notify::new(),
            release_first: None,
        }
    }
}

pub(crate) struct FakeBitBrowser {
    server: Server,
    browsers: Arc<Mutex<HashMap<String, (tokio::process::Child, u16)>>>,
}

impl FakeBitBrowser {
    pub(crate) async fn start(temp: &Temp) -> Self {
        Self::with_detail(temp, Arc::new(FakeBitBrowserDetail::default())).await
    }

    pub(crate) async fn with_detail(temp: &Temp, detail: Arc<FakeBitBrowserDetail>) -> Self {
        let chrome = resolve_test_chrome(temp).await;
        let root = temp.0.join("fake-bitbrowser");
        let browsers: Arc<Mutex<HashMap<String, (tokio::process::Child, u16)>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let open_lock = Arc::new(tokio::sync::Mutex::new(()));
        let launch_seq = Arc::new(AtomicUsize::new(0));
        let server = Server::run(
            Router::new()
                .route(
                    "/group/list",
                    post(|| async { Json(json!({"success":true,"data":{"list":[]}})) }),
                )
                .route(
                    "/browser/list",
                    post(|| async { Json(json!({"success":true,"data":{"list":[]}})) }),
                )
                .route(
                    "/browser/detail",
                    post(move |Json(request): Json<Value>| {
                        let detail = detail.clone();
                        async move {
                            let id = request["id"].as_str().unwrap_or("");
                            if detail.reads.fetch_add(1, Ordering::AcqRel) == 0 {
                                detail.first_entered.notify_one();
                                if let Some(release) = &detail.release_first {
                                    release.notified().await;
                                }
                            }
                            let cookie = detail
                                .cookies
                                .get(id)
                                .unwrap_or(&detail.default_cookie)
                                .clone();
                            Json(json!({"success":true,"data":{"cookie":cookie}}))
                        }
                    }),
                )
                .route(
                    "/browser/open",
                    post({
                        let browsers = browsers.clone();
                        let open_lock = open_lock.clone();
                        let launch_seq = launch_seq.clone();
                        let chrome = chrome.clone();
                        let root = root.clone();
                        move |Json(request): Json<Value>| {
                            let browsers = browsers.clone();
                            let open_lock = open_lock.clone();
                            let launch_seq = launch_seq.clone();
                            let chrome = chrome.clone();
                            let root = root.clone();
                            async move {
                                let _guard = open_lock.lock().await;
                                let id = request["id"].as_str().unwrap_or(FIRST).to_owned();
                                let existing_port = {
                                    let mut map = browsers.lock().unwrap();
                                    let alive_port = map.get_mut(&id).and_then(|(child, port)| {
                                        matches!(child.try_wait(), Ok(None)).then_some(*port)
                                    });
                                    if alive_port.is_none() {
                                        map.remove(&id);
                                    }
                                    alive_port
                                };
                                let port = if let Some(port) = existing_port {
                                    port
                                } else {
                                    let safe: String = id
                                        .chars()
                                        .map(|c| {
                                            if c.is_ascii_alphanumeric() || c == '-' {
                                                c
                                            } else {
                                                '_'
                                            }
                                        })
                                        .collect();
                                    let seq = launch_seq.fetch_add(1, Ordering::Relaxed);
                                    let profile = root.join(format!("{safe}-{seq}"));
                                    let (child, port) =
                                        spawn_isolated_chromium(&chrome, &profile).await;
                                    browsers.lock().unwrap().insert(id, (child, port));
                                    port
                                };
                                Json(json!({"success":true,"data":{"http":format!("127.0.0.1:{port}")}}))
                            }
                        }
                    }),
                )
                .route(
                    "/browser/close",
                    post({
                        let browsers = browsers.clone();
                        let open_lock = open_lock.clone();
                        move |Json(request): Json<Value>| {
                            let browsers = browsers.clone();
                            let open_lock = open_lock.clone();
                            async move {
                                let _guard = open_lock.lock().await;
                                if let Some(id) = request["id"].as_str() {
                                    let entry = browsers.lock().unwrap().remove(id);
                                    if let Some((mut child, _)) = entry {
                                        let _ = child.kill().await;
                                    }
                                }
                                Json(json!({"success":true}))
                            }
                        }
                    }),
                ),
        )
        .await;
        Self { server, browsers }
    }

    pub(crate) fn address(&self) -> SocketAddrV4 {
        self.server.0
    }
}

impl Drop for FakeBitBrowser {
    fn drop(&mut self) {
        if let Ok(mut map) = self.browsers.lock() {
            for (_, (mut child, _)) in map.drain() {
                let _ = child.start_kill();
            }
        }
    }
}

#[tokio::test]
async fn identifies_transport_failures_from_the_local_browser_http_client() {
    use tokio::io::AsyncWriteExt;

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let client = Client::builder().no_proxy().build().unwrap();
    let refused = client
        .get(format!("http://{address}"))
        .send()
        .await
        .unwrap_err();
    assert!(transient_http_open(&refused));

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut connection, _) = listener.accept().await.unwrap();
        connection
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\na")
            .await
            .unwrap();
        std::future::pending::<()>().await;
    });
    let head = client
        .get(format!("http://{address}"))
        .timeout(Duration::from_secs(1))
        .send()
        .await
        .unwrap();
    let error = read_body(head).await.unwrap_err();
    assert!(matches!(error, BodyError::Transport(error) if transient_http_open(&error)));
    server.abort();
}

pub(super) async fn setup(
    runtime: Option<Runtime>,
    provider: Option<SocketAddrV4>,
) -> (Arc<Workspace>, Server) {
    let settings = Arc::new(Mutex::new(json!({})));
    let provider = Arc::new(Mutex::new(json!(provider.map(|address| {
        json!({"host":address.ip().to_string(),"port":address.port().to_string(),"token":"provider-test-token"})
    }))));
    let app = Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{"userName":"user01","userId":1,"session":TOKEN,"expireTime":5}}))
        }))
        .route("/api/user/logout", post(|| async { Json(json!({"code":200})) }))
        .route("/api/browser/openAccountBrowser", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
            let data = match body["windowId"].as_i64().unwrap() {
                1 => json!({"externalId": FIRST}),
                11 => json!({"profileId": FIRST}),
                12 => json!({"profileId": SECOND}),
                2 => json!({"externalId": SECOND}),
                3 => json!({"externalId": ""}),
                4 => json!({"profileId":"", "externalId":" bit-profile ", "seq":22}),
                _ => return (StatusCode::NOT_FOUND, Json(json!({"code":404,"message":"未找到账号窗口"}))),
            };
            (StatusCode::OK, Json(json!({"code":200,"data":data})))
        }))
        .route("/api/manager/getGroupList", post(|headers: HeaderMap| async move {
            assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
            Json(json!({"code":200,"data":[{"windows":[
                {"id":1}, {"id":2}, {"id":4,"externalId":"bit-profile","seq":22},
                {"id":5,"externalId":"other-bit-profile","seq":11},
                {"id":6,"externalId":"unknown-sequence"}
            ]}]}))
        }))
        .route("/api/manager/stopLiveLotteryWindows", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
            let ids = body["windowIds"].as_array().unwrap();
            if ids.is_empty() || ids.iter().any(|id| id.as_i64().unwrap() <= 0) {
                return (StatusCode::BAD_REQUEST, Json(json!({"code":400})));
            }
            if ids.contains(&json!(777)) {
                return (StatusCode::NOT_FOUND, Json(json!({"code":404})));
            }
            let tasks = if ids.contains(&json!(99)) { Value::Null } else { json!([100,200]) };
            (StatusCode::OK, Json(json!({"code":200,"data":{"taskIds":tasks}})))
        }))
        .route("/api/diagnostics/get", post({
            let settings = settings.clone();
            move || {
                let data = settings.lock().unwrap().clone();
                async move { Json(json!({"code":200,"data":data})) }
            }
        }))
        .route("/api/diagnostics/set", post(move |Json(body): Json<Value>| {
            let data = body["value"].clone();
            *settings.lock().unwrap() = data.clone();
            async move { Json(json!({"code":200,"data":data})) }
        }))
        .route("/api/database/jsondb/get", post({
            let provider = provider.clone();
            move |Json(body): Json<Value>| {
                assert_eq!(body["key"], "browser_api_config");
                let config = provider.lock().unwrap().clone();
                async move { Json(json!({"code":200,"data":config})) }
            }
        }))
        .route("/api/database/jsondb/set", post(move |Json(body): Json<Value>| {
            assert_eq!(body["key"], "browser_api_config");
            *provider.lock().unwrap() = body["value"].clone();
            async { Json(json!({"code":200})) }
        }));
    let server = Server::run(app).await;
    let mut workspace = Workspace::connect(server.0, "test-profile".into()).unwrap();
    workspace.browsers = Arc::new(Pool {
        runtime,
        ..Pool::default()
    });
    (Arc::new(workspace), server)
}

pub(crate) async fn login(workspace: &Workspace) {
    let reply = workspace
        .request("login", &json!({"userName":"user01"}))
        .await;
    assert_eq!(reply.code, 200, "{reply:?}");
}

pub(crate) async fn page_count(workspace: &Workspace, profile: &str) -> usize {
    let Ok(generation) = workspace.session_generation() else {
        return 0;
    };
    let slot = workspace
        .browsers
        .existing_slot(&Profile::BitBrowser(profile.into()), generation);
    let Some(slot) = slot else {
        return 0;
    };
    let opened = slot.lock().await;
    opened
        .as_ref()
        .map_or(0, |browser| browser.driver.page_count(&browser.context))
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn task_video_pause_runs_before_playback_releases_replaced_players_and_restores_media() {
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let (workspace, _api) = setup(Some(temp.runtime()), Some(bit.address())).await;
    login(&workspace).await;
    let room = Server::run(Router::new().route("/177", get(|| async {
        axum::response::Html(r#"<!DOCTYPE html>
        <main id="player"></main>
        <canvas width="640" height="360"></canvas>
        <div data-e2e="quality-selector"><div><span>HD</span></div><div onclick="window.lowQualityClicks = (window.lowQualityClicks || 0) + 1;this.firstChild.style.background='rgb(1, 2, 3)'"><span>SD</span></div></div>
        <div data-e2e="hour-rank-entrance"></div><div id="GiftTrayLayout"></div>
        <script>
        const earlyVideo = document.createElement('video');
        earlyVideo.play().catch(() => {});
        window.earlyMuted = earlyVideo.muted;
        window.originalPlay = () => Promise.resolve('started');
        window.replacePlayer = () => {
            const player = document.querySelector('#player');
            window.lastRemoved = player.querySelector('video');
            const video = document.createElement('video');
            let paused = false;
            Object.defineProperty(video, 'paused', { get: () => paused });
            video.pause = () => { paused = true; };
            video.play = originalPlay;
            player.replaceChildren(video);
        };
        replacePlayer();
        </script>"#)
    }))).await;
    let generation = workspace.session_generation().unwrap();
    let account = task_account(&workspace, generation, 1).await.unwrap();
    let page = workspace
        .browsers
        .task_page(&workspace, generation, &account)
        .await
        .unwrap();
    let slot = workspace
        .browsers
        .slot(&account.profile, generation)
        .unwrap();
    let context = slot.lock().await.as_ref().unwrap().context.clone();
    let driver = page.driver.clone();
    driver
        .call(&context, "clockInstall", json!({}), CLOSE_TIMEOUT)
        .await
        .unwrap();
    let frame = driver.string(&page.id).unwrap();
    let evaluate = |expression: &'static str| {
        let frame = frame.clone();
        let driver = driver.clone();
        async move {
            let evaluated = driver.call(&frame, "evaluateExpression", json!({
                "expression":expression,"isFunction":true,"arg":{"value":{"v":"undefined"},"handles":[]}
            }), CLOSE_TIMEOUT).await.unwrap();
            serde_json::from_str::<Value>(evaluated["value"]["s"].as_str().unwrap()).unwrap()
        }
    };
    let url = room.url("/177");
    let observation = page
        .observe_lottery(Url::parse(&url).unwrap(), "456", "999")
        .await
        .unwrap();
    page.navigate(&url, PAGE_TIMEOUT, true).await.unwrap();
    assert_eq!(
        evaluate("() => JSON.stringify(window.earlyMuted)").await,
        true
    );
    observation.pause_video(true).await;
    for _ in 0..16 {
        evaluate("() => { window.replacePlayer(); return JSON.stringify(true); }").await;
        driver
            .call(
                &context,
                "clockRunFor",
                json!({"ticksNumber":1000}),
                CLOSE_TIMEOUT,
            )
            .await
            .unwrap();
    }
    let paused_state = evaluate(
        r#"async () => {
        const video = document.querySelector('video');
        const canvas = document.querySelector('canvas');
        return JSON.stringify([window.__zhisuanLocalPausedPlayback.size, video.paused, video.muted,
            await video.play() === undefined, lastRemoved.play === originalPlay, lastRemoved.muted,
            !!document.querySelector('[data-e2e="hour-rank-entrance"],#GiftTrayLayout'),
            canvas.width, canvas.height, canvas.style.display, window.lowQualityClicks]);
    }"#,
    )
    .await;
    assert_eq!(
        paused_state,
        json!([1, true, true, true, true, false, false, 1, 1, "none", 1])
    );
    observation.pause_video(false).await;
    let resumed_state = evaluate(r#"async () => {
        const video = document.querySelector('video');
        const canvas = document.querySelector('canvas');
        return JSON.stringify([await video.play(), video.muted, !!window.__zhisuanLocalPauseVideoTimer,
            !!window.__zhisuanLocalPausedPlayback, canvas.width, canvas.height, canvas.style.display]);
    }"#).await;
    assert_eq!(
        resumed_state,
        json!(["started", false, false, false, 640, 360, ""])
    );
    observation.stop().await;
    page.navigate(&url, PAGE_TIMEOUT, false).await.unwrap();
    assert_eq!(
        evaluate("() => JSON.stringify(window.earlyMuted)").await,
        false
    );
    page.close().await;
    workspace.close_browsers().await;
}

pub(crate) async fn call(workspace: &Arc<Workspace>, method: &str, args: Vec<Value>) -> Reply {
    invoke(
        workspace,
        &Call {
            page: String::new(),
            id: 1,
            method: format!("Workspace.{method}"),
            args,
        },
    )
    .await
}

fn ok(reply: Reply) {
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(reply.data, json!({"success":true,"focused":true}));
}

#[tokio::test]
async fn task_window_removal_validates_authority_and_reports_incomplete_cleanup() {
    let (workspace, _backend) = setup(None, None).await;
    let remove = |payload| call(&workspace, "RemoveTaskWindows", vec![payload]);
    assert_eq!(remove(json!([1])).await.code, 401);
    login(&workspace).await;
    for input in [json!("1"), json!([1.5]), json!([]), json!([0])] {
        assert_eq!(remove(input).await.code, 400);
    }
    assert_eq!(remove(json!([777])).await.code, 404);
    assert_eq!(remove(json!([99])).await.code, 502);
    assert_eq!(
        remove(json!([1, 2])).await.data,
        json!({"cleanupFailed":false})
    );
    assert_eq!(remove(json!([3])).await.data, json!({"cleanupFailed":true}));
}

#[tokio::test]
async fn bridge_checks_session_ownership_parameters_and_missing_runtime() {
    // Window 11 has a local Playwright profile; window 1 belongs to an external provider.
    let local_window = json!(11);
    let (workspace, _api) = setup(None, None).await;
    assert_eq!(
        call(&workspace, "OpenAccountBrowser", vec![local_window.clone()])
            .await
            .code,
        401
    );
    login(&workspace).await;
    assert_eq!(
        call(&workspace, "OpenAccountBrowser", vec![json!("1")])
            .await
            .code,
        400
    );
    assert_eq!(
        call(&workspace, "OpenAccountBrowser", vec![json!(0)])
            .await
            .code,
        400
    );
    assert_eq!(
        call(&workspace, "OpenAccountBrowser", vec![json!(3)])
            .await
            .code,
        502
    );
    assert_eq!(
        call(&workspace, "OpenAccountBrowser", vec![json!(99)])
            .await
            .code,
        404
    );
    for (method, name) in [("OpenAccountPage", "页面"), ("OpenAccountRoom", "直播间")] {
        for url in [
            "",
            "javascript:alert(1)",
            "https:example.test",
            "file:///abc",
        ] {
            let reply = call(&workspace, method, vec![local_window.clone(), json!(url)]).await;
            assert_eq!(reply.code, 400);
            assert!(reply.message.starts_with(name));
        }
        assert_eq!(
            call(&workspace, method, vec![local_window.clone(), json!(22)])
                .await
                .code,
            400
        );
        for url in ["https://", "http://127.0.0.1/fixture"] {
            assert_eq!(
                call(&workspace, method, vec![local_window.clone(), json!(url)])
                    .await
                    .code,
                503
            );
        }
    }
    assert_eq!(
        call(&workspace, "OpenAccountBrowser", vec![local_window.clone()])
            .await
            .code,
        503
    );
    workspace.close_browsers().await;
    assert_eq!(
        call(&workspace, "OpenAccountBrowser", vec![local_window.clone()])
            .await
            .code,
        409
    );
}

#[tokio::test]
async fn external_page_and_room_use_the_authorized_provider_without_starting_local_chromium() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let provider = Server::run(
        Router::new()
            .route(
                "/group/list",
                post(|headers: HeaderMap| async move {
                    assert_eq!(headers["x-api-key"], "provider-test-token");
                    assert!(!headers.contains_key("authorization"));
                    Json(json!({"success":true,"data":{"list":[]}}))
                }),
            )
            .route(
                "/browser/open",
                post({
                    let requests = requests.clone();
                    move |headers: HeaderMap, Json(body): Json<Value>| {
                        assert_eq!(headers["x-api-key"], "provider-test-token");
                        assert!(!headers.contains_key("authorization"));
                        assert_eq!(body["id"], "bit-profile");
                        assert_eq!(body["queue"], true);
                        assert_eq!(body["ignoreDefaultUrls"], true);
                        assert_eq!(body["args"], json!(BACKGROUND_ARGS));
                        let page = body["newPageUrl"].as_str().unwrap().to_owned();
                        let ws = if page.ends_with("/rejected") {
                            "ws://example.test:9222/path"
                        } else {
                            "ws://127.0.0.1:9222/path"
                        };
                        requests.lock().unwrap().push(page);
                        async move { Json(json!({"success":true,"data":{"ws":ws}})) }
                    }
                }),
            )
            .route(
                "/browser/close",
                post(|| async {
                    panic!("manual external tabs are not owned by the workspace");
                }),
            ),
    )
    .await;
    let (workspace, _api) = setup(None, Some(provider.0)).await;
    login(&workspace).await;
    for (method, path) in [("OpenAccountPage", "page"), ("OpenAccountRoom", "room")] {
        ok(call(
            &workspace,
            method,
            vec![json!(4), json!(format!(" http://127.0.0.1/{path} "))],
        )
        .await);
    }
    assert_eq!(
        call(
            &workspace,
            "OpenAccountPage",
            vec![json!(4), json!("http://127.0.0.1/rejected")]
        )
        .await
        .code,
        502
    );
    assert!(workspace.browsers.driver.lock().await.is_none());
    workspace.close_browsers().await;
    assert_eq!(
        *requests.lock().unwrap(),
        [
            "http://127.0.0.1/page",
            "http://127.0.0.1/room",
            "http://127.0.0.1/rejected"
        ]
    );
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn document_replacement_closes_a_managed_provider_window_that_opens_late() {
    let temp = Temp::new();
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let closed = Arc::new(AtomicUsize::new(0));
    let provider = Server::run(
        Router::new()
            .route(
                "/group/list",
                post(|| async { Json(json!({"success":true,"data":{"list":[]}})) }),
            )
            .route(
                "/browser/open",
                post({
                    let (started, release) = (started.clone(), release.clone());
                    move |Json(input): Json<Value>| {
                        let (started, release) = (started.clone(), release.clone());
                        assert_eq!(input["id"], "bit-profile");
                        assert!(input.get("newPageUrl").is_none());
                        async move {
                            started.notify_one();
                            release.notified().await;
                            Json(
                                json!({"success":true,"data":{"ws":"ws://127.0.0.1:9922/fixture"}}),
                            )
                        }
                    }
                }),
            )
            .route(
                "/browser/close",
                post({
                    let closed = closed.clone();
                    move |Json(input): Json<Value>| {
                        assert_eq!(input, json!({"id":"bit-profile"}));
                        closed.fetch_add(1, Ordering::Relaxed);
                        async { Json(json!({"success":true})) }
                    }
                }),
            ),
    )
    .await;
    let (workspace, _api) = setup(Some(temp.runtime()), Some(provider.0)).await;
    login(&workspace).await;
    let documents = crate::DocumentLifetime::default();
    let opening = tokio::spawn({
        let workspace = workspace.clone();
        let document = documents.capture().unwrap();
        async move {
            document
                .run(call(&workspace, "OpenAccountBrowser", vec![json!(4)]))
                .await
        }
    });
    timeout(Duration::from_secs(5), started.notified())
        .await
        .unwrap();
    documents.committed();
    release.notify_one();
    let reply = timeout(Duration::from_secs(3), opening)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.code, 409, "{reply:?}");
    assert_eq!(closed.load(Ordering::Relaxed), 1);
    workspace.close_browsers().await;
    assert_eq!(closed.load(Ordering::Relaxed), 1);
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn attaches_to_bitbrowser_cdp_and_closes_only_its_managed_profile() {
    use std::process::Stdio;

    let temp = Temp::new();
    let runtime = temp.runtime();
    let bootstrap = runtime.start(|| {}).await.unwrap();
    let chrome = bootstrap.executable.clone();
    drop(bootstrap);
    let remote = temp.0.join("external-profile");
    let mut child = tokio::process::Command::new(chrome)
        .arg("--headless")
        .arg("--no-sandbox")
        .arg("--disable-dev-shm-usage")
        .arg("--remote-debugging-port=0")
        .arg(format!("--user-data-dir={}", remote.display()))
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let active_port = remote.join("DevToolsActivePort");
    let port = timeout(Duration::from_secs(8), async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&active_port)
                && let Some(port) = text
                    .lines()
                    .next()
                    .and_then(|port| port.parse::<u16>().ok())
            {
                break port;
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();

    let opened = Arc::new(AtomicUsize::new(0));
    let closed = Arc::new(AtomicUsize::new(0));
    let (layouts, mut applied) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let (flexable, mut sequences) = tokio::sync::mpsc::unbounded_channel::<Value>();
    let provider = Server::run(
        Router::new()
            .route(
                "/group/list",
                post(|| async { Json(json!({"success":true,"data":{"list":[]}})) }),
            )
            .route(
                "/browser/open",
                post({
                    let opened = opened.clone();
                    move |Json(body): Json<Value>| {
                        assert_eq!(body["id"], "bit-profile");
                        assert!(body.get("newPageUrl").is_none());
                        let data = match opened.fetch_add(1, Ordering::Relaxed) {
                            0 => json!({"success":false,"msg":"provider-test-token window unavailable"}),
                            1 => json!({"success":true,"data":{"ws":"ws://unrelated.example.test:9222/path"}}),
                            _ => json!({"success":true,"data":{"http":format!("127.0.0.1:{port}")}}),
                        };
                        async move { Json(data) }
                    }
                }),
            )
            .route(
                "/browser/close",
                post({
                    let closed = closed.clone();
                    move |Json(body): Json<Value>| {
                        assert_eq!(body["id"], "bit-profile");
                        let failed = closed.fetch_add(1, Ordering::Relaxed) == 1;
                        async move { Json(json!({"success":!failed})) }
                    }
                }),
            )
            .route("/windowbounds", post(move |Json(body): Json<Value>| {
                layouts.send(body).unwrap();
                async { Json(json!({"success":true})) }
            }))
            .route("/windowbounds/flexable", post(move |Json(body): Json<Value>| {
                flexable.send(body).unwrap();
                async { Json(json!({"success":true})) }
            })),
    )
    .await;
    let (workspace, _api) = setup(Some(runtime), Some(provider.0)).await;
    let hits = Arc::new(AtomicUsize::new(0));
    let site = Server::run(Router::new().route(
        "/home",
        get({
            let hits = hits.clone();
            move || {
                hits.fetch_add(1, Ordering::Relaxed);
                async { "CDP fixture" }
            }
        }),
    ))
    .await;
    login(&workspace).await;
    let rejected = open_with_home(&workspace, 4, None, &site.url("/home")).await;
    assert_eq!(rejected.code, 502);
    assert!(!rejected.message.contains("provider-test-token"));
    assert_eq!(closed.load(Ordering::Relaxed), 0);
    let invalid_address = open_with_home(&workspace, 4, None, &site.url("/home")).await;
    assert_eq!(invalid_address.code, 502);
    assert_eq!(closed.load(Ordering::Relaxed), 1);
    for _ in 0..2 {
        ok(open_with_home(&workspace, 4, None, &site.url("/home")).await);
    }
    assert_eq!(opened.load(Ordering::Relaxed), 3);
    assert_eq!(hits.load(Ordering::Relaxed), 1);
    assert_eq!(closed.load(Ordering::Relaxed), 1);
    let result = workspace.request(
        "saveDiagnostics",
        &json!({"value":{"windowAutoArrangeEnabled":true,"windowBoundsConfig":{"startX":37,"col":3}}}),
    ).await;
    assert_eq!(result.code, 200);
    let automatic = timeout(Duration::from_secs(6), applied.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(automatic["type"], "box");
    assert_eq!(automatic["ids"], json!(["bit-profile"]));
    assert_eq!(automatic["startX"], 37);
    assert_eq!(automatic["col"], 3);
    let managed = call(
        &workspace,
        "ArrangeAccountWindows",
        vec![json!({"mode":"diagonal","ids":[]})],
    )
    .await;
    assert_eq!(
        managed.data,
        json!({"mode":"diagonal","arranged":1,"provider":"bitbrowser"})
    );
    let manual = applied.try_recv().unwrap();
    assert_eq!(manual["type"], "diagonal");
    assert_eq!(manual["ids"], json!(["bit-profile"]));
    let generation = workspace.session_generation().unwrap();
    workspace.browsers.remember_external_windows(
        generation,
        &json!([{"windows":[{"id":4,"externalId":"bit-profile","seq":63}]}]),
    );
    let updated = call(
        &workspace,
        "ArrangeAccountWindows",
        vec![json!({"mode":"flexable","ids":[]})],
    )
    .await;
    assert_eq!(
        updated.data,
        json!({"mode":"flexable","arranged":1,"provider":"bitbrowser"})
    );
    assert_eq!(
        sequences.try_recv().unwrap(),
        json!({"seqlist":[63],"orderBy":"asc"})
    );

    let (replacement_layouts, mut replacement_calls) = tokio::sync::mpsc::unbounded_channel();
    let replacement = Server::run(
        Router::new()
            .route(
                "/group/list",
                post(|headers: HeaderMap| async move {
                    assert_eq!(headers["x-api-key"], "replacement-test-token");
                    Json(json!({"success":true,"data":{"list":[]}}))
                }),
            )
            .route(
                "/windowbounds",
                post(move |headers: HeaderMap, Json(body): Json<Value>| {
                    assert_eq!(headers["x-api-key"], "replacement-test-token");
                    replacement_layouts.send(body).unwrap();
                    async { Json(json!({"success":true})) }
                }),
            ),
    )
    .await;
    let replacement_config = json!({
        "port": replacement.0.port().to_string(), "token": "replacement-test-token"
    });
    let draft = call(
        &workspace,
        "CheckBrowserApiStatus",
        vec![replacement_config.clone()],
    )
    .await;
    assert_eq!(draft.data["available"], true);
    let manual_request = json!({"mode":"diagonal","ids":[],"startX":47});
    let manual = call(
        &workspace,
        "ArrangeAccountWindows",
        vec![manual_request.clone()],
    )
    .await;
    assert_eq!(manual.data["arranged"], 1);
    assert_eq!(applied.try_recv().unwrap()["startX"], 47);
    assert!(replacement_calls.try_recv().is_err());

    let save = workspace
        .request(
            "setValue",
            &json!({
                "key":"browser_api_config", "value":replacement_config
            }),
        )
        .await;
    assert_eq!(save.code, 200);
    let manual = call(
        &workspace,
        "ArrangeAccountWindows",
        vec![manual_request.clone()],
    )
    .await;
    assert_eq!(
        manual.data,
        json!({"mode":"diagonal","arranged":1,"provider":"bitbrowser"})
    );
    let sent = replacement_calls.try_recv().unwrap();
    assert_eq!(sent["ids"], json!(["bit-profile"]));
    assert_eq!(sent["startX"], 47);

    let save = workspace
        .request(
            "saveDiagnostics",
            &json!({"value":{
                "windowAutoArrangeEnabled":true, "windowBoundsConfig":{"startX":57}
            }}),
        )
        .await;
    assert_eq!(save.code, 200);
    let automatic = timeout(Duration::from_secs(6), replacement_calls.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(automatic["ids"], json!(["bit-profile"]));
    assert_eq!(automatic["startX"], 57);
    assert!(applied.try_recv().is_err());

    let save = workspace
        .request(
            "setValue",
            &json!({
                "key":"browser_api_config", "value":{"port":"invalid-port"}
            }),
        )
        .await;
    assert_eq!(save.code, 200);
    let manual = call(&workspace, "ArrangeAccountWindows", vec![manual_request]).await;
    assert_eq!(manual.data, json!({"mode":"diagonal","arranged":0}));
    assert!(applied.try_recv().is_err());
    assert!(replacement_calls.try_recv().is_err());
    let save = workspace
        .request(
            "setValue",
            &json!({"key":"browser_api_config","value":{
                "port":provider.0.port().to_string(), "token":"provider-test-token"
            }}),
        )
        .await;
    assert_eq!(save.code, 200);

    let slot = workspace
        .browsers
        .slot(&Profile::BitBrowser("bit-profile".into()), generation)
        .unwrap();
    let (driver, connected, previous) = {
        let opened = slot.lock().await;
        let browser = opened.as_ref().unwrap();
        (
            browser.driver.clone(),
            browser.close_target.clone().unwrap(),
            browser.context.clone(),
        )
    };
    driver
        .call(&connected, "close", json!({}), CLOSE_TIMEOUT)
        .await
        .unwrap();
    assert!(!driver.contains(&previous));
    assert!(child.try_wait().unwrap().is_none());
    ok(open_with_home(&workspace, 4, None, &site.url("/home")).await);
    assert_eq!(opened.load(Ordering::Relaxed), 4);
    assert_eq!(closed.load(Ordering::Relaxed), 1);

    assert_eq!(workspace.logout().await.code, 200);
    login(&workspace).await;
    ok(open_with_home(&workspace, 4, None, &site.url("/home")).await);
    assert_eq!(opened.load(Ordering::Relaxed), 4);
    assert_eq!(closed.load(Ordering::Relaxed), 1);

    let reply = workspace.request("setValue", &json!({
        "key":"browser_api_config",
        "value":{"host":provider.0.ip().to_string(),"port":provider.0.port().to_string(),"token":"rotated"}
    })).await;
    assert_eq!(reply.code, 200);
    let old_connection = slot.lock().await.as_ref().unwrap().context.clone();
    assert_eq!(workspace.logout().await.code, 200);
    login(&workspace).await;
    ok(open_with_home(&workspace, 4, None, &site.url("/home")).await);
    assert!(!driver.contains(&old_connection));
    assert!(child.try_wait().unwrap().is_none());
    assert_eq!(opened.load(Ordering::Relaxed), 5);
    assert_eq!(closed.load(Ordering::Relaxed), 1);

    let first_remove = call(&workspace, "RemoveTaskWindows", vec![json!([4])]).await;
    assert_eq!(first_remove.data, json!({"cleanupFailed":true}));
    let retry = call(&workspace, "RemoveTaskWindows", vec![json!([4])]).await;
    assert_eq!(retry.data, json!({"cleanupFailed":false}));
    workspace.close_browsers().await;
    assert_eq!(closed.load(Ordering::Relaxed), 3);
    child.kill().await.unwrap();
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn independent_local_profiles_launch_and_navigate_concurrently() {
    let temp = Temp::new();
    let (workspace, _api) = setup(Some(temp.runtime()), None).await;
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let site = Server::run(Router::new().route(
        "/parallel",
        get(move || {
            let barrier = barrier.clone();
            async move {
                barrier.wait().await;
                "parallel"
            }
        }),
    ))
    .await;
    login(&workspace).await;
    let page = site.url("/parallel");
    let (first, second) = tokio::join!(
        open_with_home(&workspace, 11, None, &page),
        open_with_home(&workspace, 12, None, &page)
    );
    ok(first);
    ok(second);
    assert!(temp.0.join("PlaywrightProfiles").join(FIRST).is_dir());
    assert!(temp.0.join("PlaywrightProfiles").join(SECOND).is_dir());
    workspace.close_browsers().await;
}
