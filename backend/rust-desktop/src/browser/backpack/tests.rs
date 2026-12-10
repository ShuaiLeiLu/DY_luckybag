use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode, Uri},
    response::Html,
    routing::{get, post},
};
use std::{
    net::SocketAddrV4,
    process::Stdio,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use super::*;
use crate::browser::tests::{FIRST, Server, Temp, call, login, page_count};

const TOKEN: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const ROOM: &str = r#"<!doctype html>
<title>隔离主播正在直播</title>
<style>
    #gift-panel button {display:block;width:130px;height:72px;margin:7px;}
    img {width:14px;height:14px;}
</style>
<button id="more">更多</button>
<div id="gift-panel" hidden>
   <button role="tab" id="bag-tab">背包</button>
   <div role="tabpanel" id="bag" hidden>
      <button class="gift-card" data-gift="小花"><img alt="小花"/><span>小花</span><span>明天过期 ×3</span></button>
      <button class="gift-card" data-gift="挂件"><img alt="挂件"/><span>挂件</span><span>明天过期 ×1</span></button>
   </div>
   <button aria-label="关闭" id="close-panel">关闭</button>
</div>
<script>
fetch('/webcast/wallet/info/');
document.querySelector('#more').onclick = () => {
    fetch('/webcast/props/mine/');
    document.querySelector('#gift-panel').hidden = false;
};
document.querySelector('#bag-tab').onclick = () => {
    document.querySelector('#bag').hidden = false;
};
for (const card of document.querySelectorAll('.gift-card')) {
    card.onclick = () => fetch('/webcast/props/consume/', {method:'POST',body:card.dataset.gift});
}
document.querySelector('#close-panel').onclick = () => {
    document.querySelector('#gift-panel').hidden = true;
};
</script>"#;

#[derive(Default)]
struct Recorded {
    denied: AtomicBool,
    deny_wallet: AtomicBool,
    oversized_wallet: AtomicBool,
    empty_cookies: AtomicBool,
    stock_out: AtomicBool,
    delay_receipt: AtomicBool,
    consume_started: tokio::sync::Notify,
    consume_release: tokio::sync::Notify,
    receipts: Mutex<Vec<String>>,
    inventory_requests: Mutex<Vec<(&'static str, bool)>>,
    wallets: Mutex<Vec<Value>>,
    navigations: AtomicUsize,
    provider_details: AtomicUsize,
    provider_opens: AtomicUsize,
    provider_closes: AtomicUsize,
}

async fn website(fixture: Arc<Recorded>) -> Server {
    let room = get({
        let fixture = fixture.clone();
        move || {
            fixture.navigations.fetch_add(1, Ordering::Relaxed);
            async {
                (
                    [("set-cookie", "inventory_fixture=confirmed; Path=/")],
                    Html(ROOM),
                )
            }
        }
    });
    Server::run(
        Router::new()
            .route("/123", room.clone())
            .route("/", room)
            .route(
                "/webcast/wallet/info/",
                get({
                    let fixture = fixture.clone();
                    move |headers: HeaderMap, uri: Uri| {
                        record_inventory_request(&fixture, "wallet", &headers, &uri);
                        let denied = fixture.deny_wallet.load(Ordering::Acquire);
                        let oversized = fixture.oversized_wallet.load(Ordering::Acquire);
                        async move {
                            if denied {
                                return (StatusCode::FORBIDDEN, Json(json!({})));
                            }
                            let mut body = json!({"status_code":"0","data":{"diamond":9007199254740993u64}});
                            if oversized {
                                body["padding"] = json!("x".repeat(64 * 1024));
                            }
                            (StatusCode::OK, Json(body))
                        }
                    }
                }),
            )
            .route(
                "/webcast/props/mine/",
                get({
                    let fixture = fixture.clone();
                    move |headers: HeaderMap, uri: Uri| {
                        record_inventory_request(&fixture, "backpack", &headers, &uri);
                        let denied = fixture.denied.load(Ordering::Acquire);
                        async move {
                            if denied {
                                return (StatusCode::FORBIDDEN, Json(json!({})));
                            }
                            (
                                StatusCode::OK,
                                Json(json!({"status_code":0,"data":{"prop_lists":[
                                    {"name":"小花","count":3,"prop_id":9007199254740995u64,
                                    "prop_def_id":"23","gift":{"id":"42","diamond_count":1.25}},
                                    {"name":"挂件","count":1,"prop_def_id":"24","gift":{"id":"43"}},
                                ]}})),
                            )
                        }
                    }
                }),
            )
            .route(
                "/webcast/props/consume/",
                post(move |name: String| {
                    let mut receipts = fixture.receipts.lock().unwrap();
                    receipts.push(name);
                    let ordinal = receipts.len();
                    let stock_out = fixture.stock_out.load(Ordering::Acquire);
                    let fixture = fixture.clone();
                    async move {
                        if fixture.delay_receipt.load(Ordering::Acquire) {
                            fixture.consume_started.notify_one();
                            fixture.consume_release.notified().await;
                        }
                        if stock_out && ordinal == 2 {
                            Json(json!({"status_code":"90501","data":{"result":false}}))
                        } else {
                            Json(json!({"status_code":0,"data":{"result":true,"msg_id":format!("fixture-{ordinal}")}}))
                        }
                    }
                }),
            ),
    )
    .await
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn cancelling_clear_stops_waiting_for_a_receipt_and_preserves_the_window() {
    let fixture = Arc::new(Recorded::default());
    fixture.delay_receipt.store(true, Ordering::Release);
    let site = website(fixture.clone()).await;
    let temp = Temp::new();
    let bit = crate::browser::tests::FakeBitBrowser::start(&temp).await;
    let (workspace, _api) = setup(fixture.clone(), Some(temp.runtime()), Some(bit.address())).await;
    login(&workspace).await;
    let home = Url::parse(&site.url("/")).unwrap();
    let room = site.url("/123");
    let documents = crate::DocumentLifetime::default();
    let document = documents.capture().unwrap();
    let clearing = tokio::spawn({
        let workspace = workspace.clone();
        async move {
            document
                .run(clear_with_home(
                    &workspace,
                    1,
                    &room,
                    &[json!("小花")],
                    true,
                    &home,
                ))
                .await
        }
    });
    tokio::time::timeout(Duration::from_secs(8), fixture.consume_started.notified())
        .await
        .unwrap();
    documents.committed();
    let cancelled = tokio::time::timeout(Duration::from_secs(2), clearing)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cancelled.code, 409);
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    fixture.consume_release.notify_one();
    assert_eq!(*fixture.receipts.lock().unwrap(), ["小花"]);
    workspace.close_browsers().await;
}

fn record_inventory_request(
    fixture: &Recorded,
    kind: &'static str,
    headers: &HeaderMap,
    uri: &Uri,
) {
    if let Some(query) = uri.query() {
        assert_eq!(query, INVENTORY_QUERY);
        let authorized = headers
            .get("cookie")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|cookies| cookies.contains("inventory_fixture=confirmed"));
        fixture
            .inventory_requests
            .lock()
            .unwrap()
            .push((kind, authorized));
    }
}

async fn fixture_provider(fixture: Arc<Recorded>, debug_port: Option<u16>) -> Server {
    Server::run(
        Router::new()
            .route("/group/list", post(|| async {
                Json(json!({"success":true,"data":{"list":[]}}))
            }))
            .route("/browser/detail", post({
                let fixture = fixture.clone();
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    assert_eq!(headers["x-api-key"], "fixture-provider-key");
                    assert_eq!(body, json!({"id":"fixture-provider"}));
                    fixture.provider_details.fetch_add(1, Ordering::Relaxed);
                    let cookie = if fixture.empty_cookies.load(Ordering::Acquire) {
                        json!("")
                    } else {
                        json!([{"name":"inventory_fixture","value":"confirmed"}])
                    };
                    async move { Json(json!({"success":true,"data":{"cookie":cookie}})) }
                }
            }))
            .route("/browser/open", post({
                let fixture = fixture.clone();
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    assert_eq!(headers["x-api-key"], "fixture-provider-key");
                    assert_eq!(body["id"], "fixture-provider");
                    assert!(body.get("newPageUrl").is_none());
                    fixture.provider_opens.fetch_add(1, Ordering::Relaxed);
                    async move {
                        if let Some(port) = debug_port {
                            Json(json!({"success":true,"data":{"http":format!("127.0.0.1:{port}")}}))
                        } else {
                            Json(json!({"success":false,"msg":"unexpected fixture open"}))
                        }
                    }
                }
            }))
            .route("/browser/close", post(move |Json(body): Json<Value>| {
                assert_eq!(body["id"], "fixture-provider");
                fixture.provider_closes.fetch_add(1, Ordering::Relaxed);
                async { Json(json!({"success":true})) }
            })),
    )
    .await
}

