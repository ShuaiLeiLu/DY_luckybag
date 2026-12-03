use reqwest::Url;
use tokio::{sync::oneshot, task::JoinHandle};

use super::*;
use crate::{
    browser::{CollectionObservation, CollectionReply, account_status, account_status_from_value},
    collection::details::{string_number, unwrap_single},
    task_sounds::{self, Sound},
};

const PROFILE_PATH: &str = "/aweme/v1/web/user/profile/self/";
const SELF_PATH: &str = "/webcast/user/me/?aid=6383&app_name=douyin_web&live_id=1&device_platform=web&language=zh-CN&browser_language=zh-CN";
const PROFILE_LIMIT: usize = 64 << 10;

impl AccountSession {
    fn record(&mut self, online: bool, at: i64) -> Option<bool> {
        if self.observed_at >= at {
            return None;
        }
        self.observed_at = at;
        let changed = self.online.replace(online) != Some(online);
        self.seen_offline |= !online;
        Some(changed)
    }
}

pub(super) struct TaskBrowser {
    pub(super) page: TaskPage,
    pub(super) waiting_home_opened: bool,
    pub(super) navigation_failed: bool,
    pub(super) keep_page_on_exit: bool,
    observer: Option<(oneshot::Sender<()>, JoinHandle<()>)>,
}

impl TaskBrowser {
    pub(super) async fn observe(
        workspace: &Arc<Workspace>,
        work: &Arc<Work>,
        page: TaskPage,
    ) -> Self {
        {
            let mut account = work.account.lock().unwrap();
            account.online = None;
            account.observed_at = 0;
        }
        let mut observer = None;
        if let Ok(home) = reqwest::Url::parse(workspace.tasks.home())
            && let Some(mut observation) = page.observe_account(home).await
        {
            let (stop, stopped) = oneshot::channel();
            let (workspace, work, page) = (workspace.clone(), work.clone(), page.clone());
            let handle = tokio::spawn(async move {
                tokio::select! {
                    _ = stopped => (),
                    _ = monitor(&workspace, &work, &page, &mut observation) => (),
                }
                observation.stop().await;
            });
            observer = Some((stop, handle));
        }
        Self {
            page,
            observer,
            waiting_home_opened: false,
            navigation_failed: false,
            keep_page_on_exit: false,
        }
    }

    pub(super) async fn replace_page(
        &mut self,
        workspace: &Arc<Workspace>,
        work: &Arc<Work>,
        account: &AccountTarget,
        cancelled: &watch::Receiver<bool>,
    ) -> Result<(), Reply> {
        let page = workspace
            .browsers
            .task_page(workspace, work.key.0, account)
            .await?;
        if !current(workspace, work, cancelled) {
            page.close().await;
            return Err(session_changed());
        }
        self.stop_observing().await;
        let mut next = Self::observe(workspace, work, page).await;
        next.waiting_home_opened = self.waiting_home_opened;
        let previous = std::mem::replace(self, next);
        previous.page.close().await;
        Ok(())
    }

    pub(super) async fn stop_observing(&mut self) {
        if let Some((stop, handle)) = self.observer.take() {
            let _ = stop.send(());
            let _ = handle.await;
        }
    }

    pub(super) async fn check_startup(
        &self,
        workspace: &Arc<Workspace>,
        work: &Work,
        cancelled: &mut watch::Receiver<bool>,
        state: &Status,
    ) -> bool {
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_micros() as i64;
        let observed = tokio::select! {
            biased;
            _ = cancelled.wait_for(|stopped| *stopped) => return false,
            _ = schedule_ended(work, state.deadline()) => return false,
            () = self.page.unavailable() => return false,
            profile = startup_profile(&self.page, workspace.tasks.home()) => profile,
        };
        if !current(workspace, work, cancelled) {
            return false;
        }
        let Some((online, muted_days)) = observed else {
            return true;
        };
        let changed = work.account.lock().unwrap().record(online, at);
        if changed == Some(true) {
            let reply = report(workspace, work, online, at).await;
            apply_observation(workspace, work, &self.page, reply);
        }
        if !current(workspace, work, cancelled) || !self.page.is_available() {
            return false;
        }
        if changed.is_none() || muted_days == 0.0 {
            return true;
        }
        let fields = json!({"id":work.member.id,"status":"accountMuted","mutedDays":muted_days});
        let reply = loop {
            let reply = workspace
                .send(
                    "/api/manager/liveLotteryUpdate",
                    &fields,
                    API_TIMEOUT,
                    Some(work.key.0),
                )
                .await;
            if !reply.retryable || !wait(work, cancelled, RECHECK, state.deadline()).await {
                break reply;
            }
        };
        if !current(workspace, work, cancelled)
            || reply.code != 200
            || reply.data["id"].as_i64() != Some(work.member.id)
        {
            return false;
        }
        if reply.data["status"] == "failed" {
            work.account.lock().unwrap().stop = Some(if reply.data["closeBrowser"] == true {
                OfflineAction::StopClose
            } else {
                OfflineAction::Stop
            });
            self.page.tag_exception(workspace, work.key.0, "muted");
            play_error_sound(workspace, work.key.0);
        }
        reply.data["status"] == "waiting"
    }

