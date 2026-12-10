use std::cell::Cell;

const STATUS: u32 = 0;
const START: u32 = 1;
const STOP: u32 = 2;
const THREADS: u32 = 3;

thread_local! { static RUNNING: Cell<bool> = const { Cell::new(false) }; }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn collection_mount_api();
    fn collection_bind_toolbar(s: *const u8, n: usize, e: *const u8, m: usize, threads: bool);
    fn collection_timer(delay: u32);
    fn collection_set_snapshot(reset: bool);
    fn collection_status(required: bool) -> u32;
    fn collection_sync_cookies();
    fn collection_notice(p: *const u8, len: usize, detail: bool, failed: bool);
    fn collection_source_count() -> usize;
    fn collection_usable_count() -> usize;
    fn collection_dispatch(operation: u32, threads: f64);
}

pub(crate) fn collection_mount() {
    for (selector, event, threads) in [
        (super::TOGGLE, "click", false),
        (super::THREADS, "change", true),
    ] {
        unsafe {
            collection_bind_toolbar(
                selector.as_ptr(),
                selector.len(),
                event.as_ptr(),
                event.len(),
                threads,
            )
        };
    }
    crate::dom::property(super::THREADS, "value", "5");
    unsafe { collection_mount_api() };
}

pub(super) fn remember_running(value: bool) {
    RUNNING.set(value);
}

fn render_snapshot() {
    let status = unsafe { collection_status(false) };
    super::collection_render(status == 1, status == 2);
}

fn notice(message: &str, detail: bool, failed: bool) {
    unsafe { collection_notice(message.as_ptr(), message.len(), detail, failed) };
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_begin_request(operation: u32) -> u64 {
    unsafe { collection_timer(0) };
    super::collection_begin(operation != STATUS)
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_request_resolved(request: u64, authenticated: bool, operation: u32) {
    if !super::collection_current(request, authenticated) {
        return;
    }
    collection_apply_snapshot(true);
    unsafe { collection_sync_cookies() };
    if operation == START && unsafe { collection_status(true) } == 1 {
        notice("启动采集成功", true, false);
    } else if operation == STOP {
        notice("停止采集成功", false, false);
    }
    let status = unsafe { collection_status(true) };
    let delay = super::collection_poll_delay(status == 1, status == 2);
    if delay != 0 {
        unsafe { collection_timer(delay) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_request_failed(request: u64, authenticated: bool) {
    if super::collection_current(request, authenticated) {
        render_snapshot();
        notice("启动采集失败", true, true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_apply_snapshot(authenticated: bool) {
    if authenticated {
        unsafe { collection_set_snapshot(false) };
        render_snapshot();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_leave() {
    collection_begin_request(STATUS);
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_reset() {
    collection_leave();
    unsafe { collection_set_snapshot(true) };
    render_snapshot();
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_toggle() {
    if RUNNING.get() {
        unsafe { collection_dispatch(STOP, 0.0) };
    } else if unsafe { collection_source_count() } == 0 {
        notice("请先点击账号页面的【CK 管理】按钮添加 CK", false, true);
    } else if unsafe { collection_usable_count() } == 0 {
        notice(
            "可用 CK 数量为 0，请先在 CK 管理中检查填写的 CK",
            false,
            true,
        );
    } else {
        unsafe { collection_dispatch(START, 0.0) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_threads(value: f64) {
    unsafe { collection_dispatch(THREADS, if value.is_nan() { 5.0 } else { value }) };
}
