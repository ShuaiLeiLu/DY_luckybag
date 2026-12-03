use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::{
    Json, Router,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use tokio::net::TcpListener;

use super::*;

mod connection;

const BEARER: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const KEY: &str = "synthetic-bitbrowser-key";

#[tokio::test]
async fn catalog_sync_reads_multiple_pages_and_never_forwards_the_workspace_token() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
        unreachable!()
    };
    let config = json!({"port":address.port().to_string(),"token":KEY});
    let catalog_writes = std::sync::Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{"userId":1,"userName":"browser01","expireTime":50,"session":BEARER}}))
        }))
        .route("/api/database/jsondb/get", post({
            let config = config.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                let config = config.clone();
                async move {
                    assert_eq!(headers["authorization"], format!("Bearer {BEARER}"));
                    assert!(!headers.contains_key("x-api-key"));
                    assert_eq!(body, json!({"key":CONFIG}));
                    Json(json!({"code":200,"data":config}))
                }
            }
        }))
        .route(GROUPS, post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(headers["x-api-key"], KEY);
            assert!(!headers.contains_key("authorization"));
            assert_eq!(body["all"], true);
            Json(json!({"success":true,"data":{"list":[{"id":"g1","groupName":"测试分组"}],"totalNum":1}}))
        }))
        .route(WINDOWS, post(|headers: HeaderMap, Json(body): Json<Value>| async move {
            assert_eq!(headers["x-api-key"], KEY);
            assert!(!headers.contains_key("authorization"));
            assert_eq!(body["groupId"], "g1");
            assert_eq!(body["pageSize"], PAGE_SIZE);
            let list: Vec<_> = match body["page"].as_i64() {
                Some(0) => (0..100).map(|index| json!({"id":format!("w{index}"),"seq":index+1,"name":"测试窗口"})).collect(),
                Some(1) => vec![json!({"id":" w100 ","seq":101,"name":"末页窗口"})],
                _ => panic!("the final page should terminate pagination"),
            };
            Json(json!({"success":true,"data":{"list":list,"totalNum":101}}))
        }))
        .route("/api/browser/syncCatalog", post({
            let catalog_writes = catalog_writes.clone();
            move |headers: HeaderMap, Json(body): Json<Value>| {
                let catalog_writes = catalog_writes.clone();
                async move {
                    assert_eq!(headers["authorization"], format!("Bearer {BEARER}"));
                    assert!(!headers.contains_key("x-api-key"));
                    assert_eq!(body["groups"][0]["externalId"], "g1");
                    assert_eq!(body["groups"][0]["name"], "测试分组");
                    let windows = body["groups"][0]["windows"].as_array().unwrap();
                    assert_eq!(windows.len(), 101);
                    assert_eq!(windows[100], json!({"externalId":"w100","name":"末页窗口","seq":101}));
                    catalog_writes.fetch_add(1, Ordering::Relaxed);
                    Json(json!({"code":200,"data":[{"id":1}]}))
                }
            }
        }));
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let workspace = Workspace::connect(address, String::new()).unwrap();
    assert_eq!(sync(&workspace).await.code, 401);
    assert_eq!(workspace.request("login", &json!({})).await.code, 200);
    let invalid_draft = status(&workspace, Some(&json!({"port":"0002"}))).await;
    assert_eq!(invalid_draft.data["available"], false);
    assert_eq!(invalid_draft.data["configured"], true);
    let reply = sync(&workspace).await;
    assert_eq!(reply.code, 200);
    assert_eq!(
        reply.data,
        json!({
            "synced":true,"available":true,"baseUrl":format!("http://{address}"),
            "message":"连接成功","groups":[{"id":1}]
        })
    );
    assert_eq!(catalog_writes.load(Ordering::Relaxed), 1);
    let generation = workspace.session_generation().unwrap();
    assert_eq!(
        browser_endpoint(&workspace, generation)
            .await
            .unwrap()
            .base_url(),
        format!("http://{address}")
    );
    task.abort();
}

