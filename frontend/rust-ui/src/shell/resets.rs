use std::cell::Cell;

thread_local! { static REGISTERED: Cell<usize> = const { Cell::new(0) }; }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn shell_call_reset(index: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_register_reset() -> usize {
    let index = REGISTERED.get();
    REGISTERED.set(index + 1);
    index
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_run_resets() {
    // A page may register another callback during cleanup, just as with the
    // original live array iterator. Each invocation starts at the first page.
    let mut index = 0;
    while index < REGISTERED.get() {
        unsafe { shell_call_reset(index) };
        index += 1;
    }
}
