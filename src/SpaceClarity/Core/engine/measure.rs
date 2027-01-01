//! Check cleanup locations on several threads. Nothing here removes a file.
//! A result lists exactly the files that were opened and checked, in the
//! order they were found, so the review is the same on every computer.
use super::*;
use crate::Core::{
    spacemap::{
        DirGuard,
        walk::{self, Begin, Folder, Opened, Parts, Survey},
    },
    threads::{Lanes, Plan},
};
use std::{
    ops::Range,
    sync::atomic::{AtomicU64, AtomicUsize},
};

/// What a walk may go through.
#[derive(Clone, Copy)]
pub(super) enum Walk<'a> {
    Cleanup(&'a ProtectedDirectories),
    /// Offered as a single folder. A missing entry, a recent change or an
    /// excluded subtree makes the inventory incomplete and rules it out.
    Leftover(&'a ProtectedDirectories, u64),
    /// A folder that somebody chose, which goes to the Recycle Bin as one
    /// item. What Explorer keeps in a folder goes with it. Anything else
    /// that belongs to Windows keeps the folder in place.
    Whole(&'a ProtectedDirectories),
    Managed,
}

impl Walk<'_> {
    pub(super) fn strict(self) -> bool {
        matches!(self, Self::Leftover(..) | Self::Whole(_))
    }

    pub(super) fn allows(self, path: &Path, stamp: &Stamp) -> bool {
        match self {
            Self::Cleanup(protected) | Self::Leftover(protected, _) => {
                stamp.cleanup_allowed() && !protected.contains(&stamp.id)
            }
            Self::Whole(protected) => {
                (stamp.cleanup_allowed() || stamp.explorer_file(path))
                    && !protected.contains(&stamp.id)
            }
            Self::Managed => true,
        }
    }

    fn old_enough(self, stamp: &Stamp, progress: Option<&Progress>) -> bool {
        let Self::Leftover(_, age) = self else {
            return true;
        };
        if stamp.readonly {
            if let Some(p) = progress {
                p.exclude_readonly_leftover();
            }
            return false;
        }
        old_enough(stamp.modified, age)
    }

    fn open(self, entry: &ScanEntry, path: &Path) -> io::Result<(fs::File, Stamp)> {
        if self.strict() {
            fs_guard::open_enumerated(entry).map(|(file, stamp, _)| (file, stamp))
        } else {
            open(path, Access::Inventory)
        }
    }

    /// Open a folder that was listed. The frame keeps it in place while its
    /// own object is checked. A failed guard skips the subtree; there is no
    /// less restrictive fallback.
    pub(super) fn folder(
        self,
        path: &Path,
        expected: Option<u64>,
        progress: Option<&Progress>,
    ) -> Option<(Frame, Stamp)> {
        if (matches!(self, Self::Cleanup(_) | Self::Leftover(..)) && is_runtime(path))
            || !regular_absolute(path)
        {
            return None;
        }
        let frame = Frame::open(path, expected).ok()?;
        let entry = ScanEntry::Directory(path.to_owned(), expected);
        let (_handle, stamp) = self.open(&entry, path).ok()?;
        (stamp.directory && self.old_enough(&stamp, progress) && self.allows(path, &stamp))
            .then_some((frame, stamp))
    }

    /// Open a file that was listed, while its folder is still held.
    pub(super) fn file(
        self,
        entry: &ScanEntry,
        progress: Option<&Progress>,
    ) -> Option<(fs::File, Stamp)> {
        let ScanEntry::File(path, ..) = entry else {
            return None;
        };
        if !regular_absolute(path) {
            return None;
        }
        let (handle, stamp) = self.open(entry, path).ok()?;
        (!stamp.directory && self.old_enough(&stamp, progress) && self.allows(path, &stamp))
            .then_some((handle, stamp))
    }
}

/// What was measured at one location.
pub(super) enum Measured {
    /// Nothing here can be offered, or it could not be read.
    Nothing,
    /// Read, and there is nothing to clean in it.
    Empty,
    /// Windows or Steam removes it as a whole. Its files were only counted.
    System {
        bytes: u64,
        files: u64,
    },
    Files(Files),
    Bin(io::Result<(Vec<platform::BinItem>, (u64, u64))>),
}

pub(super) struct Files {
    root: Stamp,
    /// With the space that each file takes up, if the drive could tell.
    entries: Vec<(Entry, Option<u64>)>,
    dirs: Vec<Entry>,
}

/// Held for one location while its files are listed.
pub(super) struct Location {
    index: usize,
    parents: Vec<DirGuard>,
    /// `None` for what Windows or Steam removes as a whole.
    root: Option<Stamp>,
    windows: Option<WindowsTarget>,
}

/// Kept from one folder or one batch of files.
#[derive(Default)]
pub(super) struct Found {
    entries: Vec<(Entry, Option<u64>)>,
    dirs: Vec<Entry>,
    bytes: u64,
    files: u64,
    /// Something here keeps the whole location from being offered: a change
    /// in a project's build, or a file among its packages that can't go.
    kept: bool,
}

pub(super) struct Locations<'a> {
    rules: &'a [Rule],
    protected: Option<&'a ProtectedDirectories>,
    cancel: &'a AtomicBool,
    progress: Option<&'a Progress>,
    include_readonly_caches: bool,
    /// Bytes found so far at each location. Several are read at once, and
    /// the window shows one after the other.
    found: Vec<AtomicU64>,
    shown: AtomicUsize,
}

