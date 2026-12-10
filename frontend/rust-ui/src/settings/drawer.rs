use crate::dom::{boolean, focus, property};

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn settings_attach(selector: *const u8, len: usize, event: *const u8, n: usize, index: usize);
    fn settings_key_prevent();
    fn settings_open_from_key();
    fn settings_user_meta();
    fn settings_load_notifications();
    fn settings_load_diagnostics();
    fn settings_refresh_user();
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_open_drawer(signed_in: bool) {
    if !signed_in {
        return;
    }
    super::settings_drawer(true);
    unsafe { settings_user_meta() };
    super::settings_tab(0);
    unsafe {
        settings_load_notifications();
        crate::account_grid::board_read_concurrency();
        settings_load_diagnostics();
        settings_refresh_user();
    }
    focus("#close-settings");
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_bind_drawer() {
    for (index, (selector, event)) in [
        ("#settings-backdrop, #close-settings", "click"),
        ("[data-settings-tab]", "click"),
        ("", "keydown"),
    ]
    .iter()
    .copied()
    .enumerate()
    {
        unsafe {
            settings_attach(
                selector.as_ptr(),
                selector.len(),
                event.as_ptr(),
                event.len(),
                index,
            )
        };
    }
    property("#feishu-daily-time", "value", "20:00");
}

#[unsafe(no_mangle)]
pub extern "C" fn settings_drawer_event(
    index: usize,
    tab: i32,
    escape: bool,
    unlock: bool,
    signed_in: bool,
    hidden: bool,
) {
    match index {
        0 => super::settings_drawer(false),
        1 => super::settings_tab(tab),
        2 => {
            if escape && !hidden {
                super::settings_drawer(false);
            }
            if unlock {
                unsafe { settings_key_prevent() };
                boolean("#developer-options", "hidden", false);
                if signed_in && hidden {
                    unsafe { settings_open_from_key() };
                }
            }
        }
        _ => (),
    }
}
