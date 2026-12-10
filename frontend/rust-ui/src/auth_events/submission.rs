use crate::auth_view::{auth_registering, web};

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn auth_form_clear_status();
    fn auth_form_user() -> usize;
    fn auth_form_password_len() -> usize;
    fn auth_form_confirmation_len() -> usize;
    fn auth_form_password_matches() -> bool;
    fn auth_form_invite() -> usize;
    fn auth_form_confirm_reset(
        title: *const u8,
        len: usize,
        ok: *const u8,
        ok_len: usize,
        cancel: *const u8,
        cancel_len: usize,
    );
    fn auth_form_run(button: *const u8, n: usize, reset: bool);
    fn auth_form_request(action: *const u8, n: usize, kind: u32, attempt: u64);
    fn auth_form_reset_feedback(status: *const u8, n: usize, notice: *const u8, m: usize);
}

#[repr(u32)]
enum Form {
    Login,
    Register,
    Reset,
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_prepare_submission(reset: bool) {
    web::auth_clear_errors();
    unsafe { auth_form_clear_status() };
    let len = unsafe { auth_form_user() };
    let error = crate::credentials(len, crate::web::units(len), unsafe {
        auth_form_password_len()
    });
    if web::auth_show_error(error) {
        return;
    }
    if reset {
        let title = "确认重置登录状态";
        let ok = "确认重置";
        let cancel = "取消";
        unsafe {
            auth_form_confirm_reset(
                title.as_ptr(),
                title.len(),
                ok.as_ptr(),
                ok.len(),
                cancel.as_ptr(),
                cancel.len(),
            )
        };
        return;
    }
    let invite = unsafe { auth_form_invite() };
    if auth_registering() {
        let error = crate::registration(
            unsafe { auth_form_confirmation_len() },
            unsafe { auth_form_password_matches() },
            invite,
            crate::web::units(invite),
        );
        if web::auth_show_error(error) {
            return;
        }
    }
    auth_run_submission(false);
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_run_submission(reset: bool) {
    let id = if reset {
        "auth-reset-account"
    } else {
        "auth-submit"
    };
    unsafe { auth_form_run(id.as_ptr(), id.len(), reset) };
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_start_request(reset: bool) {
    let attempt = super::session::begin_attempt();
    unsafe { auth_form_clear_status() };
    web::auth_busy(true, reset);
    let (command, form) = if reset {
        ("unbindByCredentials", Form::Reset)
    } else if auth_registering() {
        ("register", Form::Register)
    } else {
        ("login", Form::Login)
    };
    unsafe { auth_form_request(command.as_ptr(), command.len(), form as u32, attempt) };
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_reset_complete(attempt: u64) {
    if !super::session::auth_attempt_current(attempt) {
        return;
    }
    let status = "登录状态已重置，请重新登录";
    let notice = "登录状态重置成功，请重新登录";
    unsafe {
        auth_form_reset_feedback(status.as_ptr(), status.len(), notice.as_ptr(), notice.len())
    };
}
