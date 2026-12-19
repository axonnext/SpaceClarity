use std::{
    env,
    ffi::{OsStr, OsString},
    io,
    mem::{size_of, zeroed},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives},
    System::{
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::{GetSystemDirectoryW, GetSystemWindowsDirectoryW, GetTickCount},
        Threading::{
            GetCurrentProcess, GetExitCodeProcess, INFINITE, OpenProcessToken, WaitForSingleObject,
        },
    },
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        Shell::{
            SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
            SHQUERYRBINFO, SHQueryRecycleBinW, ShellExecuteExW,
        },
        WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL},
    },
};

pub(super) fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain(Some(0)).collect()
}

fn checked_wide(value: &OsStr) -> io::Result<Vec<u16>> {
    let buf = wide(value);
    if buf[..buf.len() - 1].contains(&0) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "NUL in path"));
    }
    Ok(buf)
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn win_dir(system32: bool) -> io::Result<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let len = unsafe {
        if system32 {
            GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32)
        } else {
            GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32)
        }
    };
    if len == 0 || len as usize >= buf.len() {
        return Err(io::Error::last_os_error());
    }
    Ok(PathBuf::from(OsString::from_wide(&buf[..len as usize])))
}

pub fn system_drive() -> PathBuf {
    win_dir(false)
        .ok()
        .and_then(|dir| dir.ancestors().last().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from(r"C:\"))
}

// Enumerate mapped drives for the map chooser, but ask only local volumes for capacity
// when opening the home screen. A disconnected network share can block a capacity query.
pub fn local_capacity_drive(root: &Path) -> bool {
    matches!(unsafe { GetDriveTypeW(wide(root).as_ptr()) }, 2 | 3 | 6)
}

pub fn drives() -> Vec<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|bit| mask & (1 << bit) != 0)
        .map(|bit| PathBuf::from(format!("{}:\\", char::from(b'A' + bit))))
        .collect()
}

pub fn disk_space(path: &Path) -> io::Result<(u64, u64)> {
    let (mut free, mut total) = (0, 0);
    let path = checked_wide(path.as_os_str())?;
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, null_mut()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((free, total))
}

fn bin_result(hr: i32) -> io::Result<()> {
    // SHQueryRecycleBinW specifies S_OK. Even S_FALSE is not confirmation.
    if hr != 0 {
        Err(io::Error::other(format!(
            "Windows Shell returned HRESULT 0x{:08X}",
            hr as u32
        )))
    } else {
        Ok(())
    }
}

/// A null drive root selects the all-drive scope of the virtual Recycle Bin.
/// Return (bytes, items). Never turn negative or missing data into a verified zero.
pub fn recycle_bin_totals() -> io::Result<(u64, u64)> {
    let mut info = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        i64Size: -1,
        i64NumItems: -1,
    };
    bin_result(unsafe { SHQueryRecycleBinW(null(), &mut info) })?;
    if info.i64Size < 0 || info.i64NumItems < 0 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok((info.i64Size as u64, info.i64NumItems as u64))
}

mod bin_view;
pub(crate) mod cloaking;
mod desktop;
mod installer;
mod recycle;
mod updates;
pub use bin_view::{bin_items, delete_bin_items};
pub use installer::Installer;
pub(crate) use recycle::capture_recycle_owner;
#[cfg(not(test))]
pub(crate) use recycle::recycle_owner;
pub use recycle::{recycle_file_checked, recycle_folder_checked};
pub use updates::update_state;

/// Return a normal drive-letter path suitable for the shell, preserving UTF-16.
/// Reject namespace aliases and traversal components, even if supplied in a report.
pub(super) fn ordinary_local_path(path: &Path) -> io::Result<PathBuf> {
    if !crate::Core::engine::fs_guard::regular_absolute(path) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a local, non-device path",
        ));
    }
    let mut components = path.components();
    let letter = match components.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
            _ => 0,
        },
        _ => 0,
    };
    if !letter.is_ascii_alphabetic() || components.next() != Some(Component::RootDir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a local absolute path",
        ));
    }
    let mut result = PathBuf::from(format!("{}:\\", char::from(letter)));
    // DRIVE_REMOVABLE (2), DRIVE_FIXED (3) and DRIVE_RAMDISK (6).
    if !matches!(unsafe { GetDriveTypeW(wide(&result).as_ptr()) }, 2 | 3 | 6) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected a local disk",
        ));
    }
    for component in components {
        let Component::Normal(name) = component else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unexpected path component",
            ));
        };
        if name.encode_wide().any(|c| c == u16::from(b'"')) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Quote in shell path",
            ));
        }
        result.push(name);
    }
    Ok(result)
}

