//! Slint owns the view. Only a live, reviewed selection can enter the cleanup worker.
use crate::Core::localise::diagnostic;
use crate::MainWindow::{
    bindings::*,
    tray::{Tray, TrayEvent},
};
use crate::{
    Controls::card::{self, Receipt},
    Core::{
        engine::{Change, Finding, Outcome},
        format_bytes,
        localise::{self, t},
        number,
        platform::{self, compression::Method},
        storage::{self, Settings},
    },
    MainWindow::background::Background,
};
use slint::{ComponentHandle, Model, VecModel};
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::mpsc,
    time::{Duration, Instant},
};
mod activity;
mod cleanup;
mod compact;
mod compare;
mod costs;
mod done;
mod duplicates;
mod footprint;
mod jobs;
mod map;
mod planner;
mod reports;
mod settings;
mod shots;
mod system;
mod timeline;

const HOME: i32 = 0;
const RESULTS: i32 = 1;
const MAP: i32 = 2;
const REPORTS: i32 = 3;
const SETTINGS: i32 = 4;
const ABOUT: i32 = 5;
const PROGRESS: i32 = 6;
const DONE: i32 = 7;
const INSIGHTS: i32 = 8;
const SYSTEM: i32 = 9;
const REWIND: i32 = 0;
const GOAL: i32 = 1;
const SIMULATE: i32 = 2;
const REGROWTH: i32 = 3;
const FORECAST: i32 = 4;
const APPS: i32 = 5;
const INSTALL: i32 = 6;
const MONITOR: i32 = 7;
const DUPLICATES: i32 = 8;
const HEALTH: i32 = 9;
const COMPARE: i32 = 10;

const DEMO_SPACE: [(u64, u64); 2] = [(14 << 30, 256 << 30), (212 << 30, 960 << 30)];

/// The names in the menu under Insights.
const TOOLS: [(i32, &str); 11] = [
    (REWIND, "Rewind"),
    (COMPARE, "Compare"),
    (GOAL, "Make room"),
    (SIMULATE, "Simulator"),
    (REGROWTH, "Regrowth"),
    (FORECAST, "Forecast"),
    (APPS, "Apps"),
    (HEALTH, "Drive Health"),
    (INSTALL, "Installs"),
    (MONITOR, "Live activity"),
    (DUPLICATES, "Duplicates"),
];

/// Put the menu under Insights in alphabetical order, in the language shown.
fn sort_tools(w: &MainWindow) {
    let mut tools = TOOLS.map(|(section, name)| (section, t(name)));
    tools.sort_by(|a, b| localise::compare(&a.1, &b.1));
    let names: Vec<slint::SharedString> = tools.iter().map(|(_, name)| name.into()).collect();
    // Setting the same names again would take the focus off the menu.
    if !w.get_tool_names().iter().eq(names.iter().cloned()) {
        w.set_tool_sections(slint::ModelRc::from(tools.map(|(section, _)| section)));
        w.set_tool_names(slint::ModelRc::from(names.as_slice()));
    }
}
type Shared<T> = Rc<RefCell<T>>;
fn shared<T>(value: T) -> Shared<T> {
    Rc::new(RefCell::new(value))
}

// Report paths are informational. Keep them out of the global warning
// channel so dismissing the popup cannot erase an unrelated failure.
fn report_saved(w: &MainWindow, path: &std::path::Path) {
    w.set_saved_report_detail(Default::default());
    w.set_saved_report_path(path.to_string_lossy().as_ref().into());
}

struct App {
    demo: bool,
    standalone: bool,
    before: Option<(u64, u64)>,
    /// The drive whose files are being compressed.
    repacked_on: Option<char>,
    /// Free and total space of the demo's drives, C: and D:.
    demo_space: [(u64, u64); 2],
    background: Background,
    last_tick: Instant,
    prefs: Shared<settings::Preferences>,
    cleanup: Shared<cleanup::CleanupState>,
    reports: Shared<reports::ReportState>,
    map: Shared<map::MapState>,
    done: Shared<done::DoneState>,
    history: Shared<crate::Core::history::History>,
    timeline: Shared<timeline::TimelineState>,
    planner: Shared<planner::PlannerState>,
    footprint: Shared<footprint::FootprintState>,
    activity: Shared<activity::ActivityState>,
    duplicates: Shared<duplicates::DuplicateState>,
    system: Shared<system::SystemState>,
    compare: Shared<compare::CompareState>,
    last_sample: Option<Instant>,
    last_health: Option<Instant>,
    scan_return: Option<i32>,
    job: Option<jobs::Job>,
    exit_requested: bool,
    old_documents: Option<OldDocuments>,
}

/// Documents still moving from a folder an earlier version used, and the
/// progress text last shown for them.
struct OldDocuments {
    moving: std::sync::Arc<storage::Moving>,
    shown: String,
}

/// What an earlier version's folder still holds once nothing more moves
/// from it in this session.
fn old_documents_notice() -> Option<String> {
    if storage::migration_pending() {
        return Some(t(
            "Some documents remain in the old Desktop folder. Check for conflicting, unreadable or encrypted files and files with alternate data streams.",
        ));
    }
    if storage::data_migration_pending() {
        return Some(t(
            "Some documents remain in your old folder inside SpaceClarity’s Data folder. Check for conflicting, unreadable or encrypted files and files with alternate data streams.",
        ));
    }
    None
}

