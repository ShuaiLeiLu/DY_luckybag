use std::collections::{HashMap, HashSet, hash_map::Entry};

use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{PgConnection, types::Json};

use crate::account::Session;
use crate::bag_round::Round;
use crate::browser::{distinct_ids, lock_owner, positive_id};
use crate::numbers::js_number;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields, room_criteria, templates};

const BAD_SELECTION: &str = "请选择有效的账号窗口和任务模板";
const WINDOW_GONE: &str = "账号窗口不存在，整批任务未启动";

#[derive(Clone, Copy)]
struct Account {
    window_id: i64,
    template_id: Option<i64>,
}

pub(crate) struct Template {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) config: Value,
}

impl Template {
    pub(crate) fn read((id, name, config): (i64, String, Value)) -> Self {
        let config = templates::legacy_template(config, name == "原有配置");
        Self { id, name, config }
    }

    pub(crate) fn kind(&self) -> Option<&'static str> {
        room_criteria::kind(&self.config)
    }

    pub(crate) fn validate(&self, kind: &str, continuous: bool) -> Result<(), &'static str> {
        room_criteria::valid_template(&self.config, kind, continuous)
    }
}

pub(crate) async fn read_template(
    db: &mut PgConnection,
    username: &str,
    id: i64,
    reference: &str,
) -> Result<Option<Template>, sqlx::Error> {
    Ok(sqlx::query_as(
        "select t.id,t.name,t.payload from task_templates t
         where t.username=$1 and (t.id=$2 or ($2=0 and ($3='' or t.template_ref=$3 or exists (
             select 1 from task_template_aliases a where a.username=t.username and a.template_id=t.id and a.reference=$3
         ))))
         order by case when $2=0 and $3='' then t.updated_at end desc,
                  case when $2=0 and $3='' then t.id end desc,t.id limit 1",
    ).bind(username).bind(id).bind(reference).fetch_optional(db).await?.map(Template::read))
}

fn rest_reference(configuration: &Value) -> Option<&str> {
    if !configuration["cycleCount"].is_object()
        || js_number(&configuration["cycleRestType"]["value"]) != Some(3.0)
    {
        return None;
    }
    let raw = &configuration["cycleRestTaskTemplateId"]["value"];
    match raw {
        Value::String(text) if !text.is_empty() => Some(text),
        Value::Number(number) => Some(number.as_str()),
        _ => None,
    }
}

async fn rest_templates<'a>(
    db: &mut PgConnection,
    username: &str,
    references: impl Iterator<Item = &'a str>,
) -> Result<HashMap<String, Template>, sqlx::Error> {
    let references: Vec<_> = references.collect::<HashSet<_>>().into_iter().collect();
    if references.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<i64> = references
        .iter()
        .map(|reference| {
            reference
                .parse()
                .ok()
                .filter(|&id| id > 0)
                .unwrap_or_default()
        })
        .collect();
    let rows = sqlx::query_as::<_, (String, i64, String, Value)>(
        "select requested.reference, t.id, t.name, t.payload
         from unnest($2::text[], $3::bigint[]) as requested(reference, id)
         cross join lateral (
             select candidate.id from (
                 select a.template_id as id from task_template_aliases a
                 where a.username=$1 and a.reference=requested.reference
                 union all
                 select existing.id from task_templates existing
                 where existing.username=$1 and existing.template_ref=requested.reference
                 union all
                 select existing.id from task_templates existing
                 where existing.username=$1 and existing.id=requested.id
             ) candidate order by (candidate.id=requested.id),candidate.id limit 1
         ) matched join task_templates t on t.id=matched.id",
    )
    .bind(username)
    .bind(references)
    .bind(ids)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(reference, id, name, payload)| {
            let template = Template::read((id, name, payload));
            template
                .kind()
                .filter(|kind| template.validate(kind, true).is_ok())?;
            Some((reference, template))
        })
        .collect())
}

