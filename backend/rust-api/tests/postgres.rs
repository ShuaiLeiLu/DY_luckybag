use std::env;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use chrono::Utc;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tower::ServiceExt;

struct Database {
    admin: PgPool,
    pool: PgPool,
    schema: String,
}

impl Database {
    async fn create() -> Self {
        let url = env::var("ZHISUAN_TEST_DATABASE_URL")
            .expect("set ZHISUAN_TEST_DATABASE_URL to a disposable PostgreSQL database");
        let options: PgConnectOptions = url.parse().unwrap();
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect_with(options.clone())
            .await
            .unwrap();
        let schema = format!("rust_check_{:016x}", getrandom::u64().unwrap());
        sqlx::raw_sql(&format!("create schema {schema}"))
            .execute(&admin)
            .await
            .unwrap();
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .connect_with(
                options
                    .application_name(&schema)
                    .options([("search_path", schema.as_str())]),
            )
            .await
            .unwrap();
        Self {
            admin,
            pool,
            schema,
        }
    }

    async fn finish(self) {
        self.pool.close().await;
        sqlx::raw_sql(&format!("drop schema {} cascade", self.schema))
            .execute(&self.admin)
            .await
            .unwrap();
        self.admin.close().await;
    }
}

struct Fixture {
    database: Database,
    app: Router,
}

impl Fixture {
    async fn start() -> Self {
        let database = Database::create().await;
        zhisuan_api::migrate(&database.pool).await.unwrap();
        let app = zhisuan_api::app(database.pool.clone());
        Self { database, app }
    }

