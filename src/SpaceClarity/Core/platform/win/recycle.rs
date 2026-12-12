//! Shell recycle operations are path-based. Retain the selected file handle and
//! pin its ancestry in the caller, then check identity again in the shell callback.
use super::{checked_wide, ordinary_local_path};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    mem::zeroed,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::E_ABORT,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            FOF_NOERRORUI, FOF_SILENT, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE,
            FileOperation, IFileOperation, IFileOperationProgressSink,
            IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName,
            SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
        },
    },
    core::{Error, HRESULT, PCWSTR, Ref, Result as ComResult, implement},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, GetFileInformationByHandle,
};
use windows_sys::Win32::UI::Shell::COPYENGINE_E_RECYCLE_SIZE_TOO_BIG;

thread_local! {
    // Each cleanup runs on a dedicated worker. A worker without a UI caller
    // (including the native recycling fixtures) has no default owner.
    static OWNER: std::cell::Cell<Option<(usize, u32)>> = const { std::cell::Cell::new(None) };
}

/// Capture the active window on the UI thread. Never use the foreground
/// window on the worker, which could belong to an unrelated application.
pub(crate) fn capture_recycle_owner() -> impl FnOnce() + Send {
    use windows_sys::Win32::{
        System::Threading::GetCurrentThreadId, UI::Input::KeyboardAndMouse::GetActiveWindow,
    };
    // SAFETY: neither query takes arguments or transfers ownership.
    let (window, thread) = unsafe { (GetActiveWindow() as usize, GetCurrentThreadId()) };
    move || OWNER.set((window != 0).then_some((window, thread)))
}

