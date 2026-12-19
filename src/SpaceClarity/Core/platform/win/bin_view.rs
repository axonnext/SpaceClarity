//! Live enumeration and confirmed, per-item cleanup of the user's virtual Recycle Bin.
//! Keep Shell objects on the worker thread. No item is opened or resolved to a path.
use crate::Core::platform::{
    BinItem, BinRemoval, BinSnapshot, Handoff, checked_bin_delete, submit_batch,
};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize,
        },
        UI::Shell::{
            BHID_EnumItems, FMTID_Displaced, FMTID_Storage, FOF_NO_CONNECTED_ELEMENTS,
            FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_EARLYFAILURE,
            FOLDERID_RecycleBinFolder, FileOperation, IEnumShellItems, IFileOperation, ILGetSize,
            IShellItem, IShellItem2, KF_FLAG_DEFAULT, PID_DISPLACED_FROM, SHGetIDListFromObject,
            SHGetKnownFolderItem, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVE,
        },
    },
    core::{Interface, PWSTR},
};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;

// SCID_OriginalLocation (shlguid.h), PKEY_Size and PKEY_FileAttributes (propkey.h).
const ORIGINAL_LOCATION: PROPERTYKEY = PROPERTYKEY {
    fmtid: FMTID_Displaced,
    pid: PID_DISPLACED_FROM,
};
const SIZE: PROPERTYKEY = PROPERTYKEY {
    fmtid: FMTID_Storage,
    pid: 12,
};
const ATTRIBUTES: PROPERTYKEY = PROPERTYKEY {
    fmtid: FMTID_Storage,
    pid: 13,
};

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        // The guard is created only after a successful CoInitializeEx, including S_FALSE.
        unsafe { CoUninitialize() };
    }
}

fn com_error(error: windows::core::Error) -> io::Error {
    io::Error::other(error.to_string())
}

/// Take ownership of the COM task-allocated string returned by the Shell.
fn shell_text(value: windows::core::Result<PWSTR>) -> Option<String> {
    let ptr = value.ok()?;
    if ptr.is_null() {
        return None;
    }
    // The string is NUL-terminated and valid until CoTaskMemFree.
    let text = unsafe { String::from_utf16_lossy(ptr.as_wide()) };
    unsafe { CoTaskMemFree(Some(ptr.0.cast())) };
    (!text.is_empty()).then_some(text)
}

/// Copy the Shell-owned, absolute identifier as opaque bytes for equality only.
/// Never feed bytes supplied by callers back into a Shell API.
fn identity(item: &IShellItem) -> io::Result<Vec<u8>> {
    let pidl = unsafe { SHGetIDListFromObject(item) }.map_err(com_error)?;
    if pidl.is_null() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // ILGetSize includes the final two-byte terminator. A root-only identifier
    // cannot refer to a child of the Recycle Bin.
    let len = unsafe { ILGetSize(Some(pidl)) } as usize;
    let bytes = if len > 2 && len <= isize::MAX as usize {
        Ok(unsafe { std::slice::from_raw_parts(pidl.cast::<u8>(), len) }.to_vec())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    };
    unsafe { CoTaskMemFree(Some(pidl.cast())) };
    bytes
}

fn describe(item: &IShellItem) -> io::Result<BinItem> {
    let identity = identity(item)?;
    let name = shell_text(unsafe { item.GetDisplayName(SIGDN_PARENTRELATIVE) })
        .or_else(|| shell_text(unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }))
        .ok_or_else(|| io::Error::other("Windows could not identify a Recycle Bin item."))?;
    let item: IShellItem2 = item.cast().map_err(com_error)?;
    // Missing optional properties are common for folders. Preserve the row and
    // distinguish a missing size from an actual zero-byte file.
    let original_folder =
        shell_text(unsafe { item.GetString(&ORIGINAL_LOCATION) }).unwrap_or_default();
    let bytes = unsafe { item.GetUInt64(&SIZE) }.ok();
    // Without attributes the type is unknown, never assumed to be a file.
    let folder = unsafe { item.GetUInt32(&ATTRIBUTES) }
        .ok()
        .map(|attributes| attributes & FILE_ATTRIBUTE_DIRECTORY != 0);
    Ok(BinItem {
        identity,
        name,
        original_folder,
        bytes,
        folder,
    })
}

