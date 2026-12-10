use super::{
    COLUMNS, CURRENT, KEYS, Layout, OFFSET_X, OFFSET_Y, arrangement_edit, restored_number,
};
use crate::dom::{attribute, boolean, focus};
use crate::web::ViewText;

const TOGGLE: &str = "#window-arrange-toggle";
const PANEL: &str = "#window-arrange-panel";
const AUTO: &str = "#window-arrange-auto";
const STORAGE_KEY: &str = "home_ui_state";
const BOUNDS_KEY: &str = "windowBoundsConfig";
const AUTO_KEY: &str = "windowAutoArrangeEnabled";
const ORDER_KEY: &str = "orderBy";

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn arrange_listen(
        selector: *const u8,
        len: usize,
        event: *const u8,
        event_len: usize,
        action: usize,
    );
    fn arrange_show_number(selector: *const u8, len: usize, value: f64);
    fn arrange_input_bound(selector: *const u8, len: usize, upper: bool) -> usize;
    fn arrange_notice(label: *const u16, len: usize, failed: bool);
    fn arrange_load_storage(key: *const u8, len: usize, bounds_key: *const u8, n: usize) -> bool;
    fn arrange_saved_number(key: *const u8, len: usize) -> f64;
    fn arrange_saved_options(auto: *const u8, n: usize, order: *const u8, m: usize) -> u32;
    fn arrange_finish_load();
    fn arrange_begin_output();
    fn arrange_output_number(key: *const u8, n: usize, value: f64);
    fn arrange_output_order(key: *const u8, n: usize, value: *const u8, m: usize);
    fn arrange_store_output(
        storage: *const u8,
        len: usize,
        bounds: *const u8,
        n: usize,
        auto: *const u8,
        m: usize,
        enabled: bool,
    );
    fn arrange_signed_in() -> bool;
    fn arrange_send_preferences(method: *const u8, len: usize, enabled: bool);
    fn arrange_window_count() -> usize;
    fn arrange_add_window(index: usize);
    fn arrange_send_windows(method: *const u8, len: usize);
    fn arrange_save();
    fn arrange_apply(
        selector: *const u8,
        len: usize,
        mode: *const u8,
        mode_len: usize,
        diagonal: bool,
    );
}

