//! Files and folders of the map that go to the Recycle Bin. They are marked in
//! the list or taken from a menu, and reviewed before anything happens.
use super::*;
use crate::{
    Core::{
        catalog::guarded::{Guarded, owned},
        engine::chosen::Item,
    },
    ViewModels::{Event, MapItem},
};
use slint::ModelNotify;
use std::{
    collections::{BTreeMap, HashSet},
    sync::mpsc,
};

/// What is marked, by its path on the map. The lists of files share this.
#[derive(Default)]
pub(super) struct Marks {
    items: RefCell<BTreeMap<String, Item>>,
    /// `None` if nothing on this map can go: it was saved, or there is none.
    guarded: RefCell<Option<Arc<Guarded>>>,
    pub(super) notify: ModelNotify,
}

impl Marks {
    /// Begin with another map.
    pub(super) fn begin(&self, guarded: Option<Arc<Guarded>>) {
        self.items.borrow_mut().clear();
        *self.guarded.borrow_mut() = guarded;
    }

    /// Whether a file or folder may go.
    pub(super) fn free(&self, path: &str, folder: bool) -> bool {
        let guarded = self.guarded.borrow();
        guarded
            .as_ref()
            .is_some_and(|guarded| !guarded.keep(path, folder))
    }

    pub(super) fn has(&self, path: &str) -> bool {
        self.items.borrow().contains_key(path)
    }

    /// Everything that is marked, without what is in a folder that is marked.
    fn items(&self) -> Vec<Item> {
        let items = self.items.borrow();
        let above = |path: &str| {
            std::iter::successors(parent_of(path), |path| parent_of(path))
                .any(|folder| items.contains_key(folder))
        };
        let outer = items.iter().filter(|(path, _)| !above(path));
        outer.map(|(_, item)| item.clone()).collect()
    }
}

/// What the page and the review say about these items.
fn totals(items: &[Item]) -> String {
    let folders = items.iter().filter(|item| item.folder).count();
    let files = items.iter().filter(|item| !item.folder).count();
    let mut parts = Vec::new();
    if folders > 0 {
        parts.push(count(folders as u128, "1 folder", "{} folders"));
    }
    if files > 0 {
        parts.push(file_count(files as u64));
    }
    let bytes = items.iter().map(|item| item.bytes);
    parts.push(format_bytes(bytes.fold(0, u64::saturating_add)));
    parts.join("   ·   ")
}

/// The map that items are taken from, for a worker.
pub(crate) struct Source {
    report: Arc<Report>,
    notes: Vec<MapNote>,
    guarded: Option<Arc<Guarded>>,
}

impl Source {
    /// The map without what has gone. `None` if everything is still there.
    pub(crate) fn without(self, gone: &HashSet<PathBuf>, freed: u64) -> Option<IndexedMap> {
        let map = self
            .report
            .space_map
            .as_ref()
            .filter(|_| !gone.is_empty())?;
        let left = map.without(gone, freed);
        Some(IndexedMap::new(left, self.notes, self.guarded))
    }
}

