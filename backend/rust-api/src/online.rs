use std::collections::HashMap;

use chrono::Utc;
use serde_json::{Value, json};

use crate::account::{self, Session};
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

pub(crate) async fn targets(app: &App, session: &Session) -> ApiResult {
    let rooms = sqlx::query_scalar::<_, String>(
        "select distinct web_rid from collected_bag_rooms where user_id=$1 and end_time>$2 order by web_rid",
    )
    .bind(session.id)
    .bind(Utc::now().timestamp())
    .fetch_all(&app.db)
    .await?;
    Ok(Reply::data(json!({ "webRids": rooms })))
}

fn samples(input: &Fields) -> Result<HashMap<&str, i64>, ApiError> {
    let invalid_items = || ApiError::bad_request("在线人数上报格式无效");
    let items = input
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(invalid_items)?;
    let mut samples = HashMap::with_capacity(items.len());
    for item in items {
        let item = item.as_object().ok_or_else(invalid_items)?;
        let room = item
            .get("webRid")
            .and_then(Value::as_str)
            .filter(|room| !room.is_empty() && room.len() <= 120 && !room.contains('\0'))
            .ok_or_else(|| ApiError::bad_request("在线人数房间编号无效"))?;
        let online = item
            .get("onlineTotal")
            .and_then(Value::as_i64)
            .filter(|&count| count >= 0)
            .ok_or_else(|| ApiError::bad_request("在线人数必须是非负整数"))?;
        samples.insert(room, online);
    }
    Ok(samples)
}

pub(crate) async fn report(
    app: &App,
    token_hash: &[u8],
    input: Result<Fields, ApiError>,
) -> ApiResult {
    let input = match input {
        Ok(fields) => fields,
        Err(error) => {
            account::authenticate_digest(&app.db, token_hash).await?;
            return Err(error);
        }
    };
    let parsed = match samples(&input) {
        Ok(samples) if !samples.is_empty() => samples,
        empty_or_invalid => {
            account::authenticate_digest(&app.db, token_hash).await?;
            empty_or_invalid?;
            return Ok(Reply::data(Value::Null));
        }
    };
    let (rooms, counts): (Vec<_>, Vec<_>) = parsed.into_iter().unzip();
    // The collection upsert locks matching rows in the same key order.
    let authenticated = sqlx::query_scalar::<_, bool>(
            "with authenticated as materialized (
                select user_id from local_sessions where token_hash=$1 and expires_at>now()
             ), incoming as (select * from unnest($2::text[], $3::bigint[]) as x(web_rid, online_total)),
             locked as materialized (
                 select room.user_id,room.kind,room.activity_id,incoming.online_total
                 from authenticated join collected_bag_rooms room using (user_id) join incoming using (web_rid)
                 where room.end_time>$4
                   and room.online_total is distinct from incoming.online_total
                 order by room.kind,room.activity_id for update of room
             ), updated as (
                 update collected_bag_rooms room set online_total=locked.online_total
                 from locked where room.user_id=locked.user_id and room.kind=locked.kind and room.activity_id=locked.activity_id
             )
             select exists(select 1 from authenticated)",
        )
        .bind(token_hash)
        .bind(rooms)
        .bind(counts)
        .bind(Utc::now().timestamp())
        .fetch_one(&app.db)
        .await?;
    if !authenticated {
        return Err(account::session_required());
    }
    Ok(Reply::data(Value::Null))
}

pub(crate) async fn client_config(app: &App, session: &Session) -> ApiResult {
    let (enabled, concurrency) = sqlx::query_as::<_, (bool, Option<Value>)>(
        "select value->'onlineCountEnabled' is distinct from 'false'::jsonb,
                value->'onlineCountConcurrency'
         from diagnostics where username=$1",
    )
    .bind(&session.username)
    .fetch_optional(&app.db)
    .await?
    .unwrap_or((true, None));
    Ok(Reply::data(config(enabled, concurrency.as_ref())))
}

fn config(enabled: bool, concurrency: Option<&Value>) -> Value {
    let concurrency = concurrency
        .and_then(Value::as_f64)
        .filter(|&number| number.is_finite() && number > 0.0)
        .map_or(10, |number| number.floor().clamp(1.0, 20.0) as u8);
    json!({ "onlineRefresh": { "enabled": enabled, "concurrency": concurrency } })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_counts_as_exact_nonnegative_integers_and_last_sample_wins() {
        let input = serde_json::from_str(r#"{"items":[{"webRid":"r", "onlineTotal":0},{"webRid":"r", "onlineTotal":9223372036854775807}]}"#).unwrap();
        assert_eq!(samples(&input).ok().unwrap()["r"], i64::MAX);
        for count in ["1.0", "1e2", "-1", "\"12\"", "9223372036854775808"] {
            let input = serde_json::from_str(&format!(
                r#"{{"items":[{{"webRid":"r","onlineTotal":{count}}}]}}"#
            ))
            .unwrap();
            assert!(samples(&input).is_err(), "accepted {count}");
        }
    }

    #[test]
    fn handles_diagnostic_default_and_clamps_finite_concurrency() {
        for (value, wanted) in [
            (json!(0), 10),
            (json!(0.1), 1),
            (json!(4.9), 4),
            (json!(50), 20),
            (json!("4"), 10),
        ] {
            assert_eq!(
                config(false, Some(&value)),
                json!({"onlineRefresh": {"enabled": false, "concurrency": wanted}})
            );
        }
        assert_eq!(
            config(true, None),
            json!({"onlineRefresh": {"enabled": true, "concurrency": 10}})
        );
    }
}
