//! Only the backend reads live counters and files. Displayed paths never authorize actions.
use super::{ActivityData, ActivityIssue, ActivityRow, MainWindow, Shared};
use crate::Core::localise::diagnostic;
use crate::Core::{
    activity::{
        self, InstallReport, LocationChange, Monitor, Observation, Snapshot, TrackEvent, Tracker,
    },
    format_bytes, number,
    localise::{count, t},
    storage::local_date,
};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{io, sync::mpsc, thread};

mod installer;

const INSTALL: i32 = 6;
const LIVE: i32 = 7;

/// Reading the saved installation comparisons.
enum Load {
    /// Not read yet, or the last attempt failed. The next visit tries again.
    Pending,
    Reading(mpsc::Receiver<io::Result<Vec<InstallReport>>>),
    Ready,
}

type Reader = fn() -> io::Result<Vec<InstallReport>>;

enum Session {
    Idle,
    Baseline(Tracker),
    Running(Tracker),
    Finishing(Tracker),
}

pub(super) struct ActivityState {
    demo: bool,
    blocked: bool,
    section: i32,
    tracker: Session,
    installer: installer::InstallerState,
    monitor: Option<Monitor>,
    snapshot: Option<Snapshot>,
    inspection: Inspection,
    history: Vec<InstallReport>,
    selected: usize,
    load: Load,
    reader: Reader,
    /// Sessions this window recorded but could not save. They stay listed
    /// first when the saved comparisons are read again.
    unsaved: Vec<InstallReport>,
}

impl ActivityState {
    pub(super) fn new(demo: bool) -> Self {
        Self {
            demo,
            blocked: !demo && !cfg!(windows),
            section: 0,
            tracker: Session::Idle,
            installer: Default::default(),
            monitor: None,
            snapshot: None,
            inspection: Default::default(),
            history: vec![],
            selected: 0,
            load: if demo { Load::Ready } else { Load::Pending },
            reader: activity::load_history,
            unsaved: Vec::new(),
        }
    }

    pub(super) fn refresh(&mut self, w: &MainWindow, section: i32) {
        self.section = section;
        self.clear_inspection(w);
        if section == INSTALL && !self.blocked && matches!(self.load, Load::Pending) {
            self.read_history(w);
        }
        self.present(w);
    }

    /// Read the saved comparisons in the background. A thread that can't
    /// start leaves the read pending for the next visit.
    fn read_history(&mut self, w: &MainWindow) {
        let (tx, rx) = mpsc::channel();
        let reader = self.reader;
        match thread::Builder::new()
            .name("Read installation history".into())
            .spawn(move || {
                let _ = tx.send(reader());
            }) {
            Ok(_) => self.load = Load::Reading(rx),
            Err(e) => w.set_notice(diagnostic(e).into()),
        }
    }

    pub(super) fn preview(&mut self, w: &MainWindow, section: i32) {
        if !self.demo {
            return;
        }
        match section {
            INSTALL => {
                self.history = vec![activity::sample_install_report()];
                self.selected = 0;
            }
            LIVE => self.snapshot = Some(activity::sample_snapshot()),
            _ => return,
        }
        self.refresh(w, section);
    }

