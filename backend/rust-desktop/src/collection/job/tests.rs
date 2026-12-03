use axum::{Json, Router, routing::post};

use crate::browser::tests::{Server, Temp, login};

use super::*;

mod bitbrowser;
mod handoff;
mod lifetime;
mod reconnect;
mod scope_round;

#[test]
fn discovery_retry_spans_two_to_five_seconds() {
    assert_eq!(discovery_backoff(0), Duration::from_secs(2));
    assert_eq!(
        discovery_backoff(2_999_999_999),
        Duration::from_nanos(4_999_999_999)
    );
    assert_eq!(discovery_backoff(3_000_000_000), Duration::from_secs(2));
}

async fn fixture(native: Option<&Temp>) -> (Workspace, Server, u64) {
    let server = Server::run(
        Router::new()
            .route(
                "/api/user/login",
                post(|| async {
                    Json(json!({"code":200,"data":{
                        "userName":"user01","userId":1,"expireTime":5,
                        "session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                    }}))
                }),
            )
            .route(
                "/api/browser/openAccountBrowser",
                post(|Json(request): Json<Value>| async move {
                    let id = request["windowId"].as_i64().unwrap() % 10;
                    Json(json!({"code":200,"data":{
                        "profileId":format!("00000000-0000-0000-0000-{id:012}"),
                        "externalId":if id == 9 { "provider" } else { "" },
                    }}))
                }),
            ),
    )
    .await;
    let mut workspace = Workspace::connect(server.0, String::new()).unwrap();
    if let Some(native) = native {
        workspace.browsers = Arc::new(native.pool());
    }
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    (workspace, server, generation)
}

async fn accounts(workspace: &Workspace, generation: u64, ids: &[i64]) -> Vec<AccountTarget> {
    join_all(
        ids.iter()
            .map(|&id| browser::task_account(workspace, generation, id)),
    )
    .await
    .into_iter()
    .map(Result::unwrap)
    .collect()
}

#[test]
fn group_collection_preserves_group_order_and_only_uses_groups_with_selected_windows() {
    let groups = json!([
        {"windows":[{"id":10},{"id":11}]},
        {"windows":[{"id":20},{"id":21}]},
        {"windows":[{"id":30}]},
    ]);
    for (selection, expected) in [
        (vec![10], Some(vec![10, 11])),
        (vec![11, 10], Some(vec![10, 11])),
        (vec![21, 10], Some(vec![10, 11, 20, 21])),
        (vec![10, 99], None),
        (vec![10, 10], None),
        (vec![], None),
    ] {
        let accounts: Vec<_> = selection.iter().map(|id| json!({"windowId":id})).collect();
        assert_eq!(
            group_windows(groups.clone(), &accounts),
            expected,
            "{selection:?}"
        );
    }
}

#[tokio::test]
async fn scope_changes_keep_the_automatic_default_until_stopping_finishes() {
    let (workspace, _server, generation) = fixture(None).await;
    let previous = workspace.collection.scope(&workspace, "all");
    assert_eq!(previous.data["scope"], "all");
    let job = workspace
        .collection
        .state
        .lock()
        .unwrap()
        .begin(Kinds::RED_BAG, true);

    let preference = workspace.collection.scope(&workspace, "lottery");
    assert_eq!(preference.code, 200);
    assert_eq!(preference.data["scope"], "redBag");
    assert_eq!(workspace.collection.scope(&workspace, "unknown").code, 400);

    let stopping = workspace.collection.status(&workspace, true);
    assert_eq!(stopping.data["status"], "stopping");
    assert_eq!(stopping.data["scope"], "redBag");
    workspace
        .collection
        .state
        .lock()
        .unwrap()
        .finish(generation, &job, &Ok(()), None);
    let stopped = workspace.collection.status(&workspace, false);
    assert_eq!(stopped.data["status"], "stopped");
    assert_eq!(stopped.data["scope"], "lottery");
}

#[tokio::test]
async fn local_group_worker_releases_failed_start_before_returning_its_error() {
    let (workspace, _server, generation) = fixture(None).await;
    let workspace = Arc::new(workspace);
    let job = workspace
        .collection
        .state
        .lock()
        .unwrap()
        .begin(Kinds::LOTTERY, true);
    let (ready, startup) = oneshot::channel();
    let worker = tokio::spawn(run(
        workspace.clone(),
        generation,
        job,
        Sources::Group(Vec::new()),
        Some(ready),
    ));
    let failure = timeout(Duration::from_secs(3), startup)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err()
        .reply();
    assert_eq!(failure.code, 424);
    assert_eq!(
        failure.message,
        format!("所选账号窗口未能启动采集。{GROUP_NO_ACCOUNT}")
    );
    let status = workspace.collection.status(&workspace, false).data;
    assert_eq!(status["status"], "failed");
    assert_eq!(status["message"], GROUP_NO_ACCOUNT);
    assert_eq!(workspace.collection.threads(&workspace, 2.0).code, 200);
    worker.await.unwrap();
}

#[tokio::test]
async fn independent_group_window_lookups_run_concurrently_and_keep_original_error_order() {
    use axum::http::StatusCode;
    use tokio::sync::Notify;

    let later_lookup = Arc::new(Notify::new());
    let release_first = Arc::new(Notify::new());
    let server = Server::run(
        Router::new()
            .route(
                "/api/user/login",
                post(|| async {
                    Json(json!({"code":200,"data":{
                        "userName":"user01","userId":1,"expireTime":5,
                        "session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                    }}))
                }),
            )
            .route(
                "/api/manager/getGroupList",
                post(|| async {
                    Json(json!({"code":200,"data":[{"windows":[{"id":10},{"id":11}]}]}))
                }),
            )
            .route(
                "/api/browser/openAccountBrowser",
                post({
                    let later_lookup = later_lookup.clone();
                    let release_first = release_first.clone();
                    move |Json(request): Json<Value>| {
                        let later_lookup = later_lookup.clone();
                        let release_first = release_first.clone();
                        async move {
                            match request["windowId"].as_i64() {
                                Some(10) => {
                                    release_first.notified().await;
                                    (
                                        StatusCode::FORBIDDEN,
                                        Json(json!({"code":403,"message":"first window denied"})),
                                    )
                                }
                                Some(11) => {
                                    later_lookup.notify_one();
                                    (
                                        StatusCode::CONFLICT,
                                        Json(json!({"code":409,"message":"second window changed"})),
                                    )
                                }
                                _ => panic!("unexpected window lookup: {request}"),
                            }
                        }
                    }
                }),
            ),
    )
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let start = tokio::spawn(async move {
        start_with_group(
            &workspace,
            &[json!({"windowId":10,"templateId":9})],
            "lottery",
            &[json!("fixture=provided")],
        )
        .await
    });
    timeout(Duration::from_secs(3), later_lookup.notified())
        .await
        .unwrap();
    assert!(!start.is_finished());
    release_first.notify_one();
    let reply = timeout(Duration::from_secs(3), start)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.code, 403);
    assert_eq!(reply.message, "first window denied");
}

#[tokio::test]
async fn group_collection_validates_scope_and_existing_job_before_selecting_a_source() {
    use axum::http::StatusCode;
    use std::sync::atomic::{AtomicBool, Ordering};

    let valid = Arc::new(AtomicBool::new(false));
    let server = Server::run(Router::new()
        .route("/api/user/login", post(|| async { Json(json!({"code":200,"data":{
            "userName":"user01","userId":1,"session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
        }})) }))
        .route("/api/manager/getGroupList", post(|| async { Json(json!({"code":200,"data":[{"windows":[{"id":10}]}]})) }))
        .route("/api/browser/openAccountBrowser", post(|| async { Json(json!({"code":200,"data":{"externalId":"fixture"}})) }))
        .route("/api/manager/liveCollectionScope", post({
            let valid = valid.clone();
            move || {
                let valid = valid.clone();
                async move {
                    if valid.load(Ordering::Relaxed) {
                        (StatusCode::OK, Json(json!({"code":200,"data":{"scope":"lottery"}})))
                    } else {
                        (StatusCode::CONFLICT, Json(json!({"code":409,"message":"范围已变更"})))
                    }
                }
            }
        }))
    ).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let accounts = [json!({"windowId":10,"templateId":9})];
    let headers = [json!("fixture=provided")];
    for input in [headers.as_slice(), &[]] {
        let reply = start_with_group(&workspace, &accounts, "lottery", input).await;
        assert_eq!((reply.code, reply.message.as_str()), (409, "范围已变更"));
    }
    valid.store(true, Ordering::Relaxed);
    let job = workspace
        .collection
        .state
        .lock()
        .unwrap()
        .begin(Kinds::NONE, false);
    assert!(workspace.collection.state.lock().unwrap().is_running(&job));
    for input in [headers.as_slice(), &[]] {
        let reply = start_with_group(&workspace, &accounts, "lottery", input).await;
        assert_eq!(
            (reply.code, reply.message.as_str()),
            (409, "采集状态已变更，请重新启动任务。")
        );
        assert!(workspace.collection.state.lock().unwrap().is_running(&job));
    }
    job.stop();
    assert!(!workspace.collection.state.lock().unwrap().is_running(&job));
}

#[tokio::test]
async fn stopping_collector_accumulates_each_plan_profile_once_and_restores_dynamic_scope() {
    let (workspace, _server, generation) = fixture(None).await;
    let unused = accounts(&workspace, generation, &[1]).await;
    let first = accounts(&workspace, generation, &[2, 12]).await;
    let second = accounts(&workspace, generation, &[3, 2]).await;
    let expected = accounts(&workspace, generation, &[2, 3]).await;
    let mut state = workspace.collection.state.lock().unwrap();
    let original = state.begin(Kinds::RED_BAG, true);
    assert_eq!(state.reply(Kinds::NONE).data["scope"], "redBag");
    assert_eq!(state.reply(Kinds::BOTH).data["scope"], "all");
    assert!(state.schedule(unused, false).is_none());
    assert!(state.restart_sources.is_none());
    original.stop();
    assert!(state.start_for_tasks().is_none());
    assert!(matches!(state.restart_sources, Some(Sources::Running)));
    assert!(state.schedule(first, false).is_none());
    assert!(state.schedule(second, false).is_none());
    assert!(state.start_for_tasks().is_none());
    let (replacement, Sources::Group(targets)) = state
        .finish(generation, &original, &Ok(()), Some(false))
        .unwrap()
    else {
        panic!("scheduled collectors keep their listed profiles")
    };
    assert!(!Arc::ptr_eq(&replacement, &original));
    assert!(replacement.automatic);
    assert_eq!(targets.len(), expected.len());
    assert!(
        targets
            .iter()
            .zip(&expected)
            .all(|(actual, expected)| actual.same_profile(expected))
    );
    assert_eq!(state.reply(Kinds::NONE).data["scope"], "all");
    assert_eq!(state.reply(Kinds::LOTTERY).data["scope"], "lottery");
}

#[tokio::test]
async fn task_start_waits_for_manual_collection_cleanup_before_reusing_running_windows() {
    let (workspace, _server, generation) = fixture(None).await;
    let mut state = workspace.collection.state.lock().unwrap();
    let manual = state.begin(Kinds::NONE, false);
    assert!(state.start_for_tasks().is_none());
    assert!(state.restart_sources.is_none());
    assert_eq!(state.reply(Kinds::LOTTERY).data["status"], "running");
    assert!(state.reply(Kinds::LOTTERY).data["automatic"].is_null());

    manual.stop();
    assert!(state.start_for_tasks().is_none());
    assert!(matches!(state.restart_sources, Some(Sources::Running)));
    assert!(Arc::ptr_eq(state.job.as_ref().unwrap(), &manual));
    let (replacement, Sources::Running) = state
        .finish(generation, &manual, &Ok(()), Some(true))
        .unwrap()
    else {
        panic!("direct task startup reuses running windows")
    };
    assert!(!Arc::ptr_eq(&replacement, &manual));
    assert!(replacement.automatic);
    assert_eq!(state.reply(Kinds::RED_BAG).data["scope"], "redBag");
    assert!(state.restart_sources.is_none());
}

#[tokio::test]
async fn explicit_collection_stop_cancels_a_pending_task_restart() {
    let (workspace, _server, generation) = fixture(None).await;
    let current = {
        let mut state = workspace.collection.state.lock().unwrap();
        let current = state.begin(Kinds::NONE, false);
        current.stop();
        assert!(state.start_for_tasks().is_none());
        assert!(matches!(state.restart_sources, Some(Sources::Running)));
        current
    };

    let stopped = workspace.collection.status(&workspace, true);
    assert_eq!(stopped.data["status"], "stopping");
    let mut state = workspace.collection.state.lock().unwrap();
    assert!(state.restart_sources.is_none());
    assert!(
        state
            .finish(generation, &current, &Ok(()), Some(false))
            .is_none()
    );
    assert_eq!(state.reply(Kinds::NONE).data["status"], "stopped");
}

#[tokio::test]
async fn scheduled_replacement_requires_live_tasks_and_uses_the_latest_supported_source_mode() {
    let (workspace, _server, generation) = fixture(None).await;
    for (latest_cookies, ids, outcome) in [
        (None, vec![2], Ok(())),
        (Some(true), vec![2], Ok(())),
        (
            Some(false),
            vec![2],
            Err("平台拒绝了当前窗口的访问，已停止采集。".to_owned()),
        ),
    ] {
        let targets = accounts(&workspace, generation, &ids).await;
        let mut state = workspace.collection.state.lock().unwrap();
        let current = state.begin(Kinds::NONE, true);
        current.stop();
        assert!(state.schedule(targets, false).is_none());
        assert!(state.restart_sources.is_some());
        assert!(
            state
                .finish(generation, &current, &outcome, latest_cookies)
                .is_none()
        );
        assert_eq!(state.reply(Kinds::LOTTERY).data["status"], "stopped");
        assert!(state.restart_sources.is_none());
    }
    let targets = accounts(&workspace, generation, &[2, 9]).await;
    let mut state = workspace.collection.state.lock().unwrap();
    assert!(state.schedule(targets, true).is_none());
    assert_eq!(state.reply(Kinds::NONE).data["status"], "stopped");
}

#[tokio::test]
async fn stopping_tasks_and_resetting_the_session_discard_queued_collectors() {
    let (workspace, _server, generation) = fixture(None).await;
    let targets = accounts(&workspace, generation, &[2]).await;
    let current = {
        let mut state = workspace.collection.state.lock().unwrap();
        let current = state.begin(Kinds::NONE, true);
        current.stop();
        state.schedule(targets, false);
        assert!(state.restart_sources.is_some());
        assert!(state.reply(Kinds::NONE).data["accountSession"].is_null());
        current
    };
    workspace.collection.stop_automatic(generation);
    {
        let mut state = workspace.collection.state.lock().unwrap();
        assert!(state.restart_sources.is_none());
        assert!(
            state
                .finish(generation, &current, &Ok(()), Some(false))
                .is_none()
        );
    }

    let targets = accounts(&workspace, generation, &[3]).await;
    let retiring = {
        let mut state = workspace.collection.state.lock().unwrap();
        let retiring = state.begin(Kinds::NONE, true);
        retiring.stop();
        state.schedule(targets, false);
        retiring
    };
    workspace.collection.reset(generation + 1);
    let mut state = workspace.collection.state.lock().unwrap();
    let next = state.begin(Kinds::NONE, false);
    assert!(
        state
            .finish(generation, &retiring, &Ok(()), Some(false))
            .is_none()
    );
    assert!(Arc::ptr_eq(state.job.as_ref().unwrap(), &next));
    assert_eq!(state.reply(Kinds::NONE).data["status"], "running");
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn replacing_an_offline_group_waits_for_the_existing_listing_to_close() {
    let temp = Temp::new();
    let (workspace, _server, generation) = fixture(Some(&temp)).await;
    let [source, candidate, replacement] = accounts(&workspace, generation, &[1, 2, 3])
        .await
        .try_into()
        .ok()
        .unwrap();
    let page = workspace
        .browsers
        .collection_page(&workspace, generation, &source)
        .await
        .unwrap();
    let (account, observed) = watch::channel(AccountState::Online);
    let current = {
        let mut state = workspace.collection.state.lock().unwrap();
        let current = state.begin(Kinds::NONE, true);
        current.group_sources.lock().unwrap().push(GroupSource {
            page: page.clone(),
            account: observed,
        });
        assert!(state.schedule(vec![candidate], false).is_none());
        assert!(state.restart_sources.is_none());
        assert_eq!(state.reply(Kinds::NONE).data["status"], "running");
        current
    };
    account.send_replace(AccountState::Offline);
    {
        let mut state = workspace.collection.state.lock().unwrap();
        assert_eq!(state.reply(Kinds::NONE).data["accountSession"], "offline");
        assert!(state.schedule(vec![replacement], false).is_none());
        assert_eq!(state.reply(Kinds::NONE).data["status"], "stopping");
        assert!(*current.stop.borrow());
        assert!(page.is_open());
    }
    page.close().await;
    {
        let mut state = workspace.collection.state.lock().unwrap();
        let (_, Sources::Group(targets)) = state
            .finish(generation, &current, &Ok(()), Some(false))
            .unwrap()
        else {
            panic!("scheduled collectors keep their listed profiles")
        };
        assert_eq!(targets.len(), 1);
        assert!(state.restart_sources.is_none());
    }
    workspace.close_browsers().await;
}
