use std::sync::Arc;

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use tokio::net::TcpListener;
use tokio::sync::Notify;

use super::*;

const ALICE: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const BOB: &str = "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";

async fn server(app: Router) -> (Workspace, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let std::net::SocketAddr::V4(address) = listener.local_addr().unwrap() else {
        unreachable!()
    };
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (
        Workspace::connect(address, "stable-profile".into()).unwrap(),
        task,
    )
}

fn login_response(name: &str, token: &str) -> Json<Value> {
    Json(
        json!({"code":200,"data":{"userName":name,"userId":1,"session":token,"expireTime":5,"taskConcurrency":75.5}}),
    )
}

#[tokio::test]
async fn authenticates_with_the_local_profile_keeps_the_token_private_and_persists_concurrency() {
    let diagnostics = Arc::new(Notify::new());
    let app = Router::new()
        .route(
            LOGIN,
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["x-zhisuan-desktop-profile"], "stable-profile");
                assert_eq!(body["userName"], "user01");
                login_response("user01", ALICE)
            }),
        )
        .route(
            DIAGNOSTICS_GET,
            post({
                let diagnostics = diagnostics.clone();
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    let diagnostics = diagnostics.clone();
                    async move {
                        assert_eq!(headers["authorization"], format!("Bearer {ALICE}"));
                        assert_eq!(body, json!({}));
                        diagnostics.notify_one();
                        Json(json!({"code":200,"data":{}}))
                    }
                }
            }),
        )
        .route(
            "/api/database/jsondb/set",
            post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], format!("Bearer {ALICE}"));
                assert_eq!(body["key"], CONCURRENCY_KEY);
                assert_eq!(body["value"], json!(200.0));
                Json(json!({"code":200,"data":null}))
            }),
        )
        .route(
            "/api/manager/liveLotteryRunStatus",
            post(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], format!("Bearer {ALICE}"));
                Json(json!({"code":200,"data":{"batchId":9007199254740993123u64}}))
            }),
        )
        .route(
            LOGOUT,
            post(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], format!("Bearer {ALICE}"));
                Json(json!({"code":200,"data":null}))
            }),
        );
    let (workspace, task) = server(app).await;
    assert_eq!(workspace.task_concurrency().code, 401);
    let login = workspace
        .request(
            "login",
            &json!({"userName":"user01","password":"test-only"}),
        )
        .await;
    assert_eq!(login.data, json!({"userName":"user01","expireTime":5}));
    tokio::time::timeout(Duration::from_secs(1), diagnostics.notified())
        .await
        .unwrap();
    assert!(!serde_json::to_string(&login).unwrap().contains(ALICE));
    assert_eq!(workspace.task_concurrency().data, json!(75.5));
    assert_eq!(
        workspace.set_task_concurrency(500.0).await.data,
        json!(200.0)
    );
    assert_eq!(workspace.task_concurrency().data, json!(200.0));
    assert_eq!(
        workspace.run_status().await.data["batchId"],
        9007199254740993123u64
    );
    assert_eq!(workspace.logout().await.code, 200);
    assert_eq!(workspace.task_concurrency().code, 401);
    task.abort();
}

