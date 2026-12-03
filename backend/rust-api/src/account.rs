use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::Utc;
use serde::de::{IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Acquire, PgConnection, PgPool};
use subtle::ConstantTimeEq;

use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields, task_stop};

const EXPIRY_KEY: &str = "account_expire_time";
const CONCURRENCY_KEY: &str = "task_runtime_concurrency";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const WRONG_PASSWORD: &str = "用户名或密码错误";

pub(crate) struct Session {
    pub(crate) id: i64,
    pub(crate) username: String,
    pub(crate) token_hash: [u8; 32],
}

#[derive(Default)]
pub(crate) struct Credentials {
    username: String,
    username_alias: String,
    password: String,
    invite_code: String,
}

impl<'de> Deserialize<'de> for Credentials {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct CredentialFields;

        impl<'de> Visitor<'de> for CredentialFields {
            type Value = Credentials;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a credentials object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Credentials, A::Error> {
                let mut credentials = Credentials::default();
                while let Some(key) = fields.next_key::<String>()? {
                    let destination = match key.as_str() {
                        "username" => &mut credentials.username_alias,
                        _ => {
                            // Go JSON matches exact tags first, then uses Unicode case folding.
                            let folded = key.contains('ſ').then(|| key.replace('ſ', "s"));
                            let key = folded.as_deref().unwrap_or(&key);
                            if key.eq_ignore_ascii_case("userName") {
                                &mut credentials.username
                            } else if key.eq_ignore_ascii_case("password") {
                                &mut credentials.password
                            } else if key.eq_ignore_ascii_case("inviteCode") {
                                &mut credentials.invite_code
                            } else {
                                fields.next_value::<IgnoredAny>()?;
                                continue;
                            }
                        }
                    };
                    if let Some(value) = fields.next_value::<Option<String>>()? {
                        *destination = value;
                    }
                }
                Ok(credentials)
            }
        }

        deserializer.deserialize_map(CredentialFields)
    }
}

impl Credentials {
    fn parse(
        input: Option<Self>,
        minimum_password: usize,
        message: &'static str,
    ) -> Result<Self, ApiError> {
        let invalid = || ApiError::bad_request(message);
        let input = input.ok_or_else(invalid)?;
        let username = if input.username.is_empty() {
            &input.username_alias
        } else {
            &input.username
        };
        let username = username.trim();
        if !(6..=20).contains(&username.len())
            || !username.bytes().all(|byte| byte.is_ascii_alphanumeric())
            || !(minimum_password..=72).contains(&input.password.len())
        {
            return Err(invalid());
        }
        Ok(Self {
            username: username.to_owned(),
            ..input
        })
    }
}

struct StoredPassword {
    id: i64,
    hash: String,
    salt: String,
}

fn token_digest(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .split_once(' ')?;
    (scheme.eq_ignore_ascii_case("bearer") && token.len() == 43).then_some(token)
}

pub(crate) async fn authenticate(db: &PgPool, headers: &HeaderMap) -> Result<Session, ApiError> {
    let token_hash = session_digest(headers)?;
    let (id, username) = authenticate_digest(db, &token_hash).await?;
    Ok(Session {
        id,
        username,
        token_hash,
    })
}

pub(crate) fn session_required() -> ApiError {
    unauthorized("请先登录本地账号")
}

pub(crate) fn session_digest(headers: &HeaderMap) -> Result<[u8; 32], ApiError> {
    Ok(token_digest(bearer(headers).ok_or_else(session_required)?))
}

pub(crate) async fn authenticate_digest(
    db: &PgPool,
    token_hash: &[u8],
) -> Result<(i64, String), ApiError> {
    let (id, username) = sqlx::query_as::<_, (i64, String)>(
        "select u.id,u.username from local_sessions s join users u on u.id=s.user_id
         where s.token_hash=$1 and s.expires_at>now()",
    )
    .bind(token_hash)
    .fetch_optional(db)
    .await?
    .ok_or_else(session_required)?;
    Ok((id, username))
}

fn unauthorized(message: &'static str) -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, message)
}

fn default_expiry() -> i64 {
    Utc::now().timestamp_millis() + 365 * DAY_MS
}

fn expiry_value(value: Option<Value>) -> i64 {
    value
        .and_then(|value| value.as_i64())
        .filter(|&value| value > 0)
        .unwrap_or_else(default_expiry)
}

