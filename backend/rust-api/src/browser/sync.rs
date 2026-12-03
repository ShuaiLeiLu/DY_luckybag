use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use sqlx::types::Json;

use crate::account::Session;
use crate::reply::{ApiError, ApiResult, Reply};
use crate::{App, Fields};

use super::{groups, lock_owner};

#[derive(Default)]
struct CatalogGroup {
    external_id: String,
    name: String,
    windows: CatalogRows<CatalogWindow>,
}

#[derive(Default)]
struct CatalogWindow {
    external_id: String,
    seq: i64,
    name: String,
}

struct CatalogRows<Row> {
    entries: Vec<Row>,
    len: usize,
}

impl<Row> Default for CatalogRows<Row> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            len: 0,
        }
    }
}

impl<Row: Default> CatalogRows<Row> {
    fn apply(
        &mut self,
        value: Value,
        read: fn(&mut Row, Fields) -> Result<(), ()>,
    ) -> Result<(), ()> {
        let values = match value {
            Value::Array(values) if !values.is_empty() => values,
            Value::Array(_) | Value::Null => {
                *self = Self::default();
                return Ok(());
            }
            _ => return Err(()),
        };
        self.len = values.len();
        if self.len > self.entries.len() {
            self.entries.resize_with(self.len, Row::default);
        }
        // Go decodes another spelling of the same slice into its existing elements.
        for (entry, value) in self.entries.iter_mut().zip(values) {
            match value {
                Value::Object(fields) => read(entry, fields)?,
                Value::Null => (),
                _ => return Err(()),
            }
        }
        Ok(())
    }

    fn as_slice(&self) -> &[Row] {
        &self.entries[..self.len]
    }
}

fn fold_key(key: &mut String) {
    // Long s is the one non-ASCII Unicode fold used by these field names.
    if key.contains('ſ') {
        *key = key.replace('ſ', "s");
    }
    key.make_ascii_lowercase();
}

fn apply_name(target: &mut String, value: Value) -> Result<(), ()> {
    match value {
        Value::String(value) => *target = value,
        Value::Null => (),
        _ => return Err(()),
    }
    Ok(())
}

fn read_groups(fields: Fields) -> Result<CatalogRows<CatalogGroup>, ()> {
    let mut groups = CatalogRows::default();
    for (mut key, value) in fields {
        fold_key(&mut key);
        if key == "groups" {
            groups.apply(value, read_group)?;
        }
    }
    Ok(groups)
}

fn read_group(group: &mut CatalogGroup, fields: Fields) -> Result<(), ()> {
    for (mut key, value) in fields {
        fold_key(&mut key);
        match key.as_str() {
            "externalid" => apply_name(&mut group.external_id, value)?,
            "name" => apply_name(&mut group.name, value)?,
            "windows" => group.windows.apply(value, read_window)?,
            _ => (),
        }
    }
    Ok(())
}

fn read_window(window: &mut CatalogWindow, fields: Fields) -> Result<(), ()> {
    for (mut key, value) in fields {
        fold_key(&mut key);
        match key.as_str() {
            "externalid" => apply_name(&mut window.external_id, value)?,
            "name" => apply_name(&mut window.name, value)?,
            "seq" if !value.is_null() => window.seq = value.as_i64().ok_or(())?,
            _ => (),
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct DesiredGroup<'a> {
    id: Option<i64>,
    external_id: &'a str,
    name: String,
    #[serde(skip)]
    windows: &'a [CatalogWindow],
}

#[derive(Serialize)]
struct DesiredWindow<'a> {
    id: Option<i64>,
    external_id: &'a str,
    group_id: i64,
    name: String,
    seq: i64,
}

type StoredGroup = (i64, Option<String>, String);
type StoredWindow = (i64, Option<String>, i64, String, i32);

fn visible_name(raw: &str, fallback: impl FnOnce() -> String) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .filter(|character| !character.is_control())
        .take(72)
        .collect();
    if cleaned.is_empty() {
        fallback()
    } else {
        cleaned
    }
}

