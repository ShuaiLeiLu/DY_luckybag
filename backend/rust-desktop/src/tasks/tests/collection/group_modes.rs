use axum::Extension;

use super::*;

struct GroupLaunch {
    task_type: &'static str,
    mode: &'static str,
    batch: bool,
    accounts: Value,
    tasks: Vec<Value>,
    detail: Arc<FakeBitBrowserDetail>,
    launches: AtomicUsize,
    release_feed: tokio::sync::watch::Sender<bool>,
    checked_tasks: Mutex<HashSet<i64>>,
    matched_windows: Mutex<HashSet<i64>>,
}

impl GroupLaunch {
    fn response(&self) -> Value {
        if self.batch {
            json!({"batchId":202,"tasks":self.tasks})
        } else {
            let mut task = self.tasks[0].clone();
            task.as_object_mut().unwrap().remove("templateId");
            task
        }
    }
}

async fn launch_task(
    Extension(fixture): Extension<Arc<GroupLaunch>>,
    headers: HeaderMap,
    uri: Uri,
    Json(input): Json<Value>,
) -> Json<Value> {
    authorize(&headers);
    assert_eq!(fixture.detail.reads.load(Ordering::Acquire), 2);
    assert_eq!(fixture.launches.fetch_add(1, Ordering::AcqRel), 0);
    if fixture.batch {
        assert_eq!(uri.path(), "/api/manager/startLiveLotteryBatch");
        assert_eq!(
            input,
            json!({"taskType":fixture.task_type,"accounts":[
                {"windowId":2,"templateId":11},
                {"windowId":1,"templateId":11},
            ]})
        );
    } else {
        assert_eq!(uri.path(), "/api/manager/startTask");
        assert_eq!(
            input,
            json!({"mode":fixture.mode,"windowId":2,"templateId":11,"continuous":true})
        );
    }
    Json(json!({"code":200,"data":fixture.response()}))
}