impl<'a> Locations<'a> {
    pub(super) fn new(
        rules: &'a [Rule],
        protected: Option<&'a ProtectedDirectories>,
        cancel: &'a AtomicBool,
        progress: Option<&'a Progress>,
        include_readonly_caches: bool,
    ) -> Self {
        Self {
            rules,
            protected,
            cancel,
            progress,
            include_readonly_caches,
            found: rules.iter().map(|_| AtomicU64::new(0)).collect(),
            shown: AtomicUsize::new(usize::MAX),
        }
    }

    /// Measure part of the locations with the access this thread has.
    /// `lead` gets the results in order.
    pub(super) fn read<R>(
        &self,
        part: Range<usize>,
        background: bool,
        lead: impl FnOnce(&mut dyn FnMut() -> Option<Measured>) -> R,
    ) -> R {
        let mut lanes = Lanes::default();
        let places: Vec<_> = self.rules[part.clone()]
            .iter()
            .map(|rule| {
                if rule.path.as_os_str().is_empty() {
                    lanes.separate()
                } else {
                    lanes.drive(&rule.path)
                }
            })
            .collect();
        let plan = Plan::new(lanes.media).background(background);
        let run = Run {
            locations: self,
            first: part.start,
        };
        walk::walk(&run, plan, &places, self.cancel, lead)
    }

    /// Show what has been found at this location so far.
    pub(super) fn show(&self, index: usize) {
        self.shown.store(index, Ordering::Release);
        self.grow(index, 0);
    }

    fn grow(&self, index: usize, bytes: u64) {
        let total = self.found[index]
            .fetch_add(bytes, Ordering::AcqRel)
            .saturating_add(bytes);
        if let Some(p) = self.progress
            && self.shown.load(Ordering::Acquire) == index
            && total >= self.rules[index].min_bytes
        {
            p.measured(total);
        }
    }

    fn examine(&self) {
        if let Some(p) = self.progress {
            p.examine(1);
        }
    }

    fn mode(&self, location: &Location) -> Walk<'_> {
        let rule = &self.rules[location.index];
        match self.protected {
            Some(protected) if location.root.is_some() => match rule.action {
                Action::Leftover => Walk::Leftover(protected, rule.min_age_days),
                _ => Walk::Cleanup(protected),
            },
            _ => Walk::Managed,
        }
    }

    /// Keep a file if the rule offers it. A file that belongs to an earlier
    /// location is taken out later, when the locations are put in order.
    fn collect(
        &self,
        location: &Location,
        path: PathBuf,
        stamp: Stamp,
        file: &fs::File,
        found: &mut Found,
    ) {
        let rule = &self.rules[location.index];
        let covered = location
            .windows
            .is_none_or(|target| target.accepts(&rule.path, &path))
            && catalog::accepts_project_file(rule, &path)
            && catalog::accepts_custom(rule, &path);
        if covered && eligible_file(&stamp, rule, self.include_readonly_caches) {
            let allocated = fs_guard::allocation(file, &stamp);
            found.bytes = found.bytes.saturating_add(stamp.bytes);
            found.entries.push((Entry { path, stamp }, allocated));
        } else if rule.group == catalog::PROJECTS {
            // Half a build is no use to a tool that takes it for a whole one.
            found.kept |= catalog::all_or_nothing(rule) || (covered && recent(&stamp, rule));
        }
    }
}

pub(super) fn link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.is_symlink()
}

