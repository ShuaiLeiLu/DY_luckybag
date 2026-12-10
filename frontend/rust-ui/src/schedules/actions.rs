#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn schedule_action_notice(p: *const u8, n: usize);
    fn schedule_confirm_remove(
        p: *const u8,
        n: usize,
        ok: *const u8,
        ok_len: usize,
        cancel: *const u8,
        cancel_len: usize,
    );
    fn schedule_send_change(method: *const u8, len: usize, remove: bool);
    fn schedule_restore_toggle();
    fn schedule_open_row();
    fn schedule_apply_rows();
}

fn notice(message: &str) {
    unsafe { schedule_action_notice(message.as_ptr(), message.len()) };
}

fn send_change(remove: bool) {
    let method = if remove {
        "removeTaskSchedule"
    } else {
        "setTaskScheduleEnabled"
    };
    unsafe { schedule_send_change(method.as_ptr(), method.len(), remove) };
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_action_current(id: u64, authenticated: bool) -> bool {
    authenticated && id == super::editor::schedule_session()
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_row_action(
    action: u32,
    id: u64,
    authenticated: bool,
    busy: bool,
    enabled: bool,
    running: bool,
) {
    if !schedule_action_current(id, authenticated) {
        return;
    }
    match action {
        0 if busy => unsafe { schedule_restore_toggle() },
        0 => {
            if !enabled && running {
                notice("已关闭定时任务，正在停止当前执行");
            }
            send_change(false);
        }
        1 if !busy => unsafe { schedule_open_row() },
        2 => {
            let title = if running {
                "停止当前执行并删除此定时任务？"
            } else {
                "删除此定时任务？"
            };
            let ok = "删除";
            let cancel = "取消";
            unsafe {
                schedule_confirm_remove(
                    title.as_ptr(),
                    title.len(),
                    ok.as_ptr(),
                    ok.len(),
                    cancel.as_ptr(),
                    cancel.len(),
                )
            };
        }
        _ => (),
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_removed_confirmed(id: u64, authenticated: bool, confirmed: bool) {
    if confirmed && schedule_action_current(id, authenticated) {
        send_change(true);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_action_failed(id: u64, authenticated: bool, removed: bool) {
    if !removed && schedule_action_current(id, authenticated) {
        unsafe { schedule_restore_toggle() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn schedule_action_done(
    id: u64,
    authenticated: bool,
    removed: bool,
    same_editor: bool,
    enabled: bool,
) {
    if !schedule_action_current(id, authenticated) {
        return;
    }
    super::poll::reschedule_after_write();
    if removed && same_editor {
        super::editor::schedule_modal(false);
    }
    unsafe { schedule_apply_rows() };
    notice(if removed {
        "定时任务已删除"
    } else if enabled {
        "定时任务已开启"
    } else {
        "定时任务已关闭"
    });
}
