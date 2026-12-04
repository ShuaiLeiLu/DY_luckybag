#[cfg(not(test))]
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(not(test))]
const MAX_LOG_BYTES: u64 = 1024 * 1024;

#[cfg(not(test))]
static LOG_LOCK: Mutex<()> = Mutex::new(());

#[cfg(not(test))]
fn log_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("TEMP").map(PathBuf::from))?;
    Some(base.join("ZhisuanLocal").join("task-debug.log"))
}

#[cfg(not(test))]
pub(in crate::tasks::runner) fn record(message: impl AsRef<str>) {
    let Some(path) = log_path() else {
        return;
    };
    let Ok(_guard) = LOG_LOCK.lock() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let truncate = fs::metadata(&path).is_ok_and(|meta| meta.len() >= MAX_LOG_BYTES);
    let Ok(mut file) = OpenOptions::new()
        .create(true)
        .write(true)
        .append(!truncate)
        .truncate(truncate)
        .open(&path)
    else {
        return;
    };
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64;
    let timestamp = chrono::DateTime::from_timestamp_millis(ms)
        .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())
        .unwrap_or_else(|| ms.to_string());
    let _ = writeln!(file, "[{timestamp}] {}", message.as_ref());
}

#[cfg(test)]
pub(in crate::tasks::runner) fn record(_message: impl AsRef<str>) {}
