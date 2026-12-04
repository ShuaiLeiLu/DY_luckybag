use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    sync::{oneshot, watch},
    time::timeout,
};

use crate::{
    Reply, Workspace,
    browser::{self, AccountTarget},
    tasks::{self, LOOKUP_CONCURRENCY, StartKind},
};

use super::{
    feed::Kinds,
    online,
    upload::{self, UploadQueue},
};

const THREADS: f64 = 5.0;
const CALL: Duration = Duration::from_secs(5);
const NO_CK: &str = "请先在 CK 管理中添加采集 CK";
const BITBROWSER_NO_COOKIE: &str =
    "所选比特浏览器分组没有可用 Cookie，请先在比特窗口中登录抖音或手动导入 CK。";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AutoImportedCookie {
    pub(crate) seq: String,
    pub(crate) group_name: String,
    pub(crate) ck: String,
}

pub(crate) struct Collection {
    state: Mutex<State>,
    online: tokio::sync::Mutex<online::Refresh>,
    auto_imported: Mutex<(u64, Vec<AutoImportedCookie>)>,
}

struct State {
    generation: u64,
    scope: Kinds,
    threads: f64,
    job: Option<Arc<Job>>,
    restart_sources: Option<Sources>,
}

enum Sources {
    BitBrowserGroup(Vec<AccountTarget>),
    Cookies(Vec<String>),
}

#[derive(Debug)]
enum StartupFailure {
    Account(String),
}

impl StartupFailure {
    fn message(&self) -> &str {
        match self {
            Self::Account(reason) => reason,
        }
    }

    fn reply(self) -> Reply {
        match self {
            Self::Account(reason) => {
                Reply::error(424, format!("所选账号窗口未能启动采集。{reason}"))
            }
        }
    }
}

type Startup = oneshot::Sender<Result<(), StartupFailure>>;

struct Job {
    stop: watch::Sender<bool>,
    status: Mutex<Status>,
    initial_scope: Kinds,
    threads: usize,
    automatic: bool,
}

struct PendingCollection<'a>(Option<&'a Job>);

impl Drop for PendingCollection<'_> {
    fn drop(&mut self) {
        if let Some(job) = self.0 {
            job.stop();
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    status: &'static str,
    checked: usize,
    submitted: usize,
    lottery_live_room_count: usize,
    red_bag_live_room_count: usize,
    available_ck: usize,
    total_ck: usize,
    active_thread_count: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    automatic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    account_session: Option<&'static str>,
}

impl Status {
    fn new(status: &'static str) -> Self {
        Self {
            status,
            checked: 0,
            submitted: 0,
            lottery_live_room_count: 0,
            red_bag_live_room_count: 0,
            available_ck: 0,
            total_ck: 0,
            active_thread_count: 0,
            message: String::new(),
            automatic: None,
            source_count: None,
            account_session: None,
        }
    }
}

impl Default for Collection {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                generation: 0,
                scope: Kinds::BOTH,
                threads: THREADS,
                job: None,
                restart_sources: None,
            }),
            online: tokio::sync::Mutex::default(),
            auto_imported: Mutex::new((0, Vec::new())),
        }
    }
}

impl Job {
    fn stop(&self) {
        let mut status = self.status.lock().unwrap();
        if status.status == "running" {
            status.status = "stopping";
            self.stop.send_replace(true);
        }
    }

    fn progress(&self, checked: usize, lottery: usize, red_bag: usize) {
        let mut status = self.status.lock().unwrap();
        status.checked += checked;
        status.lottery_live_room_count += lottery;
        status.red_bag_live_room_count += red_bag;
        status.submitted = status.lottery_live_room_count + status.red_bag_live_room_count;
    }

    fn scope(&self, needed: Kinds) -> Kinds {
        if !needed.is_empty() {
            needed
        } else if !self.initial_scope.is_empty() {
            self.initial_scope
        } else {
            Kinds::BOTH
        }
    }
}

impl State {
    fn reply(&self, needed: Kinds) -> Reply {
        let (mut data, active) = if let Some(job) = &self.job {
            let status = job.status.lock().unwrap();
            let data = serde_json::to_value(&*status).unwrap();
            (data, matches!(status.status, "running" | "stopping"))
        } else {
            (json!(Status::new("idle")), false)
        };
        data["threadCount"] = json!(self.threads);
        let scope = self
            .job
            .as_ref()
            .filter(|job| active && job.automatic)
            .map_or(self.scope, |job| job.scope(needed));
        data["scope"] = json!(match scope {
            Kinds::LOTTERY => "lottery",
            Kinds::RED_BAG => "redBag",
            _ => "all",
        });
        Reply::data(data)
    }

