use chrono::TimeDelta;

use super::*;

const UPDATE: &str = "manager/liveLotteryUpdate";
const SYNC: &str = "manager/syncLiveTemplate";

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn a_new_temporary_round_preserves_both_kinds_of_previous_totals() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("rest_carry", 'n').await;
    let config = json!({"taskType":{"value":"lottery"},"lotteryBagScope":"freeOnly",
        "cycleCount":{"enabled":true,"value":3},"cycleRestType":{"value":3},
        "cycleParticipationCount":{"enabled":true,"free":1},
        "cycleParticipationCountRest":{"enabled":true,"value":1}});
    let lottery = json!({"joined":3,"wins":2,"activeMs":31});
    let red_bag = json!({"joined":7,"wins":5,"activeMs":81});
    for (index, (kind, prior_other, expected_current, expected_other)) in [
        ("lottery", Some(&red_bag), Some(&lottery), Some(&red_bag)),
        ("redBag", Some(&red_bag), Some(&red_bag), Some(&lottery)),
        ("redBag", None, None, Some(&lottery)),
        ("lottery", None, Some(&lottery), None),
    ]
    .into_iter()
    .enumerate()
    {
        let mut last_fill = json!({"taskType":"lottery","current":lottery});
        if let Some(other) = prior_other {
            last_fill["otherKind"] = other.clone();
        }
        let id: i64 = sqlx::query_scalar(
            "insert into live_lottery_tasks(user_id,window_id,template_id,status,config,progress,rest_template)
             values ($1,$2,1,'waiting',$3,$4,$5) returning id",
        )
        .bind(owner)
        .bind(index as i64 + 1)
        .bind(&config)
        .bind(json!({"roundJoined":1,"lastFill":last_fill}))
        .bind(json!({"id":80,"name":"临时模板","config":{"taskType":{"value":kind},"lotteryBagScope":"freeOnly"}}))
        .fetch_one(f.db())
        .await
        .unwrap();
        let response = f
            .post(UPDATE, &token, json!({"id":id,"status":"next"}), 200)
            .await;
        let progress = &response["progress"];
        let fill = &progress["fill"];
        assert_eq!(progress["rounds"], 1);
        assert!(progress.get("lastFill").is_none());
        assert_eq!(fill["taskType"], kind);
        assert_eq!(fill.get("otherKind"), expected_other);
        for field in ["joined", "wins", "activeMs"] {
            assert_eq!(
                fill[field].as_i64().unwrap_or_default(),
                expected_current
                    .and_then(|value| value[field].as_i64())
                    .unwrap_or_default()
            );
        }
        let stored: Value =
            sqlx::query_scalar("select progress->'fill' from live_lottery_tasks where id=$1")
                .bind(id)
                .fetch_one(f.db())
                .await
                .unwrap();
        assert_eq!(&stored, fill);
    }
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn rest_snapshot_errors_roll_back_and_expired_changes_ignore_an_empty_object() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("rest_config", 'o').await;
    let ids: Vec<i64> = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,config,progress,active_rest_template,
                pending_template_sync,activity_id,end_time,updated_at)
         values
          ($1,1,1,'joined','{\"taskType\":{\"value\":\"lottery\"}}',
                 jsonb_build_object('rounds',1,'resumeAt',now()+interval '30 minutes',
                                    'fill',jsonb_build_object('taskType','lottery')),
                 '{\"id\":80,\"name\":\"legacy\",\"config\":[]}',null,'synthetic',
                 extract(epoch from now())::bigint-5,'2026-12-01T00:00:00Z'),
          ($1,2,1,'waiting','{\"taskType\":{\"value\":\"lottery\"},\"lotteryBagScope\":\"freeOnly\"}',
                 '{\"rounds\":1}',null,'[{\"restCycle\":2,\"template\":{\"id\":81,\"name\":\"legacy\",\"config\":{}}}]',
                 null,null,'2026-12-01T00:00:00Z'),
          ($1,3,1,'waiting','{\"taskType\":{\"value\":\"lottery\"}}','{\"rounds\":1}',null,
                 '[{\"restCycle\":2,\"template\":{\"id\":81,\"name\":\"legacy\",\"config\":[]}}]',
                 null,null,'2026-12-01T00:00:00Z')
         returning id",
    )
    .bind(owner)
    .fetch_all(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,web_rid,status,updated_at)
         values($1,$2,1,'synthetic','fixture','joined','2026-12-01T00:00:00Z')",
    )
    .bind(ids[0])
    .bind(owner)
    .execute(f.db())
    .await
    .unwrap();
    f.post(
        UPDATE, &token,
        json!({"id":ids[0],"status":"lost","phase":"rest","taskType":"lottery","activityId":"synthetic"}),
        500,
    ).await;
    let state = f
        .post(UPDATE, &token, json!({"id":ids[1],"status":"next"}), 200)
        .await;
    assert_eq!(state["progress"]["rounds"], 1);
    assert!(state["progress"].get("templateRevision").is_none());
    f.post(UPDATE, &token, json!({"id":ids[2],"status":"next"}), 500)
        .await;
    let saved: Value = sqlx::query_scalar(
        "select json_agg(json_build_array(status,activity_id,pending_template_sync is not null,
                                         updated_at>'2026-12-01T00:00:00Z') order by id)
         from live_lottery_tasks where id=any($1)",
    )
    .bind(&ids)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(
        saved,
        json!([
            ["joined", "synthetic", false, false],
            ["waiting", null, false, true],
            ["waiting", null, true, false]
        ])
    );
    let attempt: Option<String> = sqlx::query_scalar(
        "select status from live_lottery_attempts where task_id=$1 and updated_at='2026-12-01T00:00:00Z'",
    )
    .bind(ids[0])
    .fetch_optional(f.db())
    .await
    .unwrap();
    assert_eq!(attempt.as_deref(), Some("joined"));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn status_and_template_updates_require_an_object_snapshot_for_continuous_tasks() {
    let f = Fixture::start().await;
    let (owner, token, template, windows) = setup(
        &f,
        "updates_snap",
        'h',
        json!({"taskType":{"value":"lottery"}}),
    )
    .await;
    let [valid, invalid] = batch(&f, &token, windows, template).await;
    let state = |id| {
        sqlx::query_as::<_, (Option<Value>, Option<Value>, String, chrono::DateTime<Utc>)>(
            "select config,progress,status,updated_at from live_lottery_tasks where id=$1",
        )
        .bind(id)
        .fetch_one(f.db())
    };
    let before_valid = state(valid).await.unwrap();
    let next = json!({"id":invalid,"status":"next"});
    let prepare = json!({"id":invalid,"status":"prepared","activityId":"synthetic","roomId":"r",
                         "webRid":"w","endTime":Utc::now().timestamp() + 180});
    for config in [None, Some(Value::Null), Some(json!([]))] {
        sqlx::query("update live_lottery_tasks set config=$2 where id=$1")
            .bind(invalid)
            .bind(config)
            .execute(f.db())
            .await
            .unwrap();
        let before_invalid = state(invalid).await.unwrap();
        f.post(UPDATE, &token, next.clone(), 500).await;
        f.post(UPDATE, &token, prepare.clone(), 500).await;
        f.post(
            SYNC,
            &token,
            json!({"taskId":invalid,"templateId":template}),
            500,
        )
        .await;
        f.post(
            SYNC,
            &token,
            json!({"boundTemplateRevision":1,"templateId":template}),
            500,
        )
        .await;
        assert_eq!(state(valid).await.unwrap(), before_valid);
        assert_eq!(state(invalid).await.unwrap(), before_invalid);
    }
    let legacy: i64 = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status)
         values ($1,999,$2,'waiting') returning id",
    )
    .bind(owner)
    .bind(template)
    .fetch_one(f.db())
    .await
    .unwrap();
    let reply = f
        .post(UPDATE, &token, json!({"id":legacy,"status":"next"}), 200)
        .await;
    assert_eq!(reply["status"], "waiting");
    assert!(reply.get("progress").is_none());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn registration_distinguishes_missing_windows_and_replay_matches_the_current_kind() {
    let f = Fixture::start().await;
    let (owner, token, template, windows) = setup(
        &f,
        "updates_replay",
        'i',
        json!({"taskType":{"value":"lottery"}}),
    )
    .await;
    let [missing_window, replay] = batch(&f, &token, windows, template).await;
    sqlx::query("delete from browser_windows where id=$1")
        .bind(windows[0])
        .execute(f.db())
        .await
        .unwrap();
    let end = Utc::now().timestamp() + 180;
    f.post(
        "v2/addLiveRoom",
        &token,
        json!({"lotteryList":[
            {"lotteryId":"synthetic","webRid":"w","roomId":"r","endTime":end,"type":3}
        ]}),
        200,
    )
    .await;
    let prepare = json!({"id":missing_window,"status":"prepared","activityId":"synthetic",
                        "webRid":"w","roomId":"r","endTime":end});
    assert_eq!(f.post(UPDATE, &token, prepare, 409).await, Value::Null);
    let lost = json!({"activityId":"synthetic","id":replay,"retryReceipt":true,"status":"lost"});
    sqlx::query(
        "insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,task_type,web_rid,end_time,
                                          status,settled_receipt_hash,updated_at)
         values ($1,$2,$3,'synthetic','redBag','old',1,'lost',$4,'2026-12-01T00:00:00Z')",
    )
    .bind(replay)
    .bind(owner)
    .bind(windows[1])
    .bind(digest(&lost.to_string()))
    .execute(f.db())
    .await
    .unwrap();
    f.post(UPDATE, &token, lost.clone(), 409).await;
    sqlx::query("update live_lottery_attempts set task_type='lottery' where task_id=$1")
        .bind(replay)
        .execute(f.db())
        .await
        .unwrap();
    assert_eq!(f.post(UPDATE, &token, lost, 200).await["status"], "waiting");
    let attempt_status: String = sqlx::query_scalar(
        "select status from live_lottery_attempts where task_id=$1 and updated_at='2026-12-01T00:00:00Z'",
    )
    .bind(replay)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(attempt_status, "lost");
    f.database.finish().await;
}

