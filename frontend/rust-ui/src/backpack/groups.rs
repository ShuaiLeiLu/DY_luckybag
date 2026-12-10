use std::collections::BTreeSet;

const STORAGE_KEY: &str = "fuqi-backpack-query-groups";

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn inventory_group_selection(stored: bool, key: *const u8, len: usize) -> usize;
    fn inventory_store_group_selection(key: *const u8, len: usize);
    pub(super) fn inventory_sync_clean_controls();
    fn inventory_group_id(index: usize, selected: bool) -> usize;
    fn inventory_group_option(index: usize, selected: bool);
    fn inventory_group_windows(index: usize) -> usize;
    fn inventory_group_sequence(group: usize, window: usize) -> f64;
    fn inventory_add_window(group: usize, window: usize, sequence: f64);
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_group_changed() {
    unsafe {
        inventory_store_group_selection(STORAGE_KEY.as_ptr(), STORAGE_KEY.len());
        inventory_sync_clean_controls();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_groups(groups: usize, has_options: bool, render_options: bool) {
    let id = |index, selected| -> Vec<u16> {
        crate::web::units(unsafe { inventory_group_id(index, selected) }).collect()
    };
    let count = unsafe {
        inventory_group_selection(
            render_options && !has_options,
            STORAGE_KEY.as_ptr(),
            STORAGE_KEY.len(),
        )
    };
    let selection: BTreeSet<_> = (0..count).map(|index| id(index, true)).collect();
    let mut sequence = 1.0;
    for group in 0..groups {
        let selected = selection.contains(&id(group, false));
        if render_options {
            unsafe { inventory_group_option(group, selected) };
        } else if selected {
            for window in 0..unsafe { inventory_group_windows(group) } {
                let original = unsafe { inventory_group_sequence(group, window) };
                let displayed = if original > 0.0 { original } else { sequence };
                unsafe { inventory_add_window(group, window, displayed) };
                sequence += 1.0;
            }
        }
    }
}
