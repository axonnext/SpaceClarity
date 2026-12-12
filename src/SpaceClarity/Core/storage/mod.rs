mod automatic;
mod migration;
mod user_data;
pub(crate) use migration::installed_pending as data_migration_pending;
pub(crate) use migration::pending as migration_pending;
mod pretty;
mod saved;
#[cfg(windows)]
pub(crate) use saved::remove_saved;
pub(crate) use saved::{SavedReport, saved_reports};
#[cfg(windows)]
mod private;

#[cfg(windows)]
mod privacy;
#[cfg(windows)]
pub(crate) use privacy::protect_existing_state;

/// Keep only filenames and a bounded, single-line reason in memory. A broken
/// document must not produce an unlimited log or spoof a second result row.
#[cfg(any(windows, test))]
#[derive(Default)]
pub(crate) struct PrivacyReport {
    pub changed: usize,
    pub skipped: usize,
    pub failures: Vec<String>,
}
#[cfg(any(windows, test))]
impl PrivacyReport {
    fn record(&mut self, name: &OsStr, result: io::Result<bool>) {
        match result {
            Ok(true) => self.changed += 1,
            Ok(false) => (),
            Err(e) => {
                self.skipped += 1;
                if self.failures.len() < 64 {
                    let reason:String=e.to_string().chars().filter(|c| !c.is_control() && !matches!(c,'\u{2028}'|'\u{2029}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(200).collect();
                    self.failures
                        .push(format!("{} — {reason}", name.to_string_lossy()));
                }
            }
        }
    }
}

#[test]
fn privacy_failures_keep_bounded_reasons_and_accurate_counts() {
    let mut result = PrivacyReport::default();
    let name = OsStr::new("history.axn2");
    result.record(name, Ok(true));
    result.record(name, Ok(false));
    result.record(name, Err(invalid("Linked or offline file")));
    for i in 0..100 {
        result.record(
            name,
            Err(invalid(format!("Invalid schema {i}\n{}", "x".repeat(500)))),
        );
    }
    assert_eq!(
        (result.changed, result.skipped, result.failures.len()),
        (1, 101, 64)
    );
    assert_eq!(result.failures[0], "history.axn2 — Linked or offline file");
    assert!(result.failures[1].contains("Invalid schema 0"));
    assert!(
        result
            .failures
            .iter()
            .all(|s| s.chars().count() <= 216 && !s.contains('\n'))
    );
}
#[cfg(any(windows, test))]
fn privacy_candidate(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(OsStr::to_str) else {
        return false;
    };
    if matches!(
        name,
        "settings.axn2" | "history.axn2" | "installations.axn2"
    ) {
        return true;
    }
    name.ends_with(".axn2") && report_sort_key(path).is_some()
}

#[test]
fn privacy_review_is_limited_to_generated_names() {
    for name in [
        "settings.axn2",
        "installations.axn2",
        "history.axn2",
        "Auto-Disk-Atlas-C-1042-Files-2026-12-06_13-04-36-0600.axn2",
        "Auto-Cleanup-Scan-1-Finding-2026-12-06_13-04-36-0600.axn2",
        "Cleanup-Scan-2-Findings-2026-12-06_13-04-36-0600.axn2",
        "Disk-Atlas-D-8-Files-2026-12-06_13-04-36.005-0600-1.axn2",
    ] {
        assert!(privacy_candidate(Path::new(name)), "{name}");
    }
    for name in [
        SAMPLE_NAME,
        "custom.axn2",
        "Auto-Auto-Disk-Atlas-C-1042-Files-2026-12-06_13-04-36-0600.axn2",
        "Auto-Cleanup-Scan-1-Findings-2026-12-06_13-04-36-0600.axn2",
        "Cleanup-Scan-01-Finding-2026-12-06_13-04-36-0600.axn2",
        "Cleanup-Scan-1-Findings-2026-12-06_13-04-36-0600.axn2",
        "Disk-Atlas-Users-2-Files-2026-12-06_13-04-36-0600.axn2",
        "Combined-Scan-C-3-Findings-2026-12-06_13-04-36-0600.axn2",
        "Combined-Scan-C-0-Findings-1-File-2026-12-06_13-04-36-0600.axn2",
        "spaceclarity-scan-other.axn2",
        "history.txt",
        "Cleanup-Scan-2-Findings-2026-12-06.axn2",
        "Cleanup-Scan-2-Findings-2026-12-06_13-04-36-0600-0.axn2",
        "Cleanup-Scan-2-Findings-2026-12-06_13-04-36-0600-+1.axn2",
        "Disk-Atlas-D-8-Files-2026-12-06_13-04-36.005-0600-01.axn2",
    ] {
        assert!(!privacy_candidate(Path::new(name)));
    }
}

#[cfg(test)]
use crate::Core::catalog::Action;
use crate::Core::engine::Finding;
use crate::Core::spacemap::{
    DirGuard, SpaceMap, hold_read_directories, revalidate_read_directories,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;
#[cfg(test)]
use std::time::UNIX_EPOCH;

const SETTINGS_TYPE: &str = "spaceclarity/settings";
pub(crate) const REPORT_TYPE: &str = "spaceclarity/scan-report";
#[cfg(test)]
const APP_FOLDER: &str = "User";
// Reserve room for the indented field labels on top of the old 64 KiB.
const SETTINGS_LIMIT: usize = 65 * 1024;
// Allow full drive indexes, but reject oversized documents before allocating
// their source string. The parser has separate per-batch limits below.
pub(crate) const REPORT_LIMIT: usize = 512 * 1024 * 1024;
#[cfg(any(windows, test))]
const CRASH_LOG_LIMIT: u64 = 256 * 1024;
const SCHEMA: u32 = 1;
static SERIAL: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema: u32,
    pub tray: bool,
    pub startup: bool,
    /// Last explicitly registered executable. Never use this path to launch anything.
    pub startup_path: String,
    pub low_space: bool,
    pub weekly: bool,
    pub recycle_downloads: bool,
    pub include_readonly_caches: bool,
    pub interval_minutes: u32,
    pub threshold_gb: u64,
    pub automatic_report_limit: u32,
    pub last_alert: u64,
    pub last_weekly: u64,
    pub next_weekly_retry: u64,
    pub snooze_until: u64,
    pub language: String,
    pub theme: String,
    pub lifetime_bytes: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema: SCHEMA,
            tray: false,
            startup: false,
            startup_path: String::new(),
            low_space: false,
            weekly: false,
            recycle_downloads: true,
            include_readonly_caches: false,
            interval_minutes: 30,
            threshold_gb: 10,
            automatic_report_limit: 50,
            last_alert: 0,
            last_weekly: 0,
            next_weekly_retry: 0,
            snooze_until: 0,
            language: "auto".into(),
            theme: "light".into(),
            lifetime_bytes: 0,
        }
    }
}

impl Settings {
    fn validate(&self) -> io::Result<()> {
        version(self.schema)?;
        if !(1..=500).contains(&self.automatic_report_limit) {
            return Err(invalid("Choose a report limit between 1 and 500."));
        }
        if !matches!(self.theme.as_str(), "light" | "dark") {
            return Err(invalid("expected a light or dark theme"));
        }
        if !matches!(self.interval_minutes, 30 | 60) || !(1..=500).contains(&self.threshold_gb) {
            return Err(invalid(
                "expected a 30 or 60 minute interval and a threshold of 1 to 500 GB",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReportItem {
    pub id: String,
    pub label: String,
    pub group: String,
    pub path: String,
    pub bytes: u64,
    pub files: u64,
}

/// Saved reports contain observations. No field authorises any filesystem operation.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Report {
    pub schema: u32,
    #[serde(deserialize_with = "pretty::read_created")]
    pub created: chrono::DateTime<chrono::FixedOffset>,
    pub findings: Vec<ReportItem>,
    pub space_map: Option<SpaceMap>,
}

impl Report {
    pub(crate) fn display_date(&self) -> String {
        self.created.format("%F  %T %:z").to_string()
    }

    fn filename_date(&self) -> String {
        self.created.format("%Y-%m-%d_%H-%M-%S%z").to_string()
    }

    pub fn new(findings: &[Finding], space_map: Option<SpaceMap>) -> Self {
        Self {
            schema: SCHEMA,
            created: chrono::Local::now().fixed_offset(),
            findings: findings
                .iter()
                // The bin is a live, account-wide action, not a location in a saved report.
                .filter(|f| {
                    !f.rule.action.inspect_only()
                        && f.rule.action != crate::Core::catalog::Action::RecycleBin
                })
                .map(|f| ReportItem {
                    id: f.rule.id.clone(),
                    label: f.rule.label.clone(),
                    group: f.rule.group.clone(),
                    path: f.rule.path.to_string_lossy().into_owned(),
                    bytes: f.bytes,
                    files: f.files,
                })
                .collect(),
            space_map,
        }
    }
}

#[derive(Serialize, Deserialize)]
enum Document<T> {
    #[serde(rename = "axondoc")]
    AxonDoc { document_type: String, data: T },
}

fn invalid(message: impl ToString) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

fn version(value: u32) -> io::Result<()> {
    if value == SCHEMA {
        Ok(())
    } else {
        Err(invalid(format!(
            "unsupported SpaceClarity document schema {value}"
        )))
    }
}

fn axon_path(path: &Path) -> io::Result<PathBuf> {
    if !path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|s| s.eq_ignore_ascii_case("axn2"))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a .axn2 file",
        ));
    }
    // Resolve normal Windows drive-relative and parent paths before checking
    // each directory, without following links to canonicalise the file.
    std::path::absolute(path)
}

fn regular_document(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_DEVICE, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        if meta.file_attributes() & (FILE_ATTRIBUTE_DEVICE | FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return false;
        }
    }
    meta.is_file()
}

