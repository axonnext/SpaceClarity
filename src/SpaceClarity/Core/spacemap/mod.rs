use serde::{Deserialize, Serialize};
use std::fs;
#[cfg(not(windows))]
use std::fs::{Metadata, ReadDir};
pub(crate) mod kinds;
mod nature;
// Elsewhere, only the tests read a drive's table.
#[cfg_attr(not(windows), allow(dead_code))]
mod ntfs;
pub(crate) mod purpose;
mod update;
pub(crate) mod walk;
#[cfg(windows)]
mod win;
use crate::Core::{
    catalog::{LeftOut, MAX_LEFT_OUT},
    threads::{self, Lanes, Plan},
};
use std::collections::HashSet;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use walk::{Begin, Folder as OpenFolder, Opened, Parts, Step, Survey};
#[cfg(windows)]
pub(crate) use win::verify_read_path;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Folder {
    pub path: String,
    /// Sum of logical file lengths throughout this folder's subtree.
    pub bytes: u64,
    pub files: u64,
    /// Already included in bytes/files. The chart separates these children
    /// from files directly in the folder, even in a reopened report.
    #[serde(default, skip_serializing_if = "zero")]
    pub grouped_bytes: u64,
    #[serde(default, skip_serializing_if = "zero")]
    pub grouped_files: u64,
}

fn zero(value: &u64) -> bool {
    *value == 0
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Coverage {
    pub links: u64,
    pub metadata: u64,
    pub denied: u64,
    pub busy: u64,
    pub changed: u64,
    pub cloud: u64,
    pub other: u64,
    pub compacted: u64,
    /// Folders that Settings left out. Comparisons need to know where.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub excluded: Vec<String>,
}

impl Coverage {
    fn add(&mut self, more: &Self) {
        self.links += more.links;
        self.metadata += more.metadata;
        self.denied += more.denied;
        self.busy += more.busy;
        self.changed += more.changed;
        self.cloud += more.cloud;
        self.other += more.other;
        self.compacted += more.compacted;
        self.excluded.extend_from_slice(&more.excluded);
    }
}

#[derive(Debug, Clone)]
pub(crate) struct MapNote {
    pub path: String,
    pub reason: &'static str,
    pub category: i32,
    pub kind: &'static str,
    pub os_error: Option<i32>,
}

// Display data only. No saved path or error message is sent to the Shell.
// The codes are independent of the locale in use when the map was written.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct Unreadable {
    path: String,
    cause: u8,
    kind: u8,
    os_error: i32, // 0 when the directory record had no native error code.
}

// Stable identifiers in an AXON map. Directory enumeration errors may
// only identify a containing folder, not the type of an unseen child.
const FOLDER: u8 = 1;
const FILE: u8 = 2;
const DEVICE: u8 = 3;
const ENTRY: u8 = 4;

/// A saved record of a folder the map could not open.
#[cfg(test)]
pub(crate) fn sample_gap(path: &str) -> Unreadable {
    Unreadable {
        path: path.into(),
        cause: Gap::Denied as u8,
        kind: FOLDER,
        os_error: 5,
    }
}

/// A saved record of a file whose size the file system didn't tell.
#[cfg(test)]
pub(crate) fn sample_file_gap(path: &str) -> Unreadable {
    Unreadable {
        cause: Gap::Unreadable as u8,
        kind: FILE,
        os_error: 0,
        ..sample_gap(path)
    }
}

/// What a map could not read, from `SpaceMap::gaps`. Everything is kept by its
/// `gap_key`.
#[derive(Default)]
pub(crate) struct MapGaps {
    /// Folders that contain an unreadable entry, however deep.
    around: HashSet<String>,
    /// The entries themselves. What is in one of them isn't known either.
    entries: HashSet<String>,
    /// Folders with a file, or something that may be one, of unknown size.
    unsized_files: HashSet<String>,
}

impl MapGaps {
    pub(crate) fn contains(&self, folder: &str) -> bool {
        !self.around.is_empty() && self.around.contains(&gap_key(folder))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.around.is_empty()
    }

    /// What is unknown about the folder with this `gap_key`: something in it
    /// at any depth, its own listing, and the sizes of files directly in it.
    pub(crate) fn about(&self, key: &str) -> (bool, bool, bool) {
        (
            self.around.contains(key),
            self.entries.contains(key),
            self.unsized_files.contains(key),
        )
    }
}

// Unreadable entries are saved after `safe_display`, so folders are matched
// against them the same way. Names that only look alike are both uncertain.
pub(crate) fn gap_key(path: &str) -> String {
    crate::Core::storage::map_key(&safe_display(path))
}

/// The key followed by the key of each folder above it, ending at the root.
fn key_ancestors(key: &str) -> impl Iterator<Item = &str> {
    let root = match key.as_bytes() {
        [_, b':', b'/', ..] => 3,
        [b'/', ..] => 1,
        _ => 0,
    };
    // A normalised key uses only forward slashes. Elsewhere, a backslash in a
    // Unix name is part of the name.
    let separators: &[char] = if root == 0 { &['/', '\\'] } else { &['/'] };
    std::iter::once(key)
        .chain(
            key.match_indices(separators)
                .rev()
                .map(|(i, _)| i)
                .filter(move |&i| i >= root && i > 0)
                .map(move |i| &key[..i]),
        )
        .chain((root > 0 && key.len() > root).then(|| &key[..root]))
}

pub(crate) fn safe_display(name: &str) -> String {
    name.replace(|c:char| c.is_control() || matches!(c,'\u{061c}'|'\u{200e}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'),"�")
}

impl Unreadable {
    fn as_note(&self) -> Option<MapNote> {
        let gap = Gap::decode(self.cause)?;
        let kind = match self.kind {
            FOLDER => "Folder",
            FILE => "File",
            DEVICE => "Device",
            ENTRY => "Entry",
            _ => return None,
        };
        if self.path.is_empty() {
            return None;
        }
        Some(MapNote {
            path: safe_display(&self.path),
            reason: gap.reason(),
            kind,
            category: gap.category(),
            os_error: (self.os_error != 0).then_some(self.os_error),
        })
    }
}

#[derive(Default)]
struct Notes {
    errors: Vec<Unreadable>,
    extra: Vec<MapNote>,
}

/// Why nothing in a folder was read.
pub(crate) const EXCLUDED: &str = "Excluded in Settings.";

impl Notes {
    fn info(&mut self, path: &Path, kind: &'static str, reason: &'static str) {
        let name = path.to_string_lossy();
        self.extra.push(MapNote {
            path: safe_display(&name),
            reason,
            kind,
            category: 0,
            os_error: None,
        });
    }

    fn issue(&mut self, path: &Path, gap: Gap, kind: u8, os_error: Option<i32>) {
        let name = safe_display(&path.to_string_lossy());
        self.errors.push(Unreadable {
            path: name,
            cause: gap as u8,
            kind,
            os_error: os_error.unwrap_or(0),
        });
    }

