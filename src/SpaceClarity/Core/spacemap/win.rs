//! Read-only Windows inventory. Directory records are fetched from the
//! verified handle so changes to a parent path cannot redirect enumeration.
use super::{Access, DirGuard, Entry, Gap, MapEntry, cloud_placeholder, invalid_directory};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    io,
    mem::{MaybeUninit, offset_of},
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::{
    Foundation::ERROR_NO_MORE_FILES,
    Globalization::{CSTR_EQUAL, CompareStringOrdinal},
    Storage::FileSystem::*,
    System::SystemServices::{
        IO_REPARSE_TAG_APPEXECLINK, IO_REPARSE_TAG_CLOUD, IO_REPARSE_TAG_CLOUD_MASK,
        IO_REPARSE_TAG_FILE_PLACEHOLDER, IO_REPARSE_TAG_ONEDRIVE, IO_REPARSE_TAG_STORAGE_SYNC,
    },
};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Identity {
    volume: u32,
    pub(super) index: u64,
    birth: u64,
    tag: u32,
}

pub(super) fn open(path: &Path, mode: Access) -> io::Result<(File, Identity)> {
    let mut flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let mut share = FILE_SHARE_READ;
    let mut rights = FILE_READ_ATTRIBUTES | FILE_TRAVERSE;
    if mode != Access::Strict {
        // FILE_TRAVERSE participates in Windows share checking. A handle
        // requesting only attributes would not prevent a delete/rename.
        share |= FILE_SHARE_WRITE;
        flags |= FILE_FLAG_OPEN_NO_RECALL;
    }
    if mode == Access::RecycleRoot {
        // The Shell may already hold DELETE access during PreDeleteItem.
        // Keep the usual path/identity checks and deny data writers.
        share = FILE_SHARE_READ | FILE_SHARE_DELETE;
    }
    if matches!(mode, Access::Enumerate | Access::RecycleRoot) {
        rights |= FILE_LIST_DIRECTORY;
    }
    // Listing a directory needs LIST_DIRECTORY, which also participates
    // in share checks. Avoid requiring an extra, unrelated traverse grant.
    let list = FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY;
    if mode == Access::MapList {
        rights = list;
    }
    let attempt = |access| {
        OpenOptions::new()
            .access_mode(access)
            .share_mode(share)
            .custom_flags(flags)
            .open(path)
    };
    let file = match attempt(rights) {
        Err(e) if mode == Access::MapParent && e.kind() == io::ErrorKind::PermissionDenied => {
            attempt(list)?
        }
        result => result?,
    };
    let id = identity(&file, mode, path)?;
    if mode != Access::Strict {
        verify_read_path(&file, path)?;
    }
    Ok((file, id))
}

// Only standard Cloud Files tags without offline/recall flags may be
// enumerated. A pin request alone does not establish local availability.
fn local_cloud(attrs: u32, tag: u32) -> bool {
    attrs & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)
        == FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT
        && attrs & (FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_UNPINNED) == 0
        && !cloud_placeholder(attrs)
        && tag & !IO_REPARSE_TAG_CLOUD_MASK == IO_REPARSE_TAG_CLOUD
}

fn checked_cloud_tag(file: &File, attrs: u32) -> io::Result<u32> {
    let mut raw = MaybeUninit::<FILE_ATTRIBUTE_TAG_INFO>::uninit();
    // SAFETY: the live handle and correctly sized output belong to this call.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            raw.as_mut_ptr().cast(),
            size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the file system initialised the tag record on success.
    let info = unsafe { raw.assume_init() };
    if !local_cloud(attrs, info.ReparseTag) || !local_cloud(info.FileAttributes, info.ReparseTag) {
        return Err(invalid_directory());
    }
    Ok(info.ReparseTag)
}

fn candidate_root(path: &Path, mode: Access) -> bool {
    matches!(mode, Access::Read | Access::MapParent | Access::MapList)
        && path.to_str().and_then(super::drive_root).is_some()
}

