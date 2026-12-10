use std::cell::Cell;

thread_local! { static VERSION: Cell<u64> = const { Cell::new(0) }; }
const INTERVAL_MS: u32 = 5_000;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn schedule_poll_timer(milliseconds: u32);
    fn schedule_poll_message(failed: bool, fallback: *const u8, len: usize);
    fn schedule_poll_render(cached: bool);
    fn schedule_poll_fetch(request: u64, method: *const u8, len: usize);
    fn schedule_poll_active() -> bool;
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_poll_version() -> u64 {
    VERSION.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_poll_invalidate() {
    VERSION.update(|v| v.wrapping_add(1));
}

pub(super) fn reschedule_after_write() {
    schedule_poll_invalidate();
    unsafe {
        schedule_poll_timer(if schedule_poll_active() {
            INTERVAL_MS
        } else {
            0
        })
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_poll_begin(active: bool, busy: bool) -> bool {
    unsafe { schedule_poll_timer(0) };
    if !active {
        return false;
    }
    schedule_poll_invalidate();
    if busy {
        unsafe { schedule_poll_timer(INTERVAL_MS) };
        return false;
    }
    let method = "listTaskSchedules";
    unsafe { schedule_poll_fetch(VERSION.get(), method.as_ptr(), method.len()) };
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_poll_current(request: u64, active: bool) -> bool {
    active && VERSION.get() == request
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_poll_result(request: u64, active: bool, busy: bool, failed: bool) {
    if !schedule_poll_current(request, active) || (busy && !failed) {
        return;
    }
    let fallback = if failed {
        "定时任务读取失败"
    } else {
        ""
    };
    unsafe {
        schedule_poll_message(failed, fallback.as_ptr(), fallback.len());
        schedule_poll_render(failed);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_poll_finish(request: u64, active: bool) {
    if schedule_poll_current(request, active) {
        unsafe { schedule_poll_timer(INTERVAL_MS) };
    }
}
