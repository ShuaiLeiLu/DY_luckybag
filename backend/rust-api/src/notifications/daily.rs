use std::time::Duration;

use chrono::{DateTime, NaiveDate, TimeDelta, Utc};
use num_bigint_dig::{BigInt, Sign};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};

use super::{STORE_KEY, arm_daily, next_daily_slot, webhook};
use crate::{BEIJING, feishu};

macro_rules! daily_settings {
    ($before:literal, $after:literal) => {
        concat!(
            $before,
            "jsonb_build_object(
                'dailyReportEnabled',j.value->'dailyReportEnabled',
                'dailyReportTime',j.value->'dailyReportTime',
                'dailyReportRange',j.value->'dailyReportRange',
                'feishuWebhook',j.value->'feishuWebhook')",
            $after
        )
    };
}

pub(crate) async fn activate_daily(db: &PgPool, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query(
        "update local_feishu_daily_schedules set next_run_at=null where next_run_at is not null",
    )
    .execute(&mut *tx)
    .await?;
    let rows = sqlx::query_as::<_, (i64, Value)>(daily_settings!(
        "select u.id,",
        " from users u join json_store j on j.username=u.username
          where j.store_key=$1 and j.value->'dailyReportEnabled'='true'::jsonb order by u.id"
    ))
    .bind(STORE_KEY)
    .fetch_all(&mut *tx)
    .await?;
    let mut owners = Vec::with_capacity(rows.len());
    let mut deadlines = Vec::with_capacity(rows.len());
    for (id, stored) in rows {
        if let Some(next) = next_daily_slot(now, &stored) {
            owners.push(id);
            deadlines.push(next);
        }
    }
    if !owners.is_empty() {
        sqlx::query(
            "insert into local_feishu_daily_schedules(user_id,next_run_at)
             select * from unnest($1::bigint[],$2::timestamptz[])
             on conflict(user_id) do update set next_run_at=excluded.next_run_at",
        )
        .bind(owners)
        .bind(deadlines)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

pub(crate) async fn run_daily(pool: PgPool) {
    let period = Duration::from_secs(1);
    let mut interval = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        for _ in 0..25 {
            match tokio::time::timeout(Duration::from_secs(8), deliver_next(&pool, Utc::now()))
                .await
            {
                Ok(Ok(true)) => (),
                Ok(Ok(false)) => break,
                Ok(Err(_)) => {
                    tracing::warn!("daily Feishu report: database operation failed");
                    break;
                }
                Err(_) => {
                    tracing::warn!("daily Feishu report timed out");
                    break;
                }
            }
        }
    }
}

struct Delivery {
    owner: i64,
    username: String,
    settings: Value,
    text: String,
}

async fn deliver_next(db: &PgPool, now: DateTime<Utc>) -> Result<bool, sqlx::Error> {
    let (worked, delivery) = prepare(db, now).await?;
    if let Some(delivery) = delivery {
        let current = sqlx::query_scalar(daily_settings!(
            "select ",
            " from json_store j where username=$1 and store_key=$2"
        ))
        .bind(&delivery.username)
        .bind(STORE_KEY)
        .fetch_optional(db)
        .await?;
        if let Some(current) =
            current.filter(|current| same_report_settings(current, &delivery.settings))
            && let Some(address) =
                webhook(&current["feishuWebhook"]).filter(|address| !address.is_empty())
            && !feishu::post(address, &delivery.text).await
        {
            tracing::warn!(
                owner = delivery.owner,
                "Feishu daily report did not receive a successful receipt"
            );
        }
    }
    Ok(worked)
}

fn same_report_settings(current: &Value, previous: &Value) -> bool {
    current["dailyReportEnabled"] == true
        && ["dailyReportTime", "dailyReportRange", "feishuWebhook"]
            .into_iter()
            .all(|field| {
                current[field].as_str().unwrap_or_default()
                    == previous[field].as_str().unwrap_or_default()
            })
}

async fn prepare(db: &PgPool, now: DateTime<Utc>) -> Result<(bool, Option<Delivery>), sqlx::Error> {
    let mut tx = db
        .begin_with("begin isolation level repeatable read")
        .await?;
    type Due = (i64, String, DateTime<Utc>, Option<DateTime<Utc>>, Value);
    let Some((owner, username, due, last, settings)) = sqlx::query_as::<_, Due>(daily_settings!(
        "select d.user_id,u.username,d.next_run_at,d.last_run_at,",
        " from local_feishu_daily_schedules d join users u on u.id=d.user_id
         left join json_store j on j.username=u.username and j.store_key=$2
         where d.next_run_at<=$1 order by d.next_run_at,d.user_id
         limit 1 for update of d skip locked"
    ))
    .bind(now)
    .bind(STORE_KEY)
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok((false, None));
    };
    let Some(next) = next_daily_slot(last.map_or(now, |last| last.max(now)), &settings) else {
        arm_daily(&mut tx, owner, &settings, now).await?;
        tx.commit().await?;
        return Ok((true, None));
    };
    let fresh = last.is_none_or(|last| due > last);
    let report = if fresh {
        daily_text(
            &mut tx,
            owner,
            now,
            settings["dailyReportRange"].as_str().unwrap_or_default(),
        )
        .await?
    } else {
        None
    };
    sqlx::query(
        "update local_feishu_daily_schedules set next_run_at=$2,last_run_at=$3 where user_id=$1",
    )
    .bind(owner)
    .bind(next)
    .bind(if fresh { Some(due) } else { last })
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok((
        true,
        report.map(|text| Delivery {
            owner,
            username,
            settings,
            text,
        }),
    ))
}

