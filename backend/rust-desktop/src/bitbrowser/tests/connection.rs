use std::sync::atomic::AtomicBool;

use futures_util::future::join_all;
use tokio::sync::Notify;

use crate::browser::{self, tests::Server};

use super::*;

#[derive(Default)]
struct ProviderCalls {
    probes: AtomicUsize,
    opened: AtomicUsize,
    deleted: AtomicUsize,
    reject_probe: AtomicBool,
    hold_probe: AtomicBool,
    probe_started: Notify,
    release_probe: Notify,
}

async fn provider(key: &'static str) -> (Server, Arc<ProviderCalls>) {
    let calls = Arc::new(ProviderCalls::default());
    let server = Server::run(
        Router::new()
            .route(
                GROUPS,
                post({
                    let calls = calls.clone();
                    move |headers: HeaderMap, Json(input): Json<Value>| {
                        let calls = calls.clone();
                        async move {
                            check_provider_headers(&headers, key);
                            assert_eq!(input, json!({"page":0,"pageSize":1,"all":true}));
                            calls.probes.fetch_add(1, Ordering::Relaxed);
                            if calls.hold_probe.load(Ordering::Acquire) {
                                calls.probe_started.notify_one();
                                calls.release_probe.notified().await;
                            }
                            if calls.reject_probe.load(Ordering::Relaxed) {
                                (
                                    StatusCode::SERVICE_UNAVAILABLE,
                                    Json(json!({"success":false,"msg":"暂不可用"})),
                                )
                            } else {
                                (
                                    StatusCode::OK,
                                    Json(json!({"success":true,"data":{"list":[]}})),
                                )
                            }
                        }
                    }
                }),
            )
            .route(
                "/browser/open",
                post({
                    let calls = calls.clone();
                    move |headers: HeaderMap, Json(input): Json<Value>| {
                        check_provider_headers(&headers, key);
                        let id: i64 = input["id"]
                            .as_str()
                            .unwrap()
                            .strip_prefix("fixture-window-")
                            .unwrap()
                            .parse()
                            .unwrap();
                        assert!((7..19).contains(&id));
                        assert!(input["newPageUrl"].as_str().is_some());
                        calls.opened.fetch_add(1, Ordering::Relaxed);
                        async {
                            Json(
                                json!({"success":true,"data":{"ws":"ws://127.0.0.1:9922/fixture"}}),
                            )
                        }
                    }
                }),
            )
            .route(
                "/browserTag/list",
                post(move |headers: HeaderMap| async move {
                    check_provider_headers(&headers, key);
                    Json(json!({"success":true,"data":[{"id":"fixture-tag","tagName":"账号掉线"}]}))
                }),
            )
            .route(
                "/browserTag/delete",
                post({
                    let calls = calls.clone();
                    move |headers: HeaderMap, Json(input): Json<Value>| {
                        check_provider_headers(&headers, key);
                        assert_eq!(input["ids"], json!(["fixture-tag"]));
                        calls.deleted.fetch_add(1, Ordering::Relaxed);
                        async { Json(json!({"success":true})) }
                    }
                }),
            ),
    )
    .await;
    (server, calls)
}

fn check_provider_headers(headers: &HeaderMap, key: &str) {
    assert_eq!(headers["x-api-key"], key);
    assert!(!headers.contains_key("authorization"));
}

fn config(provider: &Server, key: &str) -> Value {
    json!({"port":provider.0.port().to_string(), "token":key})
}

struct Saved {
    by_user: [Mutex<Value>; 2],
    reads: AtomicUsize,
}

const SECOND_BEARER: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

