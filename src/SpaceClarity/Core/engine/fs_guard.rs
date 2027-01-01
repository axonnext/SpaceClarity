//! Object identity and directory guards used during both scan and cleanup.
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path};
use std::time::SystemTime;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Identity {
    volume: u64,
    index: u64,
    birth: u64,
}

impl Identity {
    /// Only files on the same volume can become one.
    pub(super) fn beside(&self, other: &Self) -> bool {
        self.volume == other.volume
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub id: Identity,
    pub directory: bool,
    pub readonly: bool,
    #[cfg(windows)]
    pub attributes: u32,
    #[cfg(windows)]
    pub created: Option<SystemTime>,
    pub bytes: u64,
    pub modified: SystemTime,
}

#[derive(Clone, Copy)]
pub(super) enum Access {
    Inventory,
    /// A long-lived cleanup pin allows saves inside the directory while
    /// denying deletion and renaming of the directory itself.
    GuardAncestor,
    /// Short, path-based Shell handoffs and target writer checks.
    #[cfg(windows)]
    Handoff,
    Delete,
    /// A Windows cleanup candidate must allow an exclusive open.
    DeleteWindows,
    /// Only for a read-only regular cache file explicitly approved by the user.
    DeleteReadonlyCache,
    Recycle,
    /// The same for a folder that goes to the Recycle Bin as one item, and for
    /// everything in it. Read-only items are complete there, and come back
    /// with the folder.
    Along,
    /// Read the contents while other programs go on using the file.
    Compare,
    /// The same for a file that can have several names.
    Twin,
    /// Read the contents of a file that can have several names. Until the
    /// handle is closed, it can't be changed, renamed or deleted.
    Keep,
    /// The same, but the file can get another name.
    Link,
    /// Have Windows store the contents in another way. Other programs can
    /// only read the file meanwhile. Windows unpacks a compressed file as soon
    /// as it is opened for writing, so this never asks for that.
    Repack,
    /// The same for the standard compression of NTFS, which stays when a
    /// program writes. Windows only changes it for one that may.
    Rewrite,
}

impl Access {
    /// Whether a file with several names is fine. Only its contents are
    /// needed then, so nothing happens to its other names.
    fn any_name(self) -> bool {
        matches!(self, Self::Twin | Self::Keep | Self::Link)
    }
}

fn rejected(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

/// DOS strips spaces before the first extension when parsing a device name.
/// The original path (including non-Unicode data) is always opened unchanged.
pub(crate) fn is_dos_device(name: &std::ffi::OsStr) -> bool {
    let name = name.to_string_lossy();
    let stem = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) || ["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

pub(crate) fn regular_absolute(path: &Path) -> bool {
    if !path.is_absolute()
        || path
            .components()
            .any(|item| matches!(item, Component::ParentDir))
    {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
        {
            return false;
        }
        // Never let DOS device aliases, alternate streams, or name trimming
        // change what the operating system opens.
        for part in path.components() {
            if let Component::Normal(name) = part {
                let s = name.to_string_lossy();
                if s.ends_with([' ', '.'])
                    || s.contains([':', '/', '\\', '\0'])
                    || is_dos_device(name)
                {
                    return false;
                }
            }
        }
    }
    true
}

#[cfg(windows)]
pub(super) fn open(path: &Path, access: Access) -> io::Result<(File, Stamp)> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::*;
    let (rights, share) = match access {
        Access::Inventory => (
            FILE_READ_ATTRIBUTES,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        ),
        Access::GuardAncestor => (
            FILE_READ_ATTRIBUTES | FILE_TRAVERSE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        ),
        Access::Handoff => (FILE_READ_ATTRIBUTES | FILE_TRAVERSE, FILE_SHARE_READ),
        Access::DeleteWindows => (FILE_READ_ATTRIBUTES | DELETE, 0),
        Access::Delete | Access::DeleteReadonlyCache => {
            (FILE_READ_ATTRIBUTES | DELETE, FILE_SHARE_READ)
        }
        Access::Recycle | Access::Along | Access::Link => (
            FILE_READ_ATTRIBUTES | FILE_READ_DATA,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
        ),
        Access::Compare | Access::Twin => (
            FILE_READ_ATTRIBUTES | FILE_READ_DATA,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        ),
        Access::Keep => (FILE_READ_ATTRIBUTES | FILE_READ_DATA, FILE_SHARE_READ),
        Access::Repack => (
            FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | FILE_READ_DATA,
            FILE_SHARE_READ,
        ),
        Access::Rewrite => (
            FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | FILE_READ_DATA | FILE_WRITE_DATA,
            FILE_SHARE_READ,
        ),
    };
    let file = fs::OpenOptions::new()
        .access_mode(rights)
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let stamp = file_stamp(&file, access)?;
    if !matches!(access, Access::Handoff) {
        // A shared directory pin permits ordinary writers. Check the actual
        // opened path even for final deletion and recycling handles.
        crate::Core::spacemap::verify_read_path(&file, path)?;
    }
    Ok((file, stamp))
}

#[cfg(windows)]
fn file_stamp(file: &File, access: Access) -> io::Result<Stamp> {
    use std::mem::MaybeUninit;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut info = MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: the File owns a live handle and the API initializes the full output on success.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let info = unsafe { info.assume_init() };
    let directory = info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
    if info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DEVICE) != 0
        || (!directory && info.nNumberOfLinks != 1 && !access.any_name())
    {
        return Err(rejected("Linked, special, or multiply linked object"));
    }
    // Ordinary deletion and recycling never override read-only protection.
    if matches!(
        access,
        Access::Delete | Access::DeleteWindows | Access::Recycle
    ) && info.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0
    {
        return Err(rejected("Read-only item"));
    }
    if matches!(access, Access::DeleteReadonlyCache)
        && (directory
            || info.dwFileAttributes & FILE_ATTRIBUTE_READONLY == 0
            || !cache_attributes(info.dwFileAttributes))
    {
        return Err(rejected("Expected a read-only regular cache file"));
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if index == 0 {
        return Err(rejected(
            "Filesystem did not supply a stable file identifier",
        ));
    }
    let created = info.ftCreationTime;
    let meta = file.metadata()?;
    let birth = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    Ok(Stamp {
        id: Identity {
            volume: info.dwVolumeSerialNumber.into(),
            index,
            birth,
        },
        directory,
        readonly: info.dwFileAttributes & FILE_ATTRIBUTE_READONLY != 0,
        attributes: info.dwFileAttributes,
        bytes: (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow),
        created: meta.created().ok().filter(|_| birth != 0),
        modified: meta.modified()?,
    })
}

#[cfg(windows)]
fn cache_attributes(attributes: u32) -> bool {
    use windows_sys::Win32::Storage::FileSystem::*;
    attributes
        & (FILE_ATTRIBUTE_SYSTEM
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        == 0
}

impl Stamp {
    /// System and cloud attributes are independent of the read-only bit.
    /// Keep managed discovery observational even for protected OS files.
    pub(super) fn cleanup_allowed(&self) -> bool {
        #[cfg(windows)]
        return cache_attributes(self.attributes);
        #[cfg(not(windows))]
        true
    }

    /// Whether this is a file that Explorer keeps in people's own folders.
    /// Windows marks these as its own, but they belong to the folder.
    pub(super) fn explorer_file(&self, path: &Path) -> bool {
        const NAMES: [&str; 4] = [
            "desktop.ini",
            "Thumbs.db",
            "ehthumbs.db",
            "ehthumbs_vista.db",
        ];
        let name = path.file_name().unwrap_or_default();
        if self.directory || !NAMES.iter().any(|known| name.eq_ignore_ascii_case(known)) {
            return false;
        }
        #[cfg(windows)]
        return cache_attributes(
            self.attributes & !windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_SYSTEM,
        );
        #[cfg(not(windows))]
        true
    }

    pub(super) fn readonly_cache_file(&self) -> bool {
        if self.directory || !self.readonly {
            return false;
        }
        self.cleanup_allowed()
    }
}

#[cfg(unix)]
pub(super) fn open(path: &Path, access: Access) -> io::Result<(File, Stamp)> {
    use std::os::unix::fs::MetadataExt;
    if matches!(access, Access::DeleteReadonlyCache) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Read-only cleanup requires Windows",
        ));
    }
    let before = fs::symlink_metadata(path)?;
    if before.is_symlink()
        || (!before.is_dir() && (!before.is_file() || (before.nlink() != 1 && !access.any_name())))
    {
        return Err(rejected("Linked or special object"));
    }
    let file = File::open(path)?;
    let meta = file.metadata()?;
    if matches!(
        access,
        Access::Delete | Access::DeleteWindows | Access::Recycle
    ) && meta.permissions().readonly()
    {
        return Err(rejected("Read-only item"));
    }
    if before.dev() != meta.dev() || before.ino() != meta.ino() {
        return Err(rejected("Object changed while opening it"));
    }
    Ok((
        file,
        Stamp {
            id: Identity {
                volume: meta.dev(),
                index: meta.ino(),
                birth: 0,
            },
            directory: meta.is_dir(),
            readonly: meta.permissions().readonly(),
            bytes: meta.len(),
            modified: meta.modified()?,
        },
    ))
}

