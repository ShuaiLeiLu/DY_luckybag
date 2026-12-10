use super::{Mode, VIEW};
use crate::dom::{boolean, property, toggle_class};
use crate::reports::{page_count, win_rate};
use crate::web::ViewText;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn summary_descend(key: *const u8, len: usize);
    fn summary_root();
    fn summary_has(key: *const u8, len: usize) -> bool;
    fn summary_input(key: *const u8, len: usize) -> f64;
    fn summary_field(key: *const u8, len: usize) -> isize;
    fn summary_commit(
        selector: *const u8,
        len: usize,
        property: *const u8,
        prop_len: usize,
        value: *const u16,
        value_len: usize,
    );
}

enum Part {
    Text(&'static str),
    Field(&'static str),
    Number(f64),
    Percent(f64),
}
use Part::*;

fn append(label: &mut ViewText, parts: &[Part]) {
    for part in parts {
        match part {
            Text(value) => label.literal(value),
            Field(key) => {
                let len = unsafe { summary_field(key.as_ptr(), key.len()) };
                if len < 0 {
                    label.literal("0");
                } else {
                    label.append_view(len as usize);
                }
            }
            Number(n) | Percent(n) => label.number(*n, matches!(part, Percent(_))),
        }
    }
}

fn commit(label: &mut ViewText, selector: &str, key: &str) {
    unsafe {
        summary_commit(
            selector.as_ptr(),
            selector.len(),
            key.as_ptr(),
            key.len(),
            label.0.as_ptr(),
            label.0.len(),
        )
    };
    label.0.clear();
}

fn count(key: &str) -> f64 {
    let n = unsafe { summary_input(key.as_ptr(), key.len()) };
    if n.is_finite() { n } else { 0.0 }
}

fn descend(key: &str) {
    unsafe { summary_descend(key.as_ptr(), key.len()) };
}

fn has(key: &str) -> bool {
    unsafe { summary_has(key.as_ptr(), key.len()) }
}

fn page_label() -> Part {
    if has("page") {
        Field("page")
    } else {
        Number(1.0)
    }
}

fn activity(
    label: &mut ViewText,
    joins: &str,
    wins: &str,
    earned: &'static str,
    spent: &'static str,
) {
    let joins = count(joins);
    let wins = count(wins);
    append(
        label,
        &[
            Text(" 参与 "),
            Number(joins),
            Text(" 中奖 "),
            Number(wins),
            Text(" 中奖率 "),
            Percent(win_rate(wins, joins)),
            Text(" 获得 "),
            Field(earned),
            Text(" 消耗 "),
            Field(spent),
        ],
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn history_overview() {
    let daily = VIEW.get().mode == Mode::Daily;
    boolean("#daily-statistics", "hidden", !daily);
    if !daily {
        return;
    }
    let lottery = [
        "lotteryParticipations",
        "lotteryWins",
        "lotteryEarned",
        "lotterySpent",
    ]
    .map(count);
    let packet = [
        "redpacketParticipations",
        "redpacketWins",
        "redpacketEarned",
        "redpacketSpent",
    ]
    .map(count);
    let [joins, wins, rate, earned, spent, net] = crate::reports::overview(lottery, packet);
    let label = &mut ViewText::default();
    for (selector, value) in [
        ("#kpi-accounts", Number(count("accountCount"))),
        ("#kpi-participations", Number(joins)),
        ("#kpi-wins", Number(wins)),
        ("#kpi-win-rate", Percent(rate)),
        ("#kpi-wallet", Field("walletDiamonds")),
        ("#kpi-earned", Number(earned)),
        ("#kpi-spent", Number(spent)),
        ("#kpi-net", Number(net)),
    ] {
        append(label, &[value]);
        commit(label, selector, "textContent");
    }
    toggle_class("#kpi-net", "net-nonloss", net >= 0.0);
    toggle_class("#kpi-net", "net-loss", net < 0.0);
}

#[unsafe(no_mangle)]
pub extern "C" fn history_footer(present: bool) {
    let number_or = |key: &str, default: f64| {
        if has(key) {
            unsafe { summary_input(key.as_ptr(), key.len()) }
        } else {
            default
        }
    };
    let total = number_or("total", 0.0);
    let page = number_or("page", 1.0);
    let size = number_or("pageSize", super::history_page_size());
    let label = &mut ViewText::default();
    match VIEW.get().mode {
        Mode::Daily => {
            descend("dailyOverview");
            append(
                label,
                &[
                    Text("合计 "),
                    Number(count("accountCount")),
                    Text(" 个账号 ｜ 福袋"),
                ],
            );
            activity(
                label,
                "lotteryParticipations",
                "lotteryWins",
                "lotteryEarned",
                "lotterySpent",
            );
            append(label, &[Text(" ｜ 红包")]);
            activity(
                label,
                "redpacketParticipations",
                "redpacketWins",
                "redpacketEarned",
                "redpacketSpent",
            );
        }
        Mode::Winning => {
            descend("winningOverview");
            append(
                label,
                &[
                    Text("奖品总价值 "),
                    Field("totalDiamonds"),
                    Text(" 钻 · 福袋 "),
                    Number(count("lotteryCount")),
                    Text(" / 红包 "),
                    Number(count("redBagCount")),
                ],
            );
            let physical = count("physicalCount");
            if physical > 0.0 {
                append(label, &[Text(" · 实物 "), Number(physical), Text(" 件")]);
            }
        }
        Mode::Gift => {
            descend("giftStatistics");
            descend("summary");
            let amount = if has("diamondTotal") {
                "diamondTotal"
            } else {
                "diamonds"
            };
            append(label, &[Text("折合 "), Field(amount), Text(" 钻")]);
        }
    }
    commit(label, "#history-footer-summary", "textContent");
    unsafe { summary_root() };
    let pages = page_count(total, size);
    append(label, &[Text("共 "), Field("total"), Text(" 条")]);
    commit(label, "#history-total-count", "textContent");
    append(
        label,
        &[page_label(), Text(" / "), Number(pages), Text(" 页")],
    );
    commit(label, "#history-page", "textContent");
    boolean("#history-prev", "disabled", !present || page <= 1.0);
    boolean(
        "#history-next",
        "disabled",
        !present || page * size >= total,
    );
    const JUMP: &str = "#history-jump-input";
    boolean(JUMP, "disabled", !present || pages <= 1.0);
    append(label, &[Number(pages)]);
    commit(label, JUMP, "max");
    append(label, &[page_label()]);
    commit(label, JUMP, "placeholder");
    property(JUMP, "value", "");
}
