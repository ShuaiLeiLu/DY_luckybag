mod normalize;
pub(crate) use normalize::legacy_template;

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::types::Json;

use crate::account::Session;
use crate::browser::{lock_owner, positive_id};
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

const BUILTINS: &str = include_str!("../data/builtin_task_templates.json");
const COLUMNS: &str = "id,template_ref,name,payload,revision,created_at,updated_at";

type TemplateRow = (
    i64,
    String,
    String,
    Value,
    i32,
    DateTime<Utc>,
    DateTime<Utc>,
);
type TemplateRowWithAliases = (
    i64,
    String,
    String,
    Value,
    i32,
    DateTime<Utc>,
    DateTime<Utc>,
    Vec<String>,
);

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Template {
    id: i64,
    reference: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<String>,
    name: String,
    payload: Value,
    revision: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<TemplateRow> for Template {
    fn from(row: TemplateRow) -> Self {
        let (id, reference, name, payload, revision, created_at, updated_at) = row;
        let payload = normalize::legacy_template(payload, name == "原有配置");
        Self {
            id,
            reference,
            aliases: Vec::new(),
            name,
            payload,
            revision,
            created_at,
            updated_at,
        }
    }
}

async fn read_templates(
    app: &App,
    username: &str,
) -> Result<Vec<TemplateRowWithAliases>, ApiError> {
    Ok(sqlx::query_as(&format!(
        "select {COLUMNS}, array(select a.reference from task_template_aliases a
             where a.username=t.username and a.template_id=t.id order by a.reference)
         from task_templates t where username=$1 order by updated_at desc,id desc"
    ))
    .bind(username)
    .fetch_all(&app.db)
    .await?)
}

pub(crate) async fn list(app: &App, session: &Session) -> ApiResult {
    let mut rows = read_templates(app, &session.username).await?;
    if rows.is_empty() {
        let mut tx = app.db.begin().await?;
        lock_owner(&mut tx, session.id).await?;
        sqlx::query(
            "insert into task_templates(username,name,payload)
             select $1,entry->>'name',($2::text::jsonb->'shared')||(entry->'fields')
             from jsonb_array_elements($2::text::jsonb->'presets') with ordinality as preset(entry,position)
             where not exists(select 1 from task_templates where username=$1)
             order by position desc",
        ).bind(&session.username).bind(BUILTINS).execute(&mut *tx).await?;
        tx.commit().await?;
        rows = read_templates(app, &session.username).await?;
    }
    let templates: Vec<Template> = rows
        .into_iter()
        .map(
            |(id, reference, name, payload, revision, created, updated, aliases)| {
                let mut template =
                    Template::from((id, reference, name, payload, revision, created, updated));
                template.aliases = aliases;
                template
            },
        )
        .collect();
    Ok(Reply::data(json!(templates)))
}

fn template_name(value: Option<&Value>) -> Result<&str, ApiError> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| {
            !name.is_empty() && name.chars().take(121).count() <= 120 && !name.contains('\0')
        })
        .ok_or_else(|| ApiError::bad_request("请输入 1–120 字的模板名称"))
}

fn template_id(fields: &Fields) -> Result<i64, ApiError> {
    fields
        .get("id")
        .and_then(positive_id)
        .ok_or_else(|| ApiError::bad_request("无效的模板编号"))
}

fn not_found() -> ApiError {
    ApiError::new(StatusCode::NOT_FOUND, "模板不存在")
}

