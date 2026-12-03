use std::time::Duration;

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};

use super::mutation::Plan;
use super::{DISPATCH_SECONDS, HEARTBEAT_SECONDS};
use crate::{BEIJING, feishu, notifications};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub(super) struct NoticePlan {
    #[serde(deserialize_with = "null_default")]
    pub(super) name: String,
    #[serde(deserialize_with = "null_default")]
    pub(super) template: String,
    #[serde(deserialize_with = "empty_groups")]
    pub(super) groups: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub(super) start_minute: i16,
    #[serde(deserialize_with = "null_default")]
    pub(super) end_minute: i16,
    #[serde(deserialize_with = "null_default")]
    pub(super) window_count: i64,
    #[serde(deserialize_with = "null_default")]
    pub(super) unavailable: i64,
}

fn null_default<'de, T: Deserialize<'de> + Default, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

fn empty_groups<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    Ok(null_default::<Vec<Option<String>>, _>(deserializer)?
        .into_iter()
        .map(Option::unwrap_or_default)
        .collect())
}

impl NoticePlan {
    pub(super) fn read(stored: Option<Value>) -> Result<Option<Self>, sqlx::Error> {
        match stored.unwrap_or_default() {
            Value::Null => Ok(None),
            value @ Value::Object(_) => serde_json::from_value(value)
                .map(Some)
                .map_err(|error| sqlx::Error::Decode(Box::new(error))),
            _ => Err(sqlx::Error::Decode(
                "schedule notice plan must be a JSON object".into(),
            )),
        }
    }

    pub(super) fn new(plan: &Plan, template: &str) -> Self {
        Self {
            name: plan.name.clone(),
            template: if template.is_empty() {
                "-".into()
            } else {
                template.into()
            },
            groups: Vec::new(),
            start_minute: plan.start,
            end_minute: plan.end,
            window_count: 0,
            unavailable: 0,
        }
    }

    fn header(&self, title: &str, started: DateTime<Utc>) -> String {
        let groups = self.groups.join("、");
        let groups = if groups.is_empty() {
            "-".into()
        } else {
            feishu::literal(&groups)
        };
        format!(
            "{title}\n任务：{}\n模板：{}\n分组：{}\n计划时段：{:02}:{:02}-{:02}:{:02}\n启动时间：{}",
            feishu::literal(&self.name),
            feishu::literal(&self.template),
            groups,
            self.start_minute / 60,
            self.start_minute % 60,
            self.end_minute / 60,
            self.end_minute % 60,
            started
                .with_timezone(&BEIJING)
                .format("%Y/%-m/%-d %H:%M:%S")
        )
    }

    fn start_message(&self, at: DateTime<Utc>, reason: &str) -> String {
        let header = self.header("定时任务启动通知", at);
        if reason.is_empty() {
            format!(
                "{header}\n启动结果：桌面已接收\n已派发窗口：{}\n未派发窗口：{}",
                self.window_count, self.unavailable
            )
        } else {
            format!(
                "{header}\n启动结果：启动失败\n已派发窗口：0\n失败原因：{}",
                feishu::literal(reason)
            )
        }
    }
}

pub(super) async fn queue_started(
    db: &mut PgConnection,
    owner: i64,
    run: i64,
    plan: &NoticePlan,
    now: DateTime<Utc>,
    reason: &str,
) -> Result<(), sqlx::Error> {
    queue(
        db,
        owner,
        run,
        "start",
        &plan.start_message(now, reason),
        "",
    )
    .await
}

async fn queue(
    db: &mut PgConnection,
    owner: i64,
    run: i64,
    phase: &str,
    message: &str,
    statistics: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into local_schedule_feishu_notices(user_id,run_id,phase,message,statistics,cleanup_session_hash,cleanup_deadline)
         select $1,$2,$3,$4,$5,r.live_session_hash,r.live_seen_at+($7::double precision*interval '1 second')
         from users u left join json_store s on s.username=u.username and s.store_key=$6
         left join local_task_schedule_runs r on r.id=$2 and $3='end' and r.live_wait_for_worker_stop
         where u.id=$1 and (
             r.live_seen_at>now()-($7::double precision*interval '1 second')
             or (s.value->>'feishuWebhook'<>'' and jsonb_typeof(s.value->'feishuWebhook')='string'
                 and (case when $3='start' then
                        case when jsonb_typeof(s.value->'notifyOnScheduleStart')='boolean'
                          then s.value->'notifyOnScheduleStart' else s.value->'enabled' end = 'true'::jsonb
                      else case when jsonb_typeof(s.value->'notifyOnScheduleEnd')='boolean'
                          then s.value->'notifyOnScheduleEnd' else s.value->'enabled' end = 'true'::jsonb
                           or s.value->'notifyOnScheduleEndStatistics'='true'::jsonb end))
         ) on conflict(run_id,phase) do nothing",
    ).bind(owner).bind(run).bind(phase).bind(message).bind(statistics).bind(notifications::STORE_KEY)
      .bind(HEARTBEAT_SECONDS as f64).execute(db).await?;
    Ok(())
}