/// Read timestamps and attributes from the object listed by a held directory
/// cursor. A path that now names a different object cannot supply its metadata.
pub(crate) fn enumerated_metadata(
    entry: &crate::Core::spacemap::Entry,
) -> io::Result<fs::Metadata> {
    open_enumerated(entry).map(|(_, _, metadata)| metadata)
}

pub(super) fn open_enumerated(
    entry: &crate::Core::spacemap::Entry,
) -> io::Result<(File, Stamp, fs::Metadata)> {
    open_entry(entry, Access::Inventory)
}

/// Open a listed file to compare its contents with another one's. Also tells
/// whether it has other names.
pub(super) fn open_twin(entry: &crate::Core::spacemap::Entry) -> io::Result<(File, Stamp, bool)> {
    let (file, stamp, _) = open_entry(entry, Access::Twin)?;
    let linked = names(&file)? > 1;
    Ok((file, stamp, linked))
}

/// Windows can give a file the creation date of the one whose name it takes.
/// Put its own back.
#[cfg(windows)]
pub(super) fn keep_birth(file: &File, path: &Path, before: &Stamp) {
    use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::*;
    let Some(created) = before.created else {
        return;
    };
    if restamp(file, path).is_ok_and(|now| now.created != before.created)
        && let Ok(file) = fs::OpenOptions::new()
            .access_mode(FILE_WRITE_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    {
        // It isn't worth failing for.
        let _ = file.set_times(fs::FileTimes::new().set_created(created));
    }
}

#[cfg(unix)]
pub(super) fn keep_birth(_: &File, _: &Path, _: &Stamp) {}

/// Whether a file has other names.
pub(super) fn linked(path: &Path) -> bool {
    let opened = open(path, Access::Twin);
    opened.is_ok_and(|(file, stamp)| !stamp.directory && names(&file).is_ok_and(|names| names > 1))
}

/// How many names a file has.
#[cfg(windows)]
fn names(file: &File) -> io::Result<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: the live handle and sized output match FileStandardInfo.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStandardInfo,
            (&mut info as *mut FILE_STANDARD_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(info.NumberOfLinks.into())
}

#[cfg(unix)]
fn names(file: &File) -> io::Result<u64> {
    Ok(std::os::unix::fs::MetadataExt::nlink(&file.metadata()?))
}

/// Open a listed file to have Windows store it in another way, or to see what
/// that would do. Files that belong to Windows, and ones that are only in the
/// cloud, are refused.
pub(super) fn open_ordinary(
    entry: &crate::Core::spacemap::Entry,
    access: Access,
) -> io::Result<(File, Stamp)> {
    let (file, stamp, _) = open_entry(entry, access)?;
    if stamp.directory || !stamp.cleanup_allowed() {
        return Err(rejected("Expected an ordinary file"));
    }
    Ok((file, stamp))
}

/// Look at an open file again.
pub(super) fn restamp(file: &File, path: &Path) -> io::Result<Stamp> {
    #[cfg(windows)]
    {
        let _ = path;
        file_stamp(file, Access::Twin)
    }
    #[cfg(unix)]
    {
        let (now, stamp) = open(path, Access::Twin)?;
        // Closing the second handle leaves the first one open.
        drop(now);
        let _ = file;
        Ok(stamp)
    }
}

fn open_entry(
    entry: &crate::Core::spacemap::Entry,
    access: Access,
) -> io::Result<(File, Stamp, fs::Metadata)> {
    use crate::Core::spacemap::Entry;
    let path = match entry {
        Entry::Directory(path, _) | Entry::File(path, ..) => path,
        Entry::Skipped => return Err(rejected("Skipped directory entry")),
    };
    if !regular_absolute(path) {
        return Err(rejected("Invalid inventory path"));
    }
    let (file, stamp) = open(path, access)?;
    let metadata = file.metadata()?;
    let matches = match entry {
        Entry::Directory(_, expected) => {
            stamp.directory && expected.is_none_or(|id| id == stamp.id.index)
        }
        Entry::File(_, bytes, id, modified) => {
            #[cfg(windows)]
            let write_time = std::os::windows::fs::MetadataExt::last_write_time(&metadata);
            #[cfg(not(windows))]
            let write_time = metadata
                .modified()?
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_or(0, |t| t.as_nanos() as u64);
            !stamp.directory
                && (stamp.id.volume, stamp.id.index) == *id
                && metadata.len() == *bytes
                && write_time == *modified
        }
        Entry::Skipped => false,
    };
    if !matches {
        return Err(rejected("Directory entry changed during discovery"));
    }
    Ok((file, stamp, metadata))
}

/// Measure on the same verified handle as the review. A failed query is
/// unknown, never a reason to use the (possibly sparse) logical length.
#[cfg(windows)]
pub(super) fn allocation(file: &File, stamp: &Stamp) -> Option<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: the live handle and sized output match FileStandardInfo.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStandardInfo,
            (&mut info as *mut FILE_STANDARD_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
        || info.Directory
        || info.DeletePending
        || info.NumberOfLinks != 1
        || u64::try_from(info.EndOfFile).ok()? != stamp.bytes
    {
        return None;
    }
    let allocated = u64::try_from(info.AllocationSize).ok()?;
    if stamp.attributes & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) == 0 {
        return Some(allocated);
    }
    let mut compression = FILE_COMPRESSION_INFO::default();
    // SAFETY: FileCompressionInfo receives a full FILE_COMPRESSION_INFO.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileCompressionInfo,
            (&mut compression as *mut FILE_COMPRESSION_INFO).cast(),
            std::mem::size_of_val(&compression) as u32,
        )
    } == 0
    {
        return None;
    }
    Some(allocated.min(u64::try_from(compression.CompressedFileSize).ok()?))
}

