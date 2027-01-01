//! A failed recycle is never permission to delete. The one exception requires
//! a distinct Shell size-limit result and the user's consent for that item.
use super::*;
use crate::Core::{
    spacemap::walk::{self, Begin, Folder, Opened, Parts, Survey},
    threads::{Lanes, Plan},
};
use std::sync::atomic::AtomicUsize;

pub(super) type Verify = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Destination {
    Recycled,
    ConfirmedPermanent,
}

pub(super) fn request(
    cancel: &AtomicBool,
    attempt: impl FnOnce() -> io::Result<()>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> io::Result<Destination> {
    if stopped(cancel) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    match attempt() {
        Ok(()) => Ok(Destination::Recycled),
        Err(error) => {
            if !platform::recycle_too_large(&error) || stopped(cancel) || !ask(&error) {
                return Err(error);
            }
            if stopped(cancel) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(Destination::ConfirmedPermanent)
        }
    }
}

/// Why an item that somebody chose is still there.
pub(super) fn failure(error: &io::Error, cancel: &AtomicBool) -> Explanation {
    if stopped(cancel) {
        CANCELLED
    } else if platform::recycle_too_large(error) {
        (
            "The item was too large for the Recycle Bin.",
            "Nothing was deleted. Scan again to review your options.",
        )
    } else {
        file_failure(error)
    }
}

/// Both attempts use independently opened file handles. The file may be
/// replaced while the size-limit dialog is visible, even on the same volume.
pub(super) fn download(
    rule: &Rule,
    entry: &Entry,
    cancel: &AtomicBool,
    attempt: impl FnOnce() -> io::Result<()>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> io::Result<Destination> {
    let covered = match rule.action {
        Action::OwnFiles => catalog::accepts_custom(rule, &entry.path),
        action => action.is_download() && rule.path == entry.path,
    };
    if !covered || entry.stamp.directory {
        return Err(changed());
    }
    let destination = request(cancel, attempt, ask)?;
    if destination == Destination::ConfirmedPermanent {
        inspect_live(rule, entry, false, false)?;
    }
    Ok(destination)
}

/// Compares a folder with its review. The regular inventory reader permits
/// sharing. Each child is probed using recycle access as well, to reject
/// locked files and active writers.
struct Recheck<'a> {
    path: &'a Path,
    mode: Walk<'a>,
    /// The Shell is about to move the folder and may hold it open.
    shell: bool,
    reviewed: HashMap<&'a Path, &'a Stamp>,
    same: AtomicUsize,
    cancel: &'a AtomicBool,
}

impl Recheck<'_> {
    fn same(&self, path: &Path, stamp: &Stamp) -> bool {
        let access = if matches!(self.mode, Walk::Whole(_)) {
            Access::Along
        } else {
            Access::Recycle
        };
        let same = self.reviewed.get(path) == Some(&stamp)
            && open(path, access).is_ok_and(|(_, current)| current == *stamp);
        self.same.fetch_add(usize::from(same), Ordering::Relaxed);
        same
    }
}

impl Survey for Recheck<'_> {
    type Tree = ();
    type Place = ();
    type Found = ();
    type Output = bool;

    fn begin(&self, _: usize) -> Begin<Self> {
        let frame = if self.shell {
            Frame::open_recycle_root(self.path)
        } else {
            Frame::open(self.path, None)
        };
        match frame {
            Ok(root) => Begin::Walk {
                tree: (),
                root,
                place: (),
                found: (),
            },
            Err(_) => Begin::Done(false),
        }
    }

    fn open(&self, _: &(), path: &Path, expected: Option<u64>, _: &()) -> Opened<()> {
        match self.mode.folder(path, expected, None) {
            Some((frame, stamp)) if self.same(path, &stamp) => Opened::Folder(frame, ()),
            _ => Opened::Lost(changed()),
        }
    }

    fn list(
        &self,
        _: &(),
        folder: &mut Folder<'_, Self>,
        _: &(),
        _: &mut (),
    ) -> io::Result<()> {
        loop {
            folder.go_on()?;
            match folder.next()? {
                None => return Ok(()),
                Some(ScanEntry::Skipped) => return Err(changed()),
                Some(ScanEntry::Directory(path, expected)) => folder.enter(path, expected, ()),
                Some(file) => folder.check(file),
            }
        }
    }

    fn files(&self, _: &(), files: Vec<ScanEntry>) -> io::Result<()> {
        for file in files {
            let same = !stopped(self.cancel)
                && self.mode.file(&file, None).is_some_and(|(_handle, stamp)| {
                    matches!(&file, ScanEntry::File(path, ..) if self.same(path, &stamp))
                });
            if !same {
                return Err(changed());
            }
        }
        Ok(())
    }

    fn finish(&self, _: usize, _: &(), found: io::Result<Parts<()>>) -> bool {
        found.is_ok() && self.same.load(Ordering::Relaxed) == self.reviewed.len()
    }
}

