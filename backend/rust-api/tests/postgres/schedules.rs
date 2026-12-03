use super::*;

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn schedule_changes_commit_before_reading_the_updated_list() {
    use std::time::Duration;

    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("plans005", 'U').await;
    let schedule: i64 = sqlx::query_scalar(
        "insert into local_task_schedules(user_id,name,group_ids,template_id,start_minute,end_minute,enabled)
         values($1,'Remove me','{}',0,0,1,false) returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let mut blocker = f.db().begin().await.unwrap();
    sqlx::query("lock table task_template_aliases in access exclusive mode")
        .execute(&mut *blocker)
        .await
        .unwrap();

    let check_commit = async {
        let result = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let present: bool = sqlx::query_scalar(
                    "select exists(select 1 from local_task_schedules where id=$1)",
                )
                .bind(schedule)
                .fetch_one(f.db())
                .await
                .unwrap();
                if !present {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await;
        blocker.rollback().await.unwrap();
        result
    };
    let (response, committed) = tokio::join!(
        f.post("taskSchedules/remove", &token, json!({"id":schedule}), 200),
        check_commit,
    );
    assert!(committed.is_ok(), "the stalled list delayed the deletion");
    assert_eq!(response, json!([]));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn schedule_lists_choose_the_original_lowest_template_id_for_conflicting_references() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("plans003", 'S').await;
    let (_, other_token) = f.seed_session("plans004", 'T').await;
    sqlx::raw_sql(
        "insert into task_templates(id,username,name,template_ref) values
            (1,'plans003','Low','low-current'),(2,'plans003','High','high-current'),
            (3,'plans004','Private','private-current');
         insert into task_template_aliases(username,template_id,reference) values
            ('plans003',1,'indirect'),('plans003',1,'high-current'),
            ('plans003',2,'low-current'),('plans004',3,'private-alias');",
    )
    .execute(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into local_task_schedules(user_id,name,group_ids,template_id,template_ref,start_minute,end_minute,enabled)
         select $1,label,array['Legacy group'],template,reference,0,1,false
         from (values
            (1,'numeric',2,'high-current'),(2,'older alias',0,'high-current'),
            (3,'older reference',0,'low-current'),(4,'alias only',0,'indirect'),
            (5,'private reference',0,'private-current'),(6,'private alias',0,'private-alias'),
            (7,'inaccessible numeric',3,'low-current'),(8,'no reference',0,'')
         ) plans(position,label,template,reference) order by position",
    )
    .bind(owner)
    .execute(f.db())
    .await
    .unwrap();
    let list = "taskSchedules/list";
    let response = f.post(list, &token, json!({}), 200).await;
    let choices = response
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["templateId"].as_i64().unwrap(),
                row["templateName"].as_str().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        choices,
        [
            (2, "High"),
            (1, "Low"),
            (1, "Low"),
            (1, "Low"),
            (0, ""),
            (0, ""),
            (3, ""),
            (0, ""),
        ]
    );
    assert_eq!(f.post(list, &other_token, json!({}), 200).await, json!([]));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn scheduled_plan_list_resolves_old_references_and_shows_today_run_state() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("plans001", 'q').await;
    let (other, other_token) = f.seed_session("plans002", 'r').await;
    let list = "taskSchedules/list";
    assert_eq!(f.post(list, &token, json!({}), 200).await, json!([]));
    let template: i64 = sqlx::query_scalar(
        "insert into task_templates(username,name) values('plans001','Referenced template') returning id",
    ).fetch_one(f.db()).await.unwrap();
    sqlx::query("insert into task_template_aliases(username,template_id,reference) values ('plans001',$1,'old-ref')")
        .bind(template).execute(f.db()).await.unwrap();
    let group: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name) values($1,'Live group') returning id",
    )
    .bind(owner)
    .fetch_one(f.db())
    .await
    .unwrap();
    let private: i64 = sqlx::query_scalar(
        "insert into browser_groups(user_id,name) values($1,'Private') returning id",
    )
    .bind(other)
    .fetch_one(f.db())
    .await
    .unwrap();
    let schedule: i64 = sqlx::query_scalar(
        "insert into local_task_schedules(user_id,name,group_ids,template_id,template_ref,start_minute,end_minute,enabled,browser_group_ids)
         values ($1,'Overnight',array[]::text[],0,'old-ref',1380,75,true,array[$2,$3]::bigint[]) returning id",
    ).bind(owner).bind(group).bind(private).fetch_one(f.db()).await.unwrap();
    sqlx::query(
        "insert into local_task_schedules(user_id,name,group_ids,template_id,start_minute,end_minute,enabled)
         values ($1,'Disabled',array['legacy'],$2,0,60,false),($3,'Private schedule',array['private'],$2,10,20,true)",
    ).bind(owner).bind(template).bind(other).execute(f.db()).await.unwrap();
    let day = Utc::now()
        .with_timezone(&chrono::FixedOffset::east_opt(8 * 3600).unwrap())
        .date_naive();
    let run: i64 = sqlx::query_scalar(
        "insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message,live_cleanup_until)
         values ($1,$2,now()+interval '1 hour','completed','Waiting for cleanup',now()+interval '1 minute') returning id",
    ).bind(schedule).bind(day).fetch_one(f.db()).await.unwrap();
    sqlx::query(
        "insert into local_task_schedule_runs(schedule_id,run_day,deadline_at,state,message,legacy_id,superseded)
         values ($1,$2,now(),'skipped','old run','old',false),($1,$2,now(),'completed','obsolete',null,true)",
    ).bind(schedule).bind(day).execute(f.db()).await.unwrap();
    sqlx::query(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,schedule_run_id)
         values ($1,10,$2,'stopped',$3),($1,11,$2,'stopped',$3)",
    )
    .bind(owner)
    .bind(template)
    .bind(run)
    .execute(f.db())
    .await
    .unwrap();
    let plans = f.post(list, &token, json!({}), 200).await;
    assert_eq!(plans.as_array().unwrap().len(), 2);
    assert_eq!(
        plans[0],
        json!({
            "id":schedule,"name":"Overnight","groupIds":[],"browserGroupIds":[group,private],
            "browserGroupNames":["Live group",format!("分组 #{private} 不可用")],
            "templateId":template,"templateName":"Referenced template","startTime":"23:00",
            "endTime":"01:15","enabled":true,"revision":1,"execution":"live","state":"stopping",
            "message":"Waiting for cleanup","taskIds":[],"taskGroups":[],"liveWindowCount":2,
        })
    );
    assert_eq!(plans[1]["state"], "disabled");
    assert!(plans[1].get("browserGroupIds").is_none());
    let other_output = f.post(list, &other_token, json!({}), 200).await;
    assert_eq!(other_output.as_array().unwrap().len(), 1);
    assert_eq!(other_output[0]["state"], "waiting");
    assert_eq!(other_output[0]["templateName"], "");
    f.database.finish().await;
}