fn shell(verb: &str, target: &OsStr, args: Option<&OsStr>, wait: bool) -> io::Result<()> {
    let operation = wide(verb);
    let file = checked_wide(target)?;
    let params = args.map(checked_wide).transpose()?;
    let mut info: SHELLEXECUTEINFOW = unsafe { zeroed() };
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.lpVerb = operation.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = params.as_ref().map_or(null(), |p| p.as_ptr());
    info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.nShow = SW_SHOWNORMAL;
    if wait {
        info.fMask |= SEE_MASK_NOCLOSEPROCESS;
        info.nShow = SW_HIDE;
    }
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if !wait {
        return Ok(());
    }
    if info.hProcess.is_null() {
        return Err(io::Error::other("Windows returned no process handle"));
    }
    let process = Handle(info.hProcess);
    let mut code = 0;
    if unsafe { WaitForSingleObject(process.0, INFINITE) } != WAIT_OBJECT_0
        || unsafe { GetExitCodeProcess(process.0, &mut code) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if code != 0 {
        return Err(io::Error::other(format!(
            "Windows command exited with code {code}"
        )));
    }
    Ok(())
}

fn open_with_shell(target: &OsStr) -> io::Result<()> {
    let encoded = checked_wide(target)?;
    if encoded.contains(&u16::from(b'"')) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Quote in shell target",
        ));
    }
    if elevation()? {
        desktop::open(&encoded[..encoded.len() - 1])
    } else {
        shell("open", target, None, false)
    }
}

pub fn steam_uninstall(app_id: u32) -> io::Result<()> {
    if app_id == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Missing Steam app ID",
        ));
    }
    open_with_shell(OsStr::new(&format!("steam://uninstall/{app_id}")))
}

pub fn open_licence() -> io::Result<()> {
    let licence = std::env::current_exe()?.with_file_name("GPLv3.html");
    open_with_shell(licence.as_os_str())
}

pub fn open_help() -> io::Result<()> {
    let guide = std::env::current_exe()?.with_file_name("SpaceClarity-Help.html");
    open_with_shell(guide.as_os_str())
}

pub fn windows_storage() -> io::Result<()> {
    open_with_shell(OsStr::new("ms-settings:storagesense"))
}

pub fn open_folder(path: &Path) -> io::Result<()> {
    with_local_folder(path, open_with_shell)
}

fn with_local_folder(
    path: &Path,
    handoff: impl FnOnce(&OsStr) -> io::Result<()>,
) -> io::Result<()> {
    let local = ordinary_local_path(path)?;
    // Hold the target and all ancestors until the shell has accepted the request.
    let _guards = crate::Core::engine::fs_guard::pin_directories(&local)?;
    handoff(local.as_os_str())
}

pub fn set_hibernation(enable: bool) -> io::Result<()> {
    elevation()?;
    let tool = win_dir(true)?.join("powercfg.exe");
    let args = if enable {
        "/hibernate on"
    } else {
        "/hibernate off"
    };
    shell("runas", tool.as_os_str(), Some(OsStr::new(args)), true)
}

/// A token query can fail. Discovery must receive a verified privilege level.
pub fn elevation() -> io::Result<bool> {
    super::checked_elevation(|| process_elevated(unsafe { GetCurrentProcess() }))
        .map_err(|e| io::Error::new(e.kind(), format!("Windows could not verify whether SpaceClarity is running as an administrator. Try again. {e}")))
}

