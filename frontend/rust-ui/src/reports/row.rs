use crate::history_view::history_by_account;
use crate::web::ViewText;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn row_present(record: bool, key: *const u8, len: usize, nullish_fallback: bool) -> bool;
    fn row_field(record: bool, key: *const u8, len: usize) -> usize;
    fn row_cell();
    fn row_write(
        tag: *const u8,
        tag_len: usize,
        class: *const u8,
        class_len: usize,
        label: *const u16,
        label_len: usize,
    );
    fn row_time(record: bool, key: *const u8, len: usize, numeric: bool) -> usize;
    fn row_detail_string(key: *const u8, len: usize) -> usize;
    fn row_details_equal(
        first: *const u8,
        first_len: usize,
        last: *const u8,
        last_len: usize,
    ) -> bool;
    fn row_anchor_link(label: *const u16, len: usize, title: *const u16, title_len: usize);
    fn row_gift_begin();
    fn row_gift_image(label: *const u16, len: usize);
    fn row_gift_placeholder(has_id: bool, label: *const u16, len: usize);
    fn row_gift_caption(label: *const u16, len: usize);
    fn report_input(key: *const u8, len: usize) -> f64;
}

impl ViewText {
    fn write(&mut self, tag: &str, class: &str) {
        unsafe {
            row_write(
                tag.as_ptr(),
                tag.len(),
                class.as_ptr(),
                class.len(),
                self.0.as_ptr(),
                self.0.len(),
            )
        };
        self.0.clear();
    }
}