#[tokio::test]
async fn replacing_the_document_interrupts_its_pending_login_and_releases_the_session_lock() {
    let old_requested = Arc::new(Notify::new());
    let release_old = Arc::new(Notify::new());
    let app = Router::new().route(
        LOGIN,
        post({
            let (old_requested, release_old) = (old_requested.clone(), release_old.clone());
            move |Json(input): Json<Value>| {
                let (old_requested, release_old) = (old_requested.clone(), release_old.clone());
                async move {
                    if input["userName"] == "old-page" {
                        old_requested.notify_one();
                        release_old.notified().await;
                        return login_response("old-page", ALICE);
                    }
                    assert_eq!(input["userName"], "new-page");
                    login_response("new-page", BOB)
                }
            }
        }),
    );
    let (workspace, server) = server(app).await;
    let workspace = Arc::new(workspace);
    let documents = crate::DocumentLifetime::default();
    let old = tokio::spawn({
        let workspace = workspace.clone();
        let document = documents.capture().unwrap();
        async move {
            document
                .run(workspace.request("login", &json!({"userName":"old-page"})))
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(2), old_requested.notified())
        .await
        .unwrap();
    documents.committed();
    let reply = tokio::time::timeout(Duration::from_secs(2), old)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.code, 409);
    assert!(workspace.session_generation().is_err());
    let login = tokio::time::timeout(
        Duration::from_secs(2),
        documents
            .capture()
            .unwrap()
            .run(workspace.request("login", &json!({"userName":"new-page"}))),
    )
    .await
    .unwrap();
    release_old.notify_one();
    assert_eq!(login.code, 200, "{login:?}");
    assert_eq!(workspace.state().session.as_ref().unwrap().token, BOB);
    server.abort();
}

#[tokio::test]
async fn late_unauthorized_response_cannot_clear_the_next_login() {
    let arrived = Arc::new(Notify::new());
    let finish = Arc::new(Notify::new());
    let app = Router::new()
        .route(
            LOGIN,
            post(|Json(body): Json<Value>| async move {
                if body["userName"] == "first01" {
                    login_response("first01", ALICE)
                } else {
                    login_response("second01", BOB)
                }
            }),
        )
        .route(
            "/api/user/getUserInfo",
            post({
                let (arrived, finish) = (arrived.clone(), finish.clone());
                move |headers: HeaderMap| {
                    let (arrived, finish) = (arrived.clone(), finish.clone());
                    async move {
                        if headers["authorization"] == format!("Bearer {ALICE}") {
                            arrived.notify_one();
                            finish.notified().await;
                            (StatusCode::UNAUTHORIZED, Json(json!({"code":401})))
                        } else {
                            assert_eq!(headers["authorization"], format!("Bearer {BOB}"));
                            (
                                StatusCode::OK,
                                Json(json!({"code":200,"data":{"userName":"second01"}})),
                            )
                        }
                    }
                }
            }),
        );
    let (workspace, task) = server(app).await;
    let workspace = Arc::new(workspace);
    assert_eq!(
        workspace
            .request("login", &json!({"userName":"first01"}))
            .await
            .code,
        200
    );
    let old = tokio::spawn({
        let workspace = workspace.clone();
        async move { workspace.request("userInfo", &json!({})).await }
    });
    arrived.notified().await;
    assert_eq!(
        workspace
            .request("login", &json!({"userName":"second01"}))
            .await
            .code,
        200
    );
    finish.notify_one();
    assert_eq!(old.await.unwrap().code, 409);
    assert_eq!(
        workspace.request("userInfo", &json!({})).await.data["userName"],
        "second01"
    );
    task.abort();
}

#[tokio::test]
async fn legacy_login_fields_keep_the_original_expiry_and_invalid_session_result() {
    let app = Router::new()
        .route(
            LOGIN,
            post(|Json(body): Json<Value>| async move {
                let mut data = json!({"userName":"user01","userId":1,"session":ALICE});
                match body["userName"].as_str().unwrap() {
                    "null01" => data["expireTime"] = Value::Null,
                    "invalid01" => data["session"] = json!("short"),
                    "missing01" => (),
                    _ => unreachable!(),
                }
                Json(json!({"code":200,"data":data}))
            }),
        )
        .route(
            DIAGNOSTICS_GET,
            post(|| async { Json(json!({"code":200,"data":{}})) }),
        )
        .route(
            "/api/user/getUserInfo",
            post(|headers: HeaderMap| async move {
                assert_eq!(headers["authorization"], format!("Bearer {ALICE}"));
                Json(json!({"code":200,"data":{"userName":"user01"}}))
            }),
        );
    let (workspace, task) = server(app).await;
    for user in ["missing01", "null01"] {
        let reply = workspace
            .request("login", &json!({"userName":user,"password":"test-only"}))
            .await;
        assert_eq!(reply.code, 200);
        assert_eq!(reply.data, json!({"userName":"user01","expireTime":0}));
    }
    let invalid = workspace
        .request(
            "login",
            &json!({"userName":"invalid01","password":"test-only"}),
        )
        .await;
    assert_eq!(invalid.code, 502);
    assert_eq!(invalid.message, "本地服务返回了无效会话");
    assert!(!invalid.retryable);
    assert_eq!(
        workspace.request("userInfo", &json!({})).await.data,
        json!({"userName":"user01"})
    );
    task.abort();
}

#[tokio::test]
async fn optional_reply_fields_accept_null_but_keep_status_and_type_validation() {
    let app = Router::new().route(
        "/api/user/register",
        post(|Json(body): Json<Value>| async move {
            let status = match body["case"].as_str().unwrap() {
                "success" | "invalid-message" | "invalid-retry" => StatusCode::OK,
                "unavailable" => StatusCode::SERVICE_UNAVAILABLE,
                "invalid-status" => StatusCode::UNAUTHORIZED,
                _ => unreachable!(),
            };
            let mut reply = json!({
                "code":if status == StatusCode::SERVICE_UNAVAILABLE {503} else {200},
                "message":null,"retryable":null,"data":{"ready":true}
            });
            match body["case"].as_str().unwrap() {
                "invalid-message" => reply["message"] = json!(123),
                "invalid-retry" => reply["retryable"] = json!("yes"),
                _ => (),
            }
            (status, Json(reply))
        }),
    );
    let (workspace, task) = server(app).await;
    for (name, code, retryable) in [
        ("success", 200, false),
        ("unavailable", 503, true),
        ("invalid-message", 502, true),
        ("invalid-retry", 502, true),
        ("invalid-status", 502, true),
    ] {
        let reply = workspace.request("register", &json!({"case":name})).await;
        assert_eq!((reply.code, reply.retryable), (code, retryable), "{name}");
        if code != 502 {
            assert!(reply.message.is_empty());
            assert_eq!(reply.data, json!({"ready":true}));
        }
    }
    task.abort();
}

#[tokio::test]
async fn rejects_unknown_routes_large_bodies_and_invalid_envelopes_and_never_redirects() {
    let app = Router::new()
        .route(
            "/api/user/register",
            post(|| async {
                (
                    StatusCode::TEMPORARY_REDIRECT,
                    [("location", "/api/user/login")],
                )
            }),
        )
        .route(
            LOGIN,
            post(|| async {
                panic!("redirect must not be followed");
            }),
        )
        .route(
            "/api/user/getUserInfo",
            post(|| async { Json(json!({"code":401,"data":null})) }),
        )
        .route(
            "/api/history/list",
            post(|| async { format!(r#"{{"code":200,"data":"{}"}}"#, "x".repeat(RESPONSE_LIMIT)) }),
        );
    let (workspace, task) = server(app).await;
    assert_eq!(
        workspace
            .request("/api/user/getUserInfo", &json!({}))
            .await
            .code,
        403
    );
    let large = workspace
        .request("register", &json!({"x":"y".repeat(BODY_LIMIT)}))
        .await;
    assert_eq!(large.code, 400);
    assert_eq!(large.message, "请求数据无效或超过 1 MiB");
    for reply in [
        workspace.request("register", &json!({})).await,
        workspace.request("userInfo", &json!({})).await,
        workspace.request("listHistory", &json!({})).await,
    ] {
        assert_eq!(reply.code, 502);
        assert!(reply.retryable);
    }
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    let reply = workspace.request("userInfo", &json!({})).await;
    assert_eq!(reply.code, 503);
    assert_eq!(reply.message, "无法连接 API 服务，请检查网络及服务状态。");
    assert!(reply.retryable);
}

#[tokio::test]
async fn public_auth_routes_do_not_leak_bearer_and_unbind_clears_local_session() {
    let app = Router::new()
        .route(
            LOGIN,
            post(|headers: HeaderMap| async move {
                assert!(headers.get("authorization").is_none());
                login_response("user01", ALICE)
            }),
        )
        .route(
            DIAGNOSTICS_GET,
            post(|| async { Json(json!({"code":200,"data":{}})) }),
        )
        .route(
            REGISTER,
            post(|headers: HeaderMap| async move {
                assert!(headers.get("authorization").is_none());
                Json(json!({"code":200,"data":{"userName":"user02"}}))
            }),
        )
        .route(
            UNBIND_BY_CREDENTIALS,
            post(|headers: HeaderMap| async move {
                assert!(headers.get("authorization").is_none());
                Json(json!({"code":200,"data":true}))
            }),
        );
    let (workspace, task) = server(app).await;
    assert_eq!(
        workspace
            .request("login", &json!({"userName":"user01","password":"secret1"}))
            .await
            .code,
        200
    );
    assert!(workspace.session_generation().is_ok());
    assert_eq!(
        workspace
            .request(
                "register",
                &json!({"userName":"user02","password":"secret1"})
            )
            .await
            .code,
        200
    );
    assert!(workspace.session_generation().is_ok());
    assert_eq!(
        workspace
            .request(
                "unbindByCredentials",
                &json!({"userName":"user01","password":"secret1"})
            )
            .await
            .code,
        200
    );
    assert_eq!(workspace.task_concurrency().code, 401);
    task.abort();
}

#[test]
fn rust_desktop_uses_every_existing_workspace_route() {
    let mappings: std::collections::BTreeMap<&str, &str> = serde_json::from_str(include_str!(
        "../../tests/fixtures/prod-8-workspace-routes.json"
    ))
    .unwrap();
    assert_eq!(mappings.len(), 27);
    for (action, path) in mappings {
        assert_eq!(routes::lookup(action), Some(path), "{action}");
    }
}