    fn finish(self, map: &mut SpaceMap) -> Vec<MapNote> {
        let mut live = Vec::with_capacity(self.errors.len() + self.extra.len());
        live.extend(self.errors.iter().filter_map(Unreadable::as_note));
        map.unreadable = self.errors;
        live.extend(self.extra);
        live
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
enum Gap {
    Denied = 2,
    Busy = 3,
    Changed = 4,
    Cloud = 5,
    Other = 6,
    Device = 7,
    Unreadable = 8,
}
impl Gap {
    fn decode(code: u8) -> Option<Self> {
        Some(match code {
            2 => Self::Denied,
            3 => Self::Busy,
            4 => Self::Changed,
            5 => Self::Cloud,
            6 => Self::Other,
            7 => Self::Device,
            8 => Self::Unreadable,
            _ => return None,
        })
    }

    fn reason(self) -> &'static str {
        match self {
            Self::Cloud => "Cloud folder contents could not be verified locally.",
            Self::Device => "Device entry with no readable file size.",
            Self::Unreadable => "The file system could not provide a size.",
            Self::Denied => "Windows denied access to this location.",
            Self::Busy => "This location was in use.",
            Self::Changed => "The entry changed during the scan.",
            Self::Other => "The entry could not be read.",
        }
    }
    fn category(self) -> i32 {
        (self as i32).min(6)
    }

    fn counter(self, c: &mut Coverage) -> &mut u64 {
        match self {
            Self::Cloud => &mut c.cloud,
            Self::Denied => &mut c.denied,
            Self::Busy => &mut c.busy,
            Self::Changed => &mut c.changed,
            Self::Device | Self::Unreadable | Self::Other => &mut c.other,
        }
    }
    fn from_io(e: &io::Error) -> Self {
        if cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)) {
            return Self::Busy;
        }
        match e.kind() {
            io::ErrorKind::WouldBlock
            | io::ErrorKind::ResourceBusy
            | io::ErrorKind::Interrupted => Self::Busy,
            io::ErrorKind::PermissionDenied if e.raw_os_error().is_some() => Self::Denied,
            io::ErrorKind::PermissionDenied
            | io::ErrorKind::NotFound
            | io::ErrorKind::NotADirectory => Self::Changed,
            _ => Self::Other,
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
enum MapEntry {
    Normal(Entry),
    Reference(PathBuf),
    /// The size, and the time of the last change as in `Entry::File`.
    Metadata(PathBuf, u64, u64),
    Unavailable(PathBuf, Gap),
    #[cfg(not(windows))]
    Failed(PathBuf, io::Error, bool),
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq)]
pub struct BigFile {
    pub path: String,
    pub bytes: u64,
    /// The day of the last change, as `day` counts them. Only a live map
    /// knows it. Zero is an unknown day.
    #[serde(skip)]
    pub changed: u32,
}

/// Reports keep the name and the size of a file.
impl PartialEq for BigFile {
    fn eq(&self, other: &Self) -> bool {
        (&self.path, self.bytes) == (&other.path, other.bytes)
    }
}

/// The day of a time that a folder's listing gives. Days are counted from the
/// beginning of 1601, as Windows does.
fn day(time: u64) -> u32 {
    if cfg!(windows) {
        // Ten million steps in a second.
        (time / (86_400 * 10_000_000)) as u32
    } else {
        // Billionths of a second since 1970.
        (time / (86_400 * 1_000_000_000)) as u32 + DAYS_TO_1970
    }
}

const DAYS_TO_1970: u32 = 134_774;

/// This day, counted like the days of the last changes.
pub(crate) fn today() -> u32 {
    (crate::Core::now() / 86_400) as u32 + DAYS_TO_1970
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct SpaceMap {
    pub root: String,
    pub bytes: u64,
    pub files: u64,
    #[serde(default)]
    pub coverage: Coverage,
    /// Unmeasured entries. Earlier reports also included links and omitted subtrees.
    pub skipped: u64,
    /// Older AXON reports have no flag. Keep them readable without guessing why they skipped files.
    #[serde(default)]
    pub truncated: bool,
    pub folders: Vec<Folder>,
    /// The live map has a full index. Saved maps may list just the largest files.
    pub largest: Vec<BigFile>,
    /// A second index into the same measured files, including in older reports.
    /// These bytes are already part of the root total. Never a cleanup request.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub system_files: Vec<BigFile>,
    /// Windows capacity less available bytes at the end of a local drive scan.
    /// The caller's quota may apply. Folder scans and older reports omit this value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_bytes: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) unreadable: Vec<Unreadable>,
}

// Interpret these names uniformly when viewing a Windows report on another OS.
// In particular, a file with the same name inside a directory has no special status.
fn drive_and_tail(path: &str) -> Option<(u8, &str)> {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    match path.as_bytes() {
        [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic() => {
            Some((letter.to_ascii_uppercase(), &path[3..]))
        }
        _ => None,
    }
}

fn drive_root(root: &str) -> Option<u8> {
    let (drive, rest) = drive_and_tail(root)?;
    rest.is_empty().then_some(drive)
}

const SYSTEM_NAMES: [&str; 3] = ["pagefile.sys", "hiberfil.sys", "swapfile.sys"];

fn system_index(root: &str, path: &str) -> Option<usize> {
    let (letter, name) = drive_and_tail(path)?;
    if drive_root(root)? != letter {
        return None;
    }
    SYSTEM_NAMES
        .iter()
        .position(|s| s.eq_ignore_ascii_case(name))
}

pub(crate) fn system_file(root: &str, path: &str) -> bool {
    system_index(root, path).is_some()
}

impl SpaceMap {
    // A short file list does not mean any folder totals were omitted.
    // Keep summary reports eligible for folder-by-folder comparisons.
    pub(crate) fn partial_index(&self) -> bool {
        (self.largest.len() as u64) < self.files
    }

    pub(crate) fn report_summary(&self) -> String {
        format!(
            "{}  {} / {}",
            crate::Core::localise::t("File names recorded"),
            crate::Core::number(self.largest.len() as u128),
            crate::Core::number(self.files.into()),
        )
    }

    fn record_system_file(&mut self, path: &str, bytes: u64) {
        let Some(index) = system_index(&self.root, path) else {
            return;
        };
        if !self
            .system_files
            .iter()
            .any(|file| system_index(&self.root, &file.path) == Some(index))
        {
            self.system_files.push(BigFile {
                path: path.to_owned(),
                bytes,
                ..Default::default()
            });
        }
    }

    // Saved maps can arrive from another computer. Reject inconsistent additions
    // before presenting them as a separate slice. Never query a saved drive.
    pub(crate) fn valid_drive_summary(&self) -> bool {
        if self.used_bytes.is_some() && drive_root(&self.root).is_none() {
            return false;
        }
        if self.system_files.len() > SYSTEM_NAMES.len()
            || self.system_files.len() as u64 > self.files
            || self.coverage.excluded.len() > MAX_LEFT_OUT
        {
            return false;
        }
        let mut seen = [false; SYSTEM_NAMES.len()];
        let mut remaining = self.bytes;
        for item in &self.system_files {
            let Some(i) = system_index(&self.root, &item.path) else {
                return false;
            };
            if seen[i] || item.bytes > remaining {
                return false;
            }
            seen[i] = true;
            remaining -= item.bytes;
        }
        true
    }

    fn gap(&mut self, notes: &mut Notes, path: &Path, gap: Gap, kind: u8, os_error: Option<i32>) {
        self.skipped += 1;
        *gap.counter(&mut self.coverage) += 1;
        notes.issue(path, gap, kind, os_error);
    }

    /// Whether every unmeasured entry has a saved path. Reports from earlier
    /// versions count their gaps without saying where they were.
    pub(crate) fn gaps_located(&self) -> bool {
        self.unreadable.len() as u64 >= self.skipped
    }

    /// Folders whose totals may be missing data: every folder that contains an
    /// entry the scan could not read, up to the root. Without saved paths only
    /// the root is known to be affected. See `gaps_located`.
    pub(crate) fn gaps(&self) -> MapGaps {
        let mut gaps = MapGaps::default();
        if self.skipped == 0 {
            return gaps;
        }
        gaps.around.insert(gap_key(&self.root));
        if self.gaps_located() {
            for row in &self.unreadable {
                let key = gap_key(&row.path);
                // A folder already present brought its own ancestors with it.
                for folder in key_ancestors(&key) {
                    if !gaps.around.insert(folder.to_owned()) {
                        break;
                    }
                }
                if row.kind != FOLDER
                    && let Some(folder) = key_ancestors(&key).nth(1)
                {
                    gaps.unsized_files.insert(folder.to_owned());
                }
                gaps.entries.insert(key);
            }
        }
        gaps
    }

    /// What could not be read, or the folder that has something unknown in it.
    pub(crate) fn unread(&self) -> impl Iterator<Item = &str> {
        self.unreadable.iter().map(|row| row.path.as_str())
    }

    pub(crate) fn saved_notes(&self) -> Vec<MapNote> {
        // Ignore imported codes that do not correspond to the report's
        // counters. Never manufacture a path to fill in a missing record.
        let mut counts = self.coverage.clone();
        let mut result = Vec::new();
        for row in &self.unreadable {
            if result.len() as u64 >= self.skipped {
                break;
            }
            let Some(gap) = Gap::decode(row.cause) else {
                continue;
            };
            let count = gap.counter(&mut counts);
            if *count == 0 {
                continue;
            }
            if let Some(note) = row.as_note() {
                *count -= 1;
                result.push(note);
            }
        }
        let excluded = self.coverage.excluded.iter().map(|path| MapNote {
            path: safe_display(path),
            reason: EXCLUDED,
            kind: "Folder",
            category: 0,
            os_error: None,
        });
        result.extend(excluded);
        result
    }
}

#[cfg(test)]
impl SpaceMap {
    fn children(&self, path: &Path) -> Vec<&Folder> {
        let mut children: Vec<_> = self
            .folders
            .iter()
            .filter(|folder| Path::new(&folder.path).parent() == Some(path))
            .collect();
        children.sort_unstable_by(|a, b| b.bytes.cmp(&a.bytes).then(a.path.cmp(&b.path)));
        children
    }
}

#[cfg(windows)]
use nature::placeholder as cloud_placeholder;

/// Long-lived guards permit read/write sharing and deny deletion. A strict
/// probe during rediscovery is limited to the location itself.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Strict,
    Read,
    // Enumeration guards reopen with read/write sharing and require a stable index.
    #[cfg(windows)]
    Recheck,
    Enumerate,
    // Only the verified root of a whole-folder Shell operation may be renamed.
    RecycleRoot,
    // Only the drive mapper can request the local cloud-directory policy.
    MapList,
    MapParent,
}

pub(crate) struct DirGuard {
    path: PathBuf,
    #[cfg(windows)]
    handle: fs::File,
    #[cfg(windows)]
    id: win::Identity,
    #[cfg(windows)]
    check: Access,
    #[cfg(unix)]
    id: (u64, u64),
}

#[cfg(unix)]
fn unix_identity(meta: &Metadata) -> (u64, u64) {
    use std::os::unix::fs::MetadataExt;
    (meta.dev(), meta.ino())
}

impl DirGuard {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn open(path: &Path) -> io::Result<Self> {
        Self::open_with(path, Access::Strict)
    }

    pub(crate) fn open_read(path: &Path) -> io::Result<Self> {
        Self::open_with(path, Access::Read)
    }

    // A verified FAT-family drive root with a zero index is valid for
    // read-only mapping. It still cannot support cleanup identity checks.
    #[cfg(windows)]
    pub(crate) fn unindexed_drive(&self) -> Option<u8> {
        if self.id.index != 0 {
            return None;
        }
        drive_root(self.path.to_str()?)
    }

    fn open_with(path: &Path, mode: Access) -> io::Result<Self> {
        #[cfg(windows)]
        {
            let (handle, id) = win::open(path, mode)?;
            Ok(Self {
                path: path.to_owned(),
                handle,
                id,
                check: match mode {
                    Access::Strict | Access::Enumerate => Access::Recheck,
                    _ => mode,
                },
            })
        }
        #[cfg(not(windows))]
        {
            let _ = mode;
            let meta = fs::symlink_metadata(path)?;
            if !meta.is_dir() || meta.is_symlink() {
                return Err(invalid_directory());
            }
            Ok(Self {
                path: path.to_owned(),
                #[cfg(unix)]
                id: unix_identity(&meta),
            })
        }
    }

    /// Check the identity of the still-live object as
    /// well as the object now reached by the path.
    pub(crate) fn revalidate(&self) -> io::Result<()> {
        #[cfg(windows)]
        if win::identity(&self.handle, self.check, &self.path)? != self.id {
            return Err(changed_directory());
        }
        #[cfg(windows)]
        let reopened = Self::open_with(&self.path, self.check)?;
        #[cfg(not(windows))]
        let reopened = Self::open_read(&self.path)?;
        #[cfg(any(windows, unix))]
        if reopened.id != self.id {
            return Err(changed_directory());
        }
        Ok(())
    }
}

fn changed_directory() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Directory changed during access",
    )
}

