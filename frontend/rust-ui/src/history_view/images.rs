#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn history_image_id(index: usize) -> usize;
    fn history_image_include(index: usize);
    fn history_image_fetch(method: *const u8, len: usize);
    fn history_image_read_map() -> bool;
    fn history_image_url(index: usize) -> usize;
    fn history_image_connected(index: usize) -> bool;
    fn history_image_replace(index: usize, fallback: *const u8, len: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn history_image_request(count: usize) {
    let mut seen = std::collections::HashSet::new();
    for index in 0..count {
        let len = unsafe { history_image_id(index) };
        if len != 0 && seen.insert(crate::web::units(len).collect::<Vec<_>>()) {
            unsafe { history_image_include(index) };
        }
    }
    if !seen.is_empty() {
        let method = "Workspace.GetGiftImages";
        unsafe { history_image_fetch(method.as_ptr(), method.len()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn history_image_response(count: usize, current: bool) {
    if !current || !unsafe { history_image_read_map() } {
        return;
    }
    for index in 0..count {
        let len = unsafe { history_image_url(index) };
        if crate::web::ui_http_url(len) && unsafe { history_image_connected(index) } {
            let fallback = "礼物";
            unsafe { history_image_replace(index, fallback.as_ptr(), fallback.len()) };
        }
    }
}
