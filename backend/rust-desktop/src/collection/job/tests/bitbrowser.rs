use axum::http::HeaderMap;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::Notify;

use crate::{bridge::DocumentLifetime, browser::tests::call};

use super::*;

const SELECTED: i64 = 10;
const EMPTY: i64 = 11;
const MALFORMED: i64 = 12;
const UNAVAILABLE: i64 = 13;

#[derive(Default)]
struct Requests {
    details: Mutex<Vec<String>>,
    unexpected: Mutex<Vec<String>>,
    usable: AtomicBool,
    pause: AtomicBool,
    requested: Notify,
}

async fn setup() -> (Arc<Workspace>, Server, Server, Arc<Requests>, u64) {
    let requests = Arc::new(Requests::default());
    let provider = Server::run(
        Router::new()
            .route(
                "/group/list",
                post(|headers: HeaderMap| async move {
                    assert_eq!(headers["x-api-key"], "fixture-api-key");
                    Json(json!({"success":true,"data":{"list":[],"totalNum":0}}))
                }),
            )
            .route(
                "/browser/detail",
                post({
                    let requests = requests.clone();
                    move |headers: HeaderMap, Json(body): Json<Value>| {
                        let requests = requests.clone();
                        async move {
                            assert_eq!(headers["x-api-key"], "fixture-api-key");
                            let id = body["id"].as_str().unwrap();
                            requests.details.lock().unwrap().push(id.into());
                            requests.requested.notify_one();
                            if requests.pause.load(Ordering::Relaxed) {
                                std::future::pending::<()>().await;
                            }
                            Json(match id {
                                "selected" => json!({"success":true,"data":{"cookie":""}}),
                                "empty" if requests.usable.load(Ordering::Relaxed) => {
                                    json!({"success":true,"data":{"seq":12,"groupName":"抖音分组","cookie":[{"name":"test","value":"fixture"}]}})
                                }
                                "empty" => json!({"success":true,"data":{"cookie":" "}}),
                                "malformed" => json!({"success":true,"data":{"cookie":"invalid"}}),
                                "unavailable" => json!({"success":false,"message":"failed"}),
                                _ => panic!("unexpected window detail request"),
                            })
                        }
                    }
                }),
            )
            .fallback({
                let requests = requests.clone();
                move |uri: axum::http::Uri| async move {
                    requests.unexpected.lock().unwrap().push(uri.path().into());
                    axum::http::StatusCode::NOT_FOUND
                }
            }),
    )
    .await;
    let port = provider.0.port();
    let api = Server::run(
        Router::new()
            .route("/api/user/login", post(|| async {
                Json(json!({"code":200,"data":{
                    "userName":"user01","userId":1,"session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                }}))
            }))
            .route("/api/diagnostics/get", post(|| async {
                Json(json!({"code":200,"data":{}}))
            }))
            .route("/api/manager/getGroupList", post(|| async {
                Json(json!({"code":200,"data":[
                    {"windows":[{"id":SELECTED},{"id":EMPTY},{"id":MALFORMED},{"id":UNAVAILABLE}]},
                    {"windows":[{"id":14}]}
                ]}))
            }))
            .route("/api/browser/openAccountBrowser", post(|Json(input): Json<Value>| async move {
                let data = match input["windowId"].as_i64() {
                    Some(SELECTED) => json!({"externalId":"selected"}),
                    Some(EMPTY) => json!({"externalId":"empty"}),
                    Some(MALFORMED) => json!({"externalId":"malformed"}),
                    Some(UNAVAILABLE) => json!({"externalId":"unavailable"}),
                    _ => panic!("window outside the selected group"),
                };
                Json(json!({"code":200,"data":data}))
            }))
            .route("/api/manager/liveCollectionScope", post(|| async {
                Json(json!({"code":200,"data":{"scope":"lottery"}}))
            }))
            .route("/api/database/jsondb/get", post(move || async move {
                Json(json!({"code":200,"data":{"host":"127.0.0.1","port":port.to_string(),"token":"fixture-api-key"}}))
            }))
            .fallback({
                let requests = requests.clone();
                move |uri: axum::http::Uri| async move {
                    requests.unexpected.lock().unwrap().push(uri.path().into());
                    axum::http::StatusCode::NOT_FOUND
                }
            }),
    )
    .await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.tasks.set_test_home(api.url("/"));
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    (Arc::new(workspace), api, provider, requests, generation)
}

async fn start(workspace: &Arc<Workspace>, ck: &[Value]) -> Reply {
    start_with_group(
        workspace,
        &[json!({"windowId":SELECTED,"templateId":9})],
        "lottery",
        ck,
    )
    .await
}

#[tokio::test]
async fn group_preflight_reads_only_selected_provider_windows_in_order() {
    let (workspace, _api, _provider, requests, _) = setup().await;
    let reply = start(&workspace, &[]).await;
    assert_eq!(reply.code, 424);
    assert_eq!(
        reply.message,
        format!("所选账号窗口未能启动采集。{BITBROWSER_NO_COOKIE}")
    );
    let status = workspace.collection.status(&workspace, false).data;
    assert_eq!(status["status"], "failed");
    assert_eq!(status["message"], BITBROWSER_NO_COOKIE);
    assert_eq!(status["automatic"], true);
    for key in ["checked", "submitted", "availableCk", "totalCk"] {
        assert_eq!(status[key], 0, "{key}");
    }
    assert_eq!(status["scope"], "all");
    assert_eq!(
        *requests.details.lock().unwrap(),
        ["selected", "empty", "malformed", "unavailable"]
    );
    assert_eq!(*requests.unexpected.lock().unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn cookie_collection_starts_http_worker_without_opening_browsers() {
    let (workspace, _api, _provider, requests, _) = setup().await;
    let cookies = vec![json!(["test=fixture"])];
    let manual = call(&workspace, "StartLotteryCollection", cookies).await;
    assert_eq!(manual.code, 200);
    assert_eq!(manual.data["status"], "running");
    assert_eq!(manual.data["availableCk"], 1);
    assert_eq!(manual.data["totalCk"], 1);
    assert_eq!(manual.data["activeThreadCount"], 5);
    assert!(requests.details.lock().unwrap().is_empty());

    let stop = call(&workspace, "StopLotteryCollection", vec![]).await;
    assert_eq!(stop.code, 200);
    timeout(Duration::from_secs(3), async {
        while call(&workspace, "LotteryCollectionStatus", vec![])
            .await
            .data["status"]
            != "stopped"
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    requests.usable.store(true, Ordering::Relaxed);
    let targets = accounts(
        &workspace,
        workspace.session_generation().unwrap(),
        &[SELECTED, EMPTY],
    )
    .await;
    start_scheduled(
        &workspace,
        workspace.session_generation().unwrap(),
        targets,
        Vec::new(),
    );
    timeout(Duration::from_secs(3), async {
        loop {
            let status = call(&workspace, "LotteryCollectionStatus", vec![])
                .await
                .data;
            if status["status"] == "running" && status["availableCk"] == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    let imported = call(&workspace, "TakeAutoImportedCollectionCookies", vec![]).await;
    assert_eq!(imported.code, 200);
    assert_eq!(imported.data["cookies"].as_array().unwrap().len(), 1);
    assert_eq!(imported.data["cookies"][0]["ck"], "test=fixture");
    assert_eq!(imported.data["cookies"][0]["seq"], "12");
    assert_eq!(imported.data["cookies"][0]["groupName"], "抖音分组");

    call(&workspace, "StopLotteryCollection", vec![]).await;
    timeout(Duration::from_secs(3), async {
        while call(&workspace, "LotteryCollectionStatus", vec![])
            .await
            .data["status"]
            != "stopped"
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();

    requests.usable.store(false, Ordering::Relaxed);
    assert_eq!(start(&workspace, &[]).await.code, 424);
    let retried = call(&workspace, "LotteryCollectionStatus", vec![])
        .await
        .data;
    assert_eq!(retried["status"], "failed");
    assert_eq!(retried["message"], BITBROWSER_NO_COOKIE);
}

#[tokio::test]
async fn scheduled_group_publishes_the_same_missing_cookie_failure() {
    let (workspace, _api, _provider, requests, generation) = setup().await;
    let targets = accounts(&workspace, generation, &[SELECTED, EMPTY]).await;
    start_scheduled(&workspace, generation, targets, Vec::new());
    timeout(Duration::from_secs(3), async {
        loop {
            let status = workspace.collection.status(&workspace, false).data;
            if status["status"] == "failed" {
                assert_eq!(status["message"], BITBROWSER_NO_COOKIE);
                assert_eq!(status["automatic"], true);
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(*requests.details.lock().unwrap(), ["selected", "empty"]);
    assert_eq!(*requests.unexpected.lock().unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn closing_the_document_cancels_group_start_before_following_window_details() {
    let (workspace, _api, _provider, requests, _) = setup().await;
    requests.pause.store(true, Ordering::Relaxed);
    let document = DocumentLifetime::default();
    let call = document.capture().unwrap();
    let starting = tokio::spawn({
        let workspace = workspace.clone();
        async move { call.run(start(&workspace, &[])).await }
    });
    timeout(Duration::from_secs(3), requests.requested.notified())
        .await
        .unwrap();
    assert_eq!(
        workspace.collection.status(&workspace, false).data["scope"],
        "lottery"
    );
    document.committed();
    let result = timeout(Duration::from_secs(3), starting)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.code, 409);
    timeout(Duration::from_secs(3), async {
        while workspace.collection.status(&workspace, false).data["status"] != "stopped" {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(*requests.details.lock().unwrap(), ["selected"]);
    assert_eq!(*requests.unexpected.lock().unwrap(), Vec::<String>::new());
}

#[tokio::test]
async fn closing_the_document_also_cancels_cookie_import_window_detail() {
    let (workspace, _api, _provider, requests, generation) = setup().await;
    requests.pause.store(true, Ordering::Relaxed);
    let document = DocumentLifetime::default();
    let call = document.capture().unwrap();
    let reading = tokio::spawn({
        let workspace = workspace.clone();
        async move {
            call.run(browser::account_cookies(
                &workspace, generation, EMPTY, &mut None,
            ))
            .await
        }
    });
    timeout(Duration::from_secs(3), requests.requested.notified())
        .await
        .unwrap();
    document.close();
    let result = timeout(Duration::from_secs(3), reading)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.unwrap_err().code, 409);
    assert_eq!(*requests.details.lock().unwrap(), ["empty"]);
}
