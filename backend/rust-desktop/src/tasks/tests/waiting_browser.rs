use std::{
    sync::atomic::{AtomicUsize, Ordering},
    sync::{OnceLock, Weak},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{response::Html, routing::get};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

use super::*;

const BROWSER_TIMEOUT: Duration = Duration::from_secs(12);
const SYNC_TIMEOUT: Duration = Duration::from_secs(3);

struct Assignment {
    pages: usize,
    request: Value,
    reply: oneshot::Sender<Value>,
}

impl Assignment {
    fn no_match(self, close_browser: bool) {
        let mut data = json!({"requestId": "1", "status": "NO_MATCH"});
        if close_browser {
            data["closeBrowserWhenNoMatch"] = json!(true);
        }
        self.reply.send(data).unwrap();
    }

    fn matched(self, key: Option<&str>, activity: &str) {
        self.matched_with_load_timeout(key, activity, 1);
    }

    fn matched_with_load_timeout(self, key: Option<&str>, activity: &str, seconds: u64) {
        let end = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 90;
        let mut data = json!({
            "requestId": "1",
            "status": "STRICT_MATCH",
            "roomLoadTimeoutSeconds": seconds,
            "room": {"webRid": "177", "roomId": "456", "endTime": end, "type": 3},
        });
        data["room"][activity] = json!("1");
        if let Some(key) = key {
            data["assignmentKey"] = json!(key);
        }
        self.reply.send(data).unwrap();
    }
}

#[derive(Clone, Copy)]
enum RoomLoads {
    Open,
    Legacy,
    Timeouts(usize),
    HttpError,
    Verification(VerificationReply),
}

#[derive(Clone, Copy)]
enum VerificationReply {
    Conflict,
    Saved {
        status: &'static str,
        close_browser: bool,
        offline_close: bool,
    },
}

impl RoomLoads {
    fn status(self) -> Value {
        let mut status = running(201);
        if matches!(self, Self::Legacy) {
            status["templateId"] = json!(17);
        } else {
            status["progress"] = json!({"templateRevision": 1});
        }
        if matches!(
            self,
            Self::Verification(VerificationReply::Saved {
                offline_close: true,
                ..
            })
        ) {
            status["offlineStopAction"] = json!("stop-close");
        }
        status
    }
}

struct Fixture {
    _temp: Temp,
    _bit: FakeBitBrowser,
    _server: Server,
    workspace: Arc<Workspace>,
    work: Arc<Work>,
    worker: JoinHandle<()>,
    assignments: mpsc::UnboundedReceiver<Assignment>,
    navigations: mpsc::UnboundedReceiver<&'static str>,
    updates: mpsc::UnboundedReceiver<(Value, usize)>,
    navigate_manually: Arc<Notify>,
}

impl Fixture {
    async fn start() -> Self {
        Self::with_room(RoomLoads::Open).await
    }

    async fn with_room(room_loads: RoomLoads) -> Self {
        let temp = Temp::new();
        let bit = FakeBitBrowser::start(&temp).await;
        let workspace_ref = Arc::new(OnceLock::<Weak<Workspace>>::new());
        let navigate_manually = Arc::new(Notify::new());
        let (assignment_tx, assignments) = mpsc::unbounded_channel();
        let (navigation_tx, navigations) = mpsc::unbounded_channel();
        let (update_tx, updates) = mpsc::unbounded_channel();
        let server = Server::run(
            auth_with_provider(bit.address())
                .route(
                    "/api/diagnostics/get",
                    post(|| async { Json(json!({"code": 200, "data": {}})) }),
                )
                .route(
                    "/api/manager/liveLotteryStatus",
                    post(move |headers: HeaderMap, Json(body): Json<Value>| async move {
                        authorize(&headers);
                        assert_eq!(body, json!({"id": 201}));
                        Json(json!({"code": 200, "data": room_loads.status()}))
                    }),
                )
                .route(
                    "/api/manager/assignRoom",
                    post({
                        let workspace_ref = workspace_ref.clone();
                        move |headers: HeaderMap, Json(body): Json<Value>| {
                            let workspace = workspace_ref.get().unwrap().upgrade().unwrap();
                            let assignment_tx = assignment_tx.clone();
                            async move {
                                authorize(&headers);
                                if !matches!(room_loads, RoomLoads::Legacy) {
                                    assert_eq!(body["liveTaskId"], 201);
                                }
                                assert_eq!(body["windowId"], 1);
                                let pages = page_count(&workspace, FIRST).await;
                                let (reply, result) = oneshot::channel();
                                assert!(assignment_tx.send(Assignment { pages, request: body, reply }).is_ok());
                                Json(json!({"code": 200, "data": result.await.unwrap()}))
                            }
                        }
                    }),
                )
                .route(
                    "/api/manager/liveLotteryUpdate",
                    post({
                        let workspace_ref = workspace_ref.clone();
                        move |headers: HeaderMap, Json(body): Json<Value>| {
                            let workspace = workspace_ref.get().unwrap().upgrade().unwrap();
                            let update_tx = update_tx.clone();
                            async move {
                                authorize(&headers);
                                assert_eq!(body["id"], 201);
                                let mut data = room_loads.status();
                                let mut code = StatusCode::OK;
                                if body["status"] == "verification"
                                    && let RoomLoads::Verification(reply) = room_loads
                                {
                                    assert_eq!(body["templateRevision"], 1);
                                    match reply {
                                        VerificationReply::Conflict => {
                                            code = StatusCode::CONFLICT;
                                            data = Value::Null;
                                        }
                                        VerificationReply::Saved { status, close_browser, .. } => {
                                            data["status"] = json!(status);
                                            data["closeBrowser"] = json!(close_browser);
                                        }
                                    }
                                }
                                if body["status"] != "next" || body["message"] != "" {
                                    let pages = page_count(&workspace, FIRST).await;
                                    update_tx.send((body, pages)).unwrap();
                                }
                                (code, Json(json!({"code":code.as_u16(),"data":data})))
                            }
                        }
                    }),
                )
                .route(
                    "/api/manager/syncLiveTemplate",
                    post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                        authorize(&headers);
                        assert_eq!(body, json!({"taskId": 201, "templateId": 9}));
                        Json(json!({"code": 200, "data": {"updated": [201], "queued": [], "skipped": []}}))
                    }),
                )
                .route(
                    "/",
                    get({
                        let navigation_tx = navigation_tx.clone();
                        move || {
                            navigation_tx.send("home").unwrap();
                            async {
                                Html(r"<!doctype html><title>Home fixture</title><script>
                                    window.addEventListener('load', async () => {
                                        await fetch('/switch');
                                        location.assign('/manual');
                                    });
                                </script>")
                            }
                        }
                    }),
                )
                .route(
                    "/switch",
                    get({
                        let navigate_manually = navigate_manually.clone();
                        move || {
                            let navigate_manually = navigate_manually.clone();
                            async move {
                                navigate_manually.notified().await;
                                StatusCode::NO_CONTENT
                            }
                        }
                    }),
                )
                .route(
                    "/manual",
                    get({
                        let navigation_tx = navigation_tx.clone();
                        move || {
                            navigation_tx.send("manual").unwrap();
                            async { Html("<!doctype html><title>Manual navigation fixture</title>") }
                        }
                    }),
                )
                .route(
                    "/177",
                    get({
                        let navigation_tx = navigation_tx.clone();
                        let attempts = Arc::new(AtomicUsize::new(0));
                        move || {
                            navigation_tx.send("room").unwrap();
                            let attempt = attempts.fetch_add(1, Ordering::Relaxed);
                            async move {
                                match room_loads {
                                    RoomLoads::Timeouts(count) if attempt < count => (
                                        StatusCode::OK,
                                        Html(r"<!doctype html><script>window.name='old';</script><img src='/slow'>"),
                                    ),
                                    RoomLoads::Timeouts(_) => (
                                        StatusCode::OK,
                                        Html(r"<!doctype html><script>fetch(window.name ? '/old-page' : '/fresh-page');</script>"),
                                    ),
                                    RoomLoads::HttpError => (StatusCode::FORBIDDEN, Html("forbidden")),
                                    RoomLoads::Open | RoomLoads::Legacy => (StatusCode::OK, Html("<!doctype html><title>Room fixture</title>")),
                                    RoomLoads::Verification(_) => (StatusCode::OK, Html(r#"<!doctype html>
                                        <meta http-equiv="Content-Security-Policy" content="frame-src 'none'">
                                        <iframe src="https://rmc.bytedance.com/verifycenter/captcha/v2"></iframe>"#)),
                                }
                            }
                        }
                    }),
                )
                .route("/slow", get(|| async {
                    sleep(Duration::from_secs(10)).await;
                    StatusCode::OK
                }))
                .route("/{page}", get(move |axum::extract::Path(page): axum::extract::Path<String>| {
                    if page == "fresh-page" || page == "old-page" {
                        navigation_tx.send(if page == "fresh-page" { "fresh page" } else { "old page" }).unwrap();
                    }
                    async { StatusCode::NO_CONTENT }
                })),
        )
        .await;
        let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
        workspace.tasks.home = Cow::Owned(server.url("/"));
        workspace.browsers = Arc::new(temp.pool());
        let workspace = Arc::new(workspace);
        workspace_ref.set(Arc::downgrade(&workspace)).unwrap();
        login(&workspace).await;
        let generation = workspace.session_generation().unwrap();
        let account = crate::browser::scheduled_account(&workspace, 1, FIRST, FIRST, 0).unwrap();
        let work = workspace
            .tasks
            .enqueue(generation, 0, vec![member(201, 1)])
            .unwrap()
            .pop()
            .unwrap();
        let worker = tokio::spawn(runner::execute(workspace.clone(), work.clone(), account));

        Self {
            _temp: temp,
            _bit: bit,
            _server: server,
            workspace,
            work,
            worker,
            assignments,
            navigations,
            updates,
            navigate_manually,
        }
    }

    async fn assignment(&mut self, limit: Duration, pages: usize) -> Assignment {
        let assignment = timeout(limit, self.assignments.recv())
            .await
            .expect("assignment request did not arrive")
            .unwrap();
        assert_eq!(assignment.pages, pages, "page count at assignment request");
        assignment
    }

    async fn navigation(&mut self, expected: &str) {
        let actual = timeout(BROWSER_TIMEOUT, self.navigations.recv())
            .await
            .expect("browser did not navigate")
            .unwrap();
        assert_eq!(actual, expected);
    }

    async fn update(&mut self, expected: &str) -> Value {
        let (update, _) = timeout(BROWSER_TIMEOUT, self.updates.recv())
            .await
            .expect("status update did not arrive")
            .unwrap();
        assert_eq!(update["status"], expected);
        update
    }

    async fn sync_template(&self) {
        let reply = self
            .workspace
            .request("syncLiveTemplate", &json!({"taskId": 201, "templateId": 9}))
            .await;
        assert_eq!(reply.code, 200, "{reply:?}");
    }

    async fn finish(self, pending: Option<Assignment>) {
        self.work.stop();
        if let Some(assignment) = pending {
            assignment.no_match(false);
        }
        timeout(BROWSER_TIMEOUT, self.worker)
            .await
            .unwrap()
            .unwrap();
        assert!(self.workspace.tasks.state.lock().unwrap().work.is_empty());
        assert_eq!(page_count(&self.workspace, FIRST).await, 0);
        self.workspace.close_browsers().await;
        assert_eq!(page_count(&self.workspace, FIRST).await, 0);
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_visits_home_once_and_preserves_manual_navigation_while_waiting() {
    let mut fixture = Fixture::start().await;
    fixture.assignment(BROWSER_TIMEOUT, 1).await.no_match(false);
    fixture.navigation("home").await;

    let timer_poll = fixture.assignment(BROWSER_TIMEOUT, 1).await;
    fixture.sync_template().await;
    timer_poll.no_match(false);
    let sync_poll = fixture.assignment(SYNC_TIMEOUT, 1).await;
    assert!(fixture.navigations.try_recv().is_err());

    fixture.navigate_manually.notify_one();
    fixture.navigation("manual").await;
    fixture.sync_template().await;
    sync_poll.no_match(false);
    let pending = fixture.assignment(SYNC_TIMEOUT, 1).await;
    assert!(fixture.navigations.try_recv().is_err());

    fixture.finish(Some(pending)).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_stays_closed_after_no_match_and_reopens_for_the_next_room() {
    let mut fixture = Fixture::start().await;
    fixture.assignment(BROWSER_TIMEOUT, 1).await.no_match(true);
    timeout(BROWSER_TIMEOUT, async {
        while page_count(&fixture.workspace, FIRST).await != 0 {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("account browser stayed open after no match");

    fixture.sync_template().await;
    let repeated_miss = fixture.assignment(SYNC_TIMEOUT, 0).await;
    fixture.sync_template().await;
    repeated_miss.no_match(true);
    fixture
        .assignment(SYNC_TIMEOUT, 0)
        .await
        .matched(Some("fixture-assignment"), "lotteryId");

    let assigned = fixture.update("assigned").await;
    assert_eq!(assigned["assignmentKey"], "fixture-assignment");
    fixture.navigation("room").await;
    assert_eq!(page_count(&fixture.workspace, FIRST).await, 1);
    assert!(fixture.navigations.try_recv().is_err());
    fixture.finish(None).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_no_match_releases_a_replaced_window_before_the_next_assignment() {
    let mut fixture = Fixture::start().await;
    let first_match = fixture.assignment(BROWSER_TIMEOUT, 1).await;
    let workspace = &fixture.workspace;
    let generation = workspace.session_generation().unwrap();
    let account = crate::browser::scheduled_account(workspace, 1, FIRST, FIRST, 0).unwrap();
    assert!(
        workspace
            .browsers
            .close_round_window(workspace, generation, &account, None)
            .await
    );
    let replacement = workspace
        .browsers
        .task_page(workspace, generation, &account)
        .await
        .unwrap();

    fixture.sync_template().await;
    first_match.no_match(true);
    fixture
        .assignment(SYNC_TIMEOUT, 1)
        .await
        .matched(Some("after-window-replaced"), "lotteryId");

    let (assigned, pages) = timeout(BROWSER_TIMEOUT, fixture.updates.recv())
        .await
        .expect("assignment was not registered")
        .unwrap();
    assert_eq!(assigned["status"], "assigned");
    assert_eq!(assigned["assignmentKey"], "after-window-replaced");
    assert_eq!(pages, 2, "task must open its tab before accepting the room");
    fixture.navigation("room").await;
    assert!(replacement.is_open());
    replacement.close().await;
    fixture.finish(None).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_opens_a_room_from_a_legacy_assignment_without_a_key() {
    let mut fixture = Fixture::with_room(RoomLoads::Legacy).await;
    let assignment = fixture.assignment(BROWSER_TIMEOUT, 1).await;
    assert_eq!(
        assignment.request,
        json!({
            "windowId":1,"templateId":9,"fansClubLottery":true,"redBagSpend":true
        })
    );
    assignment.matched(None, "lotteryId");
    fixture.navigation("room").await;
    assert!(fixture.updates.try_recv().is_err());
    fixture.finish(None).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_rematches_verification_conflicts_without_skipping_the_activity() {
    for (reply, expected_skips) in [
        (VerificationReply::Conflict, None),
        (
            VerificationReply::Saved {
                status: "waiting",
                close_browser: true,
                offline_close: false,
            },
            Some(json!(["1"])),
        ),
    ] {
        let mut fixture = Fixture::with_room(RoomLoads::Verification(reply)).await;
        fixture
            .assignment(BROWSER_TIMEOUT, 1)
            .await
            .matched(Some("verification-assignment"), "lotteryId");
        fixture.update("assigned").await;
        let saved = fixture.update("verification").await;
        assert_eq!(saved["activityId"], "1");
        let next = fixture.assignment(BROWSER_TIMEOUT, 1).await;
        assert_eq!(
            next.request.get("skippedActivityIds"),
            expected_skips.as_ref()
        );
        fixture.finish(Some(next)).await;
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_preserves_original_exception_window_disposition() {
    for (status, close_browser, offline_close, remaining) in [
        ("completed", false, false, 1),
        ("completed", true, false, 1),
        ("failed", false, false, 2),
        ("failed", true, false, 0),
        ("failed", false, true, 0),
    ] {
        let reply = VerificationReply::Saved {
            status,
            close_browser,
            offline_close,
        };
        let mut fixture = Fixture::with_room(RoomLoads::Verification(reply)).await;
        let assignment = fixture.assignment(BROWSER_TIMEOUT, 1).await;
        let workspace = &fixture.workspace;
        let generation = workspace.session_generation().unwrap();
        let account = crate::browser::scheduled_account(workspace, 1, FIRST, FIRST, 0).unwrap();
        let other = workspace
            .browsers
            .task_page(workspace, generation, &account)
            .await
            .unwrap();
        fixture.work.account.lock().unwrap().seen_offline = offline_close;
        assignment.matched(Some("verification-assignment"), "lotteryId");
        fixture.update("assigned").await;
        fixture.update("verification").await;
        wait_for(|| {
            fixture
                .workspace
                .tasks
                .state
                .lock()
                .unwrap()
                .work
                .is_empty()
        })
        .await;
        assert_eq!(
            page_count(&fixture.workspace, FIRST).await,
            remaining,
            "{status}, closeBrowser={close_browser}, offline_close={offline_close}"
        );
        assert_eq!(other.is_open(), remaining > 0);
        fixture.workspace.close_browsers().await;
        fixture.finish(None).await;
    }
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_reports_a_room_activity_for_the_wrong_task_kind_without_opening_it() {
    let mut fixture = Fixture::start().await;
    fixture
        .assignment(BROWSER_TIMEOUT, 1)
        .await
        .matched(Some("fixture-assignment"), "redBagId");
    let failed = fixture.update("failed").await;
    assert_eq!(failed["message"], "分配的活动与任务类型不一致");
    assert!(fixture.navigations.try_recv().is_err());
    fixture.finish(None).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_reports_the_service_assignment_error_without_truncating_it() {
    let mut fixture = Fixture::start().await;
    let message = "分房服务失败".repeat(40);
    fixture
        .assignment(BROWSER_TIMEOUT, 1)
        .await
        .reply
        .send(json!({"requestId":"1","status":"ERROR","retryable":false,"message":message}))
        .unwrap();
    let failed = fixture.update("failed").await;
    assert_eq!(failed["message"], message);
    assert!(fixture.navigations.try_recv().is_err());
    fixture.finish(None).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_retries_navigation_on_a_fresh_page_without_registering_the_room_twice() {
    let mut fixture = Fixture::with_room(RoomLoads::Timeouts(1)).await;
    fixture
        .assignment(BROWSER_TIMEOUT, 1)
        .await
        .matched(Some("first"), "lotteryId");
    assert_eq!(fixture.update("assigned").await["assignmentKey"], "first");
    fixture.navigation("room").await;
    fixture.navigation("room").await;
    fixture.navigation("fresh page").await;
    assert_eq!(page_count(&fixture.workspace, FIRST).await, 1);
    assert!(fixture.updates.try_recv().is_err());
    fixture.finish(None).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_rematches_after_a_second_navigation_failure_and_replaces_the_failed_page() {
    let mut fixture = Fixture::with_room(RoomLoads::Timeouts(2)).await;
    fixture
        .assignment(BROWSER_TIMEOUT, 1)
        .await
        .matched(Some("first"), "lotteryId");
    fixture.update("assigned").await;
    fixture.navigation("room").await;
    fixture.navigation("room").await;
    let next = fixture.update("next").await;
    assert_eq!(next["assignmentKey"], "first");
    assert_eq!(next["message"], "直播间跳转失败，更换直播间");
    let next_room = fixture.assignment(BROWSER_TIMEOUT, 1).await;
    assert_eq!(next_room.request["skippedActivityIds"], json!(["1"]));
    next_room.matched(Some("second"), "lotteryId");
    fixture.update("assigned").await;
    fixture.navigation("room").await;
    fixture.navigation("fresh page").await;
    fixture.finish(None).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_rematches_immediately_on_an_http_error() {
    let mut fixture = Fixture::with_room(RoomLoads::HttpError).await;
    // This case tests an HTTP response. The timeout cases keep the one-second budget.
    fixture
        .assignment(BROWSER_TIMEOUT, 1)
        .await
        .matched_with_load_timeout(Some("first"), "lotteryId", 5);
    fixture.update("assigned").await;
    fixture.navigation("room").await;
    let next_room = fixture.assignment(BROWSER_TIMEOUT, 1).await;
    assert_eq!(next_room.request["skippedActivityIds"], json!(["1"]));
    assert_eq!(
        fixture.navigations.try_recv(),
        Err(mpsc::error::TryRecvError::Empty)
    );
    fixture.finish(Some(next_room)).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn expired_activities_and_invalid_room_ids_are_registered_then_skipped() {
    let mut fixture = Fixture::start().await;
    let matching = fixture.assignment(BROWSER_TIMEOUT, 1).await;
    matching
        .reply
        .send(json!({
            "requestId":"1", "status":"STRICT_MATCH", "assignmentKey":"expired",
            "room":{"webRid":"177", "roomId":"456", "lotteryId":"1", "endTime":1},
        }))
        .unwrap();
    assert_eq!(fixture.update("assigned").await["assignmentKey"], "expired");

    let end = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
        + 90;
    let matching = fixture.assignment(BROWSER_TIMEOUT, 1).await;
    assert!(matching.request["skippedActivityIds"].is_null());
    matching
        .reply
        .send(json!({
            "requestId":"1", "status":"STRICT_MATCH", "assignmentKey":"invalid-room",
            "room":{"webRid":"177", "roomId":"missing", "lotteryId":"2", "endTime":end},
        }))
        .unwrap();
    assert_eq!(
        fixture.update("assigned").await["assignmentKey"],
        "invalid-room"
    );
    let pending = fixture.assignment(BROWSER_TIMEOUT, 1).await;
    assert_eq!(pending.request["skippedActivityIds"], json!(["2"]));
    assert!(fixture.navigations.try_recv().is_err());
    fixture.finish(Some(pending)).await;
}
