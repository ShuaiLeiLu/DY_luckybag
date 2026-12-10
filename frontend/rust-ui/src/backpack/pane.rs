use crate::dom::{boolean, property};
use crate::web::ViewText;
use std::cell::RefCell;

thread_local! { static WINDOW: RefCell<Option<Vec<u16>>> = const { RefCell::new(None) }; }

#[unsafe(no_mangle)]
pub extern "C" fn inventory_select_window(summary: bool, length: usize) {
    WINDOW.set((!summary).then(|| crate::web::units(length).collect()));
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_is_summary() -> bool {
    WINDOW.with_borrow(Option::is_none)
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_matches_window(length: usize) -> bool {
    WINDOW.with_borrow(|selected| match selected {
        Some(id) => id.len() == length && id.iter().copied().eq(crate::web::units(length)),
        None => length == 4 && "null".encode_utf16().eq(crate::web::units(length)),
    })
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn inventory_draw_summary();
    fn inventory_summary_card(index: usize) -> usize;
    fn inventory_batch_field(item: usize, batch: usize, expiry: bool) -> usize;
    fn inventory_batch_line(label: *const u16, len: usize);
    fn inventory_detail_card(index: usize, fallback: *const u8, len: usize);
    fn inventory_commit_cards(detail: bool);
    fn inventory_selected_window(index: usize) -> bool;
    fn inventory_draw_detail(index: usize) -> bool;
    fn inventory_detail_count() -> usize;
    fn inventory_detail_quantity(index: usize) -> f64;
    fn inventory_return_to_summary();
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_draw_pane(aggregate: bool, items: u32, windows: usize, mounted: bool) {
    super::summary::inventory_pane(aggregate, items, mounted);
    if !mounted {
        return;
    }
    if aggregate {
        unsafe { inventory_draw_summary() };
        if items == 0 {
            super::summary::inventory_empty_summary(windows != 0);
        } else {
            let mut label = ViewText::default();
            for index in 0..items {
                let item = index as usize;
                for batch in 0..unsafe { inventory_summary_card(item) } {
                    label.append_view(unsafe { inventory_batch_field(item, batch, true) });
                    label.literal(" ×");
                    label.append_view(unsafe { inventory_batch_field(item, batch, false) });
                    unsafe { inventory_batch_line(label.0.as_ptr(), label.0.len()) };
                    label.0.clear();
                }
            }
            unsafe { inventory_commit_cards(false) };
        }
        return;
    }
    let Some(index) = (0..windows).find(|&i| unsafe { inventory_selected_window(i) }) else {
        unsafe { inventory_return_to_summary() };
        return;
    };
    if !unsafe { inventory_draw_detail(index) } {
        super::summary::inventory_empty_detail(false);
        return;
    }
    let mut any = false;
    for i in 0..unsafe { inventory_detail_count() } {
        if unsafe { inventory_detail_quantity(i) } > 0.0 {
            let fallback = "未知道具";
            unsafe { inventory_detail_card(i, fallback.as_ptr(), fallback.len()) };
            any = true;
        }
    }
    if any {
        unsafe { inventory_commit_cards(true) };
    } else {
        super::summary::inventory_empty_detail(true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_controls(busy: bool, has_select: bool, groups: usize, checked: usize) {
    let state = super::backpack_state();
    if has_select {
        boolean("#backpack-query-backpack", "disabled", busy || groups == 0);
    }
    let start = "#start-backpack-room-probe";
    boolean(start, "hidden", state != 0);
    property(start, "textContent", &format!("开始清空（{checked}）"));
    boolean(start, "disabled", busy || state != 0 || checked == 0);
    boolean("#stop-backpack-room-probe", "hidden", state == 0);
    boolean("#stop-backpack-room-probe", "disabled", state == 2);
}