// The FAT family may identify its volume root with file index zero. Only
// a pinned, verified drive root gets this exception. Re-read the filesystem
// type and serial on the same handle rather than trusting a drive letter.
fn fat_root(file: &File, path: &Path, mode: Access, volume: u32) -> io::Result<bool> {
    if !candidate_root(path, mode) {
        return Ok(false);
    }
    use std::ptr::null_mut;
    let mut fs_name = [0u16; 32];
    let mut serial = 0u32;
    // SAFETY: the handle is borrowed, the serial and name buffer are writable,
    // and all unrequested outputs are null.
    if unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            null_mut(),
            0,
            &mut serial,
            null_mut(),
            null_mut(),
            fs_name.as_mut_ptr(),
            fs_name.len() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let end = fs_name
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(fs_name.len());
    let name = String::from_utf16_lossy(&fs_name[..end]);
    if serial != volume
        || !["FAT", "FAT32", "exFAT"]
            .iter()
            .any(|fs| name.eq_ignore_ascii_case(fs))
    {
        return Ok(false);
    }
    verify_read_path(file, path)?;
    Ok(true)
}

pub(super) fn identity(file: &File, mode: Access, path: &Path) -> io::Result<Identity> {
    let mut raw = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the File owns the handle and the output has the API's exact layout.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), raw.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: GetFileInformationByHandle initialized the output on success.
    let info = unsafe { raw.assume_init() };
    let attrs = info.dwFileAttributes;
    if attrs & FILE_ATTRIBUTE_DIRECTORY == 0
        || attrs & FILE_ATTRIBUTE_DEVICE != 0
        || (mode != Access::Strict && cloud_placeholder(attrs))
    {
        return Err(invalid_directory());
    }
    let tag = if attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
        0
    } else if matches!(mode, Access::MapList | Access::MapParent) {
        checked_cloud_tag(file, attrs)?
    } else {
        return Err(invalid_directory());
    };
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if mode != Access::Strict
        && index == 0
        && (tag != 0 || !fat_root(file, path, mode, info.dwVolumeSerialNumber)?)
    {
        return Err(io::Error::other("Directory has no stable file identifier"));
    }
    let created = info.ftCreationTime;
    Ok(Identity {
        volume: info.dwVolumeSerialNumber,
        tag,
        index,
        birth: (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime),
    })
}

// Compare UTF-16 ordinally, including unpaired surrogates. Only normalize the
// ordinary and verbatim forms of the same drive or UNC path, never links.
fn comparable(path: &Path) -> io::Result<Vec<u16>> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(invalid_directory());
    };
    let mut result = match prefix.kind() {
        Prefix::Disk(d) | Prefix::VerbatimDisk(d) => vec![u16::from(d), b':' as u16],
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            let mut unc = vec![b'\\' as u16; 2];
            unc.extend(server.encode_wide());
            unc.push(b'\\' as u16);
            unc.extend(share.encode_wide());
            unc
        }
        _ => return Err(invalid_directory()),
    };
    if parts.next() != Some(Component::RootDir) {
        return Err(invalid_directory());
    }
    for item in parts {
        let Component::Normal(name) = item else {
            return Err(invalid_directory());
        };
        result.push(b'\\' as u16);
        result.extend(name.encode_wide());
    }
    Ok(result)
}

