use crate::dom::{attribute, boolean, focus, property, toggle_class};
use std::cell::Cell;

thread_local! {
    static MODE: Cell<u32> = const { Cell::new(0) };
    static SAVING: Cell<bool> = const { Cell::new(false) };
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

#[unsafe(no_mangle)]
pub extern "C" fn template_actions(busy: bool, selected: bool, size: usize) {
    let disabled = busy || !selected;
    for id in ["#duplicate-template", "#rename-template", "#save-template"] {
        boolean(id, "disabled", disabled);
    }
    boolean("#delete-template", "disabled", disabled || size <= 1);
}

fn template_name_bounds(len: usize) -> (usize, usize) {
    let Some(start) = crate::web::units(len).position(|u| !crate::js_whitespace(u)) else {
        return (0, 0);
    };
    let trimmed_end = len
        - crate::web::units(len)
            .rev()
            .take_while(|&u| crate::js_whitespace(u))
            .count();
    let mut units = crate::web::units(trimmed_end).skip(start).peekable();
    let mut end = start;
    for _ in 0..30 {
        let Some(unit) = units.next() else { break };
        end += 1;
        if (0xd800..=0xdbff).contains(&unit)
            && units.next_if(|u| (0xdc00..=0xdfff).contains(u)).is_some()
        {
            end += 1;
        }
    }
    (start, end)
}

#[unsafe(no_mangle)]
pub extern "C" fn template_name_count(len: usize) {
    property(
        "#template-dialog-name-count",
        "textContent",
        &format!("{len} / 30"),
    );
    boolean(
        "#template-dialog-confirm",
        "disabled",
        SAVING.get() || crate::web::units(len).all(crate::js_whitespace),
    );
}

fn template_dialog_type(red: bool) {
    property(
        "#template-dialog-type",
        "value",
        if red { "redBag" } else { "lottery" },
    );
    for (selector, active) in [
        (r#"[data-dialog-task-type="lottery"]"#, !red),
        (r#"[data-dialog-task-type="redBag"]"#, red),
    ] {
        toggle_class(selector, "is-active", active);
        attribute(
            selector,
            "aria-pressed",
            if active { "true" } else { "false" },
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_open(mode: u32, busy: bool, selected: bool, red: bool) -> bool {
    if busy || SAVING.get() || !matches!(mode, 1 | 2) || (mode == 2 && !selected) {
        return false;
    }
    GENERATION.update(|v| v.wrapping_add(1));
    MODE.set(mode);
    property(
        "#template-dialog-title",
        "textContent",
        if mode == 1 {
            "新建任务模板"
        } else {
            "重命名任务模板"
        },
    );
    boolean("#template-dialog-type-field", "hidden", mode != 1);
    template_dialog_type(red);
    boolean("#template-dialog", "hidden", false);
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_focus() {
    focus("#template-dialog-name");
}
#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_mode() -> u32 {
    MODE.get()
}
#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_busy() -> bool {
    SAVING.get()
}
#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_submit_name(start: usize, end: usize);
    fn template_name_conflict(index: usize, rename: bool) -> bool;
    fn template_name_error(p: *const u8, n: usize);
    fn template_listen(selector: *const u8, n: usize, event: *const u8, m: usize, index: usize);
    fn template_open_from_event(rename: bool);
    fn template_submit_from_event();
    fn template_dialog_visible() -> bool;
}

#[derive(Clone, Copy)]
enum DialogEvent {
    Create,
    Rename,
    Type,
    Cancel,
    Backdrop,
    Name,
    Submit,
    Key,
}

// An empty selector registers a document listener.
const EVENTS: &[(&str, &str, DialogEvent)] = &[
    ("#reset-template", "click", DialogEvent::Create),
    ("#rename-template", "click", DialogEvent::Rename),
    (
        "#templates [data-dialog-task-type]",
        "click",
        DialogEvent::Type,
    ),
    ("#template-dialog-cancel", "click", DialogEvent::Cancel),
    ("#template-dialog", "click", DialogEvent::Backdrop),
    ("#template-dialog-name", "input", DialogEvent::Name),
    ("#template-dialog-form", "submit", DialogEvent::Submit),
    ("", "keydown", DialogEvent::Key),
];

#[unsafe(no_mangle)]
pub extern "C" fn template_bind_dialog() {
    for (i, &(selector, name, _)) in EVENTS.iter().enumerate() {
        unsafe {
            template_listen(
                selector.as_ptr(),
                selector.len(),
                name.as_ptr(),
                name.len(),
                i,
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_is_red_bag(len: usize) -> bool {
    crate::web::units(len).eq("redBag".encode_utf16())
}

#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_event(index: usize, direct: bool, len: usize) {
    let Some(&(_, _, action)) = EVENTS.get(index) else {
        return;
    };
    match action {
        DialogEvent::Create => unsafe { template_open_from_event(false) },
        DialogEvent::Rename => unsafe { template_open_from_event(true) },
        DialogEvent::Type => template_dialog_type(template_is_red_bag(len)),
        DialogEvent::Name => template_name_count(len),
        DialogEvent::Submit => unsafe { template_submit_from_event() },
        DialogEvent::Cancel => template_dialog_close(false),
        DialogEvent::Backdrop if direct => template_dialog_close(false),
        DialogEvent::Key
            if crate::web::units(len).eq("Escape".encode_utf16())
                && unsafe { template_dialog_visible() } =>
        {
            template_dialog_close(false)
        }
        _ => (),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_submit(len: usize, count: usize, busy: bool) -> u64 {
    if SAVING.get() {
        return 0;
    }
    let (start, end) = template_name_bounds(len);
    unsafe { template_submit_name(start, end) };
    let error = if end == 0 {
        Some("请输入模板名称")
    } else if (0..count).any(|index| unsafe { template_name_conflict(index, MODE.get() == 2) }) {
        Some("任务模板名称不能重复")
    } else {
        None
    };
    if let Some(message) = error {
        unsafe { template_name_error(message.as_ptr(), message.len()) };
        template_dialog_focus();
        return 0;
    }
    if busy {
        return 0;
    }
    SAVING.set(true);
    GENERATION.update(|v| v.wrapping_add(1).max(1));
    GENERATION.get()
}
#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_current(id: u64) -> bool {
    id == GENERATION.get()
}
#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_finish(id: u64, completed: bool, name_len: usize) -> bool {
    if !template_dialog_current(id) {
        return false;
    }
    SAVING.set(false);
    if completed {
        template_dialog_close(false);
    } else {
        template_name_count(name_len);
    }
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_close(reset: bool) {
    if SAVING.get() && !reset {
        return;
    }
    GENERATION.update(|v| v.wrapping_add(1));
    SAVING.set(false);
    MODE.set(0);
    boolean("#template-dialog", "hidden", true);
    property("#template-dialog-name", "value", "");
    template_name_count(0);
}
