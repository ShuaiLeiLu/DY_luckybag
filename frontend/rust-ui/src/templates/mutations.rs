#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_mutation_capture();
    fn template_delete_prompt(
        t: *const u8,
        tn: usize,
        prefix: *const u8,
        pn: usize,
        suffix: *const u8,
        sn: usize,
        ok: *const u8,
        on: usize,
        cancel: *const u8,
        cn: usize,
    );
    fn template_mutation_request(
        button: *const u8,
        bn: usize,
        method: *const u8,
        mn: usize,
        name_suffix: *const u8,
        len: usize,
    );
    fn template_mutation_remove();
    fn template_mutation_append();
    fn template_refresh_live_tasks();
    fn template_create_is_red() -> bool;
    fn template_write_create(command: *const u8, len: usize, red: bool);
    fn template_write_rename(command: *const u8, len: usize) -> bool;
    fn template_write_invalid(p: *const u8, n: usize);
    fn template_write_commit(kind: u32, draft: bool);
    fn template_write_sync(action: u32);
    fn template_write_refresh(action: u32);
    fn template_sync_request(method: *const u8, len: usize);
    fn template_sync_has_windows(queued: bool) -> bool;
    fn template_validate_editor() -> bool;
    fn template_start_save(button: *const u8, len: usize, command: *const u8, n: usize);
    fn template_store_config(command: *const u8, n: usize, key: *const u8, k: usize);
    fn template_editor_missing(p: *const u8, n: usize);
}

#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_write(mode: u32, editing: bool) {
    let method = "saveTemplate";
    match mode {
        1 => unsafe {
            template_write_create(method.as_ptr(), method.len(), template_create_is_red())
        },
        2 if editing => {
            if !unsafe { template_write_rename(method.as_ptr(), method.len()) } {
                let message = "当前模板内容无效。";
                unsafe { template_write_invalid(message.as_ptr(), message.len()) };
            }
        }
        _ => (),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_dialog_write_received(
    mode: u32,
    current: bool,
    dirty: bool,
    has_draft: bool,
) -> bool {
    if !current {
        return false;
    }
    match mode {
        1 => {
            unsafe { template_write_commit(0, false) };
            super::feedback::template_after_mutation(0, false, 0.0);
        }
        2 => unsafe {
            template_write_commit(1, dirty && has_draft);
            template_write_sync(1);
        },
        _ => (),
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn template_save_editor(editing: bool) {
    if !editing {
        let message = "请先选择一个任务模板";
        unsafe { template_editor_missing(message.as_ptr(), message.len()) };
    } else if unsafe { template_validate_editor() } {
        let button = "save-template";
        let command = "saveTemplate";
        unsafe {
            template_start_save(
                button.as_ptr(),
                button.len(),
                command.as_ptr(),
                command.len(),
            )
        };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_save_received(current: bool) {
    if current {
        let command = "setValue";
        let key = "douyin_lottery_config";
        unsafe {
            template_write_commit(2, false);
            template_store_config(command.as_ptr(), command.len(), key.as_ptr(), key.len());
            template_write_sync(4);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_mutation_begin(remove: bool, busy: bool, editing: bool, rows: usize) {
    if busy || !editing {
        return;
    }
    if remove {
        if !super::feedback::template_delete_allowed(busy, editing, rows) {
            return;
        }
        let title = "删除任务模板";
        let prefix = "确定删除“";
        let suffix = "”吗？已绑定窗口会自动改用第一个模板。";
        let ok = "删除";
        let cancel = "取消";
        unsafe {
            template_mutation_capture();
            template_delete_prompt(
                title.as_ptr(),
                title.len(),
                prefix.as_ptr(),
                prefix.len(),
                suffix.as_ptr(),
                suffix.len(),
                ok.as_ptr(),
                ok.len(),
                cancel.as_ptr(),
                cancel.len(),
            );
        }
    } else {
        unsafe {
            super::store::template_remember_current();
            template_mutation_capture();
        }
        dispatch(false);
    }
}

fn dispatch(remove: bool) {
    let (button, method, suffix) = if remove {
        ("delete-template", "deleteTemplate", "")
    } else {
        ("duplicate-template", "duplicateTemplate", " 副本")
    };
    unsafe {
        template_mutation_request(
            button.as_ptr(),
            button.len(),
            method.as_ptr(),
            method.len(),
            suffix.as_ptr(),
            suffix.len(),
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn template_delete_confirmed(confirmed: bool, current: bool) {
    if confirmed && current {
        dispatch(true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_mutation_received(remove: bool, current: bool) {
    if !current {
        return;
    }
    if remove {
        unsafe { template_mutation_remove() };
    } else {
        unsafe { template_mutation_append() };
        super::feedback::template_after_mutation(2, false, 0.0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_sync_begin(current: bool) {
    if current {
        let method = "syncLiveTemplate";
        unsafe { template_sync_request(method.as_ptr(), method.len()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_sync_received(current: bool) -> bool {
    if !current {
        return false;
    }
    if unsafe { template_sync_has_windows(false) || template_sync_has_windows(true) } {
        unsafe { template_refresh_live_tasks() };
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn template_write_synced(action: u32, current: bool, failed: bool, updated: f64) {
    if !current {
        return;
    }
    if action == 4 {
        unsafe { template_write_refresh(action) };
    } else {
        template_write_report(action, current, failed, updated);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn template_write_report(action: u32, current: bool, failed: bool, updated: f64) {
    if current {
        super::feedback::template_after_mutation(action, failed, updated);
    }
}
