use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, PgPool};

const SCHEMA: &str = include_str!("../data/schema.sql");
pub(crate) const GIFT_PRICES: &str = include_str!("../data/red_bag_gift_prices.json");
const INITIAL_SCHEMA: i64 = 1;
const ROOM_LOOKUP_INDEXES: i64 = 2;
const DAILY_EVENT_DATE_INDEXES: i64 = 3;
const LIVE_TASK_OWNER_INDEX: i64 = 4;
const HISTORY_GROUP_INDEX: i64 = 5;

pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    let options = url
        .parse::<PgConnectOptions>()?
        .options([("client_min_messages", "warning")]);
    let pool = PgPoolOptions::new()
        .max_connections(16)
        .acquire_timeout(Duration::from_secs(2))
        .test_before_acquire(false)
        .before_acquire(|connection, metadata| {
            Box::pin(async move {
                if metadata.idle_for >= Duration::from_secs(1) {
                    connection.ping().await?;
                }
                Ok(true)
            })
        })
        .connect_lazy_with(options);
    for attempt in 1..=30 {
        match sqlx::query("select 1").execute(&pool).await {
            Ok(_) => return Ok(pool),
            Err(error) if attempt == 30 => return Err(error),
            Err(_) => {
                tracing::warn!(attempt, "waiting for PostgreSQL");
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    unreachable!("the final connection attempt returns")
}

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    sqlx::query("select pg_advisory_xact_lock(9378224472017)")
        .execute(&mut *transaction)
        .await?;
    sqlx::query(
        "create table if not exists zhisuan_schema_migrations (
             version bigint primary key, applied_at timestamptz not null default now()
         )",
    )
    .execute(&mut *transaction)
    .await?;

    let applied = sqlx::query_scalar::<_, i64>("select version from zhisuan_schema_migrations")
        .fetch_all(&mut *transaction)
        .await?;
    if !applied.contains(&INITIAL_SCHEMA) {
        sqlx::raw_sql(SCHEMA).execute(&mut *transaction).await?;
        sqlx::query("insert into zhisuan_schema_migrations(version) values ($1)")
            .bind(INITIAL_SCHEMA)
            .execute(&mut *transaction)
            .await?;
    }
    if !applied.contains(&ROOM_LOOKUP_INDEXES) {
        sqlx::raw_sql(
            "create index if not exists collected_bag_rooms_match_time
             on collected_bag_rooms(user_id,end_time,kind);
             create index if not exists collected_bag_rooms_room_lookup
             on collected_bag_rooms(user_id,web_rid,end_time,kind);
             drop index if exists collected_bag_rooms_lookup;
             drop index if exists collected_bag_rooms_online;",
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query("insert into zhisuan_schema_migrations(version) values ($1)")
            .bind(ROOM_LOOKUP_INDEXES)
            .execute(&mut *transaction)
            .await?;
    }
    if !applied.contains(&DAILY_EVENT_DATE_INDEXES) {
        // Match the date expression projected by local_daily_history.
        sqlx::raw_sql(
            "create index if not exists live_attempts_daily_joined_day on live_lottery_attempts(
                 user_id, (date_trunc('day', joined_at at time zone interval '+08:00') at time zone interval '+08:00')
             ) where joined_at is not null;
             create index if not exists live_attempts_daily_won_day on live_lottery_attempts(
                 user_id, (date_trunc('day', updated_at at time zone interval '+08:00') at time zone interval '+08:00')
             ) where status='won' and joined_at is not null;
             drop index if exists live_attempts_daily_joined;
             drop index if exists live_attempts_daily_won;",
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query("insert into zhisuan_schema_migrations(version) values ($1)")
            .bind(DAILY_EVENT_DATE_INDEXES)
            .execute(&mut *transaction)
            .await?;
    }
    if !applied.contains(&LIVE_TASK_OWNER_INDEX) {
        sqlx::query(
            "create index if not exists live_lottery_tasks_owner_latest
             on live_lottery_tasks(user_id,id desc nulls last)",
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query("insert into zhisuan_schema_migrations(version) values ($1)")
            .bind(LIVE_TASK_OWNER_INDEX)
            .execute(&mut *transaction)
            .await?;
    }
    if !applied.contains(&HISTORY_GROUP_INDEX) {
        sqlx::query(
            "create index if not exists local_history_by_group
             on local_history(user_id,kind,group_name)",
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query("insert into zhisuan_schema_migrations(version) values ($1)")
            .bind(HISTORY_GROUP_INDEX)
            .execute(&mut *transaction)
            .await?;
    }
    transaction.commit().await
}
