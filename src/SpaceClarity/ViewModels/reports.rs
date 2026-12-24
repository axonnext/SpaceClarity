//! Saved scan data is observational. Only the map and rendered text leave this viewer.
use super::{MainWindow, ReportRow, ReportsData};
use crate::Core::document::{self, Document, Opened};
use crate::Core::localise::t;
use crate::Core::spacemap::SpaceMap;
use crate::Core::storage::{self, Report};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

pub(super) mod reader;
mod table;
mod work;
use work::{Output, Request};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Candidates,
    Folders,
    Largest,
    Changes,
}

impl Tab {
    fn initial(report: &Report) -> Self {
        if document::has_cleanup(report) {
            Self::Candidates
        } else {
            Self::Folders
        }
    }

    fn select(index: i32, report: &Report, has_baseline: bool) -> Option<Self> {
        match index {
            0 if document::has_cleanup(report) => Some(Self::Candidates),
            1 if report.space_map.is_some() => Some(Self::Folders),
            2 if report.space_map.is_some() => Some(Self::Largest),
            3 if has_baseline => Some(Self::Changes),
            _ => None,
        }
    }

    fn empty_message(self) -> &'static str {
        match self {
            Self::Candidates => "No cleanup candidates were recorded.",
            Self::Folders => "No folder totals were recorded.",
            Self::Largest => "No large files were recorded.",
            Self::Changes => "No changes recorded.",
        }
    }
}

#[derive(Default)]
pub(super) struct ReportState {
    demo: bool,
    map: std::rc::Weak<RefCell<super::map::MapState>>,
    report: Option<Arc<Report>>,
    other: Option<Arc<Document>>,
    path: String,
    history: Vec<storage::SavedReport>,
    work: work::Work,
    tab: Tab,
    baseline: Option<(Report, PathBuf)>,
    changes: Arc<Vec<storage::Change>>,
}

impl ReportState {
    pub(super) fn new(demo: bool, map: &super::Shared<super::map::MapState>) -> Self {
        Self {
            demo,
            map: Rc::downgrade(map),
            ..Default::default()
        }
    }

    pub(super) fn saved_map(&self) -> Option<Arc<Report>> {
        self.report
            .as_ref()
            .filter(|r| r.space_map.is_some())
            .cloned()
    }

    pub(super) fn refresh(&mut self, w: &MainWindow) {
        let data = w.global::<ReportsData>();
        data.set_dialogs(!self.demo || data.get_standalone());
        self.list_saved(w);
        self.present(w);
    }

    fn replace(&mut self, w: &MainWindow, path: String) {
        // A successful replacement ends the previous viewing session. Never
        // leave its map, selected path or baseline attached to another report.
        if self.report.is_some() || self.other.is_some() {
            self.close(w);
            if let Some(map) = self.map.upgrade() {
                map.borrow_mut().close_saved(w);
            }
        }
        self.invalidate(w);
        self.path = path;
        let data = w.global::<ReportsData>();
        data.set_document_view(true);
        data.set_plain_view(true);
        data.set_text_page(0);
    }

    pub(super) fn load_document(&mut self, w: &MainWindow, doc: Document, path: String) {
        self.replace(w, path);
        self.other = Some(Arc::new(doc));
        self.present(w);
    }

    pub(super) fn load(&mut self, w: &MainWindow, report: Report, path: String) {
        self.replace(w, path);
        self.report = Some(Arc::new(report));
        self.clear_baseline(w);
    }

    pub(super) fn open_file(&mut self, w: &MainWindow, path: PathBuf, baseline: bool) {
        if !w.global::<ReportsData>().get_dialogs() {
            return;
        }
        if baseline {
            let Some(current) = self.report.clone() else {
                return;
            };
            self.start(w, Request::Compare, move || {
                let base = storage::read_report(&path)?;
                let changes = storage::compare(&base, &current);
                Ok(Output::Compare(base, path, changes))
            });
        } else {
            self.start(w, Request::Open, move || {
                document::read(&path).map(|opened| Output::Open(opened, path))
            });
        }
    }

