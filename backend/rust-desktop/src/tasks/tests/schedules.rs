use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::*;

const DISPATCH: &str = "/api/taskSchedules/liveDispatch";
const STATUS: &str = "/api/manager/liveLotteryStatus";
const SAVE: &str = "/api/taskSchedules/save";
const ENABLE: &str = "/api/taskSchedules/setEnabled";
const REMOVE: &str = "/api/taskSchedules/remove";
const STOPPED_RUN: &str = "x-zhisuan-stopped-schedule-run";

fn scheduled_task(id: i64, schedule_id: i64, run_id: i64, window: i64) -> Value {
    json!({
        "id": id,
        "scheduleId": schedule_id,
        "scheduleRunId": run_id,
        "windowId": window,
        "templateId": 9,
        "taskType": "lottery",
        "profileId": format!("00000000-0000-0000-0000-{window:012}"),
        "externalId": format!("scheduled-fixture-{window}"),
        "status": "waiting",
        "scheduleDeadline": "2099-12-31T23:59:59Z"
    })
}

fn blocked_rest_task(id: i64) -> Json<Value> {
    let window = match id {
        201 | 302 => 1,
        202 => 2,
        _ => panic!("unexpected scheduled task: {id}"),
    };
    Json(json!({"code":200,"data":{
        "id":id,"windowId":window,"templateId":9,"taskType":"lottery","status":"waiting",
        "progress":{
            "resumeAt":"2099-12-31T23:59:59Z",
            "fill":{"taskType":"lottery","blockedAt":"2000-01-01T00:00:00Z"}
        }
    }}))
}

fn schedule_api() -> Router {
    auth()
        .route(
            "/api/manager/liveLotteryUpdate",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                authorize(&headers);
                assert_eq!(body["status"], "next");
                blocked_rest_task(body["id"].as_i64().unwrap())
            }),
        )
        .route(
            "/api/database/jsondb/get",
            post(|headers: HeaderMap, Json(input): Json<Value>| async move {
                authorize(&headers);
                assert_eq!(input["key"], "browser_api_config");
                let host = headers["host"].to_str().unwrap();
                let (address, port) = host.rsplit_once(':').unwrap();
                assert_eq!(address, "127.0.0.1");
                Json(json!({"code":200,"data":{
                    "host":address,"port":port,"token":"schedule-fixture-key"
                }}))
            }),
        )
        .route(
            "/group/list",
            post(|headers: HeaderMap| async move {
                assert_eq!(headers["x-api-key"], "schedule-fixture-key");
                assert!(!headers.contains_key("authorization"));
                Json(json!({"success":true,"data":{"list":[]}}))
            }),
        )
}

async fn set_scheduled_cookies(workspace: &Arc<Workspace>) -> Reply {
    call(workspace, "SetScheduledCollectionCookies", vec![json!([])]).await
}

async fn schedule_edit(workspace: &Arc<Workspace>, action: &str, input: Value) -> Reply {
    timeout(
        Duration::from_secs(2),
        call(workspace, "Request", vec![json!(action), input]),
    )
    .await
    .expect("schedule change stayed blocked by an in-flight poll")
}

async fn signal(notify: &Notify, label: &str) {
    timeout(Duration::from_secs(5), notify.notified())
        .await
        .unwrap_or_else(|_| panic!("fixture did not reach {label}"));
}

#[derive(Default)]
struct QueueFixture {
    removed: AtomicBool,
    dispatches: Mutex<Vec<Value>>,
    statuses: Mutex<Vec<Value>>,
    first_started: Notify,
    second_started: Notify,
}

