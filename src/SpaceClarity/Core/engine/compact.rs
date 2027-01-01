//! Free space without deleting anything: Windows can store the files of games
//! and programs in less space. They keep their names, dates and contents, and
//! open as before.
use super::{fs_guard::Access, *};
use crate::Core::{
    platform::compression::{self, Method, Packer, Stored},
    spacemap::kinds::extension,
    threads,
};
use std::{
    io::{Read, Seek, SeekFrom},
    sync::{Mutex, PoisonError, atomic::AtomicU64},
};

/// The heading on the progress page.
pub(crate) const GROUP: &str = "Compress";
/// Windows gives out a drive in pieces of 4 KiB, so smaller files gain nothing.
const LEAST: u64 = 12 << 10;
/// How many pieces of its files show what a folder would come to.
const SAMPLES: usize = 96;
/// The size of each, which every method can compress as it would the file.
const PIECE: usize = 64 << 10;
/// Looks at a single file before it is compressed as a whole.
const LOOKS: u64 = 8;
/// A folder with less to gain isn't worth a suggestion.
const WORTHWHILE: u64 = 100 << 20;

const FULL: Explanation = (
    "There isn’t enough free space to store this file again.",
    "Free up some space, then try again.",
);

const IN_USE: Explanation = (
    "The file is in use.",
    "Close the program that uses it, then try again.",
);

const METHODS: usize = Method::ALL.len();

/// A folder that a search looked into.
#[derive(Clone, Debug, Default)]
pub(crate) struct Place {
    pub(crate) name: String,
    pub(crate) path: PathBuf,
    /// The size of its files.
    pub(crate) bytes: u64,
    /// About how much space each method would free in the files that aren't
    /// compressed yet.
    pub(crate) gains: [u64; METHODS],
    /// About how much less the compressed ones take up already.
    pub(crate) saved: u64,
    /// What each method would free in those if they were stored as before.
    pub(crate) again: [u64; METHODS],
    /// This window may not change the files.
    pub(crate) locked: bool,
}

impl Place {
    pub(crate) fn gain(&self, method: Method) -> u64 {
        self.gains[method as usize]
    }

    /// Take over what became of the files. Without a method they were stored
    /// as before.
    pub(crate) fn update(&mut self, changed: &Changed, method: Option<Method>) {
        let (from, to) = if method.is_some() {
            (&mut self.gains, &mut self.again)
        } else {
            (&mut self.again, &mut self.gains)
        };
        let rest = |bytes: u64| ((bytes as f64 * changed.left) as u64).min(bytes);
        for (from, to) in from.iter_mut().zip(to) {
            let left = rest(*from);
            *to = to.saturating_add(*from - left);
            *from = left;
        }
        self.saved = if method.is_some() {
            self.saved.saturating_add(changed.bytes)
        } else {
            rest(self.saved)
        };
    }
}

/// What a search has done so far, for the window to show.
#[derive(Default)]
pub(crate) struct Watch {
    files: AtomicU64,
    done: AtomicU64,
    total: AtomicU64,
}

impl Watch {
    pub(crate) fn files(&self) -> u64 {
        self.files.load(Ordering::Relaxed)
    }

    /// How much of the testing is done, once the files are known.
    pub(crate) fn share(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        let done = self.done.load(Ordering::Relaxed).min(total);
        (total > 0).then(|| (done as f64 / total as f64) as f32)
    }
}

/// Files that are compressed already, and ones that need to be stored as they
/// are, such as the disks of virtual machines.
fn unsuitable(extension: &str) -> bool {
    matches!(
        extension,
        "mp4"
            | "m4v"
            | "mkv"
            | "webm"
            | "avi"
            | "mov"
            | "wmv"
            | "flv"
            | "mpg"
            | "mpeg"
            | "m2ts"
            | "mts"
            | "3gp"
            | "ogv"
            | "bik"
            | "bk2"
            | "usm"
            | "jpg"
            | "jpeg"
            | "png"
            | "gif"
            | "webp"
            | "heic"
            | "heif"
            | "avif"
            | "jxl"
            | "mp3"
            | "m4a"
            | "m4b"
            | "aac"
            | "ogg"
            | "opus"
            | "wma"
            | "flac"
            | "ape"
            | "ac3"
            | "zip"
            | "7z"
            | "rar"
            | "gz"
            | "tgz"
            | "bz2"
            | "xz"
            | "zst"
            | "lz4"
            | "lzma"
            | "cab"
            | "br"
            | "jar"
            | "apk"
            | "msix"
            | "appx"
            | "xpi"
            | "crx"
            | "vsix"
            | "nupkg"
            | "whl"
            | "docx"
            | "xlsx"
            | "pptx"
            | "odt"
            | "ods"
            | "odp"
            | "epub"
            | "wim"
            | "esd"
            | "swm"
            | "dmg"
            | "gho"
            | "tib"
            | "tibx"
            | "mrimg"
            | "vbk"
            | "vib"
            | "vhd"
            | "vhdx"
            | "avhd"
            | "avhdx"
            | "vmdk"
            | "vdi"
            | "qcow"
            | "qcow2"
            | "vmem"
            | "vmsn"
            | "hdd"
            | "mdf"
            | "ndf"
            | "ldf"
            | "edb"
    )
}

