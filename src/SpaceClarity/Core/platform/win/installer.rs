//! Only an explicit file-picker selection can create a launchable installer.
//! Report labels and display strings are never converted back into paths.
use super::{Handle, checked_wide, elevation, ordinary_local_path, wide};
use crate::Core::{
    activity::SetupOutcome, engine::fs_guard::pin_directories, spacemap::verify_read_path,
};
use std::{
    fs::{File, OpenOptions},
    io,
    mem::MaybeUninit,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::{
    Foundation::{
        ERROR_NO_MORE_FILES, FILETIME, GetLastError, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    },
    Storage::FileSystem::*,
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            GetExitCodeProcess, GetProcessId, GetProcessTimes, OpenProcess,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        },
    },
    UI::{
        Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW},
        WindowsAndMessaging::SW_SHOWNORMAL,
    },
};

#[derive(PartialEq, Eq)]
struct Stamp {
    volume: u32,
    index: u64,
    created: u64,
    modified: u64,
    length: u64,
}

pub struct Installer {
    path: PathBuf,
    stamp: Stamp,
    // Keep the chosen file open without write or delete sharing through the
    // baseline. Matching file IDs, size and restorable times alone cannot
    // rule out an in-place rewrite between selection and launch.
    chosen: std::sync::Mutex<Option<File>>,
}

fn denied(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, reason)
}

fn local_installer(path: &Path) -> io::Result<PathBuf> {
    let local = ordinary_local_path(path)?;
    if !local
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("msi"))
    {
        return Err(denied("Choose a local .exe or .msi installer."));
    }
    Ok(local)
}

// Keep the whole path stable during each check and through the Windows
// handoff. Retain the file itself between checks.
fn inspect<T>(path: &Path, accept: impl FnOnce(Stamp, File) -> io::Result<T>) -> io::Result<T> {
    let parent = path
        .parent()
        .ok_or_else(|| denied("Missing installer folder."))?;
    let _parents = pin_directories(parent)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    accept(stamp(&file, path)?, file)
}

