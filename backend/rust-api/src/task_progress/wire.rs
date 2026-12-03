use chrono::{DateTime, SecondsFormat, TimeZone, Utc};
use serde::{Deserialize, Serializer};
use serde_json::{Value, json};
use sqlx::Error;

use super::Progress;

pub(crate) type TaskWithProgress = (Value, Option<Value>);

const PROGRESS_TIMES: &[&str] = &[
    "roundStarted",
    "resumeAt",
    "afterDrawUntil",
    "restStartedAt",
];
const FILL_TIMES: &[&str] = &["startedAt", "roundStarted", "blockedAt", "accountedAt"];

pub(crate) fn task_with_progress((mut task, stored): TaskWithProgress) -> Result<Value, Error> {
    if let Some(mut stored) = stored
        && let Some(progress) = read_progress(&mut stored)?
    {
        task["progress"] = progress_value(&progress, &stored);
    }
    Ok(task)
}

pub(crate) fn progress_value(progress: &Progress, stored: &Value) -> Value {
    let mut value = json!(progress);
    preserve_offsets(stored, &mut value, PROGRESS_TIMES);
    if let Some(fill) = value.get_mut("fill") {
        preserve_offsets(&stored["fill"], fill, FILL_TIMES);
    }
    value
}

pub(crate) fn progress_has_offsets(stored: &Value) -> bool {
    let has_offset = |(fields, name): (&Value, &&str)| {
        fields[*name]
            .as_str()
            .is_some_and(|time| !time.ends_with('Z'))
    };
    PROGRESS_TIMES
        .iter()
        .map(|name| (stored, name))
        .chain(FILL_TIMES.iter().map(|name| (&stored["fill"], name)))
        .any(has_offset)
}

pub(crate) fn read_progress(stored: &mut Value) -> Result<Option<Progress>, Error> {
    if stored.is_null() {
        return Ok(None);
    }
    if !stored.is_object() {
        return Err(Error::Decode("task progress must be a JSON object".into()));
    }
    remove_null_fields(stored);
    Progress::deserialize(&*stored)
        .map(Some)
        .map_err(|error| Error::Decode(Box::new(error)))
}

fn remove_null_fields(value: &mut Value) {
    // Go's JSON decoder leaves scalar fields at their defaults when the input is null.
    if let Some(fields) = value.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
        for value in fields.values_mut() {
            remove_null_fields(value);
        }
    }
}

pub(super) fn serialize_time<S: Serializer>(
    date: &Option<DateTime<Utc>>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    if let Some(date) = date {
        serializer.serialize_str(&format_time(date))
    } else {
        serializer.serialize_str("0001-01-01T00:00:00Z")
    }
}

pub(crate) fn format_time<T: TimeZone>(date: &DateTime<T>) -> String {
    let mut formatted = date.to_rfc3339_opts(SecondsFormat::AutoSi, true);
    if let Some(start) = formatted.find('.') {
        let end = formatted[start + 1..]
            .find(|character: char| !character.is_ascii_digit())
            .expect("an RFC3339 date always has a time zone")
            + start
            + 1;
        let trimmed = formatted[..end].trim_end_matches('0').len();
        if trimmed != end {
            formatted.replace_range(trimmed..end, "");
        }
    }
    formatted
}

fn preserve_offsets(stored: &Value, response: &mut Value, names: &[&str]) {
    for &name in names {
        if let Some(field) = response.get_mut(name)
            && let Some(text) = stored[name].as_str()
            && !text.ends_with('Z')
            && let Ok(date) = DateTime::parse_from_rfc3339(text)
            && field
                .as_str()
                .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
                .is_some_and(|current| current == date)
        {
            *field = Value::String(format_time(&date));
        }
    }
}
