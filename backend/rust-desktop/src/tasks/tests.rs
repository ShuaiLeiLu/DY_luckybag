use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use tokio::{
    sync::{Barrier, Notify},
    time::{sleep, timeout},
};

use super::*;
use crate::browser::tests::{FIRST, FakeBitBrowser, SECOND, Server, Temp, call, login, page_count};

mod browser_start;
mod offline;
mod startup_account;
mod template_sync;
mod waiting_browser;

fn member(id: i64, window: i64) -> Member {
    Member {
        id,
        window_id: window,
        template_id: 9,
        task_type: "lottery".into(),
        rest_task_type: None,
    }
}

#[test]
fn legacy_start_reply_accepts_a_missing_or_null_template_and_kind() {
    for data in [
        json!({"id":201,"windowId":1}),
        json!({"id":201,"windowId":1,"templateId":null,"taskType":null}),
    ] {
        let task = Member::deserialize(data).unwrap();
        assert_eq!(task.template_id, 0);
        assert!(task.task_type.is_empty());
        assert_eq!(task_collection_kinds(&task.task_type, None), Kinds::BOTH);
    }
}

fn takes_slot(work: &Work) -> bool {
    work.ready
        .try_acquire()
        .map(|permit| permit.forget())
        .is_ok()
}

#[test]
fn collection_scope_combines_live_and_queued_jobs_until_their_original_cleanup() {
    let queue = Queue::default();
    queue.configure(1, 1.0);
    assert_eq!(queue.collection_kinds(1), Kinds::NONE);
    assert_eq!(queue.with_collection_jobs(1, Some), Some(None));
    let lottery = member(20, 1);
    let red_bag = serde_json::from_value(json!({
        "id":21, "windowId":2, "templateId":9, "taskType":"redBag", "restTaskType":null,
    }))
    .unwrap();
    let jobs = queue.enqueue(1, 20, vec![lottery, red_bag]).unwrap();
    assert!(takes_slot(&jobs[0]));
    assert!(!takes_slot(&jobs[1]));
    assert_eq!(queue.collection_kinds(1), Kinds::BOTH);
    assert_eq!(
        queue.with_collection_jobs(1, std::convert::identity),
        Some(Vec::new())
    );
    assert_eq!(queue.with_collection_jobs(2, Some), Some(None));

    queue.cancel(1, |work| work.member.window_id == 2);
    assert_eq!(queue.collection_kinds(1), Kinds::LOTTERY);
    queue.set_collection_kinds(jobs[0].key, Kinds::RED_BAG);
    queue.cancel(1, |work| work.member.window_id == 1);
    assert_eq!(queue.collection_kinds(1), Kinds::RED_BAG);
    queue.finish(jobs[0].key);
    assert_eq!(queue.collection_kinds(1), Kinds::NONE);
    assert_eq!(queue.with_collection_jobs(1, Some), Some(None));

    queue.configure(2, 1.0);
    let with_rest = serde_json::from_value(json!({
        "id":21, "windowId":2, "templateId":9, "taskType":"redBag", "restTaskType":"lottery",
    }))
    .unwrap();
    queue.enqueue(2, 0, vec![with_rest]).unwrap();
    queue.set_collection_kinds(jobs[1].key, Kinds::RED_BAG);
    assert_eq!(queue.collection_kinds(1), Kinds::NONE);
    assert_eq!(queue.collection_kinds(2), Kinds::BOTH);
    assert!(queue.cancel_all(2).contains(&StopTarget::Single(21)));
    queue.set_collection_kinds((2, 21), Kinds::LOTTERY);
    assert_eq!(queue.collection_kinds(2), Kinds::NONE);
    assert_eq!(queue.with_collection_jobs(2, Some), Some(None));
}

#[test]
fn collection_scope_matches_original_main_and_rest_types() {
    for (main, rest, expected) in [
        ("lottery", None, Kinds::LOTTERY),
        ("redBag", None, Kinds::RED_BAG),
        ("lottery", Some("redBag"), Kinds::BOTH),
        ("redBag", Some("lottery"), Kinds::BOTH),
        ("redBag", Some("redBag"), Kinds::RED_BAG),
        ("lottery", Some("legacy"), Kinds::LOTTERY),
        ("", Some("redBag"), Kinds::BOTH),
    ] {
        assert_eq!(task_collection_kinds(main, rest), expected);
    }
}

#[tokio::test]
async fn window_removal_stops_existing_and_acknowledged_jobs_without_stopping_new_jobs() {
    let received = Arc::new(Notify::new());
    let respond = Arc::new(Notify::new());
    let server = Server::run(
        auth()
            .route(
                "/api/manager/stopLiveLotteryWindows",
                post({
                    let (received, respond) = (received.clone(), respond.clone());
                    move |headers: HeaderMap, Json(body): Json<Value>| {
                        authorize(&headers);
                        assert_eq!(body, json!({"windowIds":[1]}));
                        let (received, respond) = (received.clone(), respond.clone());
                        async move {
                            received.notify_one();
                            respond.notified().await;
                            Json(json!({"code":200,"data":{"taskIds":[3,5]}}))
                        }
                    }
                }),
            )
            .route(
                "/api/browser/openAccountBrowser",
                post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                    authorize(&headers);
                    assert_eq!(body, json!({"windowId":1}));
                    Json(json!({"code":200,"data":{"externalId":FIRST}}))
                }),
            ),
    )
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let existing = workspace
        .tasks
        .enqueue(generation, 0, vec![member(1, 1), member(2, 1)])
        .unwrap();
    let remove = tokio::spawn({
        let workspace = workspace.clone();
        async move { call(&workspace, "RemoveTaskWindows", vec![json!([1])]).await }
    });
    timeout(Duration::from_secs(2), received.notified())
        .await
        .unwrap();
    workspace.tasks.finish(existing[1].key);
    let late = workspace
        .tasks
        .enqueue(
            generation,
            0,
            vec![member(2, 1), member(3, 1), member(4, 1), member(5, 2)],
        )
        .unwrap();
    respond.notify_one();
    let reply = timeout(Duration::from_secs(2), remove)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(reply.data, json!({"cleanupFailed":false}));
    assert!(*existing[0].cancel.borrow());
    assert!(
        !*late[0].cancel.borrow(),
        "replacement with the same task ID"
    );
    assert!(
        *late[1].cancel.borrow(),
        "confirmed by the API while stopping"
    );
    assert!(
        !*late[2].cancel.borrow(),
        "new task outside the stop result"
    );
    assert!(!*late[3].cancel.borrow(), "task belongs to another window");
}

