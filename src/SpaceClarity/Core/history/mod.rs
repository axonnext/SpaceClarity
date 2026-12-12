//! Read-only storage evidence. A history path is never opened, resolved or passed
//! to the cleanup engine. Only live observations enter the local journal.
use crate::Core::now;
use crate::Core::{
    engine::Finding,
    platform,
    spacemap::SpaceMap,
    storage::{self, Report},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    io,
    path::{Path, PathBuf},
};

mod analysis;
pub use analysis::{Delta, Forecast, Regrowth};
mod demo;
#[cfg(test)]
mod tests;

const DAY: u64 = 86_400;
const KIND: &str = "spaceclarity/history";
// Include indentation for the maximum number of readings and receipts.
pub(crate) const LIMIT: usize = 9 * 1024 * 1024;
// Bounded below the document reader's per-file value limit, independently of
// retention settings. Only the most recent receipt per path is compared.
const MAX_POINTS: usize = 3200;
const MAX_READINGS: usize = 3200;
const MAX_RECEIPTS: usize = 200;
const PER_SCAN: usize = 80;
const PER_MAP: usize = 48;
const PERIODS: [u32; 5] = [0, 7, 30, 90, 365];

fn volume(path: &str) -> &str {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    if path.starts_with('/') {
        return "/";
    }
    let bytes = path.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        &path[..2]
    } else {
        ""
    }
}

