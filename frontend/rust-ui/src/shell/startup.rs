use std::cell::Cell;

thread_local! { static STARTED_AT: Cell<f64> = const { Cell::new(0.0) }; }

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn shell_run_mount(index: usize);
    fn shell_register_runtime_api();
    fn shell_mount_auth();
    fn shell_mount_templates();
    fn shell_register_history_api() -> bool;
    fn shell_has_uptime() -> bool;
    fn shell_listen_preparing();
    fn shell_now() -> f64;
    fn shell_interval(milliseconds: u32);
    fn shell_toast(p: *const u8, n: usize);
    fn shell_reset_template();
    fn shell_restore_login();
    fn shell_focus_auth();
    fn shell_loading_visible() -> bool;
    fn shell_hide_loading_after(milliseconds: u32);
}

type PageMount = (&'static [u8], fn());

const PAGES: &[PageMount] = &[
    (b"shell", mount_shell),
    (b"auth", mount_auth),
    (b"collection", crate::collection::collection_mount),
    (b"ck-manager", crate::collection::manager_mount),
    (b"task-board", crate::account_grid::board_page_mount),
    (b"templates", mount_templates),
    (b"history", mount_history),
    (b"backpack", crate::backpack::backpack_mount),
    (b"settings", || crate::settings::settings_mount()),
];

fn mount_shell() {
    unsafe { shell_register_runtime_api() };
    super::runtime_status::runtime_mount();
}

fn mount_auth() {
    unsafe { shell_mount_auth() }
}

fn mount_templates() {
    unsafe { shell_mount_templates() }
}

fn mount_history() {
    crate::history_view::history_mount(unsafe { shell_register_history_api() });
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_start_workspace() {
    for index in 0..PAGES.len() {
        unsafe { shell_run_mount(index) };
    }
    start_shell();
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_mount_at(index: usize) {
    if let Some((_, mount)) = PAGES.get(index) {
        mount();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_start_page(len: usize) {
    let mut bytes = [0u8; 10];
    let page = bytes.get_mut(..len).map(|name| {
        for (byte, unit) in name.iter_mut().zip(crate::web::units(len)) {
            *byte = u8::try_from(unit).unwrap_or(0);
        }
        &*name
    });
    if let Some((_, mount)) = page.and_then(|page| PAGES.iter().find(|(name, _)| *name == page)) {
        mount();
    } else {
        start_shell();
    }
}

fn start_shell() {
    let has_uptime = unsafe { shell_has_uptime() };
    unsafe {
        shell_listen_preparing();
        if has_uptime {
            STARTED_AT.set(shell_now());
            shell_tick();
            shell_interval(1000);
        }
        shell_reset_template();
        shell_restore_login();
        shell_focus_auth();
        crate::account_grid::read_window_pin();
        if shell_loading_visible() {
            crate::dom::toggle_class("#loadingPage", "is-leaving", true);
            shell_hide_loading_after(180);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_tick() {
    super::shell_uptime(unsafe { shell_now() } - STARTED_AT.get());
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_preparing(browser: bool) {
    let message = if browser {
        "正在准备 Chromium，完成后将打开浏览器。"
    } else {
        "正在准备浏览器驱动，请稍候。"
    };
    unsafe { shell_toast(message.as_ptr(), message.len()) };
}
