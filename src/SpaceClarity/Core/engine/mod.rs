//! The only path from a disk scan to a destructive operation.
//! Saved scan reports contain summaries and cannot construct a live review.
pub(crate) mod chosen;
pub(crate) mod compact;
pub(crate) mod duplicates;
pub(crate) mod fs_guard;
mod listing;
mod measure;
pub mod progress;
mod recycling;
mod remove;
pub(crate) mod uninstalled;
mod whole;
use measure::{Measured, Walk};
#[cfg(test)]
use measure::{inventory_outside_protected_directories, managed_size};
use progress::Progress;
use recycling::Destination;

use crate::Core::catalog::{self, Action, Rule, WindowsTarget};
use crate::Core::localise::{diagnostic, t};
use crate::Core::platform;
use crate::Core::spacemap::{
    Entry as ScanEntry, Frame, hold_read_directories, revalidate_read_directories, safe_display,
};
#[cfg(all(windows, test))]
use fs_guard::pin_directories;
use fs_guard::{Access, CleanupPins, Identity, Stamp, open, regular_absolute};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
struct Entry {
    path: PathBuf,
    stamp: Stamp,
}

#[derive(Clone, Debug)]
enum Review {
    Demo,
    System,
    Bin {
        live: bool,
        /// False when Windows could not list the bin during the scan. That is
        /// not an empty bin, and nothing can be selected until it is listed.
        listed: bool,
        items: Vec<platform::BinItem>,
    },
    Files {
        reviewed: Box<Rule>,
        protected: ProtectedDirectories,
        root: Stamp,
        readonly_files: u64,
        allocated: Option<u64>,
        entries: Vec<Entry>,
        dirs: Vec<Entry>,
    },
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub rule: Rule,
    pub bytes: u64,
    pub files: u64,
    review: Arc<Review>,
}

fn bin_bytes(items: &[platform::BinItem]) -> u64 {
    // A folder may have no size property. Its item count and identity still
    // participate in the review, but it cannot contribute an estimated size.
    items
        .iter()
        .filter_map(|item| item.bytes)
        .fold(0, u64::saturating_add)
}

impl Finding {
    fn from_bin_items(rule: Rule, items: Vec<platform::BinItem>, live: bool) -> Self {
        Self {
            rule,
            bytes: bin_bytes(&items),
            files: items.len() as u64,
            review: Arc::new(Review::Bin {
                live,
                listed: true,
                items,
            }),
        }
    }

    /// A bin row whose listing failed or changed during the scan. Reopening
    /// it lists the bin again. It never persists or selects an item.
    pub(crate) fn unlisted_bin(rule: Rule) -> Self {
        Self {
            rule,
            bytes: 0,
            files: 0,
            review: Arc::new(Review::Bin {
                live: true,
                listed: false,
                items: Vec::new(),
            }),
        }
    }

    /// Whether the scan could list this Recycle Bin row. Other rows count as listed.
    pub(crate) fn bin_listed(&self) -> bool {
        !matches!(self.review.as_ref(), Review::Bin { listed: false, .. })
    }

    pub(crate) fn bin_items(&self) -> &[platform::BinItem] {
        match self.review.as_ref() {
            Review::Bin { items, .. } => items,
            _ => &[],
        }
    }

    /// Freeze either a refreshed listing or the exact checked subset. Only a
    /// live Shell scan can grant an inventory native deletion authority.
    pub(crate) fn with_bin_items(&self, items: Vec<platform::BinItem>) -> Self {
        let live = matches!(self.review.as_ref(), Review::Bin { live: true, .. });
        Self::from_bin_items(self.rule.clone(), items, live)
    }

    /// The allocation of the exact single-link files in this review. System
    /// estimates and partially measured locations cannot fund a cleanup plan.
    pub(crate) fn allocated_bytes(&self) -> Option<u64> {
        match self.review.as_ref() {
            Review::Files { allocated, .. } => *allocated,
            Review::System | Review::Bin { .. } => None,
            Review::Demo => Some(self.bytes),
        }
    }

    pub fn readonly_files(&self) -> u64 {
        match self.review.as_ref() {
            Review::Files { readonly_files, .. } => *readonly_files,
            Review::Demo | Review::System | Review::Bin { .. } => 0,
        }
    }

    pub fn demo(rule: Rule, bytes: u64, files: u64) -> Self {
        Self {
            rule,
            bytes,
            files,
            review: Arc::new(Review::Demo),
        }
    }
}

/// Private, display-only information for the current cleanup. No filesystem
/// or Shell capability and no serialization into scan reports or shared cards.
#[derive(Clone, Debug)]
pub struct SkippedItem {
    /// What the entry is headed with: a path's own name, or a whole label.
    pub title: String,
    pub name: String,
    pub reason: &'static str,
    pub advice: &'static str,
}

type Explanation = (&'static str, &'static str);
const RETRY: &str = "Scan again to review it.";
const RECHECK: &str = "Leave it alone unless a new scan offers it for review.";
const CHECK_BIN: &str = "Check the Recycle Bin and scan again before retrying.";
const CANCELLED: Explanation = ("Cleanup was stopped.", RETRY);
const GUARD: Explanation = ("The location could not be verified.", RECHECK);
const CHANGED: Explanation = ("The item changed or is no longer eligible.", RECHECK);
const UNKNOWN_BIN: Explanation = ("Removal could not be verified.", CHECK_BIN);
const RETAINED_BIN: Explanation = ("The item is still in the Recycle Bin.", CHECK_BIN);
const MANAGED: Explanation = (
    "The system action failed.",
    "Use the app or Windows settings to review this action.",
);

fn file_failure(error: &io::Error) -> Explanation {
    if cfg!(windows) && matches!(error.raw_os_error(), Some(32 | 33)) {
        return (
            "The file is in use.",
            "Close the app using it, then scan again.",
        );
    }
    match error.kind() {
        io::ErrorKind::NotFound => (
            "The item is no longer here.",
            "No action is needed. Scan again to refresh the list.",
        ),
        io::ErrorKind::PermissionDenied => (
            "Access was denied.",
            "Leave it in place. Do not override its permissions.",
        ),
        io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput => CHANGED,
        _ => ("The operation failed.", RETRY),
    }
}

fn bin_display(item: &platform::BinItem) -> String {
    if item.original_folder.is_empty() {
        item.name.clone()
    } else {
        // For display only. No filesystem operation ever consumes this string.
        format!(
            r"{}\{}",
            item.original_folder.trim_end_matches('\\'),
            item.name
        )
    }
}

#[derive(Default, Debug)]
pub struct Outcome {
    pub recovered: Vec<crate::Core::history::Recovery>,
    pub removed: u64,
    /// Logical bytes of permanently removed files. Recycled file bytes are excluded.
    pub bytes: u64,
    pub recycled_bytes: u64,
    pub recycled_files: u64,
    pub handoffs: u64,
    pub system_actions: u64,
    pub skipped: u64,
    pub skips: Vec<SkippedItem>,
    pub messages: Vec<String>,
    pub repacked: Option<Repacked>,
}

/// What was done with files that are all still there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Change {
    /// Windows stores them in less space.
    #[default]
    Compressed,
    /// It stores them as before again.
    Unpacked,
    /// Copies became other names for one file.
    Linked,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Repacked {
    pub change: Change,
    pub files: u64,
    /// The space that this freed, or took up again.
    pub bytes: u64,
}

impl Repacked {
    pub(crate) fn none(change: Change) -> Self {
        Self {
            change,
            files: 0,
            bytes: 0,
        }
    }
}

impl Outcome {
    /// A path is headed by its own name, with the full path beside it.
    fn skip(&mut self, name: String, explanation: Explanation) {
        let title = name
            .rsplit(['/', '\\'])
            .find(|part| !part.is_empty())
            .unwrap_or(&name)
            .to_owned();
        self.record_skip(title, name, explanation);
    }

    /// A label is shown whole, even if a Steam game's name contains a slash.
    fn skip_label(&mut self, label: String, explanation: Explanation) {
        self.record_skip(label.clone(), label, explanation);
    }

    fn record_skip(&mut self, title: String, name: String, (reason, advice): Explanation) {
        // Untrusted file names must not inject extra rows or reorder the log.
        self.skips.push(SkippedItem {
            title: safe_display(&title),
            name: safe_display(&name),
            reason,
            advice,
        });
        self.skipped += 1;
    }

    fn skip_entries(&mut self, entries: &[Entry], explanation: Explanation) {
        for entry in entries {
            self.skip(entry.path.to_string_lossy().into_owned(), explanation);
        }
    }

    fn skip_row(&mut self, row: &Finding, explanation: Explanation) {
        match row.review.as_ref() {
            Review::Files { entries, .. } => self.skip_entries(entries, explanation),
            Review::Bin { items, .. } if !items.is_empty() => {
                for item in items {
                    self.skip(bin_display(item), explanation);
                }
            }
            Review::Demo if row.rule.action.removes_files() && row.files > 1 => {
                let label = row.rule.display_label();
                for n in 1..=row.files {
                    self.skip_label(format!("{label} · {n}"), explanation);
                }
            }
            _ => self.skip_label(row.rule.display_label(), explanation),
        }
    }

    pub(crate) fn skip_cancelled(&mut self, row: &Finding) {
        self.skip_row(row, CANCELLED);
    }

    pub fn permanently_removed_files(&self) -> u64 {
        self.removed.saturating_sub(self.recycled_files)
    }
}

fn stopped(cancel: &AtomicBool) -> bool {
    cancel.load(Ordering::Relaxed)
}

fn old_enough(when: SystemTime, days: u64) -> bool {
    if days == 0 {
        return true;
    }
    SystemTime::now()
        .duration_since(when)
        .is_ok_and(|elapsed| elapsed >= Duration::from_secs(days.saturating_mul(86_400)))
}

fn unsafe_root(path: &Path) -> bool {
    if !regular_absolute(path) || path.parent().is_none() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::env;
        fn key(path: &Path) -> String {
            path.to_string_lossy()
                .replace('/', r"\")
                .trim_start_matches(r"\\?\")
                .trim_end_matches('\\')
                .to_lowercase()
        }
        let target = key(path);
        let mut protected: Vec<_> = [
            "USERPROFILE",
            "PUBLIC",
            "ALLUSERSPROFILE",
            "ProgramData",
            "SystemRoot",
            "windir",
            "ProgramFiles",
            "ProgramFiles(x86)",
            "ProgramW6432",
            "LOCALAPPDATA",
            "APPDATA",
        ]
        .iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .collect();
        if let Some(home) = env::var_os("USERPROFILE") {
            let home = PathBuf::from(home);
            for name in [
                "Desktop",
                "Downloads",
                "Pictures",
                "Music",
                "Videos",
                "Documents",
                "AppData",
                "AppData/LocalLow",
                "OneDrive",
                "Saved Games",
            ] {
                protected.push(home.join(name));
            }
        }
        if let Some(system) = env::var_os("SystemRoot") {
            protected.push(PathBuf::from(system).join("System32"));
        }
        if protected.iter().any(|guard| {
            let guard = key(guard);
            target == guard
                || guard
                    .strip_prefix(&target)
                    .is_some_and(|rest| rest.starts_with('\\'))
        }) {
            return true;
        }
    }
    false
}

fn is_runtime(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(".net"))
}

/// Whether a file was made or changed too recently for its rule.
fn recent(stamp: &Stamp, rule: &Rule) -> bool {
    // Windows copies and extracted archives can retain an old last-write
    // time. Require a known, old creation time too, both at scan and removal.
    #[cfg(windows)]
    if rule.min_age_days > 0
        && matches!(
            rule.action,
            Action::Tree | Action::SystemTree | Action::OwnFiles
        )
        && stamp
            .created
            .is_none_or(|created| !old_enough(created, rule.min_age_days))
    {
        return true;
    }
    !old_enough(stamp.modified, rule.min_age_days)
}

fn eligible_file(stamp: &Stamp, rule: &Rule, include_readonly_caches: bool) -> bool {
    !stamp.directory
        && (rule.group != catalog::CUSTOM || stamp.bytes >= rule.min_bytes)
        && stamp.cleanup_allowed()
        && (!stamp.readonly
            || (stamp.readonly_cache_file()
                && ((include_readonly_caches && rule.action == Action::Cache)
                    || catalog::makes_read_only(rule))))
        && !recent(stamp, rule)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ProtectedDirectories {
    installation: Identity,
    data: Identity,
}

impl ProtectedDirectories {
    fn contains(&self, id: &Identity) -> bool {
        self.installation == *id || self.data == *id
    }
}

fn directory_identity(path: &Path) -> io::Result<Identity> {
    let (_, dir) = open(path, Access::Inventory)?;
    if !dir.directory {
        return Err(changed());
    }
    Ok(dir.id)
}

fn protected_directories() -> io::Result<ProtectedDirectories> {
    use crate::Core::storage;

    let exe = std::env::current_exe()?.canonicalize()?;
    let installation = directory_identity(exe.parent().ok_or_else(changed)?)?;
    // Use the same account and validated location that owns the saved reports.
    let data = storage::in_user_scope(|| directory_identity(&storage::app_dir()?))?;
    Ok(ProtectedDirectories { installation, data })
}

#[cfg(test)]
fn inventory(
    rule: Rule,
    cancel: &AtomicBool,
    known: &mut HashSet<Identity>,
    progress: Option<&Progress>,
    include_readonly_caches: bool,
) -> Option<Finding> {
    inventory_outside_protected_directories(
        rule,
        cancel,
        known,
        progress,
        include_readonly_caches,
        &protected_directories().ok()?,
    )
}

fn scan_setup(
    catalogue: Option<Vec<Rule>>,
    progress: Option<&Progress>,
    identify: impl FnOnce() -> io::Result<ProtectedDirectories>,
) -> Option<(Vec<Rule>, Option<ProtectedDirectories>)> {
    let Some(rules) = catalogue else {
        if let Some(p) = progress {
            p.fail("Could not find the Windows cleanup locations. Scan again.");
        }
        return None;
    };
    // Interactive scans must not present partial results as a successful review.
    // Without a progress viewer retain the existing managed-only fallback. The
    // inventory below still requires both verified directories for every removable rule.
    let mut protected = None;
    if rules.iter().any(|r| r.action.removes_files()) {
        protected = identify().ok();
        if protected.is_none()
            && let Some(p) = progress
        {
            p.fail("Could not verify the SpaceClarity folder. Scan again.");
            return None;
        }
    }
    if let Some(p) = progress {
        p.prepare(rules.iter().map(|r| (r.group.as_str(), 1)));
    }
    Some((rules, protected))
}

// Fixed system cleanup roots are the only file-removal rules allowed to
// run with the process's administrator token. Windows.old and hibernation
// are handoffs. Personal paths always use the desktop user's limited token.
fn system_location(action: Action) -> bool {
    action.windows_cleanup() || matches!(action, Action::WindowsOld | Action::Hibernate)
}

fn with_action_access<T>(action: Action, run: impl FnOnce() -> T) -> io::Result<T> {
    // Windows enforces access on each handle. A standard account may be
    // able to read a target or remove a file it owns. Never elevate silently.
    if system_location(action) {
        return Ok(run());
    }
    catalog::with_user_access(run)
}

/// How far a scan got. A failed, partial or stopped scan must never look like
/// a complete one that found nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanStatus {
    /// Every location was checked.
    Complete,
    /// Some locations could not be checked. The findings cover the rest.
    Partial,
    /// The cleanup locations could not be found or checked at all.
    Failed,
    /// Stopped before every location was checked.
    Cancelled,
}