    pub(super) fn tick(&mut self, w: &MainWindow) {
        let mut changed = self.installer.poll(w);
        let read = match &self.load {
            Load::Reading(rx) => match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => None,
                result => Some(result),
            },
            _ => None,
        };
        if let Some(result) = read {
            match result {
                Ok(Ok(mut history)) => {
                    history.splice(0..0, self.unsaved.iter().cloned());
                    history.truncate(12);
                    self.history = history;
                    self.selected = self.selected.min(self.history.len().saturating_sub(1));
                    self.load = Load::Ready;
                }
                // A read that fails is tried again on the next visit, or
                // once a new session has been saved.
                Ok(Err(e)) => {
                    self.load = Load::Pending;
                    w.set_notice(diagnostic(e).into());
                }
                Err(_) => {
                    self.load = Load::Pending;
                    w.set_notice(t("Could not read installation history.").into());
                }
            }
            changed = true;
        }
        if let Some(monitor) = &mut self.monitor {
            if let Some(next) = monitor.poll() {
                self.snapshot = Some(next);
                changed |= self.section == LIVE;
            }
            if monitor.is_finished() {
                self.monitor = None;
                w.set_notice(t("Monitoring stopped unexpectedly.").into());
                changed = true;
            }
        }
        let event = match &mut self.tracker {
            Session::Idle => None,
            Session::Baseline(t) | Session::Running(t) | Session::Finishing(t) => t.poll(),
        };
        if let Some(event) = event {
            let previous = std::mem::replace(&mut self.tracker, Session::Idle);
            match event {
                TrackEvent::Running => {
                    if let Session::Baseline(worker) = previous {
                        self.tracker = Session::Running(worker);
                    }
                }
                TrackEvent::Comparing { restart } => {
                    if let Session::Running(worker) = previous {
                        self.tracker = Session::Finishing(worker);
                        if restart {
                            w.set_notice(t("Windows requested a restart. The comparison covers changes made so far.").into());
                        }
                    }
                }
                TrackEvent::Complete(report, error) => self.completed(w, report, error),
                TrackEvent::Failed(error) => {
                    self.installer.clear(&w.global::<ActivityData>());
                    w.set_notice(diagnostic(error).into());
                }
            }
            changed = true;
        }
        if changed {
            self.present(w);
        }
    }

    /// A session finished. A failed save keeps the measurements on screen.
    fn completed(&mut self, w: &MainWindow, report: InstallReport, error: Option<String>) {
        self.installer.clear(&w.global::<ActivityData>());
        if error.is_some() {
            self.unsaved.insert(0, report.clone());
            self.unsaved.truncate(12);
        }
        self.history.insert(0, report);
        self.history.truncate(12);
        self.selected = 0;
        w.global::<ActivityData>().set_label(Default::default());
        // The saved history now holds this session and every earlier one
        // that couldn't be read before. Show them all.
        if error.is_none() && matches!(self.load, Load::Pending) {
            self.read_history(w);
        }
        if let Some(e) = error {
            w.set_notice(
                format!(
                    "{} {}",
                    t("Could not save installation history."),
                    diagnostic(e)
                )
                .into(),
            );
        }
    }

    fn primary(&mut self, w: &MainWindow, section: i32) -> io::Result<()> {
        if self.blocked || self.section != section {
            return Ok(());
        }
        match section {
            LIVE if self.monitor.is_some() => self.monitor = None,
            LIVE => {
                self.monitor = Some(Monitor::start(self.demo)?);
                self.snapshot = None;
            }
            INSTALL
                if !matches!(self.load, Load::Reading(_))
                    && self.can_interact(w)
                    && self.installer.selected() =>
            {
                let label = w.global::<ActivityData>().get_label();
                self.tracker =
                    Session::Baseline(self.installer.start(self.demo, label.to_string())?);
            }
            _ => (),
        }
        Ok(())
    }

    fn present(&self, w: &MainWindow) {
        let d = w.global::<ActivityData>();
        d.set_monitoring(self.monitor.is_some());
        d.set_tracking(!matches!(self.tracker, Session::Idle));
        d.set_blocked(self.blocked);
        d.set_partial(false);
        d.set_waiting(false);
        d.set_has_data(false);
        if self.section == INSTALL {
            self.tracking_view(&d);
        } else if self.section == LIVE {
            self.monitor_view(&d);
        }
        if self.blocked {
            d.set_status(t("Unavailable").into());
            d.set_hint(t("Activity monitoring requires Windows.").into());
        }
    }

    fn tracking_view(&self, d: &ActivityData<'_>) {
        self.installer_controls(d);
        let (status, hint, button, waiting) = match self.tracker {
            Session::Idle if self.installer.busy() => (
                "Loading…",
                "Checking the selected file…",
                "Start tracking",
                true,
            ),
            Session::Idle if matches!(self.load, Load::Reading(_)) => (
                "Loading…",
                "Reading saved comparisons.",
                "Start tracking",
                true,
            ),
            Session::Idle => (
                "Idle",
                "Start Tracking records a baseline, then opens the selected installer automatically.",
                "Start tracking",
                false,
            ),
            Session::Baseline(_) => (
                "Preparing",
                "Measuring folders before setup opens.",
                "Cancel tracking",
                true,
            ),
            Session::Running(_) => (
                "Setup in progress",
                "Tracking ends automatically when setup closes. Cancelling tracking leaves setup running.",
                "Cancel tracking",
                true,
            ),
            Session::Finishing(_) => (
                "Comparing",
                "Measuring the same folders again.",
                "Comparing…",
                true,
            ),
        };
        d.set_step(match self.tracker {
            Session::Idle => 0,
            Session::Baseline(_) => 1,
            Session::Running(_) => 2,
            Session::Finishing(_) => 3,
        });
        d.set_status(t(status).into());
        d.set_hint(
            t(
                if self.demo && self.installer.selected() && matches!(self.tracker, Session::Idle) {
                    "This demo simulates setup without running a program."
                } else {
                    hint
                },
            )
            .into(),
        );
        d.set_action_text(t(button).into());
        d.set_waiting(waiting);
        d.set_footer(
            t(if self.demo {
                "Demo sessions use simulated data and stay in memory."
            } else {
                "The last 12 comparisons are saved locally in installations.axn2."
            })
            .into(),
        );
        if !matches!(self.tracker, Session::Idle) {
            return;
        }
        let Some(report) = self.history.get(self.selected) else {
            return;
        };
        let partial = report.partial
            || !report.observations.is_empty()
            || report.before_free.is_none()
            || report.after_free.is_none()
            || report.details_limited
            || report
                .locations
                .iter()
                .any(|v| !v.complete || v.uncertain != 0);
        let growth = report.locations.iter().map(LocationChange::delta).sum();
        let free = report
            .before_free
            .zip(report.after_free)
            .map(|(b, a)| i128::from(a) - i128::from(b));
        let count = report
            .locations
            .iter()
            .map(|r| u128::from(r.added) + u128::from(r.modified) + u128::from(r.removed))
            .sum::<u128>();
        d.set_status(
            t(if partial {
                "Partial"
            } else if report.simulated {
                "Demo"
            } else {
                "Complete"
            })
            .into(),
        );
        d.set_partial(partial);
        d.set_history_count(self.history.len() as i32);
        d.set_history_index(self.selected as i32);
        d.set_context(
            format!(
                "{}   ·   {}   ·   {} s",
                report.label,
                local_date(report.finished),
                report.finished.saturating_sub(report.started)
            )
            .into(),
        );
        d.set_metrics(model(vec![
            metric(
                "Folder size change",
                signed(growth),
                t("Comparable files only"),
            ),
            metric(
                "Files changed",
                number(count),
                t("Added, edited or removed"),
            ),
            metric(
                "Free space change",
                free.map(signed).unwrap_or_else(|| "—".into()),
                t("System drive"),
            ),
        ]));
        show_folders(d, folder_rows(&report.locations, false));
        d.set_footer(
            t(if partial {
                "Only comparable files are included. Other apps may have changed these folders."
            } else {
                "Changes include other apps running during the installation."
            })
            .into(),
        );
        d.set_has_data(true);
    }

    fn monitor_view(&self, d: &ActivityData<'_>) {
        let running = self.monitor.is_some();
        d.set_action_text(
            t(if running {
                "Stop monitoring"
            } else {
                "Start monitoring"
            })
            .into(),
        );
        d.set_status(
            t(if running {
                "Live"
            } else if self.snapshot.is_some() {
                "Stopped"
            } else {
                "Off"
            })
            .into(),
        );
        d.set_hint(t("Process writes can include network traffic. Folder changes are measured separately.").into());
        d.set_footer(
            t("Monitoring is opt-in. Readings stay in memory until cleared or closed.").into(),
        );
        d.set_folders_ready(false);
        let Some(snapshot) = &self.snapshot else {
            // Clear the Slint models too, so a cleared session releases its readings.
            d.set_processes(Default::default());
            show_folders(d, Vec::new());
            d.set_metrics(Default::default());
            d.set_interval(Default::default());
            d.set_folder_interval(Default::default());
            return;
        };
        d.set_folders_ready(snapshot.folder_sampled.is_some());
        let folder_or_drive_partial = snapshot.partial
            || snapshot
                .locations
                .iter()
                .any(|r| !r.complete || r.uncertain > 0);
        let partial = folder_or_drive_partial
            || snapshot.process_partial
            || snapshot.unreadable_processes > 0
            || !snapshot.observations.is_empty();
        d.set_partial(partial);
        if partial {
            d.set_status(
                format!(
                    "{} · {}",
                    t(if running { "Live" } else { "Stopped" }),
                    t("Partial")
                )
                .into(),
            );
        }
        let max = snapshot
            .processes
            .iter()
            .map(|p| p.bytes)
            .max()
            .unwrap_or(0)
            .max(1);
        let rate = snapshot
            .processes
            .iter()
            .fold(0u64, |n, p| n.saturating_add(p.bytes_per_second));
        let changed = snapshot
            .locations
            .iter()
            .filter(|v| v.added > 0 || v.modified > 0 || v.removed > 0 || v.delta() != 0)
            .count();
        d.set_metrics(model(vec![
            metric(
                "Process write rate",
                if snapshot.interval_ms == 0
                    || (snapshot.process_partial && snapshot.processes.is_empty())
                {
                    "—".into()
                } else {
                    format!("{}/s", format_bytes(rate))
                },
                t("Shown processes only"),
            ),
            metric(
                "System drive free",
                size(snapshot.free),
                format!("{} {}", size(snapshot.total), t("total")),
            ),
            metric(
                "Changed folders",
                if snapshot.folder_sampled.is_none() {
                    "—".into()
                } else {
                    number(changed as u128)
                },
                folder_timestamp(snapshot),
            ),
        ]));
        d.set_interval(interval(snapshot.interval_ms).into());
        d.set_folder_interval(interval(snapshot.folder_interval_ms).into());
        d.set_processes(model(
            snapshot
                .processes
                .iter()
                .map(|p| ActivityRow {
                    title: p.label.as_str().into(),
                    detail: if p.label == format!("PID {}", p.pid) {
                        format_bytes(p.bytes)
                    } else {
                        format!("PID {}   ·   {}", p.pid, format_bytes(p.bytes))
                    }
                    .into(),
                    value: format!("{}/s", format_bytes(p.bytes_per_second)).into(),
                    fraction: p.bytes as f32 / max as f32,
                    ..Default::default()
                })
                .collect(),
        ));
        show_folders(d, folder_rows(&snapshot.locations, true));
        let mut notes = vec![];
        if snapshot.unreadable_processes > 0 {
            notes.push(format!(
                "{}  {}  ·  {}",
                t("Unavailable processes"),
                number(snapshot.unreadable_processes as u128),
                t("Latest reading")
            ));
        } else if snapshot.process_batched {
            notes.push(t("Processes sampled in batches."));
        } else if snapshot.process_partial {
            notes.push(t("Some process writes could not be measured."));
        }
        if folder_or_drive_partial {
            if snapshot.free.is_none() {
                notes.push(t("Free space could not be measured."));
            }
            if snapshot.free.is_some() || snapshot.observations.iter().any(|o| o.pid.is_none()) {
                notes.push(t("Some folder measurements are incomplete."));
            }
        }
        if self.demo && !partial {
            notes.push(t("Demo sessions use simulated data and stay in memory."));
        }
        if !notes.is_empty() {
            d.set_footer(notes.join("   ·   ").into());
        }
        d.set_has_data(true);
    }
}