pub(crate) fn recycle_owner() -> Option<windows_sys::Win32::Foundation::HWND> {
    use windows_sys::Win32::{
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindowVisible},
    };
    let (window, thread) = OWNER.get()?;
    let window = window as windows_sys::Win32::Foundation::HWND;
    let mut process = 0;
    // SAFETY: Windows checks the borrowed handle. A closed, hidden or
    // reassigned window cannot serve as the owner for a new operation.
    unsafe {
        (GetWindowThreadProcessId(window, &mut process) == thread
            && process == GetCurrentProcessId()
            && IsWindowVisible(window) != 0)
            .then_some(window)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Identity {
    folder: bool,
    volume: u32,
    index: u64,
    birth: u64,
    length: u64,
    modified: u64,
}

// The engine's Access::Recycle handle excludes content writers for the whole
// operation. This second handle only observes the Shell's path at callback
// time. Share all access here so a metadata-only filter does not contend
// with the observer. An attributes-only handle cannot replace the engine lock.
fn observe(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

impl Identity {
    fn read(file: &File) -> io::Result<Self> {
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { zeroed() };
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let join = |hi, lo| (u64::from(hi) << 32) | u64::from(lo);
        let index = join(info.nFileIndexHigh, info.nFileIndexLow);
        let folder = info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
        if index == 0
            || (!folder && info.nNumberOfLinks != 1)
            || info.dwFileAttributes
                & (FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_REPARSE_POINT)
                != 0
        {
            return Err(io::Error::other(
                "Cannot identify a regular file or directory",
            ));
        }
        Ok(Self {
            folder,
            volume: info.dwVolumeSerialNumber,
            index,
            birth: join(
                info.ftCreationTime.dwHighDateTime,
                info.ftCreationTime.dwLowDateTime,
            ),
            length: join(info.nFileSizeHigh, info.nFileSizeLow),
            modified: join(
                info.ftLastWriteTime.dwHighDateTime,
                info.ftLastWriteTime.dwLowDateTime,
            ),
        })
    }
}

// Borrow the Shell's nullable COM parameters only for the current callback.
type Item<'a> = Ref<'a, IShellItem>;

type VerifyTree = Arc<dyn Fn() -> bool + Send + Sync>;

#[implement(IFileOperationProgressSink)]
struct RecycleGuard {
    expected_file: Identity,
    verify_tree: Option<VerifyTree>,
    recycled: Arc<AtomicBool>,
    oversized: Arc<AtomicBool>,
}

#[allow(non_snake_case)]
impl IFileOperationProgressSink_Impl for RecycleGuard_Impl {
    fn PreDeleteItem(&self, flags: u32, item: Item<'_>) -> ComResult<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            return Err(E_ABORT.into());
        }
        let name = unsafe {
            item.as_ref()
                .ok_or_else(|| Error::from(E_ABORT))?
                .GetDisplayName(SIGDN_FILESYSPATH)?
        };
        if name.is_null() {
            return Err(E_ABORT.into());
        }
        let path = unsafe {
            let path = PathBuf::from(OsString::from_wide(name.as_wide()));
            CoTaskMemFree(Some(name.0.cast()));
            path
        };
        let same_item = || {
            ordinary_local_path(&path)
                .and_then(|local| observe(&local))
                .and_then(|f| Identity::read(&f))
                .is_ok_and(|live| live == self.expected_file)
        };
        // Check the entire reviewed tree at the Shell boundary, and check
        // the directory again after that walk. A failure aborts the move.
        if self.expected_file.folder != self.verify_tree.is_some()
            || !same_item()
            || self.verify_tree.as_ref().is_some_and(|verify| {
                !std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| verify()))
                    .unwrap_or(false)
                    || !same_item()
            })
        {
            return Err(E_ABORT.into());
        }
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        _: Item<'_>,
        result: HRESULT,
        recycled: Item<'_>,
    ) -> ComResult<()> {
        if result.0 == COPYENGINE_E_RECYCLE_SIZE_TOO_BIG && recycled.is_null() {
            self.oversized.store(true, Ordering::Release);
        }
        // A null destination means the Shell did not create a Recycle Bin
        // item. A successful HRESULT on its own is insufficient.
        result.ok()?;
        if result.0 != 0 || recycled.is_null() {
            return Err(E_ABORT.into());
        }
        self.recycled.store(true, Ordering::Release);
        Ok(())
    }
    fn StartOperations(&self) -> ComResult<()> {
        Ok(())
    }
    fn FinishOperations(&self, result: HRESULT) -> ComResult<()> {
        if result.0 == COPYENGINE_E_RECYCLE_SIZE_TOO_BIG {
            self.oversized.store(true, Ordering::Release);
        }
        result.ok()
    }
    fn PreRenameItem(&self, _: u32, _: Item<'_>, _: &PCWSTR) -> ComResult<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: &PCWSTR,
        _: HRESULT,
        _: Item<'_>,
    ) -> ComResult<()> {
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR) -> ComResult<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: Item<'_>,
        _: &PCWSTR,
        _: HRESULT,
        _: Item<'_>,
    ) -> ComResult<()> {
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Item<'_>, _: Item<'_>, _: &PCWSTR) -> ComResult<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: Item<'_>,
        _: &PCWSTR,
        _: HRESULT,
        _: Item<'_>,
    ) -> ComResult<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Item<'_>, _: &PCWSTR) -> ComResult<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Item<'_>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Item<'_>,
    ) -> ComResult<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> ComResult<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> ComResult<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> ComResult<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> ComResult<()> {
        Ok(())
    }
}

pub fn recycle_file_checked(path: &Path, expected: &File) -> io::Result<()> {
    recycle_checked(path, expected, None)
}

pub fn recycle_folder_checked(path: &Path, expected: &File, verify: VerifyTree) -> io::Result<()> {
    recycle_checked(path, expected, Some(verify))
}

