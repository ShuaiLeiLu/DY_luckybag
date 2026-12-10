use crate::web::ViewText;
use std::cell::RefCell;

const GROUPS: &str = "zhisuan-task-account-groups:";
const REMOVED: &str = "zhisuan-task-removed-windows:";
const TEMPLATES: &str = "zhisuan-task-window-templates:";

thread_local! {
    static GROUP_KEY: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn workspace_storage_username() -> isize;
    fn workspace_storage_key(key: *const u16, len: usize);
    fn workspace_read_ids(removed: bool);
    fn workspace_write_ids(removed: bool) -> bool;
    fn workspace_template_cache(write: bool);
}

fn key(prefix: &str) -> Vec<u16> {
    let len = unsafe { workspace_storage_username() };
    let mut key = ViewText::default();
    if len >= 0 {
        key.literal(prefix);
        key.append_view(len as usize);
    }
    key.0
}

fn select(key: &[u16]) -> bool {
    unsafe { workspace_storage_key(key.as_ptr(), key.len()) };
    !key.is_empty()
}

pub(super) fn reset_group_key() {
    GROUP_KEY.with_borrow_mut(Vec::clear);
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_restore_groups() {
    let groups = key(GROUPS);
    if !select(&groups) || GROUP_KEY.with_borrow(|loaded| *loaded == groups) {
        return;
    }
    GROUP_KEY.replace(groups);
    unsafe { workspace_read_ids(false) };
    select(&key(REMOVED));
    unsafe { workspace_read_ids(true) };
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_save_groups() {
    let mut groups = GROUP_KEY.with_borrow(Vec::clone);
    if groups.is_empty() {
        groups = key(GROUPS);
    }
    if select(&groups) {
        GROUP_KEY.replace(groups);
        if unsafe { workspace_write_ids(false) } && select(&key(REMOVED)) {
            unsafe { workspace_write_ids(true) };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_template_key() -> bool {
    select(&key(TEMPLATES))
}

#[unsafe(no_mangle)]
pub extern "C" fn workspace_window_templates(write: bool) {
    if workspace_template_key() {
        unsafe { workspace_template_cache(write) };
    }
}
