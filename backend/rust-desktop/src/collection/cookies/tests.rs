use serde_json::json;

use super::*;
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{net::SocketAddr, sync::Arc};
use tokio::{net::TcpListener, sync::Notify};

#[test]
fn normalizes_prepared_cookie_input_and_rejects_non_strings() {
    assert_eq!(normalize_cookie_headers(&[]), Some(Vec::new()));
    assert_eq!(
        normalize_cookie_headers(&[json!(" "), json!("broken; =ignored; bad name=fixture")]),
        Some(Vec::new()),
    );
    assert_eq!(
        normalize_cookie_headers(&[
            json!("broken; key = "),
            json!("key=duplicate"),
            json!(" key=duplicate ")
        ]),
        Some(vec!["broken; key =".into(), "key=duplicate".into()]),
    );
    assert_eq!(normalize_cookie_headers(&[json!("key=x"), json!(4)]), None);
    assert_eq!(
        normalize_cookie_headers(&[Value::Null, json!("key=x")]),
        Some(vec!["key=x".into()]),
    );
}

#[tokio::test]
async fn checks_valid_unique_entries_and_preserves_status_order() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = Url::parse(&format!("http://{}/test", listener.local_addr().unwrap())).unwrap();
    let app = Router::new().route(
        "/test",
        get(|headers: HeaderMap| async move {
            let cookie = headers["cookie"].to_str().unwrap();
            match cookie {
                "fixture=online; csrf_session_id=first; csrf_session_id=second" => {
                    assert_eq!(headers["x-secsdk-csrf-token"], "first");
                    (
                        StatusCode::OK,
                        Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":false}})),
                    )
                }
                "fixture=anonymous" => (
                    StatusCode::OK,
                    Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":true}})),
                ),
                "fixture=reject" => (
                    StatusCode::FORBIDDEN,
                    Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":false}})),
                ),
                _ => panic!("unexpected fixture"),
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::builder().no_proxy().build().unwrap();
    let online = "fixture=online; csrf_session_id=first; csrf_session_id=second";
    let reply = check_with(
        &client,
        &endpoint,
        &[
            json!(format!(" {online} ")),
            json!(online),
            json!("malformed"),
            json!("fixture=anonymous"),
            json!("fixture=reject"),
        ],
    )
    .await;
    assert_eq!(reply.data, json!([1, 2, 2]));
    let empty = check_with(&client, &endpoint, &[json!("malformed")]).await;
    assert_eq!((empty.code, empty.message.as_str()), (400, "请先导入 CK"));
    server.abort();
}

#[tokio::test]
async fn leaving_the_document_interrupts_cookie_validation_before_the_next_entry() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = Url::parse(&format!("http://{}/test", listener.local_addr().unwrap())).unwrap();
    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let count = Arc::new(AtomicUsize::new(0));
    let app = Router::new().route(
        "/test",
        get({
            let (started, release, count) = (started.clone(), release.clone(), count.clone());
            move |headers: HeaderMap| {
                assert_eq!(headers["cookie"], "fixture=first");
                count.fetch_add(1, Ordering::Relaxed);
                let (started, release) = (started.clone(), release.clone());
                async move {
                    started.notify_one();
                    release.notified().await;
                    Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":false}}))
                }
            }
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let documents = crate::DocumentLifetime::default();
    let document = documents.capture().unwrap();
    let checking = tokio::spawn(async move {
        let client = Client::builder().no_proxy().build().unwrap();
        document
            .run(check_with(
                &client,
                &endpoint,
                &[json!("fixture=first"), json!("fixture=second")],
            ))
            .await
    });
    tokio::time::timeout(Duration::from_secs(2), started.notified())
        .await
        .unwrap();
    documents.close();
    let reply = tokio::time::timeout(Duration::from_secs(2), checking)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reply.code, 409);
    assert_eq!(count.load(Ordering::Relaxed), 1);
    release.notify_one();
    server.abort();
}

#[tokio::test]
async fn bridge_import_retains_group_order_counts_and_rejects_a_changed_session() {
    const TOKEN: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
        unreachable!()
    };
    let port = address.port().to_string();
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let probes = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/api/user/login", post(|| async { Json(json!({"code":200,"data":{"userName":"test01","userId":1,"session":TOKEN}})) }))
        .route("/api/user/logout", post(|| async { Json(json!({"code":200})) }))
        .route("/api/diagnostics/get", post(|| async { Json(json!({"code":200,"data":{}})) }))
        .route("/api/database/jsondb/get", post(move || { let port = port.clone(); async move { Json(json!({"code":200,"data":{"port":port,"token":"local-fixture"}})) } }))
        .route("/api/manager/getGroupList", post(|headers: HeaderMap| async move {
            assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
            Json(json!({"code":200,"data":[{"id":1,"name":"First","windows":[{"id":11,"seq":8},{"id":12},{"id":13},{"id":14}]},{"id":2,"name":"Second","windows":[{"id":21}]},{"id":3},{"id":4,"windows":[{"id":41}]}]}))
        }))
        .route("/api/browser/openAccountBrowser", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
            Json(json!({"code":200,"data":{"externalId":body["windowId"].to_string()}}))
        }))
        .route("/group/list", post({
            let probes = probes.clone();
            move || {
                probes.fetch_add(1, Ordering::Relaxed);
                async { Json(json!({"success":true,"data":{}})) }
            }
        }))
        .route("/browser/detail", post({
            let entered = entered.clone(); let release = release.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                let entered = entered.clone(); let release = release.clone();
                async move {
                    assert_eq!(headers["x-api-key"], "local-fixture");
                    assert!(!headers.contains_key("authorization"));
                    let cookie = match body["id"].as_str().unwrap() {
                        "11" => json!(r#"[{"name":" entry ","value":"fixture-11"}]"#),
                        "12" => Value::Null,
                        "13" => json!("broken"),
                        "14" => return Json(json!({"success":false})),
                        "21" => json!([{"name":"entry","value":"fixture-21"}]),
                        "41" => { entered.notify_one(); release.notified().await; json!([{"name":"entry","value":"unused-fixture"}]) }
                        _ => unreachable!(),
                    };
                    Json(json!({"success":true,"data":{"cookie":cookie}}))
                }
            }
        }));
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let workspace = Arc::new(Workspace::connect(address, String::new()).unwrap());
    let call = |groups| crate::bridge::Call {
        page: String::new(),
        id: 1,
        method: "Workspace.ImportCollectionCookiesFromGroups".into(),
        args: vec![groups],
    };
    assert_eq!(
        crate::bridge::invoke(&workspace, &call(json!([1])))
            .await
            .code,
        401
    );
    assert_eq!(workspace.request("login", &json!({})).await.code, 200);
    for (groups, message) in [
        (json!([]), "请选择分组"),
        (json!([9]), "选择的分组窗口列表获取失败"),
        (json!([3]), "选择的分组下没有窗口"),
    ] {
        let reply = crate::bridge::invoke(&workspace, &call(groups)).await;
        assert_eq!((reply.code, reply.message.as_str()), (400, message));
    }
    let reply = crate::bridge::invoke(&workspace, &call(json!([2, 2, 1]))).await;
    assert_eq!(
        reply.data,
        json!({"entries":[{"seq":1,"groupName":"Second","ck":"entry=fixture-21"},{"seq":8,"groupName":"First","ck":"entry=fixture-11"}],"empty":1,"malformed":1,"detailFailed":1})
    );
    assert_eq!(probes.load(Ordering::Relaxed), 1);
    let pending_call = call(json!([4]));
    let changed = async {
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .unwrap();
        assert_eq!(workspace.logout().await.code, 200);
        release.notify_one();
    };
    let (reply, ()) = tokio::join!(crate::bridge::invoke(&workspace, &pending_call), changed);
    assert_eq!(reply.code, 409);
    assert!(reply.data.is_null());
    server.abort();
}