fn dates(now: DateTime<Utc>, selection: &str) -> (NaiveDate, NaiveDate, &'static str) {
    let today = now.with_timezone(&BEIJING).date_naive();
    let (from, to, label) = match selection {
        "yesterday" => (-1, 0, "昨日"),
        "last3Days" => (-2, 1, "近 3 天"),
        "last7Days" => (-6, 1, "近 7 天"),
        _ => (0, 1, "今日"),
    };
    (
        today + TimeDelta::days(from),
        today + TimeDelta::days(to),
        label,
    )
}

fn win_rate(wins: &BigInt, joined: &BigInt) -> String {
    if joined.sign() == Sign::NoSign {
        return "0.00".into();
    }
    // Round hundredths of a percent directly, as Go's big.Rat.FloatString did.
    let hundredths = (wins * 20_000u32 + joined) / (joined * 2u32);
    format!(
        "{}.{:0>2}",
        &hundredths / 100u32,
        (hundredths % 100u32).to_string()
    )
}

async fn daily_text(
    db: &mut PgConnection,
    owner: i64,
    now: DateTime<Utc>,
    selection: &str,
) -> Result<Option<String>, sqlx::Error> {
    let (start, end, label) = dates(now, selection);
    let midnight = |day: NaiveDate| {
        day.and_hms_opt(0, 0, 0)
            .unwrap()
            .and_local_timezone(BEIJING)
            .single()
            .unwrap()
            .to_utc()
    };
    type Data = (
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
        String,
    );
    let totals = sqlx::query_as::<_, Data>(include_str!("daily.sql"))
        .bind(owner)
        .bind(midnight(start))
        .bind(midnight(end))
        .fetch_optional(db)
        .await?;
    Ok(totals.map(|(lj, lw, rj, rw, le, re, ls, rs, ph)| {
        // The original only included whole totals after normalizing PostgreSQL's decimal scale.
        let [lottery, lottery_wins, red, red_wins, lottery_earned, red_earned, lottery_spent, red_spent, physical] =
            [lj, lw, rj, rw, le, re, ls, rs, ph].map(|value| value.parse::<BigInt>().unwrap_or_default());
        let rate = win_rate(&lottery_wins, &lottery);
        let red_rate = win_rate(&red_wins, &red);
        let joins = &lottery + &red;
        let wins = &lottery_wins + &red_wins;
        let earned = lottery_earned + red_earned;
        let spent = lottery_spent + red_spent;
        let net = &earned - &spent;
        let through = end - TimeDelta::days(1);
        format!("直播日报 · {label}\n统计日期：{start} 至 {through}\n福袋：参与 {lottery} 次，中奖 {lottery_wins} 次（{rate}%）\n红包：参与 {red} 次，中奖 {red_wins} 次（{red_rate}%）\n总参与：{joins} 次\n总中奖：{wins} 次\n获得：{earned} 钻\n消耗：{spent} 钻\n净收益：{net} 钻\n实物：{physical} 件")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn delivery_checks_the_original_decoded_report_fields() {
        let previous = json!({
            "dailyReportEnabled":true,"dailyReportTime":13,"dailyReportRange":[],
            "feishuWebhook":"https://open.feishu.cn/open-apis/bot/v2/hook/synthetic"
        });
        let mut current = json!({
            "dailyReportEnabled":true,"dailyReportTime":null,"dailyReportRange":"",
            "feishuWebhook":previous["feishuWebhook"],"playWinSound":true
        });
        assert!(same_report_settings(&current, &previous));
        current.as_object_mut().unwrap().remove("dailyReportTime");
        assert!(same_report_settings(&current, &previous));
        current["dailyReportTime"] = json!("20:00");
        assert!(!same_report_settings(&current, &previous));
        current["dailyReportTime"] = json!({});
        current["dailyReportEnabled"] = json!("true");
        assert!(!same_report_settings(&current, &previous));
    }

    #[test]
    fn rates_round_half_up_once_and_keep_two_fractional_digits() {
        for (wins, joined, expected) in [
            (0, 0, "0.00"),
            (1, 3, "33.33"),
            (1, 20_000, "0.01"),
            (1, 20_001, "0.00"),
            (1, 25, "4.00"),
            (22, 31, "70.97"),
        ] {
            assert_eq!(win_rate(&wins.into(), &joined.into()), expected);
        }
    }

    #[test]
    fn daily_ranges_cross_month_boundaries_in_beijing_time() {
        let now = "2026-01-31T16:00:00Z".parse().unwrap();
        for (selection, start, end) in [
            ("today", "2026-02-01", "2026-02-02"),
            ("yesterday", "2026-01-31", "2026-02-01"),
            ("last3Days", "2026-01-30", "2026-02-02"),
            ("last7Days", "2026-01-26", "2026-02-02"),
        ] {
            let (from, until, _) = dates(now, selection);
            assert_eq!(from.to_string(), start);
            assert_eq!(until.to_string(), end);
        }
    }

    #[tokio::test]
    #[ignore = "requires an isolated PostgreSQL instance"]
    async fn due_report_reconciles_once_and_keeps_exact_totals() {
        let url = std::env::var("ZHISUAN_TEST_DATABASE_URL").unwrap();
        let options = url.parse::<sqlx::postgres::PgConnectOptions>().unwrap();
        let admin = PgPool::connect_with(options.clone()).await.unwrap();
        let schema = format!("rust_daily_{:016x}", getrandom::u64().unwrap());
        sqlx::query(&format!("create schema {schema}"))
            .execute(&admin)
            .await
            .unwrap();
        let db = PgPool::connect_with(options.options([("search_path", &schema)]))
            .await
            .unwrap();
        crate::migrate(&db).await.unwrap();
        let owner:i64=sqlx::query_scalar("insert into users(username,password_hash,salt) values('daily-test','unused','') returning id")
            .fetch_one(&db).await.unwrap();
        let settings = json!({"dailyReportEnabled":true,"dailyReportTime":"20:00","dailyReportRange":"today",
            "feishuWebhook":"https://open.feishu.cn/open-apis/bot/v2/hook/SYNTHETIC"});
        sqlx::query("insert into json_store(username,store_key,value) values('daily-test',$1,$2)")
            .bind(STORE_KEY)
            .bind(settings)
            .execute(&db)
            .await
            .unwrap();
        let before: DateTime<Utc> = "2026-12-01T11:50:00Z".parse().unwrap();
        let due: DateTime<Utc> = "2026-12-01T12:00:00Z".parse().unwrap();
        activate_daily(&db, before).await.unwrap();
        assert!(!prepare(&db, before).await.unwrap().0);
        sqlx::query("insert into local_history(user_id,kind,fingerprint,occurred_at,group_name,item,quantity,legacy_details)
            values($1,'daily',decode('AB','hex'),$2,'Group','Activity',1,$3)")
            .bind(owner).bind(before).bind(json!({"lottery_participant_count":3,"lottery_win_count":1,
                "lottery_win_diamond_count":"90071992547409930000","red_bag_win_diamond_count":"5.5",
                "lottery_spend_diamond_count":9,"physical_count":2})).execute(&db).await.unwrap();
        let (_, result) = prepare(&db, due).await.unwrap();
        let report = result.unwrap().text;
        assert_eq!(
            report,
            concat!(
                "直播日报 · 今日\n",
                "统计日期：2026-12-01 至 2026-12-01\n",
                "福袋：参与 3 次，中奖 1 次（33.33%）\n",
                "红包：参与 0 次，中奖 0 次（0.00%）\n",
                "总参与：3 次\n",
                "总中奖：1 次\n",
                "获得：90071992547409930000 钻\n",
                "消耗：9 钻\n",
                "净收益：90071992547409929991 钻\n",
                "实物：2 件",
            )
        );
        assert!(!prepare(&db, due).await.unwrap().0);
        sqlx::query("update local_history set legacy_details=$2 where user_id=$1 and kind='daily'")
            .bind(owner)
            .bind(json!({
                "lottery_participant_count":"20000000000000000000",
                "lottery_win_count":"10000999999999999999",
                "red_bag_participant_count":3,
                "red_bag_win_count":"90071992547409930001",
            }))
            .execute(&db)
            .await
            .unwrap();
        let report = daily_text(&mut db.acquire().await.unwrap(), owner, due, "today")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            report,
            concat!(
                "直播日报 · 今日\n",
                "统计日期：2026-12-01 至 2026-12-01\n",
                "福袋：参与 20000000000000000000 次，中奖 10000999999999999999 次（50.00%）\n",
                "红包：参与 3 次，中奖 90071992547409930001 次（3002399751580331000033.33%）\n",
                "总参与：20000000000000000003 次\n",
                "总中奖：100072992547409930000 次\n",
                "获得：0 钻\n",
                "消耗：0 钻\n",
                "净收益：0 钻\n",
                "实物：0 件",
            )
        );
        sqlx::query("update json_store set value='{}' where username='daily-test'")
            .execute(&db)
            .await
            .unwrap();
        let tomorrow = due + TimeDelta::days(1);
        let (worked, delivery) = prepare(&db, tomorrow).await.unwrap();
        assert!(worked && delivery.is_none());
        assert!(!prepare(&db, tomorrow).await.unwrap().0);
        db.close().await;
        sqlx::query(&format!("drop schema {schema} cascade"))
            .execute(&admin)
            .await
            .unwrap();
        admin.close().await;
    }
}
