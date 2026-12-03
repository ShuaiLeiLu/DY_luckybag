use super::*;

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn observation_rejects_stale_owners_deduplicates_and_preserves_join_history() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("observe001", 'D').await;
    let (_, other) = f.seed_session("observe002", 'E').await;
    let at = Utc::now().timestamp_micros();
    let progress =
        json!({"activeMs":5,"joined":1,"roundStarted":"2026-11-01T00:00:00Z","lastResult":"won"});
    let id:i64=sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,activity_id,joined_at,progress)
         values($1,45,1,'joined','ongoing',now(),$2) returning id",
    ).bind(owner).bind(progress).fetch_one(f.db()).await.unwrap();
    sqlx::query(
        "insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,status,web_rid,updated_at,joined_at)
         values($1,$2,45,'previous','won','room',now(),now()),($1,$2,45,'ongoing','joined','room',now(),now())",
    ).bind(id).bind(owner).execute(f.db()).await.unwrap();
    let route = "manager/liveAccountObserved";
    f.post(
        route,
        &token,
        json!({"id":id,"observedAt":at+600_000_000,"status":"offline"}),
        400,
    )
    .await;
    f.post(
        route,
        &other,
        json!({"id":id,"observedAt":at,"status":"offline"}),
        409,
    )
    .await;
    f.post(
        "diagnostics/set",
        &token,
        json!({"value":{"offlineAction":"ignore","tagOnOffline":false}}),
        200,
    )
    .await;
    let observe = |time, offline| json!({"id":id,"observedAt":time,"status":if offline{"offline"}else{"online"},"includeStopAction":true});
    assert_eq!(
        f.post(route, &token, observe(at, true), 200).await,
        json!({"firstOffline":true})
    );
    assert_eq!(
        f.post(route, &token, observe(at, true), 200).await,
        json!({"firstOffline":true})
    );
    assert_eq!(
        f.post(route, &token, observe(at + 15, true), 200).await,
        json!({"firstOffline":false})
    );
    assert_eq!(
        f.post(route, &token, observe(at + 5, false), 200).await,
        json!({"firstOffline":false})
    );
    assert!(
        f.post(
            "database/jsondb/get",
            &token,
            json!({"key":"exceptionTags"}),
            200
        )
        .await
        .is_null()
    );
    assert_eq!(
        f.post(route, &token, observe(at + 20, false), 200).await,
        json!({"firstOffline":false})
    );
    f.post(
        "diagnostics/set",
        &token,
        json!({"value":{"offlineAction":"stop"}}),
        200,
    )
    .await;
    assert_eq!(
        f.post(route, &token, observe(at + 21, true), 200).await,
        json!({"firstOffline":true,"stopAction":"stop"})
    );
    assert_eq!(
        f.post(route, &token, observe(at + 21, true), 200).await,
        json!({"firstOffline":true,"stopAction":"stop"})
    );
    f.post(route, &token, observe(at + 22, false), 409).await;
    let task = f
        .post("manager/liveLotteryStatus", &token, json!({"id":id}), 200)
        .await;
    assert_eq!(task["status"], "failed");
    assert_eq!(task["offlineStopAction"], "stop");
    assert_eq!(task["progress"]["lastResult"], "unconfirmed");
    assert!(task.get("activityId").is_none());
    let attempts=sqlx::query_as::<_,(String,bool)>(
        "select status,joined_at is not null from live_lottery_attempts where task_id=$1 order by activity_id",
    ).bind(id).fetch_all(f.db()).await.unwrap();
    assert_eq!(
        attempts,
        vec![("unconfirmed".into(), true), ("won".into(), true)]
    );
    let tags = f
        .post(
            "database/jsondb/get",
            &token,
            json!({"key":"exceptionTags"}),
            200,
        )
        .await;
    assert_eq!(tags["45"], json!(["offline"]));

    let automatic:i64=sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status) values($1,46,1,'waiting') returning id",
    ).bind(owner).fetch_one(f.db()).await.unwrap();
    f.post("diagnostics/set", &token, json!({"value":{}}), 200)
        .await;
    assert_eq!(
        f.post(
            route,
            &token,
            json!({"id":automatic,"observedAt":at+30,"status":"offline"}),
            200
        )
        .await,
        true
    );
    let task = f
        .post(
            "manager/liveLotteryStatus",
            &token,
            json!({"id":automatic}),
            200,
        )
        .await;
    assert_eq!(task["offlineStopAction"], "stop-close");
    f.database.finish().await;
}