fn unique_name(base: String, seq: i64, external: &str, used: &mut HashSet<String>) -> String {
    if used.insert(base.clone()) {
        return base;
    }
    if seq > 0 {
        let candidate = format!("{base} #{seq}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    let short = &external[..external.floor_char_boundary(6.min(external.len()))];
    let candidate = format!("{base} ({short})");
    if used.insert(candidate.clone()) {
        return candidate;
    }
    for suffix in 2.. {
        let candidate = format!("{base} ({short}-{suffix})");
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    unreachable!("a finite set cannot contain all possible suffixes")
}

fn stored_external_id(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|id| !id.is_empty())
}

pub(crate) async fn sync_catalog(app: &App, session: &Session, request: Fields) -> ApiResult {
    let invalid = || ApiError::bad_request("无效的浏览器目录同步请求");
    let payload = read_groups(request).map_err(|()| invalid())?;
    let incoming = payload.as_slice();

    let owner = session.id;
    let mut tx = app.db.begin().await?;
    lock_owner(&mut tx, owner).await?;
    let stored_groups = sqlx::query_as::<_, StoredGroup>(
        "select id,external_id,name from browser_groups where user_id=$1",
    )
    .bind(owner)
    .fetch_all(&mut *tx)
    .await?;
    let stored_windows = sqlx::query_as::<_, StoredWindow>(
        "select id,external_id,group_id,name,seq from browser_windows where user_id=$1",
    )
    .bind(owner)
    .fetch_all(&mut *tx)
    .await?;
    let desired_ids: HashSet<&str> = incoming
        .iter()
        .map(|group| group.external_id.trim())
        .filter(|id| !id.is_empty())
        .collect();
    let groups_with_local_windows: HashSet<i64> = stored_windows
        .iter()
        .filter(|window| stored_external_id(&window.1).is_none())
        .map(|window| window.2)
        .collect();
    let mut group_names = HashSet::new();
    let mut existing_groups = HashMap::new();
    let mut stale_groups = Vec::new();
    let mut retained_groups = Vec::new();
    for (id, external, name) in &stored_groups {
        match stored_external_id(external) {
            Some(external) if desired_ids.contains(external) => {
                existing_groups.insert(external, (*id, name.as_str()));
            }
            Some(_) if groups_with_local_windows.contains(id) => retained_groups.push(*id),
            Some(_) => stale_groups.push(*id),
            None => {
                group_names.insert(name.clone());
            }
        }
    }

    let mut seen = HashSet::new();
    let mut desired = Vec::with_capacity(desired_ids.len());
    for (index, group) in incoming.iter().enumerate() {
        let external = group.external_id.trim();
        if external.is_empty() || !seen.insert(external) {
            continue;
        }
        let seq = (index + 1) as i64;
        let base = visible_name(&group.name, || format!("分组 {seq}"));
        desired.push(DesiredGroup {
            id: existing_groups.get(external).map(|&(id, _)| id),
            external_id: external,
            name: unique_name(base, seq, external, &mut group_names),
            windows: group.windows.as_slice(),
        });
    }
    let mut stage = stale_groups.clone();
    let mut changed = Vec::new();
    let mut group_ids = HashMap::with_capacity(desired.len());
    for group in &desired {
        if let Some(&(id, old_name)) = existing_groups.get(group.external_id) {
            group_ids.insert(group.external_id.to_owned(), id);
            if group.name == old_name {
                continue;
            }
            stage.push(id);
        }
        changed.push(group);
    }

    // Temporary names allow swaps while PostgreSQL checks unique names on every row.
    let prefix = format!(
        "\u{1}zhisuan_{:016x}_",
        getrandom::u64().map_err(|_| ApiError::unavailable())?
    );
    if !stage.is_empty() {
        sqlx::query("update browser_groups set name=$3||id::text where user_id=$1 and id=any($2)")
            .bind(owner)
            .bind(stage)
            .bind(&prefix)
            .execute(&mut *tx)
            .await?;
    }
    if !retained_groups.is_empty() {
        sqlx::query(
            "update browser_groups set name='__sync_tmp_'||id::text
             where user_id=$1 and id=any($2) and name<>'__sync_tmp_'||id::text",
        )
        .bind(owner)
        .bind(retained_groups)
        .execute(&mut *tx)
        .await?;
    }
    if !changed.is_empty() {
        // Updating existing entries directly keeps their edits from consuming identity values.
        group_ids.extend(sqlx::query_as::<_, (String, i64)>(
            "with changed as (
                select * from rows from (jsonb_to_recordset($2::jsonb) as (id bigint,external_id text,name text)) with ordinality
             ), renamed as (
                update browser_groups g set name=c.name from changed c where g.user_id=$1 and g.id=c.id
             ) insert into browser_groups(user_id,external_id,name)
             select $1,external_id,name from changed where id is null order by ordinality
             returning external_id,id",
        ).bind(owner).bind(Json(changed)).fetch_all(&mut *tx).await?);
    }
    sync_windows(
        &mut tx,
        owner,
        &desired,
        &group_ids,
        &stored_windows,
        &prefix,
    )
    .await?;
    if !stale_groups.is_empty() {
        sqlx::query(
            "delete from browser_groups g where user_id=$1 and id=any($2)
             and not exists(select 1 from browser_windows w where w.user_id=g.user_id and w.group_id=g.id)",
        ).bind(owner).bind(stale_groups).execute(&mut *tx).await?;
    }
    let output = groups(&mut tx, session).await?;
    tx.commit().await?;
    Reply::serialized(&output)
}

async fn sync_windows(
    db: &mut PgConnection,
    owner: i64,
    groups: &[DesiredGroup<'_>],
    group_ids: &HashMap<String, i64>,
    stored: &[StoredWindow],
    prefix: &str,
) -> Result<(), ApiError> {
    let mut local_names: HashMap<i64, HashSet<String>> = HashMap::new();
    let mut existing = HashMap::new();
    for (id, external, group, name, seq) in stored {
        if let Some(external) = stored_external_id(external) {
            existing.insert(external, (*id, *group, name.as_str(), *seq));
        } else {
            local_names.entry(*group).or_default().insert(name.clone());
        }
    }

    let mut seen = HashSet::new();
    let mut stage = Vec::new();
    let mut changed = Vec::new();
    for group in groups {
        let group_id = group_ids[group.external_id];
        let used = local_names.entry(group_id).or_default();
        for (index, window) in group.windows.iter().enumerate() {
            let external = window.external_id.trim();
            if external.is_empty() || !seen.insert(external) {
                continue;
            }
            let seq = window.seq.max(0);
            let base = visible_name(&window.name, || {
                let number = if seq > 0 { seq } else { (index + 1) as i64 };
                format!("窗口 {number}")
            });
            let name = unique_name(base, seq, external, used);
            let previous = existing.get(external).copied();
            if let Some((id, old_group, old_name, old_seq)) = previous {
                if group_id == old_group && name == old_name {
                    if seq == i64::from(old_seq) {
                        continue;
                    }
                } else {
                    stage.push(id);
                }
            }
            changed.push(DesiredWindow {
                id: previous.map(|(id, _, _, _)| id),
                external_id: external,
                group_id,
                name,
                seq,
            });
        }
    }
    let stale: Vec<i64> = existing
        .iter()
        .filter_map(|(external, entry)| (!seen.contains(external)).then_some(entry.0))
        .collect();
    if !stale.is_empty() {
        sqlx::query("delete from browser_windows where user_id=$1 and id=any($2)")
            .bind(owner)
            .bind(stale)
            .execute(&mut *db)
            .await?;
    }
    if !stage.is_empty() {
        sqlx::query("update browser_windows set name=$3||id::text where user_id=$1 and id=any($2)")
            .bind(owner)
            .bind(stage)
            .bind(prefix)
            .execute(&mut *db)
            .await?;
    }
    if !changed.is_empty() {
        sqlx::query(
            "with changed as (
                select * from rows from (jsonb_to_recordset($2::jsonb) as (
                    id bigint,external_id text,group_id bigint,name text,seq integer
                )) with ordinality
             ), updated as (
                update browser_windows w set group_id=c.group_id,name=c.name,seq=c.seq
                from changed c where w.user_id=$1 and w.id=c.id
             ) insert into browser_windows(user_id,external_id,group_id,name,seq)
             select $1,external_id,group_id,name,seq from changed where id is null order by ordinality",
        ).bind(owner).bind(Json(changed)).execute(db).await?;
    }
    Ok(())
}
