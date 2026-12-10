use std::cell::RefCell;

#[derive(Default)]
struct Dialogs {
    next_id: u64,
    pending: Vec<u64>,
}

thread_local! { static DIALOGS: RefCell<Dialogs> = RefCell::default(); }

const BACKDROP: u32 = 0;
const CLOSE: u32 = 1;
const CANCEL: u32 = 2;
const ACCEPT: u32 = 3;
const KEYDOWN: u32 = 4;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn confirm_title();
    fn confirm_body(text: bool, tag: *const u8, n: usize, class: *const u8, len: usize);
    fn confirm_button(accept: bool);
    fn confirm_danger(class: *const u8, n: usize);
    fn confirm_listen(source: u32, selector: *const u8, len: usize, keyboard: bool);
}

#[unsafe(no_mangle)]
pub extern "C" fn confirm_open(
    title: bool,
    content: bool,
    text: bool,
    cancel: bool,
    accept: bool,
    danger: bool,
) -> u64 {
    if title {
        unsafe { confirm_title() };
    }
    if content {
        let tag = "p";
        let class = "zui-confirm__content";
        unsafe { confirm_body(text, tag.as_ptr(), tag.len(), class.as_ptr(), class.len()) };
    }
    if cancel {
        unsafe { confirm_button(false) };
    }
    if accept {
        unsafe { confirm_button(true) };
    }
    if danger {
        let class = "danger btn-sm";
        unsafe { confirm_danger(class.as_ptr(), class.len()) };
    }
    for (source, selector) in [
        (BACKDROP, ""),
        (CLOSE, ".mac-sheet__header button"),
        (CANCEL, ".mac-sheet__footer button:first-child"),
        (ACCEPT, ".mac-sheet__footer button:last-child"),
        (KEYDOWN, ""),
    ] {
        unsafe { confirm_listen(source, selector.as_ptr(), selector.len(), source == KEYDOWN) };
    }
    DIALOGS.with_borrow_mut(|dialogs| {
        let id = dialogs.next_id;
        dialogs.next_id += 1;
        dialogs.pending.push(id);
        id
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn confirm_result(id: u64, source: u32, matches: bool) -> i32 {
    // A backdrop click must target the backdrop itself. A keydown must be Escape.
    let accepted = match source {
        BACKDROP | KEYDOWN if matches => false,
        CLOSE | CANCEL => false,
        ACCEPT => true,
        _ => return -1,
    };
    DIALOGS.with_borrow_mut(|dialogs| {
        let Some(index) = dialogs.pending.iter().position(|&value| value == id) else {
            return -1;
        };
        dialogs.pending.swap_remove(index);
        i32::from(accepted)
    })
}