    fn busy(&self) -> bool {
        self.job
            .as_ref()
            .is_some_and(|job| matches!(job.status.lock().unwrap().status, "running" | "stopping"))
    }

    fn is_running(&self, job: &Arc<Job>) -> bool {
        self.job
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, job))
            && job.status.lock().unwrap().status == "running"
    }

    fn begin(&mut self, initial_scope: Kinds, automatic: bool) -> Arc<Job> {
        let job = Arc::new(Job {
            stop: watch::channel(false).0,
            status: Mutex::new(Status {
                automatic: automatic.then_some(true),
                ..Status::new("running")
            }),
            initial_scope,
            threads: self.threads.ceil() as usize,
            automatic,
        });
        self.restart_sources = None;
        self.job = Some(Arc::clone(&job));
        job
    }

    fn schedule(
        &mut self,
        targets: Vec<AccountTarget>,
        prepared_cookies: Vec<String>,
    ) -> Option<(Arc<Job>, Sources)> {
        if targets.is_empty() && prepared_cookies.is_empty() {
            return None;
        }
        if let Some(job) = &self.job {
            let status = job.status.lock().unwrap().status;
            if status == "running" {
                return None;
            }
            if status == "stopping" {
                if !prepared_cookies.is_empty() {
                    self.restart_sources = Some(Sources::Cookies(prepared_cookies));
                } else {
                    let mut saved = match self.restart_sources.take() {
                        Some(Sources::BitBrowserGroup(targets)) => targets,
                        _ => Vec::new(),
                    };
                    for target in targets {
                        if !saved.iter().any(|current| current.same_profile(&target)) {
                            saved.push(target);
                        }
                    }
                    self.restart_sources = Some(Sources::BitBrowserGroup(saved));
                }
                return None;
            }
        }
        if !prepared_cookies.is_empty() {
            return Some((
                self.begin(Kinds::NONE, true),
                Sources::Cookies(prepared_cookies),
            ));
        }
        Some((
            self.begin(Kinds::NONE, true),
            Sources::BitBrowserGroup(targets),
        ))
    }

    fn finish(
        &mut self,
        generation: u64,
        job: &Arc<Job>,
        outcome: &Result<(), String>,
        prepared_cookies: Option<Vec<String>>,
    ) -> Option<(Arc<Job>, Sources)> {
        {
            let mut status = job.status.lock().unwrap();
            status.active_thread_count = 0;
            if let Err(reason) = outcome
                && status.status != "stopping"
            {
                status.status = "failed";
                status.message.clone_from(reason);
            } else {
                status.status = "stopped";
            }
        }
        if self.generation != generation
            || !self
                .job
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, job))
        {
            return None;
        }
        let sources = self.restart_sources.take()?;
        let prepared_cookies = prepared_cookies?;
        match sources {
            Sources::BitBrowserGroup(targets) => self.schedule(targets, prepared_cookies),
            Sources::Cookies(cookies) => {
                let cookies = if !prepared_cookies.is_empty() {
                    prepared_cookies
                } else {
                    cookies
                };
                self.schedule(Vec::new(), cookies)
            }
        }
    }
}

fn parse_scope(scope: &str) -> Option<Kinds> {
    match scope {
        "lottery" => Some(Kinds::LOTTERY),
        "redBag" => Some(Kinds::RED_BAG),
        "all" => Some(Kinds::BOTH),
        _ => None,
    }
}

impl Collection {
    pub(crate) fn reset(&self, generation: u64) {
        let mut state = self.state.lock().unwrap();
        if let Some(job) = state.job.take() {
            job.stop();
        }
        state.restart_sources = None;
        state.generation = generation;
        drop(state);
        *self.auto_imported.lock().unwrap() = (generation, Vec::new());
    }

    fn record_auto_imported(&self, generation: u64, cookies: &[AutoImportedCookie]) {
        if cookies.is_empty() {
            return;
        }
        let mut guard = self.auto_imported.lock().unwrap();
        if guard.0 != generation {
            guard.0 = generation;
            guard.1.clear();
        }
        for item in cookies {
            if !guard.1.iter().any(|existing| existing.ck == item.ck) {
                guard.1.push(item.clone());
            }
        }
    }

