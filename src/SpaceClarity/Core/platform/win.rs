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
    Foundation::{
        CloseHandle, FILETIME, HANDLE, INVALID_HANDLE_VALUE, WAIT_ABANDONED, WAIT_OBJECT_0,
    },
    Globalization::GetCurrencyFormatEx,
    Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
    Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, SYNCHRONIZE},
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::{GetSystemDirectoryW, GetSystemWindowsDirectoryW, GetTickCount},
        Threading::{
            GetCurrentProcess, GetCurrentThread, GetExitCodeProcess, GetProcessTimes,
            GetSystemTimes, INFINITE, MUTEX_MODIFY_STATE, OpenMutexW, OpenProcessToken,
            ReleaseMutex, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, WaitForSingleObject,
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

/// Whether files on this drive can have more than one name.
pub fn hard_links(letter: char) -> bool {
    use windows_sys::Win32::{
        Storage::FileSystem::GetVolumeInformationW,
        System::SystemServices::FILE_SUPPORTS_HARD_LINKS,
    };
    let root = [letter as u16, b':'.into(), b'\\'.into(), 0];
    let mut flags = 0;
    // SAFETY: the root ends with a zero, and only the flags are asked for.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        )
    };
    ok != 0 && flags & FILE_SUPPORTS_HARD_LINKS != 0
}

