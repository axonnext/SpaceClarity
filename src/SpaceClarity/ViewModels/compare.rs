//! Two scans of the same drive or folder, and what grew or shrank between
//! them. Reports are listed, read and compared on threads of their own.
use super::{
    CompareData, Event, MAP, MainWindow, Shared, TimelineRow,
    reports::table::{leaf, matching, total_bytes},
    timeline::{scale, signed},
};
use crate::Core::{
    demo, format_bytes,
    localise::{self, diagnostic, t},
    spacemap::safe_display,
    storage::{
        self, Report, Scan, Uncertainty,
        compare::{self, Place, Tree},
    },
};
use slint::{ComponentHandle, ModelExt, ModelRc, SharedString, VecModel};
use std::{
    collections::BTreeMap,
    io,
    path::PathBuf,
    rc::Rc,
    sync::mpsc::Sender,
    thread::{self, JoinHandle},
};

/// What scans have to have in common to be compared.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Of {
    /// A drive or folder, by its `map_key`.
    Place(String),
    /// Cleanup scans go through the same places every time.
    Cleanup,
}

/// Scans that can be compared, the newest one first.
struct Group {
    of: Of,
    name: String,
    scans: Vec<Scan>,
}

/// Groups with a single scan have nothing to compare.
fn groups(scans: &[Scan]) -> Vec<Group> {
    let mut found: BTreeMap<Of, Vec<&Scan>> = BTreeMap::new();
    for scan in scans {
        if let Some((root, _)) = &scan.map
            && !root.is_empty()
        {
            let place = Of::Place(storage::map_key(root));
            found.entry(place).or_default().push(scan);
        }
        if scan.found.is_some() {
            found.entry(Of::Cleanup).or_default().push(scan);
        }
    }
    let mut groups: Vec<_> = (found.into_iter())
        .filter(|(_, scans)| scans.len() > 1)
        .map(|(of, mut scans)| {
            scans.sort_by_key(|scan| std::cmp::Reverse(scan.created));
            let root = scans[0].map.as_ref().filter(|_| of != Of::Cleanup);
            Group {
                name: root.map_or_else(|| t("Cleanup"), |(root, _)| safe_display(root)),
                of,
                scans: scans.into_iter().cloned().collect(),
            }
        })
        .collect();
    groups.sort_by(|a, b| {
        let cleanup = |group: &Group| group.of == Of::Cleanup;
        (cleanup(a).cmp(&cleanup(b)))
            .then_with(|| localise::compare(&a.name, &b.name))
            .then_with(|| a.of.cmp(&b.of))
    });
    groups
}

/// When a scan was made, and what it measured.
fn label(scan: &Scan, map: bool) -> SharedString {
    let time = scan.created.with_timezone(&chrono::Local);
    let bytes = if map {
        scan.map.as_ref().map(|(_, bytes)| u128::from(*bytes))
    } else {
        scan.found
    };
    let time = time.format("%Y-%m-%d  %H:%M");
    match bytes {
        Some(bytes) => format!("{time}  ·  {}", total_bytes(bytes)).into(),
        None => time.to_string().into(),
    }
}

/// The files of the older and the newer scan.
type Pair = [PathBuf; 2];

struct Answer {
    tree: Tree,
    /// The size of everything in each scan.
    sizes: [u128; 2],
    /// What the comparison can't know.
    note: Option<&'static str>,
}

fn answer([older, newer]: [Report; 2], maps: bool) -> Answer {
    let (Some(a), Some(b), true) = (&older.space_map, &newer.space_map, maps) else {
        let size = |report: &Report| {
            let sizes = report.findings.iter().map(|item| u128::from(item.bytes));
            sizes.sum()
        };
        return Answer {
            sizes: [size(&older), size(&newer)],
            tree: compare::locations(&older, &newer),
            note: None,
        };
    };
    let sizes = [a, b].map(|map| u128::from(map.bytes));
    if !storage::comparable_maps(a, b) {
        return Answer {
            tree: Tree::default(),
            sizes,
            note: Some(if a.truncated || b.truncated {
                "Some folder details were omitted from the original scan."
            } else {
                "The selected scans cannot be compared."
            }),
        };
    }
    Answer {
        sizes,
        note: match storage::comparison_uncertainty(a, b) {
            Uncertainty::None => None,
            Uncertainty::Excluded => Some("Partial data. Uncertain paths are excluded."),
            Uncertainty::Unlocated => Some(
                "Partial data. A report from an earlier version does not record which folders could not be read. Some changes may come from those folders.",
            ),
        },
        tree: compare::tree(a, b),
    }
}

