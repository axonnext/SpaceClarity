//! Native notification area. The application owns tray events and user decisions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrayEvent {
    Open,
    Scan,
    Pause,
    Quit,
}

pub use imp::Tray;

#[cfg(not(windows))]
mod imp {
    use super::TrayEvent;
    use std::io;

    pub struct Tray;
    impl Tray {
        pub fn new() -> io::Result<Self> {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "This feature requires Windows",
            ))
        }
        pub fn poll(&self) -> Option<TrayEvent> {
            None
        }
        pub fn notify(&self, _: &str, _: &str) -> bool {
            false
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::TrayEvent;

    fn wide(value: impl AsRef<str>) -> Vec<u16> {
        value.as_ref().encode_utf16().chain(Some(0)).collect()
    }
    use std::{
        io,
        mem::{size_of, zeroed},
        ptr::{null, null_mut},
        sync::mpsc::{self, Receiver, Sender},
        thread::{self, JoinHandle},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    };

    const ICON: u32 = WM_APP + 1;
    const KEY_SELECT: u32 = NIN_SELECT + 1;

    pub struct Tray {
        hwnd: usize,
        events: Receiver<TrayEvent>,
        worker: Option<JoinHandle<()>>,
    }

    struct State {
        events: Sender<TrayEvent>,
        taskbar_created: u32,
    }

    impl Tray {
        pub fn new() -> io::Result<Self> {
            let (send, events) = mpsc::channel();
            let (ready, waiting) = mpsc::sync_channel(1);
            let worker = thread::Builder::new()
                .name("SpaceClarity notification area".into())
                .spawn(move || {
                    let state = State {
                        events: send,
                        taskbar_created: unsafe {
                            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())
                        },
                    };
                    if let Err(error) = run_tray(&state, &ready) {
                        let _ = ready.send(Err(error));
                    }
                })?;
            let hwnd = waiting
                .recv()
                .map_err(|_| io::Error::other("Tray thread stopped"))??;
            Ok(Self {
                hwnd,
                events,
                worker: Some(worker),
            })
        }

        pub fn poll(&self) -> Option<TrayEvent> {
            self.events.try_recv().ok()
        }

        /// Returns whether Explorer accepted the notification. Windows can still dismiss it.
        pub fn notify(&self, title: &str, message: &str) -> bool {
            let mut state = 0;
            if unsafe { SHQueryUserNotificationState(&mut state) } < 0
                || state != QUNS_ACCEPTS_NOTIFICATIONS
            {
                return false;
            }
            let mut info = icon_data(self.hwnd as HWND);
            info.uFlags = NIF_INFO | NIF_REALTIME;
            info.szInfoTitle = copy_wide(title);
            info.szInfo = copy_wide(message);
            info.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
            unsafe { Shell_NotifyIconW(NIM_MODIFY, &info) != 0 }
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            unsafe {
                PostMessageW(self.hwnd as HWND, WM_CANCELMODE, 0, 0);
                PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
            }
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }

    fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = 1;
        data
    }

    fn copy_wide<const N: usize>(text: &str) -> [u16; N] {
        let mut buf = [0; N];
        let mut end = 0;
        for character in text.chars().take_while(|c| *c != '\0') {
            let width = character.len_utf16();
            if end + width >= N {
                break;
            }
            character.encode_utf16(&mut buf[end..end + width]);
            end += width;
        }
        buf
    }

    fn add_icon(hwnd: HWND) -> bool {
        let mut data = icon_data(hwnd);
        data.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON | NIF_SHOWTIP;
        data.uCallbackMessage = ICON;
        data.szTip = copy_wide("SpaceClarity");
        unsafe {
            // winresource embeds the multi-resolution application icon as resource 1.
            data.hIcon = LoadImageW(
                GetModuleHandleW(null()),
                1usize as *const u16,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_SHARED,
            );
            if data.hIcon.is_null() {
                data.hIcon = LoadIconW(null_mut(), IDI_APPLICATION);
            }
            if Shell_NotifyIconW(NIM_ADD, &data) == 0 {
                return false;
            }
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            if Shell_NotifyIconW(NIM_SETVERSION, &data) == 0 {
                Shell_NotifyIconW(NIM_DELETE, &data);
                return false;
            }
        }
        true
    }

    fn run_tray(state: &State, ready: &mpsc::SyncSender<io::Result<usize>>) -> io::Result<()> {
        // State outlives the window and all dispatch calls on this dedicated thread.
        let class = wide("SpaceClarity.Tray.Window");
        unsafe {
            let instance = GetModuleHandleW(null());
            let mut wc: WNDCLASSW = zeroed();
            wc.hInstance = instance;
            wc.lpszClassName = class.as_ptr();
            wc.lpfnWndProc = Some(wndproc);
            if RegisterClassW(&wc) == 0 {
                return Err(io::Error::last_os_error());
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                (state as *const State).cast(),
            );
            if hwnd.is_null() {
                let err = io::Error::last_os_error();
                UnregisterClassW(class.as_ptr(), instance);
                return Err(err);
            }
            if !add_icon(hwnd) {
                DestroyWindow(hwnd);
                UnregisterClassW(class.as_ptr(), instance);
                return Err(io::Error::other(
                    "Windows could not create the notification area icon",
                ));
            }
            if ready.send(Ok(hwnd as usize)).is_ok() {
                let mut message: MSG = zeroed();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if IsWindow(hwnd) != 0 {
                DestroyWindow(hwnd);
            }
            UnregisterClassW(class.as_ptr(), instance);
        }
        Ok(())
    }

    fn menu(hwnd: HWND) -> Option<TrayEvent> {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return None;
            }
            for (id, text) in [
                (1, "Open SpaceClarity"),
                (2, "Scan now"),
                (3, "Pause reminders for one day"),
                (4, "Quit"),
            ] {
                if id == 4 {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                }
                AppendMenuW(
                    menu,
                    MF_STRING,
                    id,
                    wide(crate::Core::localise::t(text)).as_ptr(),
                );
            }
            SetForegroundWindow(hwnd);
            let mut point: POINT = zeroed();
            let mut id: NOTIFYICONIDENTIFIER = zeroed();
            id.cbSize = size_of::<NOTIFYICONIDENTIFIER>() as u32;
            id.hWnd = hwnd;
            id.uID = 1;
            let mut anchor: RECT = zeroed();
            if Shell_NotifyIconGetRect(&id, &mut anchor) >= 0 {
                point.x = anchor.left;
                point.y = anchor.top;
            } else {
                GetCursorPos(&mut point);
            }
            let selected = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                hwnd,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(hwnd, WM_NULL, 0, 0);
            match selected {
                1 => Some(TrayEvent::Open),
                2 => Some(TrayEvent::Scan),
                3 => Some(TrayEvent::Pause),
                4 => Some(TrayEvent::Quit),
                _ => None,
            }
        }
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if message == WM_NCCREATE {
                let create = &*(lp as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
            }
            let state = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State).as_ref();
            if let Some(state) = state {
                if state.taskbar_created != 0 && message == state.taskbar_created {
                    add_icon(hwnd);
                    return 0;
                }
                match message {
                    ICON => {
                        // NOTIFYICON_VERSION_4 packs the ID in HIWORD and the event in LOWORD.
                        if (lp as u32 >> 16) != 1 {
                            return 0;
                        }
                        let event = match (lp as u32) & 0xffff {
                            NIN_BALLOONUSERCLICK => Some(TrayEvent::Scan),
                            NIN_SELECT | KEY_SELECT => Some(TrayEvent::Open),
                            WM_CONTEXTMENU => menu(hwnd),
                            _ => None,
                        };
                        if let Some(e) = event {
                            let _ = state.events.send(e);
                        }
                        return 0;
                    }
                    WM_DESTROY => {
                        Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd));
                        PostQuitMessage(0);
                        return 0;
                    }
                    WM_NCDESTROY => {
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    }
                    _ => {}
                }
            }
            DefWindowProcW(hwnd, message, wp, lp)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn tray_text_stays_terminated_and_keeps_surrogate_pairs_whole() {
            assert_eq!(copy_wide::<4>("A🔎B"), [65, 0xd83d, 0xdd0e, 0]);
            assert_eq!(copy_wide::<3>("A🔎B"), [65, 0, 0]);
            assert_eq!(copy_wide::<3>("A\0B"), [65, 0, 0]);
        }
    }
}