#[tokio::test]
async fn scheduled_workers_acknowledge_only_after_a_slot_and_stop_only_the_mutated_run() {
    let fixture = Arc::new(QueueFixture::default());
    let app = schedule_api()
        .route(
            DISPATCH,
            post({
                let fixture = fixture.clone();
                move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    assert_eq!(input["waitForWorkerStart"], true);
                    fixture.dispatches.lock().unwrap().push(input);
                    let mut tasks = vec![scheduled_task(202, 1, 10, 2)];
                    if !fixture.removed.load(Ordering::Acquire) {
                        tasks.insert(0, scheduled_task(201, 2, 20, 1));
                        tasks.push(scheduled_task(203, 2, 20, 3));
                    }
                    async move { Json(json!({"code":200,"data":tasks})) }
                }
            }),
        )
        .route(
            STATUS,
            post({
                let fixture = fixture.clone();
                move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    let id = input["id"].as_i64().unwrap();
                    fixture.statuses.lock().unwrap().push(input);
                    match id {
                        201 => fixture.first_started.notify_one(),
                        202 => fixture.second_started.notify_one(),
                        _ => panic!("a cancelled, queued task started: {id}"),
                    }
                    async move { blocked_rest_task(id) }
                }
            }),
        )
        .route(
            REMOVE,
            post({
                let fixture = fixture.clone();
                move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    assert_eq!(input, json!({"id":2}));
                    fixture.removed.store(true, Ordering::Release);
                    async move {
                        (
                            [(STOPPED_RUN, "20")],
                            Json(json!({"code":200,"data":{"removed":true}})),
                        )
                    }
                }
            }),
        );
    let server = Server::run(app).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    assert!(fixture.dispatches.lock().unwrap().is_empty());
    assert_eq!(set_scheduled_cookies(&workspace).await.code, 200);
    signal(&fixture.first_started, "first scheduled worker start").await;
    assert_eq!(
        fixture.statuses.lock().unwrap().as_slice(),
        [json!({"id":201,"scheduleWorkerStarted":true})]
    );
    assert_eq!(
        fixture.dispatches.lock().unwrap()[0],
        json!({"waitForWorkerStart":true,"activeWorkerRuns":[]})
    );
    assert_eq!(set_scheduled_cookies(&workspace).await.code, 200);
    wait_for(|| {
        fixture
            .dispatches
            .lock()
            .unwrap()
            .iter()
            .any(|body| body["activeWorkerRuns"] == json!([10, 20]))
    })
    .await;
    wait_for(|| {
        fixture
            .statuses
            .lock()
            .unwrap()
            .iter()
            .any(|body| *body == json!({"id":201}))
    })
    .await;
    assert!(
        fixture
            .statuses
            .lock()
            .unwrap()
            .iter()
            .all(|body| body["id"] == 201)
    );

    let removed = schedule_edit(&workspace, "removeTaskSchedule", json!({"id":2})).await;
    assert_eq!(removed.code, 200, "{removed:?}");
    assert_eq!(removed.data, json!({"removed":true}));
    signal(
        &fixture.second_started,
        "other run receiving the worker slot",
    )
    .await;
    {
        let state = workspace.tasks.state.lock().unwrap();
        assert_eq!(state.work.len(), 1);
        assert!(state.work.contains_key(&(state.generation, 202)));
    }
    let statuses = fixture.statuses.lock().unwrap().clone();
    assert!(statuses.contains(&json!({"id":202,"scheduleWorkerStarted":true})));
    assert!(statuses.iter().all(|body| body["id"] != 203));
    assert_eq!(workspace.logout().await.code, 200);
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
}

#[derive(Default)]
struct InFlightFixture {
    dispatch_count: AtomicUsize,
    hold_after_enable: AtomicBool,
    stale_entered: Notify,
    stale_release: Notify,
    fresh_entered: Notify,
    fresh_release: Notify,
    old_session_entered: Notify,
    old_session_release: Notify,
    old_session_replied: Notify,
    statuses: Mutex<Vec<Value>>,
}