enum Event {
    Page(i32),
    Tool(i32),
    Scan,
    Clean(Vec<Finding>, bool, bool, u64),
    /// Move duplicate copies to the Recycle Bin, or replace them with hard
    /// links.
    Recycle(Vec<crate::Core::engine::duplicates::Choice>, bool, u64),
    /// Move files and folders of the map to the Recycle Bin.
    Discard(Vec<crate::Core::engine::chosen::Item>, u64),
    /// Compress folders. Without a method, store their files as before.
    Repack(
        Vec<crate::Core::engine::compact::Place>,
        Option<Method>,
        u64,
    ),
    /// Scan this drive in Disk Atlas.
    MapDrive(char),
    Cancel,
    ViewResults,
    Browse,
    Language,
    Escape,
    Close,
    Quit,
    Elevate,
    /// Restart as administrator, and come back to the startup items.
    ElevateHere,
}
fn capacity(name: String, reading: Option<(u64, u64)>) -> Capacity {
    let Some((free, total)) = card::valid_space(reading) else {
        return Capacity {
            name: name.into(),
            total: t("Unavailable").into(),
            ..Default::default()
        };
    };
    Capacity {
        name: name.into(),
        free: format_bytes(free).into(),
        total: format_bytes(total).into(),
        used: format_bytes(total - free).into(),
        fraction: ((total - free) as f64 / total as f64) as f32,
        known: true,
    }
}
const HOME_HISTORY_DAYS: u32 = 30;
/// How long Home waits for the other drives. One that is asleep is added when
/// it answers.
const DRIVE_WAIT: Duration = Duration::from_millis(60);

// Summarise recorded endpoints. Never infer a missing reading from live capacity.
fn home_history(mut readings: impl Iterator<Item = u64>) -> (String, String) {
    let Some(first) = readings.next() else {
        return (t("Space Rewind"), t("No readings"));
    };
    let (n, last) = readings.fold((1usize, first), |(n, _), free| (n + 1, free));
    if n == 1 {
        return (t("Space Rewind"), t("One reading"));
    }
    let change = match last.cmp(&first) {
        std::cmp::Ordering::Less => t("{} less free").replace("{}", &format_bytes(first - last)),
        std::cmp::Ordering::Greater => t("{} more free").replace("{}", &format_bytes(last - first)),
        std::cmp::Ordering::Equal => t("No change"),
    };
    (
        change,
        t("Across {} readings").replace("{}", &number(n as u128)),
    )
}

fn show_home_history(w: &MainWindow, readings: impl Iterator<Item = u64>) {
    let (headline, detail) = home_history(readings);
    let ui = w.global::<Drives>();
    ui.set_history_headline(headline.into());
    ui.set_history_detail(detail.into());
}

#[cfg(test)]
mod interaction;

impl App {
    fn new(demo: bool, standalone: bool, s: Settings, tray: Option<Tray>, blocked: bool) -> Self {
        let isolated = demo || standalone;
        let history = shared(crate::Core::history::History::open(demo, standalone));
        let cleanup = shared(cleanup::CleanupState::new(isolated));
        let scans = costs::Scans::default();
        let look = map::tree::Look::of(&s);
        let map = shared(map::MapState::new(isolated, scans.clone(), look));
        Self {
            demo,
            standalone,
            before: None,
            repacked_on: None,
            demo_space: DEMO_SPACE,
            background: Background::new(),
            last_tick: Instant::now(),
            prefs: shared(settings::Preferences::new(s, tray, isolated, blocked)),
            planner: shared(planner::PlannerState::new(isolated, cleanup.clone(), scans)),
            timeline: shared(timeline::TimelineState::new(demo, history.clone())),
            activity: shared(activity::ActivityState::new(isolated)),
            footprint: shared(footprint::FootprintState::new(isolated)),
            duplicates: shared(duplicates::DuplicateState::new(isolated)),
            system: shared(system::SystemState::new(isolated)),
            compare: shared(compare::CompareState::new(isolated)),
            history,
            cleanup,
            scan_return: None,
            last_sample: None,
            last_health: None,
            reports: shared(reports::ReportState::new(demo, &map)),
            map,
            done: shared(done::DoneState::default()),
            job: None,
            exit_requested: false,
            old_documents: None,
        }
    }

    /// Show how many documents have moved from an earlier version's folder,
    /// unless the notice was closed or replaced, then what remains.
    fn old_documents(&mut self, w: &MainWindow) {
        let Some(old) = &mut self.old_documents else {
            return;
        };
        let current = w.get_notice().to_string();
        let ours = current == old.shown;
        if old.moving.finished() {
            if ours || current.is_empty() {
                w.set_notice(old_documents_notice().unwrap_or_default().into());
            }
            self.old_documents = None;
            return;
        }
        let (done, total) = old.moving.progress();
        if ours && total > 0 {
            let text = t("Moving documents from an earlier version: {} of {}")
                .replacen("{}", &number(done as u128), 1)
                .replacen("{}", &number(total as u128), 1);
            if text != current {
                w.set_notice(text.as_str().into());
            }
            old.shown = text;
        }
    }

