#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn template_action_notice(
        p: *const u8,
        len: usize,
        suffix: *const u8,
        suffix_len: usize,
        value: bool,
        failed: bool,
    );
    fn template_refresh_question(
        title: *const u8,
        title_len: usize,
        body: *const u8,
        body_len: usize,
        ok: *const u8,
        ok_len: usize,
        cancel: *const u8,
        cancel_len: usize,
    );
    fn template_read_for_editor(button: *const u8, len: usize);
}

fn notice(prefix: &str, suffix: &str, value: bool, failed: bool) {
    unsafe {
        template_action_notice(
            prefix.as_ptr(),
            prefix.len(),
            suffix.as_ptr(),
            suffix.len(),
            value,
            failed,
        )
    };
}

pub(super) fn template_after_mutation(action: u32, sync_failed: bool, updated: f64) {
    match action {
        0 => notice("任务模板已创建", "", false, false),
        1 if sync_failed => notice("任务模板已重命名，运行窗口同步失败：", "", true, true),
        1 => notice("任务模板已重命名", "", false, false),
        2 => notice("任务模板已复制", "", false, false),
        3 => notice("任务模板已删除", "", false, false),
        4 if sync_failed => notice("模板已保存，运行窗口同步失败：", "", true, true),
        4 if updated > 0.0 => notice("任务模板保存成功，已同步 ", " 个任务窗口", true, false),
        4 => notice("任务模板保存成功", "", false, false),
        _ => (),
    }
}

pub(super) fn template_delete_allowed(busy: bool, selected: bool, count: usize) -> bool {
    if busy || !selected {
        return false;
    }
    if count <= 1 {
        notice("至少需要保留一个任务模板", "", false, true);
        return false;
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn template_prepare_refresh(current: bool) {
    if !super::store::template_dirty() {
        template_refresh_accepted(true, current);
        return;
    }
    let title = "刷新任务模板";
    let body = "当前模板有未保存的修改，刷新会以服务端为准、丢弃这些修改，确定继续吗？";
    let ok = "继续刷新";
    let cancel = "取消";
    unsafe {
        template_refresh_question(
            title.as_ptr(),
            title.len(),
            body.as_ptr(),
            body.len(),
            ok.as_ptr(),
            ok.len(),
            cancel.as_ptr(),
            cancel.len(),
        )
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn template_refresh_accepted(confirmed: bool, current: bool) {
    if confirmed && current {
        super::store::template_set_dirty(false);
        let button = "refresh-templates";
        unsafe { template_read_for_editor(button.as_ptr(), button.len()) };
    }
}
