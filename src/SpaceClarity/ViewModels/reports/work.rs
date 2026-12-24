//! Workers produce plain Rust values. Slint models and callbacks stay on the
//! event thread. Only one document operation and one filter run at a time.
use super::*;
use crate::Core::localise::diagnostic;
use std::io;
use std::thread::{Builder, JoinHandle};

pub(super) enum Output {
    Open(Opened, PathBuf),
    Compare(Report, PathBuf, Vec<storage::Change>),
    Saved(PathBuf),
    #[cfg(windows)]
    Exported(storage::ReportWrite),
    #[cfg(windows)]
    Removed(Removal),
}

#[cfg(any(windows, test))]
#[derive(Default)]
pub(super) struct Removal {
    deleted: std::collections::HashSet<PathBuf>,
    failed: usize,
    first_error: Option<io::Error>,
}

#[cfg(any(windows, test))]
impl Removal {
    pub(super) fn record(&mut self, path: PathBuf, result: io::Result<()>) {
        match result {
            Ok(()) => {
                self.deleted.insert(path);
            }
            Err(error) => {
                self.failed += 1;
                self.first_error.get_or_insert(error);
            }
        }
    }

    fn notice(self) -> String {
        let done = self.deleted.len();
        match self.first_error {
            None if done == 1 => t("Report deleted."),
            None => format!("{}  {}", t("Reports deleted"), table::number(done as u128)),
            Some(err) if done == 0 && self.failed == 1 => {
                format!(
                    "{} · {}",
                    t("Could not delete the saved report."),
                    diagnostic(err)
                )
            }
            Some(err) => format!(
                "{}  {} · {}  {} · {}",
                t("Reports deleted"),
                table::number(done as u128),
                t("Reports not deleted"),
                table::number(self.failed as u128),
                diagnostic(err)
            ),
        }
    }
}

#[test]
fn batch_results_keep_failure_reasons_and_only_close_deleted_paths() {
    let mut result = Removal::default();
    let reason = "The saved report changed. Review it again.";
    result.record("kept.axn2".into(), Err(io::Error::other(reason)));
    result.record("gone.axn2".into(), Ok(()));
    assert!(result.deleted.contains(Path::new("gone.axn2")));
    assert!(!result.deleted.contains(Path::new("kept.axn2")));
    assert_eq!(result.failed, 1);
    let message = result.notice();
    assert!(message.contains(&diagnostic(reason)));
    assert!(message.contains(&t("Reports deleted")));
    assert!(message.contains(&t("Reports not deleted")));
    let mut single = Removal::default();
    single.record("kept.axn2".into(), Err(io::Error::other(reason)));
    assert!(single.notice().contains(&diagnostic(reason)));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Request {
    Open,
    Compare,
    Text,
    #[cfg(windows)]
    Export,
    #[cfg(windows)]
    Remove,
}

impl Request {
    fn writing(self) -> bool {
        !matches!(self, Self::Open | Self::Compare)
    }

    fn failure(self) -> &'static str {
        match self {
            Self::Open => "Could not open document",
            Self::Compare => "Could not open scan report",
            Self::Text => "Could not save text document.",
            #[cfg(windows)]
            Self::Export => "Could not save scan report.",
            #[cfg(windows)]
            Self::Remove => "Could not delete the saved report.",
        }
    }

    fn activity(self) -> &'static str {
        match self {
            Self::Open | Self::Compare => "Loading…",
            #[cfg(windows)]
            Self::Remove => "Delete report",
            _ => "Saving report…",
        }
    }
}

struct Task {
    handle: JoinHandle<io::Result<Output>>,
    request: Request,
    generation: u64,
}

#[derive(Default)]
pub(super) struct Work {
    generation: u64,
    task: Option<Task>,
    history: Option<JoinHandle<io::Result<Vec<storage::SavedReport>>>>,
    refresh_again: bool,
    filtering: Option<(u64, JoinHandle<Vec<usize>>)>,
    query_id: u64,
}