    /// End the viewing session without affecting saved files, cleanup or the
    /// list of reports the user can open next.
    pub(super) fn close(&mut self, w: &MainWindow) {
        self.invalidate(w);
        self.report = None;
        self.other = None;
        self.path.clear();
        self.baseline = None;
        self.changes = Arc::default();
        self.tab = Tab::default();
        let data = w.global::<ReportsData>();
        data.set_loaded(false);
        data.set_document_view(false);
        data.set_plain_view(false);
        data.set_plain_text(Default::default());
        data.set_text_page(0);
        data.set_page_count(0);
        data.set_other_document(false);
        data.set_document_title(Default::default());
        data.set_document_summary(Default::default());
        data.set_document_rows(Default::default());
        data.set_show_history(false);
        data.set_removal_index(-1);
        data.set_confirm_marked(false);
        data.set_show_details(false);
        // The virtual row model itself owns a reference to the report.
        data.set_rows(Default::default());
        data.set_selected(Default::default());
        data.set_current_tab(0);
        data.set_query(Default::default());
        data.set_source(Default::default());
        data.set_scan_time(Default::default());
        data.set_candidate_size(Default::default());
        data.set_candidate_files(Default::default());
        data.set_locations(Default::default());
        data.set_has_cleanup(false);
        data.set_has_map(false);
        data.set_index_summary(Default::default());
        data.set_mapped_size(Default::default());
        data.set_map_info(Default::default());
        data.set_map_caption(Default::default());
        data.set_map_counts(Default::default());
        data.set_baseline(Default::default());
        data.set_compatible(false);
        data.set_empty_message(Default::default());
    }

    fn clear_baseline(&mut self, w: &MainWindow) {
        self.baseline = None;
        self.tab = self.report.as_deref().map(Tab::initial).unwrap_or_default();
        self.changes = Arc::default();
        w.global::<ReportsData>().set_query(SharedString::default());
        self.present(w);
    }

    fn present(&mut self, w: &MainWindow) {
        let data = w.global::<ReportsData>();
        data.set_show_history(false);
        data.set_removal_index(-1);
        data.set_confirm_marked(false);
        data.set_show_details(false);
        data.set_loaded(self.report.is_some() || self.other.is_some());
        data.set_other_document(self.other.is_some());
        if let Some(doc) = &self.other {
            data.set_source(leaf_name(Path::new(&self.path)).into());
            data.set_document_title(doc.title.as_str().into());
            data.set_document_rows(reader::other(doc.clone()));
            show_page(w, data.get_text_page());
            return;
        }
        let Some(report) = self.report.as_ref() else {
            return;
        };
        let name = leaf_name(Path::new(&self.path));
        let kind = match name.as_str() {
            "" if self.demo => "Demo scan",
            "" => "Live scan",
            _ => "Report file",
        };
        let source = if name.is_empty() {
            t(kind)
        } else {
            format!("{}  ·  {name}", t(kind))
        };
        data.set_source(source.into());
        data.set_scan_time(report.display_date().into());
        let has_cleanup = document::has_cleanup(report);
        data.set_has_cleanup(has_cleanup);
        if has_cleanup {
            let bytes = report.findings.iter().map(|r| u128::from(r.bytes)).sum();
            let files = report.findings.iter().map(|r| u128::from(r.files)).sum();
            data.set_candidate_size(table::total_bytes(bytes).into());
            data.set_candidate_files(table::number(files).into());
            data.set_locations(
                crate::Core::localise::count_shown(
                    report.findings.len() == 1,
                    &table::number(report.findings.len() as u128),
                    "1 location",
                    "{} locations",
                )
                .into(),
            );
        } else {
            data.set_candidate_size(Default::default());
            data.set_candidate_files(Default::default());
            data.set_locations(Default::default());
        }
        let map = report.space_map.as_ref();
        data.set_has_map(map.is_some());
        data.set_index_summary(
            map.filter(|m| m.partial_index())
                .map(|m| m.report_summary().into())
                .unwrap_or_default(),
        );
        data.set_document_title(
            t(if has_cleanup {
                "Scan report"
            } else {
                "Disk Atlas"
            })
            .into(),
        );
        if let Some(map) = map {
            data.set_mapped_size(crate::Core::format_bytes(map.bytes).into());
            data.set_map_info(map_info(map).into());
            data.set_map_caption(map_caption(map).into());
            data.set_map_counts(map_counts(map).into());
        } else {
            data.set_mapped_size(Default::default());
            data.set_map_info(Default::default());
            data.set_map_caption(Default::default());
            data.set_map_counts(Default::default());
        }
        let mut summary = Vec::new();
        if has_cleanup {
            summary.push(format!(
                "{}  {}",
                t("Candidate size"),
                data.get_candidate_size()
            ));
            summary.push(format!(
                "{}  {}",
                t("Candidate files"),
                data.get_candidate_files()
            ));
        }
        if let Some(map) = map {
            summary.push(format!("{}  {}", t("Drive mapped"), data.get_mapped_size()));
            if !has_cleanup {
                summary.push(format!(
                    "{}  {}",
                    t("Files"),
                    table::number(map.files.into())
                ));
                summary.push(format!(
                    "{}  {}",
                    t("Folders"),
                    table::number(map.folders.len() as u128)
                ));
            }
        }
        if let Some(map) = map.filter(|m| m.partial_index()) {
            summary.push(map.report_summary());
        }
        data.set_document_summary(summary.join("     ·     ").into());
        let baseline = self.baseline.as_ref().map(|(base, path)| {
            let title = match partial_comparison(base, report) {
                Some(notice) => format!("{}  ·  {}", t(notice), t("Baseline")),
                None => t("Baseline"),
            };
            format!(
                "{}  ·  {}  ·  {}",
                title,
                leaf_name(path),
                base.display_date()
            )
        });
        data.set_baseline(baseline.unwrap_or_default().into());
        data.set_compatible(
            self.baseline
                .as_ref()
                .is_none_or(|(b, _)| comparable(b, report)),
        );
        data.set_document_rows(reader::scan(
            report.clone(),
            self.changes.clone(),
            &data.get_baseline(),
            data.get_compatible(),
        ));
        show_page(w, data.get_text_page());
        self.show_rows(w);
    }

