//! Opens the window where all of it can be seen. Windows and Slint both give a
//! window the size that it asks for. On a screen of 1920 × 1080 pixels at 150%,
//! its lower part with the buttons would be below the taskbar.

/// A rectangle on the desktop, in pixels.
#[cfg(any(windows, test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[cfg(any(windows, test))]
impl Area {
    /// This rectangle, no larger than `space` and moved no further than it
    /// takes to be inside.
    fn within(self, space: Self) -> Self {
        let width = self.width.min(space.width);
        let height = self.height.min(space.height);
        Self {
            x: self.x.clamp(space.x, space.x + space.width - width),
            y: self.y.clamp(space.y, space.y + space.height - height),
            width,
            height,
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::Area;
    use crate::MainWindow::bindings::MainWindow;
    use slint::{ComponentHandle, LogicalSize, PhysicalPosition, PhysicalSize, PlatformError};
    use std::{
        cell::Cell,
        mem::size_of,
        ptr::{null, null_mut},
        time::Duration,
    };
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
            MonitorFromWindow,
        },
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    };

    impl From<RECT> for Area {
        fn from(r: RECT) -> Self {
            Self {
                x: r.left,
                y: r.top,
                width: r.right - r.left,
                height: r.bottom - r.top,
            }
        }
    }

    /// What Windows has in store for the next window of this program.
    struct Spot {
        /// Where it would be, with a size that Windows chose.
        window: Area,
        /// What the taskbar leaves of that screen.
        free: Area,
        /// What the title bar and the borders add to the size of a window.
        frame: (i32, i32),
        /// How many pixels there are to one of Slint's.
        scale: f32,
    }

    /// Windows picks the screen when it creates a window, for example the one
    /// with the shortcut that was used. A window that is never shown tells.
    fn spot() -> Option<Spot> {
        // SAFETY: the window belongs to this function, which destroys it. The
        // structures are its own and have the sizes that Windows expects.
        unsafe {
            let probe = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                null(),
                WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                0,
                CW_USEDEFAULT,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            if probe.is_null() {
                return None;
            }
            let (mut window, mut inner) = (RECT::default(), RECT::default());
            let mut screen = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let known = GetWindowRect(probe, &mut window) != 0
                && GetClientRect(probe, &mut inner) != 0
                && GetMonitorInfoW(
                    MonitorFromWindow(probe, MONITOR_DEFAULTTONEAREST),
                    &mut screen,
                ) != 0;
            let dpi = GetDpiForWindow(probe);
            DestroyWindow(probe);
            if !known || dpi == 0 {
                return None;
            }
            let window = Area::from(window);
            Some(Spot {
                window,
                free: screen.rcWork.into(),
                frame: (window.width - inner.right, window.height - inner.bottom),
                scale: dpi as f32 / 96.0,
            })
        }
    }

    /// Put the window where Windows would, but all of it on the screen.
    fn place(window: &slint::Window, size: LogicalSize) {
        let Some(spot) = spot() else { return };
        let pixels = |length: f32| (length * spot.scale).ceil() as i32;
        let area = Area {
            width: pixels(size.width) + spot.frame.0,
            height: pixels(size.height) + spot.frame.1,
            ..spot.window
        }
        .within(spot.free);
        window.set_position(PhysicalPosition::new(area.x, area.y));
        window.set_size(PhysicalSize::new(
            (area.width - spot.frame.0).max(1) as u32,
            (area.height - spot.frame.1).max(1) as u32,
        ));
    }

    /// What the taskbar leaves of the screen that the window is on, or of the
    /// nearest one.
    fn screen(window: &slint::Window) -> Option<Area> {
        let (place, size) = (window.position(), window.size());
        let area = RECT {
            left: place.x,
            top: place.y,
            right: place.x.saturating_add_unsigned(size.width),
            bottom: place.y.saturating_add_unsigned(size.height),
        };
        let mut screen = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: both structures live until these return.
        let known = unsafe {
            GetMonitorInfoW(
                MonitorFromRect(&area, MONITOR_DEFAULTTONEAREST),
                &mut screen,
            ) != 0
        };
        known.then(|| screen.rcWork.into())
    }

    thread_local! {
        static SHOWN: Cell<bool> = const { Cell::new(false) };
        /// The screen of the window when it was closed to the notification area.
        static LEFT: Cell<Option<Area>> = const { Cell::new(None) };
    }

    pub(crate) fn show(window: &MainWindow) -> Result<(), PlatformError> {
        let inner = window.window();
        let usual = LogicalSize::new(window.get_usual_width(), window.get_usual_height());
        if !SHOWN.replace(true) {
            place(inner, usual);
        }
        window.show()?;
        // Since then, the screen may have been disconnected or changed.
        let before = LEFT.take();
        if before.is_some() && before != screen(inner) {
            let maximized = inner.is_maximized();
            let size = if maximized {
                inner.set_maximized(false);
                usual
            } else {
                inner.size().to_logical(inner.scale_factor())
            };
            place(inner, size);
            // If the scale isn't the same there, the window gets a new size
            // once it has moved. The last word has to come after that.
            let window = window.as_weak();
            slint::Timer::single_shot(Duration::ZERO, move || {
                if let Some(window) = window.upgrade() {
                    place(window.window(), size);
                    if maximized {
                        window.window().set_maximized(true);
                    }
                }
            });
        }
        Ok(())
    }

    pub(crate) fn hide(window: &MainWindow) -> Result<(), PlatformError> {
        LEFT.set(screen(window.window()));
        window.hide()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn windows_tells_where_the_next_window_goes() {
            let Some(spot) = spot() else {
                println!("This session has no screen.");
                return;
            };
            assert!(spot.free.width > 0 && spot.free.height > 0);
            assert!((0.5..=10.0).contains(&spot.scale), "{}", spot.scale);
            // The title bar is higher than a border.
            assert!(spot.frame.0 >= 0 && spot.frame.1 > spot.frame.0);
            assert!(spot.frame.1 < 200);
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use crate::MainWindow::bindings::MainWindow;
    use slint::{ComponentHandle, PlatformError};

    pub(crate) fn show(window: &MainWindow) -> Result<(), PlatformError> {
        window.show()
    }

    pub(crate) fn hide(window: &MainWindow) -> Result<(), PlatformError> {
        window.hide()
    }
}

/// Close the window to the notification area, and show it for the first time
/// or again.
pub(crate) use imp::{hide, show};

#[cfg(test)]
mod tests {
    use super::Area;

    fn area(x: i32, y: i32, width: i32, height: i32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_window_opens_inside_what_the_taskbar_leaves_of_its_screen() {
        // 1920 × 1080 at 150%. A window of 1120 × 760 needs 1190 pixels.
        let laptop = area(0, 0, 1920, 1008);
        let wanted = area(78, 78, 1704, 1190);
        assert_eq!(wanted.within(laptop), area(78, 0, 1704, 1008));
        // At 125%, only the place is a little too low.
        assert_eq!(
            area(156, 156, 1420, 990).within(laptop),
            area(156, 18, 1420, 990)
        );
        // Nothing changes on a larger screen.
        let television = area(1920, 0, 3840, 2088);
        let there = area(2100, 180, 2256, 1598);
        assert_eq!(there.within(television), there);
        // Screens can be to the left of the main one, and taskbars at the top.
        let left = area(-1366, 40, 1366, 728);
        assert_eq!(
            area(-200, 300, 1136, 799).within(left),
            area(-1136, 40, 1136, 728)
        );
    }
}
