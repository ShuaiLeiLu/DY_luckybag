use chrono::{TimeDelta, Timelike};

use super::*;

const SAVED: &str = "taskSchedules/save";
const ENABLED: &str = "taskSchedules/setEnabled";
const CLAIM: &str = "taskSchedules/liveDispatch";

struct Existing {
    owner: i64,
    token: String,
    template: i64,
    group: i64,
    windows: Vec<i64>,
}

async fn setup(f: &Fixture, username: &str, fill: char) -> Existing {
    let (owner, token) = f.seed_session(username, fill).await;
    let t = f
        .post(
            "lottery/taskTemplateSave",
            &token,
            json!({"name":"模板","payload":{"taskType":{"value":"lottery"}}}),
            200,
        )
        .await;
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{"externalId":"same","name":"A < QA","windows":[
                {"externalId":"x1","name":"X1","seq":1},{"externalId":"x2","name":"X2","seq":2}
            ]}]}),
            200,
        )
        .await;
    let group = catalog[0]["id"].as_i64().unwrap();
    let windows = catalog[0]["windows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["id"].as_i64().unwrap())
        .collect();
    Existing {
        owner,
        token,
        template: t["id"].as_i64().unwrap(),
        group,
        windows,
    }
}

fn minutes(at: chrono::DateTime<Utc>, offset: i64) -> String {
    let at = at.with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap())
        + TimeDelta::minutes(offset);
    format!("{:02}:{:02}", at.hour(), at.minute())
}