    fn show_rows(&mut self, w: &MainWindow) {
        let Some(current) = &self.report else { return };
        let data = w.global::<ReportsData>();
        data.set_current_tab(self.tab as i32);
        data.set_show_details(false);
        let query = data.get_query();
        let truncated_comparison = self.baseline.as_ref().is_some_and(|(base, _)| {
            matches!((&base.space_map, &current.space_map), (Some(a), Some(b)) if a.truncated || b.truncated)
        });
        let partial = self
            .baseline
            .as_ref()
            .and_then(|(base, _)| partial_comparison(base, current));
        let empty = if self.tab == Tab::Changes && truncated_comparison {
            "Some folder details were omitted from the original scan."
        } else if self.tab == Tab::Changes && !data.get_compatible() {
            "The selected scans cannot be compared."
        } else if !query.trim().is_empty() {
            "No matching rows."
        } else if let Some(notice) = partial.filter(|_| self.tab == Tab::Changes) {
            notice
        } else {
            self.tab.empty_message()
        };
        data.set_empty_message(t(empty).into());
        self.filter_rows(w);
    }
}

fn show_page(w: &MainWindow, requested: i32) {
    let data = w.global::<ReportsData>();
    let (body, page, pages) = reader::plain_page(&data.get_document_rows(), requested);
    data.set_text_page(page);
    data.set_page_count(pages);
    let summary = data.get_document_summary();
    data.set_plain_text(if page == 0 && !summary.is_empty() {
        format!("{summary}\n\n{body}").into()
    } else {
        body
    });
}

// A single row action is independent of any marked rows. The batch action
// always uses exactly the marked rows in the order shown in the confirmation.
fn removal_indices(index: i32, batch: bool, marks: &ModelRc<bool>) -> Vec<usize> {
    match (index, batch) {
        (-1, true) => marks
            .iter()
            .enumerate()
            .filter_map(|(i, marked)| marked.then_some(i))
            .collect(),
        (i, false) if i >= 0 => vec![i as usize],
        _ => Vec::new(),
    }
}

fn clear_marks(data: &ReportsData, history: &[storage::SavedReport]) {
    data.set_confirm_marked(false);
    data.set_removal_index(-1);
    data.set_marked(ModelRc::new(VecModel::from(vec![false; history.len()])));
    show_marks(data, history);
}

/// Marks every report that can be deleted. The others have no check box.
fn mark_all(marks: &ModelRc<bool>, removable: impl Iterator<Item = bool>) {
    for (row, removable) in removable.enumerate() {
        if removable && marks.row_data(row) == Some(false) {
            marks.set_row_data(row, true);
        }
    }
}