async fn setup(
    f: &Fixture,
    username: &str,
    fill: char,
    config: Value,
) -> (i64, String, i64, [i64; 2]) {
    let (owner, token) = f.seed_session(username, fill).await;
    let template = template(f, &token, "原模板", config).await;
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{"externalId":"g","name":"A 组","windows":[
                {"externalId":"one","name":"窗口一"}, {"externalId":"two","name":"窗口二"}
            ]}]}),
            200,
        )
        .await;
    let windows = [0, 1].map(|i| catalog[0]["windows"][i]["id"].as_i64().unwrap());
    (owner, token, template, windows)
}

async fn template(f: &Fixture, token: &str, name: &str, config: Value) -> i64 {
    f.post(
        "lottery/taskTemplateSave",
        token,
        json!({"name":name,"payload":config}),
        200,
    )
    .await["id"]
        .as_i64()
        .unwrap()
}

async fn start(f: &Fixture, token: &str, window: i64, template: i64, kind: &str) -> i64 {
    let mode = if kind == "redBag" {
        "liveRedBag"
    } else {
        "liveLottery"
    };
    f.post(
        "manager/startTask",
        token,
        json!({"mode":mode,"windowId":window,"templateId":template,"continuous":true}),
        200,
    )
    .await["id"]
        .as_i64()
        .unwrap()
}

