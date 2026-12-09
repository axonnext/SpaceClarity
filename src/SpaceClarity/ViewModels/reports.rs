//! Saved scan data is observational. Only the map and rendered text leave this viewer.
use super::{MainWindow, ReportRow, ReportsData};
use crate::Core::document::{self, Document, Opened};
use crate::Core::localise::t;
use crate::Core::spacemap::SpaceMap;
use crate::Core::storage::{self, Report};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

pub(super) mod reader;
mod table;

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
    other: Option<Rc<Document>>,
    path: String,
    history: Vec<PathBuf>,
    tab: Tab,
    baseline: Option<(Report, PathBuf)>,
    changes: Rc<Vec<storage::Change>>,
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
        if !self.demo && !data.get_standalone() {
            match storage::report_paths() {
                Ok(paths) => self.history = paths,
                Err(err) => {
                    self.history.clear();
                    w.set_notice(err.to_string().into());
                }
            }
        }
        let names: Vec<_> = self
            .history
            .iter()
            .map(|path| {
                SharedString::from(
                    path.file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .as_ref(),
                )
            })
            .collect();
        data.set_history(ModelRc::new(VecModel::from(names)));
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
        self.path = path;
        let data = w.global::<ReportsData>();
        data.set_document_view(true);
        data.set_plain_view(true);
        data.set_text_page(0);
    }

    pub(super) fn load_document(&mut self, w: &MainWindow, doc: Document, path: String) {
        self.replace(w, path);
        self.other = Some(Rc::new(doc));
        self.present(w);
    }

    pub(super) fn load(&mut self, w: &MainWindow, report: Report, path: String) {
        self.replace(w, path);
        self.tab = Tab::initial(&report);
        self.report = Some(Arc::new(report));
        self.compare(w);
    }

    pub(super) fn open_file(&mut self, w: &MainWindow, path: PathBuf, baseline: bool) {
        if !w.global::<ReportsData>().get_dialogs() {
            return;
        }
        if baseline {
            if self.report.is_none() {
                return;
            }
            match storage::read_report(&path) {
                Ok(report) => {
                    self.baseline = Some((report, path));
                    self.tab = Tab::Changes;
                    w.global::<ReportsData>().set_document_view(false);
                    w.global::<ReportsData>().set_plain_view(false);
                    self.compare(w);
                }
                Err(err) => {
                    w.set_notice(format!("{} · {err}", t("Could not open scan report")).into())
                }
            }
            return;
        }
        match document::read(&path) {
            Ok(Opened::Scan(report)) => self.load(w, report, path.display().to_string()),
            Ok(Opened::Other(doc)) => self.load_document(w, doc, path.display().to_string()),
            Err(err) => w.set_notice(format!("{} · {err}", t("Could not open document")).into()),
        }
    }

    /// End the viewing session without affecting saved files, cleanup or the
    /// list of reports the user can open next.
    pub(super) fn close(&mut self, w: &MainWindow) {
        self.report = None;
        self.other = None;
        self.path.clear();
        self.baseline = None;
        self.changes = Rc::default();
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
        data.set_mapped_size(Default::default());
        data.set_map_info(Default::default());
        data.set_map_caption(Default::default());
        data.set_map_counts(Default::default());
        data.set_baseline(Default::default());
        data.set_compatible(false);
        data.set_empty_message(Default::default());
    }

    fn compare(&mut self, w: &MainWindow) {
        self.changes = Rc::new(match (&self.baseline, &self.report) {
            (Some((older, _)), Some(current)) => storage::compare(older, current),
            _ => vec![],
        });
        w.global::<ReportsData>().set_query(SharedString::default());
        self.present(w);
    }

    fn present(&self, w: &MainWindow) {
        let data = w.global::<ReportsData>();
        data.set_show_history(false);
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
                format!(
                    "{} {}",
                    table::number(report.findings.len() as u128),
                    t("locations")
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
        data.set_document_summary(summary.join("     ·     ").into());
        let baseline = self.baseline.as_ref().map(|(base, path)| {
            let title = if partial_comparison(base, report) {
                format!(
                    "{}  ·  {}",
                    t("Partial data. Uncertain paths are excluded."),
                    t("Baseline")
                )
            } else {
                t("Baseline")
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

    fn show_rows(&self, w: &MainWindow) {
        let Some(current) = &self.report else { return };
        let data = w.global::<ReportsData>();
        data.set_current_tab(self.tab as i32);
        data.set_show_details(false);
        let query = data.get_query();
        let truncated_comparison = self.baseline.as_ref().is_some_and(|(base, _)| {
            matches!((&base.space_map, &current.space_map), (Some(a), Some(b)) if a.truncated || b.truncated)
        });
        let empty = if self.tab == Tab::Changes && truncated_comparison {
            "Some folder details were omitted from the original scan."
        } else if self.tab == Tab::Changes && !data.get_compatible() {
            "The selected scans cannot be compared."
        } else if !query.trim().is_empty() {
            "No matching rows."
        } else if self.tab == Tab::Changes
            && self
                .baseline
                .as_ref()
                .is_some_and(|(base, _)| partial_comparison(base, current))
        {
            "Partial data. Uncertain paths are excluded."
        } else {
            self.tab.empty_message()
        };
        data.set_empty_message(t(empty).into());
        data.set_rows(table::rows(
            current.clone(),
            self.changes.clone(),
            self.tab,
            &query,
        ));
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
        viewer.borrow().show_rows(&w);
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_clear_baseline(move || {
        let Some(w) = weak.upgrade() else { return };
        let mut viewer = viewer.borrow_mut();
        viewer.baseline = None;
        viewer.tab = viewer
            .report
            .as_deref()
            .map(Tab::initial)
            .unwrap_or_default();
        viewer.compare(&w);
    });
    let weak = w.as_weak();
    let viewer = state.clone();
    data.on_open_history(move |index| {
        let Some(w) = weak.upgrade() else { return };
        let mut viewer = viewer.borrow_mut();
        if let Some(path) = viewer.history.get(index as usize).cloned() {
            viewer.open_file(&w, path, false);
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
        let viewer = viewer.borrow();
        let result = if let Some(report) = &viewer.report {
            document::export_text(report)
        } else if let Some(doc) = &viewer.other {
            document::export_other(doc)
        } else {
            return;
        };
        match result {
            Ok(path) => super::report_saved(&w, &path),
            Err(err) => {
                w.set_notice(format!("{} {err}", t("Could not save text document.")).into())
            }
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
    data.on_export_report(move || {
        let Some(w) = weak.upgrade() else { return };
        if !w.global::<ReportsData>().get_dialogs() {
            return;
        }
        let Some(report) = state.borrow().report.clone() else {
            return;
        };
        match storage::export_report(&report) {
            Ok(path) => super::report_saved(&w, &path),
            Err(err) => w.set_notice(format!("{} {err}", t("Could not save scan report.")).into()),
        }
    });
}

fn leaf_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn partial_comparison(a: &Report, b: &Report) -> bool {
    matches!((&a.space_map, &b.space_map), (Some(x), Some(y))
        if (x.skipped > 0 || y.skipped > 0) && storage::comparable_maps(x, y))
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
            "  ·  {} {}",
            table::number(map.skipped.into()),
            t("skipped"),
        ));
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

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
            Rc::default(),
            Tab::Candidates,
            "unknown.png",
        );
        let row = model.row_data(0).unwrap();
        assert_eq!(row.label.as_str(), label);
        assert_eq!(row.category.as_str(), category);
        assert_eq!(row.path.as_str(), path);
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
        let folders = table::rows(report.clone(), Rc::default(), Tab::Folders, "");
        assert_eq!(folders.row_count(), 2);
        let top = folders.row_data(0).unwrap();
        assert_eq!(top.label.as_str(), "Measured");
        assert_eq!(top.files.as_str(), "2");
        assert_eq!(top.size.as_str(), crate::Core::format_bytes(8229));
        let child = folders.row_data(1).unwrap();
        assert_eq!(child.files.as_str(), "1");
        assert_eq!(child.size.as_str(), crate::Core::format_bytes(8192));
        let files = table::rows(report.clone(), Rc::default(), Tab::Largest, "");
        assert_eq!(files.row_count(), 2);
        assert_eq!(files.row_data(0).unwrap().label.as_str(), "large.bin");
        assert_eq!(files.row_data(1).unwrap().label.as_str(), "small.bin");
        let doc = reader::scan(report, Rc::default(), "", true);
        let (plain, _, _) = reader::plain_page(&doc, 0);
        assert!(plain.contains("large.bin") && plain.contains("small.bin"));
        assert!(plain.contains(&crate::Core::format_bytes(8229)));
    }

    #[test]
    fn sample_models_keep_paths_when_switching_and_filtering_tabs() {
        let report = Arc::new(storage::sample_report().unwrap());
        let model = |tab, query| table::rows(report.clone(), Rc::default(), tab, query);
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
        assert!(partial_comparison(&current, &base));
        assert!(partial_comparison(&base, &current));
        let map = current.space_map.as_mut().unwrap();
        map.truncated = true;
        map.folders.pop();
        assert!(!partial_comparison(&base, &current));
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
        let changes = Rc::new(storage::compare(&base, &current));
        let model = table::rows(Arc::new(current.clone()), changes, Tab::Changes, "");
        assert_eq!(model.row_data(0).unwrap().size.as_str(), "+2.0 KiB");
        assert_eq!(model.row_data(1).unwrap().size.as_str(), "−1.0 KiB");
        current.space_map.as_mut().unwrap().root = r"D:\".into();
        assert!(!comparable(&base, &current));
    }
}
