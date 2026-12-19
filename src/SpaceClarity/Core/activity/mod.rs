//! Read-only observation. Process counters include non-disk I/O. Neither the
//! counters nor an installation label are evidence of who changed a path.
mod inventory;
#[cfg(windows)]
mod native;

use serde::{Deserialize, Serialize};
use std::{
    cmp::Reverse,
    collections::HashMap,
    io,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const TICK: Duration = Duration::from_secs(2);
const DIRECTORY_TICK: Duration = Duration::from_secs(10);
const HISTORY: usize = 12;
const MAX_ROWS: usize = 160;
const MAX_PATH: usize = 1024;
const MAX_LABEL: usize = 80;
pub(crate) const DOC_TYPE: &str = "spaceclarity/installations";
const FILE_NAME: &str = "installations.axn2";
// Include the newlines and indentation of installation detail records.
pub(crate) const DOC_LIMIT: usize = 5 << 20;
/// AXON values the reader accepts in this document. The most a valid
/// history can hold, 12 sessions with every permitted detail and changed
/// folder, is about 363,500 values, whatever its layout. A saved history
/// stops at the byte limit first, near 230,000. Every other document keeps
/// the general limit.
pub(crate) const DOC_VALUES: usize = 512 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcessWrite {
    pub label: String,
    pub pid: u32,
    pub bytes: u64,
    pub bytes_per_second: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocationChange {
    pub label: String,
    pub path: String,
    /// Logical lengths of comparable files, never physical space estimates.
    pub before: u64,
    pub after: u64,
    pub added: u64,
    pub modified: u64,
    pub removed: u64,
    pub uncertain: u64,
    pub complete: bool,
}

impl LocationChange {
    pub fn delta(&self) -> i128 {
        i128::from(self.after) - i128::from(self.before)
    }
}

/// A diagnostic is only display data. Neither a PID nor a location here
/// authorizes a process or file operation. Stage 1 is the earlier reading.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub group: String,
    pub location: String,
    pub reason: String,
    pub code: Option<i32>,
    pub stage: u8,
    pub pid: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub observations: Vec<Observation>,
    /// Timestamp of the folder comparison, independent of the faster process timer.
    pub folder_sampled: Option<u64>,
    pub free: Option<u64>,
    pub total: Option<u64>,
    pub interval_ms: u64,
    pub folder_interval_ms: u64,
    pub processes: Vec<ProcessWrite>,
    pub locations: Vec<LocationChange>,
    pub unreadable_processes: u64,
    pub process_partial: bool,
    pub process_batched: bool,
    pub partial: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallReport {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub observations: Vec<Observation>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub details_limited: bool,
    pub label: String,
    pub started: u64,
    pub finished: u64,
    pub before_free: Option<u64>,
    pub after_free: Option<u64>,
    pub locations: Vec<LocationChange>,
    pub partial: bool,
    pub simulated: bool,
}

#[derive(Debug)]
pub enum TrackEvent {
    Running,
    Comparing {
        restart: bool,
    },
    /// A failed history save does not discard the measurements.
    Complete(InstallReport, Option<String>),
    Failed(String),
}

type ProcessKey = (u32, u64); // PID and process creation time, never PID alone.
#[derive(Default)]
struct Counters {
    rows: HashMap<ProcessKey, (String, u64)>,
    unreadable: u64,
    partial: bool,
    batched: bool,
    failures: Vec<(u32, String, ProcessError)>,
    listing_error: Option<ProcessError>,
}

// Capture Windows errors immediately, before dropping the handle. Process
// snapshots never become installation history, cleanup targets or commands.
type ProcessError = (&'static str, Option<i32>);
type ProcessReading = Result<(u64, String, u64), ProcessError>;
type ListedProcess = (u32, String);

fn process_observations(previous: &Counters, current: &Counters) -> Vec<Observation> {
    let mut notes = Vec::new();
    // A write rate needs two readings. Keep them distinct even if the same
    // PID failed twice: the process could have exited and its ID been reused.
    for (stage, sample) in [(2, current), (1, previous)] {
        for (pid, name, (reason, code)) in &sample.failures {
            notes.push(Observation {
                location: crate::Core::spacemap::safe_display(name),
                reason: (*reason).into(),
                code: *code,
                stage,
                pid: Some(*pid),
                ..Default::default()
            });
        }
        let explanation = sample.listing_error.or_else(|| {
            sample.partial.then_some((
                if sample.batched {
                    "Only a group of processes was sampled in this interval."
                } else {
                    "The process list was incomplete."
                },
                None,
            ))
        });
        if let Some((reason, code)) = explanation {
            notes.push(Observation {
                pid: Some(0),
                stage,
                reason: reason.into(),
                code,
                ..Default::default()
            });
        }
    }
    notes
}

// Charge each enumerated record, including a failed query, for its row
// allocation and any retained name. A deferred record keeps the name from
// the original snapshot. It is never queried again just to populate the UI.
const PROCESS_BUDGET: usize = 8 << 20;
const ENTRY_COST: usize = 3 * std::mem::size_of::<(u32, String, ProcessError)>();

#[cfg(test)]
fn collect_counters(
    cancel: &AtomicBool,
    mut next: impl FnMut() -> io::Result<Option<u32>>,
    mut read: impl FnMut(u32) -> Option<(u64, String, u64)>,
    expired: impl FnMut() -> bool,
    remaining: usize,
) -> Counters {
    collect_page(
        cancel,
        || Ok(next()?.map(|pid| (pid, String::new()))),
        |pid| read(pid).ok_or(("Windows could not read the process write counter.", None)),
        expired,
        remaining,
        &mut None,
    )
}

fn collect_page(
    cancel: &AtomicBool,
    mut next: impl FnMut() -> io::Result<Option<ListedProcess>>,
    mut read: impl FnMut(u32) -> ProcessReading,
    mut expired: impl FnMut() -> bool,
    mut remaining: usize,
    pending: &mut Option<ListedProcess>,
) -> Counters {
    // Only a clean end of the snapshot proves it was fully enumerated. Read
    // one entry beyond an exact quota to distinguish exhaustion from clipping.
    let mut sample = Counters {
        partial: true,
        ..Default::default()
    };
    while !cancel.load(Ordering::Acquire) && !expired() {
        let record = match pending.take().map_or_else(&mut next, |id| Ok(Some(id))) {
            Ok(None) => {
                sample.partial = false;
                break;
            }
            Ok(Some(record)) => record,
            Err(error) => {
                sample.listing_error = Some((
                    "Windows could not finish listing processes.",
                    error.raw_os_error(),
                ));
                break;
            }
        };
        let pid = record.0;
        *pending = Some(record);
        let Some(left) = remaining.checked_sub(ENTRY_COST) else {
            break;
        };
        remaining = left;
        if cancel.load(Ordering::Acquire) || expired() {
            break;
        }
        if pid == 0 {
            *pending = None;
            continue;
        }
        match read(pid) {
            Ok((started, name, count)) => {
                let Some(left) = remaining.checked_sub(name.capacity()) else {
                    break;
                };
                remaining = left;
                if sample.rows.try_reserve(1).is_err() {
                    break;
                }
                sample.rows.insert((pid, started), (name, count));
            }
            Err(error) => {
                let Some(left) = remaining.checked_sub(pending.as_ref().unwrap().1.capacity())
                else {
                    break;
                };
                remaining = left;
                if sample.failures.try_reserve(1).is_err() {
                    break;
                }
                let (_, label) = pending.take().unwrap();
                sample.failures.push((pid, label, error));
                sample.unreadable += 1;
            }
        }
        *pending = None;
    }
    sample
}

// When a snapshot is split, take a second reading of each group before
// advancing. Adjacent, disjoint groups would otherwise yield no deltas.
// Never combine readings from different processes that reused a PID.
struct Sampler<I> {
    source: Option<I>,
    pending: Option<ListedProcess>,
    recheck: bool,
}
impl<I> Sampler<I> {
    fn new() -> Self {
        Self {
            source: None,
            pending: None,
            recheck: false,
        }
    }
    #[cfg(test)]
    fn poll(
        &mut self,
        previous: &Counters,
        cancel: &AtomicBool,
        snapshot: impl FnOnce() -> io::Result<I>,
        mut read: impl FnMut(u32) -> Option<(u64, String, u64)>,
        expired: impl FnMut() -> bool,
        budget: usize,
    ) -> Counters
    where
        I: Iterator<Item = io::Result<u32>>,
    {
        self.poll_detailed(
            previous,
            cancel,
            snapshot,
            |source| Ok(source.next().transpose()?.map(|pid| (pid, String::new()))),
            |pid| read(pid).ok_or(("Windows could not read the process write counter.", None)),
            expired,
            budget,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn poll_detailed(
        &mut self,
        previous: &Counters,
        cancel: &AtomicBool,
        snapshot: impl FnOnce() -> io::Result<I>,
        mut next: impl FnMut(&mut I) -> io::Result<Option<ListedProcess>>,
        read: impl FnMut(u32) -> ProcessReading,
        expired: impl FnMut() -> bool,
        budget: usize,
    ) -> Counters {
        if self.recheck {
            self.recheck = false;
            // These PIDs are not freshly enumerated. Do not present an old
            // executable name as a verified identity after a failed recheck.
            let mut pids = previous.rows.keys().map(|k| (k.0, String::new()));
            let mut group =
                collect_page(cancel, || Ok(pids.next()), read, expired, budget, &mut None);
            group.batched = previous.batched || group.partial;
            group.partial = true;
            return group;
        }
        let continuing = self.source.is_some();
        if !continuing {
            match snapshot() {
                Ok(source) => self.source = Some(source),
                Err(error) => {
                    return Counters {
                        partial: true,
                        listing_error: Some((
                            "Windows could not open the process list.",
                            error.raw_os_error(),
                        )),
                        ..Default::default()
                    };
                }
            }
        }
        let source = self.source.as_mut().unwrap();
        let mut group = collect_page(
            cancel,
            || next(source),
            read,
            expired,
            budget,
            &mut self.pending,
        );
        let failed = group.listing_error.is_some();
        if !group.partial || failed {
            self.source = None;
            self.pending = None;
        }
        group.batched = continuing || (group.partial && !failed);
        group.partial |= continuing;
        self.recheck = group.partial && !group.rows.is_empty();
        group
    }
}

#[cfg(test)]
#[test]
fn process_notices_keep_current_and_previous_failures_separate() {
    let stop = AtomicBool::new(false);
    let denied = |count: u32| {
        let mut ids = 1..=count;
        collect_page(
            &stop,
            || Ok(ids.next().map(|pid| (pid, format!("worker-{pid}.exe")))),
            |_| Err(("Windows denied access to this process.", Some(5))),
            || false,
            PROCESS_BUDGET,
            &mut None,
        )
    };
    let previous = denied(2);
    let latest = denied(143);
    let notes = process_observations(&previous, &latest);
    assert_eq!(latest.unreadable, 143);
    assert_eq!(notes.len(), 145);
    assert_eq!(notes.iter().filter(|row| row.stage == 2).count(), 143);
    assert_eq!(notes[142].location, "worker-143.exe");
    assert_eq!((notes[142].pid, notes[142].code), (Some(143), Some(5)));
    assert_eq!(notes[143].stage, 1);
    assert!(process_deltas(&previous, &latest, 2000).is_empty());
}

#[cfg(test)]
#[test]
fn deferred_process_names_and_enumeration_errors_survive_sampling() {
    let stop = AtomicBool::new(false);
    let mut records = [
        Ok(Some((8, String::from("sample.exe")))),
        Err(io::Error::from_raw_os_error(6)),
    ]
    .into_iter();
    let mut pending = None;
    let first = collect_page(
        &stop,
        || records.next().unwrap(),
        |_| panic!(),
        || false,
        0,
        &mut pending,
    );
    assert!(first.partial && first.failures.is_empty());
    let next = collect_page(
        &stop,
        || records.next().unwrap(),
        |_| Err(("Windows could not read the process write counter.", Some(5))),
        || false,
        PROCESS_BUDGET,
        &mut pending,
    );
    let notes = process_observations(&Counters::default(), &next);
    assert_eq!(notes.len(), 2);
    assert_eq!(
        (notes[0].location.as_str(), notes[0].pid),
        ("sample.exe", Some(8))
    );
    assert_eq!((notes[1].code, notes[1].pid), (Some(6), Some(0)));
    assert!(notes[1].reason.contains("listing"));
    assert_eq!(next.unreadable, 1);
}

fn incomplete_interval(previous: &Counters, current: &Counters) -> bool {
    previous.partial || current.partial || previous.unreadable != 0 || current.unreadable != 0
}

// A missing or oversized image path must not hide otherwise valid
// counters. Identity always comes from the process handle, never this label.
fn process_label(pid: u32, path: Option<&Path>) -> String {
    path.and_then(Path::file_name)
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("PID {pid}"))
}

fn process_deltas(previous: &Counters, current: &Counters, millis: u64) -> Vec<ProcessWrite> {
    if millis == 0 {
        return Vec::new();
    }
    let mut result = Vec::new();
    for (key, (label, bytes)) in &current.rows {
        let Some((_, old)) = previous.rows.get(key) else {
            continue;
        };
        let Some(delta) = bytes.checked_sub(*old).filter(|&n| n > 0) else {
            continue;
        };
        result.push((Reverse(delta), key.0, label));
    }
    // Rank borrowed names. Only copy the 40 shown in the window.
    if result.len() > 40 {
        result.select_nth_unstable(40);
        result.truncate(40);
    }
    result.sort_unstable();
    result
        .into_iter()
        .map(|(Reverse(delta), pid, label)| ProcessWrite {
            label: label.clone(),
            pid,
            bytes: delta,
            bytes_per_second: ((u128::from(delta) * 1000 / u128::from(millis))
                .min(u128::from(u64::MAX))) as u64,
        })
        .collect()
}

fn interrupted() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "Observation cancelled")
}

fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) {
        Err(interrupted())
    } else {
        Ok(())
    }
}

