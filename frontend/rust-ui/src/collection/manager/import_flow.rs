use crate::settings::settings_session_current;

const GROUP: u32 = 0;
const CHECK: u32 = 1;
const RESTORE: u32 = 2;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn manager_import_auth() -> bool;
    fn manager_import_started();
    fn manager_import_loading(loading: bool);
    fn manager_import_send(stage: u32, method: *const u8, len: usize);
    fn manager_import_throw(message: *const u8, len: usize);
    fn manager_import_rethrow();
    fn manager_import_decode(restored: bool) -> usize;
    fn manager_import_plan_response(restored: bool) -> usize;
    fn manager_import_apply_check() -> bool;
    fn manager_import_reject_check();
    fn manager_import_commit(recheck: bool) -> usize;
    fn manager_import_render();
    fn manager_import_summary();
    fn manager_import_visible() -> bool;
    fn manager_import_sync();
    fn manager_import_restore_done(count: usize, message: *const u8, len: usize);
    fn manager_import_picked_id(index: usize) -> f64;
    fn manager_import_include_id(id: f64);
    fn manager_import_close_picker();
    fn manager_import_notice(message: *const u8, len: usize, detail: bool, failed: bool);
    fn manager_import_refresh();
}

fn current(session: u64) -> bool {
    settings_session_current(session, unsafe { manager_import_auth() })
}

fn fail(message: &str) {
    unsafe { manager_import_throw(message.as_ptr(), message.len()) };
}

fn current_group(session: u64) -> bool {
    if current(session) {
        return true;
    }
    fail("登录状态已变更");
    false
}

fn loading(active: bool) {
    let busy = super::manager_loading(true, active);
    unsafe { manager_import_loading(busy) };
}

fn send(stage: u32, method: &str) {
    unsafe { manager_import_send(stage, method.as_ptr(), method.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_start_group_import(session: u64, groups: usize, picker: bool) {
    if picker {
        if !current(session) {
            return;
        }
        let mut any = false;
        for index in 0..groups {
            let id = unsafe { manager_import_picked_id(index) };
            if id > 0.0 && id.is_finite() && id.fract() == 0.0 {
                unsafe { manager_import_include_id(id) };
                any = true;
            }
        }
        if !any {
            notice("请选择分组", false, true);
            return;
        }
        unsafe { manager_import_close_picker() };
    } else if groups == 0 {
        fail("请选择分组");
        return;
    }
    if current_group(session) {
        unsafe { manager_import_started() };
        loading(true);
        send(GROUP, "Workspace.ImportCollectionCookiesFromGroups");
    }
}

fn notice(message: &str, detail: bool, failed: bool) {
    unsafe { manager_import_notice(message.as_ptr(), message.len(), detail, failed) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_report_picker_import(
    session: u64,
    failed: bool,
    has_message: bool,
    usable: bool,
) {
    if current(session) {
        if failed {
            notice("导入失败", has_message, true);
        } else {
            notice("", true, !usable);
            unsafe { manager_import_refresh() };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_finish_group_import(session: u64, started: bool) {
    if started && current(session) {
        loading(false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_start_restore_import(session: u64) {
    if current(session) {
        send(RESTORE, "Workspace.TakeAutoImportedCollectionCookies");
    }
}

fn finish_group() {
    if unsafe { manager_import_commit(true) } > 0 {
        unsafe { manager_import_render() };
    }
    unsafe { manager_import_summary() };
}

fn receive_group(session: u64, failed: bool) {
    if failed {
        unsafe { manager_import_rethrow() };
        return;
    }
    if !current_group(session) {
        return;
    }
    unsafe { manager_import_decode(false) };
    if current_group(session) {
        if unsafe { manager_import_plan_response(false) } > 0 {
            send(CHECK, "Workspace.CheckLotteryCookies");
        } else {
            finish_group();
        }
    }
}

fn receive_check(session: u64, failed: bool) {
    if !current_group(session) {
        return;
    }
    let valid = !failed && unsafe { manager_import_apply_check() };
    if !current_group(session) {
        return;
    }
    if !valid {
        unsafe { manager_import_reject_check() };
    }
    finish_group();
}

fn receive_restore(session: u64, failed: bool, scheduled: bool) {
    if failed || !current(session) {
        return;
    }
    if unsafe { manager_import_decode(true) } == 0 || !current(session) {
        return;
    }
    if unsafe { manager_import_plan_response(true) } == 0 {
        return;
    }
    let count = unsafe { manager_import_commit(false) };
    if unsafe { manager_import_visible() } {
        unsafe { manager_import_render() };
    }
    if scheduled {
        unsafe { manager_import_sync() };
    }
    let message = if scheduled {
        format!("定时任务已自动导入 {count} 个采集 CK")
    } else {
        format!("已恢复 {count} 个采集 CK")
    };
    unsafe { manager_import_restore_done(count, message.as_ptr(), message.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_receive_import(stage: u32, session: u64, failed: bool, scheduled: bool) {
    match stage {
        GROUP => receive_group(session, failed),
        CHECK => receive_check(session, failed),
        RESTORE => receive_restore(session, failed, scheduled),
        _ => {}
    }
}
