use std::collections::HashMap;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn grid_view_selected_id(index: usize) -> usize;
    fn grid_view_member_id(index: usize) -> usize;
    fn grid_view_window_id(index: usize) -> usize;
    fn grid_view_draw_window(
        index: usize,
        member: usize,
        has_member: bool,
        label: *const u8,
        len: usize,
    );
    fn grid_view_publish();
    fn grid_view_group_count() -> usize;
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_redraw(windows: usize, members: usize, checked: usize, busy: bool) {
    super::grid_begin();
    for index in 0..checked {
        super::grid_mark(unsafe { grid_view_selected_id(index) });
    }
    let mut members_by_window = HashMap::<Vec<u16>, usize>::with_capacity(members);
    for index in 0..members {
        let len = unsafe { grid_view_member_id(index) };
        members_by_window.insert(crate::web::units(len).collect(), index);
    }
    let mut id = Vec::new();
    let label = " 的任务模板";
    for index in 0..windows {
        let len = unsafe { grid_view_window_id(index) };
        id.clear();
        id.extend(crate::web::units(len));
        let member = members_by_window.get(id.as_slice()).copied();
        unsafe {
            grid_view_draw_window(
                index,
                member.unwrap_or_default(),
                member.is_some(),
                label.as_ptr(),
                label.len(),
            );
        }
    }
    unsafe { grid_view_publish() };
    super::grid_finish(busy, unsafe { grid_view_group_count() });
}
