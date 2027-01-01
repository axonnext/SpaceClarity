//! Read-only storage evidence. A history path is never opened or passed to the
//! cleanup engine. A scan only looks whether the place is still there. Only
//! live observations enter the local journal.
use crate::Core::now;
use crate::Core::{
    catalog::{LeftOut, MAX_LEFT_OUT},
    engine::Finding,
    platform,
    spacemap::{SpaceMap, safe_display},
    storage::{self, Report},
    threads::{self, Medium},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::mpsc,
};

mod analysis;
mod branches;
use crate::Core::health;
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
const MAX_LISTINGS: usize = 27;
const MAX_NAMES: usize = 512;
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
    /// The label is a name found on disk or in a Steam manifest, never
    /// interface text. Older histories omit it. See `literal_label`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    literal: bool,
}

/// The folders directly in a drive when it was last mapped, by name. One that
/// isn't among them was made since then.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Listing {
    at: u64,
    root: String,
    names: Vec<String>,
}

/// The name of an entry directly in `root`, as it is shown and in small
/// letters. `root` is, too, and has no separator at its end.
fn directly_in(root: &str, path: &str) -> Option<String> {
    let path = safe_display(path).to_lowercase();
    let name = path.strip_prefix(root)?.strip_prefix(['\\', '/'])?;
    (!name.is_empty() && !name.contains(['\\', '/'])).then(|| name.to_owned())
}

/// One spelling for a path, however it is written or shown.
fn plain(path: &str) -> String {
    let path = safe_display(path).to_lowercase().replace('\\', "/");
    path.trim_end_matches('/').to_owned()
}