fn bounded(path: &str, label: &str) -> bool {
    !volume(path).is_empty()
        && path.len() <= 768
        && label.len() <= 256
        && !path.chars().chain(label.chars()).any(char::is_control)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Point {
    pub at: u64,
    pub free: u64,
    pub total: u64,
    drive: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Reading {
    at: u64,
    path: String,
    label: String,
    bytes: u64,
    mapped: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recovery {
    at: u64,
    path: String,
    label: String,
    cleared: u64,
    remaining: u64,
}

impl Recovery {
    pub fn new(row: &Finding, bytes: u64) -> Self {
        Self {
            at: now(),
            path: row.rule.path.to_string_lossy().into_owned(),
            label: row.rule.label.clone(),
            cleared: bytes.min(row.bytes),
            remaining: row.bytes.saturating_sub(bytes),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Journal {
    schema: u32,
    days: u32,
    periodic: bool,
    points: Vec<Point>,
    readings: Vec<Reading>,
    receipts: Vec<Recovery>,
    volumes: Vec<Volume>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Volume {
    drive: String,
    serial: u32,
}

impl Default for Journal {
    fn default() -> Self {
        Self {
            schema: 1,
            days: 90,
            periodic: false,
            points: vec![],
            readings: vec![],
            receipts: vec![],
            volumes: vec![],
        }
    }
}

fn keep_latest<T>(v: &mut Vec<T>, limit: usize) {
    v.drain(..v.len().saturating_sub(limit));
}

#[cfg(any(windows, test))]
pub(crate) fn validate_document(text: &str) -> io::Result<()> {
    Journal::validated(storage::decode_doc(text, KIND, LIMIT)?).map(drop)
}

impl Journal {
    fn load(path: &Path) -> io::Result<Self> {
        let data: Self = match storage::read_doc(path, KIND, LIMIT) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            result => result?,
        };
        Self::validated(data)
    }
    fn validated(data: Self) -> io::Result<Self> {
        if data.schema != 1
            || !PERIODS.contains(&data.days)
            || data.points.len() > MAX_POINTS
            || data.readings.len() > MAX_READINGS
            || data.receipts.len() > MAX_RECEIPTS
            || data.volumes.len() > 27
            || data
                .volumes
                .iter()
                .any(|v| v.drive.is_empty() || volume(&v.drive) != v.drive)
            || data.points.iter().any(|p| {
                p.drive.is_empty()
                    || volume(&p.drive) != p.drive
                    || p.total == 0
                    || p.free > p.total
            })
            || data.readings.iter().any(|r| !bounded(&r.path, &r.label))
            || data
                .receipts
                .iter()
                .any(|r| !bounded(&r.path, &r.label) || r.cleared == 0)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid SpaceClarity storage history",
            ));
        }
        Ok(data)
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let payload = storage::encode(self, KIND, LIMIT)?;
        storage::atomic_write(path, &payload, true)
    }

    // One writer may be the tray instance and another the elevated window.
    // Apply only this operation to the latest committed state. Merging snapshots
    // would bring back records another window has cleared or allowed to expire.
    fn transact(dir: &Path, edit: impl FnOnce(&mut Self) -> bool) -> io::Result<Self> {
        storage::settings_transaction(dir, || {
            let path = dir.join("history.axn2");
            let mut current = Self::load(&path)?;
            // Opening the journal can itself expire data. Avoid creating an
            // empty file or rewriting an unchanged journal just to read it.
            let previous = current.prune_state();
            let edited = edit(&mut current);
            current.prune(now());
            if edited || previous != current.prune_state() {
                current.save(&path)?;
            }
            Ok(current)
        })
    }

    fn prune_state(&self) -> (usize, usize, usize, usize, bool) {
        (
            self.points.len(),
            self.readings.len(),
            self.receipts.len(),
            self.volumes.len(),
            self.periodic,
        )
    }

    fn prune(&mut self, at: u64) {
        if self.days == 0 {
            *self = Self {
                days: 0,
                ..Self::default()
            };
            return;
        }
        let since = at.saturating_sub(u64::from(self.days) * DAY);
        let current = |t| (since..=at).contains(&t);
        self.points.retain(|p| current(p.at));
        self.readings.retain(|r| current(r.at));
        self.receipts.retain(|r| current(r.at));
        self.points.sort_by_key(|p| p.at);
        self.readings.sort_by_key(|r| r.at);
        self.receipts.sort_by_key(|r| r.at);
        // Keep fine resolution for the latest week and the closing observation
        // per UTC day thereafter. Coalesce same-second captures for each drive.
        let mut seen = HashSet::new();
        self.points.reverse();
        self.points.retain(|p| {
            seen.insert((
                p.drive.clone(),
                if at - p.at > 7 * DAY {
                    p.at / DAY * DAY
                } else {
                    p.at
                },
            ))
        });
        self.points.reverse();
        let mut latest = HashSet::new();
        self.receipts.reverse();
        self.receipts
            .retain(|r| latest.insert(r.path.to_lowercase()));
        self.receipts.reverse();
        keep_latest(&mut self.points, MAX_POINTS);
        keep_latest(&mut self.readings, MAX_READINGS);
        keep_latest(&mut self.receipts, MAX_RECEIPTS);
        // A serial number identifies a volume. Retain it only while it can
        // disambiguate observations or receipts that still exist.
        let live: HashSet<_> = self
            .points
            .iter()
            .map(|p| p.drive.to_ascii_uppercase())
            .chain(
                self.readings
                    .iter()
                    .map(|r| volume(&r.path).to_ascii_uppercase()),
            )
            .chain(
                self.receipts
                    .iter()
                    .map(|r| volume(&r.path).to_ascii_uppercase()),
            )
            .collect();
        self.volumes
            .retain(|v| live.contains(&v.drive.to_ascii_uppercase()));
    }

    fn observe_drive(&mut self, at: u64, drive: &str, serial: u32, free: u64, total: u64) {
        if total == 0 || free > total || drive.is_empty() {
            return;
        }
        if let Some(known) = self.volumes.iter_mut().find(|v| v.drive == drive) {
            // Drive letters can be reassigned. Do not project growth across volume
            // replacements or capacity changes, including partition resizing.
            if known.serial != serial
                || self
                    .points
                    .iter()
                    .rev()
                    .find(|p| p.drive == drive)
                    .is_some_and(|p| p.total != total)
            {
                self.points.retain(|p| p.drive != drive);
                self.readings
                    .retain(|r| !volume(&r.path).eq_ignore_ascii_case(drive));
                self.receipts
                    .retain(|r| !volume(&r.path).eq_ignore_ascii_case(drive));
                known.serial = serial;
            }
        } else {
            self.volumes.push(Volume {
                drive: drive.to_owned(),
                serial,
            });
        }
        self.points.push(Point {
            at,
            drive: drive.to_owned(),
            free,
            total,
        });
    }
}

#[cfg(windows)]
fn serial(root: &Path) -> Option<u32> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;
    let root: Vec<u16> = root.as_os_str().encode_wide().chain([0]).collect();
    let mut serial = 0;
    // The root is a NUL-terminated local volume path from the platform API.
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            null_mut(),
            0,
            &mut serial,
            null_mut(),
            null_mut(),
            null_mut(),
            0,
        )
    };
    (ok != 0).then_some(serial)
}

