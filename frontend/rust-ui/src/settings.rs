mod account;
mod audio;
mod diagnostics;
mod drawer;
mod forms;
mod page;
pub(crate) use page::settings_mount;

use crate::dom::{attribute, boolean, property, toggle_class};
use crate::web::units;
use std::cell::Cell;

const TABS: [&str; 3] = ["global", "notifications", "account"];
thread_local! {
    static SESSION: Cell<u64> = const { Cell::new(0) };
    static DIAGNOSTICS: Cell<u64> = const { Cell::new(0) };
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_session() -> u64 {
    SESSION.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_session_current(id: u64, signed_in: bool) -> bool {
    signed_in && SESSION.get() == id
}

fn settings_read_diagnostics() -> u64 {
    diagnostics::begin_read();
    DIAGNOSTICS.update(|id| id.wrapping_add(1));
    DIAGNOSTICS.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_current_diagnostics(id: u64, signed_in: bool) -> bool {
    signed_in && DIAGNOSTICS.get() == id
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_reset() {
    audio::sound_preferences(false, false);
    SESSION.update(|id| id.wrapping_add(1));
    DIAGNOSTICS.update(|id| id.wrapping_add(1));
    account::unbind_rules(true, true);
    diagnostics::reset();
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_drawer(open: bool) {
    boolean("#diagnostics", "hidden", !open);
    boolean("#settings-backdrop", "hidden", !open);
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_tab(tab: i32) {
    for (index, name) in TABS.iter().enumerate() {
        let active = tab == index as i32;
        let button = format!(r#"[data-settings-tab="{name}"]"#);
        toggle_class(&button, "is-active", active);
        attribute(
            &button,
            "aria-selected",
            if active { "true" } else { "false" },
        );
        boolean(
            &format!(r#"[data-settings-panel="{name}"]"#),
            "hidden",
            !active,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_daily(ready: bool, checked: bool) {
    for field in ["#feishu-daily-time", "#feishu-daily-range"] {
        boolean(field, "disabled", !(ready && checked));
    }
}

fn settings_time(len: usize) {
    let time = if len == 5 {
        let mut bytes = [0u8; 5];
        for (value, unit) in bytes.iter_mut().zip(units(5)) {
            *value = u8::try_from(unit).unwrap_or(0);
        }
        Some(bytes)
    } else {
        None
    };
    let value = time.as_ref().filter(|b| {
        matches!(
            &b[..],
            [b'0'..=b'1', b'0'..=b'9', b':', b'0'..=b'5', b'0'..=b'9']
                | [b'2', b'0'..=b'3', b':', b'0'..=b'5', b'0'..=b'9']
        )
    });
    property(
        "#feishu-daily-time",
        "value",
        value
            .and_then(|v| std::str::from_utf8(v).ok())
            .unwrap_or("20:00"),
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_password(old_len: usize, new_len: usize, matches: bool) -> u32 {
    if !(6..=20).contains(&old_len) {
        1
    } else if !(6..=20).contains(&new_len) {
        2
    } else if !matches {
        3
    } else {
        0
    }
}

const NOTIFICATIONS: &[(&str, &str)] = &[
    ("#play-win-sound", "playWinSound"),
    ("#play-error-sound", "playErrorSound"),
    ("#feishu-notify-lottery-win", "notifyLotteryWin"),
    ("#feishu-notify-redbag-win", "notifyRedBagWin"),
    ("#feishu-notify-captcha", "notifyOnCaptcha"),
    ("#feishu-notify-offline", "notifyOnOffline"),
    ("#feishu-notify-muted", "notifyOnMuted"),
    ("#feishu-notify-missing-lottery", "notifyOnMissingLottery"),
    (
        "#feishu-notify-insufficient-balance",
        "notifyOnInsufficientBalance",
    ),
    ("#feishu-notify-schedule-start", "notifyOnScheduleStart"),
    ("#feishu-notify-schedule-end", "notifyOnScheduleEnd"),
    (
        "#feishu-notify-schedule-stats",
        "notifyOnScheduleEndStatistics",
    ),
    ("#feishu-daily-report", "dailyReportEnabled"),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn notification_form_value(s: *const u8, n: usize, key: *const u8, len: usize, render: bool);
    fn notification_range(s: *const u8, n: usize, key: *const u8, len: usize) -> bool;
    fn notification_error(p: *const u8, len: usize);
    fn notification_webhook(key: *const u8, len: usize, start: usize, end: usize) -> u32;
    fn notification_checked(key: *const u8, len: usize) -> bool;
    fn notification_collect(
        selector: *const u8,
        selector_len: usize,
        key: *const u8,
        key_len: usize,
    );
}

fn settings_notification_render() {
    for &(selector, key) in NOTIFICATIONS {
        boolean(selector, "checked", unsafe {
            notification_checked(key.as_ptr(), key.len())
        });
    }
}

fn settings_notification_collect() {
    for &(selector, key) in NOTIFICATIONS {
        unsafe { notification_collect(selector.as_ptr(), selector.len(), key.as_ptr(), key.len()) };
    }
}

const WEBHOOK: &str = "#feishu-notification-webhook";
const WEBHOOK_KEY: &str = "feishuWebhook";
const RANGE: &str = "#feishu-daily-range";
const RANGE_KEY: &str = "dailyReportRange";

fn form_value(selector: &str, key: &str, render: bool) {
    unsafe {
        notification_form_value(
            selector.as_ptr(),
            selector.len(),
            key.as_ptr(),
            key.len(),
            render,
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_notification_form(time_len: usize, win: bool, error: bool) {
    audio::sound_preferences(win, error);
    settings_notification_render();
    form_value(WEBHOOK, WEBHOOK_KEY, true);
    settings_time(time_len);
    if !unsafe {
        notification_range(
            RANGE.as_ptr(),
            RANGE.len(),
            RANGE_KEY.as_ptr(),
            RANGE_KEY.len(),
        )
    } {
        property(RANGE, "value", "today");
    }
    let daily = "dailyReportEnabled";
    settings_notification_ready(true, unsafe {
        notification_checked(daily.as_ptr(), daily.len())
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_notification_draft() {
    let len = crate::dom::input_len(WEBHOOK);
    let (start, end) = crate::web::trimmed_bounds(len);
    let protocol =
        unsafe { notification_webhook(WEBHOOK_KEY.as_ptr(), WEBHOOK_KEY.len(), start, end) };
    let message = match protocol {
        0 => Some("请输入有效的 HTTPS Webhook 地址"),
        2 => Some("Webhook 地址必须使用 HTTPS"),
        _ => None,
    };
    if let Some(message) = message {
        unsafe { notification_error(message.as_ptr(), message.len()) };
        return;
    }
    form_value("#feishu-daily-time", "dailyReportTime", false);
    form_value(RANGE, RANGE_KEY, false);
    settings_notification_collect();
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_notification_ready(ready: bool, daily: bool) {
    for &(selector, _) in NOTIFICATIONS {
        boolean(selector, "disabled", !ready);
    }
    boolean("#feishu-notification-webhook", "disabled", !ready);
    settings_daily(ready, daily);
    boolean(
        "#notification-sounds-form [type=submit]",
        "disabled",
        !ready,
    );
}