async fn verify_group_launch(task_type: &'static str, mode: &'static str, batch: bool) {
    let mut accounts = vec![json!({"windowId":2,"templateId":11})];
    let mut tasks = vec![json!({
        "id":202,"windowId":2,"templateId":11,"taskType":task_type,"status":"waiting"
    })];
    if batch {
        accounts.push(json!({"windowId":1,"templateId":9}));
        tasks.push(json!({
            "id":201,"windowId":1,"templateId":11,"taskType":task_type,"status":"waiting"
        }));
    }
    let detail = Arc::new(FakeBitBrowserDetail {
        cookies: HashMap::from([
            (
                FIRST.into(),
                json!([
                    {"name":"sessionid","value":"group-mode-1","domain":".douyin.com"},
                    {"name":"msToken","value":"m1","domain":".douyin.com"}
                ]),
            ),
            (
                SECOND.into(),
                json!([
                    {"name":"sessionid","value":"group-mode-2","domain":".douyin.com"},
                    {"name":"msToken","value":"m2","domain":".douyin.com"}
                ]),
            ),
        ]),
        release_first: Some(Notify::new()),
        ..FakeBitBrowserDetail::default()
    });
    let fixture = Arc::new(GroupLaunch {
        task_type,
        mode,
        batch,
        accounts: json!(accounts),
        tasks,
        detail: Arc::clone(&detail),
        launches: AtomicUsize::new(0),
        release_feed: tokio::sync::watch::channel(false).0,
        checked_tasks: Mutex::default(),
        matched_windows: Mutex::default(),
    });
    let temp = Temp::new();
    let bit = FakeBitBrowser::with_detail(&temp, Arc::clone(&detail)).await;
    let api = Server::run(
        auth_with_provider(bit.address())
            .route(
                "/api/manager/getGroupList",
                post(|headers: HeaderMap| async move {
                    authorize(&headers);
                    Json(json!({"code":200,"data":[
                        {"id":1,"windows":[{"id":1},{"id":2}]},
                        {"id":2,"windows":[{"id":99}]}
                    ]}))
                }),
            )
            .route(
                "/api/browser/openAccountBrowser",
                post(|headers: HeaderMap, Json(input): Json<Value>| async move {
                    authorize(&headers);
                    let profile = match input["windowId"].as_i64() {
                        Some(1) => FIRST,
                        Some(2) => SECOND,
                        _ => panic!("window outside the selected group: {input}"),
                    };
                    Json(json!({"code":200,"data":{"externalId":profile}}))
                }),
            )
            .route(
                "/api/manager/liveCollectionScope",
                post(
                    |Extension(fixture): Extension<Arc<GroupLaunch>>,
                     headers: HeaderMap,
                     Json(input): Json<Value>| async move {
                        authorize(&headers);
                        assert_eq!(
                            input,
                            json!({"taskType":fixture.task_type,"accounts":fixture.accounts})
                        );
                        Json(json!({"code":200,"data":{"scope":fixture.task_type}}))
                    },
                ),
            )
            .route("/api/manager/startTask", post(launch_task))
            .route("/api/manager/startLiveLotteryBatch", post(launch_task))
            .route(
                "/api/manager/liveLotteryStatus",
                post(
                    |Extension(fixture): Extension<Arc<GroupLaunch>>,
                     headers: HeaderMap,
                     Json(input): Json<Value>| async move {
                        authorize(&headers);
                        let id = input["id"].as_i64().unwrap();
                        let task = fixture.tasks.iter().find(|task| task["id"] == id).unwrap();
                        fixture.checked_tasks.lock().unwrap().insert(id);
                        Json(json!({"code":200,"data":task}))
                    },
                ),
            )
            .route(
                "/api/manager/assignRoom",
                post(
                    |Extension(fixture): Extension<Arc<GroupLaunch>>,
                     headers: HeaderMap,
                     Json(input): Json<Value>| async move {
                        authorize(&headers);
                        let window = input["windowId"].as_i64().unwrap();
                        let task = fixture
                            .tasks
                            .iter()
                            .find(|task| task["windowId"] == window)
                            .unwrap();
                        assert_eq!(
                            input,
                            json!({
                                "windowId":window,"templateId":task["templateId"],"fansClubLottery":true,"redBagSpend":true
                            })
                        );
                        fixture.matched_windows.lock().unwrap().insert(window);
                        Json(json!({"code":200,"data":{
                            "requestId":window.to_string(),"status":"NO_MATCH","closeBrowserWhenNoMatch":true
                        }}))
                    },
                ),
            )
            .route(
                "/api/manager/stopTask",
                post(|| async { Json(json!({"code":200})) }),
            )
            .route(
                "/api/manager/stopLiveLotteryBatch",
                post(|| async { Json(json!({"code":200})) }),
            )
            .layer(Extension(fixture.clone())),
    )
    .await;
    let site = Server::run(
        Router::new()
            .route(
                FEED,
                get(|Extension(fixture): Extension<Arc<GroupLaunch>>| async move {
                    let _ = fixture.release_feed.subscribe().wait_for(|ready| *ready).await;
                    Json(json!({"status_code":0,"data":[{"data":{"id_str":"456","owner":{"web_rid":"177"},
                        "others":{"web_enter_benefit_point_data":{"has_ongoing_lottery":false,"has_ongoing_lucky_money":false}}}}]}))
                }),
            )
            .layer(Extension(fixture.clone())),
    )
    .await;
    let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
    workspace.browsers = Arc::new(temp.pool());
    workspace.tasks.home = Cow::Owned(site.url("/"));
    let workspace = Arc::new(workspace);
    login(&workspace).await;
    if batch {
        assert_eq!(workspace.set_task_concurrency(2.0).await.code, 200);
    }
    let args = vec![fixture.accounts.clone(), json!(task_type), json!([])];
    let launch = call(&workspace, "StartLiveTasksUsingGroupCollection", args);
    tokio::pin!(launch);
    tokio::select! {
        reply = &mut launch => panic!("task started before collection extracted cookies: {reply:?}"),
        result = timeout(Duration::from_secs(12), detail.first_entered.notified()) => result.unwrap(),
    }
    assert_eq!(fixture.launches.load(Ordering::Acquire), 0);
    detail.release_first.as_ref().unwrap().notify_one();
    let reply = timeout(Duration::from_secs(22), &mut launch).await.unwrap();
    assert_eq!(reply.code, 200, "{reply:?}");
    assert_eq!(reply.data, fixture.response());
    assert_eq!(fixture.launches.load(Ordering::Acquire), 1);
    fixture.release_feed.send_replace(true);
    let collection = call(&workspace, "LotteryCollectionStatus", vec![]).await;
    assert_eq!(collection.data["accountSession"], "online");
    assert_eq!(collection.data["sourceCount"], 2);
    assert_eq!(collection.data["scope"], task_type);

    let expected_windows = if batch {
        HashSet::from([1, 2])
    } else {
        HashSet::from([2])
    };
    wait_for(|| *fixture.matched_windows.lock().unwrap() == expected_windows).await;
    let expected_ids = if batch {
        HashSet::from([201, 202])
    } else {
        HashSet::from([202])
    };
    assert_eq!(*fixture.checked_tasks.lock().unwrap(), expected_ids);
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

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn starts_single_lottery_after_group_collection() {
    verify_group_launch("lottery", "liveLottery", false).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn starts_lottery_batch_with_first_selected_template_after_group_collection() {
    verify_group_launch("lottery", "liveLottery", true).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn starts_single_red_bag_after_group_collection() {
    verify_group_launch("redBag", "liveRedBag", false).await;
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn starts_red_bag_batch_with_first_selected_template_after_group_collection() {
    verify_group_launch("redBag", "liveRedBag", true).await;
}
