use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::{ComponentHandle, PhysicalPosition, Timer, Weak};
use windows_sys::Win32::Foundation::HWND;

use crate::native;
use crate::placement::{Area, beside_icon};

const SIZE: (f32, f32) = (360.0, 420.0); // as in ui/flyout.slint
const MARGIN: f32 = 12.0;
const SAME_CLICK: Duration = Duration::from_millis(250);

/// The window above the tray. It hides when a person clicks elsewhere.
pub struct FlyoutWindow {
    window: crate::Flyout,
    left_at: Rc<Cell<Option<Instant>>>,
}

impl FlyoutWindow {
    pub fn new() -> Result<Self, slint::PlatformError> {
        let window = crate::Flyout::new()?;
        let left_at = Rc::new(Cell::new(None));

        window.on_dismissed(hide(window.as_weak()));
        native::on_lost_focus({
            let hide = hide(window.as_weak());
            let left_at = Rc::clone(&left_at);
            move || {
                left_at.set(Some(Instant::now()));
                hide();
            }
        });
        Ok(Self { window, left_at })
    }

    pub fn toggle(&self, icon: Option<Area>) {
        let just_left = self
            .left_at
            .take()
            .is_some_and(|at| at.elapsed() < SAME_CLICK);
        if self.window.window().is_visible() {
            let _ = self.window.hide();
            return;
        }
        // Pressing the icon already took the focus away and hid the flyout.
        // The same click must not open it again.
        if !just_left {
            self.show(icon);
        }
    }

    fn show(&self, icon: Option<Area>) {
        let (x, y) = icon.map_or((0, 0), |icon| (icon.left, icon.top));
        let (work, scale) = native::monitor_at(x, y);
        let size = ((SIZE.0 * scale) as i32, (SIZE.1 * scale) as i32);
        let position = beside_icon(icon, work, size, (MARGIN * scale) as i32);

        self.window
            .window()
            .set_position(PhysicalPosition::new(position.0, position.1));
        if self.window.show().is_err() {
            return;
        }
        // The native window exists once the event loop has run.
        let weak = self.window.as_weak();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(handle) = weak.upgrade().and_then(|window| native_handle(&window)) {
                native::show_as_flyout(handle, position);
            }
        });
    }
}

fn hide(weak: Weak<crate::Flyout>) -> impl Fn() {
    move || {
        if let Some(window) = weak.upgrade() {
            let _ = window.hide();
        }
    }
}

fn native_handle(window: &crate::Flyout) -> Option<HWND> {
    let handle = window.window().window_handle();
    match handle.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as HWND),
        _ => None,
    }
}
