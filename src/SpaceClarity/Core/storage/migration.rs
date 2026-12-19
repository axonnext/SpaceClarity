//! Import documents written by earlier Windows versions before new defaults
//! are created: 0.14.5 used the Desktop, 0.14.6 to 0.14.8 the Data folder.
//! The documents that decide how SpaceClarity starts move first, under the
//! settings lock, before the window opens. Everything else moves afterwards,
//! a file at a time through a bounded buffer, without holding the lock, so
//! other windows start and save as usual while it runs.
use super::*;
#[cfg(windows)]
use std::io::Seek;
use std::sync::atomic::{AtomicBool, AtomicUsize};

static INCOMPLETE: AtomicBool = AtomicBool::new(false);
static INSTALLED_INCOMPLETE: AtomicBool = AtomicBool::new(false);
static UNRESOLVED: AtomicBool = AtomicBool::new(false);

pub(crate) fn pending() -> bool {
    INCOMPLETE.load(Ordering::Relaxed)
}

pub(crate) fn installed_pending() -> bool {
    INSTALLED_INCOMPLETE.load(Ordering::Relaxed)
}

/// Whether an old folder under the installation's Data folder may exist
/// but could not be checked, for example without the account's profile.
pub(crate) fn unresolved_pending() -> bool {
    UNRESOLVED.load(Ordering::Relaxed)
}

#[cfg(all(windows, not(test)))]
pub(super) fn unresolved() {
    UNRESOLVED.store(true, Ordering::Relaxed);
}

/// Which earlier version left an old folder.
#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Source {
    /// `Desktop\spaceclarity` from 0.14.5: only valid AXON Next documents move.
    Desktop,
    /// The account's folder under Data from 0.14.6 to 0.14.8: every file moves.
    Data,
}

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    First,
    Rest,
}

/// Records that the Desktop folder from 0.14.5 has nothing more to move.
#[cfg(windows)]
const DESKTOP_MARKER: &str = ".spaceclarity-desktop-migrated";

/// The documents that decide how SpaceClarity starts: preferences, both
/// state documents and, in a Data folder, the marker of a finished Desktop
/// import, which decides whether the Desktop is checked at all.
#[cfg(windows)]
fn moves_first(source: Source, name: &str) -> bool {
    STATE_DOCUMENTS.iter().any(|n| n.eq_ignore_ascii_case(name))
        || (source == Source::Data && DESKTOP_MARKER.eq_ignore_ascii_case(name))
}

/// The work left once the documents that decide how SpaceClarity starts
/// have moved.
#[cfg(windows)]
#[derive(Default)]
struct Later {
    dest: Option<PathBuf>,
    folders: Vec<(PathBuf, Source)>,
}

#[cfg(all(windows, not(test)))]
static LATER: std::sync::Mutex<Later> = std::sync::Mutex::new(Later {
    dest: None,
    folders: Vec::new(),
});
static DEFER: AtomicBool = AtomicBool::new(false);

#[cfg(all(windows, not(test)))]
fn queue(dest: &Path, folder: PathBuf, source: Source) {
    let mut later = LATER.lock().unwrap_or_else(|e| e.into_inner());
    later.dest = Some(dest.to_owned());
    later.folders.push((folder, source));
}

/// A window moves the rest itself after it opens, showing progress. Without
/// a window, the rest moves as soon as the first documents have.
pub(crate) fn defer() {
    DEFER.store(true, Ordering::Relaxed);
}

/// Progress of the documents still moving from an earlier version.
#[derive(Default)]
pub(crate) struct Moving {
    done: AtomicUsize,
    total: AtomicUsize,
    finished: AtomicBool,
    stop: AtomicBool,
}

impl Moving {
    /// Documents handled so far, and how many there are.
    pub(crate) fn progress(&self) -> (usize, usize) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn finished(&self) -> bool {
        self.finished.load(Ordering::Acquire)
    }

    /// Stop after the document in hand. The rest moves at the next launch.
    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    #[cfg(windows)]
    fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Start moving the rest on its own thread. `None` when nothing is left.
pub(crate) fn start() -> Option<std::sync::Arc<Moving>> {
    #[cfg(all(windows, not(test)))]
    {
        let later = std::mem::take(&mut *LATER.lock().unwrap_or_else(|e| e.into_inner()));
        if later.folders.is_empty() {
            return None;
        }
        let queued = |source| later.folders.iter().any(|(_, s)| *s == source);
        let (data, desktop) = (queued(Source::Data), queued(Source::Desktop));
        let moving = std::sync::Arc::new(Moving::default());
        let worker = std::sync::Arc::clone(&moving);
        let spawned = std::thread::Builder::new()
            .name("old-documents".into())
            .spawn(move || {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    finish(later, &worker)
                }));
                worker.finished.store(true, Ordering::Release);
            });
        if spawned.is_err() {
            // Everything waits for the next launch.
            INSTALLED_INCOMPLETE.fetch_or(data, Ordering::Relaxed);
            INCOMPLETE.fetch_or(desktop, Ordering::Relaxed);
            return None;
        }
        Some(moving)
    }
    #[cfg(not(all(windows, not(test))))]
    None
}

/// Without a window, move the rest straight after the first documents.
#[cfg(all(windows, not(test)))]
pub(super) fn after_first() {
    if DEFER.load(Ordering::Relaxed) {
        return;
    }
    let later = std::mem::take(&mut *LATER.lock().unwrap_or_else(|e| e.into_inner()));
    if !later.folders.is_empty() {
        finish(later, &Moving::default());
    }
}

