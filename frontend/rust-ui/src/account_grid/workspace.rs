use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Default)]
struct RemovedWindows {
    insertion_order: BTreeMap<Vec<u16>, u64>,
    next: u64,
}

thread_local! {
    static REMOVED: RefCell<RemovedWindows> = RefCell::default();
}

const CATALOG: u32 = 0;
const LOADED: u32 = 1;
const SELECTED: u32 = 2;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn workspace_group_id(source: u32, index: usize) -> usize;
    fn workspace_window_count(group: usize) -> usize;
    fn workspace_window_id(group: usize, window: usize) -> usize;
    fn workspace_emit_removed(id: *const u16, len: usize);
    fn workspace_emit_window(group: usize, window: usize);
    fn workspace_group_identity(source: u32, index: usize) -> usize;
    fn workspace_append_group(source: u32, index: usize);
    fn workspace_commit_groups();
    fn workspace_no_selection(p: *const u8, n: usize);
    fn workspace_selected_window_id(index: usize) -> usize;
    fn workspace_group_number(index: usize) -> f64;
    fn workspace_emit_group_number(id: f64);
    fn workspace_update_controls();
    fn workspace_check_runtime();
}

fn identifier(source: u32, index: usize) -> Vec<u16> {
    crate::web::units(unsafe { workspace_group_id(source, index) }).collect()
}

fn window_id(group: usize, window: usize) -> Vec<u16> {
    crate::web::units(unsafe { workspace_window_id(group, window) }).collect()
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_mark_removed(len: usize) {
    let id = crate::web::units(len).collect();
    REMOVED.with_borrow_mut(|state| {
        if let std::collections::btree_map::Entry::Vacant(slot) = state.insertion_order.entry(id) {
            slot.insert(state.next);
            state.next += 1;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_reset_removed() {
    REMOVED.with_borrow_mut(|state| *state = RemovedWindows::default());
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_snapshot_removed() {
    REMOVED.with_borrow(|state| {
        let mut entries: Vec<_> = state.insertion_order.iter().collect();
        entries.sort_unstable_by_key(|(_, order)| **order);
        for (id, _) in entries {
            unsafe { workspace_emit_removed(id.as_ptr(), id.len()) };
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_loaded_windows(groups: usize, loaded: usize) {
    let ids: BTreeSet<_> = (0..loaded).map(|i| identifier(LOADED, i)).collect();
    for group in 0..groups {
        if !ids.contains(&identifier(CATALOG, group)) {
            continue;
        }
        for window in 0..unsafe { workspace_window_count(group) } {
            let id = window_id(group, window);
            if !REMOVED.with_borrow(|state| state.insertion_order.contains_key(&id)) {
                unsafe { workspace_emit_window(group, window) };
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_load_groups(
    groups: usize,
    selected: usize,
    loaded: usize,
    append: bool,
) -> bool {
    let catalog: Vec<_> = (0..groups).map(|i| identifier(CATALOG, i)).collect();
    let known: BTreeSet<_> = catalog.iter().map(Vec::as_slice).collect();
    let mut valid = BTreeSet::new();
    let mut accepted = Vec::new();
    for index in 0..selected {
        let id = identifier(SELECTED, index);
        if known.contains(id.as_slice()) && valid.insert(id) {
            accepted.push(index);
        }
    }
    if append && valid.is_empty() {
        let message = "请先选择窗口分组";
        unsafe { workspace_no_selection(message.as_ptr(), message.len()) };
        return false;
    }
    let kept = 0..if append { loaded } else { 0 };
    let entries = kept
        .map(|index| (LOADED, index))
        .chain(accepted.into_iter().map(|index| (SELECTED, index)));
    let mut seen = HashSet::new();
    for (source, index) in entries {
        if !append || seen.insert(unsafe { workspace_group_identity(source, index) }) {
            unsafe { workspace_append_group(source, index) };
        }
    }
    unsafe { workspace_commit_groups() };
    if append {
        for (group, id) in catalog.iter().enumerate() {
            if valid.contains(id) {
                for window in 0..unsafe { workspace_window_count(group) } {
                    let id = window_id(group, window);
                    REMOVED.with_borrow_mut(|state| state.insertion_order.remove(&id));
                }
            }
        }
    } else {
        workspace_reset_removed();
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_apply_groups(
    groups: usize,
    selected: usize,
    loaded: usize,
    append: bool,
) -> bool {
    if !workspace_load_groups(groups, selected, loaded, append) {
        return false;
    }
    super::storage::workspace_save_groups();
    unsafe {
        workspace_update_controls();
        workspace_check_runtime();
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_groups_for_windows(groups: usize, selected: usize) {
    let ids: BTreeSet<Vec<u16>> = (0..selected)
        .map(|index| crate::web::units(unsafe { workspace_selected_window_id(index) }).collect())
        .collect();
    for group in 0..groups {
        if (0..unsafe { workspace_window_count(group) })
            .any(|window| ids.contains(&window_id(group, window)))
        {
            let id = unsafe { workspace_group_number(group) };
            if id.is_finite() && id > 0.0 && id.fract() == 0.0 {
                unsafe { workspace_emit_group_number(id) };
            }
        }
    }
}