#[tokio::test]
async fn successful_schedule_edits_discard_stale_dispatch_and_logout_retires_inflight_work() {
    const OLD_DEADLINE: &str = "2092-12-31T23:59:59Z";
    const CURRENT_DEADLINE: &str = "2093-12-31T23:59:59Z";
    const UPDATED_DEADLINE: &str = "2094-12-31T23:59:59Z";
    let millis = |time| {
        chrono::DateTime::parse_from_rfc3339(time)
            .unwrap()
            .timestamp_millis()
    };
    let fixture = Arc::new(InFlightFixture::default());
    let app = schedule_api()
        .route(
            DISPATCH,
            post({
                let fixture = fixture.clone();
                move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    assert_eq!(input["waitForWorkerStart"], true);
                    let number = fixture.dispatch_count.fetch_add(1, Ordering::AcqRel);
                    let fixture = fixture.clone();
                    async move {
                        let task = if number == 0 {
                            assert_eq!(input["activeWorkerRuns"], json!([]));
                            fixture.stale_entered.notify_one();
                            fixture.stale_release.notified().await;
                            scheduled_task(301, 8, 80, 1)
                        } else if fixture.hold_after_enable.swap(false, Ordering::AcqRel) {
                            fixture.old_session_entered.notify_one();
                            fixture.old_session_release.notified().await;
                            fixture.old_session_replied.notify_one();
                            scheduled_task(303, 8, 82, 1)
                        } else {
                            if number == 1 {
                                fixture.fresh_entered.notify_one();
                                fixture.fresh_release.notified().await;
                            }
                            scheduled_task(302, 8, 81, 1)
                        };
                        let mut tracked = scheduled_task(399, 9, 90, 2);
                        tracked["status"] = json!("joined");
                        tracked["scheduleDeadline"] = json!(if number == 0 {
                            OLD_DEADLINE
                        } else {
                            UPDATED_DEADLINE
                        });
                        Json(json!({"code":200,"data":[task,tracked]}))
                    }
                }
            }),
        )
        .route(
            STATUS,
            post({
                let fixture = fixture.clone();
                move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    let id = input["id"].as_i64().unwrap();
                    fixture.statuses.lock().unwrap().push(input);
                    async move { blocked_rest_task(id) }
                }
            }),
        )
        .route(
            SAVE,
            post(|headers: HeaderMap, Json(input): Json<Value>| async move {
                authorize(&headers);
                assert_eq!(input, json!({"id":8,"name":"合成计划"}));
                Json(json!({"code":200,"data":{"id":8,"revision":2}}))
            }),
        )
        .route(
            ENABLE,
            post({
                let fixture = fixture.clone();
                move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    assert_eq!(input, json!({"id":8,"enabled":false}));
                    fixture.hold_after_enable.store(true, Ordering::Release);
                    async { Json(json!({"code":200,"data":{"id":8,"enabled":false}})) }
                }
            }),
        );
    let server = Server::run(app).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    assert_eq!(set_scheduled_cookies(&workspace).await.code, 200);
    signal(&fixture.stale_entered, "first dispatch request").await;
    let tracked = insert_scheduled(&workspace, 399, 2, 9, 90);
    let deadline = &tracked.schedule.as_ref().unwrap().deadline;
    deadline.send_replace(Some(millis(CURRENT_DEADLINE)));
    workspace.tasks.state.lock().unwrap().start_ready();
    assert!(takes_slot(&tracked));
    workspace.tasks.yield_slot(tracked.key);

    let saved = schedule_edit(
        &workspace,
        "saveTaskSchedule",
        json!({"id":8,"name":"合成计划"}),
    )
    .await;
    assert_eq!(saved.code, 200, "{saved:?}");
    assert_eq!(saved.data["revision"], 2);
    fixture.stale_release.notify_one();
    timeout(
        Duration::from_millis(1750),
        fixture.fresh_entered.notified(),
    )
    .await
    .expect("saving a schedule did not wake dispatch before the periodic poll");
    assert_eq!(*deadline.borrow(), Some(millis(CURRENT_DEADLINE)));
    assert!(fixture.statuses.lock().unwrap().is_empty());
    fixture.fresh_release.notify_one();
    wait_for(|| {
        fixture
            .statuses
            .lock()
            .unwrap()
            .contains(&json!({"id":302,"scheduleWorkerStarted":true}))
    })
    .await;
    assert_eq!(*deadline.borrow(), Some(millis(UPDATED_DEADLINE)));
    assert!(
        fixture
            .statuses
            .lock()
            .unwrap()
            .iter()
            .all(|input| input["id"] == 302),
        "an old dispatch started a worker"
    );

    let disabled = schedule_edit(
        &workspace,
        "setTaskScheduleEnabled",
        json!({"id":8,"enabled":false}),
    )
    .await;
    assert_eq!(disabled.code, 200, "{disabled:?}");
    signal(&fixture.old_session_entered, "dispatch after disable").await;
    assert_eq!(workspace.logout().await.code, 200);
    workspace.tasks.finish(tracked.key);
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    login(&workspace).await;
    fixture.old_session_release.notify_one();
    // Logout may abort the socket before the fixture sends its held response.
    let _ = timeout(
        Duration::from_millis(200),
        fixture.old_session_replied.notified(),
    )
    .await;
    assert!(
        fixture
            .statuses
            .lock()
            .unwrap()
            .iter()
            .all(|input| input["id"] == 302),
        "an old session dispatched a worker after logout"
    );
    assert!(workspace.tasks.state.lock().unwrap().work.is_empty());
    assert_eq!(workspace.logout().await.code, 200);
}

