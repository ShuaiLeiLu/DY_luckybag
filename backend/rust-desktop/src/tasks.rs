mod runner;
mod schedules;

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_util::{StreamExt, TryStreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex as AsyncMutex, Semaphore, watch};
use tokio::time::{Instant, timeout_at};

use crate::{Reply, Workspace, browser::AccountTarget, collection::Kinds};
pub(crate) use runner::diag_record;
pub(crate) use schedules::set_collection_cookies;

const API_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const LOOKUP_CONCURRENCY: usize = 16;

type Key = (u64, i64);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Member {
    id: i64,
    window_id: i64,
    #[serde(default, deserialize_with = "crate::bridge::default_when_null")]
    template_id: i64,
    #[serde(default, deserialize_with = "crate::bridge::default_when_null")]
    task_type: String,
    rest_task_type: Option<String>,
}

fn task_collection_kinds(main: &str, rest: Option<&str>) -> Kinds {
    match (main, rest) {
        ("lottery", Some("redBag")) | ("redBag", Some("lottery")) => Kinds::BOTH,
        ("lottery", _) => Kinds::LOTTERY,
        ("redBag", _) => Kinds::RED_BAG,
        _ => Kinds::BOTH,
    }
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum StopTarget {
    Single(i64),
    Batch(i64),
}

struct Work {
    key: Key,
    member: Member,
    batch: i64,
    ready: Semaphore,
    cancel: watch::Sender<bool>,
    match_changed: watch::Sender<()>,
    schedule: Option<ScheduledWork>,
    account: Mutex<AccountSession>,
    join_receipt: AsyncMutex<()>,
}

#[derive(Default)]
struct AccountSession {
    online: Option<bool>,
    observed_at: i64,
    seen_offline: bool,
    stop: Option<OfflineAction>,
}

#[derive(Clone, Copy)]
enum OfflineAction {
    Stop,
    StopClose,
}

impl OfflineAction {
    fn read(value: &Value) -> Option<Self> {
        match value.as_str()? {
            "stop" => Some(Self::Stop),
            "stop-close" => Some(Self::StopClose),
            _ => None,
        }
    }
}

struct ScheduledWork {
    schedule_id: i64,
    run_id: i64,
    deadline: watch::Sender<Option<i64>>,
    stopped: watch::Sender<bool>,
}

impl Work {
    fn stop(&self) {
        self.cancel.send_replace(true);
        self.ready.close();
    }

    fn stop_target(&self) -> StopTarget {
        if self.batch > 0 {
            StopTarget::Batch(self.batch)
        } else {
            StopTarget::Single(self.member.id)
        }
    }
}

struct Entry {
    work: Arc<Work>,
    collection_kinds: Kinds,
    running: bool,
    started: bool,
    schedule_stopping: bool,
}

impl Entry {
    fn attached(&self) -> bool {
        self.collection_kinds != Kinds::NONE
    }
}

struct State {
    generation: u64,
    limit: usize,
    running: usize,
    closed: bool,
    work: HashMap<Key, Entry>,
    waiting: VecDeque<Key>,
    schedules: Option<schedules::Dispatch>,
    schedule_revision: u64,
}

impl State {
    fn live_jobs(&self, generation: u64) -> impl Iterator<Item = &Entry> {
        self.work.values().filter(move |entry| {
            !self.closed
                && self.generation == generation
                && entry.work.key.0 == generation
                && entry.attached()
                && (entry.started || !*entry.work.cancel.borrow())
        })
    }

    fn start_ready(&mut self) {
        while !self.closed
            && self.running < self.limit
            && let Some(key) = self.waiting.pop_front()
        {
            let Some(entry) = self.work.get_mut(&key) else {
                continue;
            };
            if key.0 == self.generation && !*entry.work.cancel.borrow() {
                entry.running = true;
                entry.started = true;
                self.running += 1;
                entry.work.ready.add_permits(1);
            }
        }
    }

    fn release(&mut self, key: Key) {
        if let Some(entry) = self.work.get_mut(&key)
            && entry.running
        {
            entry.running = false;
            self.running -= 1;
        }
    }

    fn cancel_where(&mut self, mut matches: impl FnMut(&mut Entry) -> bool) {
        for entry in self
            .work
            .values_mut()
            .filter(|entry| entry.work.key.0 == self.generation && entry.attached())
        {
            if matches(entry) {
                entry.work.stop();
            }
        }
        self.waiting.retain(|key| {
            let Some(entry) = self.work.get_mut(key) else {
                return false;
            };
            if !*entry.work.cancel.borrow() {
                return true;
            }
            if entry.work.schedule.is_none() || !entry.started {
                // A scheduled worker that already ran remains attached until its page closes.
                entry.collection_kinds = Kinds::NONE;
            }
            false
        });
    }

    fn cancel_active(&mut self) -> HashSet<StopTarget> {
        self.waiting.clear();
        let mut targets = HashSet::new();
        for entry in self
            .work
            .values_mut()
            .filter(|entry| entry.work.key.0 == self.generation && entry.attached())
        {
            // Detached workers can still be closing their pages.
            entry.collection_kinds = Kinds::NONE;
            targets.insert(entry.work.stop_target());
            entry.work.stop();
        }
        targets
    }

    fn insert(
        &mut self,
        batch: i64,
        member: Member,
        schedule: Option<ScheduledWork>,
    ) -> Option<Arc<Work>> {
        let key = (self.generation, member.id);
        if self.closed || self.work.contains_key(&key) {
            return None;
        }
        let collection_kinds =
            task_collection_kinds(&member.task_type, member.rest_task_type.as_deref());
        let work = Arc::new(Work {
            key,
            member,
            batch,
            ready: Semaphore::new(0),
            cancel: watch::channel(false).0,
            match_changed: watch::channel(()).0,
            schedule,
            account: Mutex::default(),
            join_receipt: AsyncMutex::default(),
        });
        self.work.insert(
            key,
            Entry {
                work: Arc::clone(&work),
                collection_kinds,
                running: false,
                started: false,
                schedule_stopping: false,
            },
        );
        self.waiting.push_back(key);
        Some(work)
    }
}

pub(crate) struct Queue {
    state: Mutex<State>,
    pub(crate) change: AsyncMutex<()>,
    home: Cow<'static, str>,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                generation: 0,
                limit: 20,
                running: 0,
                closed: false,
                work: HashMap::new(),
                waiting: VecDeque::new(),
                schedules: None,
                schedule_revision: 0,
            }),
            change: AsyncMutex::new(()),
            home: Cow::Borrowed(crate::browser::LIVE_HOME),
        }
    }
}

