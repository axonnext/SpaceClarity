//! Folders with the same files in the same places. The names and sizes in
//! each folder tell which ones can be equal, and then the contents decide.
//! Before a folder goes to the Recycle Bin, every file in it is compared byte
//! for byte with the one in the folder that stays.
use super::*;
use catalog::guarded::Guarded;
use listing::Shape;
use std::cmp::Reverse;
use whole::{Retired, Transfer, Whole};

/// Tools for programs fill these for one project. Two of them can be equal
/// and still both be needed, so they only count as part of a bigger folder.
const TOOLS: [&str; 6] = [
    "node_modules",
    "site-packages",
    "target",
    "vendor",
    "venv",
    "__pycache__",
];

/// Whether a folder is one of them, or is inside one, below the folders that
/// were chosen for the search.
fn belongs_to_a_project(path: &Path, chosen: &[PathBuf]) -> bool {
    path.ancestors()
        .take_while(|folder| !chosen.iter().any(|root| root == folder))
        .filter_map(Path::file_name)
        .any(|name| {
            let name = name.to_string_lossy();
            name.starts_with('.') || TOOLS.iter().any(|tool| name.eq_ignore_ascii_case(tool))
        })
}

/// The biggest folders that can be equal to another one.
pub(super) fn likely(shapes: &[Shape], chosen: &[PathBuf]) -> Vec<PathBuf> {
    let mut same: HashMap<(u128, u64, u64), Vec<&Path>> = HashMap::new();
    for shape in shapes {
        same.entry((shape.key, shape.bytes, shape.files))
            .or_default()
            .push(&shape.path);
    }
    let likely: HashSet<&Path> = same
        .into_values()
        .filter_map(|mut folders| {
            folders.retain(|path| !belongs_to_a_project(path, chosen));
            (folders.len() > 1).then_some(folders)
        })
        .flatten()
        .collect();
    let mut biggest: Vec<_> = likely
        .iter()
        .filter(|path| !path.ancestors().skip(1).any(|above| likely.contains(above)))
        .map(|path| path.to_path_buf())
        .collect();
    biggest.sort();
    biggest
}

/// What reading a file has told.
pub(super) struct Known {
    pub(super) digest: u128,
    /// Only samples of it were read.
    pub(super) probable: bool,
    pub(super) linked: bool,
}

/// What is in one folder, with everything below it.
#[derive(Default)]
struct Contents {
    parts: Vec<(String, u128)>,
    bytes: u64,
    files: u64,
    /// The most folders inside each other in it.
    depth: u32,
    probable: bool,
    linked: bool,
    /// One of the files isn't equal to any other.
    alone: bool,
}

impl Contents {
    fn digest(&mut self) -> u128 {
        self.parts.sort_unstable();
        let mut data = Vec::new();
        for (name, digest) in &self.parts {
            data.extend((name.len() as u64).to_le_bytes());
            data.extend(name.as_bytes());
            data.extend(digest.to_le_bytes());
        }
        let mut all = Digest::default();
        all.add(&data);
        all.finish()
    }

    /// Count a folder that is directly in this one.
    fn take(&mut self, name: String, digest: u128, inside: &Self) {
        self.parts.push((name, digest));
        self.bytes = self.bytes.saturating_add(inside.bytes);
        self.files += inside.files;
        self.depth = self.depth.max(inside.depth + 1);
        self.probable |= inside.probable;
        self.linked |= inside.linked;
        self.alone |= inside.alone;
    }
}

/// Candidates, and what the search has found out about them.
pub(super) struct Folders<'a> {
    /// The folders that were chosen for the search.
    pub(super) chosen: &'a [PathBuf],
    pub(super) shapes: &'a [Shape],
    pub(super) likely: &'a [PathBuf],
    /// Every file in each of the likely ones.
    pub(super) files: &'a [Vec<ScanEntry>],
    /// Folders in them that can't be moved.
    pub(super) fixed: &'a [PathBuf],
}

