use std::collections::BTreeSet;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn grid_binding_template_id(index: usize) -> f64;
    fn grid_binding_count() -> usize;
    fn grid_binding_capture_template(index: usize);
    fn grid_binding_edit_template(index: usize);
    fn grid_binding_restore_select();
    fn grid_binding_update_window();
    fn grid_binding_read_cache();
    fn grid_binding_cache_window(index: usize);
    fn grid_binding_write_cache();
    fn grid_binding_sync_template();
    fn grid_binding_window_id(index: usize) -> f64;
    fn grid_binding_member_count() -> usize;
    fn grid_binding_scope_window(index: usize) -> f64;
    fn grid_binding_scope_template(index: usize) -> f64;
    fn grid_binding_emit_scope(window: f64, template: f64);
    fn grid_binding_refresh(window: bool);
    fn grid_binding_feedback(p: *const u8, len: usize, failed: bool);
}

fn feedback(text: &str, failed: bool) {
    unsafe { grid_binding_feedback(text.as_ptr(), text.len(), failed) };
}

pub(super) fn find_template(template: f64, templates: usize) -> Option<usize> {
    (0..templates).find(|&index| unsafe { grid_binding_template_id(index) } == template)
}

fn capture_template(template: f64, templates: usize) {
    if let Some(index) = find_template(template, templates) {
        unsafe { grid_binding_capture_template(index) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_binding_edit(busy: bool, template: f64, templates: usize) {
    if !busy {
        if let Some(index) = find_template(template, templates) {
            unsafe { grid_binding_edit_template(index) };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_binding_begin(window: bool, template: f64, templates: usize) -> bool {
    if template == 0.0 || template.is_nan() {
        if window {
            unsafe { grid_binding_restore_select() };
        } else {
            feedback("请先选择任务模板", true);
        }
        return false;
    }
    if unsafe { grid_binding_count() } == 0 {
        feedback("请勾选需要分配模板的窗口", true);
        return false;
    }
    if !window {
        capture_template(template, templates);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_binding_applied(
    window: bool,
    template: f64,
    count: usize,
    templates: usize,
) {
    if window {
        capture_template(template, templates);
        unsafe { grid_binding_update_window() };
    }
    unsafe { grid_binding_read_cache() };
    for index in 0..count {
        unsafe { grid_binding_cache_window(index) };
    }
    unsafe {
        grid_binding_write_cache();
        grid_binding_sync_template();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_binding_needs_scope(window: bool, updated: usize, queued: usize) -> bool {
    !window && (updated > 0 || queued > 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_binding_collect_scope(
    status_len: usize,
    assigned: usize,
    template: f64,
) -> bool {
    let matches = |value: &str| crate::web::units(status_len).eq(value.encode_utf16());
    if !matches("running") && !matches("stopping") {
        return false;
    }

    let windows: BTreeSet<_> = (0..assigned)
        .map(|i| super::refresh::numerical_key(unsafe { grid_binding_window_id(i) }))
        .collect();
    let mut emitted = false;
    for index in 0..unsafe { grid_binding_member_count() } {
        let window = unsafe { grid_binding_scope_window(index) };
        if window.is_nan() || window <= 0.0 {
            continue;
        }
        let selected = if windows.contains(&super::refresh::numerical_key(window)) {
            template
        } else {
            unsafe { grid_binding_scope_template(index) }
        };
        if selected > 0.0 {
            unsafe { grid_binding_emit_scope(window, selected) };
            emitted = true;
        }
    }
    emitted
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_binding_refresh_view(window: bool) {
    unsafe { grid_binding_refresh(window) };
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_binding_finished(window: bool, count: usize, updated: usize) {
    if !window {
        let mut message = format!("已将“{{template}}”分配给 {count} 个窗口");
        if updated > 0 {
            use std::fmt::Write;
            let _ = write!(message, "，{updated} 个任务窗口已立即更新");
        }
        feedback(&message, false);
    }
}