async fn setup(
    fixture: Arc<Recorded>,
    runtime: Option<Runtime>,
    provider: Option<SocketAddrV4>,
) -> (Arc<Workspace>, Server) {
    let api = Server::run(
        Router::new()
            .route("/api/user/login", post(|| async {
                Json(json!({"code":200,"data":{"userName":"fixture","userId":1,"session":TOKEN,"expireTime":5}}))
            }))
            .route("/api/diagnostics/get", post(|| async {Json(json!({"code":200,"data":{}}))}))
            .route("/api/database/jsondb/get", post(move |Json(body): Json<Value>| {
                assert_eq!(body["key"], "browser_api_config");
                let config = provider.map(|address| json!({
                    "host":address.ip().to_string(),
                    "port":address.port().to_string(),
                    "token":"fixture-provider-key"
                }));
                async move { Json(json!({"code":200,"data":config})) }
            }))
            .route("/api/browser/openAccountBrowser", post(|headers: HeaderMap, Json(body): Json<Value>| async move {
                assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
                let data = match body["windowId"].as_i64() {
                    Some(1) => json!({"externalId":FIRST}),
                    Some(2) => json!({"externalId":"fixture-provider"}),
                    _ => return (StatusCode::NOT_FOUND, Json(json!({"code":404}))),
                };
                (StatusCode::OK, Json(json!({"code":200,"data":data})))
            }))
            .route("/api/browser/updateWallet", post(move |headers: HeaderMap, Json(body): Json<Value>| {
                assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
                fixture.wallets.lock().unwrap().push(body);
                async {Json(json!({"code":200}))}
            }))
            .route("/api/manager/startLiveLotteryBatch", post(|| async {
                Json(json!({"code":200,"data":{"tasks":[{"id":19,"windowId":1,"templateId":9,"taskType":"lottery"}]}}))
            }))
            .route("/api/manager/liveLotteryStatus", post(|| async {
                Json(json!({"code":200,"data":{"id":19,"windowId":1,"templateId":9,"taskType":"lottery","status":"waiting"}}))
            }))
            .route("/api/manager/assignRoom", post(|| async {
                Json(json!({"code":200,"data":{"requestId":"1","status":"NO_MATCH"}}))
            }))
            .route("/api/manager/stopTask", post(|| async {Json(json!({"code":200}))})),
    ).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.tasks.set_test_home(api.url("/"));
    workspace.browsers = Arc::new(Pool {
        runtime,
        ..Pool::default()
    });
    (Arc::new(workspace), api)
}

