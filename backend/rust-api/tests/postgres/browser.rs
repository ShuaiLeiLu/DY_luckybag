use super::*;

fn window<'a>(groups: &'a Value, external: &str) -> &'a Value {
    groups
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| group["windows"].as_array().unwrap())
        .find(|window| window["externalId"] == external)
        .unwrap()
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn original_catalog_field_spellings_merge_without_deleting_existing_windows() {
    let f = Fixture::start().await;
    let (_, token) = f.seed_session("browser04", 'z').await;
    let catalog = "browser/syncCatalog";
    let list = "manager/getGroupList";
    let stored = f
        .post(
            catalog,
            &token,
            json!({"groups":[{"externalId":"g","name":"Initial",
                "windows":[{"externalId":"w","name":"Stored","seq":17}]}]}),
            200,
        )
        .await;
    let id = window(&stored, "w")["id"].clone();
    let upper = f
        .post(
            catalog,
            &token,
            json!({"GROUPS":[{"EXTERNALID":"g","NAME":"Uppercase",
                "WINDOWS":[{"EXTERNALID":"w","NAME":"Existing","SEQ":18}]}]}),
            200,
        )
        .await;
    assert_eq!(upper[0]["name"], "Uppercase");
    assert_eq!(window(&upper, "w")["id"], id);
    assert_eq!(window(&upper, "w")["seq"], 18);
    for body in [
        json!({"GROUPS":"invalid"}),
        json!({"GROUPS":"invalid", "groups":[{"externalId":"g"}]}),
        json!({"GROUPS":[{"EXTERNALID":"g","WINDOWS":[{"EXTERNALID":"w","SEQ":"18"}]}]}),
        json!({"groups":[{"externalId":"g","windows":[{"externalId":"w","seq":18.0}]}]}),
    ] {
        f.post(catalog, &token, body, 400).await;
        assert_eq!(f.post(list, &token, json!({}), 200).await, upper);
    }
    let mixed = f
        .post(
            catalog,
            &token,
            json!({
                "GROUPſ":[{"EXTERNALID":"g","externalId":null,"NAME":"Early","name":null,
                    "WINDOWſ":[{"EXTERNALID":"w","NAME":"Still stored","SEQ":21,"seq":null},
                               {"EXTERNALID":"other","SEQ":3}]}],
                "groups":[{"name":"Late","WINDOWS":[{"name":"Renamed"},null]}]
            }),
            200,
        )
        .await;
    assert_eq!(mixed[0]["name"], "Late");
    let renamed = window(&mixed, "w");
    assert_eq!(renamed["id"], id);
    assert_eq!(renamed["name"], "Renamed");
    assert_eq!(renamed["seq"], 21);
    assert_eq!(window(&mixed, "other")["name"], "窗口 3");
    assert_eq!(
        f.post(
            catalog,
            &token,
            json!({"GROUPS":[{"EXTERNALID":"g"}],"groups":null}),
            200
        )
        .await,
        json!([])
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn synchronizes_catalog_without_rewriting_unchanged_rows_or_replacing_browser_profiles() {
    let f = Fixture::start().await;
    let (owner, a) = f.seed_session("browser01", 'g').await;
    let (other, b) = f.seed_session("browser02", 'h').await;
    let catalog = "browser/syncCatalog";
    let list = "manager/getGroupList";
    let local_group: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name) values ($1,'Local') returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    sqlx::query("insert into browser_windows(user_id,group_id,name) values ($1,$2,'Independent')")
        .bind(owner)
        .bind(local_group)
        .execute(f.db())
        .await
        .unwrap();
    assert_eq!(f.post(list, &b, json!({}), 200).await, json!([]));
    f.post(catalog, &a, json!({"groups":"not an array"}), 400)
        .await;
    f.post(
        catalog,
        &a,
        json!({"groups":[{"externalId":"nul\0id"}]}),
        500,
    )
    .await;
    let first = json!({"groups":[
        {"externalId":"A","name":"First","windows":[
            {"externalId":"w1","seq":1,"name":" Shared\n "},
            {"externalId":"w2","seq":2,"name":"Shared"},
            {"externalId":"w3","seq":2,"name":"Shared"},
            {"externalId":"w4","seq":-2147483649i64,"name":"\t"},
        ]},
        {"externalId":"B","name":"Second","windows":[
            {"externalId":"w1","seq":3,"name":"Duplicate"},
            {"externalId":"stale","seq":5,"name":"Discard"},
        ]},
        {"externalId":"C","name":"Local","windows":[]}
    ]});
    let initial = f.post(catalog, &a, first.clone(), 200).await;
    assert_eq!(window(&initial, "w1")["name"], "Shared");
    assert_eq!(window(&initial, "w2")["name"], "Shared #2");
    assert_eq!(window(&initial, "w3")["name"], "Shared (w3)");
    assert_eq!(window(&initial, "w4")["name"], "窗口 4");
    assert!(window(&initial, "w4").get("seq").is_none());
    assert!(
        initial
            .as_array()
            .unwrap()
            .iter()
            .any(|group| group["name"] == "Local #3")
    );
    let id = window(&initial, "w1")["id"].as_i64().unwrap();
    let stale = window(&initial, "stale")["id"].as_i64().unwrap();
    let profile = f
        .post(
            "browser/openAccountBrowser",
            &a,
            json!({"windowId":id}),
            200,
        )
        .await;
    assert_eq!(profile["externalId"], "w1");
    assert_eq!(profile["seq"], 1);
    assert!(profile["profileId"].as_str().is_some());
    f.post(
        "browser/openAccountBrowser",
        &b,
        json!({"windowId":id}),
        404,
    )
    .await;

    let versions = || {
        sqlx::query_scalar::<_, String>(
            "select xmin::text from browser_windows where user_id=$1 order by id",
        )
        .bind(owner)
        .fetch_all(f.db())
    };
    let before = versions().await.unwrap();
    let mut out_of_range = first.clone();
    out_of_range["groups"][0]["windows"][3]["seq"] = json!(2147483648i64);
    f.post(catalog, &a, out_of_range, 500).await;
    let mut with_ignored_group = first;
    with_ignored_group["groups"]
        .as_array_mut()
        .unwrap()
        .push(json!({"externalId":"A","windows":[{"externalId":"nul\0id"}]}));
    assert_eq!(f.post(catalog, &a, with_ignored_group, 200).await, initial);
    assert_eq!(before, versions().await.unwrap());

    let template: i64 = sqlx::query_scalar(
        "insert into task_templates(username,name) values ('browser01','My template') returning id",
    )
    .fetch_one(f.db())
    .await
    .unwrap();
    let inaccessible: i64 = sqlx::query_scalar(
        "insert into task_templates(username,name) values ('browser02','Private') returning id",
    )
    .fetch_one(f.db())
    .await
    .unwrap();
    let unbound = "browser/bindTaskTemplate";
    f.post(
        unbound,
        &a,
        json!({"templateId":template,"windowIds":[id,id]}),
        400,
    )
    .await;
    f.post(
        unbound,
        &a,
        json!({"templateId":inaccessible,"windowIds":[id]}),
        404,
    )
    .await;
    f.post(
        unbound,
        &a,
        json!({"templateId":template,"windowIds":[id,999999]}),
        404,
    )
    .await;
    let bound: Option<i64> =
        sqlx::query_scalar("select task_template_id from browser_windows where id=$1")
            .bind(id)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert!(bound.is_none());
    f.post(
        unbound,
        &a,
        json!({"templateId":template,"windowIds":[id.to_string()]}),
        200,
    )
    .await;
    f.post(
        "browser/updateWallet",
        &a,
        json!({"windowId":id,"diamonds":"12.34"}),
        200,
    )
    .await;
    f.post(
        "browser/updateWallet",
        &b,
        json!({"windowId":id,"diamonds":"120.00"}),
        404,
    )
    .await;
    let tags = json!({id.to_string():["captcha","offline","captcha","invalid",null]});
    f.post(
        "database/jsondb/set",
        &a,
        json!({"key":"exceptionTags","value":tags}),
        200,
    )
    .await;
    let tagged = f.post(list, &a, json!({}), 200).await;
    assert_eq!(
        window(&tagged, "w1"),
        &json!({
            "id":id,"externalId":"w1","seq":1,"name":"Shared",
            "templateId":template,"templateName":"My template","walletDiamonds":"12.34",
            "exceptionTags":["captcha","offline"],"lotteryParticipationCount":0,
            "winningCount":0,"totalDiamonds":0,"spendDiamond":0,"redBagParticipationCount":0,
            "redBagWinningCount":0,"redBagTotalDiamonds":0,"redBagSpendDiamond":0,
        })
    );
    f.post("browser/clearExceptionTags", &a, json!({}), 200)
        .await;

    let retained: i64 =
        sqlx::query_scalar("select id from browser_groups where user_id=$1 and external_id='C'")
            .bind(owner)
            .fetch_one(f.db())
            .await
            .unwrap();
    sqlx::query("insert into browser_windows(user_id,group_id,name) values ($1,$2,'Local in external group')")
        .bind(owner).bind(retained).execute(f.db()).await.unwrap();
    f.post(
        catalog,
        &b,
        json!({"groups":[{"externalId":"A","name":"Private Group",
        "windows":[{"externalId":"w1","name":"Private Window"}]}]}),
        200,
    )
    .await;

    let swapped = f.post(catalog, &a, json!({"groups":[
        {"externalId":"A","name":"Second","windows":[{"externalId":"w2","seq":2,"name":"Shared"}]},
        {"externalId":"B","name":"First","windows":[{"externalId":"w1","seq":4,"name":"Shared"}]},
        {"externalId":"D","name":"Local #3","windows":[]}
    ]}), 200).await;
    assert_eq!(
        swapped
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["externalId"] == "B")
            .unwrap()["name"],
        "First"
    );
    assert_eq!(
        swapped
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["externalId"] == "D")
            .unwrap()["name"],
        "Local #3"
    );
    let saved = window(&swapped, "w1");
    assert_eq!(saved["id"], id);
    assert_eq!(saved["templateId"], template);
    assert_eq!(saved["templateName"], "My template");
    assert_eq!(saved["walletDiamonds"], "12.34");
    assert_eq!(saved["exceptionTags"], json!([]));
    assert_eq!(saved["redBagParticipationCount"], 0);
    let moved = f
        .post(
            "browser/openAccountBrowser",
            &a,
            json!({"windowId":id}),
            200,
        )
        .await;
    assert_eq!(moved["profileId"], profile["profileId"]);
    assert_eq!(moved["seq"], 4);
    f.post(
        "browser/openAccountBrowser",
        &a,
        json!({"windowId":stale}),
        404,
    )
    .await;

    let remaining = f.post(catalog, &a, json!({"groups":[]}), 200).await;
    assert_eq!(remaining.as_array().unwrap().len(), 2);
    assert!(remaining.as_array().unwrap().iter().any(
        |group| group["externalId"] == "C" && group["name"] == format!("__sync_tmp_{retained}")
    ));
    let other_id: i64 =
        sqlx::query_scalar("select id from browser_windows where user_id=$1 and external_id='w1'")
            .bind(other)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_ne!(other_id, id);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn catalog_sync_reuses_ids_committed_by_another_writer() {
    use std::time::Duration;

    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("browserconcurrent", 'm').await;
    let mut writer = f.db().begin().await.unwrap();
    let pid: i32 =
        sqlx::query_scalar("select pg_backend_pid() from users where id=$1 for no key update")
            .bind(owner)
            .fetch_one(&mut *writer)
            .await
            .unwrap();
    let group: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name,external_id) values($1,'Before','group') returning id",
    )
    .bind(owner)
    .fetch_one(&mut *writer)
    .await
    .unwrap();
    let (id, profile): (i64, String) = sqlx::query_as(
        "insert into browser_windows(user_id,group_id,name,external_id)
         values($1,$2,'Old window','window') returning id,profile_id::text",
    )
    .bind(owner)
    .bind(group)
    .fetch_one(&mut *writer)
    .await
    .unwrap();
    let sync = f.post(
        "browser/syncCatalog",
        &token,
        json!({"groups":[{"externalId":"group","name":"Renamed","windows":[
            {"externalId":"window","name":"New window","seq":2}
        ]}]}),
        200,
    );
    let release = async {
        tokio::time::timeout(Duration::from_secs(6), async {
            loop {
                let blocked: bool = sqlx::query_scalar(
                    "select exists(select 1 from pg_stat_activity
                     where application_name=$1 and $2=any(pg_blocking_pids(pid)))",
                )
                .bind(&f.database.schema)
                .bind(pid)
                .fetch_one(f.db())
                .await
                .unwrap();
                if blocked {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("catalog sync did not wait for the active writer");
        writer.commit().await.unwrap();
    };
    let (catalog, ()) = tokio::join!(sync, release);
    assert_eq!(catalog[0]["id"], group);
    assert_eq!(catalog[0]["name"], "Renamed");
    assert_eq!(window(&catalog, "window")["id"], id);
    assert_eq!(window(&catalog, "window")["name"], "New window");
    let opened = f
        .post(
            "browser/openAccountBrowser",
            &token,
            json!({"windowId":id}),
            200,
        )
        .await;
    assert_eq!(opened["profileId"], profile);
    assert_eq!(opened["seq"], 2);
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn editing_existing_catalog_entries_does_not_consume_new_group_or_window_ids() {
    let f = Fixture::start().await;
    let (_, token) = f.seed_session("browser03", 'i').await;
    let catalog = "browser/syncCatalog";
    let initial = f
        .post(
            catalog,
            &token,
            json!({"groups":[
                {"externalId":"a","name":"One","windows":[{"externalId":"w1","name":"First"}]},
                {"externalId":"b","name":"Two","windows":[{"externalId":"w2","name":"Second"}]}
            ]}),
            200,
        )
        .await;
    let group_id = |groups: &Value, external: &str| {
        groups
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["externalId"] == external)
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let window_id =
        |groups: &Value, external: &str| window(groups, external)["id"].as_i64().unwrap();
    let last_group = group_id(&initial, "b");
    let last_window = window_id(&initial, "w2");

    let edited = f.post(catalog, &token, json!({"groups":[
        {"externalId":"a","name":"Two","windows":[{"externalId":"w2","name":"New second","seq":2}]},
        {"externalId":"b","name":"One","windows":[{"externalId":"w1","name":"New first","seq":1}]}
    ]}), 200).await;
    assert_eq!(group_id(&edited, "a"), group_id(&initial, "a"));
    assert_eq!(group_id(&edited, "b"), last_group);
    assert_eq!(window_id(&edited, "w1"), window_id(&initial, "w1"));
    assert_eq!(window_id(&edited, "w2"), last_window);

    let mixed = json!({"groups":[
        {"externalId":"a","name":"Z","windows":[{"externalId":"w2","name":"Second","seq":4},
            {"externalId":"w-z","name":"Z","seq":3}]},
        {"externalId":"z","name":"Two","windows":[{"externalId":"w-a","name":"A"}]},
        {"externalId":"b","name":"One","windows":[{"externalId":"w1","name":"New first","seq":1}]},
        {"externalId":"c","name":"A","windows":[]}
    ]});
    let (updated, repeated) = tokio::join!(
        f.post(catalog, &token, mixed.clone(), 200),
        f.post(catalog, &token, mixed, 200),
    );
    assert_eq!(repeated, updated);
    assert_eq!(group_id(&updated, "z"), last_group + 1);
    assert_eq!(group_id(&updated, "c"), last_group + 2);
    assert_eq!(window_id(&updated, "w-z"), last_window + 1);
    assert_eq!(window_id(&updated, "w-a"), last_window + 2);
    assert_eq!(window_id(&updated, "w2"), last_window);
    f.database.finish().await;
}