fn capacity() -> Option<(u64, u64)> {
    crate::Core::platform::disk_space(&crate::Core::platform::system_drive())
        .ok()
        .filter(|&(free, total)| total > 0 && free <= total)
}

fn millis(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

fn wait_until(cancel: &AtomicBool, until: Instant) {
    while !cancel.load(Ordering::Acquire) {
        let Some(left) = until.checked_duration_since(Instant::now()) else {
            break;
        };
        thread::park_timeout(left);
    }
}

/// One latest sample, no queue of old measurements if the UI was suspended.
pub struct Monitor {
    stop: Arc<AtomicBool>,
    latest: Arc<Mutex<Option<Snapshot>>>,
    workers: Vec<JoinHandle<()>>,
}

impl Monitor {
    pub fn start(demo: bool) -> io::Result<Self> {
        let mut monitor = Self {
            stop: Arc::new(AtomicBool::new(false)),
            latest: Arc::new(Mutex::new(None)),
            workers: Vec::new(),
        };
        let stop = monitor.stop.clone();
        let latest = monitor.latest.clone();
        if demo {
            monitor.workers.push(
                thread::Builder::new()
                    .name("Sample activity".into())
                    .spawn(move || {
                        let mut step = 0;
                        while check(&stop).is_ok() {
                            let mut sample = sample_snapshot();
                            sample.folder_sampled = Some(crate::Core::now());
                            sample.processes[0].bytes += (step % 6) * 524_288;
                            sample.processes[0].bytes_per_second = sample.processes[0].bytes / 2;
                            step += 1;
                            *latest.lock().unwrap() = Some(sample);
                            wait_until(&stop, Instant::now() + TICK);
                        }
                    })?,
            );
            return Ok(monitor);
        }
        #[cfg(windows)]
        {
            let folders = Arc::new(Mutex::new((None, 0, Vec::new(), false, Vec::new())));
            let output = folders.clone();
            let stopped = stop.clone();
            monitor.workers.push(
                thread::Builder::new()
                    .name("Storage locations".into())
                    .spawn(move || {
                        let roots = native::roots(true);
                        let mut previous = None;
                        let mut previous_time = Instant::now();
                        while check(&stopped).is_ok() {
                            let start = Instant::now();
                            let Ok(current) = inventory::read(&roots, &stopped, false) else {
                                break;
                            };
                            let at = Instant::now();
                            let sampled = crate::Core::now();
                            if let Some(old) = previous {
                                let (rows, partial, observations) =
                                    inventory::comparison(&old, &current);
                                *output.lock().unwrap() = (
                                    Some(sampled),
                                    millis(at - previous_time),
                                    rows,
                                    partial,
                                    observations,
                                );
                            }
                            previous = Some(current);
                            previous_time = at;
                            wait_until(&stopped, start + DIRECTORY_TICK);
                        }
                    })?,
            );
            monitor.workers.push(
                thread::Builder::new()
                    .name("Process activity".into())
                    .spawn(move || {
                        let mut previous = Counters::default();
                        let mut sampler = Sampler::new();
                        let mut previous_time: Option<Instant> = None;
                        while check(&stop).is_ok() {
                            let start = Instant::now();
                            let current = native::counters(&mut sampler, &previous, &stop);
                            if stop.load(Ordering::Acquire) {
                                break;
                            }
                            let at = Instant::now();
                            let interval_ms = previous_time.map_or(0, |old| millis(at - old));
                            let drive = capacity();
                            let (
                                folder_sampled,
                                folder_interval_ms,
                                locations,
                                partial,
                                folder_issues,
                            ) = folders.lock().unwrap().clone();
                            let mut observations = process_observations(&previous, &current);
                            observations.extend(folder_issues);
                            let snapshot = Snapshot {
                                observations,
                                folder_sampled,
                                free: drive.map(|p| p.0),
                                total: drive.map(|p| p.1),
                                interval_ms,
                                folder_interval_ms,
                                processes: process_deltas(&previous, &current, interval_ms),
                                locations,
                                unreadable_processes: current.unreadable,
                                process_partial: incomplete_interval(&previous, &current),
                                process_batched: previous.batched || current.batched,
                                partial: partial || drive.is_none(),
                            };
                            *latest.lock().unwrap() = Some(snapshot);
                            previous = current;
                            previous_time = Some(at);
                            wait_until(&stop, start + TICK);
                        }
                    })?,
            );
            Ok(monitor)
        }
        #[cfg(not(windows))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "Live activity requires Windows",
        ))
    }

    pub fn poll(&mut self) -> Option<Snapshot> {
        self.latest.lock().ok()?.take()
    }

    pub fn is_finished(&self) -> bool {
        self.workers.iter().any(JoinHandle::is_finished)
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for worker in &self.workers {
            worker.thread().unpark();
        }
    }
}

