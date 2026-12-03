use super::*;

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn daily_runner_waits_for_its_first_tick_before_touching_a_due_row() {
    let f = Fixture::start().await;
    let (owner, _) = f.seed_session("noticetick", 'j').await;
    let now = Utc::now();
    let due = now - chrono::TimeDelta::seconds(10);
    sqlx::query("insert into local_feishu_daily_schedules(user_id,next_run_at) values($1,$2)")
        .bind(owner)
        .bind(due)
        .execute(f.db())
        .await
        .unwrap();
    let worker = tokio::spawn(zhisuan_api::run_schedule_services(f.db().clone(), now));
    let schedule = async || {
        sqlx::query_as::<_, (Option<chrono::DateTime<Utc>>, Option<chrono::DateTime<Utc>>)>(
            "select next_run_at,last_run_at from local_feishu_daily_schedules where user_id=$1",
        )
        .bind(owner)
        .fetch_one(f.db())
        .await
        .unwrap()
    };
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let before_tick = schedule().await;
    let after_tick = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let row = schedule().await;
            if row.0.is_none() {
                break row;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await;
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    assert_eq!(
        before_tick.0.map(|time| time.timestamp_micros()),
        Some(due.timestamp_micros()),
    );
    assert_eq!(before_tick.1, None);
    assert_eq!(after_tick.unwrap(), (None, None));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn startup_restores_daily_slots_together_and_keeps_the_previous_receipts() {
    let f = Fixture::start().await;
    let (valid, _) = f.seed_session("notices01", 'a').await;
    let (_, _) = f.seed_session("notices02", 'b').await;
    let (disabled, _) = f.seed_session("notices03", 'c').await;
    let (invalid, _) = f.seed_session("notices04", 'd').await;
    sqlx::query(
        "insert into json_store(username,store_key,value) values
            ('notices01','notification_settings','{\"dailyReportEnabled\":true,\"dailyReportTime\":\"08:00\",\"feishuWebhook\":\"https://open.feishu.cn/open-apis/bot/v2/hook/synthetic\"}'),
            ('notices02','notification_settings','{\"dailyReportEnabled\":true,\"dailyReportTime\":2,\"feishuWebhook\":\"https://open.feishu.cn/open-apis/bot/v2/hook/synthetic\"}'),
            ('notices03','notification_settings','{\"dailyReportEnabled\":false}'),
            ('notices04','notification_settings','{\"dailyReportEnabled\":true,\"feishuWebhook\":[]}')
        ",
    )
    .execute(f.db())
    .await
    .unwrap();
    let prior: chrono::DateTime<Utc> = "2026-11-30T20:00:00Z".parse().unwrap();
    sqlx::query(
        "insert into local_feishu_daily_schedules(user_id,next_run_at,last_run_at)
         select id,$2,$2 from unnest($1::bigint[]) as id",
    )
    .bind([valid, disabled, invalid].as_slice())
    .bind(prior)
    .execute(f.db())
    .await
    .unwrap();
    zhisuan_api::initialize_daily_reports(f.db(), "2026-12-01T23:50:00Z".parse().unwrap())
        .await
        .unwrap();
    let state: Value = sqlx::query_scalar(
        "select json_object_agg(u.username,json_build_array(d.next_run_at,d.last_run_at))
         from local_feishu_daily_schedules d join users u on d.user_id=u.id",
    )
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(
        state,
        json!({
            "notices01":["2026-12-02T00:00:00+00:00","2026-11-30T20:00:00+00:00"],
            "notices02":["2026-12-02T12:00:00+00:00",null],
            "notices03":[null,"2026-11-30T20:00:00+00:00"],
            "notices04":[null,"2026-11-30T20:00:00+00:00"]
        })
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn notification_settings_patch_is_atomic_scoped_and_rearms_beijing_daily_schedule() {
    let f = Fixture::start().await;
    let (owner, a) = f.seed_session("notice01", 'l').await;
    let (_, b) = f.seed_session("notice02", 'm').await;
    let full = "notifications/settings/get";
    let sounds = "notifications/sounds/get";
    let save = "notifications/settings/set";
    let defaults = json!({"playWinSound":false,"playErrorSound":false});
    assert_eq!(f.post(sounds, &a, json!({}), 200).await, defaults);
    assert_eq!(f.post(full, &b, json!({}), 200).await, defaults);
    f.post(
        "database/jsondb/set",
        &b,
        json!({"key":"notification_settings","value":{"playWinSound":"true","playErrorSound":true,
               "feishuWebhook":"hidden","unknownField":"a".repeat(200_000)}}),
        200,
    )
    .await;
    assert_eq!(
        f.post(sounds, &b, json!({}), 200).await,
        json!({"playWinSound":false,"playErrorSound":true})
    );
    assert_eq!(
        f.post(full, &b, json!({}), 200).await,
        json!({"playWinSound":false,"playErrorSound":true,"feishuWebhook":"hidden"})
    );
    assert_eq!(
        f.post(
            save,
            &b,
            json!({"playWinSound":true,"playErrorSound":false}),
            200,
        )
        .await,
        json!({"playWinSound":true,"playErrorSound":false,"feishuWebhook":"hidden"})
    );
    let unknown_bytes: i32 = sqlx::query_scalar(
        "select octet_length(value->>'unknownField') from json_store
         where username='notice02' and store_key='notification_settings'",
    )
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(unknown_bytes, 200_000);
    f.post(
        "database/jsondb/set",
        &b,
        json!({"key":"notification_settings","value":[]}),
        200,
    )
    .await;
    assert_eq!(f.post(sounds, &b, json!({}), 200).await, defaults);
    f.post(
        "database/jsondb/set",
        &a,
        json!({"key":"notification_settings",
        "value":{"enabled":true,"notifyOnScheduleEnd":false,"futureField":12}}),
        200,
    )
    .await;
    let legacy = f.post(full, &a, json!({}), 200).await;
    assert_eq!(
        legacy,
        json!({"playWinSound":false,"playErrorSound":false,"notifyOnScheduleStart":true})
    );
    for patch in [
        json!({"playWinSound":true}),
        json!({"playWinSound":true,"playErrorSound":false,"notifyLotteryWin":1}),
        json!({"playWinSound":true,"playErrorSound":false,"feishuWebhook":null}),
        json!({"playWinSound":true,"playErrorSound":false,"dailyReportTime":"8:30"}),
        json!({"playWinSound":true,"playErrorSound":false,"dailyReportRange":"all"}),
    ] {
        f.post(save, &a, patch, 400).await;
    }
    assert_eq!(f.post(full, &a, json!({}), 200).await, legacy);

    let hook = "https://open.feishu.cn/open-apis/bot/v2/hook/synthetic";
    let settings = f
        .post(
            save,
            &a,
            json!({
                "playWinSound":true,"playErrorSound":true,"feishuWebhook":format!("  {hook}  "),
                "notifyOnScheduleStart":false,"notifyOnScheduleEnd":true,
                "notifyLotteryWin":true,"notifyRedBagWin":true,"notifyOnCaptcha":true,
                "notifyOnOffline":true,"notifyOnMuted":true,"notifyOnMissingLottery":true,
                "notifyOnInsufficientBalance":true,"notifyOnScheduleEndStatistics":true,
                "dailyReportEnabled":true,"dailyReportTime":"03:25","dailyReportRange":"last7Days",
                "unknownIncomingField":25,
            }),
            200,
        )
        .await;
    assert_eq!(
        settings,
        json!({
            "playWinSound":true,"playErrorSound":true,"feishuWebhook":hook,
            "notifyOnScheduleEnd":true,"notifyLotteryWin":true,"notifyRedBagWin":true,
            "notifyOnCaptcha":true,"notifyOnOffline":true,"notifyOnMuted":true,
            "notifyOnMissingLottery":true,"notifyOnInsufficientBalance":true,
            "notifyOnScheduleEndStatistics":true,
            "dailyReportEnabled":true,"dailyReportTime":"03:25","dailyReportRange":"last7Days",
        })
    );
    assert_eq!(
        f.post(sounds, &a, json!({}), 200).await,
        json!({"playWinSound":true,"playErrorSound":true})
    );
    assert_eq!(f.post(full, &b, json!({}), 200).await, defaults);
    assert_eq!(f.post(full, &a, json!({}), 200).await, settings);
    let raw = f
        .post(
            "database/jsondb/get",
            &a,
            json!({"key":"notification_settings"}),
            200,
        )
        .await;
    assert_eq!(raw["futureField"], 12);
    assert!(raw.get("unknownIncomingField").is_none());

    let due = || {
        sqlx::query_scalar::<_, Option<chrono::DateTime<Utc>>>(
            "select next_run_at from local_feishu_daily_schedules where user_id=$1",
        )
        .bind(owner)
        .fetch_one(f.db())
    };
    use chrono::Timelike as _;
    let scheduled = due().await.unwrap().unwrap();
    assert_eq!((scheduled.hour(), scheduled.minute()), (19, 25));
    assert!(scheduled > Utc::now());
    f.post(
        save,
        &a,
        json!({"playWinSound":false,"playErrorSound":true}),
        200,
    )
    .await;
    assert_eq!(due().await.unwrap(), Some(scheduled));
    f.post(
        save,
        &a,
        json!({"playWinSound":false,"playErrorSound":true,"feishuWebhook":""}),
        200,
    )
    .await;
    assert!(due().await.unwrap().is_none());
    f.database.finish().await;
}