pub(crate) fn verify_read_path(file: &File, expected: &Path) -> io::Result<()> {
    let mut buf = vec![0u16; 512];
    let used = loop {
        // SAFETY: the buffer is writable for exactly the passed number of
        // UTF-16 units and the File remains open throughout the call.
        let len = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        if len < buf.len() {
            break len;
        }
        if len > 32_768 || buf.len() >= 32_768 {
            return Err(invalid_directory());
        }
        buf.resize(len.max(buf.len() + 1), 0);
    };
    let actual = comparable(Path::new(&OsString::from_wide(&buf[..used])))?;
    let desired = comparable(expected)?;
    if actual.len() != desired.len() {
        return Err(invalid_directory());
    }
    let count = actual.len() as i32;
    // SAFETY: both slices have count readable UTF-16 units. The final 1
    // requests Windows ordinal case folding without lossy Unicode conversion.
    if unsafe { CompareStringOrdinal(actual.as_ptr(), count, desired.as_ptr(), count, 1) }
        != CSTR_EQUAL
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Opened path does not match the requested location",
        ));
    }
    Ok(())
}

pub(super) struct Cursor {
    // The Win32 output must be aligned to eight bytes. Limit each active
    // directory to one page, regardless of how many children it has.
    page: Box<[u64]>,
    offset: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Listing {
    Strict,
    Inventory,
    Map,
}

impl Cursor {
    pub(super) fn new() -> Self {
        Self {
            page: vec![0; 1024].into_boxed_slice(),
            offset: None,
        }
    }

    pub(super) fn next(&mut self, guard: &DirGuard) -> io::Result<Option<Entry>> {
        // Other inventory consumers must never acquire map-only entries as
        // normal files, even if more metadata cases are added in the future.
        Ok(self.read(guard, Listing::Strict)?.map(strict_entry))
    }

    pub(super) fn next_map(&mut self, guard: &DirGuard) -> io::Result<Option<MapEntry>> {
        self.read(guard, Listing::Map)
    }

    pub(super) fn next_inventory(&mut self, guard: &DirGuard) -> io::Result<Option<MapEntry>> {
        self.read(guard, Listing::Inventory)
    }

    fn read(&mut self, guard: &DirGuard, mode: Listing) -> io::Result<Option<MapEntry>> {
        loop {
            let bytes = std::mem::size_of_val(&*self.page);
            let offset = if let Some(offset) = self.offset {
                offset
            } else {
                // SAFETY: this handle has FILE_LIST_DIRECTORY access. The
                // initialized and aligned page is writable for the stated size.
                if unsafe {
                    GetFileInformationByHandleEx(
                        guard.handle.as_raw_handle(),
                        FileIdBothDirectoryInfo,
                        self.page.as_mut_ptr().cast(),
                        bytes as u32,
                    )
                } == 0
                {
                    let err = io::Error::last_os_error();
                    return if err.raw_os_error() == Some(ERROR_NO_MORE_FILES as i32) {
                        Ok(None)
                    } else {
                        Err(err)
                    };
                }
                0
            };
            let (next, header, name) = record(&self.page, offset)?;
            self.offset = next;
            if name == [46] || name == [46, 46] {
                continue;
            }
            let attrs = header.FileAttributes;
            if mode == Listing::Strict && special(attrs) {
                return Ok(Some(MapEntry::Normal(Entry::Skipped)));
            }
            let leaf = OsString::from_wide(name);
            let mut parts = Path::new(&leaf).components();
            if !matches!(parts.next(), Some(Component::Normal(n)) if n == leaf)
                || parts.next().is_some()
            {
                return Err(invalid_directory());
            }
            let path = guard.path.join(leaf);
            if mode == Listing::Inventory && special(attrs) {
                return Ok(Some(inventory_special(path, guard.id.volume, header)));
            }
            return Ok(Some(classify(path, guard.id.volume, header)));
        }
    }
}

// Retain names and causes without granting the app scanner Disk Atlas's
// permission to walk locally available cloud directories.
fn inventory_special(path: PathBuf, volume: u32, info: &FILE_ID_BOTH_DIR_INFO) -> MapEntry {
    match classify(path.clone(), volume, info) {
        MapEntry::Normal(_) => MapEntry::Unavailable(path, Gap::Cloud),
        other => other,
    }
}

fn special(attrs: u32) -> bool {
    attrs & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE) != 0 || cloud_placeholder(attrs)
}