/// A successful handoff may provide no process handle, or a process whose
/// final state could not be verified. Neither allows an after-snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupOutcome {
    NoProcess,
    Incomplete,
    Exited(u32),
}

pub struct Tracker {
    stop: Arc<AtomicBool>,
    events: Receiver<TrackEvent>,
    ended: bool,
}

fn session_label(input: &str) -> String {
    let text: String = input
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_LABEL)
        .collect();
    if text.trim().is_empty() {
        "Installation".to_owned()
    } else {
        text.trim().to_owned()
    }
}

impl Tracker {
    pub fn start(
        demo: bool,
        label: String,
        setup: impl FnOnce(&AtomicBool) -> io::Result<SetupOutcome> + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        thread::Builder::new()
            .name("Installation observations".into())
            .spawn(move || {
                let result = track(demo, session_label(&label), &worker_stop, &tx, setup);
                if check(&worker_stop).is_ok() {
                    let event = match result {
                        Ok(report) => {
                            let save_error = if demo {
                                None
                            } else {
                                save(&report, &worker_stop).err().map(|e| e.to_string())
                            };
                            TrackEvent::Complete(report, save_error)
                        }
                        Err(e) => TrackEvent::Failed(e.to_string()),
                    };
                    let _ = tx.send(event);
                }
            })?;
        Ok(Self {
            stop,
            events,
            ended: false,
        })
    }