/// Callers pin the parent chain and revalidate it after opening the file.
fn open_document(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
        };
        // Permit concurrent atomic replacement while keeping the bytes on
        // this handle stable until a complete document has been read.
        options
            .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    #[cfg(unix)]
    let before = fs::symlink_metadata(path)?;
    #[cfg(unix)]
    if !regular_document(&before) {
        return Err(invalid("expected a regular AXON file"));
    }
    let file = options.open(path)?;
    let meta = file.metadata()?;
    if !regular_document(&meta) {
        return Err(invalid("expected a regular AXON file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (before.dev(), before.ino()) != (meta.dev(), meta.ino()) {
            return Err(invalid("document changed while opening it"));
        }
    }
    Ok(file)
}

pub(crate) fn read_doc<T: DeserializeOwned>(
    path: &Path,
    kind: &str,
    limit: usize,
) -> io::Result<T> {
    decode_doc(&read_source(path, limit)?, kind, limit)
}

/// Use the same bounded, handle-checked reader for the neutral document viewer.
pub(crate) fn read_source(path: &Path, limit: usize) -> io::Result<String> {
    let path = axon_path(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| invalid("missing document directory"))?;
    let guards = hold_read_directories(parent)?;
    let mut text = String::new();
    let file = open_document(&path)?;
    #[cfg(windows)]
    crate::Core::spacemap::verify_read_path(&file, &path)?;
    revalidate_read_directories(&guards)?;
    drop(guards);
    let length = file.metadata()?.len();
    if length > limit as u64 {
        return Err(invalid("AXON document exceeds the supported file size"));
    }
    text.try_reserve_exact(length as usize)
        .map_err(io::Error::other)?;
    file.take(length + 1).read_to_string(&mut text)?;
    if text.len() as u64 != length {
        return Err(invalid("Document changed while reading"));
    }
    Ok(text)
}

/// The generated format parses 512 rows at a time. A generic document or
/// nonstandard layout must fit one bounded parser invocation.
pub(crate) fn report_options(bytes: usize) -> serde_axon::Options {
    let mut options = serde_axon::Options::default();
    options.allow_header_profiles = false;
    let l = &mut options.limits;
    l.max_input = bytes.min(REPORT_LIMIT);
    l.max_values = bytes.min(1024 * 1024);
    l.max_container = bytes.min(512 * 1024);
    l.max_string = bytes.min(4 * 1024 * 1024);
    l.max_binary = bytes.min(4 * 1024 * 1024);
    l.max_references = bytes.min(64 * 1024);
    l.max_anchors = bytes.min(64 * 1024);
    options
}

pub(crate) fn decode_doc<T: DeserializeOwned>(
    text: &str,
    kind: &str,
    limit: usize,
) -> io::Result<T> {
    if !text.starts_with("axondoc{") {
        return Err(invalid("an AXON Next document must start with axondoc{"));
    }
    if text.len() > limit {
        return Err(invalid("AXON document exceeds the supported file size"));
    }
    let mut opts = if limit == REPORT_LIMIT {
        report_options(text.len())
    } else {
        let mut settings = serde_axon::Options::default();
        settings.allow_header_profiles = false;
        settings.limits.max_input = limit;
        settings.limits.max_values = 64 * 1024;
        settings
    };
    opts.limits.max_depth = 16;
    let value = serde_axon::from_str_value_with(text, opts).map_err(invalid)?;
    if kind == REPORT_TYPE {
        pretty::check_created(&value)?;
    }
    let Document::AxonDoc {
        document_type,
        data,
    } = Document::<T>::deserialize(value).map_err(invalid)?;
    if document_type != kind {
        return Err(invalid(format!("expected a {kind} document")));
    }
    Ok(data)
}

pub(crate) fn encode<T: Serialize>(data: &T, kind: &str, limit: usize) -> io::Result<String> {
    let compact = serde_axon::to_string(&Document::AxonDoc {
        document_type: kind.to_owned(),
        data,
    })
    .map_err(invalid)?;
    let text = pretty::document(&compact)?;
    if text.len() > limit {
        return Err(invalid("AXON document exceeds the supported file size"));
    }
    Ok(text)
}

/// Prefer the matching desktop token for data access. A launch by another
/// account or without Explorer uses the launching account's SID directory.
/// Never repeat an operation under higher privileges after a failed write.
pub(crate) fn in_user_scope<T>(run: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    #[cfg(windows)]
    if crate::Core::platform::elevation()?
        && !crate::Core::catalog::user_access_active()
        && crate::Core::catalog::user_access_available()
    {
        // Once the same-account desktop token is selected, respect any I/O
        // failure. Never repeat a denied operation under elevated rights.
        return crate::Core::catalog::with_user_access(run)?;
    }
    run()
}

pub fn app_dir() -> io::Result<PathBuf> {
    user_data::resolve()
}

// Pin every component without denying a compatible writer on an ancestor
// (including the drive root). The handles deny deletion and renaming on
// Windows. Check the live handles and their paths again before each mutation.
// Destructive cleanup uses its own, stricter directory policy.
fn storage_parents(dir: &Path) -> io::Result<Vec<DirGuard>> {
    retry_sharing_conflict(|| hold_read_directories(dir))
}

#[cfg(test)]
fn ensure_child_dir(parent: &Path, name: &str) -> io::Result<PathBuf> {
    let guards = storage_parents(parent)?;
    let path = parent.join(name);
    retry_sharing_conflict(|| {
        revalidate_read_directories(&guards)?;
        match fs::create_dir(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let child = DirGuard::open_read(&path)?;
        revalidate_read_directories(&guards)?;
        child.revalidate()
    })?;
    Ok(path)
}

pub fn reports_dir() -> io::Result<PathBuf> {
    app_dir()
}

fn report_paths_from(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let guards = match hold_read_directories(&dir) {
        Ok(guards) => guards,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut paths = Vec::new();
    let entries = fs::read_dir(&dir)?;
    revalidate_read_directories(&guards)?;
    for entry in entries.flatten() {
        let path = entry.path();
        if user_data::report_name(&entry.file_name())
            && entry.metadata().is_ok_and(|meta| regular_document(&meta))
        {
            paths.push(path);
        }
    }
    revalidate_read_directories(&guards)?;
    sort_report_paths(&mut paths);
    Ok(paths)
}

// Only accept the precise grammar emitted by report_label. The privacy
// review also uses this check to distinguish generated files from custom ones.
fn descriptive_stamp(stem: &str) -> Option<&str> {
    fn count<'a>(rest: &'a str, noun: &str) -> Option<&'a str> {
        let (digits, rest) = rest.split_once('-')?;
        let n = digits.parse::<u64>().ok()?;
        if n.to_string() != digits {
            return None;
        }
        rest.strip_prefix(noun)?
            .strip_prefix(if n == 1 { "-" } else { "s-" })
    }
    let stem = stem.strip_prefix("Auto-").unwrap_or(stem);
    if let Some(scan) = stem.strip_prefix("Cleanup-Scan-") {
        return count(scan, "Finding");
    }
    let (map, combined) = match stem.strip_prefix("Combined-Scan-") {
        Some(map) => (map, true),
        None => (stem.strip_prefix("Disk-Atlas-")?, false),
    };
    let (drive, rest) = map.split_once('-')?;
    if !(drive == "Folder" || (drive.len() == 1 && drive.as_bytes()[0].is_ascii_uppercase())) {
        return None;
    }
    let rest = if combined {
        if rest.starts_with("0-") {
            return None;
        }
        count(rest, "Finding")?
    } else {
        rest
    };
    count(rest, "File")
}

// Compare instants even during a repeated hour at the end of daylight time.
fn report_sort_key(path: &Path) -> Option<(i64, u64)> {
    let stamp = descriptive_stamp(path.file_stem()?.to_str()?)?;
    let (length, fmt) = if stamp.as_bytes().get(19) == Some(&b'.') {
        (28, "%Y-%m-%d_%H-%M-%S%.3f%z")
    } else {
        (24, "%Y-%m-%d_%H-%M-%S%z")
    };
    let (date, suffix) = stamp.split_at_checked(length)?;
    let time = chrono::DateTime::parse_from_str(date, fmt).ok()?;
    if time.format(fmt).to_string() != date {
        return None;
    }
    let millis = time.timestamp_millis();
    let sequence = if suffix.is_empty() {
        0
    } else {
        let digits = suffix.strip_prefix('-')?;
        if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()?
    };
    Some((millis, sequence))
}

fn sort_report_paths(paths: &mut [PathBuf]) {
    // The stable second pass keeps the old descending order for custom names.
    paths.sort_unstable_by(|a, b| b.cmp(a));
    paths.sort_by_cached_key(|path| std::cmp::Reverse(report_sort_key(path)));
}

#[test]
fn report_history_orders_offsets_and_repeated_hours_by_instant() {
    let expected = [
        "Cleanup-Scan-1-Finding-2026-11-01_01-11-00-0700.axn2",
        "Combined-Scan-C-2-Findings-1-File-2026-11-01_01-10-00.992-0700.axn2",
        "Disk-Atlas-D-8-Files-2026-11-01_01-10-00.991-0700-12.axn2",
        "Disk-Atlas-D-8-Files-2026-11-01_01-10-00.991-0700-2.axn2",
        "Cleanup-Scan-2-Findings-2026-11-01_02-10-00.002-0600.axn2",
        "Cleanup-Scan-2-Findings-2026-11-01_01-10-00-0700-10.axn2",
        "Cleanup-Scan-2-Findings-2026-11-01_01-10-00-0700-2.axn2",
        "Disk-Atlas-D-8-Files-2026-11-01_01-05-00-0700-1.axn2",
        "Cleanup-Scan-2-Findings-2026-11-01_08-00-00+0000-3.axn2",
        "Cleanup-Scan-2-Findings-2026-11-01_08-00-00+0000.axn2",
        "Cleanup-Scan-2-Findings-2026-11-01_01-50-00-0600.axn2",
        "Cleanup-Scan-2-Findings-2026-11-01_13-00-00+0530.axn2",
        "custom-b.axn2",
        "custom-a.axn2",
    ]
    .map(PathBuf::from);
    let mut paths = expected.clone();
    paths.reverse();
    sort_report_paths(&mut paths);
    assert_eq!(paths, expected);
}

