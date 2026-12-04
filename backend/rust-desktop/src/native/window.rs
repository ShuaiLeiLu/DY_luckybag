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
            AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, IsIconic, MF_STRING,
            MINMAXINFO, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow,
            SetWindowPos, ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
            TrackPopupMenuEx, WM_GETMINMAXINFO, WM_NCDESTROY,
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
        .with_title("启航")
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

pub(super) fn show_context_menu(window: &Window, items: &[(String, String)]) -> Option<String> {
    if items.is_empty() {
        return None;
    }
    let hwnd = window.hwnd() as HWND;
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return None;
        }
        for (index, (_, label)) in items.iter().enumerate() {
            let mut wide: Vec<u16> = label.encode_utf16().collect();
            wide.push(0);
            AppendMenuW(menu, MF_STRING, index + 1, wide.as_ptr());
        }
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenuEx(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            hwnd,
            ptr::null(),
        );
        DestroyMenu(menu);
        if cmd > 0 {
            items
                .get((cmd - 1) as usize)
                .map(|(action, _)| action.clone())
        } else {
            None
        }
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
