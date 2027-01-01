//! A scan publishes one complete, immutable snapshot. Cancelling keeps the previous one.
use super::{FootprintApp, FootprintData, FootprintIssue, FootprintPart, MainWindow, Shared};
use crate::Core::{
    engine::uninstalled::{Session, Stage, State, Target, Watch},
    footprint::{self, Inventory, Kind},
    format_bytes,
    localise::t,
    number,
};
use slint::{Color, ComponentHandle, VecModel};
use std::{
    collections::BTreeSet,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
};

struct Worker {
    stop: Arc<AtomicBool>,
    task: JoinHandle<Result<Inventory, &'static str>>,
}
struct RemovalWorker {
    watch: Arc<Watch>,
    task: JoinHandle<Session>,
    /// The apps, and how far they are.
    apps: Vec<(String, State)>,
}

impl Drop for FootprintState {
    fn drop(&mut self) {
        if let Some(worker) = self.removing.take() {
            worker.watch.stop.store(true, Ordering::Relaxed);
            let _ = worker.task.join();
        }
        if let Some(worker) = self.worker.take() {
            worker.stop.store(true, Ordering::Relaxed);
            let _ = worker.task.join();
        }
    }
}

pub(super) struct FootprintState {
    demo: bool,
    snapshot: Option<Inventory>,
    session: Option<Session>,
    removing: Option<RemovalWorker>,
    worker: Option<Worker>,
    selected: usize,
    /// The apps in the snapshot that are marked for uninstalling.
    marked: BTreeSet<usize>,
    status: Option<&'static str>,
}

impl FootprintState {
    pub(super) fn new(demo: bool) -> Self {
        Self {
            demo,
            snapshot: demo.then(footprint::demo),
            session: None,
            removing: None,
            worker: None,
            selected: 0,
            marked: BTreeSet::new(),
            status: None,
        }
    }
    /// Whether an app can be uninstalled from here.
    fn removable(app: &footprint::Profile) -> bool {
        app.removal.is_some() && !app.name.eq_ignore_ascii_case("SpaceClarity")
    }
    fn start(&mut self, w: &MainWindow) {
        if self.worker.is_some() || self.removing.is_some() || self.session.is_some() {
            return;
        }
        let demo = self.demo;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        self.status = None;
        match thread::Builder::new()
            .name("app-footprint".into())
            .spawn(move || {
                if demo {
                    Ok(footprint::demo())
                } else {
                    // Discovery and measurement share a plan that combines
                    // application roots with per-account folders. Keep both
                    // phases on this worker under the same verified identity.
                    crate::Core::catalog::with_user_access(|| footprint::scan(&flag))
                        .map_err(
                            |_| "Reopen SpaceClarity as the signed-in user to scan app storage.",
                        )?
                        .map_err(|_| "App storage scan failed.")
                }
            }) {
            Ok(task) => self.worker = Some(Worker { stop, task }),
            Err(_) => self.status = Some("App storage scan failed."),
        }
        self.refresh(w);
    }
    pub(super) fn tick(&mut self, w: &MainWindow) {
        if let Some(worker) = &mut self.removing
            && let Some((states, notice)) = worker.watch.news()
        {
            for (app, state) in worker.apps.iter_mut().zip(states) {
                app.1 = state;
            }
            if !worker.watch.stop.load(Ordering::Relaxed) {
                let ui = w.global::<FootprintData>();
                ui.set_uninstall_note(t(notice).into());
            }
            self.show_targets(w);
        }
        if self
            .removing
            .as_ref()
            .is_some_and(|worker| worker.task.is_finished())
            && let Some(worker) = self.removing.take()
        {
            self.session = worker.task.join().ok();
            if self.session.is_none() {
                w.set_notice(t("App storage scan failed.").into());
            }
            self.show_removal(w);
        }
        if self.worker.as_ref().is_none_or(|s| !s.task.is_finished()) {
            return;
        }
        let Some(worker) = self.worker.take() else {
            return;
        };
        let result = worker
            .task
            .join()
            .unwrap_or(Err("App storage scan failed."));
        if worker.stop.load(Ordering::Relaxed) {
            self.status = Some("Scan cancelled.");
        } else {
            match result {
                Ok(data) => {
                    self.snapshot = Some(data);
                    self.selected = 0;
                    self.marked.clear();
                    w.global::<FootprintData>().set_query(Default::default());
                }
                Err(message) => self.status = Some(message),
            }
        }
        self.refresh(w);
    }

