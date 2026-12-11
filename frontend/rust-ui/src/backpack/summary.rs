use crate::dom::{boolean, property, property_utf16};
use crate::web::ViewText;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn inventory_log_clear(p: *const u8, len: usize);
    fn inventory_log_append(class: *const u8, n: usize, locale: *const u8, l: usize);
    fn inventory_expiry_text(p: *const u8, n: usize);
    fn backpack_progress(p: *const u16, n: usize, percent: f64);
    fn backpack_notice(p: *const u16, n: usize);
    fn inventory_empty(selector: *const u8, n: usize, label: *const u8, m: usize, failed: bool);
    fn inventory_detail_field(key: *const u8, n: usize) -> usize;
    fn inventory_card_field(key: *const u8, n: usize) -> usize;
    fn inventory_card_label(key: *const u8, n: usize, label: *const u16, m: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_log_update(mounted: bool, reset: bool, error: bool) {
    if !mounted {
        return;
    }
    if reset {
        let template = "backpack-log-empty-view";
        unsafe { inventory_log_clear(template.as_ptr(), template.len()) };
    } else {
        let class = if error { "is-error" } else { "" };
        let locale = "zh-CN";
        unsafe { inventory_log_append(class.as_ptr(), class.len(), locale.as_ptr(), locale.len()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_detail_header(success: bool) {
    let len = |key: &str| unsafe { inventory_detail_field(key.as_ptr(), key.len()) };
    let mut label = ViewText::default();
    label.literal("窗口：");
    label.append_view(len("name"));
    label.literal(" · 序号：#");
    label.append_view(len("seq"));
    label.literal(" · 分组：");
    label.append_view(len("groupName"));
    property_utf16("#backpack-detail-title", "textContent", &label.0);
    let (tone, status) = if success {
        ("running", "查询成功")
    } else {
        ("error", "查询失败")
    };
    property(
        "#backpack-detail-status",
        "className",
        crate::dom::status_class(tone),
    );
    property("#backpack-detail-status", "textContent", status);
    label.0.clear();
    label.literal("钱包钻石 ");
    label.append_view(len("diamonds"));
    property_utf16("#backpack-detail-wallet", "textContent", &label.0);
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_card_labels(detail: bool, missing: bool, price: f64, quantity: f64) {
    let len = |key: &str| unsafe { inventory_card_field(key.as_ptr(), key.len()) };
    let emit = |key: &str, label: &mut ViewText| {
        unsafe { inventory_card_label(key.as_ptr(), key.len(), label.0.as_ptr(), label.0.len()) };
        label.0.clear();
    };
    let label = &mut ViewText::default();
    if missing {
        label.literal("价值未知");
    } else if price == 0.0 {
        label.literal("免费");
    } else {
        label.append_view(len("price"));
        label.literal(" 钻");
    }
    if detail {
        label.literal(" · ");
        label.append_view(len("expiry"));
    }
    emit("price", label);
    if !detail {
        let subtotal = if missing || price == 0.0 || price.is_nan() {
            0.0
        } else {
            price * quantity
        };
        label.literal("来自 ");
        label.append_view(len("accounts"));
        label.literal(" 个账号 · 小计 ");
        label.number(subtotal, false);
        label.literal(" 钻");
        emit("subtotal", label);
    }
    label.literal("×");
    label.append_view(len("quantity"));
    emit("quantity", label);
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_pane(aggregate: bool, kinds: u32, mounted: bool) {
    property(
        "#backpack-summary-switch-count",
        "textContent",
        &format!("{kinds} 种"),
    );
    if mounted {
        boolean("#backpack-aggregate-pane", "hidden", !aggregate);
        boolean("#backpack-detail-pane", "hidden", aggregate);
    }
}

pub(super) fn empty(selector: &str, label: &str, failed: bool) {
    unsafe {
        inventory_empty(
            selector.as_ptr(),
            selector.len(),
            label.as_ptr(),
            label.len(),
            failed,
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_empty_summary(queried: bool) {
    empty(
        "#task-backpack-gifts",
        if queried {
            "查询窗口暂无背包礼物"
        } else {
            "选择窗口分组后点击“查询背包”"
        },
        false,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_empty_detail(success: bool) {
    empty(
        "#backpack-detail-gifts",
        if success {
            "该账号暂无礼物"
        } else {
            "该窗口背包查询失败"
        },
        !success,
    );
}

fn progress(batch: super::Batch) {
    let super::Batch {
        total,
        success,
        failed,
        skipped,
        sent,
        diamonds,
        ..
    } = batch;
    let done = f64::from(success) + f64::from(failed) + f64::from(skipped);
    let percent = if total == 0 {
        0.0
    } else {
        (done / f64::from(total) * 100.0).round().min(100.0)
    };
    let mut text = ViewText::default();
    text.literal(&format!(
        "共 {total} 个窗口（成功 {success} · 失败 {failed} · 跳过 {skipped}） 已送出 "
    ));
    text.number(sent, false);
    text.literal(" 个礼物 · 折合 ");
    text.number(diamonds, false);
    text.literal(" 钻");
    unsafe { backpack_progress(text.0.as_ptr(), text.0.len(), percent) };
}

pub(super) fn initial_progress(total: u32, skipped: u32) {
    progress(super::Batch {
        total,
        skipped,
        ..Default::default()
    });
}

pub(super) fn show_progress() {
    progress(super::BATCH.get());
}

pub(super) fn finish_notice() {
    let batch = super::BATCH.get();
    let mut notice = ViewText::default();
    if batch.stop {
        notice.literal("已停止送礼任务");
    } else {
        notice.literal(&format!(
            "送礼完成：成功 {}，失败 {}，送出 ",
            batch.success, batch.failed
        ));
        notice.number(batch.sent, false);
        notice.literal(" 件");
    }
    unsafe { backpack_notice(notice.0.as_ptr(), notice.0.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_expiry(
    seconds: f64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    empty: bool,
) {
    let formatted;
    let label = if empty {
        "-"
    } else if seconds > 0.0 && month != 0 {
        formatted = format!("{month:02}-{day:02} {hour:02}:{minute:02}");
        formatted.as_str()
    } else {
        "长期有效"
    };
    unsafe { inventory_expiry_text(label.as_ptr(), label.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn inventory_summary_fields(
    windows: f64,
    success: f64,
    failed: f64,
    kinds: f64,
    gifts: f64,
    value: f64,
    unknown_prices: bool,
    failed_field: bool,
) {
    let mut label = ViewText::default();
    let mut number = |selector: &str, value, suffix: &str| {
        label.number(value, false);
        label.literal(suffix);
        property_utf16(selector, "textContent", &label.0);
        label.0.clear();
    };
    number("#backpack-summary-windows", windows, "");
    number("#backpack-summary-success", success, "");
    if failed_field {
        boolean("#backpack-summary-failed-wrap", "hidden", failed == 0.0);
        number("#backpack-summary-failed", failed, "");
    }
    number("#backpack-summary-kinds", kinds, "");
    number("#backpack-summary-count", gifts, "");
    property(
        "#backpack-summary-value-label",
        "textContent",
        if unknown_prices {
            "已知礼物价值"
        } else {
            "礼物总价值"
        },
    );
    number("#backpack-summary-value", value, " 钻");
}