#[tokio::test]
async fn failed_local_browser_probe_preserves_and_returns_the_saved_catalog() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
        unreachable!()
    };
    let config = json!({"port":address.port().to_string(),"token":KEY});
    let app = Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{"userId":1,"userName":"browser01","expireTime":50,"session":BEARER}}))
        }))
        .route("/api/database/jsondb/get", post(move || {
            let config = config.clone();
            async move { Json(json!({"code":200,"data":config})) }
        }))
        .route(GROUPS, post(|| async {
            Json(json!({"success":false,"msg":format!("invalid token {KEY}")}))
        }))
        .route("/api/manager/getGroupList", post(|| async {
            Json(json!({"code":200,"data":[{"id":7,"name":"已有目录"}]}))
        }));
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let workspace = Workspace::connect(address, String::new()).unwrap();
    assert_eq!(workspace.request("login", &json!({})).await.code, 200);
    let reply = sync(&workspace).await;
    assert_eq!(reply.code, 200);
    assert_eq!(
        reply.data,
        json!({
            "synced":false,"available":false,"baseUrl":"",
            "message":"invalid token ••••","groups":[{"id":7,"name":"已有目录"}]
        })
    );
    task.abort();
}

#[tokio::test]
async fn catalog_distinguishes_empty_pages_from_malformed_records() {
    let cases = [
        ("null-list", false, 200, json!({"data":{"list":null}}), ""),
        (
            "missing-list",
            false,
            200,
            json!({"data":{"totalNum":0}}),
            "",
        ),
        ("null-data", false, 200, json!({"data":null}), ""),
        (
            "missing-data",
            false,
            200,
            json!({"success":true}),
            "比特浏览器分组列表格式无效",
        ),
        (
            "wrong-id",
            false,
            200,
            json!({"data":{"list":[{"id":55}]}}),
            "比特浏览器分组列表格式无效",
        ),
        (
            "wrong-name",
            false,
            200,
            json!({"data":{"list":[{"id":"g","groupName":55}]}}),
            "比特浏览器分组列表格式无效",
        ),
        (
            "wrong-total",
            false,
            200,
            json!({"data":{"list":[],"totalNum":"1"}}),
            "比特浏览器分组列表格式无效",
        ),
        (
            "wrong-sequence",
            true,
            200,
            json!({"data":{"list":[{"id":"w","seq":"1"}]}}),
            "比特浏览器窗口列表格式无效",
        ),
        (
            "nullable-fields",
            true,
            200,
            json!({"data":{"list":[null,{"id":null},{"id":" w ","seq":null,"name":null}]}}),
            "",
        ),
        (
            "non-200",
            false,
            201,
            json!({"success":true,"data":{"list":[]}}),
            "浏览器控制接口请求失败 (HTTP 201)",
        ),
    ];
    for (case, windows, status_code, body, error) in cases {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let requests = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(GROUPS, post({
                let body = body.clone();
                let requests = requests.clone();
                move |Json(request): Json<Value>| {
                    let body = body.clone();
                    let requests = requests.clone();
                    async move {
                        if windows {
                            return (StatusCode::OK, Json(json!({"data":{"list":[{"id":"g","groupName":"合成分组"}]}})));
                        }
                        if request["pageSize"] == PAGE_SIZE {
                            requests.fetch_add(1, Ordering::Relaxed);
                        }
                        (StatusCode::from_u16(status_code).unwrap(), Json(body))
                    }
                }
            }))
            .route(WINDOWS, post({
                let requests = requests.clone();
                move || {
                    requests.fetch_add(1, Ordering::Relaxed);
                    let body = body.clone();
                    async move { Json(body) }
                }
            }));
        let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::builder().no_proxy().build().unwrap();
        let config = Config {
            port: port.to_string(),
            ..Config::default()
        };
        let (endpoint, status) = probe(&client, &config).await;
        let (length, message) = if let Some(endpoint) = endpoint {
            if windows {
                let result = endpoint
                    .pages(
                        &client,
                        WINDOWS,
                        json!({"groupId":"g"}),
                        |window: &BrowserWindow| window.id.as_deref(),
                    )
                    .await;
                match result {
                    Ok(items) => {
                        assert_eq!(items[0].id.as_deref().map(str::trim), Some("w"));
                        assert!(items[0].seq.is_none());
                        (items.len(), String::new())
                    }
                    Err(error) => (0, error),
                }
            } else {
                let result = endpoint
                    .pages(
                        &client,
                        GROUPS,
                        json!({"all":true}),
                        |group: &BrowserGroup| group.id.as_deref(),
                    )
                    .await;
                match result {
                    Ok(items) => (items.len(), String::new()),
                    Err(error) => (0, error),
                }
            }
        } else {
            (0, status["message"].as_str().unwrap().to_owned())
        };
        let available = status["available"].as_bool().unwrap();
        let requests = requests.load(Ordering::Relaxed);
        assert_eq!(available, status_code == 200, "{case}");
        assert_eq!(length, usize::from(case == "nullable-fields"), "{case}");
        assert_eq!(message, error, "{case}");
        assert_eq!(requests, usize::from(available), "{case}");
        println!(
            "CATALOG {}",
            json!({
                "case":case,"available":available,"length":length,"message":message,"requests":requests
            })
        );
        task.abort();
    }
}