pub(crate) async fn save(app: &App, session: &Session, mut fields: Fields) -> ApiResult {
    let payload = fields
        .remove("payload")
        .filter(|payload| !payload.is_null())
        .unwrap_or_else(|| json!({}));
    let name = template_name(fields.get("name"))?;
    // Inserting an initial template must not race the first built-in list operation.
    if fields.get("id").is_none_or(Value::is_null) {
        let mut tx = app.db.begin().await?;
        lock_owner(&mut tx, session.id).await?;
        let row: TemplateRow = sqlx::query_as(&format!(
            "insert into task_templates(username,name,payload) values($1,$2,$3) returning {COLUMNS}"
        ))
        .bind(&session.username)
        .bind(name)
        .bind(payload)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        return Ok(Reply::data(json!(Template::from(row))));
    }
    let id = template_id(&fields)?;
    let revision = fields
        .get("revision")
        .filter(|value| !value.is_null())
        .map(|value| {
            positive_id(value)
                .and_then(|value| i32::try_from(value).ok())
                .ok_or_else(|| ApiError::bad_request("无效的模板版本"))
        })
        .transpose()?;
    let changed: Option<TemplateRow> = sqlx::query_as(&format!(
        "update task_templates set name=$1,payload=$2,revision=revision+1,updated_at=now()
         where id=$3 and username=$4 and ($5::integer is null or revision=$5) returning {COLUMNS}"
    ))
    .bind(name)
    .bind(payload)
    .bind(id)
    .bind(&session.username)
    .bind(revision)
    .fetch_optional(&app.db)
    .await?;
    if let Some(row) = changed {
        return Ok(Reply::data(json!(Template::from(row))));
    }
    if revision.is_some()
        && sqlx::query_scalar::<_, bool>(
            "select exists(select 1 from task_templates where id=$1 and username=$2)",
        )
        .bind(id)
        .bind(&session.username)
        .fetch_one(&app.db)
        .await?
    {
        return Err(ApiError::new(
            StatusCode::CONFLICT,
            "模板已在其他窗口修改，请刷新后重试",
        ));
    }
    Err(not_found())
}

pub(crate) async fn delete(app: &App, session: &Session, fields: Fields) -> ApiResult {
    let id = template_id(&fields)?;
    let mut tx = app.db.begin().await?;
    lock_owner(&mut tx, session.id).await?;
    let (exists, fallback) = sqlx::query_as::<_, (bool, Option<i64>)>(
        "select exists(select 1 from task_templates where username=$1 and id=$2),
          (select id from task_templates where username=$1 and id<>$2 order by updated_at desc,id desc limit 1)",
    ).bind(&session.username).bind(id).fetch_one(&mut *tx).await?;
    if !exists {
        return Err(not_found());
    }
    let fallback =
        fallback.ok_or_else(|| ApiError::new(StatusCode::CONFLICT, "至少需要保留一个任务模板"))?;
    sqlx::query(
        "update browser_windows set task_template_id=$3 where user_id=$1 and task_template_id=$2",
    )
    .bind(session.id)
    .bind(id)
    .bind(fallback)
    .execute(&mut *tx)
    .await?;
    sqlx::query("delete from task_templates where id=$1 and username=$2")
        .bind(id)
        .bind(&session.username)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Reply::data(Value::Null))
}

pub(crate) async fn duplicate(app: &App, session: &Session, fields: Fields) -> ApiResult {
    let id = template_id(&fields)?;
    let name = fields
        .get("name")
        .filter(|value| !value.is_null())
        .map(|value| template_name(Some(value)))
        .transpose()?;
    let mut tx = app.db.begin().await?;
    let (source_name, payload): (String, Value) = sqlx::query_as(
        "select name,payload from task_templates where id=$1 and username=$2 for share",
    )
    .bind(id)
    .bind(&session.username)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(not_found)?;
    let payload = normalize::legacy_template(payload, source_name == "原有配置");
    let name = name.map(str::to_owned).unwrap_or_else(|| {
        let mut shortened: String = source_name.chars().take(117).collect();
        shortened.push_str("-副本");
        shortened
    });
    let created: TemplateRow = sqlx::query_as(&format!(
        "insert into task_templates(username,name,payload) values($1,$2,$3) returning {COLUMNS}"
    ))
    .bind(&session.username)
    .bind(name)
    .bind(Json(payload))
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Reply::data(json!(Template::from(created))))
}