fn read(demo: bool, pair: Pair, maps: bool) -> io::Result<Answer> {
    let reports = if demo {
        let mut reports = demo::scans();
        reports.retain(|(name, _)| pair.iter().any(|path| path.as_os_str() == name.as_str()));
        let mut found = pair.iter().filter_map(|path| {
            let place = (reports.iter()).position(|(name, _)| path.as_os_str() == name.as_str())?;
            Some(reports[place].1.clone())
        });
        match (found.next(), found.next()) {
            (Some(older), Some(newer)) => [older, newer],
            _ => return Err(io::ErrorKind::NotFound.into()),
        }
    } else {
        storage::read_scans([&pair[0], &pair[1]])?
    };
    Ok(answer(reports, maps))
}

/// A row in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Place(usize),
    /// The files that are directly in the open folder.
    Files(usize),
}

pub(super) struct CompareState {
    demo: bool,
    listed: bool,
    listing: Option<JoinHandle<io::Result<Vec<Scan>>>>,
    opening: Option<JoinHandle<io::Result<Scan>>>,
    /// A report was saved since the list was read.
    again: bool,
    saved: Vec<Scan>,
    /// Reports from other folders.
    opened: Vec<Scan>,
    groups: Vec<Group>,
    group: Option<Of>,
    pair: Option<Pair>,
    /// The scans were chosen here. Otherwise, they are always the last two.
    chosen: bool,
    comparing: Option<(Pair, bool, JoinHandle<io::Result<Answer>>)>,
    shown: Option<(Pair, bool, Result<Rc<Answer>, String>)>,
    /// The folders that were opened, one in the other.
    folders: Vec<usize>,
    rows: Vec<Row>,
    /// The last report that the window said was saved.
    last: SharedString,
}

impl CompareState {
    pub(super) fn new(demo: bool) -> Self {
        Self {
            demo,
            listed: false,
            listing: None,
            opening: None,
            again: false,
            saved: Vec::new(),
            opened: Vec::new(),
            groups: Vec::new(),
            group: None,
            pair: None,
            chosen: false,
            comparing: None,
            shown: None,
            folders: Vec::new(),
            rows: Vec::new(),
            last: SharedString::default(),
        }
    }

    fn list(&mut self) {
        if self.listing.is_some() {
            self.again = true;
            return;
        }
        let demo = self.demo;
        let list = move || {
            if demo {
                let scans = demo::scans().into_iter();
                return Ok(scans
                    .map(|(name, report)| Scan::of(&report, name.into()))
                    .collect());
            }
            storage::saved_scans()
        };
        self.listing = thread::Builder::new()
            .name("saved-scans".into())
            .spawn(list)
            .ok();
    }

    pub(super) fn refresh(&mut self, w: &MainWindow) {
        self.last = w.get_saved_report_path();
        self.list();
        // The demo has nothing to wait for.
        while self.demo && self.working() {
            self.arrived(w);
            thread::yield_now();
        }
        // Names of groups follow the language.
        self.regroup();
        let ui = w.global::<CompareData>();
        ui.set_dialogs(!self.demo);
        self.present(w);
    }

    fn working(&self) -> bool {
        self.listing.is_some() || self.opening.is_some() || self.comparing.is_some()
    }

    fn current(&self) -> Option<&Group> {
        self.groups
            .iter()
            .find(|group| Some(&group.of) == self.group.as_ref())
    }

    /// Put the scans in groups again, and keep to what was chosen as long as
    /// it is there.
    fn regroup(&mut self) {
        let mut scans = self.saved.clone();
        let more = self.opened.iter();
        scans.extend(
            more.filter(|scan| !self.saved.iter().any(|s| s.path == scan.path))
                .cloned(),
        );
        self.groups = groups(&scans);
        if self.current().is_none() {
            // Begin with the drive or folder that was scanned last.
            let newest = (self.groups.iter())
                .max_by_key(|group| (group.of != Of::Cleanup, group.scans[0].created));
            self.group = newest.map(|group| group.of.clone());
            self.chosen = false;
        }
        self.settle();
    }

