use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use reqwest::Client;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};

use crate::{Reply, bitbrowser, bridge, browser, collection, routes, tasks};

const CONCURRENCY_KEY: &str = "task_runtime_concurrency";
const LOGIN: &str = "/api/user/login";
const REGISTER: &str = "/api/user/register";
const LOGOUT: &str = "/api/user/logout";
const UNBIND_BY_CREDENTIALS: &str = "/api/user/unbindByCredentials";
const UNBIND_DEVICE: &str = "/api/user/unbindDevice";
const CHANGE_PASSWORD: &str = "/api/user/changePassword";
const DIAGNOSTICS_GET: &str = "/api/diagnostics/get";
const DIAGNOSTICS_SET: &str = "/api/diagnostics/set";
const BODY_LIMIT: usize = 1 << 20;
const RESPONSE_LIMIT: usize = 16 << 20;
const STOPPED_SCHEDULE_RUN: &str = "x-zhisuan-stopped-schedule-run";
const CLOSE_REQUEST_BUDGET: Duration = Duration::from_secs(2);

struct Session {
    user_id: i64,
    token: String,
    concurrency: f64,
}

#[derive(Default)]
struct State {
    generation: u64,
    session: Option<Session>,
}

pub struct Workspace {
    pub(crate) client: Client,
    origin: String,
    profile: String,
    state: Mutex<State>,
    login_changes: tokio::sync::Mutex<()>,
    concurrency_changes: tokio::sync::Mutex<()>,
    diagnostic_changes: tokio::sync::Mutex<()>,
    pub(crate) browser_connection_changes: tokio::sync::Mutex<()>,
    pub(crate) catalog_changes: tokio::sync::Mutex<()>,
    pub(crate) browsers: Arc<browser::Pool>,
    pub(crate) tasks: tasks::Queue,
    pub(crate) collection: collection::Collection,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    user_id: i64,
    user_name: String,
    session: String,
    expire_time: Option<i64>,
    task_concurrency: Option<Value>,
}

impl Login {
    fn valid(&self) -> bool {
        self.session.len() == 43
            && self.user_id > 0
            && !self.user_name.is_empty()
            && self
                .session
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    }
}

