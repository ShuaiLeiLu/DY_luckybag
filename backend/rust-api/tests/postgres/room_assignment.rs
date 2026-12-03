use super::*;

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn legacy_room_lookup_works_while_its_task_row_is_locked() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("oldroom", 'U').await;
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{"externalId":"g","windows":[{"externalId":"w","name":"W"}]}]}),
            200,
        )
        .await;
    let window = catalog[0]["windows"][0]["id"].as_i64().unwrap();
    let config = json!({"taskType":{"value":"lottery"},"lotteryBagScope":"freeOnly"});
    let template = f
        .post(
            "lottery/taskTemplateSave",
            &token,
            json!({"name":"旧任务模板","payload":config}),
            200,
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let task: i64 = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,config)
         values($1,$2,$3,'waiting',$4) returning id",
    )
    .bind(owner)
    .bind(window)
    .bind(template)
    .bind(&config)
    .fetch_one(f.db())
    .await
    .unwrap();
    f.post(
        "v2/addLiveRoom",
        &token,
        json!({"lotteryList":[{
            "lotteryId":"9001","webRid":"123","roomId":"345",
            "endTime":Utc::now().timestamp()+180,"type":3
        }]}),
        200,
    )
    .await;
    let mut lock = f.db().begin().await.unwrap();
    sqlx::query("select id from live_lottery_tasks where id=$1 for update")
        .bind(task)
        .fetch_one(&mut *lock)
        .await
        .unwrap();
    let mut request = json!({
        "windowId":window,"templateId":template,"fansClubLottery":true,"redBagSpend":true
    });
    let legacy = tokio::time::timeout(
        std::time::Duration::from_secs(3),
        f.post("manager/assignRoom", &token, request.clone(), 200),
    )
    .await
    .expect("legacy matching waited on the task lock");
    assert_eq!(legacy["status"], "STRICT_MATCH");
    assert_eq!(legacy["room"]["lotteryId"], "9001");
    assert!(legacy.get("assignmentKey").is_none());
    let saved: Option<Value> =
        sqlx::query_scalar("select match_assignment from live_lottery_tasks where id=$1")
            .bind(task)
            .fetch_one(&mut *lock)
            .await
            .unwrap();
    assert!(saved.is_none());
    lock.commit().await.unwrap();

    request["liveTaskId"] = json!(task);
    request["trackAssignment"] = json!(true);
    request["phase"] = json!("main");
    request["taskType"] = json!("lottery");
    let tracked = f.post("manager/assignRoom", &token, request, 200).await;
    assert_eq!(tracked["status"], "STRICT_MATCH");
    assert_eq!(tracked["room"], legacy["room"]);
    let saved: Value =
        sqlx::query_scalar("select match_assignment from live_lottery_tasks where id=$1")
            .bind(task)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert!(!tracked["assignmentKey"].as_str().unwrap().is_empty());
    assert_eq!(saved["key"], tracked["assignmentKey"]);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn assignment_validates_the_original_snapshots_and_returns_obsolete_phases_early() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("matchlegacy", 'a').await;
    let group: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name) values($1,'Test') returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let windows: Vec<i64> = sqlx::query_scalar(
        "insert into browser_windows(user_id,group_id,name)
         select $1,$2,i::text from generate_series(1,6) i returning id",
    )
    .bind(owner)
    .bind(group)
    .fetch_all(f.db())
    .await
    .unwrap();
    let ids: Vec<i64> = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,config,progress,
                                        rest_template,active_rest_template,match_assignment)
         values ($1,$2,1,'waiting','[]','{}',null,null,null),
                ($1,$3,1,'waiting','[]',jsonb_build_object('afterDrawUntil',now()+interval '1 hour'),null,null,null),
                ($1,$4,1,'waiting','[]','{}',null,null,
                     jsonb_build_object('key','accepted','activityId','r','webRid','w','roomId','room',
                                        'endTime',extract(epoch from now())::bigint+60,'accepted',true)),
                ($1,$5,1,'waiting','{}','{\"joined\":\"bad\"}',null,null,null),
                ($1,$6,1,'waiting','{}','{\"resumeAt\":\"bad\"}',null,null,null),
                ($1,$7,1,'waiting','{\"taskType\":{\"value\":\"lottery\"}}',
                     jsonb_build_object('resumeAt',now()+interval '1 hour','fill',jsonb_build_object('taskType','redBag')),
                     '{\"name\":\"temporary\",\"config\":{\"taskType\":{\"value\":\"redBag\"}}}','null',null)
         returning id",
    )
    .bind(owner)
    .bind(windows[0])
    .bind(windows[1])
    .bind(windows[2])
    .bind(windows[3])
    .bind(windows[4])
    .bind(windows[5])
    .fetch_all(f.db())
    .await
    .unwrap();
    let route = "manager/assignRoom";
    let request =
        |index: usize| json!({"windowId":windows[index],"liveTaskId":ids[index],"templateId":1});
    f.post(route, &token, request(0), 400).await;
    f.post(route, &token, request(2), 400).await;
    for (index, field, value) in [
        (0, "phase", json!("rest")),
        (1, "trackAssignment", json!(false)),
        (2, "trackAssignment", json!(true)),
    ] {
        let mut input = request(index);
        input[field] = value;
        assert_eq!(
            f.post(route, &token, input, 200).await,
            json!({"requestId":windows[index].to_string(),"status":"NO_MATCH"})
        );
    }
    for index in [3, 4] {
        for track in [true, false] {
            let mut input = request(index);
            input["trackAssignment"] = json!(track);
            f.post(route, &token, input, 500).await;
        }
    }
    let mut fill = request(5);
    fill["phase"] = json!("rest");
    fill["taskType"] = json!("redBag");
    assert_eq!(
        f.post(route, &token, fill.clone(), 200).await["status"],
        "NO_MATCH"
    );
    fill["trackAssignment"] = json!(true);
    let missing = f.post(route, &token, fill, 200).await;
    assert_eq!(missing["status"], "NO_MATCH");
    assert_eq!(missing["autoPauseLive"], false);
    let stored: String =
        sqlx::query_scalar("select progress->>'matchMessage' from live_lottery_tasks where id=$1")
            .bind(ids[5])
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(stored, missing["message"].as_str().unwrap());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn tracked_assignment_rechecks_the_deadline_after_locking_the_task() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("matchdeadline", 'a').await;
    let window: i64 = sqlx::query_scalar(
        "with g as (insert into browser_groups(user_id,name) values($1,'Test') returning id)
         insert into browser_windows(user_id,group_id,name)
         select $1,id,'Window' from g returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let deadline = Utc::now() + chrono::TimeDelta::seconds(1);
    let id: i64 = sqlx::query_scalar(
        "insert into live_lottery_tasks
            (user_id,window_id,template_id,status,config,progress,schedule_deadline)
         values ($1,$2,1,'waiting','{\"taskType\":{\"value\":\"lottery\"}}','{}',$3) returning id",
    )
    .bind(owner)
    .bind(window)
    .bind(deadline)
    .fetch_one(f.db())
    .await
    .unwrap();
    let mut lock = f.db().begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar(
        "select pg_backend_pid() from live_lottery_tasks where id=$1 for update",
    )
    .bind(id)
    .fetch_one(&mut *lock)
    .await
    .unwrap();
    tokio::join!(
        f.post(
            "manager/assignRoom",
            &token,
            json!({"windowId":window,"liveTaskId":id,"templateId":1,"trackAssignment":true}),
            409
        ),
        async {
            use std::time::Duration;
            tokio::time::timeout(Duration::from_secs(3), async {
                loop {
                    let waiting: bool = sqlx::query_scalar(
                        "select exists(select 1 from pg_stat_activity where $1=any(pg_blocking_pids(pid)))",
                    )
                    .bind(pid)
                    .fetch_one(f.db())
                    .await
                    .unwrap();
                    if waiting {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }).await.unwrap();
            let remaining = (deadline - Utc::now()).to_std().unwrap_or_default();
            tokio::time::sleep(remaining + Duration::from_millis(5)).await;
            lock.commit().await.unwrap();
        }
    );
    let stored: Option<Value> =
        sqlx::query_scalar("select match_assignment from live_lottery_tasks where id=$1")
            .bind(id)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert!(stored.is_none());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn collected_hit_rate_preserves_derived_bounds_missing_data_and_adjustment() {
    let f = Fixture::start().await;
    let (_, token) = f.seed_session("matching05", 'J').await;
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{"externalId":"g","windows":[{"externalId":"w","name":"W"}]}]}),
            200,
        )
        .await;
    let window = &catalog[0]["windows"][0]["id"];
    let mut config = json!({
        "taskType":{"value":"lottery"}, "lotteryBagScope":"freeOnly",
        "hitRate":{"enabled":true,"value":0.5}
    });
    let strict = f
        .post(
            "lottery/taskTemplateSave",
            &token,
            json!({"name":"初筛","payload":config}),
            200,
        )
        .await;
    config["allowAdjustment"] = json!({"enabled":true});
    let adjusted = f
        .post(
            "lottery/taskTemplateSave",
            &token,
            json!({"name":"初筛与调剂","payload":config}),
            200,
        )
        .await;
    let end = Utc::now().timestamp() + 180;
    f.post("v2/addLiveRoom", &token, json!({"lotteryList":[
        {"lotteryId":"low","webRid":"A","endTime":end,"type":3,"hitRate":0,"luckyCount":9,"joinTotal":9,"prizeCount":300},
        {"lotteryId":"derived","webRid":"B","endTime":end,"type":3,"luckyCount":3,"joinTotal":4,"prizeCount":200},
        {"lotteryId":"boundary","webRid":"C","endTime":end,"type":3,"hitRate":0.5,"prizeCount":100},
        {"lotteryId":"unknown","webRid":"D","endTime":end,"type":3}
    ]}), 200).await;

    let route = "manager/assignRoom";
    let mut request = json!({"windowId":window,"templateId":strict["id"]});
    let derived = f.post(route, &token, request.clone(), 200).await;
    assert_eq!(derived["status"], "STRICT_MATCH");
    assert_eq!(derived["room"]["lotteryId"], "derived");
    request["skippedActivityIds"] = json!(["derived"]);
    let boundary = f.post(route, &token, request.clone(), 200).await;
    assert_eq!(boundary["status"], "STRICT_MATCH");
    assert_eq!(boundary["room"]["lotteryId"], "boundary");

    request["skippedActivityIds"] = json!(["derived", "boundary"]);
    let unknown = f.post(route, &token, request.clone(), 200).await;
    assert_eq!(unknown["status"], "NO_MATCH");
    assert_eq!(unknown["message"], "活动详情缺少本次筛选所需数据");

    request["skippedActivityIds"] = json!(["derived", "boundary", "unknown"]);
    let missing = f.post(route, &token, request.clone(), 200).await;
    assert_eq!(missing["status"], "NO_MATCH");
    assert_eq!(missing["message"], "暂无符合条件的直播间");

    request["templateId"] = adjusted["id"].clone();
    let fallback = f.post(route, &token, request, 200).await;
    assert_eq!(fallback["status"], "ADJUSTED_MATCH");
    assert_eq!(fallback["room"]["lotteryId"], "low");
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn existing_assignments_keep_time_bounds_and_ranking_after_index_upgrade() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("matching04", 'I').await;
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{"externalId":"g","windows":[{"externalId":"w","name":"W"}]}]}),
            200,
        )
        .await;
    let window = catalog[0]["windows"][0]["id"].as_i64().unwrap();
    let template = f
        .post(
            "lottery/taskTemplateSave",
            &token,
            json!({
                "name":"时间筛选",
                "payload":{
                    "taskType":{"value":"lottery"},
                    "lotteryBagScope":"freeOnly",
                    "smallRemainTimeSeconds":{"enabled":true},
                    "smallRemainMinTimeSeconds":{"value":100},
                    "smallRemainMaxTimeSeconds":{"value":250},
                    "selectLiveRoom":{"value":1},
                }
            }),
            200,
        )
        .await["id"]
        .as_i64()
        .unwrap();
    let now = Utc::now().timestamp();
    f.post(
        "v2/addLiveRoom",
        &token,
        json!({"lotteryList":[
            {"lotteryId":"near-b","webRid":"20","roomId":"320","endTime":now+180,"type":3,"prizeCount":60,"luckyCount":3},
            {"lotteryId":"near-a","webRid":"10","roomId":"310","endTime":now+180,"type":3,"prizeCount":60,"luckyCount":3},
            {"lotteryId":"later","webRid":"11","roomId":"311","endTime":now+400,"type":3,"prizeCount":5000,"luckyCount":3}
        ]}),
        200,
    )
    .await;
    f.post(
        "diagnostics/set",
        &token,
        json!({"value":{"closeBrowserWhenNoMatch":true}}),
        200,
    )
    .await;
    sqlx::raw_sql(
        "drop index collected_bag_rooms_match_time;
         drop index collected_bag_rooms_room_lookup;
         create index collected_bag_rooms_lookup on collected_bag_rooms(user_id,kind,web_rid,end_time);
         create index collected_bag_rooms_online on collected_bag_rooms(user_id,web_rid,end_time);
         delete from zhisuan_schema_migrations where version=2;",
    )
    .execute(f.db())
    .await
    .unwrap();

    let route = "manager/assignRoom";
    let selection = json!({"windowId":window,"templateId":template});
    let previous = f.post(route, &token, selection.clone(), 200).await;
    assert_eq!(previous["room"]["lotteryId"], "near-a");

    zhisuan_api::migrate(f.db()).await.unwrap();
    zhisuan_api::migrate(f.db()).await.unwrap();
    let applied: Vec<i64> =
        sqlx::query_scalar("select version from zhisuan_schema_migrations order by version")
            .fetch_all(f.db())
            .await
            .unwrap();
    assert_eq!(applied, [1, 2, 3, 4, 5]);
    let indexes: Vec<String> = sqlx::query_scalar(
        "select indexname from pg_indexes where schemaname=current_schema()
         and tablename='collected_bag_rooms' order by indexname",
    )
    .fetch_all(f.db())
    .await
    .unwrap();
    assert_eq!(
        indexes,
        [
            "collected_bag_rooms_match_time",
            "collected_bag_rooms_pkey",
            "collected_bag_rooms_room_lookup",
        ],
    );
    let rows: i64 = sqlx::query_scalar("select count(*) from collected_bag_rooms where user_id=$1")
        .bind(owner)
        .fetch_one(f.db())
        .await
        .unwrap();
    assert_eq!(rows, 3);
    assert_eq!(f.post(route, &token, selection, 200).await, previous);
    let selection = json!({
        "windowId":window, "templateId":template, "skippedActivityIds":["near-a","near-b"]
    });
    let missing = f.post(route, &token, selection, 200).await;
    assert_eq!(missing["status"], "NO_MATCH");
    assert!(missing.get("closeBrowserWhenNoMatch").is_none());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn matching_honors_criteria_and_phase_keys_and_filters_occupied_rooms() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("matching01", 'F').await;
    let (_, other) = f.seed_session("matching02", 'G').await;
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{"externalId":"g","windows":[
                {"externalId":"w1","name":"A"},{"externalId":"w2","name":"B"}
            ]}]}),
            200,
        )
        .await;
    let first = catalog[0]["windows"][0]["id"].as_i64().unwrap();
    let second = catalog[0]["windows"][1]["id"].as_i64().unwrap();
    let lottery=f.post("lottery/taskTemplateSave",&token,json!({"name":"待匹配","payload":{
        "taskType":{"value":"lottery"},"lotteryBagScope":"freeOnly","hitRate":{"enabled":true,"value":0.1},
        "smallMiniMumPackageSize":{"enabled":true,"value":2},"beforeJoinWait":{"enabled":true},
        "beforeJoinWaitMinSeconds":{"value":1},"beforeJoinWaitMaxSeconds":{"value":4},
        "secondInspect":{"enabled":true,"free":0.04,"paid":0.15}
    }}),200).await["id"].as_i64().unwrap();
    let now = Utc::now().timestamp();
    let end = now + 180;
    f.post("v2/addLiveRoom",&token,json!({"lotteryList":[
        {"lotteryId":"hi","webRid":"A","roomId":"internal-A","endTime":end,"type":3,"luckyCount":3,"joinTotal":12,"prizeCount":1001},
        {"lotteryId":"small","webRid":"B","roomId":"internal-B","endTime":end,"type":3,"luckyCount":3,"hitRate":0.3,"prizeCount":99},
        {"lotteryId":"paid","webRid":"C","roomId":"internal-C","endTime":end,"type":8,"luckyCount":5,"hitRate":0.3,"prizeCount":4000},
        {"lotteryId":"unknown","webRid":"D","roomId":"internal-D","endTime":end,"type":3,"luckyCount":3}
    ]}),200).await;
    f.post("diagnostics/set",&token,json!({"value":{
        "autoPauseLive":false,"closeBrowserWhenNoMatch":true,"closeBrowserAfterBagOpen":true,
        "lotteryRoomLoadTimeoutSeconds":8,"lotteryFindTimeoutSeconds":9,"insufficientBalanceAction":"off"
    }}),200).await;
    let route = "manager/assignRoom";
    let selection = json!({"windowId":first,"templateId":lottery});
    f.post(route, &other, selection.clone(), 404).await;
    let direct = f.post(route, &token, selection, 200).await;
    assert_eq!(direct["status"], "STRICT_MATCH");
    assert_eq!(direct["room"]["lotteryId"], "hi");
    assert_eq!(direct["lotteryScope"], "freeOnly");
    assert_eq!(direct["beforeJoinWait"], json!({"minimum":1,"maximum":4}));
    assert_eq!(direct["secondInspectMinimum"], 0.04);
    assert_eq!(direct["roomLoadTimeoutSeconds"], 8);
    assert_eq!(direct["lotteryFindTimeoutSeconds"], 9);
    assert_eq!(direct["autoPauseLive"], false);
    assert_eq!(direct["closeBrowserAfterBagOpen"], true);
    assert_eq!(direct["disableBalanceCheck"], true);
    assert!(direct.get("assignmentKey").is_none());
    f.post(
        route,
        &token,
        json!({"windowId":first,"templateId":lottery,"skippedActivityIds":[false]}),
        400,
    )
    .await;
    let task = f
        .post(
            "manager/startTask",
            &token,
            json!({"mode":"liveLottery","windowId":first,"templateId":lottery,"continuous":true}),
            200,
        )
        .await;
    let task_id = task["id"].as_i64().unwrap();
    let mut request =
        json!({"windowId":first,"templateId":lottery,"liveTaskId":task_id,"trackAssignment":true});
    let early_no_match = json!({"requestId":first.to_string(),"status":"NO_MATCH"});
    request["templateRevision"] = json!(1);
    assert_eq!(
        f.post(route, &token, request.clone(), 200).await,
        early_no_match
    );
    request.as_object_mut().unwrap().remove("templateRevision");

    sqlx::query(
        "insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,web_rid,end_time,status,updated_at)
         values($1,$2,$3,'hi','A',$4,'stopped',now())",
    ).bind(task_id).bind(owner).bind(second).bind(end).execute(f.db()).await.unwrap();
    let live = f.post(route, &token, request.clone(), 200).await;
    assert_eq!(live["room"]["lotteryId"], "small");
    let key = live["assignmentKey"].as_str().unwrap();
    assert_eq!(key.len(), 32);
    let stored: Value =
        sqlx::query_scalar("select match_assignment from live_lottery_tasks where id=$1")
            .bind(task_id)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(stored["key"], key);
    assert_eq!(stored["activityId"], "small");
    sqlx::query("update live_lottery_tasks set match_assignment=match_assignment||'{\"accepted\":true}' where id=$1")
        .bind(task_id).execute(f.db()).await.unwrap();
    assert_eq!(
        f.post(route, &token, request.clone(), 200).await,
        early_no_match
    );
    sqlx::query("update live_lottery_tasks set match_assignment=null where id=$1")
        .bind(task_id)
        .execute(f.db())
        .await
        .unwrap();
    request["skippedActivityIds"] = json!(["small"]);
    let no_match = f.post(route, &token, request, 200).await;
    assert_eq!(no_match["status"], "NO_MATCH");
    assert_eq!(no_match["autoPauseLive"], false);
    assert_eq!(no_match["message"], "活动详情缺少本次筛选所需数据");
    assert_eq!(no_match["closeBrowserWhenNoMatch"], true);
    assert_eq!(
        f.post(
            "manager/liveLotteryStatus",
            &token,
            json!({"id":task_id}),
            200
        )
        .await["progress"]["matchMessage"],
        no_match["message"]
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn red_bag_matching_adjusts_only_when_core_identity_is_still_eligible() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("matching03", 'H').await;
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{"externalId":"g","windows":[{"externalId":"w","name":"W"}]}]}),
            200,
        )
        .await;
    let window = catalog[0]["windows"][0]["id"].as_i64().unwrap();
    let payload = json!({
        "taskType":{"value":"redBag"},"redBagRange":"gift","redBagSubTypes":["common_gift"],
        "allowAdjustment":{"enabled":true},"redBagTotalDiamonds":{"enabled":true,"value":50,"max":100},
        "redBagGrabFirst":{"enabled":true,"value":75}
    });
    let end = Utc::now().timestamp() + 150;
    f.post("v2/addLiveRoom",&token,json!({"redBagList":[
        {"redBagId":"gift","webRid":"a","roomId":"A","endTime":end,"type":2,"redBagSubType":"common_gift","prizeCount":40},
        {"redBagId":"other","webRid":"b","roomId":"B","endTime":end,"type":1,"redBagSubType":"common_diamond","prizeCount":80}
    ]}),200).await;
    sqlx::query(
        "update collected_bag_rooms set lottery_type=case activity_id when 'gift' then 2 else 1 end,
         red_bag=case activity_id when 'gift' then red_bag-'type' else red_bag end where user_id=$1",
    )
    .bind(owner)
    .execute(f.db())
    .await
    .unwrap();
    for (value, expected) in [
        (json!(75), Some(75.0)),
        (json!("-Infinity"), Some(-f64::MAX)),
        (json!("Infinity"), None),
        (json!("invalid"), None),
    ] {
        let mut options = payload.clone();
        options["redBagGrabFirst"]["value"] = value;
        let template = f
            .post(
                "lottery/taskTemplateSave",
                &token,
                json!({"name":"红包","payload":options}),
                200,
            )
            .await["id"]
            .as_i64()
            .unwrap();
        let result = f
            .post(
                "manager/assignRoom",
                &token,
                json!({"windowId":window,"templateId":template}),
                200,
            )
            .await;
        assert_eq!(result["status"], "ADJUSTED_MATCH");
        assert_eq!(result["room"]["redBagId"], "gift");
        assert_eq!(result["room"]["type"], 2.0);
        assert_eq!(result["redBagPanelMaxRemaining"].as_f64(), expected);
    }
    f.database.finish().await;
}