/// Whether some report that can be deleted isn't marked.
fn unmarked(marks: &ModelRc<bool>, mut removable: impl Iterator<Item = bool>) -> bool {
    marks
        .iter()
        .any(|marked| removable.next() == Some(true) && !marked)
}

/// Says how many reports are marked, which ones they are and how much space
/// they take up.
fn show_marks(data: &ReportsData, history: &[storage::SavedReport]) {
    let marks = data.get_marked();
    let mut names = Vec::new();
    let mut bytes = 0u128;
    for i in removal_indices(-1, true, &marks) {
        let entry = &history[i];
        bytes += u128::from(entry.bytes);
        names.push(saved_label(entry));
    }
    data.set_marked_size(if names.is_empty() {
        Default::default()
    } else {
        table::total_bytes(bytes).into()
    });
    data.set_marked_names(ModelRc::new(VecModel::from(names)));
    data.set_unmarked(unmarked(&marks, history.iter().map(|e| e.removable())));
}

/// The list is open, and no report is being deleted or waits for a
/// confirmation.
fn marking(data: &ReportsData, history: &[storage::SavedReport]) -> bool {
    data.get_show_history()
        && !data.get_working()
        && !data.get_confirm_marked()
        && data.get_removal_index() == -1
        && data.get_marked().row_count() == history.len()
}

fn saved_label(entry: &storage::SavedReport) -> SharedString {
    let name = crate::Core::spacemap::safe_display(&leaf_name(&entry.path));
    format!("{}  ·  {name}", crate::Core::format_bytes(entry.bytes)).into()
}

