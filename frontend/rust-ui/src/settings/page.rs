#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn settings_fetch_preference(method: *const u8, len: usize, kind: u32, quiet: bool);
    fn settings_apply_sounds();
    fn settings_apply_notification_form();
    fn settings_apply_unbind_rules();
    fn settings_register_page();
    fn settings_bind_account_cards();
    fn settings_page_listen(p: *const u8, n: usize, event: *const u8, m: usize, index: usize);
    fn settings_register_reset();
    fn settings_clear_tags_dialog(
        t: *const u8,
        n: usize,
        ok: *const u8,
        m: usize,
        cancel: *const u8,
        k: usize,
    );
    fn settings_removed_notice(
        p: *const u8,
        n: usize,
        suffix: *const u8,
        m: usize,
        show_count: bool,
    );
}

const SOUNDS: u32 = 0;
const NOTIFICATION_FORM: u32 = 1;
const UNBIND_RULES: u32 = 2;

#[unsafe(no_mangle)]
pub extern "C" fn settings_read_preference(kind: u32, signed_in: bool) {
    let (method, quiet) = match kind {
        SOUNDS if signed_in => ("getNotificationSettings", true),
        NOTIFICATION_FORM => ("getNotificationSettings", false),
        UNBIND_RULES => ("unbindRule", true),
        _ => return,
    };
    unsafe { settings_fetch_preference(method.as_ptr(), method.len(), kind, quiet) };
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_preference_received(kind: u32, session: u64, signed_in: bool) {
    if !super::settings_session_current(session, signed_in) {
        return;
    }
    unsafe {
        match kind {
            SOUNDS => settings_apply_sounds(),
            NOTIFICATION_FORM => settings_apply_notification_form(),
            UNBIND_RULES => settings_apply_unbind_rules(),
            _ => (),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_mount() {
    super::drawer::settings_bind_drawer();
    unsafe { settings_register_page() };
    for (index, (id, event)) in [
        ("feishu-daily-report", "change"),
        ("show-account-diagnostics", "change"),
        ("clear-exception-tags", "click"),
    ]
    .into_iter()
    .enumerate()
    {
        unsafe { settings_page_listen(id.as_ptr(), id.len(), event.as_ptr(), event.len(), index) };
    }
    unsafe { settings_bind_account_cards() };
    super::diagnostics::diagnostics_bind_fields();
    super::forms::settings_bind_forms();
    unsafe { settings_register_reset() };
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_page_event(index: usize, checked: bool) {
    match index {
        0 => super::settings_daily(true, checked),
        1 => super::diagnostics::change_enabled(checked),
        2 => {
            let title = "确定删除所有异常标签？";
            let ok = "删除";
            let cancel = "取消";
            unsafe {
                settings_clear_tags_dialog(
                    title.as_ptr(),
                    title.len(),
                    ok.as_ptr(),
                    ok.len(),
                    cancel.as_ptr(),
                    cancel.len(),
                )
            };
        }
        _ => (),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_tags_removed(current: bool, removed: f64) {
    if current {
        let label = if removed > 0.0 {
            "已删除所有异常标签（"
        } else {
            "已删除所有异常标签"
        };
        let suffix = " 个）";
        unsafe {
            settings_removed_notice(
                label.as_ptr(),
                label.len(),
                suffix.as_ptr(),
                suffix.len(),
                removed > 0.0,
            )
        };
    }
}