#[tokio::test]
async fn catalog_uses_the_original_results_at_the_page_limit() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let requests = Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route(
            GROUPS,
            post(|| async {
                Json(json!({"data":{"list":[{"id":"g","groupName":"合成分组"}]}}))
            }),
        )
        .route(
            WINDOWS,
            post({
                let requests = requests.clone();
                move |Json(body): Json<Value>| {
                    let requests = requests.clone();
                    async move {
                        requests.fetch_add(1, Ordering::Relaxed);
                        let page = body["page"].as_u64().unwrap() as usize;
                        let list: Vec<_> = (0..PAGE_SIZE)
                            .map(|item| json!({"id":format!("w-{}",page*PAGE_SIZE+item)}))
                            .collect();
                        Json(json!({"data":{"list":list,"totalNum":25000}}))
                    }
                }
            }),
        );
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let client = Client::builder().no_proxy().build().unwrap();
    let (endpoint, status) = probe(
        &client,
        &Config {
            port: port.to_string(),
            ..Config::default()
        },
    )
    .await;
    assert_eq!(status["available"], true);
    let groups = collect_groups(&client, &endpoint.unwrap()).await.unwrap();
    let windows = groups[0]["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 20_000);
    assert_eq!(
        windows[19_999],
        json!({"externalId":"w-19999","name":"","seq":0})
    );
    let requests = requests.load(Ordering::Relaxed);
    assert_eq!(requests, 200);
    println!(
        "CATALOG {}",
        json!({
            "case":"pagination-limit","available":true,"length":windows.len(),"message":"","requests":requests
        })
    );
    task.abort();
}

#[test]
fn configured_host_and_port_cannot_inject_credentials_or_another_request_path() {
    for bad in [
        "127.0.0.1:80",
        "example.test/foo",
        "name@example.test",
        "example.test?",
        "localhost://x",
    ] {
        assert!(Endpoint::new(bad, 54345, "").is_err(), "{bad}");
    }
    for bad in ["", "0", "0080", "65536", "+90", "x"] {
        assert!(port(bad).is_none());
    }
    assert_eq!(
        Endpoint::new("https://localhost/", 54345, "")
            .unwrap()
            .base_url(),
        "http://localhost:54345"
    );
    assert_eq!(
        Endpoint::new("::1", 54345, "").unwrap().base_url(),
        "http://[::1]:54345"
    );
}

