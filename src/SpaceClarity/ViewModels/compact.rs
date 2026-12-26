//! Make Room without deleting: the folders whose files Windows can store in
//! less space. Only folders from the last search can be chosen.
use super::{CompactData, CompactPlace, Event, MainWindow};
use crate::Core::{
    catalog,
    engine::compact::{self, Changed, Place, Watch},
    format_bytes,
    localise::{diagnostic, file_count, t},
    planner,
    platform::{
        self,
        compression::{self, Method},
    },
    spacemap::safe_display,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    collections::BTreeSet,
    io,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

type Pick = io::Result<Option<PathBuf>>;
/// The folders, and the methods that their drive can be compressed with.
type Found = Result<Option<(Vec<Place>, &'static [Method])>, &'static str>;

struct Worker {
    drive: char,
    stop: Arc<AtomicBool>,
    watch: Arc<Watch>,
    task: JoinHandle<Found>,
}

pub(super) struct CompactState {
    demo: bool,
    /// The plan's drive, which the list and the message are about.
    drive: Option<char>,
    searched: bool,
    /// Folders that the user added on any drive.
    added: Vec<PathBuf>,
    method: Method,
    /// The methods that work on this drive, as far as is known.
    methods: &'static [Method],
    places: Vec<Place>,
    picked: BTreeSet<usize>,
    picker: Option<mpsc::Receiver<Pick>>,
    worker: Option<Worker>,
    status: Option<&'static str>,
    generation: u64,
    /// The folder that the window asks about, to store it as before.
    undo: Option<usize>,
}

impl Drop for CompactState {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.stop.store(true, Ordering::Relaxed);
            let _ = worker.task.join();
        }
    }
}

/// What the method means for the files.
fn note(method: Method) -> &'static str {
    match method {
        Method::Lznt1 => {
            "Files stay in place and open as before. LZNT1 is the standard NTFS compression. Files stay compressed when programs change them."
        }
        Method::Xpress4k => {
            "Files stay in place and open as before. XPRESS4K is the fastest of the XPRESS methods, but saves the least of them."
        }
        Method::Xpress8k => {
            "Files stay in place and open as before. XPRESS8K is between XPRESS4K and XPRESS16K in speed and savings."
        }
        Method::Xpress16k => {
            "Files stay in place and open as before. XPRESS16K saves the most of the XPRESS methods and is faster than LZX."
        }
        Method::Lzx => {
            "Files stay in place and open as before. LZX saves the most, but takes the longest to compress and to open."
        }
    }
}