fn invalid_directory() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "expected a local directory without a link or junction",
    )
}

pub(crate) fn hold_directories(path: &Path) -> io::Result<Vec<DirGuard>> {
    let guards = hold_read_directories(path)?;
    // Reject a target with an existing incompatible writer, but never hold
    // a write-denying handle during enumeration or over a parent chain.
    drop(DirGuard::open(path)?);
    Ok(guards)
}

pub(crate) fn hold_read_directories(path: &Path) -> io::Result<Vec<DirGuard>> {
    hold_chain(path, DirGuard::open_read)
}

pub(crate) fn revalidate_read_directories(guards: &[DirGuard]) -> io::Result<()> {
    guards.iter().try_for_each(DirGuard::revalidate)
}

fn hold_chain(path: &Path, open: fn(&Path) -> io::Result<DirGuard>) -> io::Result<Vec<DirGuard>> {
    if !path.is_absolute() || path.components().any(|c| c == Component::ParentDir) {
        return Err(invalid_directory());
    }
    let mut ancestors: Vec<_> = path.ancestors().collect();
    ancestors.reverse();
    ancestors.into_iter().map(open).collect()
}

pub(crate) enum Entry {
    Skipped,
    Directory(PathBuf, Option<u64>),
    // File length, volume/file identity and last-write stamp from this enumeration.
    File(PathBuf, u64, (u64, u64), u64),
}

/// Reads a folder's entries from its own open handle.
pub(crate) struct Listing {
    #[cfg(windows)]
    entries: win::Cursor,
    #[cfg(not(windows))]
    entries: ReadDir,
}

/// An open folder and the entries still to be read from it.
pub(crate) struct Frame {
    pub(crate) guard: DirGuard,
    entries: Listing,
}

/// Why a link isn't followed.
pub(crate) const LINK: &str = "Link recorded without following its target.";

pub(crate) fn inventory_error(e: &io::Error) -> &'static str {
    if e.kind() == io::ErrorKind::InvalidInput && e.raw_os_error().is_none() {
        "This is a link, junction or special folder that cannot be scanned safely."
    } else {
        Gap::from_io(e).reason()
    }
}

impl Listing {
    /// Unlike next(), retain the location of exclusions. Only ordinary
    /// directory records can reach the caller as traversable children.
    pub(crate) fn next_inventory(
        &mut self,
        guard: &DirGuard,
        mut skip: impl FnMut(&Path, &'static str, Option<i32>),
    ) -> io::Result<Option<Entry>> {
        #[cfg(windows)]
        let record = self.entries.next_inventory(guard)?;
        #[cfg(not(windows))]
        let record = self.next_map(guard)?;
        let Some(record) = record else {
            return Ok(None);
        };
        match record {
            MapEntry::Normal(Entry::Skipped) => {
                skip(guard.path(), "The entry could not be read.", None)
            }
            MapEntry::Normal(entry) => return Ok(Some(entry)),
            MapEntry::Reference(path) => skip(&path, LINK, None),
            MapEntry::Metadata(path, ..) => skip(
                &path,
                "The file is offline or uses a special storage provider.",
                None,
            ),
            MapEntry::Unavailable(path, Gap::Other) => skip(
                &path,
                "This is a link, junction or special folder that cannot be scanned safely.",
                None,
            ),
            MapEntry::Unavailable(path, gap) => skip(&path, gap.reason(), None),
            #[cfg(not(windows))]
            MapEntry::Failed(path, e, _) => skip(&path, inventory_error(&e), e.raw_os_error()),
        }
        Ok(Some(Entry::Skipped))
    }

    #[cfg(windows)]
    pub(crate) fn next(&mut self, guard: &DirGuard) -> io::Result<Option<Entry>> {
        self.entries.next(guard)
    }

    #[cfg(windows)]
    fn next_map(&mut self, guard: &DirGuard) -> io::Result<Option<MapEntry>> {
        self.entries.next_map(guard)
    }

    #[cfg(not(windows))]
    pub(crate) fn next(&mut self, guard: &DirGuard) -> io::Result<Option<Entry>> {
        Ok(self.next_map(guard)?.map(|entry| match entry {
            MapEntry::Normal(item) => item,
            _ => Entry::Skipped,
        }))
    }
    #[cfg(not(windows))]
    fn next_map(&mut self, guard: &DirGuard) -> io::Result<Option<MapEntry>> {
        let Some(entry) = self.entries.next() else {
            return Ok(None);
        };
        let entry = match entry {
            Ok(e) => e,
            Err(err) => {
                return Ok(Some(MapEntry::Failed(guard.path.clone(), err, true)));
            }
        };
        let meta = match entry.metadata() {
            Ok(m) => m,
            Err(err) => {
                return Ok(Some(MapEntry::Failed(entry.path(), err, false)));
            }
        };
        Ok(Some(MapEntry::Normal(if meta.is_symlink() {
            return Ok(Some(MapEntry::Reference(entry.path())));
        } else if meta.is_dir() {
            Entry::Directory(entry.path(), None)
        } else if meta.is_file() {
            {
                #[cfg(unix)]
                let identity = unix_identity(&meta);
                #[cfg(not(unix))]
                let identity = (0, 0);
                let stamp = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos() as u64);
                Entry::File(entry.path(), meta.len(), identity, stamp)
            }
        } else {
            return Ok(Some(MapEntry::Unavailable(entry.path(), Gap::Device)));
        })))
    }
}