fn insert_scheduled(
    workspace: &Workspace,
    id: i64,
    window: i64,
    schedule_id: i64,
    run_id: i64,
) -> Arc<Work> {
    workspace
        .tasks
        .state
        .lock()
        .unwrap()
        .insert(
            0,
            member(id, window),
            Some(ScheduledWork {
                schedule_id,
                run_id,
                deadline: watch::channel(None).0,
                stopped: watch::channel(false).0,
            }),
        )
        .unwrap()
}

#[tokio::test]
async fn schedule_mutation_waits_for_the_stopped_worker_to_close() {
    let app = schedule_api().route(
        ENABLE,
        post(|headers: HeaderMap, Json(input): Json<Value>| async move {
            authorize(&headers);
            assert_eq!(input, json!({"id":4,"enabled":false}));
            (
                [(STOPPED_RUN, "40")],
                Json(json!({"code":200,"data":{"id":4,"enabled":false}})),
            )
        }),
    );
    let server = Server::run(app).await;
    for logout_during_cleanup in [false, true] {
        let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
        login(&workspace).await;
        let running = insert_scheduled(&workspace, 401, 1, 4, 40);
        let queued = insert_scheduled(&workspace, 402, 2, 4, 40);
        let unrelated = insert_scheduled(&workspace, 403, 3, 5, 41);
        workspace.tasks.state.lock().unwrap().start_ready();
        assert!(takes_slot(&running));
        assert!(!takes_slot(&queued));
        let mutation = tokio::spawn({
            let workspace = workspace.clone();
            async move {
                schedule_edit(
                    &workspace,
                    "setTaskScheduleEnabled",
                    json!({"id":4,"enabled":false}),
                )
                .await
            }
        });
        wait_for(|| *running.cancel.borrow() && *queued.cancel.borrow()).await;
        assert!(
            !mutation.is_finished(),
            "mutation returned before window cleanup"
        );
        assert!(!*unrelated.cancel.borrow());
        if logout_during_cleanup {
            assert_eq!(workspace.logout().await.code, 200);
        }

        workspace.tasks.finish(running.key);
        let reply = mutation.await.unwrap();
        if logout_during_cleanup {
            assert_eq!(reply.code, 409, "{reply:?}");
            assert!(*unrelated.cancel.borrow());
        } else {
            assert_eq!(reply.code, 200, "{reply:?}");
            assert_eq!(reply.data["enabled"], false);
            assert!(!*unrelated.cancel.borrow());
        }
        assert!(!takes_slot(&queued));
        workspace.tasks.finish(queued.key);
        workspace.tasks.finish(unrelated.key);
        assert_eq!(workspace.logout().await.code, 200);
    }
}

