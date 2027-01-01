//! List every file in some folders and in the folders inside them. Links are
//! not followed, and nothing is opened but the folders.
use super::*;
use crate::Core::{
    spacemap::{
        DirGuard, LINK,
        walk::{self, Begin, Folder, Opened, Parts, Step, Survey},
    },
    threads::{Lanes, Plan},
};
use duplicates::Digest;
use std::{
    ffi::{OsStr, OsString},
    sync::atomic::AtomicU64,
};

/// Which files to list.
pub(super) struct Wanted<'a> {
    pub(super) folders: &'a [PathBuf],
    /// The smallest file. Empty ones are only listed if this is zero.
    pub(super) least: u64,
    /// Whether to tell which folders have the same names and sizes in them.
    pub(super) shapes: bool,
    /// List the folders that can't go to the Recycle Bin.
    pub(super) movable: Option<&'a ProtectedDirectories>,
    /// Folders to leave out, with everything inside them.
    pub(super) skip: &'a (dyn Fn(&Path) -> bool + Sync),
}

/// A folder that could be read completely. Those with the same key have the
/// same names in them, with the same sizes, and so do the folders inside.
pub(super) struct Shape {
    pub(super) path: PathBuf,
    pub(super) key: u128,
    pub(super) bytes: u64,
    pub(super) files: u64,
}

pub(super) struct Listing {
    /// The files of each folder, in the order of the folders.
    pub(super) trees: Vec<Vec<ScanEntry>>,
    /// Folders inside them with at least as much in them as a wanted file.
    pub(super) shapes: Vec<Shape>,
    /// Folders that can't go to the Recycle Bin.
    pub(super) fixed: Vec<PathBuf>,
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

    /// Begin with a folder.
    fn part(&self, path: &Path) -> Part {
        let movable = |protected| whole::movable(path, protected);
        Part {
            path: path.to_owned(),
            fixed: !self.wanted.movable.is_none_or(movable),
            ..Part::default()
        }
    }
}

/// What is directly in one folder.
#[derive(Default)]
pub(super) struct Part {
    path: PathBuf,
    /// The files that are wanted.
    files: Vec<ScanEntry>,
    names: Digest,
    bytes: u64,
    count: u64,
    /// Folders that the walk goes into.
    inside: usize,
    /// Something in it was left out, or couldn't be read.
    partial: bool,
    /// The folder can't go to the Recycle Bin.
    fixed: bool,
}

/// A folder while the ones inside it are added up.
struct Open {
    part: Part,
    folders: Vec<(OsString, u128)>,
}

impl Open {
    fn close(mut self) -> (Shape, bool) {
        let whole = !self.part.partial && self.folders.len() == self.part.inside;
        self.folders.sort_unstable();
        let mut data = Vec::new();
        for (name, key) in &self.folders {
            named(&mut data, name, 1);
            data.extend(key.to_le_bytes());
        }
        // The names of files and of folders are apart, also if they are equal.
        let mut all = Digest::default();
        all.add(&self.part.names.finish().to_le_bytes());
        all.add(&data);
        let shape = Shape {
            path: self.part.path,
            key: all.finish(),
            bytes: self.part.bytes,
            files: self.part.count,
        };
        (shape, whole)
    }
}

/// Append a name in a way that no other names can lead to the same bytes.
fn named(data: &mut Vec<u8>, name: &OsStr, value: u64) {
    let name = name.as_encoded_bytes();
    data.extend((name.len() as u64).to_le_bytes());
    data.extend(name);
    data.extend(value.to_le_bytes());
}

impl Survey for Lister<'_> {
    type Tree = Vec<DirGuard>;
    type Place = ();
    type Found = Part;
    type Output = (Vec<ScanEntry>, Vec<Shape>, Vec<PathBuf>);
    const WHOLE: bool = false;

    fn begin(&self, tree: usize) -> Begin<Self> {
        let path = &self.wanted.folders[tree];
        match hold_read_directories(path).and_then(|held| Ok((held, Frame::open(path, None)?))) {
            Ok((tree, root)) => Begin::Walk {
                tree,
                root,
                place: (),
                found: self.part(path),
            },
            Err(_) => {
                self.miss();
                Begin::Done(Default::default())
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
            Ok(frame) => Opened::Folder(frame, self.part(path)),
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
        let mut names = Vec::new();
        let result = loop {
            if let Err(e) = folder.go_on() {
                break Err(e);
            }
            let partial = &mut found.partial;
            let entry = folder.next_inventory(|_, reason, _| {
                *partial = true;
                if reason != LINK {
                    self.miss();
                }
            });
            match entry {
                Ok(None) => break Ok(()),
                Ok(Some(ScanEntry::Skipped)) => found.partial = true,
                Ok(Some(ScanEntry::Directory(path, expected))) => {
                    if !regular_absolute(&path) {
                        found.partial = true;
                        self.miss();
                    } else if (self.wanted.skip)(&path) {
                        found.partial = true;
                    } else {
                        found.inside += 1;
                        folder.enter(path, expected, ());
                    }
                }
                Ok(Some(ScanEntry::File(path, bytes, id, modified))) => {
                    seen += 1;
                    found.bytes = found.bytes.saturating_add(bytes);
                    if self.wanted.shapes {
                        names.push((path.file_name().unwrap_or_default().to_owned(), bytes));
                    }
                    if bytes >= self.wanted.least {
                        found.files.push(ScanEntry::File(path, bytes, id, modified));
                    }
                }
                Err(e) => {
                    self.miss();
                    break Err(e);
                }
            }
        };
        self.seen.fetch_add(seen, Ordering::Relaxed);
        found.count = seen;
        names.sort_unstable();
        let mut data = Vec::new();
        for (name, bytes) in &names {
            named(&mut data, name, *bytes);
        }
        found.names.add(&data);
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
    ) -> Self::Output {
        let (mut files, mut shapes, mut fixed) = (Vec::new(), Vec::new(), Vec::new());
        let Ok(parts) = found else {
            return (files, shapes, fixed);
        };
        let mut open: Vec<Open> = Vec::new();
        parts.each(|step| match step {
            Step::Enter(mut part) => {
                files.append(&mut part.files);
                fixed.extend(part.fixed.then(|| part.path.clone()));
                open.push(Open {
                    part,
                    folders: Vec::new(),
                });
            }
            Step::Leave => {
                // The folder that was chosen isn't a copy of anything.
                let (Some(folder), Some(above)) = (open.pop(), open.last_mut()) else {
                    return;
                };
                let (shape, whole) = folder.close();
                above.part.bytes = above.part.bytes.saturating_add(shape.bytes);
                above.part.count += shape.files;
                if whole {
                    let name = shape.path.file_name().unwrap_or_default();
                    above.folders.push((name.to_owned(), shape.key));
                    if self.wanted.shapes
                        && shape.files > 0
                        && shape.bytes >= self.wanted.least.max(1)
                    {
                        shapes.push(shape);
                    }
                }
            }
        });
        (files, shapes, fixed)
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
    let found = walk::walk(&lister, plan, &drives, cancel, |next| {
        drives
            .iter()
            .map(|_| next().unwrap_or_default())
            .collect::<Vec<_>>()
    });
    let (mut trees, mut shapes, mut fixed) = (Vec::new(), Vec::new(), Vec::new());
    for (files, more, folders) in found {
        trees.push(files);
        shapes.extend(more);
        fixed.extend(folders);
    }
    (!stopped(cancel)).then(|| Listing {
        trees,
        shapes,
        fixed,
        drives,
        lanes,
        missed: lister.missed.into_inner(),
    })
}