pub(crate) async fn rest_template(
    db: &mut PgConnection,
    username: &str,
    configuration: &Value,
) -> Result<Option<Template>, sqlx::Error> {
    let Some(reference) = rest_reference(configuration) else {
        return Ok(None);
    };
    Ok(rest_templates(db, username, std::iter::once(reference))
        .await?
        .remove(reference))
}

pub(crate) struct Window {
    pub(crate) id: i64,
    pub(crate) name: String,
    pub(crate) template: Option<i64>,
}

pub(crate) async fn windows(
    db: &mut PgConnection,
    owner: i64,
    wanted: &[i64],
) -> Result<HashMap<i64, Window>, sqlx::Error> {
    Ok(sqlx::query_as::<_, (i64,String,Option<i64>)>(
        "select id,name,task_template_id from browser_windows where user_id=$1 and id=any($2) order by id for key share",
    ).bind(owner).bind(wanted).fetch_all(db).await?.into_iter()
        .map(|(id,name,template)| (id,Window{id,name,template})).collect())
}

fn accounts(input: &Fields) -> Option<Vec<Account>> {
    let list = input.get("accounts")?.as_array()?;
    if list.is_empty() {
        return None;
    }
    let mut seen = HashSet::with_capacity(list.len());
    list.iter()
        .map(|row| {
            let window_id = positive_id(&row["windowId"])?;
            if !seen.insert(window_id) {
                return None;
            }
            let template_id = if row["templateId"].is_null() {
                None
            } else {
                Some(positive_id(&row["templateId"])?)
            };
            Some(Account {
                window_id,
                template_id,
            })
        })
        .collect()
}

fn fallback_accounts(input: &Fields, bound: bool) -> Option<Vec<Account>> {
    let windows = distinct_ids(input.get("windowIds")?)?;
    let template_id = if bound {
        None
    } else {
        Some(positive_id(input.get("templateId")?)?)
    };
    Some(
        windows
            .into_iter()
            .map(|window_id| Account {
                window_id,
                template_id,
            })
            .collect(),
    )
}

struct Target<'a> {
    window: &'a Window,
    template: &'a Template,
    kind: &'static str,
}

async fn templates_for_accounts(
    db: &mut PgConnection,
    username: &str,
    selected: &[Account],
    windows: &HashMap<i64, Window>,
    bound: bool,
    kind: &str,
    continuous: bool,
) -> Result<HashMap<i64, Template>, ApiError> {
    let keys: Vec<Option<i64>> = if bound {
        selected
            .iter()
            .map(|account| {
                windows
                    .get(&account.window_id)
                    .map(|window| account.template_id.or(window.template).unwrap_or_default())
            })
            .collect()
    } else {
        vec![Some(selected[0].template_id.unwrap_or_default())]
    };
    let missing = || {
        ApiError::new(
            StatusCode::NOT_FOUND,
            if bound {
                "账号窗口的任务模板不存在"
            } else {
                "任务模板不存在"
            },
        )
    };
    let unique: HashSet<_> = keys.iter().flatten().copied().collect();
    let ids: Vec<_> = unique.iter().copied().filter(|&id| id != 0).collect();
    let fallback = bound && unique.contains(&0);
    let mut rows: HashMap<_, _> = if !ids.is_empty() || fallback {
        sqlx::query_as::<_, (i64, i64, String, Value)>(
            "select id,id,name,payload from task_templates where username=$1 and id=any($2)
             union all
             select 0,latest.id,latest.name,latest.payload from (
                 select id,name,payload from task_templates where username=$1 and $3
                 order by updated_at desc,id desc limit 1
             ) latest",
        )
        .bind(username)
        .bind(&ids)
        .bind(fallback)
        .fetch_all(&mut *db)
        .await?
        .into_iter()
        .map(|(key, id, name, payload)| (key, (id, name, payload)))
        .collect()
    } else {
        HashMap::new()
    };
    let mut templates = HashMap::with_capacity(rows.len());
    for key in keys {
        let key = key.ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, WINDOW_GONE))?;
        let Entry::Vacant(slot) = templates.entry(key) else {
            continue;
        };
        let template = Template::read(rows.remove(&key).ok_or_else(missing)?);
        if bound && !template.config.is_object() {
            return Err(ApiError::bad_request("账号窗口的任务模板无效"));
        }
        template
            .validate(
                if bound {
                    template.kind().unwrap_or("")
                } else {
                    kind
                },
                continuous,
            )
            .map_err(ApiError::bad_request)?;
        slot.insert(template);
    }
    Ok(templates)
}