impl Queue {
    pub(crate) fn home(&self) -> &str {
        &self.home
    }

    #[cfg(test)]
    pub(crate) fn set_test_home(&mut self, home: String) {
        self.home = Cow::Owned(home);
    }

    pub(crate) fn wake_synced_matches(&self, generation: u64, data: &Value) {
        let Ok(Some(updated)) = Option::<Vec<i64>>::deserialize(&data["updated"]) else {
            return;
        };
        let state = self.state.lock().unwrap();
        if state.generation == generation {
            for id in updated {
                if let Some(entry) = state
                    .work
                    .get(&(generation, id))
                    .filter(|entry| entry.attached())
                {
                    entry.work.match_changed.send_replace(());
                }
            }
        }
    }

    pub(crate) fn add_account_status(&self, generation: u64, reply: &mut Reply) {
        if reply.code != 200 || !reply.data.is_object() {
            return;
        }
        let state = self.state.lock().unwrap();
        if state.generation != generation {
            return;
        }
        let queued: HashSet<_> = state
            .waiting
            .iter()
            .filter(|key| {
                key.0 == generation
                    && state
                        .work
                        .get(key)
                        .is_some_and(|entry| !*entry.work.cancel.borrow())
            })
            .map(|key| key.1)
            .collect();
        let mark = |task: &mut Value| {
            let Some(id) = task["id"].as_i64() else {
                return;
            };
            if task["status"] == "waiting" && queued.contains(&id) {
                task["queued"] = Value::Bool(true);
            } else if let Some(entry) = state
                .work
                .get(&(generation, id))
                .filter(|entry| entry.attached())
                && let Some(online) = entry.work.account.lock().unwrap().online
            {
                task["accountSession"] = json!(if online { "online" } else { "offline" });
            }
        };
        if let Some(tasks) = reply.data.get_mut("tasks") {
            if let Some(tasks) = tasks
                .as_array_mut()
                .filter(|rows| rows.iter().all(|row| row.is_object() || row.is_null()))
            {
                tasks.iter_mut().for_each(mark);
            }
        } else {
            mark(&mut reply.data);
        }
    }