    pub(crate) fn stop_automatic(&self, generation: u64) {
        let mut state = self.state.lock().unwrap();
        if state.generation != generation {
            return;
        }
        state.restart_sources = None;
        if let Some(job) = &state.job
            && job.automatic
        {
            job.stop();
        }
    }

    pub(crate) fn status(&self, workspace: &Workspace, stop: bool) -> Reply {
        let generation = match workspace.session_generation() {
            Ok(value) => value,
            Err(reply) => return reply,
        };
        let needed = workspace.tasks.collection_kinds(generation);
        let mut state = self.state.lock().unwrap();
        if state.generation != generation {
            return session_changed();
        }
        if stop {
            state.restart_sources = None;
            if let Some(job) = &state.job {
                job.stop();
            }
        }
        state.reply(needed)
    }

    pub(crate) fn threads(&self, workspace: &Workspace, threads: f64) -> Reply {
        let generation = match workspace.session_generation() {
            Ok(value) => value,
            Err(reply) => return reply,
        };
        let mut state = self.state.lock().unwrap();
        if state.generation != generation {
            return session_changed();
        }
        if state.busy() {
            return Reply::error(409, "请在采集停止后修改线程数。");
        }
        state.threads = threads.clamp(1.0, THREADS);
        state.reply(Kinds::NONE)
    }

    pub(crate) fn scope(&self, workspace: &Workspace, scope: &str) -> Reply {
        let generation = match workspace.session_generation() {
            Ok(value) => value,
            Err(reply) => return reply,
        };
        let needed = workspace.tasks.collection_kinds(generation);
        let mut state = self.state.lock().unwrap();
        if state.generation != generation {
            return session_changed();
        }
        let Some(scope) = parse_scope(scope) else {
            return Reply::error(400, "请选择有效的采集范围。");
        };
        state.scope = scope;
        state.reply(needed)
    }
}

pub(crate) fn take_auto_imported_cookies(workspace: &Workspace) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let mut guard = workspace.collection.auto_imported.lock().unwrap();
    if guard.0 != generation {
        guard.0 = generation;
        guard.1.clear();
        return Reply::data(json!({ "cookies": [] }));
    }
    let items = std::mem::take(&mut guard.1);
    Reply::data(json!({ "cookies": items }))
}

pub(crate) fn start_scheduled(
    workspace: &Arc<Workspace>,
    generation: u64,
    targets: Vec<AccountTarget>,
    prepared_cookies: Vec<String>,
) {
    let start = {
        let mut state = workspace.collection.state.lock().unwrap();
        if state.generation != generation {
            return;
        }
        state.schedule(targets, prepared_cookies)
    };
    if let Some((job, sources)) = start {
        tokio::spawn(run(Arc::clone(workspace), generation, job, sources, None));
    }
}