#[tokio::test]
async fn rejects_an_individual_start_response_for_a_different_window() {
    let server = Server::run(
        auth()
            .route("/api/browser/openAccountBrowser", post(|headers: HeaderMap, Json(input): Json<Value>| async move {
                authorize(&headers);
                assert_eq!(input["windowId"], 1);
                Json(json!({"code":200,"data":{"externalId":FIRST}}))
            }))
            .route("/api/manager/startTask", post(|headers: HeaderMap, Json(input): Json<Value>| async move {
                authorize(&headers);
                assert_eq!(input, json!({"mode":"liveLottery","windowId":1,"templateId":9,"continuous":true}));
                Json(json!({"code":200,"data":{"id":202,"windowId":2,"templateId":9,"taskType":"lottery"}}))
            })),
    ).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let response = start(
        &workspace,
        generation,
        &[json!({"windowId":1,"templateId":9})],
        StartKind::Lottery,
    )
    .await;
    assert_eq!(response.code, 502);
    assert_eq!(response.message, "本机服务返回了无效的直播任务");
    assert!(workspace.tasks.state.lock().unwrap().work.is_empty());
}

#[tokio::test]
async fn browser_start_failure_rechecks_a_conflict_then_releases_its_slot() {
    use std::sync::atomic::{AtomicI64, Ordering};

    let failures = Arc::new(AtomicI64::new(0));
    let server = Server::run(auth()
        .route("/api/manager/liveLotteryStatus", post(|| async {
            Json(json!({"code":200,"data":{"id":20,"templateId":9,"taskType":"lottery","status":"waiting"}}))
        }))
        .route("/api/manager/assignRoom", post(|| async { panic!("a task without a browser reached room matching"); }))
        .route("/api/manager/liveLotteryUpdate", post({
            let failures = failures.clone();
            move |Json(body): Json<Value>| {
                let attempt = failures.fetch_add(1, Ordering::AcqRel) + 1;
                assert_eq!(body["id"], 20);
                assert_eq!(body["status"], "browserStartError");
                assert_eq!(body["browserStartFailureCount"], attempt);
                assert!(body["message"].as_str().unwrap().contains("Playwright"));
                async move {
                    if attempt == 1 {
                        (StatusCode::CONFLICT, Json(json!({"code":409})))
                    } else {
                        (StatusCode::OK, Json(json!({"code":200,"data":{"id":20,"templateId":9,"taskType":"lottery",
                            "status":"waiting","browserRetrySeconds":10}})))
                    }
                }
            }
        }))).await;
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.browsers = Arc::new(crate::browser::Pool::default());
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let account = crate::browser::scheduled_account(&workspace, 1, "", "fixture", 0).unwrap();
    let jobs = workspace
        .tasks
        .enqueue(generation, 0, vec![member(20, 1), member(21, 2)])
        .unwrap();
    let first = jobs[0].clone();
    let worker = tokio::spawn(runner::execute(workspace.clone(), first.clone(), account));
    let other = timeout(Duration::from_secs(3), jobs[1].ready.acquire())
        .await
        .unwrap()
        .unwrap();
    other.forget();
    assert_eq!(failures.load(Ordering::Acquire), 2);
    first.stop();
    timeout(Duration::from_secs(3), worker)
        .await
        .unwrap()
        .unwrap();
    workspace.tasks.finish(jobs[1].key);
    assert_eq!(failures.load(Ordering::Acquire), 2);
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn worker_replaces_its_collection_scope_from_current_status_before_assignment() {
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let assigned = Arc::new(Notify::new());
    let server = Server::run(
        auth_with_provider(bit.address())
            .route(
                "/api/manager/liveLotteryStatus",
                post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                    authorize(&headers);
                    assert_eq!(body, json!({"id":20}));
                    Json(json!({"code":200,"data":{
                        "id":20,"templateId":9,"taskType":"redBag","restTaskType":null,"status":"waiting"
                    }}))
                }),
            )
            .route(
                "/api/manager/assignRoom",
                post({
                    let assigned = assigned.clone();
                    move |headers: HeaderMap, Json(body): Json<Value>| {
                        authorize(&headers);
                        assert_eq!(body, json!({
                            "windowId":1,"templateId":9,"fansClubLottery":true,"redBagSpend":true
                        }));
                        assigned.notify_one();
                        async { Json(json!({"code":200,"data":{"requestId":"1","status":"NO_MATCH"}})) }
                    }
                }),
            ),
    )
    .await;
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.tasks.home = Cow::Owned(server.url("/"));
    workspace.browsers = Arc::new(temp.pool());
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let target = crate::browser::scheduled_account(&workspace, 1, FIRST, FIRST, 0).unwrap();
    let work = workspace
        .tasks
        .enqueue(generation, 0, vec![member(20, 1)])
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(workspace.tasks.collection_kinds(generation), Kinds::LOTTERY);
    let runner = tokio::spawn(runner::execute(workspace.clone(), work.clone(), target));
    timeout(Duration::from_secs(10), assigned.notified())
        .await
        .unwrap();
    assert_eq!(workspace.tasks.collection_kinds(generation), Kinds::RED_BAG);
    work.stop();
    timeout(Duration::from_secs(2), runner)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(workspace.tasks.collection_kinds(generation), Kinds::NONE);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_rechecks_matching_immediately_after_the_assignment_version_changes() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let conflicted = Arc::new(AtomicBool::new(false));
    let rejected = Arc::new(Notify::new());
    let rematched = Arc::new(Notify::new());
    let state = {
        let conflicted = conflicted.clone();
        move || {
            let revision = if conflicted.load(Ordering::Acquire) {
                2
            } else {
                1
            };
            json!({"code":200,"data":{"id":20,"templateId":9,"taskType":"lottery",
                "status":"waiting","progress":{"templateRevision":revision}}})
        }
    };
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let server = Server::run(auth_with_provider(bit.address())
        .route("/api/manager/liveLotteryStatus", post({
            let state = state.clone();
            move || { let reply = state(); async { Json(reply) } }
        }))
        .route("/api/manager/liveLotteryUpdate", post({
            let rejected = rejected.clone();
            move |Json(body): Json<Value>| {
                let response = if body["status"] == "next" {
                    (StatusCode::OK, state())
                } else {
                    assert_eq!(body["status"], "assigned");
                    assert_eq!(body["templateRevision"], 1);
                    assert!(!conflicted.swap(true, Ordering::AcqRel));
                    rejected.notify_one();
                    (StatusCode::CONFLICT, json!({"code":409}))
                };
                async move { (response.0, Json(response.1)) }
            }
        }))
        .route("/api/manager/assignRoom", post({
            let rematched = rematched.clone();
            move |Json(body): Json<Value>| {
                let result = if body["templateRevision"] == 1 {
                    let end = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() + 90;
                    json!({"requestId":"1","status":"STRICT_MATCH","assignmentKey":"old",
                        "room":{"webRid":"177","roomId":"456","lotteryId":"8","endTime":end,"type":3}})
                } else {
                    assert_eq!(body["templateRevision"], 2);
                    rematched.notify_one();
                    json!({"requestId":"1","status":"NO_MATCH"})
                };
                async move { Json(json!({"code":200,"data":result})) }
            }
        }))).await;
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.tasks.home = Cow::Owned(server.url("/"));
    workspace.browsers = Arc::new(temp.pool());
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let account = crate::browser::scheduled_account(&workspace, 1, FIRST, FIRST, 0).unwrap();
    let work = workspace
        .tasks
        .enqueue(generation, 0, vec![member(20, 1)])
        .unwrap()
        .remove(0);
    let worker = tokio::spawn(runner::execute(workspace.clone(), work.clone(), account));
    timeout(Duration::from_secs(10), rejected.notified())
        .await
        .unwrap();
    timeout(Duration::from_secs(3), rematched.notified())
        .await
        .unwrap();
    work.stop();
    timeout(Duration::from_secs(3), worker)
        .await
        .unwrap()
        .unwrap();
    workspace.close_browsers().await;
}

