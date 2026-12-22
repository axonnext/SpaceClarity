//! Read folder trees on several threads. As on one thread, a folder stays
//! open until everything inside it has been read, so it can't be replaced in
//! the meantime, and then it is checked once more. What was found comes back
//! in the same order, however many threads there were.
use super::{DirGuard, Entry, Frame, Listing, MapEntry, cancelled};
use crate::Core::threads::{self, Crew, Job, Plan};
use std::{
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

/// Files that one thread checks at a time.
const BATCH: usize = 64;
/// Folders handed to the other threads at a time.
const HANDFUL: usize = 32;

/// What a walk reads and what it keeps. One value serves every thread.
pub(crate) trait Survey: Sync + Sized {
    /// Held for one tree until all of it has been read.
    type Tree: Send + Sync;
    /// Passed on from a folder to the folders inside it.
    type Place: Send;
    /// Kept from one folder, or from one batch of its files.
    type Found: Send;
    /// What a whole tree comes to.
    type Output: Send;

    /// A folder that can't be read to the end, or that was replaced while it
    /// was open, spoils its whole tree. Otherwise only the folder and
    /// everything found inside it are left out.
    const WHOLE: bool = true;

    /// Open a tree.
    fn begin(&self, tree: usize) -> Begin<Self>;

    /// Open a folder that `list` came across.
    fn open(
        &self,
        tree: &Self::Tree,
        path: &Path,
        expected: Option<u64>,
        place: &Self::Place,
    ) -> Opened<Self::Found>;

    /// Read an open folder. For what an error does, see `WHOLE`.
    fn list(
        &self,
        tree: &Self::Tree,
        folder: &mut Folder<'_, Self>,
        place: &Self::Place,
        found: &mut Self::Found,
    ) -> io::Result<()>;

    /// Check files that `list` set aside.
    fn files(&self, tree: &Self::Tree, files: Vec<Entry>) -> io::Result<Self::Found>;

    /// Put a tree together, once every folder in it has been read.
    fn finish(
        &self,
        index: usize,
        tree: &Self::Tree,
        found: io::Result<Parts<Self::Found>>,
    ) -> Self::Output;
}

pub(crate) enum Begin<S: Survey> {
    /// There is no tree to read.
    Done(S::Output),
    Walk {
        tree: S::Tree,
        root: Frame,
        place: S::Place,
        found: S::Found,
    },
}

pub(crate) enum Opened<F> {
    Folder(Frame, F),
    /// Go on without this folder.
    Skip(Option<F>),
    /// The tree is no use without it.
    Lost(io::Error),
}

/// Read `lanes.len()` trees. Each number is the position in `plan` of the
/// drive that its tree is on. `lead` gets the outputs in order. It gets
/// `None` once the walk is cancelled.
pub(crate) fn walk<S: Survey, R>(
    survey: &S,
    plan: Plan,
    lanes: &[usize],
    cancel: &AtomicBool,
    lead: impl FnOnce(&mut dyn FnMut() -> Option<S::Output>) -> R,
) -> R {
    let forest = Forest {
        survey,
        cancel,
        outputs: lanes.iter().map(|_| Mutex::new(None)).collect(),
    };
    threads::run(&forest, plan, |crew| {
        // The task added last is done first, and the first tree is wanted
        // first.
        for (tree, &lane) in lanes.iter().enumerate().rev() {
            crew.add(lane, [Task::Begin { tree, lane }]);
        }
        let mut next = 0;
        lead(&mut || {
            let output = forest.outputs.get(next)?;
            next += 1;
            let slot = || output.lock().unwrap_or_else(PoisonError::into_inner);
            crew.help(|| cancel.load(Ordering::Relaxed) || slot().is_some());
            // Whatever the caller does next, the reading goes on.
            crew.hand_over();
            slot().take().filter(|_| !cancel.load(Ordering::Relaxed))
        })
    })
}

/// What was kept from one folder or batch.
struct Part<F> {
    /// Its number. Numbers follow the order in which parts are found.
    id: usize,
    found: F,
    /// The parts inside it, in the order they were listed.
    inside: Vec<usize>,
}

/// One tree while it is being read.
struct Trunk<S: Survey> {
    index: usize,
    lane: usize,
    tree: S::Tree,
    parts: Mutex<Vec<Part<S::Found>>>,
    /// Parts numbered so far. The tree's first folder is number 0.
    count: AtomicUsize,
    /// Parts that changed while they were read.
    left_out: Mutex<Vec<usize>>,
    spoiled: AtomicBool,
    error: Mutex<Option<io::Error>>,
}

impl<S: Survey> Trunk<S> {
    fn keep(&self, id: usize, found: S::Found, inside: Vec<usize>) {
        self.parts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Part { id, found, inside });
    }

    fn fail(&self, id: usize, error: io::Error) {
        if S::WHOLE {
            self.spoil(error);
        } else {
            self.left_out
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(id);
        }
    }

    fn spoil(&self, error: io::Error) {
        self.error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(error);
        self.spoiled.store(true, Ordering::Release);
    }

    fn spoiled(&self) -> bool {
        self.spoiled.load(Ordering::Acquire)
    }

    fn found(&self) -> io::Result<Parts<S::Found>> {
        let take = |error: &Mutex<Option<io::Error>>| {
            error.lock().unwrap_or_else(PoisonError::into_inner).take()
        };
        if self.spoiled() {
            return Err(take(&self.error).unwrap_or_else(|| io::ErrorKind::Interrupted.into()));
        }
        let mut parts = Vec::new();
        parts.resize_with(self.count.load(Ordering::Relaxed), || None);
        let kept = std::mem::take(&mut *self.parts.lock().unwrap_or_else(PoisonError::into_inner));
        for part in kept {
            let id = part.id;
            parts[id] = Some(part);
        }
        for &id in &*self.left_out.lock().unwrap_or_else(PoisonError::into_inner) {
            parts[id] = None;
        }
        Ok(Parts(parts))
    }
}