    pub(crate) fn window_busy(&self, generation: u64, window: i64) -> bool {
        self.state
            .lock()
            .unwrap()
            .live_jobs(generation)
            .any(|entry| entry.work.member.window_id == window)
    }

    fn stop_collection_when_empty(&self, workspace: &Workspace, generation: u64) {
        let state = self.state.lock().unwrap();
        if state.generation == generation && state.live_jobs(generation).next().is_none() {
            workspace.collection.stop_automatic(generation);
        }
    }

    pub(crate) fn with_collection_jobs<T>(
        &self,
        generation: u64,
        f: impl FnOnce(Option<Vec<String>>) -> T,
    ) -> T {
        let state = self.state.lock().unwrap();
        let prepared_cookies = state.live_jobs(generation).next().map(|_| {
            state
                .schedules
                .as_ref()
                .map(|dispatch| dispatch.prepared_cookies())
                .unwrap_or_default()
        });
        f(prepared_cookies)
    }

    pub(crate) fn collection_kinds(&self, generation: u64) -> Kinds {
        let state = self.state.lock().unwrap();
        let mut kinds = Kinds::NONE;
        for entry in state.live_jobs(generation) {
            kinds = kinds | entry.collection_kinds;
            if kinds == Kinds::BOTH {
                break;
            }
        }
        kinds
    }

    fn set_collection_kinds(&self, key: Key, kinds: Kinds) {
        let mut state = self.state.lock().unwrap();
        if state.generation == key.0
            && let Some(entry) = state.work.get_mut(&key)
            && entry.attached()
        {
            entry.collection_kinds = kinds;
        }
    }

    pub(crate) fn configure(&self, generation: u64, concurrency: f64) {
        let mut state = self.state.lock().unwrap();
        if state.generation != generation {
            state.schedules.take();
            for entry in state.work.values() {
                entry.work.stop();
            }
            state.waiting.clear();
            state.generation = generation;
        }
        state.limit = concurrency.ceil() as usize;
        state.start_ready();
    }

    fn stop_lifecycle(&self, generation: Option<u64>, closing: bool) -> HashSet<StopTarget> {
        let mut state = self.state.lock().unwrap();
        let current = generation == Some(state.generation);
        if !current && !closing {
            return HashSet::new();
        }
        state.closed |= closing;
        state.schedules.take();
        state.schedule_revision += 1;
        let targets = state.cancel_active();
        if current { targets } else { HashSet::new() }
    }

    fn enqueue(&self, generation: u64, batch: i64, members: Vec<Member>) -> Option<Vec<Arc<Work>>> {
        let mut state = self.state.lock().unwrap();
        if state.closed || state.generation != generation {
            return None;
        }
        let inserted = members
            .into_iter()
            .filter_map(|member| state.insert(batch, member, None))
            .collect();
        state.start_ready();
        Some(inserted)
    }

    fn finish(&self, key: Key) {
        let mut state = self.state.lock().unwrap();
        state.release(key);
        if let Some(entry) = state.work.remove(&key)
            && let Some(schedule) = &entry.work.schedule
        {
            schedule.stopped.send_replace(true);
            if entry.schedule_stopping
                && entry.attached()
                && key.0 == state.generation
                && let Some(dispatch) = &state.schedules
            {
                dispatch.wake();
            }
        }
        state.start_ready();
    }