pub(crate) fn start_manual(workspace: &Arc<Workspace>, headers: &[Value]) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let Some(cookies) = super::normalize_cookie_headers(headers) else {
        return Reply::error(400, "桌面命令参数无效");
    };
    if cookies.is_empty() {
        return Reply::error(400, NO_CK);
    }
    let needed = workspace.tasks.collection_kinds(generation);
    let (job, sources, reply) = {
        let mut state = workspace.collection.state.lock().unwrap();
        if state.generation != generation {
            return session_changed();
        }
        if state.busy() {
            return state.reply(needed);
        }
        // 1:1 with original 2.0.10 Collect.vue manual startCollect(): defaults to [1, 2] (all).
        state.scope = Kinds::BOTH;
        let job = state.begin(Kinds::NONE, false);
        {
            let mut status = job.status.lock().unwrap();
            status.available_ck = cookies.len();
            status.total_ck = cookies.len();
            status.source_count = Some(cookies.len());
            status.active_thread_count = job.threads.clamp(1, 5);
            status.account_session = Some("online");
        }
        (job, Sources::Cookies(cookies), state.reply(needed))
    };
    tokio::spawn(run(Arc::clone(workspace), generation, job, sources, None));
    reply
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Group {
    windows: Option<Vec<Option<Window>>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Window {
    id: i64,
}

fn group_windows(groups: Value, accounts: &[Value]) -> Option<Vec<i64>> {
    let mut remaining = HashSet::new();
    for account in accounts {
        let window = account["windowId"].as_i64().filter(|id| *id > 0)?;
        if !remaining.insert(window) {
            return None;
        }
    }
    let groups: Vec<Option<Group>> = serde_json::from_value(groups).ok()?;
    let mut seen = HashSet::new();
    let mut candidates = Vec::new();
    for group in groups.into_iter().flatten() {
        let windows = group.windows.unwrap_or_default();
        let mut matched = false;
        for window in windows.iter().flatten() {
            matched |= remaining.remove(&window.id);
        }
        if matched {
            candidates.extend(
                windows
                    .into_iter()
                    .flatten()
                    .map(|window| window.id)
                    .filter(|id| *id > 0 && seen.insert(*id)),
            );
        }
    }
    (remaining.is_empty() && !candidates.is_empty()).then_some(candidates)
}

pub(crate) async fn start_with_group(
    workspace: &Arc<Workspace>,
    accounts: &[Value],
    kind: &str,
    headers: &[Value],
) -> Reply {
    let Some(kind) = StartKind::read(kind) else {
        return Reply::error(400, "无法识别直播任务类型。");
    };
    if accounts.is_empty() {
        return Reply::error(400, "请选择要启动直播任务的账号窗口。");
    }
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let Some(cookies) = super::normalize_cookie_headers(headers) else {
        return Reply::error(400, "桌面命令参数无效");
    };
    let groups = workspace
        .send(
            "/api/manager/getGroupList",
            &json!({}),
            CALL,
            Some(generation),
        )
        .await;
    if groups.code != 200 {
        return groups;
    }
    let Some(candidates) = group_windows(groups.data, accounts) else {
        return Reply::error(404, "所选任务窗口已变更，请刷新账号分组。");
    };
    let mut targets = Vec::with_capacity(candidates.len());
    let mut lookups = stream::iter(candidates)
        .map(|id| browser::task_account(workspace, generation, id))
        .buffered(LOOKUP_CONCURRENCY);
    while let Some(result) = lookups.next().await {
        match result {
            Ok(account) => targets.push(account),
            Err(reply) if matches!(reply.code, 401 | 403 | 409) => return reply,
            Err(_) => {}
        }
    }
    if targets.is_empty() {
        return Reply::error(424, "所选分组没有可用的采集窗口。");
    }
    let response = workspace
        .send(
            "/api/manager/liveCollectionScope",
            &json!({"accounts":accounts,"taskType":kind.name()}),
            CALL,
            Some(generation),
        )
        .await;
    if response.code != 200 {
        return response;
    }
    let Some(scope) = response.data["scope"].as_str().and_then(parse_scope) else {
        return Reply::error(502, "本机服务返回了无效的采集范围。");
    };
    let (job, requested) = {
        let mut state = workspace.collection.state.lock().unwrap();
        if state.generation != generation {
            return session_changed();
        }
        if state.busy() {
            return Reply::error(409, "采集状态已变更，请重新启动任务。");
        }
        // 1:1 with original 2.0.10 home.vue startAutoLottery:
        // when CK collection is started via manual "开始任务", stopping tasks does NOT auto-stop collection.
        let (job, requested) = if !cookies.is_empty() {
            state.scope = scope;
            (state.begin(scope, false), Sources::Cookies(cookies))
        } else {
            (state.begin(scope, true), Sources::BitBrowserGroup(targets))
        };
        (job, requested)
    };
    let mut pending = PendingCollection(Some(&job));
    let limit = match &requested {
        Sources::BitBrowserGroup(targets) => {
            Duration::from_secs((targets.len() as u64).saturating_mul(35).max(35))
        }
        Sources::Cookies(_) => Duration::from_secs(35),
    };
    let (ready, mut startup) = oneshot::channel();
    let mut stop = job.stop.subscribe();
    tokio::spawn(run(
        Arc::clone(workspace),
        generation,
        Arc::clone(&job),
        requested,
        Some(ready),
    ));
    let started = tokio::select! {
        biased;
        () = crate::bridge::document_left() => None,
        _ = stop.wait_for(|value| *value) => None,
        started = timeout(limit, &mut startup) => Some(started),
    };
    match started {
        Some(Ok(Ok(Ok(()))))
            if crate::bridge::document_is_current()
                && workspace.session_generation().ok() == Some(generation)
                && workspace.collection.state.lock().unwrap().is_running(&job) =>
        {
            pending.0 = None;
            tasks::start(workspace, generation, accounts, kind).await
        }
        Some(Ok(Ok(Ok(())))) => Reply::error(409, "所选账号窗口的采集已停止，请重试。"),
        Some(Ok(Ok(Err(failure)))) => failure.reply(),
        Some(Err(_)) => Reply::error(504, "等待所选账号窗口启动采集超时。"),
        _ => session_changed(),
    }
}

async fn run(
    workspace: Arc<Workspace>,
    generation: u64,
    mut job: Arc<Job>,
    mut requested: Sources,
    mut ready: Option<Startup>,
) {
    loop {
        let mut bitbrowser_failure = None;
        let resolved_cookies = match &requested {
            Sources::Cookies(cookies) => Some((cookies.clone(), Vec::new())),
            Sources::BitBrowserGroup(targets) => {
                let mut stop = job.stop.subscribe();
                let extracted = tokio::select! {
                    biased;
                    _ = stop.wait_for(|value| *value) => None,
                    cookies = super::cookies::group_cookies(&workspace, generation, targets) => Some(cookies),
                };
                match extracted {
                    None => Some((Vec::new(), Vec::new())),
                    Some(entries) if !entries.is_empty() => {
                        let headers = entries.iter().map(|e| e.ck.clone()).collect();
                        Some((headers, entries))
                    }
                    Some(_) => {
                        bitbrowser_failure =
                            Some(StartupFailure::Account(BITBROWSER_NO_COOKIE.into()));
                        None
                    }
                }
            }
        };
        let outcome = if let Some(failure) = &bitbrowser_failure {
            Err(failure.message().into())
        } else if let Some((cookies, auto_imported)) = resolved_cookies {
            if cookies.is_empty() {
                Ok(())
            } else {
                if !auto_imported.is_empty() {
                    workspace
                        .collection
                        .record_auto_imported(generation, &auto_imported);
                }
                {
                    let mut status = job.status.lock().unwrap();
                    if status.status == "running" {
                        status.available_ck = cookies.len();
                        status.total_ck = cookies.len();
                        status.source_count = Some(cookies.len());
                        status.active_thread_count = job.threads.clamp(1, 5);
                        status.account_session = Some("online");
                    }
                }
                if ready
                    .take()
                    .is_some_and(|ready| ready.send(Ok(())).is_err())
                {
                    Ok(())
                } else {
                    let queue = UploadQueue::default();
                    let collect = async {
                        let mut upload_stop = job.stop.subscribe();
                        let upload = upload::run(
                            &workspace,
                            generation,
                            &queue,
                            &mut upload_stop,
                            |checked, lottery, red_bag| {
                                job.progress(checked, lottery, red_bag);
                            },
                        );
                        let mut scan_stop = job.stop.subscribe();
                        let scan = super::http_worker::scan_cookies(
                            &workspace,
                            generation,
                            job.threads,
                            cookies,
                            super::http_worker::ScanHooks {
                                scope_for_round: || {
                                    if job.automatic {
                                        job.scope(workspace.tasks.collection_kinds(generation))
                                    } else {
                                        workspace.collection.state.lock().unwrap().scope
                                    }
                                },
                                on_cookie_count: |remaining| {
                                    job.status.lock().unwrap().available_ck = remaining;
                                },
                                on_active_threads: |active| {
                                    job.status.lock().unwrap().active_thread_count = active;
                                },
                                on_scanned: |scanned| {
                                    job.progress(scanned, 0, 0);
                                },
                            },
                            &queue,
                            &mut scan_stop,
                        );
                        tokio::pin!(scan);
                        tokio::select! {
                            biased;
                            result = &mut scan => result,
                            result = upload => {
                                job.stop.send_replace(true);
                                let _ = scan.await;
                                result
                            }
                        }
                    };
                    let refresh = online::run(
                        &workspace,
                        generation,
                        &workspace.collection.online,
                        job.stop.subscribe(),
                    );
                    tokio::pin!(collect, refresh);
                    tokio::select! {
                        result = &mut collect => result,
                        () = &mut refresh => collect.await,
                    }
                }
            }
        } else {
            Ok(())
        };
        let finish = |cookies| {
            workspace
                .collection
                .state
                .lock()
                .unwrap()
                .finish(generation, &job, &outcome, cookies)
        };
        let restart = workspace.tasks.with_collection_jobs(generation, finish);
        if let (Some(ready), Err(reason)) = (ready.take(), outcome) {
            let failure = bitbrowser_failure.unwrap_or(StartupFailure::Account(reason));
            let _ = ready.send(Err(failure));
        }
        let Some(next) = restart else {
            return;
        };
        (job, requested) = next;
    }
}

fn session_changed() -> Reply {
    Reply::error(409, "本地会话已变更，请重试。")
}

#[cfg(test)]
mod tests;
