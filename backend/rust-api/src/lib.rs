mod account;
mod bag_round;
mod browser;
mod collection;
mod db;
mod feishu;
mod history;
mod live_runs;
mod notifications;
mod numbers;
mod observations;
mod online;
mod preferences;
mod reply;
mod room_assignment;
mod room_criteria;
mod schedules;
mod task_creation;
mod task_progress;
mod task_runtime;
mod task_status;
mod task_stop;
mod task_sync;
mod task_update;
mod templates;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::to_bytes;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use reply::{ApiError, ApiResult, Reply};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use tokio::sync::Semaphore;

pub use db::{connect, migrate};

pub async fn reconcile_schedules(
    database: &PgPool,
    previous: Option<chrono::DateTime<chrono::Utc>>,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    schedules::tick(database, previous, now).await?;
    Ok(())
}

pub async fn run_schedule_services(database: PgPool, previous: chrono::DateTime<chrono::Utc>) {
    tokio::join!(
        schedules::monitor(database.clone(), previous),
        schedules::deliver(database.clone()),
        notifications::run_daily(database)
    );
}

pub async fn initialize_daily_reports(
    database: &PgPool,
    at: chrono::DateTime<chrono::Utc>,
) -> Result<(), sqlx::Error> {
    notifications::activate_daily(database, at).await
}

pub const DEFAULT_DATABASE_URL: &str = "postgres://zhisuan:zhisuan@postgres:5432/zhisuan";
pub const DEFAULT_PORT: u16 = 8788;
const BODY_LIMIT: usize = 1024 * 1024;
const BODY_TIMEOUT: Duration = Duration::from_secs(15);
const BEIJING: chrono::FixedOffset =
    chrono::FixedOffset::east_opt(8 * 3600).expect("valid UTC+8 offset");
type Fields = Map<String, Value>;

#[derive(Clone)]
struct App {
    db: PgPool,
    password_workers: Arc<Semaphore>,
    auth_limiter: Arc<account::AuthRateLimiter>,
}

pub fn app(pool: PgPool) -> Router {
    let workers = std::thread::available_parallelism().map_or(1, |count| count.get().min(4));
    Router::new()
        .route("/health", any(health))
        .route("/api", any(redirect_api_root))
        .route("/api/", any(api_root))
        .route("/api/{*path}", any(api))
        .fallback(not_found)
        .with_state(App {
            db: pool,
            password_workers: Arc::new(Semaphore::new(workers)),
            auth_limiter: Arc::new(account::AuthRateLimiter::new()),
        })
}

async fn health(State(app): State<App>, method: Method) -> Response {
    if method != Method::GET {
        return method_not_allowed(Method::GET);
    }
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        sqlx::query("select 1").execute(&app.db),
    )
    .await;
    if matches!(result, Ok(Ok(_))) {
        Reply::data(json!({
            "ok": true, "service": "zhisuan-local-go", "database": "postgresql",
        }))
        .into_response()
    } else {
        ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "本地数据库未就绪").into_response()
    }
}

async fn redirect_api_root(uri: Uri) -> Response {
    let mut location = String::from("/api/");
    if let Some(query) = uri.query().filter(|query| !query.is_empty()) {
        location.push('?');
        location.push_str(query);
    }
    (
        StatusCode::TEMPORARY_REDIRECT,
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::LOCATION, location.as_str()),
        ],
    )
        .into_response()
}

async fn not_found() -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        [(header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
        "404 page not found\n",
    )
}

async fn api_root(State(app): State<App>, request: Request) -> Response {
    api(State(app), Path(String::new()), request).await
}

async fn api(State(app): State<App>, Path(path): Path<String>, request: Request) -> Response {
    if request.method() != Method::POST {
        return method_not_allowed(Method::POST);
    }
    if is_cross_origin(request.headers()) {
        return ApiError::new(StatusCode::FORBIDDEN, "只接受本地客户端请求").into_response();
    }
    dispatch(&app, &path, request).await.into_response()
}

fn method_not_allowed(method: Method) -> Response {
    (
        [(header::ALLOW, method.as_str().to_owned())],
        Reply::new(StatusCode::METHOD_NOT_ALLOWED, "", Value::Null),
    )
        .into_response()
}

fn is_cross_origin(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::ORIGIN)
        .iter()
        .any(|value| !value.is_empty())
        || headers
            .get_all("sec-fetch-site")
            .iter()
            .any(|value| value == "cross-site")
}