fn managed_file(path: &Path) -> Option<u64> {
    match open(path, Access::Inventory) {
        Ok((_handle, stamp)) if !stamp.directory => Some(stamp.bytes),
        // Windows can deny opening hiberfil.sys even for attributes.
        // The caller already holds and revalidates all parent pins.
        Err(e)
            if path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("hiberfil.sys"))
                && (e.kind() == io::ErrorKind::PermissionDenied
                    || e.raw_os_error() == Some(32)) =>
        {
            let current = fs::symlink_metadata(path).ok()?;
            (current.is_file() && !link(&current)).then_some(current.len())
        }
        _ => None,
    }
}

impl Location {
    fn measured(&self, parts: Vec<Found>) -> Measured {
        let Some(root) = &self.root else {
            let (bytes, files) = parts.iter().fold((0u64, 0), |(bytes, files), part| {
                (bytes.saturating_add(part.bytes), files + part.files)
            });
            return if revalidate_read_directories(&self.parents).is_ok() {
                Measured::System { bytes, files }
            } else {
                Measured::Nothing
            };
        };
        // Not the same as an empty location. The history would take it for one.
        if parts.iter().any(|part| part.kept) {
            return Measured::Nothing;
        }
        let mut entries = Vec::new();
        let mut dirs = Vec::new();
        entries.reserve_exact(parts.iter().map(|part| part.entries.len()).sum());
        for part in parts {
            entries.extend(part.entries);
            dirs.extend(part.dirs);
        }
        if revalidate_read_directories(&self.parents).is_err() {
            return Measured::Nothing;
        }
        if entries.is_empty() {
            return Measured::Empty;
        }
        Measured::Files(Files {
            root: root.clone(),
            entries,
            dirs,
        })
    }
}

/// The locations read together, with the same access.
struct Run<'a, 'b> {
    locations: &'b Locations<'a>,
    first: usize,
}

impl Run<'_, '_> {
    fn removable(&self, index: usize) -> Option<Begin<Self>> {
        let all = self.locations;
        let rule = &all.rules[index];
        let protected = all.protected?;
        if stopped(all.cancel) || unsafe_root(&rule.path) {
            return None;
        }
        let windows = rule.windows_target();
        if (rule.action.windows_cleanup() && windows.is_none())
            || (rule.action == Action::Leftover
                && (!rule.leftover_target() || !catalog::user_access_active()))
        {
            return None;
        }
        let parents = hold_read_directories(rule.path.parent()?).ok()?;
        let tree = rule.action.directory();
        let frame = if tree {
            Some(Frame::open(&rule.path, None).ok()?)
        } else {
            None
        };
        let (handle, root) = open(&rule.path, Access::Inventory).ok()?;
        all.examine();
        #[cfg(windows)]
        if let Some(drive) = parents.first().and_then(DirGuard::unindexed_drive) {
            if let Some(p) = all.progress {
                p.exclude_unindexed_drive(drive);
            }
            return None;
        }
        if rule.action == Action::Leftover && root.readonly {
            if let Some(p) = all.progress {
                p.exclude_readonly_leftover();
            }
            return None;
        }
        if root.directory != tree
            || (tree && is_runtime(&rule.path))
            || !root.cleanup_allowed()
            || (rule.action == Action::Leftover && !old_enough(root.modified, rule.min_age_days))
            || protected.contains(&root.id)
        {
            return None;
        }
        // A separate catalogue rule may start inside a protected directory, bypassing
        // the tree walk above it. Check every already-guarded ancestor too.
        for parent in rule.path.parent()?.ancestors() {
            if protected.contains(&open(parent, Access::Inventory).ok()?.1.id) {
                return None;
            }
        }
        let location = Location {
            index,
            parents,
            root: Some(root.clone()),
            windows,
        };
        let mut found = Found::default();
        Some(match frame {
            Some(root) => Begin::Walk {
                tree: location,
                root,
                place: (),
                found,
            },
            None => {
                all.collect(&location, rule.path.clone(), root, &handle, &mut found);
                all.grow(index, found.bytes);
                Begin::Done(location.measured(vec![found]))
            }
        })
    }