    fn yield_slot(&self, key: Key) {
        let mut state = self.state.lock().unwrap();
        state.release(key);
        state.start_ready();
    }

    fn requeue(&self, work: &Work, first: bool) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.closed
            || state.generation != work.key.0
            || *work.cancel.borrow()
            || !state.work.contains_key(&work.key)
        {
            return false;
        }
        state.release(work.key);
        if first {
            state.waiting.push_front(work.key);
        } else {
            state.waiting.push_back(work.key);
        }
        state.start_ready();
        true
    }

    fn cancel(&self, generation: u64, matches: impl Fn(&Work) -> bool) {
        let mut state = self.state.lock().unwrap();
        if state.generation == generation {
            state.cancel_where(|entry| matches(&entry.work));
        }
    }

    fn cancel_all(&self, generation: u64) -> HashSet<StopTarget> {
        let mut state = self.state.lock().unwrap();
        if state.generation != generation {
            return HashSet::new();
        }
        state.cancel_active()
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Started {
    #[serde(default)]
    batch_id: i64,
    tasks: Vec<Member>,
}

impl Started {
    fn validate(self, accounts: &HashMap<i64, AccountTarget>) -> Option<Self> {
        if self.tasks.len() != accounts.len()
            || (accounts.len() == 1 && self.batch_id != 0)
            || (accounts.len() > 1 && self.batch_id <= 0)
        {
            return None;
        }
        let mut task_ids = HashSet::new();
        let mut windows = HashSet::new();
        self.tasks
            .iter()
            .all(|task| {
                task.id > 0
                    && task.template_id > 0
                    && accounts.contains_key(&task.window_id)
                    && task_ids.insert(task.id)
                    && windows.insert(task.window_id)
            })
            .then_some(self)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartKind {
    Bound,
    Lottery,
    RedBag,
}

impl StartKind {
    pub(crate) fn read(kind: &str) -> Option<Self> {
        match kind {
            "bound" => Some(Self::Bound),
            "lottery" => Some(Self::Lottery),
            "redBag" => Some(Self::RedBag),
            _ => None,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Bound => "bound",
            Self::Lottery => "lottery",
            Self::RedBag => "redBag",
        }
    }
}

pub(crate) async fn start_bound(workspace: &Arc<Workspace>, input: &[Value]) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    start(workspace, generation, input, StartKind::Bound).await
}

pub(crate) async fn start(
    workspace: &Arc<Workspace>,
    generation: u64,
    input: &[Value],
    kind: StartKind,
) -> Reply {
    let mut ids = HashSet::with_capacity(input.len());
    let accounts: Result<Vec<_>, _> = input
        .iter()
        .map(|entry| {
            let invalid = || Reply::error(400, "请选择有效的账号窗口和任务模板");
            let window = entry["windowId"]
                .as_i64()
                .filter(|id| *id > 0)
                .ok_or_else(invalid)?;
            if !ids.insert(window) {
                return Err(Reply::error(400, "账号窗口重复"));
            }
            let template = match entry.get("templateId") {
                None | Some(Value::Null) => 0,
                Some(value) => value
                    .as_i64()
                    .filter(|value| *value >= 0)
                    .ok_or_else(invalid)?,
            };
            Ok((window, template))
        })
        .collect();
    let accounts = match accounts {
        Ok(accounts) => accounts,
        Err(reply) => return reply,
    };
    let Some(&(first_window, first_template)) = accounts.first() else {
        return Reply::error(400, "请选择要启动直播任务的账号窗口");
    };
    let bound = kind == StartKind::Bound;
    if !bound && first_template <= 0 {
        return Reply::error(400, "请选择有效的账号窗口和任务模板");
    }
    let _control = workspace.tasks.change.lock().await;
    {
        let queue = workspace.tasks.state.lock().unwrap();
        if queue.closed || queue.generation != generation {
            return session_changed();
        }
    }
    let targets = stream::iter(accounts.iter().copied())
        .map(|(id, _)| async move {
            crate::browser::task_account(workspace, generation, id)
                .await
                .map(|target| (id, target))
        })
        .buffered(LOOKUP_CONCURRENCY)
        .try_collect::<HashMap<_, _>>()
        .await;
    let mut targets = match targets {
        Ok(targets) => targets,
        Err(reply) => return reply,
    };
    let single = !bound && accounts.len() == 1;
    let (path, payload) = if single {
        let mode = if kind == StartKind::Lottery {
            "liveLottery"
        } else {
            "liveRedBag"
        };
        (
            "/api/manager/startTask",
            json!({"mode":mode,"windowId":first_window,"templateId":first_template,"continuous":true}),
        )
    } else {
        let selected: Vec<_> = accounts
            .into_iter()
            .map(|(window, template)| {
                let template = if bound { template } else { first_template };
                let mut entry = json!({"windowId":window});
                if template > 0 {
                    entry["templateId"] = json!(template);
                }
                entry
            })
            .collect();
        let payload = if bound {
            json!({"windowTemplates":true,"accounts":selected})
        } else {
            json!({"taskType":kind.name(),"accounts":selected})
        };
        ("/api/manager/startLiveLotteryBatch", payload)
    };
    let result = workspace
        .send(path, &payload, API_TIMEOUT, Some(generation))
        .await;
    if result.code != 200 {
        return result;
    }
    let started = if single {
        Member::deserialize(&result.data).map(|mut task| {
            task.template_id = first_template;
            Started {
                batch_id: 0,
                tasks: vec![task],
            }
        })
    } else {
        Started::deserialize(&result.data)
    };
    let Some(started) = started.ok().and_then(|started| started.validate(&targets)) else {
        let message = if single {
            "本机服务返回了无效的直播任务"
        } else {
            "本机服务返回了无效的批量直播任务"
        };
        return Reply::error(502, message);
    };
    let Some(jobs) = workspace
        .tasks
        .enqueue(generation, started.batch_id, started.tasks)
    else {
        return session_changed();
    };
    for job in jobs {
        let target = targets
            .remove(&job.member.window_id)
            .expect("validated account window");
        tokio::spawn(runner::execute(workspace.clone(), job, target));
    }
    workspace.current_reply(generation, result)
}

pub(crate) async fn stop_task(workspace: &Workspace, id: i64) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    if id <= 0 {
        return Reply::error(400, "直播任务编号无效");
    }
    let _control = workspace.tasks.change.lock().await;
    workspace
        .tasks
        .cancel(generation, |work| work.member.id == id);
    stop_remote(workspace, generation, StopTarget::Single(id)).await
}

pub(crate) async fn stop_selected(workspace: &Workspace, batch: i64, input: &[Value]) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(value) => value,
        Err(reply) => return reply,
    };
    let Some(ids): Option<HashSet<_>> = input.iter().map(Value::as_i64).collect() else {
        return Reply::error(400, "请选择有效的账号窗口");
    };
    let _control = workspace.tasks.change.lock().await;
    let mut result = workspace
        .send(
            "/api/manager/stopSelectedLiveLotteryTasks",
            &json!({"batchId":batch,"windowIds":input}),
            API_TIMEOUT,
            Some(generation),
        )
        .await;
    if result.code != 200 {
        return result;
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct SelectedTask {
        id: Option<i64>,
        window_id: Option<i64>,
    }
    let tasks = Option::<Vec<Option<SelectedTask>>>::deserialize(&result.data["tasks"]);
    let Ok(tasks) = tasks else {
        return Reply::error(502, "本地服务返回了无效的批量任务状态");
    };
    if batch <= 0 || result.data["batchId"].as_i64() != Some(batch) {
        return Reply::error(502, "本地服务返回了无效的批量任务状态");
    }
    let stopped: HashSet<_> = tasks
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter_map(|task| Some((task.id?, task.window_id?)))
        .filter(|(_, window)| ids.contains(window))
        .collect();
    workspace.tasks.cancel(generation, |work| {
        work.batch == batch && stopped.contains(&(work.member.id, work.member.window_id))
    });
    workspace.tasks.add_account_status(generation, &mut result);
    workspace.current_reply(generation, result)
}

