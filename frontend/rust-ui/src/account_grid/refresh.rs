use std::cell::Cell;
use std::collections::BTreeSet;

const CATALOG_SYNC: u32 = 0;
const CATALOG_STORED: u32 = 1;
const LIVE_STATUS: u32 = 2;

thread_local! {
    static CATALOG: Cell<u64> = const { Cell::new(0) };
    static LIVE: Cell<u64> = const { Cell::new(0) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn board_live_timer(delay_ms: u32);
    fn board_live_publish();
    fn board_live_notice(fallback: *const u8, len: usize);
    fn board_live_active() -> bool;
    fn board_store_task();
    fn board_play_task_sounds();
    fn board_update_task_controls();
    fn board_read_authenticated() -> bool;
    fn board_read_send(stage: u32, request: u64, method: *const u8, len: usize);
    fn board_read_decode() -> bool;
    fn board_catalog_has_groups() -> bool;
    fn board_catalog_availability() -> u32;
    fn board_catalog_notice();
    fn board_catalog_status(available: bool, fallback: *const u8, len: usize) -> bool;
    fn board_render_catalog(synced: bool);
    fn board_catalog_visible() -> bool;
    fn board_check_runtime();
    fn board_member_status(index: usize) -> usize;
    fn board_selected_window(index: usize) -> f64;
    fn board_member_window(index: usize) -> f64;
    fn board_member_has_numeric_window(index: usize) -> bool;
    fn board_emit_active_member(index: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn board_catalog_begin() -> u64 {
    CATALOG.update(|n| n.wrapping_add(1));
    CATALOG.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn board_catalog_current(request: u64, authenticated: bool) -> bool {
    authenticated && request == CATALOG.get()
}

fn publish_synced_catalog() {
    let availability = unsafe { board_catalog_availability() };
    let fallback = if availability == 0 {
        "尚未检测"
    } else {
        "连接成功"
    };
    let updated =
        unsafe { board_catalog_status(availability == 2, fallback.as_ptr(), fallback.len()) };
    publish(true, updated);
}

fn publish(synced: bool, status_updated: bool) {
    unsafe {
        board_render_catalog(synced);
        if !status_updated && board_catalog_visible() {
            board_check_runtime();
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_live_version() -> u64 {
    LIVE.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn board_live_begin() -> u64 {
    unsafe { board_live_timer(0) };
    LIVE.update(|n| n.wrapping_add(1));
    LIVE.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn board_live_resume(active: bool) {
    if active {
        unsafe { board_live_timer(1500) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_apply_task_snapshot() {
    unsafe {
        board_store_task();
        board_play_task_sounds();
        board_update_task_controls();
    }
}

fn read_current(stage: u32, request: u64) -> bool {
    let authenticated = unsafe { board_read_authenticated() };
    if stage == LIVE_STATUS {
        authenticated && LIVE.get() == request
    } else {
        board_catalog_current(request, authenticated)
    }
}

fn send(stage: u32, request: u64, method: &str) {
    unsafe { board_read_send(stage, request, method.as_ptr(), method.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn board_refresh_catalog() {
    if unsafe { board_read_authenticated() } {
        send(
            CATALOG_SYNC,
            board_catalog_begin(),
            "Workspace.SyncBrowserCatalog",
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_refresh_live() {
    if unsafe { board_read_authenticated() } {
        send(
            LIVE_STATUS,
            board_live_begin(),
            "Workspace.LiveLotteryRunStatus",
        );
    }
}

fn resume_live(request: u64) {
    if read_current(LIVE_STATUS, request) {
        board_live_resume(unsafe { board_live_active() });
    }
}

fn failed_live(request: u64) {
    if read_current(LIVE_STATUS, request) {
        let fallback = "无法读取直播任务状态。";
        unsafe { board_live_notice(fallback.as_ptr(), fallback.len()) };
        resume_live(request);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_receive_read(stage: u32, request: u64, failed: bool) {
    if !read_current(stage, request) {
        return;
    }
    if stage == CATALOG_STORED {
        if failed {
            unsafe { board_catalog_notice() };
        } else {
            publish(false, false);
        }
        return;
    }
    let decoded = !failed && unsafe { board_read_decode() };
    if !read_current(stage, request) {
        return;
    }
    match stage {
        CATALOG_SYNC => {
            if decoded && unsafe { board_catalog_has_groups() } {
                publish_synced_catalog();
            } else {
                send(CATALOG_STORED, request, "listBrowserGroups");
            }
        }
        LIVE_STATUS if decoded => {
            unsafe { board_live_publish() };
            resume_live(request);
        }
        LIVE_STATUS => failed_live(request),
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_report_read_failure(stage: u32, request: u64) {
    if stage == LIVE_STATUS {
        failed_live(request);
    } else if read_current(stage, request) {
        unsafe { board_catalog_notice() };
    }
}

fn member_active(index: usize) -> bool {
    crate::task_status::task_is_active(unsafe { board_member_status(index) })
}

#[unsafe(no_mangle)]
pub extern "C" fn board_has_active_members(members: usize) -> bool {
    (0..members).any(member_active)
}

// Checked IDs are coerced to Number. Set membership uses SameValueZero.
pub(super) fn numerical_key(value: f64) -> u64 {
    if value == 0.0 {
        0
    } else if value.is_nan() {
        f64::NAN.to_bits()
    } else {
        value.to_bits()
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_collect_active_members(members: usize, selected: usize, restrict: bool) {
    let windows: BTreeSet<_> = (0..selected)
        .map(|index| numerical_key(unsafe { board_selected_window(index) }))
        .collect();
    for index in 0..members {
        let matches = !restrict
            || (unsafe { board_member_has_numeric_window(index) }
                && windows.contains(&numerical_key(unsafe { board_member_window(index) })));
        if matches && member_active(index) {
            unsafe { board_emit_active_member(index) };
        }
    }
}
