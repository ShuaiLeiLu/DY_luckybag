use super::{editor, poll};
use crate::dom::boolean;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn schedule_edit_groups();
    fn schedule_edit_templates();
    fn schedule_refresh_groups();
    fn schedule_refresh_plans();
    fn schedule_clear_records();
    fn schedule_clear_list();
    fn schedule_edit_blank();
    fn schedule_cancel_timer();
    fn schedule_bind_page_control(
        id: *const u8,
        n: usize,
        name: *const u8,
        len: usize,
        action: usize,
    );
    fn schedule_bind_filters();
    fn schedule_bind_modal();
    fn schedule_register_reset();
    fn schedule_submit_prevent();
    fn schedule_submit_draft();
    fn schedule_clear_load_message();
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_edit_page(editing: bool, enabled: bool) {
    editor::schedule_load(editing, enabled);
    unsafe {
        schedule_edit_groups();
        schedule_edit_templates();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_open_page() {
    editor::schedule_modal(true);
    unsafe { schedule_refresh_groups() };
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_open_editor(editing: bool, enabled: bool) {
    schedule_edit_page(editing, enabled);
    schedule_open_page();
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_reset_page() {
    editor::schedule_session_reset();
    unsafe { schedule_cancel_timer() };
    poll::schedule_poll_invalidate();
    unsafe {
        schedule_clear_records();
        schedule_clear_load_message();
        schedule_clear_list();
    }
    boolean("#task-schedules-empty", "hidden", false);
    editor::schedule_modal(false);
    unsafe { schedule_edit_blank() };
}

fn listen(id: &str, event: &str, index: usize) {
    unsafe {
        schedule_bind_page_control(id.as_ptr(), id.len(), event.as_ptr(), event.len(), index)
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_bind_page() {
    unsafe { schedule_bind_filters() };
    listen("new-task-schedule", "click", 0);
    listen("retry-task-schedules", "click", 1);
    unsafe { schedule_bind_modal() };
    listen("task-schedule-form", "submit", 2);
    unsafe { schedule_register_reset() };
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_page_event(action: usize, busy: bool) {
    match action {
        0 if !busy => {
            unsafe { schedule_edit_blank() };
            schedule_open_page();
        }
        1 => unsafe {
            schedule_clear_load_message();
            schedule_refresh_plans();
            schedule_refresh_groups();
        },
        2 => unsafe {
            schedule_submit_prevent();
            if !busy {
                schedule_submit_draft();
            }
        },
        _ => (),
    }
}