/// Files that programs keep changing. With the newer methods, Windows would
/// store the whole file as before at the first change.
fn changing(extension: &str) -> bool {
    matches!(
        extension,
        "db" | "db3"
            | "sqlite"
            | "sqlite3"
            | "db-wal"
            | "db-shm"
            | "ldb"
            | "sst"
            | "pst"
            | "ost"
            | "log"
            | "tmp"
            | "etl"
    )
}

/// The files in some folders that could be compressed.
struct Files {
    trees: Vec<Vec<ScanEntry>>,
    drives: Vec<usize>,
    media: Vec<threads::Medium>,
}

fn size(entry: &ScanEntry) -> u64 {
    match entry {
        ScanEntry::File(_, bytes, ..) => *bytes,
        _ => 0,
    }
}

fn path(entry: &ScanEntry) -> &Path {
    match entry {
        ScanEntry::File(path, ..) | ScanEntry::Directory(path, _) => path,
        ScanEntry::Skipped => Path::new(""),
    }
}

fn suitable(folders: &[PathBuf], seen: &AtomicU64, cancel: &AtomicBool) -> Option<Files> {
    let wanted = listing::Wanted {
        folders,
        least: 1,
        shapes: false,
        movable: None,
        skip: &|_| false,
    };
    let listing::Listing {
        trees,
        drives,
        lanes,
        ..
    } = listing::list(&wanted, seen, cancel)?;
    Some(Files {
        trees,
        drives,
        media: lanes.media,
    })
}

/// Whether a file can be compressed with one of these methods.
fn fits(entry: &ScanEntry, methods: &[Method]) -> bool {
    if size(entry) < LEAST {
        return false;
    }
    let extension = extension(&path(entry).to_string_lossy());
    !unsuitable(&extension)
        && (methods.contains(&Method::Lznt1) || !methods.is_empty() && !changing(&extension))
}

/// Read the piece of a file that this place is in.
fn piece(mut file: &fs::File, bytes: u64, at: u64, size: usize) -> io::Result<Vec<u8>> {
    let size = size as u64;
    let start = at.min(bytes.saturating_sub(1)) / size * size;
    let mut data = vec![0; size.min(bytes - start) as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut data)?;
    Ok(data)
}

/// The part of this data that the method would leave out, from 0 to 1.
fn part(packer: &impl Packer, data: &[u8], method: Method) -> Option<f64> {
    let bytes = packer.measure(data, method)?.min(data.len());
    Some(1.0 - bytes as f64 / data.len().max(1) as f64)
}

/// What one sample says about the file it is from.
#[derive(Clone, Copy, Default)]
struct Sample {
    gains: [f64; METHODS],
    saved: f64,
    again: [f64; METHODS],
}

impl std::ops::AddAssign for Sample {
    fn add_assign(&mut self, other: Self) {
        let gains = self.gains.iter_mut().zip(other.gains);
        for (sum, part) in gains.chain(self.again.iter_mut().zip(other.again)) {
            *sum += part;
        }
        self.saved += other.saved;
    }
}

fn sample(
    packer: &impl Packer,
    methods: &[Method],
    entry: &ScanEntry,
    at: u64,
) -> io::Result<Sample> {
    let (file, stamp) = fs_guard::open_ordinary(entry, Access::Compare)?;
    let (stored, taken) = packer.stored(&file)?;
    if stored == Stored::Special {
        return Ok(Sample::default());
    }
    let data = piece(&file, stamp.bytes, at, PIECE)?;
    let mut parts = [0.0; METHODS];
    for &method in methods {
        if fits(entry, &[method]) {
            parts[method as usize] = part(packer, &data, method).unwrap_or(0.0);
        }
    }
    Ok(if stored == Stored::Plain {
        Sample {
            gains: parts,
            ..Default::default()
        }
    } else {
        Sample {
            saved: 1.0 - taken.min(stamp.bytes) as f64 / stamp.bytes.max(1) as f64,
            again: parts,
            ..Default::default()
        }
    })
}

