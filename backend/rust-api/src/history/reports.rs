use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool};

use crate::Fields;
use crate::reply::ApiError;

use super::{History, HistoryRow, Record};

const GIFT_SQL: &str = include_str!("gifts.sql");
const DAILY_BASE: &str = include_str!("daily_base.sql");
const DAILY_ACCOUNT: &str = include_str!("daily_by_account.sql");
const DAILY_DAY: &str = include_str!("daily_by_day.sql");
const NUMERIC_TEXT: &str = r"^[0-9]+(\.[0-9]+)?$";
const DAILY_METRIC_FIELDS: [&str; 9] = [
    "lottery_participant_count",
    "lottery_win_count",
    "lottery_spend_diamond_count",
    "lottery_win_diamond_count",
    "red_bag_participant_count",
    "red_bag_win_count",
    "red_bag_spend_diamond_count",
    "red_bag_win_diamond_count",
    "physical_count",
];

pub(super) fn daily_order(field: &Value, order: &Value, by_account: bool) -> String {
    let expression = match field.as_str().unwrap_or_default().trim() {
        "lottery_participation_count" => "lottery_joins",
        "lottery_win_count" => "lottery_wins",
        "lottery_win_rate" => "case when lottery_joins>0 then lottery_wins::numeric/lottery_joins else 0 end",
        "lottery_earned_diamonds" => "lottery_earned",
        "lottery_spent_diamonds" => "lottery_spent",
        "redpacket_participation_count" => "red_joins",
        "redpacket_win_count" => "red_wins",
        "redpacket_win_rate" => "case when red_joins>0 then red_wins::numeric/red_joins else 0 end",
        "redpacket_earned_diamonds" => "red_earned",
        "redpacket_spent_diamonds" => "red_spent",
        "daily_total_earned_diamonds" => "(lottery_earned + red_earned)",
        "wallet_diamonds" => "wallet_diamonds",
        _ if by_account => return "last_active_date desc, (lottery_earned + red_earned) desc, group_name, window_name".into(),
        _ => return "occurred_at desc,id desc,group_name,window_name".into(),
    };
    let order = order.as_str().unwrap_or_default().trim();
    let order = if order.eq_ignore_ascii_case("ascend") || order.eq_ignore_ascii_case("asc") {
        "asc"
    } else {
        "desc"
    };
    let tie_breaker = if by_account {
        "last_active_date desc,group_name,window_name"
    } else {
        "occurred_at desc,id desc,group_name,window_name"
    };
    format!("{expression} {order} nulls last,{tie_breaker}")
}

pub(super) async fn daily(db: &PgPool, query: &History) -> Result<Value, ApiError> {
    let base = DAILY_BASE.replace("{filter}", &query.filter);
    let metric_expressions: Vec<_> = DAILY_METRIC_FIELDS
        .iter()
        .map(|field| {
            format!(
                "jsonb_build_object('field','{field}','total',
           coalesce(trim_scale(sum(case when legacy_details->>'{field}' ~ '{NUMERIC_TEXT}'
              then (legacy_details->>'{field}')::numeric end))::text,'0'),
           'count',count(*) filter (where legacy_details->>'{field}' ~ '{NUMERIC_TEXT}'))",
            )
        })
        .collect();
    let selection = if query.by_account {
        DAILY_ACCOUNT
    } else {
        DAILY_DAY
    };
    let (paging, args) = query.paging()?;
    let statement = format!(
        "{base}, distinct_wallets as (
            select distinct on (account_key) account_key, wallet_diamonds from enriched
            order by account_key,occurred_at desc,id desc
        )
        select count(*),coalesce(sum(quantity),0)::bigint,jsonb_build_object(
            'accountCount',(select count(*) from distinct_wallets),
            'walletDiamonds',coalesce((select trim_scale(sum(wallet_diamonds))::text from distinct_wallets),'0'),
            'lotteryParticipations',coalesce(sum(lottery_joins),0)::bigint,
            'lotteryWins',coalesce(sum(lottery_wins),0)::bigint,
            'lotteryEarned',coalesce(trim_scale(sum(lottery_earned))::text,'0'),
            'lotterySpent',coalesce(trim_scale(sum(lottery_spent))::text,'0'),
            'redpacketParticipations',coalesce(sum(red_joins),0)::bigint,
            'redpacketWins',coalesce(sum(red_wins),0)::bigint,
            'redpacketEarned',coalesce(trim_scale(sum(red_earned))::text,'0'),
            'redpacketSpent',coalesce(trim_scale(sum(red_spent))::text,'0')
        ), jsonb_build_array({}),
        (select coalesce(array_agg(page), array[]::record[]) from (
            {selection} order by {}{paging}
        ) page)
        from enriched",
        metric_expressions.join(","),
        query.ordering,
    );
    type DailyResult = (i64, i64, Value, Value, Vec<HistoryRow>);
    let (count, quantity, overview, metrics, page) =
        sqlx::query_as_with::<_, DailyResult, _>(&statement, args)
            .fetch_one(db)
            .await?;
    let total = if query.by_account {
        overview["accountCount"].as_i64().unwrap_or_default()
    } else {
        count
    };
    let metrics = if total == 0 { Value::Null } else { metrics };
    let page: Vec<_> = page.into_iter().map(Record::from).collect();
    Ok(json!({
        "records":page,"total":total,"quantity":quantity,"page":query.page,"pageSize":query.page_size,
        "statistics":metrics,"dailyOverview":overview,
    }))
}