const READ_EXPIRY: &str = "select value from json_store where username=$1 and store_key=$2";
const WRITE_EXPIRY: &str =
    "insert into json_store(username,store_key,value) values($1,$2,$3::jsonb)
     on conflict(username,store_key) do update set value=excluded.value,updated_at=now()";

async fn read_expiry(db: &mut PgConnection, username: &str) -> Result<i64, ApiError> {
    Ok(expiry_value(
        sqlx::query_scalar(READ_EXPIRY)
            .bind(username)
            .bind(EXPIRY_KEY)
            .fetch_optional(db)
            .await?,
    ))
}

async fn write_expiry(
    db: &mut PgConnection,
    username: &str,
    expires_at: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(WRITE_EXPIRY)
        .bind(username)
        .bind(EXPIRY_KEY)
        .bind(sqlx::types::Json(expires_at))
        .execute(db)
        .await?;
    Ok(())
}

fn account_data(id: i64, username: &str, expiry: i64) -> Value {
    json!({ "userId": id, "userName": username, "expireTime": expiry })
}

async fn password_work<T: Send + 'static>(
    app: &App,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    let permit = app
        .password_workers
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| ApiError::unavailable())?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        work()
    })
    .await
    .map_err(|_| ApiError::unavailable())
}

async fn hash_password(app: &App, password: String) -> Result<String, ApiError> {
    password_work(app, move || bcrypt::hash(password, bcrypt::DEFAULT_COST))
        .await?
        .map_err(|_| ApiError::unavailable())
}

fn password_matches(password: &str, hash: &str, salt: &str) -> bool {
    if salt.is_empty() {
        return bcrypt::verify(password, hash).unwrap_or(false);
    }
    let mut digest = Sha256::new();
    digest.update(salt.as_bytes());
    digest.update([0]);
    digest.update(password.as_bytes());
    let hexadecimal = format!("{:x}", digest.finalize());
    bool::from(hexadecimal.as_bytes().ct_eq(hash.as_bytes()))
}

async fn verify(
    app: &App,
    username: &str,
    password: String,
    message: &'static str,
) -> Result<StoredPassword, ApiError> {
    let (id, hash, salt) = sqlx::query_as::<_, (i64, String, String)>(
        "select id,password_hash,salt from users where username=$1",
    )
    .bind(username)
    .fetch_optional(&app.db)
    .await?
    .ok_or_else(|| unauthorized(message))?;
    let stored = StoredPassword { id, hash, salt };
    let (stored, matches) = password_work(app, move || {
        let matches = password_matches(&password, &stored.hash, &stored.salt);
        (stored, matches)
    })
    .await?;
    matches
        .then_some(stored)
        .ok_or_else(|| unauthorized(message))
}

async fn lock_password(
    db: &mut PgConnection,
    stored: &StoredPassword,
    session: Option<&Session>,
) -> Result<bool, ApiError> {
    let current = sqlx::query_as::<_, (String, String)>(
        "select password_hash,salt from users where id=$1 for no key update",
    )
    .bind(stored.id)
    .fetch_optional(&mut *db)
    .await?;

    if let Some(session) = session
        && !sqlx::query_scalar::<_, bool>(
            "select exists(select 1 from local_sessions where user_id=$1 and token_hash=$2 and expires_at>now())",
        )
        .bind(session.id)
        .bind(session.token_hash.as_slice())
        .fetch_one(db)
        .await?
    {
        return Err(unauthorized("请先登录本地账号"));
    }
    Ok(current.is_some_and(|(hash, salt)| hash == stored.hash && salt == stored.salt))
}

async fn revoke_all(db: &mut PgConnection, id: i64) -> Result<(), ApiError> {
    sqlx::query("delete from local_sessions where user_id=$1")
        .bind(id)
        .execute(&mut *db)
        .await?;
    task_stop::stop_members(db, id, None).await?;
    Ok(())
}

pub(crate) async fn register(app: &App, input: Option<Credentials>) -> ApiResult {
    let input = Credentials::parse(
        input,
        6,
        "用户名须为 6–20 位字母或数字，密码须为 6–20 个字符",
    )?;
    if input.invite_code.trim().len() > 64 {
        return Err(ApiError::bad_request("邀请码格式不正确"));
    }
    let hash = hash_password(app, input.password).await?;
    let mut connection = app.db.acquire().await?;
    let id = sqlx::query_scalar::<_, i64>(
        "insert into users(username,password_hash,salt) values($1,$2,'')
         on conflict(username) do nothing returning id",
    )
    .bind(&input.username)
    .bind(hash)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "用户名已存在"))?;
    let expiry = default_expiry();
    let _ = write_expiry(&mut connection, &input.username, expiry).await;
    Ok(Reply::ok(
        "注册成功，请登录",
        account_data(id, &input.username, expiry),
    ))
}