fn process_elevated(process: HANDLE) -> io::Result<bool> {
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token = Handle(token);
        let mut info: TOKEN_ELEVATION = zeroed();
        let mut returned = 0;
        if GetTokenInformation(
            token.0,
            TokenElevation,
            (&mut info as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        if returned as usize != size_of::<TOKEN_ELEVATION>() {
            return Err(io::Error::other(
                "Windows returned incomplete elevation information",
            ));
        }
        Ok(info.TokenIsElevated != 0)
    }
}

/// A process with an unknown token must not claim to be a standard session.
pub fn standard_session_blocked() -> bool {
    !matches!(elevation(), Ok(false))
}

/// For a test that needs a standard, non-elevated session. In any other
/// session it can't establish its result, so it says so in words that CI
/// looks for, and CI runs it again as a standard user. Returns whether the
/// test must stop here.
#[cfg(test)]
pub fn inconclusive_without_standard_session() -> bool {
    let blocked = standard_session_blocked();
    if blocked {
        println!("INCONCLUSIVE: this test needs a standard, non-elevated session.");
    }
    blocked
}

/// An interactive launch can retry without restarting the process. No mutex,
/// live catalogue or user settings is opened until Windows verifies the role.
pub fn startup_elevation(
    mut retry: impl FnMut(&io::Error) -> Option<bool>,
) -> io::Result<Option<bool>> {
    loop {
        match elevation() {
            Ok(role) => return Ok(Some(role)),
            Err(error) => match retry(&error) {
                Some(true) => continue,
                Some(false) => return Ok(None),
                None => return Err(error),
            },
        }
    }
}

pub fn restart_as_admin() -> io::Result<()> {
    elevation()?;
    shell("runas", env::current_exe()?.as_os_str(), None, false)
}

pub fn idle_seconds() -> u64 {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return 0;
    }
    u64::from(unsafe { GetTickCount() }.wrapping_sub(info.dwTime)) / 1000
}

pub fn on_ac_power() -> bool {
    let mut status: SYSTEM_POWER_STATUS = unsafe { zeroed() };
    unsafe { GetSystemPowerStatus(&mut status) != 0 && status.ACLineStatus == 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_drive_reports_capacity_and_accepts_only_local_shell_paths() {
        let root = system_drive();
        assert!(drives().contains(&root));
        let (free, total) = disk_space(&root).unwrap();
        assert!(total > 0 && free <= total);
        assert_eq!(ordinary_local_path(&root).unwrap(), root);
        assert!(ordinary_local_path(&root.join("folder").join("..").join("other")).is_err());
        assert!(ordinary_local_path(&root.join("file:stream")).is_err());
        assert!(ordinary_local_path(Path::new(r"\\network\share\dir")).is_err());
        assert!(ordinary_local_path(Path::new(r"\\.\PhysicalDrive0")).is_err());
        assert!(ordinary_local_path(Path::new("relative")).is_err());
        for component in ["CON .txt", "LPT0.log", "com¹ .log", "NUL", "a\"b"] {
            assert!(
                ordinary_local_path(&root.join(component)).is_err(),
                "{component}"
            );
        }
    }

    #[test]
    fn shell_handoff_keeps_volume_roots_literal_and_pins_directories() {
        use std::fs;
        let root = system_drive();
        with_local_folder(&root, |target| {
            assert_eq!(target, root.as_os_str());
            assert!(target.encode_wide().all(|c| c != u16::from(b'"')));
            Ok(())
        })
        .unwrap();
        let parent = env::temp_dir().join(format!("spaceclarity-shell-{}", std::process::id()));
        fs::create_dir(&parent).unwrap();
        let child = parent.join("folder with spaces");
        fs::create_dir(&child).unwrap();
        let moved = parent.with_extension("moved");
        with_local_folder(&child, |target| {
            assert_eq!(Path::new(target), child);
            assert!(fs::rename(&child, parent.join("renamed")).is_err());
            assert!(fs::rename(&parent, &moved).is_err());
            Ok(())
        })
        .unwrap();
        fs::rename(&parent, &moved).unwrap();
        assert!(with_local_folder(&child, |_| panic!("stale folder handed off")).is_err());
        fs::remove_dir(moved.join("folder with spaces")).unwrap();
        fs::remove_dir(moved).unwrap();
    }
}
