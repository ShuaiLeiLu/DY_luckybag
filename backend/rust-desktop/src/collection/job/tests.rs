use axum::{Json, Router, routing::post};
use futures_util::future::join_all;

use crate::browser::tests::{Server, Temp, login};

use super::*;

mod bitbrowser;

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
                        "externalId":format!("provider-{id}"),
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
async fn start_manual_requires_at_least_one_cookie() {
    let (workspace, _server, _generation) = fixture(None).await;
    let workspace = Arc::new(workspace);
    let reply = start_manual(&workspace, &[]);
    assert_eq!(reply.code, 400);
    assert_eq!(reply.message, NO_CK);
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
    assert_eq!(
        workspace.collection.status(&workspace, false).data["scope"],
        "redBag"
    );
    let reply = workspace.collection.scope(&workspace, "lottery");
    assert_eq!(reply.data["scope"], "redBag");
    job.stop();
    let reply = workspace.collection.status(&workspace, false);
    assert_eq!(reply.data["status"], "stopping");
    assert_eq!(reply.data["scope"], "redBag");
    workspace
        .collection
        .state
        .lock()
        .unwrap()
        .finish(generation, &job, &Ok(()), None);
    let reply = workspace.collection.status(&workspace, false);
    assert_eq!(reply.data["status"], "stopped");
    assert_eq!(reply.data["scope"], "lottery");
}

#[tokio::test]
async fn scheduled_collection_replaces_stopping_job_and_deduplicates_bitbrowser_targets() {
    let (workspace, _server, generation) = fixture(None).await;
    let unused = accounts(&workspace, generation, &[1]).await;
    let first = accounts(&workspace, generation, &[2, 12]).await;
    let second = accounts(&workspace, generation, &[3, 2]).await;
    let expected = accounts(&workspace, generation, &[2, 3]).await;
    let mut state = workspace.collection.state.lock().unwrap();
    let original = state.begin(Kinds::RED_BAG, true);
    assert_eq!(state.reply(Kinds::NONE).data["scope"], "redBag");
    assert_eq!(state.reply(Kinds::BOTH).data["scope"], "all");
    assert!(state.schedule(unused, Vec::new()).is_none());
    assert!(state.restart_sources.is_none());
    original.stop();
    assert!(state.schedule(first, Vec::new()).is_none());
    assert!(state.schedule(second, Vec::new()).is_none());
    let (replacement, Sources::BitBrowserGroup(targets)) = state
        .finish(generation, &original, &Ok(()), Some(Vec::new()))
        .unwrap()
    else {
        panic!("scheduled collectors keep their listed BitBrowser profiles")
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
async fn explicit_collection_stop_cancels_a_pending_scheduled_restart() {
    let (workspace, _server, generation) = fixture(None).await;
    let targets = accounts(&workspace, generation, &[2]).await;
    let current = {
        let mut state = workspace.collection.state.lock().unwrap();
        let current = state.begin(Kinds::NONE, false);
        current.stop();
        assert!(state.schedule(targets, Vec::new()).is_none());
        assert!(state.restart_sources.is_some());
        current
    };

    let stopped = workspace.collection.status(&workspace, true);
    assert_eq!(stopped.data["status"], "stopping");
    let mut state = workspace.collection.state.lock().unwrap();
    assert!(state.restart_sources.is_none());
    assert!(
        state
            .finish(generation, &current, &Ok(()), Some(Vec::new()))
            .is_none()
    );
    assert_eq!(state.reply(Kinds::NONE).data["status"], "stopped");
}

#[tokio::test]
async fn scheduled_replacement_requires_live_tasks_and_prefers_prepared_cookies() {
    let (workspace, _server, generation) = fixture(None).await;
    let targets = accounts(&workspace, generation, &[2]).await;
    {
        let mut state = workspace.collection.state.lock().unwrap();
        let current = state.begin(Kinds::NONE, true);
        current.stop();
        assert!(state.schedule(targets, Vec::new()).is_none());
        assert!(state.restart_sources.is_some());
        assert!(state.finish(generation, &current, &Ok(()), None).is_none());
        assert_eq!(state.reply(Kinds::LOTTERY).data["status"], "stopped");
        assert!(state.restart_sources.is_none());
    }
    let targets = accounts(&workspace, generation, &[2, 9]).await;
    let mut state = workspace.collection.state.lock().unwrap();
    let (_, Sources::Cookies(cookies)) = state
        .schedule(targets, vec!["sessionid=sched".into()])
        .unwrap()
    else {
        panic!("scheduled collection should start cookie worker when prepared cookies exist");
    };
    assert_eq!(cookies, vec!["sessionid=sched".to_owned()]);
    assert_eq!(state.reply(Kinds::NONE).data["status"], "running");
}

#[tokio::test]
async fn stopping_tasks_and_resetting_the_session_discard_queued_collectors() {
    let (workspace, _server, generation) = fixture(None).await;
    let targets = accounts(&workspace, generation, &[2]).await;
    let current = {
        let mut state = workspace.collection.state.lock().unwrap();
        let current = state.begin(Kinds::NONE, true);
        current.stop();
        state.schedule(targets, Vec::new());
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
                .finish(generation, &current, &Ok(()), Some(Vec::new()))
                .is_none()
        );
    }

    let targets = accounts(&workspace, generation, &[3]).await;
    let retiring = {
        let mut state = workspace.collection.state.lock().unwrap();
        let retiring = state.begin(Kinds::NONE, true);
        retiring.stop();
        state.schedule(targets, Vec::new());
        retiring
    };
    workspace.collection.reset(generation + 1);
    let mut state = workspace.collection.state.lock().unwrap();
    let next = state.begin(Kinds::NONE, false);
    assert!(
        state
            .finish(generation, &retiring, &Ok(()), Some(Vec::new()))
            .is_none()
    );
    assert!(Arc::ptr_eq(state.job.as_ref().unwrap(), &next));
    assert_eq!(state.reply(Kinds::NONE).data["status"], "running");
}