    pub fn poll(&mut self) -> Option<TrackEvent> {
        if self.ended {
            return None;
        }
        match self.events.try_recv() {
            Ok(event) => {
                self.ended = matches!(event, TrackEvent::Complete(..) | TrackEvent::Failed(_));
                Some(event)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.ended = true;
                Some(TrackEvent::Failed(
                    "The observation worker stopped unexpectedly.".into(),
                ))
            }
        }
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

fn track(
    demo: bool,
    label: String,
    stop: &AtomicBool,
    tx: &Sender<TrackEvent>,
    setup: impl FnOnce(&AtomicBool) -> io::Result<SetupOutcome>,
) -> io::Result<InstallReport> {
    // One worker owns both snapshots and the single-use launch capability.
    // Navigating away or a delayed repaint cannot cause a repeated launch.
    let run = || -> io::Result<()> {
        use crate::Core::localise::{diagnostic, t};
        check(stop)?;
        tx.send(TrackEvent::Running).map_err(|_| interrupted())?;
        check(stop)?;
        let exit = setup(stop).map_err(|e| {
            if e.raw_os_error() == Some(1223) {
                io::Error::other(t("Setup was cancelled. No comparison was saved."))
            } else {
                io::Error::other(format!(
                    "{} {}",
                    t("Could not open the installer."),
                    diagnostic(e)
                ))
            }
        })?;
        check(stop)?;
        let restart = match exit {
            SetupOutcome::Exited(0) => false,
            SetupOutcome::Exited(1641 | 3010) => true,
            SetupOutcome::Exited(1602 | 1223) => {
                return Err(io::Error::other(t(
                    "Setup was cancelled. No comparison was saved.",
                )));
            }
            SetupOutcome::Exited(code) => {
                return Err(io::Error::other(
                    t("Setup exited with code {}. No comparison was saved.")
                        .replace("{}", &code.to_string()),
                ));
            }
            SetupOutcome::Incomplete => {
                return Err(io::Error::other(t(
                    "Setup started, but tracking could not be completed. No comparison was saved.",
                )));
            }
            SetupOutcome::NoProcess => {
                return Err(io::Error::other(t(
                    "Windows did not return a setup process. No comparison was saved.",
                )));
            }
        };
        tx.send(TrackEvent::Comparing { restart })
            .map_err(|_| interrupted())?;
        check(stop)
    };
    if demo {
        run()?;
        return Ok(InstallReport {
            label,
            ..sample_install_report()
        });
    }
    #[cfg(windows)]
    {
        let roots = native::roots(false);
        let before = inventory::read(&roots, stop, true)?;
        let before_free = capacity().map(|c| c.0);
        let started = crate::Core::now();
        run()?;
        let finished = crate::Core::now().max(started);
        let after_free = capacity().map(|c| c.0);
        let after = inventory::read(&roots, stop, true)?;
        check(stop)?;
        let (locations, partial, observations) = inventory::comparison(&before, &after);
        Ok(InstallReport {
            observations,
            details_limited: false,
            label,
            started,
            finished,
            before_free,
            after_free,
            locations,
            partial: partial || before_free.is_none() || after_free.is_none(),
            simulated: false,
        })
    }
    #[cfg(not(windows))]
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Live installation tracking requires Windows",
    ))
}