fn targets<'a>(
    selected: &[Account],
    windows: &'a HashMap<i64, Window>,
    templates: &'a HashMap<i64, Template>,
    bound: bool,
) -> Vec<Target<'a>> {
    selected
        .iter()
        .map(|account| {
            let window = &windows[&account.window_id];
            let key = if bound {
                account.template_id.or(window.template).unwrap_or_default()
            } else {
                selected[0].template_id.unwrap_or_default()
            };
            let template = &templates[&key];
            Target {
                window,
                template,
                kind: template.kind().expect("validated task type"),
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(crate) struct ScheduleRun {
    pub(crate) id: i64,
    pub(crate) deadline: DateTime<Utc>,
}

#[derive(Serialize)]
struct Snapshot<'a> {
    position: usize,
    window_id: i64,
    template_id: i64,
    task_type: &'a str,
    config: Option<&'a Value>,
    progress: Option<&'a Value>,
    rest_template: Option<&'a Value>,
}

async fn insert(
    db: &mut PgConnection,
    owner: i64,
    username: &str,
    targets: &[Target<'_>],
    options: StartOptions<'_>,
) -> Result<Vec<Value>, ApiError> {
    let StartOptions {
        continuous,
        now,
        schedule,
        session_hash,
    } = options;
    let mut progress = HashMap::new();
    let mut rests = HashMap::new();
    if continuous {
        rests = rest_templates(
            db,
            username,
            targets
                .iter()
                .filter_map(|target| rest_reference(&target.template.config)),
        )
        .await?
        .into_iter()
        .map(|(reference, rest)| {
            (
                reference,
                json!({"id":rest.id,"name":rest.name,"config":rest.config}),
            )
        })
        .collect();
        for target in targets {
            if progress.contains_key(&target.template.id) {
                continue;
            }
            let mut initial = json!({"joined":0,"wins":0,"rounds":0,"roundJoined":0,"roundWins":0,
                "consecutiveLoss":0,"activeMs":0,"roundStarted":now});
            if target.kind == "lottery"
                && crate::bag_round::Plan::read(&target.template.config).scope == "all"
            {
                initial["bagRound"] = json!(Round::seeded().map_err(|_| ApiError::unavailable())?);
            }
            progress.insert(target.template.id, initial);
        }
    }
    let rows: Vec<_> = targets
        .iter()
        .enumerate()
        .map(|(position, target)| Snapshot {
            position,
            window_id: target.window.id,
            template_id: target.template.id,
            task_type: target.kind,
            config: continuous.then_some(&target.template.config),
            progress: progress.get(&target.template.id),
            rest_template: rest_reference(&target.template.config)
                .and_then(|reference| rests.get(reference)),
        })
        .collect();
    let ids:HashMap<i64,i64> = sqlx::query_as::<_,(i64,i64)>(
        "insert into live_lottery_tasks(user_id,window_id,template_id,status,config,progress,task_type,
            schedule_run_id,schedule_deadline,rest_template,manual_session_hash,updated_at)
         select $1,s.window_id,s.template_id,'waiting',s.config,s.progress,s.task_type,$3,$4,s.rest_template,$5,$6
         from jsonb_to_recordset($2::jsonb) as s(position int,window_id bigint,template_id bigint,
             config jsonb,progress jsonb,task_type text,rest_template jsonb) order by s.position
         returning window_id,id",
    ).bind(owner).bind(Json(&rows)).bind(schedule.map(|run|run.id)).bind(schedule.map(|run|run.deadline))
      .bind(session_hash).bind(now).fetch_all(&mut *db).await?.into_iter().collect();
    let batch = (targets.len() > 1).then(|| ids[&targets[0].window.id]);
    if let Some(batch) = batch {
        let ids: Vec<_> = ids.values().copied().collect();
        sqlx::query("update live_lottery_tasks set batch_id=$2 where id=any($1)")
            .bind(ids)
            .bind(batch)
            .execute(&mut *db)
            .await?;
    }
    Ok(targets.iter().map(|target| {
        let mut task=json!({"id":ids[&target.window.id],"windowId":target.window.id,
            "templateId":target.template.id,"status":"waiting","joined":false,"taskType":target.kind,
            "lotteryParticipationCount":0,"winningCount":0,"totalDiamonds":0,"spendDiamond":0,
            "redBagParticipationCount":0,"redBagWinningCount":0,"redBagTotalDiamonds":0,"redBagSpendDiamond":0
        });
        if let Some(batch)=batch {task["batchId"]=json!(batch);}
        if !target.window.name.is_empty() {task["windowName"]=json!(target.window.name);}
        if let Some(state)=progress.get(&target.template.id) {task["progress"]=state.clone();}
        if let Some(rest)=rest_reference(&target.template.config).and_then(|reference| rests.get(reference)) {task["restTaskType"]=rest["config"]["taskType"]["value"].clone();}
        if let Some(run)=schedule {task["scheduleDeadline"]=json!(run.deadline);}
        task
    }).collect())
}

struct StartOptions<'a> {
    continuous: bool,
    now: DateTime<Utc>,
    schedule: Option<ScheduleRun>,
    session_hash: Option<&'a [u8]>,
}

pub(crate) async fn insert_scheduled(
    db: &mut PgConnection,
    owner: i64,
    username: &str,
    windows: &[Window],
    template: &Template,
    now: DateTime<Utc>,
    run: ScheduleRun,
) -> Result<(), ApiError> {
    let kind = template
        .kind()
        .ok_or_else(|| ApiError::bad_request("定时任务只支持福袋或红包模板"))?;
    let targets: Vec<_> = windows
        .iter()
        .map(|window| Target {
            window,
            template,
            kind,
        })
        .collect();
    insert(
        db,
        owner,
        username,
        &targets,
        StartOptions {
            continuous: true,
            now,
            schedule: Some(run),
            session_hash: None,
        },
    )
    .await?;
    Ok(())
}

pub(crate) fn mode(input: &Fields) -> Result<&'static str, ApiError> {
    match input.get("mode").and_then(Value::as_str) {
        Some("liveLottery") => Ok("lottery"),
        Some("liveRedBag") => Ok("redBag"),
        _ => Err(ApiError::bad_request("请指定有效的直播任务模式")),
    }
}

