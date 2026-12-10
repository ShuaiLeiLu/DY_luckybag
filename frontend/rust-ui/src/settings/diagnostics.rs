#[derive(Clone, Copy)]
enum Kind {
    Toggle(bool),
    Seconds,
    Action,
}

use Kind::*;

const FIELDS: &[(&str, &str, Kind)] = &[
    (
        "#close-browser-after-draw",
        "closeBrowserAfterBagOpen",
        Toggle(false),
    ),
    (
        "#retry-on-start-browser-error",
        "retryOnStartBrowserError",
        Toggle(true),
    ),
    (
        "#close-browser-when-no-match",
        "closeBrowserWhenNoMatch",
        Toggle(false),
    ),
    ("[data-auto-pause-live]", "autoPauseLive", Toggle(true)),
    (
        "#lottery-find-timeout",
        "lotteryFindTimeoutSeconds",
        Seconds,
    ),
    (
        "#lottery-room-load-timeout",
        "lotteryRoomLoadTimeoutSeconds",
        Seconds,
    ),
    ("#red-bag-find-timeout", "redBagFindTimeoutSeconds", Seconds),
    (
        "#red-bag-room-load-timeout",
        "redBagRoomLoadTimeoutSeconds",
        Seconds,
    ),
    ("#live-captcha-action", "captchaAction", Action),
    ("#live-muted-action", "mutedAccountAction", Action),
    ("#live-offline-action", "offlineAction", Action),
    (
        "#live-missing-lottery-action",
        "missingLotteryAction",
        Action,
    ),
    (
        "#lottery-insufficient-balance-action",
        "insufficientBalanceAction",
        Action,
    ),
    (
        "#red-bag-insufficient-balance-action",
        "redBagInsufficientBalanceAction",
        Action,
    ),
    ("#tag-captcha", "tagOnCaptcha", Toggle(true)),
    ("#tag-muted", "tagOnMutedAccount", Toggle(true)),
    ("#tag-offline", "tagOnOffline", Toggle(true)),
    ("#tag-missing-lottery", "tagOnMissingLottery", Toggle(true)),
    (
        "#tag-insufficient-balance",
        "tagOnInsufficientBalance",
        Toggle(true),
    ),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn diagnostics_bind(index: usize, selector: *const u8, n: usize, key: *const u8, m: usize);
    fn diagnostics_read_bool(index: usize) -> i32;
    fn diagnostics_read_number(index: usize) -> f64;
    fn diagnostics_accepts_option(index: usize) -> bool;
    fn diagnostics_check(index: usize, checked: bool);
    fn diagnostics_show_value(index: usize, use_saved: bool, fallback: *const u8, n: usize);
    fn diagnostics_store_bool(index: usize, value: bool);
    fn diagnostics_store_number(index: usize, value: f64);
    fn diagnostics_store_choice(index: usize);
    fn diagnostics_remove(index: usize);
    fn diagnostics_error(p: *const u8, n: usize);
    fn diagnostics_disable_inputs(disabled: bool);
    fn diagnostics_restore_enabled(
        value: bool,
        original_error: bool,
        fallback: *const u8,
        n: usize,
    );
    fn diagnostics_fetch(method: *const u8, len: usize, request: u64);
    fn diagnostics_set_enabled(value: bool);
    fn diagnostics_save_enabled(
        method: *const u8,
        len: usize,
        revision: u64,
        session: u64,
        value: bool,
    );
}

thread_local! {
    static LOADED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ENABLE_WRITE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

pub(super) fn begin_read() {
    if !LOADED.get() {
        unsafe { diagnostics_disable_inputs(true) };
    }
}

pub(super) fn reset() {
    LOADED.set(false);
    unsafe { diagnostics_disable_inputs(true) };
}

pub(super) fn diagnostics_loaded() {
    LOADED.set(true);
    unsafe { diagnostics_disable_inputs(false) };
}

#[unsafe(no_mangle)]
pub extern "C" fn diagnostics_start_read() {
    let request = super::settings_read_diagnostics();
    let method = "getDiagnostics";
    unsafe { diagnostics_fetch(method.as_ptr(), method.len(), request) };
}

pub(super) fn change_enabled(requested: bool) {
    ENABLE_WRITE.update(|revision| revision.wrapping_add(1));
    let revision = ENABLE_WRITE.get();
    let session = super::settings_session();
    let method = "saveDiagnostics";
    unsafe {
        diagnostics_set_enabled(requested);
        diagnostics_save_enabled(method.as_ptr(), method.len(), revision, session, requested);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn diagnostics_enable_failed(
    revision: u64,
    session: u64,
    authenticated: bool,
    requested: bool,
    checked: bool,
    has_message: bool,
) {
    // A later change or a new account now owns the checkbox.
    if revision == ENABLE_WRITE.get()
        && super::settings_session_current(session, authenticated)
        && checked == requested
    {
        let fallback = "保存开发者选项失败";
        unsafe {
            diagnostics_restore_enabled(!requested, has_message, fallback.as_ptr(), fallback.len())
        };
    }
}

fn valid_seconds(value: f64) -> bool {
    (1.0..=300.0).contains(&value) && value.trunc() == value
}

#[unsafe(no_mangle)]
pub extern "C" fn diagnostics_bind_fields() {
    for (index, &(selector, key, _)) in FIELDS.iter().enumerate() {
        unsafe {
            diagnostics_bind(
                index,
                selector.as_ptr(),
                selector.len(),
                key.as_ptr(),
                key.len(),
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn diagnostics_render(enabled: bool) {
    for (index, &(_, _, kind)) in FIELDS.iter().enumerate() {
        match kind {
            Toggle(default) => {
                let value = unsafe { diagnostics_read_bool(index) };
                unsafe { diagnostics_check(index, if default { value != 0 } else { value == 1 }) };
            }
            Seconds => unsafe {
                diagnostics_show_value(
                    index,
                    valid_seconds(diagnostics_read_number(index)),
                    "".as_ptr(),
                    0,
                );
            },
            Action => {
                let fallback = "stop-close";
                unsafe {
                    diagnostics_show_value(
                        index,
                        diagnostics_accepts_option(index),
                        fallback.as_ptr(),
                        fallback.len(),
                    )
                };
            }
        }
    }
    if enabled {
        crate::dom::boolean("#developer-options", "hidden", false);
    }
    crate::dom::boolean("#show-account-diagnostics", "checked", enabled);
}

#[unsafe(no_mangle)]
pub extern "C" fn diagnostics_change(index: usize, checked: bool, empty: bool, number: f64) {
    let Some(&(_, _, kind)) = FIELDS.get(index) else {
        return;
    };
    match kind {
        Toggle(_) => unsafe {
            diagnostics_store_bool(index, checked);
            diagnostics_check(index, checked);
        },
        Action => unsafe { diagnostics_store_choice(index) },
        Seconds if empty => unsafe { diagnostics_remove(index) },
        Seconds if valid_seconds(number) => unsafe { diagnostics_store_number(index, number) },
        Seconds => {
            let message = "超时时间须为 1–300 的整数秒";
            unsafe { diagnostics_error(message.as_ptr(), message.len()) };
        }
    }
}