impl Folders<'_> {
    /// Add up what is in each folder. A digest of zero is an empty file.
    fn add_up(&self, known: &HashMap<(u64, u64), Known>) -> HashMap<PathBuf, Contents> {
        let mut inside: HashMap<PathBuf, Contents> = HashMap::new();
        for (top, files) in self.likely.iter().zip(self.files) {
            for file in files {
                let ScanEntry::File(path, bytes, id, _) = file else {
                    continue;
                };
                let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
                    continue;
                };
                // Folders without files of their own still lead to the top.
                for above in folder.ancestors().take_while(|path| path.starts_with(top)) {
                    if inside.contains_key(above) {
                        break;
                    }
                    inside.insert(above.to_owned(), Contents::default());
                }
                let Some(contents) = inside.get_mut(folder) else {
                    continue;
                };
                let known = known.get(id);
                contents.bytes = contents.bytes.saturating_add(*bytes);
                contents.files += 1;
                contents.alone |= known.is_none();
                if let Some(known) = known {
                    contents.probable |= known.probable;
                    contents.linked |= known.linked;
                    // No folder has this name.
                    let name = format!("/{}", name.to_string_lossy());
                    contents.parts.push((name, known.digest));
                }
            }
        }
        inside
    }

    /// The folders that are equal, each before the ones inside it. A folder
    /// inside a copy of another one is listed as well.
    pub(super) fn equal(&self, known: &HashMap<(u64, u64), Known>) -> Vec<Group> {
        let mut inside = self.add_up(known);
        let shapes: HashMap<&Path, u128> = self
            .shapes
            .iter()
            .map(|shape| (shape.path.as_path(), shape.key))
            .collect();
        let mut order: Vec<PathBuf> = inside.keys().cloned().collect();
        order.sort_by_cached_key(|path| Reverse(path.components().count()));
        let mut same: HashMap<(u128, u128), Vec<(PathBuf, Contents)>> = HashMap::new();
        for path in order {
            let Some(mut contents) = inside.remove(&path) else {
                continue;
            };
            let digest = contents.digest();
            if let (Some(above), Some(name)) = (path.parent(), path.file_name())
                && let Some(above) = inside.get_mut(above)
            {
                above.take(name.to_string_lossy().into(), digest, &contents);
            }
            // The shape has the names of empty folders as well.
            if let Some(&shape) = shapes.get(path.as_path())
                && !contents.alone
                && !belongs_to_a_project(&path, self.chosen)
            {
                let key = (shape, digest);
                same.entry(key).or_default().push((path, contents));
            }
        }
        let mut same: Vec<_> = same.into_values().filter(|same| same.len() > 1).collect();
        // Everything inside a folder has at most its size, fewer or as many
        // files, and fewer folders inside each other.
        same.sort_by_cached_key(|same| {
            let Contents {
                bytes,
                files,
                depth,
                ..
            } = same[0].1;
            let first = same.iter().map(|(path, _)| path.clone()).min();
            (Reverse((bytes, files, depth)), first)
        });
        let guarded = Guarded::new();
        same.into_iter()
            .filter_map(|same| self.group(same, &guarded))
            .collect()
    }

    fn group(&self, same: Vec<(PathBuf, Contents)>, guarded: &Guarded) -> Option<Group> {
        let Contents {
            bytes,
            files: inside,
            ..
        } = same.first()?.1;
        let probable = same.iter().any(|(_, contents)| contents.probable);
        let twins: Vec<_> = same
            .into_iter()
            .filter_map(|(path, contents)| {
                let (_, stamp) = open(&path, Access::Inventory).ok()?;
                let stays = contents.linked
                    || self.fixed.iter().any(|fixed| fixed.starts_with(&path))
                    || guarded.keep(&path.to_string_lossy(), true);
                // A read-only file goes along with its folder.
                Some(Twin {
                    fixed: false,
                    ..Twin::new(path, stamp, stays)
                })
            })
            .collect();
        (twins.len() > 1).then(|| Group {
            inside,
            ..Group::new(bytes, probable, twins)
        })
    }
}

