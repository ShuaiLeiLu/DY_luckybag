use super::{
    history_by_account, history_mode, history_set_account, history_set_mode, history_set_size,
    paging::{PageMove, navigate},
};

#[derive(Clone, Copy)]
enum Action {
    Mode,
    Granularity,
    Filter,
    Today,
    Reset,
    PageSize,
    Previous,
    Next,
    Jump,
}

const CONTROLS: &[(&str, &str, Action)] = &[
    ("[data-history-mode]", "click", Action::Mode),
    ("[data-history-granularity]", "click", Action::Granularity),
    ("#history-filter", "submit", Action::Filter),
    ("#history-today", "click", Action::Today),
    ("#history-reset", "click", Action::Reset),
    ("#history-page-size", "change", Action::PageSize),
    ("#history-prev", "click", Action::Previous),
    ("#history-next", "click", Action::Next),
    ("#history-jump-input", "keydown", Action::Jump),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn history_listen(s: *const u8, n: usize, e: *const u8, m: usize, index: usize);
    fn history_prevent_default();
    fn history_edit_dates(reset: bool);
    fn history_submit_first(from_form: bool);
    fn history_load_sorted_page(page: usize);
    fn history_initial_size(size: f64);
    fn history_refresh_groups();
    fn history_capture_query() -> i32;
    fn history_fetch_query(id: u64, method: *const u8, len: usize);
    fn history_publish_query();
    fn history_has_start_date() -> bool;
    fn history_register_page();
    fn history_clear_query();
    fn history_render_empty();
    fn history_edit_dates_to_default();
    fn history_load_first();
}

#[unsafe(no_mangle)]
pub extern "C" fn history_header_click(index: usize) {
    super::history_sort(index);
    unsafe { history_load_sorted_page(1) };
}

#[unsafe(no_mangle)]
pub extern "C" fn history_mount(present: bool) -> bool {
    if present {
        unsafe { history_initial_size(super::history_page_size()) };
        history_bind_controls();
        unsafe { history_edit_dates(false) };
        super::web::history_sync_controls();
        unsafe { history_register_page() };
    }
    present
}

#[unsafe(no_mangle)]
pub extern "C" fn history_reset_page() {
    unsafe {
        history_clear_query();
        history_edit_dates_to_default();
        history_render_empty();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn history_prepare_refresh() {
    unsafe {
        history_refresh_groups();
        if !history_has_start_date() {
            history_edit_dates(false);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn history_refresh_tab() {
    history_prepare_refresh();
    unsafe { history_load_first() };
}

#[unsafe(no_mangle)]
pub extern "C" fn history_load() {
    unsafe { history_refresh_groups() };
    // A truthy, unrecognized kind must reach the API without changing the tab.
    let kind = unsafe { history_capture_query() };
    let request = super::web::history_begin_query(kind != -2, kind as u32);
    let method = "listHistory";
    unsafe { history_fetch_query(request, method.as_ptr(), method.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn history_received(request: u64) {
    if super::history_current(request) {
        super::APPLIED_QUERY.set(true);
        unsafe { history_publish_query() };
    }
}

fn history_bind_controls() {
    for (i, &(s, e, _)) in CONTROLS.iter().enumerate() {
        unsafe { history_listen(s.as_ptr(), s.len(), e.as_ptr(), e.len(), i) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn history_control_event(
    index: usize,
    text_len: usize,
    size: f64,
    busy: bool,
    signed_in: bool,
) {
    let Some(&(_, _, action)) = CONTROLS.get(index) else {
        return;
    };
    match action {
        Action::Mode => {
            let mode = if crate::web::units(text_len).eq("daily".encode_utf16()) {
                0
            } else if crate::web::units(text_len).eq("winning".encode_utf16()) {
                1
            } else if crate::web::units(text_len).eq("gift".encode_utf16()) {
                2
            } else {
                u32::MAX
            };
            if busy || mode == history_mode() {
                return;
            }
            history_set_mode(mode);
            super::web::history_sync_controls();
        }
        Action::Granularity => {
            let granularity = if crate::web::units(text_len).eq("daily".encode_utf16()) {
                0
            } else if crate::web::units(text_len).eq("account".encode_utf16()) {
                1
            } else {
                u32::MAX
            };
            if busy || granularity == u32::from(history_by_account()) {
                return;
            }
            history_set_account(granularity == 1);
            super::web::history_sync_controls();
        }
        Action::Filter => unsafe { history_prevent_default() },
        Action::Today | Action::Reset => unsafe {
            history_edit_dates(matches!(action, Action::Reset))
        },
        Action::PageSize => {
            history_set_size(size);
            if !signed_in {
                return;
            }
        }
        Action::Previous | Action::Next | Action::Jump => {
            let enter = crate::web::units(text_len).eq("Enter".encode_utf16());
            let page = match action {
                Action::Previous => PageMove::Previous,
                Action::Next => PageMove::Next,
                _ if enter => {
                    unsafe { history_prevent_default() };
                    PageMove::Jump
                }
                _ => return,
            };
            if !busy && super::APPLIED_QUERY.get() {
                navigate(page);
            }
            return;
        }
    }
    unsafe { history_submit_first(matches!(action, Action::Filter)) };
}
