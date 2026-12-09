//! Windows metadata sampling. No debugging privileges, process memory access
//! or file-content reads are required.
use super::{Counters, inventory::Roots};
use std::{
    ffi::OsString,
    mem::size_of,
    os::windows::ffi::OsStringExt,
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
    sync::atomic::AtomicBool,
    time::Instant,
};
use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_NO_MORE_FILES, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
        },
        System::{
            Com::CoTaskMemFree,
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                GetProcessIoCounters, GetProcessTimes, IO_COUNTERS, OpenProcess,
                PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
        UI::Shell::{
            FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_ProgramData, FOLDERID_ProgramFiles,
            FOLDERID_ProgramFilesX86, FOLDERID_RoamingAppData, FOLDERID_Videos,
            KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        },
    },
    core::GUID,
};

struct OwnedHandle(HANDLE);
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn known_folder(id: &GUID) -> Option<PathBuf> {
    let mut ptr = null_mut();
    // DONT_VERIFY avoids triggering creation, cloud access or network I/O.
    let result =
        unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut ptr) };
    if ptr.is_null() {
        return None;
    }
    let path = unsafe {
        let value = if result >= 0 {
            // Windows transfers an allocated, terminated string to the caller.
            let mut len = 0;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            Some(PathBuf::from(OsString::from_wide(
                std::slice::from_raw_parts(ptr, len),
            )))
        } else {
            None
        };
        CoTaskMemFree(ptr.cast());
        value?
    };
    if !crate::Core::engine::fs_guard::regular_absolute(&path)
        || path.as_os_str().len() > super::MAX_PATH
    {
        return None;
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return None;
    };
    let root = PathBuf::from(format!("{}:\\", char::from(letter)));
    (path != root && crate::Core::platform::local_capacity_drive(&root)).then_some(path)
}

pub(super) fn roots(media: bool) -> Roots {
    let mut result = Roots::default();
    for (id, label) in [
        (FOLDERID_LocalAppData, "LocalAppData"),
        (FOLDERID_RoamingAppData, "RoamingAppData"),
        (FOLDERID_ProgramData, "ProgramData"),
        (FOLDERID_ProgramFiles, "ProgramFiles"),
        (FOLDERID_ProgramFilesX86, "ProgramFilesX86"),
    ]
    .into_iter()
    .chain(
        [
            (FOLDERID_Downloads, "Downloads"),
            (FOLDERID_Videos, "Videos"),
        ]
        .into_iter()
        .filter(|_| media),
    ) {
        let Some(path) = known_folder(&id) else {
            result.partial = true;
            result.issues.push(super::Observation {
                location: label.into(),
                reason: "Windows did not provide a usable local folder.".into(),
                ..Default::default()
            });
            continue;
        };
        let folded = path.to_string_lossy().to_lowercase();
        if result.paths.iter().any(|other| {
            let other = other.to_string_lossy().to_lowercase();
            Path::new(&folded).starts_with(&other) || Path::new(&other).starts_with(&folded)
        }) {
            result.partial = true;
            result.issues.push(super::Observation {
                location: path.to_string_lossy().into_owned(),
                reason: "This location overlaps another watched folder.".into(),
                ..Default::default()
            });
        } else {
            result.paths.push(path);
        }
    }
    result
}

fn process(pid: u32) -> super::ProcessReading {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        let code = std::io::Error::last_os_error().raw_os_error();
        return Err((
            if code == Some(5) {
                "Windows denied access to this process."
            } else {
                "The process could not be opened. It may have closed."
            },
            code,
        ));
    }
    let handle = OwnedHandle(handle);
    let mut times = [FILETIME::default(); 4];
    let [born, exit, kernel, user] = &mut times;
    let mut counters = IO_COUNTERS::default();
    let mut image = [0u16; 1024];
    let mut len = image.len() as u32;
    // Read label, creation time and counters from one live process handle.
    // A PID reused after enumeration cannot inherit another process's delta.
    unsafe {
        if GetProcessTimes(handle.0, born, exit, kernel, user) == 0 {
            return Err((
                "Windows could not verify the process start time.",
                std::io::Error::last_os_error().raw_os_error(),
            ));
        }
        if GetProcessIoCounters(handle.0, &mut counters) == 0 {
            return Err((
                "Windows could not read the process write counter.",
                std::io::Error::last_os_error().raw_os_error(),
            ));
        }
    }
    let started = u64::from(born.dwHighDateTime) << 32 | u64::from(born.dwLowDateTime);
    if started == 0 {
        return Err(("Windows could not verify the process start time.", None));
    }
    // Keep the fixed buffer. A longer path or inaccessible name only
    // affects the display label, never the instance key or write count.
    // SAFETY: image holds len writable UTF-16 units and the process is live.
    let named = unsafe { QueryFullProcessImageNameW(handle.0, 0, image.as_mut_ptr(), &mut len) };
    let exe = (named != 0)
        .then(|| image.get(..len as usize))
        .flatten()
        .map(OsString::from_wide);
    let name = super::process_label(pid, exe.as_deref().map(Path::new));
    Ok((started, name, counters.WriteTransferCount))
}

pub(super) struct Listing {
    snapshot: OwnedHandle,
    first: bool,
}
impl Listing {
    fn open() -> std::io::Result<Self> {
        // SAFETY: the snapshot remains owned by this worker until exhaustion or cancellation.
        let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self {
            snapshot: OwnedHandle(handle),
            first: true,
        })
    }
}
impl Iterator for Listing {
    type Item = std::io::Result<super::ListedProcess>;
    fn next(&mut self) -> Option<Self::Item> {
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        // SAFETY: the owned snapshot is live and the output has the required size.
        let ok = unsafe {
            if std::mem::take(&mut self.first) {
                Process32FirstW(self.snapshot.0, &mut entry)
            } else {
                Process32NextW(self.snapshot.0, &mut entry)
            }
        };
        if ok != 0 {
            let len = entry
                .szExeFile
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(entry.szExeFile.len());
            let label = String::from_utf16_lossy(&entry.szExeFile[..len]);
            return Some(Ok((entry.th32ProcessID, label)));
        }
        let error = unsafe { GetLastError() };
        (error != ERROR_NO_MORE_FILES).then(|| Err(std::io::Error::from_raw_os_error(error as i32)))
    }
}
pub(super) fn counters(
    sampler: &mut super::Sampler<Listing>,
    previous: &Counters,
    cancel: &AtomicBool,
) -> Counters {
    let deadline = Instant::now() + super::TICK / 2;
    sampler.poll_detailed(
        previous,
        cancel,
        || {
            super::check(cancel)?;
            Listing::open()
        },
        |source| source.next().transpose(),
        process,
        || Instant::now() >= deadline,
        super::PROCESS_BUDGET,
    )
}

#[cfg(test)]
#[test]
fn reads_own_process_counters_and_only_local_roots() {
    let pid = std::process::id();
    let (started, label, _) = process(pid).unwrap();
    assert!(!label.is_empty());
    assert!(
        counters(
            &mut super::Sampler::new(),
            &Counters::default(),
            &AtomicBool::new(false)
        )
        .rows
        .contains_key(&(pid, started))
    );
    assert!(!roots(true).paths.is_empty());
}
