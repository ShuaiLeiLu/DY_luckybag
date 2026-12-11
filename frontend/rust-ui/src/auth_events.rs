use crate::dom::{boolean, focus};
mod session;
mod submission;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn auth_clear_session();
    fn auth_restore_saved();
    fn auth_entry_status(failed: bool);
    fn auth_focus_restored();
    fn auth_register_prefill();
    fn auth_register_status(p: *const u8, n: usize);
    fn auth_register_notice(p: *const u8, n: usize);
    fn auth_write_status(failed: bool, success: bool);
    fn auth_clear_status();
    fn auth_has_entry_controls() -> bool;
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_show_login(has_message: bool, failed: bool) {
    let was_submitting = session::retire_attempt();
    unsafe { auth_clear_session() };
    crate::operations::cancel();
    boolean("#workspace", "hidden", true);
    boolean("#auth", "hidden", false);
    crate::shell::shell_run_resets();
    unsafe {
        auth_switch_tab(false);
        if was_submitting {
            crate::auth_view::web::auth_busy(false, false);
        }
        auth_restore_saved();
        if has_message {
            auth_entry_status(failed);
        }
        auth_focus_restored();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_registration_complete(attempt: u64) -> bool {
    if !session::auth_attempt_current(attempt) {
        return false;
    }
    let status = "注册成功，请直接点击登录";
    let notice = "注册成功，请登录";
    unsafe {
        auth_switch_tab(false);
        auth_register_prefill();
        auth_register_status(status.as_ptr(), status.len());
        auth_register_notice(notice.as_ptr(), notice.len());
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_finish_focus(attempt: u64, registered: bool) {
    if registered && session::auth_attempt_current(attempt) {
        focus("#auth-submit");
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_set_status(tone_len: usize) {
    let failed = crate::web::units(tone_len).eq("error".encode_utf16());
    let success = !failed && crate::web::units(tone_len).eq("success".encode_utf16());
    unsafe { auth_write_status(failed, success) };
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_switch_mode(registering: bool) {
    crate::auth_view::web::auth_set_mode(registering);
    unsafe { auth_clear_status() };
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_focus_ready() {
    if !unsafe { auth_has_entry_controls() } {
        return;
    }
    let user_len = crate::dom::input_len("#username");
    let (start, end) = crate::web::trimmed_bounds(user_len);
    let pass_len = crate::dom::input_len("#password");
    crate::auth_view::web::auth_focus_entry(start != end, pass_len != 0);
}

#[derive(Clone, Copy)]
enum Action {
    Login,
    Register,
    Toggle,
    Forget,
    Reset,
    Input,
    Caps,
    Blur,
    Submit,
}

use Action::*;

const CONTROLS: &[(&str, &str, Action, usize)] = &[
    ("#auth-tab-login", "click", Login, 0),
    ("#auth-tab-register", "click", Register, 0),
    ("#toggle-password-visibility", "click", Toggle, 1),
    ("#toggle-confirm-password-visibility", "click", Toggle, 2),
    ("#remember-password", "change", Forget, 0),
    ("#auth-reset-account", "click", Reset, 0),
    ("#username", "input", Input, 0),
    ("#password", "input", Input, 1),
    ("#confirm-password", "input", Input, 2),
    ("#invite-code", "input", Input, 3),
    ("#password", "keydown", Caps, 0),
    ("#password", "keyup", Caps, 0),
    ("#confirm-password", "keydown", Caps, 0),
    ("#confirm-password", "keyup", Caps, 0),
    ("#password", "blur", Blur, 0),
    ("#auth-form", "submit", Submit, 0),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn auth_bind_control(s: *const u8, n: usize, e: *const u8, m: usize, index: usize);
    fn auth_switch_tab(register: bool);
    fn auth_restore_entry();
    fn auth_has_username() -> bool;
    fn auth_toggle_field(confirm: bool);
    fn auth_forget_password();
    fn auth_request_reset();
    fn auth_input_event(field: usize);
    fn auth_caps_state() -> i32;
    fn auth_submit_event();
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_bind_controls() {
    for (index, &(selector, event, _, _)) in CONTROLS.iter().enumerate() {
        unsafe {
            auth_bind_control(
                selector.as_ptr(),
                selector.len(),
                event.as_ptr(),
                event.len(),
                index,
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn auth_control_event(index: usize, busy: bool, checked: bool) {
    let Some(&(_, _, action, field)) = CONTROLS.get(index) else {
        return;
    };
    match action {
        Login | Register => {
            let register = matches!(action, Register);
            if busy || crate::auth_view::auth_registering() == register {
                return;
            }
            unsafe { auth_switch_tab(register) };
            if register {
                focus(if unsafe { auth_has_username() } {
                    "#password"
                } else {
                    "#username"
                });
            } else {
                unsafe { auth_restore_entry() };
            }
        }
        Toggle => unsafe { auth_toggle_field(field == 2) },
        Forget if !checked => unsafe { auth_forget_password() },
        Forget => (),
        Reset => unsafe { auth_request_reset() },
        Input => unsafe { auth_input_event(field) },
        Caps => match unsafe { auth_caps_state() } {
            0 => boolean("#password-capslock", "hidden", true),
            1 => boolean("#password-capslock", "hidden", false),
            _ => (),
        },
        Blur => boolean("#password-capslock", "hidden", true),
        Submit => unsafe { auth_submit_event() },
    }
}
