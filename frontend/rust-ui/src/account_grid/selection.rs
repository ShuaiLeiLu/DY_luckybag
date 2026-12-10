#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn grid_selection_disabled(index: usize) -> bool;
    fn grid_set_selection(index: usize, checked: bool, notify: bool);
    fn grid_selection_controls();
    fn grid_selection_class(checked: bool);
    fn grid_write_clipboard(start: usize, end: usize, notice: *const u8, len: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_copy_cell(blocked: bool, len: usize) {
    if blocked {
        return;
    }
    let (start, end) = crate::web::trimmed_bounds(len);
    let matches = |label: &str| crate::web::units(end).skip(start).eq(label.encode_utf16());
    if start == end || matches("-") || matches("暂无数据") {
        return;
    }
    let notice = "复制成功";
    unsafe { grid_write_clipboard(start, end, notice.as_ptr(), notice.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_click_row(interactive: bool, enabled: bool, checked: bool) {
    if !interactive && enabled {
        unsafe { grid_set_selection(0, !checked, true) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_select_all(count: usize, checked: bool) {
    for index in 0..count {
        if !unsafe { grid_selection_disabled(index) } {
            unsafe { grid_set_selection(index, checked, false) };
        }
    }
    unsafe { grid_selection_controls() };
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_selection_changed(name_len: usize, checked: bool, group: bool) {
    let name = if group {
        "task-account-group"
    } else {
        "task-account-window"
    };
    if crate::web::units(name_len).eq(name.encode_utf16()) {
        unsafe {
            if !group {
                grid_selection_class(checked);
            }
            grid_selection_controls();
        }
    }
}
