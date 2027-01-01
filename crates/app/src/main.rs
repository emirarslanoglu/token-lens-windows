#![windows_subsystem = "windows"]

mod flyout;
mod native;
mod placement;
mod tray;

use std::rc::Rc;

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    // A second start opens the copy that already runs.
    let Some(_only) = native::claim_single_instance() else {
        tray::select_running_copy();
        return Ok(());
    };

    let flyout = Rc::new(flyout::FlyoutWindow::new()?);
    let tray = tray::Tray::new(
        "Token Lens",
        Box::new({
            let flyout = Rc::clone(&flyout);
            move |icon| flyout.toggle(icon)
        }),
        Box::new(|| {
            let _ = slint::quit_event_loop();
        }),
    )
    .map_err(|error| slint::PlatformError::Other(error.to_string()))?;

    // The app lives in the tray, with or without a window.
    let result = slint::run_event_loop_until_quit();
    drop(tray);
    result
}