fn strict_entry(entry: MapEntry) -> Entry {
    match entry {
        MapEntry::Normal(entry) => entry,
        _ => Entry::Skipped,
    }
}

// Only directory records feed this classifier. Never open the leaf, resolve
// its target, or ask a sync provider to fetch its content to measure its size.
fn classify(path: PathBuf, volume: u32, info: &FILE_ID_BOTH_DIR_INFO) -> MapEntry {
    let attrs = info.FileAttributes;
    if attrs & FILE_ATTRIBUTE_DEVICE != 0 {
        return MapEntry::Unavailable(path, Gap::Device);
    }
    // MS-FSCC FileIdBothDirectoryInformation and MS-FSA specify that EaSize
    // holds the reparse tag only when FILE_ATTRIBUTE_REPARSE_POINT is set.
    // The name-surrogate bit covers junctions, mount points and symlinks.
    const NAME_SURROGATE: u32 = 0x2000_0000;
    let tag = if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        info.EaSize
    } else {
        0
    };
    if tag & NAME_SURROGATE != 0 || tag == IO_REPARSE_TAG_APPEXECLINK {
        return MapEntry::Reference(path);
    }
    if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
        // The shared cursor filtered all reparse points before this classifier.
        // The map will check both the directory ID and live tag on its handle.
        if local_cloud(attrs, tag) {
            return MapEntry::Normal(Entry::Directory(path, Some(info.FileId as u64)));
        }
        if cloud_placeholder(attrs)
            || tag & !IO_REPARSE_TAG_CLOUD_MASK == IO_REPARSE_TAG_CLOUD
            || matches!(
                tag,
                IO_REPARSE_TAG_FILE_PLACEHOLDER
                    | IO_REPARSE_TAG_ONEDRIVE
                    | IO_REPARSE_TAG_STORAGE_SYNC
            )
        {
            return MapEntry::Unavailable(path, Gap::Cloud);
        }
        if attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return MapEntry::Unavailable(path, Gap::Other);
        }
        return MapEntry::Normal(Entry::Directory(path, Some(info.FileId as u64)));
    }
    let Ok(bytes) = u64::try_from(info.EndOfFile) else {
        return MapEntry::Unavailable(path, Gap::Unreadable);
    };
    if special(attrs) {
        return MapEntry::Metadata(path, bytes);
    }
    MapEntry::Normal(Entry::File(
        path,
        bytes,
        (u64::from(volume), info.FileId as u64),
        info.LastWriteTime as u64,
    ))
}