pub(crate) async fn start(app: &App, session: &Session, input: Fields, batch: bool) -> ApiResult {
    let (chosen, kind, bound, continuous) = if batch {
        let bound = input.get("windowTemplates").and_then(Value::as_bool) == Some(true);
        let chosen = accounts(&input)
            .or_else(|| fallback_accounts(&input, bound))
            .filter(|accounts| bound || (accounts.len() >= 2 && accounts[0].template_id.is_some()))
            .ok_or_else(|| {
                ApiError::bad_request("请选择有效的账号窗口和任务模板，窗口编号不能重复")
            })?;
        let kind = match input
            .get("taskType")
            .filter(|value| !value.is_null())
            .map(Value::as_str)
        {
            None | Some(Some("lottery")) => "lottery",
            Some(Some("redBag")) => "redBag",
            _ => return Err(ApiError::bad_request("直播任务类型无效")),
        };
        (chosen, kind, bound, true)
    } else {
        let kind = mode(&input)?;
        let bad = || ApiError::bad_request("请选择账号窗口和任务模板");
        let window_id = input
            .get("windowId")
            .and_then(positive_id)
            .ok_or_else(bad)?;
        let template_id = input
            .get("templateId")
            .and_then(positive_id)
            .ok_or_else(bad)?;
        let continuous =
            kind == "redBag" || input.get("continuous").and_then(Value::as_bool) == Some(true);
        (
            vec![Account {
                window_id,
                template_id: Some(template_id),
            }],
            kind,
            false,
            continuous,
        )
    };
    let mut tx = app.db.begin().await?;
    lock_owner(&mut tx, session.id).await?;
    if sqlx::query_scalar::<_,i64>(
        "select user_id from local_sessions where token_hash=$1 and user_id=$2 and expires_at>now() for key share",
    ).bind(session.token_hash.as_slice()).bind(session.id).fetch_optional(&mut *tx).await?.is_none() {
        return Err(ApiError::new(StatusCode::UNAUTHORIZED,"本地登录会话已失效"));
    }
    if sqlx::query_scalar::<_,bool>(
        "select exists(select 1 from live_lottery_tasks where user_id=$1 and status in ('waiting','prepared','joined'))",
    ).bind(session.id).fetch_one(&mut *tx).await? {
        return Err(ApiError::new(StatusCode::CONFLICT,"已有直播活动任务，请先处理当前任务"));
    }
    let ids: Vec<_> = chosen.iter().map(|account| account.window_id).collect();
    let windows = windows(&mut tx, session.id, &ids).await?;
    let templates = templates_for_accounts(
        &mut tx,
        &session.username,
        &chosen,
        &windows,
        bound,
        kind,
        continuous,
    )
    .await?;
    if windows.len() != chosen.len() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, WINDOW_GONE));
    }
    let tasks = insert(
        &mut tx,
        session.id,
        &session.username,
        &targets(&chosen, &windows, &templates, bound),
        StartOptions {
            continuous,
            now: Utc::now(),
            schedule: None,
            session_hash: Some(&session.token_hash),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Reply::data(if batch {
        crate::live_runs::response(tasks)
    } else {
        tasks.into_iter().next().expect("one selected account")
    }))
}

