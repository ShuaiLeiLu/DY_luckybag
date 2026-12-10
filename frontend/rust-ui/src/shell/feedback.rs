#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn shell_find_toast_host(id: *const u8, len: usize) -> bool;
    fn shell_present_toast(class: *const u8, length: usize, hold_ms: u32, fade_ms: u32);
    fn shell_write_banner(success: bool);
    fn shell_fallback_toast();
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_message(has_banner: bool, has_text: bool, success: bool, fallback: bool) {
    if has_banner {
        unsafe { shell_write_banner(success) };
    } else if has_text && fallback {
        unsafe { shell_fallback_toast() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_feedback(has_content: bool, failed: bool) {
    let host = "toast-container";
    if !has_content || !unsafe { shell_find_toast_host(host.as_ptr(), host.len()) } {
        return;
    }
    let class = if failed {
        "floating-toast is-error"
    } else {
        "floating-toast"
    };
    unsafe { shell_present_toast(class.as_ptr(), class.len(), 2400, 180) };
}