#[test]
fn accepts_only_explicit_original_room_urls_and_strips_extra_parts() {
    let home = Url::parse(LIVE_HOME).unwrap();
    assert_eq!(
        room_destination(" https://LIVE.DOUYIN.COM/001/?source=view#here ", &home)
            .unwrap()
            .as_str(),
        "https://live.douyin.com/001"
    );
    for url in [
        "123",
        "http://live.douyin.com/123",
        "HTTPS://live.douyin.com/123",
        "https://live.douyin.com/",
        "https://live.douyin.com:443/123",
        "https://live.douyin.com/9/../123",
        "https://live.douyin.com/%31",
        "https://live.douyin.com.example.test/123",
        "https://foo@live.douyin.com/123",
    ] {
        assert!(room_destination(url, &home).is_none(), "{url}");
    }
}

#[tokio::test]
async fn backpack_rpc_enforces_account_and_skips_active_task_windows_before_launch() {
    let fixture = Arc::new(Recorded::default());
    let provider = fixture_provider(fixture.clone(), None).await;
    let (workspace, _api) = setup(fixture.clone(), None, Some(provider.0)).await;
    assert_eq!(
        call(&workspace, "ReadAccountBackpack", vec![json!(1)])
            .await
            .code,
        401
    );
    login(&workspace).await;
    assert_eq!(
        call(&workspace, "ReadAccountBackpack", vec![json!(99)])
            .await
            .code,
        404
    );
    fixture.empty_cookies.store(true, Ordering::Release);
    let unavailable = call(&workspace, "ReadAccountBackpack", vec![json!(2)]).await;
    assert_eq!(unavailable.code, 422);
    assert_eq!(unavailable.message, SIGN_IN);
    assert_eq!(fixture.provider_details.load(Ordering::Relaxed), 1);
    assert_eq!(
        call(
            &workspace,
            "StartBoundLiveTasks",
            vec![json!([{"windowId":1,"templateId":9}])]
        )
        .await
        .code,
        200
    );
    let reply = call(
        &workspace,
        "ClearBackpackGifts",
        vec![
            json!(1),
            json!("https://live.douyin.com/123"),
            json!([]),
            json!(true),
        ],
    )
    .await;
    assert_eq!(reply.code, 200);
    assert_eq!(reply.data, json!({"skipped":true}));
    assert_eq!(reply.message, "窗口正在跑任务，已跳过");
    assert!(fixture.wallets.lock().unwrap().is_empty());
    assert_eq!(fixture.provider_opens.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.provider_closes.load(Ordering::Relaxed), 0);
    workspace.close_browsers().await;
}