    pub(super) async fn action_on_exit(
        &self,
        workspace: &Workspace,
        work: &Work,
    ) -> Option<OfflineAction> {
        let (seen_offline, stop) = {
            let account = work.account.lock().unwrap();
            (account.seen_offline, account.stop)
        };
        if !self.page.is_open() || workspace.session_generation().ok() != Some(work.key.0) {
            return None;
        }
        if stop.is_some() || *work.cancel.borrow() {
            return stop;
        }
        if !seen_offline {
            return None;
        }
        let reply = workspace
            .send(
                "/api/manager/liveLotteryStatus",
                &json!({"id":work.member.id}),
                API_TIMEOUT,
                Some(work.key.0),
            )
            .await;
        if reply.code == 200 && reply.data["id"].as_i64() == Some(work.member.id) {
            return OfflineAction::read(&reply.data["offlineStopAction"]);
        }
        None
    }
}

async fn profile_json(page: &TaskPage, home: &Url, path: &str) -> Option<Value> {
    let response = page
        .collection_request(&home.join(path).ok()?, &[], PROFILE_LIMIT)
        .await?;
    serde_json::from_slice(response.body.as_deref()?).ok()
}

async fn startup_profile(page: &TaskPage, home: &str) -> Option<(bool, f64)> {
    let home = Url::parse(home).ok()?;
    let legacy = profile_json(page, &home, PROFILE_PATH).await?;
    if !legacy.is_object() {
        return None;
    }
    let status = account_status_from_value(CollectionReply::Profile, &legacy);
    if status == Some(true) {
        return Some((true, communication_ban_days(&legacy)));
    }
    if let Some(modern) = profile_json(page, &home, SELF_PATH).await {
        if account_status_from_value(CollectionReply::Account, &modern) == Some(true) {
            return Some((true, 0.0));
        }
        if modern["status_code"].as_f64() == Some(0.0) && modern["data"]["is_anonymous"] == true {
            return Some((false, 0.0));
        }
    }
    if legacy["user"].is_null() {
        return None;
    }
    status.map(|online| (online, 0.0))
}

fn communication_ban_days(profile: &Value) -> f64 {
    let Some(restriction) = profile["user"]["user_ban_info"]
        .as_str()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
    else {
        return 0.0;
    };
    let duration = &restriction["communication_ban"];
    let seconds = match unwrap_single(duration) {
        Value::String(text) => string_number(text),
        Value::Bool(true) if duration == true => Some(1.0),
        value => value.as_f64(),
    };
    seconds
        .filter(|number| number.is_finite())
        .unwrap_or_default()
        / 86_400.0
}

async fn monitor(
    workspace: &Arc<Workspace>,
    work: &Work,
    page: &TaskPage,
    observation: &mut CollectionObservation,
) {
    let mut pending = None;
    loop {
        tokio::select! {
            event = observation.next() => {
                let Some(event) = event else {
                    work.account.lock().unwrap().online = None;
                    return;
                };
                if event.started_micros <= work.account.lock().unwrap().observed_at {
                    continue;
                }
                let Some(online) = observation.body(&event).await
                    .and_then(|bytes| account_status(event.kind, &bytes))
                    .filter(|online| *online || event.kind == CollectionReply::Profile)
                else { continue; };
                let changed = work.account.lock().unwrap().record(online, event.started_micros);
                if changed == Some(true) {
                    pending = Some(Box::pin(report(workspace, work, online, event.started_micros)));
                }
            }
            reply = async { pending.as_mut().unwrap().await }, if pending.is_some() => {
                pending = None;
                apply_observation(workspace, work, page, reply);
                if *work.cancel.borrow() {
                    return;
                }
            }
        }
    }
}

fn apply_observation(workspace: &Arc<Workspace>, work: &Work, page: &TaskPage, reply: Reply) {
    if reply.code != 200 || !current(workspace, work, &work.cancel.subscribe()) {
        return;
    }
    if reply.data == true || reply.data["firstOffline"] == true {
        page.tag_exception(workspace, work.key.0, "offline");
        play_error_sound(workspace, work.key.0);
    }
    if let Some(action) = OfflineAction::read(&reply.data["stopAction"]) {
        work.account.lock().unwrap().stop = Some(action);
        work.stop();
    }
}

