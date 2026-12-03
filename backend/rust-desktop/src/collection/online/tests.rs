use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Extension, Json, Router,
    http::{HeaderMap, StatusCode, Uri},
    routing::{get, post},
};
use tokio::{sync::Notify, time::timeout};

use crate::browser::tests::{Server, login};

use super::*;

#[test]
fn parses_the_original_online_count_and_room_status_values() {
    let envelope = |status, room, hidden, shown| {
        json!({"status_code":status,"data":{"data":[
            {"status":room,"room_view_stats":{"is_hidden":hidden,"display_value":shown}}
        ]}})
    };
    for (shown, expected) in [
        (json!(128.9), Some(129)),
        (json!("1,234"), Some(1234)),
        (json!("1 .2 万+"), Some(12000)),
        (json!("1.23456万"), Some(12346)),
        (json!("1.2亿"), Some(120_000_000)),
        (json!("3.4W"), Some(34_000)),
        (json!("1.5"), Some(2)),
        (json!(0), Some(0)),
        (json!("1e3"), None),
        (json!(".5"), None),
        (json!("1."), None),
        (json!("-0"), None),
        (json!("1\u{85}2"), None),
        (json!(false), None),
        (json!(i64::MAX), None),
    ] {
        let data = envelope(json!(" 0 "), json!("2"), json!(false), shown);
        assert_eq!(
            sample_count(&serde_json::to_vec(&data).unwrap()),
            expected,
            "{data}"
        );
    }
    for (status, room, hidden, expected) in [
        (json!(false), json!(2), Value::Null, Some(12)),
        (json!(0), json!(2), json!("0"), None),
        (json!(0), json!(2), json!([]), None),
        (json!(0), json!(3), json!(false), None),
        (Value::Null, json!(2), json!(false), None),
    ] {
        let data = envelope(status, room, hidden, json!(12));
        assert_eq!(
            sample_count(&serde_json::to_vec(&data).unwrap()),
            expected,
            "{data}"
        );
    }
    let data = envelope(json!(0), json!(2), json!(false), json!(12));
    for suffix in ["{}", "unexpected"] {
        assert_eq!(sample_count(format!("{data}{suffix}").as_bytes()), None);
    }
}

const TOKEN: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