#[cfg(all(windows, not(test)))]
fn finish(later: Later, moving: &Moving) {
    let Some(dest) = later.dest.clone() else {
        return;
    };
    let queued = |source| later.folders.iter().any(|(_, s)| *s == source);
    // One window at a time moves an account's documents. Another window, or
    // a command, that finds the work under way leaves it to that window.
    let outcome = match locked(&dest, MOVING_LOCK, || Ok(move_rest(&later, moving, || {}))) {
        Ok(outcome) => outcome,
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
        Err(_) => Outcome {
            data: !queued(Source::Data),
            desktop: !queued(Source::Desktop),
        },
    };
    if queued(Source::Data) && !outcome.data {
        INSTALLED_INCOMPLETE.store(true, Ordering::Relaxed);
    }
    if queued(Source::Desktop) {
        if outcome.desktop && !INCOMPLETE.load(Ordering::Relaxed) {
            // Every document has moved. A marker that can't be written now
            // only means the folder is checked again at the next launch.
            let marker = dest.join(DESKTOP_MARKER);
            let _ = settings_transaction(&dest, || {
                if marker.try_exists()? {
                    return Ok(());
                }
                record_desktop_import(&marker)
            });
        } else {
            INCOMPLETE.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(all(windows, not(test)))]
fn record_desktop_import(marker: &Path) -> io::Result<()> {
    match atomic_write(marker, "0.14.5\n", false) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

/// The state documents still in an old folder. One that can't be checked
/// counts as still there.
#[cfg(all(windows, not(test)))]
fn remaining(folder: &Path) -> Vec<&'static str> {
    STATE_DOCUMENTS
        .into_iter()
        .filter(|name| {
            !matches!(fs::symlink_metadata(folder.join(name)), Err(e) if e.kind() == io::ErrorKind::NotFound)
        })
        .collect()
}

/// Move the documents that decide how SpaceClarity starts from each old
/// account folder under the installation's Data folder, and queue the rest.
/// An old folder never stops the app from saving, and anything left behind
/// stays in place for a later launch to retry. Returns the state documents
/// left behind.
#[cfg(all(windows, not(test)))]
pub(super) fn import_installed(folders: &[PathBuf], dest: &Path) -> Vec<&'static str> {
    let mut complete = true;
    let mut held = Vec::new();
    for folder in folders {
        complete &= settings_transaction(dest, || move_first(folder, dest, Source::Data))
            .unwrap_or(false);
        held.extend(remaining(folder));
        queue(dest, folder.clone(), Source::Data);
    }
    INSTALLED_INCOMPLETE.store(!complete, Ordering::Relaxed);
    held
}

#[cfg(not(all(windows, not(test))))]
pub(super) fn import_previous(_: &Path) -> io::Result<Vec<&'static str>> {
    // Unit tests exercise an explicit fixture, never the user's Desktop.
    Ok(Vec::new())
}

/// Returns the state documents left in the old Desktop folder.
#[cfg(all(windows, not(test)))]
pub(super) fn import_previous(dest: &Path) -> io::Result<Vec<&'static str>> {
    let marker = dest.join(DESKTOP_MARKER);
    if marker.try_exists()? {
        return Ok(Vec::new());
    }
    settings_transaction(dest, || {
        if marker.try_exists()? {
            return Ok(Vec::new());
        }
        let Some(desktop) =
            crate::Core::catalog::system::folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop)
        else {
            return Ok(Vec::new());
        };
        let previous = desktop.join("spaceclarity");
        if matches!(fs::symlink_metadata(&previous), Err(e) if e.kind() == io::ErrorKind::NotFound)
        {
            record_desktop_import(&marker)?;
            return Ok(Vec::new());
        }
        // An unavailable Desktop or a locked old document must not prevent
        // the installed app from saving its own settings and reports.
        let complete = move_first(&previous, dest, Source::Desktop).unwrap_or(false);
        INCOMPLETE.store(!complete, Ordering::Relaxed);
        let held = remaining(&previous);
        queue(dest, previous, Source::Desktop);
        Ok(held)
    })
}

#[cfg(any(windows, test))]
pub(super) fn validated_source(mut file: &File, name: &str) -> io::Result<String> {
    let limit = match name {
        "settings.axn2" => SETTINGS_LIMIT,
        "history.axn2" => crate::Core::history::LIMIT,
        "installations.axn2" => crate::Core::activity::DOC_LIMIT,
        _ => REPORT_LIMIT,
    };
    let length = file.metadata()?.len();
    if length > limit as u64 {
        return Err(invalid("Oversized SpaceClarity document"));
    }
    let mut text = String::new();
    text.try_reserve_exact(length as usize)
        .map_err(io::Error::other)?;
    (&mut file).take(length + 1).read_to_string(&mut text)?;
    if text.len() as u64 != length {
        return Err(invalid("Document changed during migration"));
    }
    match name {
        "settings.axn2" => {
            let mut settings: Settings = decode_doc(&text, SETTINGS_TYPE, limit)?;
            if settings.theme == "auto" {
                settings.theme = "light".into();
            }
            settings.validate()?;
        }
        "history.axn2" => crate::Core::history::validate_document(&text)?,
        "installations.axn2" => crate::Core::activity::validate_document(&text)?,
        _ => {
            validate_report(decode_report(&text)?)?;
        }
    }
    Ok(text)
}