#[cfg(not(windows))]
fn serial(_: &Path) -> Option<u32> {
    Some(0)
}

struct DriveSample {
    drive: String,
    serial: u32,
    free: u64,
    total: u64,
}

pub struct History {
    data: Journal,
    file: Option<PathBuf>,
    demo: bool,
    system: String,
    selected: String,
    pub error: String,
}

impl History {
    pub fn open(demo: bool, standalone: bool) -> Self {
        let system = if demo {
            "C:".to_owned()
        } else {
            volume(&platform::system_drive().to_string_lossy()).to_ascii_uppercase()
        };
        let mut history = Self {
            data: Journal::default(),
            file: None,
            demo: demo && !standalone,
            selected: system.clone(),
            system,
            error: String::new(),
        };
        if standalone {
            return history;
        }
        if demo {
            history.data = demo::sample(now());
        } else {
            let loaded = storage::in_user_scope(|| {
                let dir = storage::app_dir()?;
                let file = dir.join("history.axn2");
                Journal::transact(&dir, |_| false).map(|data| (file, data))
            });
            match loaded {
                Ok((file, data)) => {
                    history.file = Some(file);
                    history.data = data;
                }
                Err(e) => {
                    history.error =
                        format!("History could not be opened. Original file preserved. {e}")
                }
            }
        }
        history
    }

    pub fn writable(&self) -> bool {
        self.demo || self.file.is_some()
    }
    pub fn retention(&self) -> u32 {
        self.data.days
    }
    pub fn periodic(&self) -> bool {
        self.data.periodic && self.enabled() && !self.demo
    }
    fn enabled(&self) -> bool {
        self.writable() && self.retention() != 0
    }
    pub fn drive(&self) -> String {
        self.selected.clone()
    }
    pub fn drives(&self) -> Vec<String> {
        let mut drives = vec![self.system.clone()];
        for p in &self.data.points {
            if !drives.contains(&p.drive) {
                drives.push(p.drive.clone());
            }
        }
        drives[1..].sort();
        drives
    }

    pub fn select_drive(&mut self, index: usize) {
        if let Some(drive) = self.drives().get(index) {
            self.selected = drive.clone();
        }
    }

