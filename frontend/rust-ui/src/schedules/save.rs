use crate::operations;
use crate::web::ViewText;
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Save {
    id: u64,
    was_running: bool,
    same_target: bool,
}

thread_local! { static PENDING: Cell<Option<Save>> = const { Cell::new(None) }; }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn schedule_save_acquire();
    fn schedule_save_error(fallback: *const u8, len: usize, original: bool);
    fn schedule_save_release(refresh: bool);
    fn schedule_save_render(text: *const u8, length: usize, warning: bool);
    fn schedule_save_close();
    fn schedule_edit_blank();
    fn schedule_save_list();
    fn schedule_save_matches(index: usize, editing: bool) -> bool;
    fn schedule_saved_state(index: usize) -> usize;
    fn schedule_previous_match(index: usize) -> bool;
    fn schedule_previous_state(index: usize) -> usize;
    fn schedule_save_groups(index: usize, previous: bool) -> usize;
    fn schedule_save_group_id(index: usize) -> usize;
    fn schedule_save_template(index: usize, previous: bool) -> usize;
    fn schedule_save_request(id: u64, method: *const u8, len: usize);
}

fn same_target(index: usize) -> bool {
    // Previously, groups were compared as comma-delimited text, in input order.
    let groups = |previous| {
        let count = unsafe { schedule_save_groups(index, previous) };
        let mut text = ViewText::default();
        text.join(count, ",", |i| unsafe { schedule_save_group_id(i) });
        text.0
    };
    if groups(true) != groups(false) {
        return false;
    }
    let len = unsafe { schedule_save_template(index, true) };
    let previous: Vec<_> = crate::web::units(len).collect();
    let len = unsafe { schedule_save_template(index, false) };
    crate::web::units(len).eq(previous)
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_submit_save(
    busy: bool,
    authenticated: bool,
    editing: bool,
    known: usize,
) {
    if busy || !authenticated || PENDING.get().is_some() {
        return;
    }
    let previous = if editing {
        (0..known).find(|&index| unsafe { schedule_previous_match(index) })
    } else {
        None
    };
    let running = previous
        .is_some_and(|index| super::schedule_is_running(unsafe { schedule_previous_state(index) }));
    let id = schedule_save_begin(busy, running, same_target(previous.unwrap_or(known)));
    if id != 0 {
        let method = "saveTaskSchedule";
        unsafe { schedule_save_request(id, method.as_ptr(), method.len()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_save_begin(busy: bool, was_running: bool, same_target: bool) -> u64 {
    if PENDING.get().is_some() {
        return 0;
    }
    let id = operations::acquire(busy);
    if id == 0 {
        return 0;
    }
    PENDING.set(Some(Save {
        id,
        was_running,
        same_target,
    }));
    unsafe { schedule_save_acquire() };
    id
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_save_failed(id: u64, authenticated: bool, has_message: bool) {
    if schedule_save_current(id, authenticated) {
        let fallback = "定时任务保存失败";
        unsafe { schedule_save_error(fallback.as_ptr(), fallback.len(), has_message) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_save_current(id: u64, authenticated: bool) -> bool {
    authenticated && operations::owns(id) && PENDING.get().is_some_and(|save| save.id == id)
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_save_success(
    id: u64,
    authenticated: bool,
    running: bool,
    skipped: bool,
) {
    if let Some(save) = PENDING
        .get()
        .filter(|_| schedule_save_current(id, authenticated))
    {
        let (text, warning) = super::saved(save.was_running, running, save.same_target, skipped);
        super::poll::reschedule_after_write();
        unsafe {
            schedule_save_close();
            schedule_edit_blank();
            schedule_save_list();
            schedule_save_render(text.as_ptr(), text.len(), warning);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_saved_rows(id: u64, authenticated: bool, editing: bool, count: usize) {
    if !schedule_save_current(id, authenticated) {
        return;
    }
    let (running, skipped) = (0..count)
        .find(|&i| unsafe { schedule_save_matches(i, editing) })
        .map(|i| {
            let len = unsafe { schedule_saved_state(i) };
            (
                super::schedule_is_running(len),
                crate::web::units(len).eq("skipped".encode_utf16()),
            )
        })
        .unwrap_or((false, false));
    schedule_save_success(id, authenticated, running, skipped);
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_save_finish(id: u64) {
    if PENDING.get().is_some_and(|save| save.id == id) {
        release(true);
    }
}

pub(super) fn release(refresh: bool) {
    if PENDING
        .take()
        .is_some_and(|save| operations::release(save.id))
    {
        unsafe { schedule_save_release(refresh) };
    }
}
