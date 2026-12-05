use std::sync::atomic::{AtomicUsize, Ordering};

use axum::{
    Json, Router,
    body::Bytes,
    http::{HeaderMap, StatusCode},
    routing::post,
};
use serde_json::{Value, json};
use tokio::time::timeout;

use super::*;
use crate::{
    browser::tests::Server,
    collection::details::{Lottery, RedBag},
};

const TOKEN: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

fn lottery(id: &str, web_rid: &str, room_id: &str, end_time: i64) -> Lottery {
    Lottery {
        id: id.to_owned(),
        web_rid: web_rid.to_owned(),
        room_id: room_id.to_owned(),
        end_time,
        lucky_count: 1,
        online_total: None,
        kind: 3,
        join_total: None,
        prize_count: Some(1),
        average: None,
        lottery_name: "测试福袋".into(),
        prize_type: 1,
        start_time: None,
        conditions: String::new(),
    }
}

fn red_bag(id: &str, web_rid: &str, room_id: &str, end_time: i64) -> RedBag {
    RedBag {
        id: id.to_owned(),
        web_rid: web_rid.to_owned(),
        room_id: room_id.to_owned(),
        start_time: None,
        end_time,
        kind: 1,
        sub_type: "common_diamond".into(),
        online_total: None,
        prize_count: 2,
        copies_count: Some(1),
        average_diamond: Some(2.0),
    }
}

fn batch(queue: &UploadQueue, minimum: i64) -> (Counts, Value) {
    match queue.pending.lock().unwrap().prepare(minimum) {
        Batch::Upload(counts, payload) => {
            assert!(payload.len() <= MAX_REQUEST_BYTES);
            (counts, serde_json::from_slice(&payload).unwrap())
        }
        _ => panic!("expected an uploadable prefix"),
    }
}

fn end() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        + 120
}

async fn login(workspace: &Workspace) -> u64 {
    assert_eq!(workspace.request("login", &json!({})).await.code, 200);
    workspace.session_generation().unwrap()
}

fn sessions() -> Router {
    Router::new()
        .route("/api/user/login", post(|| async {
            Json(json!({"code":200,"data":{"userId":1,"userName":"test001","expireTime":0,"session":TOKEN}}))
        }))
        .route("/api/user/logout", post(|| async { Json(json!({"code":200})) }))
}

#[test]
fn expiry_and_acknowledgement_keep_the_first_record_per_kind() {
    let queue = UploadQueue::default();
    queue.add(Activities {
        lotteries: vec![
            lottery("901", "177", "456", 100),
            lottery("999", "178", "457", 99),
        ],
        red_bags: Vec::new(),
    });
    let (in_flight, before) = batch(&queue, 100);
    assert_eq!(before["lotteryList"][0]["webRid"], "177");
    assert_eq!(
        in_flight,
        Counts {
            lotteries: 1,
            red_bags: 0
        }
    );

    queue.add(Activities {
        lotteries: vec![
            lottery("901", "199", "999", 160),
            lottery("999", "178", "457", 160),
        ],
        red_bags: vec![red_bag("901", "199", "999", 160)],
    });
    let (_, after) = batch(&queue, 100);
    assert_eq!(after["lotteryList"][0]["webRid"], "177");
    assert_eq!(after["redBagList"][0]["redBagId"], "901");
    assert_eq!(
        queue.pending.lock().unwrap().remove_prefix(in_flight),
        (1, 0)
    );
    let (_, remaining) = batch(&queue, 100);
    assert_eq!(remaining["lotteryList"][0]["lotteryId"], "999");
    assert_eq!(remaining["redBagList"][0]["redBagId"], "901");
}

#[test]
fn encoded_limits_and_equal_count_splits_match_the_original_queue() {
    let queue = UploadQueue::default();
    let mut huge = lottery("901", "177", "456", 170);
    huge.conditions = "<".repeat(180_000);
    queue.add(Activities {
        lotteries: vec![huge, lottery("902", "177", "456", 170)],
        red_bags: vec![red_bag("901", "178", "457", 170)],
    });
    let (counts, first) = batch(&queue, 100);
    assert!(first.get("lotteryList").is_none());
    assert_eq!(first["redBagList"][0]["redBagId"], "901");
    queue.pending.lock().unwrap().remove_prefix(counts);
    let Batch::Oversized(counts) = queue.pending.lock().unwrap().prepare(100) else {
        panic!("expected Go JSON escaping to put the first lottery over the limit");
    };
    assert_eq!(
        counts,
        Counts {
            lotteries: 1,
            red_bags: 0
        }
    );
    queue.pending.lock().unwrap().remove_prefix(counts);
    let (counts, last) = batch(&queue, 100);
    assert_eq!(last["lotteryList"][0]["lotteryId"], "902");
    queue.pending.lock().unwrap().remove_prefix(counts);
    assert!(matches!(
        queue.pending.lock().unwrap().prepare(100),
        Batch::Empty
    ));
}

#[test]
fn one_mebibyte_is_included_in_the_local_request_limit() {
    let mut record = lottery("901", "177", "456", 170);
    let base = encode(&record).unwrap().len() + LOTTERY_FIELD.len() + 3;
    record
        .lottery_name
        .push_str(&"x".repeat(MAX_REQUEST_BYTES - base));
    let queue = UploadQueue::default();
    queue.add(Activities {
        lotteries: vec![record.clone()],
        red_bags: Vec::new(),
    });
    let Batch::Upload(counts, payload) = queue.pending.lock().unwrap().prepare(100) else {
        panic!("a request at the limit must be accepted");
    };
    assert_eq!(payload.len(), MAX_REQUEST_BYTES);
    queue.pending.lock().unwrap().remove_prefix(counts);

    record.lottery_name.push('x');
    queue.add(Activities {
        lotteries: vec![record],
        red_bags: Vec::new(),
    });
    assert!(matches!(
        queue.pending.lock().unwrap().prepare(100),
        Batch::Oversized(_)
    ));
}