    fn space(&self) -> Option<(u64, u64)> {
        self.space_on(None)
    }
    /// The free and total space of a drive, or of the system's.
    fn space_on(&self, drive: Option<char>) -> Option<(u64, u64)> {
        if self.demo {
            return Some(self.demo_space[usize::from(drive == Some('D'))]);
        }
        let root = drive.map_or_else(platform::system_drive, |letter| {
            PathBuf::from(format!(r"{letter}:\"))
        });
        platform::disk_space(&root).ok()
    }
    fn drives(&self, w: &MainWindow) {
        self.show_drives(w, || platform::drive_spaces(DRIVE_WAIT));
    }
    fn show_drives(&self, w: &MainWindow, spaces: impl FnOnce() -> Vec<(PathBuf, (u64, u64))>) {
        if self.standalone {
            return;
        }
        let ui = w.global::<Drives>();
        show_home_history(
            w,
            self.history.borrow().system_free_space(HOME_HISTORY_DAYS),
        );
        let root = if self.demo {
            PathBuf::from(r"C:\")
        } else {
            platform::system_drive()
        };
        let drive = root.to_string_lossy();
        ui.set_system(capacity(
            format!("{} ({})", t("System drive"), drive.trim_end_matches('\\')),
            self.space(),
        ));
        ui.set_can_elevate(!self.demo && !platform::standard_session_blocked());
        let extra = if self.demo {
            vec![capacity(
                format!("{} (D:)", t("Games")),
                Some(self.demo_space[1]),
            )]
        } else {
            spaces()
                .into_iter()
                .filter(|(p, _)| p != &root)
                .map(|(p, space)| {
                    capacity(
                        format!(
                            "{} ({})",
                            t("Drive"),
                            p.to_string_lossy().trim_end_matches('\\')
                        ),
                        Some(space),
                    )
                })
                .collect()
        };
        ui.set_others(Rc::new(VecModel::from(extra)).into());
    }
    fn page(&self, w: &MainWindow, page: i32) {
        if self.standalone && !matches!(page, MAP | REPORTS | ABOUT) {
            return;
        }
        match page {
            HOME => self.drives(w),
            RESULTS if w.get_scanned() => self.cleanup.borrow_mut().refresh(w),
            MAP => self.map.borrow_mut().refresh(w),
            REPORTS => self.reports.borrow_mut().refresh(w),
            SETTINGS => self.prefs.borrow_mut().refresh(w),
            DONE => self.done.borrow_mut().refresh(w),
            INSIGHTS => self.refresh_tool(w),
            SYSTEM => self.system.borrow_mut().refresh(w),
            ABOUT | PROGRESS => (),
            _ => return,
        }
        w.set_page(page);
    }
    fn refresh_tool(&self, w: &MainWindow) {
        sort_tools(w);
        let section = w.get_section();
        match section {
            REWIND | REGROWTH | FORECAST | HEALTH => self.timeline.borrow_mut().refresh(w, section),
            GOAL | SIMULATE => {
                let mut state = self.planner.borrow_mut();
                if self.demo {
                    state.set_demo_space(self.demo_space);
                }
                state.refresh(w, section);
            }
            APPS => self.footprint.borrow_mut().refresh(w),
            INSTALL | MONITOR => self.activity.borrow_mut().refresh(w, section),
            DUPLICATES => self.duplicates.borrow_mut().refresh(w),
            COMPARE => self.compare.borrow_mut().refresh(w),
            _ => (),
        }
    }

    fn open_tool(&self, w: &MainWindow, section: i32) {
        if !self.standalone && (REWIND..=COMPARE).contains(&section) {
            if w.get_page() == HOME && section == REWIND {
                self.timeline.borrow_mut().select_system_history();
            }
            w.set_section(section);
            self.page(w, INSIGHTS);
        }
    }

    fn launch(&mut self, w: &MainWindow, job: jobs::Job) {
        self.background.cancel();
        w.set_notice(Default::default());
        w.set_busy(true);
        job.refresh(w);
        self.job = Some(job);
        w.set_page(PROGRESS);
    }
    fn start_scan(&mut self, w: &MainWindow) {
        if self.standalone
            || self.job.is_some()
            || w.get_save_popup_visible()
            || self.prefs.borrow().hibernating()
            || w.global::<MapData>().get_busy()
            || w.global::<CleanupData>().get_confirming()
            || w.global::<DuplicateData>().get_confirming()
            || w.global::<CompactData>().get_confirming()
            || w.global::<MapData>().get_confirming()
        {
            return;
        }
        if !self.demo
            && let Err(error) = platform::elevation()
        {
            w.set_notice(diagnostic(error).into());
            return;
        }
        self.scan_return = (w.get_page() == INSIGHTS && matches!(w.get_section(), GOAL | SIMULATE))
            .then(|| w.get_section());
        self.cleanup.borrow_mut().load(w, vec![]);
        w.set_scanned(false);
        let readonly = self.prefs.borrow().settings.include_readonly_caches;
        let places = self.history.borrow().places();
        let projects = self.prefs.borrow().settings.scope();
        self.launch(w, jobs::Job::scan(self.demo, readonly, places, projects));
        if !self.demo
            && platform::standard_session_blocked()
            && !crate::Core::catalog::user_access_available()
        {
            w.set_notice(t("Only Windows locations are available. Reopen as the signed-in user to scan personal files.").into());
        }
    }
    fn findings(&mut self, w: &MainWindow, items: Vec<Finding>) {
        debug_assert!(self.demo);
        self.accept_scan(w, jobs::ScanResult::demo(items));
    }

    fn accept_scan(&mut self, w: &MainWindow, scan: jobs::ScanResult) {
        let jobs::ScanResult {
            items,
            report,
            saved,
            empty,
            gaps,
        } = scan;
        if gaps {
            w.set_notice(t("Some folders could not be checked. Review Project Folders and Your Rules in Settings.").into());
        }
        let mut path = String::new();
        if let Some(result) = saved {
            match result {
                Ok(file) => {
                    path = file.to_string_lossy().into_owned();
                    report_saved(w, &file);
                }
                Err(e) => w.set_notice(
                    format!("{} {}", t("Could not save scan report."), diagnostic(e)).into(),
                ),
            }
        }
        let without = self.prefs.borrow().settings.scope().left_out();
        self.history
            .borrow_mut()
            .record_scan(&report, &empty, without, self.space());
        self.reports.borrow_mut().load(w, report, path);
        self.load_review(w, items);
    }

    fn load_review(&mut self, w: &MainWindow, items: Vec<Finding>) {
        let mut c = self.cleanup.borrow_mut();
        c.load(w, items);
        let (safe, review) = c.totals();
        w.set_safe(format_bytes(safe).into());
        w.set_review(format_bytes(review).into());
        w.set_scanned(true);
    }

    // Finish saving reports and updating history at scan time. The summary stays
    // on screen until the user explicitly chooses where to go.
    fn view_results(&mut self, w: &MainWindow) {
        if let Some(section) = self.scan_return.take() {
            self.open_tool(w, section);
        } else {
            w.set_page(RESULTS);
        }
    }
    fn finish(&mut self, w: &MainWindow, mut result: Outcome) -> Receipt {
        if self.demo {
            self.reports.borrow_mut().record_demo(&result);
        } else if let Err(e) = storage::receipts::record(&result, false) {
            result.messages.push(format!(
                "{} {}",
                t("Could not save cleanup history."),
                diagnostic(e)
            ));
        }
        let repacked = result.repacked;
        // Compressed files are often on another drive than Windows is.
        let drive = self.repacked_on.take();
        if self.demo {
            let (freed, taken) = match repacked {
                Some(done) if done.change == Change::Unpacked => (0, done.bytes),
                Some(done) => (done.bytes, 0),
                None => (result.bytes, 0),
            };
            let space = &mut self.demo_space[usize::from(drive == Some('D'))];
            space.0 = space
                .0
                .saturating_add(freed)
                .saturating_sub(taken)
                .min(space.1);
        }
        // Only permanently removed bytes count. Demo preferences stay in
        // memory, so the simulated Home and Settings totals agree as well.
        {
            let mut p = self.prefs.borrow_mut();
            p.add_removed(w, result.bytes);
            p.refresh(w);
        }
        let receipt = Receipt {
            removed_bytes: result.bytes,
            permanent_files: result.permanently_removed_files(),
            recycled_bytes: result.recycled_bytes,
            recycled_files: result.recycled_files,
            handoffs: result.handoffs,
            skipped: result.skipped,
            system_actions: result.system_actions,
            before: card::valid_space(self.before),
            after: card::valid_space(self.space_on(drive)),
            simulated: self.demo,
            repacked,
            drive,
        };
        self.history
            .borrow_mut()
            .record_cleanup(&result.recovered, card::valid_space(self.space()));
        // Compressing removes nothing, so what the last scan found stands.
        if repacked.is_none_or(|done| done.change == Change::Linked) {
            self.cleanup.borrow_mut().load(w, Vec::new());
            w.set_scanned(false);
        }
        self.done
            .borrow_mut()
            .load(w, receipt.clone(), result.messages, result.skips);
        receipt
    }
    fn event(&mut self, w: &MainWindow, event: Event) -> Result<(), String> {
        if self.exit_requested {
            return Ok(());
        }
        // A queued key or pointer action for the underlying page must not
        // trigger navigation or cleanup after a save has opened the dialog.
        if w.get_save_popup_visible() {
            match event {
                Event::Escape => {
                    w.set_saved_report_path(Default::default());
                    return Ok(());
                }
                Event::Close | Event::Quit | Event::Language => {}
                _ => return Ok(()),
            }
        }
        let idle = self.job.is_none()
            && !w.global::<MapData>().get_busy()
            && !w.global::<CleanupData>().get_confirming()
            && !w.global::<DuplicateData>().get_confirming()
            && !w.global::<CompactData>().get_confirming()
            && !w.global::<MapData>().get_confirming();
        match event {
            Event::Page(page) if idle => self.page(w, page),
            Event::Tool(section) if idle => self.open_tool(w, section),
            Event::Scan => self.start_scan(w),
            Event::Clean(items, recycle, readonly, generation)
                if !self.standalone
                    && idle
                    && !self.prefs.borrow().hibernating()
                    && w.get_page() == RESULTS
                    && w.get_scanned()
                    && !items.is_empty()
                    && self.cleanup.borrow().generation() == generation
                    && readonly == self.prefs.borrow().settings.include_readonly_caches
                    && recycle == w.get_recycle_downloads() =>
            {
                if !self.demo {
                    platform::elevation().map_err(|error| error.to_string())?;
                }
                self.before = self.space();
                let projects = self.prefs.borrow().settings.scope();
                self.launch(
                    w,
                    jobs::Job::clean(self.demo, items, recycle, readonly, projects),
                );
            }
            Event::Recycle(choices, links, generation)
                if !self.standalone
                    && idle
                    && !self.prefs.borrow().hibernating()
                    && w.get_page() == INSIGHTS
                    && w.get_section() == DUPLICATES
                    && !choices.is_empty()
                    && self.duplicates.borrow().generation() == generation =>
            {
                if links {
                    // Space becomes free where most of the copies are.
                    self.repacked_on = duplicates::main_drive(&choices);
                    self.before = self.space_on(self.repacked_on);
                    self.launch(w, jobs::Job::link(self.demo, choices));
                } else {
                    self.before = self.space();
                    self.launch(w, jobs::Job::recycle(self.demo, choices));
                }
            }
            Event::Discard(items, generation)
                if !self.standalone
                    && idle
                    && !self.prefs.borrow().hibernating()
                    && w.get_page() == MAP
                    && !items.is_empty()
                    && self.map.borrow().generation() == generation =>
            {
                let (source, drive) = {
                    let map = self.map.borrow();
                    (map.source(), map.drive())
                };
                if let Some(source) = source {
                    self.repacked_on = drive;
                    self.before = self.space_on(drive);
                    self.launch(w, jobs::Job::discard(self.demo, items, source));
                }
            }
            Event::Repack(places, method, generation)
                if !self.standalone
                    && idle
                    && !self.prefs.borrow().hibernating()
                    && w.get_page() == INSIGHTS
                    && w.get_section() == GOAL
                    && !places.is_empty()
                    && self.planner.borrow().compact.generation() == generation =>
            {
                // The folders of one list are all on the same drive.
                self.repacked_on = crate::Core::planner::letter(&places[0].path);
                self.before = self.space_on(self.repacked_on);
                self.launch(w, jobs::Job::repack(self.demo, places, method));
            }
            Event::MapDrive(letter)
                if !self.standalone
                    && idle
                    && w.get_page() == INSIGHTS
                    && w.get_section() == SIMULATE =>
            {
                self.page(w, MAP);
                self.map.borrow_mut().scan_drive(w, letter);
            }
            Event::ViewResults
                if idle
                    && w.get_page() == PROGRESS
                    && w.global::<ProgressData>().get_cleaning()
                    && w.global::<ProgressData>().get_complete() =>
            {
                self.page(w, DONE);
            }
            Event::ViewResults
                if idle
                    && w.get_page() == PROGRESS
                    && w.get_scanned()
                    && w.global::<ProgressData>().get_complete() =>
            {
                self.view_results(w);
            }
            Event::Cancel => {
                if let Some(j) = self.job.as_ref() {
                    j.cancel()
                }
            }
            Event::Browse if idle => {
                if let Some(map) = self.reports.borrow().saved_map() {
                    self.map.borrow_mut().show_saved(w, map);
                    w.set_page(MAP);
                }
            }
            Event::Language => {
                let ui = w.global::<Ui>();
                ui.set_revision(ui.get_revision().wrapping_add(1));
                // What it says at the top of the window is still there.
                if let Some(notice) = localise::again(&w.get_notice()) {
                    w.set_notice(notice.into());
                }
                self.page(w, w.get_page());
            }
            Event::Escape
                if w.get_page() == INSIGHTS && matches!(w.get_section(), INSTALL | MONITOR) =>
            {
                w.global::<ActivityData>().set_show_issues(false);
            }
            Event::Escape if w.get_page() == INSIGHTS && w.get_section() == APPS => {
                let data = w.global::<FootprintData>();
                data.set_path(Default::default());
                data.set_show_issues(false);
            }
            Event::Escape if w.get_page() == INSIGHTS && w.get_section() == DUPLICATES => {
                self.duplicates.borrow().close_confirm(w);
            }
            Event::Escape if w.get_page() == INSIGHTS && w.get_section() == GOAL => {
                self.planner.borrow_mut().compact.close_confirm(w);
            }
            Event::Escape if w.get_page() == MAP => {
                let mut map = self.map.borrow_mut();
                if w.global::<MapData>().get_confirming() {
                    map.close_review(w);
                } else {
                    map.open_search(w, false);
                }
            }
            Event::Escape if w.get_page() == REPORTS => {
                let data = w.global::<ReportsData>();
                data.set_view_cleanups(false);
                data.set_removal_index(-1);
                data.set_confirm_marked(false);
                data.set_show_history(false);
                data.set_show_details(false);
            }
            Event::Escape => {
                self.cleanup.borrow_mut().close_confirm(w);
                let d = w.global::<DoneData>();
                d.set_show_skips(false);
                d.set_show_details(false);
                d.set_show_preview(false);
            }
            Event::Close if self.prefs.borrow().tray.is_some() => {
                crate::MainWindow::placement::hide(w).map_err(|e| e.to_string())?
            }
            Event::Close | Event::Quit => self.request_exit(),
            Event::Elevate | Event::ElevateHere
                if idle && !self.demo && !self.standalone && !self.prefs.borrow().hibernating() =>
            {
                if platform::elevation().map_err(|error| error.to_string())? {
                    return Ok(());
                }
                let here = matches!(event, Event::ElevateHere);
                platform::restart_as_admin(here).map_err(|e| e.to_string())?;
                slint::quit_event_loop().map_err(|e| e.to_string())?;
            }
            _ => {}
        }
        Ok(())
    }
    // Quitting while the worker owns the receipt must not discard the result.
    // Request cancellation, then let the ordinary completion path account for
    // whatever had already finished. Never block the event thread on a join.
    fn request_exit(&mut self) {
        self.exit_requested = true;
        self.background.cancel();
        if let Some(job) = &self.job {
            job.cancel();
        }
        // Finish the document in hand. The rest moves at the next launch.
        if let Some(old) = &self.old_documents {
            old.moving.stop();
        }
    }
    fn ready_to_exit(&self) -> bool {
        self.exit_requested
            && self.job.is_none()
            && self
                .old_documents
                .as_ref()
                .is_none_or(|old| old.moving.finished())
            && !self.prefs.borrow().save_pending()
            && !self.reports.borrow().writing()
            && !self.history.borrow().saving()
    }
    // History changes are saved in the background. Show the saved state on
    // any page that displays it.
    fn history_saved(&self, w: &MainWindow) {
        match w.get_page() {
            HOME => self.drives(w),
            INSIGHTS if matches!(w.get_section(), REWIND | REGROWTH | FORECAST | HEALTH) => {
                self.timeline.borrow().redraw(w)
            }
            _ => {}
        }
    }
    fn tick(&mut self, w: &MainWindow) {
        self.reports.borrow_mut().tick(w);
        if self.history.borrow_mut().poll() {
            self.history_saved(w);
        }
        if let Some(outcome) = self.job.as_mut().and_then(|j| j.tick(w)) {
            self.job = None;
            w.set_busy(false);
            match outcome {
                Ok(jobs::Work::Scanned(scan)) => self.accept_scan(w, *scan),
                Ok(jobs::Work::Partial(items)) => {
                    self.scan_return = None;
                    self.load_review(w, items);
                    w.set_notice(t("Some account folders could not be verified. Results are incomplete and were not saved. Reopen SpaceClarity and scan again.").into());
                }
                Ok(jobs::Work::Cleaned(result)) => {
                    self.finish(w, result);
                }
                Ok(jobs::Work::Recycled(result, gone)) => {
                    self.duplicates.borrow_mut().remove(w, &gone);
                    self.finish(w, result);
                }
                Ok(jobs::Work::Merged(merged)) => {
                    self.duplicates.borrow_mut().merged(w, &merged);
                    self.finish(w, merged.outcome);
                }
                Ok(jobs::Work::Discarded(result, left)) => {
                    if let Some(left) = left {
                        self.map.borrow_mut().reduced(w, *left);
                    }
                    self.finish(w, result);
                }
                Ok(jobs::Work::Repacked(result, changes, method)) => {
                    self.planner.borrow_mut().compact.changed(&changes, method);
                    self.finish(w, result);
                }
                Ok(jobs::Work::Cancelled) => {
                    self.page(w, HOME);
                    w.set_notice(t("Scan cancelled.").into());
                }
                Ok(jobs::Work::Failed(e)) => {
                    self.page(w, HOME);
                    w.set_notice(t(e).into());
                }
                Err(e) => {
                    // The next result has nothing to do with that drive.
                    self.repacked_on = None;
                    self.page(w, HOME);
                    w.set_notice(diagnostic(e).into());
                }
            }
        }
        if self.exit_requested {
            self.prefs.borrow_mut().tick(w);
            if self.ready_to_exit() {
                if let Err(e) = slint::quit_event_loop() {
                    self.exit_requested = false;
                    w.set_notice(diagnostic(e).into());
                }
            }
            return;
        }
        self.old_documents(w);
        self.map.borrow_mut().tick(w, &self.history);
        if self.standalone {
            return;
        }
        self.cleanup.borrow_mut().tick_bin(w);
        self.activity.borrow_mut().tick(w);
        self.footprint.borrow_mut().tick(w);
        self.duplicates.borrow_mut().tick(w);
        self.system.borrow_mut().tick(w);
        let comparing = w.get_page() == INSIGHTS && w.get_section() == COMPARE;
        self.compare.borrow_mut().tick(w, comparing);
        self.planner.borrow_mut().tick(w);
        if w.get_page() == INSIGHTS && w.get_section() == REWIND {
            self.timeline.borrow_mut().tick(w);
        }
        self.prefs.borrow_mut().tick(w);
        if self.demo {
            return;
        }
        if w.get_page() == HOME && platform::late_drive_space() {
            self.show_drives(w, platform::known_drive_spaces);
        }
        let reveal = || {
            let _ = crate::MainWindow::placement::show(w);
            w.window().set_minimized(false);
        };
        #[cfg(windows)]
        if crate::MainWindow::instance::activation_requested() {
            reveal()
        }
        loop {
            let event = self.prefs.borrow().tray.as_ref().and_then(Tray::poll);
            match event {
                Some(TrayEvent::Open) => reveal(),
                Some(TrayEvent::Scan) => {
                    reveal();
                    self.start_scan(w);
                }
                Some(TrayEvent::Quit) => {
                    self.request_exit();
                    return;
                }
                Some(TrayEvent::Pause) => {
                    let mut p = self.prefs.borrow_mut();
                    Background::pause(&mut p.settings);
                    p.save(w);
                    p.refresh(w);
                }
                None => break,
            }
        }
        if self.last_tick.elapsed() >= Duration::from_secs(1) {
            self.last_tick = Instant::now();
            // Capture physical write counters on opening and, if periodic
            // history is enabled, every 30 minutes alongside capacity.
            if self.job.is_none()
                && !self.history.borrow().saving()
                && (self.last_health.is_none()
                    || (self.history.borrow().periodic()
                        && self
                            .last_health
                            .is_some_and(|t| t.elapsed() >= Duration::from_secs(1800))))
            {
                self.last_health = Some(Instant::now());
                self.history.borrow_mut().sample_health();
            }
            if !self.history.borrow().periodic() {
                self.last_sample = None;
            } else if self.job.is_none()
                && self
                    .last_sample
                    .is_none_or(|last| last.elapsed() >= Duration::from_secs(1800))
            {
                self.last_sample = Some(Instant::now());
                self.history.borrow_mut().record_capacity(self.space());
                if w.get_page() == HOME {
                    self.drives(w);
                }
                if w.get_page() == INSIGHTS
                    && matches!(w.get_section(), REWIND | FORECAST)
                    && !w.global::<TimelineData>().get_options()
                {
                    self.refresh_tool(w);
                }
            }
            let mut prefs = self.prefs.borrow_mut();
            let prefs = &mut *prefs;
            if prefs.blocked
                || prefs.hibernating()
                || self.job.is_some()
                || w.global::<MapData>().get_busy()
            {
                self.background.cancel();
            } else if self.background.tick(
                &mut prefs.settings,
                prefs.tray.as_ref(),
                &self.history.borrow(),
            ) {
                prefs.save(w);
            }
        }
    }
    fn bind(&self, w: &MainWindow) -> mpsc::Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        macro_rules! connect {
            ($component:expr,$method:ident,$event:expr) => {{
                let sender = tx.clone();
                $component.$method(move || {
                    let _ = sender.send($event);
                });
            }};
        }
        w.global::<Ui>().on_translate(|s| t(s.as_str()).into());
        w.global::<Ui>()
            .on_language_font(|| localise::font().into());
        w.global::<Ui>()
            .on_number(|n| number(n.max(0) as u128).into());
        w.global::<Ui>().on_translate_count(|shown, one, many| {
            localise::count_shown(shown == "1", &shown, &one, &many).into()
        });
        w.set_version(env!("CARGO_PKG_VERSION").into());
        w.on_open_licence(|| {
            let _ = platform::open_licence();
        });
        w.on_axon_next(crate::Controls::wordmark::axon_next);
        w.set_demo(self.demo && !self.standalone);
        w.global::<ReportsData>().set_standalone(self.standalone);
        w.on_open_help(|| {
            let _ = platform::open_help();
        });
        reports::bind(w, self.reports.clone());
        map::bind(w, self.map.clone(), self.prefs.clone(), tx.clone());
        // Closing the document also releases its read-only map. Keep the
        // viewer open, including when launched from an associated file.
        let weak = w.as_weak();
        let reports = self.reports.clone();
        let map = self.map.clone();
        w.global::<ReportsData>().on_close_report(move || {
            let Some(w) = weak.upgrade() else { return };
            let data = w.global::<ReportsData>();
            if w.get_page() == REPORTS
                && data.get_loaded()
                && !data.get_show_history()
                && !data.get_show_details()
            {
                reports.borrow_mut().close(&w);
                map.borrow_mut().close_saved(&w);
            }
        });
        if self.standalone {
            settings::apply_theme(w, &self.prefs.borrow().settings.theme);
        } else {
            activity::bind(w, self.activity.clone());
            footprint::bind(w, self.footprint.clone());
            duplicates::bind(w, self.duplicates.clone(), tx.clone());
            system::bind(w, self.system.clone(), tx.clone());
            compare::bind(w, self.compare.clone(), tx.clone());
            compact::bind(w, self.planner.clone(), tx.clone());
            costs::bind(w, self.planner.clone(), self.demo, tx.clone());
            timeline::bind(w, self.timeline.clone());
            planner::bind(w, self.planner.clone());
            settings::bind(w, self.prefs.clone());
            cleanup::bind(w, self.cleanup.clone(), tx.clone());
            done::bind(w, self.done.clone());
        }
        let sender = tx.clone();
        w.on_tool(move |section| {
            let _ = sender.send(Event::Tool(section));
        });
        let sender = tx.clone();
        w.on_navigate(move |page| {
            let _ = sender.send(Event::Page(page));
        });
        connect!(w, on_scan, Event::Scan);
        connect!(w.global::<Drives>(), on_scan, Event::Scan);
        connect!(w.global::<Drives>(), on_elevate, Event::Elevate);
        connect!(w.global::<ReportsData>(), on_browse_map, Event::Browse);
        connect!(w.global::<DoneData>(), on_done, Event::Page(HOME));
        connect!(w.global::<DoneData>(), on_regrowth, Event::Tool(REGROWTH));
        connect!(w.global::<DoneData>(), on_scan_again, Event::Scan);
        let progress = w.global::<ProgressData>();
        progress.on_ring(crate::Controls::spinner::ring);
        connect!(progress, on_cancel, Event::Cancel);
        connect!(
            w.global::<ProgressData>(),
            on_view_results,
            Event::ViewResults
        );
        connect!(w, on_quit, Event::Quit);
        connect!(w, on_language_changed, Event::Language);
        connect!(w, on_escape, Event::Escape);
        let weak = w.as_weak();
        w.on_copy_text(move |text| {
            if let Some(w) = weak.upgrade() {
                #[cfg(windows)]
                if let Err(e) =
                    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string()))
                {
                    w.set_notice(diagnostic(e).into())
                }
                #[cfg(not(windows))]
                {
                    let _ = text;
                    w.set_notice("Clipboard access requires Windows.".into());
                }
            }
        });
        w.window().on_close_requested(move || {
            let _ = tx.send(Event::Close);
            slint::CloseRequestResponse::KeepWindowShown
        });
        rx
    }
}