    /// Choose the two scans to compare.
    fn settle(&mut self) {
        let Some(group) = self.current() else {
            self.pair = None;
            return;
        };
        let place = |path: &PathBuf| group.scans.iter().position(|scan| scan.path == *path);
        let kept = self.pair.as_ref().filter(|_| self.chosen).is_some_and(|pair| {
            matches!((place(&pair[0]), place(&pair[1])), (Some(older), Some(newer)) if newer < older)
        });
        if !kept {
            self.pair = Some([1, 0].map(|scan| group.scans[scan].path.clone()));
            self.chosen = false;
        }
    }

    /// Whether maps are compared, and not what cleanup scans found.
    fn maps(&self) -> bool {
        self.group != Some(Of::Cleanup)
    }

    /// Compare the chosen scans, unless that is done or being done.
    fn compare(&mut self, w: &MainWindow) {
        let Some(pair) = self.pair.clone() else {
            return;
        };
        let maps = self.maps();
        let same = |other: &Pair, of_maps: bool| *other == pair && of_maps == maps;
        if self
            .shown
            .as_ref()
            .is_some_and(|(other, of_maps, _)| same(other, *of_maps))
        {
            return;
        }
        // The next one starts when this one is done.
        if self.comparing.is_some() {
            return;
        }
        let demo = self.demo;
        let scans = pair.clone();
        match thread::Builder::new()
            .name("compare-scans".into())
            .spawn(move || read(demo, scans, maps))
        {
            Ok(task) => self.comparing = Some((pair, maps, task)),
            Err(error) => w.set_notice(diagnostic(error).into()),
        }
    }

    /// Take over what threads have finished.
    fn arrived(&mut self, w: &MainWindow) -> bool {
        let mut news = false;
        if let Some(result) = finished(&mut self.listing) {
            match result {
                Ok(scans) => self.saved = scans,
                Err(error) => w.set_notice(diagnostic(error).into()),
            }
            self.listed = true;
            self.regroup();
            if std::mem::take(&mut self.again) {
                self.list();
            }
            news = true;
        }
        if let Some(result) = finished(&mut self.opening) {
            match result {
                Ok(scan) => self.open(w, scan),
                Err(error) => {
                    let what = t("Could not open scan report");
                    w.set_notice(format!("{what} · {}", diagnostic(error)).into());
                }
            }
            news = true;
        }
        if self
            .comparing
            .as_ref()
            .is_some_and(|(.., task)| task.is_finished())
            && let Some((pair, maps, task)) = self.comparing.take()
        {
            let result = task.join();
            let result = result.unwrap_or_else(|_| Err(io::ErrorKind::Other.into()));
            if self.pair.as_ref() == Some(&pair) && self.maps() == maps {
                let result = result.map(Rc::new).map_err(|error| {
                    format!(
                        "{} · {}",
                        t("Could not open scan report"),
                        diagnostic(error)
                    )
                });
                self.folders.clear();
                self.shown = Some((pair, maps, result));
            }
            news = true;
        }
        if news {
            self.compare(w);
        }
        news
    }

    /// Compare a report from another folder with the ones that are saved.
    fn open(&mut self, w: &MainWindow, scan: Scan) {
        let path = scan.path.clone();
        let root = scan.map.as_ref().map(|(root, _)| storage::map_key(root));
        self.opened.retain(|other| other.path != path);
        self.opened.push(scan);
        self.group = Some(root.map_or(Of::Cleanup, Of::Place));
        self.regroup();
        let place = self
            .current()
            .and_then(|group| group.scans.iter().position(|scan| scan.path == path));
        let Some(place) = place else {
            w.set_notice(t("There is no other scan of the same drive or folder.").into());
            return;
        };
        if let Some(group) = self.current() {
            let newer = place.saturating_sub(1);
            let older = place.max(1);
            self.pair = Some([older, newer].map(|scan| group.scans[scan].path.clone()));
            self.chosen = true;
        }
    }