fn show_folders(d: &ActivityData, rows: Vec<ActivityRow>) {
    d.set_arrows(rows.iter().any(|row| row.partial));
    d.set_folders(model(rows));
}
fn model(rows: Vec<ActivityRow>) -> ModelRc<ActivityRow> {
    ModelRc::new(VecModel::from(rows))
}
fn metric(title: &str, value: String, detail: String) -> ActivityRow {
    ActivityRow {
        title: t(title).into(),
        value: value.into(),
        detail: detail.into(),
        ..Default::default()
    }
}
fn size(n: Option<u64>) -> String {
    n.map(format_bytes).unwrap_or_else(|| "—".into())
}
fn signed(n: i128) -> String {
    let sign = if n > 0 {
        "+"
    } else if n < 0 {
        "−"
    } else {
        ""
    };
    let amount = n.unsigned_abs();
    if amount > u128::from(u64::MAX) {
        return format!("{sign}{:.1} EiB", amount as f64 / (1u64 << 60) as f64);
    }
    format!("{sign}{}", format_bytes(amount as u64))
}
fn folder_timestamp(snapshot: &Snapshot) -> String {
    snapshot
        .folder_sampled
        .map(local_date)
        .unwrap_or_else(|| t("Sampling…"))
}
fn interval(ms: u64) -> String {
    if ms == 0 {
        t("Sampling…")
    } else {
        format!("{:.1} s", ms as f64 / 1000.)
    }
}
fn folder_rows(locations: &[LocationChange], compact: bool) -> Vec<ActivityRow> {
    let max = locations
        .iter()
        .map(|v| v.delta().unsigned_abs())
        .max()
        .unwrap_or(0)
        .max(1);
    locations
        .iter()
        .map(|v| {
            let partial = !v.complete || v.uncertain > 0;
            let [added, edited, removed] =
                [v.added, v.modified, v.removed].map(|files| number(files.into()));
            let counts = format!("{added}  /  {edited}  /  {removed}");
            let detail = if partial {
                if v.uncertain > 0 {
                    format!(
                        "{}  {}   ·   {}",
                        t("Known paths excluded"),
                        number(v.uncertain.into()),
                        t("View details")
                    )
                } else {
                    format!(
                        "{}   ·   {}",
                        t("Folder measurement incomplete"),
                        t("View details")
                    )
                }
            } else if compact {
                format!(
                    "{} · {} · {}",
                    count(v.added.into(), "1 added", "{} added"),
                    count(v.modified.into(), "1 edited", "{} edited"),
                    count(v.removed.into(), "1 removed", "{} removed")
                )
            } else {
                v.path.clone()
            };
            ActivityRow {
                title: v.label.as_str().into(),
                detail: detail.into(),
                value: signed(v.delta()).into(),
                before: format_bytes(v.before).into(),
                after: format_bytes(v.after).into(),
                counts: counts.into(),
                fraction: v.delta().unsigned_abs() as f32 / max as f32,
                partial,
            }
        })
        .collect()
}

