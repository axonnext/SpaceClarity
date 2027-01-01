//! Have File Explorer read its settings again.
use std::{
    io,
    ptr::null,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, FILETIME},
    System::{
        RestartManager::{
            CCH_RM_SESSION_KEY, RM_UNIQUE_PROCESS, RmEndSession, RmForceShutdown,
            RmRegisterResources, RmRestart, RmShutdown, RmStartSession,
        },
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
    UI::{
        Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify},
        WindowsAndMessaging::GetShellWindow,
    },
};

/// Tell File Explorer that what belongs to types of files has changed.
pub(crate) fn refresh() {
    // SAFETY: this event comes without any items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) }
}

fn check(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

/// The program of the desktop and of each folder window, in the way in which
/// the Restart Manager wants to know them.
fn processes() -> io::Result<Vec<RM_UNIQUE_PROCESS>> {
    let running = super::running()?;
    let explorers = running
        .iter()
        .filter(|program| program.name.eq_ignore_ascii_case("explorer.exe"));
    let known = explorers.filter_map(|program| {
        // SAFETY: the handle is closed again, and the times outlive the call.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, program.id);
            if process.is_null() {
                return None; // It belongs to somebody else.
            }
            let process = super::Handle(process);
            let mut times = [FILETIME::default(); 4];
            let [created, ended, kernel, user] = &mut times;
            (GetProcessTimes(process.0, created, ended, kernel, user) != 0).then_some(
                RM_UNIQUE_PROCESS {
                    dwProcessId: program.id,
                    ProcessStartTime: *created,
                },
            )
        }
    });
    Ok(known.collect())
}

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the session was started here.
        unsafe {
            RmEndSession(self.0);
        }
    }
}

fn shell_is_there(patience: Duration) -> bool {
    let end = Instant::now() + patience;
    loop {
        // SAFETY: has no conditions.
        if !unsafe { GetShellWindow() }.is_null() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Close File Explorer and open it again. That closes every folder window,
/// and the taskbar is away for a moment. Only for a window without
/// administrator rights, which File Explorer would otherwise get as well.
pub(crate) fn restart() -> io::Result<()> {
    if super::elevation()? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let processes = processes()?;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    let mut number = 0;
    // SAFETY: the key has room for what is written, and the list outlives the call.
    unsafe {
        check(RmStartSession(&mut number, 0, key.as_mut_ptr()))?;
        let session = Session(number);
        check(RmRegisterResources(
            session.0,
            0,
            null(),
            processes.len() as u32,
            processes.as_ptr(),
            0,
            null(),
        ))?;
        // Windows asks to call the second one also after a failure.
        let closed = check(RmShutdown(session.0, RmForceShutdown as u32, None));
        let opened = check(RmRestart(session.0, 0, None));
        if closed.is_err() && shell_is_there(Duration::ZERO) {
            return closed.and(opened);
        }
    }
    // Never leave anyone without a taskbar.
    if !shell_is_there(Duration::from_secs(4)) {
        let explorer = super::win_dir(false)?.join("explorer.exe");
        std::process::Command::new(explorer).spawn()?;
    }
    if shell_is_there(Duration::from_secs(8)) {
        Ok(())
    } else {
        Err(io::ErrorKind::TimedOut.into())
    }
}
