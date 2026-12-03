use futures_util::poll;
use std::task::Poll;

use super::*;

fn scheduled(deadline: Option<i64>) -> Work {
    Work {
        key: (1, 2),
        member: Member {
            id: 2,
            window_id: 3,
            template_id: 4,
            task_type: "lottery".into(),
            rest_task_type: None,
        },
        batch: 0,
        ready: Semaphore::new(0),
        cancel: watch::channel(false).0,
        match_changed: watch::channel(()).0,
        account: Mutex::default(),
        join_receipt: AsyncMutex::default(),
        schedule: Some(ScheduledWork {
            schedule_id: 5,
            run_id: 6,
            deadline: watch::channel(deadline).0,
            stopped: watch::channel(false).0,
        }),
    }
}

#[test]
fn collection_scope_uses_latest_configured_rest_kind_and_active_fill_kind() {
    let work = scheduled(None);
    let template = |rest, progress| {
        let state = Status::read(
            json!({
                "id":2, "templateId":4, "status":"waiting", "taskType":"lottery",
                "restTaskType":rest, "progress":progress,
            }),
            &work,
        )
        .unwrap();
        let (phase, kind) = state.scope();
        state.collection_kinds(phase, kind)
    };
    let fill = |task_type| {
        json!({
            "resumeAt":"2099-01-01T00:00:00Z", "fill":{"taskType":task_type}
        })
    };
    assert_eq!(template(json!(null), json!(null)), Kinds::LOTTERY);
    assert_eq!(template(json!("redBag"), json!(null)), Kinds::BOTH);
    assert_eq!(template(json!(null), fill("redBag")), Kinds::BOTH);
    assert_eq!(template(json!(null), fill("legacy")), Kinds::BOTH);
}

#[test]
fn assignment_request_preserves_original_legacy_and_tracked_fields() {
    let work = scheduled(None);
    let legacy = json!({"windowId":3,"templateId":4,"fansClubLottery":true,"redBagSpend":true});
    let mut tracked = legacy.clone();
    tracked["liveTaskId"] = json!(2);
    tracked["trackAssignment"] = json!(true);
    tracked["phase"] = json!("main");
    tracked["taskType"] = json!("lottery");

    let request = |template_id, progress, skipped: &[&str]| {
        Status::read(
            json!({"id":2,"templateId":template_id,"status":"waiting",
                "taskType":"lottery","progress":progress}),
            &work,
        )
        .unwrap()
        .assignment_request(&work, skipped)
    };
    assert_eq!(request(json!(9), Value::Null, &[]), legacy);

    let mut legacy_with_skip = legacy.clone();
    legacy_with_skip["skippedActivityIds"] = json!(["17"]);
    assert_eq!(request(Value::Null, Value::Null, &["17"]), legacy_with_skip);

    assert_eq!(request(json!(0), json!({}), &[]), tracked);
    assert_eq!(request(Value::Null, json!({}), &[]), tracked);

    let mut synced = tracked;
    synced["templateId"] = json!(9);
    synced["templateRevision"] = json!(3);
    assert_eq!(
        request(json!(9), json!({"templateRevision":3}), &[]),
        synced
    );

    let mut filling = synced;
    filling["phase"] = json!("rest");
    filling["taskType"] = json!("redBag");
    filling["skippedActivityIds"] = json!(["19"]);
    assert_eq!(
        request(
            json!(9),
            json!({"templateRevision":3, "resumeAt":"2099-01-01T00:00:00Z",
                "fill":{"taskType":"redBag"}}),
            &["19"],
        ),
        filling
    );
}

#[test]
fn assignment_uses_the_original_explicit_and_legacy_retry_rules() {
    for (status, message, explicit, expected) in [
        ("NO_MATCH", "", Some(true), false),
        ("ERROR", "暂时无法分房", None, true),
        ("ERROR", "暂时无法分房", Some(false), false),
        ("ERROR", "本机暂不能判定该模板的首轮筛选条件", None, false),
        ("ERROR", "粉丝团福袋自动参与需要新版桌面程序", None, false),
        (
            "ERROR",
            "本机暂不能判定该模板的首轮筛选条件",
            Some(true),
            true,
        ),
    ] {
        let assignment = Assignment::read(
            json!({"requestId":"3","status":status,"message":message,"retryable":explicit}),
            3,
        )
        .unwrap();
        assert_eq!(assignment.retryable_error(), expected, "{message}");
    }
}

#[test]
fn assignment_accepts_an_optional_key_and_matches_the_original_lottery_scope() {
    for (scope, kind, rejected, paid) in [
        ("freeOnly", json!("8"), true, false),
        ("fansClubOnly", json!(3), true, false),
        ("fansClubOnly", json!("8"), false, true),
        ("all", json!(8), false, true),
        ("freeOnly", Value::Null, false, false),
        ("fansClubOnly", Value::Null, true, false),
        ("", json!(3), false, false),
    ] {
        let assignment = Assignment::read(
            json!({"requestId":"3","status":"ADJUSTED_MATCH","lotteryScope":scope,
                "closeBrowserWhenNoMatch":true,
                "room":{"webRid":"5","lotteryId":"7","endTime":1900000000_i64,"type":kind}}),
            3,
        )
        .unwrap();
        assert!(assignment.assignment_key.is_empty());
        if rejected {
            assert_eq!(assignment.status, "NO_MATCH");
            assert!(assignment.room.is_none());
            assert!(!assignment.message.is_empty());
            assert!(!assignment.close_browser_when_no_match);
        } else {
            assert_eq!(assignment.status, "ADJUSTED_MATCH");
            assert_eq!(assignment.room.unwrap().fans_club_lottery(), paid);
        }
    }
}