// If storage itself is unavailable, keep preferences editable in memory.
// A damaged or inaccessible document still requires explicit replacement.
pub enum SettingsLoad {
    Ready(Settings),
    SessionOnly(io::Error),
    Unreadable(io::Error),
}

pub fn load_settings() -> SettingsLoad {
    in_user_scope(|| Ok(load_from_directory(app_dir()))).unwrap_or_else(SettingsLoad::SessionOnly)
}

fn load_from_directory(dir: io::Result<PathBuf>) -> SettingsLoad {
    let root = match dir {
        Ok(root) => root,
        Err(e) => return SettingsLoad::SessionOnly(e),
    };
    match read_settings_in(&root) {
        Ok(s) => SettingsLoad::Ready(s),
        Err(e) if e.kind() == io::ErrorKind::NotFound => initialise_settings(&root),
        Err(e) => SettingsLoad::Unreadable(e),
    }
}

// Publish defaults only on a normal first launch. The no-replace operation
// also covers a second window starting between the initial read and publish.
fn initialise_settings(root: &Path) -> SettingsLoad {
    let defaults = Settings::default();
    let result = encode(&defaults, SETTINGS_TYPE, SETTINGS_LIMIT)
        .and_then(|text| atomic_write(&root.join("settings.axn2"), &text, false));
    match result {
        Ok(()) => SettingsLoad::Ready(defaults),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => match read_settings_in(root) {
            Ok(s) => SettingsLoad::Ready(s),
            Err(e) => SettingsLoad::Unreadable(e),
        },
        Err(e) => SettingsLoad::SessionOnly(e),
    }
}

fn read_settings_in(root: &Path) -> io::Result<Settings> {
    let mut settings: Settings =
        read_doc(&root.join("settings.axn2"), SETTINGS_TYPE, SETTINGS_LIMIT)?;
    // An existing automatic preference now resolves to a fixed Light theme.
    // Reading preferences in the standalone viewer must never modify them.
    if settings.theme == "auto" {
        settings.theme = "light".into();
    }
    settings.validate()?;
    Ok(settings)
}

fn settings_from(root: &Path) -> io::Result<Settings> {
    match read_settings_in(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        result => result,
    }
}

// A standalone viewer may read existing display preferences without
// creating a data directory or probing write permissions.
pub fn saved_display() -> (String, String) {
    in_user_scope(user_data::saved_display).unwrap_or_else(|_| ("light".into(), "auto".into()))
}

fn saved_display_in(dir: &Path) -> (String, String) {
    let s = settings_from(dir).unwrap_or_default();
    (s.theme, s.language)
}

// The standard and elevated windows can overlap. Serialise updates across
// processes, so a late preference save cannot roll the cleanup counter back.
pub(crate) fn settings_transaction<T>(
    dir: &Path,
    run: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    #[cfg(windows)]
    {
        use std::{
            hash::{Hash, Hasher},
            os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
        };
        use windows_sys::Win32::{
            Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
            System::Threading::{
                CreateMutexExW, MUTEX_MODIFY_STATE, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE,
                WaitForSingleObject,
            },
        };
        struct Lock(OwnedHandle);
        impl Drop for Lock {
            fn drop(&mut self) {
                // SAFETY: this thread acquired and still owns the mutex.
                unsafe {
                    ReleaseMutex(self.0.as_raw_handle());
                }
            }
        }
        let mut key = std::collections::hash_map::DefaultHasher::new();
        dir.hash(&mut key);
        let name: Vec<_> = format!("Local\\SpaceClarity-Settings-{:016x}\0", key.finish())
            .encode_utf16()
            .collect();
        // SAFETY: the name is terminated. A successful creation/open returns
        // an owned handle. Never treat a timeout as permission to write.
        let _lock = unsafe {
            let h = CreateMutexExW(
                std::ptr::null(),
                name.as_ptr(),
                0,
                SYNCHRONIZATION_SYNCHRONIZE | MUTEX_MODIFY_STATE,
            );
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let handle = OwnedHandle::from_raw_handle(h);
            match WaitForSingleObject(h, 750) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => Lock(handle),
                WAIT_TIMEOUT => return Err(io::ErrorKind::WouldBlock.into()),
                _ => return Err(io::Error::last_os_error()),
            }
        };
        return run();
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        run()
    }
}

pub fn save_settings(settings: &Settings) -> io::Result<()> {
    settings.validate()?;
    in_user_scope(|| {
        let dir = app_dir()?;
        settings_transaction(&dir, || save_preferences(&dir, settings))
    })
}

fn save_preferences(dir: &Path, settings: &Settings) -> io::Result<()> {
    let mut merged = settings.clone();
    if let Ok(current) = settings_from(dir) {
        merged.lifetime_bytes = merged.lifetime_bytes.max(current.lifetime_bytes);
    }
    write_settings_in(dir, &merged)
}

fn add_removed_in(dir: &Path, delta: u64) -> io::Result<u64> {
    settings_transaction(dir, || {
        let mut saved = settings_from(dir)?;
        if delta > 0 {
            saved.lifetime_bytes = saved.lifetime_bytes.saturating_add(delta);
            write_settings_in(dir, &saved)?;
        }
        Ok(saved.lifetime_bytes)
    })
}

/// Merge the receipt with the latest on-disk preferences under the shared lock.
pub(crate) fn add_removed(delta: u64) -> io::Result<u64> {
    in_user_scope(|| add_removed_in(&app_dir()?, delta))
}

#[cfg(windows)]
pub(crate) fn private_storage() -> bool {
    user_data::private_storage()
}

fn write_settings_in(dir: &Path, settings: &Settings) -> io::Result<()> {
    atomic_write(
        &dir.join("settings.axn2"),
        &encode(settings, SETTINGS_TYPE, SETTINGS_LIMIT)?,
        true,
    )
}

pub fn read_report(path: &Path) -> io::Result<Report> {
    let report = decode_report(&read_source(path, REPORT_LIMIT)?)?;
    validate_report(report)
}

pub(crate) fn validate_report(report: Report) -> io::Result<Report> {
    version(report.schema)?;
    if report
        .space_map
        .as_ref()
        .is_some_and(|map| !map.valid_drive_summary())
    {
        return Err(invalid("Inconsistent Disk Atlas drive measurements"));
    }
    Ok(report)
}

pub const SAMPLE_NAME: &str = "demo-sample_report.axn2";

/// The standalone demonstration and screenshot session never need to write
/// documents or depend on a loose file in the application directory.
pub fn sample_report() -> io::Result<Report> {
    let report: Report = decode_doc(user_data::EXAMPLE, REPORT_TYPE, REPORT_LIMIT)?;
    validate_report(report)
}

