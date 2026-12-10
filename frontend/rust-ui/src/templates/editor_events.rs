#[derive(Clone, Copy)]
enum Action {
    Duplicate,
    Delete,
    Range,
    Subtype,
    Refresh,
    Payload,
    Scope,
    Preview,
    Pattern,
    Jump,
    Save,
}
use Action::*;

const CONTROLS: &[(&str, &str, Action)] = &[
    ("#duplicate-template", "click", Duplicate),
    ("#delete-template", "click", Delete),
    ("#templates [data-lottery-range]", "click", Range),
    ("[data-red-subtype]", "change", Subtype),
    ("#refresh-templates", "click", Refresh),
    ("#template-payload", "input", Payload),
    (
        "#template-lottery-scope-free, #template-lottery-scope-paid",
        "change",
        Scope,
    ),
    ("#template-lottery-pattern", "input", Preview),
    ("#template-lottery-pattern", "change", Pattern),
    ("#jump-rest-template", "click", Jump),
    ("#template-form", "submit", Save),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn editor_listen(s: *const u8, n: usize, e: *const u8, m: usize, index: usize);
    fn editor_duplicate();
    fn editor_delete();
    fn editor_range();
    fn editor_subtype();
    fn editor_refresh();
    fn editor_payload_changed();
    fn editor_write_payload();
    fn editor_checked(p: *const u8, n: usize) -> bool;
    fn editor_restore_check();
    fn editor_set_scope(value: usize);
    fn editor_pattern(preview: bool);
    fn editor_jump_match(i: usize) -> bool;
    fn editor_jump_to(i: usize);
    fn editor_submit();
    fn editor_attach_view() -> bool;
    fn editor_register_reset();
    fn editor_reset_action();
    fn editor_clear_rows();
}

#[unsafe(no_mangle)]
pub extern "C" fn template_edit_payload(valid: bool) {
    if valid {
        unsafe { editor_write_payload() };
        super::store::template_set_dirty(true);
        unsafe { editor_payload_changed() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_mount_page() {
    if !unsafe { editor_attach_view() } {
        return;
    }
    for id in [
        "#template-room-account-limit",
        "#template-red-room-account-limit",
    ] {
        crate::dom::property(id, "value", "1");
    }
    super::dialog::template_bind_dialog();
    for (index, &(selector, event, _)) in CONTROLS.iter().enumerate() {
        unsafe {
            editor_listen(
                selector.as_ptr(),
                selector.len(),
                event.as_ptr(),
                event.len(),
                index,
            )
        };
    }
    super::numeric::template_average_controls(true);
    super::choices::template_bind_choices();
    super::numeric::template_numeric_bind();
    unsafe { editor_register_reset() };
}

#[unsafe(no_mangle)]
pub extern "C" fn template_reset_page() {
    unsafe {
        editor_reset_action();
        editor_clear_rows();
        super::store::template_sync_board_choices();
    }
    crate::dom::boolean("#template-empty", "hidden", true);
    if super::dialog::template_dialog_busy() {
        crate::operations::cancel();
    }
    super::dialog::template_dialog_close(true);
    super::store::template_reset_editor();
}

#[unsafe(no_mangle)]
pub extern "C" fn template_editor_event(index: usize, busy: bool, rows: usize) {
    let Some(&(_, _, action)) = CONTROLS.get(index) else {
        return;
    };
    unsafe {
        match action {
            Duplicate => editor_duplicate(),
            Delete => editor_delete(),
            Range => editor_range(),
            Subtype => editor_subtype(),
            Refresh => editor_refresh(),
            Payload => {
                super::store::template_set_dirty(true);
                editor_payload_changed();
            }
            Scope => {
                let checked = |id: &str| editor_checked(id.as_ptr(), id.len());
                let choice = super::fields::template_scope_choice(
                    checked("#template-lottery-scope-free"),
                    checked("#template-lottery-scope-paid"),
                );
                if choice < 0 {
                    editor_restore_check()
                } else {
                    editor_set_scope(choice as usize)
                }
            }
            Preview | Pattern => editor_pattern(matches!(action, Preview)),
            Jump if !busy => {
                if let Some(i) = (0..rows).find(|&i| editor_jump_match(i)) {
                    editor_jump_to(i)
                }
            }
            Jump => (),
            Save => editor_submit(),
        }
    }
}