fn desktop_profile(profile: Option<&HeaderValue>) -> Result<&str, ApiError> {
    match profile.map(HeaderValue::to_str).transpose() {
        Ok(None | Some("")) => Ok(""),
        Ok(Some(profile))
            if profile.len() == 64
                && profile
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)) =>
        {
            Ok(profile)
        }
        _ => Err(ApiError::bad_request("无效的桌面资料标识")),
    }
}

pub(crate) async fn login(
    app: &App,
    input: Option<Credentials>,
    profile: Option<HeaderValue>,
) -> ApiResult {
    let input = Credentials::parse(input, 1, "无效的账号或密码")?;
    let profile = desktop_profile(profile.as_ref())?;
    // Password work runs outside the transaction. Retry if a concurrent login upgraded the hash.
    for _ in 0..2 {
        let stored = verify(app, &input.username, input.password.clone(), WRONG_PASSWORD).await?;
        let upgraded = if stored.salt.is_empty() {
            None
        } else {
            Some(hash_password(app, input.password.clone()).await?)
        };
        let mut entropy = [0_u8; 32];
        getrandom::fill(&mut entropy).map_err(|_| ApiError::unavailable())?;
        let token = URL_SAFE_NO_PAD.encode(entropy);
        let digest = token_digest(&token);
        let mut tx = app.db.begin().await?;
        if !lock_password(&mut tx, &stored, None).await? {
            tx.rollback().await?;
            continue;
        }
        if let Some(upgraded) = upgraded {
            update_password(&mut tx, stored.id, upgraded).await?;
        }
        if !profile.is_empty()
            && let Some(previous) = sqlx::query_scalar::<_, Vec<u8>>(
                "delete from local_sessions where user_id=$1 and desktop_profile_id=$2 returning token_hash",
            )
            .bind(stored.id)
            .bind(profile)
            .fetch_optional(&mut *tx)
            .await?
        {
            task_stop::stop_members(&mut tx, stored.id, Some(&previous)).await?;
        }

        sqlx::query(
            "insert into local_sessions(token_hash,user_id,expires_at,desktop_profile_id)
             values($1,$2,now()+interval '12 hours',nullif($3,''))",
        )
        .bind(digest.as_slice())
        .bind(stored.id)
        .bind(profile)
        .execute(&mut *tx)
        .await?;

        let (expiry, concurrency) = sqlx::query_as::<_, (Option<Value>, Option<Value>)>(
            "select
                (select value from json_store where username=$1 and store_key=$2),
                (select value from json_store where username=$1 and store_key=$3)",
        )
        .bind(&input.username)
        .bind(EXPIRY_KEY)
        .bind(CONCURRENCY_KEY)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        let mut data = account_data(stored.id, &input.username, expiry_value(expiry));
        data["session"] = json!(token);
        data["taskConcurrency"] = concurrency.unwrap_or(Value::Null);
        return Ok(Reply::ok("登录成功", data));
    }
    Err(unauthorized(WRONG_PASSWORD))
}

pub(crate) async fn info(app: &App, session: &Session) -> ApiResult {
    let expiry = sqlx::query_scalar(READ_EXPIRY)
        .bind(&session.username)
        .bind(EXPIRY_KEY)
        .fetch_optional(&app.db)
        .await
        .unwrap_or_default();
    Ok(Reply::data(account_data(
        session.id,
        &session.username,
        expiry_value(expiry),
    )))
}