impl Frame {
    pub(crate) fn open(path: &Path, expected: Option<u64>) -> io::Result<Self> {
        Self::open_mode(path, expected, Access::Enumerate)
    }
    pub(crate) fn open_recycle_root(path: &Path) -> io::Result<Self> {
        Self::open_mode(path, None, Access::RecycleRoot)
    }

    fn open_mode(path: &Path, expected: Option<u64>, mode: Access) -> io::Result<Self> {
        let guard = DirGuard::open_with(path, mode)?;
        #[cfg(windows)]
        if expected.is_some_and(|index| index != guard.id.index) {
            return Err(changed_directory());
        }
        #[cfg(not(windows))]
        let _ = expected;
        Ok(Self {
            guard,
            entries: Listing {
                #[cfg(windows)]
                entries: win::Cursor::new(),
                #[cfg(not(windows))]
                entries: fs::read_dir(path)?,
            },
        })
    }

    #[cfg(test)]
    pub(crate) fn next(&mut self) -> io::Result<Option<Entry>> {
        self.entries.next(&self.guard)
    }

    pub(crate) fn next_inventory(
        &mut self,
        skip: impl FnMut(&Path, &'static str, Option<i32>),
    ) -> io::Result<Option<Entry>> {
        self.entries.next_inventory(&self.guard, skip)
    }

    fn next_map(&mut self) -> io::Result<Option<MapEntry>> {
        self.entries.next_map(&self.guard)
    }
}

fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "space scan cancelled",
        ))
    } else {
        Ok(())
    }
}

// Sort in place. Reuse each enumerated path allocation for the report so a
// large drive needs neither a second heap of paths nor a second sorted copy.
fn sort_files(rows: &mut [BigFile]) {
    threads::sort(rows, |a, b| {
        b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path))
    });
}

fn measured_file(path: PathBuf, bytes: u64, changed: u64) -> Option<BigFile> {
    Some(BigFile {
        path: path.into_os_string().into_string().ok()?,
        bytes,
        changed: day(changed),
    })
}

/// Read just the immediate files of a live map folder. Never pass a saved
/// report path here. Re-reading a live folder reflects changes since the scan.
pub(crate) fn direct_files(path: &Path, stop: &AtomicBool) -> io::Result<(Vec<BigFile>, u64)> {
    cancelled(stop)?;
    let ancestors = hold_chain(path, |p| DirGuard::open_with(p, Access::MapParent))?;
    let mut frame = Frame::open_mode(path, None, Access::MapList)?;
    let mut files = Vec::new();
    let mut skipped = 0;
    loop {
        cancelled(stop)?;
        match frame.next_map()? {
            None => break,
            Some(MapEntry::Normal(Entry::Directory(..)) | MapEntry::Reference(_)) => continue,
            Some(MapEntry::Normal(Entry::Skipped) | MapEntry::Unavailable(..)) => skipped += 1,
            #[cfg(not(windows))]
            Some(MapEntry::Failed(..)) => skipped += 1,
            Some(
                MapEntry::Normal(Entry::File(file, bytes, _, changed))
                | MapEntry::Metadata(file, bytes, changed),
            ) => {
                if let Some(row) = measured_file(file, bytes, changed) {
                    files.push(row);
                } else {
                    skipped += 1;
                }
            }
        }
    }
    frame.guard.revalidate()?;
    revalidate_read_directories(&ancestors)?;
    drop(frame);
    drop(ancestors);
    cancelled(stop)?;
    sort_files(&mut files);
    cancelled(stop)?;
    Ok((files, skipped))
}

/// Run a command-line inventory without the interactive detail list. The
/// folders in `without` are left out, unless `root` itself is one.
pub(crate) fn scan_for_report(
    root: &Path,
    cancel: &AtomicBool,
    without: &LeftOut,
) -> io::Result<SpaceMap> {
    scan_watched(root, cancel, &Watch::default(), without).map(|(map, _)| map)
}

#[cfg(test)]
pub(crate) fn scan(root: &Path, cancel: &AtomicBool) -> io::Result<SpaceMap> {
    scan_for_report(root, cancel, &LeftOut::default())
}

/// How far along a scan is, for a window to show.
pub(crate) struct Watch {
    done: AtomicU64,
    total: AtomicU64,
}

impl Default for Watch {
    fn default() -> Self {
        Self {
            done: AtomicU64::new(0),
            // Nothing is done yet, whatever there is to do.
            total: AtomicU64::new(u64::MAX),
        }
    }
}

impl Watch {
    /// There is this much to do. Zero if nobody knows.
    fn begin(&self, total: u64) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
    }

    fn add(&self, done: u64) {
        self.done.fetch_add(done, Ordering::Relaxed);
    }

    /// Everything has been read. What is left takes a moment.
    fn finish(&self) {
        self.begin(1);
        self.add(1);
    }

    /// The part that is done, from 0 to 1. Only a scan that has read everything
    /// gets to 1: a drive's files can take up more than its used space.
    pub(crate) fn share(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        let done = self.done.load(Ordering::Relaxed);
        match total {
            0 => None,
            1 => Some(done.min(1) as f32),
            _ => Some((done as f64 / total as f64).min(0.99) as f32),
        }
    }
}

/// Reads a drive or a folder for the map.
struct Mapper<'a> {
    root: &'a Path,
    whole_drive: bool,
    /// Attempts left at locations that are briefly in use.
    retries: AtomicUsize,
    cancel: &'a AtomicBool,
    watch: &'a Watch,
    without: &'a LeftOut,
}

/// What the map keeps from one folder.
#[derive(Default)]
struct Mapped {
    /// `None` when the contents are counted with the folder above.
    path: Option<String>,
    /// The files directly in this folder.
    bytes: u64,
    files: u64,
    largest: Vec<BigFile>,
    /// Counts and notes for whatever wasn't an ordinary file or folder. Few
    /// folders have any.
    notes: Option<Box<(SpaceMap, Notes)>>,
}

impl Mapped {
    fn gap(&mut self, path: &Path, gap: Gap, kind: u8, os_error: Option<i32>) {
        let (map, notes) = &mut **self.notes.get_or_insert_default();
        map.gap(notes, path, gap, kind, os_error);
    }

    fn info(
        &mut self,
        count: impl FnOnce(&mut Coverage) -> &mut u64,
        path: &Path,
        kind: &'static str,
        reason: &'static str,
    ) {
        let (map, notes) = &mut **self.notes.get_or_insert_default();
        *count(&mut map.coverage) += 1;
        notes.info(path, kind, reason);
    }

    fn link(&mut self, path: &Path) {
        self.info(|c| &mut c.links, path, "Link", LINK);
    }

    fn excluded(&mut self, path: &Path) {
        let (map, notes) = &mut **self.notes.get_or_insert_default();
        let name = path.to_string_lossy().into_owned();
        map.coverage.excluded.push(name);
        notes.info(path, "Folder", EXCLUDED);
    }

    fn metadata(&mut self, path: &Path) {
        let reason = "File size read without opening the file.";
        self.info(|c| &mut c.metadata, path, "File", reason);
    }

    fn unavailable(&mut self, path: &Path, gap: Gap) {
        let kind = match gap {
            Gap::Device => DEVICE,
            Gap::Unreadable => FILE,
            _ => FOLDER,
        };
        self.gap(path, gap, kind, None);
    }

    /// Count this folder with the one above.
    fn group(&mut self, path: &Path) {
        let reason = "Folder included in its parent’s totals.";
        self.info(|c| &mut c.compacted, path, "Folder", reason);
        self.truncate();
    }

    /// A name that can't be represented has no row of its own.
    fn truncate(&mut self) {
        self.notes.get_or_insert_default().0.truncated = true;
    }
}

/// Puts a map together from its folders, each one before what is inside it.
#[derive(Default)]
struct Assembly {
    map: SpaceMap,
    notes: Notes,
    /// The row that each open folder is counted in.
    rows: Vec<usize>,
    whole_drive: bool,
}