#[test]
fn limits_fifo_workers_releases_idle_slots_and_resizes_the_limit() {
    let queue = Queue::default();
    queue.configure(1, 1.0);
    let jobs = queue
        .enqueue(1, 20, vec![member(20, 1), member(21, 2), member(22, 3)])
        .unwrap();
    assert!(takes_slot(&jobs[0]));
    assert!(!takes_slot(&jobs[1]));
    assert!(!takes_slot(&jobs[2]));
    queue.yield_slot(jobs[0].key);
    assert!(takes_slot(&jobs[1]));
    assert!(queue.requeue(&jobs[0], false));
    queue.configure(1, 1.1);
    assert!(takes_slot(&jobs[2]));
    assert!(!takes_slot(&jobs[0]));
    queue.configure(1, 1.0);
    queue.finish(jobs[2].key);
    assert!(!takes_slot(&jobs[0]));
    queue.finish(jobs[1].key);
    assert!(takes_slot(&jobs[0]));
}

#[test]
fn requeues_temporary_work_ahead_of_new_tasks_and_resumed_main_work_behind_them() {
    let queue = Queue::default();
    queue.configure(1, 1.0);
    let jobs = queue
        .enqueue(1, 0, vec![member(20, 1), member(21, 2)])
        .unwrap();
    assert!(takes_slot(&jobs[0]));
    assert!(queue.requeue(&jobs[0], true));
    assert!(takes_slot(&jobs[0]));
    assert!(!takes_slot(&jobs[1]));
    assert!(queue.requeue(&jobs[0], false));
    assert!(takes_slot(&jobs[1]));
    assert!(!takes_slot(&jobs[0]));
    queue.finish(jobs[1].key);
    assert!(takes_slot(&jobs[0]));
    jobs[0].stop();
    assert!(!queue.requeue(&jobs[0], true));
}