    /// The apps whose uninstallers run or have run.
    fn show_targets(&self, w: &MainWindow) {
        let ui = w.global::<FootprintData>();
        let apps: Vec<_> = if let Some(worker) = &self.removing {
            worker.apps.clone()
        } else if let Some(session) = &self.session {
            let targets = session.targets.iter();
            targets.map(|app| (app.app.clone(), app.state)).collect()
        } else {
            vec![]
        };
        // The name that is needed in Windows Settings.
        let current = apps.iter().find(|(_, state)| *state == State::Open);
        let current = current.or(apps.first().filter(|_| apps.len() == 1));
        ui.set_current_app(
            current
                .map(|(name, _)| name.as_str())
                .unwrap_or_default()
                .into(),
        );
        ui.set_app_name(
            crate::Core::spacemap::safe_display(&names(apps.iter().map(|(name, _)| name))).into(),
        );
        let rows = apps.iter().map(|(name, state)| FootprintApp {
            title: crate::Core::spacemap::safe_display(name).into(),
            amount: t(state.label()).into(),
            index: *state as i32,
            ..Default::default()
        });
        ui.set_targets(Rc::new(rows.collect::<VecModel<_>>()).into());
    }

    fn show_removal(&self, w: &MainWindow) {
        self.show_targets(w);
        let ui = w.global::<FootprintData>();
        ui.set_removing(self.removing.is_some());
        if self.removing.is_some() {
            return;
        }
        let Some(session) = &self.session else {
            ui.set_uninstall_stage(0);
            ui.set_leftovers(Default::default());
            return;
        };
        ui.set_simulated(self.demo);
        ui.set_uninstall_stage(session.stage as i32);
        let mut notice = t(session.notice);
        let kept = |target: &&Target| target.state == State::Kept;
        let kept: Vec<_> = session.targets.iter().filter(kept).collect();
        if matches!(session.stage, Stage::Pick | Stage::Done) && !kept.is_empty() {
            let kept = names(kept.iter().map(|app| &app.app));
            let kept = crate::Core::spacemap::safe_display(&kept);
            notice.push_str(&format!("  {}: {kept}", t(State::Kept.label())));
        }
        if session.moved + session.skipped != 0 {
            notice.push_str(&format!(
                "  {} {}   ·   {} {}",
                t("Moved to the Recycle Bin"),
                number(session.moved.into()),
                t("Skipped entries"),
                number(session.skipped.into())
            ));
        }
        ui.set_uninstall_note(notice.into());
        let mut bytes = 0u64;
        let mut any = false;
        let rows: Vec<_> = session
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                if session.stage == Stage::Confirm && !row.selected {
                    return None;
                }
                if row.selected {
                    bytes = bytes.saturating_add(row.bytes);
                    any = true;
                }
                let place = format!(
                    "{}   ·   {}",
                    t(row.label),
                    crate::Core::spacemap::safe_display(&row.path.to_string_lossy())
                );
                // With several apps, each row says whose it is.
                let title = match session.targets.get(row.app) {
                    Some(app) if session.targets.len() > 1 => {
                        let name = crate::Core::spacemap::safe_display(&app.app);
                        format!("{name}   ·   {place}")
                    }
                    _ => place,
                };
                Some(FootprintApp {
                    title: title.into(),
                    amount: format_bytes(row.bytes).into(),
                    selected: row.selected,
                    index: index as i32,
                    ..Default::default()
                })
            })
            .collect();
        ui.set_leftovers(Rc::new(VecModel::from(rows)).into());
        ui.set_leftover_size(if any {
            format_bytes(bytes).into()
        } else {
            Default::default()
        });
    }

    fn remove_app(&mut self, w: &MainWindow, action: i32) {
        if let Some(worker) = &self.removing {
            if action == -2 {
                worker.watch.stop.store(true, Ordering::Relaxed);
                w.global::<FootprintData>()
                    .set_uninstall_note(t("Stopping…").into());
            } else if action == 3 {
                worker.watch.skip.store(true, Ordering::Relaxed);
            }
            return;
        }
        if self.worker.is_some() {
            return;
        }
        let ui = w.global::<FootprintData>();
        match action {
            -1 => {
                let rescan = self.session.as_ref().is_some_and(Session::changed);
                self.session = None;
                self.show_removal(w);
                if rescan {
                    self.start(w);
                }
                return;
            }
            0 if self.session.is_none() && ui.get_can_uninstall() => {
                // The marked apps, or the one on display.
                let one = BTreeSet::from([self.selected]);
                let chosen = if self.marked.is_empty() {
                    &one
                } else {
                    &self.marked
                };
                let apps = self.snapshot.iter().flat_map(|found| {
                    let apps = chosen.iter().filter_map(|&index| found.apps.get(index));
                    apps.filter(|app| Self::removable(app))
                });
                let targets: Vec<_> = apps
                    .filter_map(|app| Some(Target::new(app.name.clone(), app.removal.clone()?)))
                    .collect();
                if !targets.is_empty() {
                    self.session = Some(Session::new(targets, self.demo));
                }
            }
            1 => {
                let Some(mut session) = self.session.take() else {
                    return;
                };
                let watch = Arc::new(Watch::default());
                if self.demo || session.stage == Stage::Pick {
                    session.next(&watch);
                    self.session = Some(session);
                } else {
                    let apps = session.targets.iter();
                    let apps = apps.map(|app| (app.app.clone(), app.state)).collect();
                    let shared = watch.clone();
                    let started =
                        thread::Builder::new()
                            .name("app-removal".into())
                            .spawn(move || {
                                session.next(&shared);
                                session
                            });
                    match started {
                        Ok(task) => self.removing = Some(RemovalWorker { watch, task, apps }),
                        Err(_) => w.set_notice(t("App storage scan failed.").into()),
                    }
                }
            }
            2 => {
                if let Some(session) = self.session.as_mut()
                    && session.stage == Stage::Confirm
                {
                    session.back();
                }
            }
            _ => return,
        }
        self.show_removal(w);
    }

    // This list belongs to the whole scan, including discovery errors for
    // apps that never made it into the size table. Keep its search separate.
    fn show_issues(&self, w: &MainWindow, query: &str) {
        let Some(data) = self.snapshot.as_ref().filter(|d| d.skipped != 0) else {
            return;
        };
        if self.worker.is_some() || self.removing.is_some() || self.session.is_some() {
            return;
        }
        let ui = w.global::<FootprintData>();
        let needle = query.trim().to_lowercase();
        let mut rows = Vec::new();
        for issue in &data.issues {
            let name = match issue.app.as_str() {
                "" => t("App discovery"),
                "Shared components" => t("Shared components"),
                app => app.to_owned(),
            };
            let mut reason = t(issue.reason);
            if let Some(code) = issue.os_error {
                reason.push_str(&format!("   ·   {} {code}", t("Windows error")));
            }
            if !needle.is_empty()
                && ![&name, &issue.path, &reason]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&needle))
            {
                continue;
            }
            rows.push(FootprintIssue {
                app: name.into(),
                path: issue.path.as_str().into(),
                reason: reason.into(),
            });
        }
        ui.set_issue_query(query.into());
        ui.set_issue_index(0);
        ui.set_issues(Rc::new(VecModel::from(rows)).into());
        ui.set_show_issues(true);
    }

    pub(super) fn refresh(&mut self, w: &MainWindow) {
        self.show_removal(w);
        let ui = w.global::<FootprintData>();
        ui.set_can_uninstall(false);
        ui.set_path(Default::default());
        ui.set_show_issues(false);
        ui.set_issues(Default::default());
        ui.set_issue_query(Default::default());
        ui.set_issue_total(Default::default());
        ui.set_partial_issues(false);
        ui.set_ready(self.snapshot.is_some());
        ui.set_busy(self.worker.is_some());
        ui.set_stopping(
            self.worker
                .as_ref()
                .is_some_and(|s| s.stop.load(Ordering::Relaxed)),
        );
        let mut warnings = vec![];
        if let Some(status) = self.status {
            warnings.push(t(status));
        }
        if let Some(data) = &self.snapshot {
            if data.limited {
                warnings.push(t("Scan limit reached"));
            }
            if data.skipped != 0 {
                let skipped = number(data.skipped as u128);
                ui.set_issue_total(skipped.as_str().into());
                ui.set_partial_issues(data.issues.len() < data.skipped);
                warnings.push(format!("{}  {skipped}", t("Skipped entries")));
            }
        }
        ui.set_warning(warnings.join("   ·   ").into());
        let Some(data) = &self.snapshot else { return };
        let query = ui.get_query().trim().to_lowercase();
        let mut total = 0_u64;
        let largest = data.apps.first().map_or(1, |app| app.bytes.max(1));
        let mut rows: Vec<_> = data
            .apps
            .iter()
            .enumerate()
            .filter_map(|(i, app)| {
                let name = if app.name == "Shared components" {
                    t("Shared components")
                } else {
                    app.name.clone()
                };
                if !query.is_empty() && !name.to_lowercase().contains(&query) {
                    return None;
                }
                total = total.saturating_add(app.bytes);
                Some(FootprintApp {
                    title: name.into(),
                    amount: format_bytes(app.bytes).into(),
                    fraction: ratio(app.bytes, largest),
                    index: i as i32,
                    selected: i == self.selected,
                    removable: Self::removable(app),
                    marked: self.marked.contains(&i),
                })
            })
            .collect();
        ui.set_total(format_bytes(total).into());
        if !rows.iter().any(|r| r.selected)
            && let Some(first) = rows.first_mut()
        {
            first.selected = true;
            self.selected = first.index as usize;
        }
        let shown = rows.iter().any(|row| row.selected && row.removable);
        ui.set_marks(self.marked.len() as i32);
        ui.set_can_uninstall(self.worker.is_none() && (shown || !self.marked.is_empty()));
        if let Some(row) = rows.iter().find(|row| row.selected) {
            let app = &data.apps[self.selected];
            ui.set_selected_name(row.title.clone());
            ui.set_selected_size(row.amount.clone());
            ui.set_selected_files(files(app.files).into());
            let mut totals = std::collections::BTreeMap::<Kind, (u64, Color)>::new();
            let parts: Vec<_> = app
                .parts
                .iter()
                .map(|part| {
                    let (label, rgb) = match part.kind {
                        Kind::Essential => ("Essential files", 0x08776d),
                        Kind::Workshop => ("Steam Workshop", 0x6383c7),
                        Kind::User => ("User data", 0x9566b8),
                        Kind::Shared => ("Shared data", 0x4f8293),
                        Kind::Cache => ("Caches", 0xe29e40),
                        Kind::Logs => ("Logs", 0xca7460),
                        Kind::Unknown => ("Unknown", 0x839794),
                    };
                    let accent = Color::from_argb_encoded(0xff000000 | rgb);
                    let bucket = totals.entry(part.kind).or_insert((0, accent));
                    bucket.0 = bucket.0.saturating_add(part.bytes);
                    FootprintPart {
                        kind: t(label).into(),
                        folder: part.folder.to_string_lossy().as_ref().into(),
                        amount: format_bytes(part.bytes).into(),
                        files: files(part.files).into(),
                        accent,
                        ..Default::default()
                    }
                })
                .collect();
            // The overview stays at seven segments even for a profile with thousands of folders.
            let mut offset = 0u64;
            let segments: Vec<_> = totals
                .into_values()
                .map(|(size, accent)| {
                    let start = ratio(offset, app.bytes);
                    offset = offset.saturating_add(size);
                    FootprintPart {
                        start,
                        fraction: ratio(offset, app.bytes) - start,
                        accent,
                        ..Default::default()
                    }
                })
                .collect();
            ui.set_segments(Rc::new(VecModel::from(segments)).into());
            ui.set_parts(Rc::new(VecModel::from(parts)).into());
        } else {
            ui.set_parts(Default::default());
            ui.set_segments(Default::default());
        }
        ui.set_apps(Rc::new(VecModel::from(rows)).into());
    }
}

