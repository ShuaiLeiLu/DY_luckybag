use crate::dom::{attribute, boolean, property, toggle_class};
use crate::web::ViewText;
use std::cell::Cell;

thread_local! {
    static RUNNING_ONLY: Cell<bool> = const { Cell::new(false) };
    static LOAD_ERROR: Cell<bool> = const { Cell::new(false) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn schedule_error_text(selector: *const u8, len: usize);
    fn schedule_plan_state(index: usize) -> usize;
    fn schedule_plan_flags(index: usize) -> u32;
    fn schedule_plan_message(index: usize) -> usize;
    fn schedule_visible(
        index: usize,
        label: *const u8,
        len: usize,
        running: bool,
        disabled: bool,
        problem: bool,
    );
    fn schedule_card_set(
        selector: *const u8,
        n: usize,
        key: *const u8,
        m: usize,
        value: *const u16,
        size: usize,
    );
    fn schedule_card_field(key: *const u8, len: usize, empty: u32) -> usize;
    fn schedule_card_group(index: usize) -> usize;
    fn schedule_card_style(running: bool, disabled: bool, enabled: bool);
    fn schedule_card_placeholder(selector: *const u8, len: usize, text: *const u8, size: usize);
    fn schedule_card_listen(action: u32, event: *const u8, len: usize);
    fn schedule_commit_cards();
}

#[repr(u32)]
enum Empty {
    Preserve,
    Nullish,
    Falsy,
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_bind_card() {
    for (action, event) in [(0, "change"), (1, "click"), (2, "click")] {
        unsafe { schedule_card_listen(action, event.as_ptr(), event.len()) };
    }
}

fn field(label: &mut ViewText, key: &str, empty: Empty) {
    label.append_view(unsafe { schedule_card_field(key.as_ptr(), key.len(), empty as u32) });
}

fn set(selector: &str, key: &str, label: &ViewText) {
    unsafe {
        schedule_card_set(
            selector.as_ptr(),
            selector.len(),
            key.as_ptr(),
            key.len(),
            label.0.as_ptr(),
            label.0.len(),
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_render_card(
    state_len: usize,
    groups: usize,
    has_template: bool,
    windows: f64,
    problem: bool,
    running: bool,
    disabled: bool,
    enabled: bool,
) {
    let mut state = ViewText::default();
    state.append_view(state_len);
    unsafe { schedule_card_style(running, disabled, enabled) };
    let label = &mut ViewText::default();

    field(label, "name", Empty::Nullish);
    set("strong", "textContent", label);
    label.0.clear();

    field(label, "name", Empty::Preserve);
    label.literal(" 启用开关");
    set("input", "aria-label", label);
    label.0.clear();

    field(label, "startTime", Empty::Preserve);
    label.literal("–");
    field(label, "endTime", Empty::Preserve);
    label.literal(" · 每天");
    set(".schedule-sidebar-card__meta", "textContent", label);
    label.0.clear();

    if groups == 0 {
        label.literal("分组已失效");
    } else {
        label.join(groups, "、", |index| unsafe { schedule_card_group(index) });
    }
    label.literal(" · ");
    if has_template {
        field(label, "templateName", Empty::Preserve);
    } else {
        label.literal("模板已失效");
    }
    set(
        ".schedule-sidebar-card__meta + .schedule-sidebar-card__meta",
        "textContent",
        label,
    );
    label.0.clear();

    field(label, "message", Empty::Falsy);
    let problem_selector = ".schedule-card__problem";
    if problem {
        set(problem_selector, "textContent", label);
    } else {
        // The original Element.append(null) leaves a visible text node.
        let placeholder = "null";
        unsafe {
            schedule_card_placeholder(
                problem_selector.as_ptr(),
                problem_selector.len(),
                placeholder.as_ptr(),
                placeholder.len(),
            )
        };
    }
    set(".schedule-card__state", "title", label);
    if windows > 0.0 {
        state.literal(" · ");
        field(&mut state, "liveWindowCount", Empty::Preserve);
        state.literal(" 个窗口");
    }
    set(".schedule-card__state", "textContent", &state);
}

pub(super) fn reset_filter() {
    RUNNING_ONLY.set(false);
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_filter_event(len: usize) -> bool {
    let running = len == 7 && crate::web::units(len).eq("running".encode_utf16());
    RUNNING_ONLY.replace(running) != running
}

fn schedule_sidebar(total: usize, running: usize, load_error: bool) {
    let selected = RUNNING_ONLY.get();
    for (selector, label, count, active) in [
        (r#"[data-schedule-filter="all"]"#, "全部", total, !selected),
        (
            r#"[data-schedule-filter="running"]"#,
            "运行中",
            running,
            selected,
        ),
    ] {
        property(selector, "textContent", &format!("{label} ({count})"));
        attribute(
            selector,
            "aria-selected",
            if active { "true" } else { "false" },
        );
        toggle_class(selector, "is-active", active);
    }
    let (visible, empty) = if selected {
        (running, "暂无运行中的任务")
    } else {
        (total, "暂无定时任务，点击右上角新建")
    };
    boolean(
        "#task-schedules-empty",
        "hidden",
        load_error || visible != 0,
    );
    property("#task-schedules-empty", "textContent", empty);
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_list(total: usize) {
    let only_running = RUNNING_ONLY.get();
    let mut running = 0;
    let mut visible = Vec::new();
    for index in 0..total {
        let flags = unsafe { schedule_plan_flags(index) };
        let has_message = flags & 2 != 0;
        let failure = if has_message {
            let msg_len = unsafe { schedule_plan_message(index) };
            let units: Vec<u16> = crate::web::units(msg_len).collect();
            units.windows(2).any(|w| w == [0x5931, 0x8d25])
        } else {
            false
        };
        let len = unsafe { schedule_plan_state(index) };
        let card = super::describe_input(len, flags & 1 != 0, has_message, failure);
        running += usize::from(card.running);
        if !only_running || card.running {
            visible.push((index, card));
        }
    }
    schedule_sidebar(total, running, LOAD_ERROR.get());
    for (index, card) in visible {
        unsafe {
            schedule_visible(
                index,
                card.label.as_ptr(),
                card.label.len(),
                card.running,
                card.disabled,
                card.problem,
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_render_list(total: usize) {
    schedule_list(total);
    unsafe { schedule_commit_cards() };
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_message(load: bool, has_message: bool) {
    let (container, text) = if load {
        LOAD_ERROR.set(has_message);
        ("#task-schedules-error", "#task-schedules-error-text")
    } else {
        ("#task-schedule-error", "#task-schedule-error")
    };
    boolean(container, "hidden", !has_message);
    unsafe { schedule_error_text(text.as_ptr(), text.len()) };
}
