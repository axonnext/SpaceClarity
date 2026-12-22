//! Look through the folders that discovery has to read in full, on several
//! threads. Every entry is compared with the folder's own listing first, so a
//! path that now names something else is never taken for it.
use super::*;
use crate::Core::{
    engine::fs_guard::enumerated_metadata,
    spacemap::{
        DirGuard, Entry, Frame, revalidate_read_directories,
        walk::{self, Begin, Folder, Opened, Parts, Survey},
    },
    threads::{Lanes, Plan},
};
use std::io;

fn unusable() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

/// App folders that nothing has changed for a long time.
struct Old<'a> {
    paths: &'a [PathBuf],
    now: SystemTime,
    stop: &'a AtomicBool,
}

/// The newest change and the size of the files, in one folder or batch.
struct Age {
    newest: SystemTime,
    bytes: u64,
}

impl Old<'_> {
    /// `None` for an entry that rules out its whole tree.
    fn age(&self, entry: &Entry, bytes: u64) -> Option<Age> {
        let m = enumerated_metadata(entry).ok()?;
        let newest = m.modified().ok()?;
        (!is_system(&m) && age_ok(newest, self.now, LEFTOVER_DAYS)).then_some(Age { newest, bytes })
    }

    fn root(&self, path: &Path) -> Option<Begin<Self>> {
        let parents = hold(path)?;
        let root = fs::symlink_metadata(path).ok()?;
        let newest = root.modified().ok()?;
        if !root.is_dir()
            || is_link(&root)
            || is_system(&root)
            || !age_ok(newest, self.now, LEFTOVER_DAYS)
        {
            return None;
        }
        Some(Begin::Walk {
            tree: parents,
            root: Frame::open(path, None).ok()?,
            place: (),
            found: Age { newest, bytes: 0 },
        })
    }
}

impl Survey for Old<'_> {
    type Tree = Vec<DirGuard>;
    type Place = ();
    type Found = Age;
    type Output = Option<u64>;

    fn begin(&self, tree: usize) -> Begin<Self> {
        self.root(&self.paths[tree]).unwrap_or(Begin::Done(None))
    }

    fn open(&self, _: &Self::Tree, path: &Path, expected: Option<u64>, _: &()) -> Opened<Age> {
        let entry = Entry::Directory(path.to_owned(), expected);
        let opened = self
            .age(&entry, 0)
            .ok_or_else(unusable)
            .and_then(|age| Frame::open(path, expected).map(|frame| (frame, age)));
        match opened {
            Ok((frame, age)) => Opened::Folder(frame, age),
            Err(e) => Opened::Lost(e),
        }
    }

    fn list(
        &self,
        _: &Self::Tree,
        folder: &mut Folder<'_, Self>,
        _: &(),
        _: &mut Age,
    ) -> io::Result<()> {
        loop {
            folder.go_on()?;
            match folder.next()? {
                None => return Ok(()),
                Some(Entry::Directory(path, expected)) => folder.enter(path, expected, ()),
                Some(file @ Entry::File(..)) => folder.check(file),
                Some(Entry::Skipped) => return Err(unusable()),
            }
        }
    }

    fn files(&self, _: &Self::Tree, files: Vec<Entry>) -> io::Result<Age> {
        let mut sum = Age {
            newest: SystemTime::UNIX_EPOCH,
            bytes: 0,
        };
        for file in &files {
            let Entry::File(_, bytes, ..) = file else {
                return Err(unusable());
            };
            if cancelled(self.stop) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            sum.add(&self.age(file, *bytes).ok_or_else(unusable)?)
                .ok_or_else(unusable)?;
        }
        Ok(sum)
    }

    fn finish(
        &self,
        _: usize,
        parents: &Self::Tree,
        found: io::Result<Parts<Age>>,
    ) -> Option<u64> {
        let mut sum = Age {
            newest: SystemTime::UNIX_EPOCH,
            bytes: 0,
        };
        for part in found.ok()?.iter() {
            sum.add(part)?;
        }
        revalidate_read_directories(parents).ok()?;
        (sum.bytes >= LEFTOVER_BYTES)
            .then_some(self.now.duration_since(sum.newest).ok()?.as_secs() / DAY)
    }
}

impl Age {
    fn add(&mut self, more: &Self) -> Option<()> {
        self.newest = self.newest.max(more.newest);
        self.bytes = self.bytes.checked_add(more.bytes)?;
        Some(())
    }
}

/// How many days ago anything last changed in each folder, including the
/// folder itself and everything below it. `None` if that is too recent, if
/// the files are too small, or if a skipped, linked, special or replaced entry
/// leaves the answer open.
pub(super) fn old_trees(
    paths: &[PathBuf],
    now: SystemTime,
    stop: &AtomicBool,
) -> Vec<Option<u64>> {
    let mut lanes = Lanes::default();
    let places: Vec<_> = paths.iter().map(|path| lanes.drive(path)).collect();
    let old = Old { paths, now, stop };
    walk::walk(&old, Plan::new(lanes.media), &places, stop, |next| {
        paths.iter().map(|_| next().flatten()).collect()
    })
}