fn play_error_sound(workspace: &Arc<Workspace>, generation: u64) {
    let workspace = workspace.clone();
    tokio::spawn(async move { task_sounds::notify(&workspace, generation, Sound::Error).await });
}

async fn report(workspace: &Workspace, work: &Work, online: bool, at: i64) -> Reply {
    let mut cancelled = work.cancel.subscribe();
    if !online {
        let () = tokio::select! {
            _ = cancelled.wait_for(|stopped| *stopped) => return session_changed(),
            _ = work.join_receipt.lock() => (),
        };
    }
    let fields = json!({
        "id":work.member.id,"status":if online {"online"} else {"offline"},
        "observedAt":at,"includeStopAction":true
    });
    let mut delay = Duration::from_millis(250);
    while current(workspace, work, &cancelled) {
        let reply = workspace
            .send(
                "/api/manager/liveAccountObserved",
                &fields,
                API_TIMEOUT,
                Some(work.key.0),
            )
            .await;
        if !reply.retryable || !wait(work, &mut cancelled, delay, None).await {
            return reply;
        }
        delay = (delay * 2).min(RECHECK);
    }
    session_changed()
}

#[cfg(test)]
#[test]
fn startup_mute_uses_the_legacy_number_coercion_without_rounding_days() {
    for (ban, seconds) in [
        (json!(94_608_001), 94_608_001.0),
        (json!("94608000"), 94_608_000.0),
        (json!([[["0x3c"]]]), 60.0),
        (json!(true), 1.0),
        (json!([true]), 0.0),
        (json!(0), 0.0),
        (json!("Infinity"), 0.0),
        (json!(-1), -1.0),
    ] {
        let user_ban_info = json!({"communication_ban":ban}).to_string();
        assert_eq!(
            communication_ban_days(&json!({"user":{"user_ban_info":user_ban_info}})),
            seconds / 86_400.0
        );
    }
    assert_eq!(
        communication_ban_days(&json!({"user":{"user_ban_info":"{"}})),
        0.0
    );
    assert_eq!(
        communication_ban_days(&json!({"user":{"user_ban_info":{"communication_ban":1}}})),
        0.0
    );
}

#[cfg(test)]
#[test]
fn a_late_startup_profile_cannot_replace_a_newer_passive_observation() {
    let mut account = AccountSession::default();
    assert_eq!(account.record(false, 120), Some(true));
    assert_eq!(account.record(true, 110), None);
    assert_eq!(account.online, Some(false));
    assert_eq!(account.record(false, 130), Some(false));
    assert_eq!(account.record(true, 140), Some(true));
    assert_eq!(account.online, Some(true));
    assert!(account.seen_offline);
}

#[cfg(test)]
#[tokio::test]
async fn report_waits_for_a_pending_participation_receipt_and_honors_stop() {
    use crate::{
        browser::tests::{Server, login},
        tasks::tests::auth,
    };
    use axum::{Json, routing::post};
    use futures_util::poll;

    let (calls, mut received) = tokio::sync::mpsc::unbounded_channel();
    let server = Server::run(auth().route(
        "/api/manager/liveAccountObserved",
        post(move |Json(body): Json<Value>| {
            calls.send(body).unwrap();
            async { Json(json!({"code":200,"data":{"firstOffline":true,"stopAction":"stop"}})) }
        }),
    ))
    .await;
    let workspace = Workspace::connect(server.0, String::new()).unwrap();
    login(&workspace).await;
    let generation = workspace.session_generation().unwrap();
    let member =
        serde_json::from_value(json!({"id":2,"templateId":1,"windowId":1,"taskType":"lottery"}))
            .unwrap();
    let work = workspace
        .tasks
        .enqueue(generation, 0, vec![member])
        .unwrap()
        .remove(0);
    let receipt = work.join_receipt.lock().await;
    let delivery = report(&workspace, &work, false, 101);
    tokio::pin!(delivery);
    assert!(poll!(&mut delivery).is_pending());
    assert!(received.try_recv().is_err());
    drop(receipt);
    let reply = timeout(API_TIMEOUT, delivery).await.unwrap();
    assert_eq!(reply.data["stopAction"], "stop");
    assert_eq!(
        received.try_recv().unwrap(),
        json!({"id":2,"status":"offline","observedAt":101,"includeStopAction":true})
    );

    let _receipt = work.join_receipt.lock().await;
    let cancelled = report(&workspace, &work, false, 102);
    tokio::pin!(cancelled);
    assert!(poll!(&mut cancelled).is_pending());
    work.stop();
    assert_eq!(timeout(API_TIMEOUT, cancelled).await.unwrap().code, 409);
    assert!(received.try_recv().is_err());
}
