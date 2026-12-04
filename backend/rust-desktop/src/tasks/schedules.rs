use std::sync::Weak;

use tokio::{sync::Notify, time::sleep};

use super::*;
use crate::{
    browser::{ScheduledSources, scheduled_account},
    collection,
};

const DISPATCH: &str = "/api/taskSchedules/liveDispatch";
const POLL_INTERVAL: Duration = Duration::from_secs(2);

pub(super) struct Dispatch {
    prepared_cookies: Vec<String>,
    wake: Arc<Notify>,
    closed: watch::Sender<bool>,
}

impl Dispatch {
    pub(super) fn wake(&self) {
        self.wake.notify_one();
    }

    pub(super) fn prepared_cookies(&self) -> Vec<String> {
        self.prepared_cookies.clone()
    }
}

pub(crate) fn set_collection_cookies(workspace: &Arc<Workspace>, input: &[Value]) -> Reply {
    let generation = match workspace.session_generation() {
        Ok(generation) => generation,
        Err(reply) => return reply,
    };
    let Some(prepared_cookies) = collection::normalize_cookie_headers(input) else {
        return Reply::error(400, "桌面命令参数无效");
    };
    let mut state = workspace.tasks.state.lock().unwrap();
    if state.closed || state.generation != generation {
        return session_changed();
    }
    if let Some(dispatch) = &mut state.schedules {
        dispatch.prepared_cookies = prepared_cookies;
        dispatch.wake();
    } else {
        let wake = Arc::new(Notify::new());
        let (closed, cancellation) = watch::channel(false);
        state.schedules = Some(Dispatch {
            prepared_cookies,
            wake: Arc::clone(&wake),
            closed,
        });
        tokio::spawn(run(
            Arc::downgrade(workspace),
            generation,
            wake,
            cancellation,
        ));
    }
    Reply::data(Value::Null)
}

impl Queue {
    pub(crate) fn is_schedule_mutation(path: &str) -> bool {
        matches!(
            path,
            "/api/taskSchedules/save"
                | "/api/taskSchedules/setEnabled"
                | "/api/taskSchedules/remove"
        )
    }

    pub(crate) async fn complete_schedule_mutation(
        &self,
        generation: u64,
        stopped_run: Option<i64>,
    ) -> bool {
        let (receipts, closed) = {
            let mut state = self.state.lock().unwrap();
            if state.closed || state.generation != generation {
                return false;
            }
            state.schedule_revision += 1;
            let mut receipts = Vec::new();
            if let Some(stopped_run) = stopped_run {
                state.cancel_where(|entry| {
                    let Some(schedule) = entry
                        .work
                        .schedule
                        .as_ref()
                        .filter(|schedule| schedule.run_id == stopped_run)
                    else {
                        return false;
                    };
                    entry.schedule_stopping = true;
                    if entry.started {
                        receipts.push(schedule.stopped.subscribe());
                    }
                    true
                });
            }
            let closed = state.schedules.as_ref().map(|dispatch| {
                dispatch.wake();
                dispatch.closed.subscribe()
            });
            (receipts, closed)
        };
        if receipts.is_empty() {
            return true;
        }
        let cleaned = async {
            for mut receipt in receipts {
                let _ = receipt.wait_for(|done| *done).await;
            }
        };
        if let Some(mut closed) = closed {
            tokio::select! {
                biased;
                _ = closed.wait_for(|stopped| *stopped) => return false,
                _ = cleaned => {}
            }
        } else {
            cleaned.await;
        }
        let state = self.state.lock().unwrap();
        !state.closed && state.generation == generation
    }
}