fn recycle_checked(
    path: &Path,
    expected: &File,
    verify_tree: Option<VerifyTree>,
) -> io::Result<()> {
    fn com_error(e: Error) -> io::Error {
        io::Error::other(e.to_string())
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                CoUninitialize();
            }
        }
    }

    let local = ordinary_local_path(path)?;
    let name = checked_wide(local.as_os_str())?;
    let identity = Identity::read(expected)?;
    if identity.folder != verify_tree.is_some() || Identity::read(&observe(&local)?)? != identity {
        return Err(io::Error::other("The selected item has changed"));
    }
    let recycled = Arc::new(AtomicBool::new(false));
    let oversized = Arc::new(AtomicBool::new(false));
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(com_error)?;
        let _apartment = Apartment;
        let guard: IFileOperationProgressSink = RecycleGuard {
            expected_file: identity,
            verify_tree,
            recycled: recycled.clone(),
            oversized: oversized.clone(),
        }
        .into();
        let op: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER).map_err(com_error)?;
        let item: IShellItem =
            SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).map_err(com_error)?;
        if let Some(owner) = recycle_owner() {
            op.SetOwnerWindow(windows::Win32::Foundation::HWND(owner))
                .map_err(com_error)?;
        }
        // Leave Shell confirmations enabled. A fallback permanent deletion
        // still requires a verified oversize result and explicit consent.
        op.SetOperationFlags(
            FOFX_RECYCLEONDELETE
                | FOFX_ADDUNDORECORD
                | FOF_NOERRORUI
                | FOFX_EARLYFAILURE
                | FOF_SILENT,
        )
        .map_err(com_error)?;
        let performed = op
            .DeleteItem(&item, &guard)
            .and_then(|()| op.PerformOperations());
        // The per-item callback can carry the precise HRESULT even when the
        // batch reports only E_ABORT. No other recycle failure qualifies.
        let moved = recycled.load(Ordering::Acquire);
        if !moved
            && (oversized.load(Ordering::Acquire)
                || performed
                    .as_ref()
                    .is_err_and(|e| e.code().0 == COPYENGINE_E_RECYCLE_SIZE_TOO_BIG))
        {
            let current = Identity::read(expected)?;
            if current == Identity::read(&observe(&local)?)? && current == identity {
                return Err(crate::Core::platform::oversized_error());
            }
            return Err(io::Error::other("The selected item has changed"));
        }
        performed.map_err(com_error)?;
        if op.GetAnyOperationsAborted().map_err(com_error)?.as_bool() || !moved {
            return Err(io::Error::other(
                "Windows did not confirm that this item was recycled",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recycling_has_no_implicit_or_foreign_window_owner() {
        std::thread::spawn(|| {
            assert!(recycle_owner().is_none());
            OWNER.set(Some((0, 1)));
            assert!(recycle_owner().is_none());
        })
        .join()
        .unwrap();
    }

    use std::{
        env, fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    // Exercise the real shell-item callback without asking the shell to remove anything.
    #[test]
    fn guard_rejects_permanent_deletion_and_another_files_identity() {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        }
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                unsafe {
                    CoUninitialize();
                }
            }
        }
        let _apt = Apartment;
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!(
            "spaceclarity-recycle-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let picked = dir.join("original.txt");
        let other = dir.join("different.txt");
        fs::write(&picked, b"original").unwrap();
        fs::write(&other, b"original").unwrap();
        // Exercise the engine's live sharing mode. The path may move to the
        // Recycle Bin, but existing and new writers must be excluded until
        // the synchronous shell callback and operation have completed.
        let writer = OpenOptions::new().write(true).open(&picked).unwrap();
        let observer = observe(&picked).unwrap();
        assert!(crate::Core::engine::fs_guard::test_recycle_lock(&picked).is_err());
        drop(writer);
        let lock = crate::Core::engine::fs_guard::test_recycle_lock(&picked).unwrap();
        assert!(OpenOptions::new().write(true).open(&picked).is_err());
        // A filter that requests only attribute access can coexist with both
        // handles, even though a content writer is still blocked.
        let metadata = OpenOptions::new()
            .access_mode(windows_sys::Win32::Storage::FileSystem::FILE_WRITE_ATTRIBUTES)
            .open(&picked)
            .unwrap();
        let expected_file = Identity::read(&lock).unwrap();
        assert_eq!(Identity::read(&observer).unwrap(), expected_file);
        drop((observer, metadata));
        let mut old_identity = Identity::read(&lock).unwrap();
        old_identity.birth ^= 1;
        let stale: IFileOperationProgressSink = RecycleGuard {
            expected_file: old_identity,
            verify_tree: None,
            oversized: Arc::new(AtomicBool::new(false)),
            recycled: Arc::new(AtomicBool::new(false)),
        }
        .into();
        let confirmed = Arc::new(AtomicBool::new(false));
        let oversized = Arc::new(AtomicBool::new(false));
        let guard: IFileOperationProgressSink = RecycleGuard {
            expected_file,
            verify_tree: None,
            oversized: oversized.clone(),
            recycled: confirmed.clone(),
        }
        .into();
        let shell_item = |p: &Path| -> IShellItem {
            let name = checked_wide(p.as_os_str()).unwrap();
            unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).unwrap() }
        };
        let correct = shell_item(&picked);
        let different = shell_item(&other);
        let recycle = TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32;
        unsafe {
            assert!(guard.PreDeleteItem(recycle, None).is_err());
            assert!(guard.PreDeleteItem(0, &correct).is_err());
            assert!(guard.PreDeleteItem(recycle, &different).is_err());
            assert!(stale.PreDeleteItem(recycle, &correct).is_err());
            guard.PreDeleteItem(recycle, &correct).unwrap();
            assert!(
                guard
                    .PostDeleteItem(recycle, &correct, HRESULT(0), None)
                    .is_err()
            );
            assert!(!confirmed.load(Ordering::Acquire));
            for code in [0x80270036u32 as i32, 0x80270038u32 as i32, E_ABORT.0] {
                assert!(
                    guard
                        .PostDeleteItem(recycle, &correct, HRESULT(code), None)
                        .is_err()
                );
                assert!(!oversized.load(Ordering::Acquire));
            }
            assert!(
                guard
                    .PostDeleteItem(
                        recycle,
                        &correct,
                        HRESULT(COPYENGINE_E_RECYCLE_SIZE_TOO_BIG),
                        None
                    )
                    .is_err()
            );
            assert!(oversized.load(Ordering::Acquire));
        }
        let tree = shell_item(&dir);
        let root = observe(&dir).unwrap();
        let verified = Arc::new(AtomicBool::new(false));
        let tree_guard: IFileOperationProgressSink = RecycleGuard {
            expected_file: Identity::read(&root).unwrap(),
            verify_tree: Some(Arc::new({
                let verified = verified.clone();
                move || verified.load(Ordering::Acquire)
            })),
            oversized: Arc::new(AtomicBool::new(false)),
            recycled: Arc::new(AtomicBool::new(false)),
        }
        .into();
        unsafe {
            assert!(tree_guard.PreDeleteItem(recycle, &tree).is_err());
            verified.store(true, Ordering::Release);
            tree_guard.PreDeleteItem(recycle, &tree).unwrap();
            assert!(tree_guard.PreDeleteItem(0, &tree).is_err());
            assert!(tree_guard.PreDeleteItem(recycle, &correct).is_err());
        }
        drop((tree_guard, tree, root));
        assert_eq!(fs::read(&picked).unwrap(), b"original");
        assert_eq!(fs::read(&other).unwrap(), b"original");
        drop((correct, different, guard, stale, lock));
        drop(OpenOptions::new().write(true).open(&picked).unwrap());
        fs::remove_file(picked).unwrap();
        fs::remove_file(other).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    /// Real shell operation, deliberately separate from ordinary test runs.
    /// The only input is data created here. Never enumerate or purge the bin.
    #[test]
    #[ignore = "requires an explicitly opted-in disposable GitHub-hosted Windows runner"]
    fn guarded_shell_recycles_only_the_ci_fixture() {
        shell_fixture(false);
    }

    #[test]
    #[ignore = "requires an explicitly opted-in disposable GitHub-hosted Windows runner"]
    fn guarded_shell_recycles_only_the_ci_folder() {
        shell_fixture(true);
    }

    fn shell_fixture(folder: bool) {
        use crate::Core::engine::fs_guard::{pin_directories, test_recycle_lock};
        use std::io::{Read, Write};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_NAME_NORMALIZED, FILE_STANDARD_INFO, FileStandardInfo, GetDriveTypeW,
            GetFileInformationByHandleEx, GetFinalPathNameByHandleW,
        };

        for (name, value) in [
            ("SPACECLARITY_RECYCLE_FIXTURE", "synthetic-only"),
            ("GITHUB_ACTIONS", "true"),
            ("RUNNER_ENVIRONMENT", "github-hosted"),
            ("RUNNER_OS", "Windows"),
        ] {
            assert_eq!(
                env::var(name).as_deref(),
                Ok(value),
                "missing CI guard {name}"
            );
        }
        let temp = ordinary_local_path(Path::new(&env::var_os("RUNNER_TEMP").unwrap())).unwrap();
        let volume = temp.ancestors().last().unwrap();
        assert_ne!(temp, volume);
        let volume = checked_wide(volume.as_os_str()).unwrap();
        const DRIVE_FIXED: u32 = 3;
        assert_eq!(unsafe { GetDriveTypeW(volume.as_ptr()) }, DRIVE_FIXED);
        let _parents = pin_directories(&temp).unwrap();
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = temp.join(format!(
            "spaceclarity-fixture-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let parents = pin_directories(&dir).unwrap();
        let target = dir.join("synthetic folder");
        let leaf = "synthetic recycle check.txt";
        let path = if folder {
            fs::create_dir(&target).unwrap();
            target.join(leaf)
        } else {
            dir.join(leaf)
        };
        let marker = format!("SpaceClarity synthetic fixture {stamp}");
        // Keep a live reference to the object we created until after the
        // engine has acquired its replacement writer-excluding handle.
        let mut created = OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        created.write_all(marker.as_bytes()).unwrap();
        created.sync_all().unwrap();
        let anchor = observe(&path).unwrap();
        drop(created);
        let mut lock = test_recycle_lock(&path).unwrap();
        let expected = Identity::read(&anchor).unwrap();
        assert_eq!(Identity::read(&lock).unwrap(), expected);
        assert_eq!(expected.length, marker.len() as u64);
        let mut bytes = vec![0; marker.len()];
        lock.read_exact(&mut bytes).unwrap();
        assert_eq!(bytes, marker.as_bytes());
        drop(anchor);

        let child_identity = expected;
        let (lock, expected) = if folder {
            // Keeping a descendant file open can block a directory rename.
            drop(lock);
            let guard = test_recycle_lock(&target).unwrap();
            let root = Identity::read(&guard).unwrap();
            assert!(root.folder);
            let check = target.clone();
            let child = path.clone();
            let check_tree = Arc::new(move || {
                let Ok(mut entries) = fs::read_dir(&check) else {
                    return false;
                };
                entries
                    .next()
                    .is_some_and(|e| e.is_ok_and(|entry| entry.path() == child))
                    && entries.next().is_none()
                    && observe(&child)
                        .and_then(|f| Identity::read(&f))
                        .is_ok_and(|id| id == child_identity)
            });
            recycle_folder_checked(&target, &guard, check_tree)
                .expect("the shell must confirm a recycled folder");
            assert!(!target.try_exists().unwrap());
            (guard, root)
        } else {
            recycle_file_checked(&path, &lock).expect("the shell must confirm a recycled item");
            (lock, expected)
        };
        assert!(!path.try_exists().unwrap());
        // A still-open handle alone does not prove that a file survived.
        // Verify its live link, destination and identity before closing it.
        let mut info: FILE_STANDARD_INFO = unsafe { zeroed() };
        let ok = unsafe {
            GetFileInformationByHandleEx(
                lock.as_raw_handle(),
                FileStandardInfo,
                (&mut info as *mut FILE_STANDARD_INFO).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        };
        assert_ne!(ok, 0, "{}", io::Error::last_os_error());
        assert!(!info.DeletePending, "permanent deletion was scheduled");
        assert_eq!(info.NumberOfLinks, 1);
        let mut buf = vec![0u16; 32768];
        let len = unsafe {
            GetFinalPathNameByHandleW(
                lock.as_raw_handle(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                FILE_NAME_NORMALIZED,
            )
        } as usize;
        assert!(
            len > 0 && len < buf.len(),
            "no final path for the recycled object"
        );
        let final_path = PathBuf::from(OsString::from_wide(&buf[..len]));
        assert!(
            final_path
                .components()
                .nth(2)
                .is_some_and(|part| { part.as_os_str().eq_ignore_ascii_case("$Recycle.Bin") }),
            "the object was not moved into the volume's Recycle Bin"
        );
        assert_eq!(Identity::read(&lock).unwrap(), expected);
        if folder {
            let child = final_path.join(leaf);
            assert_eq!(
                Identity::read(&observe(&child).unwrap()).unwrap(),
                child_identity
            );
            assert_eq!(fs::read(&child).unwrap(), marker.as_bytes());
        }
        drop((lock, parents));
        fs::remove_dir(dir).unwrap();
    }
}