    fn answer(&self) -> Option<&Result<Rc<Answer>, String>> {
        let (pair, maps, answer) = self.shown.as_ref()?;
        (self.pair.as_ref() == Some(pair) && self.maps() == *maps).then_some(answer)
    }

    /// The folder that is open. The first one is the drive or folder itself.
    fn folder(&self, tree: &Tree) -> Option<usize> {
        let first = tree
            .places
            .first()
            .map(|place| storage::map_key(&place.path));
        let top = first
            .map(Of::Place)
            .is_some_and(|first| self.group == Some(first));
        self.folders.last().copied().or(top.then_some(0))
    }

    fn list_rows(&self, tree: &Tree, query: &str) -> Vec<Row> {
        let query = query.trim().to_lowercase();
        let folder = self.folder(tree);
        if !query.is_empty() {
            let mut found = matching(&tree.places, |place| {
                place.delta != 0 && place.path.to_lowercase().contains(&query)
            });
            tree.sort(&mut found);
            return found.into_iter().map(Row::Place).collect();
        }
        let places = tree.children(folder).into_iter();
        let mut rows: Vec<_> = places.map(Row::Place).collect();
        if let Some(folder) = folder
            && tree.places[folder].own != 0
        {
            let own = tree.places[folder].own.unsigned_abs();
            let size = |row: &Row| match row {
                Row::Place(place) => tree.places[*place].delta.unsigned_abs(),
                Row::Files(_) => own,
            };
            let place = rows.partition_point(|row| size(row) >= own);
            rows.insert(place, Row::Files(folder));
        }
        rows
    }

    fn present(&mut self, w: &MainWindow) {
        let ui = w.global::<CompareData>();
        ui.set_listed(self.listed);
        ui.set_busy(self.working());
        let names = self.groups.iter().map(|group| group.name.as_str().into());
        show(
            &names.collect::<Vec<SharedString>>(),
            ui.get_places(),
            |names| ui.set_places(names),
        );
        let place = |group: &Group| Some(&group.of) == self.group.as_ref();
        ui.set_place(self.groups.iter().position(place).unwrap_or(0) as i32);
        if let (Some(group), Some(pair)) = (self.current(), &self.pair) {
            let maps = group.of != Of::Cleanup;
            let place = |path: &PathBuf| {
                let place = group.scans.iter().position(|scan| scan.path == *path);
                place.unwrap_or(0)
            };
            let (older, newer) = (place(&pair[0]).max(1), place(&pair[1]));
            let labels: Vec<_> = group.scans.iter().map(|scan| label(scan, maps)).collect();
            show(&labels[1..], ui.get_older_scans(), |scans| {
                ui.set_older_scans(scans)
            });
            ui.set_older(older as i32 - 1);
            show(&labels[..older], ui.get_newer_scans(), |scans| {
                ui.set_newer_scans(scans)
            });
            ui.set_newer(newer as i32);
        }
        self.present_answer(w);
    }

