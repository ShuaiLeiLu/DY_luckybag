const GROUP: &[(&str, &str)] = &[("加载窗口", "group-load"), ("移除窗口", "group-remove")];
const WINDOW: &[(&str, &str)] = &[
    ("打开窗口", "open"),
    ("开始任务", "start"),
    ("停止任务", "stop"),
    ("移除窗口", "remove"),
];

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn grid_menu_item(label: *const u8, label_len: usize, action: *const u8, action_len: usize);
    fn grid_menu_context_id() -> usize;
    fn grid_menu_checkbox_count(group: bool) -> usize;
    fn grid_menu_checkbox_id(index: usize) -> usize;
    fn grid_menu_load_group(index: usize) -> bool;
    fn grid_menu_loaded_count() -> usize;
    fn grid_menu_loaded_group(index: usize) -> usize;
    fn grid_menu_append_window(index: usize);
    fn grid_menu_remove(group: bool);
    fn grid_menu_open();
    fn grid_menu_start(index: usize);
    fn grid_menu_stop(index: usize, found: bool);
    fn grid_menu_notice(p: *const u8, len: usize, failed: bool);
    fn grid_menu_open_error(p: *const u8, len: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_menu(group: bool) {
    for &(label, action) in if group { GROUP } else { WINDOW } {
        unsafe { grid_menu_item(label.as_ptr(), label.len(), action.as_ptr(), action.len()) };
    }
}

fn notice(message: &str, failed: bool) {
    unsafe { grid_menu_notice(message.as_ptr(), message.len(), failed) };
}

fn context_id() -> Vec<u16> {
    crate::web::units(unsafe { grid_menu_context_id() }).collect()
}

fn checkbox(group: bool) -> Option<usize> {
    let id = context_id();
    (0..unsafe { grid_menu_checkbox_count(group) }).find(|&index| {
        crate::web::units(unsafe { grid_menu_checkbox_id(index) }).eq(id.iter().copied())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_menu_action(
    group: bool,
    authenticated: bool,
    busy: bool,
    action_len: usize,
) {
    if !authenticated || busy {
        return;
    }
    let items = if group { GROUP } else { WINDOW };
    let action = items.iter().find_map(|&(_, action)| {
        crate::web::units(action_len)
            .eq(action.encode_utf16())
            .then_some(action)
    });
    match action {
        Some("group-load") => {
            if let Some(index) = checkbox(true) {
                if unsafe { grid_menu_load_group(index) } {
                    notice("已加载分组「{name}」的窗口", false);
                }
            } else {
                notice("分组已不存在，请刷新分组列表", true);
            }
        }
        Some("group-remove") => {
            let id = context_id();
            let mut matched = false;
            for index in 0..unsafe { grid_menu_loaded_count() } {
                if crate::web::units(unsafe { grid_menu_loaded_group(index) })
                    .eq(id.iter().copied())
                {
                    unsafe { grid_menu_append_window(index) };
                    matched = true;
                }
            }
            if matched {
                unsafe { grid_menu_remove(true) };
            } else {
                notice("该分组未加载", true);
            }
        }
        Some("open") => unsafe { grid_menu_open() },
        Some("start") => {
            if let Some(index) = checkbox(false) {
                unsafe { grid_menu_start(index) };
            } else {
                notice("窗口已不存在，请重新加载窗口列表", true);
            }
        }
        Some("stop") => {
            let index = checkbox(false);
            unsafe { grid_menu_stop(index.unwrap_or_default(), index.is_some()) };
        }
        Some("remove") => unsafe { grid_menu_remove(false) },
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn grid_menu_open_result(success: bool, focus_failed: bool) {
    if !success {
        let message = "打开窗口失败";
        unsafe { grid_menu_open_error(message.as_ptr(), message.len()) };
    } else if focus_failed {
        notice("窗口 {name} 已打开，但置前台失败：{error}", true);
    } else {
        notice("窗口 {name} 已打开/唤醒并置前台", false);
    }
}
