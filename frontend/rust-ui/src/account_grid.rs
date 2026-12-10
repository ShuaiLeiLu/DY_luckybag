use crate::dom::{boolean, property, property_utf16};
use crate::web::ViewText;
mod actions;
mod binding;
mod menu;
mod page;
mod preferences;
mod refresh;
mod rows;
mod selection;
mod storage;
mod workspace;
pub(crate) use page::board_page_mount;
pub(crate) use preferences::{board_read_concurrency, read_window_pin};
use std::{cell::RefCell, collections::BTreeSet};

#[derive(Default)]
struct Grid {
    selected: BTreeSet<Vec<u16>>,
    rows: usize,
    checked: usize,
    totals: [f64; 9],
}
thread_local! { static GRID:RefCell<Grid>=RefCell::new(Grid::default()); }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn disable_inputs(selector: *const u8, len: usize, disabled: bool);
    fn group_adopt_catalog() -> usize;
    fn group_saved_count() -> usize;
    fn group_update_controls();
    fn group_update_backpack();
    fn group_id(index: usize, saved: bool) -> usize;
    fn group_keep(index: usize);
    fn group_publish_loaded();
    fn group_prepare_rows() -> bool;
    fn group_show_empty();
    fn group_publish_rows();
    fn group_empty(index: usize) -> bool;
    fn group_count_text(index: usize) -> usize;
    fn group_row(
        index: usize,
        checked: bool,
        disabled: bool,
        empty: bool,
        count: *const u16,
        len: usize,
    );
    fn grid_has_live_metric(key: *const u8, len: usize) -> bool;
    fn grid_metric_input(key: *const u8, len: usize, live: bool) -> f64;
    fn grid_metric_cell(value: *const u16, len: usize, class: *const u8, class_len: usize);
    fn grid_identity_field(key: *const u8, len: usize, group: bool) -> usize;
    fn grid_identity_text(column: usize, value: *const u16, len: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_controls(busy: bool) {
    for button in [
        "#task-account-open",
        "#remove-task-windows",
        "#bind-window-template",
        "#start-live-lottery",
        "#stop-selected-live-lottery",
    ] {
        boolean(button, "disabled", busy);
    }
    for (selector, disabled) in [
        (
            r#"#task-account-groups input[name="task-account-group"]:not([data-empty="true"])"#,
            busy,
        ),
        (
            r#"#task-account-groups input[name="task-account-group"][data-empty="true"]"#,
            true,
        ),
        (
            r#"#account-grid-rows input[name="task-account-window"]"#,
            busy,
        ),
    ] {
        unsafe { disable_inputs(selector.as_ptr(), selector.len(), disabled) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn project_account_catalog(busy: bool) {
    storage::workspace_restore_groups();
    let groups = unsafe { group_adopt_catalog() };
    let saved = unsafe { group_saved_count() };
    project_account_groups(groups, saved, busy);
    unsafe {
        group_update_controls();
        group_update_backpack();
    }
}

fn project_account_groups(groups: usize, saved: usize, busy: bool) {
    let read_id = |index, saved| -> Vec<u16> {
        let len = unsafe { group_id(index, saved) };
        crate::web::units(len).collect()
    };
    let mut catalog = BTreeSet::new();
    for index in 0..groups {
        catalog.insert(read_id(index, false));
    }
    let mut loaded = BTreeSet::new();
    for index in 0..saved {
        let id = read_id(index, true);
        if catalog.contains(id.as_slice()) {
            loaded.insert(id);
            unsafe { group_keep(index) };
        }
    }
    unsafe { group_publish_loaded() };
    storage::workspace_save_groups();
    if !unsafe { group_prepare_rows() } {
        return;
    }
    if groups == 0 {
        unsafe { group_show_empty() };
        return;
    }
    let mut count = ViewText::default();
    for index in 0..groups {
        let id = read_id(index, false);
        let empty = unsafe { group_empty(index) };
        count.literal("(");
        count.append_view(unsafe { group_count_text(index) });
        count.literal(")");
        unsafe {
            group_row(
                index,
                loaded.contains(id.as_slice()),
                busy || empty,
                empty,
                count.0.as_ptr(),
                count.0.len(),
            )
        };
        count.0.clear();
    }
    unsafe { group_publish_rows() };
}

const COLUMNS: [(&str, bool); 8] = [
    ("lotteryParticipationCount", false),
    ("winningCount", false),
    ("totalDiamonds", true),
    ("spendDiamond", false),
    ("redBagParticipationCount", false),
    ("redBagWinningCount", false),
    ("redBagTotalDiamonds", true),
    ("redBagSpendDiamond", false),
];

#[unsafe(no_mangle)]
pub extern "C" fn grid_identity(index: usize, has_sequence: bool, wallet: f64, has_wallet: bool) {
    let label = &mut ViewText::default();
    let field =
        |key: &str, group: bool| unsafe { grid_identity_field(key.as_ptr(), key.len(), group) };
    let write = |column, label: &mut ViewText| {
        unsafe { grid_identity_text(column, label.0.as_ptr(), label.0.len()) };
        label.0.clear();
    };
    if has_sequence {
        label.append_view(field("seq", false));
    } else {
        label.literal(&(index + 1).to_string());
    }
    write(1, label);
    label.append_view(field("name", false));
    write(2, label);
    label.append_view(field("name", true));
    write(3, label);
    if has_wallet && wallet.is_finite() {
        label.append_view(field("walletDiamonds", false));
    } else {
        label.literal("0");
    }
    write(7, label);
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_begin() {
    GRID.with_borrow_mut(|grid| *grid = Grid::default());
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_mark(len: usize) {
    GRID.with_borrow_mut(|grid| {
        grid.selected.insert(crate::web::units(len).collect());
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_row(len: usize, wallet: f64) -> bool {
    let window_id: Vec<_> = crate::web::units(len).collect();
    let label = &mut ViewText::default();
    let values = COLUMNS.map(|(key, earned)| {
        let live = unsafe { grid_has_live_metric(key.as_ptr(), key.len()) };
        let raw = unsafe { grid_metric_input(key.as_ptr(), key.len(), live) };
        let value = if raw.is_finite() { raw } else { 0.0 };
        let class = if earned {
            "col-num col-earned"
        } else {
            "col-num"
        };
        label.number(value, false);
        unsafe {
            grid_metric_cell(label.0.as_ptr(), label.0.len(), class.as_ptr(), class.len());
        }
        label.0.clear();
        value
    });
    GRID.with_borrow_mut(|grid| {
        let selected = grid.selected.contains(window_id.as_slice());
        grid.rows += 1;
        grid.checked += usize::from(selected);
        for (sum, value) in grid.totals.iter_mut().zip(values) {
            *sum += value;
        }
        if wallet.is_finite() {
            grid.totals[8] += wallet;
        }
        selected
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_publish_rows(mounted: bool, count: usize, editing: bool) -> GridUpdate {
    match (mounted, count, editing) {
        (false, _, _) => GridUpdate::Keep,
        (true, 0, _) => GridUpdate::Empty,
        (true, _, true) => GridUpdate::Keep,
        (true, _, false) => GridUpdate::Replace,
    }
}

#[repr(u32)]
pub enum GridUpdate {
    Keep,
    Empty,
    Replace,
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_finish(busy: bool, groups: usize) {
    let grid = GRID.take();
    const TOGGLE: &str = "#account-grid-select-all";
    boolean(TOGGLE, "disabled", busy || grid.rows == 0);
    boolean(
        TOGGLE,
        "checked",
        grid.rows > 0 && grid.checked == grid.rows,
    );
    boolean(
        TOGGLE,
        "indeterminate",
        grid.checked > 0 && grid.checked < grid.rows,
    );
    property(
        "#board-selected-meta",
        "textContent",
        &format!("{groups} 个"),
    );
    let [
        joins,
        wins,
        earned,
        spent,
        red_joins,
        red_wins,
        red_earned,
        red_spent,
        wallet,
    ] = grid.totals;
    let mut label = ViewText::default();
    for (selector, value) in [
        ("#summary-windows", grid.rows as f64),
        ("#summary-participation", joins + red_joins),
        ("#summary-lottery-wins", wins),
        ("#summary-lottery-diamonds", earned),
        ("#summary-lottery-spend", spent),
        ("#summary-redbag-diamonds", red_earned),
        ("#summary-redbag-wins", red_wins),
        ("#summary-redbag-spend", red_spent),
        ("#summary-wallet", wallet),
    ] {
        let displayed = if value.trunc() == value {
            value
        } else {
            crate::reports::hundredths(value)
        };
        label.number(displayed, false);
        property_utf16(selector, "textContent", &label.0);
        label.0.clear();
    }
}