#[derive(Serialize, Deserialize)]
struct History {
    schema: u32,
    sessions: Vec<InstallReport>,
}

fn read_history(path: &Path) -> io::Result<Vec<InstallReport>> {
    let data: History = match crate::Core::storage::read_doc(path, DOC_TYPE, DOC_LIMIT) {
        Ok(data) => data,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    validated_history(data)
}

pub(crate) fn validate_document(text: &str) -> io::Result<()> {
    validated_history(crate::Core::storage::decode_doc(text, DOC_TYPE, DOC_LIMIT)?).map(drop)
}

fn validated_history(data: History) -> io::Result<Vec<InstallReport>> {
    if data.schema != 1
        || data.sessions.len() > HISTORY
        || data.sessions.iter().any(|s| {
            s.simulated
                || s.finished < s.started
                || s.label.chars().count() > MAX_LABEL
                || s.observations.len() > 4097
                || s.observations.iter().any(|o| {
                    o.pid.is_some()
                        || o.stage > 2
                        || o.group.len() > 131072
                        || o.location.len() > 131072
                        || o.reason.is_empty()
                        || o.reason.len() > 512
                })
                || s.locations.len() > MAX_ROWS
                || s.locations
                    .iter()
                    .any(|r| r.path.len() > MAX_PATH || r.label.len() > MAX_PATH)
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid installation history",
        ));
    }
    Ok(data.sessions)
}