async fn workbench(first: Value, second: Value) -> (Arc<Workspace>, Server, Arc<Saved>) {
    let saved = Arc::new(Saved {
        by_user: [Mutex::new(first), Mutex::new(second)],
        reads: AtomicUsize::new(0),
    });
    let server = Server::run(Router::new()
        .route("/api/user/login", post(|Json(input): Json<Value>| async move {
            let (id, token) = if input["username"] == "second" { (2, SECOND_BEARER) } else { (1, BEARER) };
            Json(json!({"code":200,"data":{"userId":id,"userName":input["username"],"session":token}}))
        }))
        .route("/api/user/logout", post(|| async { Json(json!({"code":200})) }))
        .route("/api/browser/openAccountBrowser", post(|headers: HeaderMap, Json(input): Json<Value>| async move {
            user(&headers);
            let id = input["windowId"].as_i64().unwrap();
            assert!((7..19).contains(&id));
            Json(json!({"code":200,"data":{"externalId":format!("fixture-window-{id}"),"seq":id}}))
        }))
        .route("/api/browser/clearExceptionTags", post(|headers: HeaderMap| async move {
            user(&headers);
            Json(json!({"code":200}))
        }))
        .route("/api/database/jsondb/get", post({
            let saved = saved.clone();
            move |headers: HeaderMap, Json(input): Json<Value>| {
                assert_eq!(input, json!({"key":CONFIG}));
                saved.reads.fetch_add(1, Ordering::Relaxed);
                let value = saved.by_user[user(&headers)].lock().unwrap().clone();
                async move { Json(json!({"code":200,"data":value})) }
            }
        }))
        .route("/api/database/jsondb/set", post({
            let saved = saved.clone();
            move |headers: HeaderMap, Json(input): Json<Value>| {
                let account = user(&headers);
                async move {
                    if input["key"] == CONFIG {
                        if input["value"]["port"] == "invalid" {
                            return (StatusCode::BAD_REQUEST, Json(json!({"code":400,"message":"配置无效"})));
                        }
                        *saved.by_user[account].lock().unwrap() = input["value"].clone();
                    }
                    (StatusCode::OK, Json(json!({"code":200})))
                }
            }
        }))
    ).await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    sign_in(&workspace, "first").await;
    (workspace, server, saved)
}

fn user(headers: &HeaderMap) -> usize {
    assert!(!headers.contains_key("x-api-key"));
    match headers["authorization"]
        .to_str()
        .unwrap()
        .strip_prefix("Bearer ")
    {
        Some(BEARER) => 0,
        Some(SECOND_BEARER) => 1,
        _ => panic!("unrecognized workspace session"),
    }
}

async fn sign_in(workspace: &Workspace, username: &str) {
    let reply = workspace
        .request("login", &json!({"username":username}))
        .await;
    assert_eq!(reply.code, 200, "{reply:?}");
}