/// Whether a path is this folder or is in it. Both are `plain`.
fn within(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// A place in the history, and whether something was in it.
struct Seen<'a> {
    at: u64,
    filled: bool,
    path: &'a str,
    label: &'a str,
    literal: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recovery {
    at: u64,
    path: String,
    label: String,
    cleared: u64,
    remaining: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    literal: bool,
}

impl Recovery {
    pub fn new(row: &Finding, bytes: u64) -> Self {
        Self {
            at: now(),
            path: row.rule.path.to_string_lossy().into_owned(),
            label: row.rule.label.clone(),
            cleared: bytes.min(row.bytes),
            remaining: row.bytes.saturating_sub(bytes),
            literal: row.rule.literal_label(),
        }
    }
}

/// Histories written before 0.15.0 do not mark literal names. A download or an
/// app folder is labelled with its own name, the last part of its path. No
/// interface label equals the last part of its path.
fn literal_label(flagged: bool, label: &str, path: &str) -> bool {
    flagged
        || path
            .trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .is_some_and(|leaf| leaf == label)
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
    /// Histories from 0.18.7 and earlier have none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    listings: Vec<Listing>,
    /// Folders that Settings left out of the last map of each drive, `plain`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excluded: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    frames: Vec<branches::Frame>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    devices: Vec<health::Device>,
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
            listings: vec![],
            excluded: vec![],
            frames: vec![],
            devices: vec![],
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
    fn validated(mut data: Self) -> io::Result<Self> {
        if data.schema != 1
            || !PERIODS.contains(&data.days)
            || data.points.len() > MAX_POINTS
            || data.readings.len() > MAX_READINGS
            || data.receipts.len() > MAX_RECEIPTS
            || !branches::valid(&data.frames)
            || !health::valid(&data.devices)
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
            || data.listings.len() > MAX_LISTINGS
            || data.listings.iter().any(|l| {
                l.names.len() > MAX_NAMES || l.names.iter().any(|name| !bounded(&l.root, name))
            })
            || data.excluded.len() > MAX_LISTINGS * MAX_LEFT_OUT
            || data.excluded.iter().any(|folder| !bounded(folder, ""))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid SpaceClarity storage history",
            ));
        }
        // A location is found again by its path.
        let readings = data.readings.iter_mut().map(|r| &mut r.path);
        let receipts = data.receipts.iter_mut().map(|r| &mut r.path);
        readings.chain(receipts).for_each(storage::native_location);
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
            // A history an earlier version kept moves here later. Starting a
            // new one now would stop it, so this session's records stay in memory.
            if (edited || previous != current.prune_state())
                && !storage::held_back(dir, "history.axn2")?
            {
                current.save(&path)?;
            }
            Ok(current)
        })
    }

    /// The last thing known of each place that a scan measured or a cleanup
    /// cleared.
    fn last_seen(&self) -> BTreeMap<String, Seen<'_>> {
        let mut last = BTreeMap::new();
        for r in self.readings.iter().filter(|r| !r.mapped) {
            let seen = Seen {
                at: r.at,
                filled: r.bytes > 0,
                path: &r.path,
                label: &r.label,
                literal: r.literal,
            };
            last.insert(r.path.to_lowercase(), seen);
        }
        for r in &self.receipts {
            let key = r.path.to_lowercase();
            if last.get(&key).is_none_or(|seen: &Seen| seen.at <= r.at) {
                let seen = Seen {
                    at: r.at,
                    filled: true,
                    path: &r.path,
                    label: &r.label,
                    literal: r.literal,
                };
                last.insert(key, seen);
            }
        }
        last
    }

    /// A reading of nothing for each of these places that had something the
    /// last time, or was cleared since. One is enough while it stays empty.
    fn emptied(&self, empty: &HashSet<String>) -> Vec<Reading> {
        (self.last_seen().into_iter())
            .filter(|(key, seen)| seen.filled && empty.contains(key))
            .map(|(_, seen)| Reading {
                at: 0,
                path: seen.path.to_owned(),
                label: seen.label.to_owned(),
                bytes: 0,
                mapped: false,
                literal: seen.literal,
            })
            .collect()
    }

    /// A folder that Settings leaves out since the last map of this drive, or
    /// doesn't any more, makes the ones around it smaller or bigger. Nothing
    /// was deleted or added, so what is known of all these begins again.
    fn follow_exclusions(&mut self, root: &str, now: Vec<String>) {
        let known = std::mem::take(&mut self.excluded).into_iter();
        let (before, others): (Vec<_>, Vec<_>) = known.partition(|folder| within(folder, root));
        let left = before.iter().filter(|folder| !now.contains(folder));
        let new = now.iter().filter(|folder| !before.contains(folder));
        let changed: Vec<&String> = left.chain(new).collect();
        if !changed.is_empty() {
            let around = |path: &str| {
                let path = plain(path);
                let mut changed = changed.iter();
                changed.any(|folder| within(&path, folder) || within(folder, &path))
            };
            self.readings.retain(|r| !r.mapped || !around(&r.path));
            for frame in &mut self.frames {
                frame.nodes.retain(|node| !around(&node.path));
            }
        }
        self.excluded = others;
        self.excluded.extend(now);
    }

    /// What changed in a drive's folders since the map before this one.
    /// `names` are all that are there now, whether they were measured or not.
    fn follow_folders(&mut self, at: u64, root: &str, names: Vec<String>, rows: &mut Vec<Reading>) {
        let before = (self.listings.iter())
            .position(|listing| listing.root == root)
            .map(|place| self.listings.remove(place));
        let mut last = BTreeMap::new();
        for r in self.readings.iter().filter(|r| r.mapped) {
            if let Some(name) = directly_in(root, &r.path) {
                last.insert(name, r);
            }
        }
        // Not there at the time of the last map.
        let mut made = Vec::new();
        if let Some(before) = before {
            for row in rows.iter().filter(|row| row.bytes > 0) {
                if directly_in(root, &row.path).is_some_and(|name| {
                    !before.names.contains(&name)
                        && last.get(&name).is_none_or(|r| r.at < before.at)
                }) {
                    made.push(Reading {
                        at: before.at,
                        bytes: 0,
                        ..row.clone()
                    });
                }
            }
        }
        // Not there any more.
        let here: HashSet<_> = names.iter().collect();
        for r in last.into_iter().filter(|(name, _)| !here.contains(name)) {
            if r.1.bytes > 0 {
                rows.push(Reading {
                    bytes: 0,
                    ..r.1.clone()
                });
            }
        }
        self.readings.extend(made);
        if names.len() <= MAX_NAMES && names.iter().all(|name| bounded(root, name)) {
            self.listings.push(Listing {
                at,
                root: root.to_owned(),
                names,
            });
            keep_latest(&mut self.listings, MAX_LISTINGS);
        }
    }

    fn prune_state(&self) -> (usize, usize, usize, usize, usize, usize, usize, bool) {
        (
            self.points.len(),
            self.readings.len(),
            self.receipts.len(),
            self.volumes.len(),
            self.listings.len(),
            self.frames.len(),
            self.devices.iter().map(|d| d.count()).sum(),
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
        branches::prune(&mut self.frames, since, at);
        health::prune(&mut self.devices, since, at);
        self.points.retain(|p| current(p.at));
        self.readings.retain(|r| current(r.at));
        self.receipts.retain(|r| current(r.at));
        self.listings.retain(|l| current(l.at));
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
            .chain(
                self.listings
                    .iter()
                    .map(|l| volume(&l.root).to_ascii_uppercase()),
            )
            .chain(
                self.frames
                    .iter()
                    .map(|f| volume(&f.root).to_ascii_uppercase()),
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
                self.listings
                    .retain(|l| !volume(&l.root).eq_ignore_ascii_case(drive));
                self.frames
                    .retain(|f| !volume(&f.root).eq_ignore_ascii_case(drive));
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

// Every local drive with a capacity reading. Some drives answer slowly, so
// this never runs on the UI thread for a saved history.
fn drive_samples(system: &str, system_reading: Option<(u64, u64)>) -> Vec<DriveSample> {
    let roots: Vec<_> = platform::drives()
        .into_iter()
        .filter(|root| platform::local_capacity_drive(root))
        .collect();
    // Each drive has a lane of its own, so they all wake up together.
    let lanes = vec![Medium::Other; roots.len()];
    let sample = |index: usize| {
        let root = &roots[index];
        let drive = volume(&root.to_string_lossy()).to_ascii_uppercase();
        let reading = if drive == system {
            system_reading
        } else {
            None
        }
        .or_else(|| platform::disk_space(root).ok());
        let ((free, total), serial) = reading.zip(serial(root))?;
        Some(DriveSample {
            drive,
            serial,
            free,
            total,
        })
    };
    threads::map_lanes(lanes, roots.len(), |index| index, sample)
        .into_iter()
        .flatten()
        .collect()
}

// Revalidate the account and cached path before every transaction.
fn commit(path: &Path, edit: impl FnOnce(&mut Journal) -> bool) -> io::Result<Journal> {
    storage::in_user_scope(|| {
        let dir = storage::app_dir()?;
        if dir.join("history.axn2") != path {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "The history folder changed. Reopen SpaceClarity.",
            ));
        }
        Journal::transact(&dir, edit)
    })
}

type Job = Box<dyn FnOnce() -> io::Result<Journal> + Send>;

/// Changes to the history file run on one background thread, one at a time
/// and in the order they were made, so a busy account lock or a slow drive
/// never holds up the window. `History::poll` applies the results.
struct Queue {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<io::Result<Journal>>,
    pending: usize,
    /// The latest committed state, shown once no change is still waiting.
    latest: Option<Journal>,
}

impl Queue {
    fn start() -> io::Result<Self> {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, done) = mpsc::channel();
        std::thread::Builder::new()
            .name("history".into())
            .spawn(move || {
                for job in inbox {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                        .unwrap_or_else(|_| Err(io::Error::other("History update stopped")));
                    if outbox.send(result).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            jobs,
            done,
            pending: 0,
            latest: None,
        })
    }
}

/// Settings this window has asked for but the history file may not hold yet.
#[derive(Default)]
struct Requested {
    days: Option<u32>,
    periodic: Option<bool>,
}

pub struct History {
    data: Journal,
    file: Option<PathBuf>,
    demo: bool,
    system: String,
    selected: String,
    pub error: String,
    queue: Option<Queue>,
    requested: Requested,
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
            queue: None,
            requested: Requested::default(),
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
                    // Without a background thread, changes are saved directly.
                    history.queue = Queue::start().ok();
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
        self.requested.days.unwrap_or(self.data.days)
    }
    pub fn periodic(&self) -> bool {
        self.requested.periodic.unwrap_or(self.data.periodic) && self.enabled() && !self.demo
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

    fn update(&mut self, edit: impl FnOnce(&mut Journal) -> bool + Send + 'static) {
        if let Some(path) = self.file.clone() {
            self.submit(Box::new(move || commit(&path, edit)));
        } else if self.demo {
            edit(&mut self.data);
            self.data.prune(now());
            self.keep_selection();
        }
    }

    // Queue a change to the history file, or save it at once if there is no
    // background thread.
    fn submit(&mut self, job: Job) {
        let job = match &mut self.queue {
            Some(queue) => match queue.jobs.send(job) {
                Ok(()) => {
                    queue.pending += 1;
                    return;
                }
                Err(mpsc::SendError(job)) => job,
            },
            None => job,
        };
        self.queue = None;
        self.requested = Requested::default();
        let result = job();
        self.apply(result);
        self.keep_selection();
    }

    fn apply(&mut self, result: io::Result<Journal>) {
        match result {
            Ok(data) => {
                self.data = data;
                self.error.clear();
            }
            Err(e) => self.error = format!("History changes could not be saved. {e}"),
        }
    }

    fn keep_selection(&mut self) {
        if !self.drives().contains(&self.selected) {
            self.selected = self.system.clone();
        }
    }

    /// Apply changes the background thread has finished saving. Returns
    /// whether anything shown from the history may have changed.
    pub fn poll(&mut self) -> bool {
        let Some(queue) = &mut self.queue else {
            return false;
        };
        let mut changed = false;
        while let Ok(result) = queue.done.try_recv() {
            queue.pending = queue.pending.saturating_sub(1);
            changed = true;
            match result {
                Ok(data) => {
                    queue.latest = Some(data);
                    self.error.clear();
                }
                Err(e) => self.error = format!("History changes could not be saved. {e}"),
            }
        }
        // Never show a state older than a change that is still waiting.
        if queue.pending > 0 {
            return changed;
        }
        if let Some(data) = queue.latest.take() {
            self.data = data;
        }
        self.requested = Requested::default();
        self.keep_selection();
        changed
    }

    /// Whether a change is still waiting to be saved.
    pub fn saving(&self) -> bool {
        self.queue.as_ref().is_some_and(|queue| queue.pending > 0)
    }

    /// Wait for every queued change and apply the result.
    #[cfg(test)]
    pub(crate) fn settle(&mut self) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        self.poll();
        while self.saving() {
            assert!(
                std::time::Instant::now() < deadline,
                "history did not settle"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
            self.poll();
        }
    }

    pub fn set_retention(&mut self, days: u32) {
        if self.writable() && PERIODS.contains(&days) {
            self.update(move |data| {
                // An extension must not resurrect readings that had already
                // expired under the old period while both windows were open.
                if days > data.days {
                    data.prune(now());
                }
                data.days = days;
                true
            });
            // Show the choice while it waits to be saved.
            if self.saving() {
                self.requested.days = Some(days);
            }
        }
    }

    pub fn set_periodic(&mut self, enabled: bool) {
        if self.writable() {
            self.update(move |data| {
                if data.days == 0 {
                    return false;
                }
                data.periodic = enabled;
                true
            });
            if self.saving() {
                self.requested.periodic = Some(enabled);
            }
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

    fn demo_samples(&self, system_reading: Option<(u64, u64)>) -> Vec<DriveSample> {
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
        vec![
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
        ]
    }

    fn record(
        &mut self,
        space: Option<(u64, u64)>,
        periodic: bool,
        append: impl FnOnce(&mut Journal, u64) + Send + 'static,
    ) {
        // The latest recording policy is checked inside the transaction.
        let observe = move |data: &mut Journal, at: u64, samples: Vec<DriveSample>| {
            if data.days == 0 || (periodic && !data.periodic) {
                return false;
            }
            for sample in samples {
                data.observe_drive(at, &sample.drive, sample.serial, sample.free, sample.total);
            }
            append(data, at);
            true
        };
        if self.demo {
            if self.enabled() {
                let (at, samples) = (now(), self.demo_samples(space));
                self.update(move |data| observe(data, at, samples));
            }
            return;
        }
        let Some(path) = self.file.clone() else {
            return;
        };
        // A peer may have turned history back on since this window last
        // read it. Check before probing any drive while it is off.
        let check = self.retention() == 0;
        let system = self.system.clone();
        self.submit(Box::new(move || {
            if check {
                let current = commit(&path, |_| false)?;
                if current.days == 0 {
                    return Ok(current);
                }
            }
            // Drive queries can block. Obtain readings before taking the
            // account lock.
            let at = now();
            let samples = drive_samples(&system, space);
            commit(&path, move |data| observe(data, at, samples))
        }));
    }

    pub(crate) fn devices(&self) -> &[health::Device] {
        &self.data.devices
    }

    pub(crate) fn set_tbw(&mut self, key: String, tbw: u32) {
        if !self.enabled() || tbw > health::MAX_TBW {
            return;
        }
        self.update(move |data| {
            let Some(d) = data.devices.iter_mut().find(|d| d.id == key) else {
                return false;
            };
            d.tbw = tbw;
            true
        });
    }

    // Read-only queries run outside the account lock. Recheck retention
    // under that lock in case another window has disabled history.
    pub(crate) fn sample_health(&mut self) {
        if !self.enabled() || self.demo || self.saving() {
            return;
        }
        let Some(path) = self.file.clone() else {
            return;
        };
        self.submit(Box::new(move || {
            let samples = health::sample(now());
            commit(&path, move |data| {
                if data.days == 0 || samples.is_empty() {
                    return false;
                }
                health::merge(&mut data.devices, samples);
                true
            })
        }));
    }

    pub fn record_capacity(&mut self, space: Option<(u64, u64)>) {
        self.record(space, !self.demo, |_, _| {});
    }

    /// Where something was the last time, or was cleared since. A scan that
    /// doesn't find the place any more says so.
    pub fn places(&self) -> Vec<PathBuf> {
        (self.data.last_seen().into_values())
            .filter_map(|seen| seen.filled.then(|| PathBuf::from(seen.path)))
            .collect()
    }

    /// `empty` are the places that were checked and have nothing to clean.
    /// Those in `without` weren't checked, and won't be.
    pub(crate) fn record_scan(
        &mut self,
        report: &Report,
        empty: &[PathBuf],
        without: LeftOut,
        space: Option<(u64, u64)>,
    ) {
        let mut rows: Vec<_> = report
            .findings
            .iter()
            .filter(|item| bounded(&item.path, &item.label))
            .map(|r| Reading {
                at: 0,
                path: r.path.clone(),
                label: r.label.clone(),
                bytes: r.bytes,
                mapped: false,
                literal: crate::Core::catalog::literal_group(&r.group),
            })
            .collect();
        let empty: HashSet<_> = empty
            .iter()
            .map(|path| path.to_string_lossy().to_lowercase())
            .collect();
        self.record(space, false, move |data, at| {
            let left_out = |r: &Recovery| without.covers(Path::new(&r.path));
            data.receipts.retain(|r| !left_out(r));
            rows.extend(data.emptied(&empty));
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
            data.readings.extend(
                rows.into_iter()
                    .take(PER_SCAN)
                    .map(|reading| Reading { at, ..reading }),
            );
        });
    }

    pub fn record_map(&mut self, map: &SpaceMap) {
        // A folder that contains an entry the map could not read is left out.
        // Recording it would show lost access as a deletion and regained
        // access as growth. Other folders in the same map are still recorded.
        if map.truncated || !map.gaps_located() || !self.writable() {
            return;
        }
        let gaps = map.gaps();
        let root = map.root.trim_end_matches(['\\', '/']);
        let shown = safe_display(root).to_lowercase();
        // Something unknown directly in the drive could be any of its folders.
        let mut names = Some(Vec::new());
        for path in map.unread() {
            match directly_in(&shown, path) {
                Some(name) => names.iter_mut().for_each(|names| names.push(name.clone())),
                None if safe_display(path)
                    .trim_end_matches(['\\', '/'])
                    .to_lowercase()
                    == shown =>
                {
                    names = None;
                }
                None => (),
            }
        }
        // These are still there, whatever is in them.
        let drive = plain(root);
        let excluded = map.coverage.excluded.iter().map(|folder| plain(folder));
        let excluded: Vec<_> = excluded
            .filter(|folder| within(folder, &drive) && *folder != drive && bounded(folder, ""))
            .collect();
        if let Some(names) = &mut names {
            let inside = excluded.iter().map(|folder| &folder[drive.len() + 1..]);
            names.extend(inside.filter(|name| !name.contains('/')).map(str::to_owned));
        }
        let mut rows = BTreeMap::new();
        for folder in &map.folders {
            let Some(name) = folder
                .path
                .strip_prefix(root)
                .and_then(|s| s.strip_prefix(['\\', '/']))
            else {
                continue;
            };
            if name.is_empty() || name.contains(['\\', '/']) {
                continue;
            }
            if let Some(names) = &mut names {
                names.push(safe_display(name).to_lowercase());
            }
            if !bounded(&folder.path, name) || gaps.contains(&folder.path) {
                continue;
            }
            rows.insert((folder.bytes, &folder.path), name);
            if rows.len() > PER_MAP {
                rows.pop_first();
            }
        }
        let mut rows: Vec<_> = rows
            .into_iter()
            .map(|((bytes, path), label)| Reading {
                at: 0,
                path: path.clone(),
                label: label.to_owned(),
                bytes,
                mapped: true,
                // A Disk Atlas folder is always labelled with its own name.
                literal: true,
            })
            .collect();
        let mut frame = branches::Frame::collect(map, &rows);
        self.record(None, false, move |data, at| {
            data.follow_exclusions(&drive, excluded);
            if !frame.nodes.is_empty() && bounded(&frame.root, "") {
                frame.at = at;
                data.frames
                    .retain(|f| f.at != at || !f.root.eq_ignore_ascii_case(&frame.root));
                data.frames.push(frame);
            }
            if let Some(mut names) = names {
                names.sort_unstable();
                names.dedup();
                data.follow_folders(at, &shown, names, &mut rows);
            }
            data.readings
                .extend(rows.into_iter().map(|reading| Reading { at, ..reading }));
        });
    }

    pub fn record_cleanup(&mut self, recovered: &[Recovery], space: Option<(u64, u64)>) {
        // The receipt is based on confirmed permanent removals only. Exclude the
        // system-wide Recycle Bin because it cannot be attributed to one drive.
        let receipts: Vec<_> = recovered
            .iter()
            .filter(|r| r.cleared > 0 && bounded(&r.path, &r.label))
            .cloned()
            .collect();
        self.record(space, false, move |data, _| data.receipts.extend(receipts));
    }
}