pub(crate) fn write_text_copy(path: &Path, text: &str) -> io::Result<PathBuf> {
    in_user_scope(|| {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        {
            return Err(invalid("Choose a new .txt file name."));
        }
        let dest = user_data::text_destination(&app_dir()?, path)?;
        atomic_write(&dest, text, false)?;
        Ok(dest)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReportDetail {
    Full,
    AutomaticSummary,
    SizeLimited,
}

#[derive(Debug)]
pub(crate) struct ReportWrite {
    pub path: PathBuf,
    pub detail: ReportDetail,
}

pub(crate) fn write_cli_report(path: &Path, report: &Report) -> io::Result<ReportWrite> {
    in_user_scope(|| {
        version(report.schema)?;
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
        {
            return Ok(ReportWrite {
                path: write_text_copy(path, &crate::Core::document::report_text(report)?)?,
                detail: ReportDetail::Full,
            });
        }
        let dest = user_data::destination(&app_dir()?, path)?;
        if dest
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("Auto-"))
            && report_sort_key(&dest).is_some()
        {
            return Err(invalid("Choose a new .axn2 report name."));
        }
        let (encoded, detail) = pretty::encode_snapshot(report, false, REPORT_LIMIT)?;
        atomic_write(&dest, &encoded, false)?;
        Ok(ReportWrite { path: dest, detail })
    })
}

#[cfg(test)]
pub fn write_report(path: &Path, report: &Report) -> io::Result<()> {
    version(report.schema)?;
    atomic_write(&axon_path(path)?, &encode_report(report)?, true)
}

// Bound the temporary serde_axon tree to one batch.
const RUN: usize = 512;

#[cfg(test)]
fn encode_report(report: &Report) -> io::Result<String> {
    let text = pretty::report(report)?;
    check_report_size(text.len())?;
    Ok(text)
}

fn check_report_size(bytes: usize) -> io::Result<()> {
    if bytes > REPORT_LIMIT {
        return Err(invalid("AXON document exceeds the supported file size"));
    }
    Ok(())
}

#[test]
fn report_limits_allow_large_drive_maps_but_bound_each_parser_call() {
    assert!(check_report_size(128 * 1024 * 1024).is_ok());
    assert!(check_report_size(REPORT_LIMIT + 1).is_err());
    let options = report_options(usize::MAX);
    assert_eq!(options.limits.max_input, REPORT_LIMIT);
    assert!(options.limits.max_container < options.limits.max_values);
    assert!(options.limits.max_values < REPORT_LIMIT);
    assert!(options.limits.max_string < REPORT_LIMIT);
}

pub(crate) fn has_report_header(text: &str) -> bool {
    text.starts_with(pretty::PREFIX)
}

pub(crate) fn decode_report(text: &str) -> io::Result<Report> {
    check_report_size(text.len())?;
    if has_report_header(text)
        && let Ok(report) = pretty::read(text)
    {
        return Ok(report);
    }
    // A valid AXON document can use other whitespace or field ordering.
    decode_doc(text, REPORT_TYPE, REPORT_LIMIT)
}

// Local formatting for measurements used by the history and activity screens.
fn local_instant(seconds: u64) -> Option<chrono::DateTime<chrono::Local>> {
    let utc = chrono::DateTime::from_timestamp(seconds.try_into().ok()?, 0)?;
    Some(utc.with_timezone(&chrono::Local))
}

#[cfg(test)]
fn local_stamp(seconds: u64) -> io::Result<String> {
    let at = local_instant(seconds).ok_or_else(|| invalid("Invalid scan time"))?;
    Ok(at.format("%Y-%m-%d_%H-%M-%S%z").to_string())
}

fn local_display(seconds: u64, format: &str) -> String {
    local_instant(seconds)
        .map(|at| at.format(format).to_string())
        .unwrap_or_else(|| "—".into())
}

pub fn local_date(seconds: u64) -> String {
    local_display(seconds, "%Y-%m-%d  %H:%M:%S %:z")
}

pub fn local_day(seconds: u64) -> String {
    local_display(seconds, "%Y-%m-%d")
}

pub fn local_clock(seconds: u64) -> String {
    local_display(seconds, "%H:%M:%S")
}

// Keep report paths and labels out of filenames. Only a drive letter and
// counts come from the document, including when saving an imported report.
fn report_label(report: &Report) -> String {
    let n = report.findings.len();
    let findings = format!("{n}-Finding{}", if n == 1 { "" } else { "s" });
    let Some(map) = &report.space_map else {
        return format!("Cleanup-Scan-{findings}");
    };
    let root = map.root.strip_prefix(r"\\?\").unwrap_or(&map.root);
    let drive = match root.as_bytes() {
        [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic() => {
            char::from(letter.to_ascii_uppercase()).to_string()
        }
        _ => "Folder".to_owned(),
    };
    let files = format!(
        "{}-File{}",
        map.files,
        if map.files == 1 { "" } else { "s" }
    );
    if n == 0 {
        format!("Disk-Atlas-{drive}-{files}")
    } else {
        format!("Combined-Scan-{drive}-{findings}-{files}")
    }
}

/// A manual copy uses the local time of the save. Keep the original scan
/// timestamp inside the document. The offset distinguishes repeated hours.
pub(crate) fn export_stem(report: &Report, at: SystemTime) -> String {
    let local = chrono::DateTime::<chrono::Local>::from(at);
    format!(
        "{}-{}",
        report_label(report),
        local.format("%Y-%m-%d_%H-%M-%S%.3f%z")
    )
}

/// Keep automatic snapshots distinct from explicit exports.
pub fn save_report(report: &Report) -> io::Result<PathBuf> {
    save_snapshot(report).map(|saved| saved.path)
}

pub(crate) fn save_snapshot(report: &Report) -> io::Result<ReportWrite> {
    in_user_scope(|| {
        version(report.schema)?;
        let dir = reports_dir()?;
        let stem = format!("Auto-{}-{}", report_label(report), report.filename_date());
        let (encoded, detail) = pretty::encode_snapshot(report, true, REPORT_LIMIT)?;
        let path = automatic::publish(&dir, &stem, &encoded)?;
        Ok(ReportWrite { path, detail })
    })
}

pub(crate) fn export_report(report: &Report) -> io::Result<ReportWrite> {
    in_user_scope(|| {
        version(report.schema)?;
        let stem = export_stem(report, SystemTime::now());
        let (encoded, detail) = pretty::encode_snapshot(report, false, REPORT_LIMIT)?;
        let path = publish_encoded(&app_dir()?, &stem, &encoded)?;
        Ok(ReportWrite { path, detail })
    })
}

#[cfg(test)]
fn publish_report(dir: &Path, stem: &str, report: &Report) -> io::Result<PathBuf> {
    publish_encoded(dir, stem, &encode_report(report)?)
}

fn publish_encoded(dir: &Path, stem: &str, encoded: &str) -> io::Result<PathBuf> {
    for suffix in 0u64.. {
        let name = if suffix == 0 {
            format!("{stem}.axn2")
        } else {
            format!("{stem}-{suffix}.axn2")
        };
        let path = dir.join(name);
        match atomic_write(&path, encoded, false) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

#[cfg(any(windows, test))]
pub(crate) fn append_crash_log(dir: &Path, message: &str) -> io::Result<()> {
    use std::fmt::Write as _;
    // log_error serialises panic hooks without blocking a second failing thread.
    let message = &message[..message.floor_char_boundary(message.len().min(4096))];
    let guards = storage_parents(dir)?;
    let log = dir.join("crash.log");
    let mut text = String::new();
    // Read through a checked, no-follow handle. Publishing a fresh file instead
    // of appending in place also keeps a hard link from changing another file.
    match open_document(&log) {
        Ok(file) => {
            revalidate_read_directories(&guards)?;
            if file.metadata()?.len() > CRASH_LOG_LIMIT {
                drop(file);
                let previous = dir.join("crash.previous.log");
                publish(&guards, &log, &previous, true)?;
            } else {
                file.take(CRASH_LOG_LIMIT).read_to_string(&mut text)?;
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    writeln!(
        text,
        "{}  SpaceClarity {}  {message}",
        crate::Core::now(),
        env!("CARGO_PKG_VERSION")
    )
    .map_err(io::Error::other)?;
    revalidate_read_directories(&guards)?;
    atomic_write(&log, &text, true)
}

fn check_destination(path: &Path, replace: bool) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !replace {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "report exists",
                ));
            }
            if !regular_document(&meta) {
                return Err(invalid("expected a regular output file"));
            }
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

pub(crate) fn temporary_lock(error: &io::Error) -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
        matches!(
            error.raw_os_error().map(|code| code as u32),
            Some(ERROR_LOCK_VIOLATION | ERROR_SHARING_VIOLATION)
        )
    }
    #[cfg(not(windows))]
    {
        let _ = error;
        false
    }
}

// Do not retry ACL failures, missing files or invalid directory identities.
fn retry_sharing_conflict<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for delay_ms in [5, 15, 30] {
        match operation() {
            Err(error) if temporary_lock(&error) => {
                std::thread::sleep(std::time::Duration::from_millis(delay_ms))
            }
            result => return result,
        }
    }
    operation()
}

pub(crate) fn atomic_write(path: &Path, text: &str, replace: bool) -> io::Result<()> {
    atomic_bytes(path, text.as_bytes(), replace)
}

pub(crate) fn atomic_bytes(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    publish_bytes(path, bytes, replace, true)
}

// Only the public, bundled icon inherits the export folder's permissions.
// This path never accepts user data or overwrites an existing file.
pub(crate) fn export_bundled_icon(path: &Path) -> io::Result<()> {
    publish_bytes(
        path,
        include_bytes!("../../../../assets/spaceclarity.ico"),
        false,
        false,
    )
}

fn publish_bytes(path: &Path, bytes: &[u8], replace: bool, private_file: bool) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| invalid("file has no parent directory"))?;
    let guards = storage_parents(dir)?;
    retry_sharing_conflict(|| check_destination(path, replace))?;
    let (temp, mut file) = loop {
        let next = SERIAL.fetch_add(1, Ordering::Relaxed);
        let name = format!(".spaceclarity-{}-{next}.tmp", std::process::id());
        let candidate = dir.join(name);
        match retry_sharing_conflict(|| {
            revalidate_read_directories(&guards)?;
            #[cfg(windows)]
            {
                if private_file {
                    private::create(&candidate)
                } else {
                    use std::os::windows::fs::OpenOptionsExt;
                    OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .share_mode(0)
                        .open(&candidate)
                }
            }
            #[cfg(not(windows))]
            {
                let mut options = OpenOptions::new();
                options.create_new(true).write(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(if private_file { 0o600 } else { 0o666 });
                }
                options.open(&candidate)
            }
        }) {
            Ok(file) => break (candidate, file),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    };
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        publish(&guards, &temp, path, replace)?;
        #[cfg(unix)]
        File::open(dir)?.sync_all()?;
        Ok(())
    })();
    // The rename consumes the temporary name. Clean it up if a write or publish failed.
    if result.is_err() && revalidate_read_directories(&guards).is_ok() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn publish(guards: &[DirGuard], temp: &Path, dest: &Path, replace: bool) -> io::Result<()> {
    retry_sharing_conflict(|| {
        revalidate_read_directories(guards)?;
        check_destination(dest, replace)?;
        move_file(temp, dest, replace)
    })
}

#[cfg(windows)]
fn move_file(temp: &Path, dest: &Path, replace: bool) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    move_with_flags(
        temp,
        dest,
        MOVEFILE_WRITE_THROUGH
            | if replace {
                MOVEFILE_REPLACE_EXISTING
            } else {
                0
            },
    )
}

#[cfg(windows)]
fn wide(path: &Path) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;
    // Extended-length paths require native separators. Rebuild ordinary CLI
    // inputs that may contain forward slashes or explicit current-directory segments.
    let normalized = std::path::absolute(path)?;
    let mut text: Vec<_> = normalized.as_os_str().encode_wide().collect();
    if text.contains(&0) {
        return Err(invalid("NUL in output path"));
    }
    // Use an extended-length prefix to support paths longer than MAX_PATH.
    let mut full = if text.starts_with(&[92, 92, 63, 92]) {
        text
    } else if text.starts_with(&[92, 92]) {
        let mut prefix: Vec<_> = r"\\?\UNC\".encode_utf16().collect();
        prefix.extend_from_slice(&text[2..]);
        prefix
    } else {
        let mut prefix: Vec<_> = r"\\?\".encode_utf16().collect();
        prefix.append(&mut text);
        prefix
    };
    full.push(0);
    Ok(full)
}

#[cfg(windows)]
fn move_with_flags(temp: &Path, dest: &Path, flags: u32) -> io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let from = wide(temp)?;
    let to = wide(dest)?;
    // Both UTF-16 buffers are NUL-terminated and live for the synchronous call.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn move_file(temp: &Path, dest: &Path, replace: bool) -> io::Result<()> {
    if replace {
        return fs::rename(temp, dest);
    }
    fs::hard_link(temp, dest)?;
    fs::remove_file(temp)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub delta: i128,
}