    fn present_answer(&mut self, w: &MainWindow) {
        let ui = w.global::<CompareData>();
        let answer = match self.answer() {
            Some(Ok(answer)) => answer.clone(),
            other => {
                let text = match other {
                    Some(Err(error)) => error.clone(),
                    _ => t("Loading…"),
                };
                let failed = other.is_some();
                self.rows.clear();
                ui.set_change(if failed {
                    "—".into()
                } else {
                    t("Loading…").into()
                });
                ui.set_sizes(Default::default());
                ui.set_grew(Default::default());
                ui.set_shrank(Default::default());
                ui.set_note(Default::default());
                ui.set_heading(t("What changed?").into());
                ui.set_rows(Default::default());
                ui.set_openable(false);
                ui.set_inside_folder(false);
                ui.set_empty(text.into());
                return;
            }
        };
        let tree = &answer.tree;
        let [older, newer] = answer.sizes;
        let comparable = !tree.places.is_empty() || older == newer || answer.note.is_none();
        // What isn't known is no part of the change.
        let change = if comparable {
            tree.grew + tree.shrank
        } else {
            newer as i128 - older as i128
        };
        ui.set_change(signed(change).into());
        ui.set_sizes(format!("{}  →  {}", total_bytes(older), total_bytes(newer)).into());
        ui.set_note(answer.note.map(t).unwrap_or_default().into());
        let (grew, shrank) = (tree.grew.unsigned_abs(), tree.shrank.unsigned_abs());
        ui.set_grew(signed(tree.grew).into());
        ui.set_shrank(signed(tree.shrank).into());
        ui.set_grew_share(scale(grew, grew.max(shrank)));
        ui.set_shrank_share(scale(shrank, grew.max(shrank)));
        let open = self.folders.last().map(|&folder| &tree.places[folder]);
        ui.set_heading(
            open.map_or_else(|| t("What changed?"), |place| safe_display(&place.path))
                .into(),
        );
        ui.set_inside_folder(open.is_some());
        let query = ui.get_query();
        self.rows = self.list_rows(tree, &query);
        let has_folders = |row: &Row| matches!(row, Row::Place(place) if tree.has_folders(*place));
        ui.set_openable(self.rows.iter().any(has_folders));
        ui.set_empty(
            t(if !query.trim().is_empty() {
                "No matching entries"
            } else {
                "No comparable changes found."
            })
            .into(),
        );
        // Only the rows in view are written out.
        let peak = self
            .rows
            .first()
            .map_or(1, |row| size(tree, *row).unsigned_abs());
        let rows = VecModel::from(self.rows.clone());
        ui.set_rows(ModelRc::new(
            rows.map(move |row| written(&answer.tree, row, peak)),
        ));
    }

    /// What the details of a row have besides what is in the list.
    fn inspect(&self, w: &MainWindow, row: i32) {
        let ui = w.global::<CompareData>();
        ui.set_trail(Default::default());
        let row = usize::try_from(row).ok().and_then(|row| self.rows.get(row));
        let (Some(Row::Place(place)), Some(Ok(answer)), Some(group), Some(pair)) =
            (row, self.answer(), self.current(), &self.pair)
        else {
            return;
        };
        let place = &answer.tree.places[*place];
        let mut lines = Vec::new();
        for (scan, (path, name)) in pair.iter().zip(["Older scan", "Newer scan"]).enumerate() {
            let time = group.scans.iter().find(|scan| scan.path == *path);
            let time = time.map(|scan| scan.created.with_timezone(&chrono::Local));
            let time = time.map(|time| time.format("%Y-%m-%d  %H:%M").to_string());
            let size = [place.older, place.newer][scan];
            lines.push(format!(
                "{}  ·  {}  ·  {}",
                t(name),
                time.unwrap_or_default(),
                size.map_or_else(|| "—".into(), format_bytes)
            ));
        }
        if place.partial
            && let Some(note) = answer.note
        {
            lines.push(String::new());
            lines.push(t(note));
        }
        ui.set_trail(lines.join("\n").into());
    }

    fn enter(&mut self, w: &MainWindow, row: i32) {
        let row = usize::try_from(row).ok().and_then(|row| self.rows.get(row));
        let (Some(&Row::Place(place)), Some(Ok(answer))) = (row, self.answer()) else {
            return;
        };
        if answer.tree.has_folders(place) {
            self.folders.push(place);
            w.global::<CompareData>().set_query(Default::default());
            self.present_answer(w);
        }
    }

    fn leave(&mut self, w: &MainWindow) {
        self.folders.pop();
        w.global::<CompareData>().set_query(Default::default());
        self.present_answer(w);
    }

    /// Other scans were chosen.
    fn pick(&mut self, w: &MainWindow, choose: impl FnOnce(&mut Self) -> Option<()>) {
        if choose(self).is_some() {
            w.global::<CompareData>().set_query(Default::default());
            self.folders.clear();
            self.compare(w);
            while self.demo && self.working() {
                self.arrived(w);
                thread::yield_now();
            }
        }
        self.present(w);
    }

