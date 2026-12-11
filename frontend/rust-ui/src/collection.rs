use crate::dom::{boolean, property, toggle_class};
use std::cell::Cell;
mod confirmation;
mod manager;
mod toolbar;

pub(crate) use manager::manager_mount;
pub(crate) use toolbar::collection_mount;

const THREADS: &str = "#lottery-collection-thread-count";
const TOGGLE: &str = "#lottery-collection-toggle";
const STATUS: &str = "#board-collect-state";
const DOT: &str = "#board-collect-dot";
thread_local! { static GENERATION: Cell<u64> = const { Cell::new(0) }; }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn collection_field(
        selector: *const u8,
        n: usize,
        property: *const u8,
        m: usize,
        field: *const u8,
        k: usize,
        fallback: *const u8,
        f: usize,
    );
    fn collection_thread_label(
        prefix: *const u8,
        n: usize,
        suffix: *const u8,
        m: usize,
        fallback: *const u8,
        f: usize,
    );
    fn collection_cookie_counts();
}

fn field(target: &str, key: &str, source: &str, fallback: &str) {
    unsafe {
        collection_field(
            target.as_ptr(),
            target.len(),
            key.as_ptr(),
            key.len(),
            source.as_ptr(),
            source.len(),
            fallback.as_ptr(),
            fallback.len(),
        )
    };
}

fn collection_render(running: bool, stopping: bool) {
    toolbar::remember_running(running);
    boolean(THREADS, "disabled", running || stopping);
    field(THREADS, "value", "threadCount", "5");
    boolean(TOGGLE, "disabled", stopping);
    property(
        TOGGLE,
        "textContent",
        if running {
            "停止采集"
        } else {
            "开始采集"
        },
    );
    toggle_class(TOGGLE, "primary", !running);
    toggle_class(TOGGLE, "danger", running);
    toggle_class(DOT, "active", running);
    toggle_class(DOT, "error", false);
    if running {
        let prefix = "采集中 · ";
        let suffix = " 个线程";
        let fallback = "5";
        unsafe {
            collection_thread_label(
                prefix.as_ptr(),
                prefix.len(),
                suffix.as_ptr(),
                suffix.len(),
                fallback.as_ptr(),
                fallback.len(),
            )
        };
    } else {
        property(STATUS, "textContent", "未启动");
    }
    field(STATUS, "title", "message", "");
    for (selector, source) in [
        ("#board-collect-scanned", "checked"),
        ("#board-collect-lottery", "lotteryLiveRoomCount"),
        ("#board-collect-redbag", "redBagLiveRoomCount"),
    ] {
        field(selector, "textContent", source, "0");
    }
    unsafe { collection_cookie_counts() };
}

fn collection_begin(command: bool) -> u64 {
    let next = GENERATION.get().wrapping_add(1);
    GENERATION.set(next);
    if command {
        boolean(TOGGLE, "disabled", true);
        boolean(THREADS, "disabled", true);
    }
    next
}

fn collection_current(request: u64, authenticated: bool) -> bool {
    authenticated && GENERATION.get() == request
}

fn collection_poll_delay(running: bool, stopping: bool) -> u32 {
    if running || stopping { 1500 } else { 0 }
}