#[tokio::test]
async fn schedule_handoff_holds_replacements_for_the_same_plan_or_browser_window() {
    let starts = Arc::new(Mutex::new(Vec::<i64>::new()));
    let app = schedule_api()
        .route(
            DISPATCH,
            post({
                let starts = starts.clone();
                move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    assert_eq!(input["waitForWorkerStart"], true);
                    assert!(
                        input["activeWorkerRuns"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .all(|run| run.as_i64().unwrap() > 0)
                    );
                    let mut tasks = vec![
                        scheduled_task(411, 4, 42, 2),
                        scheduled_task(412, 6, 43, 1),
                        scheduled_task(413, 7, 44, 3),
                        scheduled_task(414, 0, 0, 4),
                    ];
                    tasks[0].as_object_mut().unwrap().remove("scheduleRunId");
                    tasks[1]["scheduleId"] = Value::Null;
                    tasks[1]["scheduleRunId"] = Value::Null;
                    let started = starts.lock().unwrap();
                    tasks.retain(|task| !started.contains(&task["id"].as_i64().unwrap()));
                    async move { Json(json!({"code":200,"data":tasks})) }
                }
            }),
        )
        .route(
            STATUS,
            post({
                let starts = starts.clone();
                move |headers: HeaderMap, Json(input): Json<Value>| {
                    authorize(&headers);
                    let id = input["id"].as_i64().unwrap();
                    if id == 413 {
                        assert_eq!(input["scheduleWorkerStarted"], true);
                    } else {
                        assert!(input.get("scheduleWorkerStarted").is_none());
                    }
                    starts.lock().unwrap().push(id);
                    async { (StatusCode::NOT_FOUND, Json(json!({"code":404}))) }
                }
            }),
        );
    let server = Server::run(app).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let old = insert_scheduled(&workspace, 401, 1, 4, 40);
    workspace.tasks.state.lock().unwrap().start_ready();
    assert!(takes_slot(&old));
    workspace.tasks.yield_slot(old.key);
    let old_without_plan = insert_scheduled(&workspace, 402, 5, 0, 0);
    workspace.tasks.state.lock().unwrap().start_ready();
    assert!(takes_slot(&old_without_plan));
    workspace.tasks.yield_slot(old_without_plan.key);

    assert_eq!(set_scheduled_cookies(&workspace).await.code, 200);
    wait_for(|| starts.lock().unwrap().len() >= 2).await;
    assert_eq!(*starts.lock().unwrap(), [413, 414]);
    assert!(*old.cancel.borrow());
    assert!(*old_without_plan.cancel.borrow());
    workspace.tasks.finish(old.key);
    wait_for(|| {
        let started = starts.lock().unwrap();
        started.contains(&411) && started.contains(&412)
    })
    .await;
    workspace.tasks.finish(old_without_plan.key);
    assert_eq!(workspace.logout().await.code, 200);
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
}

#[tokio::test]
async fn schedule_dispatch_with_an_invalid_deadline_leaves_the_active_workers_alone() {
    let polls = Arc::new(AtomicUsize::new(0));
    let second_poll = Arc::new(Notify::new());
    let app = schedule_api().route(
        DISPATCH,
        post({
            let second_poll = second_poll.clone();
            move |headers: HeaderMap, Json(input): Json<Value>| {
                authorize(&headers);
                assert_eq!(input["activeWorkerRuns"], json!([40, 41]));
                let mut first = scheduled_task(401, 4, 40, 1);
                first["scheduleDeadline"] = json!("invalid deadline");
                if polls.fetch_add(1, Ordering::Relaxed) == 1 {
                    second_poll.notify_one();
                }
                async move { Json(json!({"code":200,"data":[first,scheduled_task(402,5,41,2)]})) }
            }
        }),
    );
    let server = Server::run(app).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let first = insert_scheduled(&workspace, 401, 1, 4, 40);
    let second = insert_scheduled(&workspace, 402, 2, 5, 41);
    let legacy = insert_scheduled(&workspace, 403, 3, 0, 0);
    workspace.tasks.state.lock().unwrap().start_ready();
    assert_eq!(set_scheduled_cookies(&workspace).await.code, 200);
    signal(&second_poll, "dispatch after the malformed response").await;
    for work in [first, second, legacy] {
        assert!(!*work.cancel.borrow());
        assert_eq!(*work.schedule.as_ref().unwrap().deadline.borrow(), None);
        workspace.tasks.finish(work.key);
    }
    assert_eq!(workspace.logout().await.code, 200);
}