    fn update(&mut self, edit: impl FnOnce(&mut Journal) -> bool) {
        if let Some(path) = &self.file {
            // Revalidate the account and cached path before every transaction.
            let saved = storage::in_user_scope(|| {
                let dir = storage::app_dir()?;
                if dir.join("history.axn2") != *path {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "The history folder changed. Reopen SpaceClarity.",
                    ));
                }
                Journal::transact(&dir, edit)
            });
            match saved {
                Ok(data) => {
                    self.data = data;
                    self.error.clear();
                }
                Err(e) => {
                    self.error = format!("History changes could not be saved. {e}");
                    return;
                }
            }
        } else if self.demo {
            edit(&mut self.data);
            self.data.prune(now());
        }
        if !self.drives().contains(&self.selected) {
            self.selected = self.system.clone();
        }
    }

    pub fn set_retention(&mut self, days: u32) {
        if self.writable() && PERIODS.contains(&days) {
            self.update(|data| {
                // An extension must not resurrect readings that had already
                // expired under the old period while both windows were open.
                if days > data.days {
                    data.prune(now());
                }
                data.days = days;
                true
            });
        }
    }

    pub fn set_periodic(&mut self, enabled: bool) {
        if self.writable() {
            self.update(|data| {
                if data.days == 0 {
                    return false;
                }
                data.periodic = enabled;
                true
            });
        }
    }

    pub fn clear(&mut self) {
        self.update(|data| {
            *data = Journal {
                days: data.days,
                periodic: data.periodic,
                ..Journal::default()
            };
            true
        });
    }

    fn capture(&self, system_reading: Option<(u64, u64)>) -> Vec<DriveSample> {
        if self.demo {
            let (free, total) = system_reading
                .or_else(|| {
                    self.data
                        .points
                        .iter()
                        .rev()
                        .find(|p| p.drive == self.system)
                        .map(|p| (p.free, p.total))
                })
                .unwrap_or((14 << 30, 256 << 30));
            return vec![
                DriveSample {
                    drive: "C:".into(),
                    serial: 1,
                    free,
                    total,
                },
                DriveSample {
                    drive: "D:".into(),
                    serial: 2,
                    free: 212 << 30,
                    total: 960 << 30,
                },
            ];
        }
        let mut samples = Vec::new();
        for root in platform::drives()
            .into_iter()
            .filter(|root| platform::local_capacity_drive(root))
        {
            let drive = volume(&root.to_string_lossy()).to_ascii_uppercase();
            let reading = if drive == self.system {
                system_reading
            } else {
                None
            }
            .or_else(|| platform::disk_space(&root).ok());
            if let (Some((free, total)), Some(serial)) = (reading, serial(&root)) {
                samples.push(DriveSample {
                    drive,
                    serial,
                    free,
                    total,
                });
            }
        }
        samples
    }

    fn recording_enabled(&mut self) -> bool {
        // A peer may have re-enabled history since this window last recorded.
        // Check before skipping the event, without probing drives while off.
        if self.file.is_some() && self.retention() == 0 {
            self.update(|_| false);
        }
        self.enabled()
    }

    fn record(
        &mut self,
        space: Option<(u64, u64)>,
        periodic: bool,
        append: impl FnOnce(&mut Journal, u64),
    ) {
        if !self.recording_enabled() {
            return;
        }
        // Drive queries can block. Obtain readings before taking the account
        // lock, then check the latest recording policy inside the transaction.
        let at = now();
        let samples = self.capture(space);
        self.update(|data| {
            if data.days == 0 || (periodic && !data.periodic) {
                return false;
            }
            for sample in samples {
                data.observe_drive(at, &sample.drive, sample.serial, sample.free, sample.total);
            }
            append(data, at);
            true
        });
    }

    pub fn record_capacity(&mut self, space: Option<(u64, u64)>) {
        self.record(space, !self.demo, |_, _| {});
    }

    pub fn record_scan(&mut self, report: &Report, space: Option<(u64, u64)>) {
        self.record(space, false, |data, at| {
            let mut rows: Vec<_> = report
                .findings
                .iter()
                .filter(|item| bounded(&item.path, &item.label))
                .collect();
            // Prioritise recently cleared locations even if their new size is small.
            let tracked: HashSet<_> = data
                .receipts
                .iter()
                .map(|r| r.path.to_lowercase())
                .collect();
            rows.sort_by_cached_key(|r| {
                (
                    !tracked.contains(&r.path.to_lowercase()),
                    std::cmp::Reverse(r.bytes),
                )
            });
            data.readings
                .extend(rows.into_iter().take(PER_SCAN).map(|r| Reading {
                    at,
                    path: r.path.clone(),
                    label: r.label.clone(),
                    bytes: r.bytes,
                    mapped: false,
                }));
        });
    }

    pub fn record_map(&mut self, map: &SpaceMap) {
        if map.truncated || !self.recording_enabled() {
            return;
        }
        let root = map.root.trim_end_matches(['\\', '/']);
        let mut rows = BTreeMap::new();
        for folder in &map.folders {
            let Some(name) = folder
                .path
                .strip_prefix(root)
                .and_then(|s| s.strip_prefix(['\\', '/']))
            else {
                continue;
            };
            if name.is_empty() || name.contains(['\\', '/']) || !bounded(&folder.path, name) {
                continue;
            }
            rows.insert((folder.bytes, &folder.path), name);
            if rows.len() > PER_MAP {
                rows.pop_first();
            }
        }
        self.record(None, false, |data, at| {
            data.readings
                .extend(rows.into_iter().map(|((bytes, path), label)| Reading {
                    at,
                    path: path.clone(),
                    label: label.to_owned(),
                    bytes,
                    mapped: true,
                }));
        });
    }

    pub fn record_cleanup(&mut self, recovered: &[Recovery], space: Option<(u64, u64)>) {
        self.record(space, false, |data, _| {
            // The receipt is based on confirmed permanent removals only. Exclude the
            // system-wide Recycle Bin because it cannot be attributed to one drive.
            data.receipts.extend(
                recovered
                    .iter()
                    .filter(|r| r.cleared > 0 && bounded(&r.path, &r.label))
                    .cloned(),
            );
        });
    }
}