fn record(
    page: &[u64],
    offset: usize,
) -> io::Result<(Option<usize>, &FILE_ID_BOTH_DIR_INFO, &[u16])> {
    let len = std::mem::size_of_val(page);
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid directory enumeration record",
        )
    };
    if !offset.is_multiple_of(8)
        || offset
            .checked_add(size_of::<FILE_ID_BOTH_DIR_INFO>())
            .is_none_or(|end| end > len)
    {
        return Err(invalid());
    }
    // SAFETY: the offset is aligned, the complete fixed-size header is
    // within the initialized page, and all header fields are integer types.
    let header = unsafe {
        &*page
            .as_ptr()
            .cast::<u8>()
            .add(offset)
            .cast::<FILE_ID_BOTH_DIR_INFO>()
    };
    let next = if header.NextEntryOffset == 0 {
        None
    } else {
        let n = offset
            .checked_add(header.NextEntryOffset as usize)
            .ok_or_else(invalid)?;
        if n >= len || !n.is_multiple_of(8) {
            return Err(invalid());
        }
        Some(n)
    };
    let start = offset + offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
    let size = header.FileNameLength as usize;
    if size == 0
        || !size.is_multiple_of(2)
        || start
            .checked_add(size)
            .is_none_or(|end| end > next.unwrap_or(len))
    {
        return Err(invalid());
    }
    // SAFETY: the counted UTF-16 sequence is aligned and lies wholly within
    // this record. The returned borrow cannot outlive the underlying page.
    let name = unsafe {
        std::slice::from_raw_parts(
            page.as_ptr().cast::<u8>().add(start).cast::<u16>(),
            size / 2,
        )
    };
    Ok((next, header, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_drive_roots_with_read_or_map_access_can_use_zero_index() {
        for mode in [Access::MapList, Access::MapParent, Access::Read] {
            assert!(candidate_root(Path::new(r"F:\"), mode));
            assert!(candidate_root(Path::new(r"\\?\F:\"), mode));
            for path in [
                r"F:",
                r"F:\folder",
                r"F:\..\",
                r"\\server\share\",
                r"\\?\F:\child",
            ] {
                assert!(!candidate_root(Path::new(path), mode));
            }
        }
        for mode in [
            Access::Strict,
            Access::Recheck,
            Access::RecycleRoot,
            Access::Enumerate,
        ] {
            assert!(!candidate_root(Path::new(r"F:\"), mode));
        }
    }

    fn mapped(attrs: u32, tag: u32, size: i64) -> MapEntry {
        let header = FILE_ID_BOTH_DIR_INFO {
            FileAttributes: attrs,
            EaSize: tag,
            EndOfFile: size,
            FileId: 42,
            ..Default::default()
        };
        classify(PathBuf::from(r"C:\fixture"), 55, &header)
    }

    #[test]
    fn app_inventory_reports_special_paths_without_following_them() {
        use windows_sys::Win32::System::SystemServices::{
            IO_REPARSE_TAG_CLOUD_F, IO_REPARSE_TAG_SYMLINK,
        };
        let path = PathBuf::from(r"C:\fixture\entry");
        let mut info = FILE_ID_BOTH_DIR_INFO {
            FileAttributes: FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY,
            EaSize: IO_REPARSE_TAG_SYMLINK,
            FileId: 42,
            ..Default::default()
        };
        assert!(
            matches!(inventory_special(path.clone(), 55, &info), MapEntry::Reference(p) if p == path)
        );
        info.EaSize = IO_REPARSE_TAG_CLOUD_F;
        assert!(
            matches!(inventory_special(path.clone(), 55, &info), MapEntry::Unavailable(p, Gap::Cloud) if p == path)
        );
    }

    #[test]
    fn sparse_and_hidden_files_keep_their_lengths_and_ignore_ordinary_ea_sizes() {
        use windows_sys::Win32::System::SystemServices::IO_REPARSE_TAG_SYMLINK;
        let attrs = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_SPARSE_FILE;
        assert!(matches!(
            mapped(attrs, IO_REPARSE_TAG_SYMLINK, 1 << 42),
            MapEntry::Normal(Entry::File(_, n, (55, 42), _)) if n == 1 << 42
        ));
        assert!(matches!(
            mapped(FILE_ATTRIBUTE_DIRECTORY, IO_REPARSE_TAG_CLOUD, 0),
            MapEntry::Normal(Entry::Directory(_, Some(42)))
        ));
    }

    #[test]
    fn nominal_lengths_are_map_only_and_never_turn_reparse_directories_into_children() {
        use windows_sys::Win32::System::SystemServices::{
            IO_REPARSE_TAG_CLOUD_F, IO_REPARSE_TAG_WOF,
        };
        let rp = FILE_ATTRIBUTE_REPARSE_POINT;
        for (attrs, tag) in [
            (rp, IO_REPARSE_TAG_CLOUD_F),
            (rp, IO_REPARSE_TAG_WOF),
            (FILE_ATTRIBUTE_OFFLINE, 0),
            (FILE_ATTRIBUTE_RECALL_ON_OPEN, 0),
            (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, 0),
        ] {
            assert!(matches!(mapped(attrs, tag, 73), MapEntry::Metadata(_, 73)));
            assert!(matches!(
                strict_entry(mapped(attrs, tag, 73)),
                Entry::Skipped
            ));
        }
        let dir = rp | FILE_ATTRIBUTE_DIRECTORY;
        assert!(matches!(
            mapped(dir, IO_REPARSE_TAG_CLOUD_F, 0),
            MapEntry::Normal(Entry::Directory(_, Some(42)))
        ));
        for flag in [
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_UNPINNED,
        ] {
            assert!(matches!(
                mapped(dir | flag, IO_REPARSE_TAG_CLOUD_F, 0),
                MapEntry::Unavailable(_, Gap::Cloud)
            ));
        }
        assert!(!local_cloud(dir, IO_REPARSE_TAG_WOF));
        assert!(matches!(
            mapped(dir, 0, 0),
            MapEntry::Unavailable(_, Gap::Other)
        ));
        assert!(matches!(
            mapped(FILE_ATTRIBUTE_DEVICE, 0, 100),
            MapEntry::Unavailable(_, Gap::Device)
        ));
        assert!(matches!(
            mapped(FILE_ATTRIBUTE_OFFLINE, 0, -1),
            MapEntry::Unavailable(_, Gap::Unreadable)
        ));
    }

    #[test]
    fn references_cannot_duplicate_target_bytes_or_escape_into_other_inventories() {
        use windows_sys::Win32::System::SystemServices::{
            IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK,
        };
        for tag in [
            IO_REPARSE_TAG_SYMLINK,
            IO_REPARSE_TAG_MOUNT_POINT,
            IO_REPARSE_TAG_APPEXECLINK,
        ] {
            for attrs in [0, FILE_ATTRIBUTE_DIRECTORY] {
                let attrs = attrs | FILE_ATTRIBUTE_REPARSE_POINT;
                assert!(matches!(mapped(attrs, tag, 123), MapEntry::Reference(_)));
                assert!(matches!(
                    strict_entry(mapped(attrs, tag, 123)),
                    Entry::Skipped
                ));
            }
        }
    }

    /// Exercise the byte offsets used by the variable-length Windows records
    /// without assuming a specific field layout in the installed bindings.
    #[test]
    fn validates_record_boundaries_and_utf16_lengths() {
        fn set(page: &mut [u64], at: usize, value: u32) {
            let word = &mut page[at / 8];
            let shift = (at % 8) * 8;
            *word = (*word & !(u64::from(u32::MAX) << shift)) | (u64::from(value) << shift);
        }
        let mut page = [0u64; 32];
        let length = offset_of!(FILE_ID_BOTH_DIR_INFO, FileNameLength);
        let name = offset_of!(FILE_ID_BOTH_DIR_INFO, FileName);
        assert!(record(&page, 0).is_err());
        set(&mut page, length, 2);
        set(&mut page, name, u32::from(b'A'));
        assert_eq!(record(&page, 0).unwrap().2, [u16::from(b'A')]);
        assert!(record(&page, 1).is_err());
        assert!(record(&page, usize::MAX - 7).is_err());
        set(&mut page, length, 3);
        assert!(record(&page, 0).is_err());
        set(&mut page, length, u32::MAX - 1);
        assert!(record(&page, 0).is_err());
        set(&mut page, length, 2);
        set(
            &mut page,
            offset_of!(FILE_ID_BOTH_DIR_INFO, NextEntryOffset),
            8,
        );
        assert!(record(&page, 0).is_err());
    }

    #[test]
    fn comparable_accepts_verbatim_spelling_but_not_parent_traversal() {
        assert_eq!(
            comparable(Path::new(r"\\?\C:\Users\Desktop")).unwrap(),
            comparable(Path::new("C:/Users/Desktop/")).unwrap()
        );
        assert!(comparable(Path::new(r"C:\Users\..\Windows")).is_err());
        assert!(comparable(Path::new(r"C:relative")).is_err());
    }
}