async fn dispatch(app: &App, path: &str, request: Request) -> ApiResult {
    match path {
        "user/register" => return account::register(app, json_object(request).await.ok()).await,
        "user/login" => {
            let profile = request.headers().get("x-zhisuan-desktop-profile").cloned();
            return account::login(app, json_object(request).await.ok(), profile).await;
        }
        "user/unbindByCredentials" => {
            return account::unbind_by_credentials(app, json_object(request).await.ok()).await;
        }
        "v2/live-room/online/report" => {
            let token_hash = account::session_digest(request.headers())?;
            return online::report(app, &token_hash, fields(request).await).await;
        }
        _ => (),
    }
    let session = account::authenticate(&app.db, request.headers()).await?;
    match path {
        "user/logout" => account::logout(app, &session).await,
        "user/getUserInfo" => account::info(app, &session).await,
        "user/changePassword" => {
            account::change_password(app, &session, fields(request).await?).await
        }
        "user/activateInvite" => {
            account::activate_invite(app, &session, fields(request).await?).await
        }
        "user/unbindRule" => {
            fields(request).await?;
            account::unbind_rule()
        }
        "user/unbindDevice" => account::unbind_device(app, &session, fields(request).await?).await,
        "diagnostics/get" => {
            fields(request).await?;
            preferences::diagnostics_get(app, &session).await
        }
        "diagnostics/set" => {
            preferences::diagnostics_set(app, &session, fields(request).await?).await
        }
        "database/jsondb/get" => preferences::json_get(app, &session, fields(request).await?).await,
        "database/jsondb/set" => preferences::json_set(app, &session, fields(request).await?).await,
        "notifications/sounds/get" | "notifications/settings/get" => {
            fields(request).await?;
            notifications::get(app, &session, path == "notifications/settings/get").await
        }
        "notifications/settings/set" => {
            notifications::set(app, &session, fields(request).await?).await
        }
        "manager/syncLiveTemplate" => task_sync::sync(app, &session, fields(request).await?).await,
        "manager/liveLotteryUpdate" => {
            task_update::update(app, &session, fields(request).await?).await
        }
        "manager/getGroupList" => {
            fields(request).await?;
            browser::list(app, &session).await
        }
        "browser/syncCatalog" => browser::sync_catalog(app, &session, fields(request).await?).await,
        "browser/bindTaskTemplate" => {
            browser::bind_template(app, &session, fields(request).await?).await
        }
        "browser/openAccountBrowser" => {
            browser::open_profile(app, &session, fields(request).await?).await
        }
        "browser/updateWallet" => {
            browser::update_wallet(app, &session, fields(request).await?).await
        }
        "browser/clearExceptionTags" => {
            fields(request).await?;
            browser::clear_tags(app, &session).await
        }
        "lottery/taskTemplateList" => {
            fields(request).await?;
            templates::list(app, &session).await
        }
        "lottery/taskTemplateSave" => templates::save(app, &session, fields(request).await?).await,
        "lottery/taskTemplateDelete" => {
            templates::delete(app, &session, fields(request).await?).await
        }
        "lottery/taskTemplateDuplicate" => {
            templates::duplicate(app, &session, fields(request).await?).await
        }
        "history/list" => history::list(app, &session, fields(request).await?).await,
        "manager/assignRoom" => {
            room_assignment::assign(app, &session, fields(request).await?).await
        }
        "manager/startTask" | "manager/startLiveLotteryBatch" => {
            task_creation::start(
                app,
                &session,
                fields(request).await?,
                path == "manager/startLiveLotteryBatch",
            )
            .await
        }
        "manager/liveCollectionScope" => {
            task_creation::collection_scope(app, &session, fields(request).await?).await
        }
        "manager/liveLotteryRunStatus" => {
            live_runs::status(app, &session, fields(request).await?).await
        }
        "manager/liveLotteryStatus" => {
            task_status::status(app, &session, fields(request).await?).await
        }
        "manager/stopTask" => task_status::stop(app, &session, fields(request).await?).await,
        "manager/liveAccountObserved" => {
            observations::observe(app, &session, fields(request).await?).await
        }
        "manager/stopLiveLotteryWindows" => {
            live_runs::stop_windows(app, &session, fields(request).await?).await
        }
        "manager/stopLiveLotteryBatch" | "manager/stopSelectedLiveLotteryTasks" => {
            live_runs::stop_batch(
                app,
                &session,
                fields(request).await?,
                path == "manager/stopSelectedLiveLotteryTasks",
            )
            .await
        }
        "taskSchedules/list" => {
            fields(request).await?;
            schedules::list(app, &session).await
        }
        "taskSchedules/save" | "taskSchedules/setEnabled" | "taskSchedules/remove" => {
            let action = match path {
                "taskSchedules/save" => schedules::Action::Save,
                "taskSchedules/remove" => schedules::Action::Remove,
                _ => schedules::Action::Enable,
            };
            schedules::change(app, &session, action, fields(request).await?).await
        }
        "taskSchedules/liveDispatch" => {
            schedules::claim(app, &session, fields(request).await?).await
        }
        "v2/client-config" => {
            fields(request).await?;
            online::client_config(app, &session).await
        }
        "v2/addLiveRoom" => collection::add(app, &session, fields(request).await?).await,
        "v2/checkLiveRoom" => collection::check(app, &session, fields(request).await?).await,
        "v2/live-room/online/targets" => {
            fields(request).await?;
            online::targets(app, &session).await
        }
        _ => Err(ApiError::new(
            StatusCode::NOT_FOUND,
            format!("本地服务未实现接口: {path}"),
        )),
    }
}

async fn fields(request: Request) -> Result<Fields, ApiError> {
    json_object(request).await
}

async fn json_object<T: serde::de::DeserializeOwned>(request: Request) -> Result<T, ApiError> {
    let invalid = || ApiError::bad_request("请求正文必须是 JSON 对象");
    let bytes = tokio::time::timeout(BODY_TIMEOUT, to_bytes(request.into_body(), BODY_LIMIT))
        .await
        .map_err(|_| invalid())?
        .map_err(|_| invalid())?;
    if bytes.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
        return Err(invalid());
    }
    serde_json::from_slice(&bytes).map_err(|_| invalid())
}
