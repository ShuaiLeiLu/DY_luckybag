use serde_json::{Value, json};

use crate::account::Session;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

pub(crate) async fn diagnostics_get(app: &App, session: &Session) -> ApiResult {
    let value = sqlx::query_scalar("select value from diagnostics where username=$1")
        .bind(&session.username)
        .fetch_optional(&app.db)
        .await?
        .unwrap_or_else(|| json!({}));
    Ok(Reply::data(value))
}

pub(crate) async fn diagnostics_set(app: &App, session: &Session, mut input: Fields) -> ApiResult {
    let value = input
        .remove("value")
        .filter(Value::is_object)
        .ok_or_else(|| ApiError::bad_request("诊断设置必须是 JSON 对象"))?;
    sqlx::query(
        "insert into diagnostics(username,value) values($1,$2)
         on conflict(username) do update set value=excluded.value,updated_at=now()",
    )
    .bind(&session.username)
    .bind(&value)
    .execute(&app.db)
    .await?;
    Ok(Reply::data(value))
}

fn store_key(input: &Fields) -> Result<&str, ApiError> {
    input
        .get("key")
        .and_then(Value::as_str)
        .filter(|key| !key.is_empty() && key.len() <= 256 && !key.contains('\0'))
        .ok_or_else(|| ApiError::bad_request("无效的存储键"))
}

pub(crate) async fn json_get(app: &App, session: &Session, input: Fields) -> ApiResult {
    let value =
        sqlx::query_scalar("select value from json_store where username=$1 and store_key=$2")
            .bind(&session.username)
            .bind(store_key(&input)?)
            .fetch_optional(&app.db)
            .await?;
    Ok(Reply::data(value.unwrap_or(Value::Null)))
}

pub(crate) async fn json_set(app: &App, session: &Session, mut input: Fields) -> ApiResult {
    let key = store_key(&input)?.to_owned();
    let value = input
        .remove("value")
        .ok_or_else(|| ApiError::bad_request("缺少存储值"))?;
    sqlx::query(
        "insert into json_store(username,store_key,value) values($1,$2,$3)
         on conflict(username,store_key) do update set value=excluded.value,updated_at=now()",
    )
    .bind(&session.username)
    .bind(key)
    .bind(&value)
    .execute(&app.db)
    .await?;
    Ok(Reply::data(value))
}