pub(super) fn bind(w: &MainWindow, state: Rc<RefCell<ReportState>>) {
    let data = w.global::<ReportsData>();
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_turn_page(move |page| {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<ReportsData>();
        if data.get_loaded()
            && data.get_plain_view()
            && !data.get_show_history()
            && !data.get_show_details()
        {
            show_page(&w, page);
        }
    });
    let weak = w.as_weak();
    data.on_select_tab(move |tab| {
        let Some(w) = weak.upgrade() else { return };
        let mut viewer = viewer.borrow_mut();
        let data = w.global::<ReportsData>();
        if matches!(tab, 4 | 5) && data.get_loaded() {
            data.set_plain_view(tab == 5);
            data.set_document_view(true);
            data.set_show_details(false);
            return;
        }
        let Some(report) = viewer.report.as_deref() else {
            return;
        };
        let Some(selected) = Tab::select(tab, report, viewer.baseline.is_some()) else {
            return;
        };
        data.set_document_view(false);
        data.set_plain_view(false);
        if selected != viewer.tab {
            viewer.tab = selected;
            w.global::<ReportsData>().set_query(SharedString::default());
            viewer.show_rows(&w);
        }
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_filter(move |query| {
        let Some(w) = weak.upgrade() else { return };
        w.global::<ReportsData>().set_query(query);
        viewer.borrow_mut().show_rows(&w);
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_clear_baseline(move || {
        let Some(w) = weak.upgrade() else { return };
        let mut viewer = viewer.borrow_mut();
        if !w.global::<ReportsData>().get_working() {
            viewer.clear_baseline(&w);
        }
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_show_saved(move || {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<ReportsData>();
        if !data.get_working() && !data.get_show_history() && !data.get_show_details() {
            clear_marks(&data, &viewer.borrow().history);
            data.set_show_history(true);
        }
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_toggle_report(move |index| {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<ReportsData>();
        let history = &viewer.borrow().history;
        let entry = history.get(index as usize);
        if !marking(&data, history) || !entry.is_some_and(storage::SavedReport::removable) {
            return;
        }
        let marks = data.get_marked();
        let Some(marked) = marks.row_data(index as usize) else {
            return;
        };
        marks.set_row_data(index as usize, !marked);
        show_marks(&data, history);
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_mark_all_reports(move || {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<ReportsData>();
        let history = &viewer.borrow().history;
        if marking(&data, history) {
            mark_all(&data.get_marked(), history.iter().map(|e| e.removable()));
            show_marks(&data, history);
        }
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_open_history(move |index| {
        let Some(w) = weak.upgrade() else { return };
        let mut viewer = viewer.borrow_mut();
        if let Some(entry) = viewer.history.get(index as usize).cloned() {
            viewer.open_file(&w, entry.path, false);
        }
    });
    let weak = w.as_weak();
    data.on_copy_text(move |path| {
        if let Some(w) = weak.upgrade() {
            w.invoke_copy_text(path);
        }
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_export_text(move || {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<ReportsData>();
        if !data.get_dialogs() || data.get_show_history() || data.get_show_details() {
            return;
        }
        let mut viewer = viewer.borrow_mut();
        if let Some(report) = viewer.report.clone() {
            viewer.start(&w, Request::Text, move || {
                document::export_text(&report).map(Output::Saved)
            });
        } else if let Some(doc) = viewer.other.clone() {
            viewer.start(&w, Request::Text, move || {
                document::export_other(&doc).map(Output::Saved)
            });
        }
    });
    #[cfg(windows)]
    bind_dialogs(w, state.clone());
    state.borrow_mut().refresh(w);
}

#[cfg(windows)]
fn bind_dialogs(w: &MainWindow, state: Rc<RefCell<ReportState>>) {
    let data = w.global::<ReportsData>();
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_pick(move |baseline| {
        let Some(w) = weak.upgrade() else { return };
        if !w.global::<ReportsData>().get_dialogs() {
            return;
        }
        let mut picker = rfd::FileDialog::new()
            .set_title(t(if baseline {
                "Choose baseline"
            } else {
                "Open report"
            }))
            .add_filter(t("Reports"), &["axn2"]);
        if let Ok(dir) = storage::in_user_scope(storage::app_dir) {
            picker = picker.set_directory(dir);
        }
        if let Some(file) = picker.pick_file() {
            viewer.borrow_mut().open_file(&w, file, baseline);
        }
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_export_report(move || {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<ReportsData>();
        if !data.get_dialogs() || data.get_show_history() || data.get_show_details() {
            return;
        }
        let mut viewer = viewer.borrow_mut();
        let Some(report) = viewer.report.clone() else {
            return;
        };
        viewer.start(&w, Request::Export, move || {
            storage::export_report(&report).map(Output::Exported)
        });
    });
    let weak = w.as_weak();
    data.on_remove_report(move || {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<ReportsData>();
        let mut viewer = state.borrow_mut();
        if viewer.demo
            || data.get_standalone()
            || !data.get_show_history()
            || data.get_working()
            || w.get_page() != super::REPORTS
        {
            return;
        }
        let batch = data.get_confirm_marked();
        let indices = removal_indices(data.get_removal_index(), batch, &data.get_marked());
        if indices.is_empty() || (batch && indices.len() != data.get_marked_names().row_count()) {
            return;
        }
        // While the picker is open the list is frozen. Copy the exact stamps
        // behind the visible names before closing it or scheduling any I/O.
        let mut entries = Vec::with_capacity(indices.len());
        for (position, index) in indices.into_iter().enumerate() {
            let Some(entry) = viewer.history.get(index).filter(|e| e.removable()) else {
                return;
            };
            let shown = if batch {
                data.get_marked_names().row_data(position)
            } else {
                data.get_history().row_data(index)
            };
            if shown != Some(saved_label(entry)) {
                return;
            }
            entries.push(entry.clone());
        }
        data.set_show_history(false);
        clear_marks(&data, &viewer.history);
        viewer.start(&w, Request::Remove, move || {
            let mut result = work::Removal::default();
            for entry in entries {
                let outcome = storage::remove_saved(&entry);
                result.record(entry.path, outcome);
            }
            Ok(Output::Removed(result))
        });
    });
}

fn leaf_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
/// What to say about a comparison of two comparable maps that could not read
/// everything. `None` if both maps are complete or they can't be compared.
fn partial_comparison(a: &Report, b: &Report) -> Option<&'static str> {
    let (Some(x), Some(y)) = (&a.space_map, &b.space_map) else {
        return None;
    };
    if !storage::comparable_maps(x, y) {
        return None;
    }
    match storage::comparison_uncertainty(x, y) {
        storage::Uncertainty::None => None,
        storage::Uncertainty::Excluded => Some("Partial data. Uncertain paths are excluded."),
        storage::Uncertainty::Unlocated => Some(
            "Partial data. A report from an earlier version does not record which folders could not be read. Some changes may come from those folders.",
        ),
    }
}

fn comparable(a: &Report, b: &Report) -> bool {
    match (&a.space_map, &b.space_map) {
        (Some(x), Some(y)) => storage::comparable_maps(x, y),
        (None, None) => true,
        _ => !a.findings.is_empty() && !b.findings.is_empty(),
    }
}

fn map_caption(map: &SpaceMap) -> String {
    let root = crate::Core::spacemap::safe_display(&map.root);
    if map.skipped > 0 || (map.truncated && map.coverage.compacted == 0) {
        format!("{}  ·  {root}", t("Partial map"))
    } else if map.truncated {
        format!("{}  ·  {root}", t("Details grouped"))
    } else {
        root
    }
}

fn map_counts(map: &SpaceMap) -> String {
    // Folder totals include their descendants. Summing those rows would
    // count each file once per ancestor, so use the recorded root counts.
    format!(
        "{}  {}  ·  {}  {}",
        t("Folders"),
        table::number(map.folders.len() as u128),
        t("Files"),
        table::number(map.files.into())
    )
}

fn map_info(map: &SpaceMap) -> String {
    let mut info = format!("{}  ·  {}", map_caption(map), map_counts(map));
    if map.skipped > 0 {
        info.push_str(&format!(
            "  ·  {}",
            crate::Core::localise::count_shown(
                map.skipped == 1,
                &table::number(map.skipped.into()),
                "1 skipped",
                "{} skipped",
            ),
        ));
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_selection_never_includes_unmarked_or_unconfirmed_rows() {
        let marks = ModelRc::new(VecModel::from(vec![true, false, true, false, true]));
        assert_eq!(removal_indices(-1, true, &marks), vec![0, 2, 4]);
        assert_eq!(removal_indices(1, false, &marks), vec![1]);
        assert!(removal_indices(-1, false, &marks).is_empty());
        assert!(removal_indices(0, true, &marks).is_empty());
        marks.set_row_data(2, false);
        assert_eq!(removal_indices(-1, true, &marks), vec![0, 4]);
        assert!(removal_indices(-1, true, &ModelRc::default()).is_empty());
    }

    #[test]
    fn select_all_marks_exactly_the_reports_that_can_be_deleted() {
        let removable = [true, false, true, true, false];
        let marks = ModelRc::new(VecModel::from(vec![false, false, true, false, false]));
        assert!(unmarked(&marks, removable.into_iter()));
        mark_all(&marks, removable.into_iter());
        assert_eq!(removal_indices(-1, true, &marks), vec![0, 2, 3]);
        assert!(!unmarked(&marks, removable.into_iter()));
        // A second click changes nothing, and one report can be left out again.
        mark_all(&marks, removable.into_iter());
        assert_eq!(removal_indices(-1, true, &marks), vec![0, 2, 3]);
        marks.set_row_data(2, false);
        assert!(unmarked(&marks, removable.into_iter()));
        // Without a report that can be deleted there is nothing to select.
        let marks = ModelRc::new(VecModel::from(vec![false; 2]));
        assert!(!unmarked(&marks, [false; 2].into_iter()));
        mark_all(&marks, [false; 2].into_iter());
        assert!(removal_indices(-1, true, &marks).is_empty());
        assert!(!unmarked(&ModelRc::default(), std::iter::empty()));
    }

    #[test]
    fn only_tabs_with_a_corresponding_report_section_can_be_selected() {
        let combined = storage::sample_report().unwrap();
        let mut atlas = combined.clone();
        atlas.findings.clear();
        let mut cleanup = combined.clone();
        cleanup.space_map = None;
        let mut empty = cleanup.clone();
        empty.findings.clear();

        for (report, initial, tabs) in [
            (
                &combined,
                Tab::Candidates,
                vec![Tab::Candidates, Tab::Folders, Tab::Largest],
            ),
            (&atlas, Tab::Folders, vec![Tab::Folders, Tab::Largest]),
            (&cleanup, Tab::Candidates, vec![Tab::Candidates]),
            (&empty, Tab::Candidates, vec![Tab::Candidates]),
        ] {
            assert_eq!(Tab::initial(report), initial);
            let available = (0..=3)
                .filter_map(|index| Tab::select(index, report, false))
                .collect::<Vec<_>>();
            assert_eq!(available, tabs);
            assert_eq!(Tab::select(3, report, true), Some(Tab::Changes));
        }
    }

    #[test]
    fn browsing_an_open_map_reuses_the_report_and_all_its_paths() {
        let report = Arc::new(storage::sample_report().unwrap());
        let state = ReportState {
            report: Some(report.clone()),
            ..Default::default()
        };
        assert!(Arc::ptr_eq(&report, &state.saved_map().unwrap()));
    }

    #[test]
    fn report_strings_remain_literal_text_in_the_display_model() {
        let mut report = storage::sample_report().unwrap();
        report.findings.truncate(1);
        let item = &mut report.findings[0];
        let label = r#"<svg><image href="file:///unknown.png"/></svg>"#;
        let category = r#"@image-url("other.svg")"#;
        let path = "https://example.invalid/picture.svg";
        item.label = label.into();
        item.group = category.into();
        item.path = path.into();
        let model = table::rows(
            Arc::new(report),
            Arc::default(),
            Tab::Candidates,
            "unknown.png",
        );
        let row = model.row_data(0).unwrap();
        assert_eq!(row.label.as_str(), label);
        assert_eq!(row.category.as_str(), category);
        assert_eq!(row.path.as_str(), path);
    }

    #[test]
    fn saved_names_are_shown_as_written_and_cannot_reorder_the_table() {
        // Interface text that English already shows differently.
        let key = "Scan my PC";
        assert_ne!(t(key), key);
        let leftover = r"C:\Users\Demo\AppData\Local\Scan my PC";
        let temporary = r"C:\Users\Demo\AppData\Local\Temp";
        let spoofed = "C:\\Users\\Demo\\Downloads\\clip\u{202e}4pm.exe";
        let mut report = storage::sample_report().unwrap();
        report.findings.truncate(3);
        for (item, (group, label, path)) in report.findings.iter_mut().zip([
            ("Leftover app folders", key, leftover),
            ("Temporary", key, temporary),
            ("Large downloads", "clip\u{202e}4pm.exe", spoofed),
        ]) {
            (item.group, item.label, item.path) = (group.into(), label.into(), path.into());
        }
        let model = table::rows(Arc::new(report), Arc::default(), Tab::Candidates, "");
        let rows: Vec<_> = (0..model.row_count())
            .map(|i| model.row_data(i).unwrap())
            .collect();
        let row = |path: &str| {
            rows.iter()
                .find(|r| r.path.as_str() == path)
                .unwrap_or_else(|| panic!("{path}"))
        };
        assert_eq!(row(leftover).label.as_str(), key);
        assert_eq!(row(temporary).label.as_str(), t(key));
        let shown = row("C:\\Users\\Demo\\Downloads\\clip\u{fffd}4pm.exe");
        assert_eq!(shown.label.as_str(), "clip\u{fffd}4pm.exe");
    }

    #[test]
    fn reopened_scan_keeps_nested_totals_and_ranked_files_after_contents_change() {
        use std::{fs, sync::atomic::AtomicBool};

        struct Fixture(PathBuf);
        impl Drop for Fixture {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let dir =
            std::env::temp_dir().join(format!("spaceclarity-view-report-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let fixture = Fixture(dir);
        let root = fixture.0.join("Measured");
        let nested = root.join("Nested");
        fs::create_dir_all(&nested).unwrap();
        fs::write(root.join("small.bin"), [0; 37]).unwrap();
        fs::write(nested.join("large.bin"), [0; 8192]).unwrap();
        let map = crate::Core::spacemap::scan(&root, &AtomicBool::new(false)).unwrap();
        let path = fixture.0.join("saved.axn2");
        let report = Report::new(&crate::Core::demo::findings(), Some(map));
        storage::write_report(&path, &report).unwrap();
        drop(report);
        // Neither reopening nor changing tabs may query the original files.
        fs::remove_dir_all(&root).unwrap();
        let Opened::Scan(saved) = document::read(&path).unwrap() else {
            panic!("expected a scan report");
        };
        let report = Arc::new(saved);
        let map = report.space_map.as_ref().unwrap();
        assert_eq!((map.bytes, map.files), (8229, 2));
        assert_eq!(
            map_counts(map),
            format!("{}  2  ·  {}  2", t("Folders"), t("Files"))
        );
        let folders = table::rows(report.clone(), Arc::default(), Tab::Folders, "");
        assert_eq!(folders.row_count(), 2);
        let top = folders.row_data(0).unwrap();
        assert_eq!(top.label.as_str(), "Measured");
        assert_eq!(top.files.as_str(), "2");
        assert_eq!(top.size.as_str(), crate::Core::format_bytes(8229));
        let child = folders.row_data(1).unwrap();
        assert_eq!(child.files.as_str(), "1");
        assert_eq!(child.size.as_str(), crate::Core::format_bytes(8192));
        let files = table::rows(report.clone(), Arc::default(), Tab::Largest, "");
        assert_eq!(files.row_count(), 2);
        assert_eq!(files.row_data(0).unwrap().label.as_str(), "large.bin");
        assert_eq!(files.row_data(1).unwrap().label.as_str(), "small.bin");
        let doc = reader::scan(report, Arc::default(), "", true);
        let (plain, _, _) = reader::plain_page(&doc, 0);
        assert!(plain.contains("large.bin") && plain.contains("small.bin"));
        assert!(plain.contains(&crate::Core::format_bytes(8229)));
    }

    #[test]
    fn sample_models_keep_paths_when_switching_and_filtering_tabs() {
        let report = Arc::new(storage::sample_report().unwrap());
        let model = |tab, query| table::rows(report.clone(), Arc::default(), tab, query);
        let candidates = model(Tab::Candidates, "");
        assert_eq!(candidates.row_count(), 7);
        assert_eq!(
            candidates.row_data(0).unwrap().path.as_str(),
            r"C:\Games\steamapps\common\Example"
        );
        let folders = model(Tab::Folders, "");
        assert_eq!(folders.row_data(0).unwrap().files.as_str(), "20,700");
        let largest = model(Tab::Largest, "  aRchIve  ");
        assert_eq!(largest.row_count(), 1);
        assert_eq!(largest.row_data(0).unwrap().label.as_str(), "Archive.zip");
        assert_eq!(model(Tab::Largest, "no matching item").row_count(), 0);
        assert_eq!(candidates.row_count(), 7);
    }

    #[test]
    fn partial_maps_are_labelled_and_truncated_maps_are_excluded_from_deltas() {
        let base = storage::sample_report().unwrap();
        let mut current = base.clone();
        let map = current.space_map.as_mut().unwrap();
        assert!(!map_info(map).contains(&t("Partial map")));
        map.skipped = 3;
        assert!(map_info(map).starts_with(&t("Partial map")));
        // No saved paths for the three gaps: a report from an earlier version.
        let unlocated = partial_comparison(&current, &base).unwrap();
        assert!(unlocated.contains("earlier version"));
        assert_eq!(partial_comparison(&base, &current), Some(unlocated));
        let map = current.space_map.as_mut().unwrap();
        let gap = crate::Core::spacemap::sample_gap(&format!(r"{}\Locked", map.root));
        map.unreadable = vec![gap; 3];
        assert_eq!(
            partial_comparison(&current, &base),
            Some("Partial data. Uncertain paths are excluded.")
        );
        assert_eq!(partial_comparison(&base, &base), None);
        let map = current.space_map.as_mut().unwrap();
        map.truncated = true;
        map.folders.pop();
        assert_eq!(partial_comparison(&base, &current), None);
        assert!(!comparable(&base, &current));
        assert!(!comparable(&current, &base));
        assert!(storage::compare(&base, &current).is_empty());
    }

    #[test]
    fn map_comparison_keeps_signs_and_excludes_unrelated_roots() {
        let mut base = storage::sample_report().unwrap();
        let mut current = base.clone();
        base.space_map.as_mut().unwrap().folders[0].bytes += 1024;
        current.space_map.as_mut().unwrap().folders[1].bytes += 2048;
        let changes = Arc::new(storage::compare(&base, &current));
        let model = table::rows(Arc::new(current.clone()), changes, Tab::Changes, "");
        assert_eq!(model.row_data(0).unwrap().size.as_str(), "+2.0 KiB");
        assert_eq!(model.row_data(1).unwrap().size.as_str(), "−1.0 KiB");
        current.space_map.as_mut().unwrap().root = r"D:\".into();
        assert!(!comparable(&base, &current));
    }
}