pub(super) async fn queue_finished(
    db: &mut PgConnection,
    owner: i64,
    run: i64,
    state: &str,
    reason: &str,
    finished: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    type NoticeRow = (Option<Value>, Option<DateTime<Utc>>, Option<DateTime<Utc>>);
    let (plan,started,dispatch)=sqlx::query_as::<_,NoticeRow>(
        "select live_notify_plan,live_started_at,live_dispatch_until from local_task_schedule_runs where id=$1",
    ).bind(run).fetch_one(&mut *db).await?;
    let Some(plan) = NoticePlan::read(plan)? else {
        return Ok(());
    };
    let Some(started) = started else {
        let expected =
            dispatch.map_or(finished, |time| time - TimeDelta::seconds(DISPATCH_SECONDS));
        return queue_started(db, owner, run, &plan, expected, reason).await;
    };
    let status = if state == "interrupted" {
        "已中断"
    } else {
        "已结束"
    };
    let message = format!(
        "{}\n结束状态：{status}\n结束原因：{}\n结束时间：{}\n运行时长：{} 分钟",
        plan.header("定时任务结束通知", started),
        feishu::literal(reason),
        finished
            .with_timezone(&BEIJING)
            .format("%Y/%-m/%-d %H:%M:%S"),
        (finished - started).num_minutes().max(0)
    );
    let statistics = statistics(db, run).await?;
    queue(db, owner, run, "end", &message, &statistics).await
}

async fn statistics(db: &mut PgConnection, run: i64) -> Result<String, sqlx::Error> {
    let (windows,lottery,lottery_wins,red,red_wins,earned,spent,net)=sqlx::query_as::<_,(i64,i64,i64,i64,i64,String,String,String)>(
        "with totals as (
            select count(distinct l.window_id) as windows,count(*) filter (where a.task_type='lottery') as lottery_joins,
              count(*) filter (where a.task_type='lottery' and a.status='won') as lottery_wins,
              count(*) filter (where a.task_type='redBag') as red_joins,
              count(*) filter (where a.task_type='redBag' and a.status='won') as red_wins,
              coalesce(sum(case a.prize_kind when 'diamond' then a.prize_quantity::numeric
                      when 'gift' then a.prize_quantity::numeric*a.gift_unit_diamond end) filter (where a.status='won'),0) as earned,
              coalesce(sum(a.confirmed_diamond_cost),0) as spent
            from live_lottery_tasks l left join live_lottery_attempts a on a.task_id=l.id and a.user_id=l.user_id and a.joined_at is not null
            where l.schedule_run_id=$1
        ) select windows,lottery_joins,lottery_wins,red_joins,red_wins,earned::text,spent::text,(earned-spent)::text from totals",
    ).bind(run).fetch_one(db).await?;
    if windows == 0 {
        return Ok("本次任务统计：暂无可用数据".into());
    }
    let rate = |wins, joined: i64| 100.0 * wins as f64 / joined.max(1) as f64;
    Ok(format!(
        "===本次定时任务统计===\n统计窗口：{windows} 个\n福袋：参与 {lottery} 次，中奖 {lottery_wins} 次（{:.2}%）\n红包：参与 {red} 次，中奖 {red_wins} 次（{:.2}%）\n总参与：{} 次\n总中奖：{} 次\n获得：{earned} 钻\n消耗：{spent} 钻\n净收益：{net} 钻",
        rate(lottery_wins, lottery),
        rate(red_wins, red),
        lottery + red,
        lottery_wins + red_wins
    ))
}

type Claimed = (i64, String, String, String, String);

async fn claim(pool: &PgPool) -> Result<Option<Claimed>, sqlx::Error> {
    // A timeout after a webhook accepted the request must not resend the same notice.
    sqlx::query_as(
        "with next as (
             select id from local_schedule_feishu_notices where cleanup_deadline is null or cleanup_deadline<=now()
             order by id limit 1 for update skip locked
         ), claimed as (
             delete from local_schedule_feishu_notices n using next where n.id=next.id
             returning n.user_id,n.run_id,n.phase,n.message,n.statistics
         ) select c.run_id,u.username,c.phase,c.message,c.statistics
           from claimed c join users u on u.id=c.user_id",
    ).fetch_optional(pool).await
}

async fn delivery_settings(
    pool: &PgPool,
    username: &str,
    phase: &str,
) -> Result<Option<(Value, bool)>, sqlx::Error> {
    let setting = if phase == "start" {
        "notifyOnScheduleStart"
    } else {
        "notifyOnScheduleEnd"
    };
    sqlx::query_as(
        "select value->'feishuWebhook',
                value->'notifyOnScheduleEndStatistics' is not distinct from 'true'::jsonb
         from json_store where username=$1 and store_key=$2 and jsonb_typeof(value->'feishuWebhook')='string'
          and (case when jsonb_typeof(value->$3::text)='boolean' then value->$3::text else value->'enabled' end='true'::jsonb
               or ($4='end' and value->'notifyOnScheduleEndStatistics'='true'::jsonb))",
    )
    .bind(username)
    .bind(notifications::STORE_KEY)
    .bind(setting)
    .bind(phase)
    .fetch_optional(pool)
    .await
}

