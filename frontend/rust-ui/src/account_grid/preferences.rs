use crate::dom::{boolean, property};
use std::cell::Cell;

const INPUT: &str = "#board-task-concurrency";
const SAVE: &str = "#save-board-task-concurrency";
const PIN: &str = "#window-pin";
thread_local! {
    static SAVED: Cell<Option<f64>> = const { Cell::new(None) };
    static REQUEST: Cell<u64> = const { Cell::new(0) };
    static SAVING: Cell<bool> = const { Cell::new(false) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn board_preference_notice(p: *const u8, n: usize, detail: bool, failed: bool);
    fn board_write_concurrency();
    fn board_preference_exists(s: *const u8, n: usize) -> bool;
    fn board_preference_disabled(s: *const u8, n: usize) -> bool;
    fn board_preference_read_number(s: *const u8, n: usize) -> f64;
    fn board_preference_checked(s: *const u8, n: usize) -> bool;
    fn board_preference_listen(s: *const u8, n: usize, e: *const u8, m: usize, action: u32);
    fn board_request_read_concurrency(request: u64);
    fn board_request_save_concurrency(value: f64);
    fn board_request_pin(saving: bool, requested: bool);
}

fn notice(message: &str, detail: bool, failed: bool) {
    unsafe { board_preference_notice(message.as_ptr(), message.len(), detail, failed) }
}

fn present(selector: &str) -> bool {
    unsafe { board_preference_exists(selector.as_ptr(), selector.len()) }
}

fn disabled(selector: &str) -> bool {
    unsafe { board_preference_disabled(selector.as_ptr(), selector.len()) }
}

fn draft() -> f64 {
    unsafe { board_preference_read_number(INPUT.as_ptr(), INPUT.len()) }
}

fn mounted() -> bool {
    present(INPUT) && present(SAVE)
}

fn next_request() -> u64 {
    REQUEST.update(|id| id.wrapping_add(1).max(1));
    REQUEST.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn board_preferences_mount() {
    property(INPUT, "value", "20");
    for (action, (selector, event)) in [(INPUT, "input"), (SAVE, "click"), (PIN, "change")]
        .into_iter()
        .enumerate()
    {
        unsafe {
            board_preference_listen(
                selector.as_ptr(),
                selector.len(),
                event.as_ptr(),
                event.len(),
                action as u32,
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_concurrency_update_controls() {
    if !mounted() {
        return;
    }
    let disabled = disabled(INPUT) || SAVED.get().is_none_or(|value| value == draft());
    boolean(SAVE, "disabled", disabled);
}

#[unsafe(no_mangle)]
pub extern "C" fn board_read_concurrency() {
    if !mounted() || SAVING.get() {
        return;
    }
    let request = next_request();
    SAVED.set(None);
    boolean(INPUT, "disabled", true);
    boolean(SAVE, "disabled", true);
    unsafe { board_request_read_concurrency(request) };
}

#[unsafe(no_mangle)]
pub extern "C" fn board_concurrency_save_begin() -> u64 {
    SAVING.set(true);
    boolean(INPUT, "disabled", true);
    next_request()
}

fn save_concurrency() {
    if !mounted() || disabled(SAVE) {
        return;
    }
    let draft = draft();
    if !(1.0..=200.0).contains(&draft) || draft.fract() != 0.0 {
        notice("同时运行窗口数须为 1–200 的整数", false, true);
        return;
    }
    unsafe { board_request_save_concurrency(draft) };
}

pub(crate) fn read_window_pin() {
    if present(PIN) {
        unsafe { board_request_pin(false, false) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_preference_event(action: u32) {
    match action {
        0 => board_concurrency_update_controls(),
        1 => save_concurrency(),
        2 => {
            let requested = unsafe { board_preference_checked(PIN.as_ptr(), PIN.len()) };
            boolean(PIN, "disabled", true);
            unsafe { board_request_pin(true, requested) };
        }
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_concurrency_current(request: u64, authenticated: bool) -> bool {
    authenticated && request != 0 && REQUEST.get() == request
}

#[unsafe(no_mangle)]
pub extern "C" fn board_concurrency_received(
    request: u64,
    authenticated: bool,
    value: f64,
    defined: bool,
) {
    if !board_concurrency_current(request, authenticated) {
        return;
    }
    SAVED.set(defined.then_some(value));
    unsafe { board_write_concurrency() };
    if SAVING.get() {
        notice("已设置同时运行窗口数为 ", true, false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_concurrency_read_error(
    request: u64,
    authenticated: bool,
    has_message: bool,
) {
    if board_concurrency_current(request, authenticated) {
        notice("无法读取任务调度设置。", has_message, true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_concurrency_finished(request: u64) {
    if request != 0 && REQUEST.get() == request {
        SAVING.set(false);
        boolean(INPUT, "disabled", false);
        board_concurrency_update_controls();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_preferences_reset() {
    next_request();
    SAVING.set(false);
    SAVED.set(None);
    boolean(INPUT, "disabled", true);
    boolean(SAVE, "disabled", true);
}

#[unsafe(no_mangle)]
pub extern "C" fn board_pin_received(
    checked: bool,
    failed: bool,
    requested: bool,
    saving: bool,
    has_message: bool,
) {
    boolean(
        PIN,
        "checked",
        if failed {
            saving && !requested
        } else {
            checked
        },
    );
    if failed && saving {
        notice("设置置顶失败。", has_message, true);
    }
    boolean(PIN, "disabled", false);
}