#[tokio::test]
async fn run_status_marks_only_current_tasks_waiting_for_a_worker() {
    let status_route = "/api/manager/liveLotteryRunStatus";
    let server = Server::run(auth().route(
        status_route,
        post(|| async {
            Json(json!({"code":200,"data":{"batchId":4,"tasks":[
                {"id":20,"status":"waiting"},{"id":21,"status":"waiting"},
                {"id":22,"status":"stopped"},{"id":23,"status":"waiting"},
                {"id":24,"status":"waiting"},null
            ]}}))
        }),
    ))
    .await;
    let workspace = Workspace::connect(server.0, String::new()).unwrap();
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let queue = &workspace.tasks;
    queue.configure(generation, 1.0);
    let jobs = queue
        .enqueue(generation, 4, (20..=23).map(|id| member(id, id)).collect())
        .unwrap();
    assert!(takes_slot(&jobs[0]));
    jobs[0].account.lock().unwrap().online = Some(false);
    jobs[1].account.lock().unwrap().online = Some(true);
    jobs[3].stop();
    let reply = workspace.run_status().await;
    assert_eq!(reply.data["tasks"][0]["accountSession"], "offline");
    assert!(reply.data["tasks"][1].get("accountSession").is_none());
    let values: Vec<_> = reply.data["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.get("queued"))
        .collect();
    assert_eq!(
        values,
        [None, Some(&Value::Bool(true)), None, None, None, None]
    );

    assert!(queue.requeue(&jobs[0], false));
    let mut single = Reply::data(json!({"id":20,"status":"waiting"}));
    queue.add_account_status(generation + 1, &mut single);
    assert!(single.data.get("queued").is_none());
    assert!(single.data.get("accountSession").is_none());
    queue.add_account_status(generation, &mut single);
    assert_eq!(single.data["queued"], true);
    assert!(single.data.get("accountSession").is_none());
}

#[tokio::test]
async fn worker_yields_only_during_unfilled_rest() {
    for blocked in [false, true] {
        let checked = Arc::new(Notify::new());
        let now = chrono::DateTime::<chrono::Utc>::from(std::time::SystemTime::now());
        let mut status = json!({"id":20,"templateId":9,"taskType":"lottery","status":"waiting",
            "progress":{"resumeAt":(now + chrono::Duration::minutes(1)).to_rfc3339()}});
        if blocked {
            status["progress"]["fill"] = json!({"taskType":"redBag","blockedAt":now.to_rfc3339()});
        }
        let server = Server::run(
            auth()
                .route(
                    "/api/manager/liveLotteryStatus",
                    post({
                        let status = status.clone();
                        move || {
                            let status = status.clone();
                            async move { Json(json!({"code":200,"data":status})) }
                        }
                    }),
                )
                .route(
                    "/api/manager/liveLotteryUpdate",
                    post({
                        let checked = checked.clone();
                        move |Json(body): Json<Value>| {
                            assert_eq!(body["status"], "next");
                            let status = status.clone();
                            checked.notify_one();
                            async move { Json(json!({"code":200,"data":status})) }
                        }
                    }),
                ),
        )
        .await;
        let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
        login(&workspace).await;
        let generation = workspace.session_generation().unwrap();
        workspace.tasks.configure(generation, 1.0);
        let jobs = workspace
            .tasks
            .enqueue(generation, 0, vec![member(20, 1), member(21, 2)])
            .unwrap();
        let account = crate::browser::scheduled_account(&workspace, 1, "", "fixture", 0).unwrap();
        let running = tokio::spawn(runner::execute(workspace.clone(), jobs[0].clone(), account));
        timeout(Duration::from_secs(2), checked.notified())
            .await
            .unwrap();
        if blocked {
            assert!(
                timeout(Duration::from_millis(200), jobs[1].ready.acquire())
                    .await
                    .is_err()
            );
        } else {
            let permit = timeout(Duration::from_secs(2), jobs[1].ready.acquire())
                .await
                .unwrap()
                .unwrap();
            permit.forget();
        }
        jobs[0].stop();
        timeout(Duration::from_secs(2), running)
            .await
            .unwrap()
            .unwrap();
        if blocked {
            assert!(takes_slot(&jobs[1]));
        }
    }
}

#[test]
fn cancellation_discards_waiting_work_from_the_current_login() {
    let queue = Queue::default();
    queue.configure(1, 1.0);
    let first = queue
        .enqueue(1, 20, vec![member(20, 1), member(21, 2)])
        .unwrap();
    assert!(takes_slot(&first[0]));
    queue.cancel(1, |work| work.member.window_id == 2);
    assert!(*first[1].cancel.borrow());
    assert!(first[1].ready.is_closed());
    assert!(!queue.state.lock().unwrap().waiting.contains(&first[1].key));
    assert!(queue.cancel_all(1).contains(&StopTarget::Batch(20)));
    for job in &first {
        queue.finish(job.key);
    }
    assert!(queue.cancel_all(1).is_empty());
    queue.configure(2, 1.0);
    assert!(queue.cancel_all(2).is_empty());
    assert!(queue.enqueue(1, 0, vec![member(20, 3)]).is_none());
    let new = queue.enqueue(2, 0, vec![member(20, 3)]).unwrap();
    queue.finish((1, 20));
    assert!(takes_slot(&new[0]));
    assert!(queue.stop_lifecycle(Some(1), false).is_empty());
    assert!(!*new[0].cancel.borrow());
    assert!(
        queue
            .stop_lifecycle(Some(2), true)
            .contains(&StopTarget::Single(20))
    );
    assert!(*new[0].cancel.borrow());
    assert!(queue.enqueue(2, 0, vec![member(21, 4)]).is_none());
}

#[test]
fn cancelled_resume_waiters_keep_only_scheduled_cleanup_attached() {
    for scheduled in [false, true] {
        let queue = Queue::default();
        queue.configure(1, 1.0);
        let work = {
            let mut state = queue.state.lock().unwrap();
            let schedule = scheduled.then(|| ScheduledWork {
                schedule_id: 1,
                run_id: 2,
                deadline: watch::channel(None).0,
                stopped: watch::channel(false).0,
            });
            let work = state.insert(0, member(20, 1), schedule).unwrap();
            state.start_ready();
            work
        };
        let others = queue.enqueue(1, 0, vec![member(21, 2)]).unwrap();
        assert!(takes_slot(&work));
        assert!(queue.requeue(&work, false));
        assert!(takes_slot(&others[0]));
        queue.cancel(1, |work| work.member.id == 20);
        let state = queue.state.lock().unwrap();
        assert!(state.waiting.is_empty());
        assert_eq!(state.work[&work.key].attached(), scheduled);
        assert_eq!(state.running, 1);
        assert!(state.work[&others[0].key].running);
        drop(state);

        assert_eq!(
            queue.cancel_all(1).contains(&StopTarget::Single(20)),
            scheduled
        );
    }
}

pub(super) fn auth() -> Router {
    Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{
                "userId":1,"userName":"user01","session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "expireTime":1,"taskConcurrency":1
            }}))
        }))
        .route("/api/user/logout", post(|| async { Json(json!({"code":200})) }))
        .route("/api/database/jsondb/set", post(|Json(body): Json<Value>| async move {
            assert_eq!(body["key"], "task_runtime_concurrency");
            assert_eq!(body["value"], json!(2.0));
            Json(json!({"code":200}))
        }))
}