fn query(uri: Uri) -> std::collections::HashMap<String, String> {
    Url::parse(&format!("http://127.0.0.1{uri}"))
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

fn api() -> Router {
    Router::new().route(
        "/api/user/login",
        post(|| async {
            Json(json!({"code":200,"data":{"userName":"fixture","userId":1,"session":TOKEN}}))
        }),
    )
}

#[tokio::test]
async fn reports_only_current_counts_renews_an_empty_batch_once_and_caches_config() {
    #[derive(Default)]
    struct Calls {
        config: AtomicUsize,
        targets: AtomicUsize,
        registration: AtomicUsize,
        reports: AtomicUsize,
    }
    let calls = Arc::new(Calls::default());
    let server = Server::run(api()
        .route(CONFIG, post(|header: HeaderMap, Extension(calls): Extension<Arc<Calls>>| async move {
            assert_eq!(header["authorization"], format!("Bearer {TOKEN}"));
            let enabled = calls.config.fetch_add(1, Ordering::Relaxed) == 0;
            Json(json!({"code":200,"data":{"onlineRefresh":{"enabled":enabled,"concurrency":" 4.9 "}}}))
        }))
        .route(TARGETS, post(|Extension(calls): Extension<Arc<Calls>>| async move {
            calls.targets.fetch_add(1, Ordering::Relaxed);
            Json(json!({"code":200,"data":{"webRids":["first","hidden","last"]}}))
        }))
        .route(REPORT, post(|Extension(calls): Extension<Arc<Calls>>, Json(input): Json<Value>| async move {
            calls.reports.fetch_add(1, Ordering::Relaxed);
            assert_eq!(input, json!({"items":[{"webRid":"first","onlineTotal":129},{"webRid":"last","onlineTotal":0}]}));
            Json(json!({"code":200}))
        }))
        .route("/fixture/register", post(|head: HeaderMap, Extension(calls): Extension<Arc<Calls>>, Json(body): Json<Value>| async move {
            assert!(!head.contains_key("authorization"));
            assert_eq!(body["union"], true);
            let cookie = if calls.registration.fetch_add(1, Ordering::Relaxed) == 0 { "first-fixture" } else { "fresh-fixture" };
            ([("set-cookie",format!("ttwid={cookie}; Path=/"))], "registered")
        }))
        .route("/fixture/room", get(|head: HeaderMap, uri: Uri| async move {
            let query = query(uri);
            assert!(!head.contains_key("authorization"));
            assert_eq!(head["referer"], LIVE_HOME);
            assert_eq!(query["aid"], "6383");
            if head["cookie"] == "ttwid=first-fixture" {
                return (StatusCode::OK, Json(Value::Null));
            }
            let room = &query["web_rid"];
            let shown = if room == "first" { json!(128.9) } else { json!(0) };
            (StatusCode::OK, Json(json!({"status_code":0,"data":{"data":[{
                "status":2,"room_view_stats":{"is_hidden":room=="hidden","display_value":shown}
            }]}})))
        }))
        .layer(Extension(calls.clone()))
    ).await;
    let workspace = Workspace::connect(server.0, String::new()).unwrap();
    login(&workspace).await;
    let source = Source {
        client: &CLIENT,
        register: &server.url("/fixture/register"),
        room: &server.url("/fixture/room"),
    };
    let generation = workspace.session_generation().unwrap();
    let mut refresh = Refresh::default();
    refresh.tick(&workspace, generation, &source).await;
    assert_eq!(calls.registration.load(Ordering::Relaxed), 2);
    assert_eq!(calls.reports.load(Ordering::Relaxed), 1);
    assert_eq!(refresh.concurrency, 4);
    refresh.tick(&workspace, generation, &source).await;
    assert_eq!(calls.registration.load(Ordering::Relaxed), 2);
    assert_eq!(calls.config.load(Ordering::Relaxed), 1);
    assert_eq!(calls.reports.load(Ordering::Relaxed), 2);
    refresh.last_config = Some(Instant::now() - CONFIG_TTL);
    refresh.tick(&workspace, generation, &source).await;
    assert_eq!(calls.config.load(Ordering::Relaxed), 2);
    assert_eq!(calls.targets.load(Ordering::Relaxed), 2);
    assert_eq!(calls.reports.load(Ordering::Relaxed), 2);
}

#[tokio::test]
async fn a_late_room_does_not_block_free_slots_or_reorder_the_report() {
    #[derive(Default)]
    struct Progress {
        entered: Notify,
        release: Notify,
    }
    let progress = Arc::new(Progress::default());
    let server = Server::run(Router::new().route("/fixture/room", get(|
        Extension(progress): Extension<Arc<Progress>>,
        uri: Uri,
    | async move {
        let query = query(uri);
        let shown = match query["web_rid"].as_str() {
            "slow" => { progress.release.notified().await; 1 },
            "next" => 2,
            "last" => { progress.entered.notify_one(); 3 },
            _ => unreachable!(),
        };
        Json(json!({"status_code":0,"data":{"data":[{"status":2,"room_view_stats":{"display_value":shown}}]}}))
    })).layer(Extension(progress.clone()))).await;
    let source = Source {
        client: &CLIENT,
        register: "",
        room: &server.url("/fixture/room"),
    };
    let targets = [
        Some("slow".to_owned()),
        Some("next".to_owned()),
        Some("last".to_owned()),
    ];
    let release = async {
        timeout(Duration::from_secs(2), progress.entered.notified())
            .await
            .unwrap();
        progress.release.notify_one();
    };
    let (samples, ()) = tokio::join!(source.fetch(&targets, "fixture", 2), release);
    assert_eq!(
        samples
            .iter()
            .map(|item| item.online_total)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
}

#[tokio::test]
async fn scheduler_waits_for_the_first_tick_and_cancels_an_in_flight_lookup() {
    let queries = Arc::new(AtomicUsize::new(0));
    let entered = Arc::new(Notify::new());
    let server = Server::run(api().route(
        CONFIG,
        post({
            let queries = queries.clone();
            let entered = entered.clone();
            move || {
                let queries = queries.clone();
                let entered = entered.clone();
                async move {
                    queries.fetch_add(1, Ordering::Relaxed);
                    entered.notify_one();
                    std::future::pending::<Json<Value>>().await
                }
            }
        }),
    ))
    .await;
    let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let (signal, stop) = watch::channel(false);
    tokio::time::pause();
    let updater = tokio::spawn(async move {
        let source = Source {
            client: &CLIENT,
            register: "",
            room: "",
        };
        run_with(&workspace, generation, &Mutex::default(), stop, &source).await;
    });
    tokio::task::yield_now().await;
    tokio::time::advance(PERIOD - Duration::from_secs(1)).await;
    assert_eq!(queries.load(Ordering::Relaxed), 0);
    tokio::time::advance(Duration::from_secs(1)).await;
    tokio::time::resume();
    timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();
    assert_eq!(queries.load(Ordering::Relaxed), 1);
    signal.send_replace(true);
    timeout(Duration::from_secs(2), updater)
        .await
        .unwrap()
        .unwrap();
}
