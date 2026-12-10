use crate::dom::{boolean, focus, property};
use crate::web::ViewText;
use std::cell::Cell;

thread_local! {
    static SESSION: Cell<u64> = const { Cell::new(0) };
    static GROUP_READ: Cell<u64> = const { Cell::new(0) };
}
#[unsafe(no_mangle)]
pub extern "C" fn schedule_session() -> u64 {
    SESSION.get()
}
fn next_group_read() -> u64 {
    GROUP_READ.update(|id| id.wrapping_add(1));
    GROUP_READ.get()
}
#[unsafe(no_mangle)]
pub extern "C" fn schedule_group_read() {
    let method = "listBrowserGroups";
    unsafe { schedule_fetch_groups(next_group_read(), method.as_ptr(), method.len()) };
}
#[unsafe(no_mangle)]
pub extern "C" fn schedule_current_group_read(id: u64, signed_in: bool) -> bool {
    signed_in && GROUP_READ.get() == id
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_group_result(id: u64, signed_in: bool, failed: bool) {
    if schedule_current_group_read(id, signed_in) {
        if failed {
            unsafe { schedule_group_error() };
        } else {
            unsafe {
                schedule_update_groups();
                schedule_paint_groups();
            }
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn schedule_session_reset() {
    SESSION.update(|id| id.wrapping_add(1));
    super::save::release(false);
    super::sidebar::reset_filter();
    next_group_read();
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn schedule_fetch_groups(request: u64, method: *const u8, len: usize);
    fn schedule_group_error();
    fn schedule_update_groups();
    fn schedule_paint_groups();
    fn schedule_load_field(
        selector: *const u8,
        n: usize,
        key: *const u8,
        m: usize,
        default: *const u8,
        len: usize,
    );
    fn schedule_input_value(selector: *const u8, n: usize) -> usize;
    fn schedule_write_input(key: *const u8, n: usize, start: usize, end: usize);
    fn schedule_form_groups() -> usize;
    fn schedule_form_same_time() -> bool;
    fn schedule_form_enabled();
    fn schedule_template_matches(index: usize) -> bool;
    fn schedule_template_problem(index: usize) -> bool;
    fn schedule_template_option(index: i32, label: *const u8, len: usize) -> bool;
    fn schedule_group_id(source: u32, index: usize) -> usize;
    fn schedule_group_option(
        source: u32,
        index: usize,
        checked: bool,
        fallback: *const u16,
        len: usize,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_group_choices(live: usize, catalog: usize, selected: usize) {
    let (source, count) = if live > 0 { (0, live) } else { (1, catalog) };
    let read_id = |source, index| -> Vec<u16> {
        crate::web::units(unsafe { schedule_group_id(source, index) }).collect()
    };
    let mut positions = std::collections::BTreeMap::new();
    let mut rows = Vec::new();
    for index in 0..count {
        let position = *positions
            .entry(read_id(source, index))
            .or_insert(rows.len());
        let row = (source, index, false);
        if position == rows.len() {
            rows.push(row);
        } else {
            rows[position] = row;
        }
    }
    const SAVED: u32 = 2;
    for index in 0..selected {
        let position = *positions.entry(read_id(SAVED, index)).or_insert(rows.len());
        if position == rows.len() {
            rows.push((SAVED, index, true));
        } else {
            rows[position].2 = true;
        }
    }
    let mut fallback = ViewText::default();
    for &(source, index, checked) in &rows {
        if source == SAVED {
            fallback.literal("分组 #");
            fallback.append_view(unsafe { schedule_group_id(source, index) });
            fallback.literal(" 不可用");
        }
        unsafe {
            schedule_group_option(
                source,
                index,
                checked,
                fallback.0.as_ptr(),
                fallback.0.len(),
            )
        };
        fallback.0.clear();
    }
    boolean("#task-schedule-no-groups", "hidden", !rows.is_empty());
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_template_choices(count: u32, has_selection: bool) {
    let append = |index, label: &str| unsafe {
        schedule_template_option(index, label.as_ptr(), label.len())
    };
    append(-1, "请选择已保存的模板");
    let mut found = false;
    for index in 0..count {
        found |= append(index as i32, "");
    }
    if has_selection && !found {
        append(-2, "模板已失效");
    }
}

fn error(message: &str) {
    boolean("#task-schedule-error", "hidden", message.is_empty());
    property("#task-schedule-error", "textContent", message);
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_load(editing: bool, enabled: bool) {
    property(
        "#task-schedule-editor-title",
        "textContent",
        if editing {
            "编辑定时任务"
        } else {
            "新增定时任务"
        },
    );
    for (selector, key, default) in [
        ("#task-schedule-name", "name", ""),
        ("#task-schedule-start", "startTime", "09:00"),
        ("#task-schedule-end", "endTime", "11:00"),
    ] {
        unsafe {
            schedule_load_field(
                selector.as_ptr(),
                selector.len(),
                key.as_ptr(),
                key.len(),
                default.as_ptr(),
                default.len(),
            )
        };
    }
    boolean("#task-schedule-create-enabled", "hidden", editing);
    boolean("#task-schedule-enabled", "checked", enabled);
    error("");
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_modal_defaults() {
    property("#task-schedule-start", "value", "09:00");
    property("#task-schedule-end", "value", "11:00");
    boolean("#task-schedule-enabled", "checked", true);
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_modal_dismiss(matches: bool, busy: bool) {
    if matches && !busy {
        schedule_modal(false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_modal_key(key_len: usize, open: bool, busy: bool) {
    if crate::web::units(key_len).eq("Escape".encode_utf16()) {
        schedule_modal_dismiss(open, busy);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_modal(open: bool) {
    boolean("#task-schedule-modal", "hidden", !open);
    if open {
        focus("#task-schedule-name")
    } else {
        error("")
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_read_form(editing: bool, templates: usize) -> bool {
    let read = |selector: &str, key: &str, trim| unsafe {
        let len = schedule_input_value(selector.as_ptr(), selector.len());
        let (start, end) = if trim {
            crate::web::trimmed_bounds(len)
        } else {
            (0, len)
        };
        schedule_write_input(key.as_ptr(), key.len(), start, end);
        end - start
    };
    let name = read("#task-schedule-name", "name", true);
    let template = read("#task-schedule-template", "templateId", false);
    let groups = unsafe { schedule_form_groups() };
    let start = read("#task-schedule-start", "startTime", false);
    let end = read("#task-schedule-end", "endTime", false);
    if [name, groups, template, start, end].contains(&0) {
        error("请填写名称、分组、模板及起止时间");
        return false;
    }
    if unsafe { schedule_form_same_time() } {
        error("开始时间和结束时间不能相同");
        return false;
    }
    if let Some(index) = (0..templates).find(|&i| unsafe { schedule_template_matches(i) }) {
        if unsafe { schedule_template_problem(index) } {
            super::sidebar::schedule_message(false, true);
            return false;
        }
    }
    if !editing {
        unsafe { schedule_form_enabled() };
    }
    error("");
    true
}
