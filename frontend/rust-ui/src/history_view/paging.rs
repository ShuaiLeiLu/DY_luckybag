use std::cell::Cell;

#[derive(Clone, Copy)]
struct Page {
    value: f64,
    numeric: bool,
    total: f64,
    size: Option<f64>,
}
thread_local! { static PAGE: Cell<Option<Page>> = const { Cell::new(None) }; }

pub(super) fn reset() {
    PAGE.set(None);
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn history_jump_value() -> f64;
    fn history_load_page(value: f64, advance_raw: bool, size: f64);
}

#[unsafe(no_mangle)]
pub extern "C" fn history_observe_page(
    present: bool,
    value: f64,
    numeric: bool,
    total: f64,
    size: f64,
    has_size: bool,
) {
    PAGE.set(present.then_some(Page {
        value,
        numeric,
        total,
        size: has_size.then_some(size),
    }));
}

pub(super) enum PageMove {
    Previous,
    Next,
    Jump,
}

pub(super) fn navigate(action: PageMove) {
    let Some(page) = PAGE.get() else {
        return;
    };
    let size = super::history_page_size();
    let (value, advance_raw) = match action {
        PageMove::Previous => (page.value - 1.0, false),
        // Legacy records with string page numbers used ECMAScript addition.
        PageMove::Next => (page.value + 1.0, !page.numeric),
        PageMove::Jump => {
            let pages = crate::reports::page_count(page.total, page.size.unwrap_or(size));
            let target = crate::reports::jump_to_page(unsafe { history_jump_value() }, pages);
            if target == 0.0 || target.is_nan() || (page.numeric && target == page.value) {
                crate::dom::property("#history-jump-input", "value", "");
                return;
            }
            (target, false)
        }
    };
    unsafe { history_load_page(value, advance_raw, size) }
}