/// An open folder. Whoever is last to finish inside it closes it.
struct Branch<S: Survey> {
    guard: DirGuard,
    id: usize,
    trunk: Arc<Trunk<S>>,
    above: Option<Arc<Branch<S>>>,
}

impl<S: Survey> Drop for Branch<S> {
    fn drop(&mut self) {
        // An abandoned walk can leave thousands of folders, one inside the
        // other. Close them one after the other, not one within the other.
        let mut next = self.above.take();
        while let Some(mut branch) = next.and_then(Arc::into_inner) {
            next = branch.above.take();
        }
    }
}

enum Task<S: Survey> {
    Begin {
        tree: usize,
        lane: usize,
    },
    Folder {
        path: PathBuf,
        expected: Option<u64>,
        place: S::Place,
        id: usize,
        above: Arc<Branch<S>>,
    },
    Files {
        files: Vec<Entry>,
        id: usize,
        above: Arc<Branch<S>>,
    },
}

/// The folder being read by this thread.
pub(crate) struct Folder<'a, S: Survey> {
    branch: &'a Arc<Branch<S>>,
    cancel: &'a AtomicBool,
    entries: Listing,
    add: &'a dyn Fn(&mut Vec<Task<S>>),
    /// The parts inside this folder, in the order they were listed.
    inside: Vec<usize>,
    waiting: Vec<Task<S>>,
    batch: Vec<Entry>,
    /// The part that the batch will be.
    id: usize,
    seen: u64,
}

