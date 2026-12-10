use std::cell::Cell;

thread_local! {
    static DIRTY: Cell<bool> = const { Cell::new(false) };
    static SESSION: Cell<u64> = const { Cell::new(0) };
    static READ: Cell<u64> = const { Cell::new(0) };
    static NEXT_ACTION: Cell<u64> = const { Cell::new(0) };
    static ACTION: Cell<Option<u64>> = const { Cell::new(None) };
}

fn positive_safe(n: f64) -> bool {
    (1.0..=9_007_199_254_740_991.0).contains(&n) && n.trunc() == n
}

#[unsafe(no_mangle)]
pub extern "C" fn template_read_cache() {
    if !unsafe { template_cache_available() } {
        return;
    }
    for index in 0..unsafe { template_cache_load() } {
        if positive_safe(unsafe { template_cache_number(index, false) })
            && positive_safe(unsafe { template_cache_number(index, true) })
            && unsafe { template_cache_has_name_payload(index) }
        {
            unsafe { template_cache_keep(index) };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_dirty() -> bool {
    DIRTY.get()
}
#[unsafe(no_mangle)]
pub extern "C" fn template_set_dirty(dirty: bool) {
    DIRTY.set(dirty);
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_selected_record(index: usize, previous: bool) -> bool;
    fn template_merge_record(index: usize, draft_index: i32);
    fn template_copy_editor(source: u32, active_payload: bool) -> bool;
    fn template_refresh_editor();
    pub(super) fn template_current_row(index: usize, editing: bool) -> bool;
    fn template_keep_draft(source: u32);
    fn template_replace_draft(index: usize);
    fn template_first_selection();
    fn template_reopen_row(index: usize);
    fn template_keep_editor(index: usize);
    fn template_clear_editor();
    pub(super) fn template_remember_current();
    fn template_removed_alias(index: usize) -> usize;
    fn template_removed_row(index: usize) -> bool;
    fn template_append_survivor(index: usize);
    fn template_rest_reference(field: usize) -> usize;
    fn template_clear_reference(field: usize);
    fn template_rebind_removed_windows();
    fn template_publish_survivors() -> bool;
    fn template_open_first_survivor();
    fn template_confirmed_id_matches(index: usize) -> bool;
    fn template_replace_confirmed(index: usize);
    fn template_append_confirmed();
    fn template_publish_confirmed() -> usize;
    fn template_open_confirmed();
    fn template_refresh_notice(p: *const u8, n: usize, failed: bool);
    pub(super) fn template_sync_board_choices();
    fn template_emit_cards();
    fn template_finish_list();
    fn template_reset_record();
    fn template_default_payload();
    fn template_display_normalized();
    fn template_cache_available() -> bool;
    fn template_cache_load() -> usize;
    fn template_cache_number(index: usize, revision: bool) -> f64;
    fn template_cache_has_name_payload(index: usize) -> bool;
    fn template_cache_keep(index: usize);
    fn template_cache_write();
    fn template_read_request(id: u64, method: *const u8, len: usize);
    fn template_apply_read();
}

#[unsafe(no_mangle)]
pub extern "C" fn template_reset_editor() {
    unsafe { template_reset_record() };
    DIRTY.set(false);
    crate::dom::property("#template-editor-title", "textContent", "任务模板");
    unsafe {
        template_default_payload();
        template_refresh_editor();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_display_list(count: usize) {
    template_choose_selection(count);
    unsafe {
        template_sync_board_choices();
        template_emit_cards();
    }
    template_reconcile_editor(count);
    unsafe { template_finish_list() };
}

#[unsafe(no_mangle)]
pub extern "C" fn template_update_list(from_read: bool) {
    if !from_read {
        template_read_begin();
    }
    unsafe {
        template_display_normalized();
        if template_cache_available() {
            template_cache_write();
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_commit(kind: u32, count: usize) {
    const APPEND: u32 = 0;
    const RENAME: u32 = 1;
    const SAVE: u32 = 2;
    if kind == SAVE {
        DIRTY.set(false);
    }
    match kind {
        APPEND => unsafe { template_append_confirmed() },
        RENAME | SAVE => {
            for i in 0..count {
                if unsafe { template_confirmed_id_matches(i) } {
                    unsafe { template_replace_confirmed(i) };
                }
            }
        }
        _ => return,
    }
    let published = unsafe { template_publish_confirmed() };
    if kind != RENAME
        && let Some(i) = (0..published).find(|&i| unsafe { template_confirmed_id_matches(i) })
    {
        unsafe { template_reopen_row(i) };
    } else {
        unsafe { template_open_confirmed() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_remove(rows: usize, aliases: usize) {
    let mut removed = std::collections::HashSet::new();
    for index in 0..aliases {
        let len = unsafe { template_removed_alias(index) };
        if len > 0 {
            removed.insert(crate::web::units(len).collect::<Vec<_>>());
        }
    }
    for index in 0..rows {
        if unsafe { template_removed_row(index) } {
            continue;
        }
        unsafe { template_append_survivor(index) };
        for field in 0..2 {
            let len = unsafe { template_rest_reference(field) };
            if len > 0 && removed.contains(&crate::web::units(len).collect::<Vec<_>>()) {
                unsafe { template_clear_reference(field) };
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_apply_removal(rows: usize, aliases: usize) {
    template_remove(rows, aliases);
    unsafe {
        template_rebind_removed_windows();
        if template_publish_survivors() {
            template_open_first_survivor();
        }
    }
    super::feedback::template_after_mutation(3, false, 0.0);
}

// Source indices address the record's savedPayload, payload, or the operation's fallback.
const SAVED: u32 = 0;
const PAYLOAD: u32 = 1;
const FALLBACK: u32 = 2;

#[unsafe(no_mangle)]
pub extern "C" fn template_open_editor(
    select: bool,
    busy: bool,
    has_saved: bool,
    saved_object: bool,
    payload_object: bool,
) {
    if select {
        if busy {
            return;
        }
        unsafe { template_remember_current() };
    }
    let source = if saved_object {
        SAVED
    } else if !has_saved && payload_object {
        PAYLOAD
    } else {
        FALLBACK
    };
    DIRTY.set(unsafe { template_copy_editor(source, payload_object) });
    unsafe { template_refresh_editor() };
}

fn first_row(count: usize, editing: bool) -> Option<usize> {
    (0..count).find(|&i| unsafe { template_current_row(i, editing) })
}

#[unsafe(no_mangle)]
pub extern "C" fn template_finish_refresh(
    current_read: bool,
    refreshed: bool,
    editing: bool,
    count: usize,
) {
    if !current_read {
        return;
    }
    let message = if refreshed {
        if editing {
            if count == 0 {
                unsafe { template_clear_editor() };
            } else {
                let row = first_row(count, true).unwrap_or(0);
                unsafe { template_reopen_row(row) };
            }
        }
        "模板列表已更新"
    } else {
        "模板同步失败，当前使用本地缓存"
    };
    unsafe { template_refresh_notice(message.as_ptr(), message.len(), !refreshed) };
}

#[unsafe(no_mangle)]
pub extern "C" fn template_remember_editor(
    count: usize,
    valid: bool,
    editing: bool,
    has_saved: bool,
    payload_object: bool,
) {
    if valid && editing {
        let source = if has_saved {
            SAVED
        } else if payload_object {
            PAYLOAD
        } else {
            FALLBACK
        };
        unsafe { template_keep_draft(source) };
        if let Some(index) = first_row(count, true) {
            unsafe { template_replace_draft(index) };
        }
    }
}

fn template_choose_selection(count: usize) {
    if first_row(count, false).is_none() {
        unsafe { template_first_selection() };
    }
}

fn template_reconcile_editor(count: usize) {
    match first_row(count, false) {
        Some(i) if unsafe { template_current_row(i, true) } => unsafe { template_keep_editor(i) },
        Some(i) => unsafe { template_reopen_row(i) },
        None => unsafe { template_clear_editor() },
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_merge(count: usize, previous: usize) {
    let draft = if DIRTY.get() {
        (0..previous).find(|&i| unsafe { template_selected_record(i, true) })
    } else {
        None
    };
    for i in 0..count {
        let source = draft.filter(|_| unsafe { template_selected_record(i, false) });
        unsafe { template_merge_record(i, source.map_or(-1, |index| index as i32)) };
    }
}

fn template_read_begin() -> u64 {
    READ.update(|id| id.wrapping_add(1));
    READ.get()
}
#[unsafe(no_mangle)]
pub extern "C" fn template_read_current(id: u64, authenticated: bool, same_key: bool) -> bool {
    authenticated && same_key && READ.get() == id
}

#[unsafe(no_mangle)]
pub extern "C" fn template_start_read() {
    let method = "listTemplates";
    unsafe { template_read_request(template_read_begin(), method.as_ptr(), method.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn template_read_received(id: u64, authenticated: bool, same_key: bool) -> bool {
    if !template_read_current(id, authenticated, same_key) {
        return false;
    }
    unsafe { template_apply_read() };
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn template_read_failure(
    id: u64,
    authenticated: bool,
    same_key: bool,
    unauthorized: bool,
    cached_rows: usize,
) -> u32 {
    const IGNORE: u32 = 0;
    const USE_CACHE: u32 = 1;
    const PROPAGATE: u32 = 2;
    if template_read_current(id, authenticated, same_key) {
        if cached_rows == 0 {
            PROPAGATE
        } else {
            USE_CACHE
        }
    } else if !authenticated && unauthorized {
        // The current request can log out before its rejection reaches this handler.
        PROPAGATE
    } else {
        IGNORE
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn template_session() -> u64 {
    SESSION.get()
}
#[unsafe(no_mangle)]
pub extern "C" fn template_session_current(id: u64, authenticated: bool, same_key: bool) -> bool {
    authenticated && same_key && SESSION.get() == id
}
#[unsafe(no_mangle)]
pub extern "C" fn template_action_begin(busy: bool, current: bool) -> u64 {
    if busy || !current {
        return 0;
    }
    NEXT_ACTION.update(|id| id.wrapping_add(1).max(1));
    let id = NEXT_ACTION.get();
    ACTION.set(Some(id));
    id
}
#[unsafe(no_mangle)]
pub extern "C" fn template_action_owns(id: u64) -> bool {
    ACTION.get() == Some(id)
}
#[unsafe(no_mangle)]
pub extern "C" fn template_action_finish(id: u64) -> bool {
    if !template_action_owns(id) {
        return false;
    }
    ACTION.set(None);
    true
}
#[unsafe(no_mangle)]
pub extern "C" fn template_session_reset() {
    SESSION.update(|id| id.wrapping_add(1));
    template_read_begin();
    DIRTY.set(false);
    if ACTION.take().is_some() {
        crate::operations::cancel();
    }
}