    fn db(&self) -> &PgPool {
        &self.database.pool
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        token: &str,
        profile: &str,
        body: &str,
        want: u16,
    ) -> Value {
        let mut request = Request::builder().method(method).uri(path);
        if !token.is_empty() {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        if !profile.is_empty() {
            request = request.header("x-zhisuan-desktop-profile", profile);
        }
        let response = self
            .app
            .clone()
            .oneshot(request.body(Body::from(body.to_owned())).unwrap())
            .await
            .unwrap();
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        assert_eq!(status, want, "{path}: {}", String::from_utf8_lossy(&bytes));
        let reply: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(reply["code"], want);
        reply["data"].clone()
    }

    async fn post(&self, path: &str, token: &str, body: Value, want: u16) -> Value {
        self.call(
            Method::POST,
            &format!("/api/{path}"),
            token,
            "",
            &body.to_string(),
            want,
        )
        .await
    }

    async fn login(&self, username: &str, password: &str, profile: &str, want: u16) -> Value {
        self.call(
            Method::POST,
            "/api/user/login",
            "",
            profile,
            &json!({"username": username, "password": password}).to_string(),
            want,
        )
        .await
    }

    async fn seed_session(&self, name: &str, fill: char) -> (i64, String) {
        let id = sqlx::query_scalar(
            "insert into users(username,password_hash,salt) values ($1,'test only','') returning id",
        ).bind(name).fetch_one(self.db()).await.unwrap();
        let token = fill.to_string().repeat(43);
        sqlx::query("insert into local_sessions(user_id,token_hash,expires_at) values ($1,$2,now()+interval '1 hour')")
            .bind(id).bind(digest(&token)).execute(self.db()).await.unwrap();
        (id, token)
    }
}

fn digest(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

fn session(value: &Value) -> &str {
    value["session"].as_str().unwrap()
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn binary_restores_reports_before_becoming_healthy_without_worker_settings() {
    let f = Fixture::start().await;
    let (owner, _) = f.seed_session("startup01", 'b').await;
    sqlx::query(
        "insert into local_feishu_daily_schedules(user_id,next_run_at) values ($1,now()+interval '1 day')",
    )
    .bind(owner)
    .execute(f.db())
    .await
    .unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = socket.local_addr().unwrap().port();
    let mut url = reqwest::Url::parse(&env::var("ZHISUAN_TEST_DATABASE_URL").unwrap()).unwrap();
    url.query_pairs_mut()
        .append_pair("options", &format!("-csearch_path={}", f.database.schema));
    let command = || {
        let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_zhisuan-api"));
        command.env("PORT", port.to_string());
        command
    };
    drop(socket);
    let mut server = command()
        .env("DATABASE_URL", url.as_str())
        .env_remove("RUN_BACKGROUND_WORKERS")
        .spawn()
        .unwrap();
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(1))
        .build()
        .unwrap();
    let health = format!("http://127.0.0.1:{port}/health");
    let started = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            if let Ok(response) = client.get(&health).send().await
                && response.status().is_success()
            {
                break true;
            }
            if server.try_wait().unwrap().is_some() {
                break false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
    })
    .await;
    let ipv6_health = if started == Ok(true)
        && std::net::TcpListener::bind((std::net::Ipv6Addr::LOCALHOST, 0)).is_ok()
    {
        Some(
            client
                .get(format!("http://[::1]:{port}/health"))
                .send()
                .await,
        )
    } else {
        None
    };
    let checked = command().arg("healthcheck").status();
    let _ = server.kill();
    let _ = server.wait();
    assert_eq!(started, Ok(true));
    assert!(checked.unwrap().success());
    if let Some(reply) = ipv6_health {
        let reply = reply.unwrap();
        assert_eq!(reply.status(), StatusCode::OK);
    }
    let next: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("select next_run_at from local_feishu_daily_schedules where user_id=$1")
            .bind(owner)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert!(next.is_none());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn account_expiry_storage_failure_has_the_original_account_outcomes() {
    let f = Fixture::start().await;
    sqlx::raw_sql(
        "create function reject_account_expiry() returns trigger language plpgsql as $$
            begin raise exception 'expiry write unavailable'; end; $$;
         create trigger reject_account_expiry before insert or update on json_store
         for each row when (new.store_key='account_expire_time')
         execute function reject_account_expiry();",
    )
    .execute(f.db())
    .await
    .unwrap();
    let account = json!({"userName":"expiry01", "password":"test-only"});
    let registered = f.post("user/register", "", account.clone(), 200).await;
    assert_eq!(registered["userName"], "expiry01");
    assert!(registered["expireTime"].as_i64().unwrap() > Utc::now().timestamp_millis());
    f.post("user/register", "", account, 409).await;

    let login = f.login("expiry01", "test-only", "", 200).await;
    let token = session(&login);
    sqlx::query("alter table json_store rename to hidden_json_store")
        .execute(f.db())
        .await
        .unwrap();
    let info = f.post("user/getUserInfo", token, Value::Null, 200).await;
    assert_eq!(info["userName"], "expiry01");
    assert!(info["expireTime"].as_i64().unwrap() > Utc::now().timestamp_millis());
    sqlx::query("alter table hidden_json_store rename to json_store")
        .execute(f.db())
        .await
        .unwrap();

    let activation = json!({"password":"test-only", "inviteCode":"fixture"});
    f.post("user/activateInvite", token, activation.clone(), 500)
        .await;
    f.post("user/getUserInfo", token, Value::Null, 200).await;
    assert_eq!(
        f.post(
            "user/unbindDevice",
            token,
            json!({"password":"test-only"}),
            200
        )
        .await,
        true
    );
    f.post("user/getUserInfo", token, Value::Null, 401).await;

    sqlx::query("drop trigger reject_account_expiry on json_store")
        .execute(f.db())
        .await
        .unwrap();
    let login = f.login("expiry01", "test-only", "", 200).await;
    let token = session(&login);
    f.post(
        "database/jsondb/set",
        token,
        json!({"key":"account_expire_time", "value":i64::MAX}),
        200,
    )
    .await;
    let activated = f.post("user/activateInvite", token, activation, 200).await;
    assert_eq!(
        activated["expireTime"],
        i64::MAX.wrapping_add(30 * 86_400_000)
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn account_actions_persist_expiry_validate_inputs_and_revoke_sessions() {
    let f = Fixture::start().await;
    let health = f.call(Method::GET, "/health", "", "", "", 200).await;
    assert_eq!(
        health,
        json!({"ok":true,"service":"zhisuan-local-go","database":"postgresql"})
    );

    let credentials =
        json!({"userName":" account01 ", "username":"alias007", "password":"old secret"});
    let registered = f.post("user/register", "", credentials.clone(), 200).await;
    assert_eq!(registered["userName"], "account01");
    f.post("user/register", "", credentials, 409).await;
    f.login("account01", "wrong secret", "", 401).await;
    f.login("alias007", "old secret", "", 401).await;
    let first = f.login("account01", "old secret", "", 200).await;
    let token = session(&first);
    assert_eq!(token.len(), 43);
    assert!(first["taskConcurrency"].is_null());
    let info = f.post("user/getUserInfo", token, Value::Null, 200).await;
    assert_eq!(info, registered);
    let rules = f.post("user/unbindRule", token, json!({}), 200).await;
    assert_eq!(
        rules,
        json!({
            "deductHours": 2, "minIntervalMinutes": 30, "windowHours": 24, "maxCount": 3, "ruleVersion": 1,
        })
    );

    f.post(
        "user/activateInvite",
        token,
        json!({"password":"old secret","inviteCode":"   "}),
        400,
    )
    .await;
    f.post(
        "user/activateInvite",
        token,
        json!({"password":"bad secret","inviteCode":"invite"}),
        401,
    )
    .await;
    let activation = json!({"password":"old secret","inviteCode":"invite"});
    let (a, b) = tokio::join!(
        f.post("user/activateInvite", token, activation.clone(), 200),
        f.post("user/activateInvite", token, activation, 200),
    );
    let mut added = [
        a["expireTime"].as_i64().unwrap(),
        b["expireTime"].as_i64().unwrap(),
    ];
    added.sort_unstable();
    let base = registered["expireTime"].as_i64().unwrap();
    assert_eq!(added, [base + 30 * 86_400_000, base + 60 * 86_400_000]);

    f.post(
        "database/jsondb/set",
        token,
        json!({"key":"task_runtime_concurrency","value":{"workers": 3}}),
        200,
    )
    .await;
    let second = f.login("account01", "old secret", "", 200).await;
    assert_eq!(second["taskConcurrency"], json!({"workers": 3}));
    assert_ne!(session(&second), token);
    f.post(
        "user/changePassword",
        token,
        json!({"newPassword":"new secret"}),
        400,
    )
    .await;
    f.post(
        "user/changePassword",
        token,
        json!({"oldPassword":"wrong secret","newPassword":"new secret"}),
        401,
    )
    .await;
    f.post(
        "user/changePassword",
        token,
        json!({"oldPassword":"old secret","newPassword":"new secret"}),
        200,
    )
    .await;
    for revoked in [token, session(&second)] {
        f.post("user/getUserInfo", revoked, json!({}), 401).await;
    }
    f.login("account01", "old secret", "", 401).await;
    let third = f.login("account01", "new secret", "", 200).await;
    let current = session(&third);
    f.post(
        "user/unbindDevice",
        current,
        json!({"password":"wrong secret"}),
        401,
    )
    .await;
    assert_eq!(
        f.post(
            "user/unbindDevice",
            current,
            json!({"password":"new secret"}),
            200
        )
        .await,
        true
    );
    f.post("user/getUserInfo", current, json!({}), 401).await;
    let fourth = f.login("account01", "new secret", "", 200).await;
    assert_eq!(fourth["expireTime"], added[1] - 2 * 3_600_000);
    f.post(
        "user/unbindByCredentials",
        "",
        json!({"userName":"account01","password":"wrong secret"}),
        401,
    )
    .await;
    assert_eq!(
        f.post(
            "user/unbindByCredentials",
            "",
            json!({"userName":"account01","password":"new secret"}),
            200
        )
        .await,
        true
    );
    f.post("user/getUserInfo", session(&fourth), json!({}), 401)
        .await;

    let latest = f.login("account01", "new secret", "", 200).await;
    sqlx::query(
        "update local_sessions set expires_at=now()-interval '1 second' where token_hash=$1",
    )
    .bind(digest(session(&latest)))
    .execute(f.db())
    .await
    .unwrap();
    f.post("user/getUserInfo", session(&latest), json!({}), 401)
        .await;
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn profile_replacement_and_logout_stop_only_the_affected_session_and_preserve_receipts() {
    let f = Fixture::start().await;
    let hash = bcrypt::hash_with_result("example-pass", 4)
        .unwrap()
        .format_for_version(bcrypt::Version::TwoA);
    let user: i64 = sqlx::query_scalar(
        "insert into users(username,password_hash,salt) values ('taskuser',$1,'') returning id",
    )
    .bind(hash)
    .fetch_one(f.db())
    .await
    .unwrap();
    let profile = "f".repeat(64);
    let first = f.login("taskuser", "example-pass", &profile, 200).await;
    let other = f.login("taskuser", "example-pass", "", 200).await;
    let progress = json!({
        "activeMs": 5, "resumeAt":"2025-01-01T00:00:25Z", "restCloseBrowser": true,
        "fill":{"taskType":"lottery", "startedAt":"2025-01-01T00:00:00Z", "joined":2}
    });
    let task: i64 = sqlx::query_scalar(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,manual_session_hash,activity_id,active_activity_kind,progress,schedule_deadline)
         values($1,1,1,'joined',$2,'old-activity','redBag',$3,'2025-01-01T00:00:08Z') returning id",
    ).bind(user).bind(digest(session(&first))).bind(progress).fetch_one(f.db()).await.unwrap();
    sqlx::query(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,manual_session_hash)
         values($1,2,1,'waiting',$2)",
    )
    .bind(user)
    .bind(digest(session(&other)))
    .execute(f.db())
    .await
    .unwrap();
    sqlx::query(
        "insert into live_lottery_attempts(task_id,user_id,window_id,activity_id,task_type,status,web_rid,updated_at,joined_at)
         values($1,$2,1,'old-activity','redBag','joined','room',now(),now()),
               ($1,$2,1,'won-activity','redBag','won','room',now(),now())",
    ).bind(task).bind(user).execute(f.db()).await.unwrap();

    let (next, newer) = tokio::join!(
        f.login("taskuser", "example-pass", &profile, 200),
        f.login("taskuser", "example-pass", &profile, 200),
    );
    let active_hash: Vec<u8> = sqlx::query_scalar(
        "select token_hash from local_sessions where user_id=$1 and desktop_profile_id=$2",
    )
    .bind(user)
    .bind(profile)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert!(active_hash == digest(session(&next)) || active_hash == digest(session(&newer)));
    f.post("user/getUserInfo", session(&first), json!({}), 401)
        .await;
    let (status, progress, activity): (String, Value, Option<String>) =
        sqlx::query_as("select status,progress,activity_id from live_lottery_tasks where id=$1")
            .bind(task)
            .fetch_one(f.db())
            .await
            .unwrap();
    assert_eq!(status, "stopped");
    assert!(activity.is_none());
    assert!(progress.get("fill").is_none() && progress.get("restCloseBrowser").is_none());
    assert_eq!(progress["activeMs"], 8005);
    assert_eq!(
        progress["lastFill"]["current"],
        json!({"joined":2,"activeMs":8000})
    );
    let attempts: Vec<(String, String, bool)> = sqlx::query_as(
        "select activity_id,status,joined_at is not null from live_lottery_attempts where task_id=$1 order by activity_id",
    ).bind(task).fetch_all(f.db()).await.unwrap();
    assert_eq!(
        attempts,
        [
            ("old-activity".into(), "stopped".into(), true),
            ("won-activity".into(), "won".into(), true),
        ]
    );
    let state = || {
        sqlx::query_scalar::<_, String>(
            "select status from live_lottery_tasks where user_id=$1 and window_id=2",
        )
        .bind(user)
        .fetch_one(f.db())
    };
    assert_eq!(state().await.unwrap(), "waiting");
    f.post("user/logout", session(&other), Value::Null, 200)
        .await;
    f.post("user/getUserInfo", session(&other), json!({}), 401)
        .await;
    assert_eq!(state().await.unwrap(), "stopped");
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn concurrent_fresh_initialization_and_restart_preserve_versions_and_new_data() {
    let database = Database::create().await;
    let (first, second) = tokio::join!(
        zhisuan_api::migrate(&database.pool),
        zhisuan_api::migrate(&database.pool)
    );
    first.unwrap();
    second.unwrap();
    let mut f = Fixture {
        app: zhisuan_api::app(database.pool.clone()),
        database,
    };
    let pool = &f.database.pool;
    let migrations = || {
        sqlx::query_as::<_, (i64, chrono::DateTime<Utc>)>(
            "select version, applied_at from zhisuan_schema_migrations order by version",
        )
        .fetch_all(pool)
    };
    let original = migrations().await.unwrap();
    assert_eq!(
        original
            .iter()
            .map(|(version, _)| *version)
            .collect::<Vec<_>>(),
        [1, 2, 3, 4, 5]
    );
    let credentials = json!({"username":"fresh01","password":"fixture password"});
    let account = f.post("user/register", "", credentials, 200).await;
    let login = f.login("fresh01", "fixture password", "", 200).await;
    let token = session(&login);
    f.post(
        "diagnostics/set",
        token,
        json!({"value":{"kept":true}}),
        200,
    )
    .await;
    let schedule: i64 = sqlx::query_scalar(
        "insert into local_task_schedules(user_id,name,group_ids,template_id,start_minute,end_minute,enabled)
         values ($1,'Overnight',array['group'],1,1380,75,true) returning id",
    )
    .bind(account["userId"].as_i64().unwrap())
    .fetch_one(f.db())
    .await
    .unwrap();
    zhisuan_api::migrate(f.db()).await.unwrap();
    f.app = zhisuan_api::app(pool.clone());
    assert_eq!(migrations().await.unwrap(), original);
    assert_eq!(
        f.post("diagnostics/get", token, json!({}), 200).await,
        json!({"kept":true})
    );
    let persisted: (i16, i16, String) = sqlx::query_as(
        "select start_minute,end_minute,execution from local_task_schedules where id=$1",
    )
    .bind(schedule)
    .fetch_one(f.db())
    .await
    .unwrap();
    assert_eq!(persisted, (1380, 75, "live".into()));
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn successful_login_replaces_a_legacy_password_hash() {
    let f = Fixture::start().await;
    let hash = format!("{:x}", Sha256::digest(b"legacy-salt\0old pass"));
    sqlx::query(
        "insert into users(username,password_hash,salt) values ('legacy01',$1,'legacy-salt')",
    )
    .bind(hash)
    .execute(f.db())
    .await
    .unwrap();
    f.login("legacy01", "wrong pass", "", 401).await;
    f.login("legacy01", "old pass", "", 200).await;
    let (hash, salt): (String, String) =
        sqlx::query_as("select password_hash,salt from users where username='legacy01'")
            .fetch_one(f.db())
            .await
            .unwrap();
    assert!(salt.is_empty() && bcrypt::verify("old pass", &hash).unwrap());
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn retired_features_have_no_api_routes_or_new_simulator_table() {
    let f = Fixture::start().await;
    let (_, token) = f.seed_session("retired01", 'a').await;
    let obsolete: Option<String> = sqlx::query_scalar("select to_regclass('test_bag_tasks')::text")
        .fetch_one(f.db())
        .await
        .unwrap();
    assert!(obsolete.is_none());
    for route in [
        "browser/removeAccount",
        "browser/removeGroup",
        "browser/saveAccount",
        "browser/saveGroup",
        "database/jsondb/delete",
        "history/import",
        "history/importSQLite",
        "manager/listTestTaskSyncTargets",
        "manager/syncTestTaskTemplate",
        "manager/testTaskStatus",
        "notifications/sounds/set",
        "reports/runs",
        "reports/schedule/get",
        "reports/schedule/save",
        "taskSchedules/importLegacy",
        "templates/archive",
        "templates/import",
        "templates/inspectBagRound",
        "templates/previewBagPlan",
        "v2/live-room/match",
    ] {
        f.post(route, &token, json!({}), 404).await;
    }
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn diagnostics_and_json_store_validate_json_preserve_numbers_and_isolate_accounts() {
    let f = Fixture::start().await;
    let (_, a) = f.seed_session("config01", 'a').await;
    let (_, b) = f.seed_session("config02", 'b').await;
    assert_eq!(
        f.post("diagnostics/get", &a, json!({}), 200).await,
        json!({})
    );
    let config =
        json!({"onlineCountEnabled":false, "onlineCountConcurrency":25, "extra":{"kept":true}});
    f.post("diagnostics/set", &a, json!({"value":[]}), 400)
        .await;
    assert_eq!(
        f.post("diagnostics/set", &a, json!({"value":config}), 200)
            .await,
        config
    );
    assert_eq!(f.post("diagnostics/get", &a, json!({}), 200).await, config);
    assert_eq!(
        f.post("diagnostics/get", &b, json!({}), 200).await,
        json!({})
    );
    assert_eq!(
        f.post("v2/client-config", &a, json!({}), 200).await,
        json!({"onlineRefresh":{"enabled":false,"concurrency":20}})
    );
    assert_eq!(
        f.post("v2/client-config", &b, json!({}), 200).await,
        json!({"onlineRefresh":{"enabled":true,"concurrency":10}})
    );
    let archived = json!({
        "onlineCountEnabled":"false","onlineCountConcurrency":4.9,
        "archivedSetting":"x".repeat(512 * 1024),
    });
    f.post("diagnostics/set", &b, json!({"value":archived}), 200)
        .await;
    assert_eq!(
        f.post("v2/client-config", &b, json!({}), 200).await,
        json!({"onlineRefresh":{"enabled":true,"concurrency":4}})
    );
    assert_eq!(
        f.post("diagnostics/get", &b, json!({}), 200).await,
        archived
    );

    for body in ["[]", "null", "{} null", "true", "{\"value\":", ""] {
        f.call(Method::POST, "/api/diagnostics/get", &a, "", body, 400)
            .await;
    }
    f.post("missing", &a, Value::Null, 404).await;
    f.post("database/jsondb/get", &a, json!({"key":"bad\0key"}), 400)
        .await;
    f.post("database/jsondb/set", &a, json!({"key":"shared"}), 400)
        .await;
    f.post(
        "database/jsondb/set",
        &a,
        json!({"key": "x".repeat(257), "value":true}),
        400,
    )
    .await;
    let large: Value = serde_json::from_str("123456789012345678901234567890").unwrap();
    assert_eq!(
        f.post(
            "database/jsondb/set",
            &a,
            json!({"key":"shared","value":large}),
            200
        )
        .await,
        large
    );
    assert_eq!(
        f.post("database/jsondb/get", &a, json!({"key":"shared"}), 200)
            .await,
        large
    );
    assert!(
        f.post("database/jsondb/get", &b, json!({"key":"shared"}), 200)
            .await
            .is_null()
    );
    assert!(
        f.post(
            "database/jsondb/set",
            &a,
            json!({"key":"shared","value":null}),
            200
        )
        .await
        .is_null()
    );
    assert!(
        f.post("database/jsondb/get", &a, json!({"key":"shared"}), 200)
            .await
            .is_null()
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn collection_merges_missing_details_keeps_identity_and_checks_each_kind() {
    let f = Fixture::start().await;
    let (owner, a) = f.seed_session("rooms001", 'c').await;
    let (_, b) = f.seed_session("rooms002", 'd').await;
    let now = Utc::now().timestamp();
    let end = now + 180;
    let upload = "v2/addLiveRoom";
    let check = "v2/checkLiveRoom";
    let requested = |require_details| {
        json!({
            "lotteryWebRidList":["own","unknown","own"], "redBagWebRidList":["own","unknown"],
            "requireExecutionDetails": require_details
        })
    };
    let empty = f.post(check, &a, json!({}), 200).await;
    assert_eq!(
        empty,
        json!({"lotteryWebRidList":[], "redBagWebRidList":[]})
    );
    f.post(check, &a, json!({"lotteryWebRidList":[false]}), 400)
        .await;

    f.post(
        upload,
        &a,
        json!({
            "lotteryList":[
                {"lotteryId":"activity", "webRid":"own", "endTime":end,"joinTotal":3},
                {"lotteryId":"expired", "webRid":"old", "endTime":now+50}
            ],
            "redBagList":[{"redBagId":"activity", "webRid":"own", "endTime":end}]
        }),
        200,
    )
    .await;
    let missing = json!({"lotteryWebRidList":["unknown"],"redBagWebRidList":["unknown"]});
    let all = json!({"lotteryWebRidList":["own","unknown"],"redBagWebRidList":["own","unknown"]});
    assert_eq!(f.post(check, &a, requested(false), 200).await, missing);
    assert_eq!(f.post(check, &a, requested(true), 200).await, all);
    assert_eq!(f.post(check, &b, requested(false), 200).await, all);

    f.post(upload, &a, json!({
        "lotteryList":[{"lotteryId":"activity","webRid":"own","roomId":"internal1",
            "endTime":end,"type":8,"onlineTotal":"123","joinTotal":300,"prizeCount":8}],
        "redBagList":[{"redBagId":"activity","webRid":"own","roomId":"internal2",
            "endTime":end,"type":1,"redBagSubType":"heart_diamond","luckyCount":3,"average":2.5}]
    }), 200).await;
    assert_eq!(f.post(check, &a, requested(true), 200).await, missing);

    f.post(
        upload,
        &a,
        json!({
            "lotteryList":[{"lotteryId":"activity","webRid":"different","roomId":"other",
                "endTime":end,"type":3,"luckyCount":100}],
            "redBagList":[{"redBagId":"activity","webRid":"own","roomId":"internal2",
                "endTime":end,"type":2,"redBagSubType":"common_gift","prizeCount":5}]
        }),
        200,
    )
    .await;
    f.post(
        upload,
        &a,
        json!({
            "lotteryList":[{"lotteryId":"not-saved","webRid":"other","endTime":end},
                            {"lotteryId":"bad","webRid":"other","endTime":end,"luckyCount":-1}]
        }),
        400,
    )
    .await;
    type RoomFields = (
        String,
        String,
        Option<i64>,
        Option<i64>,
        Option<Value>,
        Option<Value>,
    );
    let rows: Vec<RoomFields> = sqlx::query_as(
        "select kind,web_rid,online_total,lucky_count,lottery_metrics,red_bag
         from collected_bag_rooms where user_id=$1 order by kind",
    )
    .bind(owner)
    .fetch_all(f.db())
    .await
    .unwrap();
    assert_eq!(
        rows,
        [
            (
                "lottery".into(),
                "own".into(),
                Some(123),
                None,
                Some(json!({"joinTotal":3,"prizeCount":8})),
                None
            ),
            (
                "redBag".into(),
                "own".into(),
                None,
                None,
                None,
                Some(json!({
                    "type":1,"redBagSubType":"heart_diamond","copiesCount":3,"averageDiamond":2.5,
                }))
            ),
        ]
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn room_check_preserves_missing_order_and_filters_active_rows_by_kind_and_owner() {
    let f = Fixture::start().await;
    let (owner, token) = f.seed_session("check001", 'e').await;
    let (other, _) = f.seed_session("check002", 'f').await;
    let now = Utc::now().timestamp();
    sqlx::query(
        "insert into collected_bag_rooms(user_id,kind,activity_id,web_rid,end_time,room_id,lottery_type,red_bag)
         values ($1,'lottery','first','ready',$3,'room1',8,null),
                ($1,'redBag','first','ready',$3,'room1',null,'{\"type\":1,\"redBagSubType\":\"heart_diamond\"}'),
                ($1,'redBag','later','ready',$3,null,null,null),
                ($1,'lottery','partial','partial',$3,'room2',null,null),
                ($1,'redBag','partial','partial',$3,'room2',null,'{\"type\":1}'),
                ($1,'lottery','only','kind',$3,'room3',8,null),
                ($1,'lottery','stale','stale',$4,'room4',8,null),
                ($1,'redBag','stale','stale',$4,'room4',null,'{\"type\":1,\"redBagSubType\":\"heart_diamond\"}'),
                ($2,'lottery','other','other',$3,'room5',8,null),
                ($2,'redBag','other','other',$3,'room5',null,'{\"type\":1,\"redBagSubType\":\"heart_diamond\"}')",
    )
    .bind(owner)
    .bind(other)
    .bind(now + 180)
    .bind(now)
    .execute(f.db())
    .await
    .unwrap();
    let check = "v2/checkLiveRoom";
    let request = |details| {
        json!({
            "lotteryWebRidList":["other","kind","partial","stale","ready","other","missing"],
            "redBagWebRidList":["missing","kind","other","ready","stale","partial","missing"],
            "requireExecutionDetails":details
        })
    };
    assert_eq!(
        f.post(check, &token, request(false), 200).await,
        json!({
            "lotteryWebRidList":["other","stale","missing"],
            "redBagWebRidList":["missing","kind","other","stale"]
        })
    );
    assert_eq!(
        f.post(check, &token, request(true), 200).await,
        json!({
            "lotteryWebRidList":["other","partial","stale","missing"],
            "redBagWebRidList":["missing","kind","other","stale","partial"]
        })
    );
    assert_eq!(
        f.post(
            check,
            &token,
            json!({"lotteryWebRidList":["ready"],"redBagWebRidList":["ready"],"requireExecutionDetails":true}),
            200,
        )
        .await,
        json!({"lotteryWebRidList":[],"redBagWebRidList":[]})
    );
    f.database.finish().await;
}

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn online_reports_update_all_active_kinds_atomically_and_never_touch_other_owners() {
    let f = Fixture::start().await;
    let (owner, a) = f.seed_session("online01", 'e').await;
    let (other, _) = f.seed_session("online02", 'f').await;
    let now = Utc::now().timestamp();
    sqlx::query(
        "insert into collected_bag_rooms(user_id,kind,activity_id,web_rid,end_time,online_total)
         values ($1,'lottery','one','room-a',$3,7),($1,'redBag','same','room-a',$3,7),
                ($1,'redBag','two','room-b',$3,7),($1,'redBag','expired','old',$4,7),
                ($2,'lottery','one','room-a',$3,10)",
    )
    .bind(owner)
    .bind(other)
    .bind(now + 180)
    .bind(now - 10)
    .execute(f.db())
    .await
    .unwrap();

    let targets = f
        .post("v2/live-room/online/targets", &a, json!({}), 200)
        .await;
    assert_eq!(targets, json!({"webRids":["room-a","room-b"]}));
    let report = "v2/live-room/online/report";
    f.post(
        report,
        &"9".repeat(43),
        json!({"items":[{"webRid":"room-a","onlineTotal":50}]}),
        401,
    )
    .await;
    f.post(report, &"9".repeat(43), json!({"items":[{}]}), 401)
        .await;
    let counts = || {
        sqlx::query_scalar::<_, i64>(
            "select online_total from collected_bag_rooms order by user_id,activity_id",
        )
        .fetch_all(f.db())
    };
    let invalid = json!({"items":[{"webRid":"room-a","onlineTotal":50},{"webRid":"room-b","onlineTotal":"not a count"}]});
    f.post(report, &a, invalid, 400).await;
    assert_eq!(counts().await.unwrap(), [7, 7, 7, 7, 10]);
    f.post(report, &a, json!({"items":[]}), 200).await;
    f.post(
        report,
        &a,
        json!({"items":[
            {"webRid":"room-a","onlineTotal":12},{"webRid":"room-a","onlineTotal":22},
            {"webRid":"room-b","onlineTotal":17},{"webRid":"old","onlineTotal":777},
        ]}),
        200,
    )
    .await;
    assert_eq!(counts().await.unwrap(), [7, 22, 22, 17, 10]);

    let row_versions = || {
        sqlx::query_scalar::<_, String>(
            "select xmin::text from collected_bag_rooms order by user_id,activity_id",
        )
        .fetch_all(f.db())
    };
    let before = row_versions().await.unwrap();
    f.post(
        report,
        &a,
        json!({"items":[{"webRid":"room-a","onlineTotal":22}]}),
        200,
    )
    .await;
    assert_eq!(row_versions().await.unwrap(), before);

    sqlx::query("alter table collected_bag_rooms add check (online_total <> 999)")
        .execute(f.db())
        .await
        .unwrap();
    f.post(
        report,
        &a,
        json!({"items":[
            {"webRid":"room-a","onlineTotal":42},{"webRid":"room-b","onlineTotal":999},
        ]}),
        500,
    )
    .await;
    assert_eq!(counts().await.unwrap(), [7, 22, 22, 17, 10]);
    let payload = |count| {
        json!({"items":[
            {"webRid":"room-a","onlineTotal":count},{"webRid":"room-b","onlineTotal":count},
        ]})
    };
    tokio::join!(
        f.post(report, &a, payload(100), 200),
        f.post(report, &a, payload(101), 200)
    );
    let result = counts().await.unwrap();
    assert!(result == [7, 100, 100, 100, 10] || result == [7, 101, 101, 101, 10]);
    f.database.finish().await;
}

#[path = "postgres/browser.rs"]
mod browser;

#[tokio::test]
#[ignore = "requires an isolated PostgreSQL instance"]
async fn pool_recovers_when_postgres_terminates_an_idle_connection() {
    let url = env::var("ZHISUAN_TEST_DATABASE_URL").unwrap();
    let pool = zhisuan_api::connect(&url).await.unwrap();
    let mut connection = pool.acquire().await.unwrap();
    let pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *connection)
        .await
        .unwrap();
    connection.return_to_pool().await;
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&url)
        .await
        .unwrap();
    assert!(
        sqlx::query_scalar::<_, bool>("select pg_terminate_backend($1)")
            .bind(pid)
            .fetch_one(&admin)
            .await
            .unwrap()
    );
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let replacement: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_ne!(replacement, pid);
    admin.close().await;
    pool.close().await;
}

#[path = "postgres/templates.rs"]
mod templates;

#[path = "postgres/notifications.rs"]
mod notifications;

#[path = "postgres/history.rs"]
mod history;

#[path = "postgres/schedules.rs"]
mod schedules;

#[path = "postgres/live_runs.rs"]
mod live_runs;

#[path = "postgres/task_creation.rs"]
mod task_creation;

#[path = "postgres/schedule_workers.rs"]
mod schedule_workers;

#[path = "postgres/observations.rs"]
mod observations;

#[path = "postgres/room_assignment.rs"]
mod room_assignment;

#[path = "postgres/task_updates.rs"]
mod task_updates;
