#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

#[cfg(any(target_os = "windows", test))]
mod instance;

#[cfg(target_os = "windows")]
mod native;

#[cfg(target_os = "windows")]
fn main() -> std::process::ExitCode {
    if let Err(error) = native::run() {
        eprintln!("无法启动智算工作台：{error}");
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}

#[cfg(not(target_os = "windows"))]
fn main() -> std::process::ExitCode {
    eprintln!("桌面窗口需要 Windows 和 WebView2。");
    std::process::ExitCode::FAILURE
}
