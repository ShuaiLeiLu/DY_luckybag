use std::cell::Cell;

const DAILY: &[(&str, &str)] = &[
    ("窗口信息", ""),
    ("日期 / 范围", ""),
    ("福袋参与", "lottery_participation_count"),
    ("福袋中奖", "lottery_win_count"),
    ("福袋中奖率", "lottery_win_rate"),
    ("福袋获得", "lottery_earned_diamonds"),
    ("福袋消耗", "lottery_spent_diamonds"),
    ("红包参与", "redpacket_participation_count"),
    ("红包中奖", "redpacket_win_count"),
    ("红包中奖率", "redpacket_win_rate"),
    ("红包获得", "redpacket_earned_diamonds"),
    ("红包消耗", "redpacket_spent_diamonds"),
    ("当日获得", "daily_total_earned_diamonds"),
    ("钱包钻石", "wallet_diamonds"),
];
const WINNING: &[&str] = &[
    "序号",
    "窗口名称",
    "分组名称",
    "类型",
    "参与口令",
    "奖品",
    "直播间",
    "主播",
    "进房时间",
    "停留时长",
];
const GIFTS: &[&str] = &[
    "序号",
    "窗口名称",
    "分组名称",
    "礼物",
    "单价",
    "直播间",
    "主播",
    "送礼时间",
    "账号",
];

#[derive(Clone, Copy, Default, PartialEq)]
#[repr(u32)]
enum Mode {
    #[default]
    Daily,
    Winning,
    Gift,
}

#[cfg(target_arch = "wasm32")]
mod events;
#[cfg(target_arch = "wasm32")]
pub(crate) use events::history_mount;
#[cfg(target_arch = "wasm32")]
mod groups;
#[cfg(target_arch = "wasm32")]
mod images;
#[cfg(target_arch = "wasm32")]
mod paging;
#[cfg(target_arch = "wasm32")]
mod summary;