pub(crate) async fn collection_scope(app: &App, session: &Session, input: Fields) -> ApiResult {
    let kind = input
        .get("taskType")
        .and_then(Value::as_str)
        .filter(|kind| matches!(*kind, "bound" | "lottery" | "redBag"))
        .ok_or_else(|| ApiError::bad_request(BAD_SELECTION))?;
    let bound = kind == "bound";
    let chosen = accounts(&input)
        .or_else(|| fallback_accounts(&input, bound))
        .ok_or_else(|| ApiError::bad_request(BAD_SELECTION))?;
    let ids: Vec<_> = chosen.iter().map(|account| account.window_id).collect();
    let mut tx = app.db.begin().await?;
    let windows = windows(&mut tx, session.id, &ids).await?;
    if !bound && windows.len() != chosen.len() {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "所选任务窗口已变更，请刷新账号分组。",
        ));
    }
    let templates = templates_for_accounts(
        &mut tx,
        &session.username,
        &chosen,
        &windows,
        bound,
        kind,
        true,
    )
    .await?;
    let mut kinds = HashSet::new();
    kinds.extend(
        templates
            .values()
            .map(|template| template.kind().expect("validated task type")),
    );
    let rests = rest_templates(
        &mut tx,
        &session.username,
        templates
            .values()
            .filter_map(|template| rest_reference(&template.config)),
    )
    .await?;
    kinds.extend(
        rests
            .values()
            .map(|rest| rest.kind().expect("validated rest template")),
    );
    tx.commit().await?;
    let scope = if kinds.len() == 1 {
        kinds.into_iter().next().expect("one type")
    } else {
        "all"
    };
    Ok(Reply::data(json!({"scope":scope})))
}