#[cfg(unix)]
pub(super) fn allocation(file: &File, stamp: &Stamp) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.nlink() != 1 || meta.len() != stamp.bytes {
        return None;
    }
    meta.blocks().checked_mul(512)
}

/// Strict pins for path-based Shell handoffs outside the cleanup engine.
#[cfg(windows)]
pub(crate) fn pin_directories(path: &Path) -> io::Result<Vec<File>> {
    pin_chain(path, None, Access::Handoff)
}

/// Pin ancestors from the volume root down, or only the part of the chain
/// below a still-pinned root. Never follow links in intermediate components.
fn pin_chain(path: &Path, held: Option<&Path>, access: Access) -> io::Result<Vec<File>> {
    if !regular_absolute(path) {
        return Err(rejected("Expected an absolute local path"));
    }
    if held.is_some_and(|prefix| !path.starts_with(prefix)) {
        return Err(rejected("Path outside the pinned directory"));
    }
    let mut chain: Vec<_> = path.ancestors().take_while(|p| Some(*p) != held).collect();
    chain.reverse();
    let mut handles = Vec::with_capacity(chain.len());
    for parent in chain {
        let (handle, stamp) = open(parent, access)?;
        if !stamp.directory {
            return Err(rejected("An ancestor is not a directory"));
        }
        handles.push(handle);
    }
    Ok(handles)
}