pub fn run_report(
    report: crate::Core::document::Opened,
    path: String,
    display: (String, String),
) -> Result<(), String> {
    launch(
        false,
        false,
        false,
        None,
        Some((report, path)),
        Some(display),
    )
}
/// `startup_items` opens the page with what starts with Windows.
pub fn run(
    demo: bool,
    background: bool,
    startup_items: bool,
    shots: Option<PathBuf>,
) -> Result<(), String> {
    launch(demo, background, startup_items, shots, None, None)
}
fn launch(
    demo: bool,
    background: bool,
    startup_items: bool,
    dir: Option<PathBuf>,
    report: Option<(crate::Core::document::Opened, String)>,
    display: Option<(String, String)>,
) -> Result<(), String> {
    let standalone = report.is_some();
    let isolated = demo || standalone;
    // This window moves an earlier version's reports itself, after it opens.
    storage::defer_old_documents();
    let loaded = if isolated {
        let mut defaults = Settings::default();
        if let Some((theme, language)) = display {
            defaults.theme = theme;
            defaults.language = language;
        }
        storage::SettingsLoad::Ready(defaults)
    } else {
        storage::load_settings()
    };
    let (s, error, session_only) = match loaded {
        storage::SettingsLoad::Ready(s) => (s, None, false),
        storage::SettingsLoad::SessionOnly(e) => (Settings::default(), Some(e.to_string()), true),
        storage::SettingsLoad::Unreadable(e) => (Settings::default(), Some(e.to_string()), false),
    };
    if background && !s.tray {
        return Ok(());
    }
    // A copied preference alone cannot activate an old sign-in command.
    // Explicit manual --background launches with tray only remain supported.
    if background
        && s.startup
        && !storage::in_user_scope(|| platform::startup::read(&s.startup_path))
            .is_ok_and(|status| status.active())
    {
        return Ok(());
    }
    localise::set_language(if dir.is_some() { "en" } else { &s.language });
    let restricted = !isolated
        && platform::standard_session_blocked()
        && !crate::Core::catalog::user_access_available();
    let mut notice = error.as_ref().map_or(String::new(), |e| {
        if restricted {
            return t("Only Windows locations are available. Reopen as the signed-in user to scan personal files.");
        }
        if session_only {
            format!("{} {}", settings::session_notice(), diagnostic(e))
        } else {
            format!("{} {}", t("Could not read settings."), diagnostic(e))
        }
    });
    if !isolated && notice.is_empty() && storage::unresolved_migration() {
        notice = t(
            "SpaceClarity could not check the folder that an earlier version used. Until it can, your settings are kept separately and no new history is saved. Reopen SpaceClarity from Start.",
        );
    }
    let tray = if !isolated && s.tray {
        settings::initial_tray(background, Tray::new, std::thread::sleep)
            .map_err(|e| {
                notice = format!("{} {}", t("Could not start the tray icon."), diagnostic(e))
            })
            .ok()
    } else {
        None
    };
    // At sign-in Explorer may still be starting. Never surface the main
    // window or leave an unreachable process running if the tray failed.
    if background && tray.is_none() {
        return Ok(());
    }
    let hidden = background;
    if dir.is_some() {
        shots::install()?;
    }
    let w = MainWindow::new().map_err(|e| e.to_string())?;
    let mut app = App::new(demo, standalone, s, tray, error.is_some() && !session_only);
    app.prefs.borrow_mut().session_only = session_only;
    let rx = app.bind(&w);
    // Settings and history have moved already. Reports, text copies and cards
    // follow while the window is open.
    let moving = if isolated {
        None
    } else {
        storage::start_moving_old_documents()
    };
    match &moving {
        Some(moving) => {
            // Progress appears only while the notice bar is free.
            app.old_documents = Some(OldDocuments {
                moving: moving.clone(),
                shown: String::new(),
            })
        }
        None if notice.is_empty() && !isolated => {
            notice = old_documents_notice().unwrap_or_default();
        }
        None => {}
    }
    w.set_notice(notice.into());
    if let Some((report, path)) = report {
        match report {
            crate::Core::document::Opened::Scan(scan) => {
                app.reports.borrow_mut().load(&w, scan, path)
            }
            crate::Core::document::Opened::Other(doc) => {
                app.reports.borrow_mut().load_document(&w, doc, path)
            }
        }
        app.page(&w, REPORTS);
    } else if startup_items {
        app.system.borrow_mut().open(&w, system::STARTUP);
        app.page(&w, SYSTEM);
    } else {
        app.page(&w, HOME);
    }
    if let Some(dir) = dir {
        return shots::capture(&mut app, &w, &dir);
    }
    let result = crate::MainWindow::run_event_loop(&w, hidden, move |w| {
        for event in rx.try_iter() {
            if let Err(e) = app.event(w, event) {
                w.set_notice(diagnostic(e).into());
            }
        }
        app.tick(w);
    });
    // Restarting as administrator ends the loop at once. Never leave a
    // document half copied.
    if let Some(moving) = moving {
        moving.stop();
        while !moving.finished() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drive_readings_are_bounded() {
        assert!(!capacity("C".into(), Some((5, 4))).known);
        assert!(!capacity("C".into(), Some((0, 0))).known);
        assert_eq!(capacity("D".into(), Some((25, 100))).fraction, 0.75);
    }
}