async fn update_password(db: &mut PgConnection, id: i64, hash: String) -> Result<(), ApiError> {
    sqlx::query("update users set password_hash=$1,salt='' where id=$2")
        .bind(hash)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

pub(crate) async fn change_password(app: &App, session: &Session, mut input: Fields) -> ApiResult {
    let old = take_string(&mut input, "oldPassword");
    let new = take_string(&mut input, "newPassword");
    if !(1..=72).contains(&old.len()) || !(6..=72).contains(&new.len()) {
        return Err(ApiError::bad_request(
            "旧密码不能为空，新密码须为 6–20 个字符",
        ));
    }
    let message = "旧密码错误";
    let stored = verify(app, &session.username, old, message).await?;
    let hash = hash_password(app, new).await?;
    let mut tx = app.db.begin().await?;
    if !lock_password(&mut tx, &stored, Some(session)).await? {
        return Err(unauthorized(message));
    }
    update_password(&mut tx, session.id, hash).await?;
    revoke_all(&mut tx, session.id).await?;
    tx.commit().await?;
    Ok(Reply::ok("密码修改成功，请使用新密码重新登录", Value::Null))
}

pub(crate) async fn logout(app: &App, session: &Session) -> ApiResult {
    let mut tx = app.db.begin().await?;
    sqlx::query("select id from users where id=$1 for no key update")
        .bind(session.id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("delete from local_sessions where token_hash=$1 and user_id=$2")
        .bind(session.token_hash.as_slice())
        .bind(session.id)
        .execute(&mut *tx)
        .await?;
    task_stop::stop_members(&mut tx, session.id, Some(&session.token_hash)).await?;
    tx.commit().await?;
    Ok(Reply::data(Value::Null))
}

pub(crate) async fn unbind_by_credentials(app: &App, input: Option<Credentials>) -> ApiResult {
    let input = Credentials::parse(input, 6, "用户名或密码格式不正确")?;
    let stored = verify(app, &input.username, input.password, WRONG_PASSWORD).await?;
    let mut tx = app.db.begin().await?;
    if !lock_password(&mut tx, &stored, None).await? {
        return Err(unauthorized(WRONG_PASSWORD));
    }
    revoke_all(&mut tx, stored.id).await?;
    tx.commit().await?;
    Ok(Reply::ok("账号重置成功，请重新登录", Value::Bool(true)))
}

pub(crate) fn unbind_rule() -> ApiResult {
    Ok(Reply::data(json!({
        "deductHours": 2, "minIntervalMinutes": 30, "windowHours": 24, "maxCount": 3, "ruleVersion": 1,
    })))
}

pub(crate) async fn activate_invite(app: &App, session: &Session, mut input: Fields) -> ApiResult {
    let password = take_string(&mut input, "password");
    let invite_code = take_string(&mut input, "inviteCode");
    if !(6..=72).contains(&password.len()) || !(1..=128).contains(&invite_code.trim().len()) {
        return Err(ApiError::bad_request("请输入当前账号密码与有效的邀请码"));
    }
    let message = "当前账号密码错误";
    let stored = verify(app, &session.username, password, message).await?;
    let mut tx = app.db.begin().await?;
    if !lock_password(&mut tx, &stored, Some(session)).await? {
        return Err(unauthorized(message));
    }
    let base = read_expiry(&mut tx, &session.username)
        .await?
        .max(Utc::now().timestamp_millis());
    let expiry = base.wrapping_add(30 * DAY_MS);
    write_expiry(&mut tx, &session.username, expiry).await?;
    tx.commit().await?;
    Ok(Reply::ok(
        "邀请码激活成功",
        account_data(session.id, &session.username, expiry),
    ))
}

pub(crate) async fn unbind_device(app: &App, session: &Session, mut input: Fields) -> ApiResult {
    let password = take_string(&mut input, "password");
    if !(6..=72).contains(&password.len()) {
        return Err(ApiError::bad_request("请输入当前账号密码"));
    }
    let message = "登录密码错误";
    let stored = verify(app, &session.username, password, message).await?;
    let mut tx = app.db.begin().await?;
    if !lock_password(&mut tx, &stored, Some(session)).await? {
        return Err(unauthorized(message));
    }
    // An expiry write failure must not leave the sessions and tasks active.
    let mut expiry_update = tx.begin().await?;
    let updated = async {
        let expiry = read_expiry(&mut expiry_update, &session.username).await?;
        let expiry = (expiry - 2 * 60 * 60 * 1000).max(Utc::now().timestamp_millis());
        write_expiry(&mut expiry_update, &session.username, expiry).await?;
        Ok::<_, ApiError>(())
    }
    .await;
    if updated.is_ok() {
        expiry_update.commit().await?;
    } else {
        expiry_update.rollback().await?;
    }
    revoke_all(&mut tx, session.id).await?;
    tx.commit().await?;
    Ok(Reply::ok("设备解绑成功", Value::Bool(true)))
}

fn take_string(input: &mut Fields, key: &str) -> String {
    if let Some(Value::String(value)) = input.remove(key) {
        value
    } else {
        String::new()
    }
}