#[cfg(any(windows, test))]
fn verified_copy(dest: &Path, text: &str) -> io::Result<File> {
    verified_bytes(dest, text.as_bytes())
}

#[cfg(any(windows, test))]
fn verified_bytes(dest: &Path, bytes: &[u8]) -> io::Result<File> {
    match atomic_bytes(dest, bytes, false) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        result => result?,
    }
    // Also finishes an interrupted migration if the copy is already complete.
    // Hold the published file against writes and replacement until removal of
    // the old handle finishes. A different destination is always preserved.
    #[cfg(windows)]
    let mut file = open_checked(dest, false, false)?;
    #[cfg(not(windows))]
    let mut file = open_document(dest)?;
    let mismatch = || {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Different document already exists",
        )
    };
    if file.metadata()?.len() != bytes.len() as u64 {
        return Err(mismatch());
    }
    let mut buffer = [0u8; 8192];
    for chunk in bytes.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..chunk.len()])?;
        if &buffer[..chunk.len()] != chunk {
            return Err(mismatch());
        }
    }
    Ok(file)
}

/// Copy a held source a buffer at a time, or accept the identical file that
/// is already there, then compare the two byte for byte. A different file is
/// never replaced, and a source that changes is never copied. Returns the
/// verified copy, held against writes until the original is removed.
#[cfg(windows)]
fn verified_stream(dest: &Path, mut source: &File) -> io::Result<File> {
    let length = source.metadata()?.len();
    if length > REPORT_LIMIT as u64 {
        return Err(invalid("Oversized SpaceClarity document"));
    }
    source.seek(io::SeekFrom::Start(0))?;
    match atomic_stream(dest, source, length, false) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        result => result?,
    }
    let mut copy = open_checked(dest, false, false)?;
    let mismatch = || {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Different document already exists",
        )
    };
    if copy.metadata()?.len() != length {
        return Err(mismatch());
    }
    source.seek(io::SeekFrom::Start(0))?;
    let (mut original, mut copied) = (vec![0u8; COPY_BUFFER], vec![0u8; COPY_BUFFER]);
    let mut left = length;
    while left > 0 {
        let size = original
            .len()
            .min(usize::try_from(left).unwrap_or(usize::MAX));
        source.read_exact(&mut original[..size])?;
        copy.read_exact(&mut copied[..size])?;
        if original[..size] != copied[..size] {
            return Err(mismatch());
        }
        left -= size as u64;
    }
    Ok(copy)
}

#[cfg(windows)]
pub(super) fn handle_info(
    file: &File,
) -> io::Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle and info has the API's required layout.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

/// FILE_ATTRIBUTE_ENCRYPTED: Windows encrypts the file for its owner (EFS).
#[cfg(any(windows, test))]
const ENCRYPTED: u32 = 0x4000;

/// Only a document's primary contents are copied, so a source is moved only
/// when that is all it holds. An encrypted file, a file with alternate data
/// streams and a file whose streams Windows can't list all stay in place.
/// `streams` is `None` when the volume can't keep named streams at all.
#[cfg(any(windows, test))]
fn primary_contents_only(attributes: u32, streams: Option<&[String]>) -> io::Result<()> {
    let kept = |reason| Err(io::Error::new(io::ErrorKind::Unsupported, reason));
    if attributes & ENCRYPTED != 0 {
        return kept("An encrypted document stays in its old folder");
    }
    match streams {
        None => Ok(()),
        Some([only]) if only == "::$DATA" => Ok(()),
        Some(_) => kept("A document with alternate data streams stays in its old folder"),
    }
}