    /// System-managed items are shown as estimates. Their tools act on the whole
    /// item (e.g. one Steam game), so no removal list is constructed for them.
    fn managed(&self, index: usize) -> Option<Begin<Self>> {
        let all = self.locations;
        let path = &all.rules[index].path;
        if stopped(all.cancel) || !regular_absolute(path) {
            return None;
        }
        let parents = hold_read_directories(path.parent()?).ok()?;
        let meta = fs::symlink_metadata(path).ok()?;
        if link(&meta) {
            return None;
        }
        all.examine();
        if meta.is_file() {
            let bytes = if all.rules[index].action == Action::DockerCache {
                all.rules[index].min_bytes
            } else {
                managed_file(path)?
            };
            revalidate_read_directories(&parents).ok()?;
            return Some(Begin::Done(Measured::System { bytes, files: 1 }));
        }
        if !meta.is_dir() {
            return None;
        }
        Some(Begin::Walk {
            root: Frame::open(path, None).ok()?,
            tree: Location {
                index,
                parents,
                root: None,
                windows: None,
            },
            place: (),
            found: Found::default(),
        })
    }
}

impl Survey for Run<'_, '_> {
    type Tree = Location;
    type Place = ();
    type Found = Found;
    type Output = Measured;

    fn begin(&self, tree: usize) -> Begin<Self> {
        let index = self.first + tree;
        let all = self.locations;
        let action = all.rules[index].action;
        let begun = if action == Action::RecycleBin {
            Some(Begin::Done(Measured::Bin(platform::bin_items(all.cancel))))
        } else if action.removes_files() {
            self.removable(index)
        } else if action.inspect_only() && all.rules[index].group != catalog::MODELS {
            // A row for information only has no files to review.
            None
        } else {
            self.managed(index)
        };
        begun.unwrap_or(Begin::Done(Measured::Nothing))
    }

    fn open(
        &self,
        location: &Location,
        path: &Path,
        expected: Option<u64>,
        _: &(),
    ) -> Opened<Found> {
        let mode = self.locations.mode(location);
        match mode.folder(path, expected, self.locations.progress) {
            Some((frame, stamp)) => {
                let mut found = Found::default();
                // Windows owns its directory structure, even when empty.
                if location.root.is_some() && location.windows.is_none() {
                    found.dirs.push(Entry {
                        path: path.to_owned(),
                        stamp,
                    });
                }
                Opened::Folder(frame, found)
            }
            None if mode.strict() => Opened::Lost(changed()),
            None if catalog::all_or_nothing(&self.locations.rules[location.index]) => {
                Opened::Skip(Some(Found {
                    kept: true,
                    ..Found::default()
                }))
            }
            None => Opened::Skip(None),
        }
    }

    fn list(
        &self,
        location: &Location,
        folder: &mut Folder<'_, Self>,
        _: &(),
        _: &mut Found,
    ) -> io::Result<()> {
        let strict = self.locations.mode(location).strict();
        let rule = &self.locations.rules[location.index];
        loop {
            folder.go_on()?;
            // Windows enumerates the held directory handle itself. Do not follow
            // a path that might now resolve to a newly created junction.
            let Some(entry) = folder.next()? else {
                return Ok(());
            };
            self.locations.examine();
            match entry {
                ScanEntry::Skipped if strict => return Err(changed()),
                ScanEntry::Skipped => (),
                ScanEntry::Directory(path, _) if !catalog::enters_folder(rule, &path) => (),
                ScanEntry::Directory(path, expected) => folder.enter(path, expected, ()),
                file => folder.check(file),
            }
        }
    }

    fn files(&self, location: &Location, files: Vec<ScanEntry>) -> io::Result<Found> {
        let mode = self.locations.mode(location);
        let together = catalog::all_or_nothing(&self.locations.rules[location.index]);
        let mut found = Found::default();
        for file in files {
            if stopped(self.locations.cancel) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let Some((handle, stamp)) = mode.file(&file, self.locations.progress) else {
                if mode.strict() {
                    return Err(changed());
                }
                // Such as a file that has a second name in a package store.
                found.kept |= together;
                continue;
            };
            let ScanEntry::File(path, ..) = file else {
                continue;
            };
            if location.root.is_some() {
                self.locations
                    .collect(location, path, stamp, &handle, &mut found);
            } else {
                found.bytes = found.bytes.saturating_add(stamp.bytes);
                found.files += 1;
            }
        }
        self.locations.grow(location.index, found.bytes);
        Ok(found)
    }

    fn finish(&self, _: usize, location: &Location, found: io::Result<Parts<Found>>) -> Measured {
        // A path or identity change invalidates the entire location. No
        // measurements from a redirected subtree enter a live review.
        let Ok(found) = found else {
            return Measured::Nothing;
        };
        let mut parts = Vec::new();
        found.all(|part| parts.push(part));
        location.measured(parts)
    }
}

