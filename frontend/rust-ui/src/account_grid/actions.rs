use std::collections::BTreeSet;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn grid_action_feedback(p: *const u8, len: usize, failed: bool);
    fn grid_action_redraw();
    fn grid_action_load_windows() -> usize;
    fn grid_remove_id(index: usize) -> usize;
    fn grid_remove_persist();
    fn grid_remove_update_controls();
    fn grid_stop_collect_tasks() -> usize;
    fn grid_stop_checked_id(index: usize) -> usize;
    fn grid_stop_loaded_id(index: usize) -> usize;
    fn grid_stop_mark_local(index: usize);
    fn grid_stop_has_batch() -> bool;
    fn grid_stop_dispatch(batch: bool);
    fn grid_start_remember_editor();
    fn grid_start_template_count() -> usize;
    fn grid_start_window_id(index: usize) -> f64;
    fn grid_start_template_id(index: usize) -> f64;
    fn grid_start_add_account(window: f64, template: f64);
    fn grid_start_validate(index: usize) -> bool;
    fn grid_start_has_draft() -> bool;
    fn grid_start_template_feedback(p: *const u8, len: usize, failed: bool);
    fn grid_start_cookie_count(usable: bool) -> usize;
    fn grid_start_confirm(p: *const u8, len: usize);
    fn grid_start_cancel();
    fn grid_start_send(collecting: bool);
    fn grid_start_publish();
    fn grid_import_error(p: *const u8, len: usize);
}

fn feedback(message: &str, failed: bool) {
    unsafe { grid_action_feedback(message.as_ptr(), message.len(), failed) };
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_remove_allowed(busy: bool, count: usize) -> bool {
    if busy {
        return false;
    }
    if count == 0 {
        feedback("请勾选要移除的窗口", true);
        return false;
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_remove_received(
    authenticated: bool,
    count: usize,
    cleanup_failed: bool,
) -> bool {
    if !authenticated {
        return false;
    }
    for index in 0..count {
        super::workspace::workspace_mark_removed(unsafe { grid_remove_id(index) });
    }
    unsafe {
        grid_remove_persist();
        grid_action_redraw();
        grid_remove_update_controls();
    }
    feedback(&format!("已移除 {count} 个窗口并停止任务"), cleanup_failed);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_stop_selection(checked: usize) {
    if checked == 0 {
        feedback("请勾选窗口", true);
        return;
    }
    if unsafe { grid_stop_collect_tasks() } != 0 {
        unsafe { grid_stop_dispatch(grid_stop_has_batch()) };
        return;
    }

    let ids: BTreeSet<Vec<u16>> = (0..checked)
        .map(|index| crate::web::units(unsafe { grid_stop_checked_id(index) }).collect())
        .collect();
    let mut id = Vec::new();
    for index in 0..unsafe { grid_action_load_windows() } {
        id.clear();
        id.extend(crate::web::units(unsafe { grid_stop_loaded_id(index) }));
        if ids.contains(id.as_slice()) {
            unsafe { grid_stop_mark_local(index) };
        }
    }
    unsafe { grid_action_redraw() };
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_prepare_task_start(checked: usize) -> bool {
    unsafe { grid_start_remember_editor() };
    if unsafe { grid_action_load_windows() } == 0 {
        feedback("请先选择有窗口的分组", true);
        return false;
    }
    if checked == 0 {
        feedback("请勾选窗口", true);
        return false;
    }

    let accounts: Vec<_> = (0..checked)
        .map(|i| unsafe { (grid_start_window_id(i), grid_start_template_id(i)) })
        .collect();
    if accounts
        .iter()
        .any(|&(_, template)| template.is_nan() || template <= 0.0)
    {
        feedback("请先为所选窗口选择任务模板", true);
        return false;
    }
    let templates = unsafe { grid_start_template_count() };
    let mut seen = BTreeSet::new();
    for (window, template) in accounts {
        unsafe { grid_start_add_account(window, template) };
        if !seen.insert(super::refresh::numerical_key(template)) {
            continue;
        }
        if let Some(index) = super::binding::find_template(template, templates) {
            if !unsafe { grid_start_validate(index) } {
                let message = "{name}：{error}";
                unsafe { grid_start_template_feedback(message.as_ptr(), message.len(), true) };
                return false;
            }
            if unsafe { grid_start_has_draft() } {
                let message = "模板「{name}」有未保存的修改，本次启动使用已保存的配置";
                unsafe { grid_start_template_feedback(message.as_ptr(), message.len(), false) };
            }
        }
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_plan_task_start(status_len: usize) -> bool {
    let matches = |value: &str| crate::web::units(status_len).eq(value.encode_utf16());
    let collecting = matches("running") || matches("stopping");
    if !collecting && unsafe { grid_start_cookie_count(true) } == 0 {
        let prompt = if unsafe { grid_start_cookie_count(false) } == 0 {
            "未添加采集 CK，是否继续使用当前运行的账号 CK 进行采集并开始任务？"
        } else {
            "可用采集 CK 为 0，是否继续使用当前运行的账号 CK 进行采集并开始任务？"
        };
        unsafe { grid_start_confirm(prompt.as_ptr(), prompt.len()) };
    }
    collecting
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_dispatch_task_start(collecting: bool, accepted: bool) {
    unsafe {
        if accepted {
            grid_start_send(collecting);
        } else {
            grid_start_cancel();
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_task_start_finished() {
    unsafe { grid_start_publish() };
    super::page::refresh_live_and_collection();
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_import_cookies_check(has_importer: bool, group_count: usize) -> bool {
    let error = if !has_importer {
        "本机采集 CK 导入入口不可用。"
    } else if group_count == 0 {
        "请选择有窗口的分组"
    } else {
        return true;
    };
    unsafe { grid_import_error(error.as_ptr(), error.len()) };
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_import_cookies_result(usable: bool, has_message: bool) -> bool {
    if usable {
        return true;
    }
    let fallback = if has_message {
        ""
    } else {
        "没有导入到可用的采集 CK。"
    };
    unsafe { grid_import_error(fallback.as_ptr(), fallback.len()) };
    false
}
