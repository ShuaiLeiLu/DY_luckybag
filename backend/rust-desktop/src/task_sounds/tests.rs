use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Json, Router, http::HeaderMap, routing::post};
use tokio::sync::Notify;

use super::*;
use crate::browser::tests::{Server, login};

#[test]
fn reads_the_original_win_and_error_toggles_without_coercing_values() {
    let win = Reply::data(json!({"playWinSound":true,"playErrorSound":false}));
    assert!(enabled(&win, Sound::Win));
    assert!(!enabled(&win, Sound::Error));

    let error = Reply::data(json!({"playWinSound":null,"playErrorSound":true}));
    assert!(!enabled(&error, Sound::Win));
    assert!(enabled(&error, Sound::Error));

    for data in [
        json!(null),
        json!(["playWinSound"]),
        json!({}),
        json!({"playWinSound":"true"}),
        json!({"playWinSound":true,"playErrorSound":1}),
    ] {
        assert!(!enabled(&Reply::data(data), Sound::Win));
    }
    assert!(!enabled(&Reply { code: 500, ..win }, Sound::Win));
}

#[tokio::test]
async fn checks_settings_with_the_task_session_and_ignores_a_reply_after_logout() {
    const TOKEN: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    let pending = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let requests = Arc::new(AtomicUsize::new(0));
    let server = Server::run(
        Router::new()
            .route("/api/user/login", post(|| async {
                Json(json!({"code":200,"data":{
                    "userId":1,"userName":"user01","session":TOKEN,"expireTime":5
                }}))
            }))
            .route("/api/user/logout", post(|| async { Json(json!({"code":200})) }))
            .route(SETTINGS_PATH, post({
                let (pending, release, requests) = (pending.clone(), release.clone(), requests.clone());
                move |headers: HeaderMap, Json(body): Json<Value>| {
                    assert_eq!(headers["authorization"], format!("Bearer {TOKEN}"));
                    assert_eq!(body, json!({}));
                    let delayed = requests.fetch_add(1, Ordering::Relaxed) == 1;
                    let (pending, release) = (pending.clone(), release.clone());
                    async move {
                        if delayed {
                            pending.notify_one();
                            release.notified().await;
                        }
                        Json(json!({"code":200,"data":{"playWinSound":true,"playErrorSound":false}}))
                    }
                }
            })),
    ).await;
    let workspace = Workspace::connect(server.0, String::new()).unwrap();
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    assert!(enabled_for_session(&workspace, generation, Sound::Win).await);

    let (would_play, ()) = tokio::join!(
        enabled_for_session(&workspace, generation, Sound::Win),
        async {
            tokio::time::timeout(Duration::from_secs(2), pending.notified())
                .await
                .unwrap();
            assert_eq!(workspace.logout().await.code, 200);
            release.notify_one();
        }
    );
    assert!(!would_play);
    notify(&workspace, generation, Sound::Error).await;
    assert_eq!(requests.load(Ordering::Relaxed), 2);
}