pub(super) fn bind(w: &MainWindow, state: Shared<ActivityState>) {
    let data = w.global::<ActivityData>();
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_inspect(move |row| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().inspect(&w, row);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_issue_filter(move |scope, query| {
        if let Some(w) = weak.upgrade() {
            let d = w.global::<ActivityData>();
            if d.get_show_issues() {
                s.borrow().inspection.filter(&d, scope, &query);
            }
        }
    });
    let weak = w.as_weak();
    data.on_copy_path(move |path| {
        if let Some(w) = weak.upgrade() {
            w.invoke_copy_text(path);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_installer_action(move |action| {
        let Some(w) = weak.upgrade() else { return };
        let mut state = s.borrow_mut();
        if let Err(e) = state.installer_action(&w, action.as_str()) {
            w.set_notice(diagnostic(e).into());
        }
        state.present(&w);
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_primary_action(move |section| {
        let Some(w) = weak.upgrade() else { return };
        let mut state = s.borrow_mut();
        if let Err(e) = state.primary(&w, section) {
            w.set_notice(diagnostic(e).into());
        }
        state.present(&w);
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_secondary_action(move |section| {
        let Some(w) = weak.upgrade() else { return };
        let mut state = s.borrow_mut();
        if section != state.section {
            return;
        }
        match section {
            INSTALL if matches!(state.tracker, Session::Baseline(_) | Session::Running(_)) => {
                state.tracker = Session::Idle;
                state.installer.clear(&w.global::<ActivityData>());
            }
            LIVE if state.monitor.is_none() => {
                state.snapshot = None;
                state.clear_inspection(&w);
            }
            _ => return,
        }
        state.present(&w);
    });
    let weak = w.as_weak();
    data.on_history(move |delta| {
        let Some(w) = weak.upgrade() else { return };
        let mut state = state.borrow_mut();
        if state.section != INSTALL || !matches!(state.tracker, Session::Idle) {
            return;
        }
        if let Some(i) = state
            .selected
            .checked_add_signed(delta as isize)
            .filter(|i| *i < state.history.len())
        {
            state.selected = i;
            state.present(&w);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labelled(label: &str) -> InstallReport {
        InstallReport {
            label: label.into(),
            ..activity::sample_install_report()
        }
    }

    fn labels(state: &ActivityState) -> Vec<&str> {
        state.history.iter().map(|r| r.label.as_str()).collect()
    }

    fn settle(state: &mut ActivityState, w: &MainWindow) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while matches!(state.load, Load::Reading(_)) {
            assert!(std::time::Instant::now() < deadline, "history was not read");
            state.tick(w);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    #[test]
    fn a_failed_history_read_is_tried_again_and_never_hides_saved_sessions() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static READS: AtomicUsize = AtomicUsize::new(0);
        // The first read fails, as when another program holds the document.
        // Later reads find two saved sessions and, after the third session
        // was saved, that one too.
        fn saved() -> io::Result<Vec<InstallReport>> {
            match READS.fetch_add(1, Ordering::SeqCst) {
                0 => Err(io::Error::new(
                    io::ErrorKind::ResourceBusy,
                    "The document is in use.",
                )),
                1 => Ok(vec![labelled("Second"), labelled("First")]),
                _ => Ok(vec![labelled("Third"), labelled("Second"), labelled("First")]),
            }
        }
        super::super::shots::install().unwrap();
        let w = MainWindow::new().unwrap();
        let mut state = ActivityState::new(false);
        // Reading is the same on every platform.
        state.blocked = false;
        state.reader = saved;
        state.refresh(&w, INSTALL);
        settle(&mut state, &w);
        assert!(matches!(state.load, Load::Pending));
        assert!(state.history.is_empty());
        assert!(!w.get_notice().is_empty());
        // The next visit reads again and shows every saved session.
        w.set_notice(Default::default());
        state.refresh(&w, 0);
        state.refresh(&w, INSTALL);
        settle(&mut state, &w);
        assert!(matches!(state.load, Load::Ready));
        assert_eq!(labels(&state), ["Second", "First"]);
        assert!(w.get_notice().is_empty());
        // A new window whose first read fails records a session. Once it is
        // saved, the window reads the history again instead of showing the
        // new session alone.
        READS.store(0, Ordering::SeqCst);
        let mut state = ActivityState::new(false);
        state.blocked = false;
        state.reader = saved;
        state.refresh(&w, INSTALL);
        settle(&mut state, &w);
        assert!(matches!(state.load, Load::Pending));
        READS.store(2, Ordering::SeqCst);
        state.completed(&w, labelled("Third"), None);
        settle(&mut state, &w);
        assert_eq!(labels(&state), ["Third", "Second", "First"]);
        // A session that couldn't be saved stays listed first when the
        // history is read again.
        let mut state = ActivityState::new(false);
        state.blocked = false;
        state.reader = saved;
        READS.store(0, Ordering::SeqCst);
        state.refresh(&w, INSTALL);
        settle(&mut state, &w);
        state.completed(&w, labelled("Unsaved"), Some("Disk full".into()));
        assert!(matches!(state.load, Load::Pending));
        state.refresh(&w, INSTALL);
        settle(&mut state, &w);
        assert_eq!(labels(&state), ["Unsaved", "Second", "First"]);
    }

    #[test]
    fn windows_activity_is_available_in_every_process_role() {
        let live = ActivityState::new(false);
        assert_eq!(live.blocked, !cfg!(windows));
        assert!(
            matches!(live.load, Load::Pending),
            "real sessions must load installation history"
        );
        let demo = ActivityState::new(true);
        assert!(!demo.blocked);
        assert!(
            matches!(demo.load, Load::Ready),
            "demo sessions must not access installation history"
        );
    }

    #[test]
    fn folder_time_follows_the_comparison_even_when_processes_refresh() {
        let mut sample = Snapshot::default();
        assert_eq!(folder_timestamp(&sample), t("Sampling…"));
        sample.folder_sampled = Some(1_796_514_888);
        sample.interval_ms = 2_000;
        let shown = folder_timestamp(&sample);
        assert_eq!(shown, local_date(1_796_514_888));
        sample.interval_ms = 2_135;
        assert_eq!(folder_timestamp(&sample), shown);
        sample.folder_sampled = Some(1_796_514_898);
        assert_ne!(folder_timestamp(&sample), shown);
    }
    #[test]
    fn activity_rows_preserve_signs_and_partial_results() {
        let report = activity::sample_install_report();
        let rows = folder_rows(&report.locations, false);
        assert!(rows.iter().any(|r| r.partial && r.detail.contains('3')));
        assert!(rows.iter().any(|r| r.value.starts_with('−')));
        assert!(rows.iter().any(|r| r.value.starts_with('+')));
        assert!(rows.iter().all(|r| (0.0..=1.0).contains(&r.fraction)));
        assert_eq!(signed(0), "0 B");
    }
}

// Hold the inspected interval apart from the continuously updated counters.
// A search or a row selection must never jump to a newer PID or location.
#[derive(Default)]
struct Inspection {
    rows: Vec<(bool, String, ActivityIssue)>,
    folder: Option<String>,
    summary: String,
}

impl Inspection {
    fn filter(&self, d: &ActivityData<'_>, scope: i32, query: &str) {
        let needle = query.trim().to_lowercase();
        let mut rows = Vec::new();
        for (process, group, item) in &self.rows {
            if match scope {
                1 => !*process,
                2 => *process,
                3 => self.folder.as_ref() != Some(group),
                _ => false,
            } {
                continue;
            }
            if needle.is_empty()
                || [&item.title, &item.location, &item.reason, &item.detail]
                    .iter()
                    .any(|s| s.to_lowercase().contains(&needle))
            {
                rows.push(item.clone());
            }
        }
        d.set_issue_query(query.into());
        d.set_issue_scope(scope);
        d.set_issue_summary(
            if scope == 3 {
                self.folder.as_deref().unwrap_or_default()
            } else {
                &self.summary
            }
            .into(),
        );
        d.set_issue_index(0);
        d.set_issues(ModelRc::new(VecModel::from(rows)));
    }

    fn add(&mut self, o: &Observation, tracker: bool, row: Option<&LocationChange>) {
        let clean = crate::Core::spacemap::safe_display;
        let phase = match (tracker, o.stage) {
            (true, 1) => t("Initial reading"),
            (true, 2) => t("Follow-up"),
            (false, 1) => t("Previous reading"),
            (false, 2) => t("Latest reading"),
            _ => String::new(),
        };
        let mut reason = clean(&t(&o.reason));
        if let Some(code) = o.code {
            reason.push_str(&format!("   ·   {} {code}", t("Windows error")));
        }
        let mut explanation = Vec::new();
        let (title, location, copyable) = if let Some(pid) = o.pid {
            explanation.push(t(
                "A missing counter in either reading prevents a write rate calculation.",
            ));
            let mut label = clean(&o.location);
            if pid == 0 {
                label = t("Process list");
            } else if label.is_empty() || label == format!("PID {pid}") {
                label = format!("PID {pid}");
            } else {
                label.push_str(&format!("   ·   PID {pid}"));
            }
            (label, phase, false)
        } else {
            let mut title = if let Some(row) = row {
                explanation.push(format!(
                    "{}    {}  /  {}  /  {}\n{}    {}",
                    t("Added / edited / removed"),
                    row.added,
                    row.modified,
                    row.removed,
                    t("Change"),
                    signed(row.delta())
                ));
                explanation.push(t(
                    "The size change covers comparable files. Edits can leave the total unchanged.",
                ));
                if row.uncertain > 0 {
                    explanation.push(format!("{}  {}. {}",t("Known paths excluded"),row.uncertain,t("Only known paths missing from one incomplete reading count as uncertain.")));
                }
                clean(&row.label)
            } else if o.reason == "Free space could not be measured." {
                t("System drive")
            } else {
                t("Folder coverage")
            };
            if !phase.is_empty() {
                title.push_str("   ·   ");
                title.push_str(&phase);
            }
            let location = clean(&o.location);
            let copyable = location.starts_with('/')
                || location.as_bytes().get(1) == Some(&b':')
                || location.starts_with(r"\\");
            (title, location, copyable)
        };
        self.rows.push((
            o.pid.is_some(),
            o.group.clone(),
            ActivityIssue {
                title: title.into(),
                location: location.into(),
                reason: reason.into(),
                detail: explanation.join("\n\n").into(),
                copyable,
            },
        ));
    }

    fn folders(
        &mut self,
        obs: &[Observation],
        rows: &[LocationChange],
        tracker: bool,
        limited: bool,
    ) {
        let lookup: std::collections::HashMap<_, _> =
            rows.iter().map(|r| (r.path.as_str(), r)).collect();
        let mut covered = std::collections::HashSet::new();
        for o in obs {
            if !o.group.is_empty() {
                covered.insert(o.group.as_str());
            }
            self.add(o, tracker, lookup.get(o.group.as_str()).copied());
        }
        for row in rows.iter().filter(|r| !r.complete || r.uncertain > 0) {
            if !covered.contains(row.path.as_str()) {
                let inherited = obs.iter().find(|o| {
                    o.pid.is_none()
                        && !o.group.is_empty()
                        && row
                            .path
                            .strip_prefix(&o.group)
                            .is_some_and(|s| s.starts_with(['/', '\\']))
                });
                let mut issue = inherited.cloned().unwrap_or_else(|| Observation {
                    location: row.path.clone(),
                    reason: if limited {
                        "Some details were omitted to keep the record within its size limit."
                    } else if tracker && obs.is_empty() {
                        "This folder was only partly measured. The original cause was not recorded."
                    } else {
                        "A folder could not be fully measured. Confirmed changes are still shown."
                    }
                    .into(),
                    ..Default::default()
                });
                issue.group = row.path.clone();
                self.add(&issue, tracker, Some(row));
            }
        }
    }
}

impl ActivityState {
    fn clear_inspection(&mut self, w: &MainWindow) {
        let d = w.global::<ActivityData>();
        d.set_show_issues(false);
        d.set_issues(Default::default());
        d.set_issue_summary(Default::default());
        d.set_issue_query(Default::default());
        self.inspection = Default::default();
    }
    fn inspect(&mut self, w: &MainWindow, index: i32) {
        let d = w.global::<ActivityData>();
        if !d.get_partial() || !d.get_has_data() {
            return;
        }
        let mut view = Inspection::default();
        let locations = if self.section == INSTALL {
            let Some(report) = self.history.get(self.selected) else {
                return;
            };
            view.summary = d.get_context().to_string();
            view.folders(
                &report.observations,
                &report.locations,
                true,
                report.details_limited,
            );
            for (stage, reading) in [(1, report.before_free), (2, report.after_free)] {
                if reading.is_none() {
                    view.add(
                        &Observation {
                            stage,
                            reason: "Free space could not be measured.".into(),
                            ..Default::default()
                        },
                        true,
                        None,
                    );
                }
            }
            if report.details_limited || view.rows.is_empty() {
                let msg = if report.details_limited {
                    "Some details were omitted to keep the record within its size limit."
                } else {
                    "This session did not record individual causes. Track another installation for details."
                };
                view.add(
                    &Observation {
                        reason: msg.into(),
                        ..Default::default()
                    },
                    true,
                    None,
                );
            }
            &report.locations
        } else if self.section == LIVE {
            let Some(s) = &self.snapshot else { return };
            let previous = s
                .observations
                .iter()
                .filter(|o| o.pid.is_some_and(|p| p != 0) && o.stage == 1)
                .count();
            view.summary = format!(
                "{}    ·    {}  {}    ·    {}  {}",
                t("Unavailable processes"),
                t("Latest reading"),
                number(s.unreadable_processes as u128),
                t("Previous reading"),
                number(previous as u128)
            );
            view.folders(&s.observations, &s.locations, false, false);
            if s.free.is_none() {
                view.add(
                    &Observation {
                        reason: "Free space could not be measured.".into(),
                        stage: 2,
                        ..Default::default()
                    },
                    false,
                    None,
                );
            }
            if s.process_partial && !s.observations.iter().any(|o| o.pid.is_some()) {
                view.add(
                    &Observation {
                        reason:
                            "Process readings were incomplete. Individual causes were not recorded."
                                .into(),
                        pid: Some(0),
                        ..Default::default()
                    },
                    false,
                    None,
                );
            }
            if view.rows.is_empty() {
                view.add(&Observation{reason:"The original cause was not recorded. Run Live Monitor again for details.".into(),..Default::default()},false,None);
            }
            &s.locations
        } else {
            return;
        };
        if let Some(row) = locations
            .get(index as usize)
            .filter(|r| !r.complete || r.uncertain > 0)
        {
            view.folder = Some(row.path.clone());
        }
        view.filter(&d, if view.folder.is_some() { 3 } else { 0 }, "");
        self.inspection = view;
        d.set_show_issues(true);
    }
}