#[test]
fn match_recheck_observes_original_rest_bounds() {
    let work = scheduled(None);
    let state = |time| {
        Status::read(
            json!({"id":2,"templateId":4,"status":"waiting","taskType":"lottery",
            "progress":{"resumeAt":time}}),
            &work,
        )
        .unwrap()
    };
    assert_eq!(state(None).recheck_delay(), RECHECK);
    assert_eq!(state(Some("2099-01-01T00:00:00Z")).recheck_delay(), RECHECK);
    assert_eq!(
        state(Some("2000-01-01T00:00:00Z")).recheck_delay(),
        Duration::from_millis(100)
    );
}

#[tokio::test]
async fn match_wake_respects_cancellation_and_the_schedule_deadline() {
    let work = scheduled(Some(now_millis() + 60_000));
    let mut cancelled = work.cancel.subscribe();
    let mut changed = work.match_changed.subscribe();
    work.match_changed.send_replace(());
    assert!(
        timeout(
            Duration::from_secs(1),
            wait_for_match(&work, &mut cancelled, &mut changed, RECHECK, None)
        )
        .await
        .unwrap()
    );

    work.schedule
        .as_ref()
        .unwrap()
        .deadline
        .send_replace(Some(now_millis() - 1));
    work.match_changed.send_replace(());
    assert!(
        !timeout(
            Duration::from_secs(1),
            wait_for_match(&work, &mut cancelled, &mut changed, RECHECK, None)
        )
        .await
        .unwrap()
    );

    work.schedule.as_ref().unwrap().deadline.send_replace(None);
    work.stop();
    assert!(
        !timeout(
            Duration::from_secs(1),
            wait_for_match(&work, &mut cancelled, &mut changed, RECHECK, None)
        )
        .await
        .unwrap()
    );
}

#[test]
fn room_uses_latest_schedule_deadline_with_the_api_snapshot_as_fallback() {
    let work = scheduled(None);
    let deadline = &work.schedule.as_ref().unwrap().deadline;
    assert_eq!(effective_deadline(&work, Some(2_000)), Some(2_000));
    deadline.send_replace(Some(4_000));
    assert_eq!(effective_deadline(&work, Some(2_000)), Some(4_000));
    deadline.send_replace(Some(1_000));
    assert_eq!(effective_deadline(&work, Some(2_000)), Some(1_000));
    deadline.send_replace(None);
    assert_eq!(effective_deadline(&work, Some(2_000)), Some(2_000));
}

#[tokio::test]
async fn shortening_the_schedule_wakes_the_worker_before_its_recheck_interval() {
    let work = scheduled(Some(now_millis() + 60_000));
    let deadline = &work.schedule.as_ref().unwrap().deadline;
    let mut cancelled = work.cancel.subscribe();
    let sleeping = wait(&work, &mut cancelled, Duration::from_secs(5), None);
    tokio::pin!(sleeping);
    assert_eq!(poll!(&mut sleeping), Poll::Pending);
    deadline.send_replace(Some(now_millis() - 1));
    assert!(!timeout(Duration::from_secs(1), sleeping).await.unwrap());
}

#[tokio::test]
async fn extending_the_schedule_keeps_a_sleeping_worker_past_the_original_cutoff() {
    let previous = now_millis() + 200;
    let work = scheduled(Some(previous));
    let deadline = &work.schedule.as_ref().unwrap().deadline;
    let ending = schedule_ended(&work, Some(previous));
    tokio::pin!(ending);
    assert_eq!(poll!(&mut ending), Poll::Pending);
    deadline.send_replace(Some(now_millis() + 60_000));
    tokio::time::sleep(until_millis(previous) + Duration::from_millis(10)).await;
    assert_eq!(poll!(&mut ending), Poll::Pending);
    deadline.send_replace(Some(now_millis() - 1));
    timeout(Duration::from_secs(1), ending).await.unwrap();
}

#[tokio::test]
async fn an_expired_job_cannot_claim_its_reserved_queue_permit() {
    let work = scheduled(Some(now_millis() - 1));
    work.ready.add_permits(1);
    assert!(!permit(&work, None).await);
    assert_eq!(work.ready.available_permits(), 1);
}

#[tokio::test]
async fn scheduled_wait_uses_the_api_deadline_when_dispatch_has_none() {
    let work = scheduled(None);
    let mut cancelled = work.cancel.subscribe();
    let waiting = wait(
        &work,
        &mut cancelled,
        Duration::from_secs(5),
        Some(now_millis() - 1),
    );
    assert!(!timeout(Duration::from_secs(1), waiting).await.unwrap());
}
