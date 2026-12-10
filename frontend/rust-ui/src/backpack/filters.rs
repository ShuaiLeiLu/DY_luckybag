#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn backpack_filter_range(start: usize, end: usize);
}

// Ranges refer to the original WebView UTF-16 string, including surrogate pairs.
#[unsafe(no_mangle)]
pub extern "C" fn backpack_filter_names(len: usize) {
    let mut start = None;
    let mut end = 0;
    for (index, unit) in crate::web::units(len).enumerate() {
        if matches!(unit, 0x7c | 0x2c | 0xff0c | 0x3001 | 10 | 13) {
            if let Some(first) = start.take() {
                unsafe { backpack_filter_range(first, end) };
            }
        } else if !crate::js_whitespace(unit) {
            start.get_or_insert(index);
            end = index + 1;
        }
    }
    if let Some(first) = start {
        unsafe { backpack_filter_range(first, end) };
    }
}