    fn pick_scan(&mut self, w: &MainWindow, side: usize, index: i32) {
        self.pick(w, |state| {
            let index = usize::try_from(index).ok()?;
            let pair = state.pair.clone()?;
            let group = state.current()?;
            let place = |path: &PathBuf| group.scans.iter().position(|scan| scan.path == *path);
            let (older, newer) = if side == 0 {
                let older = index + 1;
                // The newer scan stays, unless it isn't newer any more.
                (
                    older,
                    place(&pair[1]).filter(|&newer| newer < older).unwrap_or(0),
                )
            } else {
                (place(&pair[0])?, index)
            };
            let path = |scan: usize| Some(group.scans.get(scan)?.path.clone());
            let pair = [path(older)?, path(newer).filter(|_| newer < older)?];
            state.pair = Some(pair);
            state.chosen = true;
            Some(())
        });
    }

    pub(super) fn tick(&mut self, w: &MainWindow, visible: bool) {
        let mut news = self.arrived(w);
        // A scan can end, and its report can be saved, while this is open.
        if visible && w.get_saved_report_path() != self.last {
            self.last = w.get_saved_report_path();
            if !self.last.is_empty() {
                self.list();
                news = true;
            }
        }
        if news && visible {
            self.present(w);
        }
    }
}

/// The result of a task that has ended.
fn finished<T>(task: &mut Option<JoinHandle<io::Result<T>>>) -> Option<io::Result<T>> {
    if !task.as_ref().is_some_and(JoinHandle::is_finished) {
        return None;
    }
    let result = task.take()?.join();
    Some(result.unwrap_or_else(|_| Err(io::ErrorKind::Other.into())))
}

/// Setting the same names again would close a list that is open.
fn show(
    names: &[SharedString],
    now: ModelRc<SharedString>,
    set: impl FnOnce(ModelRc<SharedString>),
) {
    use slint::Model;
    if !now.iter().eq(names.iter().cloned()) {
        set(ModelRc::from(names));
    }
}

fn size(tree: &Tree, row: Row) -> i128 {
    match row {
        Row::Place(place) => tree.places[place].delta,
        Row::Files(folder) => tree.places[folder].own,
    }
}

/// How the size of a folder changed.
fn note(place: &Place) -> String {
    let text = match (place.older, place.newer) {
        (None, _) => t("New"),
        (_, None) => t("Deleted"),
        // The sizes would not fit the change if some of it isn't known.
        _ if place.partial => return t("Partial"),
        (Some(older), Some(newer)) => {
            return format!("{} → {}", format_bytes(older), format_bytes(newer));
        }
    };
    if place.partial {
        format!("{text}  ·  {}", t("Partial"))
    } else {
        text
    }
}

fn written(tree: &Tree, row: Row, peak: u128) -> TimelineRow {
    let delta = size(tree, row);
    let (label, place, note, expandable) = match row {
        Row::Place(index) => {
            let place = &tree.places[index];
            let label = safe_display(leaf(&place.path));
            (label, place, note(place), tree.has_folders(index))
        }
        Row::Files(folder) => {
            let label = t("Files in this folder");
            (label, &tree.places[folder], String::new(), false)
        }
    };
    TimelineRow {
        label: label.into(),
        detail: safe_display(&place.path).into(),
        value: signed(delta).into(),
        note: note.into(),
        fraction: scale(delta.unsigned_abs(), peak),
        warm: delta > 0,
        expandable,
        ..Default::default()
    }
}