impl<S: Survey> Folder<'_, S> {
    pub(crate) fn path(&self) -> &Path {
        self.branch.guard.path()
    }

    /// Whether this is the tree's first folder.
    pub(crate) fn first(&self) -> bool {
        self.branch.above.is_none()
    }

    /// Stop here if the walk was cancelled, or if the tree is already spoiled.
    pub(crate) fn go_on(&self) -> io::Result<()> {
        cancelled(self.cancel)?;
        if self.branch.trunk.spoiled() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }

    pub(crate) fn next(&mut self) -> io::Result<Option<Entry>> {
        self.seen += 1;
        self.entries.next(&self.branch.guard)
    }

    pub(super) fn next_map(&mut self) -> io::Result<Option<MapEntry>> {
        self.seen += 1;
        self.entries.next_map(&self.branch.guard)
    }

    pub(crate) fn next_inventory(
        &mut self,
        skip: impl FnMut(&Path, &'static str, Option<i32>),
    ) -> io::Result<Option<Entry>> {
        self.seen += 1;
        self.entries.next_inventory(&self.branch.guard, skip)
    }

    fn part(&mut self) -> usize {
        let id = self.branch.trunk.count.fetch_add(1, Ordering::Relaxed);
        self.inside.push(id);
        id
    }

    /// Have a folder inside this one read as well.
    pub(crate) fn enter(&mut self, path: PathBuf, expected: Option<u64>, place: S::Place) {
        let id = self.part();
        self.waiting.push(Task::Folder {
            path,
            expected,
            place,
            id,
            above: self.branch.clone(),
        });
        if self.waiting.len() >= HANDFUL {
            (self.add)(&mut self.waiting);
        }
    }

    /// Set a file aside for `Survey::files`.
    pub(crate) fn check(&mut self, file: Entry) {
        if self.batch.is_empty() {
            self.id = self.part();
        }
        self.batch.push(file);
        if self.batch.len() >= BATCH {
            self.hand_in();
            (self.add)(&mut self.waiting);
        }
    }

    fn hand_in(&mut self) {
        if !self.batch.is_empty() {
            self.waiting.push(Task::Files {
                files: std::mem::take(&mut self.batch),
                id: self.id,
                above: self.branch.clone(),
            });
        }
    }
}

struct Forest<'a, S: Survey> {
    survey: &'a S,
    cancel: &'a AtomicBool,
    outputs: Vec<Mutex<Option<S::Output>>>,
}

impl<S: Survey> Forest<'_, S> {
    /// Leave a folder. The last to leave checks that it is still the folder
    /// that was opened, and leaves the one above it as well.
    fn leave(&self, branch: Arc<Branch<S>>, crew: &Crew<'_, '_, Self>) {
        let mut next = Some(branch);
        while let Some(branch) = next {
            let Some(mut branch) = Arc::into_inner(branch) else {
                return;
            };
            let trunk = branch.trunk.clone();
            if !trunk.spoiled()
                && !self.cancel.load(Ordering::Relaxed)
                && let Err(error) = branch.guard.revalidate()
            {
                trunk.fail(branch.id, error);
            }
            next = branch.above.take();
            drop(branch);
            if next.is_none() && !self.cancel.load(Ordering::Relaxed) {
                let output = self.survey.finish(trunk.index, &trunk.tree, trunk.found());
                self.deliver(trunk.index, output, crew);
            }
        }
    }

    fn deliver(&self, tree: usize, output: S::Output, crew: &Crew<'_, '_, Self>) {
        *self.outputs[tree]
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(output);
        crew.signal();
    }

    fn read(
        &self,
        branch: Branch<S>,
        entries: Listing,
        place: S::Place,
        mut found: S::Found,
        crew: &Crew<'_, '_, Self>,
    ) -> u64 {
        let trunk = branch.trunk.clone();
        let id = branch.id;
        let branch = Arc::new(branch);
        let add = |tasks: &mut Vec<Task<S>>| {
            // The task added last is done first. Keep the listed order.
            crew.add(trunk.lane, tasks.drain(..).rev());
        };
        let mut folder = Folder {
            branch: &branch,
            cancel: self.cancel,
            entries,
            add: &add,
            inside: Vec::new(),
            waiting: Vec::new(),
            batch: Vec::new(),
            id: 0,
            seen: 0,
        };
        let result = self
            .survey
            .list(&trunk.tree, &mut folder, &place, &mut found);
        folder.hand_in();
        let Folder {
            inside,
            mut waiting,
            seen,
            ..
        } = folder;
        match result {
            Ok(()) => trunk.keep(id, found, inside),
            Err(error) => trunk.fail(id, error),
        }
        add(&mut waiting);
        self.leave(branch, crew);
        // Opening a folder and checking it again takes about as long as
        // reading a hundred entries.
        4 + seen / 32
    }
}