/// List the streams of an open file. A buffer too small for the list fails,
/// which also keeps the original.
#[cfg(windows)]
fn stream_names(file: &File) -> io::Result<Option<Vec<String>>> {
    use std::{mem::offset_of, os::windows::io::AsRawHandle, ptr::null_mut};
    use windows_sys::Win32::{Storage::FileSystem::*, System::SystemServices::FILE_NAMED_STREAMS};
    let handle = file.as_raw_handle();
    let mut volume = 0u32;
    // SAFETY: the handle is open and every unused output is null with size 0.
    let ok = unsafe {
        GetVolumeInformationByHandleW(
            handle,
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut volume,
            null_mut(),
            0,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if volume & FILE_NAMED_STREAMS == 0 {
        return Ok(None);
    }
    // Eight-byte alignment for the structure's 64-bit fields.
    let mut buffer = [0u64; 512];
    let size = std::mem::size_of_val(&buffer);
    // SAFETY: the buffer is writable for `size` bytes and suitably aligned.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileStreamInfo,
            buffer.as_mut_ptr().cast(),
            size as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_ne_bytes()).collect();
    let field = |at: usize| u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let header = offset_of!(FILE_STREAM_INFO, StreamName);
    let mut names = Vec::new();
    let mut at = 0;
    loop {
        if at % 8 != 0 || at + header > size || names.len() >= size / header {
            return Err(invalid("Unexpected stream information"));
        }
        let next = field(at + offset_of!(FILE_STREAM_INFO, NextEntryOffset));
        let length = field(at + offset_of!(FILE_STREAM_INFO, StreamNameLength));
        let name = &bytes[at + header..];
        if length % 2 != 0 || length > name.len() {
            return Err(invalid("Unexpected stream information"));
        }
        let units: Vec<u16> = name[..length]
            .chunks_exact(2)
            .map(|c| u16::from_ne_bytes([c[0], c[1]]))
            .collect();
        names.push(String::from_utf16(&units).map_err(|_| invalid("Unexpected stream name"))?);
        if next == 0 {
            return Ok(Some(names));
        }
        at += next;
    }
}

#[cfg(windows)]
fn primary_contents(file: &File) -> io::Result<()> {
    primary_contents_only(
        handle_info(file)?.dwFileAttributes,
        stream_names(file)?.as_deref(),
    )
}

#[cfg(windows)]
pub(super) fn open_checked(path: &Path, directory: bool, remove: bool) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::{Foundation::GENERIC_READ, Storage::FileSystem::*};

    if !crate::Core::engine::fs_guard::regular_absolute(path) {
        return Err(invalid("Expected a local SpaceClarity data path"));
    }
    let file = OpenOptions::new()
        .access_mode(GENERIC_READ | if remove { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ | if directory { FILE_SHARE_WRITE } else { 0 })
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_BACKUP_SEMANTICS,
        )
        .open(path)?;
    let info = handle_info(&file)?;
    let flags = info.dwFileAttributes;
    if flags
        & (FILE_ATTRIBUTE_REPARSE_POINT
            | FILE_ATTRIBUTE_DEVICE
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
        || (flags & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
        || !privacy::private_owner_acl(&file)?
    {
        return Err(invalid(
            "Expected an ordinary current-user SpaceClarity file or directory",
        ));
    }
    crate::Core::spacemap::verify_read_path(&file, path)?;
    Ok(file)
}

/// An old folder, pinned with every folder above it while it is read.
#[cfg(windows)]
struct Folder {
    path: PathBuf,
    source: Source,
    guards: Vec<DirGuard>,
    handle: File,
}

/// `None` when the folder is already gone.
#[cfg(windows)]
fn open_folder(path: &Path, source: Source) -> io::Result<Option<Folder>> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("Missing parent folder"))?;
    let guards = storage_parents(parent)?;
    let handle = match open_checked(path, true, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    revalidate_read_directories(&guards)?;
    Ok(Some(Folder {
        path: path.to_owned(),
        source,
        guards,
        handle,
    }))
}

/// The entries of an old folder that a pass moves, in a stable order. The
/// Desktop folder also holds text and PNG exports, which stay there.
#[cfg(windows)]
fn entries(folder: &Folder, pass: Pass) -> io::Result<Vec<PathBuf>> {
    let mut list = Vec::new();
    for entry in fs::read_dir(&folder.path)? {
        let path = entry?.path();
        if folder.source == Source::Desktop
            && !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("axn2"))
        {
            continue;
        }
        let first = path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(|name| moves_first(folder.source, name));
        if first == (pass == Pass::First) {
            list.push(path);
        }
    }
    list.sort();
    Ok(list)
}

/// Move one file. Only a file's main contents are copied, so a file that
/// holds anything else stays. A file that another window has already moved
/// counts as moved.
#[cfg(windows)]
fn move_entry(path: &Path, dest: &Path, folder: &Folder) -> io::Result<()> {
    let name = path
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| invalid("Unexpected document name"))?;
    let source = match open_checked(path, false, true) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    // Decide before anything is published.
    primary_contents(&source)?;
    let _copy = match folder.source {
        Source::Desktop => verified_copy(&dest.join(name), &validated_source(&source, name)?)?,
        Source::Data => verified_stream(&dest.join(name), &source)?,
    };
    revalidate_read_directories(&folder.guards)?;
    // A stream added during the copy also keeps the original.
    primary_contents(&source)?;
    crate::Core::engine::fs_guard::remove(&source, path, false)
}

/// Move the documents that decide how SpaceClarity starts. Runs under the
/// settings lock, before any of them is read. A failure keeps the original
/// for a later launch, and is never marked as finished.
#[cfg(windows)]
fn move_first(path: &Path, dest: &Path, source: Source) -> io::Result<bool> {
    let Some(folder) = open_folder(path, source)? else {
        return Ok(true);
    };
    let mut complete = true;
    for entry in entries(&folder, Pass::First)? {
        complete &= move_entry(&entry, dest, &folder).is_ok();
    }
    Ok(complete)
}

/// Whether every document that SpaceClarity moves has left the old folders.
#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Outcome {
    data: bool,
    desktop: bool,
}

#[cfg(windows)]
impl Outcome {
    fn fail(&mut self, source: Source) {
        match source {
            Source::Data => self.data = false,
            Source::Desktop => self.desktop = false,
        }
    }
}

/// How often a document that another program holds open is tried again in
/// the same session, and how long to wait first. A later launch tries again.
#[cfg(windows)]
const RETRIES: usize = 2;
#[cfg(windows)]
const RETRY_PAUSE: std::time::Duration = if cfg!(test) {
    std::time::Duration::from_millis(50)
} else {
    std::time::Duration::from_secs(5)
};

#[cfg(windows)]
fn in_use(error: &io::Error) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
    matches!(error.raw_os_error(), Some(code)
        if code == ERROR_SHARING_VIOLATION as i32 || code == ERROR_LOCK_VIOLATION as i32)
}