pub fn load_history() -> io::Result<Vec<InstallReport>> {
    crate::Core::storage::in_user_scope(|| {
        read_history(&crate::Core::storage::app_dir()?.join(FILE_NAME))
    })
}

fn save(report: &InstallReport, stop: &AtomicBool) -> io::Result<()> {
    // A standard window and an administrator window can finish together.
    // Keep the entire read/modify/write under one user token and directory lock.
    crate::Core::storage::in_user_scope(|| {
        let dir = crate::Core::storage::app_dir()?;
        crate::Core::storage::settings_transaction(&dir, || {
            update_history(&dir.join(FILE_NAME), report, stop)
        })
    })
}

fn update_history(path: &Path, report: &InstallReport, stop: &AtomicBool) -> io::Result<()> {
    static WRITE: Mutex<()> = Mutex::new(());
    let _lock = WRITE
        .lock()
        .map_err(|_| io::Error::other("Installation history unavailable"))?;
    check(stop)?;
    if report.simulated {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Demo sessions cannot be saved.",
        ));
    }
    // A history an earlier version kept moves here later. Never start a new
    // one in its place.
    if let Some(dir) = path.parent()
        && crate::Core::storage::held_back(dir, FILE_NAME)?
    {
        return Err(io::Error::other(
            "The history from your previous version has not been moved yet.",
        ));
    }
    // A new session that could never be read back changes nothing.
    validated_history(History {
        schema: 1,
        sessions: vec![report.clone()],
    })?;
    let mut sessions = read_history(path)?;
    sessions.insert(0, report.clone());
    sessions.truncate(HISTORY);
    // Keep the measurements and previous sessions. If the optional path
    // lists would overflow the document, shorten those lists explicitly.
    let mut history = History {
        schema: 1,
        sessions,
    };
    let text = loop {
        check(stop)?;
        // Replace the last readable history only with one the reader accepts.
        let attempt = crate::Core::storage::encode(&history, DOC_TYPE, DOC_LIMIT)
            .and_then(|text| validate_document(&text).map(|()| text));
        match attempt {
            Ok(text) => break text,
            Err(e) => {
                let Some(largest) = history
                    .sessions
                    .iter_mut()
                    .rev()
                    .filter(|s| !s.observations.is_empty())
                    .max_by_key(|s| {
                        s.observations
                            .iter()
                            .map(|o| o.group.len() + o.location.len() + o.reason.len() + 80)
                            .sum::<usize>()
                    })
                else {
                    return Err(e);
                };
                largest
                    .observations
                    .truncate(largest.observations.len() / 2);
                largest.details_limited = true;
            }
        }
    };
    check(stop)?;
    crate::Core::storage::atomic_write(path, &text, true)
}

