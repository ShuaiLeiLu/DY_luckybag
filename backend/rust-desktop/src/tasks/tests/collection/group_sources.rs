use tokio::sync::mpsc;

use super::*;

async fn workbench_with_two_sources(
    uploads: mpsc::UnboundedSender<Value>,
    provider: std::net::SocketAddrV4,
) -> Server {
    Server::run(
        auth_with_provider(provider)
            .route(
                "/api/manager/getGroupList",
                post(|| async {
                    Json(json!({"code":200,"data":[{"windows":[{"id":1},{"id":2}]}]}))
                }),
            )
            .route(
                "/api/browser/openAccountBrowser",
                post(|Json(input): Json<Value>| async move {
                    let profile = match input["windowId"].as_i64() {
                        Some(1) => FIRST,
                        Some(2) => SECOND,
                        _ => panic!("unexpected source: {input}"),
                    };
                    Json(json!({"code":200,"data":{"externalId":profile}}))
                }),
            )
            .route(
                "/api/manager/liveCollectionScope",
                post(|| async { Json(json!({"code":200,"data":{"scope":"lottery"}})) }),
            )
            .route(
                "/api/manager/startLiveLotteryBatch",
                post(|| async {
                    Json(json!({"code":200,"data":{"tasks":[accounts()[0].clone()]}}))
                }),
            )
            .route(
                "/api/manager/liveLotteryStatus",
                post(|| async { Json(json!({"code":200,"data":running(201)})) }),
            )
            .route(
                "/api/manager/assignRoom",
                post(|| async {
                    Json(json!({"code":200,"data":{
                        "requestId":"1","status":"NO_MATCH","closeBrowserWhenNoMatch":true
                    }}))
                }),
            )
            .route(
                "/api/manager/stopTask",
                post(|| async { Json(json!({"code":200})) }),
            )
            .route(
                "/api/v2/checkLiveRoom",
                post(|Json(input): Json<Value>| async move {
                    assert_eq!(input["lotteryWebRidList"], json!(["177", "178"]));
                    Json(json!({"code":200,"data":{"lotteryWebRidList":["177","178"]}}))
                }),
            )
            .route(
                "/api/v2/addLiveRoom",
                post(move |Json(input): Json<Value>| {
                    uploads.send(input).unwrap();
                    async { Json(json!({"code":200})) }
                }),
            ),
    )
    .await
}

async fn website_with_source_markers(observed: mpsc::UnboundedSender<(String, String)>) -> Server {
    Server::run(
        Router::new()
            .route(
                FEED,
                get(|| async {
                    let row = |web_rid: &str, room_id: &str| {
                        json!({"data":{
                            "id_str":room_id,"user_count":"90","owner":{"web_rid":web_rid},
                            "others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":true}}
                        }})
                    };
                    Json(json!({"status_code":0,"data":[row("177","456"),row("178","457")]}))
                }),
            )
            .route(
                LOTTERY,
                get(move |headers: HeaderMap, uri: Uri| {
                    let query = uri.query().unwrap_or_default();
                    let room_id = query
                        .split('&')
                        .find_map(|pair| pair.strip_prefix("room_id="))
                        .unwrap()
                        .to_owned();
                    let web_rid = if room_id == "456" { "177" } else { "178" };
                    let cookie = headers["cookie"].to_str().unwrap().to_owned();
                    let marker = if cookie.contains("source-1") {
                        "source-1"
                    } else if cookie.contains("source-2") {
                        "source-2"
                    } else {
                        "unknown"
                    };
                    let _ = observed.send((web_rid.to_owned(), marker.to_owned()));
                    async move {
                        let draw = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .unwrap()
                            .as_secs()
                            + 180;
                        Json(json!({"status_code":0,"data":{"lottery_info":{
                            "lottery_id_str":room_id,"draw_time":draw,"lucky_count":4,
                            "prize_info":{"name":"采集测试","type":2},"conditions":[{"type":3},{"type":6}]
                        }}}))
                    }
                }),
            ),
    )
    .await
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_distributes_room_workers_across_both_open_group_listings() {
    let (uploads, mut posted) = mpsc::unbounded_channel();
    let (observed, mut markers) = mpsc::unbounded_channel();
    let temp = Temp::new();
    let detail = Arc::new(FakeBitBrowserDetail {
        cookies: HashMap::from([
            (
                FIRST.into(),
                json!([
                    {"name":"sessionid","value":"source-1","domain":".douyin.com"},
                    {"name":"msToken","value":"ms1","domain":".douyin.com"}
                ]),
            ),
            (
                SECOND.into(),
                json!([
                    {"name":"sessionid","value":"source-2","domain":".douyin.com"},
                    {"name":"msToken","value":"ms2","domain":".douyin.com"}
                ]),
            ),
        ]),
        ..FakeBitBrowserDetail::default()
    });
    let bit = FakeBitBrowser::with_detail(&temp, detail).await;
    let api = workbench_with_two_sources(uploads, bit.address()).await;
    let site = website_with_source_markers(observed).await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;

    assert_eq!(
        call(
            &workspace,
            "SetLotteryCollectionThreadCount",
            vec![json!(2)]
        )
        .await
        .code,
        200
    );
    let started = timeout(Duration::from_secs(30), start_collection(&workspace))
        .await
        .unwrap();
    assert_eq!(started.code, 200, "{started:?}");
    let state = call(&workspace, "LotteryCollectionStatus", vec![]).await;
    assert_eq!(state.data["sourceCount"], 2);

    let (rooms, profiles) = timeout(Duration::from_secs(8), async {
        let mut rooms = HashSet::new();
        let mut profiles = HashSet::new();
        while rooms.len() < 2 || profiles.len() < 2 {
            let (room, profile) = markers.recv().await.unwrap();
            rooms.insert(room);
            profiles.insert(profile);
        }
        (rooms, profiles)
    })
    .await
    .unwrap();
    assert_eq!(rooms, HashSet::from(["177".to_owned(), "178".to_owned()]));
    assert_eq!(
        profiles,
        HashSet::from(["source-1".to_owned(), "source-2".to_owned()])
    );

    let uploaded = timeout(Duration::from_secs(8), async {
        let mut uploaded = HashSet::new();
        while uploaded.len() < 2 {
            let batch = posted.recv().await.unwrap();
            uploaded.extend(
                batch["lotteryList"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|item| item["webRid"].as_str().map(str::to_owned)),
            );
        }
        uploaded
    })
    .await
    .unwrap();
    assert_eq!(
        uploaded,
        HashSet::from(["177".to_owned(), "178".to_owned()])
    );

    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    timeout(Duration::from_secs(5), async {
        while call(&workspace, "LotteryCollectionStatus", vec![])
            .await
            .data["status"]
            != "stopped"
        {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    workspace.close_browsers().await;
}