/// Own the pins together with the path they cover. A caller cannot skip
/// checking a prefix just by supplying an arbitrary trusted path.
pub(super) struct CleanupPins<'a> {
    path: &'a Path,
    handles: Vec<File>,
}

impl<'a> CleanupPins<'a> {
    pub(super) fn new(path: &'a Path) -> io::Result<Self> {
        Ok(Self {
            path,
            handles: pin_chain(path, None, Access::GuardAncestor)?,
        })
    }

    pub(super) fn include_root(&mut self, path: &'a Path) -> io::Result<Stamp> {
        if path.parent() != Some(self.path) || !regular_absolute(path) {
            return Err(rejected("Expected a direct child directory"));
        }
        let (handle, stamp) = open(path, Access::GuardAncestor)?;
        if !stamp.directory {
            return Err(rejected("Expected a directory"));
        }
        // Retain the existing refusal to clean a target with an active
        // directory writer. Never retain this probe during file operations.
        #[cfg(windows)]
        if open(path, Access::Handoff)?.1.id != stamp.id {
            return Err(rejected("Directory changed during access"));
        }
        self.path = path;
        self.handles.push(handle);
        Ok(stamp)
    }

    pub(super) fn below(&self, parent: &Path) -> io::Result<Vec<File>> {
        if self.path == parent {
            return Ok(Vec::new());
        }
        pin_chain(parent, Some(self.path), Access::GuardAncestor)
    }