impl Assembly {
    fn enter(&mut self, part: Mapped) {
        let map = &mut self.map;
        let row = if let Some(path) = part.path {
            if self.rows.is_empty() {
                map.root = path.clone();
            }
            map.folders.push(Folder {
                path,
                bytes: part.bytes,
                files: part.files,
                ..Folder::default()
            });
            map.folders.len() - 1
        } else {
            let row = self.rows.last().copied().unwrap_or(0);
            if let Some(folder) = map.folders.get_mut(row) {
                folder.bytes = folder.bytes.saturating_add(part.bytes);
                folder.files += part.files;
                folder.grouped_bytes = folder.grouped_bytes.saturating_add(part.bytes);
                folder.grouped_files += part.files;
            }
            row
        };
        if let Some(found) = part.notes {
            let (counts, more) = *found;
            map.skipped += counts.skipped;
            map.truncated |= counts.truncated;
            map.coverage.add(&counts.coverage);
            self.notes.errors.extend(more.errors);
            self.notes.extra.extend(more.extra);
        }
        // Only files directly in a drive's root can be system files.
        if self.whole_drive && self.rows.is_empty() {
            for file in &part.largest {
                map.record_system_file(&file.path, file.bytes);
            }
        }
        map.largest.extend(part.largest);
        self.rows.push(row);
    }

    fn leave(&mut self) {
        if let Some(row) = self.rows.pop()
            && let Some(&above) = self.rows.last()
            && above != row
        {
            let folders = &mut self.map.folders;
            let (bytes, files) = (folders[row].bytes, folders[row].files);
            let above = &mut folders[above];
            above.bytes = above.bytes.saturating_add(bytes);
            above.files = above.files.saturating_add(files);
        }
    }
}


impl Mapper<'_> {
    // Reopen only transiently busy locations and keep the original identity
    // requirement on every attempt. A failed attempt has no rows to double count.
    fn open_folder(&self, path: &Path, expected: Option<u64>) -> io::Result<Frame> {
        for ms in [8, 24, 64, 0] {
            cancelled(self.cancel)?;
            match Frame::open_mode(path, expected, Access::MapList) {
                Err(e)
                    if ms != 0
                        && Gap::from_io(&e) == Gap::Busy
                        && self
                            .retries
                            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                                left.checked_sub(1)
                            })
                            .is_ok() =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                }
                result => return result,
            }
        }
        unreachable!()
    }
}

impl Survey for Mapper<'_> {
    type Tree = ();
    /// Whether the folder above is counted with the one above it.
    type Place = bool;
    type Found = Mapped;
    type Output = io::Result<(SpaceMap, Notes)>;

    fn begin(&self, _: usize) -> Begin<Self> {
        match self.open_folder(self.root, None) {
            Ok(root) => Begin::Walk {
                tree: (),
                root,
                place: false,
                found: Mapped {
                    path: self.root.to_str().map(str::to_owned),
                    ..Mapped::default()
                },
            },
            Err(e) => Begin::Done(Err(e)),
        }
    }

    fn open(&self, _: &(), path: &Path, expected: Option<u64>, grouped: &bool) -> Opened<Mapped> {
        let mut found = Mapped::default();
        match self.open_folder(path, expected) {
            Ok(frame) => {
                // Unrepresentable names still contribute their subtree totals.
                // Never collapse a representable folder to fit a report budget.
                match path.to_str() {
                    Some(text) if !grouped => found.path = Some(text.to_owned()),
                    _ => found.group(path),
                }
                Opened::Folder(frame, found)
            }
            Err(e) if cancelled(self.cancel).is_err() => Opened::Lost(e),
            Err(e) => {
                found.gap(path, Gap::from_io(&e), FOLDER, e.raw_os_error());
                Opened::Skip(Some(found))
            }
        }
    }

    fn list(
        &self,
        _: &(),
        folder: &mut OpenFolder<'_, Self>,
        grouped: &bool,
        found: &mut Mapped,
    ) -> io::Result<()> {
        let result = self.entries(folder, *grouped, found);
        self.watch.add(found.bytes);
        result
    }

    fn files(&self, _: &(), _: Vec<Entry>) -> io::Result<Mapped> {
        unreachable!("the map never opens a file")
    }

    fn finish(&self, _: usize, _: &(), found: io::Result<Parts<Mapped>>) -> Self::Output {
        self.watch.finish();
        let found = found?;
        let mut whole = Assembly {
            whole_drive: self.whole_drive,
            ..Default::default()
        };
        let (mut folders, mut files) = (0, 0);
        for part in found.iter() {
            folders += usize::from(part.path.is_some());
            files += part.largest.len();
        }
        whole.map.folders.reserve_exact(folders);
        whole.map.largest.reserve_exact(files);
        found.each(|step| match step {
            Step::Enter(part) => whole.enter(part),
            Step::Leave => whole.leave(),
        });
        Ok((whole.map, whole.notes))
    }
}

impl Mapper<'_> {
    /// Go through what is in an open folder.
    fn entries(
        &self,
        folder: &mut OpenFolder<'_, Self>,
        grouped: bool,
        found: &mut Mapped,
    ) -> io::Result<()> {
        let grouped = grouped || folder.path().to_str().is_none();
        loop {
            folder.go_on()?;
            let entry = match folder.next_map() {
                Ok(Some(entry)) => entry,
                Ok(None) => return Ok(()),
                Err(e) if folder.first() => return Err(e),
                Err(e) => {
                    // Never restart a partially consumed cursor and count files twice.
                    found.gap(folder.path(), Gap::from_io(&e), FOLDER, e.raw_os_error());
                    return Ok(());
                }
            };
            let (path, len, changed) = match entry {
                MapEntry::Reference(path) => {
                    found.link(&path);
                    continue;
                }
                #[cfg(not(windows))]
                MapEntry::Failed(path, error, folder) => {
                    found.gap(
                        &path,
                        Gap::from_io(&error),
                        if folder { FOLDER } else { ENTRY },
                        error.raw_os_error(),
                    );
                    continue;
                }
                MapEntry::Unavailable(path, gap) => {
                    found.unavailable(&path, gap);
                    continue;
                }
                MapEntry::Normal(Entry::Skipped) => {
                    found.gap(folder.path(), Gap::Other, FOLDER, None);
                    continue;
                }
                MapEntry::Normal(Entry::Directory(path, expected)) => {
                    if self.without.is(&path) {
                        found.excluded(&path);
                    } else {
                        folder.enter(path, expected, grouped);
                    }
                    continue;
                }
                MapEntry::Normal(Entry::File(path, len, _, changed)) => (path, len, changed),
                MapEntry::Metadata(path, len, changed) => {
                    found.metadata(&path);
                    (path, len, changed)
                }
            };
            // Use the existing directory record, even for locked system files.
            found.bytes = found.bytes.saturating_add(len);
            found.files += 1;
            if let Some(file) = measured_file(path, len, changed) {
                found.largest.push(file);
            } else {
                // The file remains part of the measured totals.
                found.truncate();
            }
        }
    }
}