#[derive(Clone, Copy)]
enum Part {
    Literal(&'static str),
    Detail(&'static str),
    Record(&'static str),
    BeijingDate,
}
use Part::*;

impl Part {
    fn present(self) -> bool {
        self.available(false)
    }

    fn available(self, nullish_fallback: bool) -> bool {
        match self {
            Detail(s) | Record(s) => unsafe {
                row_present(
                    matches!(self, Record(_)),
                    s.as_ptr(),
                    s.len(),
                    nullish_fallback,
                )
            },
            Literal(_) | BeijingDate => true,
        }
    }

    fn append(self, label: &mut ViewText) {
        match self {
            Literal(value) => label.literal(value),
            Detail(key) | Record(key) => {
                let len = unsafe { row_field(matches!(self, Record(_)), key.as_ptr(), key.len()) };
                label.append_view(len);
            }
            BeijingDate => {
                let key = "occurredAt";
                let len = unsafe { row_time(true, key.as_ptr(), key.len(), false) };
                label.append_view(len.min(10));
            }
        }
    }
}

fn simple(label: &mut ViewText, parts: &[Part]) {
    unsafe { row_cell() };
    first(label, parts);
    label.write("", "");
}

fn quantity(label: &mut ViewText, key: &'static str) {
    for value in [Detail(key), Record("quantity"), Literal("1")] {
        if value.available(true) {
            value.append(label);
            break;
        }
    }
}

fn room(label: &mut ViewText) {
    unsafe { row_cell() };
    let title = Detail("room_title");
    let id = Detail("web_rid");
    if title.present() {
        title.append(label);
    }
    if id.present() {
        if title.present() {
            label.literal(" · ");
        }
        id.append(label);
    }
    if label.0.is_empty() {
        first(label, &[Detail("room_id")]);
    }
    label.write("", "");
}

fn timestamp(label: &mut ViewText, record: bool, key: &str, numeric: bool) {
    let len = unsafe { row_time(record, key.as_ptr(), key.len(), numeric) };
    label.append_view(len);
    unsafe { row_cell() };
    label.write("", "");
}

fn http_media(key: &str) -> bool {
    crate::web::ui_http_url(unsafe { row_detail_string(key.as_ptr(), key.len()) })
}

fn detail_string_matches(key: &str, expected: &str) -> bool {
    let len = unsafe { row_detail_string(key.as_ptr(), key.len()) };
    crate::web::units(len).eq(expected.encode_utf16())
}

fn detail_row(sequence: u32, winning: bool) {
    let label = &mut ViewText::default();
    unsafe { row_cell() };
    let seq = Detail("window_seq");
    if seq.available(true) {
        seq.append(label);
    } else {
        label.number(f64::from(sequence), false);
    }
    label.write("", "col-num");
    simple(label, &[Detail("window_name")]);
    simple(label, &[Record("group"), Detail("group_name")]);
    if winning {
        unsafe { row_cell() };
        let red = detail_string_matches("task_type", "redBag")
            || detail_string_matches("source", "liveRedBag");
        label.literal(if red { "红包" } else { "福袋" });
        label.write("badge", "");
        simple(label, &[Detail("participation_command"), Detail("command")]);
        unsafe { row_cell() };
        first(label, &[Detail("prize_name"), Record("item")]);
        label.literal(" × ");
        quantity(label, "prize_count");
        label.write("", "");
    } else {
        unsafe { row_cell() };
        first(label, &[Detail("gift_name"), Record("item")]);
        unsafe { row_gift_begin() };
        if http_media("gift_image_url") {
            unsafe { row_gift_image(label.0.as_ptr(), label.0.len()) };
        } else {
            unsafe {
                row_gift_placeholder(Detail("gift_id").present(), label.0.as_ptr(), label.0.len())
            };
        }
        label.literal(" × ");
        quantity(label, "gift_count");
        unsafe {
            row_gift_caption(label.0.as_ptr(), label.0.len());
            row_cell();
        }
        label.0.clear();
        let unit = Detail("unit_diamond");
        if unit.available(true) {
            unit.append(label);
            label.literal(" 钻");
        } else {
            label.literal("未知");
        }
        label.write("", "col-num");
    }
    room(label);
    unsafe { row_cell() };
    let anchor = Detail("anchor_name");
    if http_media("anchor_home_url") {
        first(label, &[anchor, Literal("主播主页")]);
        let mut title = ViewText::default();
        title.literal("打开主播【");
        if anchor.present() {
            anchor.append(&mut title);
        }
        title.literal("】的主页");
        unsafe {
            row_anchor_link(
                label.0.as_ptr(),
                label.0.len(),
                title.0.as_ptr(),
                title.0.len(),
            )
        };
        label.0.clear();
    } else {
        first(label, &[anchor]);
        label.write("", "");
    }
    if winning {
        if Detail("enter_time").present() {
            timestamp(label, false, "enter_time", false);
        } else if Detail("win_time").present() {
            timestamp(label, false, "win_time", false);
        } else {
            timestamp(label, true, "occurredAt", false);
        }
        let key = if Detail("stay_duration_seconds").present() {
            "stay_duration_seconds"
        } else {
            "stay_seconds"
        };
        let seconds = unsafe { report_input(key.as_ptr(), key.len()) };
        unsafe { row_cell() };
        if !super::duration(seconds, |value, suffix| {
            label.number(value, false);
            label.literal(suffix);
        }) {
            label.literal("-");
        }
        label.write("", "");
    } else {
        if Detail("send_date").present() {
            timestamp(label, false, "send_date", true);
        } else {
            timestamp(label, true, "occurredAt", false);
        }
        simple(label, &[Detail("account_nickname"), Detail("account_code")]);
    }
}

fn first(label: &mut ViewText, parts: &[Part]) {
    parts
        .iter()
        .copied()
        .find(|part| part.present())
        .unwrap_or(Literal("-"))
        .append(label);
}

fn number(key: &str) -> f64 {
    let value = unsafe { report_input(key.as_ptr(), key.len()) };
    if value.is_finite() { value } else { 0.0 }
}

fn metric(label: &mut ViewText, value: f64, percent: bool, earned: bool) {
    label.number(value, percent);
    unsafe { row_cell() };
    label.write(
        "",
        if earned {
            "col-num col-earned"
        } else {
            "col-num"
        },
    );
}

fn activity(label: &mut ViewText, joins: f64, wins: f64, earned: f64, spent: f64) {
    metric(label, joins, false, false);
    metric(label, wins, false, false);
    metric(label, super::win_rate(wins, joins), true, false);
    metric(label, earned, false, true);
    metric(label, spent, false, false);
}

fn daily_metrics(label: &mut ViewText) {
    let lottery_earned = number("lottery_win_diamond_count");
    let red_earned = number("red_bag_win_diamond_count");
    activity(
        label,
        number("lottery_participant_count"),
        number("lottery_win_count"),
        lottery_earned,
        number("lottery_spend_diamond_count"),
    );
    activity(
        label,
        number("red_bag_participant_count"),
        number("red_bag_win_count"),
        red_earned,
        number("red_bag_spend_diamond_count"),
    );
    metric(
        label,
        super::hundredths(lottery_earned + red_earned),
        false,
        true,
    );
    let wallet = Detail("wallet_diamonds");
    if wallet.available(true) {
        wallet.append(label);
    } else {
        label.literal("0");
    }
    unsafe { row_cell() };
    label.write("", "col-num");
}

#[unsafe(no_mangle)]
pub extern "C" fn report_row(sequence: u32) {
    let mode = crate::history_view::history_mode();
    if mode != 0 {
        detail_row(sequence, mode == 1);
        return;
    }
    let label = &mut ViewText::default();
    unsafe { row_cell() };
    let seq = Detail("window_seq");
    if seq.present() {
        seq.append(label);
        label.literal(" · ");
    }
    first(label, &[Detail("window_name"), Record("item")]);
    label.write("strong", "");
    first(label, &[Record("group"), Detail("group_name")]);
    label.write("div", "muted");

    unsafe { row_cell() };
    if history_by_account() {
        let start_key = "first_active_date";
        let end_key = "last_active_date";
        let same_dates = unsafe {
            row_details_equal(
                start_key.as_ptr(),
                start_key.len(),
                end_key.as_ptr(),
                end_key.len(),
            )
        };
        let start = Detail(start_key);
        let end = Detail(end_key);
        if !same_dates && start.present() && end.present() {
            start.append(label);
            label.literal(" 至 ");
            end.append(label);
        } else {
            first(label, &[end, start]);
        }
    } else {
        first(label, &[Detail("date"), BeijingDate]);
    }
    label.write("", "");
    daily_metrics(label);
}
