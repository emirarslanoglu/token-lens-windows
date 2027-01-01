//! Small safe wrappers around Windows calls that have nothing to do with the tray.

use std::cell::RefCell;
use std::ptr::null;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_TOPMOST, SWP_NOSIZE, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, WA_INACTIVE, WM_ACTIVATE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows_sys::core::w;

use crate::placement::Area;

pub struct SingleInstance(HANDLE);

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

/// None if another copy of the app runs for this person.
pub fn claim_single_instance() -> Option<SingleInstance> {
    // SAFETY: plain call with a static name; the handle is owned by the result.
    unsafe {
        let handle = CreateMutexW(null(), 0, w!("Local\\TokenLens.App"));
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let claim = SingleInstance(handle);
        (!exists).then_some(claim)
    }
}

/// Work area and scale of the monitor at this point.
pub fn monitor_at(x: i32, y: i32) -> (Area, f32) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut dpi_y) = (96, 96);
    // SAFETY: the pointers are to local values that outlive the calls.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY);
        GetMonitorInfoW(monitor, &mut info);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
    }
    let work = info.rcWork;
    let area = Area {
        left: work.left,
        top: work.top,
        right: work.right,
        bottom: work.bottom,
    };
    (area, dpi as f32 / 96.0)
}

thread_local! {
    static LOST_FOCUS: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
}

/// Called whenever a window prepared with `show_as_flyout` is left.
pub fn on_lost_focus(callback: impl Fn() + 'static) {
    LOST_FOCUS.set(Some(Box::new(callback)));
}

/// Keeps the window out of the taskbar and Alt+Tab, rounds its corners, moves
/// it and gives it the keyboard. Safe to call again for the same window.
pub fn show_as_flyout(window: HWND, position: (i32, i32)) {
    let corners = DWMWCP_ROUND;
    // SAFETY: `window` belongs to this thread and is alive. Setting the same
    // subclass twice only replaces it. Windows drops it with the window.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let style = (style | WS_EX_TOOLWINDOW as isize) & !(WS_EX_APPWINDOW as isize);
        SetWindowLongPtrW(window, GWL_EXSTYLE, style);
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corners).cast(),
            size_of_val(&corners) as u32,
        );
        SetWindowSubclass(window, Some(flyout_procedure), 1, 0);
        SetWindowPos(
            window,
            HWND_TOPMOST,
            position.0,
            position.1,
            0,
            0,
            SWP_NOSIZE,
        );
        SetForegroundWindow(window);
    }
}

unsafe extern "system" fn flyout_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if message == WM_ACTIVATE && (wparam & 0xFFFF) as u32 == WA_INACTIVE {
        // Not inside this message: hiding now would reenter the window.
        let _ = slint::invoke_from_event_loop(|| {
            LOST_FOCUS.with_borrow(|callback| {
                if let Some(callback) = callback {
                    callback();
                }
            });
        });
    }
    // SAFETY: passes on exactly what Windows gave this procedure.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
