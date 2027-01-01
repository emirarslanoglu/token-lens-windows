//! The icon next to the clock. Windows talks to it through a window that is
//! never shown. Everything here runs on the thread that made the icon.

use std::cell::RefCell;
use std::io::{Error, Result};
use std::ptr::{null, null_mut};
use std::rc::Rc;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETFOCUS, NIM_SETVERSION,
    NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
    Shell_NotifyIconGetRect, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, FindWindowW, GetSystemMetrics,
    GetWindowThreadProcessId, HICON, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, MF_STRING,
    PostMessageW, RegisterClassW, RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON,
    SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_APP, WM_CONTEXTMENU,
    WNDCLASSW,
};
use windows_sys::core::{PCWSTR, w};

use crate::placement::Area;

const CLASS: PCWSTR = w!("TokenLens.Tray");
const ICON: u32 = 1;
const EVENT: u32 = WM_APP + 1;
const SELECT_BY_KEY: u32 = NIN_SELECT | 1; // NIN_KEYSELECT
const QUIT: usize = 1;

struct State {
    window: HWND,
    icon: HICON,
    tip: [u16; 128],
    taskbar_created: u32,
    on_select: Box<dyn Fn(Option<Area>)>,
    on_quit: Box<dyn Fn()>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

pub struct Tray(Rc<State>);

impl Tray {
    /// `on_select` gets the place of the icon, or None while Windows hides it.
    pub fn new(
        tip: &str,
        on_select: Box<dyn Fn(Option<Area>)>,
        on_quit: Box<dyn Fn()>,
    ) -> Result<Self> {
        let mut text = [0; 128];
        for (to, from) in text[..127].iter_mut().zip(tip.encode_utf16()) {
            *to = from;
        }

        // SAFETY: the class name and procedure are static, results are checked.
        // Not a message-only window: those miss the TaskbarCreated broadcast.
        let state = unsafe {
            let module = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                lpszClassName: CLASS,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return Err(Error::last_os_error());
            }
            let window = CreateWindowExW(
                0,
                CLASS,
                w!(""),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if window.is_null() {
                return Err(Error::last_os_error());
            }
            let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
            // Resource 1 is the icon of the program itself, see build.rs.
            let resource = 1 as PCWSTR;
            State {
                window,
                icon: LoadImageW(module, resource, IMAGE_ICON, width, height, LR_DEFAULTCOLOR),
                tip: text,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                on_select,
                on_quit,
            }
        };
        let state = Rc::new(state);
        STATE.set(Some(Rc::clone(&state)));
        state.add();
        Ok(Self(state))
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        STATE.set(None);
        self.0.notify(NIM_DELETE, 0);
        // SAFETY: both were made in `new` and nothing uses them after this.
        unsafe {
            DestroyWindow(self.0.window);
            DestroyIcon(self.0.icon);
        }
    }
}

/// Asks the copy that already runs to open.
pub fn select_running_copy() {
    // SAFETY: a null window is checked; the message carries no pointers.
    unsafe {
        let window = FindWindowW(CLASS, null());
        if !window.is_null() {
            let mut process = 0;
            GetWindowThreadProcessId(window, &mut process);
            AllowSetForegroundWindow(process);
            PostMessageW(window, EVENT, 0, NIN_SELECT as LPARAM);
        }
    }
}

impl State {
    fn add(&self) {
        self.notify(NIM_ADD, NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP);
        self.notify(NIM_SETVERSION, 0);
    }

    fn notify(&self, action: u32, flags: u32) {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: ICON,
            uFlags: flags,
            uCallbackMessage: EVENT,
            hIcon: self.icon,
            szTip: self.tip,
            ..Default::default()
        };
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        // SAFETY: `data` is complete and only read during the call.
        unsafe { Shell_NotifyIconW(action, &data) };
    }

    fn area(&self) -> Option<Area> {
        let identifier = NOTIFYICONIDENTIFIER {
            cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: self.window,
            uID: ICON,
            ..Default::default()
        };
        let mut rect = Default::default();
        // SAFETY: both pointers are to local values that outlive the call.
        let result = unsafe { Shell_NotifyIconGetRect(&identifier, &mut rect) };
        (result == 0).then_some(Area {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        })
    }

    fn show_menu(&self, x: i32, y: i32) {
        // SAFETY: the menu is made, used and destroyed here. Without the
        // foreground window a click elsewhere would not close it.
        let command = unsafe {
            let menu = CreatePopupMenu();
            AppendMenuW(menu, MF_STRING, QUIT, w!("Quit Token Lens"));
            SetForegroundWindow(self.window);
            let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
            let command = TrackPopupMenuEx(menu, flags, x, y, self.window, null());
            DestroyMenu(menu);
            command
        };
        if command as usize == QUIT {
            (self.on_quit)();
        } else {
            self.notify(NIM_SETFOCUS, 0);
        }
    }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // A copy, so that a menu can stay open while other messages arrive.
    let state = STATE.with_borrow(Clone::clone);
    if let Some(state) = state {
        if message == EVENT {
            match (lparam & 0xFFFF) as u32 {
                NIN_SELECT | SELECT_BY_KEY => (state.on_select)(state.area()),
                WM_CONTEXTMENU => {
                    let coordinate = |shift: u32| i32::from((wparam >> shift) as u16 as i16);
                    state.show_menu(coordinate(0), coordinate(16));
                }
                _ => {}
            }
            return 0;
        }
        // Explorer restarted and forgot every icon.
        if message == state.taskbar_created {
            state.add();
        }
    }
    // SAFETY: passes on exactly what Windows gave this procedure.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