pub fn sample_snapshot() -> Snapshot {
    Snapshot {
        observations: vec![
            Observation {
                location: "ServiceHost.exe".into(),
                pid: Some(3048),
                code: Some(5),
                stage: 2,
                reason: "Windows denied access to this process.".into(),
                ..Default::default()
            },
            Observation {
                location: "Updater.exe".into(),
                pid: Some(4280),
                code: Some(87),
                stage: 2,
                reason: "The process could not be opened. It may have closed.".into(),
                ..Default::default()
            },
            Observation {
                group: r"C:\Users\Demo\AppData\Local\Browser".into(),
                location: r"C:\Users\Demo\AppData\Local\Browser\Cache".into(),
                code: Some(32),
                stage: 1,
                reason: "This location was in use.".into(),
                ..Default::default()
            },
        ],
        process_partial: true,
        unreadable_processes: 2,
        partial: true,
        folder_sampled: Some(1_796_514_888),
        free: Some(58 << 30),
        total: Some(512 << 30),
        interval_ms: 2_000,
        folder_interval_ms: 10_000,
        processes: [
            ("Studio.exe", 2416, 38 << 20),
            ("Browser.exe", 5040, 11 << 20),
            ("Sync.exe", 2964, 3 << 20),
        ]
        .into_iter()
        .map(|(label, pid, bytes)| ProcessWrite {
            label: label.into(),
            pid,
            bytes,
            bytes_per_second: bytes / 2,
        })
        .collect(),
        locations: vec![
            sample_row(
                "Projects",
                r"C:\Users\Demo\AppData\Local\Projects",
                310,
                365,
                4,
                10,
            ),
            LocationChange {
                complete: false,
                ..sample_row(
                    "Browser",
                    r"C:\Users\Demo\AppData\Local\Browser",
                    410,
                    421,
                    9,
                    3,
                )
            },
            sample_row("Temp", r"C:\Users\Demo\AppData\Local\Temp", 220, 204, 2, 1),
        ],
        ..Default::default()
    }
}