async fn post_header(
    f: &Fixture,
    path: &str,
    token: &str,
    body: Value,
    want: u16,
) -> (Value, Option<i64>) {
    let response = f
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/{path}"))
                .header("authorization", format!("Bearer {token}"))
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status().as_u16(), want);
    let header = response
        .headers()
        .get("x-zhisuan-stopped-schedule-run")
        .map(|value| value.to_str().unwrap().parse().unwrap());
    let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
        .await
        .unwrap();
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    (data["data"].clone(), header)
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn dispatch_attaches_ordered_collection_sources_only_to_each_runs_first_active_task() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule009", 'H').await;
    let extra: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name) values ($1,'Extra') returning id",
    )
    .bind(user.owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let third: (i64, String) = sqlx::query_as(
        "insert into browser_windows(user_id,group_id,name) values ($1,$2,'Third')
         returning id,profile_id::text",
    )
    .bind(user.owner)
    .bind(extra)
    .fetch_one(f.db())
    .await
    .unwrap();
    let original_profiles: Vec<String> = sqlx::query_scalar(
        "select profile_id::text from browser_windows where user_id=$1 and group_id=$2 order by id",
    )
    .bind(user.owner)
    .bind(user.group)
    .fetch_all(f.db())
    .await
    .unwrap();
    let runs: Vec<i64> = sqlx::query_scalar(
        "with plans as (
             insert into local_task_schedules(user_id,name,group_ids,template_id,
                 start_minute,end_minute,enabled,browser_group_ids)
             values ($1,'Both groups','{}',$2,0,1,false,array[$3,$4]),
                    ($1,'Deleted sources','{}',$2,0,1,false,array[9223372036854775807::bigint])
             returning id
         ) insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message,live_dispatch_until)
         select id,current_date,now()+interval '1 hour','running','',now()+interval '1 minute'
         from plans order by id returning id",
    )
    .bind(user.owner)
    .bind(user.template)
    .bind(extra)
    .bind(user.group)
    .fetch_all(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,schedule_run_id)
         values ($1,$2,$3,'stopped',$4),($1,$5,$3,'waiting',$6),
                ($1,$7,$3,'prepared',$4),($1,$2,$3,'joined',$4)",
    )
    .bind(user.owner)
    .bind(user.windows[0])
    .bind(user.template)
    .bind(runs[0])
    .bind(third.0)
    .bind(runs[1])
    .bind(user.windows[1])
    .execute(f.db())
    .await
    .unwrap();

    let reply = f.post(CLAIM, &user.token, json!({}), 200).await;
    let rows = reply.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["windowId"], third.0);
    assert_eq!(rows[0]["collectionProfileIds"], json!([]));
    assert_eq!(rows[0]["collectionExternalIds"], json!([]));
    assert_eq!(rows[1]["windowId"], user.windows[1]);
    assert_eq!(rows[1]["collectionExternalIds"], json!(["", "x1", "x2"]));
    assert_eq!(
        rows[1]["collectionProfileIds"],
        json!([third.1, original_profiles[0], original_profiles[1]])
    );
    assert_eq!(rows[2]["windowId"], user.windows[0]);
    assert!(rows[2].get("collectionProfileIds").is_none());
    assert!(rows[2].get("collectionExternalIds").is_none());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn schedule_mutations_preserve_revisions_validate_ownership_and_acknowledge_stopped_runs() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule001", 'y').await;
    let other = setup(&f, "schedule002", 'z').await;
    let now = Utc::now();
    let mut input = json!({"name":"Current","browserGroupIds":[user.group,user.group],"templateId":user.template,
        "startTime":minutes(now,-5),"endTime":minutes(now,20),"enabled":false});
    let invalid = json!({"name":"Other","browserGroupIds":[other.group],"templateId":user.template,
        "startTime":"12:00","endTime":"13:00"});
    f.post(SAVED, &user.token, invalid, 400).await;
    let saved = f.post(SAVED, &user.token, input.clone(), 200).await;
    let id = saved[0]["id"].as_i64().unwrap();
    assert_eq!(saved[0]["browserGroupIds"], json!([user.group]));
    assert_eq!(saved[0]["state"], "disabled");
    f.post(ENABLED, &other.token, json!({"id":id,"enabled":true}), 404)
        .await;
    let enabled = f
        .post(ENABLED, &user.token, json!({"id":id,"enabled":true}), 200)
        .await;
    assert_eq!(enabled[0]["state"], "running");
    assert_eq!(enabled[0]["revision"], 2);
    assert_eq!(enabled[0]["liveWindowCount"], 2);
    let run: i64 =
        sqlx::query_scalar("select id from local_task_schedule_runs where schedule_id=$1")
            .bind(id)
            .fetch_one(f.db())
            .await
            .unwrap();
    input["enabled"] = json!(true);
    f.post(SAVED, &user.token, input.clone(), 409).await;
    input["id"] = json!(id);
    input["revision"] = json!(1);
    f.post(SAVED, &user.token, input.clone(), 409).await;
    input["revision"] = json!(2);
    input["name"] = json!("Extended");
    input["endTime"] = json!(minutes(now, 25));
    let (edited, stopped) = post_header(&f, SAVED, &user.token, input, 200).await;
    assert!(stopped.is_none());
    assert_eq!(edited[0]["revision"], 3);
    let matched:i64=sqlx::query_scalar("select count(*) from live_lottery_tasks t join local_task_schedule_runs r on r.id=t.schedule_run_id where r.id=$1 and r.deadline_at=t.schedule_deadline and t.status='waiting'")
        .bind(run).fetch_one(f.db()).await.unwrap();
    assert_eq!(matched, 2);

    let (disabled, stopped) = post_header(
        &f,
        ENABLED,
        &user.token,
        json!({"id":id,"enabled":false}),
        200,
    )
    .await;
    assert_eq!(stopped, Some(run));
    assert_eq!(disabled[0]["message"], "计划已禁用");
    let stopped_tasks: i64 = sqlx::query_scalar(
        "select count(*) from live_lottery_tasks where schedule_run_id=$1 and status='stopped'",
    )
    .bind(run)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(stopped_tasks, 2);
    f.post("taskSchedules/remove", &other.token, json!({"id":id}), 404)
        .await;
    assert_eq!(
        f.post("taskSchedules/remove", &user.token, json!({"id":id}), 200)
            .await,
        json!([])
    );
    assert_eq!(sqlx::query_scalar::<_,i64>("select count(*) from live_lottery_tasks where user_id=$1 and schedule_run_id is null and status='stopped'")
        .bind(user.owner).fetch_one(f.db()).await.unwrap(),2);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn overlapping_schedule_edits_and_toggles_leave_plans_unchanged() {
    let f = Fixture::start().await;
    let user = setup(&f, "scheduleoverlap01", 'J').await;
    let now = Utc::now();
    let plan = |name, start, end, enabled| {
        json!({"name":name,"browserGroupIds":[user.group],"templateId":user.template,
            "startTime":minutes(now,start),"endTime":minutes(now,end),"enabled":enabled})
    };
    let anchor = f
        .post(SAVED, &user.token, plan("Anchor", 180, 200, true), 200)
        .await;
    let anchor_id = anchor[0]["id"].clone();
    let mut touching = plan("Touching", 200, 220, true);
    f.post(SAVED, &user.token, touching.clone(), 200).await;
    let before = f
        .post(SAVED, &user.token, plan("Overlap", 190, 200, false), 200)
        .await;
    let find = |name: &str| {
        before
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["name"] == name)
            .unwrap()
    };
    let overlap_id = find("Overlap")["id"].clone();
    touching["id"] = find("Touching")["id"].clone();
    touching["revision"] = find("Touching")["revision"].clone();
    touching["startTime"] = json!(minutes(now, 199));
    f.post(SAVED, &user.token, touching, 409).await;
    f.post(
        ENABLED,
        &user.token,
        json!({"id":overlap_id,"enabled":true}),
        409,
    )
    .await;
    assert_eq!(
        f.post("taskSchedules/list", &user.token, json!({}), 200)
            .await,
        before
    );

    f.post(
        ENABLED,
        &user.token,
        json!({"id":anchor_id,"enabled":false}),
        200,
    )
    .await;
    let enabled = f
        .post(
            ENABLED,
            &user.token,
            json!({"id":overlap_id,"enabled":true}),
            200,
        )
        .await;
    let overlap = enabled
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"] == overlap_id)
        .unwrap();
    assert_eq!(overlap["revision"], 2);
    assert_eq!(overlap["enabled"], true);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn unchanged_schedule_toggle_does_not_wait_for_an_owner_lock() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule012", 'L').await;
    let saved = f
        .post(
            SAVED,
            &user.token,
            json!({"name":"Unchanged","browserGroupIds":[user.group],"templateId":user.template,
                "startTime":"10:00","endTime":"12:00","enabled":false}),
            200,
        )
        .await;
    let mut owner_lock = f.db().begin().await.unwrap();
    sqlx::query("select id from users where id=$1 for no key update")
        .bind(user.owner)
        .execute(&mut *owner_lock)
        .await
        .unwrap();
    let reply = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        post_header(
            &f,
            ENABLED,
            &user.token,
            json!({"id":saved[0]["id"],"enabled":false}),
            200,
        ),
    )
    .await;
    owner_lock.rollback().await.unwrap();
    let (unchanged, stopped) = reply.expect("reading an unchanged plan must not wait");
    assert_eq!(unchanged, saved);
    assert_eq!(stopped, None);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn scheduler_waits_only_for_owners_with_a_run_to_start() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule013", 'M').await;
    let saved = f
        .post(
            SAVED,
            &user.token,
            json!({"name":"Current","browserGroupIds":[user.group],"templateId":user.template,
                "startTime":"10:00","endTime":"12:00","enabled":false}),
            200,
        )
        .await;
    let schedule = saved[0]["id"].as_i64().unwrap();
    sqlx::query("update local_task_schedules set enabled=true where id=$1")
        .bind(schedule)
        .execute(f.db())
        .await
        .unwrap();
    let now: chrono::DateTime<Utc> = "2026-12-01T02:00:00Z".parse().unwrap();
    let last = Some(now - TimeDelta::seconds(1));
    sqlx::query(
        "insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message)
         values($1,'2026-12-01',$2,'skipped','already handled')",
    )
    .bind(schedule)
    .bind(now + TimeDelta::hours(2))
    .execute(f.db())
    .await
    .unwrap();
    let hold_owner = async || {
        let mut tx = f.db().begin().await.unwrap();
        sqlx::query("select id from users where id=$1 for no key update")
            .bind(user.owner)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx
    };
    let locked = hold_owner().await;
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        zhisuan_api::reconcile_schedules(f.db(), last, now),
    )
    .await;
    locked.rollback().await.unwrap();
    result
        .expect("the existing run should avoid locking its owner")
        .unwrap();
    let rows = async || {
        sqlx::query_as::<_, (String, String, i64)>(
            "select r.state,r.message,(select count(*) from live_lottery_tasks l where l.schedule_run_id=r.id)
             from local_task_schedule_runs r where r.schedule_id=$1 and not r.superseded",
        )
        .bind(schedule)
        .fetch_one(f.db())
        .await
        .unwrap()
    };
    assert_eq!(
        rows().await,
        ("skipped".into(), "already handled".into(), 0)
    );

    sqlx::query("update local_task_schedule_runs set superseded=true where schedule_id=$1")
        .bind(schedule)
        .execute(f.db())
        .await
        .unwrap();
    {
        let locked = hold_owner().await;
        let start = zhisuan_api::reconcile_schedules(f.db(), last, now);
        tokio::pin!(start);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), &mut start)
                .await
                .is_err()
        );
        locked.rollback().await.unwrap();
        start.await.unwrap();
    }
    assert_eq!(
        rows().await,
        ("running".into(), "等待桌面接收直播计划".into(), 2),
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn schedule_dispatch_uses_one_lease_and_only_confirms_after_worker_start() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule003", 'A').await;
    let other_session = "B".repeat(43);
    sqlx::query("insert into local_sessions(user_id,token_hash,expires_at) values($1,$2,now()+interval '1 hour')")
        .bind(user.owner).bind(digest(&other_session)).execute(f.db()).await.unwrap();
    f.post("notifications/settings/set",&user.token,json!({
        "playWinSound":false,"playErrorSound":false,"notifyOnScheduleStart":true,"notifyOnScheduleEnd":true,
        "feishuWebhook":"https://open.feishu.cn/open-apis/bot/v2/hook/SYNTHETIC"
    }),200).await;
    let now = Utc::now();
    let created = f
        .post(
            SAVED,
            &user.token,
            json!({"name":"分派","browserGroupIds":[user.group],"templateId":user.template,
        "startTime":minutes(now,-5),"endTime":minutes(now,20),"enabled":true}),
            200,
        )
        .await;
    let id = created[0]["id"].as_i64().unwrap();
    f.post(CLAIM, &user.token, json!({"activeWorkerRuns":null}), 400)
        .await;
    let tasks = f
        .post(
            CLAIM,
            &user.token,
            json!({"waitForWorkerStart":true,"activeWorkerRuns":[]}),
            200,
        )
        .await;
    assert_eq!(tasks.as_array().unwrap().len(), 2);
    let first = &tasks[0];
    let run = first["scheduleRunId"].as_i64().unwrap();
    assert_eq!(first["windowId"], user.windows[0]);
    assert_eq!(first["collectionExternalIds"], json!(["x1", "x2"]));
    assert!(tasks[1].get("collectionExternalIds").is_none());
    assert_eq!(tasks[1]["batchId"], first["id"]);
    assert_eq!(
        f.post(CLAIM, &other_session, json!({}), 200).await,
        json!([])
    );
    f.post(
        "manager/liveLotteryStatus",
        &other_session,
        json!({"id":first["id"],"scheduleWorkerStarted":true}),
        200,
    )
    .await;
    let started = || {
        sqlx::query_scalar::<_, bool>(
            "select live_started_at is not null from local_task_schedule_runs where id=$1",
        )
        .bind(run)
        .fetch_one(f.db())
    };
    assert!(!started().await.unwrap());
    f.post(
        "manager/liveLotteryStatus",
        &user.token,
        json!({"id":first["id"],"scheduleWorkerStarted":true}),
        200,
    )
    .await;
    f.post(
        "manager/liveLotteryStatus",
        &user.token,
        json!({"id":tasks[1]["id"],"scheduleWorkerStarted":true}),
        200,
    )
    .await;
    assert!(started().await.unwrap());
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "select count(*) from local_schedule_feishu_notices where run_id=$1 and phase='start'"
        )
        .bind(run)
        .fetch_one(f.db())
        .await
        .unwrap(),
        1
    );
    let message: String = sqlx::query_scalar(
        "select message from local_schedule_feishu_notices where run_id=$1 and phase='start'",
    )
    .bind(run)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert!(message.contains("A ＜ QA"));
    let (_, stopped) = post_header(
        &f,
        "taskSchedules/remove",
        &user.token,
        json!({"id":id}),
        200,
    )
    .await;
    assert_eq!(stopped, Some(run));
    let pending = || {
        sqlx::query_scalar::<_,bool>("select cleanup_deadline is not null from local_schedule_feishu_notices where run_id=$1 and phase='end'")
        .bind(run).fetch_one(f.db())
    };
    assert!(pending().await.unwrap());
    f.post(CLAIM, &other_session, json!({"activeWorkerRuns":[]}), 200)
        .await;
    assert!(pending().await.unwrap());
    f.post(CLAIM, &user.token, json!({"activeWorkerRuns":[run]}), 200)
        .await;
    assert!(pending().await.unwrap());
    assert_eq!(
        f.post(CLAIM, &user.token, json!({"activeWorkerRuns":[]}), 200)
            .await,
        json!([])
    );
    assert!(!pending().await.unwrap());
    f.database.finish().await;
}