pub(crate) async fn deliver(pool: PgPool) {
    let period = Duration::from_secs(1);
    let mut timer = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        timer.tick().await;
        match tokio::time::timeout(Duration::from_secs(6), deliver_one(&pool)).await {
            Ok(Ok(())) => (),
            Ok(Err(_)) => tracing::warn!("schedule notice delivery: database operation failed"),
            Err(_) => tracing::warn!("schedule notice delivery timed out"),
        }
    }
}

async fn deliver_one(pool: &PgPool) -> Result<(), sqlx::Error> {
    let Some((run, username, phase, mut message, statistics)) = claim(pool).await? else {
        return Ok(());
    };
    let Some((hook, include_statistics)) = delivery_settings(pool, &username, &phase).await? else {
        return Ok(());
    };
    if let Some(address) = notifications::webhook(&hook).filter(|address| !address.is_empty()) {
        if !statistics.is_empty() && include_statistics {
            message.push('\n');
            message.push_str(&statistics);
        }
        if !feishu::post(address, &message).await {
            tracing::warn!(run,%phase,"Feishu schedule notice did not receive a successful receipt");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sqlx::postgres::PgPoolOptions;

    #[tokio::test]
    #[ignore = "requires an isolated PostgreSQL instance"]
    async fn delivery_claims_once_before_reading_current_settings() {
        let db = PgPoolOptions::new()
            .max_connections(1)
            .connect(&std::env::var("ZHISUAN_TEST_DATABASE_URL").unwrap())
            .await
            .unwrap();
        sqlx::raw_sql(
            "create temp table users(id bigint primary key,username text);
             create temp table json_store(username text,store_key text,value jsonb);
             create temp table local_schedule_feishu_notices(
               id bigint primary key,user_id bigint,run_id bigint,phase text,
               message text,statistics text,cleanup_deadline timestamptz);
             insert into users values (1,'owner'),(2,'other');
             insert into local_schedule_feishu_notices values
               (1,1,10,'end','parked','stats',now()+interval '1 hour'),
               (2,1,11,'start','ready','',null),
               (3,1,12,'end','ended','stats',null);",
        )
        .execute(&db)
        .await
        .unwrap();
        let hook = json!("https://open.feishu.cn/open-apis/bot/v2/hook/SYNTHETIC");
        let initial = json!({
            "enabled": true,
            "notifyOnScheduleEnd": false,
            "notifyOnScheduleEndStatistics": true,
            "feishuWebhook": hook,
            "unrelated": "x".repeat(512 * 1024),
        });
        sqlx::query("insert into json_store values ('owner',$1,$2),('other',$1,$2)")
            .bind(notifications::STORE_KEY)
            .bind(initial)
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(
            delivery_settings(&db, "owner", "start").await.unwrap(),
            Some((hook.clone(), true)),
        );
        let (run, owner, phase, message, stats) = claim(&db).await.unwrap().unwrap();
        assert_eq!((run, message.as_str(), stats.as_str()), (11, "ready", ""));
        let update_start = |setting: Value| {
            sqlx::query(
                "update json_store set value=jsonb_set(value,'{notifyOnScheduleStart}',$1)
                 where username='owner'",
            )
            .bind(setting)
            .execute(&db)
        };
        update_start(json!(false)).await.unwrap();
        assert_eq!(delivery_settings(&db, &owner, &phase).await.unwrap(), None);
        update_start(json!("false")).await.unwrap();
        assert_eq!(
            delivery_settings(&db, &owner, &phase).await.unwrap(),
            Some((hook.clone(), true)),
        );
        let (run, owner, phase, message, stats) = claim(&db).await.unwrap().unwrap();
        assert_eq!(
            (run, message.as_str(), stats.as_str()),
            (12, "ended", "stats")
        );
        assert_eq!(
            delivery_settings(&db, &owner, &phase).await.unwrap(),
            Some((hook.clone(), true)),
        );
        sqlx::query(
            "update json_store set value=jsonb_set(value,'{notifyOnScheduleEndStatistics}','false')
             where username='owner'",
        )
        .execute(&db)
        .await
        .unwrap();
        assert_eq!(delivery_settings(&db, &owner, &phase).await.unwrap(), None);
        assert_eq!(
            delivery_settings(&db, "other", &phase).await.unwrap(),
            Some((hook, true)),
        );
        assert_eq!(claim(&db).await.unwrap(), None);
        sqlx::query("update local_schedule_feishu_notices set cleanup_deadline=null")
            .execute(&db)
            .await
            .unwrap();
        assert_eq!(claim(&db).await.unwrap().unwrap().0, 10);
        assert_eq!(claim(&db).await.unwrap(), None);
    }
}
