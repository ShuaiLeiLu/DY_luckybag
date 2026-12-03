use axum::extract::Path;
use tokio::sync::mpsc;

use super::*;

async fn workbench_with_two_sources(uploads: mpsc::UnboundedSender<Value>) -> Server {
    Server::run(
        auth()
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
                    Json(json!({"code":200,"data":{"profileId":profile}}))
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
    let ready = Arc::new(Barrier::new(2));
    let listings = Arc::new(AtomicUsize::new(0));
    Server::run(Router::new()
        .route("/", get(move || {
            let marker = listings.fetch_add(1, Ordering::Relaxed) + 1;
            async move { collection_home(format!(r#"<!doctype html><script>
                if (!localStorage.getItem('listing')) localStorage.setItem('listing', 'source-{marker}');
                fetch('{ACCOUNT}'); fetch('{FEED}');
            </script>"#)) }
        }))
        .route(ACCOUNT, get(|| async {
            Json(json!({"status_code":0,"data":{"id_str":"42","is_anonymous":false}}))
        }))
        .route(FEED, get(|| async {
            let row = |web_rid: &str, room_id: &str| json!({"data":{
                "id_str":room_id,"owner":{"web_rid":web_rid},
                "others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":true}}
            }});
            Json(json!({"status_code":0,"data":[row("177","456"),row("178","457")]}))
        }))
        .route("/room-source/{room}/{marker}", get(move |Path(pair): Path<(String, String)>| {
            let ready = ready.clone();
            observed.send(pair).unwrap();
            async move {
                // Both tabs must reach the room before either worker can submit an activity.
                ready.wait().await;
                StatusCode::NO_CONTENT
            }
        }))
        .route("/{web_rid}", get(|Path(web_rid): Path<String>| async move {
            let room_id = match web_rid.as_str() {
                "177" => "456",
                "178" => "457",
                _ => return (StatusCode::NOT_FOUND, Html(String::new())),
            };
            (StatusCode::OK, Html(format!(r#"<!doctype html><script>
                const marker = localStorage.getItem('listing') || 'missing';
                fetch('/room-source/{web_rid}/' + marker).then(() => {{
                    fetch('{ENTRY}?web_rid={web_rid}');
                    fetch('{LOTTERY}?room_id={room_id}');
                }});
            </script>"#)))
        }))
        .route(ENTRY, get(|uri: Uri| async move {
            let room_id = match uri.query() {
                Some("web_rid=177") => "456",
                Some("web_rid=178") => "457",
                _ => panic!("unexpected fixture entry: {uri}"),
            };
            Json(json!({"status_code":0,"data":{"data":[{"id_str":room_id,"user_count":"90"}]}}))
        }))
        .route(LOTTERY, get(|uri: Uri| async move {
            let room_id = uri.query().unwrap().strip_prefix("room_id=").unwrap();
            let draw = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() + 180;
            Json(json!({"status_code":0,"data":{"lottery_info":{
                "lottery_id_str":room_id,"draw_time":draw,"lucky_count":4,
                "prize_info":{"name":"采集测试","type":2},"conditions":[{"type":3},{"type":6}]
            }}}))
        }))).await
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_distributes_room_workers_across_both_open_group_listings() {
    let (uploads, mut posted) = mpsc::unbounded_channel();
    let (observed, mut markers) = mpsc::unbounded_channel();
    let api = workbench_with_two_sources(uploads).await;
    let site = website_with_source_markers(observed).await;
    let temp = Temp::new();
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

    let [(first_room, first_profile), (second_room, second_profile)] =
        timeout(Duration::from_secs(8), async {
            [markers.recv().await.unwrap(), markers.recv().await.unwrap()]
        })
        .await
        .unwrap();
    let mut rooms = [first_room.as_str(), second_room.as_str()];
    rooms.sort_unstable();
    assert_eq!(rooms, ["177", "178"]);
    let mut profiles = [first_profile.as_str(), second_profile.as_str()];
    profiles.sort_unstable();
    assert_eq!(profiles, ["source-1", "source-2"]);

    let mut uploaded = timeout(Duration::from_secs(8), async {
        let mut uploaded = Vec::new();
        while uploaded.len() < 2 {
            let batch = posted.recv().await.unwrap();
            uploaded.extend(
                batch["lotteryList"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|row| row["webRid"].as_str().unwrap().to_owned()),
            );
        }
        uploaded
    })
    .await
    .unwrap();
    uploaded.sort_unstable();
    assert_eq!(uploaded, ["177", "178"]);

    assert_eq!(
        call(&workspace, "StopAllLiveLotteryTasks", vec![])
            .await
            .code,
        200
    );
    wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
    workspace.close_browsers().await;
}
