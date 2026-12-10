use crate::dom::{boolean, property, toggle_class};
use crate::web::ViewText;
use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;

thread_local! { static GIFTS_ONLY: Cell<bool> = const { Cell::new(false) }; }
thread_local! { static CHECKED: RefCell<BTreeSet<Vec<u16>>> = const { RefCell::new(BTreeSet::new()) }; }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn inventory_filter_paint();
    fn inventory_redraw_accounts();
    fn inventory_window_success(index: usize) -> bool;
    fn inventory_window_key(index: usize) -> usize;
    fn inventory_window_gifts() -> usize;
    fn inventory_window_quantity(index: usize) -> f64;
    fn inventory_window_visible(index: usize);
    fn inventory_sidebar_start() -> i32;
    fn inventory_prepare_window_rows();
    fn inventory_render_window_row(index: usize);
    fn inventory_publish_visible();
    fn inventory_paint_right_pane();
    fn inventory_gift_quantity(index: usize) -> f64;
    fn inventory_window_field(key: *const u8, len: usize, empty: bool) -> usize;
    fn inventory_window_text(selector: *const u8, n: usize, label: *const u16, len: usize);
    fn inventory_window_badge(
        label: *const u16,
        len: usize,
        failed: bool,
        checked: bool,
        active: bool,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_set_checked(length: usize, selected: bool) {
    let key: Vec<_> = crate::web::units(length).collect();
    CHECKED.with_borrow_mut(|ids| {
        if selected {
            ids.insert(key);
        } else {
            ids.remove(&key);
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_checked(length: usize) -> bool {
    let key: Vec<_> = crate::web::units(length).collect();
    CHECKED.with_borrow(|ids| ids.contains(&key))
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_clear_checked() {
    CHECKED.with_borrow_mut(BTreeSet::clear);
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_gifts_only() -> bool {
    GIFTS_ONLY.get()
}

pub(super) fn reset_filter() {
    GIFTS_ONLY.set(false);
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_filter_click(checkbox: bool, gifts: bool) {
    if checkbox {
        return;
    }
    GIFTS_ONLY.set(gifts);
    unsafe {
        inventory_filter_paint();
        inventory_redraw_accounts();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_window_row(success: bool, selected: bool, gifts: usize, active: bool) {
    let mut label = ViewText::default();
    for (selector, key, prefix, empty) in [
        (".backpack-sidebar-item__seq", "seq", "#", false),
        ("strong", "name", "", true),
        ("small", "groupName", "", true),
    ] {
        label.literal(prefix);
        label.append_view(unsafe { inventory_window_field(key.as_ptr(), key.len(), empty) });
        unsafe {
            inventory_window_text(
                selector.as_ptr(),
                selector.len(),
                label.0.as_ptr(),
                label.0.len(),
            )
        };
        label.0.clear();
    }
    let mut total = 0.0;
    if success {
        for index in 0..gifts {
            let value = unsafe { inventory_gift_quantity(index) };
            if !value.is_nan() {
                total += value;
            }
        }
    }
    if success {
        label.number(total, false);
        label.literal(" 件");
    } else {
        label.literal("-");
    }
    unsafe {
        inventory_window_badge(
            label.0.as_ptr(),
            label.0.len(),
            !success,
            success && selected,
            active,
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_select_windows(count: usize, gifts_only: bool, selected: bool) {
    for index in 0..count {
        if unsafe { inventory_window_success(index) } && (!gifts_only || positive_gift()) {
            inventory_set_checked(unsafe { inventory_window_key(index) }, selected);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_collect_checked(count: usize) {
    for index in 0..count {
        if inventory_checked(unsafe { inventory_window_key(index) })
            && unsafe { inventory_window_success(index) }
        {
            unsafe { inventory_window_visible(index) };
        }
    }
}

fn positive_gift() -> bool {
    (0..unsafe { inventory_window_gifts() }).any(|i| unsafe { inventory_window_quantity(i) } > 0.0)
}

fn checkbox(selector: &str, eligible: usize, checked: usize) {
    boolean(selector, "disabled", eligible == 0);
    boolean(selector, "checked", eligible > 0 && eligible == checked);
    boolean(selector, "indeterminate", checked > 0 && checked < eligible);
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_sidebar(count: usize, gifts_only: bool, aggregate: bool) -> bool {
    visible_windows(count, gifts_only, aggregate) > 0
}

fn visible_windows(count: usize, gifts_only: bool, aggregate: bool) -> usize {
    let (mut eligible, mut gifts, mut checked, mut checked_gifts) = (0, 0, 0, 0);
    for index in 0..count {
        let success = unsafe { inventory_window_success(index) };
        let has_gifts = success && positive_gift();
        let selected = inventory_checked(unsafe { inventory_window_key(index) });
        eligible += usize::from(success);
        gifts += usize::from(has_gifts);
        checked += usize::from(success && selected);
        checked_gifts += usize::from(has_gifts && selected);
        if !gifts_only || has_gifts {
            unsafe { inventory_window_visible(index) };
        }
    }
    property(
        "#backpack-account-tab-all-text",
        "textContent",
        &format!("全部（{count}）"),
    );
    property(
        "#backpack-account-tab-gifts-text",
        "textContent",
        &format!("有礼物（{gifts}）"),
    );
    checkbox("#backpack-check-all", eligible, checked);
    checkbox("#backpack-check-gifts", gifts, checked_gifts);
    toggle_class("#backpack-summary-switch", "is-active", aggregate);
    if count == 0 || (gifts_only && gifts == 0) {
        let text = if count == 0 {
            "选择窗口分组后点击“查询背包”"
        } else {
            "当前筛选下没有账号"
        };
        super::summary::empty("#backpack-account-list", text, false);
    }
    if gifts_only { gifts } else { count }
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_render_accounts() {
    let count = unsafe { inventory_sidebar_start() };
    if count < 0 {
        return;
    }
    let count = visible_windows(
        count as usize,
        inventory_gifts_only(),
        super::pane::inventory_is_summary(),
    );
    if count != 0 {
        unsafe { inventory_prepare_window_rows() };
        for index in 0..count {
            unsafe { inventory_render_window_row(index) };
        }
        unsafe { inventory_publish_visible() };
    }
    unsafe {
        inventory_paint_right_pane();
        super::groups::inventory_sync_clean_controls();
    }
}
