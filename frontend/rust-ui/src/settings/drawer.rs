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
    text_len: usize,
    ctrl: bool,
    alt: bool,
    meta: bool,
    signed_in: bool,
    hidden: bool,
) {
    match index {
        0 => super::settings_drawer(false),
        1 => {
            let tab = if crate::web::units(text_len).eq("global".encode_utf16()) {
                0
            } else if crate::web::units(text_len).eq("notifications".encode_utf16()) {
                1
            } else if crate::web::units(text_len).eq("account".encode_utf16()) {
                2
            } else {
                -1
            };
            super::settings_tab(tab);
        }
        2 => {
            if crate::web::units(text_len).eq("Escape".encode_utf16()) && !hidden {
                super::settings_drawer(false);
            }
            let is_x = text_len == 1
                && matches!(
                    crate::web::units(1).next(),
                    Some(u) if u == b'x' as u16 || u == b'X' as u16
                );
            if ctrl && alt && meta && is_x {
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
