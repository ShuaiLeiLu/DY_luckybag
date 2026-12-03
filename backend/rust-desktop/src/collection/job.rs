use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{StreamExt, future::join_all, stream};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    sync::{Notify, oneshot, watch},
    time::timeout,
};

use crate::{
    Reply, Workspace,
    browser::{self, AccountTarget, TaskPage},
    tasks::{self, LOOKUP_CONCURRENCY, StartKind},
};

use super::{
    browser::{
        AccountState, CollectionAccount, DISCOVERY_RETRY, LOGIN_REQUIRED, Page, collect, discover,
        is_platform_denial,
    },
    feed::Kinds,
    online,
    upload::{self, UploadQueue},
};

const THREADS: f64 = 5.0;
const ROUND: Duration = Duration::from_secs(30);
const CHECK_RETRY: Duration = Duration::from_secs(20);
const CALL: Duration = Duration::from_secs(5);
const GROUP_NO_ACCOUNT: &str = "所选分组没有已登录抖音的采集窗口。";
const RUNNING_NO_ACCOUNT: &str = "没有正在运行的已登录账号窗口";
const BITBROWSER_NO_COOKIE: &str =
    "所选比特浏览器分组没有可用 Cookie，请先在比特窗口中登录抖音或手动导入 CK。";
const COOKIE_WORKER_UNAVAILABLE: &str = "此桌面命令尚未迁移";

pub(crate) struct Collection {
    state: Mutex<State>,
    online: tokio::sync::Mutex<online::Refresh>,
}

struct State {
    generation: u64,
    scope: Kinds,
    threads: f64,
    job: Option<Arc<Job>>,
    restart_sources: Option<Sources>,
}

enum Sources {
    Running,
    Group(Vec<AccountTarget>),
}

#[derive(Debug)]
enum StartupFailure {
    Account(String),
    CookieWorkerUnavailable,
}

impl StartupFailure {
    fn message(&self) -> &str {
        match self {
            Self::Account(reason) => reason,
            Self::CookieWorkerUnavailable => COOKIE_WORKER_UNAVAILABLE,
        }
    }

    fn reply(self) -> Reply {
        match self {
            Self::Account(reason) => {
                Reply::error(424, format!("所选账号窗口未能启动采集。{reason}"))
            }
            Self::CookieWorkerUnavailable => Reply::error(503, self.message()),
        }
    }
}

type Startup = oneshot::Sender<Result<(), StartupFailure>>;

