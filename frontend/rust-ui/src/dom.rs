#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn badge_class_input() -> usize;
    fn badge_class(p: *const u16, n: usize);
    fn dom_remove(selector: *const u8, slen: usize, key: *const u8, klen: usize);
    fn dom_focus(selector: *const u8, slen: usize);
    fn dom_property(
        selector: *const u8,
        slen: usize,
        key: *const u8,
        klen: usize,
        value: *const u8,
        vlen: usize,
    );
    fn dom_property_utf16(
        selector: *const u8,
        slen: usize,
        key: *const u8,
        klen: usize,
        value: *const u16,
        vlen: usize,
    );
    fn dom_bool(selector: *const u8, slen: usize, key: *const u8, klen: usize, value: bool);
    fn dom_attribute(
        selector: *const u8,
        slen: usize,
        key: *const u8,
        klen: usize,
        value: *const u8,
        vlen: usize,
    );
    fn dom_class(selector: *const u8, slen: usize, key: *const u8, klen: usize, value: bool);
    fn dom_input_value(selector: *const u8, len: usize) -> usize;
    fn dom_population_key(index: usize) -> usize;
    fn dom_population_flags(index: usize) -> u32;
    fn dom_population_assign(index: usize, kind: WriteProperty);
    fn dom_population_members(index: usize) -> usize;
    fn dom_population_member_allowed(index: usize, listener: bool) -> bool;
    fn dom_population_set_member(index: usize, kind: WriteProperty);
    fn dom_population_children() -> usize;
    fn dom_population_keep_child(index: usize) -> bool;
    fn dom_population_append(index: usize);
    fn dom_population_collect(index: usize);
    fn dom_checkbox_begin(template: *const u8, len: usize);
    fn dom_checkbox_label(tag: *const u8, len: usize, text: bool);
    fn dom_checkbox_class_input() -> usize;
    fn dom_checkbox_finish(class: *const u16, len: usize);
}

fn class_with_suffix(base: &str, len: usize) -> crate::web::ViewText {
    let end = len
        - crate::web::units(len)
            .rev()
            .take_while(|&unit| crate::js_whitespace(unit))
            .count();
    let mut class = crate::web::ViewText::default();
    if end == 0 {
        class.literal(base.trim_end());
    } else {
        class.literal(base);
        class.literal(" ");
        class.append_view(end);
    }
    class
}

#[unsafe(no_mangle)]
pub extern "C" fn dom_checkbox(text: bool) {
    let template = "checkbox-view";
    let tag = "span";
    unsafe {
        dom_checkbox_begin(template.as_ptr(), template.len());
        dom_checkbox_label(tag.as_ptr(), tag.len(), text);
        let class = class_with_suffix("checkbox-row", dom_checkbox_class_input());
        dom_checkbox_finish(class.0.as_ptr(), class.0.len());
    }
}

pub(crate) fn status_class(tone: &str) -> &'static str {
    match tone {
        "running" => "status-tag status-tag--running",
        "warning" => "status-tag status-tag--warning",
        "error" => "status-tag status-tag--error",
        // Keep the empty modifier slot before any caller-supplied classes.
        _ => "status-tag ",
    }
}

// Operation codes are consumed only by the WebView property writer.
#[repr(u32)]
#[derive(Clone, Copy)]
enum WriteProperty {
    Skip,
    Direct,
    Boolean,
    Text,
    Attributes,
    Dataset,
    Listeners,
    Style,
}

