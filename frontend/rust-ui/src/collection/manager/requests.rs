use crate::dom::{boolean, property};
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};

const ADD: &str = "#add-manual-ck";
thread_local! {
    static NEXT_REVIEW: Cell<u64> = const { Cell::new(0) };
    static CHECK: Cell<u64> = const { Cell::new(0) };
    static MANUAL: Cell<u64> = const { Cell::new(0) };
    static CATALOG: Cell<u64> = const { Cell::new(0) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn manager_review_notice(p: *const u8, len: usize, detail: bool, failed: bool);
    fn manager_review_refresh();
    fn manager_review_status(index: usize) -> f64;
    fn manager_review_assign(index: usize, status: u32);
    fn manager_review_invalid(p: *const u8, len: usize);
    fn manager_review_request(manual: bool, request: u64, method: *const u8, len: usize);
    fn manager_review_loading(loading: bool);
    fn manager_review_read() -> i32;
    fn manager_review_auth() -> bool;
    fn manager_review_count() -> usize;
    fn manager_review_commit(manual: bool) -> usize;
    fn manager_review_usable() -> usize;
    fn manager_review_has_error() -> bool;
    fn manager_review_identity(checked: bool, index: usize) -> u32;
    fn manager_review_copy_status(current: usize, checked: usize);
}

fn notice(message: &str, detail: bool, failed: bool) {
    unsafe { manager_review_notice(message.as_ptr(), message.len(), detail, failed) };
}

fn active_review(manual: bool) -> &'static std::thread::LocalKey<Cell<u64>> {
    if manual { &MANUAL } else { &CHECK }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_catalog_begin() -> u64 {
    CATALOG.update(|id| id.wrapping_add(1).max(1));
    CATALOG.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_catalog_current(request: u64, authenticated: bool) -> bool {
    authenticated && request != 0 && CATALOG.get() == request
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_catalog_failed(request: u64, authenticated: bool, has_message: bool) {
    if manager_catalog_current(request, authenticated) {
        notice("获取分组列表失败", has_message, true);
    }
}

fn manager_review_begin(manual: bool, count: usize, added: usize, authenticated: bool) -> u64 {
    let lane = active_review(manual);
    if !authenticated || lane.get() != 0 || (!manual && super::manager_busy()) {
        return 0;
    }
    if count == 0 {
        notice(
            if manual {
                "请输入 CK"
            } else {
                "请先导入 CK"
            },
            false,
            true,
        );
        return 0;
    }
    if manual && added == 0 {
        notice("输入的 CK 已存在", false, true);
        return 0;
    }
    NEXT_REVIEW.update(|id| id.wrapping_add(1).max(1));
    let id = NEXT_REVIEW.get();
    lane.set(id);
    if manual {
        boolean(ADD, "disabled", true);
        boolean(super::MANUAL_INPUT, "disabled", true);
        property(ADD, "textContent", "检测中...");
    }
    id
}

fn manager_review_current(manual: bool, request: u64, authenticated: bool) -> bool {
    authenticated && request != 0 && active_review(manual).get() == request
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_review_apply(count: usize, response: usize, valid_array: bool) -> bool {
    if !valid_array || count != response {
        let message = "CK 检查结果无效";
        unsafe { manager_review_invalid(message.as_ptr(), message.len()) };
        return false;
    }
    for index in 0..count {
        let valid = unsafe { manager_review_status(index) } == 1.0;
        unsafe { manager_review_assign(index, if valid { 1 } else { 2 }) };
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_review_mark_invalid(count: usize) {
    for index in 0..count {
        unsafe { manager_review_assign(index, 2) };
    }
}

fn manager_review_result(
    manual: bool,
    request: u64,
    authenticated: bool,
    failed: bool,
    has_message: bool,
    count: usize,
    usable: usize,
) {
    if !manager_review_current(manual, request, authenticated) {
        return;
    }
    if manual {
        boolean(super::MANUAL_INPUT, "disabled", false);
        if !failed {
            property(super::MANUAL_INPUT, "value", "");
        }
        super::manager_close_manual(false);
    }
    if failed {
        notice("检查CK状态失败", has_message, true);
    } else {
        unsafe { manager_review_refresh() };
        if manual {
            notice(
                &format!("新增 {count} 个 CK，可用 {usable} 个"),
                false,
                false,
            );
        } else {
            notice("检查完成", false, false);
        }
    }
}

fn manager_review_finish(manual: bool, request: u64, has_input: bool) -> bool {
    if request == 0 || active_review(manual).get() != request {
        return false;
    }
    active_review(manual).set(0);
    if manual {
        reset_manual(has_input);
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_submit_review(
    manual: bool,
    count: usize,
    added: usize,
    authenticated: bool,
) {
    let request = manager_review_begin(manual, count, added, authenticated);
    if request != 0 {
        let method = "Workspace.CheckLotteryCookies";
        unsafe { manager_review_request(manual, request, method.as_ptr(), method.len()) };
    }
}

fn review_loading(active: bool) {
    let loading = super::manager_loading(false, active);
    unsafe { manager_review_loading(loading) };
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_prepare_review(manual: bool) {
    if !manual {
        review_loading(true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_receive_review(manual: bool, request: u64, transport_failed: bool) {
    let current = || manager_review_current(manual, request, unsafe { manager_review_auth() });
    if !current() {
        return;
    }
    let count = unsafe { manager_review_count() };
    let failed = if transport_failed {
        true
    } else {
        let response = unsafe { manager_review_read() };
        if !current() {
            return;
        }
        // A decoder exception already carries the IPC error. Other invalid replies need a message.
        response == -2 || !manager_review_apply(count, response as usize, response >= 0)
    };
    if failed {
        manager_review_mark_invalid(count);
    }
    let committed = unsafe { manager_review_commit(manual) };
    let usable = if manual && !failed {
        unsafe { manager_review_usable() }
    } else {
        0
    };
    manager_review_result(
        manual,
        request,
        unsafe { manager_review_auth() },
        failed,
        unsafe { manager_review_has_error() },
        committed,
        usable,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_abort_review(manual: bool, request: u64) {
    manager_review_result(
        manual,
        request,
        unsafe { manager_review_auth() },
        true,
        unsafe { manager_review_has_error() },
        0,
        0,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_cleanup_review(manual: bool, request: u64, has_input: bool) {
    if manager_review_finish(manual, request, has_input) && !manual {
        review_loading(false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn manager_merge_review(current: usize, reviewed: usize) {
    let mut checked: BTreeMap<u32, VecDeque<usize>> = BTreeMap::new();
    for index in 0..reviewed {
        let id = unsafe { manager_review_identity(true, index) };
        checked.entry(id).or_default().push_back(index);
    }
    for index in 0..current {
        let id = unsafe { manager_review_identity(false, index) };
        if let Some(source) = checked.get_mut(&id).and_then(VecDeque::pop_front) {
            unsafe { manager_review_copy_status(index, source) };
        }
    }
}

fn reset_manual(has_input: bool) {
    boolean(super::MANUAL_INPUT, "disabled", false);
    property(ADD, "textContent", "添加并检测");
    super::manager_set_manual_submit(has_input);
}

pub(super) fn reset_account() {
    CHECK.set(0);
    MANUAL.set(0);
    property(super::MANUAL_INPUT, "value", "");
    reset_manual(false);
}
