#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn picker_flags(index: usize) -> u32;
    fn picker_option(index: i32, prefix: *const u8, len: usize);
    fn picker_publish(index: i32);
    fn assignment_id(index: usize, source: u32) -> usize;
    fn assignment_state(index: usize) -> u32;
    fn assignment_commit(window: usize, template: usize, remember: bool);
    fn assignment_replace(window: usize);
    fn assignment_read_cache();
    fn assignment_collect_windows() -> usize;
    fn assignment_removed_id() -> usize;
    fn assignment_write_cache();
}

const CATALOG_ID: u32 = 0;
const WINDOW_ID: u32 = 1;
const CACHED_ID: u32 = 2;

fn template_id(index: usize, source: u32) -> impl Iterator<Item = u16> {
    crate::web::units(unsafe { assignment_id(index, source) })
}

fn replace_board_template(windows: usize) {
    let len = unsafe { assignment_removed_id() };
    let removed: Vec<_> = crate::web::units(len).collect();
    for index in 0..windows {
        let matches = |source| template_id(index, source).eq(removed.iter().copied());
        if matches(WINDOW_ID) || matches(CACHED_ID) {
            unsafe { assignment_replace(index) };
        }
    }
}

fn resolve_board_templates(templates: usize, windows: usize) {
    if templates == 0 || windows == 0 {
        return;
    }
    let mut ids = std::collections::HashMap::new();
    let id = |i, source| template_id(i, source).collect::<Vec<_>>();
    for window in 0..windows {
        const SCHEDULED: u32 = 1;
        const HAS_TEMPLATE: u32 = 2;
        const UNBOUND: u32 = 4;
        let state = unsafe { assignment_state(window) };
        if state & SCHEDULED != 0 {
            continue;
        }
        if ids.is_empty() {
            for index in 0..templates {
                ids.entry(id(index, CATALOG_ID)).or_insert(index);
            }
        }
        let selected = ids
            .get(&id(window, WINDOW_ID))
            .or_else(|| ids.get(&id(window, CACHED_ID)))
            .copied()
            .unwrap_or(0);
        unsafe {
            assignment_commit(
                window,
                selected,
                state & HAS_TEMPLATE != 0 && state & UNBOUND != 0,
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn resolve_board_template_cache(templates: usize) {
    if templates != 0 {
        unsafe { assignment_read_cache() };
        let windows = unsafe { assignment_collect_windows() };
        resolve_board_templates(templates, windows);
        unsafe { assignment_write_cache() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn replace_board_template_cache(has_replacement: bool) {
    if has_replacement {
        unsafe { assignment_read_cache() };
        let windows = unsafe { assignment_collect_windows() };
        replace_board_template(windows);
        unsafe { assignment_write_cache() };
    }
}

const VALID_PAYLOAD: u32 = 1;
const RED_BAG: u32 = 2;
const SELECTED: u32 = 4;

#[unsafe(no_mangle)]
pub extern "C" fn board_template_controls(value_len: usize) {
    for selector in ["#test-bag-start-template", "#edit-selected-template"] {
        crate::dom::boolean(selector, "disabled", value_len == 0);
    }
}

fn append(index: i32, prefix: &str) {
    unsafe { picker_option(index, prefix.as_ptr(), prefix.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn board_template_options(count: usize, window: bool, legacy_name: bool) {
    let mut first = None;
    let mut selected = None;
    for index in 0..count {
        let flags = unsafe { picker_flags(index) };
        if !window && flags & VALID_PAYLOAD == 0 {
            continue;
        }
        let index = index as i32;
        first.get_or_insert(index);
        if flags & SELECTED != 0 {
            selected.get_or_insert(index);
        }
        append(
            index,
            if flags & RED_BAG != 0 {
                "红包 · "
            } else {
                "福袋 · "
            },
        );
    }
    if window {
        if legacy_name && selected.is_none() {
            append(count as i32, "");
        }
        // Try the window's stored ID, even when it has no matching option.
        unsafe { picker_publish(-2) };
    } else {
        if first.is_none() {
            append(-1, "请选择任务模板");
        }
        unsafe { picker_publish(selected.or(first).unwrap_or(-1)) };
    }
}