impl ReportState {
    pub(in crate::ViewModels) fn writing(&self) -> bool {
        self.work
            .task
            .as_ref()
            .is_some_and(|task| task.request.writing())
    }

    pub(super) fn start(
        &mut self,
        w: &MainWindow,
        request: Request,
        run: impl FnOnce() -> io::Result<Output> + Send + 'static,
    ) {
        if self.work.task.is_some() {
            return;
        }
        match Builder::new().name("report-document".into()).spawn(run) {
            Ok(handle) => {
                self.work.task = Some(Task {
                    handle,
                    request,
                    generation: self.work.generation,
                });
                w.global::<ReportsData>()
                    .set_activity(t(request.activity()).into());
                w.global::<ReportsData>().set_working(true);
            }
            Err(_) => w.set_notice(t(request.failure()).into()),
        }
    }

    pub(super) fn invalidate(&mut self, w: &MainWindow) {
        self.work.generation = self.work.generation.wrapping_add(1);
        self.work.query_id = self.work.query_id.wrapping_add(1);
        w.global::<ReportsData>().set_filtering(false);
    }

    pub(super) fn list_saved(&mut self, w: &MainWindow) {
        if self.demo || w.global::<ReportsData>().get_standalone() {
            return;
        }
        if self.work.history.is_some() {
            self.work.refresh_again = true;
            return;
        }
        match Builder::new()
            .name("saved-reports".into())
            .spawn(storage::saved_reports)
        {
            Ok(handle) => self.work.history = Some(handle),
            Err(err) => w.set_notice(diagnostic(err).into()),
        }
    }

    fn finish_history(&mut self, w: &MainWindow) {
        let data = w.global::<ReportsData>();
        // A modal always refers to a stable list, even while another report
        // finishes saving in the background.
        if data.get_show_history()
            || !self
                .work
                .history
                .as_ref()
                .is_some_and(JoinHandle::is_finished)
        {
            return;
        }
        let result = self.work.history.take().unwrap().join();
        if std::mem::take(&mut self.work.refresh_again) {
            self.list_saved(w);
            return;
        }
        self.history = match result {
            Ok(Ok(rows)) => rows,
            Ok(Err(err)) => {
                w.set_notice(diagnostic(err).into());
                Vec::new()
            }
            Err(_) => {
                w.set_notice(t("Could not open scan report").into());
                Vec::new()
            }
        };
        self.present_history(w);
    }

    /// Lists these reports as if they had been found on the drive.
    #[cfg(test)]
    pub(in crate::ViewModels) fn list(
        &mut self,
        w: &MainWindow,
        history: Vec<storage::SavedReport>,
    ) {
        self.history = history;
        self.present_history(w);
    }

    fn present_history(&self, w: &MainWindow) {
        let data = w.global::<ReportsData>();
        let mut names = Vec::with_capacity(self.history.len());
        let mut removable = Vec::with_capacity(self.history.len());
        let mut total = 0u128;
        for entry in &self.history {
            total += u128::from(entry.bytes);
            names.push(saved_label(entry));
            removable.push(entry.removable());
        }
        clear_marks(&data, &self.history);
        data.set_storage_warning(total >= 1 << 30);
        data.set_saved_size(table::total_bytes(total).into());
        data.set_removable(ModelRc::new(VecModel::from(removable)));
        data.set_history(ModelRc::new(VecModel::from(names)));
    }

