use std::{collections::VecDeque, path::PathBuf, process::Stdio};

use axum::routing::get;
use tokio::{
    net::TcpSocket,
    process::{Child, Command},
    sync::mpsc,
    task::JoinHandle,
    time::Instant,
};

use super::*;

#[derive(Debug)]
enum Event {
    Open(Instant),
    Close,
    Report(Value),
    Match,
    Home,
}

struct Fixture {
    _temp: Temp,
    _provider: Server,
    _api: Server,
    workspace: Arc<Workspace>,
    work: Arc<Work>,
    worker: JoinHandle<()>,
    events: mpsc::UnboundedReceiver<Event>,
}

impl Fixture {
    async fn start(replies: impl IntoIterator<Item = Value>) -> Self {
        let (events_tx, events) = mpsc::unbounded_channel();
        let replies = Arc::new(Mutex::new(VecDeque::from_iter(replies)));
        let provider = Server::run(
            Router::new()
                .route(
                    "/group/list",
                    post(|| async { Json(json!({"success":true,"data":{"list":[]}})) }),
                )
                .route(
                    "/browser/open",
                    post({
                        let events_tx = events_tx.clone();
                        move |Json(body): Json<Value>| {
                            assert_eq!(body["id"], "retry-fixture");
                            let reply = replies
                                .lock()
                                .unwrap()
                                .pop_front()
                                .expect("unexpected open");
                            events_tx.send(Event::Open(Instant::now())).unwrap();
                            async move { Json(reply) }
                        }
                    }),
                )
                .route(
                    "/browser/close",
                    post({
                        let events_tx = events_tx.clone();
                        move |Json(body): Json<Value>| {
                            assert_eq!(body["id"], "retry-fixture");
                            events_tx.send(Event::Close).unwrap();
                            async { Json(json!({"success":true})) }
                        }
                    }),
                ),
        )
        .await;
        let provider_port = provider.0.port().to_string();
        let api = Server::run(
            auth()
                .route(
                    "/api/database/jsondb/get",
                    post(move |headers: HeaderMap, Json(body): Json<Value>| {
                        authorize(&headers);
                        assert_eq!(body["key"], "browser_api_config");
                        let port = provider_port.clone();
                        async move { Json(json!({"code":200,"data":{"host":"127.0.0.1","port":port}})) }
                    }),
                )
                .route("/api/diagnostics/get", post(|| async {
                    Json(json!({"code":200,"data":{}}))
                }))
                .route(
                    "/api/manager/liveLotteryStatus",
                    post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                        authorize(&headers);
                        assert_eq!(body, json!({"id":201}));
                        Json(json!({"code":200,"data":running(201)}))
                    }),
                )
                .route(
                    "/api/manager/liveLotteryUpdate",
                    post({
                        let events_tx = events_tx.clone();
                        move |headers: HeaderMap, Json(body): Json<Value>| {
                            authorize(&headers);
                            events_tx.send(Event::Report(body)).unwrap();
                            let mut status = running(201);
                            status["status"] = json!("failed");
                            status["closeBrowser"] = json!(true);
                            async move { Json(json!({"code":200,"data":status})) }
                        }
                    }),
                )
                .route(
                    "/api/manager/assignRoom",
                    post({
                        let events_tx = events_tx.clone();
                        move |headers: HeaderMap, Json(body): Json<Value>| {
                            authorize(&headers);
                            assert_eq!(body, json!({
                                "windowId":1,"templateId":9,"fansClubLottery":true,"redBagSpend":true
                            }));
                            events_tx.send(Event::Match).unwrap();
                            async { Json(json!({"code":200,"data":{"requestId":"1","status":"NO_MATCH"}})) }
                        }
                    }),
                )
                .route(
                    "/",
                    get(move || {
                        events_tx.send(Event::Home).unwrap();
                        async { axum::response::Html("<!doctype html><title>Retry fixture</title>") }
                    }),
                ),
        )
        .await;
        let temp = Temp::new();
        let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
        workspace.tasks.home = Cow::Owned(api.url("/"));
        workspace.browsers = Arc::new(temp.pool());
        let workspace = Arc::new(workspace);
        login(&workspace).await;
        let generation = workspace.session_generation().unwrap();
        let account =
            crate::browser::scheduled_account(&workspace, 1, "", "retry-fixture", 0).unwrap();
        let work = workspace
            .tasks
            .enqueue(generation, 0, vec![member(201, 1)])
            .unwrap()
            .pop()
            .unwrap();
        let worker = tokio::spawn(runner::execute(workspace.clone(), work.clone(), account));
        Self {
            _temp: temp,
            _provider: provider,
            _api: api,
            workspace,
            work,
            worker,
            events,
        }
    }

    async fn event(&mut self, limit: u64) -> Event {
        timeout(Duration::from_secs(limit), self.events.recv())
            .await
            .expect("startup fixture event timed out")
            .unwrap()
    }

    async fn opened(&mut self, limit: u64) -> Instant {
        let event = self.event(limit).await;
        let Event::Open(at) = event else {
            panic!("expected browser open, got {event:?}")
        };
        at
    }

    async fn report(&mut self) {
        let event = self.event(5).await;
        let Event::Report(body) = event else {
            panic!("expected startup error report, got {event:?}")
        };
        assert_eq!(body["id"], 201);
        assert_eq!(body["status"], "browserStartError");
        assert_eq!(body["browserStartFailureCount"], 1);
        assert!(
            body["message"]
                .as_str()
                .is_some_and(|message| !message.is_empty())
        );
    }

    async fn finish(mut self, expect_close: bool) {
        timeout(Duration::from_secs(6), &mut self.worker)
            .await
            .unwrap()
            .unwrap();
        assert!(self.workspace.tasks.state.lock().unwrap().work.is_empty());
        self.workspace.close_browsers().await;
        if expect_close {
            assert!(matches!(self.event(3).await, Event::Close));
        }
        assert!(matches!(
            self.events.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
    }
}

fn provider_error(message: &str) -> Value {
    json!({"success":false,"msg":message})
}

fn refused_endpoint() -> (TcpSocket, Value) {
    let socket = TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let address = socket.local_addr().unwrap();
    let reply =
        json!({"success":true,"data":{"ws":format!("ws://{address}/devtools/browser/fixture")}});
    (socket, reply)
}

struct Chromium {
    child: Child,
    profile: PathBuf,
    endpoint: String,
}

impl Chromium {
    async fn start() -> Self {
        let root = PathBuf::from(std::env::var_os("ZHISUAN_BROWSER_TEST_ROOT").unwrap());
        let node = std::env::var_os("ZHISUAN_BROWSER_TEST_NODE").unwrap();
        let executable = Command::new(node)
            .args(["-p", "require(process.argv[1]).chromium.executablePath()"])
            .arg(root.join("driver/package"))
            .env("PLAYWRIGHT_BROWSERS_PATH", root.join("browsers"))
            .env_remove("NODE_OPTIONS")
            .env_remove("NODE_PATH")
            .output()
            .await
            .unwrap();
        assert!(executable.status.success());
        let profile =
            std::env::temp_dir().join(format!("zhisuan-retry-cdp-{}", getrandom::u64().unwrap()));
        std::fs::create_dir(&profile).unwrap();
        let child = Command::new(String::from_utf8(executable.stdout).unwrap().trim())
            .args([
                "--headless",
                "--no-sandbox",
                "--disable-dev-shm-usage",
                "--disable-background-networking",
                "--remote-debugging-port=0",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("about:blank")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut browser = Self {
            child,
            profile,
            endpoint: String::new(),
        };
        let active = browser.profile.join("DevToolsActivePort");
        browser.endpoint = timeout(Duration::from_secs(8), async {
            loop {
                if let Ok(data) = std::fs::read_to_string(&active) {
                    let mut lines = data.lines();
                    if let (Some(port), Some(path)) = (lines.next(), lines.next()) {
                        break format!("ws://127.0.0.1:{port}{path}");
                    }
                }
                sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        browser
    }

    async fn stop(mut self) {
        let _ = self.child.kill().await;
    }
}

impl Drop for Chromium {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn retries_at_ten_and_twenty_seconds_before_reporting_one_failure() {
    let mut fixture = Fixture::start([
        provider_error("connect ECONNRESET"),
        provider_error("socket hang up"),
        provider_error("operation TIMED OUT"),
    ])
    .await;
    let first = fixture.opened(8).await;
    let second = fixture.opened(14).await;
    let third = fixture.opened(24).await;
    assert!(second.duration_since(first) >= Duration::from_secs(10));
    assert!(third.duration_since(second) >= Duration::from_secs(20));
    fixture.report().await;
    fixture.finish(false).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn cancelling_during_startup_retry_wait_exits_without_reporting() {
    let (_socket, refused) = refused_endpoint();
    let mut fixture = Fixture::start([refused]).await;
    fixture.opened(8).await;
    assert!(matches!(fixture.event(6).await, Event::Close));
    assert!(
        timeout(Duration::from_millis(150), fixture.events.recv())
            .await
            .is_err()
    );
    fixture.work.stop();
    fixture.finish(false).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn retries_a_refused_cdp_connection_then_matches_and_loads_the_waiting_page() {
    let browser = Chromium::start().await;
    let (_socket, refused) = refused_endpoint();
    let mut fixture = Fixture::start([
        refused,
        json!({"success":true,"data":{"ws":browser.endpoint}}),
    ])
    .await;
    let first = fixture.opened(8).await;
    assert!(matches!(fixture.event(6).await, Event::Close));
    let second = fixture.opened(14).await;
    assert!(second.duration_since(first) >= Duration::from_secs(10));
    assert!(matches!(fixture.event(8).await, Event::Match));
    assert!(matches!(fixture.event(8).await, Event::Home));
    fixture.work.stop();
    fixture.finish(true).await;
    browser.stop().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn reports_a_permanent_provider_error_immediately() {
    let mut fixture = Fixture::start([provider_error("window disabled")]).await;
    fixture.opened(8).await;
    fixture.report().await;
    fixture.finish(false).await;
}