impl CompactState {
    pub(super) fn new(demo: bool) -> Self {
        Self {
            demo,
            drive: None,
            searched: false,
            added: Vec::new(),
            method: Method::default(),
            methods: &Method::ALL,
            places: Vec::new(),
            picked: BTreeSet::new(),
            picker: None,
            worker: None,
            status: None,
            generation: 0,
            undo: None,
        }
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    /// Whether nearly everything that can be compressed is.
    fn packed(&self, place: &Place) -> bool {
        place.saved > 0 && place.gain(self.method) <= place.saved / 10
    }

    fn free(&self, place: &Place) -> bool {
        !place.locked && place.gain(self.method) > 0 && !self.packed(place)
    }

    /// About how much space the chosen folders would free.
    pub(super) fn gain(&self) -> u64 {
        self.picked
            .iter()
            .filter_map(|&index| self.places.get(index))
            .fold(0, |sum, place| sum.saturating_add(place.gain(self.method)))
    }

    /// Put the folders in order. Those that are chosen stay so, unless this
    /// method has nothing to gain there.
    fn arrange(&mut self) {
        let mut places: Vec<_> = std::mem::take(&mut self.places)
            .into_iter()
            .enumerate()
            .map(|(index, place)| (self.picked.contains(&index), place))
            .collect();
        places.sort_by(|(_, a), (_, b)| compact::order(a, b, self.method));
        self.picked = places
            .iter()
            .enumerate()
            .filter(|(_, (picked, place))| *picked && self.free(place))
            .map(|(index, _)| index)
            .collect();
        self.places = places.into_iter().map(|(_, place)| place).collect();
    }

    pub(super) fn choose_method(&mut self, index: usize) {
        if let Some(&method) = Method::ALL.get(index)
            && self.worker.is_none()
        {
            self.method = method;
            self.arrange();
        }
    }

    /// Another drive has other folders. A search on the one before stops.
    pub(super) fn select(&mut self, drive: char) {
        if self.drive == Some(drive) {
            return;
        }
        if self.worker.as_ref().is_some_and(|w| w.drive != drive) {
            self.cancel();
        }
        self.drive = Some(drive);
        self.searched = false;
        self.methods = &Method::ALL;
        self.places.clear();
        self.picked.clear();
        self.status = None;
    }

    pub(super) fn find(&mut self, w: &MainWindow, drive: char) {
        if self.worker.is_some() || self.picker.is_some() {
            return;
        }
        self.select(drive);
        self.status = None;
        let demo = self.demo;
        let added: Vec<_> = self
            .added
            .iter()
            .filter(|path| planner::letter(path) == Some(drive))
            .cloned()
            .collect();
        let stop = Arc::new(AtomicBool::new(false));
        let watch = Arc::new(Watch::default());
        let (flag, seen) = (stop.clone(), watch.clone());
        let spawned = thread::Builder::new()
            .name("compact".into())
            .spawn(move || {
                if demo {
                    let found = demo_search(&flag, drive, &added);
                    return Ok(found.map(|places| (places, &Method::ALL[..])));
                }
                let methods = compression::methods(&PathBuf::from(format!(r"{drive}:\")));
                if methods.is_empty() {
                    return Err("Windows can only compress files on NTFS drives.");
                }
                let found = catalog::with_user_access(|| catalog::installed_folders(drive, &flag))
                    .map_err(|_| {
                        "Could not verify your Windows account. Reopen SpaceClarity and scan again."
                    })?;
                let folders = together(added, found);
                let places = compact::examine(folders, methods, &flag, &seen);
                Ok(places.map(|places| (places, methods)))
            });
        match spawned {
            Ok(task) => {
                self.worker = Some(Worker {
                    drive,
                    stop,
                    watch,
                    task,
                })
            }
            Err(e) => w.set_notice(diagnostic(e).into()),
        }
    }

    pub(super) fn cancel(&mut self) {
        if let Some(worker) = &self.worker {
            worker.stop.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn choose_folder(&mut self, w: &MainWindow, drive: char) {
        if self.worker.is_some() || self.picker.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let demo = self.demo;
        let started = thread::Builder::new()
            .name("Choose folder".into())
            .spawn(move || {
                let _ = tx.send(pick_folder(demo, drive));
            });
        match started {
            Ok(_) => self.picker = Some(rx),
            Err(e) => w.set_notice(diagnostic(e).into()),
        }
    }

    /// Follow the search and the folder picker. Returns the drive of a folder
    /// that was just chosen, and whether anything changed.
    pub(super) fn tick(&mut self, w: &MainWindow) -> (Option<char>, bool) {
        let mut chosen = None;
        let mut changed = false;
        if let Some(picker) = &self.picker {
            match picker.try_recv() {
                Err(mpsc::TryRecvError::Empty) => (),
                answer => {
                    self.picker = None;
                    changed = true;
                    match answer.unwrap_or(Ok(None)) {
                        Ok(Some(folder)) => {
                            chosen = planner::letter(&folder);
                            self.add(folder);
                        }
                        Ok(None) => (),
                        Err(e) => w.set_notice(diagnostic(e).into()),
                    }
                }
            }
        }
        if let Some(worker) = &self.worker {
            if !worker.task.is_finished() {
                self.progress(w);
            } else if let Some(Worker { drive, task, .. }) = self.worker.take() {
                changed = true;
                match task.join() {
                    // The plan is about another drive by now.
                    _ if self.drive != Some(drive) => (),
                    Ok(Ok(Some((places, methods)))) => {
                        self.searched = true;
                        self.methods = methods;
                        self.places = places;
                        self.picked.clear();
                        self.arrange();
                        self.generation = self.generation.wrapping_add(1);
                    }
                    Ok(Ok(None)) => self.status = Some("Search cancelled."),
                    Ok(Err(reason)) => self.status = Some(reason),
                    Err(_) => {
                        self.status = Some("The worker stopped unexpectedly. Scan again.");
                    }
                }
            }
        }
        (chosen, changed)
    }

    /// As if the user had just chosen this folder.
    #[cfg(test)]
    pub(super) fn choose(&mut self, folder: &str) {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Some(folder.into()))).unwrap();
        self.picker = Some(rx);
    }

    /// A chosen folder takes the place of the ones inside it and around it.
    fn add(&mut self, folder: PathBuf) {
        self.added.retain(|old| !catalog::overlap(old, &folder));
        self.added.push(folder);
    }

    pub(super) fn pick(&mut self, index: usize) {
        if self.worker.is_none()
            && self.places.get(index).is_some_and(|place| self.free(place))
            && !self.picked.remove(&index)
        {
            self.picked.insert(index);
        }
    }

    /// Take over what the files take up now.
    pub(super) fn changed(&mut self, changes: &[Changed], method: Option<Method>) {
        for place in &mut self.places {
            if let Some(changed) = changes.iter().find(|changed| changed.path == place.path) {
                place.update(changed, method);
            }
        }
        self.picked.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    fn progress(&self, w: &MainWindow) {
        let ui = w.global::<CompactData>();
        let Some(worker) = &self.worker else {
            return ui.set_known(false);
        };
        let share = worker.watch.share();
        ui.set_known(share.is_some());
        ui.set_share(share.unwrap_or(0.));
        ui.set_activity(
            match share {
                Some(share) => format!("{}  {:.0}%", t("Testing files…"), share * 100.),
                None => format!(
                    "{}  {}",
                    t("Looking for files…"),
                    file_count(worker.watch.files())
                ),
            }
            .into(),
        );
    }

    pub(super) fn refresh(&self, w: &MainWindow) {
        let ui = w.global::<CompactData>();
        ui.set_demo(self.demo);
        ui.set_searched(self.searched);
        ui.set_busy(self.worker.is_some());
        ui.set_picking(self.picker.is_some());
        ui.set_stopping(
            self.worker
                .as_ref()
                .is_some_and(|worker| worker.stop.load(Ordering::Relaxed)),
        );
        self.progress(w);
        ui.set_method(self.method as i32);
        ui.set_note(t(note(self.method)).into());
        let missing = !self.methods.contains(&self.method);
        let warning = self
            .status
            .or(missing.then_some("LZNT1 needs a drive with clusters of 4 KiB or less."));
        ui.set_warning(warning.map(t).unwrap_or_default().into());
        ui.set_empty(
            t(if self.searched {
                "No folders found that would get much smaller."
            } else {
                "Find games and programs that Windows can store in less space."
            })
            .into(),
        );
        ui.set_can_review(!self.picked.is_empty());
        let rows: Vec<_> = self
            .places
            .iter()
            .enumerate()
            .map(|(index, place)| self.row(index, place))
            .collect();
        // Rows that stay keep their place and the keyboard's focus.
        let model = ui.get_places();
        if model.row_count() == rows.len() && !rows.is_empty() {
            for (index, row) in rows.into_iter().enumerate() {
                if model.row_data(index).as_ref() != Some(&row) {
                    model.set_row_data(index, row);
                }
            }
        } else {
            ui.set_places(ModelRc::new(VecModel::from(rows)));
        }
    }

    fn row(&self, index: usize, place: &Place) -> CompactPlace {
        let path = safe_display(&place.path.to_string_lossy());
        let packed = self.packed(place);
        let gain = place.gain(self.method);
        let state = if packed {
            Some(format!(
                "{}   ·   {}",
                t("Compressed"),
                t("saves {}").replacen("{}", &format_bytes(place.saved), 1)
            ))
        } else if place.locked {
            Some(t("Needs administrator access"))
        } else if gain == 0 {
            Some(t("Nothing to gain"))
        } else {
            None
        };
        CompactPlace {
            name: safe_display(&place.name).into(),
            detail: match state {
                Some(state) => format!("{state}   ·   {path}").into(),
                None => path.into(),
            },
            amount: format_bytes(gain).into(),
            size: t("of {}")
                .replacen("{}", &format_bytes(place.bytes), 1)
                .into(),
            picked: self.picked.contains(&index),
            enabled: self.free(place),
            packed,
            locked: place.locked,
        }
    }

    fn show_confirm(&mut self, w: &MainWindow, undo: Option<usize>) {
        if self.worker.is_some() {
            return;
        }
        let ui = w.global::<CompactData>();
        let review: Vec<_> = match undo {
            Some(index) => {
                let place = self.places.get(index);
                let Some(place) = place.filter(|place| self.packed(place)) else {
                    return;
                };
                ui.set_total(format_bytes(place.bytes).into());
                ui.set_question(
                    t("The files will take up about {} more.")
                        .replacen("{}", &format_bytes(place.saved), 1)
                        .into(),
                );
                vec![CompactPlace {
                    amount: format_bytes(place.saved).into(),
                    ..self.row(index, place)
                }]
            }
            None => {
                ui.set_total(
                    format!("{}  {}", t("Estimated savings"), format_bytes(self.gain())).into(),
                );
                ui.set_question(
                    t(if self.demo {
                        "This demo leaves your files untouched."
                    } else if self.method == Method::Lznt1 {
                        "Close the games and programs in these folders first. Files in use are skipped. Files stay compressed when a program changes them."
                    } else {
                        "Close the games and programs in these folders first. Files in use are skipped. Windows stores a file as before once a program changes it."
                    })
                    .into(),
                );
                self.picked
                    .iter()
                    .filter_map(|&index| Some(self.row(index, self.places.get(index)?)))
                    .collect()
            }
        };
        if review.is_empty() {
            return;
        }
        self.undo = undo;
        ui.set_undoing(undo.is_some());
        ui.set_review(ModelRc::new(VecModel::from(review)));
        ui.set_confirming(true);
    }

    pub(super) fn close_confirm(&mut self, w: &MainWindow) {
        self.undo = None;
        let ui = w.global::<CompactData>();
        ui.set_confirming(false);
        ui.set_review(Default::default());
    }

    /// What the window asked about. Without a method, the files are stored as
    /// before.
    fn confirmed(&self) -> (Vec<Place>, Option<Method>) {
        let places = match self.undo {
            Some(index) => self.places.get(index).cloned().into_iter().collect(),
            None => self
                .picked
                .iter()
                .filter_map(|&index| self.places.get(index).cloned())
                .collect(),
        };
        (places, self.undo.is_none().then_some(self.method))
    }
}

/// The folders that the user chose, and those that the search found. A chosen
/// folder has everything inside it, and stands for a part of what is around
/// it. Nothing is on the list twice.
fn together(added: Vec<PathBuf>, found: Vec<(String, PathBuf)>) -> Vec<(String, PathBuf, bool)> {
    let mut folders: Vec<_> = added
        .into_iter()
        .map(|path| (folder_name(&path), path, true))
        .collect();
    let chosen = folders.len();
    for (name, path) in found {
        if !folders[..chosen]
            .iter()
            .any(|(_, other, _)| catalog::overlap(other, &path))
        {
            folders.push((name, path, false));
        }
    }
    folders
}

fn folder_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.to_string_lossy().into_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Ask for a folder. Only one that may be compressed is returned.
fn pick_folder(demo: bool, drive: char) -> Pick {
    if demo {
        return Ok(Some(PathBuf::from(if drive == 'C' {
            r"C:\Users\Demo\Documents\Survey maps"
        } else {
            r"D:\Footage\Raw"
        })));
    }
    #[cfg(windows)]
    {
        let Some(folder) = rfd::FileDialog::new()
            .set_title(t("Choose folder"))
            .set_directory(format!(r"{drive}:\"))
            .pick_folder()
        else {
            return Ok(None);
        };
        let folder = platform::long_path(&folder);
        if !catalog::local_volume(&folder) {
            return Err(io::Error::other(t(
                "Choose a folder on a drive in this PC.",
            )));
        }
        if catalog::part_of_windows(&folder) {
            return Err(io::Error::other(t(
                "Choose a folder that isn’t a whole drive or a part of Windows.",
            )));
        }
        Ok(Some(folder))
    }
    #[cfg(not(windows))]
    {
        let _ = platform::system_drive;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// The demo looks for a moment and then finds the same folders every time.
fn demo_search(stop: &AtomicBool, drive: char, added: &[PathBuf]) -> Option<Vec<Place>> {
    for _ in 0..12 {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        thread::sleep(Duration::from_millis(60));
    }
    Some(crate::Core::demo::compact(drive, added))
}

/// Connect what `PlannerState` doesn't need to know about.
pub(super) fn bind(
    w: &MainWindow,
    state: super::Shared<super::planner::PlannerState>,
    events: mpsc::Sender<Event>,
) {
    let ui = w.global::<CompactData>();
    let names = Method::ALL.map(|method| SharedString::from(method.name()));
    ui.set_methods(ModelRc::from(names));
    macro_rules! on {
        ($method:ident, |$w:ident, $state:ident $(, $arg:ident)*| $body:expr) => {{
            let (weak, state) = (w.as_weak(), state.clone());
            ui.$method(move |$($arg),*| {
                if let Some($w) = weak.upgrade() {
                    let $state = &mut *state.borrow_mut();
                    $body;
                    $state.draw(&$w);
                }
            });
        }};
    }
    on!(on_find, |w, state| {
        if let Some(drive) = state.plan_letter() {
            state.compact.find(&w, drive);
        }
    });
    on!(on_cancel, |w, state| state.compact.cancel());
    on!(on_choose_folder, |w, state| {
        if let Some(drive) = state.plan_letter() {
            state.compact.choose_folder(&w, drive);
        }
    });
    on!(on_choose_method, |w, state, index| {
        state.compact.choose_method(index.max(0) as usize)
    });
    on!(on_pick, |w, state, index| {
        state.compact.pick(index.max(0) as usize)
    });
    on!(on_undo, |w, state, index| {
        state.compact.show_confirm(&w, usize::try_from(index).ok())
    });
    on!(on_review_selection, |w, state| {
        state.compact.show_confirm(&w, None)
    });
    on!(on_dismiss, |w, state| state.compact.close_confirm(&w));
    let weak = w.as_weak();
    ui.on_accept(move || {
        let Some(w) = weak.upgrade() else { return };
        if !w.global::<CompactData>().get_confirming() {
            return;
        }
        let compact = &mut state.borrow_mut().compact;
        let (places, method) = compact.confirmed();
        compact.close_confirm(&w);
        let _ = events.send(Event::Repack(places, method, compact.generation));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with something to gain from XPRESS16K, and half as much more
    /// from LZX.
    fn place(name: &str, gain: u64, saved: u64, locked: bool) -> Place {
        Place {
            name: name.into(),
            path: format!("/{name}").into(),
            bytes: 1000,
            gains: [0, 0, 0, gain, gain * 3 / 2],
            saved,
            locked,
            ..Default::default()
        }
    }

    const LZNT1: usize = 0;
    const XPRESS16K: usize = 3;
    const LZX: usize = 4;

    #[test]
    fn only_folders_with_something_to_gain_can_be_chosen() {
        let mut state = CompactState::new(true);
        state.drive = Some('C');
        state.places = vec![
            place("a", 400, 0, false),
            place("b", 300, 0, true),
            place("c", 5, 500, false),
            place("d", 0, 0, false),
            place("e", 200, 100, false),
        ];
        for index in 0..9 {
            state.pick(index);
        }
        assert_eq!(state.picked, BTreeSet::from([0, 4]));
        assert_eq!(state.gain(), 600);
        state.pick(0);
        assert_eq!(state.gain(), 200);
        // Another drive has nothing to do with the choice.
        state.status = Some("Search cancelled.");
        state.select('C');
        assert_eq!((state.gain(), state.status.is_some()), (200, true));
        state.select('D');
        assert_eq!((state.gain(), state.places.len()), (0, 0));
        assert_eq!(state.status, None);
    }

    #[test]
    fn a_chosen_folder_stands_for_those_inside_and_around_it() {
        let added = vec!["/games".into(), "/tools/editor/plugins".into()];
        let found = ["/games/chess", "/tools/editor", "/tools/viewer", "/games2"]
            .map(|path| (path[1..].to_owned(), path.into()))
            .to_vec();
        let list: Vec<_> = together(added, found)
            .into_iter()
            .map(|(name, _, chosen)| (name, chosen))
            .collect();
        assert_eq!(
            list,
            [
                ("games".into(), true),
                ("plugins".into(), true),
                ("tools/viewer".into(), false),
                ("games2".into(), false),
            ]
        );
        let mut state = CompactState::new(true);
        for path in ["/a/b/c", "/a/d", "/a/b", "/e", "/e", "/a/b/c"] {
            state.add(path.into());
        }
        assert_eq!(
            state.added,
            ["/a/d", "/e", "/a/b/c"].map(PathBuf::from).to_vec()
        );
    }

    #[test]
    fn a_folder_shows_what_became_of_it() {
        let mut state = CompactState::new(true);
        state.places = vec![place("a", 400, 0, false), place("b", 300, 0, false)];
        state.pick(0);
        let generation = state.generation();
        let changed = |bytes| Changed {
            path: "/a".into(),
            bytes,
            left: 0.0,
        };
        let method = Some(state.method);
        state.changed(&[changed(380)], method);
        assert!(state.packed(&state.places[0]) && !state.free(&state.places[0]));
        assert_eq!(state.places[0].saved, 380);
        assert_eq!(state.places[1].gain(state.method), 300);
        assert_eq!(state.gain(), 0);
        assert_ne!(state.generation(), generation);
        state.changed(&[changed(380)], None);
        assert!(state.free(&state.places[0]));
        assert_eq!(
            (state.places[0].gain(state.method), state.places[0].saved),
            (400, 0)
        );
    }

    #[test]
    fn another_method_keeps_the_choice_and_changes_the_amounts() {
        let mut state = CompactState::new(true);
        let mut small = place("small", 100, 0, false);
        small.gains[LZX] = 900;
        state.places = vec![
            place("big", 400, 0, false),
            small,
            place("other", 50, 0, false),
        ];
        state.pick(1);
        assert_eq!(state.gain(), 100);
        state.choose_method(LZX);
        let names: Vec<_> = state
            .places
            .iter()
            .map(|place| place.name.as_str())
            .collect();
        assert_eq!(names, ["small", "big", "other"]);
        assert_eq!(
            (state.picked.clone(), state.gain()),
            (BTreeSet::from([0]), 900)
        );
        // A folder without anything to gain can't stay chosen.
        state.choose_method(LZNT1);
        assert_eq!((state.picked.len(), state.gain()), (0, 0));
        state.choose_method(XPRESS16K);
        assert_eq!(state.places[0].name, "big");
        state.choose_method(9);
        assert_eq!(state.method, Method::default());
    }
}
