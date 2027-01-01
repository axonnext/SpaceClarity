//! Drive exploration. The only paths eligible for scanning come from the drive
//! chooser. A report can populate the lists but cannot grant shell access.
mod boxes;
mod chart;
pub(super) mod choice;
mod find;
mod layout;
mod legend;
mod owners;
pub(super) mod tree;
mod types;

use super::{BlockData, MainWindow, MapData, MapDetail, MapDrive, MapFile, MapFolder, ReportsData};
use crate::Core::localise::diagnostic;
use crate::Core::{
    catalog::guarded::Guarded,
    costs::Files,
    engine::chosen::Item,
    format_bytes,
    localise::{compare, count, file_count, t},
    number, platform,
    spacemap::{
        self, BigFile, EXCLUDED, MapNote, SpaceMap,
        kinds::{FileTypes, Kind, kind_of},
        purpose::Purpose,
    },
    storage::{self, Report},
    threads as workers,
};
use find::{Filter, Hit, Pick};
use legend::Legend;
use owners::Owners;
use slint::{ComponentHandle, Model, ModelRc, ModelTracker, SharedString, VecModel};
use std::{
    borrow::Cow,
    cell::RefCell,
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use types::TypeList;

/// Files matched with their folders by one thread at a time.
const BATCH: usize = 4096;

struct Listing {
    stop: Arc<AtomicBool>,
    task: JoinHandle<io::Result<(Vec<BigFile>, u64)>>,
}

/// The smallest sizes that a search can ask for.
const SIZES: [u64; 6] = [0, 1 << 20, 10 << 20, 100 << 20, 1 << 30, 10 << 30];

/// What the list of files is wanted for.
enum Wanted {
    /// A kind of file or an extension. The number is that of the extension,
    /// or -1.
    Type(String, i32),
    /// A box of the treemap.
    Purpose(Purpose),
    Search,
}

/// Files being picked from the map for the list. Dropping this stops it.
struct Picking {
    wanted: Wanted,
    started: Instant,
    stop: Arc<AtomicBool>,
    task: Option<JoinHandle<Option<Vec<Hit>>>>,
}

impl Drop for Picking {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// How the current folder is shown.
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Folders,
    Types,
    Blocks,
}

struct Scan {
    root: PathBuf,
    stop: Arc<AtomicBool>,
    watch: Arc<spacemap::Watch>,
    task: JoinHandle<io::Result<IndexedMap>>,
}

/// A saved map being indexed off the UI thread. Dropping it discards the
/// result, so a later request or a new scan always wins.
struct Indexing {
    report: Arc<Report>,
    task: JoinHandle<(FolderIndex, Vec<MapNote>)>,
}

impl Drop for MapState {
    fn drop(&mut self) {
        if let Some(task) = &self.listing {
            task.stop.store(true, Ordering::Relaxed);
        }
        if let Some(scan) = &self.scan {
            scan.stop.store(true, Ordering::Relaxed);
        }
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

fn close_text(w: &MainWindow) {
    let ui = w.global::<MapData>();
    ui.set_show_text(false);
    ui.set_plain_text(Default::default());
    ui.set_text_page(0);
    ui.set_page_count(0);
}

pub(super) struct MapState {
    demo: bool,
    drives: Vec<PathBuf>,
    default_drive: PathBuf,
    report: Option<Arc<Report>>,
    saved: bool,
    current: usize,
    index: Arc<FolderIndex>,
    view: View,
    /// The kind of file whose extensions are shown.
    kind: Option<Kind>,
    /// The sums of the folder on display, until another one is opened.
    tally: Option<(usize, Rc<types::Tally>)>,
    /// The blocks or boxes on display, and the room that the page has for them.
    tree: Option<tree::Tree>,
    boxes: Option<boxes::Boxes>,
    /// What the files on the list are for, if they are those of one box.
    chosen: Option<Purpose>,
    canvas: tree::Canvas,
    look: tree::Look,
    picking: Option<Picking>,
    searching: bool,
    /// Whose files these are, once a search has asked for that.
    owners: Option<Arc<Owners>>,
    /// The kinds of file as the search lists them.
    kinds: Vec<Kind>,
    notes: Rc<Vec<MapNote>>,
    scan: Option<Scan>,
    indexing: Option<Indexing>,
    // Only a live map can launch a one-directory read. Switching folders or
    // reports drops this handle, so a late result cannot replace a newer view.
    listing: Option<Listing>,
    direct: Option<FileList>,
    /// The colours that the list of files shares with the view beside it.
    legend: Legend,
    writer: Option<JoinHandle<io::Result<storage::ReportWrite>>>,
    /// Another map has another number.
    generation: u64,
    /// What goes to the Recycle Bin, and what is being reviewed for that.
    marks: Rc<choice::Marks>,
    reviewed: Vec<Item>,
    /// The simulator compares what the files of a scanned drive cost.
    scans: super::costs::Scans,
}

impl MapState {
    pub(super) fn new(demo: bool, scans: super::costs::Scans, look: tree::Look) -> Self {
        let (default_drive, drives) = if demo {
            (
                PathBuf::from(r"C:\"),
                vec![PathBuf::from(r"C:\"), PathBuf::from(r"D:\")],
            )
        } else {
            (platform::system_drive(), platform::drives())
        };
        Self {
            demo,
            drives,
            default_drive,
            report: None,
            saved: false,
            current: 0,
            index: Arc::default(),
            view: View::Folders,
            kind: None,
            tally: None,
            tree: None,
            boxes: None,
            chosen: None,
            canvas: Default::default(),
            look,
            picking: None,
            searching: false,
            owners: None,
            kinds: Vec::new(),
            notes: Rc::default(),
            scan: None,
            indexing: None,
            listing: None,
            direct: None,
            legend: Legend::default(),
            writer: None,
            generation: 0,
            marks: Rc::default(),
            reviewed: Vec::new(),
            scans,
        }
    }

    fn map(&self) -> Option<&SpaceMap> {
        self.report.as_ref()?.space_map.as_ref()
    }

    fn live(&self) -> bool {
        !self.demo && !self.saved && self.report.is_some()
    }

    // Re-evaluate this from the visible snapshot after errors and cancellation.
    // A saved map can refer to a folder or even another computer's drive.
    fn active(&self) -> Option<usize> {
        let displayed = self
            .map()
            .map(|m| Path::new(&m.root))
            .unwrap_or(&self.default_drive);
        self.drives
            .iter()
            .position(|d| d.as_os_str().eq_ignore_ascii_case(displayed.as_os_str()))
    }

    fn target(&self) -> Option<usize> {
        self.active()
            .or_else(|| self.drives.iter().position(|d| d == &self.default_drive))
            .or_else(|| (!self.drives.is_empty()).then_some(0))
    }

    pub(super) fn demo_map(&mut self, w: &MainWindow) {
        if self.demo {
            self.install(
                w,
                IndexedMap::live(example(), Vec::new(), true),
                false,
                false,
            );
        }
    }

    /// For screenshots and the headless interaction test. All names are synthetic.
    pub(super) fn demo_coverage(&mut self, w: &MainWindow) {
        if !self.demo {
            return;
        }
        let mut map = example();
        map.skipped = 2;
        map.coverage.denied = 1;
        map.coverage.busy = 1;
        map.coverage.links = 2;
        map.coverage.metadata = 1;
        let notes = [
            (
                r"C:\System Volume Information",
                "Windows denied access to this location.",
            ),
            (
                r"C:\Users\Demo\AppData\Local\Temp\Session",
                "This location was in use.",
            ),
            (
                r"C:\Users\Demo\Documents\My Music",
                "Link recorded without following its target.",
            ),
            (
                r"C:\Documents and Settings",
                "Link recorded without following its target.",
            ),
            (
                r"C:\Users\Demo\OneDrive\Pictures\Lake.jpg",
                "File size read without opening the file.",
            ),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (path, reason))| MapNote {
            category: [2, 3, 0, 0, 0][i],
            kind: ["Folder", "Folder", "Link", "Link", "File"][i],
            os_error: [Some(5), Some(32), None, None, None][i],
            path: path.into(),
            reason,
        })
        .collect();
        self.install(w, IndexedMap::live(map, notes, true), false, false);
        w.global::<MapData>().set_show_coverage(true);
    }

    pub(super) fn close_saved(&mut self, w: &MainWindow) {
        if self.indexing.take().is_some() {
            self.toolbar(w);
        }
        if !self.saved {
            return;
        }
        self.report = None;
        self.notes = Rc::default();
        self.marks.begin(None);
        self.count_marks(w);
        self.biggest(w);
        self.index = Arc::default();
        self.current = 0;
        self.kind = None;
        self.tally = None;
        self.legend = Legend::default();
        self.saved = false;
        self.close_blocks(w);
        self.close_boxes(w);
        let ui = w.global::<MapData>();
        ui.set_files(Default::default());
        ui.set_folders(Default::default());
        ui.set_slices(Default::default());
        ui.set_selected_file(0);
        ui.set_at_root(true);
        ui.set_has_usage(false);
        close_text(w);
        ui.set_show_coverage(false);
        ui.set_note_filter(0);
        ui.set_scan_notes(Default::default());
        ui.set_coverage_rows(Default::default());
        ui.set_note_index(0);
        ui.set_warning(Default::default());
        ui.set_source_root(Default::default());
        ui.set_location(Default::default());
        ui.set_folder_size(Default::default());
        ui.set_details(Default::default());
        ui.set_total(Default::default());
        self.toolbar(w);
    }

    pub(super) fn show_saved(&mut self, w: &MainWindow, report: Arc<Report>) {
        if report.space_map.is_none() {
            return;
        }
        if let Some(scan) = self.scan.take() {
            scan.stop.store(true, Ordering::Relaxed);
        }
        // A large saved map takes a while to index. The window stays usable
        // and the current view stays in place until the new one is ready.
        let source = report.clone();
        self.indexing = None;
        match thread::Builder::new()
            .name("saved-map".into())
            .spawn(move || {
                let map = source.space_map.as_ref().expect("checked above");
                (FolderIndex::new(map), map.saved_notes())
            }) {
            Ok(task) => self.indexing = Some(Indexing { report, task }),
            Err(e) => w.set_notice(diagnostic(e).into()),
        }
        self.toolbar(w);
    }

    /// `scanned` is for a map that a scan has just made, which is saved.
    fn install(&mut self, w: &MainWindow, indexed: IndexedMap, saved: bool, scanned: bool) {
        let IndexedMap {
            map,
            index,
            notes,
            files,
            guarded,
        } = indexed;
        if !saved && let Some(letter) = drive_letter(&map.root) {
            self.scans.borrow_mut().insert(letter, Rc::new(files));
        }
        self.marks.begin(guarded.filter(|_| !saved));
        let report = Arc::new(Report::new(&[], Some(map)));
        self.install_report(w, report, index, notes, saved);
        if scanned && self.live() {
            self.write(w, true);
        }
    }

    fn install_report(
        &mut self,
        w: &MainWindow,
        report: Arc<Report>,
        index: FolderIndex,
        notes: Vec<MapNote>,
        saved: bool,
    ) {
        self.notes = Rc::new(notes);
        self.current = index.root;
        self.index = Arc::new(index);
        self.kind = None;
        self.tally = None;
        self.picking = None;
        self.searching = false;
        self.owners = None;
        self.report = Some(report);
        self.saved = saved;
        self.generation = self.generation.wrapping_add(1);
        if saved {
            self.marks.begin(None);
        }
        self.close_review(w);
        self.count_marks(w);
        let ui = w.global::<MapData>();
        close_text(w);
        ui.set_show_coverage(false);
        ui.set_note_filter(0);
        ui.set_note_index(0);
        ui.set_selected_file(0);
        ui.set_revision(ui.get_revision().wrapping_add(1));
        self.refresh(w);
    }

    // Keep both directory enumeration and AXON serialization off the UI thread.
    // Start the automatic write only after the UI accepts an uncancelled result.
    fn write(&mut self, w: &MainWindow, automatic: bool) {
        if !self.live() || self.writer.is_some() || self.scan.is_some() {
            return;
        }
        let Some(report) = self.report.clone() else {
            return;
        };
        match thread::Builder::new()
            .name("map-report".into())
            .spawn(move || {
                if automatic {
                    storage::save_snapshot(&report)
                } else {
                    storage::export_report(&report)
                }
            }) {
            Ok(task) => self.writer = Some(task),
            Err(e) => save_error(w, e),
        }
        self.toolbar(w);
    }

    fn start(&mut self, w: &MainWindow, index: usize) {
        if w.get_page() != super::MAP
            || w.global::<ReportsData>().get_standalone()
            || self.scan.is_some()
            || self.writer.is_some()
        {
            return;
        }
        // A new scan replaces a saved map that is still being opened.
        self.indexing = None;
        let Some(root) = self.drives.get(index).cloned() else {
            return;
        };
        self.biggest(w);
        w.global::<MapData>().set_show_coverage(false);
        w.set_notice(SharedString::default());
        let stop = Arc::new(AtomicBool::new(false));
        let watch = Arc::new(spacemap::Watch::default());
        let (flag, seen) = (stop.clone(), watch.clone());
        let drive = root.clone();
        let demo = self.demo;
        match thread::Builder::new()
            .name("drive-map".into())
            .spawn(move || {
                let (map, notes) = if demo {
                    (
                        crate::Core::demo::atlas(&drive)
                            .ok_or_else(|| io::Error::other("Demo drive unavailable"))?,
                        Vec::new(),
                    )
                } else {
                    // If the settings can't be read, Settings says so, and
                    // the whole drive is mapped.
                    let without = storage::report_scope().unwrap_or_default().left_out();
                    spacemap::scan_watched(&drive, &flag, &seen, &without)?
                };
                if flag.load(Ordering::Relaxed) {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                Ok(IndexedMap::live(map, notes, demo))
            }) {
            Ok(task) => {
                self.scan = Some(Scan {
                    root,
                    stop,
                    watch,
                    task,
                });
                self.progress(w);
            }
            Err(e) => w.set_notice(diagnostic(e).into()),
        }
        self.toolbar(w);
    }

    /// Another page asks for a scan of this drive.
    pub(super) fn scan_drive(&mut self, w: &MainWindow, letter: char) {
        let drive = |path: &PathBuf| drive_letter(&path.to_string_lossy()) == Some(letter);
        if let Some(index) = self.drives.iter().position(drive) {
            self.start(w, index);
        }
    }

    /// The bar fills up while a drive is being scanned.
    fn progress(&self, w: &MainWindow) {
        if let Some(scan) = &self.scan {
            let share = scan.watch.share().unwrap_or(-1.);
            w.global::<MapData>().set_share(share);
        }
    }

    pub(super) fn tick(
        &mut self,
        w: &MainWindow,
        history: &super::Shared<crate::Core::history::History>,
    ) {
        if self.listing.as_ref().is_some_and(|l| l.task.is_finished())
            && let Some(listing) = self.listing.take()
        {
            // Move the finished handle out without blocking navigation on unfinished work.
            let result = listing
                .task
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("File listing stopped")));
            self.display_direct(w, result);
        }
        self.show_picked(w);
        if self.indexing.as_ref().is_some_and(|i| i.task.is_finished())
            && let Some(Indexing { report, task }) = self.indexing.take()
        {
            match task.join() {
                Ok((index, notes)) => self.install_report(w, report, index, notes, true),
                Err(_) => worker_error(w),
            }
            self.toolbar(w);
        }
        if self.writer.as_ref().is_some_and(|task| task.is_finished())
            && let Some(writer) = self.writer.take()
        {
            match writer.join() {
                Ok(Ok(saved)) => report_written(w, saved),
                Ok(Err(e)) => save_error(w, e),
                Err(_) => worker_error(w),
            }
            self.toolbar(w);
        }
        self.progress(w);
        if !self.scan.as_ref().is_some_and(|s| s.task.is_finished()) {
            return;
        }
        let Some(Scan { stop, task, .. }) = self.scan.take() else {
            return;
        };
        let result = task.join();
        if stop.load(Ordering::Relaxed) {
            w.set_notice(t("Scan cancelled.").into());
        } else {
            match result {
                Ok(Ok(map)) => {
                    // Only a successful live inventory is historical evidence. Opening an
                    // external report must never inject data into the user's history.
                    if !self.demo {
                        history.borrow_mut().record_map(&map.map);
                    }
                    return self.install(w, map, false, true);
                }
                Ok(Err(e)) => w.set_notice(diagnostic(e).into()),
                Err(_) => worker_error(w),
            }
        }
        self.toolbar(w);
    }

    pub(super) fn refresh(&mut self, w: &MainWindow) {
        if !self.demo && !w.global::<ReportsData>().get_standalone() {
            self.drives = platform::drives();
        }
        let ui = w.global::<MapData>();
        self.toolbar(w);
        let Some(map) = self.map() else {
            return;
        };
        ui.set_source_root(map.root.as_str().into());
        ui.set_warning(map_warning(map).into());
        ui.set_gaps(map.skipped > 0);
        let mut counts = coverage_rows(map);
        for metric in &mut counts {
            // Only make rows with a retained path list look interactive.
            if metric.category >= 7
                && !self
                    .notes
                    .iter()
                    .any(|n| matches_filter(n, metric.category))
            {
                metric.category = -1;
            }
        }
        ui.set_coverage_rows(ModelRc::new(VecModel::from(counts)));
        self.filter_notes(w, ui.get_note_filter());
        if self.searching {
            self.name_search(w);
            self.search(w);
        } else {
            self.biggest(w);
        }
        self.show(w);
    }

    /// Show the current folder in the chosen way.
    fn show(&mut self, w: &MainWindow) {
        w.global::<MapData>().set_view(self.view as i32);
        if self.view != View::Blocks {
            self.close_blocks(w);
            self.close_boxes(w);
        }
        match self.view {
            View::Folders => self.show_folder(w),
            View::Types => self.show_types(w),
            View::Blocks => {
                self.legend = if self.look.categories {
                    Legend::Purposes
                } else {
                    Legend::Kinds
                };
                self.show_blocks(w);
            }
        }
        // The same files, in the colours of what is now beside them.
        if let Some(list) = self.direct.clone().or_else(|| self.all_files()) {
            self.list_files(w, list);
        }
    }

    /// Every file on the map, largest first.
    fn all_files(&self) -> Option<FileList> {
        let report = self.report.clone()?;
        Some(FileList::new(report, self.index.max_file))
    }

    fn list_files(&self, w: &MainWindow, mut list: FileList) {
        list.legend = self.legend.clone();
        list.marks = self.marks.clone();
        w.global::<MapData>().set_files(ModelRc::new(list));
    }

    fn set_view(&mut self, w: &MainWindow, view: i32) {
        let view = match view {
            0 => View::Folders,
            1 => View::Types,
            2 => View::Blocks,
            _ => return,
        };
        if self.scan.is_some() || self.report.is_none() || self.view == view {
            return;
        }
        self.view = view;
        self.kind = None;
        self.keep_or_reset(w);
        self.show(w);
    }

    /// What a search found stays while the map is explored. Any other list
    /// belongs to the folder it was opened in.
    fn keep_or_reset(&mut self, w: &MainWindow) {
        if !self.searching {
            self.biggest(w);
        }
    }

    fn filter_notes(&self, w: &MainWindow, filter: i32) {
        let Some(map) = self.map() else { return };
        let ui = w.global::<MapData>();
        let list = NoteList::new(self.notes.clone(), filter);
        let shown = list.row_count();
        let c = &map.coverage;
        let total = match filter {
            1 => map.skipped,
            2 => c.denied,
            3 => c.busy,
            4 => c.changed,
            5 => c.cloud,
            6 => c.other,
            7 => c.links,
            8 => c.metadata,
            9 => c.compacted,
            10 => c.excluded.len() as u64,
            _ => map.skipped,
        };
        let caption = match filter {
            1 if classified(map) == 0 && map.skipped > 0 => "Entries without details",
            1 => "Unreadable entries",
            2 => "Access denied",
            3 => "In use",
            4 => "Changed during scan",
            5 => "Cloud folders",
            6 => "Other read errors",
            7 => "Links recorded",
            8 => "File sizes from metadata",
            9 => "Folders grouped into totals",
            10 => "Excluded folders",
            _ => "Paths and reasons",
        };
        let count = if filter == 0 && !self.saved {
            note_count(map, shown)
        } else {
            count_text(total, shown)
        };
        ui.set_empty_details(
            t(if map.skipped > 0 && self.saved {
                "No paths were recorded for these entries. Rescan the drive to see current details."
            } else if self.saved
                && map.skipped == 0
                && c.links
                    .saturating_add(c.metadata)
                    .saturating_add(c.compacted)
                    > 0
            {
                "This report contains counts only. Run a new map to inspect individual paths."
            } else if total > 0 {
                "No paths were recorded for these entries. Rescan the drive to see current details."
            } else {
                "No read errors were reported."
            })
            .into(),
        );
        ui.set_note_index(0);
        ui.set_scan_notes(ModelRc::new(list));
        ui.set_note_count(count.into());
        ui.set_note_heading(t(caption).into());
        ui.set_note_filter(filter);
    }

    fn toolbar(&self, w: &MainWindow) {
        let ui = w.global::<MapData>();
        let active = self.active();
        ui.set_drives(ModelRc::new(VecModel::from(
            self.drives
                .iter()
                .enumerate()
                .map(|(i, d)| MapDrive {
                    title: drive_name(&d.to_string_lossy(), self.demo).into(),
                    chosen: active == Some(i),
                })
                .collect::<Vec<_>>(),
        )));
        ui.set_ready(self.report.is_some());
        ui.set_saved(self.saved);
        ui.set_live(self.live());
        ui.set_writing(self.writer.is_some());
        let standalone = w.global::<ReportsData>().get_standalone();
        ui.set_standalone(standalone);
        ui.set_can_scan(
            !standalone && self.target().is_some() && self.scan.is_none() && self.writer.is_none(),
        );
        ui.set_rescan(!self.saved && self.report.is_some() && active.is_some());
        ui.set_busy(self.scan.is_some() || self.indexing.is_some());
        ui.set_opening(self.scan.is_none() && self.indexing.is_some());
        ui.set_stopping(
            self.scan
                .as_ref()
                .is_some_and(|s| s.stop.load(Ordering::Relaxed)),
        );
        ui.set_scanning_drive(
            match (&self.scan, &self.indexing) {
                (Some(scan), _) => scan.root.to_string_lossy().into_owned(),
                (None, Some(opening)) => opening
                    .report
                    .space_map
                    .as_ref()
                    .map(|map| spacemap::safe_display(&map.root))
                    .unwrap_or_default(),
                (None, None) => String::new(),
            }
            .into(),
        );
    }

    /// The current folder's path, or the name of the drive.
    fn place(&self) -> String {
        let Some(map) = self.map() else {
            return String::new();
        };
        let folder = self.index.path(map, self.current);
        if self.current == self.index.root && !self.saved {
            drive_name(folder, self.demo)
        } else {
            folder.to_owned()
        }
    }

    /// The size and the number of files of the current folder.
    fn totals_here(&self, map: &SpaceMap) -> (u64, u64) {
        map.folders
            .get(self.current)
            .map_or((map.bytes, map.files), |row| (row.bytes, row.files))
    }

    fn tally_here(&mut self, map: &SpaceMap) -> Rc<types::Tally> {
        if let Some((folder, tally)) = &self.tally
            && *folder == self.current
        {
            return tally.clone();
        }
        let tally = Rc::new(types::tally(map, &self.index, self.current));
        self.tally = Some((self.current, tally.clone()));
        tally
    }

    fn show_types(&mut self, w: &MainWindow) {
        let Some(report) = self.report.clone() else {
            return;
        };
        let Some(map) = report.space_map.as_ref() else {
            return;
        };
        let tally = self.tally_here(map);
        let (bytes, files) = self.totals_here(map);
        let list = match self.kind {
            Some(kind) => TypeList::extensions(&self.index.types, &tally, kind),
            None => TypeList::kinds(&self.index.types, &tally, bytes),
        };
        self.legend = match self.kind {
            Some(kind) => Legend::Extensions(kind, list.names(&self.index.types)),
            None => Legend::Kinds,
        };
        let ui = w.global::<MapData>();
        let at_root = self.current == self.index.root && self.kind.is_none();
        ui.set_at_root(at_root);
        ui.set_location(
            match self.kind {
                Some(kind) => format!("{}   ·   {}", t(kind.label()), self.place()),
                None => self.place(),
            }
            .into(),
        );
        ui.set_has_usage(at_root && map.used_bytes.is_some());
        ui.set_folder_size(format_bytes(chart::Shares::scale(&list)).into());
        ui.set_details(
            file_count(match self.kind {
                Some(kind) => self
                    .index
                    .types
                    .types()
                    .iter()
                    .zip(tally.iter())
                    .filter(|((other, _), _)| *other == kind)
                    .map(|(_, &(_, files))| files)
                    .sum(),
                None => files,
            })
            .into(),
        );
        ui.set_total(Default::default());
        let slices = chart::slices(&list);
        ui.set_slices(ModelRc::new(VecModel::from(slices)));
        ui.set_folders(ModelRc::new(list));
    }

    /// Open a kind of file, or list the files with one extension.
    fn open_type(&mut self, w: &MainWindow, entry: i32) {
        let Ok(place) = usize::try_from(entry) else {
            return;
        };
        let ui = w.global::<MapData>();
        let (heading, pick) = if self.kind.is_some() {
            let Some((_, name)) = self.index.types.types().get(place) else {
                return;
            };
            (types::extension_label(name), Pick::Type(place))
        } else {
            let Some(&kind) = Kind::ALL.get(place) else {
                return;
            };
            self.kind = Some(kind);
            self.show(w);
            (t(kind.label()), Pick::Kind(kind))
        };
        let entry = if matches!(pick, Pick::Type(_)) {
            entry
        } else {
            -1
        };
        ui.set_type_chosen(entry);
        let filter = Filter {
            pick,
            ..Default::default()
        };
        self.pick(w, Wanted::Type(heading, entry), self.current, filter);
    }

    pub(super) fn open_search(&mut self, w: &MainWindow, open: bool) {
        if self.scan.is_some() || self.report.is_none() || self.searching == open {
            return;
        }
        if !open {
            return self.biggest(w);
        }
        self.reset_files(w, true);
        self.searching = true;
        let ui = w.global::<MapData>();
        ui.set_search_text(Default::default());
        ui.set_search_owner(Default::default());
        ui.set_search_type(0);
        ui.set_search_least(0);
        ui.set_search_most(0);
        ui.set_owned(!self.saved);
        self.name_search(w);
        ui.set_searching(true);
        self.search(w);
    }

    /// The choices of a search, in the language shown.
    fn name_search(&mut self, w: &MainWindow) {
        let ui = w.global::<MapData>();
        let chosen = usize::try_from(ui.get_search_type() - 2)
            .ok()
            .and_then(|index| self.kinds.get(index).copied());
        self.kinds = Kind::ALL.to_vec();
        self.kinds.sort_by(|&a, &b| {
            // What is left over comes last.
            (a == Kind::Other)
                .cmp(&(b == Kind::Other))
                .then_with(|| compare(&t(a.label()), &t(b.label())))
        });
        let names: Vec<SharedString> = ["Type", "Folders"]
            .into_iter()
            .chain(self.kinds.iter().map(|kind| kind.label()))
            .map(|name| t(name).into())
            .collect();
        ui.set_search_types(ModelRc::new(VecModel::from(names)));
        if let Some(place) = chosen.and_then(|kind| self.kinds.iter().position(|&k| k == kind)) {
            ui.set_search_type(place as i32 + 2);
        }
        let sizes = |any: &str, sign: &str| {
            let sizes = SIZES.iter().map(|&size| match size {
                0 => t(any).into(),
                _ => format!("{sign} {}", format_bytes(size).replace(".0", "")).into(),
            });
            ModelRc::new(VecModel::from(sizes.collect::<Vec<SharedString>>()))
        };
        ui.set_search_leasts(sizes("Smallest size", "≥"));
        ui.set_search_mosts(sizes("Largest size", "≤"));
    }

    /// Look through the whole map, whichever folder is open.
    fn search(&mut self, w: &MainWindow) {
        if !self.searching {
            return;
        }
        let ui = w.global::<MapData>();
        let choice = |number: i32| usize::try_from(number).unwrap_or(0);
        let pick = match choice(ui.get_search_type()) {
            0 => Pick::Any,
            1 => Pick::Folders,
            kind => self
                .kinds
                .get(kind - 2)
                .map_or(Pick::Any, |&kind| Pick::Kind(kind)),
        };
        let size = |number: i32| SIZES.get(choice(number)).copied().unwrap_or(0);
        let filter = Filter {
            text: ui.get_search_text().into(),
            regex: ui.get_search_regex(),
            least: size(ui.get_search_least()),
            most: Some(size(ui.get_search_most()))
                .filter(|&most| most > 0)
                .unwrap_or(u64::MAX),
            // A saved map can be another computer's.
            owner: if self.saved {
                String::new()
            } else {
                ui.get_search_owner().into()
            },
            pick,
        };
        if !filter.valid() {
            // The list stays as it is until the expression is complete.
            self.picking = None;
            ui.set_file_status(t("This isn’t a valid regular expression.").into());
            return;
        }
        if !filter.owner.trim().is_empty() && self.owners.is_none() {
            self.owners = self.map().map(|map| Arc::new(Owners::new(map, self.demo)));
        }
        self.pick(w, Wanted::Search, self.index.root, filter);
    }

    /// A folder that was found opens in the map. The search stays.
    fn choose_file(&mut self, w: &MainWindow, row: i32) {
        w.global::<MapData>().set_selected_file(row);
        let folder = self
            .direct
            .as_ref()
            .and_then(|list| list.folder(usize::try_from(row).ok()?));
        if let Some(folder) = folder.filter(|_| self.scan.is_none()) {
            self.current = folder;
            self.kind = None;
            self.show(w);
        }
        self.mark(w);
    }

    /// Pick files off the UI thread. The list stays as it is until then.
    fn pick(&mut self, w: &MainWindow, wanted: Wanted, folder: usize, filter: Filter) {
        let Some(report) = self.report.clone() else {
            return;
        };
        let (index, owners) = (self.index.clone(), self.owners.clone());
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        self.picking = None;
        let started = thread::Builder::new()
            .name("map-search".into())
            .spawn(move || {
                let map = report.space_map.as_ref()?;
                find::find(map, &index, owners.as_deref(), folder, &filter, &flag)
            });
        match started {
            Ok(task) => {
                self.picking = Some(Picking {
                    wanted,
                    started: Instant::now(),
                    stop,
                    task: Some(task),
                })
            }
            Err(e) => w.set_notice(diagnostic(e).into()),
        }
    }

    fn show_picked(&mut self, w: &MainWindow) {
        let Some(picking) = &self.picking else { return };
        if !picking.task.as_ref().is_some_and(|task| task.is_finished()) {
            // Looking up the owners of many files takes a while.
            if picking.started.elapsed() > Duration::from_millis(400) {
                w.global::<MapData>()
                    .set_file_details(t("Looking for files…").into());
            }
            return;
        }
        let (Some(mut picking), Some(report)) = (self.picking.take(), self.report.clone()) else {
            return;
        };
        let found = match picking.task.take().map(JoinHandle::join) {
            Some(Ok(Some(found))) => found,
            Some(Err(_)) => return worker_error(w),
            _ => return,
        };
        let Some(map) = report.space_map.as_ref() else {
            return;
        };
        let ui = w.global::<MapData>();
        match &picking.wanted {
            Wanted::Type(heading, entry) => {
                self.reset_files(w, true);
                ui.set_type_chosen(*entry);
                ui.set_file_heading(heading.as_str().into());
            }
            Wanted::Purpose(purpose) => {
                self.reset_files(w, true);
                self.chosen = Some(*purpose);
                ui.set_file_heading(t(purpose.label()).into());
            }
            Wanted::Search => self.clear_files(w, true),
        }
        let (mut folders, mut files, mut bytes) = (0u128, 0u64, 0u64);
        for hit in &found {
            match hit {
                Hit::Folder(_) => folders += 1,
                Hit::File(row) => {
                    files += 1;
                    bytes = bytes.saturating_add(map.largest[*row as usize].bytes);
                }
            }
        }
        let mut details = Vec::new();
        if folders > 0 {
            details.push(count(folders, "1 folder", "{} folders"));
        }
        if files > 0 || folders == 0 {
            details.push(file_count(files));
        }
        // A file can be inside a folder on the list, so their sizes don't add up.
        if folders == 0 {
            details.push(format_bytes(bytes));
        }
        ui.set_file_details(details.join("   ·   ").into());
        if map.partial_index() {
            ui.set_file_status(map.report_summary().into());
        } else if found.is_empty() {
            ui.set_file_status(t("No matching entries").into());
        }
        let list = FileList::found(report, found);
        self.direct = Some(list.clone());
        self.list_files(w, list);
        self.mark(w);
    }

    /// What the page says about the current folder, however it is shown.
    fn show_totals(&self, w: &MainWindow, map: &SpaceMap, view: &FolderList) {
        let ui = w.global::<MapData>();
        let at_root = self.current == self.index.root;
        ui.set_at_root(at_root);
        ui.set_location(self.place().into());
        ui.set_has_usage(at_root && map.used_bytes.is_some());
        ui.set_used_size(format_bytes(map.used_bytes.unwrap_or(0)).into());
        ui.set_mapped_size(format_bytes(view.total).into());
        ui.set_difference(
            format_bytes(view.total.abs_diff(map.used_bytes.unwrap_or(view.total))).into(),
        );
        ui.set_excess(view.total > map.used_bytes.unwrap_or(view.total));
        let denom = view.total.max(map.used_bytes.unwrap_or(0)).max(1) as f64;
        ui.set_used_share((map.used_bytes.unwrap_or(0) as f64 / denom) as f32);
        ui.set_mapped_share((view.total as f64 / denom) as f32);
        ui.set_folder_size(format_bytes(view.total.max(view.scale)).into());
        ui.set_details(file_count(view.files).into());
        ui.set_total(Default::default());
    }

    fn show_folder(&mut self, w: &MainWindow) {
        let Some(report) = self.report.as_ref() else {
            return;
        };
        let Some(map) = self.map() else { return };
        let ui = w.global::<MapData>();
        let mut view = FolderList::new(report.clone(), &self.index, self.current);
        view.marks = self.marks.clone();
        self.show_totals(w, map, &view);
        let slices = chart::slices(&view);
        ui.set_slices(ModelRc::new(VecModel::from(slices)));
        let view = Rc::new(view);
        ui.set_folders(view.clone().into());
        self.legend = Legend::Folders(view);
    }

    fn browse(&mut self, w: &MainWindow, item: i32) {
        if item == -4 || item == -5 {
            if self.current != self.index.root || self.scan.is_some() {
                return;
            }
            let Some(report) = self.report.clone() else {
                return;
            };
            let Some(map) = report.space_map.as_ref() else {
                return;
            };
            let ui = w.global::<MapData>();
            if item == -5 && map.used_bytes.is_some() {
                self.reset_files(w, true);
                ui.set_usage(true);
            } else if item == -4 {
                let view = FolderList::new(report.clone(), &self.index, self.current);
                if !view.split_system {
                    return;
                }
                let mut files = map.system_files.clone();
                files.sort_by_key(|f| std::cmp::Reverse(f.bytes));
                self.reset_files(w, true);
                ui.set_system(true);
                self.display_direct(w, Ok((files, 0)));
                ui.set_file_details(
                    format!(
                        "{}   ·   {}",
                        file_count(map.system_files.len() as u64),
                        format_bytes(view.system_bytes)
                    )
                    .into(),
                );
                ui.set_file_status(
                    t("Windows manages these files. Their sizes are already included in the map.")
                        .into(),
                );
            }
            return;
        }
        if self.view == View::Types {
            if item >= 0 {
                return self.open_type(w, item);
            }
            if self.kind.take().is_some() {
                self.keep_or_reset(w);
                return self.show(w);
            }
        }
        let Some(target) = self.index.navigate(self.current, item) else {
            return;
        };
        self.current = target;
        self.keep_or_reset(w);
        self.show(w);
    }

    /// Empty the list for something else than a search.
    fn reset_files(&mut self, w: &MainWindow, direct: bool) {
        self.searching = false;
        w.global::<MapData>().set_searching(false);
        self.clear_files(w, direct);
    }

    fn clear_files(&mut self, w: &MainWindow, direct: bool) {
        if let Some(task) = self.listing.take() {
            task.stop.store(true, Ordering::Relaxed);
        }
        self.picking = None;
        self.chosen = None;
        self.direct = direct.then(|| FileList::direct(Arc::default()));
        let ui = w.global::<MapData>();
        ui.set_direct(direct);
        ui.set_system(false);
        ui.set_usage(false);
        ui.set_file_heading(Default::default());
        ui.set_type_chosen(-1);
        ui.set_selected_file(0);
        ui.set_files(Default::default());
        ui.set_file_status(Default::default());
        ui.set_file_details(Default::default());
        ui.set_file_revision(ui.get_file_revision().wrapping_add(1));
    }

    fn biggest(&mut self, w: &MainWindow) {
        self.reset_files(w, false);
        if let Some(list) = self.all_files() {
            let ui = w.global::<MapData>();
            self.list_files(w, list);
            if self.saved
                && let Some(map) = self.map().filter(|m| m.partial_index())
            {
                ui.set_file_status(map.report_summary().into());
            }
        }
        self.mark(w);
    }

    fn open_direct(&mut self, w: &MainWindow) {
        if self.scan.is_some() || self.listing.is_some() {
            return;
        }
        let Some(report) = self.report.clone() else {
            return;
        };
        let Some(map) = report.space_map.as_ref() else {
            return;
        };
        let folder = self.index.path(map, self.current);
        let view = FolderList::new(report.clone(), &self.index, self.current);
        if view.direct_files == 0 && view.direct_bytes == 0 {
            return;
        }
        self.reset_files(w, true);
        let ui = w.global::<MapData>();
        ui.set_file_details(
            format!(
                "{}   ·   {}",
                file_count(view.direct_files),
                format_bytes(view.direct_bytes)
            )
            .into(),
        );
        if !self.live() || w.global::<ReportsData>().get_standalone() {
            // A document can only display its own recorded paths. Older
            // reports may list a subset. Keep indices, never duplicate names.
            let files = recorded_files(map, &self.index, self.current, view.split_system);
            let count = files.len();
            let list = FileList::recorded(report.clone(), files);
            self.direct = Some(list.clone());
            self.list_files(w, list);
            if map.truncated || count as u64 != view.direct_files || count == 0 {
                let count = number(count as u128);
                ui.set_file_status(format!("{} {count}", t("File names recorded")).into());
            }
            self.mark(w);
            return;
        }
        let path = PathBuf::from(folder);
        let exclude_system = view.split_system;
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        ui.set_file_status(t("Loading…").into());
        match thread::Builder::new()
            .name("map-folder-files".into())
            .spawn(move || {
                let (mut files, skipped) = spacemap::direct_files(&path, &flag)?;
                if exclude_system {
                    files.retain(|f| !spacemap::system_file(&path.to_string_lossy(), &f.path));
                }
                Ok((files, skipped))
            }) {
            Ok(task) => self.listing = Some(Listing { stop, task }),
            Err(e) => self.display_direct(w, Err(e)),
        }
    }

    fn display_direct(&mut self, w: &MainWindow, result: io::Result<(Vec<BigFile>, u64)>) {
        let ui = w.global::<MapData>();
        let Ok((files, skipped)) = result else {
            // The drive's own table also has the files of folders that Windows
            // doesn't open for anyone, so the map can know what is in them.
            if let Some(report) = self.report.clone()
                && let Some(map) = report.space_map.as_ref()
                && let split = self.current == self.index.root
                && !map.system_files.is_empty()
                && let files = recorded_files(map, &self.index, self.current, split)
                && !files.is_empty()
            {
                ui.set_file_status(Default::default());
                let list = FileList::recorded(report.clone(), files);
                self.direct = Some(list.clone());
                self.list_files(w, list);
                return self.mark(w);
            }
            ui.set_file_status(t("Could not read this folder. Select it again to retry.").into());
            return;
        };
        if self.live() {
            let bytes = files.iter().fold(0u64, |n, f| n.saturating_add(f.bytes));
            ui.set_file_details(
                format!(
                    "{}   ·   {}",
                    file_count(files.len() as u64),
                    format_bytes(bytes)
                )
                .into(),
            );
        }
        ui.set_file_status(if skipped > 0 {
            let skipped = number(skipped.into());
            format!("{}  {skipped}", t("Entries outside this list")).into()
        } else if files.is_empty() {
            t("No files in this folder.").into()
        } else {
            Default::default()
        });
        let list = FileList::direct(Arc::new(files));
        self.direct = Some(list.clone());
        self.list_files(w, list);
        self.mark(w);
    }

    fn path_action(&self, w: &MainWindow, file: bool, item: i32, open: bool) {
        let Some(map) = self.map() else { return };
        // A folder in the list opens itself. A file opens where it is.
        let mut inside = !file;
        let path: &str = if file {
            let row = item as usize;
            let Some((path, _)) = self.direct.as_ref().map_or_else(
                || map.largest.get(row).map(|f| (f.path.as_str(), f.bytes)),
                |list| list.entry(row),
            ) else {
                return;
            };
            inside = self
                .direct
                .as_ref()
                .is_some_and(|list| list.folder(row).is_some());
            path
        } else if item < 0 {
            self.index.path(map, self.current)
        } else {
            let Some(f) = map.folders.get(item as usize) else {
                return;
            };
            &f.path
        };
        if !open {
            w.invoke_copy_text(path.into());
        } else if self.live() {
            let dir = if inside { Some(path) } else { parent_of(path) };
            if let Some(dir) = dir
                && let Err(e) = platform::open_folder(Path::new(dir))
            {
                w.set_notice(diagnostic(e).into());
            }
        }
    }
}

/// The demo's system drive, with every file named.
fn example() -> SpaceMap {
    crate::Core::demo::atlas(Path::new("C:")).expect("the demo has a drive C")
}

fn worker_error(w: &MainWindow) {
    w.set_notice(t("The worker stopped unexpectedly. Scan again.").into());
}

pub(super) fn report_written(w: &MainWindow, saved: storage::ReportWrite) {
    super::report_saved(w, &saved.path);
    let message = match saved.detail {
        storage::ReportDetail::Full => return,
        storage::ReportDetail::AutomaticSummary => t(
            "Automatic reports include folder totals and up to 1,000 largest files. Choose Save report for the full list.",
        ),
        storage::ReportDetail::SizeLimited => {
            t("The full list exceeds 512 MiB. Saved folder totals and up to 1,000 largest files.")
        }
    };
    w.set_saved_report_detail(message.into());
}

fn save_error(w: &MainWindow, e: io::Error) {
    w.set_notice(format!("{} {}", t("Could not save scan report."), diagnostic(e)).into());
}

// Numeric filters index only the in-memory list. Paths from saved maps are
// display text, never shell commands, file actions or rescan targets.
fn matches_filter(note: &MapNote, filter: i32) -> bool {
    match filter {
        0 => true,
        1 => note.category > 0,
        2..=6 => note.category == filter,
        7 => note.category == 0 && note.kind == "Link",
        8 => note.category == 0 && note.kind == "File",
        9 => note.category == 0 && note.kind == "Folder" && note.reason != EXCLUDED,
        10 => note.category == 0 && note.reason == EXCLUDED,
        _ => false,
    }
}

struct NoteList {
    notes: Rc<Vec<MapNote>>,
    indices: Vec<usize>,
}
impl NoteList {
    fn new(notes: Rc<Vec<MapNote>>, filter: i32) -> Self {
        let indices = notes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| matches_filter(n, filter).then_some(i))
            .collect();
        Self { notes, indices }
    }
}
impl Model for NoteList {
    type Data = MapDetail;
    fn row_count(&self) -> usize {
        self.indices.len()
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
    fn row_data(&self, row: usize) -> Option<MapDetail> {
        let note = self.notes.get(*self.indices.get(row)?)?;
        let advice = match note.category {
            2 => "Windows protects this location. Leave its permissions unchanged.",
            3 => "Close the app using this location, then rescan the drive.",
            4 => "This location changed or moved. Rescan to check its current state.",
            5 => "Make the folder available offline in your sync app, then rescan.",
            6 if note.kind == "Device" => "This device has no file size to measure.",
            6 => "Rescan the drive. If this persists, check the location in File Explorer.",
            _ if note.kind == "Link" => {
                "This link points elsewhere. Its target was not counted again."
            }
            _ if note.reason == EXCLUDED => "Its contents aren’t included in the map.",
            _ if note.kind == "Folder" => "Its contents are included in the parent folder.",
            _ => "The listed size is included in the map.",
        };
        let mut kind = t(note.kind);
        if let Some(code) = note.os_error {
            kind.push_str(&format!("   ·   {} {code}", t("Windows error")));
        }
        Some(MapDetail {
            title: t(note.reason).into(),
            value: note.path.as_str().into(),
            category: note.category,
            kind: kind.into(),
            advice: t(advice).into(),
        })
    }
}

fn classified(map: &SpaceMap) -> u64 {
    let c = &map.coverage;
    [c.denied, c.busy, c.changed, c.cloud, c.other]
        .into_iter()
        .fold(0, u64::saturating_add)
}

fn note_count(map: &SpaceMap, shown: usize) -> String {
    let c = &map.coverage;
    let excluded = c.excluded.len() as u64;
    let total = [map.skipped, c.links, c.metadata, c.compacted, excluded]
        .into_iter()
        .fold(0, u64::saturating_add);
    count_text(total, shown)
}
fn count_text(total: u64, shown: usize) -> String {
    let paths = number(shown as u128);
    if total > shown as u64 {
        format!("{}  {paths} / {}", t("Paths shown"), number(total.into()))
    } else {
        format!("{}  {paths}", t("Paths shown"))
    }
}

fn coverage_rows(map: &SpaceMap) -> Vec<MapDetail> {
    let c = &map.coverage;
    let mut rows = Vec::new();
    let mut push = |key, n: u64| {
        rows.push(MapDetail {
            title: t(key).into(),
            value: number(n.into()).into(),
            category: if n == 0 {
                -1
            } else {
                match key {
                    "Unreadable entries" | "Entries without details" => 1,
                    "Access denied" => 2,
                    "In use" => 3,
                    "Changed during scan" => 4,
                    "Cloud folders" => 5,
                    "Other read errors" => 6,
                    "Links recorded" => 7,
                    "File sizes from metadata" => 8,
                    "Folders grouped into totals" => 9,
                    "Excluded folders" => 10,
                    _ => -1,
                }
            },
            ..Default::default()
        })
    };
    push("Files measured", map.files);
    push("Links recorded", c.links);
    push("File sizes from metadata", c.metadata);
    if c.compacted > 0 {
        push("Folders grouped into totals", c.compacted);
    }
    if !c.excluded.is_empty() {
        push("Excluded folders", c.excluded.len() as u64);
    }
    // Old documents only reported one number, which could include links,
    // placeholders and even rows omitted for space. Do not call those errors.
    let known = classified(map).min(map.skipped);
    if map.skipped == 0 || known != 0 {
        push("Unreadable entries", known);
    }
    for (key, value) in [
        ("Access denied", c.denied),
        ("In use", c.busy),
        ("Changed during scan", c.changed),
        ("Cloud folders", c.cloud),
        ("Other read errors", c.other),
        ("Entries without details", map.skipped.saturating_sub(known)),
    ] {
        if value > 0 {
            push(key, value);
        }
    }
    rows
}

fn map_warning(map: &SpaceMap) -> String {
    let mut parts = Vec::new();
    let known = classified(map).min(map.skipped);
    if known != 0 {
        parts.push(format!(
            "{}  {}",
            t("Unreadable entries"),
            number(known.into())
        ));
    }
    if map.skipped > known {
        parts.push(format!(
            "{}  {}",
            t("Entries without details"),
            number((map.skipped - known).into())
        ));
    }
    if map.truncated {
        parts.push(t(if map.coverage.compacted != 0 {
            "Details grouped"
        } else {
            "Some folder details were omitted from the original scan."
        }));
    }
    parts.join("   ·   ")
}

// Index a snapshot only once. Borrow paths in the normal Windows spelling
// and retain the original strings for display and file actions.
pub(super) struct IndexedMap {
    map: SpaceMap,
    index: FolderIndex,
    notes: Vec<MapNote>,
    files: Files,
    /// What has to stay, for a map of this PC.
    guarded: Option<Arc<Guarded>>,
}

impl IndexedMap {
    fn new(map: SpaceMap, notes: Vec<MapNote>, guarded: Option<Arc<Guarded>>) -> Self {
        let index = FolderIndex::new(&map);
        let files = Files::new(&map);
        Self {
            map,
            index,
            notes,
            files,
            guarded,
        }
    }

    /// A map that was made just now.
    fn live(map: SpaceMap, notes: Vec<MapNote>, demo: bool) -> Self {
        let guarded = if demo {
            Some(crate::Core::demo::guarded())
        } else {
            // The folders of the signed-in user, also in an administrator
            // window.
            crate::Core::catalog::with_user_access(Guarded::new).ok()
        };
        Self::new(map, notes, guarded.map(Arc::new))
    }
}

#[derive(Default)]
struct FolderIndex {
    root: usize,
    max_file: u64,
    parents: Vec<usize>,
    children: Vec<Vec<usize>>,
    /// Recorded files grouped by the folder that directly contains them,
    /// largest first. Folder `i` has `files[starts[i]..starts[i + 1]]`, as
    /// indices into the map's file list. Built once, so opening a folder never
    /// searches every recorded file.
    files: Vec<usize>,
    starts: Vec<usize>,
    types: FileTypes,
}

// CLI maps may have a trailing separator on the root; older reports can
// also mix forward and backslashes. Match the comparison key without ever
// using a normalised string as a live filesystem path.
fn folder_key(path: &str) -> Cow<'_, str> {
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_uppercase()
        && &bytes[1..3] == b":\\"
        && !path.contains('/')
        && !path.contains(r"\\")
        && !path.contains(r"\.\")
        && !path.ends_with(r"\.")
    {
        return Cow::Borrowed(if bytes.len() == 3 {
            path
        } else {
            path.trim_end_matches('\\')
        });
    }
    let mut key = storage::map_key(path);
    if key.as_bytes().get(1..3) == Some(b":/") {
        key = key.replace('/', "\\");
    }
    Cow::Owned(key)
}

impl FolderIndex {
    fn new(map: &SpaceMap) -> Self {
        let rows = &map.folders;
        let mut lookup = HashMap::with_capacity(rows.len() + 1);
        for (i, row) in rows.iter().enumerate() {
            lookup.entry(folder_key(&row.path)).or_insert(i);
        }
        // Support reports which stored the root totals only in the envelope.
        let root = *lookup.entry(folder_key(&map.root)).or_insert(rows.len());
        let mut parents = vec![root; rows.len()];
        let mut children = vec![Vec::new(); rows.len() + 1];
        for (path, &i) in &lookup {
            if i == root {
                continue;
            }
            let Some(&parent) = parent_of(path).and_then(|p| lookup.get(p)) else {
                continue;
            };
            parents[i] = parent;
            children[parent].push(i);
        }
        // A file belongs to a folder only through the same key, so a report's
        // spelling of either path cannot move it elsewhere.
        let slots = rows.len() + 1;
        let mut starts = vec![0; slots + 1];
        let mut owners = Vec::with_capacity(map.largest.len());
        let owner = |file: &BigFile| {
            parent_of(&file.path)
                .and_then(|dir| lookup.get(folder_key(dir).as_ref()))
                .copied()
                .unwrap_or(usize::MAX)
        };
        let Ok(()) = workers::batches(
            &map.largest,
            BATCH,
            |files| files.iter().map(owner).collect::<Vec<_>>(),
            |found| {
                for owner in found {
                    if owner != usize::MAX {
                        starts[owner + 1] += 1;
                    }
                    owners.push(owner);
                }
                Ok::<_, std::convert::Infallible>(())
            },
        );
        drop(lookup);
        for i in 0..slots {
            starts[i + 1] += starts[i];
        }
        let mut next = starts.clone();
        let mut files = vec![0; starts[slots]];
        for (file, owner) in owners.into_iter().enumerate() {
            if owner != usize::MAX {
                files[next[owner]] = file;
                next[owner] += 1;
            }
        }
        drop(next);
        for i in 0..slots {
            workers::sort(&mut files[starts[i]..starts[i + 1]], |&a, &b| {
                let (first, second) = (&map.largest[a], &map.largest[b]);
                second
                    .bytes
                    .cmp(&first.bytes)
                    .then_with(|| first.path.cmp(&second.path))
                    .then(a.cmp(&b))
            });
        }
        for siblings in &mut children {
            workers::sort(siblings, |&a, &b| {
                rows[b]
                    .bytes
                    .cmp(&rows[a].bytes)
                    .then_with(|| rows[a].path.cmp(&rows[b].path))
                    .then(a.cmp(&b))
            });
        }
        Self {
            root,
            max_file: map.largest.iter().map(|f| f.bytes).max().unwrap_or(0),
            parents,
            children,
            files,
            starts,
            types: FileTypes::new(map),
        }
    }

    /// This folder and all folders inside it.
    fn within(&self, folder: usize) -> Vec<usize> {
        let mut found = vec![folder];
        let mut next = 0;
        while let Some(&folder) = found.get(next) {
            found.extend(self.children.get(folder).into_iter().flatten());
            next += 1;
        }
        found
    }

    /// The recorded files directly in a folder, largest first.
    fn files_in(&self, folder: usize) -> &[usize] {
        match self.starts.get(folder..folder + 2) {
            Some(&[start, end]) => &self.files[start..end],
            _ => &[],
        }
    }

    /// The folder that a file is directly in.
    fn folder_of(&self, file: usize) -> Option<usize> {
        let at = self.files.iter().position(|&other| other == file)?;
        self.starts
            .partition_point(|&start| start <= at)
            .checked_sub(1)
    }

    fn path<'a>(&self, map: &'a SpaceMap, current: usize) -> &'a str {
        map.folders.get(current).map_or(&map.root, |f| &f.path)
    }

    fn navigate(&self, current: usize, item: i32) -> Option<usize> {
        if item < 0 {
            if current == self.root {
                return None;
            }
            return self.parents.get(current).copied();
        }
        // Only a visible immediate child can be entered. A saved file cannot
        // redirect navigation to an unrelated row or a filesystem path.
        let target = item as usize;
        self.children
            .get(current)?
            .contains(&target)
            .then_some(target)
    }
}

// Even a saved report with an unusually large file list stays virtualized.
fn recorded_files(
    map: &SpaceMap,
    index: &FolderIndex,
    folder: usize,
    split_system: bool,
) -> Vec<usize> {
    index
        .files_in(folder)
        .iter()
        .copied()
        .filter(|&i| !(split_system && spacemap::system_file(&map.root, &map.largest[i].path)))
        .collect()
}

fn file_note(path: &str) -> String {
    let key = path.replace('/', "\\").to_ascii_lowercase();
    let Some(tail) = key.strip_prefix(r"\\?\").unwrap_or(&key).get(3..) else {
        return String::new();
    };
    if let Some(root) = parent_of(path)
        && spacemap::system_file(root, path)
    {
        return t(match leaf(path).to_ascii_lowercase().as_str() {
            "pagefile.sys" => "Paging file for virtual memory. Windows manages its size.",
            "hiberfil.sys" => "Windows uses this file for hibernation and Fast Startup.",
            _ => "Windows uses this file to swap memory to disk.",
        });
    }
    if tail.starts_with(r"windows.old\") {
        t("This file is inside a previous Windows installation.")
    } else if tail.starts_with(r"$recycle.bin\") {
        t("This file is in the Recycle Bin. Review it in Cleanup.")
    } else if [".vhd", ".vhdx", ".vdi", ".vmdk"]
        .iter()
        .any(|ext| key.ends_with(ext))
    {
        t("A virtual disk can contain an entire operating system and personal files.")
    } else if key.ends_with(".iso") {
        t("A disk image may contain installation media or a backup.")
    } else {
        String::new()
    }
}

#[derive(Clone)]
enum FileSource {
    Scan(Arc<Report>),
    Recorded(Arc<Report>, Arc<Vec<usize>>),
    Direct(Arc<Vec<BigFile>>),
    Found(Arc<Report>, Arc<Vec<Hit>>),
}
#[derive(Clone)]
struct FileList {
    source: FileSource,
    /// The size that fills a whole bar.
    max: u64,
    legend: Legend,
    marks: Rc<choice::Marks>,
}
impl FileList {
    fn of(source: FileSource, max: u64) -> Self {
        Self {
            source,
            max: max.max(1),
            legend: Legend::default(),
            marks: Rc::default(),
        }
    }
    fn new(report: Arc<Report>, max: u64) -> Self {
        Self::of(FileSource::Scan(report), max)
    }
    fn direct(files: Arc<Vec<BigFile>>) -> Self {
        let max = files.first().map_or(1, |f| f.bytes);
        Self::of(FileSource::Direct(files), max)
    }
    fn recorded(report: Arc<Report>, indices: Vec<usize>) -> Self {
        let max = indices
            .first()
            .and_then(|&i| report.space_map.as_ref()?.largest.get(i))
            .map_or(1, |f| f.bytes);
        Self::of(FileSource::Recorded(report, Arc::new(indices)), max)
    }
    fn found(report: Arc<Report>, hits: Vec<Hit>) -> Self {
        let max = hits
            .first()
            .and_then(|hit| hit.of(report.space_map.as_ref()?))
            .map_or(1, |(_, bytes)| bytes);
        Self::of(FileSource::Found(report, Arc::new(hits)), max)
    }
    /// The path and size in a row.
    fn entry(&self, row: usize) -> Option<(&str, u64)> {
        let file = match &self.source {
            FileSource::Scan(report) => report.space_map.as_ref()?.largest.get(row),
            FileSource::Recorded(report, indices) => {
                report.space_map.as_ref()?.largest.get(*indices.get(row)?)
            }
            FileSource::Direct(files) => files.get(row),
            FileSource::Found(report, hits) => {
                return hits.get(row)?.of(report.space_map.as_ref()?);
            }
        }?;
        Some((&file.path, file.bytes))
    }
    /// The folder in a row, if it isn't a file.
    fn folder(&self, row: usize) -> Option<usize> {
        match &self.source {
            FileSource::Found(_, hits) => match hits.get(row)? {
                Hit::Folder(folder) => Some(*folder as usize),
                Hit::File(_) => None,
            },
            _ => None,
        }
    }
}
impl Model for FileList {
    type Data = MapFile;
    fn row_count(&self) -> usize {
        match &self.source {
            FileSource::Scan(report) => report.space_map.as_ref().map_or(0, |m| m.largest.len()),
            FileSource::Recorded(_, indices) => indices.len(),
            FileSource::Found(_, hits) => hits.len(),
            FileSource::Direct(files) => files.len(),
        }
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.marks.notify
    }
    fn row_data(&self, row: usize) -> Option<MapFile> {
        let (path, bytes) = self.entry(row)?;
        let folder = self.folder(row).is_some();
        Some(MapFile {
            folder,
            title: leaf(path).into(),
            advice: if folder {
                Default::default()
            } else {
                file_note(path).into()
            },
            directory: parent_of(path).unwrap_or_default().into(),
            path: path.into(),
            amount: format_bytes(bytes).into(),
            fraction: (bytes as f64 / self.max as f64) as f32,
            tint: self.legend.colour(path, bytes),
            free: self.marks.free(path, folder),
            marked: self.marks.has(path),
        })
    }
}

/// Only materialize displayed Slint rows. The top-level scan can contain hundreds
/// of thousands of directories, but only immediate children belong in this list.
#[derive(Clone, Copy)]
enum LegendItem {
    Child(usize),
    Direct,
    System,
    Unmapped,
    Grouped,
}

struct FolderList {
    marks: Rc<choice::Marks>,
    report: Arc<Report>,
    current: usize,
    entries: Vec<LegendItem>,
    split_system: bool,
    system_bytes: u64,
    unmapped: u64,
    grouped_bytes: u64,
    grouped_files: u64,
    direct_bytes: u64,
    direct_files: u64,
    total: u64,
    files: u64,
    scale: u64,
}

impl FolderList {
    fn new(report: Arc<Report>, index: &FolderIndex, current: usize) -> Self {
        let map = report
            .space_map
            .as_ref()
            .expect("folder list requires a map");
        let (total, files) = map
            .folders
            .get(current)
            .map_or((map.bytes, map.files), |row| (row.bytes, row.files));
        let children = &index.children[current];
        let mut entries = Vec::with_capacity(children.len() + 2);
        let mut used = 0u128;
        let (mut direct_bytes, mut direct_files) = (total, files);
        for &i in children {
            let f = &map.folders[i];
            entries.push(LegendItem::Child(i));
            used += u128::from(f.bytes);
            direct_bytes = direct_bytes.saturating_sub(f.bytes);
            direct_files = direct_files.saturating_sub(f.files);
        }
        // A compacted child subtree is measured even when it cannot have a
        // row of its own. Never assign those files to the immediate directory.
        let (grouped_bytes, grouped_files) = map.folders.get(current).map_or((0, 0), |f| {
            (
                f.grouped_bytes.min(direct_bytes),
                f.grouped_files.min(direct_files),
            )
        });
        direct_bytes -= grouped_bytes;
        direct_files -= grouped_files;
        // A root system file is also eligible for Biggest Files. Split it from
        // immediate files once only. Old snapshots keep their original grouping.
        let at_root = current == index.root;
        let system_bytes = map
            .system_files
            .iter()
            .fold(0u64, |n, f| n.saturating_add(f.bytes));
        let split_system = at_root
            && !map.system_files.is_empty()
            && system_bytes <= direct_bytes
            && map.system_files.len() as u64 <= direct_files;
        if split_system {
            direct_bytes -= system_bytes;
            direct_files -= map.system_files.len() as u64;
        }
        let unmapped = if at_root {
            map.used_bytes.unwrap_or(0).saturating_sub(total)
        } else {
            0
        };
        for (item, bytes, count) in [
            (LegendItem::Direct, direct_bytes, direct_files),
            (LegendItem::Grouped, grouped_bytes, grouped_files),
            (
                LegendItem::System,
                if split_system { system_bytes } else { 0 },
                u64::from(split_system),
            ),
            (LegendItem::Unmapped, unmapped, 0),
        ] {
            if count == 0 && bytes == 0 {
                continue;
            }
            let at = entries.partition_point(|entry| {
                let size = match entry {
                    LegendItem::Child(i) => map.folders[*i].bytes,
                    LegendItem::Direct => direct_bytes,
                    LegendItem::Grouped => grouped_bytes,
                    LegendItem::System => system_bytes,
                    LegendItem::Unmapped => unmapped,
                };
                size >= bytes
            });
            entries.insert(at, item);
        }
        // A malformed historical total must not produce an impossible share.
        let scale = if used <= u128::from(total) {
            total.saturating_add(unmapped)
        } else {
            0
        };
        Self {
            marks: Rc::default(),
            report,
            current,
            entries,
            split_system,
            system_bytes,
            unmapped,
            grouped_bytes,
            grouped_files,
            direct_bytes,
            direct_files,
            total,
            files,
            scale,
        }
    }
}

impl FolderList {
    /// The row that a file counts towards. `None` if it isn't in this folder
    /// or its row has no colour of its own.
    fn row_of(&self, path: &str) -> Option<usize> {
        let map = self.report.space_map.as_ref()?;
        let folder = map.folders.get(self.current);
        let here = folder_key(folder.map_or(&map.root, |folder| &folder.path));
        let path = folder_key(path);
        let rest = path.strip_prefix(here.as_ref())?;
        // Only a drive ends with a separator.
        let rest = if here.ends_with(['/', '\\']) {
            rest
        } else {
            rest.strip_prefix(['/', '\\'])?
        };
        let coloured = &self.entries[..self.entries.len().min(chart::COLOURS.len())];
        let row = |wanted: fn(&LegendItem) -> bool| coloured.iter().position(wanted);
        let Some((name, _)) = rest.split_once(['/', '\\']) else {
            let system = self.split_system && spacemap::system_file(&map.root, &path);
            return if system {
                row(|item| matches!(item, LegendItem::System))
            } else {
                row(|item| matches!(item, LegendItem::Direct))
            };
        };
        let named = |item: &LegendItem| match item {
            LegendItem::Child(child) => leaf(&map.folders[*child].path) == name,
            _ => false,
        };
        // A folder that isn't listed at all is in the group.
        match row(|item| matches!(item, LegendItem::Grouped)) {
            Some(group) => self.entries.iter().position(named).or(Some(group)),
            None => coloured.iter().position(named),
        }
    }
}

impl chart::Shares for FolderList {
    fn scale(&self) -> u64 {
        self.scale
    }

    fn bytes(&self, row: usize) -> u64 {
        match self.entries[row] {
            LegendItem::Child(i) => self.report.space_map.as_ref().unwrap().folders[i].bytes,
            LegendItem::Direct => self.direct_bytes,
            LegendItem::System => self.system_bytes,
            LegendItem::Unmapped => self.unmapped,
            LegendItem::Grouped => self.grouped_bytes,
        }
    }
}

impl Model for FolderList {
    type Data = MapFolder;
    fn row_count(&self) -> usize {
        self.entries.len()
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
    fn row_data(&self, row: usize) -> Option<MapFolder> {
        let (entry, title, path, bytes) = match *self.entries.get(row)? {
            LegendItem::Child(index) => {
                let f = self.report.space_map.as_ref()?.folders.get(index)?;
                (
                    index as i32,
                    SharedString::from(leaf(&f.path)),
                    SharedString::from(f.path.as_str()),
                    f.bytes,
                )
            }
            LegendItem::System => (
                -4,
                t("System Files").into(),
                t("Windows manages these files. Their sizes are already included in the map.")
                    .into(),
                self.system_bytes,
            ),
            LegendItem::Unmapped => (
                -5,
                t("Unmapped Space").into(),
                t("Drive Usage").into(),
                self.unmapped,
            ),
            LegendItem::Grouped => (
                -3,
                t("Grouped folders").into(),
                file_count(self.grouped_files).into(),
                self.grouped_bytes,
            ),
            LegendItem::Direct => (
                -1,
                t(
                    if (self.report.space_map.as_ref()?.truncated
                        && self.report.space_map.as_ref()?.coverage.compacted == 0)
                        || (self.direct_bytes > 0 && self.direct_files == 0)
                    {
                        "Files and unlisted items"
                    } else {
                        "Files in this folder"
                    },
                )
                .into(),
                file_count(self.direct_files).into(),
                self.direct_bytes,
            ),
        };
        Some(MapFolder {
            free: entry >= 0 && self.marks.free(&path, true),
            entry,
            title,
            path,
            amount: format_bytes(bytes).into(),
            portion: chart::portion(bytes, self.scale).into(),
            fraction: if self.scale == 0 {
                0.
            } else {
                (bytes as f64 / self.scale as f64) as f32
            },
            tint: chart::colour(row),
        })
    }
}

// The fixture and Windows reports must remain navigable on every test host.
fn parent_of(path: &str) -> Option<&str> {
    let split = path.rfind(['/', '\\'])?;
    if split + 1 == path.len() {
        return None;
    }
    let root = split == 0 || (split == 2 && path.as_bytes()[1] == b':');
    Some(&path[..split + usize::from(root)])
}

fn leaf(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
}

/// The letter of a whole drive.
fn drive_letter(path: &str) -> Option<char> {
    match *path.strip_prefix(r"\\?\").unwrap_or(path).as_bytes() {
        [letter, b':'] | [letter, b':', b'\\'] => Some(letter.to_ascii_uppercase().into()),
        _ => None,
    }
}

fn drive_name(path: &str, demo: bool) -> String {
    let name = path.trim_end_matches(['/', '\\']);
    if demo && name.eq_ignore_ascii_case("C:") {
        format!("{} (C:)", t("Local Disk"))
    } else if demo && name.eq_ignore_ascii_case("D:") {
        format!("{} (D:)", t("Games"))
    } else {
        name.to_owned()
    }
}

pub(super) fn bind(
    w: &MainWindow,
    state: Rc<RefCell<MapState>>,
    prefs: Rc<RefCell<super::settings::Preferences>>,
    events: mpsc::Sender<super::Event>,
) {
    choice::bind(w, &state, events);
    let ui = w.global::<MapData>();
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_segment_at(chart::segment_at);
    ui.on_ring(chart::ring);
    let (filter_state, filter_window) = (state.clone(), w.as_weak());
    ui.on_filter_notes(move |filter| {
        if let Some(w) = filter_window.upgrade()
            && (0..=10).contains(&filter)
        {
            let map = filter_state.borrow();
            if map.map().is_some() && map.scan.is_none() {
                map.filter_notes(&w, filter);
                w.global::<MapData>().set_show_coverage(true);
            }
        }
    });
    ui.on_scan(move |drive| {
        if let Some(w) = weak.upgrade() {
            let mut state = s.borrow_mut();
            let index = if drive < 0 {
                state.target()
            } else {
                Some(drive as usize)
            };
            if let Some(index) = index {
                state.start(&w, index);
            }
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_save_report(move || {
        if let Some(w) = weak.upgrade()
            && w.get_page() == super::MAP
            && !w.global::<ReportsData>().get_standalone()
        {
            s.borrow_mut().write(&w, false);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_cancel(move || {
        if let Some(w) = weak.upgrade() {
            let mut state = s.borrow_mut();
            if let Some(scan) = &state.scan {
                scan.stop.store(true, Ordering::Relaxed);
                state.toolbar(&w);
            } else if state.indexing.take().is_some() {
                // Keep the current view. The unfinished index is discarded.
                state.toolbar(&w);
            }
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_file_scope(move |direct| {
        if let Some(w) = weak.upgrade() {
            if direct {
                s.borrow_mut().open_direct(&w);
            } else {
                s.borrow_mut().biggest(&w);
            }
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_open_search(move |open| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().open_search(&w, open);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_search(move || {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().search(&w);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_choose_file(move |row| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().choose_file(&w, row);
        }
    });
    let blocks = w.global::<BlockData>();
    let (s, weak) = (state.clone(), w.as_weak());
    blocks.on_arrange(move |width, height, scale| {
        if let Some(w) = weak.upgrade()
            && let Ok(mut state) = s.try_borrow_mut()
        {
            let canvas = tree::Canvas {
                width,
                height,
                scale,
            };
            state.arrange(&w, canvas);
        }
    });
    let s = state.clone();
    blocks.on_at(move |_, x, y| {
        s.try_borrow()
            .map_or_else(|_| Default::default(), |s| s.block_at(x, y))
    });
    let (s, weak) = (state.clone(), w.as_weak());
    blocks.on_choose(move |x, y| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().choose_block(&w, x, y);
        }
    });
    let s = state.clone();
    blocks.on_box_at(move |_, x, y| s.try_borrow().map_or(-1, |s| s.box_at(x, y)));
    let (s, weak) = (state.clone(), w.as_weak());
    blocks.on_choose_box(move |entry| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().choose_box(&w, entry);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    blocks.on_zoom(move |step| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().zoom(&w, step);
        }
    });
    state.borrow().name_look(w);
    let (s, weak) = (state.clone(), w.as_weak());
    blocks.on_change(move |action, value| {
        if let Some(w) = weak.upgrade() {
            prefs.borrow_mut().change(&w, &action, value);
            let look = tree::Look::of(&prefs.borrow().settings);
            s.borrow_mut().set_look(&w, look);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_show_view(move |view| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().set_view(&w, view);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_browse(move |item| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().browse(&w, item);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    ui.on_path_action(move |file, item, open| {
        if let Some(w) = weak.upgrade() {
            s.borrow().path_action(&w, file, item, open);
        }
    });
    let weak = w.as_weak();
    ui.on_view_text(move |requested| {
        let Some(w) = weak.upgrade() else { return };
        let ui = w.global::<MapData>();
        if requested < 0 {
            close_text(&w);
            return;
        }
        if ui.get_busy() || ui.get_show_coverage() {
            return;
        }
        let Some(report) = state.borrow().report.clone() else {
            return;
        };
        let when = report.display_date();
        let rows = super::reports::reader::scan(report);
        let (body, page, count) = super::reports::reader::plain_page(&rows, requested);
        ui.set_plain_text(format!("{when}\n\n{body}").into());
        ui.set_text_page(page);
        ui.set_page_count(count);
        ui.set_show_text(true);
    });
}

#[cfg(test)]
mod tests {
    use super::{chart::Shares as _, *};

    #[test]
    fn only_a_whole_drive_has_a_letter() {
        for drive in [r"D:\", "d:", r"\\?\D:\"] {
            assert_eq!(drive_letter(drive), Some('D'), "{drive}");
        }
        for path in [r"D:\Videos", r"\\server\share", "/", ""] {
            assert_eq!(drive_letter(path), None, "{path}");
        }
    }

    #[test]
    fn recorded_file_drill_down_only_includes_immediate_children() {
        let mut map = crate::Core::demo::map();
        map.largest.reverse();
        // An older report can spell a file's folder differently.
        let archive = map
            .largest
            .iter_mut()
            .find(|f| f.path.ends_with("Archive.zip"))
            .unwrap();
        archive.path = "c:/Users/Demo/Downloads/Archive.zip".into();
        let index = FolderIndex::new(&map);
        let folder = |path: &str| map.folders.iter().position(|f| f.path == path).unwrap();
        let direct = recorded_files(&map, &index, folder(r"C:\Users\Demo\Downloads"), false);
        assert_eq!(direct.len(), 2);
        assert_eq!(leaf(&map.largest[direct[0]].path), "Archive.zip");
        assert!(recorded_files(&map, &index, folder(r"C:\Users\Demo"), false).is_empty());
        let root = recorded_files(&map, &index, index.root, false);
        assert_eq!(root.len(), 6);
        // Windows system files can have a list of their own at the root.
        assert_eq!(recorded_files(&map, &index, index.root, true).len(), 3);
        // Each recorded file belongs to one folder at most. World.dat is in a
        // folder that has no row of its own, so no folder lists it.
        let mut seen: Vec<_> = (0..=map.folders.len())
            .flat_map(|i| index.files_in(i).iter().copied())
            .collect();
        seen.sort_unstable();
        let world = map
            .largest
            .iter()
            .position(|f| f.path.ends_with("World.dat"))
            .unwrap();
        let listed: Vec<_> = (0..map.largest.len()).filter(|&i| i != world).collect();
        assert_eq!(seen, listed);
        assert!(index.files_in(map.folders.len() + 5).is_empty());
        let list = FileList::recorded(Arc::new(Report::new(&[], Some(map))), root);
        assert_eq!(list.row_data(0).unwrap().fraction, 1.);
        assert!(list.row_data(6).is_none());
        assert!(list.row_data(2).unwrap().fraction < 1.);
    }

    #[test]
    fn maps_top_level_nested_and_direct_files_in_size_order() {
        let report = Arc::new(Report::new(&[], Some(crate::Core::demo::map())));
        let index = FolderIndex::new(report.space_map.as_ref().unwrap());
        let files = FileList::new(report.clone(), index.max_file);
        assert_eq!(files.row_count(), 12);
        assert_eq!(files.row_data(0).unwrap().title, "Lake footage.mkv");
        assert_eq!(
            files.row_data(0).unwrap().directory,
            r"C:\Users\Demo\Videos"
        );
        let view = FolderList::new(report.clone(), &index, index.root);
        assert_eq!(view.row_count(), 9);
        assert_eq!(view.row_data(0).unwrap().title, "Users");
        assert_eq!(view.row_data(5).unwrap().entry, -4);
        assert_eq!(view.row_data(7).unwrap().entry, -5);
        assert_eq!(view.row_data(8).unwrap().entry, -1);
        assert_eq!(view.system_bytes, 4_100_000_000);
        assert_eq!(view.unmapped, 1_590_000_000);
        assert_eq!(
            (0..view.row_count()).map(|i| view.bytes(i)).sum::<u64>(),
            view.scale
        );
        assert_eq!(view.direct_bytes, 180_000_000);
        assert_eq!(view.direct_files, 100);
        assert_eq!(view.row_data(6).unwrap().title, "$Recycle.Bin");
        let users = index
            .navigate(index.root, view.row_data(0).unwrap().entry)
            .unwrap();
        let demo = index.children[users][0];
        assert_eq!(index.navigate(demo, -1), Some(users));
        assert_eq!(index.navigate(index.root, demo as i32), None);
        assert_eq!(index.navigate(index.root, -1), None);
        let nested = FolderList::new(report, &index, demo);
        assert_eq!(nested.row_count(), 3);
        assert_eq!(nested.row_data(0).unwrap().title, "Videos");
        assert_eq!(nested.direct_files, 0);
        assert_eq!(parent_of(r"C:\Users"), Some(r"C:\"));
        assert_eq!(parent_of(r"C:\"), None);
        assert_eq!(parent_of("/folder"), Some("/"));
    }

    #[test]
    fn drive_totals_are_never_negative_or_inherited_by_children() {
        for used in [
            None,
            Some(0),
            Some(238_000_000_000),
            Some(239_000_000_000),
            Some(245_000_000_000),
        ] {
            let mut map = crate::Core::demo::map();
            map.used_bytes = used;
            let index = FolderIndex::new(&map);
            let report = Arc::new(Report::new(&[], Some(map)));
            let view = FolderList::new(report.clone(), &index, index.root);
            let measured = 239_000_000_000;
            assert_eq!(view.scale, measured.max(used.unwrap_or(0)));
            assert_eq!(view.unmapped, used.unwrap_or(0).saturating_sub(measured));
            assert_eq!(
                (0..view.row_count()).map(|i| view.bytes(i)).sum::<u64>(),
                view.scale
            );
            let child = FolderList::new(report, &index, index.children[index.root][0]);
            assert!(!child.split_system && child.unmapped == 0);
            assert_eq!(child.total, child.scale);
        }
    }

    #[test]
    fn system_hints_require_root_files_and_old_reports_keep_their_direct_rows() {
        assert!(file_note(r"C:\pagefile.sys").contains("virtual memory"));
        assert!(file_note(r"C:\Users\Demo\pagefile.sys").is_empty());
        assert!(file_note(r"G:\Vms\docker_data.vhdx").contains("virtual disk"));
        assert!(file_note(r"G:\Windows.old\System32\MRT.exe").contains("previous Windows"));
        assert!(file_note(r"C:\Users\Example\Windows.old\file.iso").contains("disk image"));
        let mut map = crate::Core::demo::map();
        map.system_files.clear();
        map.used_bytes = None;
        let index = FolderIndex::new(&map);
        let rows = FolderList::new(Arc::new(Report::new(&[], Some(map))), &index, index.root);
        assert_eq!((rows.direct_files, rows.direct_bytes), (103, 4_280_000_000));
        assert!(rows.iter().all(|row| row.entry >= -1));
    }

    #[test]
    fn directory_root_with_trailing_separator_keeps_children_and_original_spelling() {
        use crate::Core::spacemap::Folder;
        let map = SpaceMap {
            root: r"C:\Projects\".into(),
            bytes: 72,
            files: 2,
            folders: vec![
                Folder {
                    path: r"C:\Projects\".into(),
                    bytes: 72,
                    files: 2,
                    ..Default::default()
                },
                Folder {
                    path: r"c:/Projects/Alpha".into(),
                    bytes: 54,
                    files: 1,
                    ..Default::default()
                },
                Folder {
                    path: r"C:\Projects\alpha".into(),
                    bytes: 18,
                    files: 1,
                    ..Default::default()
                },
                Folder {
                    path: r"C:\Projects\Alpha\".into(),
                    bytes: 54,
                    files: 1,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let index = FolderIndex::new(&map);
        assert_eq!(index.children[index.root], vec![1, 2]);
        let view = FolderList::new(Arc::new(Report::new(&[], Some(map))), &index, index.root);
        assert_eq!(view.direct_bytes, 0);
        assert_eq!(view.row_data(0).unwrap().path, "c:/Projects/Alpha");
        assert_eq!(view.row_data(0).unwrap().fraction, 0.75);
        assert!(matches!(folder_key(r"C:\Projects\alpha"), Cow::Borrowed(_)));
        assert_eq!(folder_key("/tmp/project/"), folder_key("/tmp/project"));
    }

    #[test]
    fn unordered_snapshots_missing_root_and_duplicate_paths_do_not_double_count() {
        let mut map = crate::Core::demo::map();
        map.folders.remove(0);
        map.folders.reverse();
        map.folders.push(map.folders[0].clone());
        let index = FolderIndex::new(&map);
        assert_eq!(index.root, map.folders.len());
        assert_eq!(index.path(&map, index.root), map.root);
        let report = Arc::new(Report::new(&[], Some(map)));
        let root = FolderList::new(report, &index, index.root);
        assert_eq!(root.row_count(), 9);
        assert_eq!(root.row_data(0).unwrap().title, "Users");
        assert_eq!(root.direct_files, 100);
        assert_eq!(index.navigate(index.root, i32::MAX), None);
        assert_eq!(index.navigate(index.root, -1), None);
    }

    #[test]
    fn older_reports_and_partial_maps_distinguish_skips_and_truncation() {
        let mut map = crate::Core::storage::sample_report()
            .unwrap()
            .space_map
            .unwrap();
        assert!(!map.truncated);
        map.skipped = 0;
        assert!(map_warning(&map).is_empty());
        map.skipped = 27;
        assert!(map_warning(&map).contains("27"));
        map.truncated = true;
        assert!(map_warning(&map).contains(&t(
            "Some folder details were omitted from the original scan."
        )));
        map.skipped = 0;
        assert!(!map_warning(&map).is_empty());
    }

    #[test]
    fn map_coverage_keeps_access_errors_separate_from_measured_metadata_and_links() {
        let mut map = crate::Core::demo::map();
        map.coverage.links = 396;
        map.coverage.metadata = 3;
        assert!(map_warning(&map).is_empty());
        map.skipped = 1;
        map.coverage.denied = 1;
        assert!(map_warning(&map).contains(&t("Unreadable entries")));
        assert!(!map_warning(&map).contains("400"));
        assert!(note_count(&map, 17).contains("17 / 400"));
        let rows = coverage_rows(&map);
        assert!(
            rows.iter()
                .any(|r| r.title == t("Access denied").as_str() && r.value == "1")
        );
        let old = SpaceMap {
            skipped: 400,
            ..Default::default()
        };
        assert!(map_warning(&old).contains(&t("Entries without details")));
        assert!(!map_warning(&old).contains(&t("Unreadable entries")));
        let notes = NoteList::new(
            Rc::new(vec![MapNote {
                path: r"C:\Private".into(),
                reason: "Access denied",
                category: 2,
                kind: "Folder",
                os_error: Some(5),
            }]),
            1,
        );
        assert_eq!(notes.row_data(0).unwrap().value.as_str(), r"C:\Private");
        assert!(notes.row_data(1).is_none());
    }

    #[test]
    fn grouped_folders_have_a_separate_slice_and_are_never_direct_files() {
        let mut map = crate::Core::demo::map();
        map.truncated = true;
        map.coverage.compacted = 1;
        map.used_bytes = None;
        map.system_files.clear();
        let index = FolderIndex::new(&map);
        let root = &mut map.folders[index.root];
        root.grouped_bytes = 4_000_000_000;
        root.grouped_files = 100;
        let report = Arc::new(Report::new(&[], Some(map)));
        let rows = FolderList::new(report, &index, index.root);
        assert_eq!((rows.direct_files, rows.direct_bytes), (3, 280_000_000));
        assert_eq!(rows.iter().filter(|r| r.entry == -3).count(), 1);
        assert_eq!(
            rows.iter().find(|r| r.entry == -1).unwrap().title.as_str(),
            t("Files in this folder")
        );
        assert!(chart::slices(&rows).iter().any(|r| r.entry == -3));
        assert_eq!(
            (0..rows.row_count()).map(|i| rows.bytes(i)).sum::<u64>(),
            rows.total
        );
    }

    #[test]
    fn foreign_reports_never_become_scan_roots_or_live_targets() {
        let mut state = MapState::new(true, Default::default(), Default::default());
        state.demo = false;
        state.saved = true;
        let map = SpaceMap {
            root: r"Z:\other".into(),
            ..SpaceMap::default()
        };
        state.report = Some(Arc::new(Report::new(&[], Some(map))));
        assert_eq!(state.active(), None);
        assert_eq!(state.target(), Some(0));
        assert!(!state.live());
    }
}