#[tokio::test]
async fn reads_bitbrowser_inventory_from_the_owned_session_without_opening_a_browser() {
    let fixture = Arc::new(Recorded::default());
    let site = website(fixture.clone()).await;
    let provider = fixture_provider(fixture.clone(), None).await;
    let (workspace, _api) = setup(fixture.clone(), None, Some(provider.0)).await;
    login(&workspace).await;
    let home = Url::parse(&site.url("/")).unwrap();
    let reply = read_with_home(&workspace, 2, &home).await;
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(reply.data["diamonds"], "9007199254740993");
    assert_eq!(reply.data["gifts"][0]["key"], "9007199254740995");
    assert_eq!(
        *fixture.inventory_requests.lock().unwrap(),
        [("wallet", true), ("backpack", true)]
    );
    assert_eq!(
        *fixture.wallets.lock().unwrap(),
        [json!({"windowId":2,"diamonds":"9007199254740993"})]
    );
    assert_eq!(fixture.provider_details.load(Ordering::Relaxed), 1);
    for (denied, oversized, code, message) in
        [(true, false, 422, SIGN_IN), (false, true, 502, NO_BALANCE)]
    {
        fixture.deny_wallet.store(denied, Ordering::Release);
        fixture.oversized_wallet.store(oversized, Ordering::Release);
        fixture.inventory_requests.lock().unwrap().clear();
        let reply = read_with_home(&workspace, 2, &home).await;
        assert_eq!((reply.code, reply.message.as_str()), (code, message));
        assert_eq!(
            *fixture.inventory_requests.lock().unwrap(),
            [("wallet", true)]
        );
    }
    assert_eq!(fixture.wallets.lock().unwrap().len(), 1);
    assert_eq!(fixture.navigations.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.provider_opens.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.provider_closes.load(Ordering::Relaxed), 0);
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_reads_existing_room_inventory_and_preserves_exact_wallet_values() {
    let fixture = Arc::new(Recorded::default());
    let site = website(fixture.clone()).await;
    let temp = Temp::new();
    let bit = crate::browser::tests::FakeBitBrowser::start(&temp).await;
    let (workspace, _api) = setup(fixture.clone(), Some(temp.runtime()), Some(bit.address())).await;
    login(&workspace).await;
    assert_eq!(
        open_with_home(&workspace, 1, None, &site.url("/123"))
            .await
            .code,
        200
    );
    let home = Url::parse(&site.url("/")).unwrap();
    let reply = read_with_home(&workspace, 1, &home).await;
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(reply.data["diamonds"], "9007199254740993");
    assert_eq!(reply.data["gifts"][0]["key"], "9007199254740995");
    assert_eq!(reply.data["gifts"][0]["diamondCount"], "1.25");
    assert_eq!(reply.data["gifts"][0]["count"], "3");
    assert_eq!(
        *fixture.inventory_requests.lock().unwrap(),
        [("wallet", true), ("backpack", true)]
    );
    assert_eq!(fixture.navigations.load(Ordering::Relaxed), 1);
    assert_eq!(
        *fixture.wallets.lock().unwrap(),
        [json!({"windowId":1,"diamonds":"9007199254740993"})]
    );
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    fixture.denied.store(true, Ordering::Release);
    let denied = read_with_home(&workspace, 1, &home).await;
    assert_eq!(denied.code, 422, "{denied:?}");
    assert_eq!(fixture.wallets.lock().unwrap().len(), 1);
    assert!(fixture.receipts.lock().unwrap().is_empty());
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_reads_wallet_and_backpack_in_already_attached_bitbrowser_window() {
    let fixture = Arc::new(Recorded::default());
    let site = website(fixture.clone()).await;
    let temp = Temp::new();
    let runtime = temp.runtime();
    let bootstrap = runtime.start(|| {}).await.unwrap();
    let chrome = bootstrap.executable.clone();
    drop(bootstrap);
    let profile_dir = temp.0.join("backpack-provider-profile");
    let mut chromium = tokio::process::Command::new(chrome)
        .arg("--headless")
        .arg("--no-sandbox")
        .arg("--disable-dev-shm-usage")
        .arg("--remote-debugging-address=127.0.0.1")
        .arg("--remote-debugging-port=0")
        .arg(format!("--user-data-dir={}", profile_dir.display()))
        .arg("about:blank")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let active_port = profile_dir.join("DevToolsActivePort");
    let port = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&active_port)
                && let Some(port) = text.lines().next().and_then(|line| line.parse().ok())
            {
                break port;
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap();
    let provider = fixture_provider(fixture.clone(), Some(port)).await;
    let (workspace, _api) = setup(fixture.clone(), Some(runtime), Some(provider.0)).await;
    login(&workspace).await;
    let room = site.url("/123");
    let reply = open_with_home(&workspace, 2, None, &room).await;
    assert_eq!(reply.code, 200, "{reply:?}");
    let slot = workspace
        .browsers
        .slot(
            &Profile::BitBrowser("fixture-provider".into()),
            workspace.session_generation().unwrap(),
        )
        .unwrap();
    let original_pages = {
        let acquired = slot.lock().await;
        let opened = acquired.as_ref().unwrap();
        opened.driver.page_ids(&opened.context)
    };
    assert_eq!(original_pages.len(), 1);

    let home = Url::parse(&site.url("/")).unwrap();
    let reply = read_with_home(&workspace, 2, &home).await;
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(reply.data["diamonds"], "9007199254740993");
    assert_eq!(reply.data["gifts"][0]["key"], "9007199254740995");
    assert_eq!(
        *fixture.wallets.lock().unwrap(),
        [json!({"windowId":2,"diamonds":"9007199254740993"})]
    );
    assert!(fixture.receipts.lock().unwrap().is_empty());
    assert_eq!(fixture.provider_opens.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.provider_closes.load(Ordering::Relaxed), 0);
    assert_eq!(fixture.provider_details.load(Ordering::Relaxed), 1);
    assert_eq!(fixture.navigations.load(Ordering::Relaxed), 1);
    {
        let acquired = slot.lock().await;
        let opened = acquired.as_ref().unwrap();
        assert_eq!(opened.driver.page_ids(&opened.context), original_pages);
        let frame = opened.driver.string(&original_pages[0]).unwrap();
        assert_eq!(opened.driver.string(&frame).as_deref(), Some(room.as_str()));
    }
    assert!(chromium.try_wait().unwrap().is_none());
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_sends_only_the_selected_backpack_gift_and_accounts_for_stock_out() {
    let fixture = Arc::new(Recorded::default());
    let site = website(fixture.clone()).await;
    let temp = Temp::new();
    let bit = crate::browser::tests::FakeBitBrowser::start(&temp).await;
    let (workspace, _api) = setup(fixture.clone(), Some(temp.runtime()), Some(bit.address())).await;
    login(&workspace).await;
    let home = Url::parse(&site.url("/")).unwrap();
    fixture.stock_out.store(true, Ordering::Release);
    let reply = clear_with_home(
        &workspace,
        1,
        &site.url("/123"),
        &[json!(" 小花 ")],
        false,
        &home,
    )
    .await;
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(reply.data["success"], true);
    assert_eq!(reply.data["room"]["anchorName"], "隔离主播");
    assert_eq!(reply.data["clickedCount"], 1);
    assert_eq!(reply.data["clickCount"], 2);
    assert_eq!(reply.data["stockOutCount"], 1);
    assert_eq!(reply.data["sentByGift"], json!({"小花":1,"挂件":0}));
    assert_eq!(reply.data["sentDiamondTotal"], 1.25);
    assert_eq!(reply.data["sentRecords"][0]["msgId"], "fixture-1");
    assert_eq!(*fixture.receipts.lock().unwrap(), ["小花", "小花"]);
    assert_eq!(page_count(&workspace, FIRST).await, 1);
    fixture.denied.store(true, Ordering::Release);
    let denied = clear_with_home(&workspace, 1, &site.url("/123"), &[], true, &home).await;
    assert_eq!(denied.code, 422, "{denied:?}");
    assert_eq!(page_count(&workspace, FIRST).await, 0);
    assert_eq!(fixture.receipts.lock().unwrap().len(), 2);
    fixture.denied.store(false, Ordering::Release);
    let closed = clear_with_home(
        &workspace,
        1,
        &site.url("/123"),
        &[json!("挂件")],
        true,
        &home,
    )
    .await;
    assert_eq!(closed.code, 200, "{closed:?}");
    assert_eq!(closed.data["success"], true);
    assert_eq!(closed.data["unknownValueCount"], 1);
    assert_eq!(closed.data["sentDiamondTotal"].as_f64(), Some(0.0));
    assert_eq!(*fixture.receipts.lock().unwrap(), ["小花", "小花", "挂件"]);
    assert_eq!(page_count(&workspace, FIRST).await, 0);
    workspace.close_browsers().await;
}
