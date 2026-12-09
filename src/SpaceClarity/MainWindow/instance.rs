//! Per-interactive-session instances; Windows isolates different elevation levels.
#[cfg(windows)]
mod imp {
    use std::{
        io,
        ptr::null,
        sync::atomic::{AtomicIsize, Ordering},
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject},
    };
    static ACTIVATE: AtomicIsize = AtomicIsize::new(0);
    pub struct Instance {
        lock: HANDLE,
        signal: HANDLE,
    }
    impl Drop for Instance {
        fn drop(&mut self) {
            ACTIVATE.store(0, Ordering::Release);
            unsafe {
                CloseHandle(self.signal);
                CloseHandle(self.lock);
            }
        }
    }
    pub fn enter(wake: bool) -> io::Result<Option<Instance>> {
        let role = match crate::Core::platform::startup_elevation(|error| {
            if wake {
                super::super::prompts::retry_startup(error)
            } else {
                None
            }
        })? {
            Some(true) => "admin",
            Some(false) => "user",
            None => return Ok(None),
        };
        // A test binary must never signal a user's running desktop session.
        #[cfg(test)]
        let role = format!("test-{}-{role}", std::process::id());
        // A second portable copy must not activate the app in another directory.
        use std::hash::{Hash, Hasher};
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        std::env::current_exe()?.parent().hash(&mut hash);
        let folder = hash.finish();
        let name = |kind: &str| {
            format!("Local\\SpaceClarity-8e36e983-{folder:016x}-{role}-{kind}\0")
                .encode_utf16()
                .collect::<Vec<_>>()
        };
        unsafe {
            let signal = CreateEventW(null(), 0, 0, name("activate").as_ptr());
            if signal.is_null() {
                return Err(io::Error::last_os_error());
            }
            let lock = CreateMutexW(null(), 0, name("instance").as_ptr());
            let code = GetLastError();
            if lock.is_null() {
                CloseHandle(signal);
                return Err(io::Error::from_raw_os_error(code as i32));
            }
            if code == ERROR_ALREADY_EXISTS {
                let result = if wake && SetEvent(signal) == 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(None)
                };
                CloseHandle(lock);
                CloseHandle(signal);
                return result;
            }
            ACTIVATE.store(signal as isize, Ordering::Release);
            Ok(Some(Instance { lock, signal }))
        }
    }
    pub fn activation_requested() -> bool {
        let signal = ACTIVATE.load(Ordering::Acquire) as HANDLE;
        !signal.is_null() && unsafe { WaitForSingleObject(signal, 0) == WAIT_OBJECT_0 }
    }

    #[cfg(test)]
    #[test]
    fn interactive_duplicates_wake_once_and_background_duplicates_stay_quiet() {
        let first = enter(false).unwrap().expect("first instance");
        assert!(!activation_requested());
        assert!(enter(false).unwrap().is_none());
        assert!(!activation_requested());
        assert!(enter(true).unwrap().is_none());
        assert!(activation_requested());
        assert!(!activation_requested(), "the event must auto-reset");
        drop(first);
        assert!(!activation_requested());
        let next = enter(true).unwrap().expect("mutex released at shutdown");
        assert!(!activation_requested());
        drop(next);
    }
}
#[cfg(windows)]
pub use imp::*;
