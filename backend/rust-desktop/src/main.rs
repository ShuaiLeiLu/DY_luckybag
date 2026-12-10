#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod instance;

mod native;

fn main() -> std::process::ExitCode {
    if std::env::args_os()
        .skip(1)
        .eq([std::ffi::OsString::from("--print-api-origin")])
    {
        println!(
            "{}",
            option_env!("ZHISUAN_API_ORIGIN").unwrap_or("http://127.0.0.1:8788")
        );
        return std::process::ExitCode::SUCCESS;
    }
    if let Err(error) = native::run() {
        eprintln!("无法启动智算工作台：{error}");
        std::process::ExitCode::FAILURE
    } else {
        std::process::ExitCode::SUCCESS
    }
}
