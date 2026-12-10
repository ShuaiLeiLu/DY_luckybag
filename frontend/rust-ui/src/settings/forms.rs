struct Form {
    id: &'static str,
    command: &'static str,
    status: &'static str,
}

const FORMS: &[Form] = &[
    Form {
        id: "account-password-form",
        command: "changePassword",
        status: "account-password-status",
    },
    Form {
        id: "account-invite-form",
        command: "activateInvite",
        status: "",
    },
    Form {
        id: "account-unbind-form",
        command: "unbindDevice",
        status: "",
    },
    Form {
        id: "notification-sounds-form",
        command: "saveNotificationSettings",
        status: "",
    },
    Form {
        id: "diagnostics-form",
        command: "saveDiagnostics",
        status: "",
    },
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn settings_listen_submit(id: *const u8, len: usize, index: usize);
    fn settings_start_submit(
        command: *const u8,
        len: usize,
        status: *const u8,
        status_len: usize,
        index: usize,
        confirm: bool,
    );
    fn settings_payload_field(
        id: *const u8,
        n: usize,
        key: *const u8,
        m: usize,
        trim: bool,
    ) -> usize;
    fn settings_confirm_matches() -> bool;
    fn settings_notification_payload();
    fn settings_diagnostics_payload();
    fn settings_apply_saved_form(notification: bool);
    fn account_notice(p: *const u8, len: usize);
    fn settings_clear_diagnostics_model();
    fn settings_reset_form(id: *const u8, len: usize);
    fn settings_clear_password_status();
    fn settings_show_validation_error() -> bool;
    fn settings_unbind_dialog(
        t: *const u8,
        n: usize,
        ok: *const u8,
        m: usize,
        cancel: *const u8,
        k: usize,
    );
    fn settings_rule_notice(p: *const u8, len: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_bind_forms() {
    for (index, form) in FORMS.iter().enumerate() {
        unsafe { settings_listen_submit(form.id.as_ptr(), form.id.len(), index) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_submit_form(index: usize) {
    if let Some(form) = FORMS.get(index) {
        unsafe {
            settings_start_submit(
                form.command.as_ptr(),
                form.command.len(),
                form.status.as_ptr(),
                form.status.len(),
                index,
                form.command == "unbindDevice",
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_prepare_payload(index: usize) {
    let read = |id: &str, key: &str, trim: bool| unsafe {
        settings_payload_field(id.as_ptr(), id.len(), key.as_ptr(), key.len(), trim)
    };
    match index {
        0 => {
            let old = read("account-old-password", "oldPassword", false);
            let new = read("account-new-password", "newPassword", false);
            super::account::account_password_error(old, new, unsafe { settings_confirm_matches() });
        }
        1 => {
            let password = read("account-invite-password", "password", false);
            let code = read("account-invite-code", "inviteCode", true);
            super::account::account_validate(true, password, code);
        }
        3 => unsafe { settings_notification_payload() },
        4 => unsafe { settings_diagnostics_payload() },
        _ => (),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_submission_received(index: usize, current: bool, has_expiry: bool) {
    match index {
        0 | 1 => super::account::settings_account_saved(index as u32, current, has_expiry),
        3 | 4 => settings_form_saved(index == 3, current),
        _ => (),
    }
}

fn settings_form_saved(notification: bool, current: bool) {
    if current {
        let message = if notification {
            "通知设置已保存"
        } else {
            "全局设置已保存"
        };
        unsafe {
            settings_apply_saved_form(notification);
            account_notice(message.as_ptr(), message.len());
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_prepare_unbind(password_len: usize) {
    super::account::account_validate(false, password_len, 0);
    if unsafe { settings_show_validation_error() } {
        return;
    }
    let title = "解除设备绑定";
    let ok = "确认解绑";
    let cancel = "取消";
    unsafe {
        settings_unbind_dialog(
            title.as_ptr(),
            title.len(),
            ok.as_ptr(),
            ok.len(),
            cancel.as_ptr(),
            cancel.len(),
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_accept_unbind(session: u64, signed_in: bool, confirmed: bool) -> bool {
    confirmed && super::settings_session_current(session, signed_in)
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_unbind_rules_reloaded(session: u64, signed_in: bool) {
    if super::settings_session_current(session, signed_in) {
        let message = "解绑规则已更新，请重新确认";
        unsafe { settings_rule_notice(message.as_ptr(), message.len()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_diagnostics_received(request: u64, signed_in: bool) -> bool {
    if !super::settings_current_diagnostics(request, signed_in) {
        return false;
    }
    unsafe { settings_apply_saved_form(false) };
    super::diagnostics::diagnostics_loaded();
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_reset_page() {
    super::settings_reset();
    unsafe { settings_clear_diagnostics_model() };
    let reset = |id: &str| unsafe { settings_reset_form(id.as_ptr(), id.len()) };
    reset("notification-sounds-form");
    super::settings_notification_ready(false, false);
    for id in [
        "account-password-form",
        "account-invite-form",
        "account-unbind-form",
    ] {
        reset(id);
    }
    unsafe { settings_clear_password_status() };
}