/// Turn a measurement into a row for review. Every file belongs to the first
/// location that lists it, so the caller goes through them in order.
pub(super) fn finding(
    rule: Rule,
    measured: Measured,
    known: &mut HashSet<Identity>,
    protected: Option<&ProtectedDirectories>,
    cancelled: bool,
) -> Option<Finding> {
    let files = match measured {
        Measured::Nothing | Measured::Empty => return None,
        Measured::Bin(listing) => return bin_row(rule, listing, cancelled),
        Measured::System { bytes, files } => {
            return (bytes != 0 && bytes >= rule.min_bytes).then(|| Finding {
                rule,
                bytes,
                files,
                review: Arc::new(Review::System),
            });
        }
        Measured::Files(files) => files,
    };
    let mut bytes = 0u64;
    let mut readonly_files = 0;
    let mut allocated = Some(0u64);
    let mut overlap = false;
    let mut entries: Vec<_> = files
        .entries
        .into_iter()
        .filter_map(|(entry, size)| {
            if known.contains(&entry.stamp.id) {
                overlap = true;
                return None;
            }
            allocated = allocated.and_then(|sum| sum.checked_add(size?));
            readonly_files += u64::from(entry.stamp.readonly);
            bytes = bytes.saturating_add(entry.stamp.bytes);
            Some(entry)
        })
        .collect();
    if entries.is_empty() || bytes < rule.min_bytes || (rule.action == Action::Leftover && overlap)
    {
        return None;
    }
    entries.sort_by_key(|entry| !catalog::goes_first(&rule, &entry.path));
    known.extend(entries.iter().map(|entry| entry.stamp.id.clone()));
    let mut dirs = files.dirs;
    // Children must be empty and removed before their parents.
    dirs.reverse();
    let reviewed = Box::new(rule.clone());
    Some(Finding {
        rule,
        bytes,
        files: entries.len() as u64,
        review: Arc::new(Review::Files {
            reviewed,
            protected: protected?.clone(),
            root: files.root,
            readonly_files,
            allocated,
            entries,
            dirs,
        }),
    })
}

/// Measure one location by itself.
#[cfg(test)]
pub(super) fn inventory_outside_protected_directories(
    rule: Rule,
    cancel: &AtomicBool,
    known: &mut HashSet<Identity>,
    progress: Option<&Progress>,
    include_readonly_caches: bool,
    protected: &ProtectedDirectories,
) -> Option<Finding> {
    let rules = [rule];
    let locations = Locations::new(
        &rules,
        Some(protected),
        cancel,
        progress,
        include_readonly_caches,
    );
    let measured = locations.read(0..1, false, |next| next())?;
    let [rule] = rules;
    finding(rule, measured, known, Some(protected), stopped(cancel))
}

