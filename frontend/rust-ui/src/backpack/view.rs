use crate::dom::{boolean, property, toggle_class};

const BULK_CLEAR: u32 = 0;
const GROUP_CHANGED: u32 = 1;
const QUERY: u32 = 2;
const STOP: u32 = 3;
const SUMMARY: u32 = 4;
const CHECK_ALL: u32 = 5;
const CHECK_GIFTS: u32 = 6;
const REQUERY: u32 = 7;
const OPEN_WINDOW: u32 = 8;
const OPEN_ROOM: u32 = 9;
const CLEAR_WINDOW: u32 = 10;
const TOGGLE_LOG: u32 = 11;

const EVENTS: &[(&str, &str, u32)] = &[
    ("backpack-room-probe-form", "submit", BULK_CLEAR),
    ("backpack-query-groups", "change", GROUP_CHANGED),
    ("backpack-query-backpack", "click", QUERY),
    ("stop-backpack-room-probe", "click", STOP),
    ("backpack-summary-switch", "click", SUMMARY),
    ("backpack-check-all", "change", CHECK_ALL),
    ("backpack-check-gifts", "change", CHECK_GIFTS),
    ("backpack-detail-requery", "click", REQUERY),
    ("backpack-detail-open-window", "click", OPEN_WINDOW),
    ("backpack-detail-open-room", "click", OPEN_ROOM),
    ("backpack-detail-clean-single", "click", CLEAR_WINDOW),
    ("backpack-clean-toggle", "click", TOGGLE_LOG),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn backpack_view_present() -> bool;
    fn backpack_view_listen(
        id: *const u8,
        len: usize,
        event: *const u8,
        event_len: usize,
        action: u32,
    );
    fn backpack_view_bind_filters();
    fn backpack_view_render_groups();
    fn backpack_view_render_accounts();
    fn backpack_view_register();
    fn backpack_view_prevent_default();
    fn backpack_view_checked_count() -> usize;
    fn backpack_view_busy() -> bool;
    fn backpack_view_concurrency() -> f64;
    fn backpack_view_clear(index: usize, one: bool, concurrency: f64);
    fn backpack_view_selected_groups() -> usize;
    fn backpack_view_group_windows() -> usize;
    fn backpack_view_query(index: usize, one: bool);
    fn backpack_view_account_count() -> usize;
    fn backpack_view_account_id(index: usize) -> usize;
    fn backpack_view_set_checked(gifts: bool, checked: bool);
    fn backpack_view_log_collapsed() -> bool;
    fn backpack_view_room_length() -> usize;
    fn backpack_view_room_error();
    fn backpack_view_open(
        index: usize,
        room: bool,
        method: *const u8,
        method_len: usize,
        url: *const u8,
        url_len: usize,
    );
    fn backpack_view_decode_open() -> bool;
    fn backpack_view_open_failed(p: *const u8, len: usize);
    fn backpack_view_opened(p: *const u8, len: usize);
    fn backpack_view_action_button(disabled: bool);
    fn backpack_view_action_error(p: *const u8, len: usize);
    fn backpack_view_wipe_accounts();
    fn backpack_view_reset_form();
    fn backpack_view_reset_log();
    fn backpack_view_notice(p: *const u8, len: usize);
}

pub(crate) fn backpack_mount() {
    if !unsafe { backpack_view_present() } {
        return;
    }
    // Set current values so form.reset() continues to use the HTML defaults.
    property("#backpack-room-probe-concurrency", "value", "3");
    boolean("#backpack-room-probe-close", "checked", true);
    for &(id, event, action) in EVENTS {
        unsafe { backpack_view_listen(id.as_ptr(), id.len(), event.as_ptr(), event.len(), action) };
    }
    unsafe {
        backpack_view_bind_filters();
        backpack_view_render_groups();
        backpack_view_render_accounts();
        backpack_view_register();
    }
}

fn selected_account() -> Option<usize> {
    (0..unsafe { backpack_view_account_count() })
        .find(|&i| super::pane::inventory_matches_window(unsafe { backpack_view_account_id(i) }))
}

fn bulk_clear() {
    unsafe { backpack_view_prevent_default() };
    let count = unsafe { backpack_view_checked_count() };
    if count == 0 || unsafe { backpack_view_busy() } {
        return;
    }
    let draft = unsafe { backpack_view_concurrency() };
    let concurrency = if draft.is_nan() || draft == 0.0 {
        3.0
    } else {
        draft
    };
    unsafe { backpack_view_clear(0, false, concurrency.min(count as f64).min(20.0)) };
}