/// Evenly spaced places in all of the files together: which file, and where.
fn spread(files: &[&ScanEntry], count: usize) -> Vec<(usize, u64)> {
    let ends: Vec<u64> = files
        .iter()
        .scan(0u64, |end, file| {
            *end = end.saturating_add(size(file));
            Some(*end)
        })
        .collect();
    let total = ends.last().copied().unwrap_or(0);
    let count = (count as u64).min(total.div_ceil(PIECE as u64));
    (0..count)
        .map(|number| {
            let place =
                (u128::from(total) * u128::from(2 * number + 1) / u128::from(2 * count)) as u64;
            let file = ends
                .partition_point(|&end| end <= place)
                .min(files.len() - 1);
            let start = if file == 0 { 0 } else { ends[file - 1] };
            (file, place - start)
        })
        .collect()
}

/// Windows, or what stands in for it in a test.
trait Host: Packer {
    fn enter<R>(&self, _folder: &Path, run: impl FnOnce() -> R) -> io::Result<R> {
        Ok(run())
    }
}

impl Host for compression::Windows {
    /// Files that only administrators can change are changed with the access
    /// of an administrator's window. Everywhere else the signed-in user's own
    /// access applies, which can't reach anything that isn't theirs.
    fn enter<R>(&self, folder: &Path, run: impl FnOnce() -> R) -> io::Result<R> {
        if catalog::program_files(folder) && platform::elevation().unwrap_or(false) {
            Ok(run())
        } else {
            catalog::with_user_access(run)
        }
    }
}

/// See if this window may change the files, without changing one.
fn denied(files: &[&ScanEntry], samples: &[(usize, u64)]) -> bool {
    let mut refused = false;
    for &(file, _) in samples.iter().take(LOOKS as usize) {
        match fs_guard::open_ordinary(files[file], Access::Repack) {
            Ok(_) => return false,
            Err(e) => refused |= e.kind() == io::ErrorKind::PermissionDenied,
        }
    }
    refused
}

/// The folder with the most to gain first, then those that are locked.
pub(crate) fn order(a: &Place, b: &Place, method: Method) -> std::cmp::Ordering {
    (a.locked, b.gain(method), b.saved)
        .cmp(&(b.locked, a.gain(method), a.saved))
        .then_with(|| a.name.cmp(&b.name))
}

/// Look into these folders, and see what each of the methods would free.
/// `None` if it was cancelled. A folder with little to gain is only kept if it
/// was chosen, which the last part of each entry says.
pub(crate) fn examine(
    folders: Vec<(String, PathBuf, bool)>,
    methods: &[Method],
    cancel: &AtomicBool,
    watch: &Watch,
) -> Option<Vec<Place>> {
    examine_with(&compression::Windows, folders, methods, cancel, watch)
}

fn examine_with(
    packer: &impl Host,
    folders: Vec<(String, PathBuf, bool)>,
    methods: &[Method],
    cancel: &AtomicBool,
    watch: &Watch,
) -> Option<Vec<Place>> {
    let mut places = Vec::new();
    // Folders that need different access are listed apart from each other.
    let (programs, others): (Vec<_>, Vec<_>) = folders
        .into_iter()
        .partition(|(_, path, _)| catalog::program_files(path));
    for group in [programs, others] {
        let Some((_, first, _)) = group.first() else {
            continue;
        };
        let paths: Vec<_> = group.iter().map(|(_, path, _)| path.clone()).collect();
        let found = packer.enter(first, || {
            let files = suitable(&paths, &watch.files, cancel)?;
            examine_group(packer, &group, methods, files, cancel, watch)
        });
        places.extend(found.unwrap_or_else(|_| Some(Vec::new()))?);
    }
    Some(places)
}