#[cfg(test)]
pub(super) fn managed_size(
    path: &Path,
    cancel: &AtomicBool,
    progress: Option<&Progress>,
) -> Option<(u64, u64)> {
    let rules = [Rule {
        id: "managed".into(),
        label: "Managed".into(),
        detail: String::new(),
        running: false,
        path: path.to_owned(),
        action: Action::WindowsOld,
        group: "Windows.old".into(),
        default_selected: false,
        min_age_days: 0,
        min_bytes: 0,
        reach: Default::default(),
    }];
    let locations = Locations::new(&rules, None, cancel, progress, false);
    match locations.read(0..1, false, |next| next())? {
        Measured::System { bytes, files } => Some((bytes, files)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;
    use crate::Core::threads::with_threads;

    fn rule(path: PathBuf, action: Action) -> Rule {
        Rule {
            id: path.display().to_string(),
            label: "Fixture".into(),
            detail: String::new(),
            running: false,
            path,
            action,
            group: "Temporary".into(),
            default_selected: true,
            min_age_days: 0,
            min_bytes: 0,
            reach: Default::default(),
        }
    }

    /// Everything about the rows that a review or a removal depends on.
    fn rows(rules: &[Rule], protected: &ProtectedDirectories, progress: &Progress) -> Vec<String> {
        let stop = AtomicBool::new(false);
        let locations = Locations::new(rules, Some(protected), &stop, Some(progress), false);
        let mut known = HashSet::new();
        progress.prepare(rules.iter().map(|rule| (rule.group.as_str(), 1)));
        locations.read(0..rules.len(), false, |next| {
            rules
                .iter()
                .enumerate()
                .map(|(index, rule)| {
                    progress.start(&rule.group, &rule.label);
                    locations.show(index);
                    let measured = next().unwrap();
                    // The last batch is counted before the result is ready.
                    let seen = progress.snapshot().bytes;
                    let row = finding(rule.clone(), measured, &mut known, Some(protected), false);
                    let bytes = row.as_ref().map_or(0, |row| row.bytes);
                    progress.settled(bytes);
                    assert_eq!(progress.snapshot().bytes, bytes);
                    progress.finish_location(index as u64 + 1, 0);
                    format!("{seen} {row:?}")
                })
                .collect()
        })
    }

    #[test]
    fn an_empty_place_is_told_from_one_that_cannot_be_read() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        for folder in ["cleared/left behind", "filled", "own"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("filled/file"), b"12345").unwrap();
        let protected = ProtectedDirectories {
            installation: directory_identity(&root.join("own")).unwrap(),
            data: directory_identity(&root.join("own")).unwrap(),
        };
        let rules: Vec<_> = ["cleared", "filled", "own", "missing"]
            .map(|name| rule(root.join(name), Action::Cache))
            .into();
        let stop = AtomicBool::new(false);
        let locations = Locations::new(&rules, Some(&protected), &stop, None, false);
        locations.read(0..rules.len(), false, |next| {
            assert!(matches!(next().unwrap(), Measured::Empty));
            assert!(matches!(next().unwrap(), Measured::Files(_)));
            assert!(matches!(next().unwrap(), Measured::Nothing));
            assert!(matches!(next().unwrap(), Measured::Nothing));
        });
    }

    #[test]
    fn a_place_that_is_gone_is_known_by_its_name() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let root = &fixture.0;
        fs::create_dir(root.join("folder")).unwrap();
        fs::write(root.join("file"), b"12345").unwrap();
        let places = ["folder", "file", "missing", "missing/folder/file"].map(|p| root.join(p));
        let asked = [places.to_vec(), vec!["relative".into()]].concat();
        assert_eq!(gone(asked), places[2..]);
        // Nobody follows a link to find out.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("folder"), root.join("link")).unwrap();
            assert!(gone(vec![root.join("link/missing")]).is_empty());
        }
    }

    #[test]
    fn locations_read_together_come_out_as_if_read_one_by_one() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        for folder in 0..40 {
            let inside = root.join(format!("all/{}/{folder}", folder % 7));
            fs::create_dir_all(&inside).unwrap();
            for file in 0..folder * 3 {
                fs::write(inside.join(format!("{file}")), vec![1; file + 1]).unwrap();
            }
        }
        fs::write(root.join("single"), b"12345").unwrap();
        let own = Fixture::new();
        let protected = ProtectedDirectories {
            installation: directory_identity(&own.0).unwrap(),
            data: directory_identity(&root.join("all/3")).unwrap(),
        };
        let mut rules = vec![
            rule(root.join("all/1"), Action::Cache),
            rule(root.join("missing"), Action::Cache),
            // It holds the first location, so those files aren't counted again.
            rule(root.join("all"), Action::Tree),
            rule(root.join("single"), Action::Installer),
            rule(root.join("all/2"), Action::Cache),
            rule(root.join("all"), Action::WindowsOld),
            rule(root.join("all/3"), Action::Tree),
        ];
        rules[4].min_bytes = 1 << 30;
        let progress = Progress::default();
        let one = with_threads(1, || rows(&rules, &protected, &progress));
        let examined = progress.snapshot().inspected;
        assert!(one[1].ends_with("None") && one[6].ends_with("None"));
        // Everything in it already belongs to an earlier location.
        assert!(one[4].ends_with("None"));
        for threads in [2, 7, 16] {
            let progress = Progress::default();
            assert_eq!(
                with_threads(threads, || rows(&rules, &protected, &progress)),
                one
            );
            assert_eq!(progress.snapshot().inspected, examined);
        }
        let stop = AtomicBool::new(false);
        let mut known = HashSet::new();
        let scan = |index: usize, known: &mut HashSet<Identity>| {
            let rule = rules[index].clone();
            inventory_outside_protected_directories(rule, &stop, known, None, false, &protected)
        };
        let first = scan(0, &mut known).unwrap();
        let second = scan(2, &mut known).unwrap();
        let alone = scan(2, &mut HashSet::new()).unwrap();
        assert_eq!(first.files + second.files, alone.files);
        assert_eq!(first.bytes + second.bytes, alone.bytes);
        // The protected folder is left out of the review, not of the estimate.
        let (_, all) = managed_size(&root.join("all"), &stop, None).unwrap();
        assert_eq!(all, (0..40).map(|folder| folder * 3).sum::<u64>());
        assert!(alone.files < all);
    }
}
