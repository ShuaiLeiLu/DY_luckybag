use std::{error::Error, io, ptr};

use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event_loop::EventLoopWindowTarget,
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Window, WindowBuilder},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint},
    UI::{
        HiDpi::GetDpiForWindow,
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            IsIconic, MINMAXINFO, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
            SetForegroundWindow, SetWindowPos, ShowWindow, WM_GETMINMAXINFO, WM_NCDESTROY,
        },
    },
};

const START_SIZE: LogicalSize<i32> = LogicalSize::new(1280, 800);
const MIN_SIZE: LogicalSize<i32> = LogicalSize::new(960, 620);

pub(super) fn create<T>(
    target: &EventLoopWindowTarget<T>,
    topmost: bool,
) -> Result<Window, Box<dyn Error>> {
    let window = WindowBuilder::new()
        .with_title("智算")
        .with_visible(false)
        .with_position(PhysicalPosition::new(0, 0))
        .with_always_on_top(topmost)
        // WebView2 handles file drops on its surface, as in MyGo.
        .with_drag_and_drop(false)
        .build(target)?;
    let hwnd = window.hwnd() as HWND;
    let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let mut monitor_info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetMonitorInfoW(monitor, &mut monitor_info) } == 0 {
        return Err(io::Error::last_os_error().into());
    }

    // The Go desktop sizes the whole window and centers it in the primary work area.
    let work = monitor_info.rcWork;
    let size = START_SIZE.to_physical::<i32>(window_scale(hwnd));
    let x = work.left + (work.right - work.left - size.width) / 2;
    let y = work.top + (work.bottom - work.top - size.height) / 2;
    if unsafe {
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            x,
            y,
            size.width,
            size.height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        )
    } == 0
    {
        return Err(io::Error::last_os_error().into());
    }
    if unsafe { SetWindowSubclass(hwnd, Some(apply_minimum_size), 0, 0) } == 0 {
        return Err(io::Error::other("无法设置主窗口的最小尺寸").into());
    }
    Ok(window)
}

pub(super) fn activate(window: &Window) {
    let hwnd = window.hwnd() as HWND;
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
    }
}

fn window_scale(hwnd: HWND) -> f64 {
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => 1.0,
        dpi => f64::from(dpi) / 96.0,
    }
}

unsafe extern "system" fn apply_minimum_size(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    unsafe {
        if message == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(apply_minimum_size), id);
        }
        let result = DefSubclassProc(hwnd, message, wparam, lparam);
        if message == WM_GETMINMAXINFO
            && let Some(limits) = (lparam as *mut MINMAXINFO).as_mut()
        {
            let minimum = MIN_SIZE.to_physical::<i32>(window_scale(hwnd));
            limits.ptMinTrackSize = POINT {
                x: minimum.width,
                y: minimum.height,
            };
        }
        result
    }
}
