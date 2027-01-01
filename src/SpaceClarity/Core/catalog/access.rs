//! Use the desktop user's limited access for personal data during a combined
//! scan. Only Windows-managed targets may use the elevated process token.
//! The wrapper never accepts a token, process ID, or account from its caller.
use std::io;

#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Identity {
    sid: Vec<u8>,
    session: u32,
    logon: (i32, u32),
    elevated: bool,
}

#[cfg(any(windows, test))]
fn same_desktop(full: &Identity, linked: &Identity, desktop: &Identity) -> bool {
    full.elevated
        && !linked.elevated
        && !full.sid.is_empty()
        && full.sid == linked.sid
        && full.session == linked.session
        && linked == desktop
}

/// The access a thread works with, for the threads that help it. Windows
/// gives a new thread the program's own access, never its creator's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ThreadAccess {
    Program,
    /// The desktop account's limited access, inside `with_user_access`.
    User,
    /// Something else that another thread can't take over.
    Other,
}

impl ThreadAccess {
    /// Run with this access on another thread, or not at all.
    pub(crate) fn enter<T>(self, run: impl FnOnce() -> T) -> io::Result<T> {
        match self {
            Self::Program => Ok(run()),
            Self::User => with_user_access(run),
            Self::Other => Err(io::ErrorKind::PermissionDenied.into()),
        }
    }
}

#[cfg(windows)]
pub(crate) use native::{thread_access, user_access_active, with_own_access, with_user_access};

#[cfg(not(windows))]
pub(crate) fn thread_access() -> ThreadAccess {
    ThreadAccess::Program
}

#[cfg(not(windows))]
pub(crate) fn user_access_active() -> bool {
    true
}

#[cfg(not(windows))]
pub(crate) fn with_user_access<T>(run: impl FnOnce() -> T) -> io::Result<T> {
    Ok(run())
}