fn write_kind(
    len: usize,
    undefined: bool,
    null: bool,
    truthy: bool,
    object: bool,
) -> WriteProperty {
    use WriteProperty::*;
    if undefined {
        return Skip;
    }
    // All special keys are ASCII. Longer and non-ASCII keys use normal JS property assignment.
    let mut buf = [0; 9];
    let key = buf.get_mut(..len).and_then(|bytes| {
        for (dst, unit) in bytes.iter_mut().zip(crate::web::units(len)) {
            *dst = u8::try_from(unit).ok()?;
        }
        std::str::from_utf8(bytes).ok()
    });
    match key {
        Some(
            "checked" | "disabled" | "hidden" | "multiple" | "open" | "required" | "readOnly"
            | "selected",
        ) => Boolean,
        _ if null => Skip,
        Some("className") if !truthy => Skip,
        Some("text") => Text,
        Some("attrs") => Attributes,
        Some("dataset") => Dataset,
        Some("on") => Listeners,
        Some("style") if object => Style,
        _ => Direct,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dom_populate(properties: usize) {
    use WriteProperty::*;
    for index in 0..properties {
        let flags = unsafe { dom_population_flags(index) };
        let len = unsafe { dom_population_key(index) };
        let kind = write_kind(
            len,
            flags & 1 != 0,
            flags & 2 != 0,
            flags & 4 != 0,
            flags & 8 != 0,
        );
        match kind {
            Skip => (),
            Attributes | Dataset | Listeners => {
                let count = unsafe { dom_population_members(index) };
                let listener = matches!(kind, Listeners);
                for member in 0..count {
                    if unsafe { dom_population_member_allowed(member, listener) } {
                        unsafe { dom_population_set_member(member, kind) };
                    }
                }
            }
            _ => unsafe { dom_population_assign(index, kind) },
        }
    }
    for_each_child(|index| unsafe { dom_population_append(index) });
}

fn for_each_child(mut emit: impl FnMut(usize)) {
    for index in 0..unsafe { dom_population_children() } {
        if unsafe { dom_population_keep_child(index) } {
            emit(index);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn dom_filter_children() {
    for_each_child(|index| unsafe { dom_population_collect(index) });
}

#[unsafe(no_mangle)]
pub extern "C" fn ui_status_badge(len: usize) {
    let mut buffer = [0; 7];
    let tone = buffer.get_mut(..len).and_then(|bytes| {
        for (byte, unit) in bytes.iter_mut().zip(crate::web::units(len)) {
            *byte = u8::try_from(unit).ok()?;
        }
        std::str::from_utf8(bytes).ok()
    });
    let class = class_with_suffix(status_class(tone.unwrap_or("")), unsafe {
        badge_class_input()
    });
    unsafe { badge_class(class.0.as_ptr(), class.0.len()) };
}

pub(crate) fn property(s: &str, k: &str, v: &str) {
    unsafe {
        dom_property(
            s.as_ptr(),
            s.len(),
            k.as_ptr(),
            k.len(),
            v.as_ptr(),
            v.len(),
        )
    }
}
pub(crate) fn property_utf16(s: &str, k: &str, v: &[u16]) {
    unsafe {
        dom_property_utf16(
            s.as_ptr(),
            s.len(),
            k.as_ptr(),
            k.len(),
            v.as_ptr(),
            v.len(),
        )
    }
}
pub(crate) fn input_len(selector: &str) -> usize {
    unsafe { dom_input_value(selector.as_ptr(), selector.len()) }
}
pub(crate) fn attribute(s: &str, k: &str, v: &str) {
    unsafe {
        dom_attribute(
            s.as_ptr(),
            s.len(),
            k.as_ptr(),
            k.len(),
            v.as_ptr(),
            v.len(),
        )
    }
}
pub(crate) fn boolean(s: &str, k: &str, v: bool) {
    unsafe { dom_bool(s.as_ptr(), s.len(), k.as_ptr(), k.len(), v) }
}
pub(crate) fn toggle_class(selector: &str, key: &str, enabled: bool) {
    unsafe {
        dom_class(
            selector.as_ptr(),
            selector.len(),
            key.as_ptr(),
            key.len(),
            enabled,
        )
    }
}

pub(crate) fn remove(selector: &str, key: &str) {
    unsafe { dom_remove(selector.as_ptr(), selector.len(), key.as_ptr(), key.len()) }
}

pub(crate) fn focus(selector: &str) {
    unsafe { dom_focus(selector.as_ptr(), selector.len()) }
}
