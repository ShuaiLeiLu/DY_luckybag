use super::*;

#[test]
fn preserves_legacy_saved_values_and_bounds_manual_parameters() {
    let defaults = Layout::read(&json!({}), false);
    assert_eq!(
        defaults.origin,
        Bounds {
            left: 0,
            top: 0,
            width: 431,
            height: 378
        }
    );
    assert_eq!(
        (defaults.columns, defaults.spacing_x, defaults.spacing_y),
        (5, 5, 5)
    );
    assert_eq!((defaults.offset_x, defaults.offset_y), (20, 20));
    let input = json!({
        "startX":" 103.5 ", "startY":true, "width":null, "height":"5001",
        "col":"NaN", "spaceX":-7, "spaceY":"", "offsetX":"250", "offsetY":12.6, "orderBy":"desc"
    });
    let saved = Layout::read(&input, true);
    assert_eq!(
        saved.origin,
        Bounds {
            left: 104,
            top: 1,
            width: 100,
            height: 5000
        }
    );
    assert_eq!((saved.columns, saved.spacing_x, saved.spacing_y), (5, 0, 0));
    assert_eq!(
        (saved.offset_x, saved.offset_y, saved.descending),
        (200, 13, true)
    );
    let manual = Layout::read(
        &json!({"width":10001,"height":99,"col":0,"orderBy":" DESC "}),
        false,
    );
    assert_eq!(
        (
            manual.origin.width,
            manual.origin.height,
            manual.columns,
            manual.descending
        ),
        (5000, 100, 1, true)
    );
}

#[test]
fn box_uses_actual_window_sizes_and_fixed_modes_keep_the_legacy_geometry() {
    let layout = Layout::read(
        &json!({"startX":100,"startY":200,"col":2,"offsetY":30}),
        false,
    );
    let mut grid = Grid::new(layout);
    grid.advance(Bounds {
        width: 450,
        height: 700,
        ..grid.next
    });
    assert_eq!((grid.next.left, grid.next.top), (555, 200));
    grid.advance(Bounds {
        height: 400,
        ..grid.next
    });
    assert_eq!((grid.next.left, grid.next.top, grid.placed), (100, 905, 2));

    let diagonal = layout.fixed(Mode::Diagonal, 4, 2);
    assert_eq!(
        diagonal,
        Bounds {
            left: 140,
            top: 260,
            width: 800,
            height: 600
        }
    );
    let tiled = layout.fixed(Mode::Flexable, 4, 3);
    assert_eq!(
        tiled,
        Bounds {
            left: 1062,
            top: 722,
            width: 957,
            height: 517
        }
    );
    assert_eq!(layout.fixed(Mode::Flexable, 0, 0).width, 1920);
}

#[test]
fn external_targets_include_selected_windows_without_a_sequence_once() {
    let catalog = json!([{"windows":[
        {"id":1,"externalId":"selected","seq":9},
        {"id":1,"externalId":"duplicate","seq":9},
        {"id":2,"externalId":"unselected","seq":1},
        {"id":3,"externalId":"unknown-sequence"},
        {"id":5,"externalId":" "},
        {"id":6}
    ]}]);
    let selected = [3, 1, 3, 4, 5, 6];
    let pool = Arc::new(Pool::default());
    pool.set_arrangement(1, Some(1), None);
    pool.remember_external_windows(1, &catalog);
    let all = pool.selected_external(1, &selected);
    assert_eq!(
        all.iter().map(|item| item.id.as_str()).collect::<Vec<_>>(),
        ["unknown-sequence", "duplicate"]
    );
    assert_eq!(all[0].window.seq, 0);
    assert_eq!(all[1].window.seq, 9);
    pool.set_arrangement(2, Some(1), None);
    assert!(pool.selected_external(2, &selected).is_empty());
    pool.remember_external_windows(1, &catalog);
    assert!(pool.selected_external(2, &selected).is_empty());
}

use crate::browser::tests::{FIRST, SECOND, Server, Temp, call, login, setup};
use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::{get, post},
};
use tokio::time::{sleep, timeout};

async fn arrange_call(workspace: &Arc<Workspace>, input: Value) -> Reply {
    call(workspace, "ArrangeAccountWindows", vec![input]).await
}