pub(super) fn auth_with_provider(provider: std::net::SocketAddrV4) -> Router {
    auth().route(
        "/api/database/jsondb/get",
        post(move |Json(body): Json<Value>| {
            assert_eq!(body["key"], "browser_api_config");
            let config = json!({
                "host": provider.ip().to_string(),
                "port": provider.port().to_string(),
                "token": "provider-test-token"
            });
            async move { Json(json!({"code":200,"data":config})) }
        }),
    )
}

fn authorize(headers: &HeaderMap) {
    assert_eq!(
        headers["authorization"],
        "Bearer AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
    );
}

fn account_input() -> Value {
    json!([{"windowId":1,"templateId":9},{"windowId":2,"templateId":11}])
}

fn accounts() -> Value {
    json!([
        {"id":201,"windowId":1,"templateId":9,"taskType":"lottery"},
        {"id":202,"windowId":2,"templateId":11,"taskType":"redBag"}
    ])
}

fn running(id: i64) -> Value {
    let (window, template, kind) = if id == 201 {
        (1, 9, "lottery")
    } else {
        (2, 11, "redBag")
    };
    json!({"id":id,"windowId":window,"templateId":template,"taskType":kind,"status":"waiting"})
}

#[tokio::test]
async fn parallel_account_validation_reports_the_first_error_in_selection_order() {
    let first = Arc::new(Notify::new());
    let second = Arc::new(Notify::new());
    let server = Server::run(auth().route(
        "/api/browser/openAccountBrowser",
        post({
            let (first, second) = (first.clone(), second.clone());
            move |headers: HeaderMap, Json(body): Json<Value>| {
                authorize(&headers);
                let (first, second) = (first.clone(), second.clone());
                async move {
                    if body["windowId"] == 1 {
                        first.notified().await;
                        (
                            StatusCode::NOT_FOUND,
                            Json(json!({"code":404,"message":"第一个窗口不存在"})),
                        )
                    } else {
                        assert_eq!(body["windowId"], 2);
                        second.notify_one();
                        (
                            StatusCode::UNPROCESSABLE_ENTITY,
                            Json(json!({"code":422,"message":"第二个窗口无效"})),
                        )
                    }
                }
            }
        }),
    ))
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let repeated = call(
        &workspace,
        "StartBoundLiveTasks",
        vec![json!([{"windowId":1},{"windowId":1}])],
    )
    .await;
    assert_eq!(repeated.code, 400);
    assert_eq!(repeated.message, "账号窗口重复");
    let mut start = Box::pin(call(
        &workspace,
        "StartBoundLiveTasks",
        vec![account_input()],
    ));
    tokio::select! {
        _ = second.notified() => {},
        reply = &mut start => panic!("returned before both windows were checked: {reply:?}"),
        _ = sleep(Duration::from_secs(2)) => panic!("window checks did not run in parallel"),
    }
    assert!(
        timeout(Duration::from_millis(100), &mut start)
            .await
            .is_err()
    );
    first.notify_one();
    let reply = timeout(Duration::from_secs(2), start).await.unwrap();
    assert_eq!(reply.code, 404);
    assert_eq!(reply.message, "第一个窗口不存在");
}