impl Workspace {
    pub fn local(profile: String) -> Result<Self, reqwest::Error> {
        Self::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 8788), profile)
    }

    pub fn packaged(profile: String) -> Result<Self, reqwest::Error> {
        match option_env!("ZHISUAN_API_ORIGIN") {
            Some(origin) => Self::with_origin(origin.to_owned(), profile),
            None => Self::local(profile),
        }
    }

    pub(crate) fn connect(address: SocketAddrV4, profile: String) -> Result<Self, reqwest::Error> {
        Self::with_origin(format!("http://{address}"), profile)
    }

    fn with_origin(origin: String, profile: String) -> Result<Self, reqwest::Error> {
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(2))
            .pool_idle_timeout(Duration::from_secs(30))
            .build()?;
        Ok(Self {
            client,
            origin,
            profile,
            state: Mutex::new(State::default()),
            login_changes: tokio::sync::Mutex::new(()),
            concurrency_changes: tokio::sync::Mutex::new(()),
            diagnostic_changes: tokio::sync::Mutex::new(()),
            browser_connection_changes: tokio::sync::Mutex::new(()),
            catalog_changes: tokio::sync::Mutex::new(()),
            browsers: Arc::new(browser::Pool::local()),
            tasks: tasks::Queue::default(),
            collection: collection::Collection::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("desktop session state")
    }

    pub(crate) fn session_generation(&self) -> Result<u64, Reply> {
        let state = self.state();
        state
            .session
            .as_ref()
            .map(|_| state.generation)
            .ok_or_else(need_login)
    }

    pub(crate) fn current_reply(&self, generation: u64, reply: Reply) -> Reply {
        if self.state().generation == generation {
            reply
        } else {
            session_changed()
        }
    }

    pub(crate) fn with_browser_endpoint<T>(
        &self,
        generation: u64,
        update: impl FnOnce(&mut Option<bitbrowser::Endpoint>) -> T,
    ) -> Result<T, Reply> {
        let state = self.state();
        if state.generation != generation {
            return Err(session_changed());
        }
        state.session.as_ref().ok_or_else(need_login)?;
        self.browsers
            .with_browser_endpoint(generation, update)
            .ok_or_else(session_changed)
    }

    pub(crate) async fn online_request(
        &self,
        generation: u64,
        path: &str,
        data: &Value,
    ) -> Option<Value> {
        let token = {
            let state = self.state();
            if state.generation != generation {
                return None;
            }
            state.session.as_ref()?.token.clone()
        };
        let response = self
            .client
            .post(format!("{}{path}", self.origin))
            .timeout(Duration::from_secs(10))
            .bearer_auth(token)
            .json(data)
            .send()
            .await
            .ok()?;
        let reply = read_reply(response).await;
        (reply.code == 200 && self.session_generation().ok() == Some(generation))
            .then_some(reply.data)
    }

    pub async fn request(&self, action: &str, payload: &Value) -> Reply {
        let Some(path) = routes::lookup(action) else {
            return Reply::error(403, "不支持的本地请求");
        };
        if action == "setValue" && payload["key"] == bitbrowser::CONFIG {
            return bitbrowser::save_config(self, payload).await;
        }
        let reply = self.send(path, payload, Duration::from_secs(5), None).await;
        #[cfg(windows)]
        if path == LOGIN {
            let mut reply = reply;
            crate::password::remember_login_reply(&mut reply, payload);
            return reply;
        }
        reply
    }

    pub async fn run_status(&self) -> Reply {
        let generation = self.state().generation;
        let mut reply = self
            .send(
                "/api/manager/liveLotteryRunStatus",
                &json!({}),
                Duration::from_secs(5),
                Some(generation),
            )
            .await;
        self.tasks.add_account_status(generation, &mut reply);
        reply
    }

    pub async fn logout(&self) -> Reply {
        if self.state().session.is_none() {
            return Reply::data(Value::Null);
        }
        self.send(LOGOUT, &json!({}), Duration::from_secs(2), None)
            .await
    }

    pub async fn close_browsers(&self) {
        self.close_browsers_by(Instant::now() + CLOSE_REQUEST_BUDGET)
            .await;
    }

    pub async fn close_desktop(&self) {
        let deadline = Instant::now() + CLOSE_REQUEST_BUDGET;
        self.close_browsers_by(deadline).await;
        if Instant::now() < deadline {
            let _ = timeout_at(deadline, self.logout()).await;
        }
    }

    async fn close_browsers_by(&self, deadline: Instant) {
        self.collection.reset(self.state().generation);
        tasks::close(self, deadline).await;
        self.browsers.shutdown().await;
    }

    pub fn task_concurrency(&self) -> Reply {
        self.state()
            .session
            .as_ref()
            .map_or_else(need_login, |session| {
                Reply::data(json!(session.concurrency))
            })
    }

    pub async fn set_task_concurrency(&self, value: f64) -> Reply {
        let generation = {
            let state = self.state();
            if state.session.is_none() {
                return need_login();
            }
            state.generation
        };
        let _change = self.concurrency_changes.lock().await;
        let value = normalize_concurrency(value);
        let reply = self
            .send(
                "/api/database/jsondb/set",
                &json!({"key":CONCURRENCY_KEY,"value":value}),
                Duration::from_secs(5),
                Some(generation),
            )
            .await;
        if reply.code != 200 {
            return reply;
        }
        let mut state = self.state();
        if state.generation != generation {
            return session_changed();
        }
        state
            .session
            .as_mut()
            .expect("the session generation is unchanged")
            .concurrency = value;
        self.tasks.configure(generation, value);
        Reply::data(json!(value))
    }

    pub(crate) async fn send(
        &self,
        path: &'static str,
        input: &Value,
        timeout: Duration,
        require_generation: Option<u64>,
    ) -> Reply {
        let Ok(payload) = serde_json::to_vec(input) else {
            return Reply::error(400, "请求数据无效或超过 1 MiB");
        };
        self.send_json(path, payload, timeout, require_generation)
            .await
    }

    pub(crate) async fn send_json(
        &self,
        path: &'static str,
        payload: Vec<u8>,
        timeout: Duration,
        require_generation: Option<u64>,
    ) -> Reply {
        if payload.len() > BODY_LIMIT {
            return Reply::error(400, "请求数据无效或超过 1 MiB");
        }
        let is_public_auth = matches!(path, LOGIN | REGISTER | UNBIND_BY_CREDENTIALS);
        let stops_tasks = matches!(path, UNBIND_DEVICE | CHANGE_PASSWORD);
        let clears_session = matches!(path, LOGOUT | UNBIND_BY_CREDENTIALS) || stops_tasks;
        let _guard = if path == LOGIN || clears_session {
            Some(self.login_changes.lock().await)
        } else if matches!(path, DIAGNOSTICS_GET | DIAGNOSTICS_SET) {
            Some(self.diagnostic_changes.lock().await)
        } else {
            None
        };
        let (generation, token) = {
            let state = self.state();
            if require_generation.is_some_and(|generation| generation != state.generation) {
                return session_changed();
            }
            (
                state.generation,
                (!is_public_auth)
                    .then(|| state.session.as_ref().map(|session| session.token.clone()))
                    .flatten(),
            )
        };
        if stops_tasks && token.is_some() {
            // These account actions may revoke the token needed to stop its tasks.
            Box::pin(tasks::stop_for_account_change(self, generation)).await;
            if let Err(reply) = self.session_generation() {
                return reply;
            }
        }
        let mut request = self
            .client
            .post(format!("{}{path}", self.origin))
            .timeout(timeout)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(payload);
        if path == LOGIN && !self.profile.is_empty() {
            request = request.header("X-Zhisuan-Desktop-Profile", &self.profile);
        }
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        let schedule_mutation = tasks::Queue::is_schedule_mutation(path);
        let respond = async {
            match request.send().await {
                Ok(response) => {
                    let stopped = if schedule_mutation {
                        response
                            .headers()
                            .get(STOPPED_SCHEDULE_RUN)
                            .and_then(|header| header.to_str().ok())
                            .and_then(|run| run.parse::<i64>().ok())
                            .filter(|run| *run > 0)
                    } else {
                        None
                    };
                    (read_reply(response).await, stopped)
                }
                Err(_) => (
                    Reply::error(503, "无法连接 API 服务，请检查网络及服务状态。"),
                    None,
                ),
            }
        };
        let (mut reply, stopped_run) = tokio::select! {
            biased;
            () = bridge::document_left() => return session_changed(),
            response = respond => response,
        };
        self.apply_session(path, generation, clears_session, &mut reply);
        if path == LOGIN
            && reply.code == 200
            && let Ok(generation) = self.session_generation()
        {
            let _ = Box::pin(self.send(
                DIAGNOSTICS_GET,
                &json!({}),
                Duration::from_secs(2),
                Some(generation),
            ))
            .await;
        }
        if schedule_mutation && reply.code == 200 {
            if !self
                .tasks
                .complete_schedule_mutation(generation, stopped_run)
                .await
            {
                return session_changed();
            }
            return self.current_reply(generation, reply);
        }
        if path == routes::SYNC_LIVE_TEMPLATE && reply.code == 200 {
            self.tasks.wake_synced_matches(generation, &reply.data);
        }
        reply
    }

    fn apply_session(&self, path: &str, generation: u64, clears_session: bool, reply: &mut Reply) {
        let mut state = self.state();
        if path != LOGIN && state.generation != generation {
            *reply = session_changed();
            return;
        }
        let is_public_auth = matches!(path, LOGIN | REGISTER | UNBIND_BY_CREDENTIALS);
        if path == LOGIN && reply.code == 200 {
            let login = serde_json::from_value::<Login>(std::mem::take(&mut reply.data))
                .ok()
                .filter(Login::valid);
            let Some(login) = login else {
                *reply = Reply {
                    retryable: false,
                    ..Reply::error(502, "本地服务返回了无效会话")
                };
                return;
            };
            let raw = login
                .task_concurrency
                .as_ref()
                .and_then(Value::as_f64)
                .unwrap_or_default();
            state.session = Some(Session {
                user_id: login.user_id,
                token: login.session,
                concurrency: normalize_concurrency(raw),
            });
            state.generation += 1;
            reply.data = json!({"userName":login.user_name,"expireTime":login.expire_time.unwrap_or_default()});
        } else if (clears_session && reply.code == 200) || (!is_public_auth && reply.code == 401) {
            state.session = None;
            state.generation += 1;
        } else {
            if reply.code == 200
                && matches!(path, DIAGNOSTICS_GET | DIAGNOSTICS_SET)
                && let Some(session) = &state.session
            {
                self.browsers
                    .set_arrangement(generation, Some(session.user_id), Some(&reply.data));
            }
            return;
        }
        self.browsers.set_arrangement(
            state.generation,
            state.session.as_ref().map(|session| session.user_id),
            None,
        );
        self.tasks.configure(
            state.generation,
            state
                .session
                .as_ref()
                .map_or(20.0, |session| session.concurrency),
        );
        self.collection.reset(state.generation);
    }
}

