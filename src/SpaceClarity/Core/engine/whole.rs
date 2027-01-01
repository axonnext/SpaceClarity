//! What goes to the Recycle Bin because somebody chose it: a file, or a folder
//! as one item. Everything in a folder is read first, and once more right
//! before Windows moves it, so nothing goes along that wasn't there.
use super::*;
use crate::Core::{
    spacemap::walk::{self, Begin, Folder, Opened, Parts, Survey},
    threads::{Lanes, Plan},
};
use catalog::guarded::Guarded;
use recycling::{Contents, Verify, request};

/// Moves a folder to the Recycle Bin. The last argument checks it once more.
pub(super) type Transfer<'a> = &'a dyn Fn(&Path, &fs::File, Verify) -> io::Result<()>;

/// Whether a folder can go to the Recycle Bin, as far as the folder itself
/// tells. What is in it isn't looked at.
pub(super) fn movable(path: &Path, protected: &ProtectedDirectories) -> bool {
    open(path, Access::Inventory)
        .is_ok_and(|(_, stamp)| stamp.directory && Walk::Whole(protected).allows(path, &stamp))
}

/// A folder and everything in it, as it was read.
pub(super) struct Whole {
    path: PathBuf,
    root: Stamp,
    files: Vec<Entry>,
    folders: Vec<Entry>,
    protected: Arc<ProtectedDirectories>,
}

/// What became of an item.
pub(super) enum Retired {
    Recycled {
        files: u64,
        bytes: u64,
    },
    /// It didn't fit in the Recycle Bin, and somebody agreed to this. Files
    /// that couldn't be deleted are still there.
    Deleted {
        gone: Vec<PathBuf>,
        bytes: u64,
        kept: Vec<(PathBuf, Explanation)>,
    },
}

impl Retired {
    /// Add it to the results. `gone` gets what is no longer in its place.
    pub(super) fn record(self, path: &Path, out: &mut Outcome, gone: &mut HashSet<PathBuf>) {
        match self {
            Self::Recycled { files, bytes } => {
                out.removed += files;
                out.recycled_files += files;
                out.recycled_bytes = out.recycled_bytes.saturating_add(bytes);
                gone.insert(path.to_owned());
            }
            Self::Deleted {
                gone: files,
                bytes,
                kept,
            } => {
                out.removed += files.len() as u64;
                out.bytes = out.bytes.saturating_add(bytes);
                if kept.is_empty() {
                    gone.insert(path.to_owned());
                } else {
                    gone.extend(files);
                }
                for (path, explanation) in kept {
                    out.skip(path.to_string_lossy().into_owned(), explanation);
                }
            }
        }
    }
}