struct Job {
    stop: watch::Sender<bool>,
    status: Mutex<Status>,
    group_sources: Mutex<Vec<GroupSource>>,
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
    #[serde(skip_serializing_if = "String::is_empty")]
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    automatic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_count: Option<usize>,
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
            message: String::new(),
            automatic: None,
            source_count: None,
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
            let mut data = serde_json::to_value(&*status).unwrap();
            if status.status == "running" {
                let sources = job.group_sources.lock().unwrap();
                let mut account = None;
                for source in sources.iter() {
                    match source.state() {
                        AccountState::Online => {
                            account = Some("online");
                            break;
                        }
                        AccountState::Offline => account = Some("offline"),
                        _ => (),
                    }
                }
                if let Some(account) = account {
                    data["accountSession"] = json!(account);
                }
            }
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
            group_sources: Mutex::new(Vec::new()),
            initial_scope,
            threads: self.threads.ceil() as usize,
            automatic,
        });
        self.restart_sources = None;
        self.job = Some(Arc::clone(&job));
        job
    }

    fn start_for_tasks(&mut self) -> Option<(Arc<Job>, Sources)> {
        if let Some(job) = &self.job {
            let status = job.status.lock().unwrap().status;
            if status == "stopping" {
                self.restart_sources.get_or_insert(Sources::Running);
                return None;
            }
            if status == "running" {
                return None;
            }
        }
        Some((self.begin(Kinds::NONE, true), Sources::Running))
    }

    fn schedule(
        &mut self,
        targets: Vec<AccountTarget>,
        prepared_cookies: bool,
    ) -> Option<(Arc<Job>, Sources)> {
        if targets.is_empty() {
            return None;
        }
        if let Some(job) = &self.job {
            let status = job.status.lock().unwrap().status;
            if status == "running" {
                let sources = job.group_sources.lock().unwrap();
                if sources.is_empty() || sources.iter().any(GroupSource::is_online) {
                    return None;
                }
                drop(sources);
                job.stop();
            }
            if matches!(status, "running" | "stopping") {
                let mut saved = match self.restart_sources.take() {
                    Some(Sources::Group(targets)) => targets,
                    _ => Vec::new(),
                };
                for target in targets {
                    if !saved.iter().any(|current| current.same_profile(&target)) {
                        saved.push(target);
                    }
                }
                self.restart_sources = Some(Sources::Group(saved));
                return None;
            }
        }
        if prepared_cookies {
            return None;
        }
        Some((self.begin(Kinds::NONE, true), Sources::Group(targets)))
    }

    fn finish(
        &mut self,
        generation: u64,
        job: &Arc<Job>,
        outcome: &Result<(), String>,
        prepared_cookies: Option<bool>,
    ) -> Option<(Arc<Job>, Sources)> {
        {
            let mut status = job.status.lock().unwrap();
            if let Err(reason) = outcome
                && status.status != "stopping"
            {
                status.status = "failed";
                status.message.clone_from(reason);
            } else {
                status.status = "stopped";
            }
        }
        job.group_sources.lock().unwrap().clear();
        if self.generation != generation
            || !self
                .job
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, job))
        {
            return None;
        }
        let sources = self.restart_sources.take()?;
        if outcome
            .as_ref()
            .is_err_and(|reason| is_platform_denial(reason))
        {
            return None;
        }
        let prepared_cookies = prepared_cookies?;
        match sources {
            Sources::Running => self.start_for_tasks(),
            Sources::Group(targets) => self.schedule(targets, prepared_cookies),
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

pub(crate) fn start_scheduled(
    workspace: &Arc<Workspace>,
    generation: u64,
    targets: Vec<AccountTarget>,
    prepared_cookies: bool,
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

pub(crate) fn start_for_tasks(workspace: &Arc<Workspace>, generation: u64) {
    let start = workspace.tasks.with_collection_jobs(generation, |active| {
        active?;
        let mut state = workspace.collection.state.lock().unwrap();
        if state.generation == generation {
            state.start_for_tasks()
        } else {
            None
        }
    });
    if let Some((job, sources)) = start {
        tokio::spawn(run(Arc::clone(workspace), generation, job, sources, None));
    }
}

pub(crate) fn start_manual(workspace: &Arc<Workspace>, headers: &[Value]) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let Some(prepared_cookies) = super::prepared_cookie_input(headers) else {
        return Reply::error(400, "桌面命令参数无效");
    };
    let needed = workspace.tasks.collection_kinds(generation);
    let (job, reply) = {
        let mut state = workspace.collection.state.lock().unwrap();
        if state.generation != generation {
            return session_changed();
        }
        if state.busy() {
            return state.reply(needed);
        }
        if prepared_cookies {
            return Reply::error(503, "此桌面命令尚未迁移");
        }
        let job = state.begin(Kinds::NONE, false);
        (job, state.reply(needed))
    };
    tokio::spawn(run(
        Arc::clone(workspace),
        generation,
        job,
        Sources::Running,
        None,
    ));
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
    let Some(prepared_cookies) = super::prepared_cookie_input(headers) else {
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
    let job = {
        let mut state = workspace.collection.state.lock().unwrap();
        if state.generation != generation {
            return session_changed();
        }
        if state.busy() {
            return Reply::error(409, "采集状态已变更，请重新启动任务。");
        }
        if prepared_cookies {
            return StartupFailure::CookieWorkerUnavailable.reply();
        }
        state.begin(scope, true)
    };
    let mut pending = PendingCollection(Some(&job));
    let limit = Duration::from_secs((targets.len() as u64).saturating_mul(35));
    let (ready, mut startup) = oneshot::channel();
    let mut stop = job.stop.subscribe();
    tokio::spawn(run(
        Arc::clone(workspace),
        generation,
        Arc::clone(&job),
        Sources::Group(targets),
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

struct GroupSource {
    page: TaskPage,
    account: watch::Receiver<AccountState>,
}

impl GroupSource {
    fn state(&self) -> AccountState {
        if self.page.is_available() {
            *self.account.borrow()
        } else {
            AccountState::Unknown
        }
    }

    fn is_online(&self) -> bool {
        self.state() == AccountState::Online
    }
}

struct Source {
    page: Page,
    account: CollectionAccount,
}

impl Source {
    fn is_online(&self) -> bool {
        self.page.is_available() && *self.account.state.borrow() == AccountState::Online
    }

    fn denial(&self) -> Option<&'static str> {
        match *self.account.state.borrow() {
            AccountState::Denied(reason) if self.page.is_available() => Some(reason),
            _ => None,
        }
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
        let mut sources = Vec::new();
        let outcome = if let Sources::Group(targets) = &requested
            && targets.iter().any(|target| !target.is_local())
        {
            let mut stop = job.stop.subscribe();
            bitbrowser_failure = tokio::select! {
                biased;
                _ = stop.wait_for(|value| *value) => None,
                available = super::cookies::group_has_cookie(&workspace, generation, targets) => {
                    Some(if available {
                        StartupFailure::CookieWorkerUnavailable
                    } else {
                        StartupFailure::Account(BITBROWSER_NO_COOKIE.into())
                    })
                }
            };
            bitbrowser_failure
                .as_ref()
                .map_or(Ok(()), |failure| Err(failure.message().into()))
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
                let scan = scan(
                    &workspace,
                    generation,
                    &job,
                    requested,
                    &queue,
                    &mut sources,
                    &mut ready,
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
        };
        join_all(sources.into_iter().map(|source| source.page.close())).await;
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

async fn scan(
    workspace: &Workspace,
    generation: u64,
    job: &Job,
    requested: Sources,
    queue: &UploadQueue,
    sources: &mut Vec<Source>,
    ready: &mut Option<Startup>,
) -> Result<(), String> {
    let home = Url::parse(workspace.tasks.home()).map_err(|_| DISCOVERY_RETRY)?;
    let mut stop = job.stop.subscribe();
    let (targets, no_account) = match requested {
        Sources::Running => (
            workspace
                .browsers
                .running_collection_targets(workspace, generation)
                .await,
            RUNNING_NO_ACCOUNT,
        ),
        Sources::Group(targets) => (targets, GROUP_NO_ACCOUNT),
    };
    let reconnected = Arc::new(Notify::new());
    for target in targets {
        if *stop.borrow() || workspace.session_generation().ok() != Some(generation) {
            return Ok(());
        }
        let opened = workspace
            .browsers
            .collection_page(workspace, generation, &target)
            .await;
        let Ok(page) = opened else {
            continue;
        };
        let page = Page::new(page);
        if *stop.borrow() {
            page.close().await;
            return Ok(());
        }
        let Some(account) = CollectionAccount::observe(&page, &home, reconnected.clone()).await
        else {
            page.close().await;
            continue;
        };
        let found = tokio::select! {
            biased;
            _ = stop.wait_for(|value| *value) => None,
            () = page.unavailable() => Some(Err(no_account)),
            result = account.confirm(&page, &home) => Some(result),
        };
        match found {
            None => {
                page.close().await;
                return Ok(());
            }
            Some(Ok(())) => sources.push(Source { page, account }),
            Some(Err(reason)) => {
                page.close().await;
                if is_platform_denial(reason) {
                    return Err(reason.into());
                }
            }
        }
    }
    sources.retain(|source| source.page.is_available());
    if let Some(reason) = sources.iter().find_map(Source::denial) {
        return Err(reason.into());
    }
    if !sources.iter().any(Source::is_online) {
        return Err(no_account.into());
    }
    {
        let mut status = job.status.lock().unwrap();
        if status.status != "running" || *stop.borrow() {
            return Ok(());
        }
        *job.group_sources.lock().unwrap() = sources
            .iter()
            .map(|source| GroupSource {
                page: TaskPage::clone(&source.page),
                account: source.account.state.clone(),
            })
            .collect();
        status.source_count = Some(sources.len());
    }
    if ready
        .take()
        .is_some_and(|ready| ready.send(Ok(())).is_err())
    {
        return Ok(());
    }

    let all_unavailable = join_all(sources.iter().map(|source| source.page.unavailable()));
    let rounds = scan_rounds(
        workspace,
        generation,
        job,
        queue,
        &home,
        sources,
        &reconnected,
    );
    tokio::pin!(rounds);
    tokio::select! {
        biased;
        _ = all_unavailable => {
            job.stop.send_replace(true);
            rounds.await
        }
        result = &mut rounds => result,
    }
}

async fn scan_rounds(
    workspace: &Workspace,
    generation: u64,
    job: &Job,
    queue: &UploadQueue,
    home: &Url,
    sources: &mut [Source],
    reconnected: &Notify,
) -> Result<(), String> {
    let mut stop = job.stop.subscribe();
    while workspace.session_generation().ok() == Some(generation) && !*stop.borrow() {
        if let Some(reason) = sources.iter().find_map(Source::denial) {
            return Err(reason.into());
        }
        let available: Vec<_> = sources
            .iter()
            .enumerate()
            .filter_map(|(index, source)| source.is_online().then_some(index))
            .collect();
        if available.is_empty() {
            if !wait_for_collection_change(&mut stop, reconnected, Duration::from_secs(5)).await {
                break;
            }
            continue;
        }
        let index =
            available[(getrandom::u64().unwrap_or_default() % available.len() as u64) as usize];
        // A scope change applies to the next round, even if discovery is still pending.
        let scope = if job.automatic {
            job.scope(workspace.tasks.collection_kinds(generation))
        } else {
            workspace.collection.state.lock().unwrap().scope
        };
        let source = &mut sources[index];
        let discovery = tokio::select! {
            biased;
            _ = stop.wait_for(|value| *value) => return Ok(()),
            () = source.page.unavailable() => Err(DISCOVERY_RETRY),
            result = discover(&source.page, home, &mut source.account.state) => result,
        };
        let mut rooms = match discovery {
            Ok(rooms) => rooms,
            Err(reason) if reason == DISCOVERY_RETRY => {
                let delay = discovery_backoff(getrandom::u64().unwrap_or_default());
                if !wait(&mut stop, delay).await {
                    break;
                }
                continue;
            }
            Err(reason) if reason == LOGIN_REQUIRED && !source.is_online() => continue,
            Err(reason) => return Err(reason.into()),
        };
        if !source.is_online() {
            continue;
        }
        rooms.retain_kinds(scope);
        if !rooms.is_empty() {
            let uncollected = tokio::select! {
                biased;
                _ = stop.wait_for(|value| *value) => break,
                result = rooms.uncollected(workspace, generation) => result,
            };
            match uncollected {
                Ok(uncollected) if sources[index].is_online() => {
                    let listings: Vec<_> = sources
                        .iter()
                        .filter(|source| source.is_online())
                        .map(|source| &*source.page)
                        .collect();
                    collect(
                        workspace,
                        generation,
                        (home, &listings),
                        uncollected.into_work_items(),
                        job.threads,
                        &mut stop,
                        |items, completed| {
                            if completed {
                                job.progress(1, 0, 0);
                            }
                            if !items.is_empty() {
                                queue.add(items);
                            }
                        },
                    )
                    .await?
                }
                Ok(_) => (),
                Err(reply) if reply.retryable => {
                    if !wait(&mut stop, CHECK_RETRY).await {
                        break;
                    }
                    continue;
                }
                Err(reply) => return Err(reply.message),
            }
        }
        if !wait_for_collection_change(&mut stop, reconnected, ROUND).await {
            break;
        }
    }
    Ok(())
}

fn discovery_backoff(sample: u64) -> Duration {
    Duration::from_secs(2) + Duration::from_nanos(sample % 3_000_000_000)
}

async fn wait_for_collection_change(
    stop: &mut watch::Receiver<bool>,
    reconnected: &Notify,
    delay: Duration,
) -> bool {
    tokio::select! {
        biased;
        elapsed = wait(stop, delay) => elapsed,
        () = reconnected.notified() => true,
    }
}

async fn wait(stop: &mut watch::Receiver<bool>, delay: Duration) -> bool {
    timeout(delay, stop.wait_for(|value| *value)).await.is_err()
}

fn session_changed() -> Reply {
    Reply::error(409, "本地会话已变更，请重试。")
}

#[cfg(test)]
mod tests;
