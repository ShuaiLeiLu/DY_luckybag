use crate::web::units;
use std::{cell::RefCell, collections::HashMap};

#[derive(Default)]
struct Routes {
    current: Option<usize>,
    handlers: HashMap<usize, usize>,
}

thread_local! { static ROUTES: RefCell<Routes> = RefCell::default(); }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn navigation_bind(selector: *const u8, len: usize);
    fn navigation_drawer();
    fn navigation_leave();
    fn navigation_route_token() -> usize;
    fn navigation_default_token(name: *const u8, len: usize) -> usize;
    fn navigation_nodes(selector: *const u8, len: usize) -> usize;
    fn navigation_id(index: usize, tab: bool) -> usize;
    fn navigation_mark(index: usize, tab: bool, selected: bool);
    fn navigation_authenticated() -> bool;
    fn navigation_enter();
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_register_view(route: usize) -> usize {
    ROUTES.with_borrow_mut(|routes| {
        let slot = routes.handlers.len();
        *routes.handlers.entry(route).or_insert(slot)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_find_view(route: usize) -> isize {
    ROUTES.with_borrow(|routes| {
        routes
            .handlers
            .get(&route)
            .map_or(-1, |slot| *slot as isize)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_current_view() -> usize {
    let current = ROUTES.with_borrow(|routes| routes.current);
    current.unwrap_or_else(|| {
        let name = "task-board";
        unsafe { navigation_default_token(name.as_ptr(), name.len()) }
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_set_current_view(route: usize) {
    ROUTES.with_borrow_mut(|routes| routes.current = Some(route));
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_bind_navigation() {
    let selector = "#workspace-topbar [data-view]";
    unsafe { navigation_bind(selector.as_ptr(), selector.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_navigate(len: usize, string_route: bool, from_tab: bool, busy: bool) {
    if from_tab && busy {
        return;
    }
    let route: Vec<u16> = units(len).collect();
    if string_route && route.iter().copied().eq("diagnostics".encode_utf16()) {
        unsafe { navigation_drawer() };
        return;
    }
    unsafe {
        navigation_leave();
        shell_set_current_view(navigation_route_token());
    }
    for (selector, tab) in [
        (".workspace-frame > section.view", false),
        ("[data-view]", true),
    ] {
        let count = unsafe { navigation_nodes(selector.as_ptr(), selector.len()) };
        for index in 0..count {
            let selected = string_route && {
                let len = unsafe { navigation_id(index, tab) };
                len == route.len() && units(len).eq(route.iter().copied())
            };
            unsafe { navigation_mark(index, tab, selected) };
        }
    }
    if unsafe { navigation_authenticated() } {
        unsafe { navigation_enter() };
    }
}
