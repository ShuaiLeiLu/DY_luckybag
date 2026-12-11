mod account_meta;
mod feedback;
mod navigation;
mod notice;
mod resets;
mod runtime_status;
mod startup;

use crate::dom::{boolean, property, toggle_class};
pub(crate) use resets::shell_run_resets;
use std::cell::Cell;

#[link(wasm_import_module = "view")]
unsafe extern "C" {
    fn shell_format_local_time(
        timestamp: f64,
        locale: *const u8,
        n: usize,
        zone: *const u8,
        m: usize,
    );
    fn shell_date_placeholder(p: *const u8, len: usize);
    fn shell_clock_digits(magnitude: f64) -> usize;
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_beijing_date(present: bool, timestamp: f64) {
    if present && timestamp.is_finite() {
        let locale = "sv-SE";
        let zone = "Asia/Shanghai";
        unsafe {
            shell_format_local_time(
                timestamp,
                locale.as_ptr(),
                locale.len(),
                zone.as_ptr(),
                zone.len(),
            )
        };
    } else {
        let placeholder = "-";
        unsafe { shell_date_placeholder(placeholder.as_ptr(), placeholder.len()) };
    }
}

thread_local! {
    static CLOCK_REQUEST: Cell<u64> = const { Cell::new(0) };
    static NOTICE_REQUEST: Cell<u64> = const { Cell::new(0) };
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_request(clock: bool) -> u64 {
    let request = if clock {
        &CLOCK_REQUEST
    } else {
        &NOTICE_REQUEST
    };
    request.update(|id| id.wrapping_add(1));
    request.get()
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_current(clock: bool, id: u64) -> bool {
    if clock {
        CLOCK_REQUEST.get() == id
    } else {
        NOTICE_REQUEST.get() == id
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_reset() {
    runtime_status::reset();
    shell_request(true);
    shell_request(false);
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_begin_clock(authenticated: bool, has_host: bool) -> u64 {
    if authenticated && has_host {
        shell_request(true)
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_clock_response(
    id: u64,
    authenticated: bool,
    reply_code: f64,
    server_ms: f64,
    now_ms: f64,
) -> bool {
    if !authenticated || !shell_current(true, id) {
        return false;
    }
    let effective_ms = if reply_code == 200.0 {
        server_ms
    } else {
        f64::NAN
    };
    let deviation = now_ms - effective_ms;
    let digits = unsafe { shell_clock_digits(deviation.abs()) };
    shell_clock(effective_ms, deviation, digits)
}

fn shell_uptime(elapsed_ms: f64) {
    let seconds = (elapsed_ms / 1000.0).floor() as i64;
    // The WebView clock uses signed remainders and floors each component
    // independently when a user moves the device clock backwards.
    let days = seconds.div_euclid(86400);
    let hours = (seconds % 86400).div_euclid(3600);
    let minutes = (seconds % 3600).div_euclid(60);
    let seconds = seconds % 60;
    let label = format!("{days}天{hours:02}小时{minutes:02}分钟{seconds:02}秒");
    property("#app-uptime", "textContent", &label);
}

#[unsafe(no_mangle)]
pub extern "C" fn shell_clock(server_ms: f64, deviation: f64, digits: usize) -> bool {
    const TARGET: &str = "#statusbar-beijing-time";
    let valid = server_ms.is_finite() && server_ms > 0.0;
    let warning = valid && deviation.abs() > 2000.0;
    let label = if !valid {
        "无法获取到北京时间".to_owned()
    } else if deviation == 0.0 {
        "☑️设备时间与北京时间完全一致☑️".to_owned()
    } else {
        let direction = if deviation > 0.0 { "快" } else { "慢" };
        // The WebView supplies the decimal representation of its Number.
        let magnitude: String = crate::web::units(digits)
            .map(|unit| char::from(unit as u8))
            .collect();
        let suffix = if warning {
            "，建议同步电脑时间"
        } else {
            ""
        };
        format!("⚠️设备时间{direction}了{magnitude}毫秒⚠️{suffix}")
    };
    property(TARGET, "textContent", &label);
    if valid {
        property(TARGET, "title", &label);
    }
    toggle_class(TARGET, "is-warn", warning);
    boolean(TARGET, "hidden", false);
    warning
}