impl MapState {
    /// The number of this map. What was chosen on another one never goes.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn source(&self) -> Option<Source> {
        (!self.saved && self.map().is_some()).then_some(())?;
        Some(Source {
            report: self.report.clone()?,
            notes: self.notes.to_vec(),
            guarded: self.marks.guarded.borrow().clone(),
        })
    }

    /// The drive that this map is of.
    pub(crate) fn drive(&self) -> Option<char> {
        drive_letter(&self.map()?.root)
    }

    /// Show the map again after some of it has gone, in the same place.
    pub(crate) fn reduced(&mut self, w: &MainWindow, left: IndexedMap) {
        let place = self.map().map(|map| self.index.path(map, self.current));
        let place = place.unwrap_or_default().to_owned();
        self.install(w, left, false, false);
        let map = self
            .report
            .as_ref()
            .and_then(|report| report.space_map.as_ref());
        let Some(map) = map else { return };
        let rows = map.folders.iter().enumerate();
        let rows: HashMap<_, _> = rows
            .map(|(row, folder)| (folder_key(&folder.path), row))
            .collect();
        let key = folder_key(&place);
        let mut folder = Some(key.as_ref());
        while let Some(path) = folder {
            if let Some(&row) = rows.get(path) {
                self.current = row;
                break;
            }
            folder = parent_of(path);
        }
        self.show(w);
    }

    /// A row of the list as an item, if it may go.
    fn listed(&self, row: usize) -> Option<Item> {
        let map = self.map()?;
        let all = || {
            map.largest
                .get(row)
                .map(|file| (file.path.as_str(), file.bytes))
        };
        let list = self.direct.as_ref();
        let (path, bytes) = list.map_or_else(all, |list| list.entry(row))?;
        match list.and_then(|list| list.folder(row)) {
            Some(folder) => self.folder(folder),
            None => self.marks.free(path, false).then(|| Item {
                path: path.into(),
                folder: false,
                bytes,
                files: 1,
            }),
        }
    }

    /// A folder of the map as an item, if it may go.
    fn folder(&self, row: usize) -> Option<Item> {
        let folder = self.map()?.folders.get(row)?;
        self.marks.free(&folder.path, true).then(|| Item {
            path: (&folder.path).into(),
            folder: true,
            bytes: folder.bytes,
            files: folder.files,
        })
    }

    /// Mark a row of the list, or take the mark away again.
    pub(super) fn toggle(&mut self, w: &MainWindow, row: i32) {
        let Ok(row) = usize::try_from(row) else {
            return;
        };
        let Some(item) = self.listed(row).filter(|_| self.scan.is_none()) else {
            return;
        };
        let path = item.path.to_string_lossy().into_owned();
        {
            let mut items = self.marks.items.borrow_mut();
            if items.remove(&path).is_none() {
                items.insert(path, item);
            }
        }
        self.marks.notify.row_changed(row);
        self.count_marks(w);
    }

    pub(super) fn clear_marks(&mut self, w: &MainWindow) {
        self.marks.items.borrow_mut().clear();
        self.marks.notify.reset();
        self.count_marks(w);
    }

    pub(super) fn count_marks(&self, w: &MainWindow) {
        let ui = w.global::<MapData>();
        let items = self.marks.items();
        ui.set_marks(items.len() as i32);
        ui.set_marked(totals(&items).into());
        ui.set_choosing(self.marks.guarded.borrow().is_some());
        ui.set_demo(self.demo);
    }

    /// Review everything that is marked.
    pub(super) fn review_marks(&mut self, w: &MainWindow) {
        self.review(w, self.marks.items());
    }

    /// Review an item from a menu, or all the marked ones if it is marked.
    pub(super) fn discard(&mut self, w: &MainWindow, file: bool, item: i32) {
        let Ok(row) = usize::try_from(item) else {
            return;
        };
        let item = if file {
            self.listed(row)
        } else {
            self.folder(row)
        };
        let Some(item) = item else { return };
        if file && self.marks.has(&item.path.to_string_lossy()) {
            return self.review_marks(w);
        }
        self.review(w, vec![item]);
    }

    fn review(&mut self, w: &MainWindow, mut items: Vec<Item>) {
        if items.is_empty() || self.scan.is_some() || self.saved {
            return;
        }
        items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
        let rows = items.iter().map(|item| {
            let path = spacemap::safe_display(&item.path.to_string_lossy());
            let mut detail = parent_of(&path).unwrap_or_default().to_owned();
            if item.folder {
                detail = format!("{detail}   ·   {}", file_count(item.files));
            }
            MapItem {
                title: leaf(&path).into(),
                detail: detail.into(),
                amount: format_bytes(item.bytes).into(),
            }
        });
        let ui = w.global::<MapData>();
        ui.set_review(ModelRc::new(VecModel::from(rows.collect::<Vec<_>>())));
        ui.set_reviewed(totals(&items).into());
        ui.set_caution(items.iter().any(|item| owned(&item.path.to_string_lossy())));
        ui.set_confirming(true);
        self.reviewed = items;
    }

    pub(crate) fn close_review(&mut self, w: &MainWindow) {
        self.reviewed = Vec::new();
        let ui = w.global::<MapData>();
        ui.set_confirming(false);
        ui.set_review(Default::default());
    }
}

pub(super) fn bind(w: &MainWindow, state: &Rc<RefCell<MapState>>, events: mpsc::Sender<Event>) {
    let ui = w.global::<MapData>();
    // Every action gets the window and the state it belongs to.
    macro_rules! on {
        ($method:ident, |$w:ident, $state:ident $(, $arg:ident)*| $body:expr) => {{
            let (weak, state) = (w.as_weak(), state.clone());
            ui.$method(move |$($arg),*| {
                if let Some($w) = weak.upgrade() {
                    let $state = &mut *state.borrow_mut();
                    $body
                }
            });
        }};
    }
    on!(on_mark, |w, state, row| state.toggle(&w, row));
    on!(on_clear_marks, |w, state| state.clear_marks(&w));
    on!(on_review_marks, |w, state| state.review_marks(&w));
    on!(on_discard, |w, state, file, item| state
        .discard(&w, file, item));
    on!(on_dismiss, |w, state| state.close_review(&w));
    on!(on_accept, |w, state| {
        if w.global::<MapData>().get_confirming() {
            let items = std::mem::take(&mut state.reviewed);
            state.close_review(&w);
            let _ = events.send(Event::Discard(items, state.generation));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_a_marked_folder_goes_with_it() {
        let marks = Marks::default();
        assert!(!marks.free(r"D:\Films\a.mkv", false));
        let own = [PathBuf::from(r"D:\Films")];
        marks.begin(Some(Arc::new(Guarded::of(&[], &own))));
        assert!(marks.free(r"D:\Films\a.mkv", false) && !marks.free(r"D:\Films", true));
        let mark = |path: &str, folder: bool, files: u64| {
            let item = Item {
                path: path.into(),
                folder,
                bytes: 1 << 20,
                files,
            };
            marks.items.borrow_mut().insert(path.into(), item);
        };
        mark(r"D:\Films\a.mkv", false, 1);
        mark(r"D:\Old\b.mkv", false, 1);
        mark(r"D:\Old\more\c.mkv", false, 1);
        assert_eq!(totals(&marks.items()), "3 files   ·   3.0 MiB");
        mark(r"D:\Old", true, 40);
        let left = marks.items();
        assert_eq!(left.len(), 2);
        assert!(left.iter().any(|item| item.folder && item.files == 40));
        assert_eq!(totals(&left), "1 folder   ·   1 file   ·   2.0 MiB");
        assert!(marks.has(r"D:\Old") && !marks.has(r"D:\Films"));
        marks.begin(None);
        assert!(marks.items().is_empty() && !marks.free(r"D:\Films\a.mkv", false));
    }
}
