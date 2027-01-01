//! One bounded progress record shared by a worker and its viewer. File iteration
//! updates atomics; one active location and one row per distinct group are retained.
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use std::time::{Duration, Instant};

/// Interactive workers space real location updates across one shared window.
/// Discovery and file I/O consume the same budget. No per-file delay, replay,
/// or pause after the summary appears. The UI thread never waits on this clock.
#[derive(Debug)]
pub(crate) struct ScanPace(Instant);

impl ScanPace {
    const WINDOW: Duration = Duration::from_secs(5);

    pub(crate) fn begin() -> Self {
        Self(Instant::now())
    }

    fn target(step: usize, total: usize) -> Duration {
        if total == 0 || step >= total {
            Self::WINDOW
        } else {
            Self::WINDOW.mul_f64(step as f64 / total as f64)
        }
    }

    pub(crate) fn checkpoint(&self, step: usize, total: usize, cancel: &AtomicBool) -> bool {
        let target = Self::target(step, total);
        while !cancel.load(Ordering::Acquire) {
            let remaining = target.saturating_sub(self.0.elapsed());
            if remaining.is_zero() {
                return true;
            }
            std::thread::sleep(remaining.min(Duration::from_millis(20)));
        }
        false
    }
}

#[derive(Clone, Debug)]
pub struct Group {
    pub name: String,
    pub locations: usize,
    pub finished: usize,
    pub unavailable: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub groups: Vec<Group>,
    pub active: Option<usize>,
    pub location: String,
    pub total: u64,
    pub finished: u64,
    pub bytes: u64,
    pub inspected: u64,
    pub ready: bool,
    /// The units are bytes, not items.
    pub sized: bool,
    pub saving: bool,
    /// The account's own folders couldn't be looked for. A category without
    /// any locations may have some.
    pub restricted: bool,
    /// Categories for which some folders from Settings couldn't be searched.
    /// The rest of the scan is complete all the same.
    pub gaps: Vec<&'static str>,
    pub readonly_leftovers: bool,
    pub excluded_drives: std::collections::BTreeSet<char>,
    /// A setup failure is distinct from a completed scan with no locations.
    pub error: Option<&'static str>,
}

impl Status {
    pub fn unavailable(&self) -> u64 {
        self.groups.iter().map(|g| g.unavailable).sum()
    }

    /// Whether something couldn't be checked.
    pub fn partial(&self) -> bool {
        self.restricted || self.unavailable() != 0
    }
}

#[derive(Debug, Default)]
pub struct Progress {
    cleanup_clock: Option<ScanPace>,
    status: Mutex<Status>,
    inspected: AtomicU64,
    current_bytes: AtomicU64,
    finished: AtomicU64,
}

impl Progress {
    pub fn interactive_cleanup() -> Self {
        Self {
            cleanup_clock: Some(ScanPace::begin()),
            ..Self::default()
        }
    }

    // Called before revalidating a location. No open file or progress lock is
    // held while waiting. A stop request must still prevent this operation.
    pub fn pace_cleanup(&self, step: usize, total: usize, cancel: &AtomicBool) -> bool {
        self.cleanup_clock.as_ref().map_or_else(
            || !cancel.load(Ordering::Acquire),
            |clock| clock.checkpoint(step, total, cancel),
        )
    }

