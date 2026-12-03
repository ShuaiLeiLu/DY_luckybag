mod dispatch;
mod lifecycle;
mod mutation;
mod notices;

pub(crate) use dispatch::{claim, confirm_started};
pub(crate) use lifecycle::{monitor, tick};
pub(crate) use mutation::{Action, change};
pub(crate) use notices::deliver;

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgConnection;

use crate::account::Session;
use crate::reply::{ApiResult, Reply};
use crate::{App, BEIJING};

pub(crate) async fn list(app: &App, session: &Session) -> ApiResult {
    let mut db = app.db.acquire().await?;
    let now = Utc::now();
    let schedules = sqlx::query_scalar::<_, Value>(
        "select jsonb_strip_nulls(jsonb_build_object(
             'id',s.id,'name',s.name,'groupIds',s.group_ids,
             'browserGroupIds',nullif(s.browser_group_ids,'{}'::bigint[]),
             'browserGroupNames',case when cardinality(s.browser_group_ids)>0 then
                 array(select coalesce(g.name,'分组 #'||selected.id||' 不可用')
                       from unnest(s.browser_group_ids) with ordinality as selected(id,position)
                       left join browser_groups g on g.user_id=s.user_id and g.id=selected.id order by selected.position)
                 end,
             'templateId',coalesce(t.id,s.template_id),'templateName',coalesce(t.name,''),
             'startTime',lpad((s.start_minute/60)::text,2,'0')||':'||lpad((s.start_minute%60)::text,2,'0'),
             'endTime',lpad((s.end_minute/60)::text,2,'0')||':'||lpad((s.end_minute%60)::text,2,'0'),
             'enabled',s.enabled,'revision',s.revision,'execution',s.execution,
             'state',case when run.live_cleanup_until>$4 then 'stopping'
                 else coalesce(run.state,case when s.enabled then 'waiting' else 'disabled' end) end,
             'message',coalesce(run.message,''),'taskIds','[]'::jsonb,'taskGroups','[]'::jsonb,
             'legacyRun',case when run.legacy_id is not null then true end,
             'liveWindowCount',nullif((select count(*) from live_lottery_tasks l where l.schedule_run_id=run.id),0)
         ))
         from local_task_schedules s
         left join lateral (
             select choice.id,choice.name from (
                 select id,name from task_templates where username=$2 and id=s.template_id
                 union all
                 select id,name from task_templates
                 where s.template_id=0 and s.template_ref<>'' and username=$2 and template_ref=s.template_ref
                 union all
                 select aliased.id,aliased.name from task_template_aliases a
                 join task_templates aliased on aliased.username=a.username and aliased.id=a.template_id
                 where s.template_id=0 and s.template_ref<>'' and a.username=$2 and a.reference=s.template_ref
             ) choice order by choice.id limit 1
         ) t on true
         left join lateral (
             select id,state,message,legacy_id,live_cleanup_until from local_task_schedule_runs
             where schedule_id=s.id and run_day=$3 and not superseded
             order by (legacy_id is null and state<>'skipped') desc,(legacy_id is null),
                      legacy_created_at desc nulls last,id desc
             limit 1
         ) run on true
         where s.user_id=$1 order by s.id",
    )
    .bind(session.id)
    .bind(&session.username)
    .bind(day(now))
    .bind(now)
    .fetch_all(&mut *db)
    .await?;
    Ok(Reply::data(Value::Array(schedules)))
}

const HEARTBEAT_SECONDS: i64 = 30;
const DISPATCH_SECONDS: i64 = 25;

fn day(at: DateTime<Utc>) -> chrono::NaiveDate {
    at.with_timezone(&BEIJING).date_naive()
}

async fn lock(db: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("select pg_advisory_xact_lock(2026012901)")
        .execute(db)
        .await?;
    Ok(())
}