/// Move a file to the Recycle Bin. If it doesn't fit there, `ask` decides
/// whether it is deleted instead. The caller holds the folder it is in.
pub(super) fn retire_file(
    path: &Path,
    file: &fs::File,
    now: &Stamp,
    cancel: &AtomicBool,
    transfer: impl FnOnce(&Path, &fs::File) -> io::Result<()>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> io::Result<Retired> {
    let (files, bytes) = (1, now.bytes);
    if request(cancel, || transfer(path, file), ask)? == Destination::Recycled {
        return Ok(Retired::Recycled { files, bytes });
    }
    // The handle of the caller still keeps the file as it is.
    let (file, again) = open(path, Access::Delete)?;
    if again != *now {
        return Err(changed());
    }
    fs_guard::remove(&file, path, false)?;
    Ok(Retired::Deleted {
        gone: vec![path.to_owned()],
        bytes,
        kept: Vec::new(),
    })
}

impl Whole {
    /// Read a folder, and make sure that it is the one that was found if that
    /// is known. The caller holds the one it is in. Fails if there is
    /// anything in it that can't go along.
    pub(super) fn read(
        path: &Path,
        expected: Option<&Identity>,
        cancel: &AtomicBool,
    ) -> io::Result<(fs::File, Self)> {
        let protected = protected_directories()?;
        let (handle, root) = open(path, Access::Along)?;
        if !root.directory
            || expected.is_some_and(|expected| root.id != *expected)
            || !Walk::Whole(&protected).allows(path, &root)
            || Guarded::new().keep(&path.to_string_lossy(), true)
        {
            return Err(changed());
        }
        let reader = Reader {
            path,
            mode: Walk::Whole(&protected),
            cancel,
        };
        let mut lanes = Lanes::default();
        let lane = lanes.drive(path);
        let found = walk::walk(&reader, Plan::new(lanes.media), &[lane], cancel, |next| {
            next()
        });
        let (files, folders) = found.ok_or(io::ErrorKind::Interrupted)??;
        let whole = Self {
            path: path.to_owned(),
            root,
            files,
            folders,
            protected: Arc::new(protected),
        };
        Ok((handle, whole))
    }

    pub(super) fn files(&self) -> &[Entry] {
        &self.files
    }

    pub(super) fn bytes(&self) -> u64 {
        let sizes = self.files.iter().map(|file| file.stamp.bytes);
        sizes.fold(0, u64::saturating_add)
    }

    /// Whether everything is still as it was read. `shell` is for the moment
    /// when Windows is about to move the folder and may hold it open.
    fn unchanged(&self, cancel: &AtomicBool, shell: bool) -> bool {
        let contents = Contents {
            path: &self.path,
            root: &self.root,
            files: &self.files,
            folders: &self.folders,
            mode: Walk::Whole(&self.protected),
        };
        contents.unchanged(cancel, shell)
    }

    /// Move the folder to the Recycle Bin. If it doesn't fit there, `ask`
    /// decides whether it is deleted instead. `pins` hold the folder that it
    /// is in.
    pub(super) fn retire(
        self,
        handle: fs::File,
        pins: &CleanupPins<'_>,
        (cancel, progress): (&Arc<AtomicBool>, &Progress),
        transfer: Transfer<'_>,
        ask: impl FnOnce(&io::Error) -> bool,
    ) -> io::Result<Retired> {
        if !self.unchanged(cancel, false) {
            return Err(changed());
        }
        // Windows owns a part of this while it moves the folder.
        let (whole, token) = (Arc::new(self), cancel.clone());
        let shared = whole.clone();
        let verify: Verify = Arc::new(move || {
            catalog::with_user_access(|| shared.unchanged(&token, true)).unwrap_or(false)
        });
        let result = request(cancel, || transfer(&whole.path, &handle, verify), ask)?;
        drop(handle);
        if result == Destination::ConfirmedPermanent {
            return Ok(whole.delete(pins, cancel, progress));
        }
        let (files, bytes) = (whole.files.len() as u64, whole.bytes());
        progress.advance(files);
        Ok(Retired::Recycled { files, bytes })
    }

    /// Delete the files one by one, and then the folders that are empty.
    fn delete(&self, pins: &CleanupPins<'_>, cancel: &AtomicBool, progress: &Progress) -> Retired {
        let delete = |entry: &Entry| -> io::Result<()> {
            let _parents = pins.below(entry.path.parent().ok_or_else(changed)?)?;
            let (item, now) = open(&entry.path, Access::Delete)?;
            // Deleting files has changed the folder's date.
            if now.id != entry.stamp.id || (!now.directory && now != entry.stamp) {
                return Err(changed());
            }
            fs_guard::remove(&item, &entry.path, now.directory)
        };
        let results = remove::each(&self.path, &self.files, |file| {
            if stopped(cancel) {
                return Err(CANCELLED);
            }
            let result = delete(file).map_err(|error| file_failure(&error));
            progress.advance(1);
            result
        });
        let (mut gone, mut kept, mut bytes) = (Vec::new(), Vec::new(), 0u64);
        for (file, result) in self.files.iter().zip(results) {
            match result {
                Ok(()) => {
                    gone.push(file.path.clone());
                    bytes = bytes.saturating_add(file.stamp.bytes);
                }
                Err(reason) => kept.push((file.path.clone(), reason)),
            }
        }
        if kept.is_empty() {
            for level in remove::levels(self.folders.iter()) {
                remove::each(&self.path, &level, |folder| delete(folder).is_ok());
            }
            let _ = delete(&Entry {
                path: self.path.clone(),
                stamp: self.root.clone(),
            });
        }
        Retired::Deleted { gone, bytes, kept }
    }
}

/// Lists everything in a folder. Nothing may be left out.
struct Reader<'a> {
    path: &'a Path,
    mode: Walk<'a>,
    cancel: &'a AtomicBool,
}

/// Why an item can't go along.
fn refusal(path: &Path) -> io::Error {
    open(path, Access::Along).map_or_else(|error| error, |_| changed())
}

impl Survey for Reader<'_> {
    type Tree = ();
    type Place = ();
    /// Files, and folders.
    type Found = (Vec<Entry>, Vec<Entry>);
    type Output = io::Result<Self::Found>;

    fn begin(&self, _: usize) -> Begin<Self> {
        match Frame::open(self.path, None) {
            Ok(root) => Begin::Walk {
                tree: (),
                root,
                place: (),
                found: Default::default(),
            },
            Err(error) => Begin::Done(Err(error)),
        }
    }

    fn open(&self, _: &(), path: &Path, expected: Option<u64>, _: &()) -> Opened<Self::Found> {
        match self.mode.folder(path, expected, None) {
            Some((frame, stamp)) => {
                let path = path.to_owned();
                Opened::Folder(frame, (Vec::new(), vec![Entry { path, stamp }]))
            }
            None => Opened::Lost(refusal(path)),
        }
    }

    fn list(
        &self,
        _: &(),
        folder: &mut Folder<'_, Self>,
        _: &(),
        _: &mut Self::Found,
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

    fn files(&self, _: &(), files: Vec<ScanEntry>) -> io::Result<Self::Found> {
        let mut found = Vec::with_capacity(files.len());
        for file in files {
            if stopped(self.cancel) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let ScanEntry::File(path, ..) = &file else {
                return Err(changed());
            };
            let (_, stamp) = self.mode.file(&file, None).ok_or_else(|| refusal(path))?;
            found.push(Entry {
                path: path.clone(),
                stamp,
            });
        }
        Ok((found, Vec::new()))
    }

    fn finish(&self, _: usize, _: &(), found: io::Result<Parts<Self::Found>>) -> Self::Output {
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        found?.all(|(more, inside)| {
            files.extend(more);
            folders.extend(inside);
        });
        Ok((files, folders))
    }
}