#[tokio::test]
async fn provider_arrangement_accepts_a_response_after_ten_seconds() {
    let provider = Server::run(
        Router::new()
            .route(
                "/group/list",
                post(|| async { Json(json!({"success":true})) }),
            )
            .route(
                "/windowbounds",
                post(|| async {
                    sleep(Duration::from_millis(10_300)).await;
                    Json(json!({"success":true}))
                }),
            ),
    )
    .await;
    let (workspace, _backend) = setup(None, Some(provider.0)).await;
    login(&workspace).await;
    let reply = arrange_call(&workspace, json!({"mode":"box","ids":[4]})).await;
    assert_eq!(
        reply.data,
        json!({"mode":"box","arranged":1,"provider":"bitbrowser"})
    );
}

#[tokio::test]
async fn routes_all_bitbrowser_modes_and_uses_only_the_signed_in_selection() {
    let applied = Arc::new(Mutex::new(Vec::new()));
    let api = Server::run(
        Router::new()
            .route("/group/list", post(|| async {
                Json(json!({"success":true,"data":{"list":[]}}))
            }))
            .route("/windowbounds", post({
                let applied = applied.clone();
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    assert_eq!(headers["x-api-key"], "provider-test-token");
                    assert!(!headers.contains_key("authorization"));
                    let report = if body["startX"] == 99 {
                        json!({"success":false,"msg":"provider-test-token arrangement unavailable"})
                    } else {
                        json!({"success":true})
                    };
                    applied.lock().unwrap().push(body);
                    async { Json(report) }
                }
            }))
            .route("/windowbounds/flexable", post({
                let applied = applied.clone();
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    assert_eq!(headers["x-api-key"], "provider-test-token");
                    let receipt = if body["orderBy"] == "desc" {
                        json!({"success":true,"data":{"arranged":0}})
                    } else {
                        json!({"success":true})
                    };
                    applied.lock().unwrap().push(body);
                    async { Json(receipt) }
                }
            })),
    ).await;
    let (workspace, _backend) = setup(None, Some(api.0)).await;
    let reply = arrange_call(&workspace, json!({"mode":"box","ids":[4]})).await;
    assert_eq!(reply.code, 200);
    assert_eq!(reply.data, json!({"mode":"box","arranged":0}));
    assert!(applied.lock().unwrap().is_empty());
    login(&workspace).await;
    for input in [json!({"mode":"other"}), json!({"mode":"box","ids":"4"})] {
        assert_eq!(arrange_call(&workspace, input).await.code, 400);
    }
    let empty = arrange_call(&workspace, json!({"mode":"box","ids":[777]})).await;
    assert_eq!(empty.data, json!({"mode":"box","arranged":0}));
    assert!(applied.lock().unwrap().is_empty());
    let box_reply = arrange_call(
        &workspace,
        json!({
            "mode":" BOX ","ids":[1,4,5,5,6,777],"startX":101,"startY":105,"col":2
        }),
    )
    .await;
    assert_eq!(
        box_reply.data,
        json!({"mode":"box","arranged":3,"provider":"bitbrowser"})
    );
    let diagonal = arrange_call(
        &workspace,
        json!({
            "mode":"diagonal","ids":[4,5],"offsetX":29,"offsetY":47,"orderBy":"desc"
        }),
    )
    .await;
    assert_eq!(
        diagonal.data,
        json!({"mode":"diagonal","arranged":2,"provider":"bitbrowser"})
    );
    let flexable = arrange_call(&workspace, json!({"mode":"flexable","ids":[4,5,6,777]})).await;
    assert_eq!(
        flexable.data,
        json!({"mode":"flexable","arranged":2,"provider":"bitbrowser"})
    );
    let unnumbered = arrange_call(&workspace, json!({"mode":"flexable","ids":[6]})).await;
    assert_eq!(
        unnumbered.data,
        json!({"mode":"flexable","arranged":0,"provider":"bitbrowser"})
    );
    let refused = arrange_call(
        &workspace,
        json!({"mode":"flexable","ids":[4,5],"orderBy":"desc"}),
    )
    .await;
    assert_eq!(
        refused.data,
        json!({"mode":"flexable","arranged":0,"provider":"bitbrowser"})
    );
    let provider_error =
        arrange_call(&workspace, json!({"mode":"box","ids":[4],"startX":99})).await;
    assert_eq!(provider_error.code, 502);
    assert!(!provider_error.message.contains("provider-test-token"));
    let records = applied.lock().unwrap();
    assert_eq!(
        records[0],
        json!({
            "type":"box","ids":["other-bit-profile","bit-profile","unknown-sequence"],"startX":101,"startY":105,
            "width":431,"height":378,"col":2,"spaceX":5,"spaceY":5,"offsetX":20,"offsetY":20,"orderBy":"asc"
        })
    );
    assert_eq!(
        records[1]["ids"],
        json!(["bit-profile", "other-bit-profile"])
    );
    assert_eq!(records[1]["width"], 800);
    assert_eq!(records[1]["height"], 600);
    assert_eq!(records[1]["offsetX"], 29);
    assert_eq!(records[1]["offsetY"], 47);
    assert_eq!(records[2], json!({"seqlist":[11,22],"orderBy":"asc"}));
    assert_eq!(records[3], json!({"seqlist":[22,11],"orderBy":"desc"}));
    assert_eq!(records.len(), 5);
}