#[derive(Clone, Copy)]
struct View {
    mode: Mode,
    by_account: bool,
    size: f64,
    sort: Option<(usize, bool)>, // column and ascending direction
}
impl Default for View {
    fn default() -> Self {
        Self {
            mode: Mode::Daily,
            by_account: false,
            size: 20.0,
            sort: None,
        }
    }
}
impl View {
    fn columns(self, spans_days: bool, mut emit: impl FnMut(&str, bool, i32)) {
        if self.mode == Mode::Daily {
            for (index, &(title, key)) in DAILY.iter().enumerate() {
                let title = if self.by_account && spans_days && key == "daily_total_earned_diamonds"
                {
                    "累计获得"
                } else {
                    title
                };
                let order = match self.sort {
                    Some((i, ascending)) if i == index => {
                        if ascending {
                            1
                        } else {
                            -1
                        }
                    }
                    _ => 0,
                };
                emit(title, !key.is_empty(), order);
            }
        } else {
            for title in if self.mode == Mode::Winning {
                WINNING
            } else {
                GIFTS
            } {
                emit(title, false, 0);
            }
        }
    }
    fn sort_column(&mut self, index: usize) {
        if self.mode != Mode::Daily || DAILY.get(index).is_none_or(|(_, key)| key.is_empty()) {
            return;
        }
        self.sort = match self.sort {
            Some((previous, false)) if previous == index => Some((index, true)),
            Some((previous, true)) if previous == index => None,
            _ => Some((index, false)),
        };
    }
}
thread_local! {
    static VIEW: Cell<View> = Cell::new(View::default());
    static REQUEST: Cell<u64> = const { Cell::new(0) };
    #[cfg(target_arch = "wasm32")]
    static APPLIED_QUERY: Cell<bool> = const { Cell::new(false) };
}
fn history_request() -> u64 {
    REQUEST.update(|n| n.wrapping_add(1));
    REQUEST.get()
}
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn history_current(id: u64) -> bool {
    REQUEST.get() == id
}
fn history_reset() {
    history_request();
    #[cfg(target_arch = "wasm32")]
    {
        paging::reset();
        APPLIED_QUERY.set(false);
    }
    VIEW.set(View::default());
}
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn history_mode() -> u32 {
    VIEW.get().mode as u32
}
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn history_set_mode(value: u32) {
    let mode = match value {
        0 => Mode::Daily,
        1 => Mode::Winning,
        2 => Mode::Gift,
        _ => return,
    };
    VIEW.update(|v| View { mode, ..v });
}
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn history_by_account() -> bool {
    VIEW.get().by_account
}
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn history_set_account(by_account: bool) {
    VIEW.update(|v| View { by_account, ..v });
}
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn history_page_size() -> f64 {
    VIEW.get().size
}
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn history_set_size(value: f64) {
    VIEW.update(|v| View {
        size: if value == 0.0 || value.is_nan() {
            20.0
        } else {
            value
        },
        ..v
    });
}
#[cfg_attr(target_arch = "wasm32", unsafe(no_mangle))]
pub extern "C" fn history_sort(index: usize) {
    VIEW.update(|mut v| {
        v.sort_column(index);
        v
    });
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use crate::dom::{attribute, boolean, property, toggle_class};
    #[link(wasm_import_module = "view")]
    unsafe extern "C" {
        fn history_header(ptr: *const u8, len: usize, sortable: bool, index: usize);
        fn history_empty_row(columns: usize, ptr: *const u8, len: usize);
        fn history_next_row() -> bool;
        fn history_query_paging(size: f64);
        fn history_query_date(key: *const u8, len: usize, id: *const u8, id_len: usize);
        fn history_filter_group_present(index: usize) -> bool;
        fn history_filter_append_group(index: usize);
        fn history_filter_value(id: *const u8, len: usize) -> usize;
        fn history_filter_slice(key: *const u8, len: usize, start: usize, end: usize);
        fn history_query_text(key: *const u8, len: usize, value: *const u8, size: usize);
        fn history_clear_groups();
        fn history_observe_result();
        fn history_paint_headers() -> usize;
        fn history_paint_overview();
        fn history_paint_body(columns: usize);
        fn history_paint_footer();
        fn history_element_present(selector: *const u8, len: usize) -> bool;
    }
    fn pressed(selector: &str, active: bool) {
        toggle_class(selector, "is-active", active);
        attribute(
            selector,
            "aria-pressed",
            if active { "true" } else { "false" },
        );
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn history_set_dates(len: usize, reset: bool) {
        if reset {
            history_reset();
            property("#history-page-size", "value", "20");
            for selector in ["#history-window", "#history-keyword"] {
                property(selector, "value", "");
            }
            unsafe { history_clear_groups() };
        }
        let date = String::from_utf16_lossy(&crate::web::units(len).collect::<Vec<_>>());
        for selector in ["#history-from", "#history-through"] {
            property(selector, "value", &date);
        }
        if reset {
            history_sync_controls();
        }
    }

    pub(super) fn history_sync_controls() {
        let view = VIEW.get();
        let daily = view.mode == Mode::Daily;
        for (selector, mode) in [
            (r#"[data-history-mode="daily"]"#, Mode::Daily),
            (r#"[data-history-mode="winning"]"#, Mode::Winning),
            (r#"[data-history-mode="gift"]"#, Mode::Gift),
        ] {
            pressed(selector, view.mode == mode);
        }
        pressed(r#"[data-history-granularity="account"]"#, view.by_account);
        pressed(r#"[data-history-granularity="daily"]"#, !view.by_account);
        boolean("#history-granularity-wrap", "hidden", !daily);
        boolean("#history-keyword-wrap", "hidden", daily);
        boolean("#daily-statistics", "hidden", !daily);
        property(
            "#history-keyword",
            "placeholder",
            if view.mode == Mode::Winning {
                "奖品/直播间/主播"
            } else {
                "礼物/直播间/房间ID"
            },
        );
    }
    fn write_kind(mode: Mode) {
        let key = "kind";
        let value = match mode {
            Mode::Daily => "daily",
            Mode::Winning => "winning",
            Mode::Gift => "gift",
        };
        unsafe { history_query_text(key.as_ptr(), key.len(), value.as_ptr(), value.len()) };
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn history_begin_query(has_kind: bool, requested_mode: u32) -> u64 {
        let current = history_mode();
        if !has_kind {
            write_kind(VIEW.get().mode);
        } else if requested_mode <= Mode::Gift as u32 && requested_mode != current {
            history_set_mode(requested_mode);
            history_sync_controls();
        }
        history_request()
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn history_render_result() {
        let present = |id: &str| unsafe { history_element_present(id.as_ptr(), id.len()) };
        unsafe {
            history_observe_result();
            let columns = history_paint_headers();
            if present("#daily-statistics") {
                history_paint_overview();
            }
            if present("#history-rows") {
                history_paint_body(columns);
                if present("#history-footer-summary") {
                    history_paint_footer();
                }
            }
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn history_headers(spans_days: bool) -> usize {
        let mut count = 0;
        VIEW.get().columns(spans_days, |title, sortable, order| {
            let sorted;
            let label = if order == 0 {
                title
            } else {
                sorted = format!("{title} {}", if order > 0 { "↑" } else { "↓" });
                &sorted
            };
            unsafe { history_header(label.as_ptr(), label.len(), sortable, count) };
            count += 1;
        });
        count
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn history_render_headers() -> usize {
        let from_len = crate::dom::input_len("#history-from");
        let from: Vec<u16> = crate::web::units(from_len).collect();
        let through_len = crate::dom::input_len("#history-through");
        let through: Vec<u16> = crate::web::units(through_len).collect();
        history_headers(from != through)
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn history_body(has_records: bool, columns: usize) -> bool {
        if !has_records {
            let label = "暂无数据";
            unsafe { history_empty_row(columns, label.as_ptr(), label.len()) };
            return false;
        }
        while unsafe { history_next_row() } {}
        VIEW.get().mode == Mode::Gift
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn history_filter(group_count: usize) {
        let view = VIEW.get();
        let text = |key: &str, value: &str| unsafe {
            history_query_text(key.as_ptr(), key.len(), value.as_ptr(), value.len())
        };
        write_kind(view.mode);
        unsafe { history_query_paging(view.size) };
        for (key, id) in [("from", "history-from"), ("through", "history-through")] {
            unsafe { history_query_date(key.as_ptr(), key.len(), id.as_ptr(), id.len()) };
        }
        for index in 0..group_count {
            if unsafe { history_filter_group_present(index) } {
                unsafe { history_filter_append_group(index) };
            }
        }
        trimmed_filter("history-window", "windowName");
        if view.mode == Mode::Daily {
            text(
                "granularity",
                if view.by_account { "account" } else { "daily" },
            );
            if let Some((index, ascending)) = view.sort {
                text("sortField", DAILY[index].1);
                text("sortOrder", if ascending { "ascend" } else { "descend" });
            }
        } else {
            trimmed_filter("history-keyword", "keyword");
        }
    }

    fn trimmed_filter(id: &str, key: &str) {
        let length = unsafe { history_filter_value(id.as_ptr(), id.len()) };
        let (start, end) = crate::web::trimmed_bounds(length);
        if start != end {
            unsafe { history_filter_slice(key.as_ptr(), key.len(), start, end) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sorting_cycles_and_switching_columns_restarts_descending() {
        history_reset();
        history_sort(2);
        assert_eq!(VIEW.get().sort, Some((2, false)));
        history_sort(2);
        assert_eq!(VIEW.get().sort, Some((2, true)));
        history_sort(4);
        assert_eq!(VIEW.get().sort, Some((4, false)));
        history_sort(4);
        history_sort(4);
        assert_eq!(VIEW.get().sort, None);
    }
    #[test]
    fn page_reset_and_subsequent_requests_retire_pending_responses() {
        let old = history_request();
        let new = history_request();
        assert!(!history_current(old) && history_current(new));
        history_set_mode(1);
        history_set_account(true);
        history_set_size(50.0);
        assert_eq!(
            (history_mode(), history_by_account(), history_page_size()),
            (1, true, 50.0)
        );
        let mut titles = Vec::new();
        VIEW.get()
            .columns(true, |s, _, _| titles.push(s.to_owned()));
        assert_eq!(titles, WINNING);
        history_reset();
        assert!(!history_current(new));
        assert_eq!(
            (history_mode(), history_by_account(), history_page_size()),
            (0, false, 20.0)
        );
    }
}
