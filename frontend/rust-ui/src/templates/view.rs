use crate::dom::{boolean, property};

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_draw_match(active: bool, lottery: bool);
    fn template_draw_numbers();
    fn template_draw_rest();
    fn template_draw_mix();
    fn template_draw_range();
    fn template_draw_subtypes();
}

#[unsafe(no_mangle)]
pub extern "C" fn template_draw_editor(kind: u32, mounted: bool, valid: bool) {
    if !mounted {
        return;
    }
    let active = template_sections(kind);
    if !valid {
        return;
    }
    unsafe {
        template_draw_match(active, kind == 1);
        template_draw_numbers();
        template_draw_rest();
        template_draw_mix();
        match kind {
            1 => template_draw_range(),
            2 => template_draw_subtypes(),
            _ => (),
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_sections(kind: u32) -> bool {
    let lottery = kind == 1;
    let red = kind == 2;
    let active = lottery || red;
    for id in [
        "#template-lottery-fields",
        "#template-lottery-participation",
    ] {
        boolean(id, "hidden", !lottery);
    }
    for id in [
        "#template-red-fields",
        "#template-red-participation",
        "#template-filter-description",
        "#template-participation-description",
    ] {
        boolean(id, "hidden", !red);
    }
    property(
        "#template-filter-title",
        "textContent",
        if red { "红包筛选" } else { "福袋筛选" },
    );
    property(
        "#template-filter-description",
        "textContent",
        if red {
            "至少选一种，支持多种"
        } else {
            ""
        },
    );
    property("#template-participation-title", "textContent", "参与规则");
    property(
        "#template-participation-description",
        "textContent",
        if red {
            "红包参与、消耗与开奖后行为"
        } else {
            ""
        },
    );
    for id in [
        "#template-round-fields",
        "#template-outcome-filters",
        "#template-account-limits",
        "#template-allow-adjustment-field",
        "#template-join-count-mode-field",
        "#template-room-selection-field",
    ] {
        boolean(id, "hidden", !active);
    }
    for id in ["#template-outcome-filters", "#template-account-limits"] {
        boolean(id, "disabled", !active);
    }
    active
}

pub(super) fn template_empty(empty: bool) {
    boolean("#template-empty", "hidden", !empty);
    property(
        "#template-empty",
        "textContent",
        if empty { "暂无任务模板" } else { "" },
    );
}