/// Whether a path is in one of these folders, or is one.
pub(super) fn within(path: &Path, folders: &HashSet<PathBuf>) -> bool {
    !folders.is_empty() && path.ancestors().any(|above| folders.contains(above))
}

/// Move a folder to the Recycle Bin. If it doesn't fit there, `ask` decides
/// whether its files are deleted instead. Every one of them is compared first
/// with the one that stays, which nobody can change until this is done.
pub(super) fn retire(
    twin: &Twin,
    staying: &[Twin],
    (cancel, progress): (&Arc<AtomicBool>, &Progress),
    transfer: Transfer<'_>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> Result<Retired, Explanation> {
    let failed = |error: io::Error| recycling::failure(&error, cancel);
    let (Some(expected), false, Some(parent)) = (&twin.stamp, twin.stays(), twin.path.parent())
    else {
        return Err(CHANGED);
    };
    let above = CleanupPins::new(parent).map_err(failed)?;
    let (handle, folder) = Whole::read(&twin.path, Some(&expected.id), cancel).map_err(failed)?;
    let _kept = same_elsewhere(&twin.path, folder.files(), staying, cancel).map_err(failed)??;
    folder
        .retire(handle, &above, (cancel, progress), transfer, ask)
        .map_err(failed)
}

/// Files that nobody can change, and the folder that they are in.
type Kept<'a> = (CleanupPins<'a>, Vec<fs::File>);

/// Hold a folder that stays, after making sure that it has every one of the
/// files that go in the same place, with the same contents.
fn same_elsewhere<'a>(
    going: &Path,
    files: &[Entry],
    staying: &'a [Twin],
    cancel: &AtomicBool,
) -> io::Result<Result<Kept<'a>, Explanation>> {
    let mut reason = GONE;
    for folder in staying {
        // Neither of them may be inside the other one.
        if folder.path.starts_with(going) || going.starts_with(&folder.path) {
            continue;
        }
        let Some(pins) = folder.stamp.as_ref().and_then(|expected| {
            let (_, now) = open(&folder.path, Access::Inventory).ok()?;
            let pins = CleanupPins::new(&folder.path).ok()?;
            (now.directory && now.id == expected.id).then_some(pins)
        }) else {
            continue;
        };
        match compare(going, files, &folder.path, cancel)? {
            Ok(kept) => return Ok(Ok((pins, kept))),
            Err(why) => reason = why,
        }
    }
    Ok(Err(reason))
}

fn compare(
    going: &Path,
    files: &[Entry],
    staying: &Path,
    cancel: &AtomicBool,
) -> io::Result<Result<Vec<fs::File>, Explanation>> {
    let mut lanes = Lanes::default();
    let (from, to) = (lanes.drive(going), lanes.drive(staying));
    // Both are read at once, so the slower drive decides.
    let lane = if lanes.media[to] == Medium::Solid {
        from
    } else {
        to
    };
    let over = AtomicBool::new(false);
    let results = threads::map_lanes(
        lanes.media,
        files.len(),
        |_| lane,
        |index| {
            if stopped(cancel) || over.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let same = compare_file(going, &files[index], staying, cancel);
            if !matches!(same, Ok(Ok(_))) {
                over.store(true, Ordering::Relaxed);
            }
            same
        },
    );
    let mut kept = Vec::with_capacity(files.len());
    let mut stop = None;
    for result in results {
        match result {
            Ok(Ok(file)) => kept.push(file),
            Ok(Err(reason)) => return Ok(Err(reason)),
            // The others were only told to stop.
            Err(error) if error.kind() == io::ErrorKind::Interrupted => stop = Some(error),
            Err(error) => return Err(error),
        }
    }
    stop.map_or(Ok(Ok(kept)), Err)
}