#[derive(Clone, Copy)]
enum Action {
    Toggle,
    Outside,
    Escape,
    Auto,
    Number(usize, &'static str),
    Apply(&'static str),
}

const EVENTS: &[(&str, &str, Action)] = &[
    (TOGGLE, "click", Action::Toggle),
    ("", "click", Action::Outside),
    ("", "keydown", Action::Escape),
    (AUTO, "change", Action::Auto),
    (
        "#window-arrange-offset-x",
        "change",
        Action::Number(OFFSET_X, "X 轴偏移"),
    ),
    (
        "#window-arrange-offset-y",
        "change",
        Action::Number(OFFSET_Y, "Y 轴偏移"),
    ),
    (
        "#window-arrange-columns",
        "change",
        Action::Number(COLUMNS, "每行列数"),
    ),
    ("#window-arrange-apply", "click", Action::Apply("box")),
    (
        "#window-arrange-one-key",
        "click",
        Action::Apply("flexable"),
    ),
    (
        "#window-arrange-diagonal",
        "click",
        Action::Apply("diagonal"),
    ),
];

#[unsafe(no_mangle)]
pub extern "C" fn arrangement_mount() {
    for (index, &(selector, event, _)) in EVENTS.iter().enumerate() {
        unsafe {
            arrange_listen(
                selector.as_ptr(),
                selector.len(),
                event.as_ptr(),
                event.len(),
                index,
            )
        }
    }
    reload();
}

fn set_open(open: bool) {
    boolean(PANEL, "hidden", !open);
    attribute(TOGGLE, "aria-expanded", if open { "true" } else { "false" });
    if open {
        reload();
    }
}

fn show_field(selector: &str, field: usize) {
    unsafe {
        arrange_show_number(
            selector.as_ptr(),
            selector.len(),
            CURRENT.get().value(field, false),
        )
    }
}

fn render() {
    boolean(AUTO, "checked", CURRENT.get().auto);
    for &(selector, _, action) in EVENTS {
        let Action::Number(field, _) = action else {
            continue;
        };
        show_field(selector, field);
    }
}

fn reload() {
    let mut saved = Layout::INITIAL;
    if unsafe {
        arrange_load_storage(
            STORAGE_KEY.as_ptr(),
            STORAGE_KEY.len(),
            BOUNDS_KEY.as_ptr(),
            BOUNDS_KEY.len(),
        )
    } {
        for (field, key) in KEYS.iter().enumerate() {
            saved.numbers[field] = restored_number(field, unsafe {
                arrange_saved_number(key.as_ptr(), key.len())
            });
        }
        let options = unsafe {
            arrange_saved_options(
                AUTO_KEY.as_ptr(),
                AUTO_KEY.len(),
                ORDER_KEY.as_ptr(),
                ORDER_KEY.len(),
            )
        };
        if options & 4 != 0 {
            saved = Layout::INITIAL;
        } else {
            saved.auto = options & 1 != 0;
            saved.descending = options & 2 != 0;
        }
    }
    unsafe { arrange_finish_load() };
    CURRENT.set(saved);
    render();
}

fn output(layout: Layout, diagonal: bool) {
    unsafe { arrange_begin_output() };
    for (field, key) in KEYS.iter().enumerate() {
        unsafe { arrange_output_number(key.as_ptr(), key.len(), layout.value(field, diagonal)) };
    }
    let order = if layout.descending { "desc" } else { "asc" };
    unsafe {
        arrange_output_order(
            ORDER_KEY.as_ptr(),
            ORDER_KEY.len(),
            order.as_ptr(),
            order.len(),
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn arrangement_sync() {
    let layout = CURRENT.get();
    output(layout, false);
    unsafe {
        arrange_store_output(
            STORAGE_KEY.as_ptr(),
            STORAGE_KEY.len(),
            BOUNDS_KEY.as_ptr(),
            BOUNDS_KEY.len(),
            AUTO_KEY.as_ptr(),
            AUTO_KEY.len(),
            layout.auto,
        );
        if arrange_signed_in() {
            let method = "Workspace.SetWindowAutoArrangeConfig";
            arrange_send_preferences(method.as_ptr(), method.len(), layout.auto);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn arrangement_prepare_apply() -> bool {
    if unsafe { arrange_window_count() } == 0 {
        let mut notice = ViewText::default();
        notice.literal("请先加载窗口");
        unsafe { arrange_notice(notice.0.as_ptr(), notice.0.len(), false) };
        return false;
    }
    arrangement_sync();
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn arrangement_dispatch_apply(diagonal: bool) {
    for index in 0..unsafe { arrange_window_count() } {
        unsafe { arrange_add_window(index) };
    }
    output(CURRENT.get(), diagonal);
    let method = "Workspace.ArrangeAccountWindows";
    unsafe { arrange_send_windows(method.as_ptr(), method.len()) };
}

fn invalid(selector: &str, label: &str) {
    let bound = |upper| unsafe { arrange_input_bound(selector.as_ptr(), selector.len(), upper) };
    let mut text = ViewText::default();
    text.literal(label);
    text.literal("须为 ");
    text.append_view(bound(false));
    text.literal("–");
    text.append_view(bound(true));
    text.literal(" 的整数。");
    unsafe { arrange_notice(text.0.as_ptr(), text.0.len(), true) };
}

#[unsafe(no_mangle)]
pub extern "C" fn arrangement_event(
    action: usize,
    hidden: bool,
    inside: bool,
    escape: bool,
    checked: bool,
    number: f64,
) {
    let Some(&(selector, _, action)) = EVENTS.get(action) else {
        return;
    };
    match action {
        Action::Toggle => set_open(hidden),
        Action::Outside if !hidden && !inside => set_open(false),
        Action::Escape if !hidden && escape => {
            set_open(false);
            focus(TOGGLE);
        }
        Action::Outside | Action::Escape => (),
        Action::Auto => {
            CURRENT.update(|layout| super::Layout {
                auto: checked,
                ..layout
            });
            unsafe { arrange_save() }
        }
        Action::Number(field, label) => {
            if arrangement_edit(field, number) {
                unsafe { arrange_save() }
            } else {
                show_field(selector, field);
                invalid(selector, label);
            }
        }
        Action::Apply(mode) => unsafe {
            arrange_apply(
                selector.as_ptr(),
                selector.len(),
                mode.as_ptr(),
                mode.len(),
                mode == "diagonal",
            )
        },
    }
}