fn group_query() {
    if unsafe { backpack_view_selected_groups() } == 0 || super::ACTION_BUSY.get() {
        return;
    }
    if unsafe { backpack_view_group_windows() } == 0 {
        let message = "所选分组暂无窗口";
        unsafe { backpack_view_notice(message.as_ptr(), message.len()) };
    } else {
        unsafe { backpack_view_query(0, false) };
    }
}

fn open_account(index: usize, room: bool) {
    let (method, url) = if room {
        ("Workspace.OpenAccountRoom", "")
    } else {
        (
            "Workspace.OpenAccountPage",
            "https://www.douyin.com/user/self",
        )
    };
    unsafe {
        backpack_view_open(
            index,
            room,
            method.as_ptr(),
            method.len(),
            url.as_ptr(),
            url.len(),
        )
    };
}

fn detail(action: u32) {
    let Some(index) = selected_account() else {
        return;
    };
    match action {
        REQUERY if !super::ACTION_BUSY.get() => unsafe { backpack_view_query(index, true) },
        CLEAR_WINDOW if !super::ACTION_BUSY.get() => unsafe {
            backpack_view_clear(index, true, 1.0)
        },
        OPEN_WINDOW => open_account(index, false),
        OPEN_ROOM => {
            if super::query::backpack_room_url(unsafe { backpack_view_room_length() }) {
                open_account(index, true);
            } else {
                unsafe { backpack_view_room_error() };
            }
        }
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_view_event(action: u32, checked: bool) {
    match action {
        BULK_CLEAR => bulk_clear(),
        GROUP_CHANGED => super::groups::inventory_group_changed(),
        QUERY => group_query(),
        STOP => super::clear::backpack_request_stop(),
        SUMMARY => {
            super::pane::inventory_select_window(true, 0);
            unsafe { backpack_view_render_accounts() };
        }
        CHECK_ALL | CHECK_GIFTS => unsafe {
            backpack_view_set_checked(action == CHECK_GIFTS, checked);
            backpack_view_render_accounts();
        },
        REQUERY | OPEN_WINDOW | OPEN_ROOM | CLEAR_WINDOW => detail(action),
        TOGGLE_LOG => toggle_class("#backpack-clean-panel", "is-collapsed", !unsafe {
            backpack_view_log_collapsed()
        }),
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_view_row_event(len: usize, detail: bool, checked: bool, summary: bool) {
    if detail {
        super::pane::inventory_select_window(summary, len);
    } else {
        super::sidebar::inventory_set_checked(len, checked);
    }
    unsafe { backpack_view_render_accounts() };
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_view_open_result(view: u64, room: bool, authenticated: bool) {
    if !authenticated || view != super::backpack_view() {
        return;
    }
    let success = unsafe { backpack_view_decode_open() };
    if view != super::backpack_view() {
        return;
    }
    let message = match (success, room) {
        (true, true) => "窗口「{name}」已打开直播间",
        (true, false) => "窗口「{name}」已打开",
        (false, true) => "打开直播间失败",
        (false, false) => "打开窗口失败",
    };
    unsafe {
        if success {
            backpack_view_opened(message.as_ptr(), message.len());
        } else {
            backpack_view_open_failed(message.as_ptr(), message.len());
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_view_begin_action() -> u64 {
    let view = super::backpack_begin_action();
    if view != 0 {
        unsafe { backpack_view_action_button(true) };
    }
    view
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_view_action_failed(view: u64, authenticated: bool) {
    if authenticated && view == super::backpack_view() {
        let message = "操作失败";
        unsafe { backpack_view_action_error(message.as_ptr(), message.len()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_view_finish_action(view: u64) {
    if super::backpack_end_action(view) {
        unsafe {
            backpack_view_action_button(false);
            super::groups::inventory_sync_clean_controls();
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_view_reset() {
    super::backpack_leave();
    unsafe {
        backpack_view_action_button(false);
        backpack_view_wipe_accounts();
    }
    super::pane::inventory_select_window(true, 0);
    super::sidebar::inventory_clear_checked();
    unsafe {
        backpack_view_reset_form();
        backpack_view_reset_log();
        backpack_view_render_accounts();
    }
}