/// An amount in the currency of the user's region, as Windows writes it.
pub fn money(amount: f64) -> String {
    let plain = format!("{amount:.2}");
    let value = wide(&plain);
    let mut text = [0u16; 96];
    // SAFETY: the value ends with a zero, and the output has the length given.
    // Without a locale and a format, Windows takes the user's own.
    let length = unsafe {
        GetCurrencyFormatEx(
            null(),
            0,
            value.as_ptr(),
            null(),
            text.as_mut_ptr(),
            text.len() as i32,
        )
    };
    match usize::try_from(length) {
        // The length includes the zero at the end.
        Ok(length) if length > 1 => String::from_utf16_lossy(&text[..length - 1]),
        _ => plain,
    }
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

pub(crate) mod about;
mod bin_view;
pub(crate) mod cloaking;
mod desktop;
pub(crate) mod explorer;
mod installer;
mod recycle;
pub(crate) mod registry;
pub(crate) mod services;
pub(crate) mod tasks;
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

/// A path with its short names written out in full. Windows gives programs
/// TEMP in its short form, such as `C:\Users\ALEXAN~1\AppData\Local\Temp`,
/// when the user name is long or has a space, and some installers register
/// one. Scans compare names and open a folder only by its full name. A path
/// that Windows can't look up keeps its names. Its separators are Windows'
/// own either way.
pub fn long_path(path: &Path) -> PathBuf {
    use windows_sys::Win32::Storage::FileSystem::GetLongPathNameW;
    let path = &super::native(path);
    // Every short name Windows makes has a tilde. Never ask a network share.
    let tilde = |name: &OsStr| name.encode_wide().any(|unit| unit == u16::from(b'~'));
    if !path
        .components()
        .any(|part| matches!(part, Component::Normal(name) if tilde(name)))
        || !crate::Core::catalog::local_volume(path)
    {
        return path.to_owned();
    }
    let Ok(source) = checked_wide(path.as_os_str()) else {
        return path.to_owned();
    };
    let mut buf = vec![0u16; 512];
    loop {
        // SAFETY: a live nul-terminated path and a buffer of the stated size.
        let len = unsafe {
            GetLongPathNameW(source.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
        } as usize;
        if len == 0 || buf.len() > 32_768 {
            return path.to_owned();
        }
        if len < buf.len() {
            return PathBuf::from(OsString::from_wide(&buf[..len]));
        }
        // Too small: the length then includes the terminator.
        buf.resize(len.max(buf.len() + 1), 0);
    }
}

/// The short form of an existing path. None on a volume set not to keep
/// short names, where no test can use one.
#[cfg(test)]
pub(crate) fn short_path(path: &Path) -> Option<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let source = checked_wide(path.as_os_str()).unwrap();
    let mut buf = vec![0u16; 32_768];
    // SAFETY: a live nul-terminated path and a buffer of the stated size.
    let len = unsafe { GetShortPathNameW(source.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    assert!(len != 0 && (len as usize) < buf.len());
    let short = OsString::from_wide(&buf[..len as usize]);
    short
        .encode_wide()
        .any(|unit| unit == u16::from(b'~'))
        .then(|| short.into())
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
    start_with_shell(target, "")
}

/// Open something as the signed-in user, also from an administrator window.
fn start_with_shell(target: &OsStr, args: &str) -> io::Result<()> {
    let encoded = checked_wide(target)?;
    if encoded.contains(&u16::from(b'"')) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Quote in shell target",
        ));
    }
    let args = OsStr::new(args);
    if elevation()? {
        let args = checked_wide(args)?;
        desktop::open(&encoded[..encoded.len() - 1], &args[..args.len() - 1])
    } else {
        // Windows may need COM for this, and not every worker has it.
        desktop::with_com(|| shell("open", target, (!args.is_empty()).then_some(args), false))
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

/// Start an app's own uninstaller the way Windows Settings does. It asks for
/// administrator rights itself if it needs them, so it never gets those of
/// an administrator window.
pub(crate) fn start_uninstaller(program: &Path, args: &str) -> io::Result<()> {
    start_with_shell(ordinary_local_path(program)?.as_os_str(), args)
}

/// The list of apps in Windows Settings, or its page for an app from the
/// Microsoft Store.
pub(crate) fn installed_apps(family: Option<&str>) -> io::Result<()> {
    let page = family.map(|name| format!("ms-settings:appsfeatures-app?{name}"));
    let list = "ms-settings:appsfeatures";
    open_with_shell(OsStr::new(page.as_deref().unwrap_or(list)))
}

/// Every program that runs now.
pub(crate) fn running() -> io::Result<Vec<super::Running>> {
    // SAFETY: the snapshot is owned here, and each entry has its size set.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let snapshot = Handle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    while more != 0 {
        let name = entry.szExeFile.split(|&unit| unit == 0).next();
        found.push(super::Running {
            id: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            name: String::from_utf16_lossy(name.unwrap_or_default()),
        });
        more = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    Ok(found)
}

/// Whether Windows Installer is at work. It does one app at a time, and turns
/// away an uninstaller that comes in between.
pub(crate) fn installer_at_work() -> bool {
    let name = wide(r"Global\_MSIExecute");
    // SAFETY: a name that ends with a NUL, and a handle that is closed here.
    let lock = unsafe { OpenMutexW(SYNCHRONIZE | MUTEX_MODIFY_STATE, 0, name.as_ptr()) };
    if lock.is_null() {
        return false;
    }
    let lock = Handle(lock);
    match unsafe { WaitForSingleObject(lock.0, 0) } {
        WAIT_OBJECT_0 | WAIT_ABANDONED => {
            unsafe { ReleaseMutex(lock.0) };
            false
        }
        _ => true,
    }
}

/// Whether the person said no when Windows asked for an administrator.
pub(crate) fn declined(error: &io::Error) -> bool {
    error.raw_os_error() == Some(windows_sys::Win32::Foundation::ERROR_CANCELLED as i32)
}

pub(crate) fn system_folder() -> io::Result<PathBuf> {
    win_dir(true)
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

/// Make a symbolic link to a file. Windows leaves that to administrators,
/// unless Developer Mode is on. An administrator's window works with the
/// account's own access, so only this one step uses the window's.
pub(crate) fn symbolic_link(target: &Path, link: &Path) -> io::Result<()> {
    let make = || std::os::windows::fs::symlink_file(target, link);
    match make() {
        Err(error) if super::links_refused(&error) => crate::Core::catalog::with_own_access(make)?,
        result => result,
    }
}

/// Whether Windows lets this copy of SpaceClarity make symbolic links.
pub(crate) fn symbolic_links() -> bool {
    if elevation().unwrap_or(false) {
        return true;
    }
    // Only an attempt can tell. The link leads nowhere and is gone at once.
    let link = env::temp_dir().join(format!("~SpaceClarity-{:x}.link", std::process::id()));
    let _ = std::fs::remove_file(&link);
    let made = std::os::windows::fs::symlink_file("SpaceClarity", &link);
    let _ = std::fs::remove_file(&link);
    !made.is_err_and(|error| super::links_refused(&error))
}

/// `startup_items` opens the page with what starts with Windows.
pub fn restart_as_admin(startup_items: bool) -> io::Result<()> {
    elevation()?;
    let args = startup_items.then_some(OsStr::new(crate::STARTUP_ITEMS));
    shell("runas", env::current_exe()?.as_os_str(), args, false)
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

/// A computer that can't say how it is powered has no battery to save.
pub fn power() -> super::Power {
    let mut status: SYSTEM_POWER_STATUS = unsafe { zeroed() };
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        super::Power::Mains
    } else if status.SystemStatusFlag == 1 {
        super::Power::Saver
    } else if status.ACLineStatus == 0 {
        super::Power::Battery
    } else {
        super::Power::Mains
    }
}

pub fn processor_time() -> Option<super::ProcessorTime> {
    let mut times = [FILETIME::default(); 7];
    let [idle, kernel, user, created, ended, own_kernel, own_user] = &mut times;
    // SAFETY: every output is a separate, writable FILETIME, and the pseudo
    // handle always refers to this program.
    let read = unsafe {
        GetSystemTimes(idle, kernel, user) != 0
            && GetProcessTimes(GetCurrentProcess(), created, ended, own_kernel, own_user) != 0
    };
    let [idle, kernel, user, _, _, own_kernel, own_user] =
        times.map(|time| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime));
    read.then_some(super::ProcessorTime {
        // Windows counts idle time as kernel time.
        total: kernel + user,
        idle,
        own: own_kernel + own_user,
    })
}

/// Give this thread the processor and the drive only when nothing else needs
/// them. It lasts until the thread ends.
pub fn work_in_background() {
    // SAFETY: the pseudo handle always refers to the calling thread.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

/// Whether the path's drive has to move its heads between two places, as a
/// hard disk does. `None` for a drive that isn't built in, or that doesn't say.
pub fn seek_penalty(path: &Path) -> Option<bool> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE},
        System::{
            IO::DeviceIoControl,
            Ioctl::{
                DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY,
                PropertyStandardQuery, STORAGE_PROPERTY_QUERY, StorageDeviceSeekPenaltyProperty,
            },
        },
    };
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    let letter = char::from(letter);
    // DRIVE_FIXED. Never wake a card reader or ask a network share.
    if unsafe { GetDriveTypeW(wide(format!(r"{letter}:\")).as_ptr()) } != 3 {
        return None;
    }
    // Asks for no access to the volume, which any account may do.
    let volume = std::fs::OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(format!(r"\\.\{letter}:"))
        .ok()?;
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // Read as plain bytes. A driver's answer is never trusted to be a bool.
    let mut answer = [0u8; size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>()];
    let mut read = 0;
    // SAFETY: the volume stays open, and both buffers have the stated sizes.
    let ok = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            answer.as_mut_ptr().cast(),
            answer.len() as u32,
            &mut read,
            null_mut(),
        )
    };
    let place = std::mem::offset_of!(DEVICE_SEEK_PENALTY_DESCRIPTOR, IncursSeekPenalty);
    (ok != 0 && read as usize > place).then(|| answer[place] != 0)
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
    fn this_program_is_among_those_that_run() {
        let own = env::current_exe().unwrap();
        let own = own.file_name().unwrap().to_string_lossy();
        let all = running().unwrap();
        let mut found = all.iter().filter(|other| other.id == std::process::id());
        assert!(found.next().unwrap().name.eq_ignore_ascii_case(&own));
        assert!(found.next().is_none());
    }

    #[test]
    fn windows_installer_is_at_work_while_it_holds_its_lock() {
        use std::sync::mpsc::channel;
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let (held, wait) = channel();
        let (done, stay) = channel::<()>();
        let installer = std::thread::spawn(move || {
            let name = wide(r"Global\_MSIExecute");
            // SAFETY: a name that ends with a NUL, and a handle of this thread.
            let lock = Handle(unsafe { CreateMutexW(null(), 0, name.as_ptr()) });
            assert!(!lock.0.is_null());
            unsafe { WaitForSingleObject(lock.0, INFINITE) };
            held.send(()).unwrap();
            stay.recv().unwrap();
            unsafe { ReleaseMutex(lock.0) };
        });
        wait.recv().unwrap();
        assert!(installer_at_work());
        done.send(()).unwrap();
        installer.join().unwrap();
        assert!(!installer_at_work());
    }

    #[test]
    fn a_short_path_is_written_out_in_full() {
        use std::{fs, os::windows::fs::OpenOptionsExt};
        let parent = env::temp_dir().join(format!("spaceclarity long names {}", std::process::id()));
        let folder = parent.join("A folder with spaces");
        fs::create_dir_all(&folder).unwrap();
        // Whichever form TEMP has here, the result is the only name a scan
        // accepts for the folder.
        let full = long_path(&folder);
        let handle = fs::OpenOptions::new()
            .access_mode(0x80) // FILE_READ_ATTRIBUTES
            .custom_flags(0x0200_0000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(&folder)
            .unwrap();
        crate::Core::spacemap::verify_read_path(&handle, &full).unwrap();
        drop(handle);
        if let Some(short) = short_path(&folder) {
            assert_ne!(short, full);
            assert!(long_path(&short).as_os_str().eq_ignore_ascii_case(&full));
        }
        fs::remove_dir_all(&parent).unwrap();
        // A tilde can be part of a full name, and nothing is looked up on a
        // network share or for a relative path.
        for same in [
            r"\\server\share\FOLDER~1",
            r"FOLDER~1\file",
            r"C:\no such folder~1\file",
            r"C:\Windows",
        ] {
            assert_eq!(long_path(Path::new(same)), Path::new(same));
        }
        for (typed, shown) in [
            ("C:/Windows/System32/", r"C:\Windows\System32"),
            (r"C:\Users\Alex/AppData/Local\Temp", r"C:\Users\Alex\AppData\Local\Temp"),
            ("c:/", r"c:\"),
            (r"\\server\share\a/b", r"\\server\share\a\b"),
        ] {
            assert_eq!(long_path(Path::new(typed)).as_os_str(), shown);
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