pub struct Scan {
    pub findings: Vec<Finding>,
    pub status: ScanStatus,
    /// Locations that were read and have nothing to clean.
    pub empty: Vec<PathBuf>,
    /// Categories that may be missing something, because a folder from
    /// Settings couldn't be searched. That doesn't make the scan incomplete.
    pub gaps: Vec<&'static str>,
}

/// An empty bin has no row. A listing that failed or changed keeps the row,
/// so the review can list the bin again instead of hiding it.
fn bin_row(
    rule: Rule,
    listing: io::Result<(Vec<platform::BinItem>, (u64, u64))>,
    stopped: bool,
) -> Option<Finding> {
    match listing {
        Ok((items, (_, count))) if items.len() as u64 == count => {
            (!items.is_empty()).then(|| Finding::from_bin_items(rule, items, true))
        }
        _ if stopped => None,
        _ => Some(Finding::unlisted_bin(rule)),
    }
}

/// Decide a scan's status from what happened to its locations.
fn scan_status(
    stopped: bool,
    discovered: bool,
    restricted: bool,
    checked: usize,
    unavailable: usize,
) -> ScanStatus {
    if stopped {
        ScanStatus::Cancelled
    } else if !discovered || (unavailable > 0 && checked == 0) {
        ScanStatus::Failed
    } else if restricted || unavailable > 0 {
        ScanStatus::Partial
    } else {
        ScanStatus::Complete
    }
}

fn scan_mode(
    cancel: &AtomicBool,
    weekly: bool,
    progress: Option<&Progress>,
    include_readonly_caches: bool,
    projects: &catalog::ScanScope,
) -> Scan {
    // Only the interactive scanner supplies progress. CLI and weekly scans
    // run at full speed, as do cleanup and Disk Atlas.
    let pace = progress.map(|_| progress::ScanPace::begin());
    let mut discovered = catalog::discover_for_scan(cancel, weekly, projects);
    let gaps = discovered
        .as_mut()
        .map(|found| std::mem::take(&mut found.gaps))
        .unwrap_or_default();
    // An administrator window that couldn't use the account's own access
    // found only the system locations.
    let mut restricted = discovered.as_ref().is_some_and(|d| d.restricted);
    let Some((rules, protected)) =
        scan_setup(discovered.map(|d| d.rules), progress, protected_directories)
    else {
        return Scan {
            findings: Vec::new(),
            status: scan_status(stopped(cancel), false, false, 0, 0),
            empty: Vec::new(),
            gaps,
        };
    };
    // Without a viewer, removable locations are left out when the
    // SpaceClarity folder can't be verified.
    restricted |= protected.is_none() && rules.iter().any(|r| r.action.removes_files());
    if restricted && let Some(p) = progress {
        p.restrict();
    }
    if let Some(p) = progress {
        p.note_gaps(&gaps);
    }
    let total = rules.len();
    if total == 0
        && let Some(clock) = &pace
    {
        clock.checkpoint(0, 0, cancel);
    }
    let locations = measure::Locations::new(
        &rules,
        protected.as_ref(),
        cancel,
        progress,
        include_readonly_caches,
    );
    let mut rows = Vec::new();
    let mut empty = Vec::new();
    let mut known = HashSet::new();
    let (mut checked, mut unavailable) = (0, 0);
    // Several locations are read at once. They are shown and put together one
    // after the other, in the order of the catalogue. Returns false once the
    // scan was stopped.
    let mut settle = |index: usize, next: Option<&mut dyn FnMut() -> Option<Measured>>| {
        if stopped(cancel) {
            return false;
        }
        let rule = &rules[index];
        if let Some(p) = progress {
            p.start(&rule.group, &rule.display_label());
        }
        let row = if let Some(next) = next {
            locations.show(index);
            let Some(measured) = next() else {
                return false;
            };
            checked += 1;
            if matches!(measured, measure::Measured::Empty) {
                empty.push(rule.path.clone());
            }
            measure::finding(
                rule.clone(),
                measured,
                &mut known,
                protected.as_ref(),
                stopped(cancel),
            )
        } else {
            // Never fall back to elevated access. The status discloses
            // the missing location to every caller.
            unavailable += 1;
            if let Some(p) = progress {
                p.account_unavailable();
            }
            None
        };
        if let (Some(p), Some(clock)) = (progress, &pace) {
            // Keep the active row and its measured value visible until this
            // location's checkpoint. Others are being read in the meantime.
            let bytes = row.as_ref().map_or(0, |f| f.bytes);
            p.settled(bytes);
            if !clock.checkpoint(index + 1, total, cancel) {
                return false;
            }
            p.finish_location(index as u64 + 1, bytes);
        }
        rows.extend(row);
        true
    };
    // The system locations and the account's own need different access in an
    // administrator window. Each group is read with its own.
    let separate = platform::elevation().unwrap_or(true);
    let mut start = 0;
    let mut finished = true;
    while start < total && finished {
        let action = rules[start].action;
        let end = rules[start..]
            .iter()
            .position(|r| separate && system_location(r.action) != system_location(action))
            .map_or(total, |count| start + count);
        let read = with_action_access(action, || {
            locations.read(start..end, weekly, |next| {
                (start..end).all(|index| settle(index, Some(next)))
            })
        });
        finished = read.unwrap_or_else(|_| (start..end).all(|index| settle(index, None)));
        start = end;
    }
    Scan {
        findings: rows,
        status: scan_status(
            !finished || stopped(cancel),
            true,
            restricted,
            checked,
            unavailable,
        ),
        empty,
        gaps,
    }
}

/// Which of these places are not there any more. The path is looked up one
/// folder at a time, never through a link and never on a network drive.
pub fn gone(places: Vec<PathBuf>) -> Vec<PathBuf> {
    let missing = |place: &PathBuf| {
        if !catalog::local_volume(place) {
            return false;
        }
        let mut folders: Vec<_> = place.ancestors().collect();
        folders.reverse();
        for folder in folders {
            match fs::symlink_metadata(folder) {
                Ok(meta) if !measure::link(&meta) => (),
                Ok(_) => return false,
                Err(e) => return e.kind() == io::ErrorKind::NotFound,
            }
        }
        false
    };
    catalog::with_user_access(|| places.into_iter().filter(missing).collect()).unwrap_or_default()
}

pub fn scan(cancel: &AtomicBool, projects: &catalog::ScanScope) -> Scan {
    scan_mode(cancel, false, None, false, projects)
}
pub fn scan_with_progress(
    cancel: &AtomicBool,
    progress: &Progress,
    include_readonly_caches: bool,
    projects: &catalog::ScanScope,
) -> Scan {
    scan_mode(
        cancel,
        false,
        Some(progress),
        include_readonly_caches,
        projects,
    )
}
pub fn scan_weekly(cancel: &AtomicBool, projects: &catalog::ScanScope) -> Scan {
    // Only used to exclude an overlapping custom TEMP. No project scan.
    scan_mode(cancel, true, None, false, projects)
}

fn changed() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        t("Changed since scan or outside the approved location"),
    )
}

fn inspect_live(
    root: &Rule,
    entry: &Entry,
    recycle: bool,
    include_readonly_caches: bool,
) -> io::Result<()> {
    // A separate attempt after a consent prompt must reacquire all pins.
    let pins = CleanupPins::new(entry.path.parent().ok_or_else(changed)?)?;
    inspect_pinned(root, entry, &pins, recycle, include_readonly_caches)
}

fn inspect_pinned(
    root: &Rule,
    entry: &Entry,
    pins: &CleanupPins<'_>,
    recycle: bool,
    include_readonly_caches: bool,
) -> io::Result<()> {
    if !root.action.removes_files()
        || (recycle && !(root.action.is_download() || root.action == Action::OwnFiles))
        || (root.action == Action::Leftover && !root.leftover_target())
        || (root.action.windows_cleanup()
            && (entry.stamp.directory
                || entry.stamp.readonly
                || recycle
                || !root
                    .windows_target()
                    .is_some_and(|target| target.accepts(&root.path, &entry.path))))
        || (!entry.stamp.directory
            && (!catalog::accepts_project_file(root, &entry.path)
                || !catalog::accepts_custom(root, &entry.path)))
        || !entry.path.starts_with(&root.path)
        || !regular_absolute(&entry.path)
    {
        return Err(changed());
    }
    let _parents = pins.below(entry.path.parent().ok_or_else(changed)?)?;
    let mode = if root.action.windows_cleanup() {
        Access::DeleteWindows
    } else if entry.stamp.readonly {
        if recycle || !eligible_file(&entry.stamp, root, include_readonly_caches) {
            return Err(changed());
        }
        Access::DeleteReadonlyCache
    } else if recycle {
        Access::Recycle
    } else {
        Access::Delete
    };
    let (file, current) = open(&entry.path, mode)?;
    if current.id != entry.stamp.id
        || current.directory != entry.stamp.directory
        || !current.cleanup_allowed()
    {
        return Err(changed());
    }
    if !current.directory
        && (current != entry.stamp || !eligible_file(&current, root, include_readonly_caches))
    {
        return Err(changed());
    }
    if root.action.is_download() {
        let meta = file.metadata()?;
        let mut touched = meta.created()?.max(meta.modified()?);
        if root.action == Action::LargeDownload {
            touched = touched.max(meta.accessed()?);
        }
        if current.bytes < root.min_bytes || !old_enough(touched, root.min_age_days) {
            return Err(changed());
        }
    }
    if matches!(mode, Access::DeleteReadonlyCache) {
        fs_guard::remove_readonly_cache(&file, &entry.stamp)
    } else if recycle {
        // Keep all parents pinned and the verified file open across the Shell
        // handoff. The Shell needs share-delete to provide normal Restore semantics.
        if current.directory {
            return Err(changed());
        }
        platform::recycle_file_checked(&entry.path, &file)
    } else {
        // Operates on our handle, never a newly resolved file or subtree.
        fs_guard::remove(&file, &entry.path, current.directory)
    }
}

fn cleanup_failure(rule: &Rule, error: &io::Error) -> Explanation {
    if platform::recycle_too_large(error) {
        return (
            "The item was too large for the Recycle Bin.",
            "Nothing was deleted. Scan again to review your options.",
        );
    }
    if rule.action.windows_cleanup()
        && error.raw_os_error() == Some(5)
        && matches!(platform::elevation(), Ok(false))
    {
        return (
            "Access was denied.",
            "If access is denied, restart as administrator from Home and scan again.",
        );
    }
    file_failure(error)
}

fn removal_failure(rule: &Rule, error: &io::Error, cancel: &AtomicBool) -> Explanation {
    if stopped(cancel) {
        CANCELLED
    } else {
        cleanup_failure(rule, error)
    }
}

fn update_blocked(state: io::Result<bool>) -> Option<Explanation> {
    let reason = match state {
        Ok(false) => return None,
        Ok(true) => "Windows Update is busy or a restart is pending.",
        Err(_) => "Could not check Windows Update.",
    };
    Some((
        reason,
        "Finish Windows updates and restart if prompted, then scan again.",
    ))
}

// Supply the desktop callback only for an interactive cleanup. No caller
// can replace the eligibility, identity and path checks with a prompt.
#[derive(Clone, Copy)]
struct CleanupFeedback<'a> {
    progress: &'a Progress,
    confirm: fn(&str) -> bool,
}

fn confirm_oversized(
    feedback: Option<CleanupFeedback<'_>>,
    error: &io::Error,
    path: &Path,
    bytes: u64,
    folder: bool,
) -> bool {
    feedback.is_some_and(|ui| platform::ask_oversized(error, path, bytes, folder, ui.confirm))
}