async fn pending_worker_confirmation(f: &Fixture, user: &Existing) -> (i64, i64) {
    f.post(
        "notifications/settings/set",
        &user.token,
        json!({
            "playWinSound":false,"playErrorSound":false,"notifyOnScheduleStart":true,
            "feishuWebhook":"https://open.feishu.cn/open-apis/bot/v2/hook/SYNTHETIC"
        }),
        200,
    )
    .await;
    let now = Utc::now();
    f.post(
        SAVED,
        &user.token,
        json!({"name":"启动确认","browserGroupIds":[user.group],"templateId":user.template,
        "startTime":minutes(now,-4),"endTime":minutes(now,20),"enabled":true}),
        200,
    )
    .await;
    let tasks = f
        .post(
            CLAIM,
            &user.token,
            json!({"waitForWorkerStart":true,"activeWorkerRuns":[]}),
            200,
        )
        .await;
    let first = &tasks[0];
    (
        first["scheduleRunId"].as_i64().unwrap(),
        first["id"].as_i64().unwrap(),
    )
}

async fn worker_start_record(f: &Fixture, run: i64) -> (bool, i64) {
    sqlx::query_as(
        "select live_started_at is not null,
        (select count(*) from local_schedule_feishu_notices where run_id=$1 and phase='start')
        from local_task_schedule_runs where id=$1",
    )
    .bind(run)
    .fetch_one(f.db())
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn worker_start_stays_committed_if_the_task_status_cannot_be_decoded() {
    let f = Fixture::start().await;
    let user = setup(&f, "badworker1", 'V').await;
    let (run, task) = pending_worker_confirmation(&f, &user).await;
    assert_eq!(worker_start_record(&f, run).await, (false, 0));
    sqlx::query("update live_lottery_tasks set progress=jsonb_set(progress,'{joined}','\"corrupt\"') where id=$1")
        .bind(task).execute(f.db()).await.unwrap();
    let confirmation = json!({"id":task,"scheduleWorkerStarted":true});
    f.post(
        "manager/liveLotteryStatus",
        &user.token,
        confirmation.clone(),
        500,
    )
    .await;
    assert_eq!(worker_start_record(&f, run).await, (true, 1));
    sqlx::query(
        "update live_lottery_tasks set progress=jsonb_set(progress,'{joined}','0') where id=$1",
    )
    .bind(task)
    .execute(f.db())
    .await
    .unwrap();
    f.post("manager/liveLotteryStatus", &user.token, confirmation, 200)
        .await;
    assert_eq!(worker_start_record(&f, run).await, (true, 1));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn worker_start_uses_the_deadline_at_the_time_the_schedule_lock_is_acquired() {
    let f = Fixture::start().await;
    let user = setup(&f, "lateworker1", 'W').await;
    let (run, task) = pending_worker_confirmation(&f, &user).await;
    let mut lock = f.db().begin().await.unwrap();
    sqlx::query("select pg_advisory_xact_lock(2026012901)")
        .execute(&mut *lock)
        .await
        .unwrap();
    let holder: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *lock)
        .await
        .unwrap();
    let confirmation = f.post(
        "manager/liveLotteryStatus",
        &user.token,
        json!({"id":task,"scheduleWorkerStarted":true}),
        200,
    );
    let expire = async {
        tokio::time::timeout(std::time::Duration::from_secs(6), async {
            loop {
                let waiting: bool = sqlx::query_scalar(
                    "select exists(select 1 from pg_stat_activity
                    where application_name=$1 and $2=any(pg_blocking_pids(pid)))",
                )
                .bind(&f.database.schema)
                .bind(holder)
                .fetch_one(f.db())
                .await
                .unwrap();
                if waiting {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("worker did not reach the schedule lock");
        sqlx::query(
            "update local_task_schedule_runs set deadline_at=clock_timestamp() where id=$1",
        )
        .bind(run)
        .execute(&mut *lock)
        .await
        .unwrap();
        lock.commit().await.unwrap();
    };
    let (task_status, ()) = tokio::join!(confirmation, expire);
    assert_eq!(task_status["id"], task);
    assert_eq!(worker_start_record(&f, run).await, (false, 0));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn old_notice_plans_preserve_schedule_stop_and_startup_reconciliation() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule010", 'J').await;
    let rows: Vec<(i64, i64, i32)> = sqlx::query_as(
        "with plans as (
             insert into local_task_schedules
               (user_id,name,group_ids,template_id,start_minute,end_minute,enabled)
             select $1,n::text,'{}',$2,420,480,n<5 from generate_series(1,5) n
             returning id,name
         ), runs as (
             insert into local_task_schedule_runs
               (schedule_id,run_day,deadline_at,state,message,live_session_hash,live_seen_at,
                live_started_at,live_wait_for_worker_stop,live_notify_plan)
             select id,(now() at time zone interval '+08:00')::date,
               now()+interval '1 hour','running','fixture',$3,now(),
               now()-interval '5 minutes',true,
               case name when '1' then 'null'
                         when '2' then '{\"Name\":\"Old\",\"Groups\":[null]}'
                         when '3' then '{\"Name\":\"Old\",\"Template\":null,\"StartMinute\":null}'
                         when '4' then '[]' end::jsonb
             from plans returning id,schedule_id
         ), tasks as (
             insert into live_lottery_tasks(user_id,window_id,template_id,status,schedule_run_id)
             select $1,schedule_id,$2,'waiting',id from runs returning schedule_run_id
         ) select plans.id,runs.id,plans.name::integer
           from plans join runs on runs.schedule_id=plans.id
                      join tasks on tasks.schedule_run_id=runs.id order by plans.name",
    )
    .bind(user.owner)
    .bind(user.template)
    .bind(digest(&user.token))
    .fetch_all(f.db())
    .await
    .unwrap();

    for (schedule, run, fixture) in rows.iter().take(4).copied() {
        let (_, header) = post_header(
            &f,
            ENABLED,
            &user.token,
            json!({"id":schedule,"enabled":false}),
            if fixture == 4 { 500 } else { 200 },
        )
        .await;
        let (enabled, state, task, notice): (bool, String, String, Option<String>) =
            sqlx::query_as(
                "select s.enabled,r.state,t.status,n.message from local_task_schedules s
                 join local_task_schedule_runs r on r.schedule_id=s.id
                 join live_lottery_tasks t on t.schedule_run_id=r.id
                 left join local_schedule_feishu_notices n on n.run_id=r.id and n.phase='end'
                 where r.id=$1",
            )
            .bind(run)
            .fetch_one(f.db())
            .await
            .unwrap();
        if fixture == 4 {
            assert!(enabled);
            assert_eq!(state, "running");
            assert_eq!(task, "waiting");
            assert_eq!(header, None);
        } else {
            assert!(!enabled);
            assert_eq!(state, "completed");
            assert_eq!(task, "stopped");
            assert_eq!(header, Some(run));
        }
        if matches!(fixture, 2 | 3) {
            let notice = notice.unwrap();
            assert!(notice.contains("\n任务：Old\n模板：\n分组：-\n计划时段：00:00-00:00\n"));
        } else {
            assert!(notice.is_none());
        }
    }

    sqlx::query("update local_task_schedule_runs set live_notify_plan='null' where id=$1")
        .bind(rows[3].1)
        .execute(f.db())
        .await
        .unwrap();
    zhisuan_api::reconcile_schedules(f.db(), None, Utc::now())
        .await
        .unwrap();
    for (_, run, _) in rows.into_iter().skip(3) {
        let stored: (String, String, bool) = sqlx::query_as(
            "select r.state,t.status,exists(select 1 from local_schedule_feishu_notices n
             where n.run_id=r.id) from local_task_schedule_runs r
             join live_lottery_tasks t on t.schedule_run_id=r.id where r.id=$1",
        )
        .bind(run)
        .fetch_one(f.db())
        .await
        .unwrap();
        assert_eq!(stored, ("interrupted".into(), "stopped".into(), false));
    }
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn old_notice_plans_allow_legacy_claims_and_worker_confirmation() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule011", 'K').await;
    let now = Utc::now();
    for (worker_confirmation, plan) in [
        (false, Value::Null),
        (true, json!({"Name":"Old","Groups":null})),
    ] {
        let saved = f
            .post(
                SAVED,
                &user.token,
                json!({"name":"Legacy","browserGroupIds":[user.group],"templateId":user.template,
                "startTime":minutes(now,-5),"endTime":minutes(now,20),"enabled":true}),
                200,
            )
            .await;
        let schedule = saved[0]["id"].as_i64().unwrap();
        let run: i64 = sqlx::query_scalar(
            "update local_task_schedule_runs set live_notify_plan=$2
             where schedule_id=$1 returning id",
        )
        .bind(schedule)
        .bind(plan)
        .fetch_one(f.db())
        .await
        .unwrap();
        let tasks = f
            .post(
                CLAIM,
                &user.token,
                json!({"waitForWorkerStart":worker_confirmation}),
                200,
            )
            .await;
        assert_eq!(tasks.as_array().unwrap().len(), 2);
        assert_eq!(tasks[0]["scheduleRunId"], run);
        if worker_confirmation {
            f.post(
                "manager/liveLotteryStatus",
                &user.token,
                json!({"id":tasks[0]["id"],"scheduleWorkerStarted":true}),
                200,
            )
            .await;
        }
        let started: bool = sqlx::query_scalar(
            "select live_started_at is not null from local_task_schedule_runs where id=$1",
        )
        .bind(run)
        .fetch_one(f.db())
        .await
        .unwrap();
        assert!(started);
        f.post(
            "taskSchedules/remove",
            &user.token,
            json!({"id":schedule}),
            200,
        )
        .await;
    }
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn a_first_schedule_from_a_builtin_dispatches_once_and_ends_at_deadline() {
    let f = Fixture::start().await;
    let (username, password) = ("firstschedule01", "schedule fixture password");
    f.post(
        "user/register",
        "",
        json!({"username":username,"password":password}),
        200,
    )
    .await;
    let login = f.login(username, password, "", 200).await;
    let token = session(&login);
    let templates = f
        .post("lottery/taskTemplateList", token, json!({}), 200)
        .await;
    let template = templates
        .as_array()
        .unwrap()
        .iter()
        .find(|template| template["payload"]["taskType"]["value"] == "lottery")
        .unwrap();
    let catalog = f
        .post(
            "browser/syncCatalog",
            token,
            json!({"groups":[{"externalId":"first","name":"首次分组","windows":[
                {"externalId":"first-window","name":"首次窗口","seq":1}
            ]}]}),
            200,
        )
        .await;
    let group = &catalog[0];
    let now = Utc::now()
        .with_second(0)
        .unwrap()
        .with_nanosecond(0)
        .unwrap();
    let start = now + TimeDelta::minutes(10);
    let deadline = start + TimeDelta::minutes(2);
    let plans = f
        .post(
            SAVED,
            token,
            json!({"name":"首次计划","browserGroupIds":[group["id"]],"templateId":template["id"],
                "startTime":minutes(start,0),"endTime":minutes(deadline,0),"enabled":true}),
            200,
        )
        .await;
    assert_eq!(plans[0]["enabled"], true);

    let claim = || {
        f.post(
            CLAIM,
            token,
            json!({"waitForWorkerStart":true,"activeWorkerRuns":[]}),
            200,
        )
    };
    let before = start - TimeDelta::seconds(1);
    zhisuan_api::reconcile_schedules(f.db(), Some(before - TimeDelta::seconds(1)), before)
        .await
        .unwrap();
    assert_eq!(claim().await, json!([]));
    zhisuan_api::reconcile_schedules(f.db(), Some(before), start)
        .await
        .unwrap();
    zhisuan_api::reconcile_schedules(f.db(), Some(start), start + TimeDelta::seconds(1))
        .await
        .unwrap();
    let tasks = claim().await;
    assert_eq!(tasks.as_array().unwrap().len(), 1);
    assert_eq!(tasks[0]["scheduleId"], plans[0]["id"]);
    assert_eq!(tasks[0]["templateId"], template["id"]);
    assert_eq!(tasks[0]["windowId"], group["windows"][0]["id"]);
    assert_eq!(
        tasks[0]["scheduleDeadline"],
        deadline.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    );

    assert_eq!(claim().await, tasks);
    f.post(
        "manager/liveLotteryStatus",
        token,
        json!({"id":tasks[0]["id"],"scheduleWorkerStarted":true}),
        200,
    )
    .await;
    zhisuan_api::reconcile_schedules(f.db(), Some(deadline - TimeDelta::seconds(1)), deadline)
        .await
        .unwrap();
    assert_eq!(claim().await, json!([]));
    let state: (String, String) = sqlx::query_as(
        "select r.message,t.status from local_task_schedule_runs r
         join live_lottery_tasks t on t.schedule_run_id=r.id where t.id=$1",
    )
    .bind(tasks[0]["id"].as_i64().unwrap())
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(state, ("已到定时结束时间".into(), "stopped".into()));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn scheduler_tick_starts_once_and_releases_timed_out_unclaimed_work() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule004", 'C').await;
    let schedule = f
        .post(
            SAVED,
            &user.token,
            json!({"name":"Tick","browserGroupIds":[user.group],"templateId":user.template,
        "startTime":"23:00","endTime":"01:15","enabled":false}),
            200,
        )
        .await;
    let id = schedule[0]["id"].as_i64().unwrap();
    sqlx::query("update local_task_schedules set enabled=true where id=$1")
        .bind(id)
        .execute(f.db())
        .await
        .unwrap();
    let start: chrono::DateTime<Utc> = "2026-12-01T15:00:01Z".parse().unwrap();
    zhisuan_api::reconcile_schedules(f.db(), Some(start - TimeDelta::seconds(2)), start)
        .await
        .unwrap();
    zhisuan_api::reconcile_schedules(f.db(), Some(start), start + TimeDelta::seconds(1))
        .await
        .unwrap();
    let states = || {
        sqlx::query_as::<_,(i64,String,String,chrono::DateTime<Utc>)>(
        "select id,state,message,deadline_at from local_task_schedule_runs where schedule_id=$1 order by id"
    ).bind(id).fetch_all(f.db())
    };
    let rows = states().await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].1, "running");
    assert_eq!(
        rows[0].3,
        "2026-12-01T17:15:00Z"
            .parse::<chrono::DateTime<Utc>>()
            .unwrap()
    );
    zhisuan_api::reconcile_schedules(f.db(), Some(start), start + TimeDelta::seconds(26))
        .await
        .unwrap();
    let rows = states().await.unwrap();
    assert_eq!(rows[0].1, "skipped");
    assert_eq!(rows[0].2, "桌面未接收直播计划，本时段已跳过");
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "select count(*) from live_lottery_tasks where schedule_run_id=$1 and status='stopped'"
        )
        .bind(rows[0].0)
        .fetch_one(f.db())
        .await
        .unwrap(),
        2
    );
    let next = start + TimeDelta::days(1);
    zhisuan_api::reconcile_schedules(f.db(), None, next)
        .await
        .unwrap();
    let rows = states().await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].2, "启动时已错过开始时间");
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn schedule_list_and_edits_match_the_current_beijing_run_day() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule005", 'D').await;
    let now = Utc::now();
    let start = minutes(now, 20);
    let end = minutes(now, 40);
    let saved = f
        .post(
            SAVED,
            &user.token,
            json!({"name":"Original","browserGroupIds":[user.group],"templateId":user.template,
                "startTime":start,"endTime":end}),
            200,
        )
        .await;
    let schedule = saved[0]["id"].as_i64().unwrap();
    let today = now
        .with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap())
        .date_naive();
    let yesterday = today.pred_opt().unwrap();
    let deadline = now + TimeDelta::hours(3);
    let old: i64 = sqlx::query_scalar(
        "insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message)
         values($1,$2,$3,'running','Previous day') returning id",
    )
    .bind(schedule)
    .bind(yesterday)
    .bind(deadline)
    .fetch_one(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into local_task_schedule_runs(
            schedule_id,run_day,deadline_at,state,message,live_cleanup_until)
         values($1,$2,$4,'completed','Previous cleanup',$4),($1,$3,$4,'skipped','Today',null)",
    )
    .bind(schedule)
    .bind(yesterday)
    .bind(today)
    .bind(deadline)
    .execute(f.db())
    .await
    .unwrap();
    let list = f
        .post("taskSchedules/list", &user.token, json!({}), 200)
        .await;
    assert_eq!(list[0]["state"], "skipped");
    assert_eq!(list[0]["message"], "Today");
    let (edited, stopped) = post_header(
        &f,
        SAVED,
        &user.token,
        json!({"id":schedule,"revision":1,"name":"Renamed",
            "browserGroupIds":[user.group],"templateId":user.template,"startTime":start,"endTime":end}),
        200,
    )
    .await;
    assert_eq!(edited[0]["name"], "Renamed");
    assert_eq!(edited[0]["state"], "skipped");
    assert_eq!(stopped, None);
    let after: (String, chrono::DateTime<Utc>) =
        sqlx::query_as("select state,deadline_at from local_task_schedule_runs where id=$1")
            .bind(old)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(after.0, "running");
    assert_eq!(after.1.timestamp_micros(), deadline.timestamp_micros());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn scheduler_tick_records_today_when_a_previous_day_run_is_still_active() {
    let f = Fixture::start().await;
    let user = setup(&f, "schedule006", 'E').await;
    let schedule: i64 = sqlx::query_scalar(
        "insert into local_task_schedules(
            user_id,name,group_ids,template_id,start_minute,end_minute,enabled,browser_group_ids)
         values($1,'Tick',array[]::text[],$2,600,720,true,array[$3]) returning id",
    )
    .bind(user.owner)
    .bind(user.template)
    .bind(user.group)
    .fetch_one(f.db())
    .await
    .unwrap();
    let now: chrono::DateTime<Utc> = "2026-12-01T03:00:00Z".parse().unwrap();
    let old: i64 = sqlx::query_scalar(
        "insert into local_task_schedule_runs(
            schedule_id,run_day,deadline_at,state,message,live_dispatch_until)
         values($1,'2026-11-30',$2,'running','Previous day',$3) returning id",
    )
    .bind(schedule)
    .bind(now + TimeDelta::hours(1))
    .bind(now + TimeDelta::seconds(20))
    .fetch_one(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,schedule_run_id)
         values($1,$2,$3,'waiting',$4)",
    )
    .bind(user.owner)
    .bind(user.windows[0])
    .bind(user.template)
    .bind(old)
    .execute(f.db())
    .await
    .unwrap();
    zhisuan_api::reconcile_schedules(f.db(), Some(now - TimeDelta::seconds(1)), now)
        .await
        .unwrap();
    let states: Vec<(String, String)> = sqlx::query_as(
        "select run_day::text,state from local_task_schedule_runs where schedule_id=$1 order by run_day",
    )
    .bind(schedule)
    .fetch_all(f.db())
    .await
    .unwrap();
    assert_eq!(
        states,
        vec![
            ("2026-11-30".into(), "running".into()),
            ("2026-12-01".into(), "skipped".into()),
        ]
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn scheduled_dispatch_tracks_worker_start_and_cleanup_independently() {
    let f = Fixture::start().await;
    for (name, fill, input, expected) in [
        (
            "schedule007",
            'F',
            json!({"waitForWorkerStart":true}),
            (false, false),
        ),
        (
            "schedule008",
            'G',
            json!({"activeWorkerRuns":[]}),
            (true, true),
        ),
    ] {
        let user = setup(&f, name, fill).await;
        let schedule = f
            .post(
                SAVED,
                &user.token,
                json!({"name":"Dispatch","browserGroupIds":[user.group],"templateId":user.template,
                    "startTime":"12:00","endTime":"13:00","enabled":false}),
                200,
            )
            .await;
        let run: i64 = sqlx::query_scalar(
            "insert into local_task_schedule_runs(
                schedule_id,run_day,deadline_at,state,message,live_dispatch_until)
             values($1,current_date,now()+interval '1 hour','running','Pending',now()+interval '1 minute')
             returning id",
        )
        .bind(schedule[0]["id"].as_i64().unwrap())
        .fetch_one(f.db())
        .await
        .unwrap();
        f.post(CLAIM, &user.token, input, 200).await;
        let flags: (bool, bool) = sqlx::query_as(
            "select live_started_at is not null,live_wait_for_worker_stop
             from local_task_schedule_runs where id=$1",
        )
        .bind(run)
        .fetch_one(f.db())
        .await
        .unwrap();
        assert_eq!(flags, expected);
    }
    f.database.finish().await;
}