/// Compare one file that goes with the one in the same place that stays, and
/// hold that.
fn compare_file(
    going: &Path,
    entry: &Entry,
    staying: &Path,
    cancel: &AtomicBool,
) -> io::Result<Result<fs::File, Explanation>> {
    let place = entry.path.strip_prefix(going).map_err(|_| changed())?;
    let (file, now) = open(&entry.path, Access::Along)?;
    if now != entry.stamp {
        return Err(changed());
    }
    let Ok((other, stamp)) = open(&staying.join(place), Access::Keep) else {
        return Ok(Err(GONE));
    };
    let same = !stamp.directory
        && stamp.id != now.id
        && stamp.bytes == now.bytes
        && equal(&file, &other, now.bytes, cancel)?;
    Ok(if same { Ok(other) } else { Err(DIFFERENT) })
}

#[cfg(test)]
mod tests {
    use super::super::{super::tests::Fixture, *};
    use crate::Core::threads::with_threads;

    const LARGE: usize = 200_000;

    fn write(path: PathBuf, seed: u8, length: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let data: Vec<u8> = (0..length).map(|i| (i % 251) as u8 ^ seed).collect();
        fs::write(path, data).unwrap();
    }

    /// A folder with a large file, a small one, an empty one and an empty
    /// folder. Later ones are newer.
    fn folder(root: &Path, name: &str, age: u64) -> PathBuf {
        let folder = root.join(name);
        write(folder.join("large"), 1, LARGE);
        write(folder.join("inside/small"), 2, 70);
        write(folder.join("inside/empty"), 0, 0);
        fs::create_dir(folder.join("nothing")).unwrap();
        date(&folder, age);
        folder
    }

    /// Windows goes by the day on which something was made. Two folders made in
    /// a row can have the same one, so that is set as well.
    fn date(path: &Path, age: u64) {
        let time = SystemTime::now() - Duration::from_secs(age * 86_400);
        let times = fs::FileTimes::new().set_modified(time);
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        let times = {
            use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
            use windows_sys::Win32::Storage::FileSystem::*;
            // Windows has to be asked for both: a folder, and setting a date.
            options
                .access_mode(FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
            times.set_created(time)
        };
        options.open(path).unwrap().set_times(times).unwrap();
    }

    fn find(root: &Path) -> Found {
        find_in(vec![root.to_owned()])
    }

    fn find_in(folders: Vec<PathBuf>) -> Found {
        let place = Search {
            folders,
            least: 1000,
            samples: false,
            without: Default::default(),
        };
        let go = AtomicBool::new(false);
        search(&place, &Private(Vec::new()), &go, &Watch::default()).unwrap()
    }

    fn paths(root: &Path, twins: &[Twin]) -> Vec<String> {
        twins
            .iter()
            .map(|twin| {
                let path = twin.path.strip_prefix(root).unwrap();
                path.to_str().unwrap().replace('\\', "/")
            })
            .collect()
    }

    #[test]
    fn folders_with_the_same_files_are_found_as_a_whole() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        folder(root, "Holiday", 9);
        folder(root, "Backup/Holiday", 5);
        // One byte is different, a name is different, or a file is missing.
        folder(root, "Edited", 4);
        write(root.join("Edited/inside/small"), 3, 70);
        folder(root, "Renamed", 3);
        fs::rename(root.join("Renamed/large"), root.join("Renamed/big")).unwrap();
        folder(root, "Missing", 2);
        fs::remove_file(root.join("Missing/inside/empty")).unwrap();
        folder(root, "Bare", 1);
        fs::remove_dir(root.join("Bare/nothing")).unwrap();
        for threads in [1, 2, 5] {
            let found = with_threads(threads, || find(root));
            assert_eq!(found.folders.len(), 1);
            let group = &found.folders[0];
            assert_eq!(paths(root, &group.twins), ["Holiday", "Backup/Holiday"]);
            assert_eq!((group.inside, group.bytes), (3, LARGE as u64 + 70));
            assert!(!group.probable && group.twins.iter().all(|twin| !twin.stays()));
            // Only files of at least the chosen size are listed by themselves.
            assert_eq!(found.groups.len(), 1);
            assert_eq!(found.groups[0].twins.len(), 6);
            assert_eq!(found.missed, 0);
            // The one in the copy goes with that.
            let listed = found.listed(false);
            let sizes: Vec<_> = listed.iter().map(|group| group.twins.len()).collect();
            assert_eq!(sizes, [5, 2]);
            assert_eq!(paths(root, &listed[0].covered), ["Backup/Holiday/large"]);
            assert_eq!(listed[1].inside, 3);
            assert_eq!(found.listed(true).len(), 1);
        }
        // The folder that was chosen has nothing to be compared with.
        let chosen = ["Holiday", "Backup"].map(|name| root.join(name)).to_vec();
        assert!(find_in(chosen).folders.is_empty());
    }