fn sample_row(
    label: &str,
    path: &str,
    before: u64,
    after: u64,
    added: u64,
    modified: u64,
) -> LocationChange {
    LocationChange {
        label: label.into(),
        path: path.into(),
        before: before << 20,
        after: after << 20,
        added,
        modified,
        removed: u64::from(after < before),
        complete: true,
        ..Default::default()
    }
}

pub fn sample_install_report() -> InstallReport {
    let mut partial = sample_row("Temp", r"C:\Users\Demo\AppData\Local\Temp", 51, 47, 2, 1);
    partial.complete = false;
    partial.uncertain = 3;
    let mut browser = sample_row(
        "Browser",
        r"C:\Users\Demo\AppData\Roaming\Browser",
        249,
        249,
        0,
        3,
    );
    browser.complete = false;
    let mut observations = vec![Observation {
        group: browser.path.clone(),
        location: format!(r"{}\Profiles\Cache", browser.path),
        reason: "Windows denied access to this location.".into(),
        code: Some(5),
        stage: 2,
        ..Default::default()
    }];
    for file in ["Setup.log", "preview.tmp", "session.tmp"] {
        observations.push(Observation {
            group: partial.path.clone(),
            location: format!(r"{}\{file}", partial.path),
            reason: "This location was excluded because one reading was incomplete.".into(),
            stage: 1,
            ..Default::default()
        });
    }
    InstallReport {
        observations,
        details_limited: false,
        label: "Studio".into(),
        started: 1_796_514_888,
        finished: 1_796_515_128,
        before_free: Some(58 << 30),
        after_free: Some((58 << 30) - (937 << 20)),
        locations: vec![
            sample_row("Studio", r"C:\Program Files\Studio", 0, 902, 238, 0),
            sample_row(
                "Studio",
                r"C:\Users\Demo\AppData\Roaming\Studio",
                0,
                24,
                16,
                0,
            ),
            browser,
            partial,
        ],
        partial: true,
        simulated: true,
    }
}

#[cfg(test)]
mod tests;