    pub(super) fn release_root(&mut self, root: &Path) -> io::Result<()> {
        if self.path != root || self.handles.len() < 2 {
            return Err(rejected("Expected the pinned root directory"));
        }
        self.path = self
            .path
            .parent()
            .ok_or_else(|| rejected("Missing parent directory"))?;
        self.handles.pop();
        Ok(())
    }
}

#[cfg(windows)]
pub(crate) fn remove(file: &File, _path: &Path, _directory: bool) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let data = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: the disposition structure matches the information class and the
    // handle refers to the exact object whose identity was verified by caller.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&data as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&data) as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Never change a path's attributes or retry by name. Older Windows versions
/// and filesystems that do not implement this operation simply skip the file.
#[cfg(windows)]
pub(super) fn remove_readonly_cache(file: &File, expected: &Stamp) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    if &file_stamp(file, Access::DeleteReadonlyCache)? != expected {
        return Err(rejected("Read-only cache file changed since scan"));
    }
    let data = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    // SAFETY: File owns the verified handle until this synchronous call returns.
    // The class and input size match FILE_DISPOSITION_INFO_EX exactly.
    let result = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfoEx,
            (&data as *const FILE_DISPOSITION_INFO_EX).cast(),
            std::mem::size_of_val(&data) as u32,
        )
    };
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub(super) fn remove_readonly_cache(_file: &File, _expected: &Stamp) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Read-only cleanup requires Windows",
    ))
}

#[cfg(all(unix, test))]
pub(super) fn remove(_file: &File, path: &Path, directory: bool) -> io::Result<()> {
    if directory {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(all(unix, not(test)))]
pub(super) fn remove(_file: &File, _path: &Path, _directory: bool) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Cleanup requires Windows",
    ))
}

#[cfg(all(windows, test))]
pub(crate) fn test_recycle_lock(path: &Path) -> io::Result<File> {
    open(path, Access::Recycle).map(|(file, _)| file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn dos_aliases_include_pre_extension_spaces_zero_and_superscripts() {
        for name in [
            "con .txt",
            "PRN...",
            "aux",
            "nUL .log",
            "Clock$",
            "conin$.dat",
            "CONOUT$",
        ] {
            assert!(is_dos_device(OsStr::new(name)), "{name}");
        }
        for prefix in ["CoM", "lPt"] {
            for digit in "0123456789¹²³".chars() {
                assert!(is_dos_device(OsStr::new(&format!("{prefix}{digit}  .log"))));
            }
        }
        for name in [
            "console", "COM10", "com.bin", "lpt¹2", "my.CON", ".config", "COM 1",
        ] {
            assert!(!is_dos_device(OsStr::new(name)), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn reject_device_components_and_alternate_streams_before_opening() {
        for path in [
            r"C:\cache\CON .txt",
            r"C:\Lpt0.bin\cache",
            r"C:\cache\COM¹",
            r"C:\cache\x:stream",
        ] {
            assert!(!regular_absolute(Path::new(path)), "{path}");
        }
        assert!(regular_absolute(Path::new(r"C:\cache\COM10.bin")));
    }
}