impl<S: Survey> Job for Forest<'_, S> {
    type Task = Task<S>;

    fn run(&self, task: Task<S>, crew: &Crew<'_, '_, Self>) -> u64 {
        let over = |trunk: &Trunk<S>| trunk.spoiled() || self.cancel.load(Ordering::Relaxed);
        match task {
            Task::Begin { tree, lane } => {
                if self.cancel.load(Ordering::Relaxed) {
                    return 0;
                }
                match self.survey.begin(tree) {
                    Begin::Done(output) => {
                        self.deliver(tree, output, crew);
                        1
                    }
                    Begin::Walk {
                        tree: held,
                        root,
                        place,
                        found,
                    } => {
                        let trunk = Arc::new(Trunk {
                            index: tree,
                            lane,
                            tree: held,
                            parts: Mutex::default(),
                            count: AtomicUsize::new(1),
                            left_out: Mutex::default(),
                            spoiled: AtomicBool::new(false),
                            error: Mutex::new(None),
                        });
                        let Frame { guard, entries } = root;
                        let branch = Branch {
                            guard,
                            id: 0,
                            trunk,
                            above: None,
                        };
                        self.read(branch, entries, place, found, crew)
                    }
                }
            }
            Task::Folder {
                path,
                expected,
                place,
                id,
                above,
            } => {
                let trunk = &above.trunk;
                if !over(trunk) {
                    match self.survey.open(&trunk.tree, &path, expected, &place) {
                        Opened::Folder(Frame { guard, entries }, found) => {
                            let branch = Branch {
                                guard,
                                id,
                                trunk: trunk.clone(),
                                above: Some(above),
                            };
                            return self.read(branch, entries, place, found, crew);
                        }
                        Opened::Skip(None) => (),
                        Opened::Skip(Some(found)) => trunk.keep(id, found, Vec::new()),
                        Opened::Lost(error) => trunk.spoil(error),
                    }
                }
                self.leave(above, crew);
                2
            }
            Task::Files { files, id, above } => {
                let trunk = &above.trunk;
                let count = files.len() as u64;
                if !over(trunk) {
                    match self.survey.files(&trunk.tree, files) {
                        Ok(found) => trunk.keep(id, found, Vec::new()),
                        Err(error) => trunk.fail(id, error),
                    }
                }
                self.leave(above, crew);
                count
            }
        }
    }
}

/// Everything kept from one tree, by number.
pub(crate) struct Parts<F>(Vec<Option<Part<F>>>);

pub(crate) enum Step<F> {
    /// A folder or a batch of files. What is inside a folder follows, up to
    /// the matching `Leave`.
    Enter(F),
    Leave,
}

