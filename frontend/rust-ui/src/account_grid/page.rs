struct Control {
    selector: &'static str,
    event: &'static str,
    action: &'static str,
    requires_idle: bool,
}

const TOOLBAR: &[Control] = &[
    Control {
        selector: "#manage-collection-ck",
        event: "click",
        action: "manager",
        requires_idle: false,
    },
    Control {
        selector: "#refresh-task-accounts",
        event: "click",
        action: "refresh",
        requires_idle: true,
    },
    Control {
        selector: "#task-account-groups",
        event: "change",
        action: "groupsChanged",
        requires_idle: false,
    },
    Control {
        selector: "#task-account-open",
        event: "click",
        action: "loadGroups",
        requires_idle: true,
    },
    Control {
        selector: "#remove-task-windows",
        event: "click",
        action: "remove",
        requires_idle: false,
    },
    Control {
        selector: "#test-bag-start-form",
        event: "submit",
        action: "preventSubmit",
        requires_idle: false,
    },
    Control {
        selector: "#test-bag-start-template",
        event: "change",
        action: "templateChanged",
        requires_idle: false,
    },
    Control {
        selector: "#edit-selected-template",
        event: "click",
        action: "editTemplate",
        requires_idle: false,
    },
    Control {
        selector: "#stop-selected-live-lottery",
        event: "click",
        action: "stop",
        requires_idle: false,
    },
    Control {
        selector: "#start-live-lottery",
        event: "click",
        action: "start",
        requires_idle: false,
    },
];
const GRID: &[Control] = &[
    Control {
        selector: "#account-grid-rows",
        event: "change",
        action: "rowsChanged",
        requires_idle: false,
    },
    Control {
        selector: "#account-grid-select-all",
        event: "change",
        action: "selectAll",
        requires_idle: false,
    },
    Control {
        selector: "#account-grid-rows",
        event: "dblclick",
        action: "copyCell",
        requires_idle: false,
    },
    Control {
        selector: "#bind-window-template",
        event: "click",
        action: "assignTemplate",
        requires_idle: false,
    },
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn board_page_install_bridge();
    fn board_page_present() -> bool;
    fn board_page_listen(s: *const u8, n: usize, e: *const u8, m: usize, index: usize);
    fn board_page_dispatch(p: *const u8, len: usize);
    fn board_page_bind_panels();
    fn board_page_register();
    fn board_page_refresh_catalog();
    fn board_page_refresh_live();
    fn board_page_refresh_schedules();
    fn board_page_enter_collection();
    fn board_page_clear_live();
    fn board_page_clear_groups();
    fn board_page_clear_catalog();
    fn board_page_redraw();
}

fn listen(controls: &[Control], offset: usize) {
    for (index, control) in controls.iter().enumerate() {
        let Control {
            selector, event, ..
        } = control;
        unsafe {
            board_page_listen(
                selector.as_ptr(),
                selector.len(),
                event.as_ptr(),
                event.len(),
                offset + index,
            )
        };
    }
}

pub(crate) fn board_page_mount() {
    unsafe { board_page_install_bridge() };
    if !unsafe { board_page_present() } {
        return;
    }
    super::preferences::board_preferences_mount();
    listen(TOOLBAR, 0);
    unsafe { board_page_bind_panels() };
    listen(GRID, TOOLBAR.len());
    unsafe { board_page_register() };
}

#[unsafe(no_mangle)]
pub extern "C" fn board_page_event(index: usize, busy: bool) {
    let control = if index < TOOLBAR.len() {
        TOOLBAR.get(index)
    } else {
        GRID.get(index - TOOLBAR.len())
    };
    if let Some(control) = control {
        if !control.requires_idle || !busy {
            let action = control.action;
            unsafe { board_page_dispatch(action.as_ptr(), action.len()) };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_page_enter() {
    unsafe {
        board_page_refresh_catalog();
        board_page_refresh_live();
        board_page_refresh_schedules();
        board_page_enter_collection();
    }
}

pub(super) fn refresh_live_and_collection() {
    unsafe {
        board_page_refresh_live();
        board_page_enter_collection();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn board_page_reset() {
    super::preferences::board_preferences_reset();
    super::refresh::board_live_begin();
    unsafe { board_page_clear_live() };
    super::refresh::board_catalog_begin();
    unsafe { board_page_clear_groups() };
    super::workspace::workspace_reset_removed();
    super::storage::reset_group_key();
    unsafe {
        board_page_clear_catalog();
        board_page_redraw();
    }
}