    fn finish_job(&mut self, w: &MainWindow) {
        if !self
            .work
            .task
            .as_ref()
            .is_some_and(|job| job.handle.is_finished())
        {
            return;
        }
        let task = self.work.task.take().unwrap();
        let result = task.handle.join();
        let data = w.global::<ReportsData>();
        data.set_working(false);
        if !task.request.writing() && task.generation != self.work.generation {
            return;
        }
        match result {
            Ok(Ok(Output::Open(Opened::Scan(report), path))) => {
                self.load(w, report, path.display().to_string());
            }
            Ok(Ok(Output::Open(Opened::Other(doc), path))) => {
                self.load_document(w, doc, path.display().to_string());
            }
            Ok(Ok(Output::Compare(report, path, changes))) => {
                self.baseline = Some((report, path));
                self.changes = Arc::new(changes);
                self.tab = Tab::Changes;
                data.set_document_view(false);
                data.set_plain_view(false);
                data.set_query(Default::default());
                self.present(w);
            }
            Ok(Ok(Output::Saved(path))) => {
                super::super::report_saved(w, &path);
                self.list_saved(w);
            }
            #[cfg(windows)]
            Ok(Ok(Output::Exported(result))) => {
                super::super::map::report_written(w, result);
                self.list_saved(w);
            }
            #[cfg(windows)]
            Ok(Ok(Output::Removed(outcome))) => {
                self.history
                    .retain(|entry| !outcome.deleted.contains(&entry.path));
                self.present_history(w);
                if outcome.deleted.contains(Path::new(&self.path)) {
                    self.close(w);
                    if let Some(map) = self.map.upgrade() {
                        map.borrow_mut().close_saved(w);
                    }
                } else if self
                    .baseline
                    .as_ref()
                    .is_some_and(|(_, p)| outcome.deleted.contains(p))
                {
                    self.clear_baseline(w);
                }
                w.set_notice(outcome.notice().into());
                self.list_saved(w);
            }
            Ok(Err(err)) => {
                #[cfg(windows)]
                if task.request == Request::Remove {
                    self.list_saved(w);
                }
                w.set_notice(format!("{} · {}", t(task.request.failure()), diagnostic(err)).into());
            }
            Err(_) => {
                #[cfg(windows)]
                if task.request == Request::Remove {
                    self.list_saved(w);
                }
                w.set_notice(t(task.request.failure()).into());
            }
        }
    }

    pub(super) fn filter_rows(&mut self, w: &MainWindow) {
        let Some(report) = &self.report else { return };
        let data = w.global::<ReportsData>();
        let query = data.get_query();
        self.work.query_id = self.work.query_id.wrapping_add(1);
        let count = match self.tab {
            Tab::Candidates => report.findings.len(),
            Tab::Changes => self.changes.len(),
            Tab::Folders => report.space_map.as_ref().map_or(0, |m| m.folders.len()),
            Tab::Largest => report.space_map.as_ref().map_or(0, |m| m.largest.len()),
        };
        if count <= 4096 {
            data.set_filtering(false);
            data.set_rows(table::rows(
                report.clone(),
                self.changes.clone(),
                self.tab,
                &query,
            ));
            return;
        }
        data.set_rows(Default::default());
        data.set_filtering(true);
        if self.work.filtering.is_some() {
            // A newer query supersedes the old result without spawning a
            // worker per keystroke. Read the latest query once it completes.
            return;
        }
        let report = report.clone();
        let changes = self.changes.clone();
        let tab = self.tab;
        let query = query.to_string();
        match Builder::new()
            .name("report-filter".into())
            .spawn(move || table::ordered(&report, &changes, tab, &query))
        {
            Ok(worker) => self.work.filtering = Some((self.work.query_id, worker)),
            Err(_) => {
                data.set_filtering(false);
                data.set_empty_message(t("Could not open scan report").into());
            }
        }
    }

    pub(in crate::ViewModels) fn tick(&mut self, w: &MainWindow) {
        self.finish_history(w);
        self.finish_job(w);
        if self
            .work
            .filtering
            .as_ref()
            .is_some_and(|(_, handle)| handle.is_finished())
        {
            let (id, worker) = self.work.filtering.take().unwrap();
            let result = worker.join();
            let data = w.global::<ReportsData>();
            if !data.get_filtering() {
                return;
            }
            if id != self.work.query_id {
                self.filter_rows(w);
                return;
            }
            data.set_filtering(false);
            if let (Ok(indices), Some(report)) = (result, self.report.as_ref()) {
                data.set_rows(table::model(
                    report.clone(),
                    self.changes.clone(),
                    self.tab,
                    indices,
                ));
            } else {
                data.set_empty_message(t("Could not open scan report").into());
            }
        }
    }
}