impl<F> Parts<F> {
    /// Every part, in no particular order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &F> {
        self.0.iter().flatten().map(|part| &part.found)
    }

    /// Visit every part in the order that one thread would have.
    pub(crate) fn each(mut self, mut visit: impl FnMut(Step<F>)) {
        let mut enter = |id: usize, visit: &mut dyn FnMut(Step<F>)| {
            let part = self.0.get_mut(id)?.take()?;
            visit(Step::Enter(part.found));
            Some(part.inside.into_iter())
        };
        let mut open: Vec<_> = enter(0, &mut visit).into_iter().collect();
        while let Some(inside) = open.last_mut() {
            match inside.next() {
                Some(id) => open.extend(enter(id, &mut visit)),
                None => {
                    open.pop();
                    visit(Step::Leave);
                }
            }
        }
    }

    /// Everything that was kept, folder by folder.
    pub(crate) fn all(self, mut take: impl FnMut(F)) {
        self.each(|step| {
            if let Step::Enter(found) = step {
                take(found);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::threads::{Medium, with_threads};
    use std::{collections::BTreeSet, fs, time::Duration};

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(name: &str) -> Self {
            static ID: AtomicUsize = AtomicUsize::new(0);
            let path = std::env::temp_dir().join(format!(
                "spaceclarity-walk-{name}-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(crate::Core::platform::long_path(&path))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Lists names, and can be told to give up or to change something.
    #[derive(Default)]
    struct Names<const WHOLE: bool = true> {
        roots: Vec<PathBuf>,
        /// Refuse a folder with this name, or spoil its tree.
        skip: Option<&'static str>,
        lose: Option<&'static str>,
        /// Run when a folder with this name has been listed.
        after: Option<(&'static str, Box<dyn Fn(&Path) + Sync>)>,
        /// What one folder costs.
        pause: Duration,
        now: AtomicUsize,
        peak: AtomicUsize,
    }

    impl<const WHOLE: bool> Names<WHOLE> {
        fn is(path: &Path, name: Option<&str>) -> bool {
            name.is_some_and(|name| path.file_name().is_some_and(|leaf| leaf == name))
        }

        fn read(&self, cancel: &AtomicBool) -> Vec<Option<Option<Vec<String>>>> {
            let lanes = vec![0; self.roots.len()];
            walk(self, Plan::new(vec![Medium::Solid]), &lanes, cancel, |next| {
                lanes.iter().map(|_| next()).collect()
            })
        }
    }

    impl<const WHOLE: bool> Survey for Names<WHOLE> {
        type Tree = PathBuf;
        type Place = usize;
        type Found = Vec<String>;
        type Output = Option<Vec<String>>;
        const WHOLE: bool = WHOLE;

        fn begin(&self, tree: usize) -> Begin<Self> {
            let path = &self.roots[tree];
            match Frame::open(path, None) {
                Ok(root) => Begin::Walk {
                    tree: path.clone(),
                    root,
                    place: 0,
                    found: vec!["root".into()],
                },
                Err(_) => Begin::Done(None),
            }
        }

        fn open(
            &self,
            tree: &PathBuf,
            path: &Path,
            expected: Option<u64>,
            depth: &usize,
        ) -> Opened<Vec<String>> {
            let name = path.strip_prefix(tree).unwrap().to_string_lossy();
            assert_eq!(name.split(['/', '\\']).count(), *depth);
            if Self::is(path, self.skip) {
                return Opened::Skip(Some(vec![format!("skipped {name}")]));
            }
            if Self::is(path, self.lose) {
                return Opened::Lost(io::Error::other("fixture"));
            }
            match Frame::open(path, expected) {
                Ok(frame) => Opened::Folder(frame, vec![name.into_owned()]),
                Err(error) => Opened::Lost(error),
            }
        }

        fn list(
            &self,
            _: &PathBuf,
            folder: &mut Folder<'_, Self>,
            depth: &usize,
            found: &mut Vec<String>,
        ) -> io::Result<()> {
            let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(now, Ordering::SeqCst);
            std::thread::sleep(self.pause);
            loop {
                folder.go_on()?;
                match folder.next()? {
                    Some(Entry::Directory(path, id)) => folder.enter(path, id, depth + 1),
                    Some(file @ Entry::File(..)) => folder.check(file),
                    Some(Entry::Skipped) => found.push("?".into()),
                    None => break,
                }
            }
            if let Some((name, run)) = &self.after
                && Self::is(folder.path(), Some(name))
            {
                run(folder.path());
            }
            self.now.fetch_sub(1, Ordering::SeqCst);
            Ok(())
        }

        fn files(&self, tree: &PathBuf, files: Vec<Entry>) -> io::Result<Vec<String>> {
            assert!((1..=BATCH).contains(&files.len()));
            Ok(files
                .into_iter()
                .map(|file| match file {
                    Entry::File(path, ..) => {
                        path.strip_prefix(tree).unwrap().display().to_string()
                    }
                    _ => unreachable!(),
                })
                .collect())
        }

        fn finish(
            &self,
            index: usize,
            tree: &PathBuf,
            found: io::Result<Parts<Vec<String>>>,
        ) -> Option<Vec<String>> {
            assert_eq!(&self.roots[index], tree);
            let mut names = Vec::new();
            found.ok()?.all(|part| names.extend(part));
            Some(names)
        }
    }

    /// Folders and files at every level, and one folder with many files.
    fn grow(root: &Path, seed: u64) -> BTreeSet<String> {
        let mut names = BTreeSet::from(["root".to_owned()]);
        let mut number = seed;
        let mut next = |below: u64| {
            number = number.wrapping_mul(6364136223846793005).wrapping_add(1442);
            (number >> 33) % below
        };
        let mut folders = vec![PathBuf::new()];
        for i in 0..120 {
            let inside = folders[next(folders.len() as u64) as usize].clone();
            let folder = inside.join(format!("folder {i}"));
            fs::create_dir(root.join(&folder)).unwrap();
            names.insert(folder.display().to_string());
            folders.push(folder);
        }
        for i in 0..400 {
            let file = folders[next(folders.len() as u64) as usize].join(format!("file {i}"));
            fs::write(root.join(&file), b"x").unwrap();
            names.insert(file.display().to_string());
        }
        for i in 0..BATCH * 5 + 3 {
            let file = folders[1].join(format!("one of many {i}"));
            fs::write(root.join(&file), b"x").unwrap();
            names.insert(file.display().to_string());
        }
        names
    }

    #[test]
    fn any_number_of_threads_finds_everything_once_and_in_the_same_order() {
        let roots: Vec<_> = (0..4).map(|i| Fixture::new(&format!("tree{i}"))).collect();
        let expected: Vec<_> = (0..4).map(|i| grow(&roots[i].0, i as u64 + 1)).collect();
        let mut names = Names::<true> {
            roots: roots.iter().map(|root| root.0.clone()).collect(),
            ..Default::default()
        };
        // A tree that can't be opened has an output too.
        names.roots.insert(2, roots[0].0.join("missing"));
        let go = AtomicBool::new(false);
        let one = with_threads(1, || names.read(&go));
        assert_eq!(names.peak.swap(0, Ordering::SeqCst), 1);
        assert!(matches!(&one[2], Some(None)));
        for (output, expected) in one.iter().enumerate().filter(|(i, _)| *i != 2).zip(&expected) {
            let found = output.1.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(found.len(), expected.len());
            assert_eq!(&found.iter().cloned().collect::<BTreeSet<_>>(), expected);
        }
        for threads in [2, 5, 16] {
            for _ in 0..3 {
                assert_eq!(with_threads(threads, || names.read(&go)), one);
            }
        }
        // The usual number of threads, whatever this computer has.
        assert_eq!(names.read(&go), one);
    }

    #[test]
    fn a_folder_that_is_left_out_or_lost_never_holds_up_the_others() {
        let roots = [Fixture::new("skip"), Fixture::new("other")];
        for root in &roots {
            for name in ["a/b/c", "a/d", "e/f"] {
                fs::create_dir_all(root.0.join(name)).unwrap();
            }
            fs::write(root.0.join("a/b/c/deep"), b"x").unwrap();
        }
        fs::create_dir(roots[0].0.join("a/only here")).unwrap();
        let go = AtomicBool::new(false);
        let mut names = Names::<true> {
            roots: roots.iter().map(|root| root.0.clone()).collect(),
            skip: Some("b"),
            ..Default::default()
        };
        for threads in [1, 4] {
            let outputs = with_threads(threads, || names.read(&go));
            for output in outputs {
                let found = output.unwrap().unwrap();
                assert!(found.iter().any(|name| name.starts_with("skipped a")));
                assert!(!found.iter().any(|name| name.contains("deep")));
                assert!(found.iter().any(|name| name.ends_with('f')));
            }
        }
        names.skip = None;
        names.lose = Some("only here");
        for threads in [1, 4] {
            let outputs = with_threads(threads, || names.read(&go));
            assert_eq!(outputs[0], Some(None));
            assert_eq!(outputs[1].as_ref().unwrap().as_ref().unwrap().len(), 8);
        }
    }

    /// Replaces the folder two levels up once this one has been listed.
    fn replace(deepest: &Path) {
        let outer = deepest.parent().unwrap().parent().unwrap();
        // Windows refuses this while the folder is open.
        let done = fs::rename(outer, outer.with_file_name("moved")).is_ok();
        assert_eq!(done, cfg!(not(windows)));
        if done {
            fs::create_dir(outer).unwrap();
        }
    }

    fn replaced<const WHOLE: bool>(threads: usize) -> Option<Vec<String>> {
        let root = Fixture::new("replaced");
        fs::create_dir_all(root.0.join("outer/inner/deepest")).unwrap();
        fs::create_dir_all(root.0.join("beside")).unwrap();
        fs::write(root.0.join("beside/file"), b"x").unwrap();
        let names = Names::<WHOLE> {
            roots: vec![root.0.clone()],
            after: Some(("deepest", Box::new(replace))),
            ..Default::default()
        };
        let mut outputs = with_threads(threads, || names.read(&AtomicBool::new(false)));
        let mut found = outputs.remove(0).unwrap();
        if let Some(found) = &mut found {
            // The drive decides which folder is listed first.
            found.sort();
        }
        found
    }

    #[test]
    fn a_folder_replaced_while_it_is_read_is_never_used() {
        for threads in [1, 4] {
            let strict = replaced::<true>(threads);
            let rest = replaced::<false>(threads).unwrap();
            if cfg!(windows) {
                assert_eq!(strict.unwrap().len(), 6);
                assert_eq!(rest.len(), 6);
            } else {
                assert_eq!(strict, None);
                // Only the folder that moved is left out, with its contents.
                assert_eq!(rest, ["beside", "beside/file", "root"]);
            }
        }
    }

    #[test]
    fn a_cancelled_walk_ends_soon_and_returns_nothing() {
        let root = Fixture::new("cancel");
        for i in 0..200 {
            fs::create_dir_all(root.0.join(format!("{i}/inside"))).unwrap();
        }
        for threads in [1, 6] {
            let stop = AtomicBool::new(false);
            let names = Names::<true> {
                roots: vec![root.0.clone(), root.0.clone()],
                pause: Duration::from_millis(2),
                ..Default::default()
            };
            let outputs = std::thread::scope(|scope| {
                scope.spawn(|| {
                    std::thread::sleep(Duration::from_millis(30));
                    stop.store(true, Ordering::Relaxed);
                });
                with_threads(threads, || names.read(&stop))
            });
            assert_eq!(outputs.last(), Some(&None));
            // Cancelled before it began.
            assert_eq!(names.read(&stop), [None, None]);
        }
    }

    #[test]
    fn waiting_for_a_slow_drive_is_shared_between_the_threads() {
        let root = Fixture::new("slow");
        for i in 0..160 {
            fs::create_dir(root.0.join(format!("{i}"))).unwrap();
        }
        let time = |threads| {
            let names = Names::<true> {
                roots: vec![root.0.clone()],
                pause: Duration::from_millis(3),
                ..Default::default()
            };
            let start = std::time::Instant::now();
            let output = with_threads(threads, || names.read(&AtomicBool::new(false)));
            assert_eq!(output[0].as_ref().unwrap().as_ref().unwrap().len(), 161);
            (start.elapsed(), names.peak.into_inner())
        };
        let (one, _) = time(1);
        let (eight, together) = time(8);
        assert!(together > 4 && together <= 8, "{together}");
        assert!(eight * 2 < one, "{eight:?} {one:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_very_deep_tree_is_read_and_abandoned_without_running_out_of_stack() {
        let root = Fixture::new("deep");
        let mut path = root.0.clone();
        for _ in 0..400 {
            path.push("d");
            fs::create_dir(&path).unwrap();
        }
        let names = Names::<true> {
            roots: vec![root.0.clone()],
            ..Default::default()
        };
        for threads in [1, 4] {
            let output = with_threads(threads, || names.read(&AtomicBool::new(false)));
            assert_eq!(output[0].as_ref().unwrap().as_ref().unwrap().len(), 401);
        }
        // Thousands of folders, one inside the other, dropped at once.
        let trunk = Arc::new(Trunk::<Names> {
            index: 0,
            lane: 0,
            tree: root.0.clone(),
            parts: Mutex::default(),
            count: AtomicUsize::new(1),
            left_out: Mutex::default(),
            spoiled: AtomicBool::new(false),
            error: Mutex::new(None),
        });
        let mut above = None;
        for id in 0..200_000 {
            above = Some(Arc::new(Branch {
                guard: DirGuard::open_read(&root.0).unwrap(),
                id,
                trunk: trunk.clone(),
                above,
            }));
        }
        std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || drop(above))
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(Arc::strong_count(&trunk), 1);
    }
}