    pub fn prepare<'a>(&self, locations: impl IntoIterator<Item = (&'a str, u64)>) {
        let mut state = self.status.lock().unwrap_or_else(|e| e.into_inner());
        *state = Status::default();
        for (name, units) in locations {
            state.total = state.total.saturating_add(units);
            if let Some(group) = state.groups.iter_mut().find(|g| g.name == name) {
                group.locations += 1;
            } else {
                state.groups.push(Group {
                    name: name.to_owned(),
                    locations: 1,
                    finished: 0,
                    unavailable: 0,
                    bytes: 0,
                });
            }
        }
        self.inspected.store(0, Ordering::Relaxed);
        self.current_bytes.store(0, Ordering::Relaxed);
        self.finished.store(0, Ordering::Relaxed);
        state.ready = true;
    }

    /// Count bytes, for work that takes longer the larger a file is.
    pub fn prepare_bytes(&self, name: &str, locations: usize, bytes: u64) {
        self.prepare((0..locations).map(|index| (name, if index == 0 { bytes } else { 0 })));
        self.status.lock().unwrap_or_else(|e| e.into_inner()).sized = true;
    }

    pub fn fail(&self, message: &'static str) {
        let mut state = self.status.lock().unwrap_or_else(|e| e.into_inner());
        *state = Status {
            error: Some(message),
            ..Status::default()
        };
        self.inspected.store(0, Ordering::Relaxed);
        self.current_bytes.store(0, Ordering::Relaxed);
        self.finished.store(0, Ordering::Relaxed);
    }

    /// `location` is display text: a translated label or a literal name.
    pub fn start(&self, name: &str, location: &str) {
        let mut state = self.status.lock().unwrap_or_else(|e| e.into_inner());
        state.active = state.groups.iter().position(|g| g.name == name);
        self.current_bytes.store(0, Ordering::Relaxed);
        state.location.clear();
        state.location.push_str(location);
    }

    /// Call this after `prepare`.
    pub(crate) fn note_gaps(&self, gaps: &[&'static str]) {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).gaps = gaps.to_vec();
    }

    pub fn account_unavailable(&self) {
        let mut state = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = state.active {
            state.groups[active].unavailable += 1;
        }
    }

    /// Call this after `prepare`.
    pub(crate) fn restrict(&self) {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .restricted = true;
    }

    pub(super) fn exclude_readonly_leftover(&self) {
        self.status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .readonly_leftovers = true;
    }

    #[cfg(any(windows, test))]
    pub(super) fn exclude_unindexed_drive(&self, drive: u8) {
        if drive.is_ascii_alphabetic() {
            let mut state = self.status.lock().unwrap_or_else(|e| e.into_inner());
            state
                .excluded_drives
                .insert(char::from(drive.to_ascii_uppercase()));
        }
    }

    /// Bytes found so far at the active location. Several threads count, so
    /// an older total can arrive after a newer one.
    pub fn measured(&self, current_bytes: u64) {
        self.current_bytes
            .fetch_max(current_bytes, Ordering::Relaxed);
    }

    /// What the active location comes to, once its files are all known.
    pub(super) fn settled(&self, bytes: u64) {
        self.current_bytes.store(bytes, Ordering::Relaxed);
    }

    pub fn examine(&self, count: u64) {
        self.inspected.fetch_add(count, Ordering::Relaxed);
    }
    pub fn advance(&self, count: u64) {
        self.finished.fetch_add(count, Ordering::Relaxed);
    }

    // "finished" includes ineligible/locked/skipped work already reviewed.
    // The supplied absolute checkpoint also accounts for guards that rejected an entire location.
    pub fn finish_location(&self, units_finished: u64, bytes: u64) {
        let mut state = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = state.active.take() {
            let group = &mut state.groups[active];
            group.finished += 1;
            group.bytes = group.bytes.saturating_add(bytes);
        }
        state.bytes = state.bytes.saturating_add(bytes);
        self.finished.store(units_finished, Ordering::Relaxed);
    }

    // The cancel request and the transition to publishing share this lock.
    // A cancelled scan must never publish a partial report. Once accepted,
    // let the atomic save finish even if the window is closing.
    pub fn request_stop(&self, stop: &AtomicBool) {
        let state = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if !state.saving {
            stop.store(true, Ordering::Release);
        }
    }

    pub fn begin_save(&self, stop: &AtomicBool) -> bool {
        let mut state = self.status.lock().unwrap_or_else(|e| e.into_inner());
        if stop.load(Ordering::Acquire) {
            return false;
        }
        state.saving = true;
        true
    }

    pub fn snapshot(&self) -> Status {
        let state = self.status.lock().unwrap_or_else(|e| e.into_inner());
        let mut result = state.clone();
        if let Some(active) = result.active {
            let measured = self.current_bytes.load(Ordering::Relaxed);
            result.bytes = result.bytes.saturating_add(measured);
            result.groups[active].bytes = result.groups[active].bytes.saturating_add(measured);
        }
        result.inspected = self.inspected.load(Ordering::Relaxed);
        result.finished = self.finished.load(Ordering::Relaxed).min(result.total);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_exclusions_are_bounded_and_reset_without_claiming_account_failure() {
        let p = Progress::default();
        p.prepare([("Temporary", 1)]);
        p.start("Temporary", "Cache");
        p.exclude_unindexed_drive(b'e');
        p.exclude_unindexed_drive(b'E');
        p.exclude_unindexed_drive(b'1');
        p.exclude_readonly_leftover();
        let state = p.snapshot();
        assert_eq!(state.excluded_drives.into_iter().collect::<String>(), "E");
        assert!(state.readonly_leftovers);
        assert_eq!(p.snapshot().unavailable(), 0);
        p.prepare([]);
        assert!(p.snapshot().excluded_drives.is_empty());
        assert!(!p.snapshot().readonly_leftovers);
    }

    #[test]
    fn cleanup_pacing_counts_elapsed_work_and_honours_stop() {
        let mut p = Progress::interactive_cleanup();
        let cancel = AtomicBool::new(true);
        assert!(!p.pace_cleanup(1, 1, &cancel));
        cancel.store(false, Ordering::Release);
        p.cleanup_clock = Some(ScanPace(Instant::now() - Duration::from_secs(6)));
        assert!(p.pace_cleanup(1, 1, &cancel));
        assert!(Progress::default().pace_cleanup(1, 1, &cancel));
    }

    #[test]
    fn interactive_scan_shares_one_five_second_budget_across_locations() {
        assert_eq!(ScanPace::target(1, 4), Duration::from_millis(1250));
        assert_eq!(ScanPace::target(2, 4), Duration::from_millis(2500));
        for total in [0, 1, 19, 1_000_000] {
            assert_eq!(ScanPace::target(total, total), Duration::from_secs(5));
        }
        let slow = ScanPace(Instant::now() - Duration::from_secs(8));
        assert!(slow.checkpoint(3, 3, &AtomicBool::new(false)));
        assert!(!ScanPace::begin().checkpoint(1, 1, &AtomicBool::new(true)));
    }

    #[test]
    fn reports_measured_and_completed_work_without_double_counting() {
        let p = Progress::default();
        assert!(!p.snapshot().ready);
        p.prepare([("Cache", 3), ("System", 1), ("Cache", 2)]);
        p.start("Cache", "Edge");
        p.examine(5);
        p.advance(2);
        p.measured(640);
        let now = p.snapshot();
        assert_eq!(
            (now.total, now.finished, now.inspected, now.bytes),
            (6, 2, 5, 640)
        );
        p.finish_location(3, 1024);
        let now = p.snapshot();
        assert_eq!(
            (
                now.groups[0].locations,
                now.groups[0].finished,
                now.groups[0].bytes
            ),
            (2, 1, 1024)
        );
        assert_eq!(now.active, None);
    }
}