/// Compare saved observations without accessing the file system. Keep folder
/// case and literal dot-dot components distinct, including on Unix hosts.
pub(crate) fn map_key(path: &str) -> String {
    let local = path.strip_prefix(r"\\?\").unwrap_or(path);
    let bytes = local.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'/' | b'\\')
    {
        let mut key = String::with_capacity(local.len());
        key.push(char::from(bytes[0].to_ascii_uppercase()));
        key.push_str(":/");
        for part in local[3..]
            .split(['/', '\\'])
            .filter(|part| !part.is_empty() && *part != ".")
        {
            if key.len() > 3 {
                key.push('/');
            }
            key.push_str(part);
        }
        key
    } else if path.starts_with('/') {
        let mut key = String::with_capacity(path.len());
        key.push('/');
        for part in path
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
        {
            if key.len() > 1 {
                key.push('/');
            }
            key.push_str(part);
        }
        key
    } else {
        path.to_owned()
    }
}

pub(crate) fn comparable_maps(a: &SpaceMap, b: &SpaceMap) -> bool {
    !a.truncated && !b.truncated && !a.root.is_empty() && map_key(&a.root) == map_key(&b.root)
}

/// Folder totals describe the same subtree at two times, so ancestor and descendant
/// deltas overlap. Category-only scans use the rule ID and path as the stable identity.
pub fn compare(older: &Report, newer: &Report) -> Vec<Change> {
    let mut totals: BTreeMap<(String, String), i128> = BTreeMap::new();
    match (&older.space_map, &newer.space_map) {
        (Some(a), Some(b)) if comparable_maps(a, b) => {
            // Missing data on a partial walk is not proof that a folder was
            // added or removed. Keep the last original spelling for display.
            let partial = a.skipped != 0 || b.skipped != 0;
            let mut folders = BTreeMap::new();
            for (side, sign, map) in [(1u8, -1i128, a), (2, 1, b)] {
                for folder in &map.folders {
                    let entry = folders
                        .entry(map_key(&folder.path))
                        .or_insert((0u8, 0i128, ""));
                    // The folder index uses the first observation per path.
                    if entry.0 & side != 0 {
                        continue;
                    }
                    entry.0 |= side;
                    entry.1 += sign * i128::from(folder.bytes);
                    entry.2 = folder.path.as_str();
                }
            }
            let mut changes: Vec<_> = folders
                .into_values()
                .filter(|(sides, delta, _)| *delta != 0 && (!partial || *sides == 3))
                .map(|(_, delta, path)| Change {
                    path: path.to_owned(),
                    delta,
                })
                .collect();
            changes.sort_unstable_by(|a, b| {
                b.delta.abs().cmp(&a.delta.abs()).then(a.path.cmp(&b.path))
            });
            return changes;
        }
        (Some(_), Some(_)) => return Vec::new(),
        (Some(_), None) | (None, Some(_))
            if older.findings.is_empty() || newer.findings.is_empty() =>
        {
            return Vec::new();
        }
        _ => {
            for (sign, report) in [(-1i128, older), (1i128, newer)] {
                for item in &report.findings {
                    let display = if item.path.is_empty() {
                        item.label.clone()
                    } else {
                        item.path.clone()
                    };
                    *totals.entry((item.id.clone(), display)).or_default() +=
                        sign * i128::from(item.bytes);
                }
            }
        }
    }
    let mut result: Vec<_> = totals
        .into_iter()
        .filter(|(_, delta)| *delta != 0)
        .map(|((_, path), delta)| Change { path, delta })
        .collect();
    result.sort_unstable_by(|a, b| b.delta.abs().cmp(&a.delta.abs()).then(a.path.cmp(&b.path)));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::spacemap::Folder;

    pub(super) struct Fixture(pub(super) PathBuf);
    impl Fixture {
        pub(super) fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "spaceclarity-storage-{}-{}",
                std::process::id(),
                SERIAL.fetch_add(1, Ordering::Relaxed)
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
    fn parses_the_exact_published_axon_encoding_for_settings_and_reports() {
        let tmp = Fixture::new();
        let p = tmp.0.join("settings.axn2");
        let settings = Settings {
            tray: true,
            startup: true,
            startup_path: r"C:\Мои файлы\SpaceClarity.exe".into(),
            weekly: true,
            include_readonly_caches: true,
            language: "pt-BR".into(),
            lifetime_bytes: u64::MAX,
            ..Default::default()
        };
        atomic_write(
            &p,
            &encode(&settings, SETTINGS_TYPE, SETTINGS_LIMIT).unwrap(),
            true,
        )
        .unwrap();
        let restored: Settings = read_doc(&p, SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        assert_eq!(restored, settings);
        assert!(read_report(&p).is_err());

        let report = Report {
            schema: 1,
            created: chrono::DateTime::UNIX_EPOCH.fixed_offset(),
            space_map: None,
            findings: vec![ReportItem {
                label: "Café — large file".into(),
                path: r#"C:\Michael\It's a "test".tmp"#.into(),
                bytes: 1u64 << 42,
                ..ReportItem::default()
            }],
        };
        let p = tmp.0.join("scan.axn2");
        write_report(&p, &report).unwrap();
        assert_eq!(read_report(&p).unwrap(), report);
        assert!(write_report(&tmp.0.join("scan.json"), &report).is_err());
    }

    #[test]
    fn report_names_cannot_escape_or_replace_the_state_files() {
        let tmp = Fixture::new();
        let dir = tmp.0.join("app");
        fs::create_dir(&dir).unwrap();
        for name in [
            "settings.AXN2",
            "History.axn2",
            "installations.axn2",
            SAMPLE_NAME,
            "report.txt",
            "../escape.axn2",
            "child/out.axn2",
            r"C:\outside.axn2",
            "stream:report.axn2",
        ] {
            assert!(
                user_data::destination(&dir, Path::new(name)).is_err(),
                "{name}"
            );
        }
        assert!(user_data::destination(&dir, &tmp.0.join("outside.axn2")).is_err());
        assert_eq!(
            user_data::destination(&dir, Path::new("file.axn2")).unwrap(),
            dir.join("file.axn2")
        );
        let report = sample_report().unwrap();
        let first = publish_report(&dir, "scan-1", &report).unwrap();
        let second = publish_report(&dir, "scan-1", &report).unwrap();
        assert_eq!(first, dir.join("scan-1.axn2"));
        assert_eq!(second, dir.join("scan-1-1.axn2"));
        assert_eq!(read_report(&second).unwrap(), report);
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }

    #[test]
    fn first_launch_publishes_readable_defaults_without_enabling_background_work() {
        let dir = Fixture::new();
        let path = dir.0.join("settings.axn2");
        let SettingsLoad::Ready(s) = load_from_directory(Ok(dir.0.clone())) else {
            panic!("first launch should initialise preferences");
        };
        assert_eq!(s, Settings::default());
        assert!(s.recycle_downloads && !s.include_readonly_caches);
        assert!(!s.startup && !s.tray && !s.low_space && !s.weekly);
        assert_eq!(s.theme, "light");
        assert_eq!(s.language, "auto");
        assert_eq!((s.threshold_gb, s.interval_minutes), (10, 30));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("axondoc{\n  document_type: \"spaceclarity/settings\"\n"));
        assert!(text.contains("\n    theme: \"light\"\n"));
        assert_eq!(read_settings_in(&dir.0).unwrap(), s);
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    }

    #[test]
    fn first_launch_never_overwrites_another_windows_preferences() {
        let dir = Fixture::new();
        let path = dir.0.join("settings.axn2");
        for theme in ["light", "dark"] {
            let s = Settings {
                recycle_downloads: false,
                theme: theme.into(),
                lifetime_bytes: 1024,
                ..Settings::default()
            };
            write_settings_in(&dir.0, &s).unwrap();
            let before = fs::read(&path).unwrap();
            // Simulate another window writing its choices after the missing-file check.
            assert!(matches!(initialise_settings(&dir.0), SettingsLoad::Ready(got) if got == s));
            assert!(
                matches!(load_from_directory(Ok(dir.0.clone())), SettingsLoad::Ready(got) if got == s)
            );
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        fs::write(&path, "damaged data").unwrap();
        assert!(matches!(
            initialise_settings(&dir.0),
            SettingsLoad::Unreadable(_)
        ));
        assert_eq!(fs::read(&path).unwrap(), b"damaged data");
        assert!(matches!(
            initialise_settings(&dir.0.join("missing")),
            SettingsLoad::SessionOnly(_)
        ));
    }

    #[test]
    fn saved_auto_theme_opens_as_light_without_overwriting_preferences() {
        let container = Fixture::new();
        let dir = ensure_child_dir(&container.0, APP_FOLDER).unwrap();
        let path = dir.join("settings.axn2");
        let original = Settings {
            theme: "auto".into(),
            language: "fr-CA".into(),
            threshold_gb: 42,
            ..Settings::default()
        };
        let text = encode(&original, SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        fs::write(&path, &text).unwrap();
        assert_eq!(saved_display_in(&dir), ("light".into(), "fr-CA".into()));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        let loaded = read_settings_in(&dir).unwrap();
        assert_eq!(loaded.theme, "light");
        assert_eq!(loaded.language, "fr-CA");
        assert_eq!(loaded.threshold_gb, 42);
        write_settings_in(&dir, &loaded).unwrap();
        assert!(
            fs::read_to_string(path)
                .unwrap()
                .contains(r#"theme: "light""#)
        );
        assert!(original.validate().is_err());
    }

    #[test]
    fn viewer_theme_is_read_only_and_uses_account_data() {
        let container = Fixture::new();
        let child = container.0.join(APP_FOLDER);
        assert_eq!(saved_display_in(&child).0, "light");
        assert_eq!(fs::read_dir(&container.0).unwrap().count(), 0);
        fs::create_dir(&child).unwrap();
        let mut s = Settings {
            theme: "dark".into(),
            language: "fr-CA".into(),
            ..Settings::default()
        };
        write_settings_in(&child, &s).unwrap();
        assert_eq!(saved_display_in(&child), ("dark".into(), "fr-CA".into()));
        s.theme = "unknown".into();
        write_settings_in(&child, &s).unwrap();
        let path = child.join("settings.axn2");
        let before = fs::read(&path).unwrap();
        assert_eq!(saved_display_in(&child).0, "light");
        assert!(matches!(
            load_from_directory(Ok(child)),
            SettingsLoad::Unreadable(_)
        ));
        assert_eq!(fs::read(path).unwrap(), before);
    }

    #[test]
    fn unreadable_settings_are_distinct_from_an_unavailable_folder() {
        for kind in [
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::Unsupported,
            io::ErrorKind::NotFound,
        ] {
            assert!(matches!(
                load_from_directory(Err(kind.into())),
                SettingsLoad::SessionOnly(_)
            ));
        }
        let root = Fixture::new();
        let load = || load_from_directory(Ok(root.0.clone()));
        assert!(matches!(load(), SettingsLoad::Ready(_)));
        let file = root.0.join("settings.axn2");
        fs::write(&file, b"damaged data").unwrap();
        assert!(matches!(load(), SettingsLoad::Unreadable(_)));
        assert_eq!(fs::read(file).unwrap(), b"damaged data");
    }

    #[test]
    fn settings_require_the_named_spaceclarity_document() {
        let tmp = Fixture::new();
        let dir = tmp.0.join(APP_FOLDER);
        let path = dir.join("settings.axn2");
        assert_eq!(
            settings_from(&tmp.0.join(APP_FOLDER)).unwrap(),
            Settings::default()
        );
        assert!(!dir.exists());
        fs::create_dir(&dir).unwrap();
        let text = r#"axondoc{document_type:"spaceclarity/settings" data:{schema:1 check_updates:true weekly:true threshold_gb:35 language:"pt-BR"}}"#;
        fs::write(&path, text).unwrap();
        let settings = settings_from(&tmp.0.join(APP_FOLDER)).unwrap();
        assert!(!Settings::default().include_readonly_caches);
        assert!(!settings.include_readonly_caches);
        assert!(!settings.startup && settings.startup_path.is_empty());
        assert_eq!(settings.language, "pt-BR");
        assert_eq!(settings.threshold_gb, 35);
        assert!(settings.weekly);
        let encoded = encode(&settings, SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        assert!(encoded.starts_with("axondoc{\n  document_type: \"spaceclarity/settings\"\n"));
        assert!(encoded.contains("\n    threshold_gb: 35\n"));
        for invalid in [
            text.strip_prefix("axondoc").unwrap().to_owned(),
            text.replacen(SETTINGS_TYPE, "other/settings", 1),
            text.replacen(SETTINGS_TYPE, REPORT_TYPE, 1),
            text.replacen("axondoc", "axondocument", 1),
        ] {
            fs::write(&path, &invalid).unwrap();
            assert_eq!(
                settings_from(&tmp.0.join(APP_FOLDER)).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
    }

    #[test]
    fn inspection_only_rows_never_contribute_to_candidates_or_deltas() {
        let mut rows = crate::Core::demo::findings();
        rows.truncate(2);
        rows[1].rule.action = Action::InspectOnly;
        let expected = Report::new(&rows[..1], None);
        let actual = Report::new(&rows, None);
        assert_eq!(actual.findings, expected.findings);
        assert_eq!(actual.findings.len(), 1);
        assert!(compare(&expected, &actual).is_empty());
    }

    #[test]
    fn reports_require_the_named_spaceclarity_document_and_preserve_the_input() {
        let tmp = Fixture::new();
        let path = tmp.0.join("scan.axn2");
        let text = include_str!("../../../../demo-sample_report.axn2");
        assert!(text.starts_with(pretty::PREFIX));
        fs::write(&path, text).unwrap();
        let report = read_report(&path).unwrap();
        assert_eq!(report, sample_report().unwrap());
        assert_eq!(report.findings.len(), 7);
        assert_eq!(
            report.findings.iter().map(|item| item.bytes).sum::<u64>(),
            19_704_000_000
        );
        let map = report.space_map.unwrap();
        assert_eq!(map.files, 20_700);
        assert!(!map.truncated);
        for invalid in [
            text.strip_prefix("axondoc").unwrap().to_owned(),
            text.replacen(REPORT_TYPE, "other/scan-report", 1),
            text.replacen(REPORT_TYPE, SETTINGS_TYPE, 1),
            text.replacen("axondoc", "wrong", 1),
            text.replacen("axondoc", "axondocument", 1),
            format!("{} 42", text.trim_end()),
        ] {
            fs::write(&path, &invalid).unwrap();
            assert_eq!(
                read_report(&path).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
        }
    }

    #[test]
    fn history_lists_only_spaceclarity_report_files_in_descending_order() {
        let tmp = Fixture::new();
        let dir = tmp.0.join(APP_FOLDER);
        assert!(
            report_paths_from(&tmp.0.join(APP_FOLDER))
                .unwrap()
                .is_empty()
        );
        assert!(!dir.exists());
        fs::create_dir_all(&dir).unwrap();
        let first = dir.join("Cleanup-Scan-2-Findings-2026-10-01.axn2");
        let recent = dir.join("Cleanup-Scan-2-Findings-2026-10-02.AXN2");
        let sample = include_str!("../../../../demo-sample_report.axn2");
        fs::write(&first, sample).unwrap();
        fs::write(&recent, sample).unwrap();
        fs::write(dir.join("scan.txt"), "unrelated").unwrap();
        for file in [
            "SETTINGS.AXN2",
            "history.axn2",
            "installations.axn2",
            SAMPLE_NAME,
        ] {
            fs::write(dir.join(file), sample).unwrap();
        }
        fs::create_dir(dir.join("subfolder.axn2")).unwrap();
        assert_eq!(
            report_paths_from(&tmp.0.join(APP_FOLDER)).unwrap(),
            vec![recent, first]
        );
    }

    #[cfg(unix)]
    #[test]
    fn preferences_and_history_reject_linked_files_and_directories() {
        use std::os::unix::fs::symlink;
        let tmp = Fixture::new();
        let dir = tmp.0.join(APP_FOLDER);
        let other = tmp.0.join("other");
        fs::create_dir_all(dir.join("Reports")).unwrap();
        fs::create_dir_all(other.join("Reports")).unwrap();
        let settings = other.join("settings.axn2");
        let report = other.join("Reports/scan.axn2");
        fs::write(
            &settings,
            encode(&Settings::default(), SETTINGS_TYPE, SETTINGS_LIMIT).unwrap(),
        )
        .unwrap();
        fs::write(&report, include_str!("../../../../demo-sample_report.axn2")).unwrap();
        symlink(&settings, dir.join("settings.axn2")).unwrap();
        symlink(&report, dir.join("Reports/scan.axn2")).unwrap();
        assert!(settings_from(&tmp.0.join(APP_FOLDER)).is_err());
        assert!(
            report_paths_from(&tmp.0.join(APP_FOLDER))
                .unwrap()
                .is_empty()
        );
        assert!(read_report(&dir.join("Reports/scan.axn2")).is_err());
        fs::rename(&dir, tmp.0.join("original")).unwrap();
        symlink(&other, &dir).unwrap();
        assert!(settings_from(&tmp.0.join(APP_FOLDER)).is_err());
        assert!(report_paths_from(&tmp.0.join(APP_FOLDER)).is_err());
        assert!(read_report(&dir.join("Reports/scan.axn2")).is_err());
    }

    #[test]
    fn private_publication_and_replacement_keep_restricted_access() {
        let tmp = Fixture::new();
        let path = tmp.0.join("fixture.axn2");
        for replace in [false, true] {
            atomic_write(&path, "private", replace).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o077, 0);
            }
            #[cfg(windows)]
            private::check_acl(&path);
        }
    }

    #[test]
    fn crash_log_keeps_the_source_location_and_panic_reason() {
        let tmp = Fixture::new();
        let entry = "panicked at src/SpaceClarity/main.rs:187:5:\nmissing measurement";
        append_crash_log(&tmp.0, entry).unwrap();
        let log = fs::read_to_string(tmp.0.join("crash.log")).unwrap();
        assert!(log.contains(entry));
    }

    #[test]
    fn crash_log_truncation_respects_utf8_boundaries() {
        let tmp = Fixture::new();
        append_crash_log(&tmp.0, &"界".repeat(5000)).unwrap();
        let log = fs::read_to_string(tmp.0.join("crash.log")).unwrap();
        assert!(log.len() < 4300 && log.ends_with("界\n"));
    }

    #[test]
    fn crash_log_appends_and_rotates_only_regular_files() {
        let tmp = Fixture::new();
        let active = tmp.0.join("crash.log");
        let backup = tmp.0.join("crash.previous.log");
        append_crash_log(&tmp.0, "first").unwrap();
        append_crash_log(&tmp.0, "second").unwrap();
        let text = fs::read_to_string(&active).unwrap();
        assert!(text.contains("  first\n"));
        assert!(text.ends_with("  second\n"));
        let full = "x".repeat(CRASH_LOG_LIMIT as usize + 1);
        fs::write(&active, &full).unwrap();
        fs::create_dir(&backup).unwrap();
        assert!(append_crash_log(&tmp.0, "blocked").is_err());
        assert_eq!(fs::read_to_string(&active).unwrap(), full);
        fs::remove_dir(&backup).unwrap();
        fs::write(&backup, "previous").unwrap();
        append_crash_log(&tmp.0, "new log").unwrap();
        assert_eq!(fs::read_to_string(&backup).unwrap(), full);
        assert!(
            fs::read_to_string(&active)
                .unwrap()
                .ends_with("  new log\n")
        );
    }

    #[test]
    fn crash_log_publication_preserves_a_hard_link_target() {
        let tmp = Fixture::new();
        let target = tmp.0.join("other.txt");
        fs::write(&target, "original\n").unwrap();
        let log = tmp.0.join("crash.log");
        fs::hard_link(&target, &log).unwrap();
        append_crash_log(&tmp.0, "test").unwrap();
        assert_eq!(fs::read_to_string(target).unwrap(), "original\n");
        assert!(fs::read_to_string(log).unwrap().ends_with("  test\n"));
    }

    #[cfg(unix)]
    #[test]
    fn crash_log_refuses_symlinks_on_input_ancestors_and_rotation() {
        use std::os::unix::fs::symlink;
        let tmp = Fixture::new();
        let target = tmp.0.join("other.txt");
        fs::write(&target, "original").unwrap();
        let active = tmp.0.join("crash.log");
        symlink(&target, &active).unwrap();
        assert!(append_crash_log(&tmp.0, "blocked").is_err());
        fs::remove_file(&active).unwrap();
        let linked_dir = tmp.0.join("linked-dir");
        symlink(&tmp.0, &linked_dir).unwrap();
        assert!(append_crash_log(&linked_dir, "blocked").is_err());
        assert!(!active.exists());
        let full = "x".repeat(CRASH_LOG_LIMIT as usize + 1);
        fs::write(&active, &full).unwrap();
        symlink(&target, tmp.0.join("crash.previous.log")).unwrap();
        assert!(append_crash_log(&tmp.0, "blocked").is_err());
        assert_eq!(fs::read_to_string(active).unwrap(), full);
        assert_eq!(fs::read_to_string(target).unwrap(), "original");
    }

    #[test]
    fn batched_reports_remain_standard_axon_and_reopen_without_row_limits() {
        let mut data = sample_report().unwrap();
        let item = ReportItem {
            label: "é\t\u{1f}\n".into(),
            path: r#"C:\Demo\test "quoted" ] largest:[{}"#.into(),
            bytes: u64::MAX,
            ..ReportItem::default()
        };
        for count in [0, 1, 511, 512, 513, 1024, 1025] {
            data.findings = vec![item.clone(); count];
            let text = encode_report(&data).unwrap();
            assert_eq!(decode_report(&text).unwrap(), data);
            assert!(text.starts_with(pretty::PREFIX));
            assert_eq!(text.matches("\n        label: ").count(), count);
            assert_eq!(pretty::read(&text).unwrap(), data);
            assert_eq!(
                decode_doc::<Report>(&text, REPORT_TYPE, REPORT_LIMIT).unwrap(),
                data
            );
        }
        data.space_map = None;
        let text = encode_report(&data).unwrap();
        assert_eq!(pretty::read(&text).unwrap(), data);
        assert!(decode_report(&text.replacen("bytes:", "bytes:0 bytes:", 1)).is_err());
    }

    #[test]
    fn elevated_receipt_updates_only_the_lifetime_counter_and_rejects_corruption() {
        let tmp = Fixture::new();
        let mut s = Settings {
            recycle_downloads: true,
            language: "pt-BR".into(),
            lifetime_bytes: 100,
            ..Settings::default()
        };
        write_fixture_settings(&tmp.0, &s).unwrap();
        let dir = tmp.0.join(APP_FOLDER);
        let stale = s.clone();
        assert_eq!(add_removed_in(&dir, 23).unwrap(), 123);
        s.lifetime_bytes = 123;
        assert_eq!(settings_from(&dir).unwrap(), s);
        save_preferences(&dir, &stale).unwrap();
        assert_eq!(settings_from(&dir).unwrap(), s);
        assert_eq!(add_removed_in(&dir, u64::MAX).unwrap(), u64::MAX);
        let path = dir.join("settings.axn2");
        fs::write(&path, b"unreadable").unwrap();
        assert!(add_removed_in(&dir, 5).is_err());
        assert_eq!(fs::read(path).unwrap(), b"unreadable");
    }

    fn write_fixture_settings(root: &Path, settings: &Settings) -> io::Result<()> {
        let dir = ensure_child_dir(root, APP_FOLDER)?;
        write_settings_in(&dir, settings)
    }

    #[test]
    fn repeated_settings_writes_preserve_cleanup_totals_and_leave_no_temporary_files() {
        let tmp = Fixture::new();
        let mut settings = Settings::default();
        for i in 1..=4 {
            settings.lifetime_bytes += 50_000_000_000;
            settings.threshold_gb = 10 + i;
            write_fixture_settings(&tmp.0, &settings).unwrap();
            assert_eq!(settings_from(&tmp.0.join(APP_FOLDER)).unwrap(), settings);
        }
        let app = tmp.0.join(APP_FOLDER);
        assert_eq!(fs::read_dir(&app).unwrap().count(), 1);
        assert!(
            fs::read(app.join("settings.axn2"))
                .unwrap()
                .starts_with(b"axondoc{")
        );
    }

    #[cfg(unix)]
    #[test]
    fn publication_rejects_a_replaced_parent_after_staging() {
        let tmp = Fixture::new();
        let dir = tmp.0.join("state");
        fs::create_dir(&dir).unwrap();
        let guards = storage_parents(&dir).unwrap();
        let temp = dir.join("test.tmp");
        let dest = dir.join("settings.axn2");
        fs::write(&temp, "staged").unwrap();
        fs::rename(&dir, tmp.0.join("moved")).unwrap();
        fs::create_dir(&dir).unwrap();
        fs::write(&temp, "unrelated").unwrap();
        fs::write(&dest, "unchanged").unwrap();
        assert!(publish(&guards, &temp, &dest, true).is_err());
        assert_eq!(fs::read_to_string(dest).unwrap(), "unchanged");
        assert_eq!(fs::read_to_string(temp).unwrap(), "unrelated");
    }

    #[cfg(windows)]
    #[test]
    fn compatible_parent_writers_allow_settings_reports_and_history() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        let writer = |dir: &Path| {
            OpenOptions::new()
                .access_mode(FILE_ADD_FILE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(dir)
                .unwrap()
        };
        let tmp = Fixture::new();
        let _parent = writer(&tmp.0);
        // This models the old storage path. A directory writer alone was
        // sufficient to block it even before settings.axn2 existed.
        assert_eq!(
            crate::Core::spacemap::hold_directories(&tmp.0)
                .err()
                .unwrap()
                .raw_os_error(),
            Some(windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION as i32)
        );
        let app = ensure_child_dir(&tmp.0, APP_FOLDER).unwrap();
        let _app = writer(&app);
        let mut settings = Settings::default();
        write_fixture_settings(&tmp.0, &settings).unwrap();
        settings.lifetime_bytes = 50_000_000_000;
        write_fixture_settings(&tmp.0, &settings).unwrap();
        assert_eq!(settings_from(&tmp.0.join(APP_FOLDER)).unwrap(), settings);
        let reports = ensure_child_dir(&app, "Reports").unwrap();
        let _reports = writer(&reports);
        let path = reports.join("scan.axn2");
        let report = sample_report().unwrap();
        write_report(&path, &report).unwrap();
        assert_eq!(read_report(&path).unwrap(), report);
        atomic_write(&app.join("history.axn2"), "first", true).unwrap();
        atomic_write(&app.join("history.axn2"), "second", true).unwrap();
        assert_eq!(
            fs::read_to_string(app.join("history.axn2")).unwrap(),
            "second"
        );
        append_crash_log(&app, "storage test").unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn locked_settings_survive_failure_and_save_after_release() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let tmp = Fixture::new();
        let mut settings = Settings::default();
        write_fixture_settings(&tmp.0, &settings).unwrap();
        let app = tmp.0.join(APP_FOLDER);
        let path = app.join("settings.axn2");
        let original = fs::read(&path).unwrap();
        let lock = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        settings.lifetime_bytes = 4096;
        assert!(write_fixture_settings(&tmp.0, &settings).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        assert_eq!(fs::read_dir(&app).unwrap().count(), 1);
        drop(lock);
        write_fixture_settings(&tmp.0, &settings).unwrap();
        assert_eq!(settings_from(&tmp.0.join(APP_FOLDER)).unwrap(), settings);
    }

    #[test]
    #[cfg(windows)]
    fn reporting_accepts_a_shared_directory_writer() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ADD_FILE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let tmp = Fixture::new();
        let app = tmp.0.join(APP_FOLDER);
        let dir = app.clone();
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("test.axn2");
        fs::write(&path, include_str!("../../../../demo-sample_report.axn2")).unwrap();
        let _writer = OpenOptions::new()
            .access_mode(FILE_ADD_FILE)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&app)
            .unwrap();
        assert_eq!(read_report(&path).unwrap(), sample_report().unwrap());
        assert_eq!(
            report_paths_from(&tmp.0.join(APP_FOLDER)).unwrap(),
            vec![path]
        );
    }

    #[cfg(windows)]
    #[test]
    fn only_transient_sharing_errors_are_retried_with_a_fixed_budget() {
        use windows_sys::Win32::Foundation::{
            ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION,
        };
        let mut attempts = 0;
        retry_sharing_conflict(|| {
            attempts += 1;
            match attempts {
                1 => Err(io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION as i32)),
                2 => Err(io::Error::from_raw_os_error(ERROR_LOCK_VIOLATION as i32)),
                _ => Ok(()),
            }
        })
        .unwrap();
        assert_eq!(attempts, 3);
        for (code, expected) in [(ERROR_ACCESS_DENIED, 1), (ERROR_SHARING_VIOLATION, 4)] {
            let mut attempts = 0;
            let result: io::Result<()> = retry_sharing_conflict(|| {
                attempts += 1;
                Err(io::Error::from_raw_os_error(code as i32))
            });
            assert_eq!(result.unwrap_err().raw_os_error(), Some(code as i32));
            assert_eq!(attempts, expected);
        }
    }

    #[test]
    fn publication_itself_preserves_existing_files_in_no_replace_mode() {
        let tmp = Fixture::new();
        let guards = storage_parents(&tmp.0).unwrap();
        let source = tmp.0.join("pending.tmp");
        let dest = tmp.0.join("existing.axn2");
        fs::write(&source, "new").unwrap();
        fs::write(&dest, "old").unwrap();
        assert_eq!(
            publish(&guards, &source, &dest, false).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&dest).unwrap(), "old");
        publish(&guards, &source, &dest, true).unwrap();
        assert!(!source.exists());
        assert_eq!(fs::read_to_string(&dest).unwrap(), "new");
    }

    #[cfg(windows)]
    #[test]
    fn windows_log_rejects_reparse_points_when_symlink_creation_is_available() {
        use std::os::windows::fs::symlink_file;
        let tmp = Fixture::new();
        let target = tmp.0.join("other.txt");
        fs::write(&target, "original").unwrap();
        let active = tmp.0.join("crash.log");
        if let Err(error) = symlink_file(&target, &active) {
            if error.raw_os_error()
                == Some(windows_sys::Win32::Foundation::ERROR_PRIVILEGE_NOT_HELD as i32)
            {
                return;
            }
            panic!("Could not create a test symlink: {error}");
        }
        assert!(append_crash_log(&tmp.0, "blocked").is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "original");
        assert!(fs::symlink_metadata(active).unwrap().is_symlink());
    }

    #[test]
    fn prevents_accidental_overwrite_and_preserves_last_successful_report() {
        let tmp = Fixture::new();
        let p = tmp.0.join("scan.axn2");
        atomic_write(&p, "first", false).unwrap();
        assert_eq!(
            atomic_write(&p, "second", false).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&p).unwrap(), "first");
        atomic_write(&p, "replacement", true).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "replacement");
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 1);
    }

    #[test]
    fn rejects_unknown_versions_and_absurd_settings() {
        let tmp = Fixture::new();
        let p = tmp.0.join("v2.axn2");
        let mut report = Report::new(&[], None);
        report.schema = 2;
        let text = encode_report(&report).unwrap();
        atomic_write(&p, &text, false).unwrap();
        assert!(read_report(&p).is_err());
        assert!(
            Settings {
                threshold_gb: 0,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn tracks_growth_new_and_missing_folders() {
        let snapshot = |root: &str, rows: &[(&str, u64)]| {
            Report::new(
                &[],
                Some(SpaceMap {
                    root: root.into(),
                    folders: rows
                        .iter()
                        .map(|(p, n)| Folder {
                            path: (*p).into(),
                            bytes: *n,
                            files: 1,
                            ..Default::default()
                        })
                        .collect(),
                    ..SpaceMap::default()
                }),
            )
        };
        let older = snapshot("A", &[("X", 10), ("Y", 70)]);
        let newer = snapshot("A", &[("X", 80), ("Z", 15)]);
        assert_eq!(
            compare(&older, &newer),
            vec![
                Change {
                    path: "X".into(),
                    delta: 70
                },
                Change {
                    path: "Y".into(),
                    delta: -70
                },
                Change {
                    path: "Z".into(),
                    delta: 15
                },
            ]
        );
        assert!(compare(&older, &snapshot("B", &[("X", 100)])).is_empty());
    }

    #[test]
    fn partial_maps_never_imply_deletion_of_unobserved_folders() {
        let snapshot = |root: &str, path: &str, bytes, skipped| {
            Report::new(
                &[],
                Some(SpaceMap {
                    root: root.to_owned(),
                    folders: vec![Folder {
                        path: path.to_owned(),
                        bytes,
                        files: 1,
                        ..Default::default()
                    }],
                    skipped,
                    ..Default::default()
                }),
            )
        };
        let older = snapshot(r"\\?\c:\Data\", r"c:\Data\Files", 20, 0);
        let mut newer = snapshot("C:/Data", "C://Data/Files/", 10, 2);
        newer.space_map.as_mut().unwrap().folders.push(Folder {
            path: "C:/Data/files".to_owned(),
            bytes: 80,
            files: 1,
            ..Default::default()
        });
        newer.space_map.as_mut().unwrap().folders.push(Folder {
            path: "C:/Data/Files".to_owned(),
            bytes: 1000,
            files: 1,
            ..Default::default()
        });
        assert_eq!(
            compare(&older, &newer),
            [Change {
                path: "C://Data/Files/".into(),
                delta: -10
            }]
        );
        assert_eq!(
            compare(&newer, &older),
            [Change {
                path: r"c:\Data\Files".into(),
                delta: 10
            }]
        );
        assert_ne!(map_key("C:/Data/../Files"), map_key("C:/Files"));
        assert_eq!(map_key(r"c:\"), "C:/");
        assert_ne!(map_key("C:"), map_key("C:/"));
        assert_ne!(map_key("/tmp/a\\b"), map_key("/tmp/a/b"));
    }

    #[test]
    fn mixed_report_types_require_observed_findings_on_both_sides() {
        let mut mapped = Report::new(&[], Some(SpaceMap::default()));
        let mut cleaned = Report::new(&[], None);
        let sample = ReportItem {
            id: "cache".into(),
            path: "A".into(),
            bytes: 5,
            ..ReportItem::default()
        };
        cleaned.findings.push(sample.clone());
        assert!(compare(&mapped, &cleaned).is_empty());
        assert!(compare(&cleaned, &mapped).is_empty());
        mapped.findings.push(ReportItem { bytes: 7, ..sample });
        assert_eq!(
            compare(&cleaned, &mapped),
            vec![Change {
                path: "A".into(),
                delta: 2
            }]
        );
    }

    #[test]
    fn descriptive_names_only_use_the_drive_and_saved_counts() {
        let mut report = Report::new(
            &[],
            Some(SpaceMap {
                root: r"c:\Users\Alice".into(),
                files: 1,
                ..Default::default()
            }),
        );
        assert_eq!(report_label(&report), "Disk-Atlas-C-1-File");
        report.findings.push(ReportItem::default());
        assert_eq!(report_label(&report), "Combined-Scan-C-1-Finding-1-File");
        report.space_map.as_mut().unwrap().root = r"\\server\private".into();
        assert_eq!(
            report_label(&report),
            "Combined-Scan-Folder-1-Finding-1-File"
        );
        let stamp = report.filename_date();
        let stem = format!("{}-{stamp}", report_label(&report));
        let dir = Fixture::new();
        let first = publish_report(&dir.0, &stem, &report).unwrap();
        let second = publish_report(&dir.0, &stem, &report).unwrap();
        assert!(privacy_candidate(&first) && privacy_candidate(&second));
        assert_eq!(
            report_sort_key(&first),
            Some((report.created.timestamp() * 1000, 0))
        );
        assert_eq!(
            report_sort_key(&second),
            Some((report.created.timestamp() * 1000, 1))
        );
    }

    #[test]
    fn report_exports_use_the_local_clock_at_export_time() {
        use std::time::Duration;
        let at = UNIX_EPOCH + Duration::from_millis(951_868_799_007);
        let mut report = Report::new(&[], None);
        let name = format!("{}.axn2", export_stem(&report, at));
        let local = chrono::DateTime::<chrono::Local>::from(at);
        assert_eq!(
            name,
            format!(
                "Cleanup-Scan-0-Findings-{}.007{}.axn2",
                local.format("%F_%H-%M-%S"),
                local.format("%z")
            )
        );
        assert!(!name.contains([':', 'Z']));
        assert_ne!(
            export_stem(&report, at),
            export_stem(&report, at + Duration::from_millis(1))
        );
        let tmp = Fixture::new();
        let path = tmp.0.join(name);
        assert!(privacy_candidate(&path));
        report.created = chrono::DateTime::UNIX_EPOCH.fixed_offset();
        write_report(&path, &report).unwrap();
        assert_eq!(read_report(&path).unwrap(), report);
    }

    #[test]
    fn local_dates_preserve_the_instant_across_leap_days_and_centuries() {
        for seconds in [
            0,
            951_782_400,
            951_868_799,
            951_868_800,
            1_609_459_200,
            1_796_514_888,
            4_107_542_399,
            4_107_542_400,
        ] {
            let stamp = local_stamp(seconds).unwrap();
            let parsed = chrono::DateTime::parse_from_str(&stamp, "%Y-%m-%d_%H-%M-%S%z").unwrap();
            assert_eq!(parsed.timestamp(), seconds as i64);
            assert_eq!(local_date(seconds), parsed.format("%F  %T %:z").to_string());
            assert_eq!(local_day(seconds), parsed.format("%F").to_string());
            assert_eq!(local_clock(seconds), parsed.format("%T").to_string());
        }
        assert_eq!(local_date(u64::MAX), "—");
        assert!(local_stamp(u64::MAX).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn export_in_local_zones() {
        // Isolate TZ changes from other tests and the timezone cache.
        const CHILD: &str = "SPACECLARITY_TEST_LOCAL_ZONE";
        if let Ok(zone) = std::env::var(CHILD) {
            let cases: &[(&str, &str)] = match zone.as_str() {
                // Use historical winter and fall-back dates without assuming future DST rules.
                "America/Edmonton" => &[
                    ("2025-12-06T01:05:09Z", "2025-12-05_18-05-09.007-0700"),
                    ("2026-03-08T08:59:59Z", "2026-03-08_01-59-59.007-0700"),
                    ("2026-03-08T09:00:00Z", "2026-03-08_03-00-00.007-0600"),
                    ("2025-11-02T07:30:00Z", "2025-11-02_01-30-00.007-0600"),
                    ("2025-11-02T08:30:00Z", "2025-11-02_01-30-00.007-0700"),
                ],
                "Asia/Kathmandu" => &[("2026-12-06T22:00:00Z", "2026-12-07_03-45-00.007+0545")],
                _ => unreachable!(),
            };
            for &(iso, expected) in cases {
                let at = chrono::DateTime::parse_from_rfc3339(iso)
                    .unwrap()
                    .timestamp() as u64;
                let time = UNIX_EPOCH + std::time::Duration::new(at, 7_000_000);
                assert_eq!(
                    export_stem(&Report::new(&[], None), time),
                    format!("Cleanup-Scan-0-Findings-{expected}")
                );
                assert_eq!(
                    export_stem(&Report::new(&[], Some(SpaceMap::default())), time),
                    format!("Disk-Atlas-Folder-0-Files-{expected}")
                );
                assert_eq!(local_stamp(at).unwrap(), expected.replace(".007", ""));
            }
            return;
        }
        for zone in ["America/Edmonton", "Asia/Kathmandu"] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "Core::storage::tests::export_in_local_zones"])
                .env("TZ", zone)
                .env(CHILD, zone)
                .output()
                .unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && log.contains("1 passed"),
                "{zone}: {log}"
            );
        }
    }
}
