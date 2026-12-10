#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn manager_list_row(
        index: usize,
        checked: bool,
        label: *const u8,
        len: usize,
        style: *const u8,
        css_len: usize,
    );
    fn manager_list_empty();
    fn manager_list_commit();
    fn manager_remove_matches(index: usize) -> bool;
    fn manager_keep_record(index: usize);
    fn manager_write_removed();
    fn manager_list_feedback(p: *const u8, len: usize, failed: bool);
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_delete_records(count: usize, selected: bool, target: u32) {
    if manager_remove_records(count, selected, target) {
        unsafe {
            manager_write_removed();
            super::manager_render_records();
            super::manager_refresh_board();
        }
        feedback("删除CK成功", false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_copy_result(success: bool) {
    feedback(
        if success {
            "复制成功"
        } else {
            "复制失败"
        },
        !success,
    );
}

fn feedback(message: &str, failed: bool) {
    unsafe { manager_list_feedback(message.as_ptr(), message.len(), failed) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_draw_records(count: usize) {
    if count == 0 {
        unsafe { manager_list_empty() };
    }
    for index in 0..count {
        let checked = super::manager_key_selected(unsafe { super::manager_row_key(index) });
        let (label, style) = super::status_style(unsafe { super::manager_row_status(index) });
        unsafe {
            manager_list_row(
                index,
                checked,
                label.as_ptr(),
                label.len(),
                style.as_ptr(),
                style.len(),
            )
        };
    }
    unsafe { manager_list_commit() };
    super::manager_summary(count);
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_remove_records(count: usize, selected: bool, target: u32) -> bool {
    if selected && super::manager_selection_count() == 0 {
        return false;
    }
    for index in 0..count {
        let remove = if selected {
            super::manager_key_selected(unsafe { super::manager_row_key(index) })
        } else {
            // The single-row action historically compares the raw key with JS strict equality.
            unsafe { manager_remove_matches(index) }
        };
        if !remove {
            unsafe { manager_keep_record(index) };
        }
    }
    if selected {
        super::manager_clear_selection();
    } else {
        super::manager_change_selection(target, false);
    }
    true
}
