use crate::web::ViewText;
use std::cell::RefCell;
use std::collections::BTreeSet;

#[derive(Default)]
struct Picker {
    selected: Vec<Vec<u16>>,
    open: bool,
    disabled: bool,
}

thread_local! {
    static PICKERS: RefCell<Vec<Picker>> = const { RefCell::new(Vec::new()) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn picker_value_length(index: usize) -> usize;
    fn picker_emit_value(ptr: *const u16, len: usize);
    fn picker_draw_option(index: usize, selected: bool, mark: *const u8, len: usize);
    fn picker_tag_label(index: usize) -> usize;
    fn picker_draw_tag(index: usize, label: *const u16, len: usize);
    fn picker_draw_placeholder();
    fn picker_draw_empty();
    fn picker_option_disabled(index: usize) -> bool;
    fn picker_set_expanded(open: bool);
    fn picker_set_disabled(disabled: bool);
    fn picker_contains_click() -> bool;
    fn picker_stop_click();
    fn picker_activate(open: bool);
    fn picker_selection_changed();
    fn picker_bind_click(id: usize, trigger: bool, event: *const u8, len: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_create() -> usize {
    PICKERS.with_borrow_mut(|items| {
        let id = items.len();
        items.push(Picker::default());
        id
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_render(id: usize, count: usize) {
    // Take a snapshot before invoking the DOM callbacks. Rendering can trigger other pickers.
    let selected: BTreeSet<_> =
        PICKERS.with_borrow(|items| items[id].selected.iter().cloned().collect());
    let mut any_chosen = false;
    let mut label = ViewText::default();
    for index in 0..count {
        let value: Vec<_> = crate::web::units(unsafe { picker_value_length(index) }).collect();
        let chosen = selected.contains(&value);
        any_chosen |= chosen;
        let mark = if chosen { "✓" } else { "" };
        unsafe { picker_draw_option(index, chosen, mark.as_ptr(), mark.len()) };
        if chosen {
            label.literal("移除 ");
            label.append_view(unsafe { picker_tag_label(index) });
            unsafe { picker_draw_tag(index, label.0.as_ptr(), label.0.len()) };
            label.0.clear();
        }
    }
    if !any_chosen {
        unsafe { picker_draw_placeholder() };
    }
    if count == 0 {
        unsafe { picker_draw_empty() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_bind(id: usize, has_trigger: bool) {
    let event = "click";
    unsafe {
        picker_bind_click(id, false, event.as_ptr(), event.len());
        if has_trigger {
            picker_bind_click(id, true, event.as_ptr(), event.len());
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_open(id: usize, requested: bool) {
    let open = PICKERS.with_borrow_mut(|items| {
        let picker = &mut items[id];
        picker.open = requested && !picker.disabled;
        picker.open
    });
    unsafe { picker_set_expanded(open) };
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_is_open(id: usize) -> bool {
    PICKERS.with_borrow(|items| items[id].open)
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_disable(id: usize, disabled: bool) {
    PICKERS.with_borrow_mut(|items| {
        items[id].disabled = disabled;
        if disabled {
            items[id].open = false;
        }
    });
    unsafe { picker_set_disabled(disabled) };
    if disabled {
        multiselect_open(id, false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_document_click(id: usize) {
    if multiselect_is_open(id) && !unsafe { picker_contains_click() } {
        multiselect_open(id, false);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_trigger_click(id: usize) {
    unsafe {
        picker_stop_click();
        picker_activate(multiselect_is_open(id));
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_replace(id: usize, count: usize, retain: bool) {
    let mut seen = BTreeSet::new();
    let mut ordered = Vec::new();
    for index in 0..count {
        if retain && unsafe { picker_option_disabled(index) } {
            continue;
        }
        let value: Vec<_> = crate::web::units(unsafe { picker_value_length(index) }).collect();
        if seen.insert(value.clone()) && !retain {
            ordered.push(value);
        }
    }
    PICKERS.with_borrow_mut(|items| {
        let selected = &mut items[id].selected;
        if retain {
            selected.retain(|value| seen.contains(value));
        } else {
            *selected = ordered;
        }
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_selection_click(
    id: usize,
    length: usize,
    remove: bool,
    option_disabled: bool,
) {
    unsafe { picker_stop_click() };
    let value: Vec<_> = crate::web::units(length).collect();
    let accepted = PICKERS.with_borrow_mut(|items| {
        let picker = &mut items[id];
        if picker.disabled || (!remove && option_disabled) {
            return false;
        }
        if let Some(index) = picker.selected.iter().position(|v| v == &value) {
            picker.selected.remove(index);
        } else if !remove {
            picker.selected.push(value);
        }
        true
    });
    if accepted {
        unsafe { picker_selection_changed() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn multiselect_values(id: usize) {
    PICKERS.with_borrow(|items| {
        for value in &items[id].selected {
            unsafe { picker_emit_value(value.as_ptr(), value.len()) };
        }
    });
}
