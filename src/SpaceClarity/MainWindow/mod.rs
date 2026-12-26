//! The native desktop shell owns the generated window, event loop, tray and prompts.
pub(crate) mod background;
#[cfg(windows)]
pub(crate) mod instance;
pub(crate) mod placement;
pub(crate) mod prompts;
pub(crate) mod tray;

pub(crate) mod bindings {
    slint::include_modules!();
}

use slint::{ComponentHandle, Timer, TimerMode};
use std::time::Duration;

pub(crate) fn run_event_loop(
    window: &bindings::MainWindow,
    hidden: bool,
    mut update: impl FnMut(&bindings::MainWindow) + 'static,
) -> Result<(), String> {
    if !hidden {
        placement::show(window).map_err(|e| e.to_string())?;
    }
    let timer = Timer::default();
    let weak = window.as_weak();
    timer.start(TimerMode::Repeated, Duration::from_millis(80), move || {
        if let Some(window) = weak.upgrade() {
            update(&window);
        }
    });
    slint::run_event_loop_until_quit().map_err(|e| e.to_string())
}

#[cfg(windows)]
pub(crate) fn show_error(err: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let message: Vec<_> = err.encode_utf16().chain([0]).collect();
    let title: Vec<_> = "SpaceClarity".encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
