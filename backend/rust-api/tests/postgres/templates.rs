use super::*;

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn seeds_defaults_applies_revision_checks_and_rebinds_windows_after_deletion() {
    let f = Fixture::start().await;
    let (owner, a) = f.seed_session("template01", 'i').await;
    let (_, b) = f.seed_session("template02", 'j').await;
    let list = "lottery/taskTemplateList";
    let save = "lottery/taskTemplateSave";
    let duplicate = "lottery/taskTemplateDuplicate";
    let delete = "lottery/taskTemplateDelete";

    let (first, second) = tokio::join!(
        f.post(list, &a, json!({}), 200),
        f.post(list, &a, json!({}), 200),
    );
    assert_eq!(first, second);
    let builtins = first.as_array().unwrap();
    assert_eq!(builtins.len(), 3);
    for template in builtins {
        assert_eq!(template["payload"]["taskModelVersion"], 5);
        assert_eq!(template["revision"], 1);
        assert!(
            template["reference"]
                .as_str()
                .unwrap()
                .starts_with("template_")
        );
        assert!(template["createdAt"].as_str().is_some());
    }
    let preset_id = builtins[0]["id"].as_i64().unwrap();
    f.post(save, &a, json!({"name":" \t "}), 400).await;
    f.post(save, &a, json!({"name":"name","id":"0"}), 400).await;
    f.post(
        save,
        &b,
        json!({"name":"Not mine","id":preset_id,"revision":1}),
        404,
    )
    .await;
    f.post(duplicate, &b, json!({"id":preset_id}), 404).await;
    f.post(delete, &b, json!({"id":preset_id}), 404).await;

    let payload = json!({"taskModelVersion":5,"newField": {"unchanged": true}});
    let saved = f
        .post(
            save,
            &a,
            json!({"name":" My custom ","payload":payload}),
            200,
        )
        .await;
    let id = saved["id"].as_i64().unwrap();
    assert_eq!(saved["name"], "My custom");
    assert_eq!(saved["payload"], payload);
    f.post(
        save,
        &a,
        json!({"name":"invalid revision","id":id,"revision":1.0}),
        400,
    )
    .await;
    let edited = f
        .post(
            save,
            &a,
            json!({"name":"Edited","id":id.to_string(),"revision":"1","payload":null}),
            200,
        )
        .await;
    assert_eq!(edited["reference"], saved["reference"]);
    assert_eq!(edited["revision"], 2);
    assert_eq!(edited["payload"], json!({}));
    f.post(
        save,
        &a,
        json!({"name":"stale editor","id":id,"revision":1}),
        409,
    )
    .await;
    let copied = f.post(duplicate, &a, json!({"id":id}), 200).await;
    let copied_id = copied["id"].as_i64().unwrap();
    assert_eq!(copied["name"], "Edited-副本");
    assert_eq!(copied["payload"], edited["payload"]);
    assert_ne!(copied["reference"], edited["reference"]);
    assert_eq!(copied["revision"], 1);
    f.post(duplicate, &a, json!({"id":id,"name":" "}), 400)
        .await;

    sqlx::query(
        "insert into task_template_aliases(username,template_id,reference)
                 values ('template01',$1,'old-b'),('template01',$1,'old-a')",
    )
    .bind(copied_id)
    .execute(f.db())
    .await
    .unwrap();
    let listed = f.post(list, &a, json!({}), 200).await;
    assert_eq!(listed[0]["aliases"], json!(["old-a", "old-b"]));
    let group: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name) values ($1,'Template group') returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let window: i64 = sqlx::query_scalar(
        "insert into browser_windows(user_id,group_id,name,task_template_id) values ($1,$2,'Bound window',$3) returning id",
    ).bind(owner).bind(group).bind(copied_id).fetch_one(f.db()).await.unwrap();
    f.post(delete, &a, json!({"id":copied_id}), 200).await;
    let binding: i64 =
        sqlx::query_scalar("select task_template_id from browser_windows where id=$1")
            .bind(window)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(binding, id);
    let aliases: i64 =
        sqlx::query_scalar("select count(*) from task_template_aliases where template_id=$1")
            .bind(copied_id)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(aliases, 0);
    for preset in builtins {
        f.post(delete, &a, json!({"id":preset["id"]}), 200).await;
    }
    f.post(delete, &a, json!({"id":id}), 409).await;
    f.post(delete, &a, json!({"id":copied_id}), 404).await;
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn reads_and_copies_old_templates_without_rewriting_the_original_payload() {
    let f = Fixture::start().await;
    let (_, token) = f.seed_session("template03", 'k').await;
    let source = json!({
        "mode": {"value":2}, "taskModelVersion":1,
        "hitRate": {"enabled":false,"value":0.1,"label":"old label"},
        "largeHitRate": {"enabled":true,"value":0.3},
        "secondInspect": {"value":0.1},
        "largeSecondInspect": {"value":0.9,"enabled":false},
        "smallMiniMumPackageSize": {"value":1},
        "largeMiniMumPackageSize": {"enabled":true,"value":3.9},
        "stopRest":{"enabled":false,"value":10}, "stopRestType":{"value":3},
        "cycleRestTaskTemplateId":{"value":"template_historical"},
        "cycleParticipationCount":{"value":12.5},
        "bagMixPattern": {"value":["免",["费付费"],"p","F"]},
        "smartSelectJoinCount":{"enabled":true},
        "maxAccountsPerRoom":{"value":22},
        "smallJoinFansClub":{"enabled":false},
        "beforeJoinWaitMinSeconds":{"value":99},
        "beforeJoinWaitMaxSeconds":{"value":3.8},
        "redBagRange":"gift","redBagSubTypes":{"value":["common_diamond","common_diamond",false,"unknown"]},
        "minAverageDiamond":"1.5","maxAverageDiamond":{"value":1000001},
        "unknownOldField":"unrecognized",
    });
    let id: i64 = sqlx::query_scalar("insert into task_templates(username,name,payload) values ('template03','Legacy',$1) returning id")
        .bind(&source).fetch_one(f.db()).await.unwrap();
    let rows = f
        .post("lottery/taskTemplateList", &token, json!({}), 200)
        .await;
    let payload = &rows[0]["payload"];
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(payload["taskModelVersion"], 5);
    assert_eq!(
        payload["hitRate"],
        json!({"enabled":true,"value":0.3,"label":"初筛概率"})
    );
    assert_eq!(payload["secondInspect"]["free"], 0.9);
    assert_eq!(payload["secondInspect"]["enabled"], false);
    assert_eq!(payload["smallMiniMumPackageSize"]["paid"], 3);
    assert_eq!(payload["cycleSingleAccountDurationRest"]["value"], 0);
    assert_eq!(payload["cycleRestType"]["value"], 3);
    assert_eq!(
        payload["cycleRestTaskTemplateId"]["value"],
        "template_historical"
    );
    assert_eq!(payload["cycleParticipationCount"]["free"], 13);
    assert_eq!(payload["cycleParticipationCount"]["paid"], 0);
    assert_eq!(payload["bagMixPattern"]["value"], "FPPF");
    assert_eq!(payload["joinCountMode"]["value"], "smart");
    assert_eq!(payload["maxAccountsPerRoom"]["value"], 20);
    assert_eq!(payload["lotteryBagScope"]["value"], "freeOnly");
    assert_eq!(payload["beforeJoinWaitMinSeconds"]["value"], 3);
    assert_eq!(payload["beforeJoinWaitMaxSeconds"]["value"], 60);
    assert_eq!(
        payload["redBagSubTypes"]["value"],
        json!(["common_diamond"])
    );
    assert_eq!(payload["minAverageDiamond"]["value"], 2);
    assert_eq!(payload["maxAverageDiamond"]["value"], 1_000_000);
    assert!(payload.get("unknownOldField").is_none() && payload.get("mode").is_none());
    let copied = f
        .post(
            "lottery/taskTemplateDuplicate",
            &token,
            json!({"id":id,"name":"Current copy"}),
            200,
        )
        .await;
    assert_eq!(&copied["payload"], payload);
    let stored: Value = sqlx::query_scalar("select payload from task_templates where id=$1")
        .bind(id)
        .fetch_one(f.db())
        .await
        .unwrap();
    assert_eq!(stored, source);

    let packet = f.post("lottery/taskTemplateSave", &token, json!({
        "name":"原有配置", "payload":{"mode":{"value":4},"taskModelVersion":3,
            "cycleSingleAccountDuration":{"free":"7","paid":8}, "redBagRange":{"value":"gift"},
            "redBagSubTypes":{"value":[]}, "redBagCopiesCount":{"enabled":true,"value":0}}
    }), 200).await;
    assert_eq!(packet["payload"]["taskType"]["value"], "redBag");
    assert_eq!(packet["payload"]["cycleSingleAccountDuration"]["free"], 7);
    assert_eq!(packet["payload"]["cycleSingleAccountDuration"]["paid"], 0);
    assert_eq!(packet["payload"]["redBagCopiesCount"]["value"], 1);
    assert_eq!(
        packet["payload"]["redBagSubTypes"]["value"],
        json!(["common_gift", "popular_gift", "fansclub_gift"])
    );
    f.database.finish().await;
}