fn examine_group(
    packer: &impl Packer,
    group: &[(String, PathBuf, bool)],
    methods: &[Method],
    files: Files,
    cancel: &AtomicBool,
    watch: &Watch,
) -> Option<Vec<Place>> {
    struct Folder<'a> {
        files: Vec<&'a ScanEntry>,
        samples: Vec<(usize, u64)>,
        bytes: u64,
        lane: usize,
    }
    let add = |sum: u64, file: &ScanEntry| sum.saturating_add(size(file));
    let folders: Vec<_> = files
        .trees
        .iter()
        .zip(&files.drives)
        .zip(group)
        .map(|((tree, &lane), &(_, _, chosen))| {
            let bytes = tree.iter().fold(0, add);
            let files: Vec<_> = tree.iter().filter(|entry| fits(entry, methods)).collect();
            // A folder that is smaller than what it should gain can't gain it.
            let enough = chosen || files.iter().copied().fold(0, add) >= WORTHWHILE;
            let samples = spread(&files, if enough { SAMPLES } else { 0 });
            Folder {
                files,
                samples,
                bytes,
                lane,
            }
        })
        .collect();
    let work: Vec<(usize, usize)> = folders
        .iter()
        .enumerate()
        .flat_map(|(folder, found)| (0..found.samples.len()).map(move |sample| (folder, sample)))
        .collect();
    watch.done.store(0, Ordering::Relaxed);
    watch.total.store(work.len() as u64, Ordering::Relaxed);
    let results = threads::map_lanes(
        files.media.clone(),
        work.len(),
        |index| folders[work[index].0].lane,
        |index| {
            if stopped(cancel) {
                return None;
            }
            let (folder, number) = work[index];
            let folder = &folders[folder];
            let (file, at) = folder.samples[number];
            let result = sample(packer, methods, folder.files[file], at).ok();
            watch.done.fetch_add(1, Ordering::Relaxed);
            result
        },
    );
    if stopped(cancel) {
        return None;
    }
    // A file that can't be read is counted as one that gains nothing.
    let mut sums = vec![Sample::default(); folders.len()];
    for (&(folder, _), result) in work.iter().zip(results) {
        sums[folder] += result.unwrap_or_default();
    }
    Some(
        group
            .iter()
            .zip(&folders)
            .zip(sums)
            .filter_map(|(((name, path, chosen), folder), sum)| {
                let tested = folder.files.iter().copied().fold(0, add);
                let share =
                    |part: f64| (tested as f64 * part / folder.samples.len().max(1) as f64) as u64;
                let gains = sum.gains.map(share);
                let saved = share(sum.saved);
                let most = gains.into_iter().fold(saved, u64::max);
                (*chosen || most >= WORTHWHILE).then(|| Place {
                    name: name.clone(),
                    path: path.clone(),
                    bytes: folder.bytes,
                    gains,
                    saved,
                    again: sum.again.map(share),
                    locked: denied(&folder.files, &folder.samples),
                })
            })
            .collect(),
    )
}

/// What became of the files in a folder.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Changed {
    pub(crate) path: PathBuf,
    /// The space that was freed, or taken up again.
    pub(crate) bytes: u64,
    /// The part of the files that is still to do, from 0 to 1.
    pub(crate) left: f64,
}

/// Whether enough of the file gets smaller. Compressing a large one takes a
/// while, so a few pieces are tried first.
fn promising(
    packer: &impl Packer,
    method: Method,
    file: &fs::File,
    bytes: u64,
) -> io::Result<bool> {
    if bytes <= LOOKS * PIECE as u64 {
        return Ok(true);
    }
    let mut sum = 0.0;
    for look in 0..LOOKS {
        let at = bytes / LOOKS * look + bytes / (2 * LOOKS);
        let data = piece(file, bytes, at, method.piece().max(16 << 10))?;
        let Some(part) = part(packer, &data, method) else {
            return Ok(true);
        };
        sum += part;
    }
    Ok(sum / LOOKS as f64 >= 0.04)
}

/// The contents are the same as before, and so is the date of their last
/// change. Windows should see to that itself.
fn keep_date(file: &fs::File, stamp: &Stamp) {
    let now = file.metadata().and_then(|now| now.modified());
    if now.is_ok_and(|now| now != stamp.modified) {
        // It isn't worth failing for.
        let _ = file.set_times(fs::FileTimes::new().set_modified(stamp.modified));
    }
}

/// Compress one file, or store it as before. Returns the space this freed, or
/// took up again. `None` if the file is best left as it is.
fn change(
    packer: &impl Packer,
    entry: &ScanEntry,
    method: Option<Method>,
) -> io::Result<Option<u64>> {
    // Other programs can go on using the files that nothing is done to.
    let (file, stamp) = fs_guard::open_ordinary(entry, Access::Compare)?;
    let (stored, before) = packer.stored(&file)?;
    let wanted = match method {
        Some(method) => stored == Stored::Plain && promising(packer, method, &file, stamp.bytes)?,
        None => matches!(stored, Stored::Packed | Stored::Standard),
    };
    if !wanted {
        return Ok(None);
    }
    drop(file);
    // Nobody else can write to the file until this is done.
    let standard = stored == Stored::Standard || method == Some(Method::Lznt1);
    let access = if standard {
        Access::Rewrite
    } else {
        Access::Repack
    };
    let (file, _) = fs_guard::open_ordinary(entry, access)?;
    // What the file takes up is asked anew, not of the handle that changed it.
    let taken = || {
        let again = fs_guard::open_ordinary(entry, Access::Compare);
        let now = again.as_ref().map_or(&file, |(file, _)| file);
        packer.stored(now).map(|(_, bytes)| bytes)
    };
    let Some(method) = method else {
        packer.unpack(&file, stored)?;
        keep_date(&file, &stamp);
        return Ok(Some(taken()?.saturating_sub(before)));
    };
    if !packer.pack(&file, method)? {
        return Ok(None);
    }
    keep_date(&file, &stamp);
    let after = taken()?;
    if standard && after >= before {
        // NTFS also marks a file as compressed that doesn't get smaller.
        packer.unpack(&file, Stored::Standard)?;
        keep_date(&file, &stamp);
        return Ok(None);
    }
    Ok(Some(before.saturating_sub(after)))
}

