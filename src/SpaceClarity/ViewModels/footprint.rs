//! A scan publishes one complete, immutable snapshot. Cancelling keeps the previous one.
use super::{FootprintApp, FootprintData, FootprintIssue, FootprintPart, MainWindow, Shared};
use crate::Core::{
    footprint::{self, Inventory, Kind},
    format_bytes,
    localise::t,
    number,
};
use slint::{Color, ComponentHandle, VecModel};
use std::{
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
impl Drop for FootprintState {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop.store(true, Ordering::Relaxed);
            let _ = worker.task.join();
        }
    }
}

pub(super) struct FootprintState {
    demo: bool,
    snapshot: Option<Inventory>,
    worker: Option<Worker>,
    selected: usize,
    status: Option<&'static str>,
}

impl FootprintState {
    pub(super) fn new(demo: bool) -> Self {
        Self {
            demo,
            snapshot: demo.then(footprint::demo),
            worker: None,
            selected: 0,
            status: None,
        }
    }
    fn start(&mut self, w: &MainWindow) {
        if self.worker.is_some() {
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
                    w.global::<FootprintData>().set_query(Default::default());
                }
                Err(message) => self.status = Some(message),
            }
        }
        self.refresh(w);
    }

    // This list belongs to the whole scan, including discovery errors for
    // apps that never made it into the size table. Keep its search separate.
    fn show_issues(&self, w: &MainWindow, query: &str) {
        let Some(data) = self.snapshot.as_ref().filter(|d| d.skipped != 0) else {
            return;
        };
        if self.worker.is_some() {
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
        let ui = w.global::<FootprintData>();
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
    let weak = w.as_weak();
    ui.on_filter(move |query| {
        if let Some(w) = weak.upgrade() {
            w.global::<FootprintData>().set_query(query);
            state.borrow_mut().refresh(&w);
        }
    });
}
