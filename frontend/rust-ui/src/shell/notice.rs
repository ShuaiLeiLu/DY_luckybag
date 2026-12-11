use crate::web::{trimmed_bounds, ui_http_url};
use std::cell::RefCell;

#[derive(Default)]
struct Ticker {
    rows: Vec<usize>,
    current: usize,
    generation: u64,
}

thread_local! { static TICKER: RefCell<Ticker> = RefCell::default(); }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn notice_text_length(index: usize) -> usize;
    fn notice_row_type(index: usize) -> f64;
    fn notice_url(index: usize) -> usize;
    fn notice_show(
        index: i32,
        title_start: usize,
        title_end: usize,
        url_start: usize,
        url_end: usize,
    );
    fn notice_interval(generation: u64, milliseconds: u32);
    fn notice_commit(success: bool) -> usize;
}

#[unsafe(no_mangle)]
pub extern "C" fn notice_response(request: u64, signed_in: bool, success: bool) {
    if signed_in && super::shell_current(false, request) {
        let count = unsafe { notice_commit(success) };
        notice_replace(count);
    }
}

fn render(row: Option<usize>) {
    let Some(index) = row else {
        unsafe { notice_show(-1, 0, 0, 0, 0) };
        return;
    };
    let (title_start, title_end) = trimmed_bounds(unsafe { notice_text_length(index) });
    let (url_start, url_end) = if unsafe { notice_row_type(index) } == 2.0 {
        let len = unsafe { notice_url(index) };
        if ui_http_url(len) {
            trimmed_bounds(len)
        } else {
            (0, 0)
        }
    } else {
        (0, 0)
    };
    unsafe { notice_show(index as i32, title_start, title_end, url_start, url_end) };
}

#[unsafe(no_mangle)]
pub extern "C" fn notice_replace(count: usize) {
    let rows: Vec<_> = (0..count)
        .filter(|&i| trimmed_bounds(unsafe { notice_text_length(i) }).1 != 0)
        .collect();
    let first = rows.first().copied();
    let delay = if rows.len() > 1 { 10_000 } else { 0 };
    let generation = TICKER.with_borrow_mut(|ticker| {
        ticker.rows = rows;
        ticker.current = 0;
        ticker.generation = ticker.generation.wrapping_add(1);
        ticker.generation
    });
    render(first);
    unsafe { notice_interval(generation, delay) };
}

#[unsafe(no_mangle)]
pub extern "C" fn notice_tick(generation: u64) {
    let next = TICKER.with_borrow_mut(|ticker| {
        if generation != ticker.generation || ticker.rows.len() < 2 {
            return None;
        }
        ticker.current = (ticker.current + 1) % ticker.rows.len();
        Some(ticker.rows[ticker.current])
    });
    if next.is_some() {
        render(next);
    }
}