pub(super) async fn winning_overview(
    db: &mut PgConnection,
    query: &History,
) -> Result<(i64, i64, Value), ApiError> {
    let statement = format!(
        "with selected as (
             select legacy_details->>'task_type' as task_type,legacy_details->>'prize_kind' as prize_kind,
                 legacy_details->>'prize_name' as prize_name,quantity,
                 coalesce(case when legacy_details->>'gift_unit_diamond' ~ '{NUMERIC_TEXT}'
                     then (legacy_details->>'gift_unit_diamond')::numeric end,0) as unit_diamond
             {}
         ) select count(*),coalesce(sum(quantity),0)::bigint,jsonb_build_object(
             'totalDiamonds',coalesce(trim_scale(sum(case
                 when prize_kind='diamond' or prize_name='钻石' then quantity::numeric
                 when prize_kind='gift' then quantity::numeric * unit_diamond else 0 end
             ))::text,'0'),
             'lotteryCount',count(*) filter (where coalesce(task_type,'lottery') <> 'redBag'),
             'redBagCount',count(*) filter (where task_type='redBag'),
             'physicalCount',coalesce(sum(quantity) filter (where prize_kind='item'),0)::bigint
         ) from selected", query.filter,
    );
    let (total, quantity, overview) = sqlx::query_as_with(&statement, query.arguments.clone())
        .fetch_one(db)
        .await?;
    Ok((
        total,
        quantity,
        if total == 0 { Value::Null } else { overview },
    ))
}

pub(super) async fn gift_statistics(
    db: &mut PgConnection,
    query: &History,
) -> Result<(i64, i64, Value), ApiError> {
    type Bucket = (String, String, i64, i64, String, i64, i64, String, i64);
    let rows = sqlx::query_as_with::<_, Bucket, _>(
        &GIFT_SQL.replace("{filter}", &query.filter),
        query.arguments.clone(),
    )
    .fetch_all(db)
    .await?;
    let (mut total, mut quantity) = (0, 0);
    let mut summary = Value::Null;
    let mut groups = Fields::new();
    for (dimension, label, records, recorded, diamonds, known, unknown, diamond_total, count) in
        rows
    {
        let bucket = json!({
            "label":label,"records":records,"recorded":recorded,"diamonds":diamonds,
            "knownValueCount":known,"unknownValueCount":unknown,"diamondTotal":diamond_total,
        });
        if dimension == "summary" {
            total = records;
            quantity = count;
            summary = bucket;
        } else if let Value::Array(buckets) = groups.entry(&dimension).or_insert_with(|| json!([]))
        {
            buckets.push(bucket);
        }
    }
    let statistics = if total == 0 {
        Value::Null
    } else {
        json!({"summary":summary,"groups":groups,"limit":20})
    };
    Ok((total, quantity, statistics))
}