fn apartment() -> io::Result<Apartment> {
    if !crate::Core::catalog::user_access_active() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
        .ok()
        .map_err(com_error)?;
    Ok(Apartment)
}

fn enumerate<T>(stop: &AtomicBool, retain: impl Fn(IShellItem) -> T) -> io::Result<BinSnapshot<T>> {
    let check = || -> io::Result<()> {
        if stop.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    };
    check()?;
    let before = super::recycle_bin_totals()?;
    let bin: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) }
            .map_err(com_error)?;
    let iter: IEnumShellItems =
        unsafe { bin.BindToHandler(None, &BHID_EnumItems) }.map_err(com_error)?;
    let mut rows = Vec::new();
    loop {
        check()?;
        let mut slot = [None];
        let mut fetched = 0;
        // The Rust projection treats S_FALSE as success. Only an empty fetch
        // indicates the end. Never turn an enumeration failure into a partial list.
        unsafe { iter.Next(&mut slot, Some(&mut fetched)) }.map_err(com_error)?;
        match (fetched, slot[0].take()) {
            (0, None) => break,
            (1, Some(item)) => rows.push((describe(&item)?, retain(item))),
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
    }
    check()?;
    if before != super::recycle_bin_totals()? || before.1 != rows.len() as u64 {
        return Err(io::Error::other(
            "The Recycle Bin changed or Windows could not list every item. Close and reopen the row to refresh it.",
        ));
    }
    Ok(BinSnapshot {
        items: rows,
        bytes: before.0,
    })
}

pub fn bin_items(stop: &AtomicBool) -> io::Result<(Vec<BinItem>, (u64, u64))> {
    let _apartment = apartment()?;
    let snapshot = enumerate(stop, |_| ())?;
    let totals = (snapshot.bytes, snapshot.items.len() as u64);
    Ok((
        snapshot.items.into_iter().map(|(row, ())| row).collect(),
        totals,
    ))
}

fn operation() -> io::Result<IFileOperation> {
    let op: IFileOperation =
        unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER) }
            .map_err(com_error)?;
    unsafe {
        op.SetOperationFlags(
            FOF_NO_CONNECTED_ELEMENTS
                | FOFX_EARLYFAILURE
                | FOF_NOERRORUI
                | FOF_NOCONFIRMATION
                | FOF_SILENT,
        )
    }
    .map_err(com_error)?;
    Ok(op)
}

/// Queue only live virtual items after preflight. Set flags explicitly to avoid
/// default undo semantics and disable connected-file grouping (e.g. HTML assets).
/// A stop request before `PerformOperations` releases the queue unsubmitted.
fn remove_items(targets: &[&IShellItem], stopped: &dyn Fn() -> bool) -> Handoff {
    let op = match operation() {
        Ok(op) => op,
        Err(e) => return Handoff::Attempted(Err(e)),
    };
    submit_batch(
        targets,
        stopped,
        |item| unsafe { op.DeleteItem(item, None) }.map_err(com_error),
        || unsafe {
            let result = op.PerformOperations();
            let aborted = op.GetAnyOperationsAborted();
            result.map_err(com_error)?;
            if aborted.map_err(com_error)?.as_bool() {
                return Err(io::Error::other(
                    "Windows stopped the cleanup. Some items may have been deleted. Scan again.",
                ));
            }
            Ok(())
        },
    )
}

/// A fresh worker apartment owns all Shell references until verification ends.
/// Neither this path nor the preview ever reconstructs a filesystem path.
/// `stop` is the cleanup's stop request, honoured until submission.
pub fn delete_bin_items(selected: &[BinItem], stop: &AtomicBool) -> io::Result<BinRemoval> {
    let _apartment = apartment()?;
    checked_bin_delete(
        selected,
        stop,
        |flag| enumerate(flag, std::convert::identity),
        remove_items,
    )
}
