use crate::auth_view::web::auth_password_visible;
use crate::dom::{boolean, property};
use std::cell::Cell;

thread_local! {
    static ATTEMPT: Cell<u64> = const { Cell::new(0) };
    static SUBMITTING: Cell<bool> = const { Cell::new(false) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn auth_persist_login();
    fn auth_set_account(key: *const u8, len: usize);
    fn auth_check_runtime();
    fn auth_refresh_ad();
    fn auth_check_time();
    fn auth_refresh_audio();
    fn auth_sync_arrangement();
    fn auth_open_page(p: *const u8, len: usize);
    fn auth_has_template_store() -> bool;
    fn auth_cached_templates() -> usize;
    fn auth_render_cached_templates();
    fn auth_template_warning(p: *const u8, len: usize, use_error: bool);
    fn auth_forget_rejected_login();
    fn auth_sync_collection(attempt: u64, method: *const u8, len: usize);
    fn auth_decode_collection_sync();
    fn auth_refresh_login_templates(attempt: u64);
}

fn advance_attempt() -> u64 {
    ATTEMPT.update(|id| id.wrapping_add(1).max(1));
    ATTEMPT.get()
}

pub(super) fn begin_attempt() -> u64 {
    SUBMITTING.set(true);
    advance_attempt()
}

pub(super) fn retire_attempt() -> bool {
    advance_attempt();
    SUBMITTING.replace(false)
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_attempt_current(attempt: u64) -> bool {
    attempt != 0 && ATTEMPT.get() == attempt
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_finish_submission(attempt: u64) {
    if auth_attempt_current(attempt) && SUBMITTING.replace(false) {
        crate::auth_view::web::auth_busy(false, false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_rejected_login(
    attempt: u64,
    error_code: f64,
    saved_user: bool,
    saved_password: bool,
) {
    if auth_attempt_current(attempt) && error_code == 401.0 && saved_user && saved_password {
        unsafe { auth_forget_rejected_login() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_receive_login(attempt: u64) {
    if auth_attempt_current(attempt) {
        let method = "Workspace.SetScheduledCollectionCookies";
        unsafe { auth_sync_collection(attempt, method.as_ptr(), method.len()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_receive_collection_sync(attempt: u64) {
    if !auth_attempt_current(attempt) {
        return;
    }
    unsafe { auth_decode_collection_sync() };
    if auth_attempt_current(attempt) && enter_workspace() && auth_attempt_current(attempt) {
        unsafe { auth_refresh_login_templates(attempt) };
    }
}

fn enter_workspace() -> bool {
    unsafe { auth_persist_login() };
    property("#password", "value", "");
    auth_password_visible(false, false);
    let prefix = "zhisuan-task-templates:";
    unsafe { auth_set_account(prefix.as_ptr(), prefix.len()) };
    boolean("#auth", "hidden", true);
    boolean("#workspace", "hidden", false);
    let page = "task-board";
    unsafe {
        auth_check_runtime();
        auth_refresh_ad();
        auth_check_time();
        auth_refresh_audio();
        auth_sync_arrangement();
        auth_open_page(page.as_ptr(), page.len());
        crate::account_grid::board_read_concurrency();
        if !auth_has_template_store() {
            return false;
        }
        if auth_cached_templates() != 0 {
            auth_render_cached_templates();
        }
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_template_refresh_result(
    attempt: u64,
    rejected: bool,
    cache_fallback: bool,
    authenticated: bool,
    has_error: bool,
) {
    if !authenticated || !auth_attempt_current(attempt) {
        return;
    }
    let message = if rejected {
        "任务模板同步失败"
    } else if cache_fallback {
        "任务模板同步失败，当前使用本地缓存"
    } else {
        return;
    };
    unsafe { auth_template_warning(message.as_ptr(), message.len(), rejected && has_error) };
}
