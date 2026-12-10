use std::cell::Cell;

thread_local! {
    static SEQUENCE: Cell<u64> = const { Cell::new(0) };
    static ACTIVE: Cell<u64> = const { Cell::new(0) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn operation_busy(value: bool);
    fn operation_acquire_button();
    fn operation_release_button();
    fn operation_status(p: *const u8, len: usize, failed: bool, original: bool);
    fn operation_update_controls();
    fn request_send(method: *const u8, len: usize);
    fn request_is_current() -> bool;
    fn request_reject();
    fn request_decode();
    fn response_expire_session(p: *const u8, len: usize);
    fn response_error(fallback: *const u8, len: usize);
}

pub(crate) fn acquire(busy: bool) -> u64 {
    if busy || ACTIVE.get() != 0 {
        return 0;
    }
    SEQUENCE.update(|id| id.wrapping_add(1).max(1));
    let id = SEQUENCE.get();
    ACTIVE.set(id);
    unsafe { operation_busy(true) };
    id
}

pub(crate) fn owns(id: u64) -> bool {
    id != 0 && ACTIVE.get() == id
}

pub(crate) fn release(id: u64) -> bool {
    if !owns(id) {
        return false;
    }
    ACTIVE.set(0);
    unsafe {
        operation_release_button();
        operation_busy(false);
    }
    true
}

pub(crate) fn cancel() {
    release(ACTIVE.get());
}

#[unsafe(no_mangle)]
pub extern "C" fn operation_begin(busy: bool) -> u64 {
    acquire(busy)
}

#[unsafe(no_mangle)]
pub extern "C" fn operation_start_feedback(has_status: bool) {
    unsafe {
        operation_acquire_button();
        if has_status {
            let label = "正在处理…";
            operation_status(label.as_ptr(), label.len(), false, false);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn operation_failure(id: u64, current: bool, has_message: bool) {
    if current && owns(id) {
        let fallback = "操作失败。";
        unsafe { operation_status(fallback.as_ptr(), fallback.len(), true, has_message) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn operation_finish(id: u64, current: bool) {
    if release(id) && current {
        unsafe { operation_update_controls() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn request_start() {
    let method = "Workspace.Request";
    unsafe { request_send(method.as_ptr(), method.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn request_receive(failed: bool) {
    if unsafe { request_is_current() } {
        if failed {
            unsafe { request_reject() };
        } else {
            unsafe { request_decode() };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn response_decode(code: f64, signed_in: bool) {
    if code == 200.0 {
        return;
    }
    if code == 401.0 && signed_in {
        let label = "会话已过期，请重新登录。";
        unsafe { response_expire_session(label.as_ptr(), label.len()) };
    }
    let fallback = "本地服务请求失败。";
    unsafe { response_error(fallback.as_ptr(), fallback.len()) };
}
