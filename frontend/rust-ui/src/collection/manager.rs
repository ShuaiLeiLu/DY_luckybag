use crate::dom::{boolean, focus, property};
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
mod import_flow;
mod imports;
mod list;
mod requests;

const PANEL: &str = "#ck-manager-modal";
const MANUAL: &str = "#ck-manual-modal";
const MANUAL_INPUT: &str = "#ck-manual-value";

thread_local! {
    static IMPORTING: Cell<u32> = const { Cell::new(0) };
    static CHECKING: Cell<bool> = const { Cell::new(false) };
    static SELECTED: RefCell<BTreeSet<u32>> = const { RefCell::new(BTreeSet::new()) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn manager_row_status(index: usize) -> f64;
    fn manager_row_key(index: usize) -> u32;
    fn manager_reset_keys();
    fn manager_picker_open(open: bool);
    fn manager_reload_records();
    fn manager_render_panel();
    fn manager_load_panel_groups();
    fn manager_publish_closed();
    fn manager_clear_account_view();
    fn manager_attach_view() -> bool;
    fn manager_mount_picker();
    fn manager_register_api();
    fn manager_listen(selector: *const u8, n: usize, event: *const u8, m: usize, index: usize);
    fn manager_listen_keys(event: *const u8, len: usize);
    fn manager_read_manual() -> usize;
    fn manager_manual_disabled() -> bool;
    fn manager_submit_control(manual: bool);
    fn manager_select_all_control(checked: bool);
    fn manager_delete_selected_control();
    fn manager_import_selection();
    fn manager_render_records();
    fn manager_refresh_board();
    fn manager_group_has_windows(index: usize) -> bool;
    fn manager_group_option(index: usize, disabled: bool);
    fn manager_sync_desktop(p: *const u8, len: usize);
    fn manager_cookie_storage(key: *const u8, len: usize) -> usize;
    fn manager_cookie_ck(index: usize) -> i32;
    fn manager_cookie_status(index: usize) -> f64;
    fn manager_cookie_emit(index: usize, ck_only: bool);
}

fn manager_busy() -> bool {
    importing() || CHECKING.get()
}

fn importing() -> bool {
    IMPORTING.get() != 0
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_import_button(groups_selected: bool) {
    boolean("#import-ck", "disabled", manager_busy() || !groups_selected);
    property(
        "#import-ck",
        "textContent",
        if importing() {
            "导入中..."
        } else {
            "导入 CK"
        },
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_loading(import: bool, active: bool) -> bool {
    if import {
        IMPORTING.update(|count| {
            if active {
                count.saturating_add(1)
            } else {
                count.saturating_sub(1)
            }
        });
    } else {
        CHECKING.set(active);
    }
    update_loading_controls()
}

fn update_loading_controls() -> bool {
    let busy = manager_busy();
    boolean("#ck-loading-overlay", "hidden", !busy);
    property(
        "#ck-loading-tip",
        "textContent",
        if importing() {
            "正在导入并检测 CK"
        } else {
            "正在检测 CK"
        },
    );
    for selector in ["#close-ck-manager", "#dismiss-ck-manager"] {
        boolean(selector, "disabled", busy);
    }
    busy
}

fn status_style(status: f64) -> (&'static str, &'static str) {
    match status {
        1.0 => ("可用", "ck-status ck-status--1"),
        2.0 => ("失效", "ck-status ck-status--2"),
        _ => ("未知", "ck-status"),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_summary(count: usize) {
    let selected = manager_selection_count();
    let mut available = 0;
    let mut invalid = 0;
    for index in 0..count {
        match unsafe { manager_row_status(index) } {
            1.0 => available += 1,
            2.0 => invalid += 1,
            _ => (),
        }
    }
    let unknown = count - available - invalid;
    property(
        "#ck-summary",
        "textContent",
        &format!("共 {count} 个，可用 {available}，失效 {invalid}，未知 {unknown}"),
    );
    boolean("#check-all-ck", "disabled", count == 0 || manager_busy());
    boolean(
        "#delete-selected-ck",
        "disabled",
        selected == 0 || manager_busy(),
    );
    let label = if selected == 0 {
        "删除已选".to_owned()
    } else {
        format!("删除已选 ({selected})")
    };
    property("#delete-selected-ck", "textContent", &label);
    boolean("#ck-select-all", "disabled", count == 0);
    boolean("#ck-select-all", "checked", count != 0 && count == selected);
    boolean(
        "#ck-select-all",
        "indeterminate",
        selected > 0 && selected < count,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_key_selected(key: u32) -> bool {
    SELECTED.with_borrow(|ids| ids.contains(&key))
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_change_selection(key: u32, selected: bool) {
    SELECTED.with_borrow_mut(|ids| {
        if selected {
            ids.insert(key);
        } else {
            ids.remove(&key);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_selection_count() -> usize {
    SELECTED.with_borrow(BTreeSet::len)
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_clear_selection() {
    SELECTED.with_borrow_mut(BTreeSet::clear);
    unsafe { manager_reset_keys() };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_select_rows(count: usize, checked: bool) {
    let selected = if checked {
        (0..count).map(|i| unsafe { manager_row_key(i) }).collect()
    } else {
        BTreeSet::new()
    };
    SELECTED.set(selected);
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_open_panel() {
    unsafe { manager_reload_records() };
    manager_clear_selection();
    unsafe {
        manager_picker_open(false);
        manager_render_panel();
    }
    boolean(PANEL, "hidden", false);
    focus("#close-ck-manager");
    unsafe { manager_load_panel_groups() };
}

fn manager_reset_panel() {
    requests::manager_catalog_begin();
    unsafe { manager_picker_open(false) };
    manager_clear_selection();
    boolean(PANEL, "hidden", true);
    boolean(MANUAL, "hidden", true);
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_reset_account() {
    manager_reset_panel();
    IMPORTING.set(0);
    CHECKING.set(false);
    requests::reset_account();
    update_loading_controls();
    unsafe { manager_clear_account_view() };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_close_panel() {
    if !manager_busy() {
        manager_reset_panel();
        unsafe { manager_publish_closed() };
    }
}

fn manager_set_manual_submit(nonempty: bool) {
    boolean("#add-manual-ck", "disabled", !nonempty);
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_open_manual() {
    property(MANUAL_INPUT, "value", "");
    boolean(MANUAL_INPUT, "disabled", false);
    manager_set_manual_submit(false);
    boolean(MANUAL, "hidden", false);
    focus(MANUAL_INPUT);
}

fn manager_close_manual(disabled: bool) {
    if !disabled {
        boolean(MANUAL, "hidden", true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_toggle_picker(open: bool) {
    if !manager_busy() {
        unsafe {
            manager_picker_open(!open);
            if !open {
                manager_load_panel_groups();
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_escape(
    len: usize,
    picker: bool,
    manual: bool,
    panel: bool,
    disabled: bool,
) {
    if !crate::web::units(len).eq("Escape".encode_utf16()) {
        return;
    }
    if picker {
        unsafe { manager_picker_open(false) };
    } else if manual {
        manager_close_manual(disabled);
    } else if panel {
        manager_close_panel();
    }
}

#[derive(Clone, Copy)]
enum Action {
    ClosePanel,
    CloseManual,
    OpenManual,
    ManualInput,
    AddManual,
    SelectAll,
    DeleteSelected,
    Review,
    Import,
}

const CONTROLS: &[(&str, &str, Action, bool)] = &[
    (PANEL, "click", Action::ClosePanel, true),
    ("#close-ck-manager", "click", Action::ClosePanel, false),
    ("#dismiss-ck-manager", "click", Action::ClosePanel, false),
    (MANUAL, "click", Action::CloseManual, true),
    ("#cancel-manual-ck", "click", Action::CloseManual, false),
    ("#manual-add-ck", "click", Action::OpenManual, false),
    (MANUAL_INPUT, "input", Action::ManualInput, false),
    ("#add-manual-ck", "click", Action::AddManual, false),
    ("#ck-select-all", "change", Action::SelectAll, false),
    (
        "#delete-selected-ck",
        "click",
        Action::DeleteSelected,
        false,
    ),
    ("#check-all-ck", "click", Action::Review, false),
    ("#import-ck", "click", Action::Import, false),
];

pub(crate) fn manager_mount() {
    if unsafe { manager_attach_view() } {
        unsafe { manager_mount_picker() };
    }
    manager_mount_controls();
    unsafe { manager_register_api() };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_mount_controls() {
    for (index, &(selector, event, _, _)) in CONTROLS.iter().enumerate() {
        unsafe {
            manager_listen(
                selector.as_ptr(),
                selector.len(),
                event.as_ptr(),
                event.len(),
                index,
            )
        };
    }
    let event = "keydown";
    unsafe { manager_listen_keys(event.as_ptr(), event.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_control_event(index: usize, direct: bool, checked: bool) {
    let Some(&(_, _, action, backdrop)) = CONTROLS.get(index) else {
        return;
    };
    if backdrop && !direct {
        return;
    }
    match action {
        Action::ClosePanel => manager_close_panel(),
        Action::CloseManual => manager_close_manual(unsafe { manager_manual_disabled() }),
        Action::OpenManual => manager_open_manual(),
        Action::ManualInput => {
            let length = unsafe { manager_read_manual() };
            let (start, end) = crate::web::trimmed_bounds(length);
            manager_set_manual_submit(start != end);
        }
        Action::AddManual | Action::Review => unsafe {
            manager_submit_control(matches!(action, Action::AddManual));
        },
        Action::SelectAll => unsafe {
            manager_select_all_control(checked);
            manager_render_records();
        },
        Action::DeleteSelected => unsafe { manager_delete_selected_control() },
        Action::Import => unsafe { manager_import_selection() },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_project_groups(count: usize) {
    for index in 0..count {
        unsafe { manager_group_option(index, !manager_group_has_windows(index)) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_sync_cookie_list(authenticated: bool) {
    if authenticated {
        let method = "Workspace.SetScheduledCollectionCookies";
        unsafe { manager_sync_desktop(method.as_ptr(), method.len()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_read_cookies(only_available: bool) {
    let key = "cookieList";
    let count = unsafe { manager_cookie_storage(key.as_ptr(), key.len()) };
    for index in 0..count {
        let len = unsafe { manager_cookie_ck(index) };
        if len < 0 {
            continue;
        }
        let (start, end) = crate::web::trimmed_bounds(len as usize);
        if start == end {
            continue;
        }
        if only_available && unsafe { manager_cookie_status(index) } != 1.0 {
            continue;
        }
        unsafe { manager_cookie_emit(index, only_available) };
    }
}