async fn batch(f: &Fixture, token: &str, windows: [i64; 2], template: i64) -> [i64; 2] {
    let response = f
        .post(
            "manager/startLiveLotteryBatch",
            token,
            json!({"windowIds":windows,"templateId":template}),
            200,
        )
        .await;
    [0, 1].map(|index| response["tasks"][index]["id"].as_i64().unwrap())
}

async fn relocate_expiry(f: &Fixture, id: i64) -> i64 {
    let now = Utc::now().timestamp();
    sqlx::query("update live_lottery_tasks set end_time=$2 where id=$1")
        .bind(id)
        .bind(now)
        .execute(f.db())
        .await
        .unwrap();
    sqlx::query("update live_lottery_attempts set end_time=$2 where task_id=$1")
        .bind(id)
        .bind(now)
        .execute(f.db())
        .await
        .unwrap();
    now
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn tracked_attempt_records_platform_receipts_once_and_preserves_exact_details() {
    let f = Fixture::start().await;
    let (owner, token, template, windows) = setup(
        &f,
        "updates01",
        'I',
        json!({"taskType":{"value":"lottery"}}),
    )
    .await;
    let (_, other) = f.seed_session("updates02", 'J').await;
    let id = start(&f, &token, windows[0], template, "lottery").await;
    let end = Utc::now().timestamp() + 180;
    f.post("v2/addLiveRoom",&token,json!({"lotteryList":[
        {"lotteryId":"40000000000000000001","webRid":"room","roomId":"internal","endTime":end,"type":3}
    ]}),200).await;
    let assignment = f
        .post(
            "manager/assignRoom",
            &token,
            json!({
                "windowId":windows[0],"templateId":template,"liveTaskId":id,"trackAssignment":true
            }),
            200,
        )
        .await;
    let key = assignment["assignmentKey"].as_str().unwrap();
    let original = json!({"id":id,"activityId":"40000000000000000001","webRid":"room","roomId":"internal","endTime":end});
    let mut prepare = original.clone();
    prepare["status"] = json!("prepared");
    prepare["assignmentKey"] = json!(key);
    prepare["preparationKey"] = json!("synthetic-a<&>");
    assert_eq!(
        f.post(UPDATE, &token, prepare.clone(), 409).await["templateChanged"],
        true
    );
    f.post(
        UPDATE,
        &other,
        json!({"id":id,"status":"assigned","assignmentKey":key}),
        409,
    )
    .await;
    f.post(
        UPDATE,
        &token,
        json!({"id":id,"status":"assigned","assignmentKey":"stale"}),
        409,
    )
    .await;
    f.post(
        UPDATE,
        &token,
        json!({"id":id,"status":"assigned","assignmentKey":key}),
        200,
    )
    .await;
    f.post(UPDATE, &token, prepare.clone(), 200).await;
    assert_eq!(
        f.post(UPDATE, &token, prepare, 200).await["status"],
        "prepared"
    );

    let mut joined = original.clone();
    joined["status"] = json!("joined");
    joined["retryReceipt"] = json!(true);
    joined["receiptSource"] = json!("platform");
    f.post(UPDATE, &token, joined.clone(), 400).await;
    joined["platformReceiptHash"] = json!("aB".repeat(32));
    joined["joinedObservedAt"] = json!(1);
    f.post(UPDATE, &token, joined.clone(), 409).await;
    joined["joinedObservedAt"] = json!(Utc::now().timestamp_millis());
    let confirmed = f.post(UPDATE, &token, joined.clone(), 200).await;
    assert_eq!(confirmed["progress"]["joined"], 1);
    assert_eq!(f.post(UPDATE, &token, joined, 200).await, confirmed);

    let mut won = original;
    won["status"] = json!("won");
    won["receiptSource"] = json!("platform");
    won["platformReceiptHash"] = json!("af".repeat(32));
    won["retryReceipt"] = json!(true);
    won["prize"] = json!({"kind":"diamond","quantity":12});
    f.post(UPDATE, &token, won.clone(), 409).await;
    won["endTime"] = json!(relocate_expiry(&f, id).await);
    let result = f.post(UPDATE, &token, won.clone(), 200).await;
    assert_eq!(result["status"], "waiting");
    assert_eq!(result["progress"]["wins"], 1);
    assert_eq!(f.post(UPDATE, &token, won, 200).await, result);
    let row: (String, i64, Vec<u8>, Vec<u8>) = sqlx::query_as(
        "select settled_receipt_source,prize_quantity,joined_platform_receipt_hash,settled_platform_receipt_hash
         from live_lottery_attempts where task_id=$1",
    ).bind(id).fetch_one(f.db()).await.unwrap();
    assert_eq!(row, ("platform".into(), 12, vec![0xab; 32], vec![0xaf; 32]));
    let details: Vec<Value> = sqlx::query_scalar(
        "select legacy_details from local_history where user_id=$1 and kind='winning'",
    )
    .bind(owner)
    .fetch_all(f.db())
    .await
    .unwrap();
    assert_eq!(details.len(), 1);
    assert_eq!(details[0]["window_name"], "窗口一");
    assert_eq!(details[0]["group_name"], "A 组");
    assert_eq!(details[0]["activity_id"], "40000000000000000001");
    assert_eq!(details[0]["prize_count"], 12);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn accepts_a_pre_cutoff_platform_join_arriving_after_the_draw_once() {
    let f = Fixture::start().await;
    let (_, token, template, windows) = setup(
        &f,
        "receiptlate01",
        'P',
        json!({"taskType":{"value":"lottery"}}),
    )
    .await;
    let id = start(&f, &token, windows[0], template, "lottery").await;
    let end = Utc::now().timestamp() + 180;
    let room = json!({"lotteryId":"99007199254740993001","webRid":"177","roomId":"456","endTime":end,"type":3});
    f.post("v2/addLiveRoom", &token, json!({"lotteryList":[room]}), 200)
        .await;
    let assignment = f.post(
        "manager/assignRoom", &token, json!({
            "windowId":windows[0],"templateId":template,"liveTaskId":id,"trackAssignment":true,"phase":"main","taskType":"lottery"
        }), 200,
    ).await;
    let key = assignment["assignmentKey"].as_str().unwrap();
    f.post(
        UPDATE,
        &token,
        json!({"id":id,"status":"assigned","assignmentKey":key}),
        200,
    )
    .await;
    let mut identity = json!({"id":id,"activityId":"99007199254740993001","webRid":"177","roomId":"456","endTime":end,"phase":"main","taskType":"lottery"});
    let mut prepare = identity.clone();
    prepare["status"] = json!("prepared");
    prepare["assignmentKey"] = json!(key);
    prepare["preparationKey"] = json!(key);
    f.post(UPDATE, &token, prepare, 200).await;

    // Move the disposable fixture clock past the draw without delaying the test.
    let cutoff = relocate_expiry(&f, id).await;
    sqlx::query("update live_lottery_attempts set updated_at=to_timestamp($2-1) where task_id=$1")
        .bind(id)
        .bind(cutoff)
        .execute(f.db())
        .await
        .unwrap();
    identity["endTime"] = json!(cutoff);
    let mut joined = identity.clone();
    joined["status"] = json!("joined");
    joined["retryReceipt"] = json!(true);
    joined["receiptSource"] = json!("platform");
    joined["platformReceiptHash"] = json!("42".repeat(32));
    joined["joinedObservedAt"] = json!(cutoff * 1000);
    f.post(UPDATE, &token, joined.clone(), 409).await;
    joined["joinedObservedAt"] = json!(cutoff * 1000 - 250);
    let confirmed = f.post(UPDATE, &token, joined.clone(), 200).await;
    assert_eq!(confirmed["progress"]["joined"], 1);
    assert_eq!(f.post(UPDATE, &token, joined, 200).await, confirmed);

    identity["status"] = json!("lost");
    identity["retryReceipt"] = json!(true);
    identity["receiptSource"] = json!("platform");
    identity["platformReceiptHash"] = json!("43".repeat(32));
    let settled = f.post(UPDATE, &token, identity.clone(), 200).await;
    assert_eq!(f.post(UPDATE, &token, identity, 200).await, settled);
    let row: (String, Vec<u8>, Vec<u8>) = sqlx::query_as(
        "select status,joined_platform_receipt_hash,settled_platform_receipt_hash
         from live_lottery_attempts where task_id=$1",
    )
    .bind(id)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(row, ("lost".into(), vec![0x42; 32], vec![0x43; 32]));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn live_template_sync_is_versioned_and_preserves_an_accepted_assignment_until_next_attempt() {
    let f = Fixture::start().await;
    let (_, token, original, windows) = setup(
        &f,
        "updates03",
        'K',
        json!({"taskType":{"value":"lottery"}}),
    )
    .await;
    let red_bag = template(&f, &token, "红包", json!({"taskType":{"value":"redBag"}})).await;
    let [one, two] = batch(&f, &token, windows, original).await;
    f.post(
        SYNC,
        &token,
        json!({"templateId":original,"boundTemplateRevision":2}),
        409,
    )
    .await;
    f.post(
        SYNC,
        &token,
        json!({"templateId":original,"taskId":two,"target":"rest","restCycle":1}),
        409,
    )
    .await;
    f.post(
        SYNC,
        &token,
        json!({"templateId":original,"tasks":[{"id":two},{"id":two,"restCycle":1}]}),
        400,
    )
    .await;
    let end = Utc::now().timestamp() + 180;
    f.post("v2/addLiveRoom",&token,json!({"lotteryList":[{"lotteryId":"lottery","webRid":"room","roomId":"internal","endTime":end,"type":3}]}),200).await;
    let assignment = f
        .post(
            "manager/assignRoom",
            &token,
            json!({
                "windowId":windows[0],"templateId":original,"liveTaskId":one,"trackAssignment":true
            }),
            200,
        )
        .await;
    let key = assignment["assignmentKey"].as_str().unwrap();
    f.post(
        UPDATE,
        &token,
        json!({"id":one,"status":"assigned","assignmentKey":key}),
        200,
    )
    .await;
    let synced = f
        .post(
            SYNC,
            &token,
            json!({"templateId":red_bag,"tasks":[{"id":two},{"id":one},{"id":two},{"id":987654}]}),
            200,
        )
        .await;
    assert_eq!(synced["updated"], json!([two]));
    assert_eq!(synced["queued"], json!([one]));
    assert_eq!(synced["skipped"][0]["code"], 404);
    let old = f
        .post(
            SYNC,
            &token,
            json!({"templateId":original,"boundTemplateRevision":1}),
            200,
        )
        .await;
    assert_eq!(old["updated"], json!([]));
    assert_eq!(old["queued"], json!([]));
    let current = f
        .post(
            SYNC,
            &token,
            json!({"templateId":red_bag,"boundTemplateRevision":1}),
            200,
        )
        .await;
    assert_eq!(current["updated"], json!([two]));
    assert_eq!(current["queued"], json!([one]));
    let registration = json!({"id":one,"status":"prepared","assignmentKey":key,"activityId":"lottery","webRid":"room","roomId":"internal","endTime":end});
    assert_eq!(
        f.post(UPDATE, &token, registration, 200).await["taskType"],
        "lottery"
    );
    assert_eq!(
        f.post(
            UPDATE,
            &token,
            json!({"id":one,"status":"joined","activityId":"lottery"}),
            200
        )
        .await["status"],
        "joined"
    );
    relocate_expiry(&f, one).await;
    let lost = json!({"id":one,"status":"lost","activityId":"lottery","retryReceipt":true});
    let settled = f.post(UPDATE, &token, lost.clone(), 200).await;
    assert_eq!(settled["templateId"], red_bag);
    assert_eq!(settled["taskType"], "redBag");
    assert_eq!(settled["progress"]["templateRevision"], 1);
    assert_eq!(settled["progress"]["otherKind"]["joined"], 1);
    assert_eq!(settled["progress"]["lastResult"], "lost");
    f.post(UPDATE, &token, lost, 409).await;
    assert_eq!(
        f.post("manager/liveLotteryStatus", &token, json!({"id":one}), 200,)
            .await,
        settled
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn paid_reservations_refund_on_missing_balance_and_room_capacity_is_atomic() {
    let f = Fixture::start().await;
    let (_, token, template, windows) = setup(&f, "updates04", 'L', json!({
        "taskType":{"value":"lottery"},"lotteryBagScope":"fansClubOnly","maxAccountsPerRoom":{"value":1}
    })).await;
    f.post(
        "diagnostics/set",
        &token,
        json!({"value":{"insufficientBalanceAction":"ignore"}}),
        200,
    )
    .await;
    let ids = batch(&f, &token, windows, template).await;
    let end = Utc::now().timestamp() + 180;
    f.post("v2/addLiveRoom",&token,json!({"lotteryList":[{"lotteryId":"paid","webRid":"R","roomId":"internal","endTime":end,"type":8}]}),200).await;
    let registration = |id| {
        json!({"id":id,"status":"prepared","activityId":"paid","webRid":"R","roomId":"internal",
        "endTime":end,"fansClubLottery":true,"spendDiamonds":1})
    };
    let request = |id| {
        Request::builder()
            .method(Method::POST)
            .uri(format!("/api/{UPDATE}"))
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(registration(id).to_string()))
            .unwrap()
    };
    let (first, second) = tokio::join!(
        f.app.clone().oneshot(request(ids[0])),
        f.app.clone().oneshot(request(ids[1]))
    );
    let first = first.unwrap();
    let second = second.unwrap();
    let responses = [first, second];
    assert_eq!(
        responses
            .iter()
            .filter(|reply| reply.status().as_u16() == 200)
            .count(),
        1
    );
    let mut winner = 0;
    for (index, response) in responses.into_iter().enumerate() {
        let code = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        let reply: Value = serde_json::from_slice(&bytes).unwrap();
        if code == 200 {
            winner = ids[index];
            assert_eq!(reply["data"]["progress"]["diamondBudgetUsed"], 1);
        } else {
            assert_eq!(code, 409);
            assert_eq!(reply["data"]["roomFull"], true);
        }
    }
    let mut balance = registration(winner);
    balance["status"] = json!("insufficientBalance");
    let returned = f.post(UPDATE, &token, balance.clone(), 200).await;
    assert_eq!(returned["status"], "waiting");
    assert!(returned["progress"].get("diamondBudgetUsed").is_none());
    f.post(UPDATE, &token, balance, 409).await;
    assert_eq!(
        f.post(UPDATE, &token, registration(winner), 409).await["duplicate"],
        true
    );
    let attempts: Vec<(String, i32, i32)> = sqlx::query_as(
        "select status,authorized_diamond_cost,confirmed_diamond_cost from live_lottery_attempts",
    )
    .fetch_all(f.db())
    .await
    .unwrap();
    assert_eq!(attempts, vec![("unconfirmed".to_owned(), 1, 0)]);

    f.post(
        "v2/addLiveRoom",
        &token,
        json!({"lotteryList":[{"lotteryId":"paid-confirmed","webRid":"R","roomId":"internal","endTime":end,"type":8}]}),
        200,
    )
    .await;
    let mut paid = registration(winner);
    paid["activityId"] = json!("paid-confirmed");
    assert_eq!(
        f.post(UPDATE, &token, paid.clone(), 200).await["progress"]["diamondBudgetUsed"],
        1
    );
    paid.as_object_mut().unwrap().remove("fansClubLottery");
    paid.as_object_mut().unwrap().remove("spendDiamonds");
    paid["status"] = json!("joined");
    paid["retryReceipt"] = json!(true);
    paid["receiptSource"] = json!("dom");
    paid["joinedObservedAt"] = json!(Utc::now().timestamp_millis());
    let confirmed = f.post(UPDATE, &token, paid.clone(), 200).await;
    assert_eq!(confirmed["status"], "joined");
    assert_eq!(confirmed["progress"]["diamondBudgetUsed"], 1);
    assert_eq!(f.post(UPDATE, &token, paid, 200).await, confirmed);
    let costs: (i32, i32) = sqlx::query_as(
        "select authorized_diamond_cost,confirmed_diamond_cost from live_lottery_attempts
         where task_id=$1 and activity_id='paid-confirmed'",
    )
    .bind(winner)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(costs, (1, 0));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn paid_red_bag_desktop_registration_is_scoped_reserved_once_and_refunded() {
    let f = Fixture::start().await;
    let (_, token, template, windows) = setup(
        &f,
        "updates07",
        'O',
        json!({
            "taskType":{"value":"redBag"},"redBagRange":"diamond","redBagSubTypes":["heart_diamond"],
            "redBagTotalDiamonds":{"enabled":true,"value":5}
        }),
    )
    .await;
    f.post(
        "diagnostics/set",
        &token,
        json!({"value":{"redBagInsufficientBalanceAction":"ignore"}}),
        200,
    )
    .await;
    let id = start(&f, &token, windows[0], template, "redBag").await;
    let expiry = Utc::now().timestamp() + 150;
    f.post(
        "v2/addLiveRoom",
        &token,
        json!({"redBagList":[{"redBagId":"901","webRid":"177","roomId":"456","endTime":expiry,
            "type":1,"redBagSubType":"heart_diamond","prizeCount":10,"copiesCount":2}]}),
        200,
    )
    .await;
    let mut request = json!({"windowId":windows[0],"templateId":template,"liveTaskId":id,
        "trackAssignment":true,"phase":"main","taskType":"redBag"});
    assert_eq!(
        f.post("manager/assignRoom", &token, request.clone(), 200)
            .await["status"],
        "NO_MATCH"
    );
    request["redBagSpend"] = json!(true);
    let matched = f.post("manager/assignRoom", &token, request, 200).await;
    assert_eq!(matched["status"], "STRICT_MATCH");
    assert_eq!(matched["room"]["redBagSubType"], "heart_diamond");
    let key = matched["assignmentKey"].as_str().unwrap();
    f.post(
        UPDATE,
        &token,
        json!({"id":id,"status":"assigned","phase":"main","taskType":"redBag","assignmentKey":key}),
        200,
    )
    .await;
    let mut preparation = json!({
        "id":id,"status":"prepared","phase":"main","taskType":"redBag",
        "activityId":"901","webRid":"177","roomId":"456","endTime":expiry,
        "assignmentKey":key,"preparationKey":"synthetic-paid-receipt",
        "redBagSubType":"heart_diamond","redBagPanel":{"prizeCount":2,"copiesCount":2},"spendDiamonds":1
    });
    f.post(UPDATE, &token, preparation.clone(), 409).await;
    preparation["redBagPanel"]["prizeCount"] = json!(10);
    let prepared = f.post(UPDATE, &token, preparation.clone(), 200).await;
    assert_eq!(prepared["progress"]["redBagDiamondBudgetUsed"], 1);
    assert_eq!(f.post(UPDATE, &token, preparation, 200).await, prepared);
    let fields = json!({
        "id":id,"status":"insufficientBalance","phase":"main","taskType":"redBag",
        "activityId":"901","webRid":"177","roomId":"456","endTime":expiry
    });
    let state = f.post(UPDATE, &token, fields.clone(), 200).await;
    assert_eq!(state["status"], "waiting");
    assert!(state["progress"]["redBagDiamondBudgetUsed"].is_null());
    f.post(UPDATE, &token, fields, 409).await;
    let attempt: (String, i32, i32) = sqlx::query_as(
        "select status,authorized_diamond_cost,confirmed_diamond_cost from live_lottery_attempts where task_id=$1"
    )
    .bind(id)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(attempt, ("unconfirmed".into(), 1, 0));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn control_reports_apply_stop_retry_and_tag_settings_without_reopening_tasks() {
    let f = Fixture::start().await;
    let (_, token, template, windows) = setup(
        &f,
        "updates05",
        'M',
        json!({"taskType":{"value":"lottery"}}),
    )
    .await;
    f.post(
        "diagnostics/set",
        &token,
        json!({"value":{
            "captchaAction":"ignore","mutedAccountAction":"stop","retryOnStartBrowserError":false
        }}),
        200,
    )
    .await;
    let [first, second] = batch(&f, &token, windows, template).await;
    let verify = f
        .post(
            UPDATE,
            &token,
            json!({"id":first,"status":"verification"}),
            200,
        )
        .await;
    assert_eq!(verify["status"], "waiting");
    let failed = f
        .post(
            UPDATE,
            &token,
            json!({"id":first,"status":"missingLottery"}),
            200,
        )
        .await;
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["closeBrowser"], true);
    let mute = json!({"id":second,"status":"accountMuted","mutedDays":2});
    let stopped = f.post(UPDATE, &token, mute.clone(), 200).await;
    assert_eq!(stopped["status"], "failed");
    assert!(stopped.get("closeBrowser").is_none());
    assert_eq!(f.post(UPDATE, &token, mute, 200).await, stopped);
    let tags: Value = sqlx::query_scalar(
        "select value from json_store where username='updates05' and store_key='exceptionTags'",
    )
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(
        tags[windows[0].to_string()],
        json!(["captcha", "missingLottery"])
    );
    assert_eq!(tags[windows[1].to_string()], json!(["muted"]));
    let restarted = start(&f, &token, windows[0], template, "lottery").await;
    sqlx::query("update live_lottery_tasks set schedule_deadline=$2 where id=$1")
        .bind(restarted)
        .bind(Utc::now() + TimeDelta::minutes(10))
        .execute(f.db())
        .await
        .unwrap();
    let report = |id, count| json!({"id":id,"status":"browserStartError","message":"本地合成错误","browserStartFailureCount":count});
    let retry = f.post(UPDATE, &token, report(restarted, 5), 200).await;
    assert_eq!(retry["status"], "waiting");
    assert_eq!(retry["browserRetrySeconds"], 60);
    f.post(
        "manager/stopTask",
        &token,
        json!({"mode":"liveLottery","id":restarted}),
        200,
    )
    .await;
    let manual = start(&f, &token, windows[1], template, "lottery").await;
    let failure = f.post(UPDATE, &token, report(manual, 1), 200).await;
    assert_eq!(failure["status"], "failed");
    assert_eq!(failure["closeBrowser"], true);
    assert_eq!(
        f.post(UPDATE, &token, report(manual, 1), 200).await,
        failure
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn temporary_templates_switch_in_their_own_cycle_and_red_bag_awards_keep_gift_value() {
    let f = Fixture::start().await;
    let (owner, token, initial, windows) = setup(
        &f,
        "updates06",
        'N',
        json!({"taskType":{"value":"lottery"}}),
    )
    .await;
    let fill = template(
        &f,
        &token,
        "休息福袋",
        json!({"taskType":{"value":"lottery"}}),
    )
    .await;
    let red = template(&f,&token,"临时红包",json!({"taskType":{"value":"redBag"},"redBagRange":"gift",
        "redBagSubTypes":["common_gift"],"redBagTotalDiamonds":{"enabled":true,"value":4},
        "afterDrawWaitDuration":{"enabled":true},"afterDrawWaitMinDuration":{"value":5},"afterDrawWaitMaxDuration":{"value":5}
    })).await;
    let config = json!({"taskType":{"value":"lottery"},"lotteryBagScope":"freeOnly",
        "cycleCount":{"enabled":true,"value":3},"cycleRestType":{"value":3},"cycleRestTaskTemplateId":{"value":fill},
        "cycleParticipationCount":{"enabled":true,"free":1},"cycleParticipationCountRest":{"enabled":true,"value":1}});
    f.post(
        "lottery/taskTemplateSave",
        &token,
        json!({"id":initial,"revision":1,"name":"主轮次","payload":config}),
        200,
    )
    .await;
    let id = start(&f, &token, windows[0], initial, "lottery").await;
    let now = Utc::now();
    sqlx::query("update live_lottery_tasks set progress=progress||'{\"joined\":1,\"roundJoined\":1}' where id=$1")
        .bind(id).execute(f.db()).await.unwrap();
    let state = f
        .post(UPDATE, &token, json!({"id":id,"status":"next"}), 200)
        .await;
    assert_eq!(state["progress"]["rounds"], 1);
    assert_eq!(state["progress"]["fill"]["taskType"], "lottery");
    f.post(
        SYNC,
        &token,
        json!({"taskId":id,"templateId":red,"target":"rest","restCycle":2}),
        409,
    )
    .await;
    assert_eq!(
        f.post(
            SYNC,
            &token,
            json!({"taskId":id,"templateId":red,"target":"rest","restCycle":1}),
            200
        )
        .await["updated"],
        json!([id])
    );
    let end = now.timestamp() + 150;
    f.post(
        "v2/addLiveRoom",
        &token,
        json!({"redBagList":[{"redBagId":"gift","webRid":"a","roomId":"A",
        "endTime":end,"type":2,"redBagSubType":"common_gift","prizeCount":10,"copiesCount":2}]}),
        200,
    )
    .await;
    let mut request = json!({"id":id,"status":"prepared","phase":"rest","taskType":"redBag","templateRevision":1,
        "activityId":"gift","webRid":"a","roomId":"A","endTime":end,"redBagSubType":"common_gift",
        "redBagPanel":{"prizeCount":2,"copiesCount":2}});
    f.post(UPDATE, &token, request.clone(), 409).await;
    request["redBagPanel"]["prizeCount"] = json!(10);
    let prepared = f.post(UPDATE, &token, request.clone(), 200).await;
    assert_eq!(prepared["templateId"], initial);
    assert_eq!(prepared["progress"]["fill"]["templateName"], "临时红包");
    request["status"] = json!("joined");
    f.post(UPDATE, &token, request.clone(), 200).await;
    relocate_expiry(&f, id).await;
    request["status"] = json!("won");
    request["prize"] = json!({"kind":"gift","name":"小心心","quantity":8});
    let settled = f.post(UPDATE, &token, request, 200).await;
    assert_eq!(settled["progress"]["fill"]["wins"], 1);
    assert_eq!(settled["progress"]["temporaryWins"], 1);
    assert!(settled["progress"]["afterDrawUntil"].is_string());
    let details: Value = sqlx::query_scalar(
        "select legacy_details from local_history where user_id=$1 and kind='winning'",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(details["prize_kind"], "gift");
    assert_eq!(details["gift_unit_diamond"], 1);
    assert_eq!(details["diamond_equivalent"], 8);
    sqlx::query("update live_lottery_tasks set progress=jsonb_set(progress-'afterDrawUntil','{resumeAt}',to_jsonb(now()-interval '1 second')) where id=$1")
        .bind(id).execute(f.db()).await.unwrap();
    let resumed = f
        .post(UPDATE, &token, json!({"id":id,"status":"next"}), 200)
        .await;
    assert!(resumed["progress"].get("fill").is_none());
    assert!(resumed["progress"].get("resumeAt").is_none());
    assert_eq!(resumed["progress"]["temporaryWins"], 1);
    f.database.finish().await;
}
