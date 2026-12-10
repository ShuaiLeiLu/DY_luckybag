use crate::web::{http_url, trimmed_bounds, units};
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Query {
    id: u64,
    view: u64,
    total: usize,
    index: usize,
}

thread_local! {
    static REQUEST: Cell<u64> = const { Cell::new(0) };
    static QUERY: Cell<Option<Query>> = const { Cell::new(None) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn backpack_room_text(start: usize, end: usize);
    fn backpack_room_error(p: *const u8, len: usize);
    fn backpack_query_reset();
    fn backpack_query_log(
        index: usize,
        prefix: *const u8,
        prefix_len: usize,
        suffix: *const u8,
        suffix_len: usize,
        failed: bool,
    );
    fn backpack_query_set_checked(index: usize, selected: bool);
    fn backpack_query_notice(p: *const u8, len: usize);
    fn backpack_query_auth() -> bool;
    fn backpack_query_capture_filters();
    fn backpack_query_send(index: usize, method: *const u8, len: usize);
    fn backpack_query_decode() -> bool;
    fn backpack_query_store(index: usize, failed: bool);
    fn backpack_query_matched() -> f64;
    fn backpack_query_render();
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_room_url(len: usize) -> bool {
    let (start, end) = trimmed_bounds(len);
    let error = if start == end {
        "请填写直播间地址，例如 https://live.douyin.com/123456"
    } else if !http_url(units(end).skip(start)) {
        "请输入有效的抖音直播间地址，例如 https://live.douyin.com/123456"
    } else {
        unsafe { backpack_room_text(start, end) };
        return true;
    };
    unsafe { backpack_room_error(error.as_ptr(), error.len()) };
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_query_start(total: usize, preserve: bool) -> u64 {
    if !unsafe { backpack_query_auth() } {
        return 0;
    }
    let view = super::backpack_view();
    if !preserve {
        unsafe { backpack_query_reset() };
    }
    unsafe { backpack_query_capture_filters() };
    REQUEST.update(|id| id.wrapping_add(1).max(1));
    let id = REQUEST.get();
    queue(Query {
        id,
        view,
        total,
        index: 0,
    });
    id
}

pub(super) fn cancel() {
    QUERY.set(None);
}

fn current(id: u64) -> Option<Query> {
    QUERY.get().filter(|query| {
        query.id == id && query.view == super::backpack_view() && unsafe { backpack_query_auth() }
    })
}

fn queue(query: Query) {
    if query.index == query.total {
        cancel();
        let message = format!("背包查询完成（共 {} 个窗口）", query.total);
        unsafe { backpack_query_notice(message.as_ptr(), message.len()) };
    } else {
        QUERY.set(Some(query));
        log(
            query.index,
            "正在查询窗口 ",
            &format!(" ({}/{})…", query.index + 1, query.total),
            false,
        );
        let method = "Workspace.ReadAccountBackpack";
        unsafe { backpack_query_send(query.index, method.as_ptr(), method.len()) };
    }
}

fn log(index: usize, prefix: &str, suffix: &str, failed: bool) {
    unsafe {
        backpack_query_log(
            index,
            prefix.as_ptr(),
            prefix.len(),
            suffix.as_ptr(),
            suffix.len(),
            failed,
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_query_receive(id: u64, index: usize, transport_failed: bool) {
    let Some(query) = current(id).filter(|query| query.index == index) else {
        return;
    };
    let failed = transport_failed || !unsafe { backpack_query_decode() };
    if current(id).is_none() {
        return;
    }
    unsafe {
        backpack_query_store(index, failed);
        backpack_query_set_checked(index, !failed && backpack_query_matched() > 0.0);
    }
    if failed {
        log(index, "", "：查询失败 - ", true);
    }
    unsafe { backpack_query_render() };
    if current(id).is_some() {
        queue(Query {
            index: index + 1,
            ..query
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_query_release(id: u64) {
    if QUERY.get().is_some_and(|query| query.id == id) {
        cancel();
    }
}