/// A file in Downloads that nobody has used for a while.
pub(super) struct Unused {
    pub(super) path: PathBuf,
    pub(super) installer: bool,
    pub(super) days: u64,
}

struct Downloads<'a> {
    root: &'a Path,
    now: SystemTime,
    stop: &'a AtomicBool,
}

impl Downloads<'_> {
    /// Subfolders can contain unpacked applications. Keep installer
    /// extensions out of both lists below Downloads.
    fn wanted(&self, path: &Path, bytes: u64) -> bool {
        if installer(path) {
            path.parent() == Some(self.root)
        } else {
            bytes >= LARGE_DOWNLOAD
        }
    }

    fn unused(&self, entry: &Entry) -> Option<Unused> {
        let Entry::File(path, ..) = entry else {
            return None;
        };
        let m = enumerated_metadata(entry).ok()?;
        let installer = installer(path);
        if is_system(&m) || (!installer && m.len() < LARGE_DOWNLOAD) {
            return None;
        }
        // The later of the file's creation and last change on this PC. A
        // copy or an edit restarts it, so it isn't a download date.
        let mut touched = m.created().ok()?.max(m.modified().ok()?);
        if !installer {
            touched = touched.max(m.accessed().ok()?);
        }
        let days = self.now.duration_since(touched).ok()?.as_secs() / DAY;
        (days >= if installer { INSTALLER_DAYS } else { DOWNLOAD_DAYS }).then(|| Unused {
            path: path.clone(),
            installer,
            days,
        })
    }
}

impl Survey for Downloads<'_> {
    type Tree = Vec<DirGuard>;
    type Place = ();
    type Found = Vec<Unused>;
    type Output = Vec<Unused>;

    /// A folder that changed takes only its own files off the list.
    const WHOLE: bool = false;

    fn begin(&self, _: usize) -> Begin<Self> {
        // Each folder that is read keeps its own guard, which shares the
        // folder with ordinary readers and writers.
        match (hold(self.root), Frame::open(self.root, None)) {
            (Some(parents), Ok(root)) => Begin::Walk {
                tree: parents,
                root,
                place: (),
                found: Vec::new(),
            },
            _ => Begin::Done(Vec::new()),
        }
    }

    fn open(
        &self,
        _: &Self::Tree,
        path: &Path,
        expected: Option<u64>,
        _: &(),
    ) -> Opened<Vec<Unused>> {
        let entry = Entry::Directory(path.to_owned(), expected);
        if !crate::Core::engine::fs_guard::regular_absolute(path) {
            return Opened::Skip(None);
        }
        match Frame::open(path, expected) {
            Ok(frame) if enumerated_metadata(&entry).is_ok_and(|m| !is_system(&m)) => {
                Opened::Folder(frame, Vec::new())
            }
            _ => Opened::Skip(None),
        }
    }

    fn list(
        &self,
        _: &Self::Tree,
        folder: &mut Folder<'_, Self>,
        _: &(),
        _: &mut Vec<Unused>,
    ) -> io::Result<()> {
        loop {
            folder.go_on()?;
            match folder.next()? {
                None => return Ok(()),
                Some(Entry::Skipped) => (),
                Some(Entry::Directory(path, expected)) => folder.enter(path, expected, ()),
                Some(Entry::File(path, bytes, ..)) if !self.wanted(&path, bytes) => (),
                Some(file) => folder.check(file),
            }
        }
    }

    fn files(&self, _: &Self::Tree, files: Vec<Entry>) -> io::Result<Vec<Unused>> {
        Ok(files
            .iter()
            .take_while(|_| !cancelled(self.stop))
            .filter_map(|file| self.unused(file))
            .collect())
    }

    fn finish(
        &self,
        _: usize,
        parents: &Self::Tree,
        found: io::Result<Parts<Vec<Unused>>>,
    ) -> Vec<Unused> {
        let mut files = Vec::new();
        if let Ok(found) = found
            && revalidate_read_directories(parents).is_ok()
        {
            found.all(|part| files.extend(part));
        }
        files
    }
}

/// Installers directly in Downloads, and large files anywhere below it.
pub(super) fn downloads(root: &Path, now: SystemTime, stop: &AtomicBool) -> Vec<Unused> {
    let mut lanes = Lanes::default();
    let lane = lanes.drive(root);
    let downloads = Downloads { root, now, stop };
    walk::walk(&downloads, Plan::new(lanes.media), &[lane], stop, |next| {
        next().unwrap_or_default()
    })
}