#[tokio::test]
async fn loads_independent_groups_concurrently_and_preserves_browser_order() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let barrier = std::sync::Arc::new(tokio::sync::Barrier::new(4));
    let app = Router::new()
        .route(GROUPS, post(|| async {
            Json(json!({"success":true,"data":{"list":[
                {"id":"first","groupName":"第一"},
                {"id":"second","groupName":"第二"},
                {"id":"third","groupName":"第三"},
                {"id":"fourth","groupName":"第四"}
            ]}}))
        }))
        .route(WINDOWS, post(move |Json(body): Json<Value>| {
            let barrier = barrier.clone();
            async move {
                barrier.wait().await;
                if body["groupId"] == "first" { tokio::time::sleep(Duration::from_millis(30)).await; }
                Json(json!({"success":true,"data":{"list":[{"id":body["groupId"],"seq":1,"name":"窗口"}]}}))
            }
        }));
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let endpoint = Endpoint::new("127.0.0.1", port, "").unwrap();
    let client = Client::builder().no_proxy().build().unwrap();
    let groups = tokio::time::timeout(Duration::from_secs(2), collect_groups(&client, &endpoint))
        .await
        .expect("window requests should overlap")
        .unwrap();
    let ids: Vec<_> = groups
        .iter()
        .map(|row| row["externalId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["first", "second", "third", "fourth"]);
    assert_eq!(groups[0]["windows"][0]["externalId"], "first");
    task.abort();
}

#[tokio::test]
async fn clears_local_exceptions_and_removes_only_the_five_known_browser_tags() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
        unreachable!()
    };
    let configured_port = address.port().to_string();
    let local_cleared = std::sync::Arc::new(AtomicUsize::new(0));
    let app = Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{"userId":1,"userName":"browser01","expireTime":50,"session":BEARER}}))
        }))
        .route("/api/database/jsondb/get", post(move || {
            let configured_port = configured_port.clone();
            async move { Json(json!({"code":200,"data":{"port":configured_port,"token":KEY}})) }
        }))
        .route("/api/browser/clearExceptionTags", post({
            let local_cleared = local_cleared.clone();
            move |headers: HeaderMap| {
                let local_cleared = local_cleared.clone();
                async move {
                    assert_eq!(headers["authorization"], format!("Bearer {BEARER}"));
                    local_cleared.fetch_add(1, Ordering::Relaxed);
                    Json(json!({"code":200,"data":null}))
                }
            }
        }))
        .route(GROUPS, post(|| async { Json(json!({"success":true,"data":{"list":[]}})) }))
        .route("/browserTag/list", post(|| async {
            Json(json!({"success":true,"data":{"list":[
                {"id":"a","tagName":"滑块验证"},
                {"id":"b","tagName":"账号禁言"},
                {"id":"c","tagName":" 账号掉线 "},
                {"id":"c","tagName":" 账号掉线 "},
                {"id":"d","tagName":"看不到福袋"},
                {"id":"e","tagName":"余额不足"},
                {"id":"keep","tagName":"手动标签"},
                {"id":"","tagName":"余额不足"},
            ]}}))
        }))
        .route("/browserTag/delete", post(move |headers: HeaderMap, Json(body): Json<Value>| {
            let local_cleared = local_cleared.clone();
            async move {
                assert_eq!(local_cleared.load(Ordering::Relaxed), 1);
                assert_eq!(headers["x-api-key"], KEY);
                assert!(!headers.contains_key("authorization"));
                assert_eq!(body["ids"], json!(["a","b","c","d","e"]));
                Json(json!({"success":true}))
            }
        }));
    let task = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let workspace = Workspace::connect(address, String::new()).unwrap();
    assert_eq!(workspace.request("login", &json!({})).await.code, 200);
    let reply = clear_exception_tags(&workspace).await;
    assert_eq!(reply.code, 200);
    assert_eq!(reply.data, json!({"implemented":true,"removed":5}));
    task.abort();
}

#[derive(Default)]
struct TagFixture {
    diagnostics: Option<Value>,
    tags: Value,
    created: Value,
    tags_after_create: Value,
    calls: Mutex<Vec<(String, Value)>>,
}