pub(crate) async fn stop_windows(
    workspace: &Workspace,
    generation: u64,
    ids: &[i64],
) -> Result<(), Reply> {
    let selected: HashSet<_> = ids.iter().copied().collect();
    let previous: HashMap<_, _> = workspace
        .tasks
        .state
        .lock()
        .unwrap()
        .work
        .values()
        .filter(|entry| {
            entry.work.key.0 == generation
                && entry.attached()
                && selected.contains(&entry.work.member.window_id)
        })
        .map(|entry| (entry.work.key, entry.work.clone()))
        .collect();
    let result = workspace
        .send(
            "/api/manager/stopLiveLotteryWindows",
            &json!({"windowIds":ids}),
            API_TIMEOUT,
            Some(generation),
        )
        .await;
    if result.code != 200 {
        return Err(result);
    }
    let stopped = HashSet::<i64>::deserialize(&result.data["taskIds"])
        .map_err(|_| Reply::error(502, "本地服务返回了无效的任务状态"))?;
    if workspace.session_generation().ok() != Some(generation) {
        return Err(session_changed());
    }
    workspace.tasks.cancel(generation, |work| {
        selected.contains(&work.member.window_id)
            && (stopped.contains(&work.member.id)
                || previous
                    .get(&work.key)
                    .is_some_and(|previous| std::ptr::eq(previous.as_ref(), work)))
    });
    Ok(())
}