fn clean_files(
    row: &Finding,
    rule: &Rule,
    recycle_downloads: bool,
    cancel: &Arc<AtomicBool>,
    out: &mut Outcome,
    feedback: Option<CleanupFeedback<'_>>,
    include_readonly_caches: bool,
) {
    let Review::Files {
        reviewed,
        protected,
        root,
        entries,
        dirs,
        ..
    } = row.review.as_ref()
    else {
        return;
    };
    let windows = rule.windows_target();
    if rule_key(reviewed) != rule_key(rule)
        || (rule.action == Action::Leftover
            && (!rule.leftover_target() || !catalog::user_access_active()))
        || (rule.action.windows_cleanup() && windows.is_none())
        || !rule.action.removes_files()
        || unsafe_root(&rule.path)
        || protected_directories().as_ref().ok() != Some(protected)
    {
        out.skip_row(row, GUARD);
        return;
    }
    let Some(parent) = rule.path.parent() else {
        out.skip_row(row, GUARD);
        return;
    };
    let mut pins = match CleanupPins::new(parent) {
        Ok(parents) => parents,
        Err(e) => {
            out.skip_row(row, cleanup_failure(rule, &e));
            return;
        }
    };
    // A single Shell move must happen before taking a guard that would
    // prevent the root itself from being renamed. Ancestors remain pinned.
    let whole_folder = recycle_downloads && rule.action == Action::Leftover;
    if whole_folder {
        match recycling::folder(row, cancel, platform::recycle_folder_checked, |error| {
            confirm_oversized(feedback, error, &rule.path, row.bytes, true)
        }) {
            Ok(Destination::Recycled) => {
                out.removed += row.files;
                out.recycled_files += row.files;
                out.recycled_bytes = out.recycled_bytes.saturating_add(row.bytes);
                out.messages.push(format!(
                    "{}: {}",
                    rule.display_label(),
                    t("{} file(s) moved to the Recycle Bin.").replacen(
                        "{}",
                        &crate::Core::number(row.files.into()),
                        1
                    )
                ));
                if let Some(p) = feedback {
                    p.progress.advance(row.files);
                }
                return;
            }
            Ok(Destination::ConfirmedPermanent) => {
                // Continue with ordinary handle-based cleanup. No recursive
                // delete, even if the user accepted the permanent option.
            }
            Err(e) => {
                out.skip_row(
                    row,
                    if stopped(cancel) {
                        CANCELLED
                    } else {
                        cleanup_failure(rule, &e)
                    },
                );
                return;
            }
        }
    }
    let root_check = if rule.action.directory() {
        pins.include_root(&rule.path)
    } else {
        open(&rule.path, Access::Inventory).map(|(_, stamp)| stamp)
    };
    let root_stamp = match root_check {
        Ok(opened) => opened,
        Err(e) => {
            out.skip_row(row, cleanup_failure(rule, &e));
            return;
        }
    };
    if root_stamp.id != root.id
        || (whole_folder && root_stamp != *root)
        || root_stamp.directory != rule.action.directory()
        || !root_stamp.cleanup_allowed()
        || (rule.action == Action::Leftover && root_stamp.readonly)
    {
        out.skip_row(row, GUARD);
        return;
    }
    // Tree roots stay pinned during all file operations. An individual file
    // will be reopened using its actual requested access then checked again.
    // Only a folder as a whole is moved by a single request, further above.
    let recycle = rule.action != Action::Leftover && rule.action.recycles(recycle_downloads);
    let mut recycled = 0u64;
    let before = out.removed;
    let results: Vec<Result<bool, Explanation>> = if recycle {
        // The Shell takes one file at a time and may ask about each of them.
        let mut results = Vec::with_capacity(entries.len());
        for entry in entries {
            if stopped(cancel) {
                break;
            }
            let result = recycling::download(
                rule,
                entry,
                cancel,
                || inspect_pinned(rule, entry, &pins, true, false),
                |error| confirm_oversized(feedback, error, &entry.path, entry.stamp.bytes, false),
            );
            results.push(match result {
                Ok(destination) => Ok(destination == Destination::Recycled),
                Err(e) => Err(removal_failure(rule, &e, cancel)),
            });
            if let Some(p) = feedback {
                p.progress.advance(1);
            }
        }
        results.resize_with(entries.len(), || Err(CANCELLED));
        results
    } else {
        let location = remove::Location {
            rule,
            pins: &pins,
            cancel,
            include_readonly_caches,
        };
        let progress = feedback.map(|ui| ui.progress);
        // What tells a project's tool that its build is complete goes first,
        // and the weights of a model. If any of it has to stay, so does the
        // rest.
        let first = if matches!(rule.group.as_str(), catalog::PROJECTS | catalog::MODELS) {
            entries.partition_point(|entry| catalog::goes_first(rule, &entry.path))
        } else {
            0
        };
        let (first, rest) = entries.split_at(first);
        let mut results = remove::files(&location, first, progress);
        let stays = results.iter().find_map(|result| result.err());
        results.extend(match stays {
            Some(reason) => {
                if let Some(progress) = progress {
                    progress.advance(rest.len() as u64);
                }
                vec![Err(reason); rest.len()]
            }
            None => remove::files(&location, rest, progress),
        });
        results
            .into_iter()
            .map(|result| result.map(|()| false))
            .collect()
    };
    // An empty sibling was never part of the byte/file selection. Only
    // prune a directory after this operation removed one of its children.
    let mut touched_dirs = HashSet::<&Path>::new();
    for (entry, result) in entries.iter().zip(results) {
        match result {
            Ok(was_recycled) => {
                out.removed += 1;
                if let Some(parent) = entry.path.parent() {
                    touched_dirs.insert(parent);
                }
                if was_recycled {
                    recycled += 1;
                    out.recycled_files += 1;
                    out.recycled_bytes = out.recycled_bytes.saturating_add(entry.stamp.bytes);
                } else {
                    out.bytes = out.bytes.saturating_add(entry.stamp.bytes);
                }
            }
            Err(explanation) => out.skip(entry.path.to_string_lossy().into_owned(), explanation),
        }
    }
    if recycled > 0 {
        out.messages.push(format!(
            "{}: {}",
            rule.display_label(),
            t("{} file(s) moved to the Recycle Bin.").replacen(
                "{}",
                &crate::Core::number(recycled.into()),
                1
            )
        ));
    }
    let location = remove::Location {
        rule,
        pins: &pins,
        cancel,
        include_readonly_caches: false,
    };
    if remove::folders(&location, dirs, &mut touched_dirs) {
        out.messages.push(format!(
            "{}: {}",
            rule.display_label(),
            t("Read-only folders were kept.")
        ));
    }
    if stopped(cancel) {
        return;
    }
    // Release the root pin only after processing the reviewed descendants.
    // Reopen that exact directory for non-recursive, empty-only disposition.
    // A partial run, replacement or new arrival must leave the folder in place.
    if rule.action == Action::Leftover
        && !stopped(cancel)
        && out.removed - before == entries.len() as u64
        && touched_dirs.contains(rule.path.as_path())
        && pins.release_root(&rule.path).is_ok()
    {
        let root = Entry {
            path: rule.path.clone(),
            stamp: root_stamp,
        };
        let _ = inspect_pinned(rule, &root, &pins, false, false);
    }
}

fn clean_managed(rule: &Rule, out: &mut Outcome) -> io::Result<()> {
    match rule.action {
        Action::Steam(app) => {
            platform::steam_uninstall(app)?;
            out.handoffs += 1;
            out.messages
                .push(t("Steam opened the uninstall request for {}.").replacen(
                    "{}",
                    &rule.display_label(),
                    1,
                ));
        }
        Action::WindowsOld => {
            platform::windows_storage()?;
            out.handoffs += 1;
            out.messages.push(t(
                "Opened Windows Storage settings to review the previous installation.",
            ));
        }
        Action::DockerCache => {
            catalog::prune_docker_cache(rule)?;
            out.system_actions += 1;
            out.messages
                .push(t("Docker completed its build cache cleanup."));
        }
        Action::Hibernate => {
            platform::set_hibernation(false)?;
            out.system_actions += 1;
            out.messages.push(t("Windows disabled hibernation."));
        }
        _ => return Err(changed()),
    }
    Ok(())
}

fn reviewed_units(row: &Finding) -> u64 {
    match row.review.as_ref() {
        Review::Files { entries, .. } => entries.len() as u64,
        Review::Bin { items, .. } => (items.len() as u64).max(1),
        _ => 1,
    }
}

// Include all three live eligibility checks in the key. A matching path alone
// must never let an old review authorize a different type of cleanup.
type LiveRules<'a> = HashMap<(&'a str, &'a Path, Action), &'a Rule>;

fn rule_key(rule: &Rule) -> (&str, &Path, Action) {
    (&rule.id, &rule.path, rule.action)
}

fn clean_location(
    row: &Finding,
    rules: &LiveRules<'_>,
    recycle_downloads: bool,
    cancel: &Arc<AtomicBool>,
    out: &mut Outcome,
    feedback: Option<CleanupFeedback<'_>>,
    include_readonly_caches: bool,
) {
    // A candidate must still be produced by the built-in catalogue. A
    // deserialised report, synthetic row or changed discovery target cannot authorise removal.
    if matches!(row.review.as_ref(), Review::Demo | Review::Bin { .. })
        || row.rule.action.inspect_only()
        || row.rule.action == Action::RecycleBin
    {
        out.skip_row(row, CHANGED);
        return;
    }
    let Some(&rule) = rules.get(&rule_key(&row.rule)) else {
        out.skip_row(row, CHANGED);
        out.messages
            .push(t("{} is no longer eligible. Run a fresh scan.").replacen(
                "{}",
                &row.rule.display_label(),
                1,
            ));
        return;
    };
    match row.review.as_ref() {
        Review::Files { .. } => clean_files(
            row,
            rule,
            recycle_downloads,
            cancel,
            out,
            feedback,
            include_readonly_caches,
        ),
        Review::System => {
            if let Err(e) = clean_managed(rule, out) {
                out.skip_row(row, MANAGED);
                out.messages
                    .push(format!("{}: {}", rule.display_label(), diagnostic(&e)));
            }
        }
        Review::Demo | Review::Bin { .. } => {}
    }
}

/// Process selected bin entries before any newly recycled files enter the bin.
/// Keep the original order within each partition, including in the demo.
pub(crate) fn cleanup_order(items: &[Finding]) -> impl Iterator<Item = &Finding> {
    items
        .iter()
        .filter(|row| row.rule.action == Action::RecycleBin)
        .chain(
            items
                .iter()
                .filter(|row| row.rule.action != Action::RecycleBin),
        )
}

/// Never authorise an operation from names, paths or totals alone. The
/// platform revalidates the selected identities against the signed-in user's
/// Shell inventory before deleting those entries.
fn reviewed_bin<'a>(row: &'a Finding, rules: &LiveRules<'_>) -> Option<&'a [platform::BinItem]> {
    let Review::Bin {
        live: true,
        listed: true,
        items,
    } = row.review.as_ref()
    else {
        return None;
    };
    let mut ids = HashSet::new();
    (row.rule.action == Action::RecycleBin
        && row.rule.id == "recycle-bin"
        && row.rule.path.as_os_str().is_empty()
        && rules.contains_key(&rule_key(&row.rule))
        && !items.is_empty()
        && items.len() as u64 == row.files
        && bin_bytes(items) == row.bytes
        && items
            .iter()
            .all(|item| !item.identity.is_empty() && ids.insert(item.identity.as_slice())))
    .then_some(items.as_slice())
}

pub fn clean_with_progress(
    items: &[Finding],
    recycle_downloads: bool,
    cancel: &Arc<AtomicBool>,
    progress: &Progress,
    include_readonly_caches: bool,
    confirm: fn(&str) -> bool,
    projects: &catalog::ScanScope,
) -> Outcome {
    if items.is_empty() {
        return Outcome::default();
    }
    let live = catalog::discover_scoped(cancel, false, projects);
    let rules: LiveRules = live.iter().map(|r| (rule_key(r), r)).collect();
    clean_selection(
        items,
        &rules,
        cancel,
        progress,
        |items, stop| catalog::with_user_access(|| platform::delete_bin_items(items, stop))?,
        |row, out| {
            if with_action_access(row.rule.action, || {
                clean_location(
                    row,
                    &rules,
                    recycle_downloads,
                    cancel,
                    out,
                    Some(CleanupFeedback { progress, confirm }),
                    include_readonly_caches,
                )
            })
            .is_err()
            {
                out.skip_row(row, GUARD);
                let notice =
                    t("Could not verify your Windows account. Reopen SpaceClarity and scan again.");
                if !out.messages.contains(&notice) {
                    out.messages.push(notice);
                }
            }
        },
    )
}

