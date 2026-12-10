use std::cell::RefCell;
use std::collections::BTreeMap;

#[derive(Default)]
struct Confirmations {
    next: u64,
    pending: BTreeMap<u64, bool>,
}

thread_local! { static CONFIRMATIONS: RefCell<Confirmations> = RefCell::default(); }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn collection_confirm_content();
    fn collection_confirm_unlisten();
    fn collection_confirm_controls(disabled: bool, p: *const u8, len: usize);
    fn collection_confirm_visible(visible: bool);
    fn collection_confirm_focus();
    fn collection_confirm_fallback(
        title: *const u8,
        title_len: usize,
        suffix: *const u8,
        suffix_len: usize,
        accept: *const u8,
        accept_len: usize,
        cancel: *const u8,
        cancel_len: usize,
    );
}

const ACCEPT: &str = "确定";

fn controls(disabled: bool, label: &str) {
    unsafe { collection_confirm_controls(disabled, label.as_ptr(), label.len()) };
}

fn close() {
    unsafe { collection_confirm_unlisten() };
    controls(false, ACCEPT);
    unsafe { collection_confirm_visible(false) };
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_confirm_open(mounted: bool) -> u64 {
    let id = CONFIRMATIONS.with_borrow_mut(|state| {
        state.next = state.next.wrapping_add(1);
        let id = state.next;
        state.pending.insert(id, false);
        id
    });
    if mounted {
        unsafe { collection_confirm_content() };
        controls(false, ACCEPT);
        unsafe {
            collection_confirm_visible(true);
            collection_confirm_focus();
        }
    } else {
        let title = "提示";
        let suffix = "\n\n按确定后，请耐心等待导入CK后自动开始任务";
        let cancel = "取消";
        unsafe {
            collection_confirm_fallback(
                title.as_ptr(),
                title.len(),
                suffix.as_ptr(),
                suffix.len(),
                ACCEPT.as_ptr(),
                ACCEPT.len(),
                cancel.as_ptr(),
                cancel.len(),
            );
        }
    }
    id
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_confirm_choice(id: u64, accepted: bool, mounted: bool) -> i32 {
    let decision = CONFIRMATIONS.with_borrow_mut(|state| {
        let Some(busy) = state.pending.get_mut(&id) else {
            return -1;
        };
        if *busy {
            return -1;
        }
        if accepted {
            *busy = true;
            1
        } else {
            state.pending.remove(&id);
            0
        }
    });
    if mounted {
        match decision {
            0 => close(),
            1 => controls(true, "导入中..."),
            _ => {}
        }
    }
    decision
}

#[unsafe(no_mangle)]
pub extern "C" fn collection_confirm_finished(id: u64, mounted: bool) {
    let removed = CONFIRMATIONS.with_borrow_mut(|state| state.pending.remove(&id).is_some());
    if removed && mounted {
        close();
    }
}