#[tokio::test]
async fn transient_failure_retries_and_acknowledges_distinct_rooms_once() {
    let requests = Arc::new(Mutex::new(Vec::<Bytes>::new()));
    let app = sessions().route(
        PATH,
        post({
            let requests = Arc::clone(&requests);
            move |headers: HeaderMap, body: Bytes| {
                let requests = Arc::clone(&requests);
                async move {
                    assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
                    assert_eq!(headers["content-type"], "application/json");
                    let mut requests = requests.lock().unwrap();
                    requests.push(body);
                    if requests.len() == 1 {
                        (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"code":503})))
                    } else {
                        (StatusCode::OK, Json(json!({"code":200})))
                    }
                }
            }
        }),
    );
    let server = Server::run(app).await;
    let workspace = Workspace::connect(server.0, String::new()).unwrap();
    let generation = login(&workspace).await;
    let queue = UploadQueue::default();
    let expires = end();
    queue.add(Activities {
        lotteries: vec![
            lottery("901", "177", "456", expires),
            lottery("902", "177", "457", expires),
            lottery("903", "", "458", expires),
        ],
        red_bags: vec![
            red_bag("901", "", "457", expires),
            red_bag("902", "457", "458", expires),
            red_bag("903", "", "", expires),
        ],
    });
    let (fire, mut stop) = watch::channel(false);
    let mut progress = Vec::new();
    timeout(
        Duration::from_secs(3),
        upload(
            &workspace,
            generation,
            &queue,
            &mut stop,
            |checked, lottery_rooms, bag_rooms| {
                progress.push((checked, lottery_rooms, bag_rooms));
                fire.send_replace(true);
            },
            Duration::from_millis(1),
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(progress, [(0, 2, 1)]);
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0], requests[1]);
    let payload = std::str::from_utf8(&requests[0]).unwrap();
    assert!(payload.contains("\"averageDiamond\":2,") || payload.contains("\"averageDiamond\":2}"));
    assert!(!payload.contains("\"averageDiamond\":2.0"));
    assert!(matches!(
        queue.pending.lock().unwrap().prepare(0),
        Batch::Empty
    ));
}

#[tokio::test]
async fn a_terminal_rejection_keeps_pending_records_and_returns_the_original_message() {
    let server = Server::run(sessions().route(
        PATH,
        post(|| async {
            (
                StatusCode::BAD_REQUEST,
                Json(json!({"code":400,"message":"拒绝本次提交"})),
            )
        }),
    ))
    .await;
    let workspace = Workspace::connect(server.0, String::new()).unwrap();
    let generation = login(&workspace).await;
    let queue = UploadQueue::default();
    queue.add(Activities {
        lotteries: vec![lottery("901", "177", "456", end())],
        red_bags: Vec::new(),
    });
    let (_fire, mut stop) = watch::channel(false);
    let result = timeout(
        Duration::from_secs(3),
        run(&workspace, generation, &queue, &mut stop, |_, _, _| {
            panic!("rejected upload was acknowledged");
        }),
    )
    .await
    .unwrap();
    assert_eq!(result, Err("拒绝本次提交".into()));
    assert_eq!(
        batch(&queue, 0).0,
        Counts {
            lotteries: 1,
            red_bags: 0
        }
    );
}

#[tokio::test]
async fn stop_and_session_replacement_prevent_late_acknowledgement() {
    for replace_session in [false, true] {
        let arrived = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let server = Server::run(sessions().route(
            PATH,
            post({
                let arrived = Arc::clone(&arrived);
                let release = Arc::clone(&release);
                move || {
                    let arrived = Arc::clone(&arrived);
                    let release = Arc::clone(&release);
                    async move {
                        arrived.notify_one();
                        release.notified().await;
                        Json(json!({"code":200}))
                    }
                }
            }),
        ))
        .await;
        let workspace = Arc::new(Workspace::connect(server.0, String::new()).unwrap());
        let generation = login(&workspace).await;
        let queue = Arc::new(UploadQueue::default());
        queue.add(Activities {
            lotteries: vec![lottery("901", "177", "456", end())],
            red_bags: Vec::new(),
        });
        let (fire, mut stop) = watch::channel(false);
        let progress = Arc::new(AtomicUsize::new(0));
        let worker = tokio::spawn({
            let workspace = Arc::clone(&workspace);
            let queue = Arc::clone(&queue);
            let progress = Arc::clone(&progress);
            async move {
                run(&workspace, generation, &queue, &mut stop, |_, _, _| {
                    progress.fetch_add(1, Ordering::Relaxed);
                })
                .await
            }
        });
        timeout(Duration::from_secs(3), arrived.notified())
            .await
            .unwrap();
        if replace_session {
            assert_eq!(workspace.logout().await.code, 200);
            assert_ne!(login(&workspace).await, generation);
        } else {
            fire.send_replace(true);
        }
        release.notify_one();
        timeout(Duration::from_secs(3), worker)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(progress.load(Ordering::Relaxed), 0);
        assert_eq!(
            batch(&queue, 0).0,
            Counts {
                lotteries: 1,
                red_bags: 0
            }
        );
    }
}