fn clean_selection(
    items: &[Finding],
    rules: &LiveRules<'_>,
    cancel: &AtomicBool,
    progress: &Progress,
    delete_selected: impl FnOnce(&[platform::BinItem], &AtomicBool) -> io::Result<platform::BinRemoval>,
    mut clean_other: impl FnMut(&Finding, &mut Outcome),
) -> Outcome {
    let mut out = Outcome::default();
    // Consume this capability on the first bin row, even if the call fails.
    // A duplicate row must never retry a potentially partial operation.
    let mut delete_selected = Some(delete_selected);
    progress.prepare(cleanup_order(items).map(|r| (r.rule.group.as_str(), reviewed_units(r))));
    let mut units_finished = 0;
    for (index, row) in cleanup_order(items).enumerate() {
        if stopped(cancel) {
            out.skip_cancelled(row);
            continue;
        }
        progress.start(&row.rule.group, &row.rule.display_label());
        if !progress.pace_cleanup(index + 1, items.len(), cancel) {
            out.skip_cancelled(row);
            continue;
        }
        let before = out.bytes;
        if row.rule.action == Action::RecycleBin {
            let result = match (delete_selected.take(), reviewed_bin(row, rules)) {
                _ if stopped(cancel) => Err(io::ErrorKind::Interrupted.into()),
                // The stop request stays live until Windows receives the batch.
                (Some(delete), Some(selected)) => delete(selected, cancel),
                _ => Err(io::ErrorKind::InvalidInput.into()),
            };
            // Stopped before the hand-over: Windows received nothing.
            if matches!(&result, Err(e) if e.kind() == io::ErrorKind::Interrupted) {
                out.skip_cancelled(row);
                continue;
            }
            // Never infer which items survived from an aggregate count.
            let before_skips = out.skipped;
            let mut unverified = false;
            match result {
                Ok(details)
                    if details.states.len() == row.bin_items().len()
                        && !details.states.is_empty() =>
                {
                    let mut removed = 0;
                    for (item, state) in row.bin_items().iter().zip(details.states) {
                        match state {
                            platform::BinStatus::Removed => removed += 1,
                            platform::BinStatus::Retained => {
                                out.skip(bin_display(item), RETAINED_BIN)
                            }
                            platform::BinStatus::Unverified => {
                                unverified = true;
                                out.skip(bin_display(item), UNKNOWN_BIN)
                            }
                        }
                    }
                    if removed != 0 {
                        out.removed = out.removed.saturating_add(removed);
                        out.bytes = out.bytes.saturating_add(details.bytes);
                    }
                }
                _ => {
                    unverified = true;
                    out.skip_row(row, UNKNOWN_BIN);
                }
            }
            let skipped = out.skipped - before_skips;
            out.messages.push(if unverified {
                format!("{} {}", t(UNKNOWN_BIN.0), t(CHECK_BIN))
            } else if skipped == 0 {
                t("Selected Recycle Bin items removed.")
            } else {
                t("Some Recycle Bin items could not be removed. Scan again.")
            });
        } else {
            clean_other(row, &mut out);
            // Bin totals span drives and are not a path-specific regrowth baseline.
            if out.bytes > before {
                out.recovered
                    .push(crate::Core::history::Recovery::new(row, out.bytes - before));
            }
        }
        units_finished += reviewed_units(row);
        if !stopped(cancel) {
            progress.finish_location(units_finished, out.bytes.saturating_sub(before));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::threads::with_threads;

    #[test]
    fn oversized_items_need_an_explicit_answer() {
        let error = platform::oversized_error();
        let path = Path::new("oversized.bin");
        assert!(!confirm_oversized(None, &error, path, 8192, false));
    }
    use std::sync::atomic::AtomicU64;

    #[test]
    fn failed_discovery_is_distinct_from_an_empty_scan() {
        let p = Progress::default();
        assert!(scan_setup(None, Some(&p), || unreachable!()).is_none());
        let failed = p.snapshot();
        assert!(!failed.ready);
        assert_eq!(
            failed.error,
            Some("Could not find the Windows cleanup locations. Scan again.")
        );
        assert!(scan_setup(Some(vec![]), Some(&p), || unreachable!()).is_some());
        let empty = p.snapshot();
        assert!(empty.ready);
        assert_eq!((empty.error, empty.total), (None, 0));
    }

    #[test]
    fn unverified_app_folder_blocks_interactive_file_inventory() {
        let p = Progress::default();
        let mut removable = bin_fixture().rule;
        removable.action = Action::Cache;
        let rules = vec![bin_fixture().rule, removable];
        let denied = || Err(io::ErrorKind::PermissionDenied.into());
        assert!(scan_setup(Some(rules.clone()), Some(&p), denied).is_none());
        let failed = p.snapshot();
        assert!(!failed.ready);
        assert_eq!(
            failed.error,
            Some("Could not verify the SpaceClarity folder. Scan again.")
        );
        let (retained, identity) = scan_setup(Some(rules), None, denied).unwrap();
        assert_eq!(retained.len(), 2);
        assert!(identity.is_none());
    }

    #[test]
    fn managed_only_scan_does_not_require_protected_directories() {
        let p = Progress::default();
        let managed = vec![bin_fixture().rule];
        assert!(scan_setup(Some(managed), Some(&p), || unreachable!()).is_some());
        let status = p.snapshot();
        assert!(status.ready);
        assert_eq!((status.error, status.total), (None, 1));
    }

    // The tests inject fake identities and deletion operations even on Windows.
    fn bin_item(id: u8, bytes: Option<u64>) -> platform::BinItem {
        platform::BinItem {
            name: "same-name".into(),
            original_folder: "same-folder".into(),
            bytes,
            folder: Some(bytes.is_none()),
            identity: vec![id],
        }
    }

    fn bin_fixture() -> Finding {
        let mut rule = crate::Core::demo::findings()
            .into_iter()
            .find(|f| f.rule.action == Action::RecycleBin)
            .unwrap()
            .rule;
        rule.id = "recycle-bin".into();
        Finding::from_bin_items(
            rule,
            vec![
                bin_item(1, Some(25)),
                bin_item(2, Some(25)),
                bin_item(3, None),
            ],
            true,
        )
    }

    #[test]
    fn each_way_a_scan_can_end_has_its_own_status() {
        use ScanStatus::*;
        // stopped, discovered, restricted, checked, unavailable
        assert_eq!(scan_status(false, true, false, 12, 0), Complete);
        // A genuine zero: every location checked, nothing found.
        assert_eq!(scan_status(false, true, false, 0, 0), Complete);
        assert_eq!(scan_status(false, true, true, 4, 0), Partial);
        assert_eq!(scan_status(false, true, false, 0, 3), Failed);
        assert_eq!(scan_status(false, false, false, 0, 0), Failed);
        assert_eq!(scan_status(false, true, false, 5, 1), Partial);
        assert_eq!(scan_status(true, true, false, 5, 0), Cancelled);
        assert_eq!(scan_status(true, false, true, 0, 2), Cancelled);
    }

    #[test]
    fn an_unlisted_bin_stays_visible_but_never_reviews_for_deletion() {
        let bin = bin_fixture();
        let rule = bin.rule.clone();
        let live = LiveRules::from([(rule_key(&rule), &rule)]);
        let items = bin.bin_items().to_vec();
        // A genuinely empty bin has no row.
        assert!(bin_row(rule.clone(), Ok((vec![], (0, 0))), false).is_none());
        let listed = bin_row(rule.clone(), Ok((items.clone(), (50, 3))), false).unwrap();
        assert!(listed.bin_listed());
        assert_eq!(reviewed_bin(&listed, &live), Some(&items[..]));
        // A failed listing, or one whose count changed, is not an empty bin.
        for listing in [
            Err(io::ErrorKind::Other.into()),
            Ok((items[..2].to_vec(), (50, 3))),
        ] {
            let row = bin_row(rule.clone(), listing, false).unwrap();
            assert!(!row.bin_listed());
            assert_eq!((row.bytes, row.files), (0, 0));
            assert_eq!(reviewed_bin(&row, &live), None);
            assert!(!row.with_bin_items(vec![]).bin_items().iter().any(|_| true));
            // Listing it again makes a normal, live row.
            let relisted = row.with_bin_items(items.clone());
            assert!(relisted.bin_listed());
            assert_eq!(reviewed_bin(&relisted, &live), Some(&items[..]));
        }
        // Stopping the scan leaves no row.
        assert!(bin_row(rule, Err(io::ErrorKind::Interrupted.into()), true).is_none());
        // Reports never keep the bin.
        let report =
            crate::Core::storage::Report::new(&[Finding::unlisted_bin(bin.rule.clone())], None);
        assert!(report.findings.is_empty());
    }

    #[test]
    fn bin_requires_a_matching_native_review_and_live_discovery() {
        let mut bin = bin_fixture();
        let rule = bin.rule.clone();
        let live = LiveRules::from([(rule_key(&rule), &rule)]);
        assert_eq!(reviewed_bin(&bin, &live), Some(bin.bin_items()));
        assert_eq!(reviewed_bin(&bin, &LiveRules::new()), None);
        bin.files += 1;
        assert_eq!(reviewed_bin(&bin, &live), None);
        bin.files -= 1;
        bin.bytes += 1;
        assert_eq!(reviewed_bin(&bin, &live), None);
        bin.bytes -= 1;
        let demo = Finding::demo(rule.clone(), 0, 0).with_bin_items(bin.bin_items().to_vec());
        assert_eq!(demo.bin_items(), bin.bin_items());
        assert_eq!(reviewed_bin(&demo, &live), None);
        let mut unidentified = bin_item(1, Some(25));
        unidentified.identity.clear();
        for invalid in [
            vec![],
            vec![unidentified],
            vec![bin_item(1, Some(25)), bin_item(1, Some(25))],
        ] {
            assert!(reviewed_bin(&bin.with_bin_items(invalid), &live).is_none());
        }
    }

    #[test]
    fn mixed_cleanup_passes_only_checked_identities_before_recycling_downloads() {
        let bin = bin_fixture();
        let live = LiveRules::from([(rule_key(&bin.rule), &bin.rule)]);
        let download = crate::Core::demo::findings()
            .into_iter()
            .find(|r| r.rule.action.is_download())
            .unwrap();
        let progress = Progress::default();
        let stop = AtomicBool::new(false);
        let selected = bin.with_bin_items(bin.bin_items()[1..].to_vec());
        assert_eq!((bin.bytes, bin.files), (50, 3));
        assert_eq!((selected.bytes, selected.files), (25, 2));
        let out = clean_selection(
            &[download.clone(), selected.clone()],
            &live,
            &stop,
            &progress,
            |items, _| {
                assert_eq!(items, &bin.bin_items()[1..]);
                assert_eq!(progress.snapshot().finished, 0);
                Ok(platform::BinRemoval {
                    bytes: 25,
                    states: vec![platform::BinStatus::Removed; 2],
                })
            },
            |row, out| {
                assert!(row.rule.action.is_download());
                assert_eq!(out.removed, 2);
                out.removed += row.files;
                out.recycled_files += row.files;
                out.recycled_bytes += row.bytes;
            },
        );
        assert_eq!((out.permanently_removed_files(), out.bytes), (2, 25));
        assert_eq!(
            (out.recycled_files, out.recycled_bytes),
            (download.files, download.bytes)
        );
        assert_eq!(out.skipped, 0);
        assert!(out.recovered.is_empty());
        let state = progress.snapshot();
        assert_eq!((state.finished, state.total, state.bytes), (3, 3, 25));
    }

    #[test]
    fn stale_and_partial_bin_removals_only_credit_verified_items_without_retrying() {
        let bin = bin_fixture();
        let live = LiveRules::from([(rule_key(&bin.rule), &bin.rule)]);
        let other = crate::Core::demo::findings()
            .into_iter()
            .find(|r| r.rule.action.is_download())
            .unwrap();
        use platform::BinStatus::{Removed, Retained, Unverified};
        let partial = |bytes| {
            Ok(platform::BinRemoval {
                bytes,
                states: vec![Retained, Removed, Unverified],
            })
        };
        for (result, bytes, count) in [
            (Err(io::ErrorKind::InvalidInput.into()), 0, 0),
            (Err(io::ErrorKind::Other.into()), 0, 0),
            (partial(25), 25, 1),
            (partial(0), 0, 1),
            (
                Ok(platform::BinRemoval {
                    bytes: 100,
                    states: vec![Removed; 4],
                }),
                0,
                0,
            ),
        ] {
            let out = clean_selection(
                &[bin.clone(), other.clone(), bin.clone()],
                &live,
                &AtomicBool::new(false),
                &Progress::default(),
                |_, _| result,
                |_, out| {
                    out.recycled_files += 1;
                    out.removed += 1;
                },
            );
            assert_eq!(
                out.messages[0],
                format!("{} {}", t(UNKNOWN_BIN.0), t(CHECK_BIN))
            );
            assert_eq!(
                (out.skipped, out.bytes, out.removed, out.recycled_files),
                (6 - count, bytes, count + 1, 1)
            );
            assert!(out.recovered.is_empty());
            assert_eq!(out.skips.len() as u64, out.skipped);
            if count == 1 {
                assert_eq!(out.skips[0].reason, RETAINED_BIN.0);
                assert_eq!(out.skips[1].reason, UNKNOWN_BIN.0);
            }
        }
    }

    #[test]
    fn cancelled_cleanups_never_delete_bin_items() {
        let bin = bin_fixture();
        let live = LiveRules::from([(rule_key(&bin.rule), &bin.rule)]);
        let out = clean_selection(
            std::slice::from_ref(&bin),
            &live,
            &AtomicBool::new(true),
            &Progress::default(),
            |_, _| panic!("the bin must be left alone"),
            |_, _| panic!(),
        );
        assert_eq!((out.skipped, out.removed, out.bytes), (3, 0, 0));
        assert_eq!(out.skips.len(), 3);
        assert!(out.skips.iter().all(|item| item.reason == CANCELLED.0
            && item.advice == RETRY
            && item.name == r"same-folder\same-name"));
    }

    #[test]
    fn found_names_in_the_cleanup_log_are_whole_and_never_translated() {
        // Interface text that English already shows differently.
        let key = "Scan my PC";
        let translated = t(key);
        assert_ne!(translated, key);
        let rule = |action, group: &str, label: &str| Rule {
            id: label.into(),
            running: false,
            label: label.into(),
            group: group.into(),
            detail: String::new(),
            action,
            path: PathBuf::from("games").join(label.replace('/', "-")),
            default_selected: false,
            min_age_days: 0,
            min_bytes: 0,
            reach: Default::default(),
        };
        let mut out = Outcome::default();
        for row in [
            rule(Action::Steam(70), "Steam games", "Fate/Stay Night"),
            rule(Action::Steam(71), "Steam games", key),
            rule(Action::Steam(72), "Steam games", "game\u{202e}txt.exe"),
            rule(Action::Cache, "Shader caches", key),
        ] {
            out.skip_cancelled(&Finding::demo(row, 1, 1));
        }
        let shown: Vec<_> = out
            .skips
            .iter()
            .map(|s| (s.title.as_str(), s.name.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("Fate/Stay Night", "Fate/Stay Night"),
                (key, key),
                ("game\u{fffd}txt.exe", "game\u{fffd}txt.exe"),
                (translated.as_str(), translated.as_str()),
            ]
        );
        // A path is headed by its own name, with the full path beside it.
        out.skip(format!(r"C:\Downloads\{key}"), CANCELLED);
        let last = out.skips.last().unwrap();
        assert_eq!(last.title, key);
        assert_eq!(last.name, format!(r"C:\Downloads\{key}"));
        // A message names the item exactly as it was found.
        let stale = Finding {
            rule: rule(Action::Steam(71), "Steam games", key),
            bytes: 1,
            files: 1,
            review: Arc::new(Review::System),
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let mut out = Outcome::default();
        clean_location(
            &stale,
            &HashMap::new(),
            false,
            &cancel,
            &mut out,
            None,
            false,
        );
        assert_eq!(
            out.messages,
            [t("{} is no longer eligible. Run a fresh scan.").replacen("{}", key, 1)]
        );
        assert_eq!(out.skips[0].title, key);
    }

    #[test]
    fn a_stop_during_the_bin_hand_over_reports_a_cancelled_cleanup() {
        let bin = bin_fixture();
        let live = LiveRules::from([(rule_key(&bin.rule), &bin.rule)]);
        let stop = AtomicBool::new(false);
        let out = clean_selection(
            std::slice::from_ref(&bin),
            &live,
            &stop,
            &Progress::default(),
            |_, flag| {
                // The cleanup's own stop request reaches the hand-over.
                assert!(std::ptr::eq(flag, &stop));
                stop.store(true, Ordering::Relaxed);
                Err(io::ErrorKind::Interrupted.into())
            },
            |_, _| panic!(),
        );
        assert_eq!((out.skipped, out.removed, out.bytes), (3, 0, 0));
        assert!(out.skips.iter().all(|item| item.reason == CANCELLED.0));
        assert!(out.messages.is_empty());
    }

    pub(super) struct Fixture(pub(super) PathBuf);
    impl Fixture {
        pub(super) fn new() -> Self {
            static ID: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "spaceclarity-engine-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::SeqCst)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn rule(&self) -> Rule {
            Rule {
                id: "fixture".into(),
                running: false,
                label: "Cache".into(),
                group: "Temporary".into(),
                detail: String::new(),
                action: Action::Tree,
                path: self.0.clone(),
                default_selected: true,
                min_age_days: 0,
                min_bytes: 0,
                reach: Default::default(),
            }
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn installation_and_data_are_excluded_at_root_nested_and_single_file() {
        let fixture = Fixture::new();
        let install = fixture.0.join("program");
        let data = fixture.0.join("spaceclarity");
        for (folder, file) in [(&install, "spaceclarity.exe"), (&data, "report.axn2")] {
            fs::create_dir_all(folder.join("sub")).unwrap();
            fs::write(folder.join("sub").join(file), b"protected").unwrap();
        }
        let other = fixture.0.join("other");
        fs::write(&other, b"ok").unwrap();
        let protected = ProtectedDirectories {
            installation: directory_identity(&install).unwrap(),
            data: directory_identity(&data).unwrap(),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let scan = |rule, exclusions: &ProtectedDirectories| {
            inventory_outside_protected_directories(
                rule,
                &stop,
                &mut HashSet::new(),
                None,
                false,
                exclusions,
            )
        };
        let row = scan(fixture.rule(), &protected).unwrap();
        assert_eq!((row.files, row.bytes), (1, 2));
        let Review::Files { dirs, .. } = row.review.as_ref() else {
            unreachable!()
        };
        assert!(dirs.is_empty());
        for (path, file) in [(install, "spaceclarity.exe"), (data, "report.axn2")] {
            let mut rule = fixture.rule();
            rule.path = path.clone();
            assert!(scan(rule.clone(), &protected).is_none());
            rule.path = path.join("sub");
            assert!(scan(rule.clone(), &protected).is_none());
            rule.action = Action::Installer;
            rule.path = path.join("sub").join(file);
            assert!(scan(rule, &protected).is_none());
        }

        // A change to either protected identity invalidates the live file review.
        let live = protected_directories().unwrap();
        for changed in [
            ProtectedDirectories {
                installation: protected.installation,
                data: live.data.clone(),
            },
            ProtectedDirectories {
                installation: live.installation,
                data: protected.data,
            },
        ] {
            let row = scan(fixture.rule(), &changed).unwrap();
            let mut out = Outcome::default();
            clean_files(&row, &fixture.rule(), false, &stop, &mut out, None, false);
            assert_eq!((out.skipped, out.removed), (row.files, 0));
            assert!(other.exists());
        }
    }

    #[cfg(windows)]
    #[test]
    fn writable_system_and_cloud_files_are_never_cleanup_candidates() {
        use windows_sys::Win32::Storage::FileSystem::*;
        let fixture = Fixture::new();
        let path = fixture.0.join("ordinary");
        fs::write(&path, b"cache").unwrap();
        let (_, mut stamp) = open(&path, Access::Inventory).unwrap();
        let mut rule = fixture.rule();
        rule.action = Action::Cache;
        assert!(eligible_file(&stamp, &rule, false));
        for flag in [
            FILE_ATTRIBUTE_SYSTEM,
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
        ] {
            stamp.attributes = flag;
            assert!(!eligible_file(&stamp, &rule, false));
            assert!(!eligible_file(&stamp, &rule, true));
        }
    }

    #[test]
    fn cleanup_leaves_empty_siblings_and_directories_emptied_by_others() {
        let fixture = Fixture::new();
        for dir in ["empty", "changed", "selected/inner"] {
            fs::create_dir_all(fixture.0.join(dir)).unwrap();
        }
        let other = fixture.0.join("changed/other");
        fs::write(&other, b"moved").unwrap();
        fs::write(fixture.0.join("selected/inner/old"), b"old").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let rule = fixture.rule();
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        fs::remove_file(other).unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (1, 1));
        assert!(fixture.0.join("empty").is_dir());
        assert!(fixture.0.join("changed").is_dir());
        assert!(!fixture.0.join("selected").exists());
    }

    #[test]
    fn rule_inventory_keeps_subfolders_recent_small_and_private_files() {
        let fixture = Fixture::new();
        let mut rule = fixture.rule();
        rule.group = catalog::CUSTOM.into();
        rule.label = "*.bak".into();
        rule.min_age_days = 7;
        rule.min_bytes = 2 << 20;
        rule.default_selected = false;
        fs::create_dir_all(rule.path.join("child")).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        for name in [
            "ok.bak",
            "small.bak",
            "child/old.bak",
            "Bookmarks.bak",
            "other.zip",
            "fresh.bak",
        ] {
            let f = fs::File::create(rule.path.join(name)).unwrap();
            f.set_len(if name == "small.bak" { 128 } else { 3 << 20 })
                .unwrap();
            if name != "fresh.bak" {
                let old = SystemTime::now() - Duration::from_secs(86400 * 9);
                let times = fs::FileTimes::new().set_modified(old);
                #[cfg(windows)]
                let times = {
                    use std::os::windows::fs::FileTimesExt;
                    times.set_created(old)
                };
                f.set_times(times).unwrap();
            }
        }
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        assert_eq!((row.files, row.bytes), (1, 3 << 20));
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        assert_eq!(out.removed, 1);
        assert!(!rule.path.join("ok.bak").exists());
        for name in [
            "small.bak",
            "child/old.bak",
            "Bookmarks.bak",
            "other.zip",
            "fresh.bak",
        ] {
            assert!(rule.path.join(name).exists());
        }
    }

    #[test]
    fn a_persons_own_files_stay_if_they_cannot_go_to_the_recycle_bin() {
        let fixture = Fixture::new();
        let mut rule = project(&fixture, "*.zip", "Downloads");
        rule.group = catalog::CUSTOM.into();
        rule.action = Action::OwnFiles;
        let stop = Arc::new(AtomicBool::new(false));
        aged(&rule.path.join("old.zip"), 9);
        aged(&rule.path.join("new.zip"), 1);
        aged(&rule.path.join("old.iso"), 9);
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        assert_eq!(row.files, 1);
        let Review::Files { entries, .. } = row.review.as_ref() else {
            unreachable!()
        };
        // Whatever is set in Settings, nothing deletes them for good.
        let pins = CleanupPins::new(&rule.path).unwrap();
        let location = remove::Location {
            rule: &rule,
            pins: &pins,
            cancel: &stop,
            include_readonly_caches: false,
        };
        assert_eq!(remove::files(&location, entries, None), [Err(GUARD)]);
        drop(pins);
        assert!(rule.path.join("old.zip").exists());
        if !cfg!(windows) {
            let mut out = Outcome::default();
            clean_files(&row, &rule, false, &stop, &mut out, None, false);
            assert_eq!((out.removed, out.skipped), (0, 1));
            assert!(rule.path.join("old.zip").exists());
        }
        let moved = recycling::download(&rule, &entries[0], &stop, || Ok(()), |_| false);
        assert_eq!(moved.unwrap(), Destination::Recycled);
        rule.path = fixture.0.join("Other");
        assert!(recycling::download(&rule, &entries[0], &stop, || Ok(()), |_| false).is_err());
    }

    /// A file that nobody has touched for this many days.
    fn aged(path: &Path, days: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(path).unwrap();
        file.set_len(50).unwrap();
        let old = SystemTime::now() - Duration::from_secs(days * 86400);
        let times = fs::FileTimes::new().set_modified(old);
        #[cfg(windows)]
        let times = {
            use std::os::windows::fs::FileTimesExt;
            times.set_created(old)
        };
        file.set_times(times).unwrap();
    }

    fn project(fixture: &Fixture, label: &str, path: &str) -> Rule {
        let mut rule = fixture.rule();
        rule.group = catalog::PROJECTS.into();
        rule.label = label.into();
        rule.min_age_days = 7;
        rule.default_selected = false;
        rule.path = fixture.0.join(path);
        rule
    }

    #[test]
    fn a_build_goes_as_a_whole_and_only_once_nothing_in_it_is_new() {
        let fixture = Fixture::new();
        let rule = project(&fixture, "Rust — Example", "debug");
        let stop = Arc::new(AtomicBool::new(false));
        let mark = rule.path.join(".fingerprint/ssl-0123456789abcdef/lib-ssl");
        let library = rule.path.join("build/ssl-0123456789abcdef/out/ssl.lib");
        let part = rule.path.join("deps/libssl-0123456789abcdef.rlib");
        let program = rule.path.join("example.exe");
        for file in [&library, &part, &mark, &program] {
            aged(file, 9);
        }
        let look = || inventory(rule.clone(), &stop, &mut HashSet::new(), None, true);
        // Built again yesterday, but only in part.
        let fresh = rule.path.join("deps/libapp-0123456789abcdef.rlib");
        aged(&fresh, 1);
        assert!(look().is_none());
        aged(&fresh, 8);
        let row = look().unwrap();
        assert_eq!((row.files, row.bytes), (4, 200));
        // Cargo would link a library that is gone if it kept its mark. When
        // the mark changed since the scan, nothing goes.
        aged(&mark, 8);
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, true);
        assert_eq!((out.removed, out.skipped), (0, 4));
        assert!(library.exists() && part.exists() && mark.exists());
        let row = look().unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, true);
        assert_eq!((out.removed, out.bytes, out.skipped), (4, 200, 0));
        // The finished program stays, and so does the folder.
        assert_eq!(fs::read_dir(&rule.path).unwrap().count(), 1);
        assert!(program.is_file());
    }

    #[test]
    fn installed_packages_are_offered_only_if_all_of_them_can_go() {
        let fixture = Fixture::new();
        let rule = project(&fixture, "Node.js — Site", "node_modules");
        let stop = Arc::new(AtomicBool::new(false));
        let files = [
            ".bin/demo.cmd",
            ".package-lock.json",
            "demo/index.js",
            "demo/package.json",
            "history/lib/.eslintrc",
            "history/package.json",
        ];
        for file in files {
            aged(&rule.path.join(file), 9);
        }
        let look = || inventory(rule.clone(), &stop, &mut HashSet::new(), None, true);
        // A second name for a file, as pnpm and Bun make them.
        let shared = rule.path.join("demo/shared.js");
        aged(&fixture.0.join("store.js"), 9);
        fs::hard_link(fixture.0.join("store.js"), &shared).unwrap();
        assert!(look().is_none());
        fs::remove_file(&shared).unwrap();
        let mut permissions = fs::metadata(rule.path.join("demo/index.js"))
            .unwrap()
            .permissions();
        let writable = permissions.clone();
        permissions.set_readonly(true);
        fs::set_permissions(rule.path.join("demo/index.js"), permissions).unwrap();
        assert!(look().is_none());
        fs::set_permissions(rule.path.join("demo/index.js"), writable).unwrap();
        let row = look().unwrap();
        assert_eq!(row.files, 6);
        let Review::Files { entries, .. } = row.review.as_ref() else {
            unreachable!()
        };
        let first: Vec<_> = entries[..3]
            .iter()
            .map(|e| e.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert!(first.iter().all(|n| matches!(*n, "package.json" | ".package-lock.json")));
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, true);
        assert_eq!((out.removed, out.skipped), (6, 0));
        assert_eq!(fs::read_dir(&rule.path).unwrap().count(), 0);
    }

    #[test]
    fn a_model_goes_with_its_list_and_what_others_need_stays() {
        let fixture = Fixture::new();
        let stop = Arc::new(AtomicBool::new(false));
        let store = fixture.0.join("models");
        // The catalogue has its paths as Windows writes them.
        let file = |name: &str| platform::native(&store.join(name));
        let weights = file("blobs/sha256-a");
        let list = file("manifests/registry.ollama.ai/library/phi/4");
        let shared = file("blobs/sha256-b");
        for file in [&weights, &list, &shared] {
            aged(file, 1);
        }
        let mut rule = project(&fixture, "Ollama — phi:4", "models");
        rule.group = catalog::MODELS.into();
        rule.min_age_days = 0;
        rule.reach.files = vec![weights.clone(), list.clone()];
        let look = || inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let row = look();
        assert_eq!(row.files, 2);
        // The weights are in use, or not what they were. The list stays too,
        // so Ollama still has the whole model.
        aged(&weights, 2);
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (0, 2));
        assert!(weights.exists() && list.exists());
        // Another model needs one of the files since the scan.
        let row = look();
        let mut live = rule.clone();
        live.reach.files.truncate(1);
        let mut out = Outcome::default();
        clean_files(&row, &live, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (1, 1));
        aged(&weights, 1);
        let mut out = Outcome::default();
        clean_files(&look(), &rule, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (2, 0));
        assert!(shared.exists() && !store.join("manifests/registry.ollama.ai").exists());
    }

    #[test]
    fn the_caches_of_a_python_project_go_and_its_folders_stay() {
        let fixture = Fixture::new();
        let rule = project(&fixture, "Python — Charts", "Charts");
        let stop = Arc::new(AtomicBool::new(false));
        for file in [
            "main.py",
            "pkg/__pycache__/chart.cpython-315.pyc",
            "old/__pycache__/gone.cpython-314.pyc",
            "pkg/data.pyc",
            "venv/Lib/__pycache__/site.cpython-315.pyc",
        ] {
            aged(&rule.path.join(file), 9);
        }
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        assert_eq!(row.files, 2);
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (2, 0));
        for kept in ["main.py", "pkg/data.pyc", "old", "venv/Lib/__pycache__"] {
            assert!(rule.path.join(kept).exists(), "{kept}");
        }
        assert!(!rule.path.join("old/__pycache__").exists());
    }

    #[test]
    fn reviewed_files_only_and_live_comparison() {
        let fixture = Fixture::new();
        let rule = fixture.rule();
        let stop = Arc::new(AtomicBool::new(false));
        let keep = fixture.0.join("changed");
        let approved = fixture.0.join("approved");
        fs::write(&keep, b"before").unwrap();
        fs::write(&approved, b"clear").unwrap();
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        assert_eq!(row.files, 2);
        fs::write(&keep, b"edited later").unwrap();
        let fresh = fixture.0.join("new");
        fs::write(&fresh, b"never reviewed").unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        assert!(keep.is_file() && fresh.is_file() && !approved.exists());
        assert_eq!((out.removed, out.bytes, out.skipped), (1, 5, 1));
        assert!(fixture.0.is_dir());
    }
    #[test]
    fn skip_links_runtime_and_recent_files() {
        let fixture = Fixture::new();
        let outside = Fixture::new();
        let source = outside.0.join("source");
        fs::write(&source, b"outside").unwrap();
        let root = &fixture.0;
        fs::hard_link(&source, root.join("other-name")).unwrap();
        fs::create_dir(root.join(".net")).unwrap();
        fs::write(root.join(".net").join("runtime"), b"leave alone").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside.0, root.join("link")).unwrap();
        fs::write(root.join("ok"), b"A").unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let mut rule = fixture.rule();
        let row = inventory(rule.clone(), &flag, &mut HashSet::new(), None, false).unwrap();
        assert_eq!((row.bytes, row.files), (1, 1));
        rule.min_age_days = 1;
        assert!(inventory(rule, &flag, &mut HashSet::new(), None, false).is_none());
        assert_eq!(fs::read(source).unwrap(), b"outside");
    }
    #[test]
    fn plan_allocation_excludes_hardlinks_and_never_substitutes_sparse_length() {
        let fixture = Fixture::new();
        let outside = Fixture::new();
        let shared = outside.0.join("hardlinked");
        fs::write(&shared, vec![1u8; 65536]).unwrap();
        fs::hard_link(&shared, fixture.0.join("alias")).unwrap();
        let path = fixture.0.join("measured");
        fs::write(&path, vec![7u8; 8192]).unwrap();
        #[cfg(unix)]
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(128 << 20)
            .unwrap();
        let row = inventory(
            fixture.rule(),
            &AtomicBool::new(false),
            &mut HashSet::new(),
            None,
            false,
        )
        .unwrap();
        assert_eq!(row.files, 1);
        let (handle, stamp) = open(&path, Access::Inventory).unwrap();
        assert_eq!(row.allocated_bytes(), fs_guard::allocation(&handle, &stamp));
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                row.allocated_bytes(),
                Some(fs::metadata(&path).unwrap().blocks() * 512)
            );
        }
        #[cfg(windows)]
        assert!(row.allocated_bytes().is_some_and(|size| size >= 8192));
    }

    #[test]
    fn new_identity_same_name_and_size_is_skipped() {
        let fixture = Fixture::new();
        let rule = fixture.rule();
        let file = fixture.0.join("replace");
        fs::write(&file, b"abc").unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &flag, &mut HashSet::new(), None, false).unwrap();
        fs::rename(&file, fixture.0.join("original")).unwrap();
        fs::write(&file, b"xyz").unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &flag, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert_eq!(out.skips.len(), 1);
        assert_eq!(out.skips[0].name, file.to_string_lossy());
        assert_eq!(out.skips[0].reason, CHANGED.0);
        assert_eq!(out.skips[0].advice, RECHECK);
        assert_eq!(fs::read(&file).unwrap(), b"xyz");
    }
    #[test]
    fn trees_never_remove_unreviewed_contents_or_runtime_directory() {
        let fixture = Fixture::new();
        let sub = fixture.0.join("sub");
        let runtime = fixture.0.join(".net");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(&runtime).unwrap();
        fs::write(sub.join("old"), b"visible").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let rule = fixture.rule();
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        fs::write(sub.join("appeared"), b"new").unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        assert!(sub.join("appeared").is_file() && runtime.is_dir() && !sub.join("old").exists());
        assert_eq!(out.removed, 1);
    }
    #[test]
    fn cancellation_leaves_reviewed_files_in_place() {
        let fixture = Fixture::new();
        let rule = fixture.rule();
        let path = fixture.0.join("reviewed");
        fs::write(&path, b"keep").unwrap();
        let flag = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &flag, &mut HashSet::new(), None, false).unwrap();
        flag.store(true, Ordering::Relaxed);
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &flag, &mut out, None, false);
        assert!(path.exists());
        assert_eq!((out.removed, out.skipped), (0, 1));
    }
    #[test]
    fn launcher_web_caches_remove_only_reviewed_contents_inside_the_selected_root() {
        let fixture = Fixture::new();
        let cancel = Arc::new(AtomicBool::new(false));
        for relative in ["Steam/htmlcache", "EpicGamesLauncher/Saved/webcache_4147"] {
            let root = fixture.0.join(relative);
            let reviewed = [
                "index",
                "data_0",
                "f_ABc123",
                "Cookies",
                "Default/Network/Cookies",
                "Default/Sessions/Session_123",
                "Default/Cache/Cache_Data/data_4",
                "unrecognized/nested/other.bin",
            ];
            for name in reviewed {
                let path = root.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, b"x").unwrap();
            }
            let neighbour = root.parent().unwrap().join("SavedGames/game.dat");
            fs::create_dir_all(neighbour.parent().unwrap()).unwrap();
            fs::write(&neighbour, b"save").unwrap();
            let mut rule = fixture.rule();
            rule.action = Action::LauncherProfile;
            rule.default_selected = false;
            rule.path = root.clone();
            let row = inventory(rule.clone(), &cancel, &mut HashSet::new(), None, false).unwrap();
            let count = reviewed.len() as u64;
            assert_eq!((row.files, row.bytes), (count, count));

            let arrivals = ["f_123456", "Default/Sessions/Session_456"];
            for name in arrivals {
                fs::write(root.join(name), b"new").unwrap();
            }
            let mut out = Outcome::default();
            clean_files(&row, &rule, true, &cancel, &mut out, None, false);
            assert_eq!(
                (out.removed, out.recycled_files, out.skipped),
                (count, 0, 0)
            );
            for name in reviewed {
                assert!(!root.join(name).exists(), "{name}");
            }
            assert!(!root.join("unrecognized").exists());
            for name in arrivals {
                assert_eq!(fs::read(root.join(name)).unwrap(), b"new");
            }
            assert_eq!(fs::read(neighbour).unwrap(), b"save");
        }
    }

    #[test]
    fn directory_stack_visits_siblings_and_removes_empty_children_first() {
        let fixture = Fixture::new();
        let mut rule = fixture.rule();
        rule.group = "Renamed category".into();
        rule.action = Action::Tree;
        for dir in ["one/deep/nested", "two/another", "three"] {
            let path = fixture.0.join(dir);
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("old"), b"123").unwrap();
        }
        let cancel = Arc::new(AtomicBool::new(false));
        assert_eq!(managed_size(&fixture.0, &cancel, None), Some((9, 3)));
        let row = inventory(rule.clone(), &cancel, &mut HashSet::new(), None, false).unwrap();
        assert_eq!((row.files, row.bytes), (3, 9));
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &cancel, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (3, 0));
        assert!(fixture.0.is_dir() && fs::read_dir(&fixture.0).unwrap().next().is_none());
    }

    fn backdate(path: &Path) {
        #[cfg(windows)]
        let handle = {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::*;
            fs::File::options()
                .access_mode(FILE_WRITE_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .unwrap()
        };
        #[cfg(not(windows))]
        let handle = fs::File::open(path).unwrap();
        handle
            .set_modified(SystemTime::now() - Duration::from_secs(91 * 86_400))
            .unwrap();
    }

    fn leftover_fixture(fixture: &Fixture) -> Rule {
        let path = fixture.0.join("AppData/Local/OldEditor");
        let child = path.join("history");
        fs::create_dir_all(&child).unwrap();
        let data = child.join("data");
        fs::File::create(&data).unwrap().set_len(50 << 20).unwrap();
        let settings = path.join("settings");
        fs::write(&settings, b"old").unwrap();
        for p in [&data, &settings, &child, &path] {
            backdate(p);
        }
        Rule {
            id: format!(
                "Leftover app folders/{}",
                path.to_string_lossy().to_lowercase()
            ),
            group: "Leftover app folders".into(),
            running: false,
            label: "OldEditor".into(),
            action: Action::Leftover,
            path,
            detail: String::new(),
            min_age_days: 90,
            min_bytes: 50 << 20,
            reach: Default::default(),
            default_selected: false,
        }
    }

    #[test]
    fn one_recent_file_among_many_rules_out_a_leftover_on_any_number_of_threads() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let rule = leftover_fixture(&fixture);
        let part = |i: usize| rule.path.join(format!("part {}", i % 11));
        for i in 0..300 {
            let folder = part(i).join(i.to_string());
            fs::create_dir_all(&folder).unwrap();
            let file = folder.join("data");
            fs::write(&file, b"old").unwrap();
            backdate(&file);
            backdate(&folder);
        }
        (0..11).for_each(|i| backdate(&part(i)));
        backdate(&rule.path);
        let stop = AtomicBool::new(false);
        let scan = |threads| {
            with_threads(threads, || {
                inventory(rule.clone(), &stop, &mut HashSet::new(), None, false)
            })
        };
        for threads in [1, 8] {
            assert_eq!(scan(threads).unwrap().files, 302);
        }
        fs::write(part(70).join("70/data"), b"new").unwrap();
        for threads in [1, 8] {
            assert!(scan(threads).is_none());
        }
    }

    /// The files below a folder, by their names inside it.
    fn listed(root: &Path) -> std::collections::BTreeSet<String> {
        let mut names = std::collections::BTreeSet::new();
        let mut folders = vec![root.to_owned()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_string_lossy();
                names.insert(name.replace('\\', "/"));
                if path.is_dir() {
                    folders.push(path);
                }
            }
        }
        names
    }

    /// 400 files in folders inside folders, reviewed.
    fn reviewed(stop: &AtomicBool) -> (Fixture, Finding) {
        let fixture = Fixture::new();
        for i in 0..400 {
            let folder = fixture.0.join(format!("{}/{}", i % 5, i % 40));
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(format!("file {i}")), vec![0; i]).unwrap();
        }
        let row = inventory(fixture.rule(), stop, &mut HashSet::new(), None, false).unwrap();
        assert_eq!(row.files, 400);
        (fixture, row)
    }

    fn no_questions(_: &str) -> bool {
        panic!("nothing here is recycled")
    }

    #[test]
    fn files_removed_on_several_threads_leave_the_same_folders_and_receipt() {
        let clean = |threads| {
            let stop = Arc::new(AtomicBool::new(false));
            let (fixture, row) = reviewed(&stop);
            // One file changes, and one arrives, after the review.
            fs::write(fixture.0.join("2/7/file 87"), b"changed").unwrap();
            fs::write(fixture.0.join("4/9/arrived"), b"new").unwrap();
            let progress = Progress::default();
            progress.prepare([("Temporary", 400)]);
            let ui = CleanupFeedback {
                progress: &progress,
                confirm: no_questions,
            };
            let mut out = Outcome::default();
            with_threads(threads, || {
                let rule = fixture.rule();
                clean_files(&row, &rule, false, &stop, &mut out, Some(ui), false);
            });
            assert_eq!(progress.snapshot().finished, 400);
            let skips: Vec<_> = out.skips.iter().map(|skip| skip.title.clone()).collect();
            (out.removed, out.bytes, skips, listed(&fixture.0))
        };
        let one = clean(1);
        assert_eq!((one.0, one.1), (399, (0..400).sum::<u64>() - 87));
        assert_eq!(one.2, ["file 87"]);
        assert_eq!(
            one.3.iter().map(String::as_str).collect::<Vec<_>>(),
            ["2", "2/7", "2/7/file 87", "4", "4/9", "4/9/arrived"]
        );
        for threads in [2, 9] {
            assert_eq!(clean(threads), one);
        }
    }

    #[test]
    fn a_stop_during_removal_accounts_for_every_file() {
        for threads in [1, 6] {
            let stop = Arc::new(AtomicBool::new(false));
            let (fixture, row) = reviewed(&stop);
            let progress = Progress::default();
            progress.prepare([("Temporary", 400)]);
            let ui = CleanupFeedback {
                progress: &progress,
                confirm: no_questions,
            };
            let mut out = Outcome::default();
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    while progress.snapshot().finished < 40 {
                        std::thread::yield_now();
                    }
                    stop.store(true, Ordering::Relaxed);
                });
                with_threads(threads, || {
                    let rule = fixture.rule();
                    clean_files(&row, &rule, false, &stop, &mut out, Some(ui), false);
                });
            });
            // The stop may come too late on a fast drive. Either way, each
            // file is gone and counted, or still here and listed.
            assert_eq!(out.removed + out.skipped, 400);
            let left = listed(&fixture.0);
            let files = left.iter().filter(|name| name.contains("file")).count();
            assert_eq!(files as u64, out.skipped);
            assert_eq!(out.skips.len() as u64, out.skipped);
            assert!(out.skips.iter().all(|skip| skip.reason == CANCELLED.0));
        }
    }

    #[test]
    fn leftover_rejects_partial_old_tree_and_never_enables_readonly_override() {
        let fixture = Fixture::new();
        let rule = leftover_fixture(&fixture);
        let stop = Arc::new(AtomicBool::new(false));
        let scan = || inventory(rule.clone(), &stop, &mut HashSet::new(), None, true);
        if platform::inconclusive_without_standard_session() {
            assert!(scan().is_none());
            return;
        }
        assert_eq!(scan().unwrap().files, 2);
        let file = rule.path.join("settings");
        fs::write(&file, b"recent").unwrap();
        assert!(scan().is_none());
        backdate(&file);
        let permissions = file.metadata().unwrap().permissions();
        let mut protected = permissions.clone();
        protected.set_readonly(true);
        fs::set_permissions(&file, protected).unwrap();
        let progress = Progress::default();
        assert!(
            inventory(
                rule.clone(),
                &stop,
                &mut HashSet::new(),
                Some(&progress),
                true
            )
            .is_none()
        );
        assert!(progress.snapshot().readonly_leftovers);
        fs::set_permissions(&file, permissions).unwrap();
        fs::hard_link(&file, fixture.0.join("alias")).unwrap();
        assert!(scan().is_none());
    }

    #[test]
    fn unverified_folder_uses_a_live_review_and_cannot_be_removed_if_it_becomes_installed() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let mut rule = leftover_fixture(&fixture);
        rule.group = "Unverified app folders".into();
        rule.id = format!(
            "{}/{}",
            rule.group,
            rule.path.to_string_lossy().to_lowercase()
        );
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let mut out = Outcome::default();
        // Fresh discovery excludes a folder once it matches an installed application.
        clean_location(&row, &LiveRules::new(), false, &stop, &mut out, None, false);
        assert_eq!(out.removed, 0);
        assert!(rule.path.exists());
        let rules = LiveRules::from([(rule_key(&rule), &rule)]);
        let mut out = Outcome::default();
        clean_location(&row, &rules, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (2, 0));
        assert!(!rule.path.exists());
    }

    #[test]
    fn windows_target_access_does_not_require_forging_or_requesting_elevation() {
        for action in [Action::SystemTree, Action::File] {
            assert_eq!(with_action_access(action, || 1).unwrap(), 1);
        }
    }

    #[test]
    fn leftover_requires_live_complete_match_and_prunes_only_its_own_empty_root() {
        let fixture = Fixture::new();
        let rule = leftover_fixture(&fixture);
        let stop = Arc::new(AtomicBool::new(false));
        let scan = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false);
        if platform::inconclusive_without_standard_session() {
            assert!(scan.is_none());
            return;
        }
        let row = scan.unwrap();
        assert_eq!((row.files, row.bytes), (2, (50 << 20) + 3));
        let mut partial = rule.clone();
        partial.action = Action::InspectOnly;
        assert!(inventory(partial.clone(), &stop, &mut HashSet::new(), None, false).is_none());
        let mut selected = rule.clone();
        selected.default_selected = true;
        for live in [
            LiveRules::new(),
            LiveRules::from([(rule_key(&partial), &partial)]),
            LiveRules::from([(rule_key(&selected), &selected)]),
        ] {
            let mut out = Outcome::default();
            clean_location(&row, &live, false, &stop, &mut out, None, false);
            assert_eq!((out.skipped, out.removed), (2, 0));
            assert!(rule.path.join("history/data").is_file());
            assert!(rule.path.join("settings").is_file());
        }

        let live = LiveRules::from([(rule_key(&rule), &rule)]);
        let mut out = Outcome::default();
        clean_location(&row, &live, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.bytes, out.skipped), (2, row.bytes, 0));
        assert!(!rule.path.exists());
        assert!(rule.path.parent().unwrap().is_dir());
    }

    #[test]
    fn leftover_after_discovery_keeps_changed_and_unreviewed_files() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let rule = leftover_fixture(&fixture);
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let live = LiveRules::from([(rule_key(&rule), &rule)]);
        // Simulate changes after final discovery, while another row is running.
        let edited = rule.path.join("settings");
        let added = rule.path.join("history/new");
        fs::write(&edited, b"edited after review").unwrap();
        fs::write(&added, b"another file").unwrap();
        let mut out = Outcome::default();
        clean_location(&row, &live, false, &stop, &mut out, None, true);
        assert_eq!((out.removed, out.bytes, out.skipped), (1, 50 << 20, 1));
        assert!(!rule.path.join("history/data").exists());
        assert_eq!(fs::read(edited).unwrap(), b"edited after review");
        assert_eq!(fs::read(added).unwrap(), b"another file");
    }

    #[test]
    fn recycle_leftover_hands_off_one_intact_directory_including_empty_children() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let rule = leftover_fixture(&fixture);
        let empty = rule.path.join("empty");
        fs::create_dir(&empty).unwrap();
        backdate(&empty);
        backdate(&rule.path);
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let destination = fixture.0.join("simulated-bin");
        let result = recycling::folder(
            &row,
            &stop,
            |path, handle, verify| {
                assert_eq!(path, rule.path);
                assert!(handle.metadata()?.is_dir());
                assert!(verify());
                fs::rename(path, &destination)
            },
            |_| panic!("no confirmation on successful recycle"),
        );
        assert_eq!(result.unwrap(), Destination::Recycled);
        assert!(!rule.path.exists());
        assert!(destination.join("empty").is_dir());
        assert!(destination.join("history/data").is_file());
        assert_eq!(fs::read(destination.join("settings")).unwrap(), b"old");
    }

    #[test]
    fn leftover_rechecks_children_at_handoff_and_after_oversize_consent() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        for during_prompt in [false, true] {
            let fixture = Fixture::new();
            let rule = leftover_fixture(&fixture);
            let stop = Arc::new(AtomicBool::new(false));
            let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
            let arrival = rule.path.join("history/new");
            let add = || {
                fs::write(&arrival, b"arrived after review").unwrap();
                backdate(&arrival);
            };
            let result = recycling::folder(
                &row,
                &stop,
                |_, _, verify| {
                    assert!(verify());
                    if during_prompt {
                        return Err(platform::oversized_error());
                    }
                    add();
                    assert!(!verify());
                    Err(changed())
                },
                |_| {
                    assert!(during_prompt);
                    add();
                    true
                },
            );
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert!(arrival.is_file() && rule.path.join("history/data").is_file());
            assert_eq!(fs::read(rule.path.join("settings")).unwrap(), b"old");
            // A freshly discovered path alone cannot authorise a stale review.
            assert!(recycling::folder(&row, &stop, |_, _, _| panic!(), |_| panic!()).is_err());
        }
    }

    #[test]
    fn folder_shell_callback_observes_worker_cancellation() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let rule = leftover_fixture(&fixture);
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let result = recycling::folder(
            &row,
            &stop,
            |_, _, verify| {
                assert!(verify());
                stop.store(true, Ordering::Release);
                assert!(!verify());
                Err(platform::oversized_error())
            },
            |_| panic!("a cancellation must suppress the prompt"),
        );
        assert!(result.is_err());
        assert!(rule.path.join("history/data").is_file());
    }

    #[test]
    fn oversized_folder_requires_fresh_consent_and_matching_contents() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let rule = leftover_fixture(&fixture);
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        for accept in [false, true] {
            let result = recycling::folder(
                &row,
                &stop,
                |_, _, verify| {
                    assert!(verify());
                    Err(platform::oversized_error())
                },
                |_| accept,
            );
            if accept {
                assert_eq!(result.unwrap(), Destination::ConfirmedPermanent);
            } else {
                assert!(platform::recycle_too_large(&result.unwrap_err()));
            }
            // Even consent never passes a recursive delete request to the Shell.
            assert!(rule.path.join("history/data").is_file());
            assert_eq!(fs::read(rule.path.join("settings")).unwrap(), b"old");
        }
    }

    #[test]
    fn oversized_download_is_permanent_only_after_consent_and_fresh_verification() {
        let fixture = Fixture::new();
        let stop = Arc::new(AtomicBool::new(false));
        let mut rule = fixture.rule();
        rule.action = Action::Installer;
        rule.path = fixture.0.join("old.exe");
        rule.default_selected = false;
        fs::write(&rule.path, b"old").unwrap();
        let scan = || Entry {
            path: rule.path.clone(),
            stamp: open(&rule.path, Access::Inventory).unwrap().1,
        };
        let entry = scan();
        let too_big = || Err(platform::oversized_error());
        assert!(
            recycling::download(
                &rule,
                &entry,
                &stop,
                || Err(io::ErrorKind::PermissionDenied.into()),
                |_| panic!()
            )
            .is_err()
        );
        assert!(recycling::download(&rule, &entry, &stop, too_big, |_| false).is_err());
        assert!(
            recycling::download(&rule, &entry, &stop, too_big, |_| {
                stop.store(true, Ordering::Release);
                true
            })
            .is_err()
        );
        assert_eq!(fs::read(&rule.path).unwrap(), b"old");
        stop.store(false, Ordering::Release);
        assert!(
            recycling::download(&rule, &entry, &stop, too_big, |_| {
                fs::write(&rule.path, b"changed during prompt").unwrap();
                true
            })
            .is_err()
        );
        assert_eq!(fs::read(&rule.path).unwrap(), b"changed during prompt");
        assert_eq!(
            recycling::download(&rule, &scan(), &stop, too_big, |_| true).unwrap(),
            Destination::ConfirmedPermanent
        );
        assert!(!rule.path.exists());
    }

    #[cfg(not(windows))]
    #[test]
    fn failed_leftover_recycling_never_falls_back_to_permanent_deletion() {
        // The unsupported Shell backend rejects the single folder handoff.
        let fixture = Fixture::new();
        let rule = leftover_fixture(&fixture);
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let live = LiveRules::from([(rule_key(&rule), &rule)]);
        let mut out = Outcome::default();
        clean_location(&row, &live, true, &stop, &mut out, None, false);
        assert_eq!(
            (out.skipped, out.removed, out.bytes, out.recycled_bytes),
            (2, 0, 0, 0)
        );
        assert!(rule.path.join("history/data").is_file());
        assert!(rule.path.join("settings").is_file());
    }

    fn windows_rule(fixture: &Fixture, target: WindowsTarget) -> Rule {
        let (label, relative, detail, age, action) = target.spec();
        let path = fixture.0.join(relative);
        fs::create_dir_all(if action.directory() {
            &path
        } else {
            path.parent().unwrap()
        })
        .unwrap();
        Rule {
            id: format!(
                "Windows leftovers/{}",
                path.to_string_lossy().to_lowercase()
            ),
            group: "Windows leftovers".into(),
            running: false,
            path,
            label: label.into(),
            action,
            detail: detail.into(),
            default_selected: false,
            min_age_days: age,
            min_bytes: 0,
            reach: Default::default(),
        }
    }

    #[test]
    fn cleanup_only_opens_descendants_below_the_pinned_location() {
        let fixture = Fixture::new();
        let root = fixture.0.join("cache");
        let sub = root.join("one/two");
        fs::create_dir_all(&sub).unwrap();
        let mut pins = CleanupPins::new(&fixture.0).unwrap();
        assert!(pins.include_root(&sub).is_err());
        pins.include_root(&root).unwrap();
        assert!(pins.below(&root).unwrap().is_empty());
        assert_eq!(pins.below(&sub).unwrap().len(), 2);
        assert!(pins.below(&fixture.0).is_err());
        assert!(pins.below(&root.join("one/../two")).is_err());
        assert!(pins.release_root(&sub).is_err());
        pins.release_root(&root).unwrap();
        assert_eq!(pins.below(&sub).unwrap().len(), 3);
    }

    #[cfg(windows)]
    #[test]
    fn cleanup_pins_allow_ordinary_file_saves_but_block_directory_replacement() {
        let fixture = Fixture::new();
        let profile = fixture.0.join("profile");
        let root = profile.join("Temp");
        let sub = root.join("nested");
        fs::create_dir_all(&sub).unwrap();
        let mut pins = CleanupPins::new(&profile).unwrap();
        pins.include_root(&root).unwrap();
        let nested = pins.below(&sub).unwrap();
        for folder in [&profile, &root, &sub] {
            let saved = folder.join("saved");
            let staged = folder.join("saved.tmp");
            fs::write(&saved, b"original").unwrap();
            fs::write(&staged, b"updated").unwrap();
            fs::rename(staged, &saved).unwrap();
            assert_eq!(fs::read(saved).unwrap(), b"updated");
            assert!(fs::rename(folder, folder.with_extension("moved")).is_err());
        }
        drop((nested, pins));
        fs::rename(&profile, fixture.0.join("moved")).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn temp_cleanup_requires_both_creation_and_modification_to_be_old() {
        use std::os::windows::fs::FileTimesExt;
        let stop = Arc::new(AtomicBool::new(false));
        for system in [false, true] {
            let fixture = Fixture::new();
            let rule = if system {
                windows_rule(&fixture, WindowsTarget::Temp)
            } else {
                let mut user = fixture.rule();
                user.min_age_days = 1;
                user
            };
            let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
            let now = SystemTime::now();
            for (name, created, modified) in [
                ("new-extraction", now, old),
                ("new-write", old, now),
                ("old", old, old),
            ] {
                let file = fs::File::create(rule.path.join(name)).unwrap();
                file.set_len(8).unwrap();
                file.set_times(
                    fs::FileTimes::new()
                        .set_created(created)
                        .set_modified(modified),
                )
                .unwrap();
            }
            let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
            assert_eq!((row.files, row.bytes), (1, 8));
            // Even if it was old at review time, a fresh creation timestamp
            // on the same path must prevent removal.
            let path = rule.path.join("old");
            let mut stamp = open(&path, Access::Inventory).unwrap().1;
            stamp.created = None;
            assert!(!eligible_file(&stamp, &rule, false));
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_times(fs::FileTimes::new().set_created(now))
                .unwrap();
            let mut out = Outcome::default();
            clean_files(&row, &rule, false, &stop, &mut out, None, false);
            assert_eq!((out.removed, out.skipped), (0, 1));
            for name in ["new-extraction", "new-write", "old"] {
                assert_eq!(fs::metadata(rule.path.join(name)).unwrap().len(), 8);
            }
        }
    }

    #[test]
    fn windows_cleanup_keeps_directories_recent_files_and_new_arrivals() {
        let stop = Arc::new(AtomicBool::new(false));
        for target in WindowsTarget::ALL {
            let fixture = Fixture::new();
            let rule = windows_rule(&fixture, target);
            let mut keep = vec![fixture.0.join("not-in-review")];
            let candidate = if target == WindowsTarget::MemoryDump {
                rule.path.clone()
            } else {
                let nested = rule.path.join("nested");
                fs::create_dir(&nested).unwrap();
                if rule.min_age_days != 0 {
                    keep.push(nested.join("recent"));
                }
                nested.join("diagnostic.txt")
            };
            for path in &keep {
                fs::write(path, b"keep").unwrap();
            }
            fs::write(&candidate, b"only this").unwrap();
            assert_eq!(
                rule.min_age_days,
                u64::from(matches!(
                    target,
                    WindowsTarget::Temp | WindowsTarget::Updates | WindowsTarget::Delivery
                ))
            );
            if rule.min_age_days > 0 {
                let old = SystemTime::now() - Duration::from_secs((rule.min_age_days + 1) * 86_400);
                let times = fs::FileTimes::new().set_modified(old);
                #[cfg(windows)]
                let times = {
                    use std::os::windows::fs::FileTimesExt;
                    times.set_created(old)
                };
                fs::File::options()
                    .write(true)
                    .open(&candidate)
                    .unwrap()
                    .set_times(times)
                    .unwrap();
            }
            let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, true).unwrap();
            assert_eq!((row.files, row.bytes), (1, 9), "{target:?}");
            if rule.action.directory() {
                let new = rule.path.join("arrived.dmp");
                fs::write(&new, b"keep").unwrap();
                keep.push(new);
            }
            let live = LiveRules::from([(rule_key(&rule), &rule)]);
            let mut out = Outcome::default();
            clean_location(&row, &live, true, &stop, &mut out, None, true);
            // A real Windows test host might need a restart. Its live update
            // status must never be changed just to exercise this fixture.
            if cfg!(windows)
                && matches!(target, WindowsTarget::Updates | WindowsTarget::Delivery)
                && out.skipped == 1
                && out.skips[0].advice
                    == "Finish Windows updates and restart if prompted, then scan again."
            {
                assert!(candidate.exists());
            } else {
                assert_eq!(
                    (out.removed, out.bytes, out.recycled_files, out.skipped),
                    (1, 9, 0, 0),
                    "{target:?}"
                );
                assert!(!candidate.exists());
            }
            assert!(candidate.parent().unwrap().is_dir());
            for path in keep {
                assert_eq!(fs::read(path).unwrap(), b"keep");
            }
        }
    }

    #[test]
    fn windows_review_rejects_modified_entries_and_respects_cancellation() {
        let fixture = Fixture::new();
        let rule = windows_rule(&fixture, WindowsTarget::Queued);
        let file = rule.path.join("report.wer");
        fs::write(&file, b"old").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let live = LiveRules::from([(rule_key(&rule), &rule)]);
        let mut out = Outcome::default();
        clean_location(
            &row,
            &live,
            false,
            &Arc::new(AtomicBool::new(true)),
            &mut out,
            None,
            false,
        );
        assert_eq!(out.skips[0].reason, CANCELLED.0);
        assert_eq!(fs::read(&file).unwrap(), b"old");
        fs::write(&file, b"updated report").unwrap();
        let mut out = Outcome::default();
        clean_location(&row, &live, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert_eq!(out.skips[0].reason, CHANGED.0);
        assert_eq!(fs::read(&file).unwrap(), b"updated report");
    }

    #[test]
    fn windows_update_check_fails_closed_with_separate_explanations() {
        assert_eq!(update_blocked(Ok(false)), None);
        let busy = update_blocked(Ok(true)).unwrap();
        let unknown = update_blocked(Err(io::Error::other("unavailable"))).unwrap();
        assert_ne!(busy.0, unknown.0);
        assert!(busy.1.contains("scan again") && unknown.1.contains("scan again"));
    }

    #[cfg(windows)]
    #[test]
    fn windows_cleanup_leaves_open_readers_and_readonly_dumps_alone() {
        let fixture = Fixture::new();
        let rule = windows_rule(&fixture, WindowsTarget::MemoryDump);
        let stop = Arc::new(AtomicBool::new(false));
        fs::write(&rule.path, b"diagnostic").unwrap();
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, true).unwrap();
        let reader = fs::File::open(&rule.path).unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, true);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert_eq!(out.skips[0].reason, "The file is in use.");
        drop(reader);
        let original = fs::metadata(&rule.path).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&rule.path, readonly).unwrap();
        assert!(inventory(rule.clone(), &stop, &mut HashSet::new(), None, true).is_none());
        fs::set_permissions(&rule.path, original).unwrap();
    }

    #[test]
    fn inspection_only_or_retagged_windows_findings_cannot_authorise_cleanup() {
        let fixture = Fixture::new();
        let file = fixture.0.join("preferences");
        fs::write(&file, b"keep").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let mut row = inventory(fixture.rule(), &stop, &mut HashSet::new(), None, false).unwrap();
        for action in [
            Action::Leftover,
            Action::InspectOnly,
            Action::SystemTree,
            Action::File,
        ] {
            row.rule.action = action;
            let rule = row.rule.clone();
            assert!(inventory(rule.clone(), &stop, &mut HashSet::new(), None, true).is_none());
            let rules = LiveRules::from([(rule_key(&rule), &rule)]);
            for recycle in [true, false] {
                let mut out = Outcome::default();
                clean_location(&row, &rules, recycle, &stop, &mut out, None, true);
                assert_eq!((out.removed, out.recycled_files, out.skipped), (0, 0, 1));
                let Review::Files { entries, .. } = row.review.as_ref() else {
                    unreachable!()
                };
                assert!(inspect_live(&rule, &entries[0], recycle, true).is_err());
                assert_eq!(fs::read(&file).unwrap(), b"keep");
            }
        }
    }

    #[test]
    fn rediscovery_index_requires_id_path_and_typed_action() {
        let fixture = Fixture::new();
        let rule = fixture.rule();
        let live = LiveRules::from([(rule_key(&rule), &rule)]);
        let mut changed = rule.clone();
        assert!(live.contains_key(&rule_key(&changed)));
        changed.action = Action::Leftover;
        assert!(!live.contains_key(&rule_key(&changed)));
        changed = rule.clone();
        changed.path.push("new");
        assert!(!live.contains_key(&rule_key(&changed)));
        changed = rule.clone();
        changed.id.push('x');
        assert!(!live.contains_key(&rule_key(&changed)));
    }

    #[test]
    fn read_only_items_are_excluded_and_protected_if_changed_after_review() {
        let fixture = Fixture::new();
        let rule = fixture.rule();
        let path = fixture.0.join("protected");
        fs::write(&path, b"keep").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let original = fs::metadata(&path).unwrap().permissions();
        let mut protected = original.clone();
        protected.set_readonly(true);
        fs::set_permissions(&path, protected).unwrap();
        assert!(inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).is_none());
        assert!(open(&path, Access::Recycle).is_err());
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert_eq!(fs::read(&path).unwrap(), b"keep");
        assert!(fs::metadata(&path).unwrap().permissions().readonly());
        fs::set_permissions(path, original).unwrap();
    }

    #[test]
    fn readonly_override_requires_a_typed_regenerable_cache_and_two_opt_ins() {
        let fixture = Fixture::new();
        let path = fixture.0.join("f_deadbe");
        fs::write(&path, b"cache").unwrap();
        let original = fs::metadata(&path).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&path, readonly).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let mut rule = fixture.rule();
        rule.group = "Applications".into();
        let scan = |rule: &Rule, enabled| {
            inventory(rule.clone(), &stop, &mut HashSet::new(), None, enabled)
        };
        for action in [
            Action::Tree,
            Action::SystemTree,
            Action::Leftover,
            Action::File,
            Action::Installer,
            Action::LargeDownload,
            Action::InspectOnly,
        ] {
            rule.action = action;
            rule.path = if action.directory() {
                fixture.0.clone()
            } else {
                path.clone()
            };
            assert!(scan(&rule, true).is_none(), "{action:?}");
        }
        rule.path = fixture.0.clone();
        rule.action = Action::Cache;
        assert!(scan(&rule, false).is_none());
        let finding = scan(&rule, true).unwrap();
        assert_eq!((finding.readonly_files(), finding.files), (1, 1));
        let mut out = Outcome::default();
        clean_files(&finding, &rule, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert!(fs::metadata(&path).unwrap().permissions().readonly());
        #[cfg(not(windows))]
        {
            // Unsupported platforms must not emulate the override by
            // changing permissions or deleting by pathname.
            let mut unsupported = Outcome::default();
            clean_files(&finding, &rule, false, &stop, &mut unsupported, None, true);
            assert_eq!((unsupported.removed, unsupported.skipped), (0, 1));
            assert!(fs::metadata(&path).unwrap().permissions().readonly());
        }
        // A changed read-only bit cannot be approved by enabling the setting.
        let reviewed = scan(&rule, true).unwrap();
        fs::set_permissions(&path, original).unwrap();
        let mut out = Outcome::default();
        clean_files(&reviewed, &rule, false, &stop, &mut out, None, true);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert_eq!(fs::read(&path).unwrap(), b"cache");
    }

    #[test]
    fn enabling_the_override_does_not_expand_an_earlier_review() {
        let fixture = Fixture::new();
        let mut rule = fixture.rule();
        rule.action = Action::Cache;
        let path = fixture.0.join("mutable");
        fs::write(&path, b"cache").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        assert_eq!(row.readonly_files(), 0);
        let original = fs::metadata(&path).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&path, readonly).unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, true);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert_eq!(fs::read(&path).unwrap(), b"cache");
        fs::set_permissions(path, original).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_opted_in_readonly_cache_deletes_only_the_reviewed_regular_file() {
        let fixture = Fixture::new();
        let mut rule = fixture.rule();
        rule.action = Action::Cache;
        let file = fixture.0.join("readonly-cache");
        fs::write(&file, b"cache").unwrap();
        let original = fs::metadata(&file).unwrap().permissions();
        let mut readonly = original.clone();
        readonly.set_readonly(true);
        fs::set_permissions(&file, readonly.clone()).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, true).unwrap();
        assert_eq!((row.readonly_files(), row.bytes), (1, 5));
        assert!(open(&file, Access::Delete).is_err());
        assert!(open(&file, Access::Recycle).is_err());
        let late = fixture.0.join("unreviewed");
        fs::write(&late, b"late").unwrap();
        fs::set_permissions(&late, readonly).unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, true, &stop, &mut out, None, true);
        assert!(fs::metadata(&late).unwrap().permissions().readonly());
        fs::set_permissions(late, original.clone()).unwrap();
        if file.exists() {
            // Preserve a clean test directory even if the runner's filesystem
            // does not support the extended disposition information class.
            assert!(fs::metadata(&file).unwrap().permissions().readonly());
            fs::set_permissions(&file, original).unwrap();
        }
        assert_eq!(
            (out.removed, out.skipped, out.recycled_files, out.bytes),
            (1, 0, 0, 5)
        );
        assert!(!file.exists());
        assert!(fixture.0.is_dir());
    }

    #[cfg(windows)]
    #[test]
    fn windows_read_scan_accepts_a_directory_writer_but_cleanup_checks_the_target() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        let fixture = Fixture::new();
        let dir = fixture.0.join("cache");
        fs::create_dir(&dir).unwrap();
        let file = dir.join("regular");
        fs::write(&file, b"cache").unwrap();
        let _writer = fs::OpenOptions::new()
            .access_mode(FILE_ADD_FILE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&dir)
            .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let mut rule = fixture.rule();
        rule.path = dir.clone();
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        assert_eq!(row.files, 1);
        assert_eq!(managed_size(&dir, &stop, None), Some((5, 1)));
        assert!(pin_directories(&dir).is_err());
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert_eq!(fs::read(&file).unwrap(), b"cache");
    }

    #[cfg(windows)]
    #[test]
    fn junction_in_ancestor_chain_is_rejected() {
        let fixture = Fixture::new();
        let target = fixture.0.join("target");
        let junction = fixture.0.join("junction");
        let child = target.join("child");
        let linked_child = junction.join("child");
        fs::create_dir_all(&child).unwrap();

        let shell = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe");
        let result = std::process::Command::new(shell)
            .env("SPACECLARITY_TEST_LINK", &junction)
            .env("SPACECLARITY_TEST_TARGET", &target)
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(
                "New-Item -ItemType Junction -Path $env:SPACECLARITY_TEST_LINK \
                 -Value $env:SPACECLARITY_TEST_TARGET -ErrorAction Stop | Out-Null",
            )
            .output()
            .expect("start Windows PowerShell to create the test junction");
        assert!(
            result.status.success(),
            "could not create junction {junction:?} pointing to {target:?}: {result:?}"
        );
        assert_eq!(
            fs::canonicalize(&linked_child).expect("resolve the child through the junction"),
            fs::canonicalize(&child).expect("resolve the child directly"),
        );
        drop(pin_directories(&child).expect("accept the direct child path"));
        assert!(pin_directories(&linked_child).is_err());
        assert!(CleanupPins::new(&linked_child).is_err());
        let pins = CleanupPins::new(&fixture.0).unwrap();
        assert!(pins.below(&linked_child).is_err());
        fs::remove_dir(junction).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_file_locked_after_scan_is_skipped() {
        use std::os::windows::fs::OpenOptionsExt;
        let fixture = Fixture::new();
        let path = fixture.0.join("in-use");
        fs::write(&path, b"in use").unwrap();
        let rule = fixture.rule();
        let stop = Arc::new(AtomicBool::new(false));
        let row = inventory(rule.clone(), &stop, &mut HashSet::new(), None, false).unwrap();
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        let mut out = Outcome::default();
        clean_files(&row, &rule, false, &stop, &mut out, None, false);
        drop(locked);
        assert!(path.exists());
        assert_eq!(out.skips[0].reason, "The file is in use.");
        assert_eq!((out.removed, out.skipped), (0, 1));
    }
}
