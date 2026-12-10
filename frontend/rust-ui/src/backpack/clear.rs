#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn backpack_clear_readable(index: usize) -> bool;
    fn backpack_clear_quantity() -> f64;
    fn backpack_clear_skip(index: usize, p: *const u8, len: usize);
    fn backpack_clear_include(index: usize);
    fn backpack_clear_invalid_room();
    fn backpack_clear_launch(batch: u64, workers: usize);
    fn backpack_clear_select_window(index: usize);
    fn backpack_clear_send(method: *const u8, len: usize);
    fn backpack_clear_auth() -> bool;
    fn backpack_clear_decode() -> bool;
    fn backpack_clear_skipped() -> bool;
    fn backpack_clear_sent() -> f64;
    fn backpack_clear_value() -> f64;
    fn backpack_clear_notice(p: *const u8, len: usize, failed: bool);
    fn backpack_clear_gift_count() -> usize;
    fn backpack_clear_gift_quantity(index: usize) -> f64;
    fn backpack_clear_add_gift(index: usize);
    fn backpack_clear_log_start(p: *const u8, len: usize);
    fn backpack_clear_log_result(
        p: *const u8,
        len: usize,
        fallback: *const u8,
        fallback_len: usize,
        outcome: u32,
    );
}

fn notice(message: &str) {
    unsafe { backpack_clear_notice(message.as_ptr(), message.len(), true) };
}

fn prepare_clear(total: u32, filtered: bool, concurrency: f64) -> Option<(u64, usize)> {
    if total == 0 {
        notice("请先查询背包并勾选要清空的窗口");
        return None;
    }
    let mut skipped = 0;
    for i in 0..total as usize {
        let reason = if !unsafe { backpack_clear_readable(i) } {
            "：未查询成功，已跳过"
        } else if unsafe { backpack_clear_quantity() } <= 0.0 {
            "：无匹配礼物，已跳过"
        } else {
            unsafe { backpack_clear_include(i) };
            continue;
        };
        skipped += 1;
        unsafe { backpack_clear_skip(i, reason.as_ptr(), reason.len()) };
    }
    super::summary::initial_progress(total, skipped);
    let runnable = total - skipped;
    if runnable == 0 {
        notice(if filtered {
            "勾选的窗口没有命中指定礼物"
        } else {
            "勾选的窗口暂无可清空礼物"
        });
        return None;
    }
    let workers = if concurrency.is_nan() {
        0
    } else {
        concurrency.min(f64::from(runnable)).max(1.0) as usize
    };
    Some((super::backpack_begin(total, skipped), workers))
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_clear_start(
    room_len: usize,
    total: u32,
    filtered: bool,
    concurrency: f64,
) {
    if !super::query::backpack_room_url(room_len) {
        unsafe { backpack_clear_invalid_room() };
        return;
    }
    if let Some((batch, workers)) = prepare_clear(total, filtered, concurrency) {
        open_panel();
        unsafe { backpack_clear_launch(batch, workers) };
    }
}

fn record_result(batch: u64, failed: bool, skipped: bool, quantity: f64, value: f64) {
    let (outcome, label, fallback) = if failed {
        (1, "失败 - ", "未知错误")
    } else if skipped {
        (2, "", "已跳过")
    } else {
        (0, "送出 {count} 件（折合 {value} 钻）", "")
    };
    super::backpack_record(batch, outcome, quantity, value);
    if outcome == 0 {
        for index in 0..unsafe { backpack_clear_gift_count() } {
            if unsafe { backpack_clear_gift_quantity(index) } > 0.0 {
                unsafe { backpack_clear_add_gift(index) };
            }
        }
    }
    unsafe {
        backpack_clear_log_result(
            label.as_ptr(),
            label.len(),
            fallback.as_ptr(),
            fallback.len(),
            outcome,
        )
    };
}

fn current(batch: u64) -> bool {
    super::backpack_current(batch) && unsafe { backpack_clear_auth() }
}

fn open_panel() {
    unsafe { super::groups::inventory_sync_clean_controls() };
    crate::dom::toggle_class("#backpack-clean-panel", "is-collapsed", false);
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_clear_dispatch(batch: u64) -> bool {
    if !current(batch) {
        return false;
    }
    let index = super::backpack_take(batch);
    if index < 0.0 {
        return false;
    }
    let method = "Workspace.ClearBackpackGifts";
    let message = "：开始进入直播间送礼…";
    unsafe {
        backpack_clear_select_window(index as usize);
        backpack_clear_log_start(message.as_ptr(), message.len());
        backpack_clear_send(method.as_ptr(), method.len());
    }
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_clear_receive(batch: u64, transport_failed: bool) -> u32 {
    if !current(batch) {
        return 0;
    }
    let failed = transport_failed || !unsafe { backpack_clear_decode() };
    if !current(batch) {
        return 0;
    }
    let skipped = !failed && unsafe { backpack_clear_skipped() };
    let (quantity, value) = if failed || skipped {
        (0.0, 0.0)
    } else {
        unsafe { (backpack_clear_sent(), backpack_clear_value()) }
    };
    record_result(batch, failed, skipped, quantity, value);
    super::summary::show_progress();
    if super::backpack_state() == 2 { 0 } else { 500 }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_clear_complete(batch: u64) {
    if current(batch) {
        super::summary::finish_notice();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_clear_release(batch: u64) {
    if super::backpack_current(batch) {
        super::backpack_reset();
        unsafe { super::groups::inventory_sync_clean_controls() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn backpack_request_stop() {
    if super::backpack_state() == 1 {
        super::backpack_stop();
        crate::dom::boolean("#stop-backpack-room-probe", "disabled", true);
        let message = "正在停止送礼任务…";
        unsafe { backpack_clear_notice(message.as_ptr(), message.len(), false) };
    }
}