#[tokio::test]
async fn known_provider_windows_can_arrange_without_reloading_the_group_catalog() {
    let (applied, mut layouts) = tokio::sync::mpsc::unbounded_channel();
    let (catalog_requested, mut catalog_reads) = tokio::sync::mpsc::unbounded_channel();
    let provider = Server::run(
        Router::new()
            .route(
                "/group/list",
                post(|| async { Json(json!({"success":true,"data":{"list":[]}})) }),
            )
            .route(
                "/windowbounds/flexable",
                post(move |Json(body): Json<Value>| {
                    applied.send(body).unwrap();
                    async { Json(json!({"success":true})) }
                }),
            ),
    )
    .await;
    let address = provider.0;
    let backend = Server::run(
        Router::new()
            .route("/api/user/login", post(|| async {
                Json(json!({"code":200,"data":{
                    "userName":"user01","userId":1,"expireTime":5,
                    "session":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
                }}))
            }))
            .route("/api/browser/openAccountBrowser", post(|Json(body): Json<Value>| async move {
                assert_eq!(body["windowId"], 4);
                Json(json!({"code":200,"data":{"externalId":"known-browser","seq":27}}))
            }))
            .route("/api/database/jsondb/get", post(move || async move {
                Json(json!({"code":200,"data":{"host":"127.0.0.1","port":address.port().to_string()}}))
            }))
            .route("/api/manager/getGroupList", post(move || {
                catalog_requested.send(()).unwrap();
                async { (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code":503}))) }
            })),
    ).await;
    let workspace = Arc::new(Workspace::connect(backend.0, String::new()).unwrap());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    task_account(&workspace, generation, 4).await.unwrap();
    let reply = arrange_call(&workspace, json!({"mode":"flexable","ids":[4]})).await;
    assert_eq!(
        reply.data,
        json!({"mode":"flexable","arranged":1,"provider":"bitbrowser"})
    );
    assert_eq!(
        layouts.try_recv().unwrap(),
        json!({"seqlist":[27],"orderBy":"asc"})
    );
    assert!(catalog_reads.try_recv().is_err());
}

#[tokio::test]
#[ignore = "requires the Playwright Node fixture"]
async fn refused_bounds_keep_the_attempted_window_in_the_grid() {
    let temp = Temp::new();
    let runtime = temp.runtime();
    let fixture = temp.0.join("window-driver.cjs");
    std::fs::write(&fixture, include_str!("window-driver.cjs")).unwrap();
    let driver = Arc::new(
        Driver::start(&runtime.node, &fixture, &temp.0, || {})
            .await
            .unwrap(),
    );
    let (workspace, _backend) = setup(None, None).await;
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let pool = &workspace.browsers;
    for (id, context) in [(1, "first"), (2, "second"), (3, "third")] {
        // Exercise the local window-manager path independently of any running provider.
        let profile = Profile::Local(format!("00000000-0000-0000-0000-{id:012}"));
        let window = Window { id, seq: 0 };
        pool.remember_window(generation, &profile, window);
        *pool.slot(&profile, generation).unwrap().lock().await = Some(Opened {
            generation,
            window,
            driver: driver.clone(),
            context: context.into(),
            close_target: None,
            provider: None,
        });
    }
    let reply = arrange_call(
        &workspace,
        json!({
            "mode":"box","ids":[1,2,3],"startX":100,"startY":20,
            "width":400,"height":300,"col":2,"spaceX":7,"spaceY":11
        }),
    )
    .await;
    assert_eq!(reply.data, json!({"mode":"box","arranged":3}));
    assert_eq!(
        driver
            .call("", "fixturePositions", json!({}), CDP_TIMEOUT)
            .await
            .unwrap(),
        json!({
            "2":{"left":507,"top":20,"width":400,"height":300},
            "3":{"left":100,"top":391,"width":400,"height":300},
        })
    );
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright Node fixture"]
async fn page_close_waits_for_the_driver_event_after_command_acknowledgement() {
    let temp = Temp::new();
    let runtime = temp.runtime();
    let fixture = temp.0.join("window-driver.cjs");
    std::fs::write(&fixture, include_str!("window-driver.cjs")).unwrap();
    let driver = Arc::new(
        Driver::start(&runtime.node, &fixture, &temp.0, || {})
            .await
            .unwrap(),
    );
    let page = TaskPage {
        driver: driver.clone(),
        id: "first-page".into(),
        context: "first".into(),
        provider: None,
    };
    let mut closing = tokio::spawn(page.close());
    driver
        .call("", "fixtureWaitClose", json!({}), CDP_TIMEOUT)
        .await
        .unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut closing)
            .await
            .is_err()
    );
    driver
        .call("", "fixtureReleaseClose", json!({}), CDP_TIMEOUT)
        .await
        .unwrap();
    closing.await.unwrap();
    assert_eq!(driver.page_count("first"), 0);
    assert_eq!(driver.page_count("second"), 1);
}

fn local_slot(workspace: &Workspace, id: &str) -> Slot {
    workspace
        .browsers
        .existing_slot(
            &Profile::BitBrowser(id.into()),
            workspace.session_generation().unwrap(),
        )
        .unwrap()
}

async fn current_bounds(slot: &Slot) -> Bounds {
    let locked = slot.lock().await;
    let opened = locked.as_ref().unwrap();
    let page = opened.driver.first_page(&opened.context).unwrap();
    let session = opened.window_cdp(&page).await.unwrap();
    let response = cdp(
        &opened.driver,
        &session,
        "Browser.getWindowForTarget",
        json!({}),
    )
    .await
    .unwrap();
    opened
        .driver
        .call(&session, "detach", json!({}), CDP_TIMEOUT)
        .await
        .unwrap();
    serde_json::from_value(response["bounds"].clone()).unwrap()
}

async fn launch_arrangement_browser(
    executable: &std::path::Path,
    profile: &std::path::Path,
) -> (tokio::process::Child, u16) {
    let child = tokio::process::Command::new(executable)
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--remote-debugging-address=127.0.0.1",
            "--remote-debugging-port=0",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("about:blank")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let active_port = profile.join("DevToolsActivePort");
    let port = timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&active_port)
                && let Some(port) = text.lines().next().and_then(|port| port.parse().ok())
            {
                break port;
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("arrangement Chromium did not publish its loopback CDP port");
    (child, port)
}

async fn arrangement_provider(temp: &Temp) -> (Server, [tokio::process::Child; 2]) {
    let bootstrap = temp.runtime().start(|| {}).await.unwrap();
    let chrome = bootstrap.executable.clone();
    drop(bootstrap);
    let first = temp.0.join("arrangement-first");
    let second = temp.0.join("arrangement-second");
    let ((first, first_port), (second, second_port)) = tokio::join!(
        launch_arrangement_browser(&chrome, &first),
        launch_arrangement_browser(&chrome, &second),
    );
    let provider = Server::run(
        Router::new()
            .route(
                "/group/list",
                post(|| async { Json(json!({"success":true,"data":{"list":[]}})) }),
            )
            .route(
                "/browser/open",
                post(move |Json(request): Json<Value>| async move {
                    let port = match request["id"].as_str() {
                        Some(FIRST) => first_port,
                        Some(SECOND) => second_port,
                        _ => panic!("unexpected arrangement profile"),
                    };
                    Json(json!({"success":true,"data":{"http":format!("127.0.0.1:{port}")}}))
                }),
            )
            .route(
                "/browser/close",
                post(|| async { Json(json!({"success":true})) }),
            ),
    )
    .await;
    (provider, [first, second])
}

async fn set_arrangement_endpoint(workspace: &Workspace, provider: Option<&Server>) {
    // Exercise Chromium bounds when the provider is unavailable for arrangement.
    let port = provider.map_or_else(
        || "fixture-offline".into(),
        |server| server.0.port().to_string(),
    );
    let result = workspace
        .request(
            "setValue",
            &json!({"key":"browser_api_config","value":{"host":"127.0.0.1","port":port}}),
        )
        .await;
    assert_eq!(result.code, 200);
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn arranges_real_chromium_windows_in_all_three_modes() {
    let temp = Temp::new();
    let (provider, _browsers) = arrangement_provider(&temp).await;
    let (workspace, _backend) = setup(Some(temp.runtime()), Some(provider.0)).await;
    let site = Server::run(Router::new().route("/", get(|| async { "arrangement fixture" }))).await;
    login(&workspace).await;
    let home = site.url("/");
    let (first, second) = tokio::join!(
        open_with_home(&workspace, 1, None, &home),
        open_with_home(&workspace, 2, None, &home),
    );
    assert_eq!(first.code, 200, "{first:?}");
    assert_eq!(second.code, 200, "{second:?}");
    set_arrangement_endpoint(&workspace, None).await;
    let a = local_slot(&workspace, FIRST);
    let b = local_slot(&workspace, SECOND);
    let before = current_bounds(&b).await;
    let unrelated = b.lock().await;
    // Use a width above Chromium's Windows minimum for the exact bounds assertion.
    let one = timeout(
        Duration::from_secs(3),
        arrange_call(
            &workspace,
            json!({
                "mode":"box","ids":[1,1],"startX":13,"startY":18,"width":537,"height":390
            }),
        ),
    )
    .await;
    drop(unrelated);
    let one = one.expect("selected arrangement waited for an unrelated profile");
    assert_eq!(one.data, json!({"mode":"box","arranged":1}));
    assert_eq!(
        current_bounds(&a).await,
        Bounds {
            left: 13,
            top: 18,
            width: 537,
            height: 390
        }
    );
    assert_eq!(current_bounds(&b).await, before);
    let empty = arrange_call(&workspace, json!({"mode":"box","ids":[]})).await;
    assert_eq!(empty.data, json!({"mode":"box","arranged":0}));

    let request = json!({"mode":"box","ids":[1,2],"startX":30,"startY":35,"width":510,"height":400,"spaceX":13});
    assert_eq!(arrange_call(&workspace, request).await.data["arranged"], 2);
    let first_width = current_bounds(&a).await.width;
    assert_eq!(current_bounds(&b).await.left, 30 + first_width + 13);
    let locked = b.lock().await;
    let opened = locked.as_ref().unwrap();
    let page = opened.driver.first_page(&opened.context).unwrap();
    let cdp_id = opened.window_cdp(&page).await.unwrap();
    let status = cdp(
        &opened.driver,
        &cdp_id,
        "Browser.getWindowForTarget",
        json!({}),
    )
    .await
    .unwrap();
    cdp(
        &opened.driver,
        &cdp_id,
        "Browser.setWindowBounds",
        json!({
            "windowId":status["windowId"],"bounds":{"windowState":"minimized"}
        }),
    )
    .await
    .unwrap();
    opened
        .driver
        .call(&cdp_id, "detach", json!({}), CDP_TIMEOUT)
        .await
        .unwrap();
    drop(locked);

    let diagonal = json!({"mode":"diagonal","ids":[1,2],"startX":101,"startY":107,"offsetX":40,"offsetY":50,"orderBy":"desc"});
    assert_eq!(arrange_call(&workspace, diagonal).await.data["arranged"], 2);
    assert_eq!(
        current_bounds(&b).await,
        Bounds {
            left: 101,
            top: 107,
            width: 800,
            height: 600
        }
    );
    assert_eq!(
        current_bounds(&a).await,
        Bounds {
            left: 141,
            top: 157,
            width: 800,
            height: 600
        }
    );

    let tile = json!({"mode":"flexable","ids":[2,1],"startX":15,"startY":17,"spaceX":12});
    assert_eq!(arrange_call(&workspace, tile).await.data["arranged"], 2);
    assert_eq!(
        current_bounds(&a).await,
        Bounds {
            left: 15,
            top: 17,
            width: 954,
            height: 1040
        }
    );
    assert_eq!(
        current_bounds(&b).await,
        Bounds {
            left: 981,
            top: 17,
            width: 954,
            height: 1040
        }
    );
    let removed = call(&workspace, "RemoveTaskWindows", vec![json!([1])]).await;
    assert_eq!(removed.data, json!({"cleanupFailed":false}));
    assert!(a.lock().await.is_none());
    assert_eq!(current_bounds(&b).await.left, 981);
    let after_removal = json!({"mode":"flexable","ids":[2,1],"startX":15,"startY":17,"spaceX":12});
    assert_eq!(
        arrange_call(&workspace, after_removal).await.data["arranged"],
        1
    );
    assert_eq!(
        current_bounds(&b).await,
        Bounds {
            left: 15,
            top: 17,
            width: 954,
            height: 1040
        }
    );
    workspace.close_browsers().await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn automatic_layout_reflows_after_close_and_restores_saved_settings_on_login() {
    let temp = Temp::new();
    let (provider, _browsers) = arrangement_provider(&temp).await;
    let (workspace, _backend) = setup(Some(temp.runtime()), Some(provider.0)).await;
    let site =
        Server::run(Router::new().route("/", get(|| async { "automatic arrangement fixture" })))
            .await;
    let home = site.url("/");
    login(&workspace).await;

    for x in [19, 71] {
        let saved = workspace.request("saveDiagnostics", &json!({"value":{
            "windowAutoArrangeEnabled":true,"windowBoundsConfig":{"startX":x,"startY":31,"width":500,"height":350,"spaceX":11}
        }})).await;
        assert_eq!(saved.code, 200);
    }
    assert_eq!(
        workspace.request("getDiagnostics", &json!({})).await.data["windowBoundsConfig"]["startX"],
        71
    );
    let (first, second) = tokio::join!(
        open_with_home(&workspace, 1, None, &home),
        open_with_home(&workspace, 2, None, &home),
    );
    assert_eq!(first.code, 200, "{first:?}");
    assert_eq!(second.code, 200, "{second:?}");
    set_arrangement_endpoint(&workspace, None).await;
    let a = local_slot(&workspace, FIRST);
    let b = local_slot(&workspace, SECOND);
    wait_for_position(&a, 71, 31).await;
    wait_for_position(&b, 71 + current_bounds(&a).await.width + 11, 31).await;
    {
        let guard = a.lock().await;
        let opened = guard.as_ref().unwrap();
        opened
            .driver
            .call(&opened.context, "close", json!({}), CLOSE_TIMEOUT)
            .await
            .unwrap();
    }
    wait_for_position(&b, 71, 31).await;

    let saved = workspace
        .request(
            "saveDiagnostics",
            &json!({"value":{
                "windowAutoArrangeEnabled":true,"windowBoundsConfig":{"startX":194,"startY":128}
            }}),
        )
        .await;
    assert_eq!(saved.code, 200);
    assert_eq!(workspace.logout().await.code, 200);
    login(&workspace).await;
    set_arrangement_endpoint(&workspace, Some(&provider)).await;
    let reopened = open_with_home(&workspace, 2, None, &home).await;
    assert_eq!(reopened.code, 200);
    set_arrangement_endpoint(&workspace, None).await;
    wait_for_position(&b, 194, 128).await;
    workspace.close_browsers().await;
}

async fn wait_for_position(slot: &Slot, left: i64, top: i64) {
    timeout(Duration::from_secs(7), async {
        loop {
            let bounds = current_bounds(slot).await;
            if (bounds.left, bounds.top) == (left, top) {
                return;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("window did not move to ({left}, {top})"));
}