async fn bitbrowser_tag_request(
    State(fixture): State<Arc<TagFixture>>,
    Path(action): Path<String>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Json<Value> {
    assert_eq!(headers["x-api-key"], KEY);
    assert!(!headers.contains_key("authorization"));
    let mut calls = fixture.calls.lock().unwrap();
    let data = match action.as_str() {
        "list" if calls.iter().any(|(action, _)| action == "create") => &fixture.tags_after_create,
        "list" => &fixture.tags,
        "create" => &fixture.created,
        "updateRelation" => &Value::Null,
        _ => panic!("unexpected BitBrowser tag action {action}"),
    };
    calls.push((action, body));
    Json(json!({"success":true, "data":data}))
}

async fn exercise_exception_tag(
    fixture: TagFixture,
    external_id: &str,
    reason: &str,
    stale: bool,
) -> Vec<(String, Value)> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
        unreachable!()
    };
    let fixture = Arc::new(fixture);
    let server = Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{"userId":1,"userName":"browser01","expireTime":50,"session":BEARER}}))
        }))
        .route("/api/diagnostics/get", post(
            |State(fixture): State<Arc<TagFixture>>, headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], format!("Bearer {BEARER}"));
                assert!(!headers.contains_key("x-api-key"));
                fixture.calls.lock().unwrap().push(("diagnostics".into(), body));
                if let Some(data) = &fixture.diagnostics {
                    (StatusCode::OK, Json(json!({"code":200,"data":data})))
                } else {
                    (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code":503})))
                }
            },
        ))
        .route("/browserTag/{action}", post(bitbrowser_tag_request))
        .with_state(fixture.clone());
    let task = tokio::spawn(async move { axum::serve(listener, server).await.unwrap() });
    let workspace = Workspace::connect(address, String::new()).unwrap();
    assert_eq!(workspace.request("login", &json!({})).await.code, 200);
    assert_eq!(
        std::mem::take(&mut *fixture.calls.lock().unwrap()),
        [("diagnostics".into(), json!({}))]
    );
    let generation = workspace.session_generation().unwrap();
    let endpoint = Endpoint::new("127.0.0.1", address.port(), KEY).unwrap();
    tag_exception_window(
        &workspace,
        generation - u64::from(stale),
        &endpoint,
        external_id,
        reason,
    )
    .await;
    task.abort();
    std::mem::take(&mut *fixture.calls.lock().unwrap())
}

#[tokio::test]
async fn reuses_existing_exception_labels_and_does_not_tag_disabled_or_stale_windows() {
    let calls = exercise_exception_tag(
        TagFixture {
            diagnostics: Some(json!({})),
            tags: json!({"list":[
                {"id":"different","tagName":"手动标签"},
                {"id":" ","tagName":"看不到福袋"},
                {"id":" missing ","tagName":" 看不到福袋 "}
            ]}),
            ..TagFixture::default()
        },
        " external-window ",
        "missingLottery",
        false,
    )
    .await;
    assert_eq!(
        calls,
        [
            ("diagnostics".into(), json!({})),
            ("list".into(), json!({})),
            (
                "updateRelation".into(),
                json!({"browserId":"external-window","addTagIds":["missing"],"removeTagIds":[]})
            ),
        ]
    );

    for (reason, _, setting) in EXCEPTION_TAGS {
        let calls = exercise_exception_tag(
            TagFixture {
                diagnostics: Some(json!({(setting):false})),
                ..TagFixture::default()
            },
            "external-window",
            reason,
            false,
        )
        .await;
        assert_eq!(calls, [("diagnostics".into(), json!({}))], "{reason}");
    }
    for (window, reason, stale) in [
        ("external-window", "unknown", false),
        (" ", "captcha", false),
        ("external-window", "captcha", true),
    ] {
        assert!(
            exercise_exception_tag(TagFixture::default(), window, reason, stale)
                .await
                .is_empty()
        );
    }
}

#[tokio::test]
async fn creates_red_exception_labels_and_recovers_the_id_from_all_legacy_response_shapes() {
    for (reason, tag_name, returned_id, created, tags_after_create) in [
        (
            "muted",
            "账号禁言",
            "object-id",
            json!({"id":" object-id "}),
            Value::Null,
        ),
        (
            "offline",
            "账号掉线",
            "string-id",
            json!(" string-id "),
            Value::Null,
        ),
        (
            "insufficientBalance",
            "余额不足",
            "listed-id",
            json!({}),
            json!({"list":[{"tagName":"余额不足","id":" listed-id "}]}),
        ),
    ] {
        let lookup_again = created == json!({});
        let calls = exercise_exception_tag(
            TagFixture {
                tags: json!([{"tagName":"手动标签","id":"unrelated"}]),
                created,
                tags_after_create,
                ..TagFixture::default()
            },
            "external-window",
            reason,
            false,
        )
        .await;
        let mut expected = vec![
            ("diagnostics".into(), json!({})),
            ("list".into(), json!({})),
            (
                "create".into(),
                json!({"tagName":tag_name,"tagColor":"#E60E0E"}),
            ),
        ];
        if lookup_again {
            expected.push(("list".into(), json!({})));
        }
        expected.push((
            "updateRelation".into(),
            json!({"browserId":"external-window","addTagIds":[returned_id],"removeTagIds":[]}),
        ));
        assert_eq!(calls, expected, "{reason}");
    }
}
