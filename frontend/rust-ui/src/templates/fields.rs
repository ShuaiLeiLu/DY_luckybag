use crate::dom::{attribute, boolean, input_len, property, property_utf16, toggle_class};
use crate::web::ViewText;
use std::fmt::Write;

fn check(id: &str, checked: bool, disabled: bool) {
    boolean(id, "disabled", disabled);
    boolean(id, "checked", checked);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_scope_choice(free: bool, paid: bool) -> i32 {
    match (free, paid) {
        (true, true) => 0,
        (true, false) => 1,
        (false, true) => 2,
        (false, false) => -1,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_match_fields(
    active: bool,
    lottery: bool,
    smart: bool,
    room_smart: bool,
    adjustable: bool,
    priority: bool,
    limit: u32,
) {
    for (id, selected) in [
        ("#template-join-count-mode-smart", smart),
        ("#template-red-join-count-mode-smart", smart),
        ("#template-join-count-mode-fixed", !smart),
        ("#template-red-join-count-mode-fixed", !smart),
        ("#template-room-selection-value", !room_smart),
        ("#template-red-room-selection-value", !room_smart),
        ("#template-room-selection-smart", room_smart),
        ("#template-red-room-selection-smart", room_smart),
        ("#template-allow-adjustment", adjustable),
        ("#template-red-allow-adjustment", adjustable),
    ] {
        check(id, selected, !active);
    }
    let limit = limit.to_string();
    for id in [
        "#template-room-account-limit",
        "#template-red-room-account-limit",
    ] {
        property(id, "value", &limit);
        boolean(id, "disabled", !active || smart);
    }
    boolean("#template-priority-thousand-field", "hidden", !lottery);
    check("#template-priority-thousand", priority, !lottery);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_range_scope(range: usize, scope: usize) {
    let ranges = ["all", "small", "large", "custom"];
    let selected = ranges.get(range).unwrap_or(&"all");
    property("#template-lottery-range", "value", selected);
    for key in ranges {
        let selector = format!(r#"[data-lottery-range="{key}"]"#);
        let active = key == *selected;
        toggle_class(&selector, "is-active", active);
        attribute(
            &selector,
            "aria-pressed",
            if active { "true" } else { "false" },
        );
    }
    boolean(
        "#template-lottery-average-fields",
        "hidden",
        *selected != "custom",
    );
    boolean("#template-lottery-scope-free", "checked", scope != 2);
    boolean("#template-lottery-scope-paid", "checked", scope != 1);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_mix(
    lottery: bool,
    scope: usize,
    strategy: usize,
    duration_off: bool,
    count_off: bool,
) {
    let split = lottery && scope == 0;
    let shown = split && (!duration_off || !count_off);
    let strategy = ["freeFirst", "paidFirst", "ratio", "pattern"]
        .get(strategy)
        .copied()
        .unwrap_or("freeFirst");
    boolean("#template-lottery-mix-fields", "hidden", !shown);
    if shown {
        property("#template-lottery-strategy", "value", strategy);
        boolean(
            "#template-lottery-pattern-fields",
            "hidden",
            strategy != "pattern",
        );
        boolean(
            "#template-lottery-ratio-note",
            "hidden",
            strategy != "ratio",
        );
        property(
            "#template-lottery-ratio-note",
            "textContent",
            if count_off {
                "每次参与随机抽免费/付费，两类时长各自封顶"
            } else {
                "按上面免费和付费额度随机打乱"
            },
        );
    }
    let summary = match (split, strategy) {
        (false, _) => "任一条件先达到即结束本轮，并使用该条件对应的休息时间；休息时间为 0 时不休息",
        (true, "paidFirst") => "先付费后免费：付费额度用完转免费，两类都用完即结束本轮",
        (true, "ratio" | "pattern") => {
            "按所选节奏交替执行：某一类额度用尽后自动退出，两类都用完即结束本轮"
        }
        _ => "先免费后付费：免费额度用完转付费，两类都用完即结束本轮",
    };
    property("#template-round-summary", "textContent", summary);
    for id in [
        "#template-round-duration-paid",
        "#template-round-count-paid",
    ] {
        boolean(id, "hidden", !split);
    }
    for id in [
        "#template-round-duration-label",
        "#template-round-count-label",
    ] {
        property(
            id,
            "textContent",
            if lottery && scope == 2 {
                "付费"
            } else {
                "免费"
            },
        );
    }
    if shown {
        let saved = unsafe { template_mix_pattern_value(false) };
        let len = if saved < 0 {
            unsafe { template_mix_pattern_value(true) }
        } else {
            saved
        };
        let input = "#template-lottery-pattern";
        let mut pattern = ViewText::default();
        pattern.append_view(len.max(0) as usize);
        property_utf16(input, "value", &pattern.0);
        template_pattern(input_len(input), true, strategy == "pattern");
    }
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_mix_pattern_value(use_default: bool) -> isize;
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_store_pattern(ptr: *const u8, len: usize);
    fn template_rest_kind(index: usize) -> u32;
    fn template_rest_matches(index: usize, exact_id: bool) -> bool;
    fn template_rest_option(index: i32, ptr: *const u8, len: usize);
    fn template_rest_select(index: i32);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_rest(mode: f64, red: bool, count: usize, has_selection: bool) {
    let shown = mode == 3.0;
    let radio = if shown {
        "3"
    } else if mode == 1.0 {
        "1"
    } else {
        "2"
    };
    boolean(
        &format!(r#"input[name="template-rest-type"][value="{radio}"]"#),
        "checked",
        true,
    );
    property(
        "#template-rest-opposite-label",
        "textContent",
        if red {
            "抢福袋代替休息"
        } else {
            "抢红包代替休息"
        },
    );
    boolean("#template-rest-choice", "hidden", !shown);
    boolean("#template-rest-template", "disabled", !shown);
    if !shown {
        return;
    }

    let option =
        |index, text: &str| unsafe { template_rest_option(index, text.as_ptr(), text.len()) };
    option(-1, "请选择相反任务模板");
    let opposite = if red { 1 } else { 2 };
    let mut choices = Vec::new();
    for i in 0..count {
        if unsafe { template_rest_kind(i) } == opposite {
            choices.push(i);
            option(i as i32, if red { "福袋 · " } else { "红包 · " });
        }
    }
    // An exact ID wins even when an earlier template has the same alias.
    let matches = |exact| {
        choices
            .iter()
            .copied()
            .find(|&i| unsafe { template_rest_matches(i, exact) })
    };
    let matched = matches(true).or_else(|| matches(false));
    if has_selection && matched.is_none() {
        option(-2, "模板不可用");
    }
    unsafe {
        template_rest_select(matched.map_or(-1, |i| i as i32));
    }
    boolean("#jump-rest-template", "disabled", matched.is_none());
}

#[unsafe(no_mangle)]
pub extern "C" fn template_pattern(len: usize, preview: bool, visible: bool) {
    // Only these characters contribute F/P after the original Unicode
    // uppercase and filtering steps. Apply the length limit after expansion.
    let pattern: String = crate::web::units(len)
        .flat_map(|unit| {
            match char::from_u32(u32::from(unit)) {
                Some('F' | 'f' | '免' | 'ﬁ' | 'ﬂ') => "F",
                Some('P' | 'p' | '付') => "P",
                Some('ﬀ' | 'ﬃ' | 'ﬄ') => "FF",
                _ => "",
            }
            .chars()
        })
        .take(32)
        .collect();
    if !preview {
        unsafe { template_store_pattern(pattern.as_ptr(), pattern.len()) };
        return;
    }
    let mut caption = String::new();
    if !pattern.is_empty() {
        caption.push_str("执行顺序：");
        let bytes = pattern.as_bytes();
        let mut i = 0;
        for run in 0..8 {
            if i == bytes.len() {
                break;
            }
            if run > 0 {
                caption.push_str(" → ");
            }
            let start = i;
            while i < bytes.len() && bytes[i] == bytes[start] {
                i += 1;
            }
            write!(
                caption,
                "{} {}",
                i - start,
                if bytes[start] == b'F' { "免" } else { "付" }
            )
            .unwrap();
        }
        if i < bytes.len() {
            caption.push_str(" → …");
        }
        caption.push_str(" → 循环");
    }
    boolean(
        "#template-lottery-pattern-preview",
        "hidden",
        pattern.is_empty() || !visible,
    );
    property("#template-lottery-pattern-preview", "textContent", &caption);
}