pub(crate) fn user_access_available() -> bool {
    with_user_access(|| ()).is_ok()
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        cell::RefCell,
        mem::{size_of, size_of_val},
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        ptr::null_mut,
        time::{Duration, Instant},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_NO_TOKEN, HANDLE},
        Security::*,
        System::Threading::{
            GetCurrentProcess, GetCurrentThread, OpenProcess, OpenProcessToken, OpenThreadToken,
            PROCESS_QUERY_LIMITED_INFORMATION, SetThreadToken,
        },
        UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
    };

    struct Desktop {
        // Keeping this handle open prevents PID reuse for the cache lifetime.
        _process: OwnedHandle,
        pid: u32,
        token: OwnedHandle,
        expected: Identity,
        checked: Instant,
    }
    thread_local! {
        static LIMITED: RefCell<Option<Identity>> = const { RefCell::new(None) };
        static DESKTOP: RefCell<Option<Desktop>> = const { RefCell::new(None) };
    }

    fn denied() -> io::Error {
        io::ErrorKind::PermissionDenied.into()
    }

    fn opened(h: HANDLE) -> io::Result<OwnedHandle> {
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: Only real handles returned by successful opens or the
        // TokenLinkedToken query pass here. The pseudo handles are borrowed.
        Ok(unsafe { OwnedHandle::from_raw_handle(h) })
    }

    fn token(process: HANDLE, flags: TOKEN_ACCESS_MASK) -> io::Result<OwnedHandle> {
        let mut raw = null_mut();
        if unsafe { OpenProcessToken(process, flags, &mut raw) } == 0 {
            return Err(io::Error::last_os_error());
        }
        opened(raw)
    }

    fn thread_token() -> io::Result<Option<OwnedHandle>> {
        let mut raw = null_mut();
        if unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut raw) } != 0 {
            return opened(raw).map(Some);
        }
        let e = io::Error::last_os_error();
        if e.raw_os_error() == Some(ERROR_NO_TOKEN as i32) {
            Ok(None)
        } else {
            Err(e)
        }
    }

    // Keep each fixed-size Win32 type next to its matching token information
    // class. Variable-size SID data is handled separately below.
    macro_rules! query {
        ($token:expr, $class:ident, $ty:ty) => {{
            let mut value = <$ty>::default();
            let mut bytes = 0;
            if unsafe {
                GetTokenInformation(
                    $token.as_raw_handle(),
                    $class,
                    (&mut value as *mut $ty).cast(),
                    size_of::<$ty>() as u32,
                    &mut bytes,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if bytes as usize != size_of::<$ty>() {
                return Err(denied());
            }
            value
        }};
    }

    fn identity(handle: &OwnedHandle) -> io::Result<Identity> {
        // A TokenUser result includes a SID after an aligned TOKEN_USER header.
        // Copy the SID before dropping the buffer that owns the returned pointer.
        let mut data = [0usize;
            (size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize).div_ceil(size_of::<usize>())];
        let mut bytes = 0;
        let sid = unsafe {
            if GetTokenInformation(
                handle.as_raw_handle(),
                TokenUser,
                data.as_mut_ptr().cast(),
                size_of_val(&data) as u32,
                &mut bytes,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            if (bytes as usize) < size_of::<TOKEN_USER>() || bytes as usize > size_of_val(&data) {
                return Err(denied());
            }
            let sid = (*data.as_ptr().cast::<TOKEN_USER>()).User.Sid;
            if sid.is_null() || IsValidSid(sid) == 0 {
                return Err(denied());
            }
            let len = GetLengthSid(sid) as usize;
            if len == 0 || len > SECURITY_MAX_SID_SIZE as usize {
                return Err(denied());
            }
            std::slice::from_raw_parts(sid.cast::<u8>(), len).to_vec()
        };
        let id = query!(handle, TokenStatistics, TOKEN_STATISTICS).AuthenticationId;
        Ok(Identity {
            sid,
            session: query!(handle, TokenSessionId, u32),
            logon: (id.HighPart, id.LowPart),
            elevated: query!(handle, TokenElevation, TOKEN_ELEVATION).TokenIsElevated != 0,
        })
    }

    fn desktop_pid() -> io::Result<u32> {
        let mut pid = 0;
        let window = unsafe { GetShellWindow() };
        if window.is_null()
            || unsafe { GetWindowThreadProcessId(window, &mut pid) } == 0
            || pid == 0
        {
            return Err(denied());
        }
        Ok(pid)
    }

    fn limited_desktop(pid: u32) -> io::Result<Desktop> {
        let full = token(unsafe { GetCurrentProcess() }, TOKEN_QUERY)?;
        if query!(full, TokenElevationType, TOKEN_ELEVATION_TYPE) != TokenElevationTypeFull {
            return Err(denied());
        }
        let linked = opened(query!(full, TokenLinkedToken, TOKEN_LINKED_TOKEN).LinkedToken)?;
        let shell = opened(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) })?;
        // A linked token may be identification-only. Impersonate the desktop's
        // primary token only after proving it is the matching limited logon.
        let desktop = token(shell.as_raw_handle(), TOKEN_QUERY | TOKEN_DUPLICATE)?;
        let expected = identity(&linked)?;
        if !same_desktop(&identity(&full)?, &expected, &identity(&desktop)?)
            || query!(desktop, TokenElevationType, TOKEN_ELEVATION_TYPE)
                != TokenElevationTypeLimited
            || desktop_pid()? != pid
        {
            return Err(denied());
        }
        Ok(Desktop {
            _process: shell,
            pid,
            token: desktop,
            expected,
            checked: Instant::now(),
        })
    }

    fn enter_desktop() -> io::Result<Revert> {
        let pid = desktop_pid()?;
        DESKTOP.with(|cache| {
            let mut slot = cache.borrow_mut();
            if !slot.as_ref().is_some_and(|entry| {
                entry.pid == pid && entry.checked.elapsed() < Duration::from_secs(10)
            }) {
                *slot = None;
                *slot = Some(limited_desktop(pid)?);
            }
            let desktop = slot.as_ref().ok_or_else(denied)?;
            let expected = desktop.expected.clone();
            if unsafe { ImpersonateLoggedOnUser(desktop.token.as_raw_handle()) } == 0 {
                let error = io::Error::last_os_error();
                *slot = None;
                return Err(error);
            }
            let guard = Revert;
            LIMITED.with(|scope| *scope.borrow_mut() = Some(expected));
            if !user_access_active() {
                *slot = None;
                return Err(denied());
            }
            Ok(guard)
        })
    }

    struct Revert;
    impl Drop for Revert {
        fn drop(&mut self) {
            // Reversion is required on all exits, including unwinding. Never
            // allow a later Windows operation on a thread with unknown access.
            if unsafe { RevertToSelf() } == 0 {
                std::process::abort();
            }
            LIMITED.with(|scope| *scope.borrow_mut() = None);
        }
    }

    pub(crate) fn user_access_active() -> bool {
        match thread_token() {
            Ok(Some(handle)) => LIMITED.with(|scope| {
                scope.borrow().as_ref().is_some_and(|expected| {
                    identity(&handle).is_ok_and(|actual| &actual == expected)
                })
            }),
            Ok(None) => !crate::Core::platform::standard_session_blocked(),
            Err(_) => false,
        }
    }

    pub(crate) fn thread_access() -> ThreadAccess {
        match thread_token() {
            Ok(None) => ThreadAccess::Program,
            Ok(Some(_)) if user_access_active() => ThreadAccess::User,
            _ => ThreadAccess::Other,
        }
    }

    /// Applies to the calling thread only. A worker must enter its own scope.
    /// Existing impersonation by a caller outside this module is never replaced.
    pub(crate) fn with_user_access<T>(run: impl FnOnce() -> T) -> io::Result<T> {
        if thread_token()?.is_some() {
            return if user_access_active() {
                Ok(run())
            } else {
                Err(denied())
            };
        }
        if !crate::Core::platform::elevation()? {
            return Ok(run());
        }
        let _guard = enter_desktop()?;
        Ok(run())
    }

    /// Takes up the account's access again, also after a panic.
    struct Resume(OwnedHandle);
    impl Drop for Resume {
        fn drop(&mut self) {
            // Never go on with more rights than the caller meant to have.
            if unsafe { SetThreadToken(std::ptr::null(), self.0.as_raw_handle()) } == 0 {
                std::process::abort();
            }
        }
    }

    /// Do one thing with the program's own access in the middle of work with
    /// the account's. Only for what Windows doesn't let the account do by
    /// itself, in a folder that is held in place.
    pub(crate) fn with_own_access<T>(run: impl FnOnce() -> T) -> io::Result<T> {
        let mut raw = null_mut();
        let access = TOKEN_QUERY | TOKEN_IMPERSONATE;
        if unsafe { OpenThreadToken(GetCurrentThread(), access, 1, &mut raw) } == 0 {
            let error = io::Error::last_os_error();
            return if error.raw_os_error() == Some(ERROR_NO_TOKEN as i32) {
                Ok(run())
            } else {
                Err(error)
            };
        }
        let account = opened(raw)?;
        if !user_access_active() {
            return Err(denied());
        }
        let _resume = Resume(account);
        if unsafe { SetThreadToken(std::ptr::null(), null_mut()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(run())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admin_access_requires_the_same_account_session_and_limited_logon() {
        let full = Identity {
            sid: vec![1, 2],
            session: 1,
            logon: (0, 11),
            elevated: true,
        };
        let linked = Identity {
            elevated: false,
            logon: (0, 12),
            ..full.clone()
        };
        assert!(same_desktop(&full, &linked, &linked));
        for other in [
            Identity {
                sid: vec![1, 3],
                ..linked.clone()
            },
            Identity {
                session: 2,
                ..linked.clone()
            },
            Identity {
                logon: (0, 99),
                ..linked.clone()
            },
            Identity {
                elevated: true,
                ..linked.clone()
            },
        ] {
            assert!(!same_desktop(&full, &linked, &other));
        }
        assert!(!same_desktop(&full, &full, &full));
        assert!(!same_desktop(&linked, &linked, &linked));
        let other_account = Identity {
            sid: vec![4],
            ..full
        };
        assert!(!same_desktop(&other_account, &linked, &linked));
    }

    #[test]
    fn user_scope_reverts_after_success_error_and_nested_access() {
        let before = user_access_active();
        if !before && !user_access_available() {
            assert!(with_user_access(|| panic!("no matching desktop")).is_err());
            return;
        }
        with_user_access(|| {
            assert!(user_access_active());
            assert!(with_user_access(user_access_active).unwrap());
        })
        .unwrap();
        assert_eq!(user_access_active(), before);
        let fail: io::Result<()> =
            with_user_access(|| Err(io::ErrorKind::PermissionDenied.into())).unwrap();
        assert!(fail.is_err());
        assert_eq!(user_access_active(), before);
        let unwind = std::panic::catch_unwind(|| {
            let _ = with_user_access(|| panic!("exercise the thread guard"));
        });
        assert!(unwind.is_err());
        assert_eq!(user_access_active(), before);
    }

    #[cfg(windows)]
    #[test]
    fn the_accounts_access_is_taken_up_again_after_a_step_with_the_programs_own() {
        assert_eq!(with_own_access(|| 5).unwrap(), 5);
        if !user_access_available() {
            return;
        }
        with_user_access(|| {
            let outside = with_own_access(thread_access).unwrap();
            assert_eq!(outside, ThreadAccess::Program);
            assert!(user_access_active());
            let unwind = std::panic::catch_unwind(|| {
                let _ = with_own_access(|| panic!("exercise the guard"));
            });
            assert!(unwind.is_err() && user_access_active());
        })
        .unwrap();
    }
}