    #[test]
    fn a_folder_inside_a_copy_is_listed_once_that_is_gone() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        for (name, age) in [("A", 9), ("B", 8)] {
            folder(root, &format!("{name}/more"), age);
            write(root.join(name).join("extra"), 7, 5000);
            date(&root.join(name), age);
        }
        folder(root, "C/more", 7);
        let found = find(root);
        let names: Vec<_> = found
            .folders
            .iter()
            .map(|g| paths(root, &g.twins))
            .collect();
        assert_eq!(names, [vec!["A", "B"], vec!["A/more", "B/more", "C/more"]]);
        let listed = found.listed(false);
        let names: Vec<_> = listed.iter().map(|g| paths(root, &g.twins)).collect();
        assert_eq!(names, [vec!["A", "B"], vec!["A/more", "C/more"]]);
        assert_eq!(paths(root, &listed[1].covered), ["B/more"]);
        // If the older one goes, the other one comes back.
        let left = found.without(&[root.join("A")].into());
        assert_eq!(left.folders.len(), 1);
        let listed = left.listed(false);
        assert_eq!(paths(root, &listed[0].twins), ["B/more", "C/more"]);
        assert_eq!(left.groups[0].twins.len(), 2);
        // A folder that has lost a file isn't equal to the others any more.
        let left = found.without(&[root.join("A/more/large")].into());
        assert_eq!(left.folders.len(), 1);
        assert_eq!(paths(root, &left.folders[0].twins), ["B/more", "C/more"]);
    }

    #[test]
    fn what_a_tool_made_for_a_project_only_goes_with_the_project() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        for name in ["one", "two"] {
            folder(root, &format!("{name}/node_modules/library"), 1);
            folder(root, &format!("{name}/.git/objects"), 1);
            write(root.join(name).join("code"), name.len() as u8, 50);
            write(root.join(name).join(name), 0, 50);
        }
        let found = find(root);
        assert!(found.folders.is_empty());
        assert_eq!(found.groups.len(), 1);
        // Whole copies of a project are offered, and so is what is in such a
        // folder if that was chosen.
        let copy = folder(root, "copy/project", 1);
        folder(&copy, "vendor/library", 1);
        let other = folder(root, "other/project", 1);
        folder(&other, "vendor/library", 1);
        let listed = find(root).listed(false);
        let folders: Vec<_> = listed.iter().filter(|group| group.inside > 0).collect();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].inside, 6);
        assert_eq!(paths(root, &folders[0].twins).len(), 2);
        let chosen = vec![copy.join("vendor"), other.join("vendor")];
        let found = find_in(chosen);
        assert_eq!(found.folders.len(), 1);
    }

    #[test]
    fn a_folder_with_something_that_stays_cannot_go() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        let old = folder(root, "old", 9);
        let new = folder(root, "new", 5);
        // A second name keeps a file in its place, and its folder too.
        fs::hard_link(new.join("inside/empty"), root.join("name")).unwrap();
        let found = find(root);
        let group = &found.folders[0];
        assert!(!group.twins[0].stays() && group.twins[1].stays());
        // The other one is the copy now, so its files aren't listed.
        assert_eq!(group.extras(false), [0]);
        assert_eq!(found.listed(false).len(), 1);
        fs::hard_link(old.join("inside/empty"), root.join("another")).unwrap();
        let found = find(root);
        assert!(found.folders[0].twins.iter().all(Twin::stays));
        let listed = found.listed(false);
        assert_eq!((listed.len(), listed[0].inside), (1, 0));
        // Something that isn't searched may be different.
        fs::remove_file(root.join("name")).unwrap();
        fs::remove_file(root.join("another")).unwrap();
        assert!(find(root).folders[0].twins.iter().all(|twin| !twin.stays()));
        fs::create_dir(new.join("AppData")).unwrap();
        fs::create_dir(old.join("AppData")).unwrap();
        assert!(find(root).folders.is_empty());
    }

    #[test]
    fn read_only_files_go_along_with_their_folder_but_are_never_deleted() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let set = |path: &Path, readonly: bool| {
            let mut rights = fs::metadata(path).unwrap().permissions();
            rights.set_readonly(readonly);
            fs::set_permissions(path, rights).unwrap();
        };
        for large in [false, true] {
            let fixture = Fixture::new();
            let root = &fixture.0;
            folder(root, "old", 9);
            let new = folder(root, "new", 5);
            set(&new.join("inside/small"), true);
            let found = find(root);
            assert!(!found.folders[0].twins[1].stays());
            let bin = root.join("bin");
            let moved: whole::Transfer<'_> = &|path, _, verify| {
                assert!(verify());
                if large {
                    return Err(platform::oversized_error());
                }
                fs::rename(path, &bin)
            };
            let (out, gone) = try_it(&found, moved, true);
            if large {
                assert_eq!((out.removed, out.skipped, gone.len()), (2, 1, 2));
                assert!(new.join("inside/small").exists());
                set(&new.join("inside/small"), false);
            } else {
                assert_eq!((out.recycled_files, out.skipped, gone.len()), (3, 0, 1));
                assert!(!new.exists());
                set(&bin.join("inside/small"), false);
            }
        }
    }

    type Tried = (Outcome, HashSet<PathBuf>);

    /// The newest folder goes, and the others stay.
    fn try_it(found: &Found, transfer: whole::Transfer<'_>, ask: bool) -> Tried {
        let group = &found.folders[0];
        let last = group.twins.len() - 1;
        let choice = Choice {
            symbolic: false,
            bytes: group.bytes,
            inside: group.inside,
            going: vec![group.twins[last].clone()],
            staying: group.twins[..last].to_vec(),
        };
        let choices = std::slice::from_ref(&choice);
        let go = Arc::new(AtomicBool::new(false));
        let file = |_: &Path, _: &fs::File| panic!("no file was chosen");
        let progress = Progress::default();
        let asked = |_: &Twin, _: &Choice, _: &io::Error| ask;
        let result = recycle_with(choices, &go, &progress, file, transfer, asked);
        let state = progress.snapshot();
        assert_eq!(
            (state.finished, state.total),
            (choice.inside, choice.inside)
        );
        result
    }

    #[test]
    fn a_folder_goes_as_one_item_while_an_equal_one_stays() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let root = &fixture.0;
        let old = folder(root, "old", 9);
        let new = folder(root, "new", 5);
        let bin = root.join("bin");
        let moved: whole::Transfer<'_> = &|path, _, verify| {
            assert!(verify());
            fs::rename(path, &bin)
        };
        let (out, gone) = try_it(&find(root), moved, false);
        assert_eq!((out.removed, out.recycled_files, out.skipped), (3, 3, 0));
        assert_eq!((out.recycled_bytes, out.bytes), (LARGE as u64 + 70, 0));
        assert_eq!(gone, [new.clone()].into());
        assert!(!new.exists() && bin.join("inside/small").exists());
        assert!(old.join("large").exists());
    }

    #[test]
    fn a_folder_stays_if_anything_in_it_or_in_the_other_one_changed() {
        let never: whole::Transfer<'_> = &|_, _, _| panic!("must not be moved");
        type Change = fn(&Path, &Path);
        let cases: [(Change, &str); 5] = [
            (|old, _| write(old.join("inside/small"), 9, 70), DIFFERENT.0),
            (|old, _| fs::remove_file(old.join("large")).unwrap(), GONE.0),
            (|_, new| write(new.join("more"), 1, 5), GONE.0),
            (
                |old, _| {
                    // The same names, but another folder.
                    fs::rename(old, old.with_extension("away")).unwrap();
                    folder(old.parent().unwrap(), "old", 9);
                },
                GONE.0,
            ),
            (
                |old, new| {
                    fs::remove_file(new.join("large")).unwrap();
                    fs::hard_link(old.join("large"), new.join("large")).unwrap();
                },
                CHANGED.0,
            ),
        ];
        for (index, (change, reason)) in cases.into_iter().enumerate() {
            let fixture = Fixture::new();
            let old = folder(&fixture.0, "old", 9);
            let new = folder(&fixture.0, "new", 5);
            let found = find(&fixture.0);
            change(&old, &new);
            let (out, gone) = try_it(&found, never, true);
            assert_eq!((out.removed, out.skipped), (0, 1), "{index}");
            assert!(gone.is_empty() && new.join("inside/small").exists());
            if index != 4 {
                assert_eq!(out.skips[0].reason, reason, "{index}");
            }
        }
    }

    #[test]
    fn a_change_at_the_last_moment_stops_the_move() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        for change in 0..3 {
            let fixture = Fixture::new();
            folder(&fixture.0, "old", 9);
            let new = folder(&fixture.0, "new", 5);
            let late: whole::Transfer<'_> = &|path, _, verify| {
                assert!(verify());
                match change {
                    0 => write(path.join("inside/new"), 1, 1),
                    1 => write(path.join("inside/small"), 5, 71),
                    _ => fs::remove_file(path.join("inside/empty")).unwrap(),
                }
                assert!(!verify());
                Err(changed())
            };
            let (out, gone) = try_it(&find(&fixture.0), late, false);
            assert_eq!((out.removed, out.skipped), (0, 1));
            assert_eq!(out.skips[0].reason, CHANGED.0);
            assert!(gone.is_empty() && new.exists());
        }
    }

    #[test]
    fn a_folder_too_large_for_the_recycle_bin_is_only_deleted_after_a_yes() {
        let full: whole::Transfer<'_> = &|_, _, _| Err(platform::oversized_error());
        let fixture = Fixture::new();
        let root = &fixture.0;
        let old = folder(root, "old", 9);
        let new = folder(root, "new", 5);
        let found = find(root);
        let (out, gone) = try_it(&found, full, false);
        assert_eq!((out.removed, out.skipped), (0, 1));
        assert_eq!(
            out.skips[0].reason,
            "The item was too large for the Recycle Bin."
        );
        assert!(gone.is_empty() && new.join("large").exists());
        let (out, gone) = try_it(&found, full, true);
        assert_eq!((out.removed, out.recycled_files, out.skipped), (3, 0, 0));
        assert_eq!((out.recycled_bytes, out.bytes), (0, LARGE as u64 + 70));
        assert_eq!(gone, [new.clone()].into());
        assert!(!new.exists() && old.join("inside/empty").exists());
    }

    #[test]
    fn a_file_that_changes_while_the_question_is_open_is_not_deleted() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        folder(root, "old", 9);
        let new = folder(root, "new", 5);
        let found = find(root);
        let change: whole::Transfer<'_> = &|path, _, _| {
            write(path.join("inside/small"), 8, 90);
            write(path.join("inside/another"), 8, 9);
            Err(platform::oversized_error())
        };
        let (out, gone) = try_it(&found, change, true);
        assert_eq!((out.removed, out.skipped), (2, 1));
        assert_eq!(out.skips[0].title, "small");
        assert_eq!(gone.len(), 2);
        assert!(new.join("inside/small").exists() && new.join("inside/another").exists());
        assert!(!new.join("large").exists());
        assert!(found.without(&gone).folders.is_empty());
    }
}
