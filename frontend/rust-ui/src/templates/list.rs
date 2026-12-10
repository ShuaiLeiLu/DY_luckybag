const SUBTYPES: &[(&str, &str, bool)] = &[
    ("common_diamond", "普通钻石红包", false),
    ("heart_diamond", "送小心心钻石红包", false),
    ("like_diamond", "点赞钻石红包", false),
    ("common_gift", "普通礼物红包", true),
    ("popular_gift", "送人气票礼物红包", true),
    ("fansclub_gift", "送灯牌团粉礼物红包", true),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_subtype(key: *const u8, n: usize, label: *const u8, len: usize, gift: bool);
    fn template_card_text(icon: *const u8, n: usize, subtitle: *const u8, len: usize);
    fn template_subtype_index(index: usize) -> usize;
    fn template_subtype_keep(index: usize);
    fn template_subtype_append(key: *const u8, len: usize);
    fn template_begin_card(index: usize) -> u32;
    fn template_card_subtypes() -> usize;
    fn template_card_range() -> i32;
    fn template_inherited_range();
    fn template_commit_cards();
    fn template_mark_card(index: usize, active: bool);
}

fn selected_subtypes(count: usize, skip: Option<usize>, mut keep: impl FnMut(usize)) -> u32 {
    let mut seen = 0u32;
    for index in 0..count {
        let kind = unsafe { template_subtype_index(index) };
        if kind < SUBTYPES.len() && Some(kind) != skip && seen & (1 << kind) == 0 {
            seen |= 1 << kind;
            keep(index);
        }
    }
    seen
}

#[unsafe(no_mangle)]
pub extern "C" fn template_change_subtype(count: usize, changed: usize, checked: bool) -> bool {
    if changed >= SUBTYPES.len() {
        return false;
    }
    let seen = selected_subtypes(count, (!checked).then_some(changed), |index| unsafe {
        template_subtype_keep(index)
    });
    if checked && seen & (1 << changed) == 0 {
        let key = SUBTYPES[changed].0;
        unsafe { template_subtype_append(key.as_ptr(), key.len()) };
    }
    checked || seen != 0
}

#[unsafe(no_mangle)]
pub extern "C" fn template_show_subtypes(count: usize) {
    let seen = selected_subtypes(count, None, |_| {});
    for (index, &(key, _, gift)) in SUBTYPES.iter().enumerate() {
        let checked = if seen == 0 {
            !gift
        } else {
            seen & (1 << index) != 0
        };
        crate::dom::boolean(
            &format!(r#"[data-red-subtype="{key}"]"#),
            "checked",
            checked,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_subtype_range(saved: u32, count: usize) -> u32 {
    let mut categories = 0;
    for index in 0..count {
        categories |= match SUBTYPES.get(unsafe { template_subtype_index(index) }) {
            Some((_, _, false)) => super::DIAMOND,
            Some((_, _, true)) => super::GIFT,
            None => 4,
        };
    }
    super::red_bag_range(saved, categories)
}

#[unsafe(no_mangle)]
pub extern "C" fn template_catalog() {
    for &(key, label, gift) in SUBTYPES {
        unsafe { template_subtype(key.as_ptr(), key.len(), label.as_ptr(), label.len(), gift) };
    }
}

fn template_card(kind: u32, range: i32, subtypes: u32) {
    let selected = subtypes & ((1 << SUBTYPES.len()) - 1);
    let multiple;
    let (icon, subtitle) = match kind {
        1 => (
            "福袋",
            match range {
                1 => "小包",
                2 => "大包",
                3 => "自定义",
                _ => "全部",
            },
        ),
        2 => (
            "红包",
            match selected.count_ones() {
                0 => "钻石红包",
                1 => SUBTYPES[selected.trailing_zeros() as usize].1,
                n => {
                    multiple = format!("多选{n}种");
                    &multiple
                }
            },
        ),
        _ => ("福袋", "未设置"),
    };
    unsafe { template_card_text(icon.as_ptr(), icon.len(), subtitle.as_ptr(), subtitle.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn template_render_cards(count: usize) {
    for index in 0..count {
        let kind = unsafe { template_begin_card(index) };
        let range = if kind == 1 {
            unsafe { template_card_range() }
        } else {
            -1
        };
        let subtypes = if kind == 2 {
            selected_subtypes(unsafe { template_card_subtypes() }, None, |_| {})
        } else {
            0
        };
        template_card(kind, range, subtypes);
        if kind == 1 && range < 0 {
            unsafe { template_inherited_range() };
        }
    }
    unsafe { template_commit_cards() };
    super::view::template_empty(count == 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_mark_cards(children: usize, records: usize) {
    for index in 0..children {
        let selected =
            index < records && unsafe { super::store::template_current_row(index, false) };
        unsafe { template_mark_card(index, selected) };
    }
}