async fn wait_for(check: impl Fn() -> bool) {
    timeout(Duration::from_secs(8), async {
        while !check() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("fixture did not reach expected state");
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn starts_selected_accounts_with_parallel_validation_and_stops_only_requested_workers() {
    let barrier = Arc::new(Barrier::new(2));
    let watched = Arc::new(Mutex::new(Vec::new()));
    let stopped = Arc::new(Mutex::new(Vec::new()));
    let assigned = Arc::new(Mutex::new(Vec::new()));
    let temp = Temp::new();
    let bit = FakeBitBrowser::start(&temp).await;
    let server = Server::run(auth_with_provider(bit.address())
        .route("/api/browser/openAccountBrowser", post(move |headers: HeaderMap, Json(body): Json<Value>| {
            authorize(&headers);
            let id = body["windowId"].as_i64().unwrap();
            let barrier = barrier.clone();
            async move {
                barrier.wait().await;
                Json(json!({"code":200,"data":{"externalId":if id == 1 { FIRST } else { SECOND }}}))
            }
        }))
        .route("/api/manager/startLiveLotteryBatch", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            authorize(&headers);
            assert_eq!(body, json!({"windowTemplates":true,"accounts":account_input()}));
            Json(json!({"code":200,"data":{"batchId":201,"tasks":accounts()}}))
        }))
        .route("/api/manager/liveLotteryStatus", post({
            let watched = watched.clone();
            move |Json(body): Json<Value>| {
                let id = body["id"].as_i64().unwrap();
                watched.lock().unwrap().push(id);
                async move { Json(json!({"code":200,"data":running(id)})) }
            }
        }))
        .route("/api/manager/assignRoom", post({
            let assigned = assigned.clone();
            move |Json(body): Json<Value>| {
                let window = body["windowId"].as_i64().unwrap();
                assert_eq!(body, json!({
                    "windowId":window,"templateId":if window == 1 { 9 } else { 11 },
                    "fansClubLottery":true,"redBagSpend":true
                }));
                assigned.lock().unwrap().push(window);
                async move { Json(json!({"code":200,"data":{"requestId":window.to_string(),"status":"NO_MATCH"}})) }
            }
        }))
        .route("/api/manager/stopSelectedLiveLotteryTasks", post({
            let stopped = stopped.clone();
            move |Json(body): Json<Value>| {
                assert_eq!(body, json!({"batchId":201,"windowIds":[1]}));
                stopped.lock().unwrap().push(201);
                async { Json(json!({"code":200,"data":{"batchId":201,"tasks":accounts()}})) }
            }
        }))
        .route("/api/manager/stopTask", post({
            let stopped = stopped.clone();
            move |Json(body): Json<Value>| {
                assert_eq!(body, json!({"mode":"liveLottery","id":202}));
                stopped.lock().unwrap().push(202);
                async { Json(json!({"code":200})) }
            }
        }))).await;
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    workspace.tasks.home = Cow::Owned(server.url("/"));
    workspace.browsers = Arc::new(temp.pool());
    let workspace = Arc::new(workspace);
    let forbidden = call(&workspace, "StartBoundLiveTasks", vec![account_input()]).await;
    assert_eq!(forbidden.code, 401);
    login(&workspace).await;
    for invalid in [
        json!([]),
        json!([{"windowId":1,"templateId":-1}]),
        json!([{"windowId":1},{"windowId":1}]),
    ] {
        assert_eq!(
            call(&workspace, "StartBoundLiveTasks", vec![invalid])
                .await
                .code,
            400
        );
    }
    let started = call(&workspace, "StartBoundLiveTasks", vec![account_input()]).await;
    assert_eq!(started.code, 200, "{started:?}");
    wait_for(|| !watched.lock().unwrap().is_empty()).await;
    assert_eq!(*watched.lock().unwrap(), [201]);
    assert_eq!(workspace.set_task_concurrency(2.0).await.code, 200);
    wait_for(|| watched.lock().unwrap().contains(&202)).await;
    wait_for(|| {
        let assigned = assigned.lock().unwrap();
        assigned.contains(&1) && assigned.contains(&2)
    })
    .await;
    let stopped_first = call(
        &workspace,
        "StopSelectedLiveLotteryTasks",
        vec![json!(201), json!([1])],
    )
    .await;
    assert_eq!(stopped_first.code, 200);
    wait_for(|| {
        let state = workspace.tasks.state.lock().unwrap();
        state.work.len() == 1 && state.work.contains_key(&(state.generation, 202))
    })
    .await;
    assert_eq!(
        call(&workspace, "StopLiveLotteryTask", vec![json!(202)])
            .await
            .code,
        200
    );
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    assert_eq!(*stopped.lock().unwrap(), [201, 202]);
    workspace.close_browsers().await;
}

#[tokio::test]
async fn stop_all_cancels_local_workers_and_requests_each_batch_once() {
    let attempts = Arc::new(Mutex::new(0));
    let app = auth().route(
        "/api/manager/stopLiveLotteryBatch",
        post({
            let attempts = attempts.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                authorize(&headers);
                assert_eq!(body, json!({"batchId":201}));
                let mut count = attempts.lock().unwrap();
                *count += 1;
                async { (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code":503}))) }
            }
        }),
    );
    let server = Server::run(app).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    let signed_out = call(&workspace, "StopAllLiveLotteryTasks", vec![]).await;
    assert_eq!(signed_out.code, 200);
    assert_eq!(signed_out.data, json!({"stopped":true}));
    assert_eq!(*attempts.lock().unwrap(), 0);
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let work = workspace
        .tasks
        .enqueue(generation, 201, vec![member(201, 1), member(202, 2)])
        .unwrap();
    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    for job in work {
        assert!(*job.cancel.borrow());
        workspace.tasks.finish(job.key);
    }
    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .data,
        json!({"stopped":true})
    );
    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    assert_eq!(*attempts.lock().unwrap(), 1);
}

#[tokio::test]
async fn stop_all_retries_a_still_attached_worker_after_a_single_stop_failure() {
    let attempts = Arc::new(Mutex::new(0));
    let app = auth()
        .route(
            "/api/manager/liveLotteryRunStatus",
            post(|| async { Json(json!({"code":200,"data":{"id":201,"status":"waiting"}})) }),
        )
        .route(
            "/api/manager/stopTask",
            post({
                let attempts = attempts.clone();
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    authorize(&headers);
                    assert_eq!(body, json!({"mode":"liveLottery","id":201}));
                    let mut count = attempts.lock().unwrap();
                    *count += 1;
                    let status = if *count == 1 {
                        StatusCode::SERVICE_UNAVAILABLE
                    } else {
                        StatusCode::OK
                    };
                    async move { (status, Json(json!({"code":status.as_u16()}))) }
                }
            }),
        );
    let server = Server::run(app).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let work = workspace
        .tasks
        .enqueue(generation, 0, vec![member(201, 1)])
        .unwrap();
    assert!(takes_slot(&work[0]));
    work[0].account.lock().unwrap().online = Some(true);

    assert_eq!(
        call(&workspace, "StopLiveLotteryTask", vec![json!(201)])
            .await
            .code,
        503
    );
    assert!(*work[0].cancel.borrow());
    assert_eq!(
        workspace.run_status().await.data["accountSession"],
        "online"
    );

    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    assert_eq!(*attempts.lock().unwrap(), 2);
    assert!(
        workspace
            .run_status()
            .await
            .data
            .get("accountSession")
            .is_none()
    );
    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    assert_eq!(*attempts.lock().unwrap(), 2);
    assert_eq!(workspace.tasks.state.lock().unwrap().running, 1);
    workspace.tasks.finish(work[0].key);
    assert_eq!(workspace.tasks.state.lock().unwrap().running, 0);
}

