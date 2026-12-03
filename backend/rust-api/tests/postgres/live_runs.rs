use super::*;

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn bulk_stops_validate_every_progress_and_rewrite_only_tasks_with_a_rest_worker() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("stop0003", 'W').await;
    let group: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name) values ($1,'Test') returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let windows: Vec<i64> = sqlx::query_scalar(
        "insert into browser_windows(user_id,group_id,name)
         select $1,$2,n::text from generate_series(1,4) n returning id",
    )
    .bind(owner)
    .bind(group)
    .fetch_all(f.db())
    .await
    .unwrap();
    let filling = json!({
        "activeMs":40, "roundStarted":"2026-12-01T08:00:00.10+08:00",
        "resumeAt":"2026-12-01T00:00:20Z", "futureField":true,
        "otherKind":{"activeMs":100,"roundJoined":2},
        "fill":{
            "taskType":"redBag", "startedAt":"2026-12-01T00:00:00Z",
            "accountedAt":"2026-12-01T00:00:05Z","blockedAt":"2026-12-01T00:00:08Z",
            "joined":null,"activeMs":150,"otherKind":{"wins":1}
        }
    });
    let tasks: Vec<i64> = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,batch_id,progress,schedule_deadline)
         values ($1,$2,1,'waiting',522,$3,'2026-12-01T00:00:09Z'),
                ($1,$4,1,'waiting',522,'{\"joined\":\"bad\"}',null),
                ($1,$5,1,'waiting',522,'{\"futureField\":true,\"resumeAt\":\"2026-12-01T00:00:20Z\"}',null),
                ($1,$6,1,'waiting',523,'null',null)
         returning id",
    )
    .bind(owner)
    .bind(windows[0])
    .bind(&filling)
    .bind(windows[1])
    .bind(windows[2])
    .bind(windows[3])
    .fetch_all(f.db())
    .await
    .unwrap();
    let state = || {
        sqlx::query_as::<_, (String, Value)>(
            "select status,progress from live_lottery_tasks where user_id=$1 and batch_id=522 order by id",
        )
        .bind(owner)
        .fetch_all(f.db())
    };
    let original = state().await.unwrap();
    let stop = "manager/stopLiveLotteryWindows";
    f.post(stop, &token, json!({"windowIds":windows}), 500)
        .await;
    assert_eq!(state().await.unwrap(), original);
    f.post(
        stop,
        &token,
        json!({"windowIds":[windows[0],windows[3]]}),
        500,
    )
    .await;
    assert_eq!(state().await.unwrap(), original);
    assert_eq!(
        f.post(
            stop,
            &token,
            json!({"windowIds":[windows[0],windows[2]]}),
            200,
        )
        .await["taskIds"],
        json!([tasks[0], tasks[2]])
    );
    let result = state().await.unwrap();
    assert_eq!(result[0].0, "stopped");
    let closed = &result[0].1;
    assert_eq!(closed["activeMs"], 40);
    assert_eq!(closed["roundStarted"], "2026-12-01T08:00:00.1+08:00");
    assert_eq!(
        closed["otherKind"],
        json!({"activeMs":3100,"roundJoined":2})
    );
    assert_eq!(
        closed["lastFill"],
        json!({
            "taskType":"redBag","current":{"activeMs":8150},"otherKind":{"wins":1}
        })
    );
    assert!(closed.get("futureField").is_none());
    assert!(closed.get("fill").is_none());
    assert_eq!(result[1], original[1]);
    assert_eq!(result[2], ("stopped".into(), json!({"futureField":true})));
    assert_eq!(
        f.post(
            stop,
            &token,
            json!({"windowIds":[windows[0],windows[2]]}),
            200
        )
        .await["taskIds"],
        json!([])
    );
    assert_eq!(state().await.unwrap(), result);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn task_reads_and_stops_use_the_original_progress_format() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("status03", 'V').await;
    let stored = json!({
        "joined":3, "roundDiamondBudgetUsed":0, "reason":"", "temporaryWins":null,
        "futureField":true, "roundStarted":"2026-12-02T08:01:00.123450+08:00",
        "resumeAt":"2026-12-02T06:00:00.100Z", "otherKind":{"joined":0,"wins":1}
    });
    let ids: Vec<i64> = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,batch_id,progress,config)
         values ($1,1,1,'waiting',333,$2,'{}'),($1,2,1,'waiting',333,null,null),
                ($1,3,1,'completed',334,'[]',null),($1,4,1,'completed',335,'{\"joined\":\"bad\"}',null)
         returning id",
    )
    .bind(owner)
    .bind(&stored)
    .fetch_all(f.db())
    .await
    .unwrap();
    let expected = json!({
        "joined":3,"wins":0,"rounds":0,"roundJoined":0,"roundWins":0,"consecutiveLoss":0,
        "activeMs":0,"roundStarted":"2026-12-02T08:01:00.12345+08:00",
        "resumeAt":"2026-12-02T06:00:00.1Z","otherKind":{"wins":1}
    });
    let status = "manager/liveLotteryStatus";
    assert_eq!(
        f.post(status, &token, json!({"id":ids[0]}), 200).await["progress"],
        expected
    );
    let active = f
        .post("manager/liveLotteryRunStatus", &token, json!({}), 200)
        .await;
    assert_eq!(active["tasks"][0]["progress"], expected);
    assert!(active["tasks"][1].get("progress").is_none());
    let unchanged: Value =
        sqlx::query_scalar("select progress from live_lottery_tasks where id=$1")
            .bind(ids[0])
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(unchanged, stored);

    f.post(status, &token, json!({}), 500).await;
    for (id, batch) in [(ids[2], 334), (ids[3], 335)] {
        f.post(status, &token, json!({"id":id}), 500).await;
        f.post(
            "manager/stopLiveLotteryBatch",
            &token,
            json!({"batchId":batch}),
            500,
        )
        .await;
    }
    let stopped = f
        .post(
            "manager/stopTask",
            &token,
            json!({"id":ids[0],"mode":"liveLottery"}),
            200,
        )
        .await;
    let mut expected = expected;
    expected.as_object_mut().unwrap().remove("resumeAt");
    assert_eq!(stopped["status"], "stopped");
    assert_eq!(stopped["progress"], expected);
    let batch = f
        .post(
            "manager/stopLiveLotteryBatch",
            &token,
            json!({"batchId":333}),
            200,
        )
        .await;
    assert_eq!(batch["tasks"][0]["progress"], expected);
    assert!(batch["tasks"][1].get("progress").is_none());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn single_stop_restores_attempt_and_rollback_rules() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("stop0004", 'X').await;
    let ids: Vec<i64> = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,activity_id,active_activity_kind,
                                        joined_at,progress,config,schedule_deadline,updated_at)
         values ($1,1,1,'joined','current','redBag','2026-12-01T00:00:01Z','{}','{}',
                     '2026-12-01T00:00:10.123450Z','2026-12-01T00:00:00Z'),
                ($1,2,1,'prepared','missing','lottery',null,'{}','{}',null,'2026-12-01T00:00:00Z'),
                ($1,3,1,'waiting','leftover','lottery',null,null,null,null,'2026-12-01T00:00:00Z'),
                ($1,4,1,'waiting',null,null,null,'{}',null,null,'2026-12-01T00:00:00Z'),
                ($1,5,1,'won',null,null,null,'{\"wins\":1,\"retired\":true}','{}',null,'2026-12-01T00:00:00Z')
         returning id",
    )
    .bind(owner)
    .fetch_all(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into live_lottery_attempts
              (task_id,user_id,window_id,activity_id,task_type,web_rid,status,joined_at,updated_at,prize_quantity)
         values ($1,$2,1,'current','redBag','r','joined','2026-12-01T00:00:02Z','2026-12-01T00:00:00Z',null),
                ($1,$2,1,'previous','redBag','r','won','2026-12-01T00:00:03Z','2026-12-01T00:00:00Z',5),
                ($3,$2,3,'leftover','lottery','r','prepared',null,'2026-12-01T00:00:00Z',null)",
    )
    .bind(ids[0])
    .bind(owner)
    .bind(ids[2])
    .execute(f.db())
    .await
    .unwrap();

    let stop = "manager/stopTask";
    let input = |position: usize| json!({"id":ids[position],"mode":"liveLottery"});
    let joined = f.post(stop, &token, input(0), 200).await;
    assert_eq!(joined["status"], "stopped");
    assert_eq!(joined["joined"], true);
    assert_eq!(joined["scheduleDeadline"], "2026-12-01T00:00:10.12345Z");
    assert!(joined.get("activityId").is_none());
    assert_eq!(f.post(stop, &token, input(0), 200).await, joined);
    f.post(stop, &token, input(1), 500).await;
    assert_eq!(
        f.post(stop, &token, input(2), 200).await["status"],
        "stopped"
    );
    f.post(stop, &token, input(3), 500).await;
    let finished = f.post(stop, &token, input(4), 200).await;
    assert_eq!(finished["status"], "won");
    assert_eq!(finished["progress"]["wins"], 1);

    let task_state: Value = sqlx::query_scalar(
        "select json_agg(json_build_array(status,activity_id,updated_at>'2026-12-01T00:00:00Z',
                                          progress ? 'retired') order by id)
         from live_lottery_tasks where id=any($1)",
    )
    .bind(&ids)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(
        task_state,
        json!([
            ["stopped", null, true, false],
            ["prepared", "missing", false, false],
            ["stopped", null, true, null],
            ["waiting", null, false, false],
            ["won", null, true, false]
        ])
    );
    let attempts: Value = sqlx::query_scalar(
        "select json_agg(json_build_array(status,joined_at,prize_quantity,updated_at>'2026-12-01T00:00:00Z')
                         order by activity_id)
         from live_lottery_attempts where task_id=any($1)",
    )
    .bind(&ids)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(
        attempts,
        json!([
            ["stopped", "2026-12-01T00:00:01+00:00", null, true],
            ["prepared", null, null, false],
            ["won", "2026-12-01T00:00:03+00:00", 5, false]
        ])
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn upgrading_live_run_lookup_preserves_empty_recent_runs_and_owner_fallbacks() {
    let f = Fixture::start().await;
    sqlx::raw_sql(
        "drop index live_lottery_tasks_owner_latest;
         delete from zhisuan_schema_migrations where version=4;",
    )
    .execute(f.db())
    .await
    .unwrap();
    let (owner, token) = f.seed_session("archived01", 'Y').await;
    let (other, other_token) = f.seed_session("archived02", 'Z').await;
    let schedule: i64 = sqlx::query_scalar(
        "insert into local_task_schedules(user_id,name,group_ids,template_id,start_minute,end_minute,enabled)
         values($1,'History','{}',1,0,60,false) returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let selected: i64 = sqlx::query_scalar(
        "with runs as (
             insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message,superseded)
             values ($1,(now() at time zone interval '+08:00')::date,now(),'completed','',false),
                    ($1,(now() at time zone interval '+08:00')::date,now(),'skipped','',false),
                    ($1,(now() at time zone interval '+08:00')::date,now(),'completed','',true)
             returning id,state
         ) insert into live_lottery_tasks(user_id,window_id,template_id,status,schedule_run_id)
         select $2,100,1,'completed',min(id) from runs where state='completed' returning id",
    )
    .bind(schedule)
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status)
         select $1,window_id,1,'completed' from generate_series(101,180) window_id",
    )
    .bind(other)
    .execute(f.db())
    .await
    .unwrap();

    let status = "manager/liveLotteryRunStatus";
    let fallback = f.post(status, &token, json!({}), 200).await;
    assert_eq!(fallback["tasks"][0]["id"], selected);
    let query = json!({"scheduleId":schedule});
    assert!(f.post(status, &token, query.clone(), 200).await.is_null());
    assert!(
        f.post(status, &other_token, query.clone(), 200)
            .await
            .is_null()
    );
    let (first, second) = tokio::join!(zhisuan_api::migrate(f.db()), zhisuan_api::migrate(f.db()));
    first.unwrap();
    second.unwrap();

    let version: i64 =
        sqlx::query_scalar("select count(*) from zhisuan_schema_migrations where version=4")
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(version, 1);
    let indexed: bool =
        sqlx::query_scalar("select to_regclass('live_lottery_tasks_owner_latest') is not null")
            .fetch_one(f.db())
            .await
            .unwrap();
    assert!(indexed);
    assert_eq!(f.post(status, &token, json!({}), 200).await, fallback);
    assert!(f.post(status, &token, query, 200).await.is_null());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn live_run_status_prioritizes_active_tasks_and_counts_receipts_for_the_selected_run() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("status01", 's').await;
    let (other, other_token) = f.seed_session("status02", 't').await;
    let status = "manager/liveLotteryRunStatus";
    assert!(f.post(status, &token, json!({}), 200).await.is_null());
    f.post(status, &token, json!({"scheduleId":"wrong"}), 400)
        .await;
    let schedule: i64 = sqlx::query_scalar(
        "insert into local_task_schedules(user_id,name,group_ids,template_id,start_minute,end_minute,enabled)
         values ($1,'Plans',array['Group'],1,10,20,true) returning id",
    ).bind(owner).fetch_one(f.db()).await.unwrap();
    let today = Utc::now()
        .with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap())
        .date_naive();
    let schedule_run: i64 = sqlx::query_scalar(
        "insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message)
         values ($1,$2,now()+interval '1 hour','running','ready') returning id",
    )
    .bind(schedule)
    .bind(today)
    .fetch_one(f.db())
    .await
    .unwrap();
    let task: i64 = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,batch_id,schedule_run_id,
             schedule_deadline,task_type,progress,rest_template,joined_at)
         values ($1,41,1,'joined',100,$2,now()+interval '1 hour','lottery',$3,
            '{\"config\":{\"taskType\":{\"value\":\"redBag\"}}}',now()) returning id",
    )
    .bind(owner)
    .bind(schedule_run)
    .bind(json!({
        "joined":2,"wins":null,"roundStarted":"2026-12-01T08:00:00.1200+08:00",
        "futureField":true
    }))
    .fetch_one(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,batch_id,schedule_run_id)
         values ($1,42,1,'waiting',100,$2),($3,40,1,'joined',100,null)",
    ).bind(owner).bind(schedule_run).bind(other).execute(f.db()).await.unwrap();
    sqlx::query(
        "insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,task_type,status,web_rid,updated_at,
            joined_at,prize_kind,prize_quantity,gift_unit_diamond,authorized_diamond_cost,confirmed_diamond_cost)
         values ($1,$2,41,'lc','lottery','won','room',now(),now(),'diamond',9007199254740993,null,1,1),
                ($1,$2,41,'rc','redBag','won','room',now(),now(),'gift',3002399751580331,3,1,0),
                ($1,$3,41,'other','lottery','won','room',now(),now(),'diamond',99,null,1,1)",
    ).bind(task).bind(owner).bind(other).execute(f.db()).await.unwrap();
    sqlx::query(
        "with old as (
             insert into live_lottery_tasks(user_id,window_id,template_id,status)
             values ($1,42,1,'stopped') returning id
         ) insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,status,web_rid,
             updated_at,joined_at,prize_kind,prize_quantity)
         select old.id,$1,42,'old-'||n,'won','room',now(),now(),'diamond',99
         from old cross join generate_series(1,200) n",
    )
    .bind(owner)
    .execute(f.db())
    .await
    .unwrap();
    let active = f.post(status, &token, json!({}), 200).await;
    assert_eq!(active["batchId"], 100);
    assert_eq!(active["tasks"].as_array().unwrap().len(), 2);
    let first = &active["tasks"][0];
    assert_eq!(first["id"], task);
    assert_eq!(
        first["progress"],
        json!({
            "joined":2,"wins":0,"rounds":0,"roundJoined":0,"roundWins":0,
            "consecutiveLoss":0,"activeMs":0,"roundStarted":"2026-12-01T08:00:00.12+08:00"
        })
    );
    assert_eq!(first["joined"], true);
    assert_eq!(first["restTaskType"], "redBag");
    assert!(first["scheduleDeadline"].as_str().unwrap().ends_with('Z'));
    assert_eq!(first["lotteryParticipationCount"], 1);
    assert_eq!(first["winningCount"], 1);
    assert_eq!(first["totalDiamonds"], 9_007_199_254_740_993_i64);
    assert_eq!(first["spendDiamond"], 1);
    assert_eq!(first["redBagParticipationCount"], 1);
    assert_eq!(first["redBagWinningCount"], 1);
    assert_eq!(first["redBagTotalDiamonds"], 9_007_199_254_740_993_i64);
    assert_eq!(first["redBagSpendDiamond"], 0);
    let second = &active["tasks"][1];
    assert_eq!(second["windowId"], 42);
    assert!(second.get("progress").is_none());
    assert_eq!(second["lotteryParticipationCount"], 0);
    assert_eq!(second["winningCount"], 0);
    assert_eq!(second["totalDiamonds"], 0);

    let manual: i64 = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status)
         values ($1,43,1,'waiting') returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let mixed = f.post(status, &token, json!({}), 200).await;
    assert_eq!(mixed["tasks"].as_array().unwrap().len(), 3);
    assert!(mixed.get("batchId").is_none());
    assert_eq!(
        f.post(status, &token, json!({"scheduleId":schedule}), 200)
            .await,
        active
    );
    assert!(
        f.post(status, &other_token, json!({"scheduleId":schedule}), 200)
            .await
            .is_null()
    );
    sqlx::query("update live_lottery_tasks set status='stopped' where user_id=$1")
        .bind(owner)
        .execute(f.db())
        .await
        .unwrap();
    let archived = f.post(status, &token, json!({}), 200).await;
    assert_eq!(archived["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(archived["tasks"][0]["id"], manual);
    let scheduled_archived = f
        .post(status, &token, json!({"scheduleId":schedule}), 200)
        .await;
    assert_eq!(scheduled_archived["batchId"], 100);
    assert_eq!(scheduled_archived["tasks"].as_array().unwrap().len(), 2);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn stopping_selected_windows_and_batches_keeps_unrelated_tasks_and_completed_receipts() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("stop0001", 'u').await;
    let (other, other_token) = f.seed_session("stop0002", 'v').await;
    let group: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name) values($1,'Group') returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let windows: Vec<i64> = sqlx::query_scalar(
        "insert into browser_windows(user_id,group_id,name) values($1,$2,'A'),($1,$2,'B'),($1,$2,'C') returning id",
    ).bind(owner).bind(group).fetch_all(f.db()).await.unwrap();
    let tasks: Vec<i64> = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,batch_id,activity_id)
         values ($1,$2,1,'joined',135,'ongoing'),($1,$3,1,'waiting',135,null),
                ($1,$4,1,'waiting',null,null),($5,$2,1,'waiting',135,null) returning id",
    )
    .bind(owner)
    .bind(windows[0])
    .bind(windows[1])
    .bind(windows[2])
    .bind(other)
    .fetch_all(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,status,web_rid,updated_at,joined_at)
         values ($1,$2,$3,'finished','won','r',now(),now()),($1,$2,$3,'ongoing','joined','r',now(),now())",
    ).bind(tasks[0]).bind(owner).bind(windows[0]).execute(f.db()).await.unwrap();
    let selected = "manager/stopSelectedLiveLotteryTasks";
    let stop_batch = "manager/stopLiveLotteryBatch";
    let stop_windows = "manager/stopLiveLotteryWindows";
    f.post(stop_batch, &token, json!({}), 400).await;
    f.post(
        selected,
        &token,
        json!({"batchId":135,"windowIds":[windows[0],windows[0]]}),
        400,
    )
    .await;
    f.post(
        selected,
        &token,
        json!({"batchId":135,"windowIds":[windows[0],windows[2]]}),
        404,
    )
    .await;
    f.post(
        stop_windows,
        &other_token,
        json!({"windowIds":[windows[2]]}),
        404,
    )
    .await;
    let first = f
        .post(
            selected,
            &token,
            json!({"batchId":135,"windowIds":[windows[0]]}),
            200,
        )
        .await;
    assert_eq!(first["batchId"], 135);
    assert_eq!(first["tasks"][0]["status"], "stopped");
    assert_eq!(first["tasks"][0]["winningCount"], 1);
    assert_eq!(first["tasks"][1]["status"], "waiting");
    let completed: Vec<String> = sqlx::query_scalar(
        "select status from live_lottery_attempts where task_id=$1 order by activity_id",
    )
    .bind(tasks[0])
    .fetch_all(f.db())
    .await
    .unwrap();
    assert_eq!(completed, ["won", "stopped"]);

    let windows_stopped = f
        .post(stop_windows, &token, json!({"windowIds":[windows[2]]}), 200)
        .await;
    assert_eq!(windows_stopped["taskIds"], json!([tasks[2]]));
    assert_eq!(
        f.post(stop_windows, &token, json!({"windowIds":[windows[2]]}), 200)
            .await["taskIds"],
        json!([])
    );
    let batch = f
        .post(stop_batch, &token, json!({"batchId":135}), 200)
        .await;
    assert_eq!(batch["tasks"][1]["status"], "stopped");
    assert_eq!(
        f.post(stop_batch, &token, json!({"batchId":135}), 200)
            .await,
        batch
    );
    f.post(stop_batch, &token, json!({"batchId":136}), 404)
        .await;
    let other_state: String =
        sqlx::query_scalar("select status from live_lottery_tasks where id=$1")
            .bind(tasks[3])
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(other_state, "waiting");
    f.database.finish().await;
}