#[tokio::test]
async fn a_draft_probe_does_not_replace_the_confirmed_provider_used_by_browser_commands() {
    let (first, first_calls) = provider(KEY).await;
    let (draft, draft_calls) = provider("synthetic-draft-key").await;
    let (workspace, _api, saved) = workbench(config(&first, KEY), Value::Null).await;
    let status_saved = status(&workspace, None).await;
    assert_eq!(status_saved.data["baseUrl"], first.url(""));
    first_calls.reject_probe.store(true, Ordering::Relaxed);

    let draft = status(&workspace, Some(&config(&draft, "synthetic-draft-key"))).await;
    assert_eq!(draft.data["available"], true);
    for room in [false, true] {
        let reply = browser::open(&workspace, 7, Some((&first.url("/fixture"), room))).await;
        assert_eq!(reply.data, json!({"success":true,"focused":true}));
    }
    assert_eq!(clear_exception_tags(&workspace).await.data["removed"], 1);
    assert_eq!(first_calls.opened.load(Ordering::Relaxed), 2);
    assert_eq!(first_calls.deleted.load(Ordering::Relaxed), 1);
    assert_eq!(first_calls.probes.load(Ordering::Relaxed), 1);
    assert_eq!(draft_calls.probes.load(Ordering::Relaxed), 1);
    assert_eq!(draft_calls.opened.load(Ordering::Relaxed), 0);
    assert_eq!(saved.reads.load(Ordering::Relaxed), 1);

    let refreshed = status(&workspace, None).await;
    assert_eq!(refreshed.data["available"], false);
    let reply = browser::open(&workspace, 7, Some((&first.url("/fixture"), false))).await;
    assert_eq!(reply.code, 503);
    assert_eq!(first_calls.opened.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn concurrent_browser_commands_share_the_initial_saved_provider_probe() {
    let (first, calls) = provider(KEY).await;
    let (workspace, _api, saved) = workbench(config(&first, KEY), Value::Null).await;
    let destination = first.url("/fixture");
    let replies =
        join_all((7..19).map(|id| browser::open(&workspace, id, Some((&destination, false)))))
            .await;
    assert!(replies.iter().all(|reply| reply.code == 200), "{replies:?}");
    assert_eq!(calls.opened.load(Ordering::Relaxed), 12);
    assert_eq!(calls.probes.load(Ordering::Relaxed), 1);
    assert_eq!(saved.reads.load(Ordering::Relaxed), 1);
}

#[tokio::test]
async fn only_saving_the_browser_configuration_invalidates_the_confirmed_provider() {
    let (first, first_calls) = provider(KEY).await;
    let (second, second_calls) = provider("synthetic-saved-key").await;
    let (workspace, _api, saved) = workbench(config(&first, KEY), config(&first, KEY)).await;
    let generation = workspace.session_generation().unwrap();
    let resolve = || async {
        browser_endpoint(&workspace, generation)
            .await
            .unwrap()
            .base_url()
            .to_owned()
    };
    assert_eq!(resolve().await, first.url(""));
    assert_eq!(
        workspace
            .request("setValue", &json!({"key":"unrelated","value":1}))
            .await
            .code,
        200
    );
    assert_eq!(
        workspace
            .request(
                "setValue",
                &json!({"key":CONFIG,"value":{"port":"invalid"}})
            )
            .await
            .code,
        400
    );
    assert_eq!(resolve().await, first.url(""));
    assert_eq!(saved.reads.load(Ordering::Relaxed), 1);
    let reply = workspace
        .request(
            "setValue",
            &json!({"key":CONFIG,"value":config(&second, "synthetic-saved-key")}),
        )
        .await;
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(resolve().await, second.url(""));
    assert_eq!(resolve().await, second.url(""));
    assert_eq!(saved.reads.load(Ordering::Relaxed), 2);
    assert_eq!(first_calls.probes.load(Ordering::Relaxed), 1);
    assert_eq!(second_calls.probes.load(Ordering::Relaxed), 1);

    assert_eq!(workspace.logout().await.code, 200);
    sign_in(&workspace, "second").await;
    let generation = workspace.session_generation().unwrap();
    assert_eq!(
        browser_endpoint(&workspace, generation)
            .await
            .unwrap()
            .base_url(),
        first.url("")
    );
    assert_eq!(first_calls.probes.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn an_inflight_provider_probe_cannot_replace_the_next_accounts_endpoint() {
    let (first, first_calls) = provider(KEY).await;
    let (second, second_calls) = provider("synthetic-second-key").await;
    let (workspace, _api, _) =
        workbench(config(&first, KEY), config(&second, "synthetic-second-key")).await;
    first_calls.hold_probe.store(true, Ordering::Release);
    let old = tokio::spawn({
        let workspace = workspace.clone();
        async move { status(&workspace, None).await }
    });
    tokio::time::timeout(Duration::from_secs(2), first_calls.probe_started.notified())
        .await
        .unwrap();
    assert_eq!(workspace.logout().await.code, 200);
    sign_in(&workspace, "second").await;
    first_calls.release_probe.notify_one();
    assert_eq!(old.await.unwrap().code, 409);

    let generation = workspace.session_generation().unwrap();
    let endpoint = browser_endpoint(&workspace, generation).await.unwrap();
    assert_eq!(endpoint.base_url(), second.url(""));
    let opened = browser::open(&workspace, 7, Some((&second.url("/fixture"), false))).await;
    assert_eq!(opened.code, 200, "{opened:?}");
    assert_eq!(first_calls.opened.load(Ordering::Relaxed), 0);
    assert_eq!(second_calls.opened.load(Ordering::Relaxed), 1);
    assert_eq!(second_calls.probes.load(Ordering::Relaxed), 1);
}