#[tokio::test]
async fn selected_stop_preserves_the_api_errors_for_invalid_batches_and_windows() {
    let server = Server::run(auth().route(
        "/api/manager/stopSelectedLiveLotteryTasks",
        post(|headers: HeaderMap, Json(input): Json<Value>| async move {
            authorize(&headers);
            let message = match (input["batchId"].as_i64(), &input["windowIds"]) {
                (Some(0), windows) if windows == &json!([1]) => "批量直播任务编号无效",
                (Some(201), windows) if windows == &json!([1, 1]) || windows == &json!([]) => {
                    "请选择有效的账号窗口"
                }
                _ => panic!("unexpected stop request: {input}"),
            };
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"code":400,"message":message,"data":null})),
            )
        }),
    ))
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    for (batch, windows, message) in [
        (0, json!([1]), "批量直播任务编号无效"),
        (201, json!([1, 1]), "请选择有效的账号窗口"),
        (201, json!([]), "请选择有效的账号窗口"),
    ] {
        let reply = call(
            &workspace,
            "StopSelectedLiveLotteryTasks",
            vec![json!(batch), windows],
        )
        .await;
        assert_eq!((reply.code, reply.message.as_str()), (400, message));
    }
}

#[tokio::test]
async fn selected_stop_uses_only_valid_returned_members_in_the_selected_batch() {
    let results = Arc::new(Mutex::new(VecDeque::from([
        json!({"batchId":222,"tasks":[{"id":201,"windowId":1}]}),
        json!({"batchId":201,"tasks":[{"id":"bad","windowId":1}]}),
        json!({"batchId":201,"tasks":[null,{"windowId":1},{"id":999,"windowId":1}]}),
        json!({"batchId":201,"tasks":[
            {"id":201,"windowId":1,"status":"waiting"},
            {"id":202,"windowId":2,"status":"waiting"},
            {"id":203,"windowId":1}
        ]}),
    ])));
    let server = Server::run(auth().route(
        "/api/manager/stopSelectedLiveLotteryTasks",
        post(move |headers: HeaderMap, Json(input): Json<Value>| {
            authorize(&headers);
            assert_eq!(input, json!({"batchId":201,"windowIds":[1]}));
            let data = results.lock().unwrap().pop_front().unwrap();
            async move { Json(json!({"code":200,"data":data})) }
        }),
    ))
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    workspace.tasks.configure(generation, 1.0);
    let jobs = workspace
        .tasks
        .enqueue(
            generation,
            201,
            vec![member(200, 3), member(201, 1), member(202, 2)],
        )
        .unwrap();
    let other_batch = workspace
        .tasks
        .enqueue(generation, 222, vec![member(203, 1)])
        .unwrap();
    for code in [502, 502, 200] {
        let reply = stop_selected(&workspace, 201, &[json!(1)]).await;
        assert_eq!(reply.code, code, "{reply:?}");
        assert!(jobs.iter().all(|work| !*work.cancel.borrow()));
        assert!(!*other_batch[0].cancel.borrow());
    }
    let reply = stop_selected(&workspace, 201, &[json!(1)]).await;
    assert_eq!(reply.code, 200);
    assert!(reply.data["tasks"][0].get("queued").is_none());
    assert_eq!(reply.data["tasks"][1]["queued"], true);
    assert!(!*jobs[0].cancel.borrow());
    assert!(*jobs[1].cancel.borrow());
    assert!(!*jobs[2].cancel.borrow());
    assert!(!*other_batch[0].cancel.borrow());
}

