const FIELDS: [(&str, i32); 5] = [
    ("deductHours", 2),
    ("minIntervalMinutes", 30),
    ("windowHours", 24),
    ("maxCount", 3),
    ("ruleVersion", 1),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn account_bind_toggles(selector: *const u8, n: usize, event: *const u8, len: usize);
    fn account_fold_siblings(selector: *const u8, n: usize);
    fn account_is_panel(id: *const u8, len: usize) -> bool;
    fn account_load_rules();
    fn unbind_field(key: *const u8, len: usize, default: i32, reset: bool);
    fn unbind_line(selector: *const u8, len: usize, template: *const u8, size: usize);
    fn unbind_deduct_hours() -> f64;
    fn account_error(p: *const u8, len: usize);
    fn account_clear_saved_password();
    fn account_reset_form(p: *const u8, len: usize);
    fn account_update_expiry();
    fn account_notice(p: *const u8, len: usize);
    fn account_require_login(p: *const u8, len: usize);
}

fn line(selector: &str, template: &str) {
    unsafe {
        unbind_line(
            selector.as_ptr(),
            selector.len(),
            template.as_ptr(),
            template.len(),
        )
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn unbind_rules(reset: bool, render: bool) {
    for (key, default) in FIELDS {
        unsafe { unbind_field(key.as_ptr(), key.len(), default, reset) }
    }
    if render {
        line(
            "#unbind-rule-deduct",
            "每次解绑扣除 {deductHours} 小时有效期。",
        );
        line(
            "#unbind-rule-interval",
            "两次解绑至少间隔 {minIntervalMinutes} 分钟。",
        );
        line(
            "#unbind-rule-limit",
            "{windowHours} 小时内最多解绑 {maxCount} 次。",
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn unbind_prompt() {
    let template = if unsafe { unbind_deduct_hours() } > 0.0 {
        "确认解除账号的设备绑定？解绑成功后扣除 {deductHours} 小时有效期，当前登录会话将失效。"
    } else {
        "确认解除账号的设备绑定？解绑成功后不扣除有效期，当前登录会话将失效。"
    };
    line("", template);
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_unbind_is_conflict(code: f64) -> bool {
    code == 409.0
}

#[unsafe(no_mangle)]
pub extern "C" fn account_validate(invite: bool, password_len: usize, code_len: usize) {
    let message = if !(6..=20).contains(&password_len) {
        if invite {
            "密码长度在 6 到 20 个字符"
        } else {
            "请输入当前账号密码"
        }
    } else if invite && !(1..=128).contains(&code_len) {
        "请输入有效的邀请码"
    } else {
        ""
    };
    unsafe { account_error(message.as_ptr(), message.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn account_password_error(old: usize, new: usize, matches: bool) {
    let message = match super::settings_password(old, new, matches) {
        1 => "旧密码长度在 6 到 20 个字符",
        2 => "新密码长度在 6 到 20 个字符",
        3 => "两次输入的新密码不一致",
        _ => "",
    };
    unsafe { account_error(message.as_ptr(), message.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_account_saved(action: u32, current: bool, has_expiry: bool) {
    if !current {
        return;
    }
    let (form, notice) = match action {
        0 => (
            "account-password-form",
            "密码修改成功，请使用新密码重新登录",
        ),
        1 => ("account-invite-form", "邀请码激活成功"),
        2 => ("account-unbind-form", "设备解绑成功，请重新登录"),
        _ => return,
    };
    if action == 0 {
        unsafe { account_clear_saved_password() };
    }
    unsafe { account_reset_form(form.as_ptr(), form.len()) };
    if action == 1 {
        if has_expiry {
            unsafe { account_update_expiry() };
        }
    } else {
        super::settings_drawer(false);
    }
    unsafe { account_notice(notice.as_ptr(), notice.len()) };
    if action != 1 {
        unsafe { account_require_login(notice.as_ptr(), notice.len()) };
    }
}

const CARDS: &str = ".account-settings-card";

#[unsafe(no_mangle)]
pub extern "C" fn account_bind_cards() {
    let event = "toggle";
    unsafe { account_bind_toggles(CARDS.as_ptr(), CARDS.len(), event.as_ptr(), event.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn account_toggle_card(open: bool, authenticated: bool) {
    if !open {
        return;
    }
    let panel = "account-unbind-panel";
    let load_rules = authenticated && unsafe { account_is_panel(panel.as_ptr(), panel.len()) };
    unsafe { account_fold_siblings(CARDS.as_ptr(), CARDS.len()) };
    if load_rules {
        unsafe { account_load_rules() };
    }
}
