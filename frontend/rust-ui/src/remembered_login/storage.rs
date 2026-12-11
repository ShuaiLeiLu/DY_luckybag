// Storage and JSON objects belong to the WebView. Only field presence and type
// cross this boundary; the preference rules do not need the credential bytes.
const PRIMARY: &str = "rememberedUser";
const LEGACY: &str = "zhisuan-remembered-login";

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn remembered_fetch(key: *const u8, len: usize) -> bool;
    fn remembered_decode() -> bool;
    fn remembered_opted_out() -> bool;
    fn remembered_read_fields(valid: bool, enabled: bool);
    fn remembered_encode(protected: bool, plain: bool);
    fn remembered_windows() -> bool;
    fn remembered_put(key: *const u8, len: usize, legacy: bool);
    fn remembered_exists(key: *const u8, len: usize) -> bool;
    fn remembered_prepare_clear(has_override: bool) -> bool;
}

#[unsafe(no_mangle)]
pub extern "C" fn remembered_read() {
    unsafe {
        if !remembered_fetch(PRIMARY.as_ptr(), PRIMARY.len()) {
            remembered_fetch(LEGACY.as_ptr(), LEGACY.len());
        }
        let valid = remembered_decode();
        remembered_read_fields(valid, valid && !remembered_opted_out());
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn remembered_write(remember: bool, has_protected: bool) {
    let protected = remember && has_protected;
    unsafe {
        let plain = !protected && !remembered_windows() && remember;
        remembered_encode(protected, plain);
        remembered_put(PRIMARY.as_ptr(), PRIMARY.len(), false);
        if remembered_exists(LEGACY.as_ptr(), LEGACY.len()) {
            remembered_put(LEGACY.as_ptr(), LEGACY.len(), true);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn remembered_clear_password(has_override: bool) {
    remembered_read();
    let remember = unsafe { remembered_prepare_clear(has_override) };
    remembered_write(remember, false);
}