/// Move everything else, a file at a time, counting progress. Holds no
/// account lock, so other windows start and save as usual. Data folders are
/// removed once empty. The Desktop folder is removed only once a document
/// has moved out of it. `after_each` runs after every attempt.
#[cfg(windows)]
fn move_rest(later: &Later, moving: &Moving, mut after_each: impl FnMut()) -> Outcome {
    let mut outcome = Outcome {
        data: true,
        desktop: true,
    };
    let Some(dest) = &later.dest else {
        return outcome;
    };
    let mut folders = Vec::new();
    let mut queue = Vec::new();
    for (path, source) in &later.folders {
        match open_folder(path, *source).and_then(|folder| {
            folder
                .map(|f| entries(&f, Pass::Rest).map(|list| (f, list)))
                .transpose()
        }) {
            Ok(None) => {}
            Ok(Some((folder, list))) => {
                queue.extend(list.into_iter().map(|entry| (folders.len(), entry)));
                folders.push((folder, false));
            }
            Err(_) => outcome.fail(*source),
        }
    }
    moving.total.store(queue.len(), Ordering::Relaxed);
    let mut attempt = 0;
    while !queue.is_empty() {
        let mut again = Vec::new();
        for (index, entry) in queue {
            let (folder, moved) = &mut folders[index];
            if moving.stopping() {
                outcome.fail(folder.source);
                continue;
            }
            match move_entry(&entry, dest, folder) {
                Ok(()) => {
                    *moved = true;
                    moving.done.fetch_add(1, Ordering::Relaxed);
                }
                Err(e) if in_use(&e) && attempt < RETRIES => again.push((index, entry)),
                Err(_) => {
                    outcome.fail(folder.source);
                    moving.done.fetch_add(1, Ordering::Relaxed);
                }
            }
            after_each();
        }
        queue = again;
        attempt += 1;
        if !queue.is_empty() {
            // Wait in short steps, so that exiting never waits for the pause.
            let resume = std::time::Instant::now() + RETRY_PAUSE;
            while std::time::Instant::now() < resume && !moving.stopping() {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
        }
    }
    for (folder, moved) in folders {
        if folder.source == Source::Data || moved {
            // An emptied folder that can't be removed now holds no
            // documents. A later launch removes it.
            let _ = remove_emptied(&folder.path, folder.handle, &folder.guards);
        }
    }
    outcome
}

/// Both passes in turn, as a launch without a window runs them.
#[cfg(all(windows, test))]
fn both(previous: &Path, dest: &Path, source: Source) -> io::Result<bool> {
    let first = move_first(previous, dest, source)?;
    let later = Later {
        dest: Some(dest.to_owned()),
        folders: vec![(previous.to_owned(), source)],
    };
    let outcome = move_rest(&later, &Moving::default(), || {});
    Ok(first
        && match source {
            Source::Data => outcome.data,
            Source::Desktop => outcome.desktop,
        })
}

/// The 0.14.5 Desktop folder: valid settings, history and scan reports.
#[cfg(all(windows, test))]
fn migrate(previous: &Path, dest: &Path) -> io::Result<bool> {
    both(previous, dest, Source::Desktop)
}

/// Every file an account kept in its folder under Data belongs to that
/// account and SpaceClarity, including text copies and result cards. A
/// conflicting, linked, foreign, oversized or encrypted entry stays where
/// it is, as does one with alternate data streams.
#[cfg(all(windows, test))]
fn move_folder(previous: &Path, dest: &Path) -> io::Result<bool> {
    both(previous, dest, Source::Data)
}

// Windows refuses to remove a nonempty directory. Removal is by verified
// handle and cannot unlink a replacement with the same name.
#[cfg(windows)]
fn remove_emptied(previous: &Path, directory: File, guards: &[DirGuard]) -> io::Result<()> {
    revalidate_read_directories(guards)?;
    let identity = |handle: &File| -> io::Result<_> {
        let i = handle_info(handle)?;
        if i.nFileIndexHigh == 0 && i.nFileIndexLow == 0 {
            return Err(invalid("Missing legacy directory identity"));
        }
        Ok((
            i.dwVolumeSerialNumber,
            i.nFileIndexHigh,
            i.nFileIndexLow,
            i.ftCreationTime.dwHighDateTime,
            i.ftCreationTime.dwLowDateTime,
        ))
    };
    let original = identity(&directory)?;
    drop(directory);
    let removable = open_checked(previous, true, true)?;
    if identity(&removable)? != original {
        return Err(invalid("Previous data directory changed"));
    }
    if let Err(e) = crate::Core::engine::fs_guard::remove(&removable, previous, true)
        && e.raw_os_error() != Some(windows_sys::Win32::Foundation::ERROR_DIR_NOT_EMPTY as i32)
    {
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_before_removal_and_never_replace_an_existing_document() {
        let folder = super::super::tests::Fixture::new();
        let target = folder.0.join("custom.axn2");
        let previous = user_data::EXAMPLE;
        drop(verified_copy(&target, previous).unwrap());
        drop(verified_copy(&target, previous).unwrap());
        let different = previous.replace("axondoc", "axonDoc");
        assert_eq!(different.len(), previous.len());
        assert_eq!(
            verified_copy(&target, &different).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), previous);
    }

    #[test]
    fn only_recognised_valid_documents_qualify() {
        let folder = super::super::tests::Fixture::new();
        let path = folder.0.join("fixture.axn2");
        let settings = encode(&Settings::default(), SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        atomic_write(&path, &settings, false).unwrap();
        assert_eq!(
            validated_source(&File::open(&path).unwrap(), "settings.axn2").unwrap(),
            settings
        );
        assert!(validated_source(&File::open(&path).unwrap(), "custom.axn2").is_err());
        atomic_write(&path, user_data::EXAMPLE, true).unwrap();
        assert_eq!(
            validated_source(&File::open(&path).unwrap(), "custom.axn2").unwrap(),
            user_data::EXAMPLE
        );
        assert!(validated_source(&File::open(&path).unwrap(), "history.axn2").is_err());
        assert!(validated_source(&File::open(&path).unwrap(), "installations.axn2").is_err());
        atomic_write(&path, "unrelated contents", true).unwrap();
        assert!(validated_source(&File::open(&path).unwrap(), "custom.axn2").is_err());
    }

    #[test]
    fn only_unencrypted_primary_contents_are_moved() {
        let names = |list: &[&str]| list.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let primary = names(&["::$DATA"]);
        assert!(primary_contents_only(0x20, Some(&primary)).is_ok());
        // A volume without named streams holds primary contents only.
        assert!(primary_contents_only(0x20, None).is_ok());
        for streams in [
            names(&["::$DATA", ":Zone.Identifier:$DATA"]),
            names(&[":extra:$DATA"]),
            names(&["::$DATA", "::$DATA"]),
            names(&[]),
        ] {
            let error = primary_contents_only(0, Some(&streams)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Unsupported, "{streams:?}");
        }
        for streams in [Some(primary.as_slice()), None] {
            let error = primary_contents_only(ENCRYPTED | 0x20, streams).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        }
    }

    /// Give `path` an alternate data stream and return its name.
    #[cfg(windows)]
    fn add_stream(path: &Path, contents: &str) -> PathBuf {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":extra");
        let stream = PathBuf::from(stream);
        fs::write(&stream, contents).unwrap();
        stream
    }

    /// EFS needs an encryption-capable volume and policy. Returns false
    /// when this PC can't encrypt the fixture.
    #[cfg(windows)]
    fn encrypt(path: &Path) -> bool {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the path is NUL-terminated and no handle to it is open.
        let ok = unsafe { windows_sys::Win32::Storage::FileSystem::EncryptFileW(wide.as_ptr()) };
        let encrypted = ok != 0
            && fs::metadata(path).is_ok_and(|m| {
                use std::os::windows::fs::MetadataExt;
                m.file_attributes() & ENCRYPTED != 0
            });
        if !encrypted {
            eprintln!("EFS is unavailable here: skipped the encrypted source");
        }
        encrypted
    }

    #[cfg(windows)]
    #[test]
    fn windows_keeps_encrypted_and_multi_stream_documents_in_place() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            return;
        }
        type Move = fn(&Path, &Path) -> io::Result<bool>;
        for (label, transfer) in [("Desktop", migrate as Move), ("Data", move_folder as Move)] {
            let fixture = super::super::tests::Fixture::new();
            let old = fixture.0.join("old");
            let new = fixture.0.join("new");
            private::create_directory(&old).unwrap();
            private::create_directory(&new).unwrap();
            // A new destination.
            let fresh = old.join("fresh.axn2");
            atomic_write(&fresh, user_data::EXAMPLE, false).unwrap();
            let fresh_stream = add_stream(&fresh, "secondary");
            // Identical primary contents already in the destination.
            let duplicate = old.join("duplicate.axn2");
            atomic_write(&duplicate, user_data::EXAMPLE, false).unwrap();
            atomic_write(&new.join("duplicate.axn2"), user_data::EXAMPLE, false).unwrap();
            let duplicate_stream = add_stream(&duplicate, "different");
            // A stream another program holds open without sharing.
            let locked = old.join("locked.axn2");
            atomic_write(&locked, user_data::EXAMPLE, false).unwrap();
            let locked_stream = add_stream(&locked, "locked");
            let hold = {
                use std::os::windows::fs::OpenOptionsExt;
                OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&locked_stream)
                    .unwrap()
            };
            let secret = old.join("secret.axn2");
            atomic_write(&secret, user_data::EXAMPLE, false).unwrap();
            let encrypted = encrypt(&secret);
            // An ordinary document still moves.
            atomic_write(&old.join("plain.axn2"), user_data::EXAMPLE, false).unwrap();

            assert!(!transfer(&old, &new).unwrap(), "{label}");
            drop(hold);
            assert!(!old.join("plain.axn2").exists(), "{label}");
            assert_eq!(
                fs::read_to_string(new.join("plain.axn2")).unwrap(),
                user_data::EXAMPLE
            );
            for (original, stream, secondary) in [
                (&fresh, &fresh_stream, "secondary"),
                (&duplicate, &duplicate_stream, "different"),
                (&locked, &locked_stream, "locked"),
            ] {
                assert_eq!(fs::read_to_string(original).unwrap(), user_data::EXAMPLE);
                assert_eq!(fs::read_to_string(stream).unwrap(), secondary, "{label}");
            }
            assert!(!new.join("fresh.axn2").exists(), "{label}");
            assert!(!new.join("locked.axn2").exists(), "{label}");
            assert_eq!(
                fs::read_to_string(new.join("duplicate.axn2")).unwrap(),
                user_data::EXAMPLE
            );
            if encrypted {
                assert_eq!(fs::read_to_string(&secret).unwrap(), user_data::EXAMPLE);
                assert!(!new.join("secret.axn2").exists(), "{label}");
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_migrates_valid_files_and_keeps_colliding_unrelated_and_linked_files() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = super::super::tests::Fixture::new();
        let old = fixture.0.join("old");
        let new = fixture.0.join("new");
        private::create_directory(&new).unwrap();
        assert!(migrate(&old, &new).unwrap());
        assert!(!old.exists());
        private::create_directory(&old).unwrap();
        atomic_write(&old.join("my report.axn2"), user_data::EXAMPLE, false).unwrap();
        assert!(migrate(&old, &new).unwrap());
        assert!(!old.exists());
        assert_eq!(
            fs::read_to_string(new.join("my report.axn2")).unwrap(),
            user_data::EXAMPLE
        );

        private::create_directory(&old).unwrap();
        let settings = encode(&Settings::default(), SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        atomic_write(&old.join("settings.axn2"), &settings, false).unwrap();
        atomic_write(&old.join("leave.txt"), "mine", false).unwrap();
        atomic_write(&old.join("foreign.axn2"), "mine", false).unwrap();
        atomic_write(&old.join("conflict.axn2"), user_data::EXAMPLE, false).unwrap();
        atomic_write(&new.join("conflict.axn2"), "existing", false).unwrap();
        atomic_write(&old.join("linked.axn2"), user_data::EXAMPLE, false).unwrap();
        fs::hard_link(old.join("linked.axn2"), fixture.0.join("keep.axn2")).unwrap();
        assert!(!migrate(&old, &new).unwrap());
        assert!(!old.join("settings.axn2").exists());
        assert_eq!(
            fs::read_to_string(new.join("settings.axn2")).unwrap(),
            settings
        );
        assert!(old.join("linked.axn2").exists());
        assert!(old.join("foreign.axn2").exists());
        assert!(old.join("leave.txt").exists());
        assert!(old.join("conflict.axn2").exists());
        assert_eq!(
            fs::read_to_string(new.join("conflict.axn2")).unwrap(),
            "existing"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_moves_every_file_from_an_old_account_folder() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = super::super::tests::Fixture::new();
        let old = fixture.0.join("old");
        let new = fixture.0.join("new");
        private::create_directory(&new).unwrap();
        assert!(move_folder(&old, &new).unwrap());
        // An empty old folder is removed as well.
        private::create_directory(&old).unwrap();
        assert!(move_folder(&old, &new).unwrap());
        assert!(!old.exists());

        private::create_directory(&old).unwrap();
        let card = [0x89, b'P', b'N', b'G', 0, 1, 2, 3];
        atomic_bytes(&old.join("Result card.png"), &card, false).unwrap();
        atomic_write(&old.join("report.txt"), "text copy", false).unwrap();
        atomic_write(
            &old.join(".spaceclarity-desktop-migrated"),
            "0.14.5\n",
            false,
        )
        .unwrap();
        // A copy left by an interrupted move finishes the move.
        atomic_write(&old.join("settings.axn2"), "same", false).unwrap();
        atomic_write(&new.join("settings.axn2"), "same", false).unwrap();
        assert!(move_folder(&old, &new).unwrap());
        assert!(!old.exists());
        assert_eq!(fs::read(new.join("Result card.png")).unwrap(), card);
        assert_eq!(
            fs::read_to_string(new.join("report.txt")).unwrap(),
            "text copy"
        );
        assert_eq!(
            fs::read_to_string(new.join(".spaceclarity-desktop-migrated")).unwrap(),
            "0.14.5\n"
        );
        private::check_acl(&new.join("Result card.png"));

        private::create_directory(&old).unwrap();
        atomic_write(&old.join("history.axn2"), "older", false).unwrap();
        atomic_write(&new.join("history.axn2"), "newer", false).unwrap();
        atomic_write(&old.join("linked.axn2"), "linked", false).unwrap();
        fs::hard_link(old.join("linked.axn2"), fixture.0.join("keep.axn2")).unwrap();
        atomic_write(&old.join("moved.axn2"), "moved", false).unwrap();
        assert!(!move_folder(&old, &new).unwrap());
        assert_eq!(
            fs::read_to_string(old.join("history.axn2")).unwrap(),
            "older"
        );
        assert_eq!(
            fs::read_to_string(new.join("history.axn2")).unwrap(),
            "newer"
        );
        assert!(old.join("linked.axn2").exists());
        assert!(!new.join("linked.axn2").exists());
        assert_eq!(fs::read_to_string(new.join("moved.axn2")).unwrap(), "moved");
        assert!(!old.join("moved.axn2").exists());
    }

    #[cfg(windows)]
    #[test]
    fn windows_retries_documents_in_use_and_never_moves_oversized_ones() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            return;
        }
        type Move = fn(&Path, &Path) -> io::Result<bool>;
        for (label, transfer) in [("Desktop", migrate as Move), ("Data", move_folder as Move)] {
            let fixture = super::super::tests::Fixture::new();
            let old = fixture.0.join("old");
            let new = fixture.0.join("new");
            private::create_directory(&old).unwrap();
            private::create_directory(&new).unwrap();
            let busy = old.join("busy.axn2");
            atomic_write(&busy, user_data::EXAMPLE, false).unwrap();
            // One byte over the largest document SpaceClarity reads. Only the
            // length is set, so nothing is written.
            let huge = old.join("huge.axn2");
            atomic_write(&huge, "", false).unwrap();
            let oversized = REPORT_LIMIT as u64 + 1;
            OpenOptions::new()
                .write(true)
                .open(&huge)
                .unwrap()
                .set_len(oversized)
                .unwrap();
            let hold = {
                use std::os::windows::fs::OpenOptionsExt;
                OpenOptions::new()
                    .read(true)
                    .share_mode(0)
                    .open(&busy)
                    .unwrap()
            };
            assert!(!transfer(&old, &new).unwrap(), "{label}");
            assert!(busy.exists(), "{label}");
            assert!(!new.join("busy.axn2").exists(), "{label}");
            drop(hold);
            // A later launch moves the document once nothing holds it.
            assert!(!transfer(&old, &new).unwrap(), "{label}");
            assert!(!busy.exists(), "{label}");
            assert_eq!(
                fs::read_to_string(new.join("busy.axn2")).unwrap(),
                user_data::EXAMPLE
            );
            // Every launch leaves the oversized file exactly as it is.
            assert_eq!(fs::metadata(&huge).unwrap().len(), oversized, "{label}");
            assert!(!new.join("huge.axn2").exists(), "{label}");
            fs::remove_file(&huge).unwrap();
            assert!(transfer(&old, &new).unwrap(), "{label}");
            if label == "Data" {
                assert!(!old.exists());
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_tries_a_document_in_use_again_in_the_same_session() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = super::super::tests::Fixture::new();
        let old = fixture.0.join("old");
        let new = fixture.0.join("new");
        private::create_directory(&old).unwrap();
        private::create_directory(&new).unwrap();
        let busy = old.join("busy.axn2");
        atomic_write(&busy, user_data::EXAMPLE, false).unwrap();
        let mut hold = Some({
            use std::os::windows::fs::OpenOptionsExt;
            OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&busy)
                .unwrap()
        });
        let later = Later {
            dest: Some(new.clone()),
            folders: vec![(old.clone(), Source::Data)],
        };
        let moving = Moving::default();
        let mut attempts = 0;
        // The other program lets go after the first attempt.
        let outcome = move_rest(&later, &moving, || {
            attempts += 1;
            hold = None;
        });
        assert_eq!(attempts, 2);
        assert!(hold.is_none());
        assert_eq!(
            outcome,
            Outcome {
                data: true,
                desktop: true
            }
        );
        assert_eq!(moving.progress(), (1, 1));
        assert_eq!(
            fs::read_to_string(new.join("busy.axn2")).unwrap(),
            user_data::EXAMPLE
        );
        assert!(!old.exists());
    }

    #[cfg(windows)]
    #[test]
    fn windows_moves_many_documents_while_another_window_starts() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            return;
        }
        use std::time::{Duration, Instant};
        let fixture = super::super::tests::Fixture::new();
        let old = fixture.0.join("old");
        let new = fixture.0.join("new");
        private::create_directory(&old).unwrap();
        private::create_directory(&new).unwrap();
        let settings = encode(&Settings::default(), SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        atomic_write(&old.join("settings.axn2"), &settings, false).unwrap();
        const COPIES: usize = 300;
        for i in 0..COPIES {
            let text = format!("copy {i}");
            atomic_write(&old.join(format!("Report {i:03}.txt")), &text, false).unwrap();
        }
        // Preferences move first, under the settings lock.
        assert!(settings_transaction(&new, || move_first(&old, &new, Source::Data)).unwrap());
        assert_eq!(
            fs::read_to_string(new.join("settings.axn2")).unwrap(),
            settings
        );
        assert!(old.join("Report 000.txt").exists());
        // Two windows move the rest at the same time, each slowed down as on
        // a busy drive.
        let movers: Vec<_> = (0..2)
            .map(|_| std::sync::Arc::new(Moving::default()))
            .collect();
        let workers: Vec<_> = movers
            .iter()
            .map(|moving| {
                let later = Later {
                    dest: Some(new.clone()),
                    folders: vec![(old.clone(), Source::Data)],
                };
                let moving = std::sync::Arc::clone(moving);
                std::thread::spawn(move || {
                    move_rest(&later, &moving, || {
                        std::thread::sleep(Duration::from_millis(5))
                    })
                })
            })
            .collect();
        while movers[0].progress().0 == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        // Meanwhile another window starts. It finds nothing left to move
        // first, and reads its preferences at once.
        let started = Instant::now();
        assert!(settings_transaction(&new, || move_first(&old, &new, Source::Data)).unwrap());
        let read =
            settings_transaction(&new, || read_settings_at(&new.join("settings.axn2"))).unwrap();
        let waited = started.elapsed();
        let moved = movers[0].progress().0;
        eprintln!("Another window started in {waited:?}, with {moved} of {COPIES} documents moved");
        assert!(waited < Duration::from_millis(500), "{waited:?}");
        assert!(moved < COPIES);
        assert_eq!(read.language, Settings::default().language);
        for worker in workers {
            assert_eq!(
                worker.join().unwrap(),
                Outcome {
                    data: true,
                    desktop: true
                }
            );
        }
        for i in 0..COPIES {
            assert_eq!(
                fs::read_to_string(new.join(format!("Report {i:03}.txt"))).unwrap(),
                format!("copy {i}")
            );
        }
        assert!(!old.exists());
    }
}