async fn read_reply(response: reqwest::Response) -> Reply {
    let invalid = || Reply::error(502, "本地服务返回了无效响应");
    let status = response.status().as_u16();
    let Ok(bytes) = read_body(response).await else {
        return invalid();
    };
    match serde_json::from_slice::<Reply>(&bytes) {
        Ok(mut reply) if reply.code == status => {
            reply.retryable = matches!(status, 500 | 502..=504);
            reply
        }
        _ => invalid(),
    }
}

pub(crate) enum BodyError {
    TooLarge,
    Transport(reqwest::Error),
}

pub(crate) async fn read_body(response: reqwest::Response) -> Result<Vec<u8>, BodyError> {
    read_body_limited(response, RESPONSE_LIMIT).await
}

pub(crate) async fn read_body_limited(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, BodyError> {
    let expected = response.content_length().unwrap_or_default();
    if expected > limit as u64 {
        return Err(BodyError::TooLarge);
    }
    let mut bytes = Vec::with_capacity(expected.min(64 * 1024) as usize);
    while let Some(chunk) = response.chunk().await.map_err(BodyError::Transport)? {
        if bytes.len() + chunk.len() > limit {
            return Err(BodyError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn need_login() -> Reply {
    Reply::error(401, "请先登录本地工作台")
}
fn session_changed() -> Reply {
    Reply::error(409, "本地会话已变更，请重试")
}

fn normalize_concurrency(value: f64) -> f64 {
    if !value.is_finite() || value == 0.0 {
        20.0
    } else {
        value.clamp(1.0, 200.0)
    }
}

#[cfg(test)]
mod tests;