fn unchanged(review: &Review, cancel: &AtomicBool, shell: bool) -> bool {
    let Review::Files {
        reviewed,
        protected,
        root,
        entries,
        dirs,
        ..
    } = review
    else {
        return false;
    };
    let contents = Contents {
        path: &reviewed.path,
        root,
        files: entries,
        folders: dirs,
        mode: Walk::Leftover(protected, reviewed.min_age_days),
    };
    reviewed.leftover_target() && contents.unchanged(cancel, shell)
}

/// Everything that was read in a folder which goes to the Recycle Bin as one
/// item.
pub(super) struct Contents<'a> {
    pub(super) path: &'a Path,
    pub(super) root: &'a Stamp,
    pub(super) files: &'a [Entry],
    pub(super) folders: &'a [Entry],
    pub(super) mode: Walk<'a>,
}

impl Contents<'_> {
    /// Check the entire reviewed namespace, including empty directories. A
    /// matching total, directory timestamp or file identity alone is insufficient.
    pub(super) fn unchanged(&self, cancel: &AtomicBool, shell: bool) -> bool {
        let (path, root) = (self.path, self.root);
        let (entries, dirs) = (self.files, self.folders);
        let root_matches =
            || open(path, Access::Inventory).is_ok_and(|(_, current)| current == *root);
        if stopped(cancel) || !root_matches() {
            return false;
        }
        let recheck = Recheck {
            path,
            mode: self.mode,
            shell,
            reviewed: entries
                .iter()
                .chain(dirs)
                .map(|e| (e.path.as_path(), &e.stamp))
                .collect(),
            same: AtomicUsize::new(0),
            cancel,
        };
        if recheck.reviewed.len() != entries.len() + dirs.len() || entries.is_empty() {
            return false;
        }
        let mut lanes = Lanes::default();
        let lane = lanes.drive(path);
        let same = walk::walk(&recheck, Plan::new(lanes.media), &[lane], cancel, |next| {
            next() == Some(true)
        });
        same && root_matches() && !stopped(cancel)
    }
}

/// Caller holds the root's parent chain for the entire operation. Only the
/// reviewed root is passed to Windows and it gets one normal Restore entry.
pub(super) fn folder(
    row: &Finding,
    cancel: &Arc<AtomicBool>,
    transfer: impl FnOnce(&Path, &fs::File, Verify) -> io::Result<()>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> io::Result<Destination> {
    let Review::Files {
        reviewed,
        root,
        entries,
        ..
    } = &*row.review
    else {
        return Err(changed());
    };
    let path = &reviewed.path;
    if !reviewed.leftover_target()
        || rule_key(reviewed) != rule_key(&row.rule)
        || row.files != entries.len() as u64
        || row.bytes
            != entries
                .iter()
                .fold(0u64, |sum, e| sum.saturating_add(e.stamp.bytes))
    {
        return Err(changed());
    }
    let (handle, current) = open(path, Access::Recycle)?;
    if current != *root
        || !current.directory
        || !current.cleanup_allowed()
        || !unchanged(&row.review, cancel, false)
    {
        return Err(changed());
    }
    let review = Arc::clone(&row.review);
    // Shell callbacks own their data. They never capture a borrowed UI or
    // worker pointer. The final rewalk happens immediately before the move.
    let token = Arc::clone(cancel);
    let verify: Verify = Arc::new(move || {
        catalog::with_user_access(|| unchanged(&review, &token, true)).unwrap_or(false)
    });
    let destination = request(cancel, || transfer(path, &handle, verify), ask)?;
    if destination == Destination::ConfirmedPermanent && !unchanged(&row.review, cancel, false) {
        return Err(changed());
    }
    Ok(destination)
}