fn stamp(file: &File, path: &Path) -> io::Result<Stamp> {
    let mut info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the borrowed file remains open and success initializes the output.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let info = unsafe { info.assume_init() };
    let join = |hi: u32, lo: u32| (u64::from(hi) << 32) | u64::from(lo);
    let index = join(info.nFileIndexHigh, info.nFileIndexLow);
    if index == 0
        || info.nNumberOfLinks != 1
        || info.dwFileAttributes
            & (FILE_ATTRIBUTE_DIRECTORY
                | FILE_ATTRIBUTE_DEVICE
                | FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
            != 0
    {
        return Err(denied("Choose a downloaded installer file without links."));
    }
    verify_read_path(file, path)?;
    let c = info.ftCreationTime;
    let m = info.ftLastWriteTime;
    Ok(Stamp {
        volume: info.dwVolumeSerialNumber,
        index,
        created: join(c.dwHighDateTime, c.dwLowDateTime),
        modified: join(m.dwHighDateTime, m.dwLowDateTime),
        length: join(info.nFileSizeHigh, info.nFileSizeLow),
    })
}

fn authorize_launch(
    elevated: bool,
    path: &Path,
    cancelled: &AtomicBool,
    ask: impl FnOnce(&Path) -> bool,
) -> io::Result<()> {
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    if elevated && !ask(path) {
        return Err(io::Error::from_raw_os_error(
            windows_sys::Win32::Foundation::ERROR_CANCELLED as i32,
        ));
    }
    // Tracking can be cancelled in the main window while the dialog is open.
    if cancelled.load(Ordering::Acquire) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

impl Installer {
    pub fn select(path: PathBuf) -> io::Result<Self> {
        let path = local_installer(&path)?;
        Self::pin(path)
    }

    fn pin(path: PathBuf) -> io::Result<Self> {
        let (stamp, file) = inspect(&path, |stamp, file| Ok((stamp, file)))?;
        Ok(Self {
            path,
            stamp,
            chosen: std::sync::Mutex::new(Some(file)),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn handoff(&self, open: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()> {
        let path = local_installer(&self.path)?;
        // Each selection authorises only one handoff. Drop the read guard
        // before waiting for the installer so self-cleaning setup can finish.
        let _selected = self
            .chosen
            .lock()
            .map_err(|_| denied("Installer selection unavailable."))?
            .take()
            .ok_or_else(|| denied("Choose the installer again."))?;
        inspect(&path, |current, _file| {
            if current != self.stamp {
                return Err(denied("The installer changed. Choose it again."));
            }
            open(&path)
        })
    }

    /// On the installer worker only. An error means handoff failed. After
    /// handoff, an unknown outcome must never cause a second launch.
    pub fn launch(
        &self,
        cancelled: &AtomicBool,
        confirm_admin: impl FnOnce(&Path) -> bool,
    ) -> io::Result<SetupOutcome> {
        let elevated = elevation()?;
        // The worker owns this STA. Use Windows' normal Open verb for both
        // formats, preserving security prompts and passing no arguments.
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe { CoUninitialize() };
            }
        }
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|e| io::Error::other(e.to_string()))?;
        let apartment = Apartment;
        let mut process = None;
        self.handoff(|path| {
            let verb = wide("open");
            let file = checked_wide(path.as_os_str())?;
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS,
                lpVerb: verb.as_ptr(),
                lpFile: file.as_ptr(),
                nShow: SW_SHOWNORMAL,
                ..Default::default()
            };
            authorize_launch(elevated, path, cancelled, confirm_admin)?;
            // SAFETY: both wide strings live through the synchronous call.
            // No command line, hidden UI, forced elevation or suppressed prompts.
            if unsafe { ShellExecuteExW(&mut info) } == 0 {
                return Err(io::Error::last_os_error());
            }
            if !info.hProcess.is_null() {
                process = Some(Handle(info.hProcess));
            }
            Ok(())
        })?;
        // Release COM and all path pins before waiting for setup to exit.
        drop(apartment);
        Ok(match process {
            None => SetupOutcome::NoProcess,
            Some(root) => observe(root, cancelled)
                .map(SetupOutcome::Exited)
                .unwrap_or(SetupOutcome::Incomplete),
        })
    }
}

fn process_times(process: &Handle) -> Option<(u64, u64)> {
    let mut times = [FILETIME::default(); 4];
    let [born, end, kernel, user] = &mut times;
    if unsafe { GetProcessTimes(process.0, born, end, kernel, user) } == 0 {
        return None;
    }
    let ticks = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Some((ticks(born), ticks(end)))
}

// An installer may also open a browser, the installed app, or a background
// service. Only follow recognisable setup helpers, never every descendant.
fn setup_image(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name == "msiexec.exe"
        || name == "update.exe"
        || (name.ends_with(".exe") || name.ends_with(".tmp"))
            && (name.contains("setup") || name.contains("install") || name.contains("bootstrapper"))
}

// Walk each handoff once, when the parent signals. A helper still running
// then must have started during that exact parent's lifetime. A PID alone
// could match an earlier process, or be recycled between snapshot and open.
fn collect_helpers(parent: &Handle, pending: &mut Vec<Handle>) -> Option<()> {
    let pid = unsafe { GetProcessId(parent.0) };
    let (born, end) = process_times(parent)?;
    if pid == 0 || born == 0 || end < born {
        return None;
    }
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return None;
    }
    let snapshot = Handle(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut ok = unsafe { Process32FirstW(snapshot.0, &mut entry) };
    let mut observed = true;
    while ok != 0 {
        if entry.th32ParentProcessID == pid && entry.th32ProcessID != pid {
            let name = entry.szExeFile.split(|&c| c == 0).next()?;
            if setup_image(&String::from_utf16_lossy(name)) {
                let child = unsafe {
                    OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                        0,
                        entry.th32ProcessID,
                    )
                };
                if child.is_null() {
                    observed = false;
                } else {
                    let child = Handle(child);
                    match process_times(&child) {
                        Some((start, _)) if (born..=end).contains(&start) => {
                            if pending.len() >= 64 {
                                return None;
                            }
                            pending.push(child);
                        }
                        Some(_) => (), // unrelated instance of a reused PID
                        None => observed = false,
                    }
                }
            }
        }
        ok = unsafe { Process32NextW(snapshot.0, &mut entry) };
    }
    (observed && unsafe { GetLastError() } == ERROR_NO_MORE_FILES).then_some(())
}

fn observe(root: Handle, cancelled: &AtomicBool) -> Option<u32> {
    let mut pending = vec![root];
    let mut result = Some(0);
    while let Some(process) = pending.pop() {
        loop {
            if cancelled.load(Ordering::Acquire) {
                return None; // Drop the handles. Never terminate the user's setup.
            }
            match unsafe { WaitForSingleObject(process.0, 200) } {
                WAIT_TIMEOUT => continue,
                WAIT_OBJECT_0 => break,
                _ => return None,
            }
        }
        let mut code = 0;
        if unsafe { GetExitCodeProcess(process.0, &mut code) } == 0 {
            result = None;
        } else if code != 0 && matches!(result, Some(0 | 1641 | 3010)) {
            result = Some(code);
        }
        if collect_helpers(&process, &mut pending).is_none() {
            result = None;
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_an_elevated_handoff_needs_consent_for_the_exact_selection() {
        let stop = AtomicBool::new(false);
        let selected = Path::new(r"C:\Downloads\Studio & Tools.msi");
        authorize_launch(false, selected, &stop, |_| panic!("unexpected prompt")).unwrap();
        let error = authorize_launch(true, selected, &stop, |path| {
            assert_eq!(path, selected);
            false
        })
        .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(1223));
        authorize_launch(true, selected, &stop, |path| path == selected).unwrap();
        let error = authorize_launch(true, selected, &stop, |_| {
            stop.store(true, Ordering::Release);
            true
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(authorize_launch(true, selected, &stop, |_| panic!("cancelled")).is_err());
    }

    #[test]
    fn follow_setup_handoffs_without_waiting_for_opened_apps() {
        for name in [
            "MSIEXEC.EXE",
            "Studio-Setup.tmp",
            "Bootstrapper.exe",
            "Installer64.exe",
        ] {
            assert!(setup_image(name));
        }
        for name in [
            "Studio.exe",
            "explorer.exe",
            "chrome.exe",
            "Setup.txt",
            "UpdateService.exe",
        ] {
            assert!(!setup_image(name));
        }
    }

    #[test]
    fn cancellation_only_releases_the_observation_handle() {
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                std::process::id(),
            )
        };
        assert!(!handle.is_null());
        let process = Handle(handle);
        assert!(process_times(&process).unwrap().0 > 0);
        assert_eq!(observe(process, &AtomicBool::new(true)), None);
    }

    #[test]
    fn installer_picker_accepts_local_exe_and_msi_only() {
        let root = super::super::system_drive();
        for name in ["My Setup.EXE", "pack & test.MsI"] {
            assert_eq!(local_installer(&root.join(name)).unwrap(), root.join(name));
        }
        for name in [
            "package.exe.lnk",
            "run.bat",
            "setup.cmd",
            "file:run.exe",
            "setup.msi.",
        ] {
            assert!(local_installer(&root.join(name)).is_err());
        }
        for name in [
            r"relative.exe",
            r"\\host\share\setup.msi",
            r"\\.\pipe\setup.exe",
        ] {
            assert!(local_installer(Path::new(name)).is_err());
        }
    }

    #[test]
    fn installer_handoff_rechecks_changes_replacements_and_links_without_execution() {
        let dir =
            std::env::temp_dir().join(format!("spaceclarity-installer-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("sample & test.exe");
        fs::write(&path, b"fixture").unwrap();
        let selected = Installer::select(path.clone()).unwrap();
        // Simulate a same-size rewrite and a substitution during the baseline.
        assert!(fs::write(&path, b"altered").is_err());
        assert!(fs::rename(&path, dir.join("old")).is_err());
        selected
            .handoff(|p| {
                assert_eq!(fs::read(p)?, b"fixture");
                assert!(fs::write(p, b"changed").is_err());
                Ok(())
            })
            .unwrap();
        assert!(selected.handoff(|_| panic!("second launch")).is_err());
        fs::write(&path, b"longer fixture").unwrap();
        let mut stale = Installer::pin(path.clone()).unwrap();
        stale.stamp.length -= 1;
        assert!(
            stale
                .handoff(|_| panic!("modified file handed off"))
                .is_err()
        );
        let mut replaced = Installer::pin(path.clone()).unwrap();
        replaced.stamp.index ^= 1;
        assert!(
            replaced
                .handoff(|_| panic!("replacement handed off"))
                .is_err()
        );
        let cancelled = Installer::pin(path.clone()).unwrap();
        drop(cancelled);
        fs::rename(&path, dir.join("old")).unwrap();
        fs::write(&path, b"fixture").unwrap();
        fs::hard_link(&path, dir.join("alias.exe")).unwrap();
        assert!(Installer::pin(path.clone()).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