pub(crate) async fn stop_all(workspace: &Workspace) -> Reply {
    if let Ok(generation) = workspace.session_generation() {
        let _control = workspace.tasks.change.lock().await;
        let targets = workspace.tasks.cancel_all(generation);
        stop_targets(workspace, generation, targets).await;
    }
    Reply::data(json!({"stopped":true}))
}

pub(crate) async fn stop_for_account_change(workspace: &Workspace, generation: u64) {
    let _control = workspace.tasks.change.lock().await;
    let targets = workspace.tasks.stop_lifecycle(Some(generation), false);
    workspace.collection.stop_automatic(generation);
    stop_targets(workspace, generation, targets).await;
}

pub(crate) async fn close(workspace: &Workspace, deadline: Instant) {
    let generation = workspace.session_generation().ok();
    let targets = workspace.tasks.stop_lifecycle(generation, true);
    if let Some(generation) = generation
        && !targets.is_empty()
        && Instant::now() < deadline
    {
        let _ = timeout_at(deadline, async {
            let _control = workspace.tasks.change.lock().await;
            stop_targets(workspace, generation, targets).await;
        })
        .await;
    }
}

async fn stop_targets(workspace: &Workspace, generation: u64, targets: HashSet<StopTarget>) {
    stream::iter(targets)
        .map(|target| async move {
            let _ = stop_remote(workspace, generation, target).await;
        })
        .buffer_unordered(LOOKUP_CONCURRENCY)
        .for_each(|()| async {})
        .await;
}

async fn stop_remote(workspace: &Workspace, generation: u64, target: StopTarget) -> Reply {
    let (path, input) = match target {
        StopTarget::Single(id) => (
            "/api/manager/stopTask",
            json!({"mode":"liveLottery","id":id}),
        ),
        StopTarget::Batch(id) => ("/api/manager/stopLiveLotteryBatch", json!({"batchId":id})),
    };
    workspace
        .send(path, &input, API_TIMEOUT, Some(generation))
        .await
}

fn session_changed() -> Reply {
    Reply::error(409, "本地会话已变更，请重试")
}

#[cfg(test)]
mod tests;
