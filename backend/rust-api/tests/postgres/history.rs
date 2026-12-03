use super::*;

async fn insert(
    db: &PgPool,
    user: i64,
    kind: &str,
    at: &str,
    group: &str,
    item_and_quantity: (&str, i64),
    details: Value,
) {
    sqlx::query(
        "insert into local_history(user_id,kind,fingerprint,occurred_at,group_name,item,quantity,legacy_details)
         values ($1,$2,sha256(convert_to(gen_random_uuid()::text,'UTF8')),$3,$4,$5,$6,$7)",
    ).bind(user).bind(kind).bind(at.parse::<chrono::DateTime<Utc>>().unwrap())
     .bind(group).bind(item_and_quantity.0).bind(item_and_quantity.1).bind(details)
     .execute(db).await.unwrap();
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn daily_history_uses_beijing_dates_supports_both_granularities_and_preserves_statistics() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("history01", 'n').await;
    let (other, _) = f.seed_session("history02", 'o').await;
    let group: i64 =
        sqlx::query_scalar("insert into browser_groups(user_id,name) values ($1,'G') returning id")
            .bind(owner)
            .fetch_one(f.db())
            .await
            .unwrap();
    let window: i64 = sqlx::query_scalar(
        "insert into browser_windows(user_id,group_id,name,wallet_diamonds) values($1,$2,'W',12.34) returning id",
    ).bind(owner).bind(group).fetch_one(f.db()).await.unwrap();
    for (at, joins, wins, earned, quantity) in [
        ("2026-12-02T00:00:00Z", 3, 1, json!("3.50"), 1),
        ("2026-12-02T15:59:59.123456Z", 10, 2, json!(5), 2),
        ("2026-12-02T16:00:00Z", 4, 1, json!("ignore"), 1),
    ] {
        insert(f.db(), owner, "daily", at, "G", ("daily", quantity), json!({
            "window_id": window,"window_name":"W","account_code":"acct","account_nickname":"Tester",
            "lottery_participant_count":joins,"lottery_win_count":wins,"lottery_win_diamond_count":earned,
            "red_bag_spend_diamond_count":"2",
        })).await;
    }
    insert(
        f.db(),
        other,
        "daily",
        "2026-12-02T01:00:00Z",
        "G",
        ("other", 100),
        json!({}),
    )
    .await;
    let history = "history/list";
    for query in [
        json!({"kind":"invalid"}),
        json!({"kind":"daily","groupNames":"G"}),
        json!({"kind":"daily","groupNames":[false]}),
        json!({"kind":"daily","windowName":5}),
        json!({"kind":"daily","from":"2026-02-30"}),
        json!({"kind":"daily","from":"2026-12-03","through":"2026-12-02"}),
        json!({"kind":"daily","page":100001}),
        json!({"kind":"daily","pageSize":"15"}),
    ] {
        f.post(history, &token, query, 400).await;
    }

    let selected = f
        .post(
            history,
            &token,
            json!({
                "kind":"daily","from":"2026-12-02","through":"2026-12-02","group":"ignored",
                "groupNames":["G"],"windowName":"W","accountCode":"acct","accountNickName":"tEsT",
                "sortField":"lottery_win_rate","sortOrder":"ascend","pageSize":"10",
            }),
            200,
        )
        .await;
    assert_eq!(selected["total"], 2);
    assert_eq!(selected["quantity"], 3);
    assert_eq!(selected["page"], 1);
    assert_eq!(selected["pageSize"], 10);
    assert_eq!(selected["records"][0]["quantity"], 2);
    assert_eq!(
        selected["records"][0]["occurredAt"],
        "2026-12-02T15:59:59.123456Z"
    );
    assert_eq!(
        selected["records"][0]["legacyDetails"]["date"],
        "2026-12-02"
    );
    assert_eq!(selected["records"][0]["legacyDetails"]["window_seq"], 1);
    assert_eq!(selected["dailyOverview"]["accountCount"], 1);
    assert_eq!(selected["dailyOverview"]["lotteryParticipations"], 13);
    assert_eq!(selected["dailyOverview"]["lotteryEarned"], "8.5");
    assert_eq!(selected["dailyOverview"]["redpacketSpent"], "4");
    assert_eq!(selected["dailyOverview"]["walletDiamonds"], "12.34");
    assert_eq!(
        selected["statistics"][3],
        json!({"field":"lottery_win_diamond_count","total":"8.5","count":2})
    );
    let account = f.post(history, &token, json!({
        "kind":"daily","granularity":"account","sortField":"wallet_diamonds","sortOrder":"ASC"
    }), 200).await;
    assert_eq!(account["total"], 1);
    assert_eq!(account["quantity"], 4);
    assert_eq!(
        account["records"][0]["legacyDetails"]["granularity"],
        "account"
    );
    assert_eq!(
        account["records"][0]["legacyDetails"]["last_active_date"],
        "2026-12-03"
    );
    assert_eq!(
        account["records"][0]["legacyDetails"]["lottery_participant_count"],
        17
    );
    assert_eq!(account["statistics"][3]["count"], 2);
    for granularity in ["day", "account"] {
        let mut query = json!({"kind":"daily", "granularity":granularity, "pageSize":10});
        let mut expected = f.post(history, &token, query.clone(), 200).await;
        query["page"] = json!(2);
        expected["page"] = json!(2);
        expected["records"] = json!([]);
        assert_eq!(f.post(history, &token, query, 200).await, expected);
    }
    let empty = f
        .post(
            history,
            &token,
            json!({"kind":"daily","from":"2026-12-04"}),
            200,
        )
        .await;
    assert_eq!(empty["records"], json!([]));
    assert!(empty["statistics"].is_null());
    assert_eq!(empty["dailyOverview"]["walletDiamonds"], "0");
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn upgrading_daily_indexes_preserves_join_and_award_dates_across_beijing_midnight() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("history07", 't').await;
    sqlx::raw_sql(
        "drop index live_attempts_daily_joined_day,live_attempts_daily_won_day;
         create index live_attempts_daily_joined on live_lottery_attempts(user_id,joined_at) where joined_at is not null;
         create index live_attempts_daily_won on live_lottery_attempts(user_id,updated_at) where status='won' and joined_at is not null;
         delete from zhisuan_schema_migrations where version=3;",
    )
    .execute(f.db())
    .await
    .unwrap();
    sqlx::query(
        "with selected_group as (
            insert into browser_groups(user_id,name) values ($1,'G') returning id
         ), selected_window as (
            insert into browser_windows(user_id,group_id,name) select $1,id,'W' from selected_group returning id
         ), task as (
            insert into live_lottery_tasks(user_id,window_id,template_id,status)
            select $1,id,1,'completed' from selected_window returning id,window_id
         ) insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,web_rid,status,task_type,
            joined_at,updated_at,window_name,group_name,prize_kind,prize_quantity,gift_unit_diamond,
            authorized_diamond_cost,confirmed_diamond_cost)
         select id,$1,window_id,entry.status||'-'||entry.kind,'fixture',entry.status,entry.kind,
            entry.joined,'2026-12-02 16:00:00+00','W','G',entry.prize,entry.qty,entry.price,entry.cost,entry.cost
         from task cross join (values
            ('lottery','won',timestamptz '2026-12-02 15:59:59.999999+00','diamond',11,0,1),
            ('redBag','won',timestamptz '2026-12-02 15:58:59+00','gift',3,4,0),
            ('lottery','prepared',null,null,null,null,0)
         ) as entry(kind,status,joined,prize,qty,price,cost)",
    )
    .bind(owner)
    .execute(f.db())
    .await
    .unwrap();

    let queries = [
        json!({"kind":"daily","from":"2026-12-02","through":"2026-12-02"}),
        json!({"kind":"daily","from":"2026-12-03","through":"2026-12-03"}),
        json!({"kind":"daily","through":"2026-12-02"}),
        json!({"kind":"daily","from":"2026-12-03"}),
        json!({"kind":"daily","granularity":"account"}),
    ];
    let mut before = Vec::new();
    for query in &queries {
        before.push(f.post("history/list", &token, query.clone(), 200).await);
    }
    assert_eq!(before[0]["total"], 1);
    assert_eq!(before[0]["quantity"], 0);
    assert_eq!(before[0]["dailyOverview"]["lotteryParticipations"], 1);
    assert_eq!(before[0]["dailyOverview"]["redpacketParticipations"], 1);
    assert_eq!(before[0]["dailyOverview"]["lotterySpent"], "1");
    assert_eq!(before[1]["total"], 1);
    assert_eq!(before[1]["quantity"], 2);
    assert_eq!(before[1]["dailyOverview"]["lotteryParticipations"], 0);
    assert_eq!(before[1]["dailyOverview"]["lotteryEarned"], "11");
    assert_eq!(before[1]["dailyOverview"]["redpacketEarned"], "12");
    assert_eq!(before[2], before[0]);
    assert_eq!(before[3], before[1]);
    assert_eq!(before[4]["total"], 1);
    assert_eq!(before[4]["quantity"], 2);
    assert_eq!(
        before[4]["records"][0]["legacyDetails"]["first_active_date"],
        "2026-12-02"
    );
    assert_eq!(
        before[4]["records"][0]["legacyDetails"]["last_active_date"],
        "2026-12-03"
    );

    zhisuan_api::migrate(f.db()).await.unwrap();
    zhisuan_api::migrate(f.db()).await.unwrap();
    let indexes: Vec<String> = sqlx::query_scalar(
        "select indexname from pg_indexes where schemaname=current_schema()
         and tablename='live_lottery_attempts' and indexname like 'live_attempts_daily_%' order by indexname",
    )
    .fetch_all(f.db())
    .await
    .unwrap();
    assert_eq!(
        indexes,
        [
            "live_attempts_daily_joined_day",
            "live_attempts_daily_won_day"
        ]
    );
    for (query, expected) in queries.into_iter().zip(before) {
        assert_eq!(f.post("history/list", &token, query, 200).await, expected);
    }
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn daily_history_matches_window_id_before_legacy_name_and_group() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("history04", 'q').await;
    let (other, _) = f.seed_session("history05", 'r').await;
    let ids: Vec<i64> = sqlx::query_scalar(
        "with groups as (
            insert into browser_groups(user_id,name) values ($1,'G'),($1,'H'),($2,'G')
            returning id,user_id,name
        ) insert into browser_windows(user_id,group_id,name,wallet_diamonds)
        select user_id,id,'W',case when user_id=$2 then 999 when name='G' then 10 else 20 end
        from groups order by id returning id",
    )
    .bind(owner)
    .bind(other)
    .fetch_all(f.db())
    .await
    .unwrap();
    let at = "2026-12-02T00:00:00Z";
    for (item, group, details) in [
        (
            "explicit",
            "G",
            json!({"window_id":ids[1],"window_name":"W"}),
        ),
        ("empty", "G", json!({"window_id":"","window_name":"W"})),
        ("missing", "H", json!({"window_name":"W"})),
        (
            "foreign",
            "G",
            json!({"window_id":ids[2],"window_name":"W"}),
        ),
        (
            "invalid",
            "G",
            json!({"window_id":"invalid","window_name":"W"}),
        ),
        ("unmatched", "absent", json!({"window_name":"W"})),
    ] {
        insert(f.db(), owner, "daily", at, group, (item, 1), details).await;
    }
    let days = f
        .post(
            "history/list",
            &token,
            json!({"kind":"daily","sortField":"wallet_diamonds","sortOrder":"descend"}),
            200,
        )
        .await;
    let rows: Vec<_> = days["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["item"].as_str().unwrap(),
                row["legacyDetails"]["wallet_diamonds"].as_i64().unwrap(),
                row["legacyDetails"]["window_seq"].as_i64(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("missing", 20, Some(2)),
            ("explicit", 20, Some(2)),
            ("empty", 10, Some(1)),
            ("unmatched", 0, None),
            ("invalid", 0, None),
            ("foreign", 0, None),
        ]
    );
    assert_eq!(days["total"], 6);
    assert_eq!(days["dailyOverview"]["walletDiamonds"], "50");

    let accounts = f
        .post(
            "history/list",
            &token,
            json!({"kind":"daily","granularity":"account","sortField":"wallet_diamonds","sortOrder":"ascend"}),
            200,
        )
        .await;
    assert_eq!(accounts["total"], 6);
    assert_eq!(accounts["dailyOverview"], days["dailyOverview"]);
    assert_eq!(
        accounts["records"][0]["legacyDetails"]["wallet_diamonds"],
        0
    );
    assert_eq!(
        accounts["records"][3]["legacyDetails"]["wallet_diamonds"],
        10
    );
    assert_eq!(accounts["records"][5]["legacyDetails"]["window_seq"], 2);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn winning_and_gift_history_support_legacy_fields_and_distinct_aggregates() {
    let f = Fixture::start().await;
    let has_group_index: bool =
        sqlx::query_scalar("select to_regclass('local_history_by_group') is not null")
            .fetch_one(f.db())
            .await
            .unwrap();
    assert!(has_group_index);
    let (owner, token) = f.seed_session("history03", 'p').await;
    let at = "2026-12-02T00:00:00Z";
    let history = "history/list";
    for (price, room, item, quantity) in [
        (json!(2.5), "1", "rose", 2),
        (json!("5"), "1", "rose", 3),
        (json!(0), "2", "star", 4),
        (Value::Null, "2", "star", 5),
    ] {
        insert(f.db(), owner, "gift", at, "G", (item, quantity), json!({
            "gift_name":item,"unit_diamond":price,"room_id":room,"room_title":format!("Room {room}"),
            "account_code":"acct","web_rid":format!("id{room}"),"window_name":"W",
        })).await;
    }
    let gift = f.post(history, &token, json!({"kind":"gift"}), 200).await;
    assert_eq!(gift["total"], 4);
    assert_eq!(gift["quantity"], 14);
    assert_eq!(gift["giftStatistics"]["limit"], 20);
    assert_eq!(
        gift["giftStatistics"]["summary"],
        json!({
            "label":"","records":4,"recorded":2,"diamonds":"5","knownValueCount":2,
            "unknownValueCount":1,"diamondTotal":"7.5",
        })
    );
    assert_eq!(
        gift["giftStatistics"]["groups"]["room"][0]["label"],
        "Room 1"
    );
    assert!(gift["winningOverview"].is_null());
    let filtered = f.post(history, &token, json!({
        "kind":"gift","windowName":"W","accountCode":"acct","giftName":"ROSE","keyword":"ID1",
        "roomId":"1","webRid":"id1","roomKeyword":"ROOM 1","page":2,"pageSize":10,
        "group":"ignored","groupNames":["missing","G"],
    }), 200).await;
    assert_eq!(filtered["total"], 2);
    assert_eq!(filtered["quantity"], 5);
    assert_eq!(filtered["records"], json!([]));
    assert_eq!(filtered["giftStatistics"]["summary"]["diamondTotal"], "7.5");
    let missing_gift = f
        .post(
            history,
            &token,
            json!({"kind":"gift","groupNames":["missing"]}),
            200,
        )
        .await;
    assert_eq!(missing_gift["total"], 0);
    assert_eq!(missing_gift["quantity"], 0);
    assert_eq!(missing_gift["records"], json!([]));
    assert!(missing_gift["giftStatistics"].is_null());

    insert(
        f.db(),
        owner,
        "winning",
        at,
        "G",
        ("diamonds", 6),
        json!({"prize_name":"钻石","anchor_name":"Matching"}),
    )
    .await;
    insert(f.db(), owner, "winning", at, "G", ("gift", 3), json!({"task_type":"redBag","prize_kind":"gift","gift_unit_diamond":"2.5","anchor_name":"Matching"})).await;
    insert(
        f.db(),
        owner,
        "winning",
        at,
        "G",
        ("item", 2),
        json!({"task_type":"lottery","prize_kind":"item","anchor_name":"Matching"}),
    )
    .await;
    let wins = f
        .post(
            history,
            &token,
            json!({"kind":"winning","keyword":"match"}),
            200,
        )
        .await;
    assert_eq!(wins["quantity"], 11);
    assert_eq!(
        wins["winningOverview"],
        json!({"totalDiamonds":"13.5","lotteryCount":2,"redBagCount":1,"physicalCount":2})
    );
    assert!(wins["giftStatistics"].is_null());
    let past_end = f
        .post(
            history,
            &token,
            json!({"kind":"winning","keyword":"match","page":2}),
            200,
        )
        .await;
    assert_eq!(past_end["total"], 3);
    assert_eq!(past_end["quantity"], 11);
    assert_eq!(past_end["records"], json!([]));
    assert_eq!(past_end["winningOverview"], wins["winningOverview"]);
    let bag = f
        .post(
            history,
            &token,
            json!({"kind":"winning","taskType":"redBag"}),
            200,
        )
        .await;
    assert_eq!(bag["winningOverview"]["totalDiamonds"], "7.5");
    assert_eq!(bag["total"], 1);
    let missing = f
        .post(
            history,
            &token,
            json!({"kind":"winning","windowName":"missing"}),
            200,
        )
        .await;
    assert!(missing["winningOverview"].is_null());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn gift_history_preserves_the_latest_recorded_room_title_and_bucket_limits() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("history06", 's').await;
    for (at, title, price) in [
        ("2026-12-01T18:00:00Z", "旧名称", 1),
        ("2026-12-02T15:59:59Z", "同时间较早记录", 1),
        ("2026-12-02T15:59:59Z", "当前名称", 250),
        ("2026-12-02T16:00:00Z", "", 5),
    ] {
        insert(
            f.db(),
            owner,
            "gift",
            at,
            "G",
            ("gift", 1),
            json!({"room_id":"main","room_title":title,"unit_diamond":price}),
        )
        .await;
    }
    let at = "2026-12-02T13:00:00Z";
    for amount in 1..=22 {
        insert(
            f.db(),
            owner,
            "gift",
            at,
            "G",
            ("gift", 1),
            json!({"room_id":format!("side-{amount}"),"unit_diamond":amount}),
        )
        .await;
    }
    insert(
        f.db(),
        owner,
        "gift",
        at,
        "Fallback",
        ("gift", 1),
        json!({"web_rid":"legacy-web","unit_diamond":0.25}),
    )
    .await;
    insert(
        f.db(),
        owner,
        "gift",
        at,
        "Fallback",
        ("gift", 1),
        json!({"gift_name":"","unit_diamond":0}),
    )
    .await;

    let report = f
        .post(
            "history/list",
            &token,
            json!({"kind":"gift","group":"G","page":2,"pageSize":10}),
            200,
        )
        .await;
    assert_eq!(report["total"], 26);
    assert_eq!(report["records"].as_array().unwrap().len(), 10);
    let groups = &report["giftStatistics"]["groups"];
    let rooms = groups["room"].as_array().unwrap();
    assert_eq!(rooms.len(), 20);
    assert_eq!(rooms[0]["label"], "当前名称");
    assert_eq!(rooms[0]["diamondTotal"], "257");
    assert_eq!(rooms[1]["label"], "side-22");
    assert_eq!(rooms[19]["label"], "side-4");
    assert_eq!(groups["day"][0]["label"], "2026-12-03");
    assert_eq!(groups["day"][1]["label"], "2026-12-02");
    assert_eq!(report["giftStatistics"]["summary"]["label"], "");
    assert_eq!(report["giftStatistics"]["summary"]["diamondTotal"], "510");

    let fallback = f
        .post(
            "history/list",
            &token,
            json!({"kind":"gift","group":"Fallback"}),
            200,
        )
        .await;
    let groups = &fallback["giftStatistics"]["groups"];
    assert_eq!(groups["room"][0]["label"], "legacy-web");
    assert_eq!(groups["room"][1]["label"], "未记录");
    assert_eq!(groups["gift"][0]["label"], "gift");
    assert_eq!(groups["gift"][1]["label"], "未记录");
    f.database.finish().await;
}
