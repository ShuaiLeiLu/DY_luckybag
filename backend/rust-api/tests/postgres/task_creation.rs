use super::*;

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn batch_validation_rejects_the_first_unusable_selected_window_or_template() {
    let f = Fixture::start().await;
    let (_, token) = f.seed_session("ordered001", 'o').await;
    let saved = f
        .post(
            "lottery/taskTemplateSave",
            &token,
            json!({
                "name":"旧模板", "payload":[false]
            }),
            200,
        )
        .await;
    let invalid = saved["id"].as_i64().unwrap();
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{
                "externalId":"local","name":"分组","windows":[
                    {"externalId":"one","name":"A"},{"externalId":"two","name":"B"}
                ]
            }]}),
            200,
        )
        .await;
    let first = &catalog[0]["windows"][0]["id"];
    let second = &catalog[0]["windows"][1]["id"];
    let bad_window = json!({"windowId":999_999,"templateId":invalid});
    let bad_template = json!({"windowId":first,"templateId":invalid});
    let missing_template = json!({"windowId":second,"templateId":999_999});
    for (accounts, code) in [
        (json!([bad_template, bad_window]), 400),
        (json!([bad_window, bad_template]), 404),
        (json!([bad_template, missing_template]), 400),
        (json!([missing_template, bad_template]), 404),
    ] {
        f.post(
            "manager/startLiveLotteryBatch",
            &token,
            json!({"windowTemplates":true,"accounts":accounts}),
            code,
        )
        .await;
        f.post(
            "manager/liveCollectionScope",
            &token,
            json!({"taskType":"bound","accounts":accounts}),
            code,
        )
        .await;
    }
    let windows = json!([first, 999_999]);
    f.post(
        "manager/startLiveLotteryBatch",
        &token,
        json!({"windowIds":windows,"templateId":invalid}),
        400,
    )
    .await;
    f.post(
        "manager/liveCollectionScope",
        &token,
        json!({"taskType":"lottery","windowIds":windows,"templateId":invalid}),
        404,
    )
    .await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from live_lottery_tasks")
            .fetch_one(f.db())
            .await
            .unwrap(),
        0
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn rest_references_share_a_read_and_keep_legacy_alias_precedence_and_owner_scope() {
    let f = Fixture::start().await;
    let (_, token) = f.seed_session("restscope1", 'l').await;
    let (_, other) = f.seed_session("restscope2", 'r').await;
    let save = "lottery/taskTemplateSave";
    let numeric = f
        .post(
            save,
            &token,
            json!({"name":"数字模板","payload":{"taskType":{"value":"lottery"}}}),
            200,
        )
        .await;
    let alias = f
        .post(
            save,
            &token,
            json!({"name":"旧引用红包","payload":{"taskType":{"value":"redBag"}}}),
            200,
        )
        .await;
    let unrelated = f
        .post(
            save,
            &other,
            json!({"name":"别人的红包","payload":{"taskType":{"value":"redBag"}}}),
            200,
        )
        .await;
    let numeric_id = numeric["id"].as_i64().unwrap();
    let alias_id = alias["id"].as_i64().unwrap();
    sqlx::query(
        "insert into task_template_aliases(username,template_id,reference)
        values ('restscope1',$1,$2),('restscope2',$3,'foreign-rest')",
    )
    .bind(alias_id)
    .bind(numeric_id.to_string())
    .bind(unrelated["id"].as_i64().unwrap())
    .execute(f.db())
    .await
    .unwrap();
    let mut mains = Vec::new();
    for (name, reference) in [
        ("数字引用", json!(numeric_id)),
        ("文本引用", json!(numeric_id.to_string())),
        ("缺失引用", json!("foreign-rest")),
    ] {
        let template = f
            .post(
                save,
                &token,
                json!({"name":name,"payload":{
                    "taskType":{"value":"lottery"}, "cycleCount":{"enabled":true,"value":2},
                    "cycleRestType":{"value":3}, "cycleRestTaskTemplateId":{"value":reference}
                }}),
                200,
            )
            .await;
        mains.push(template["id"].as_i64().unwrap());
    }
    let catalog = f.post("browser/syncCatalog",&token,json!({"groups":[{
        "externalId":"local","name":"分组","windows":[
            {"externalId":"a","name":"A"},{"externalId":"b","name":"B"},{"externalId":"c","name":"C"}
        ]
    }]}),200).await;
    let mut accounts: Vec<_> = catalog[0]["windows"]
        .as_array()
        .unwrap()
        .iter()
        .zip(&mains)
        .map(|(window, id)| json!({"windowId":window["id"],"templateId":id}))
        .collect();
    accounts[2].as_object_mut().unwrap().remove("templateId");
    assert_eq!(
        f.post(
            "manager/liveCollectionScope",
            &token,
            json!({"taskType":"bound","accounts":accounts[2..]}),
            200
        )
        .await["scope"],
        "lottery"
    );
    assert_eq!(
        f.post(
            "manager/liveCollectionScope",
            &token,
            json!({"taskType":"bound","accounts":accounts}),
            200
        )
        .await["scope"],
        "all"
    );
    let started = f
        .post(
            "manager/startLiveLotteryBatch",
            &token,
            json!({"windowTemplates":true,"accounts":accounts}),
            200,
        )
        .await;
    let tasks = started["tasks"].as_array().unwrap();
    assert_eq!(tasks[0]["restTaskType"], "redBag");
    assert_eq!(tasks[1]["restTaskType"], "redBag");
    assert_eq!(tasks[2]["templateId"], mains[2]);
    assert!(tasks[2].get("restTaskType").is_none());
    let snapshots: Vec<Option<i64>> = sqlx::query_scalar(
        "select (rest_template->>'id')::bigint from live_lottery_tasks order by id",
    )
    .fetch_all(f.db())
    .await
    .unwrap();
    assert_eq!(snapshots, vec![Some(alias_id), Some(alias_id), None]);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn manual_task_creation_is_atomic_and_rest_snapshots_survive_template_changes() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("task001", 'w').await;
    let (_, other) = f.seed_session("task002", 'x').await;
    let rest = f
        .post(
            "lottery/taskTemplateSave",
            &token,
            json!({"name":"休息红包","payload":{"taskType":{"value":"redBag"}}}),
            200,
        )
        .await;
    let main=f.post("lottery/taskTemplateSave",&token,json!({"name":"普通福袋","payload":{
        "taskType":{"value":"lottery"},"lotteryBagScope":"all","cycleCount":{"enabled":true,"value":3},
        "cycleRestType":{"value":3},"cycleRestTaskTemplateId":{"value":"legacy-rest"}
    }}),200).await;
    let rest_id = rest["id"].as_i64().unwrap();
    let main_id = main["id"].as_i64().unwrap();
    sqlx::query("insert into task_template_aliases(username,template_id,reference) values('task001',$1,'legacy-rest')")
        .bind(rest_id).execute(f.db()).await.unwrap();
    let catalog = f
        .post(
            "browser/syncCatalog",
            &token,
            json!({"groups":[{"externalId":"local","name":"本机分组","windows":[
                {"externalId":"w1","name":"A"},{"externalId":"w2","name":"B"}
            ]}]}),
            200,
        )
        .await;
    let w1 = catalog[0]["windows"][0]["id"].as_i64().unwrap();
    let w2 = catalog[0]["windows"][1]["id"].as_i64().unwrap();
    f.post(
        "browser/bindTaskTemplate",
        &token,
        json!({"templateId":main_id,"windowIds":[w1,w2]}),
        200,
    )
    .await;
    let selected = json!({"taskType":"bound","windowIds":[w2,w1]});
    assert_eq!(
        f.post("manager/liveCollectionScope", &token, selected, 200)
            .await,
        json!({"scope":"all"})
    );
    let rest_only = f
        .post(
            "manager/liveCollectionScope",
            &token,
            json!({"taskType":"redBag","windowIds":[w2],"templateId":rest_id}),
            200,
        )
        .await;
    assert_eq!(rest_only["scope"], "redBag");
    f.post(
        "manager/liveCollectionScope",
        &other,
        json!({"taskType":"bound","windowIds":[w1]}),
        404,
    )
    .await;
    f.post(
        "manager/startLiveLotteryBatch",
        &token,
        json!({"templateId":main_id,"windowIds":[w1,999999]}),
        404,
    )
    .await;
    f.post(
        "manager/startLiveLotteryBatch",
        &token,
        json!({"templateId":main_id,"windowIds":[w1,w1]}),
        400,
    )
    .await;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from live_lottery_tasks")
            .fetch_one(f.db())
            .await
            .unwrap(),
        0
    );

    let started = f
        .post(
            "manager/startLiveLotteryBatch",
            &token,
            json!({"windowTemplates":true,"windowIds":[w2,w1]}),
            200,
        )
        .await;
    let task = &started["tasks"][0];
    assert_eq!(task["windowId"], w2);
    assert_eq!(task["restTaskType"], "redBag");
    assert_eq!(started["batchId"], task["id"]);
    assert!(
        task["progress"]["bagRound"]["bagSlotSeed"]
            .as_i64()
            .unwrap()
            > 0
    );
    assert_eq!(started["tasks"][1]["windowId"], w1);
    let stored_hash: Vec<u8> =
        sqlx::query_scalar("select manual_session_hash from live_lottery_tasks where id=$1")
            .bind(task["id"].as_i64().unwrap())
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(stored_hash, digest(&token));
    f.post("lottery/taskTemplateSave",&token,json!({"id":rest_id,"revision":1,"name":"新名称","payload":{"taskType":{"value":"lottery"}}}),200).await;
    let current = f
        .post(
            "manager/liveLotteryStatus",
            &token,
            json!({"id":task["id"]}),
            200,
        )
        .await;
    assert_eq!(current["restTaskType"], "redBag");
    f.post(
        "manager/startTask",
        &token,
        json!({"mode":"liveLottery","windowId":w1,"templateId":main_id}),
        409,
    )
    .await;

    let stopped = f
        .post(
            "manager/stopTask",
            &token,
            json!({"mode":"liveLottery","id":task["id"]}),
            200,
        )
        .await;
    assert_eq!(stopped["status"], "stopped");
    assert_eq!(
        f.post(
            "manager/stopTask",
            &token,
            json!({"mode":"liveLottery","id":task["id"]}),
            200
        )
        .await,
        stopped
    );
    f.post(
        "manager/stopTask",
        &other,
        json!({"mode":"liveLottery","id":task["id"]}),
        404,
    )
    .await;
    assert_eq!(
        f.post(
            "manager/liveLotteryStatus",
            &other,
            json!({"id":task["id"]}),
            200
        )
        .await,
        Value::Null
    );
    f.post(
        "manager/stopLiveLotteryBatch",
        &token,
        json!({"batchId":started["batchId"]}),
        200,
    )
    .await;

    let paid = f
        .post(
            "lottery/taskTemplateSave",
            &token,
            json!({"name":"付费优先","payload":{
                "taskType":{"value":"lottery"},"lotteryBagScope":"fansClubOnly"
            }}),
            200,
        )
        .await;
    f.post(
        "manager/startTask",
        &token,
        json!({"mode":"liveLottery","windowId":w2,"templateId":paid["id"]}),
        400,
    )
    .await;
    let input = json!({"mode":"liveLottery","windowId":w1,"templateId":main_id});
    let request = || {
        Request::builder()
            .method(Method::POST)
            .uri("/api/manager/startTask")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(input.to_string()))
            .unwrap()
    };
    let (first, second) = tokio::join!(
        f.app.clone().oneshot(request()),
        f.app.clone().oneshot(request())
    );
    let mut results = [
        first.unwrap().status().as_u16(),
        second.unwrap().status().as_u16(),
    ];
    results.sort_unstable();
    assert_eq!(results, [200, 409]);
    let (active,missing_progress):(i64,i64)=sqlx::query_as(
        "select count(*),count(*) filter(where progress is null) from live_lottery_tasks where user_id=$1 and status='waiting'",
    ).bind(owner).fetch_one(f.db()).await.unwrap();
    assert_eq!((active, missing_progress), (1, 1));
    f.database.finish().await;
}
