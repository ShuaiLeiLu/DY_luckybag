use std::{
    sync::atomic::{AtomicI64, AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{extract::Path, response::Html, routing::get};

use super::*;

const PROFILE: &str = "/aweme/v1/web/user/profile/self/";
const ACCOUNT: &str = "/webcast/user/me/";
const SIGNED_IN: usize = 0;
const SIGNED_OUT: usize = 1;
const RECOVERED: usize = 2;

#[derive(Default)]
struct AccountFixture {
    state: AtomicUsize,
    requests: AtomicUsize,
    assignments: AtomicUsize,
    reports: Mutex<Vec<Value>>,
    sounds: AtomicUsize,
    failed_at: AtomicI64,
}

fn now_micros() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_micros() as i64
}

async fn site(fixture: Arc<AccountFixture>) -> Server {
    let room = get(|| async {
        Html(format!(
            r#"<meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'unsafe-inline'; frame-src 'none'">
               <main>本机账号状态测试页面</main>
               <script>
               async function checkAccount() {{
                 const profile = await fetch('{PROFILE}', {{ cache: 'no-store' }}).then(response => response.json());
                 if (profile.fixtureNavigate && location.pathname === '/177') {{
                   location.assign('/178');
                   return;
                 }}
                 await fetch('{ACCOUNT}', {{ cache: 'no-store' }});
                 setTimeout(checkAccount, 120);
               }}
               window.addEventListener('load', checkAccount);
               </script>"#
        ))
    });
    Server::run(
        Router::new()
            .route("/177", room.clone())
            .route("/178", room)
            .route(
                PROFILE,
                get({
                    let fixture = fixture.clone();
                    move || {
                        let fixture = fixture.clone();
                        async move {
                            let state = fixture.state.load(Ordering::Relaxed);
                            fixture.requests.fetch_add(1, Ordering::Relaxed);
                            Json(match state {
                                SIGNED_IN => json!({"status_code":0,"user":{}}),
                                SIGNED_OUT => json!({"status_code":8,"user":null}),
                                RECOVERED => json!({"fixtureNavigate":true}),
                                _ => unreachable!(),
                            })
                        }
                    }
                }),
            )
            .route(
                ACCOUNT,
                get(move || {
                    let state = fixture.state.load(Ordering::Relaxed);
                    async move {
                        Json(if state == RECOVERED {
                            json!({"status_code":0,"data":{"is_anonymous":false,"id_str":"1"}})
                        } else {
                            json!({"status_code":0,"data":{"is_anonymous":true,"id_str":"0"}})
                        })
                    }
                }),
            ),
    )
    .await
}

impl AccountFixture {
    fn observe(&self, action: &str, started: i64, body: Value) -> Result<Value, StatusCode> {
        assert_eq!(body["id"], 201);
        assert_eq!(body["includeStopAction"], true);
        let status = body["status"].as_str().unwrap();
        assert!(matches!(status, "online" | "offline"));
        let time = body["observedAt"].as_i64().unwrap();
        assert!((started..=now_micros() + 1_000_000).contains(&time));
        let offline = status == "offline";
        let mut reports = self.reports.lock().unwrap();
        if offline && action == "ignore" && reports.len() == 1 {
            match self
                .failed_at
                .compare_exchange(0, time, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return Err(StatusCode::SERVICE_UNAVAILABLE),
                Err(previous) => assert_eq!(time, previous),
            }
        }
        let mut data = json!({"firstOffline":offline});
        if offline && action != "ignore" {
            data["stopAction"] = json!(action);
        }
        reports.push(body);
        Ok(data)
    }
}

async fn api(
    fixture: Arc<AccountFixture>,
    action: &'static str,
    started: i64,
    provider: std::net::SocketAddrV4,
) -> Server {
    Server::run(auth().route(
        "/api/{*path}",
        post(move |Path(path): Path<String>, headers: HeaderMap, Json(body): Json<Value>| {
            authorize(&headers);
            let result = match path.as_str() {
                "browser/openAccountBrowser" => {
                    assert_eq!(body["windowId"], 1);
                    Ok(json!({"externalId":FIRST}))
                }
                "database/jsondb/get" => Ok(json!({
                    "host": provider.ip().to_string(),
                    "port": provider.port().to_string(),
                    "token": "provider-test-token"
                })),
                "manager/startLiveLotteryBatch" => Ok(json!({"tasks":[accounts()[0].clone()]})),
                "manager/liveLotteryStatus" => {
                    assert_eq!(body["id"], 201);
                    Ok(running(201))
                }
                "manager/liveLotteryRunStatus" => Ok(running(201)),
                "manager/assignRoom" => {
                    let first = fixture.assignments.fetch_add(1, Ordering::Relaxed) == 0;
                    Ok(if first {
                        json!({"requestId":"1","status":"STRICT_MATCH","assignmentKey":"fixture-assignment",
                               "room":{"webRid":"177","roomId":"456","lotteryId":"1",
                               "endTime":now_micros() / 1_000_000 + 300,"type":3}})
                    } else {
                        json!({"requestId":"1","status":"NO_MATCH"})
                    })
                }
                "manager/liveLotteryUpdate" => {
                    assert_eq!(body["status"], "assigned");
                    Ok(running(201))
                }
                "manager/liveAccountObserved" => fixture.observe(action, started, body),
                "notifications/sounds/get" => {
                    fixture.sounds.fetch_add(1, Ordering::Relaxed);
                    Ok(json!({"playErrorSound":false}))
                }
                "manager/stopTask" => Ok(Value::Null),
                "diagnostics/get" => Ok(json!({})),
                other => panic!("unexpected request in offline fixture: {other}"),
            };
            async move {
                let (status, data) = result.map_or_else(
                    |code| (code, Value::Null),
                    |value| (StatusCode::OK, value),
                );
                (status, Json(json!({"code":status.as_u16(),"data":data})))
            }
        }),
    ))
    .await
}

#[tokio::test]
#[ignore = "requires the Playwright runtime and Chromium fixture"]
async fn chromium_observes_account_changes_and_applies_each_original_offline_action() {
    for (action, remaining_pages) in [("ignore", 0), ("stop", 1), ("stop-close", 0)] {
        let fixture = Arc::new(AccountFixture::default());
        let temp = Temp::new();
        let bit = FakeBitBrowser::start(&temp).await;
        let api = api(fixture.clone(), action, now_micros(), bit.address()).await;
        let site = site(fixture.clone()).await;
        let mut workspace = Workspace::connect(api.0, String::new()).unwrap();
        workspace.tasks.home = Cow::Owned(site.url("/"));
        workspace.browsers = Arc::new(temp.pool());
        let workspace = Arc::new(workspace);
        login(&workspace).await;

        let started = call(
            &workspace,
            "StartBoundLiveTasks",
            vec![json!([{"windowId":1,"templateId":9}])],
        )
        .await;
        assert_eq!(started.code, 200, "{started:?}");
        wait_for(|| !fixture.reports.lock().unwrap().is_empty()).await;
        assert_eq!(fixture.reports.lock().unwrap()[0]["status"], "online");
        assert_eq!(fixture.sounds.load(Ordering::Relaxed), 0);
        assert_eq!(page_count(&workspace, FIRST).await, 1);
        assert_eq!(
            workspace.run_status().await.data["accountSession"],
            "online"
        );

        fixture.state.store(SIGNED_OUT, Ordering::Relaxed);
        wait_for(|| fixture.sounds.load(Ordering::Relaxed) >= 1).await;
        assert_eq!(fixture.reports.lock().unwrap()[1]["status"], "offline");

        if action == "ignore" {
            let later_count = fixture.requests.load(Ordering::Relaxed) + 3;
            wait_for(|| fixture.requests.load(Ordering::Relaxed) >= later_count).await;
            assert_eq!(fixture.reports.lock().unwrap().len(), 2);
            assert_eq!(fixture.sounds.load(Ordering::Relaxed), 1);
            assert_eq!(workspace.tasks.state.lock().unwrap().work.len(), 1);
            assert_eq!(page_count(&workspace, FIRST).await, 1);
            assert_eq!(
                workspace.run_status().await.data["accountSession"],
                "offline"
            );

            fixture.state.store(RECOVERED, Ordering::Relaxed);
            wait_for(|| fixture.reports.lock().unwrap().len() >= 3).await;
            wait_for(|| fixture.assignments.load(Ordering::Relaxed) >= 2).await;
            assert_eq!(
                workspace.run_status().await.data["accountSession"],
                "online"
            );
            fixture.state.store(SIGNED_OUT, Ordering::Relaxed);
            wait_for(|| fixture.sounds.load(Ordering::Relaxed) >= 2).await;
            assert_eq!(
                call(&workspace, "StopAllLiveLotteryTasks", vec![])
                    .await
                    .code,
                200
            );
        }

        wait_for(|| workspace.tasks.state.lock().unwrap().work.is_empty()).await;
        assert_eq!(
            page_count(&workspace, FIRST).await,
            remaining_pages,
            "{action}"
        );
        assert!(
            workspace
                .run_status()
                .await
                .data
                .get("accountSession")
                .is_none()
        );
        {
            let reports = fixture.reports.lock().unwrap();
            let observed: Vec<_> = reports
                .iter()
                .map(|report| report["status"].as_str().unwrap())
                .collect();
            assert_eq!(
                observed,
                if action == "ignore" {
                    &["online", "offline", "online", "offline"][..]
                } else {
                    &["online", "offline"][..]
                }
            );
            assert!(reports.windows(2).all(|pair| {
                pair[0]["observedAt"].as_i64().unwrap() < pair[1]["observedAt"].as_i64().unwrap()
            }));
        }
        assert_eq!(
            fixture.sounds.load(Ordering::Relaxed),
            if action == "ignore" { 2 } else { 1 }
        );
        workspace.close_browsers().await;
    }
}