/// Read directory metadata only. Logical sizes count each path, including
/// hard links. This is deliberately not an estimate of physically freeable space.
/// The folders in `without` are left out, unless `root` itself is one.
pub(crate) fn scan_watched(
    root: &Path,
    cancel: &AtomicBool,
    watch: &Watch,
    without: &LeftOut,
) -> io::Result<(SpaceMap, Vec<MapNote>)> {
    cancelled(cancel)?;
    let ancestors = hold_chain(root, |p| DirGuard::open_with(p, Access::MapParent))?;
    let root_text = root.to_str().ok_or_else(invalid_directory)?;
    let mapper = Mapper {
        root,
        whole_drive: drive_root(root_text).is_some()
            && crate::Core::platform::local_capacity_drive(root),
        retries: AtomicUsize::new(144),
        cancel,
        watch,
        without,
    };
    let table = if mapper.whole_drive {
        ntfs::read(root, cancel, watch, without)
    } else {
        None
    };
    cancelled(cancel)?;
    let (mut map, notes) = if let Some(found) = table {
        found
    } else {
        // Nobody knows how many folders there are, but the files that have
        // been measured take up about that part of the drive's used space.
        let used = drive_root(root_text)
            .and_then(|_| crate::Core::platform::disk_space(root).ok())
            .map_or(0, |(free, total)| total.saturating_sub(free));
        watch.begin(used);
        let mut lanes = Lanes::default();
        let lane = lanes.drive(root);
        let output = walk::walk(&mapper, Plan::new(lanes.media), &[lane], cancel, |next| next());
        cancelled(cancel)?;
        output.ok_or_else(|| io::Error::from(io::ErrorKind::Interrupted))??
    };
    revalidate_read_directories(&ancestors)?;
    map.bytes = map.folders[0].bytes;
    map.files = map.folders[0].files;
    if mapper.whole_drive {
        map.used_bytes = crate::Core::platform::disk_space(root)
            .ok()
            .and_then(|(free, total)| total.checked_sub(free).filter(|_| total > 0));
        cancelled(cancel)?;
        sort_files(&mut map.system_files);
    }
    cancelled(cancel)?;
    sort_files(&mut map.largest);
    cancelled(cancel)?;
    let live = notes.finish(&mut map);
    Ok((map, live))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    static ID: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "spaceclarity-map-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn system_files_require_the_drive_root_and_an_exact_name() {
        for name in ["pagefile.sys", "HIBERFIL.SYS", "SwapFile.Sys"] {
            assert!(system_file(r"C:\", &format!("c:/{name}")));
            assert!(system_file(r"\\?\D:\", &format!(r"\\?\D:\{name}")));
        }
        for path in [
            r"D:\pagefile.sys",
            r"C:\folder\pagefile.sys",
            r"C:\..\pagefile.sys",
            r"C:\pagefile.sys.bak",
            r"C:\pagefile.sys:data",
            r"C:\pagefile.sys\",
            r"C:pagefile.sys",
            r"\\host\share\hiberfil.sys",
            r"C:\other.sys",
            "C:\u{202E}pagefile.sys",
        ] {
            assert!(!system_file(r"C:\", path), "{path}");
        }
        assert!(!system_file(r"C:\folder", r"C:\folder\swapfile.sys"));
        let t = Fixture::new();
        fs::write(t.0.join("hiberfil.sys"), [0; 17]).unwrap();
        let m = scan(&t.0, &AtomicBool::new(false)).unwrap();
        assert_eq!((m.files, m.bytes), (1, 17));
        assert!(m.used_bytes.is_none() && m.system_files.is_empty());
    }

    #[test]
    fn folders_that_settings_leaves_out_are_counted_but_not_read() {
        let t = Fixture::new();
        for folder in ["a/kept", "a/out/deeper", "b/out"] {
            fs::create_dir_all(t.0.join(folder)).unwrap();
            fs::write(t.0.join(folder).join("file"), [0; 100]).unwrap();
        }
        let without = |folders: &[&str]| {
            let folders = folders.iter().map(|folder| t.0.join(folder)).collect();
            let (stop, watch) = (AtomicBool::new(false), Watch::default());
            scan_watched(&t.0, &stop, &watch, &LeftOut::of(folders)).unwrap()
        };
        let (map, notes) = without(&["A/Out"]);
        let excluded = map.coverage.excluded.len();
        assert_eq!(
            (map.files, map.bytes, map.skipped, excluded),
            (2, 200, 0, 1)
        );
        assert!(map.folders.iter().all(|f| !f.path.contains("deeper")));
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].reason, EXCLUDED);
        assert_eq!(Path::new(&notes[0].path), t.0.join("a/out"));
        // A saved map knows them as well.
        let saved = map.saved_notes();
        assert_eq!(
            (saved[0].path.as_str(), saved[0].reason),
            (notes[0].path.as_str(), EXCLUDED)
        );
        // A folder that was chosen for the map is always read.
        let (map, _) = without(&["", "a"]);
        assert_eq!((map.files, map.coverage.excluded.len()), (1, 1));
        let (map, notes) = without(&[]);
        assert_eq!((map.files, map.coverage.excluded.len()), (3, 0));
        assert!(notes.is_empty() && map.saved_notes().is_empty());
    }

    #[test]
    fn drive_summary_round_trips_without_inflating_totals_or_requiring_a_top_file() {
        let t = Fixture::new();
        let out = t.0.join("drive-summary.axn2");
        let mut map = SpaceMap {
            root: r"C:\".into(),
            used_bytes: Some(2_013),
            bytes: 2_000,
            files: 44,
            largest: (0..40)
                .map(|i| BigFile {
                    path: format!(r"C:\Users\test{i}"),
                    bytes: 45,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        map.record_system_file(r"C:\pagefile.sys", 19);
        map.record_system_file(r"c:/PAGEFILE.SYS", 19);
        map.record_system_file(r"C:\swapfile.sys", 2);
        map.record_system_file(r"C:\hiberfil.sys", 5);
        map.record_system_file(r"C:\Users\pagefile.sys", 99);
        assert_eq!(map.system_files.len(), 3);
        assert_eq!((map.files, map.bytes), (44, 2_000));
        assert_eq!(map.largest.len(), 40);
        assert!(map.valid_drive_summary());
        let report = crate::Core::storage::Report::new(&[], Some(map.clone()));
        crate::Core::storage::write_report(&out, &report).unwrap();
        assert_eq!(crate::Core::storage::read_report(&out).unwrap(), report);
        let empty = SpaceMap {
            root: map.root.clone(),
            ..Default::default()
        };
        let report = crate::Core::storage::Report::new(&[], Some(empty));
        crate::Core::storage::write_report(&out, &report).unwrap();
        let text = fs::read_to_string(&out).unwrap();
        assert!(text.contains("system_files: []") && text.contains("used_bytes: null"));
        assert_eq!(crate::Core::storage::read_report(&out).unwrap(), report);
        for bad in [r"C:\PAGEFILE.SYS", r"C:\secret.txt", r"D:\swapfile.sys"] {
            map.system_files[1].path = bad.to_owned();
            assert!(!map.valid_drive_summary());
        }
        map.system_files[1].path = r"C:\swapfile.sys".to_owned();
        map.system_files[1].bytes = u64::MAX;
        assert!(!map.valid_drive_summary());
        map.system_files.clear();
        map.root = r"C:\Users".to_owned();
        assert!(!map.valid_drive_summary());
    }

    #[test]
    fn direct_details_show_every_immediate_file_in_descending_order() {
        let t = Fixture::new();
        let child = t.0.join("nested");
        fs::create_dir(&child).unwrap();
        fs::write(child.join("hidden"), [0; 100]).unwrap();
        for (name, size) in [("z", 5), ("a", 5), ("b", 7), ("c", 0)] {
            fs::write(t.0.join(name), vec![0; size]).unwrap();
        }
        let stop = AtomicBool::new(false);
        let (all, skipped) = direct_files(&t.0, &stop).unwrap();
        assert_eq!(skipped, 0);
        assert_eq!(all.len(), 4);
        for (row, (name, size)) in all.iter().zip([("b", 7), ("a", 5), ("z", 5), ("c", 0)]) {
            assert_eq!(Path::new(&row.path), t.0.join(name));
            assert_eq!(row.bytes, size);
        }
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            direct_files(&t.0, &stop).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[cfg(unix)]
    #[test]
    fn direct_details_exclude_references_and_reject_a_linked_ancestor() {
        let t = Fixture::new();
        let child = t.0.join("actual");
        fs::create_dir_all(child.join("sub")).unwrap();
        fs::write(child.join("sub/hidden"), b"inside").unwrap();
        let alias = t.0.join("alias");
        std::os::unix::fs::symlink(&child, &alias).unwrap();
        std::os::unix::fs::symlink(child.join("sub/hidden"), t.0.join("link")).unwrap();
        let stop = AtomicBool::new(false);
        assert_eq!(direct_files(&t.0, &stop).unwrap(), (vec![], 0));
        assert!(direct_files(&alias.join("sub"), &stop).is_err());
    }

    #[test]
    fn the_share_that_is_done_only_grows_and_ends_with_the_scan() {
        let watch = Watch::default();
        assert_eq!(watch.share(), Some(0.0));
        watch.begin(0);
        assert_eq!(watch.share(), None);
        watch.begin(400);
        for (more, share) in [(0, 0.0), (100, 0.25), (200, 0.75), (900, 0.99)] {
            watch.add(more);
            assert_eq!(watch.share(), Some(share));
        }
        let t = Fixture::new();
        fs::write(t.0.join("file"), b"abcd").unwrap();
        scan_watched(&t.0, &AtomicBool::new(false), &watch, &LeftOut::default()).unwrap();
        assert_eq!(watch.share(), Some(1.0));
    }

    #[cfg(unix)]
    #[test]
    fn four_hundred_links_are_inventoried_once_without_following_cycles() {
        let t = Fixture::new();
        fs::write(t.0.join("measured"), b"abcd").unwrap();
        for i in 0..400 {
            std::os::unix::fs::symlink(&t.0, t.0.join(format!("link-{i}"))).unwrap();
        }
        let (stop, watch) = (AtomicBool::new(false), Watch::default());
        let (map, notes) = scan_watched(&t.0, &stop, &watch, &LeftOut::default()).unwrap();
        assert_eq!(
            (map.bytes, map.files, map.coverage.links, map.skipped),
            (4, 1, 400, 0)
        );
        assert_eq!(notes.len(), 400);
        assert!(
            notes
                .iter()
                .all(|n| n.path.contains("link-") && n.reason.contains("Link"))
        );
        let report = crate::Core::storage::Report::new(&[], Some(map));
        let out = t.0.join("coverage.axn2");
        crate::Core::storage::write_report(&out, &report).unwrap();
        assert_eq!(crate::Core::storage::read_report(&out).unwrap(), report);
        assert!(!fs::read_to_string(&out).unwrap().contains("link-"));
    }

    #[test]
    fn read_failures_precede_metadata_without_losing_any_diagnostic_rows() {
        let mut notes = Notes::default();
        let mut map = SpaceMap::default();
        for _ in 0..4104 {
            notes.info(
                Path::new("archive"),
                "File",
                "File size read without opening the file.",
            );
        }
        for cause in [
            Gap::Denied,
            Gap::Busy,
            Gap::Changed,
            Gap::Cloud,
            Gap::Device,
            Gap::Other,
            Gap::Unreadable,
        ] {
            map.gap(&mut notes, Path::new("a\nb"), cause, FOLDER, None);
        }
        let rows = notes.finish(&mut map);
        assert_eq!(rows.len(), 4104 + 7);
        assert_eq!(map.skipped, 7);
        let c = map.coverage;
        assert_eq!(
            (c.denied, c.busy, c.changed, c.cloud, c.other),
            (1, 1, 1, 1, 3)
        );
        assert!(
            rows[..7]
                .iter()
                .all(|n| !n.path.contains('\n') && n.path.starts_with('a'))
        );
        assert!(rows[0].reason.contains("denied"));
    }

    #[test]
    fn unreadable_paths_and_codes_survive_axn2_without_informational_notes() {
        let t = Fixture::new();
        let mut map = SpaceMap::default();
        let mut notes = Notes::default();
        notes.info(
            Path::new("link-only"),
            "Link",
            "Link recorded without following its target.",
        );
        map.gap(
            &mut notes,
            Path::new(r"C:\Protected"),
            Gap::Denied,
            FOLDER,
            Some(5),
        );
        map.gap(
            &mut notes,
            Path::new(r"C:\Work\active"),
            Gap::Busy,
            FOLDER,
            Some(32),
        );
        map.gap(
            &mut notes,
            Path::new(r"C:\Work\bad.dat"),
            Gap::Unreadable,
            FILE,
            None,
        );
        let live = notes.finish(&mut map);
        assert_eq!(live.len(), 4);
        assert_eq!(live[3].category, 0);
        let out = t.0.join("read-errors.axn2");
        let report = crate::Core::storage::Report::new(&[], Some(map));
        crate::Core::storage::write_report(&out, &report).unwrap();
        let text = fs::read_to_string(&out).unwrap();
        assert!(text.starts_with("axondoc"));
        assert!(!text.contains("link-only") && !text.contains("denied access"));
        let opened = crate::Core::storage::read_report(&out).unwrap();
        assert_eq!(opened, report);
        let rows = opened.space_map.unwrap().saved_notes();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            (
                rows[0].path.as_str(),
                rows[0].category,
                rows[0].kind,
                rows[0].os_error
            ),
            (r"C:\Protected", 2, "Folder", Some(5))
        );
        assert_eq!((rows[1].category, rows[1].os_error), (3, Some(32)));
        assert_eq!(
            (rows[2].category, rows[2].kind, rows[2].os_error),
            (6, "File", None)
        );
        assert_eq!(rows[2].reason, Gap::Unreadable.reason());
        assert!(
            crate::Core::storage::sample_report()
                .unwrap()
                .space_map
                .unwrap()
                .saved_notes()
                .is_empty()
        );
    }

    #[test]
    fn all_issues_reopen_without_trusting_imported_diagnostic_text() {
        let mut map = SpaceMap::default();
        let mut notes = Notes::default();
        let path = r"C:\One";
        map.gap(&mut notes, Path::new(path), Gap::Denied, FOLDER, Some(5));
        map.gap(&mut notes, Path::new(r"C:\Two"), Gap::Changed, FOLDER, None);
        assert_eq!(notes.finish(&mut map).len(), 2);
        assert_eq!(map.skipped, 2);
        assert_eq!(map.saved_notes().len(), 2);
        map.unreadable[0].path = "C:\\file\nspoof\u{202e}name".into();
        assert_eq!(map.saved_notes()[0].path, "C:\\file�spoof�name");
        map.unreadable.push(map.unreadable[0].clone());
        assert_eq!(map.saved_notes().len(), 2);
        map.unreadable.pop();
        map.unreadable[0].cause = 255;
        map.unreadable[1].kind = 255;
        assert!(map.saved_notes().is_empty());
    }

    #[test]
    fn all_child_rows_retain_individual_totals_and_parent_files() {
        let t = Fixture::new();
        for i in 0..12 {
            let sub = t.0.join(i.to_string()).join("sub");
            fs::create_dir_all(&sub).unwrap();
            fs::write(sub.join("nested"), [0; 7]).unwrap();
            fs::write(sub.parent().unwrap().join("inside"), [0; 3]).unwrap();
        }
        fs::write(t.0.join("outside"), [0; 8]).unwrap();
        let stop = AtomicBool::new(false);
        let m = scan(&t.0, &stop).unwrap();
        assert_eq!((m.bytes, m.files, m.skipped), (128, 25, 0));
        assert_eq!(m.folders.len(), 25);
        assert_eq!(m.coverage.compacted, 0);
        let child_bytes = m.children(&t.0).iter().map(|f| f.bytes).sum::<u64>();
        assert_eq!(child_bytes + 8, m.bytes);
    }

    #[test]
    fn aggregates_folders_and_orders_biggest_files() {
        let t = Fixture::new();
        let nested = t.0.join("one").join("two");
        fs::create_dir_all(&nested).unwrap();
        for n in 1..=50 {
            fs::write(nested.join(n.to_string()), vec![0u8; n]).unwrap();
        }
        fs::write(t.0.join("root-file"), b"0123456789").unwrap();
        let m = scan(&t.0, &AtomicBool::new(false)).unwrap();
        assert_eq!((m.bytes, m.files), (1285, 51));
        assert_eq!(m.children(&t.0)[0].files, 50);
        assert_eq!(m.children(&t.0.join("one"))[0].bytes, 1275);
        assert_eq!(m.largest.len(), 51);
        assert_eq!(m.largest[0].bytes, 50);
        assert_eq!(m.largest.last().unwrap().bytes, 1);
        let report = crate::Core::storage::Report::new(&[], Some(m));
        let out = t.0.join("complete.axn2");
        crate::Core::storage::write_report(&out, &report).unwrap();
        assert_eq!(crate::Core::storage::read_report(&out).unwrap(), report);
    }

    #[cfg(unix)]
    #[test]
    fn non_unicode_folders_keep_their_measured_bytes_separate_from_root_files() {
        use std::os::unix::ffi::OsStrExt;
        let t = Fixture::new();
        let nested =
            t.0.join(std::ffi::OsStr::from_bytes(b"branch-\xff"))
                .join("child");
        fs::create_dir_all(&nested).unwrap();
        fs::write(nested.join("large"), [1; 200]).unwrap();
        fs::write(t.0.join("small"), [7; 3]).unwrap();
        let m = scan(&t.0, &AtomicBool::new(false)).unwrap();
        assert!(m.truncated);
        assert_eq!(m.skipped, 0);
        assert_eq!(m.coverage.compacted, 2);
        assert_eq!(
            (m.folders[0].grouped_bytes, m.folders[0].grouped_files),
            (200, 1)
        );
        assert_eq!(m.folders.len(), 1);
        assert_eq!((m.files, m.bytes), (2, 203));
        assert_eq!(m.folders[0].bytes, m.bytes);
        let report = crate::Core::storage::Report::new(&[], Some(m));
        let out = t.0.join("partial.axn2");
        crate::Core::storage::write_report(&out, &report).unwrap();
        assert_eq!(crate::Core::storage::read_report(&out).unwrap(), report);
    }

    #[test]
    fn every_folder_above_an_unreadable_entry_is_uncertain() {
        let mut map = SpaceMap {
            root: r"C:\Users".into(),
            skipped: 1,
            unreadable: vec![sample_gap(r"C:\Users\Ann\Docs\Private")],
            ..Default::default()
        };
        let gaps = map.gaps();
        for folder in [
            r"C:\Users",
            "c:/Users/",
            r"C:\Users\Ann",
            r"C:\Users\Ann\Docs",
            r"C:\Users\Ann\Docs\Private",
        ] {
            assert!(gaps.contains(folder), "{folder}");
        }
        for folder in [
            r"C:\Users\Ann\Music",
            r"C:\Users\Ann\Docs\Notes",
            r"C:\Users\Ann\Docs\Private2",
            r"C:\Users\Bob",
        ] {
            assert!(!gaps.contains(folder), "{folder}");
        }
        // The saved record shows hidden characters as replacements.
        let name = "C:\\Users\\a\u{202e}b";
        map.unreadable = vec![sample_gap(&safe_display(&format!(r"{name}\c")))];
        assert!(map.gaps().contains(name));
        assert!(!map.gaps().contains(r"C:\Users\ab"));
        // On Unix a backslash is part of a name.
        let unix = SpaceMap {
            root: "/home".into(),
            skipped: 1,
            unreadable: vec![sample_gap("/home/ann/x\\y")],
            ..Default::default()
        };
        let gaps = unix.gaps();
        for folder in ["/home", "/home/ann", "/home/ann/x\\y"] {
            assert!(gaps.contains(folder), "{folder}");
        }
        assert!(!gaps.contains("/home/ann/x"));
        // An earlier report counts its gaps without paths. Only its root is
        // known to be affected.
        map.unreadable.clear();
        assert!(!map.gaps_located());
        let gaps = map.gaps();
        assert!(gaps.contains(r"C:\Users") && !gaps.contains(r"C:\Users\Ann"));
        // A complete map has no uncertain folders.
        map.skipped = 0;
        assert!(map.gaps_located() && !map.gaps().contains(r"C:\Users"));
    }

    #[test]
    fn a_saved_map_retains_more_than_four_thousand_unreadable_paths() {
        let mut map = SpaceMap::default();
        let mut notes = Notes::default();
        for i in 0..4100 {
            map.gap(
                &mut notes,
                Path::new(&format!(r"C:\denied\{i}")),
                Gap::Denied,
                FOLDER,
                Some(5),
            );
        }
        assert_eq!(notes.finish(&mut map).len(), 4100);
        let rows = map.saved_notes();
        assert_eq!(rows.len(), 4100);
        assert_eq!(rows.last().unwrap().path, r"C:\denied\4099");
    }

    #[cfg(unix)]
    #[test]
    fn unrepresentable_paths_still_contribute_their_logical_sizes() {
        use std::os::unix::ffi::OsStrExt;
        let t = Fixture::new();
        fs::write(
            t.0.join(std::ffi::OsStr::from_bytes(b"broken-\xff")),
            [0; 50],
        )
        .unwrap();
        fs::write(t.0.join("small"), [0; 5]).unwrap();
        let map = scan(&t.0, &AtomicBool::new(false)).unwrap();
        assert_eq!((map.files, map.bytes, map.skipped), (2, 55, 0));
        assert_eq!(map.largest.len(), 1);
        assert!(map.largest[0].path.ends_with("small"));
        assert!(map.truncated);
    }

    #[test]
    fn logical_bytes_include_each_hard_link_and_sparse_file_length() {
        let t = Fixture::new();
        let path = t.0.join("data");
        fs::File::create(&path).unwrap().set_len(8192).unwrap();
        fs::hard_link(&path, t.0.join("other")).unwrap();
        let m = scan(&t.0, &AtomicBool::new(false)).unwrap();
        assert_eq!((m.bytes, m.files), (16_384, 2));
        assert!(!m.truncated);
    }

    #[cfg(windows)]
    #[test]
    fn windows_skips_cloud_only_but_counts_local_sparse_files() {
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_SPARSE_FILE,
        };
        for flag in [
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
        ] {
            assert!(cloud_placeholder(flag));
            assert!(cloud_placeholder(flag | FILE_ATTRIBUTE_DIRECTORY));
        }
        assert!(!cloud_placeholder(FILE_ATTRIBUTE_SPARSE_FILE));
        assert!(!cloud_placeholder(FILE_ATTRIBUTE_DIRECTORY));
    }

    #[cfg(windows)]
    #[test]
    fn directory_cursor_handles_multiple_batches_and_utf16_names() {
        let t = Fixture::new();
        for n in 0..150 {
            fs::write(t.0.join(format!("文档-{n:03}.txt")), [1, 2, 3]).unwrap();
        }
        let map = scan(&t.0, &AtomicBool::new(false)).unwrap();
        assert_eq!((map.files, map.bytes, map.skipped), (150, 450, 0));
        assert_eq!(map.largest.len(), 150);
        assert!(map.largest.iter().all(|f| f.path.contains("文档-")));
    }

    #[cfg(windows)]
    #[test]
    fn inventory_coexists_with_writers_while_cleanup_rechecks_stay_strict() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ADD_FILE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let t = Fixture::new();
        let busy = t.0.join("active");
        fs::create_dir(&busy).unwrap();
        fs::write(busy.join("data"), b"payload").unwrap();
        // FILE_ADD_FILE is genuine write access on a directory. An attributes-
        // only handle would not exercise the kernel's write sharing checks.
        let writer = || {
            fs::OpenOptions::new()
                .access_mode(FILE_ADD_FILE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&busy)
        };
        let first = writer().unwrap();
        let pins = hold_read_directories(&busy).unwrap();
        let second = writer().unwrap();
        assert!(hold_directories(&busy).is_err());
        revalidate_read_directories(&pins).unwrap();
        let map = scan(&t.0, &AtomicBool::new(false)).unwrap();
        assert_eq!((map.bytes, map.files, map.skipped), (7, 1, 0));
        drop((first, second));
        let moved = t.0.join("moved");
        assert!(fs::rename(&busy, &moved).is_err());
        drop(pins);
        fs::rename(&busy, &moved).unwrap();
        assert!(hold_directories(&moved).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn inventory_rejects_redirected_routes_and_mismatched_directory_ids() {
        let t = Fixture::new();
        let a = t.0.join("one");
        let b = t.0.join("two");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let mut guard = DirGuard::open_read(&a).unwrap();
        verify_read_path(&guard.handle, &a).unwrap();
        assert!(verify_read_path(&guard.handle, &b).is_err());
        assert!(Frame::open(&b, Some(guard.id.index)).is_err());
        // Model an ancestor redirect without requiring a privileged junction.
        // The old handle still identifies a normal directory, but the reopened
        // path now reaches another one.
        guard.path = b;
        assert!(guard.revalidate().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn read_chain_rejects_a_replaced_directory_or_new_symlink() {
        use std::os::unix::fs::symlink;
        let t = Fixture::new();
        let a = t.0.join("one");
        let b = t.0.join("two");
        fs::create_dir(&a).unwrap();
        let guards = hold_read_directories(&a).unwrap();
        revalidate_read_directories(&guards).unwrap();
        fs::rename(&a, &b).unwrap();
        fs::create_dir(&a).unwrap();
        assert!(revalidate_read_directories(&guards).is_err());
        fs::remove_dir(&a).unwrap();
        symlink(&b, &a).unwrap();
        assert!(revalidate_read_directories(&guards).is_err());
        assert!(hold_read_directories(&a).is_err());
    }

    #[test]
    fn cancellation_returns_no_partial_report() {
        let t = Fixture::new();
        assert_eq!(
            scan(&t.0, &AtomicBool::new(true)).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[test]
    #[cfg(unix)]
    fn excludes_symlinks_and_linked_ancestors() {
        use std::os::unix::fs::symlink;
        let t = Fixture::new();
        let outside = Fixture::new();
        fs::write(outside.0.join("outside"), b"data").unwrap();
        symlink(&outside.0, t.0.join("linked")).unwrap();
        let result = scan(&t.0, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            (result.bytes, result.skipped, result.coverage.links),
            (0, 0, 1)
        );
        assert!(scan(&t.0.join("linked"), &AtomicBool::new(false)).is_err());
    }
}