async fn run(
    workspace: Weak<Workspace>,
    generation: u64,
    wake: Arc<Notify>,
    mut closed: watch::Receiver<bool>,
) {
    while let Some(workspace) = workspace.upgrade() {
        tokio::select! {
            biased;
            _ = closed.wait_for(|stopped| *stopped) => return,
            _ = dispatch(&workspace, generation) => {}
        }
        drop(workspace);
        tokio::select! {
            biased;
            _ = closed.wait_for(|stopped| *stopped) => return,
            _ = wake.notified() => {}
            _ = sleep(POLL_INTERVAL) => {}
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ScheduledTask {
    #[serde(flatten)]
    member: Member,
    #[serde(default, deserialize_with = "crate::bridge::default_when_null")]
    schedule_id: i64,
    #[serde(default, deserialize_with = "crate::bridge::default_when_null")]
    schedule_run_id: i64,
    batch_id: Option<i64>,
    profile_id: Option<String>,
    external_id: Option<String>,
    seq: Option<i64>,
    status: String,
    #[serde(default, deserialize_with = "deserialize_deadline")]
    schedule_deadline: Option<i64>,
    collection_profile_ids: Option<Vec<String>>,
    collection_external_ids: Option<Vec<String>>,
}

fn deserialize_deadline<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> Result<Option<i64>, D::Error> {
    Option::<String>::deserialize(input)?
        .map(|deadline| {
            chrono::DateTime::parse_from_rfc3339(&deadline)
                .map(|deadline| deadline.timestamp_millis())
                .map_err(serde::de::Error::custom)
        })
        .transpose()
}

async fn dispatch(workspace: &Arc<Workspace>, generation: u64) {
    let (revision, mut active_runs) = {
        let state = workspace.tasks.state.lock().unwrap();
        if state.closed || state.generation != generation {
            return;
        }
        let runs = state
            .work
            .values()
            .filter(|entry| {
                entry.work.key.0 == generation
                    && entry.attached()
                    && (entry.started || !*entry.work.cancel.borrow())
            })
            .filter_map(|entry| entry.work.schedule.as_ref().map(|schedule| schedule.run_id))
            .filter(|run_id| *run_id > 0)
            .collect::<Vec<_>>();
        (state.schedule_revision, runs)
    };
    active_runs.sort_unstable();
    active_runs.dedup();
    let reply = workspace
        .send(
            DISPATCH,
            &json!({"waitForWorkerStart":true,"activeWorkerRuns":active_runs}),
            API_TIMEOUT,
            Some(generation),
        )
        .await;
    if reply.code != 200 {
        return;
    }
    let Ok(tasks) = Option::<Vec<Option<ScheduledTask>>>::deserialize(reply.data) else {
        return;
    };
    let mut assignments = tasks
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter_map(|task| {
            if task.member.id <= 0 || task.member.template_id <= 0 {
                return None;
            }
            let target = scheduled_account(
                workspace,
                task.member.window_id,
                task.profile_id.as_deref().unwrap_or_default(),
                task.external_id.as_deref().unwrap_or_default(),
                task.seq.unwrap_or_default(),
            )?;
            Some((task, target))
        })
        .collect::<Vec<_>>();
    let mut sources = ScheduledSources::new(workspace);
    for (task, _) in &mut assignments {
        sources.observe(
            task.schedule_run_id,
            task.collection_profile_ids.take(),
            task.collection_external_ids.take(),
        );
    }
    let active: HashSet<_> = assignments.iter().map(|(task, _)| task.member.id).collect();
    {
        let mut state = workspace.tasks.state.lock().unwrap();
        if state.closed || state.generation != generation || state.schedule_revision != revision {
            return;
        }
        state.cancel_where(|entry| {
            let stopping = entry.work.schedule.is_some() && !active.contains(&entry.work.member.id);
            entry.schedule_stopping |= stopping;
            stopping
        });
        let mut stopping_schedules = HashSet::new();
        let mut stopping_windows = HashSet::new();
        for entry in state
            .work
            .values()
            .filter(|entry| entry.work.key.0 == generation && entry.attached())
        {
            let Some(schedule) = &entry.work.schedule else {
                continue;
            };
            if entry.schedule_stopping && entry.started {
                if schedule.schedule_id > 0 {
                    stopping_schedules.insert(schedule.schedule_id);
                }
                stopping_windows.insert(entry.work.member.window_id);
            }
        }
        let mut workers = Vec::new();
        for (task, target) in assignments {
            let deadline = task.schedule_deadline;
            if let Some(entry) = state.work.get(&(generation, task.member.id)) {
                if let Some(schedule) = &entry.work.schedule {
                    schedule.deadline.send_if_modified(|current| {
                        if *current == deadline {
                            return false;
                        }
                        *current = deadline;
                        true
                    });
                }
                continue;
            }
            if task.status != "waiting"
                || stopping_schedules.contains(&task.schedule_id)
                || stopping_windows.contains(&task.member.window_id)
            {
                continue;
            }
            let schedule = ScheduledWork {
                schedule_id: task.schedule_id,
                run_id: task.schedule_run_id,
                deadline: watch::channel(deadline).0,
                stopped: watch::channel(false).0,
            };
            if let Some(work) = state.insert(
                task.batch_id.unwrap_or_default(),
                task.member,
                Some(schedule),
            ) {
                sources.select(task.schedule_run_id, &target);
                workers.push((work, target));
            }
        }
        state.start_ready();
        for (work, account) in workers {
            tokio::spawn(runner::execute(Arc::clone(workspace), work, account));
        }
        let prepared_cookies = state
            .schedules
            .as_ref()
            .map(Dispatch::prepared_cookies)
            .unwrap_or_default();
        collection::start_scheduled(
            workspace,
            generation,
            sources.into_targets(),
            prepared_cookies,
        );
    }
}