pub(super) fn bind(w: &MainWindow, state: Shared<CompareState>, events: Sender<Event>) {
    let ui = w.global::<CompareData>();
    let connect = |act: fn(&mut CompareState, &MainWindow, i32)| {
        let (weak, state) = (w.as_weak(), state.clone());
        move |value: i32| {
            if let Some(w) = weak.upgrade() {
                act(&mut state.borrow_mut(), &w, value);
            }
        }
    };
    ui.on_pick_place(connect(|state, w, index| {
        state.pick(w, |state| {
            let group = state.groups.get(usize::try_from(index).ok()?)?;
            state.group = Some(group.of.clone());
            state.chosen = false;
            state.settle();
            Some(())
        });
    }));
    ui.on_pick_older(connect(|state, w, index| state.pick_scan(w, 0, index)));
    ui.on_pick_newer(connect(|state, w, index| state.pick_scan(w, 1, index)));
    ui.on_inspect(connect(|state, w, row| state.inspect(w, row)));
    ui.on_children(connect(|state, w, row| state.enter(w, row)));
    let leave = connect(|state, w, _| state.leave(w));
    ui.on_parent(move || leave(0));
    let search = connect(|state, w, _| state.present_answer(w));
    ui.on_search(move || search(0));
    ui.on_map_drive(move || {
        let _ = events.send(Event::Page(MAP));
    });
    #[cfg(windows)]
    {
        let weak = w.as_weak();
        ui.on_open_file(move || {
            let Some(w) = weak.upgrade() else { return };
            if !w.global::<CompareData>().get_dialogs() || state.borrow().working() {
                return;
            }
            let mut picker = rfd::FileDialog::new()
                .set_title(t("Open report"))
                .add_filter(t("Reports"), &["axn2"]);
            if let Ok(dir) = storage::in_user_scope(storage::app_dir) {
                picker = picker.set_directory(dir);
            }
            let Some(file) = picker.pick_file() else {
                return;
            };
            let mut state = state.borrow_mut();
            state.opening = thread::Builder::new()
                .name("open-scan".into())
                .spawn(move || storage::scan_in(&file))
                .ok();
            state.present(&w);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::spacemap::sample_gap;

    fn scan(name: &str, day: u32, root: Option<&str>, found: Option<u128>) -> Scan {
        let time = format!("2026-12-{day:02}T10:00:00Z");
        Scan {
            path: name.into(),
            created: chrono::DateTime::parse_from_rfc3339(&time).unwrap(),
            map: root.map(|root| (root.into(), u64::from(day) << 30)),
            found,
        }
    }

    fn names(pair: &Option<Pair>) -> [&str; 2] {
        let pair = pair.as_ref().unwrap();
        [0, 1].map(|scan| pair[scan].to_str().unwrap())
    }

    #[test]
    fn scans_of_the_same_place_are_together_with_the_last_two_chosen() {
        let mut state = CompareState::new(false);
        state.saved = vec![
            scan("c9", 9, Some(r"C:\"), None),
            scan("d8", 8, Some("D:/"), None),
            // Another spelling of the same drive, with what a cleanup found.
            scan("c4", 4, Some(r"\\?\c:\"), Some(70)),
            scan("c6", 6, Some("C:/"), None),
            scan("cleanup", 5, None, Some(90)),
            scan("nothing", 7, Some(""), None),
            scan("ann", 2, Some(r"C:\Users\Ann"), None),
        ];
        state.regroup();
        let shown = |state: &CompareState| -> Vec<(String, usize)> {
            let groups = state.groups.iter();
            groups
                .map(|group| (group.name.clone(), group.scans.len()))
                .collect()
        };
        // One scan of D: has nothing to be compared with.
        assert_eq!(shown(&state), [(r"C:\".into(), 3), (t("Cleanup"), 2)]);
        assert_eq!(names(&state.pair), ["c6", "c9"]);
        // A newer scan takes its place, and one of another drive becomes the
        // first choice only when nothing was chosen before.
        state.saved.insert(0, scan("c12", 12, Some(r"C:\"), None));
        state.saved.insert(0, scan("d13", 13, Some(r"D:\"), None));
        state.regroup();
        assert_eq!(shown(&state).len(), 3);
        assert_eq!(names(&state.pair), ["c9", "c12"]);
        // Two scans that were chosen stay until one of them is deleted.
        state.pair = Some(["c4".into(), "c9".into()]);
        state.chosen = true;
        state.saved.insert(0, scan("c14", 14, Some(r"C:\"), None));
        state.regroup();
        assert_eq!(names(&state.pair), ["c4", "c9"]);
        state.saved.retain(|scan| scan.path.as_os_str() != "c9");
        state.regroup();
        assert_eq!(names(&state.pair), ["c12", "c14"]);
        // Without scans of this drive, the one that was scanned last is next.
        state.saved.retain(|scan| {
            scan.map
                .as_ref()
                .is_none_or(|(root, _)| root.starts_with('D'))
        });
        state.regroup();
        assert_eq!(names(&state.pair), ["d8", "d13"]);
        state.saved.clear();
        state.regroup();
        assert!(state.groups.is_empty() && state.pair.is_none());
    }

    #[test]
    fn an_answer_says_what_it_can_not_know() {
        let base = storage::sample_report().unwrap();
        let compared =
            |older: &Report, newer: &Report| answer([older.clone(), newer.clone()], true);
        let same = compared(&base, &base);
        assert!(same.tree.places.is_empty() && same.note.is_none());
        let size = u128::from(base.space_map.as_ref().unwrap().bytes);
        assert_eq!(same.sizes, [size, size]);
        // No saved paths for the three gaps: a report from an earlier version.
        let mut current = base.clone();
        let map = current.space_map.as_mut().unwrap();
        map.skipped = 3;
        let note = compared(&base, &current).note.unwrap();
        assert!(note.contains("earlier version"));
        assert_eq!(compared(&current, &base).note, Some(note));
        let map = current.space_map.as_mut().unwrap();
        map.unreadable = vec![sample_gap(&format!(r"{}\Locked", map.root)); 3];
        let note = Some("Partial data. Uncertain paths are excluded.");
        assert_eq!(compared(&current, &base).note, note);
        // The sizes are known even if the folders can't be compared.
        let map = current.space_map.as_mut().unwrap();
        map.truncated = true;
        map.bytes += 5;
        let omitted = compared(&base, &current);
        assert!(omitted.tree.places.is_empty() && omitted.note.unwrap().contains("omitted"));
        assert_eq!(omitted.sizes, [size, size + 5]);
        let mut other = base.clone();
        other.space_map.as_mut().unwrap().root = r"D:\".into();
        let note = Some("The selected scans cannot be compared.");
        assert_eq!(compared(&base, &other).note, note);
        // What a cleanup found is compared whatever the maps say.
        other.findings[0].bytes += 7;
        let found = answer([base.clone(), other], false);
        assert_eq!(
            (found.tree.grew, found.tree.shrank, found.note),
            (7, 0, None)
        );
        assert_eq!(found.sizes[1] - found.sizes[0], 7);
    }

    #[test]
    fn rows_show_signs_sizes_and_harmless_names() {
        let mut older = storage::sample_report().unwrap();
        let mut newer = older.clone();
        let folder = |name: &str, bytes| crate::Core::spacemap::Folder {
            path: format!("C:\\Games\\{name}"),
            bytes,
            files: 1,
            ..Default::default()
        };
        let game = |report: &Report| {
            let map = report.space_map.as_ref().unwrap();
            map.folders
                .iter()
                .position(|row| row.path == r"C:\Games")
                .unwrap()
        };
        let place = game(&older);
        older.space_map.as_mut().unwrap().folders[place].bytes = 9 << 30;
        older
            .space_map
            .as_mut()
            .unwrap()
            .folders
            .push(folder("Gone", 3 << 30));
        newer.space_map.as_mut().unwrap().folders[place].bytes = 11 << 30;
        newer
            .space_map
            .as_mut()
            .unwrap()
            .folders
            .push(folder("New\u{202e}gpj", 4 << 30));
        let answer = answer([older, newer], true);
        let games = answer.tree.children(Some(0))[0];
        let row = |row| {
            let row = written(&answer.tree, row, 4 << 30);
            (
                row.label.to_string(),
                row.value.to_string(),
                row.note.to_string(),
                row.warm,
            )
        };
        let is = |label: &str, value: &str, note: &str, warm| {
            (label.to_owned(), value.to_owned(), note.to_owned(), warm)
        };
        assert_eq!(
            row(Row::Place(games)),
            is("Games", "+2.0 GiB", "9.0 GiB → 11.0 GiB", true)
        );
        let inside = answer.tree.children(Some(games));
        assert_eq!(
            row(Row::Place(inside[0])),
            is("New\u{fffd}gpj", "+4.0 GiB", &t("New"), true)
        );
        assert_eq!(
            row(Row::Place(inside[1])),
            is("Gone", "−3.0 GiB", &t("Deleted"), false)
        );
        assert_eq!(
            row(Row::Files(games)),
            is(&t("Files in this folder"), "+1.0 GiB", "", true)
        );
    }
}