#[tokio::test]
async fn account_changes_and_window_close_send_one_authorized_stop_per_task_or_batch_first() {
    let actions = Arc::new(Mutex::new(Vec::new()));
    let server = Server::run(
        Router::new()
            .route("/api/user/login", post(|| async {
                Json(json!({"code":200,"data":{
                    "userId":1,"userName":"user01","session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                    "expireTime":1,"taskConcurrency":1
                }}))
            }))
            .route("/api/{*path}",post({
                let actions = actions.clone();
                move |axum::extract::Path(path): axum::extract::Path<String>, headers: HeaderMap, Json(body): Json<Value>| {
                    authorize(&headers);
                    let data = match path.as_str() {
                        "diagnostics/get" => json!({}),
                        "taskSchedules/liveDispatch" => json!([]),
                        "manager/stopTask" => {
                            assert_eq!(body, json!({"mode":"liveLottery","id":301}));
                            actions.lock().unwrap().push(path);
                            Value::Null
                        }
                        "manager/stopLiveLotteryBatch" => {
                            assert_eq!(body, json!({"batchId":201}));
                            actions.lock().unwrap().push(path);
                            Value::Null
                        }
                        "user/changePassword" | "user/unbindDevice" | "user/logout" => {
                            actions.lock().unwrap().push(path);
                            Value::Null
                        }
                        _ => panic!("unexpected route {path}"),
                    };
                    async move { Json(json!({"code":200,"data":data})) }
                }
            })),
    ).await;

    let signed_out = Workspace::connect(server.0, String::new()).unwrap();
    signed_out.close_desktop().await;
    assert!(actions.lock().unwrap().is_empty());

    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    for (action, expected_path) in [
        ("changePassword", "user/changePassword"),
        ("unbindDevice", "user/unbindDevice"),
        ("close", "user/logout"),
    ] {
        login(&workspace).await;
        let generation = workspace.session_generation().unwrap();
        assert_eq!(set_collection_cookies(&workspace, &[]).code, 200);
        assert!(workspace.tasks.state.lock().unwrap().schedules.is_some());
        let mut jobs = workspace
            .tasks
            .enqueue(generation, 201, vec![member(201, 1), member(202, 2)])
            .unwrap();
        jobs.extend(
            workspace
                .tasks
                .enqueue(generation, 0, vec![member(301, 3)])
                .unwrap(),
        );

        if action == "close" {
            workspace.close_desktop().await;
            assert!(workspace.session_generation().is_err());
        } else {
            let reply = workspace.request(action, &json!({})).await;
            assert_eq!(reply.code, 200, "{reply:?}");
        }
        let mut requests = std::mem::take(&mut *actions.lock().unwrap());
        assert_eq!(requests.pop().as_deref(), Some(expected_path));
        requests.sort_unstable();
        assert_eq!(
            requests,
            ["manager/stopLiveLotteryBatch", "manager/stopTask"]
        );
        assert!(workspace.tasks.state.lock().unwrap().schedules.is_none());
        for job in jobs {
            assert!(*job.cancel.borrow());
            workspace.tasks.finish(job.key);
        }
    }
    assert!(workspace.tasks.state.lock().unwrap().closed);
}

#[tokio::test]
async fn window_close_uses_one_budget_for_stop_and_logout_when_the_api_hangs() {
    let stopping = Arc::new(Notify::new());
    let (logout, mut logged_out) = tokio::sync::mpsc::unbounded_channel();
    let server = Server::run(
        Router::new()
            .route("/api/user/login", post(|| async {
                Json(json!({"code":200,"data":{
                    "userId":1,"userName":"user01","session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                    "expireTime":1,"taskConcurrency":1
                }}))
            }))
            .route(
                "/api/manager/stopTask",
                post({
                    let stopping = stopping.clone();
                    move |headers: HeaderMap, Json(body): Json<Value>| {
                        authorize(&headers);
                        assert_eq!(body, json!({"mode":"liveLottery","id":201}));
                        let stopping = stopping.clone();
                        async move {
                            stopping.notify_one();
                            std::future::pending::<Json<Value>>().await
                        }
                    }
                }),
            )
            .route(
                "/api/user/logout",
                post(move || {
                    logout.send(()).unwrap();
                    async { Json(json!({"code":200})) }
                }),
            ),
    )
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let work = workspace
        .tasks
        .enqueue(generation, 0, vec![member(201, 1)])
        .unwrap()
        .remove(0);
    let closing = tokio::spawn({
        let workspace = workspace.clone();
        async move { workspace.close_desktop().await }
    });
    timeout(Duration::from_secs(1), stopping.notified())
        .await
        .unwrap();
    assert!(*work.cancel.borrow());
    timeout(Duration::from_secs(3), closing)
        .await
        .expect("exit waited for the stalled request")
        .unwrap();
    assert!(logged_out.try_recv().is_err());
    assert!(workspace.tasks.state.lock().unwrap().closed);
}

#[tokio::test]
async fn window_close_cancels_local_work_while_a_task_operation_holds_the_lock() {
    let server = Server::run(auth().route(
        "/api/manager/stopTask",
        post(|| async { Json(json!({"code":200})) }),
    ))
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let work = workspace
        .tasks
        .enqueue(generation, 0, vec![member(201, 1)])
        .unwrap()
        .remove(0);
    let mut stopped = work.cancel.subscribe();
    let control = workspace.tasks.change.lock().await;
    let closing = tokio::spawn({
        let workspace = workspace.clone();
        async move { workspace.close_desktop().await }
    });
    timeout(Duration::from_secs(1), stopped.wait_for(|stopped| *stopped))
        .await
        .unwrap()
        .unwrap();
    assert!(
        workspace
            .tasks
            .enqueue(generation, 0, vec![member(202, 1)])
            .is_none()
    );
    drop(control);
    timeout(Duration::from_secs(2), closing)
        .await
        .unwrap()
        .unwrap();
    assert!(workspace.session_generation().is_err());
}

mod collection;
mod receipts;
mod red_bag;
mod schedules;
