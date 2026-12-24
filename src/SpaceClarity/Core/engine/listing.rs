//! List every file in some folders and in the folders inside them. Links are
//! not followed, and nothing is opened but the folders.
use super::*;
use crate::Core::{
    spacemap::{
        DirGuard, LINK,
        walk::{self, Begin, Folder, Opened, Parts, Survey},
    },
    threads::{Lanes, Plan},
};
use std::sync::atomic::AtomicU64;

/// Which files to list.
pub(super) struct Wanted<'a> {
    pub(super) folders: &'a [PathBuf],
    /// The smallest file. Empty ones are never listed.
    pub(super) least: u64,
    /// Folders to leave out, with everything inside them.
    pub(super) skip: &'a (dyn Fn(&Path) -> bool + Sync),
}

pub(super) struct Listing {
    /// The files of each folder, in the order of the folders.
    pub(super) trees: Vec<Vec<ScanEntry>>,
    /// The drive that each folder is on, for `lanes`.
    pub(super) drives: Vec<usize>,
    pub(super) lanes: Lanes,
    /// Files and folders that couldn't be read.
    pub(super) missed: u64,
}

struct Lister<'a> {
    wanted: &'a Wanted<'a>,
    /// Counts every file, also the ones that aren't wanted.
    seen: &'a AtomicU64,
    missed: AtomicU64,
}

impl Lister<'_> {
    fn miss(&self) {
        self.missed.fetch_add(1, Ordering::Relaxed);
    }
}

impl Survey for Lister<'_> {
    type Tree = Vec<DirGuard>;
    type Place = ();
    type Found = Vec<ScanEntry>;
    type Output = Vec<ScanEntry>;
    const WHOLE: bool = false;

    fn begin(&self, tree: usize) -> Begin<Self> {
        let path = &self.wanted.folders[tree];
        match hold_read_directories(path).and_then(|held| Ok((held, Frame::open(path, None)?))) {
            Ok((tree, root)) => Begin::Walk {
                tree,
                root,
                place: (),
                found: Vec::new(),
            },
            Err(_) => {
                self.miss();
                Begin::Done(Vec::new())
            }
        }
    }

    fn open(
        &self,
        _: &Self::Tree,
        path: &Path,
        expected: Option<u64>,
        _: &(),
    ) -> Opened<Self::Found> {
        match Frame::open(path, expected) {
            Ok(frame) => Opened::Folder(frame, Vec::new()),
            Err(_) => {
                self.miss();
                Opened::Skip(None)
            }
        }
    }

    fn list(
        &self,
        _: &Self::Tree,
        folder: &mut Folder<'_, Self>,
        _: &(),
        found: &mut Self::Found,
    ) -> io::Result<()> {
        let mut seen = 0;
        let result = loop {
            if let Err(e) = folder.go_on() {
                break Err(e);
            }
            let entry = folder.next_inventory(|_, reason, _| {
                if reason != LINK {
                    self.miss();
                }
            });
            match entry {
                Ok(None) => break Ok(()),
                Ok(Some(ScanEntry::Skipped)) => (),
                Ok(Some(ScanEntry::Directory(path, expected))) => {
                    if !regular_absolute(&path) {
                        self.miss();
                    } else if !(self.wanted.skip)(&path) {
                        folder.enter(path, expected, ());
                    }
                }
                Ok(Some(ScanEntry::File(path, bytes, id, modified))) => {
                    seen += 1;
                    if bytes >= self.wanted.least.max(1) {
                        found.push(ScanEntry::File(path, bytes, id, modified));
                    }
                }
                Err(e) => {
                    self.miss();
                    break Err(e);
                }
            }
        };
        self.seen.fetch_add(seen, Ordering::Relaxed);
        result
    }

    fn files(&self, _: &Self::Tree, _: Vec<ScanEntry>) -> io::Result<Self::Found> {
        unreachable!("files are read once all of them are known")
    }

    fn finish(
        &self,
        _: usize,
        _: &Self::Tree,
        found: io::Result<Parts<Self::Found>>,
    ) -> Vec<ScanEntry> {
        let mut files = Vec::new();
        if let Ok(parts) = found {
            parts.all(|found| files.extend(found));
        }
        files
    }
}

/// List the files that are wanted. `None` if it was cancelled.
pub(super) fn list(wanted: &Wanted, seen: &AtomicU64, cancel: &AtomicBool) -> Option<Listing> {
    let lister = Lister {
        wanted,
        seen,
        missed: AtomicU64::new(0),
    };
    let mut lanes = Lanes::default();
    let drives: Vec<_> = wanted
        .folders
        .iter()
        .map(|path| lanes.drive(path))
        .collect();
    let plan = Plan::new(lanes.media.clone());
    let trees = walk::walk(&lister, plan, &drives, cancel, |next| {
        drives
            .iter()
            .map(|_| next().unwrap_or_default())
            .collect::<Vec<_>>()
    });
    (!stopped(cancel)).then(|| Listing {
        trees,
        drives,
        lanes,
        missed: lister.missed.into_inner(),
    })
}
