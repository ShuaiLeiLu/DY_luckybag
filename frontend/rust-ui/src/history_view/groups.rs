#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn history_group_identity(index: usize, selected: bool) -> usize;
    fn history_group_option(selected: bool);
}

#[unsafe(no_mangle)]
pub extern "C" fn history_groups(selected: usize, rows: usize) {
    // The view assigns consecutive IDs to raw names. Zero denotes a falsy value.
    const SELECTED: u8 = 1;
    const EMITTED: u8 = 2;
    let mut flags = vec![0u8];
    for index in 0..selected {
        let id = unsafe { history_group_identity(index, true) };
        if id >= flags.len() {
            flags.resize(id + 1, 0);
        }
        flags[id] = SELECTED;
    }
    for index in 0..rows {
        let id = unsafe { history_group_identity(index, false) };
        if id == 0 {
            continue;
        }
        if id >= flags.len() {
            flags.resize(id + 1, 0);
        }
        if flags[id] & EMITTED == 0 {
            flags[id] |= EMITTED;
            unsafe { history_group_option(flags[id] & SELECTED != 0) };
        }
    }
}
