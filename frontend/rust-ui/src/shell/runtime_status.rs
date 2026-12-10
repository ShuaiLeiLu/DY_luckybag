use crate::dom::{boolean, input_len, property, toggle_class};
use crate::web::{ViewText, trimmed_bounds};
use std::cell::Cell;

#[derive(Clone, Copy)]
struct Probe {
    id: u64,
    draft: bool,
    silent: bool,
    toast: bool,
    was_available: bool,
}

thread_local! {
    static AVAILABLE: Cell<bool> = const { Cell::new(false) };
    static SERIAL: Cell<u64> = const { Cell::new(0) };
    static CHECK: Cell<Option<Probe>> = const { Cell::new(None) };
    static DIALOG: Cell<u64> = const { Cell::new(0) };
    static DIALOG_OPEN: Cell<bool> = const { Cell::new(false) };
}

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn runtime_retry_after(milliseconds: u32);
    fn runtime_check_silently();
    fn runtime_status_value(selector: *const u8, n: usize, base_url: bool);
    fn runtime_bind_control(selector: *const u8, len: usize, action: usize);
    fn runtime_bind_closed();
    fn runtime_config_request(
        command: *const u8,
        n: usize,
        key: *const u8,
        k: usize,
        save: bool,
        revision: u64,
        session: u64,
    );
    fn runtime_config_render();
    fn runtime_check_saved_config();
    fn runtime_config_flags(key: *const u8, len: usize) -> u32;
    fn runtime_config_default(key: *const u8, len: usize, fallback: *const u8, size: usize);
    fn runtime_config_text(key: *const u8, len: usize, start: usize, end: usize);
    fn runtime_config_show(selector: *const u8, n: usize, key: *const u8, k: usize);
    fn runtime_config_set_enabled();
    fn runtime_config_preview_part(key: *const u8, len: usize) -> usize;
    fn runtime_probe_preview(value: *const u16, len: usize);
    fn runtime_probe_method(method: *const u8, n: usize, draft: bool);
    fn runtime_probe_pending(label: *const u8, n: usize, was_available: bool);
    fn runtime_capture_draft_status(id: u64);
    fn runtime_restore_draft_status(id: u64, was_available: bool);
    fn runtime_forget_draft_status(id: u64);
    fn runtime_probe_auth() -> bool;
    fn runtime_probe_decode() -> bool;
    fn runtime_probe_available() -> bool;
    fn runtime_dialog_open(open: bool);
    fn runtime_check_draft();
    fn runtime_open_settings();
    fn runtime_refresh_accounts();
    fn runtime_notice(p: *const u8, n: usize);
    fn runtime_clear_notices();
    fn runtime_register_reset();
    fn runtime_reset_status();
    fn runtime_reset_user_meta();
    fn runtime_apply_check(available: bool, fallback: *const u8, len: usize);
    fn runtime_check_notice(failed: bool, message: *const u8, len: usize, use_detail: bool);
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_mount() {
    super::navigation::shell_bind_navigation();
    let bind = |selector: &str, action| unsafe {
        runtime_bind_control(selector.as_ptr(), selector.len(), action)
    };
    bind("#browser-runtime-status", 0);
    property("#browser-api-host", "value", "127.0.0.1");
    bind(
        "#browser-runtime-dialog .icon-btn, #browser-runtime-dialog #close-browser-runtime",
        1,
    );
    bind("#check-browser-runtime", 2);
    bind("#save-browser-runtime", 3);
    bind("#board-open-settings", 4);
    unsafe {
        runtime_bind_closed();
        runtime_clear_notices();
        runtime_register_reset();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_control(action: usize) {
    let config = |save: bool| {
        let key = "browser_api_config";
        let command = if save { "setValue" } else { "getValue" };
        unsafe {
            runtime_config_request(
                command.as_ptr(),
                command.len(),
                key.as_ptr(),
                key.len(),
                save,
                if save { DIALOG.get() } else { advance_dialog() },
                crate::settings::settings_session(),
            )
        };
    };
    unsafe {
        match action {
            0 => {
                DIALOG_OPEN.set(true);
                config(false);
                runtime_dialog_open(true);
            }
            1 => close_config(),
            2 => runtime_check_draft(),
            3 => config(true),
            4 => runtime_open_settings(),
            _ => (),
        }
    }
}

fn advance_dialog() -> u64 {
    DIALOG.update(|revision| revision.wrapping_add(1).max(1));
    DIALOG.get()
}

fn close_config() {
    runtime_config_closed();
    unsafe { runtime_dialog_open(false) };
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_config_closed() {
    if DIALOG_OPEN.replace(false) {
        advance_dialog();
        if let Some(probe) = CHECK.get().filter(|probe| probe.draft) {
            unsafe { runtime_restore_draft_status(probe.id, probe.was_available) };
            runtime_check_finish(probe.id);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_config_current(revision: u64, session: u64, authenticated: bool) -> bool {
    revision == DIALOG.get() && crate::settings::settings_session_current(session, authenticated)
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_config_read(revision: u64, session: u64, authenticated: bool) {
    if runtime_config_current(revision, session, authenticated) {
        unsafe { runtime_config_render() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_begin_config_write(
    revision: u64,
    session: u64,
    authenticated: bool,
) -> u64 {
    if runtime_config_current(revision, session, authenticated) {
        advance_dialog()
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_config_written(session: u64, authenticated: bool) {
    if crate::settings::settings_session_current(session, authenticated) {
        unsafe { runtime_check_saved_config() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_config_fields(draft: bool) {
    for (selector, key, fallback, trim) in [
        ("#browser-api-host", "host", "127.0.0.1", true),
        ("#browser-api-port", "port", "", true),
        ("#browser-api-token", "token", "", false),
    ] {
        let set_default = || unsafe {
            runtime_config_default(key.as_ptr(), key.len(), fallback.as_ptr(), fallback.len())
        };
        if draft {
            let len = input_len(selector);
            let (start, end) = if trim { trimmed_bounds(len) } else { (0, len) };
            if start == end {
                set_default();
            } else {
                unsafe { runtime_config_text(key.as_ptr(), key.len(), start, end) };
            }
        } else {
            let flags = config_flags(key);
            if flags & CONFIG_OWN == 0 {
                set_default();
            }
            if flags & (CONFIG_OWN | CONFIG_TRUTHY) == (CONFIG_OWN | CONFIG_TRUTHY) {
                unsafe {
                    runtime_config_show(selector.as_ptr(), selector.len(), key.as_ptr(), key.len())
                };
            } else {
                property(selector, "value", fallback);
            }
        }
    }
    if draft || config_flags("enabled") & CONFIG_OWN == 0 {
        unsafe { runtime_config_set_enabled() };
    }
}

const CONFIG_OWN: u32 = 1;
const CONFIG_TRUTHY: u32 = 2;

fn config_flags(key: &str) -> u32 {
    unsafe { runtime_config_flags(key.as_ptr(), key.len()) }
}

fn draft_preview() {
    if config_flags("port") & CONFIG_TRUTHY == 0 {
        return;
    }
    let len = |key: &str| unsafe { runtime_config_preview_part(key.as_ptr(), key.len()) };
    let mut url = ViewText::default();
    url.literal("http://");
    url.append_view(len("host"));
    url.literal(":");
    url.append_view(len("port"));
    unsafe { runtime_probe_preview(url.0.as_ptr(), url.0.len()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_prepare_probe(id: u64) {
    let Some(probe) = CHECK.get().filter(|probe| probe.id == id) else {
        return;
    };
    let method = if probe.draft {
        "Workspace.CheckBrowserApiStatus"
    } else {
        "Workspace.CheckBrowserRuntime"
    };
    if probe.draft {
        runtime_config_fields(true);
        draft_preview();
    }
    unsafe { runtime_probe_method(method.as_ptr(), method.len(), probe.draft) };
    if !probe.silent {
        let label = "正在检测连接…";
        unsafe {
            if probe.draft {
                runtime_capture_draft_status(id);
            }
            runtime_probe_pending(label.as_ptr(), label.len(), probe.was_available);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_config_saved(
    revision: u64,
    session: u64,
    authenticated: bool,
    available: bool,
) {
    if !crate::settings::settings_session_current(session, authenticated) {
        return;
    }
    let message = if available {
        "配置已保存，连接成功"
    } else {
        "配置已保存"
    };
    unsafe {
        runtime_notice(message.as_ptr(), message.len());
        if revision == DIALOG.get() {
            close_config();
        }
        if available {
            runtime_refresh_accounts();
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_reset_page() {
    super::shell_reset();
    property("#statusbar-beijing-time", "textContent", "");
    boolean("#statusbar-beijing-time", "hidden", true);
    unsafe {
        runtime_clear_notices();
        runtime_dialog_open(false);
    }
    boolean("#check-browser-runtime", "disabled", false);
    unsafe {
        runtime_reset_status();
        runtime_reset_user_meta();
    }
}

pub(super) fn reset() {
    advance_dialog();
    DIALOG_OPEN.set(false);
    AVAILABLE.set(false);
    if let Some(probe) = CHECK.take() {
        unsafe { runtime_forget_draft_status(probe.id) };
    }
    unsafe { runtime_retry_after(0) };
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_check_begin(
    authenticated: bool,
    force: bool,
    silent: bool,
    toast: bool,
    draft: bool,
) -> u64 {
    if !authenticated || (!force && CHECK.get().is_some()) {
        return 0;
    }
    if let Some(probe) = CHECK.get() {
        unsafe { runtime_forget_draft_status(probe.id) };
    }
    SERIAL.update(|id| id.wrapping_add(1).max(1));
    let id = SERIAL.get();
    CHECK.set(Some(Probe {
        id,
        draft,
        silent,
        toast,
        was_available: AVAILABLE.get(),
    }));
    if !silent {
        boolean("#check-browser-runtime", "disabled", true);
    }
    id
}

fn runtime_check_current(id: u64) -> bool {
    CHECK.get().is_some_and(|probe| probe.id == id)
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_check_finish(id: u64) {
    if runtime_check_current(id) {
        CHECK.set(None);
        unsafe { runtime_forget_draft_status(id) };
        boolean("#check-browser-runtime", "disabled", false);
    }
}

const RETRY_MS: u32 = 5000;

#[unsafe(no_mangle)]
pub extern "C" fn runtime_check_result(id: u64, failed: bool) -> bool {
    let Some(probe) = CHECK.get().filter(|probe| probe.id == id) else {
        return false;
    };
    if !unsafe { runtime_probe_auth() } {
        return false;
    }
    let failed = failed || !unsafe { runtime_probe_decode() };
    if !runtime_check_current(id) || !unsafe { runtime_probe_auth() } {
        return false;
    }
    let available = !failed && unsafe { runtime_probe_available() };
    let fallback = match (failed, available) {
        (true, _) => "浏览器 API 未连接",
        (false, true) => "连接成功",
        (false, false) => "浏览器控制接口不可用",
    };
    unsafe {
        runtime_apply_check(available, fallback.as_ptr(), fallback.len());
        if probe.silent && available && !probe.was_available {
            runtime_refresh_accounts();
        }
        if probe.toast {
            let notice = "浏览器 API 连接成功";
            runtime_check_notice(!available, notice.as_ptr(), notice.len(), !available);
        }
    }
    available
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_retry_tick(authenticated: bool, dialog_open: bool) {
    if authenticated && !AVAILABLE.get() {
        if dialog_open || CHECK.get().is_some() {
            unsafe { runtime_retry_after(RETRY_MS) };
        } else {
            unsafe { runtime_check_silently() };
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn runtime_show_status(
    available: bool,
    has_detail: bool,
    has_base: bool,
    authenticated: bool,
) {
    AVAILABLE.set(available);
    property(
        "#browser-runtime-label",
        "textContent",
        if available {
            "浏览器 API 已连接"
        } else {
            "浏览器 API 未连接"
        },
    );
    for selector in [
        "#browser-api-top-dot",
        "#browser-api-modal-dot",
        "#browser-api-config-status",
    ] {
        toggle_class(selector, "connected", available);
    }
    let detail = "#browser-runtime-result";
    if has_detail {
        unsafe { runtime_status_value(detail.as_ptr(), detail.len(), false) };
    } else {
        property(
            detail,
            "textContent",
            if available {
                "连接成功"
            } else {
                "尚未检测"
            },
        );
    }
    let base = "#browser-runtime-baseurl";
    unsafe { runtime_status_value(base.as_ptr(), base.len(), true) };
    boolean(base, "hidden", !has_base);
    unsafe {
        runtime_retry_after(if authenticated && !available {
            RETRY_MS
        } else {
            0
        })
    };
}