/// Compress the files in these folders. Without a method, store them as they
/// were before.
pub(crate) fn repack(
    places: &[Place],
    method: Option<Method>,
    cancel: &AtomicBool,
    progress: &Progress,
) -> (Outcome, Vec<Changed>) {
    repack_with(&compression::Windows, places, method, cancel, progress)
}

/// Adds up what the threads did in one folder.
#[derive(Default)]
struct Sums {
    /// The space that was freed or taken up again, and in how many files.
    bytes: AtomicU64,
    files: AtomicU64,
    /// The size of the files that were changed, and of those still to do.
    done: AtomicU64,
    left: AtomicU64,
    skips: Mutex<Vec<(PathBuf, Explanation)>>,
}

fn repack_with(
    packer: &impl Host,
    places: &[Place],
    method: Option<Method>,
    cancel: &AtomicBool,
    progress: &Progress,
) -> (Outcome, Vec<Changed>) {
    let change_made = if method.is_some() {
        Change::Compressed
    } else {
        Change::Unpacked
    };
    let mut out = Outcome {
        repacked: Some(Repacked::none(change_made)),
        ..Default::default()
    };
    let mut changes = Vec::new();
    let mut done = 0;
    progress.prepare_bytes(
        GROUP,
        places.len(),
        places
            .iter()
            .fold(0, |sum, place| sum.saturating_add(place.bytes)),
    );
    for place in places {
        progress.start(GROUP, &safe_display(&place.name));
        let sums = Sums::default();
        let passed = packer.enter(&place.path, || {
            let files = suitable(
                std::slice::from_ref(&place.path),
                &AtomicU64::new(0),
                cancel,
            )?;
            let mut files: Vec<_> = files.trees.into_iter().flatten().collect();
            // Small files first: what they free helps to store the large ones.
            files.sort_by_key(size);
            let media = threads::Medium::of(&place.path);
            threads::map_lanes(
                vec![media],
                files.len(),
                |_| 0,
                |index| {
                    let entry = &files[index];
                    let wanted = method.is_none_or(|method| fits(entry, &[method]));
                    let add = |sum: &AtomicU64, bytes| sum.fetch_add(bytes, Ordering::Relaxed);
                    if stopped(cancel) {
                        if wanted {
                            add(&sums.left, size(entry));
                        }
                        return;
                    }
                    if wanted {
                        match change(packer, entry, method) {
                            Ok(Some(bytes)) => {
                                add(&sums.bytes, bytes);
                                add(&sums.files, 1);
                                add(&sums.done, size(entry));
                            }
                            Ok(None) => (),
                            Err(e) => {
                                if let Some(why) = failure(&e) {
                                    add(&sums.left, size(entry));
                                    sums.skips
                                        .lock()
                                        .unwrap_or_else(PoisonError::into_inner)
                                        .push((path(entry).to_owned(), why));
                                }
                            }
                        }
                    }
                    progress.advance(size(entry));
                },
            );
            Some(())
        });
        if passed.is_err() {
            out.skip(place.path.to_string_lossy().into_owned(), GUARD);
        }
        let mut skips = sums
            .skips
            .into_inner()
            .unwrap_or_else(PoisonError::into_inner);
        skips.sort();
        for (path, explanation) in skips {
            out.skip(path.to_string_lossy().into_owned(), explanation);
        }
        let bytes = sums.bytes.into_inner();
        if let Some(sum) = &mut out.repacked {
            sum.files += sums.files.into_inner();
            sum.bytes = sum.bytes.saturating_add(bytes);
        }
        let left = if matches!(passed, Ok(Some(()))) {
            let left = sums.left.into_inner() as f64;
            left / (left + sums.done.into_inner() as f64).max(1.0)
        } else {
            1.0
        };
        changes.push(Changed {
            path: place.path.clone(),
            bytes,
            left,
        });
        if stopped(cancel) {
            break;
        }
        done += place.bytes;
        progress.finish_location(done, bytes);
    }
    (out, changes)
}