fn names<'a>(names: impl Iterator<Item = &'a String>) -> String {
    let names: Vec<_> = names.map(String::as_str).collect();
    names.join(", ")
}

fn ratio(n: u64, d: u64) -> f32 {
    (n as f64 / d.max(1) as f64).min(1.0) as f32
}
fn files(n: u64) -> String {
    crate::Core::localise::file_count(n)
}

pub(super) fn bind(w: &MainWindow, state: Shared<FootprintState>) {
    let ui = w.global::<FootprintData>();
    let weak = w.as_weak();
    let model = state.clone();
    let model2 = state.clone();
    let window = w.as_weak();
    ui.on_uninstall(move |action| {
        if let Some(w) = window.upgrade() {
            model2.borrow_mut().remove_app(&w, action);
        }
    });
    let model2 = state.clone();
    let window = w.as_weak();
    ui.on_toggle_leftover(move |index| {
        if let Some(w) = window.upgrade()
            && let Ok(index) = usize::try_from(index)
        {
            let mut state = model2.borrow_mut();
            if let Some(session) = state.session.as_mut() {
                session.toggle(index);
                state.show_removal(&w);
            }
        }
    });
    ui.on_inspect(move |query| {
        if let Some(w) = weak.upgrade() {
            model.borrow().show_issues(&w, &query);
        }
    });
    let weak = w.as_weak();
    ui.on_copy_path(move |p| {
        if let Some(w) = weak.upgrade() {
            w.invoke_copy_text(p);
        }
    });
    let (weak, model) = (w.as_weak(), state.clone());
    ui.on_scan(move || {
        if let Some(w) = weak.upgrade() {
            model.borrow_mut().start(&w);
        }
    });
    let (weak, model) = (w.as_weak(), state.clone());
    ui.on_cancel(move || {
        if let Some(w) = weak.upgrade() {
            let mut state = model.borrow_mut();
            if let Some(job) = &state.worker {
                job.stop.store(true, Ordering::Relaxed);
            }
            state.refresh(&w);
        }
    });
    let (weak, model) = (w.as_weak(), state.clone());
    ui.on_choose(move |i| {
        if let Some(w) = weak.upgrade() {
            let mut state = model.borrow_mut();
            if state
                .snapshot
                .as_ref()
                .is_some_and(|d| d.apps.get(i as usize).is_some())
            {
                state.selected = i as usize;
                state.refresh(&w);
            }
        }
    });
    // A row stands for an app in the snapshot. Nothing stands for all marks.
    let (weak, model) = (w.as_weak(), state.clone());
    ui.on_mark(move |index| {
        let Some(w) = weak.upgrade() else { return };
        let mut state = model.borrow_mut();
        if state.worker.is_some() || state.session.is_some() || state.removing.is_some() {
            return;
        }
        let found = usize::try_from(index).ok();
        let app = found.and_then(|index| state.snapshot.as_ref()?.apps.get(index));
        match found {
            None => state.marked.clear(),
            Some(index) if app.is_some_and(FootprintState::removable) => {
                if !state.marked.remove(&index) {
                    state.marked.insert(index);
                }
            }
            Some(_) => return,
        }
        state.refresh(&w);
    });
    let weak = w.as_weak();
    ui.on_filter(move |query| {
        if let Some(w) = weak.upgrade() {
            w.global::<FootprintData>().set_query(query);
            state.borrow_mut().refresh(&w);
        }
    });
}