/// Why a file couldn't be stored again. `None` for files that are left alone
/// on purpose, such as links and ones that belong to Windows.
fn failure(error: &io::Error) -> Option<Explanation> {
    let native = error.raw_os_error();
    match error.kind() {
        io::ErrorKind::StorageFull => Some(FULL),
        io::ErrorKind::PermissionDenied if native.is_none() => None,
        // Another program has it open, or is running it.
        _ if cfg!(windows) && matches!(native, Some(32 | 33 | 1224)) => Some(IN_USE),
        _ => Some(file_failure(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Stands in for Windows. A file that begins with `x` gets smaller.
    /// The files of a test all have different sizes, which tell them apart.
    #[derive(Default)]
    struct Pretend {
        packed: Mutex<HashMap<u64, (Stored, u64)>>,
        full: bool,
    }

    /// The quarters of such a file that are left.
    fn quarters(method: Method) -> usize {
        match method {
            Method::Lznt1 => 3,
            Method::Lzx => 1,
            _ => 2,
        }
    }

    impl Host for Pretend {}

    impl Packer for Pretend {
        fn stored(&self, file: &fs::File) -> io::Result<(Stored, u64)> {
            let bytes = file.metadata()?.len();
            let packed = self.packed.lock().unwrap().get(&bytes).copied();
            Ok(packed.unwrap_or((Stored::Plain, bytes)))
        }
        fn pack(&self, mut file: &fs::File, method: Method) -> io::Result<bool> {
            if self.full {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let mut first = [0];
            file.seek(SeekFrom::Start(0))?;
            file.read_exact(&mut first)?;
            let bytes = file.metadata()?.len();
            let smaller = first == *b"x";
            // Like Windows, this marks every file for the standard method.
            let (stored, left) = match method {
                Method::Lznt1 if !smaller => (Stored::Standard, bytes),
                Method::Lznt1 => (Stored::Standard, bytes / 4 * 3),
                _ if !smaller => return Ok(false),
                _ => (Stored::Packed, bytes / 4 * quarters(method) as u64),
            };
            self.packed.lock().unwrap().insert(bytes, (stored, left));
            Ok(true)
        }
        fn unpack(&self, file: &fs::File, stored: Stored) -> io::Result<()> {
            let was = self.packed.lock().unwrap().remove(&file.metadata()?.len());
            assert_eq!(was.unwrap().0, stored);
            Ok(())
        }
        fn measure(&self, piece: &[u8], method: Method) -> Option<usize> {
            Some(if piece[0] == b'x' {
                piece.len() / 4 * quarters(method)
            } else {
                piece.len()
            })
        }
    }

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str, files: &[(&str, u8, usize)]) -> Temp {
        let root = std::env::temp_dir().join(format!("spaceclarity-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for &(path, letter, bytes) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![letter; bytes]).unwrap();
        }
        Temp(root)
    }

    fn look(packer: &Pretend, root: &Path) -> Place {
        let found = examine_with(
            packer,
            vec![("Game".into(), root.to_owned(), true)],
            &Method::ALL,
            &AtomicBool::new(false),
            &Watch::default(),
        );
        found.unwrap().remove(0)
    }

    #[test]
    fn samples_are_spread_over_all_bytes() {
        let file = |bytes| ScanEntry::File("f".into(), bytes, (1, 1), 0);
        let files = [file(1 << 20), file(3 << 20), file(PIECE as u64)];
        let files: Vec<_> = files.iter().collect();
        let samples = spread(&files, 64);
        assert_eq!(samples.len(), 64);
        assert!(samples.iter().all(|&(f, at)| at < size(files[f])));
        let first = samples.iter().filter(|&&(file, _)| file == 0).count();
        assert_eq!(first, 16);
        // Never more samples than there are pieces.
        assert_eq!(spread(&files[2..], 64), [(0, PIECE as u64 / 2)]);
        assert!(spread(&[], 64).is_empty());
    }

    const MIB: u64 = 1 << 20;

    fn game(name: &str) -> Temp {
        const MIB: usize = 1 << 20;
        folder(
            name,
            &[
                ("data/level.pak", b'x', 4 * MIB),
                ("data/dense.pak", b'o', 2 * MIB),
                ("story.mkv", b'x', 5 * MIB),
                ("save.db", b'x', MIB),
                ("other.bin", b'o', 40_000),
                ("small.txt", b'x', 900),
            ],
        )
    }

    fn close(amount: u64, expected: u64) -> bool {
        amount.abs_diff(expected) < MIB / 8
    }

    #[test]
    fn every_method_compresses_a_folder_and_puts_it_back() {
        let root = game("compact");
        let (go, progress) = (AtomicBool::new(false), Progress::default());
        for method in Method::ALL {
            let windows = Pretend::default();
            let mut place = look(&windows, &root.0);
            assert_eq!(place.bytes, 12 * MIB + 40_900);
            // One look tells what each method would do. Nothing is gained in
            // files that don't get smaller, and files that change often are
            // only for the standard method.
            for (method, gain) in
                Method::ALL
                    .into_iter()
                    .zip([5 * MIB / 4, 2 * MIB, 2 * MIB, 2 * MIB, 3 * MIB])
            {
                assert!(
                    close(place.gain(method), gain),
                    "{method:?} {}",
                    place.gain(method)
                );
            }
            assert_eq!((place.saved, place.locked), (0, false));
            let before = place.clone();
            let standard = method == Method::Lznt1;
            let (files, freed) = match method {
                Method::Lznt1 => (2, 5 * MIB / 4),
                Method::Lzx => (1, 3 * MIB),
                _ => (1, 2 * MIB),
            };
            let places = [place.clone()];
            let (out, changes) = repack_with(&windows, &places, Some(method), &go, &progress);
            let done = out.repacked.unwrap();
            assert_eq!(
                (done.files, done.bytes, done.change),
                (files, freed, Change::Compressed)
            );
            assert_eq!(out.skipped, 0);
            let expected = Changed {
                path: root.0.clone(),
                bytes: freed,
                left: 0.0,
            };
            assert_eq!(changes, [expected]);
            let state = progress.snapshot();
            assert_eq!((state.finished, state.total), (place.bytes, place.bytes));
            // The standard method didn't leave its mark on a file for nothing.
            assert_eq!(windows.packed.lock().unwrap().len() as u64, files);
            let kind = if standard {
                Stored::Standard
            } else {
                Stored::Packed
            };
            assert!(
                windows
                    .packed
                    .lock()
                    .unwrap()
                    .values()
                    .all(|&(stored, _)| stored == kind)
            );
            // Compressed files are left alone on another attempt, also by
            // another method.
            let again = repack_with(&windows, &places, Some(method), &go, &progress).0;
            assert_eq!(again.repacked.unwrap().files, 0);
            // A new look finds what the window works out on its own.
            place.update(&changes[0], Some(method));
            assert_eq!(place.gains, [0; METHODS]);
            assert_eq!((place.saved, place.again), (freed, before.gains));
            let packed = look(&windows, &root.0);
            assert!(close(packed.saved, freed));
            assert!(close(packed.again[4], 3 * MIB) && close(packed.gains[4], 0));
            // Undo reaches every compressed file, whatever the method.
            let (out, changes) = repack_with(&windows, &places, None, &go, &progress);
            let undone = out.repacked.unwrap();
            assert_eq!(
                (undone.files, undone.bytes, undone.change),
                (files, freed, Change::Unpacked)
            );
            assert!(windows.packed.lock().unwrap().is_empty());
            place.update(&changes[0], None);
            assert_eq!((place.gains, place.saved), (before.gains, 0));
            assert_eq!(place.again, [0; METHODS]);
        }
        let level = fs::read(root.0.join("data/level.pak")).unwrap();
        assert_eq!(level, vec![b'x'; 4 * MIB as usize]);
    }

    #[test]
    fn a_drive_without_a_method_has_nothing_to_gain_from_it() {
        let root = game("compact-few");
        let place = examine_with(
            &Pretend::default(),
            vec![("Game".into(), root.0.clone(), true)],
            &Method::ALL[1..],
            &AtomicBool::new(false),
            &Watch::default(),
        )
        .unwrap()
        .remove(0);
        assert_eq!(place.gain(Method::Lznt1), 0);
        assert!(close(place.gain(Method::Lzx), 3 * MIB));
    }

    #[test]
    fn a_full_drive_and_a_stop_leave_the_rest_to_do() {
        let root = folder(
            "compact-full",
            &[("a.bin", b'x', 40_000), ("b.bin", b'x', 50_000)],
        );
        let mut place = look(&Pretend::default(), &root.0);
        let full = Pretend {
            full: true,
            ..Default::default()
        };
        let go = AtomicBool::new(false);
        let method = Some(Method::Xpress16k);
        let places = [place.clone()];
        let (out, changes) = repack_with(&full, &places, method, &go, &Progress::default());
        assert_eq!(out.skipped, 2);
        assert_eq!((out.skips[0].reason, out.skips[0].advice), FULL);
        assert_eq!(out.skips[0].title, "a.bin");
        assert_eq!(changes[0].left, 1.0);
        let gains = place.gains;
        place.update(&changes[0], method);
        assert_eq!((place.gains, place.saved), (gains, 0));
        let stop = AtomicBool::new(true);
        let (out, changes) = repack_with(
            &Pretend::default(),
            &places,
            method,
            &stop,
            &Progress::default(),
        );
        assert_eq!((out.repacked.unwrap().files, out.skipped), (0, 0));
        assert_eq!((changes.len(), changes[0].left), (1, 1.0));
        let folders = vec![("Game".into(), root.0.clone(), true)];
        assert!(
            examine_with(
                &Pretend::default(),
                folders,
                &Method::ALL,
                &stop,
                &Watch::default()
            )
            .is_none()
        );
    }

    #[test]
    fn a_folder_that_is_half_done_can_go_on() {
        let mut place = Place {
            gains: [100, 200, 300, 400, 500],
            ..Default::default()
        };
        let half = |bytes| Changed {
            path: PathBuf::new(),
            bytes,
            left: 0.5,
        };
        place.update(&half(190), Some(Method::Xpress16k));
        assert_eq!((place.gains, place.saved), ([50, 100, 150, 200, 250], 190));
        assert_eq!(place.again, place.gains);
        place.update(&half(95), None);
        assert_eq!((place.gains, place.saved), ([75, 150, 225, 300, 375], 95));
        assert_eq!(place.again, [25, 50, 75, 100, 125]);
    }

    #[test]
    fn little_to_gain_is_only_shown_for_a_chosen_folder() {
        let root = folder("compact-small", &[("a.bin", b'x', 100_000)]);
        let run = |chosen| {
            examine_with(
                &Pretend::default(),
                vec![("Small".into(), root.0.clone(), chosen)],
                &Method::ALL,
                &AtomicBool::new(false),
                &Watch::default(),
            )
            .unwrap()
            .len()
        };
        assert_eq!((run(false), run(true)), (0, 1));
    }

    #[cfg(windows)]
    #[test]
    fn windows_stores_a_file_with_every_method() {
        let mut state = 7u32;
        let mut word = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            [
                "drive ", "folder ", "space ", "of ", "game ", "a ", "file ", "the ",
            ][(state >> 16) as usize % 8]
        };
        let words = std::iter::repeat_with(&mut word).flat_map(str::bytes);
        let words: Vec<u8> = words.take(1_500_000).collect();
        let windows = compression::Windows;
        for method in Method::ALL {
            let root = folder("compact-windows", &[("small.bin", b'x', 100)]);
            if !compression::methods(&root.0).contains(&method) {
                continue;
            }
            let path = root.0.join("words.bin");
            fs::write(&path, &words).unwrap();
            let modified = || fs::metadata(&path).unwrap().modified().unwrap();
            let before = modified();
            let entry = || {
                let go = AtomicBool::new(false);
                let found = suitable(std::slice::from_ref(&root.0), &AtomicU64::new(0), &go);
                let mut files = found.unwrap().trees.remove(0);
                files.retain(|file| fits(file, &[method]));
                files.remove(0)
            };
            let stored = || {
                let (file, _) = fs_guard::open_ordinary(&entry(), Access::Compare).unwrap();
                windows.stored(&file).unwrap()
            };
            let (plain, whole) = stored();
            assert_eq!(plain, Stored::Plain);
            let expected = part(&windows, &words, method).unwrap();
            assert!((0.2..0.95).contains(&expected), "{method:?} {expected}");
            let freed = match change(&windows, &entry(), Some(method)) {
                Ok(freed) => freed.unwrap(),
                // A server can have compression turned off, or lack the part
                // that the newer methods need.
                Err(e) if matches!(e.raw_os_error(), Some(1 | 50 | 769)) => continue,
                Err(e) => panic!("{method:?} {e}"),
            };
            let real = freed as f64 / words.len() as f64;
            assert!(
                (real - expected).abs() < 0.12,
                "{method:?} {real} {expected}"
            );
            let (kind, now) = stored();
            let standard = method == Method::Lznt1;
            let packed = if standard {
                Stored::Standard
            } else {
                Stored::Packed
            };
            assert_eq!((kind, now), (packed, whole - freed));
            assert!(fs::read(&path).unwrap() == words);
            assert_eq!(modified(), before);
            // Another method leaves a compressed file alone.
            assert_eq!(change(&windows, &entry(), Some(Method::Lzx)).unwrap(), None);
            assert_eq!(change(&windows, &entry(), None).unwrap(), Some(freed));
            let (kind, now) = stored();
            assert!(kind != packed && now == whole, "{method:?} {kind:?} {now}");
            assert!(fs::read(&path).unwrap() == words);
            assert_eq!(modified(), before);
        }
    }
}
