//! Compare path metadata, without reading file contents or following links.
//! Each location is a top-level application or vendor directory. A truncated
//! or inaccessible listing is never proof that an unseen path was deleted.
use super::{LocationChange, MAX_PATH, MAX_ROWS, Observation, check};
use crate::Core::{
    spacemap::{self, Entry, Frame, hold_read_directories, revalidate_read_directories},
    threads::{self, Lanes},
};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap},
    io,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Roots {
    pub paths: Vec<PathBuf>,
    pub partial: bool,
    pub issues: Vec<Observation>,
}

const MAX_DETAILS: usize = 4096;
const MAX_DETAIL_BYTES: usize = 4 << 20;
const OMITTED: &str = "Some details were omitted because the list reached its limit.";
const TIME: &str = "The time limit for this reading was reached.";
const ENTRIES: &str = "The entry limit for this reading was reached.";
const QUOTA: &str = "The folder reached its share of the scan limit.";
const MEMORY: &str = "The path memory limit was reached.";
const ROOT_FOLDERS: &str = "The watched folder contains more locations than can be listed.";
const ROW_LIMIT: &str = "The table shows only the first 160 changed folders.";
const NO_FOLDERS: &str = "No watched folders could be measured.";
const UNKNOWN_ADDITION: &str =
    "This file was only seen later. An incomplete first reading prevents confirming an addition.";
const UNKNOWN_REMOVAL: &str =
    "This file was only seen earlier. An incomplete second reading prevents confirming a removal.";

// A single directory full of links or uncertain paths should not exhaust
// the space available for other locations and causes.
#[derive(Default)]
struct Details {
    first: Vec<Observation>,
    other: Vec<Observation>,
    seen: BTreeSet<(String, String, u8)>,
    bytes: usize,

    omitted: bool,
}

impl Details {
    fn record(
        &mut self,
        group: &Path,
        location: &Path,
        reason: &str,
        code: Option<i32>,
        stage: u8,
    ) {
        let group = group.to_string_lossy();
        let location = location.to_string_lossy();
        let cost = group.len() + location.len() + reason.len() + 96;
        let key = (group.into_owned(), reason.to_owned(), stage);
        let first = !self.seen.contains(&key);
        while self.first.len() + self.other.len() >= MAX_DETAILS - 1
            || self.bytes + cost > MAX_DETAIL_BYTES - 256
        {
            self.omitted = true;
            if !first {
                return;
            }
            let Some(removed) = self.other.pop() else {
                return;
            };
            self.bytes -= removed.group.len() + removed.location.len() + removed.reason.len() + 96;
        }
        self.bytes += cost;
        let row = Observation {
            group: key.0.clone(),
            location: location.into_owned(),
            reason: key.1.clone(),
            code,
            stage,
            pid: None,
        };
        if first {
            self.seen.insert(key);
            self.first.push(row);
        } else {
            self.other.push(row);
        }
    }
    /// Add what another thread recorded.
    fn append(&mut self, more: Self) {
        self.omitted |= more.omitted;
        for row in more.first.iter().chain(&more.other) {
            self.record(
                Path::new(&row.group),
                Path::new(&row.location),
                &row.reason,
                row.code,
                row.stage,
            );
        }
    }
    fn error(&mut self, group: &Path, location: &Path, error: &io::Error) {
        self.record(
            group,
            location,
            spacemap::inventory_error(error),
            error.raw_os_error(),
            0,
        );
    }
    fn finish(mut self) -> Vec<Observation> {
        if self.omitted {
            self.first.insert(
                0,
                Observation {
                    reason: OMITTED.into(),
                    ..Default::default()
                },
            );
        }
        self.first.extend(self.other);
        self.first
    }
}

#[derive(PartialEq, Eq)]
struct Stamp {
    size: u64,
    id: (u64, u64),
    written: u64,
}

#[derive(Default)]
struct Group {
    files: HashMap<PathBuf, Stamp>,
    partial: bool,
}

#[derive(Default)]
struct Listing {
    groups: BTreeMap<PathBuf, Group>,
    incomplete: bool,
}

#[derive(Default)]
pub(super) struct Inventory {
    roots: BTreeMap<PathBuf, Listing>,
    details: Details,
    partial: bool,
}

struct Budget<'a> {
    stop: &'a AtomicBool,
    details: &'a mut Details,
    remaining: usize,
    path_bytes: usize,
    deadline: Instant,
}

impl Budget<'_> {
    fn limit(&self) -> Option<&'static str> {
        if self.remaining == 0 {
            Some(ENTRIES)
        } else if self.path_bytes == 0 {
            Some(MEMORY)
        } else if Instant::now() >= self.deadline {
            Some(TIME)
        } else {
            None
        }
    }
    fn count(&mut self, group: &Path, path: &Path) -> bool {
        let len = path.as_os_str().len();
        self.path_bytes = self.path_bytes.saturating_sub(len);
        let reason = if self.path_bytes == 0 {
            MEMORY
        } else if len > MAX_PATH {
            "The path exceeds the scan length limit."
        } else if !crate::Core::engine::fs_guard::regular_absolute(path) {
            "The path is outside the local scan scope."
        } else {
            return true;
        };
        self.details.record(group, path, reason, None, 0);
        false
    }
}

pub(super) fn read(roots: &Roots, stop: &AtomicBool, install: bool) -> io::Result<Inventory> {
    let mut result = Inventory {
        partial: roots.partial,
        ..Default::default()
    };
    for issue in &roots.issues {
        result.details.record(
            Path::new(&issue.group),
            Path::new(&issue.location),
            &issue.reason,
            issue.code,
            0,
        );
    }
    // Each folder has its own allowance, so several can be read at once.
    let mut lanes = Lanes::default();
    let places: Vec<_> = roots.paths.iter().map(|root| lanes.drive(root)).collect();
    let read = |index: usize| {
        let root = &roots.paths[index];
        let mut details = Details::default();
        let mut budget = Budget {
            stop,
            details: &mut details,
            remaining: if install { 80_000 } else { 12_000 },
            path_bytes: if install { 8 << 20 } else { 2 << 20 },
            deadline: Instant::now()
                + if install {
                    Duration::from_secs(4)
                } else {
                    Duration::from_millis(550)
                },
        };
        let listing = list(root, &mut budget, install).unwrap_or_else(|error| {
            budget.details.error(root, root, &error);
            Listing {
                incomplete: true,
                ..Default::default()
            }
        });
        (listing, details)
    };
    let readings =
        threads::map_lanes(lanes.media, places.len(), |index| places[index], read);
    check(stop)?;
    for (root, (listing, details)) in roots.paths.iter().zip(readings) {
        result.details.append(details);
        result.partial |= listing.incomplete || listing.groups.values().any(|g| g.partial);
        result.roots.insert(root.clone(), listing);
    }
    if result.roots.is_empty()
        || result
            .roots
            .values()
            .all(|r| r.incomplete && r.groups.is_empty())
    {
        if install {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "No application locations could be measured.",
            ));
        }
        result.partial = true;
        result
            .details
            .record(Path::new(""), Path::new(""), NO_FOLDERS, None, 0);
    }
    Ok(result)
}

/// Add the folders directly in `folder` to `dirs`, and its own files as a
/// group. The frame keeps the folder in place.
fn entries(
    folder: &Path,
    index: Option<u64>,
    budget: &mut Budget<'_>,
    listing: &mut Listing,
    dirs: &mut Vec<(PathBuf, Option<u64>)>,
) -> io::Result<Frame> {
    let mut frame = Frame::open(folder, index)?;
    let mut direct = Group::default();
    loop {
        check(budget.stop)?;
        if let Some(reason) = budget
            .limit()
            .or_else(|| (dirs.len() >= 1024).then_some(ROOT_FOLDERS))
        {
            budget.details.record(folder, folder, reason, None, 0);
            direct.partial = true;
            break;
        }
        let Some(entry) = frame.next_inventory(|p, reason, code| {
            budget.details.record(folder, p, reason, code, 0);
        })?
        else {
            break;
        };
        budget.remaining -= 1;
        match entry {
            Entry::Directory(path, index) if budget.count(folder, &path) => {
                dirs.push((path, index));
            }
            Entry::File(path, size, id, written) if budget.count(folder, &path) => {
                direct.files.insert(path, Stamp { size, id, written });
            }
            _ => direct.partial = true,
        }
    }
    frame.guard.revalidate()?;
    listing.incomplete |= direct.partial;
    if !direct.files.is_empty() {
        listing.groups.insert(folder.to_owned(), direct);
    }
    Ok(frame)
}

fn list(root: &Path, budget: &mut Budget<'_>, install: bool) -> io::Result<Listing> {
    let guards = hold_read_directories(root)?;
    let mut listing = Listing::default();
    let mut dirs = Vec::new();
    let _root = entries(root, None, budget, &mut listing, &mut dirs)?;
    // Apps installed for one account share a folder. Each of them is an
    // application of its own, like those in Program Files.
    let shared = dirs.iter().position(|(path, _)| {
        path.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("Programs"))
    });
    let mut _programs = None;
    if let Some((path, index)) = shared.map(|place| dirs.remove(place)) {
        match entries(&path, index, budget, &mut listing, &mut dirs) {
            Ok(frame) => _programs = Some(frame),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return Err(e),
            Err(e) => {
                budget.details.error(root, &path, &e);
                listing.incomplete = true;
            }
        }
    }
    // Reserve work for later applications. One very large cache must not
    // consume the entire allowance for a root.
    dirs.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    let mut left = dirs.len();
    for (path, index) in dirs {
        check(budget.stop)?;
        if let Some(reason) = budget.limit() {
            budget.details.record(root, &path, reason, None, 0);
            listing.incomplete = true;
            break;
        }
        let quota = (budget.remaining / left).clamp(1, if install { 24_000 } else { 2_000 });
        left -= 1;
        let floor = budget.remaining.saturating_sub(quota);
        let mut group = Group::default();
        if subtree(&path, &path, index, &mut group, budget, floor, 0).is_err() {
            // A failed identity recheck invalidates previously seen files.
            group.files.clear();
            group.partial = true;
        }
        listing.groups.insert(path, group);
    }
    revalidate_read_directories(&guards)?;
    Ok(listing)
}

fn subtree(
    base: &Path,
    path: &Path,
    index: Option<u64>,
    group: &mut Group,
    budget: &mut Budget<'_>,
    floor: usize,
    depth: usize,
) -> io::Result<()> {
    if depth >= 32 {
        budget
            .details
            .record(base, path, "The folder depth limit was reached.", None, 0);
        group.partial = true;
        return Ok(());
    }
    let mut frame = match Frame::open(path, index) {
        Ok(frame) => frame,
        Err(e) => {
            budget.details.error(base, path, &e);
            group.partial = true;
            return Ok(());
        }
    };
    loop {
        check(budget.stop)?;
        if let Some(reason) = budget
            .limit()
            .or_else(|| (budget.remaining <= floor).then_some(QUOTA))
        {
            budget.details.record(base, path, reason, None, 0);
            group.partial = true;
            break;
        }
        let Some(entry) = frame
            .next_inventory(|p, reason, code| {
                budget.details.record(base, p, reason, code, 0);
            })
            .inspect_err(|e| budget.details.error(base, path, e))?
        else {
            break;
        };
        budget.remaining -= 1;
        match entry {
            Entry::Directory(path, index) if budget.count(base, &path) => {
                subtree(base, &path, index, group, budget, floor, depth + 1)?;
                // The deepest affected folder already records this limit.
                if group.partial && (budget.limit().is_some() || budget.remaining <= floor) {
                    break;
                }
            }
            Entry::File(path, size, id, written) if budget.count(base, &path) => {
                group.files.insert(path, Stamp { size, id, written });
            }
            _ => group.partial = true,
        }
    }
    frame
        .guard
        .revalidate()
        .inspect_err(|e| budget.details.error(base, path, e))
}

fn compare(path: &Path, old: &Group, new: &Group, details: &mut Details) -> LocationChange {
    let mut row = LocationChange {
        label: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        path: path.to_string_lossy().into_owned(),
        complete: !old.partial && !new.partial,
        ..Default::default()
    };
    for (file, saved) in &old.files {
        if let Some(now) = new.files.get(file) {
            row.before = row.before.saturating_add(saved.size);
            row.after = row.after.saturating_add(now.size);
            row.modified += u64::from(saved != now);
        } else if new.partial {
            details.record(path, file, UNKNOWN_REMOVAL, None, 2);
            row.uncertain += 1;
        } else {
            row.before = row.before.saturating_add(saved.size);
            row.removed += 1;
        }
    }
    for (file, now) in &new.files {
        if old.files.contains_key(file) {
            continue;
        }
        if old.partial {
            details.record(path, file, UNKNOWN_ADDITION, None, 1);
            row.uncertain += 1;
        } else {
            row.after = row.after.saturating_add(now.size);
            row.added += 1;
        }
    }
    row
}

pub(super) fn comparison(
    before: &Inventory,
    after: &Inventory,
) -> (Vec<LocationChange>, bool, Vec<Observation>) {
    let mut details = Details::default();
    for (stage, inventory) in [(1, before), (2, after)] {
        details.omitted |= inventory.details.omitted;
        for issue in &inventory.details.first {
            details.record(
                Path::new(&issue.group),
                Path::new(&issue.location),
                &issue.reason,
                issue.code,
                stage,
            );
        }
    }
    let mut partial = before.partial || after.partial;
    let mut rows = Vec::new();
    for (root, old) in &before.roots {
        let Some(new) = after.roots.get(root) else {
            details.record(root, root, "The location could not be verified.", None, 2);
            partial = true;
            continue;
        };
        let paths: BTreeSet<_> = old.groups.keys().chain(new.groups.keys()).collect();
        let missing_before = Group {
            partial: old.incomplete,
            ..Default::default()
        };
        let missing_after = Group {
            partial: new.incomplete,
            ..Default::default()
        };
        for path in paths {
            let row = compare(
                path,
                old.groups.get(path).unwrap_or(&missing_before),
                new.groups.get(path).unwrap_or(&missing_after),
                &mut details,
            );
            if row.added + row.removed + row.modified + row.uncertain != 0 {
                rows.push(row);
            }
        }
    }
    rows.sort_unstable_by(|a, b| {
        let key = |r: &LocationChange| {
            (
                Reverse(r.delta().unsigned_abs()),
                Reverse(r.added + r.modified + r.removed),
            )
        };
        key(a).cmp(&key(b)).then_with(|| a.path.cmp(&b.path))
    });
    if rows.len() > MAX_ROWS {
        partial = true;
        details.record(Path::new(""), Path::new(""), ROW_LIMIT, None, 0);
        rows.truncate(MAX_ROWS);
    }
    for (stage, inventory) in [(1, before), (2, after)] {
        for issue in &inventory.details.other {
            details.record(
                Path::new(&issue.group),
                Path::new(&issue.location),
                &issue.reason,
                issue.code,
                stage,
            );
        }
    }
    (rows, partial, details.finish())
}

#[cfg(test)]
pub(super) fn changes(before: &Inventory, after: &Inventory) -> (Vec<LocationChange>, bool) {
    let (rows, partial, _) = comparison(before, after);
    (rows, partial)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(files: &[(&str, u64)], incomplete: bool) -> Inventory {
        let root = PathBuf::from("Apps");
        let folder = root.join("Browser");
        let mut sample = Inventory {
            partial: incomplete,
            ..Default::default()
        };
        let group = Group {
            partial: incomplete,
            files: files
                .iter()
                .map(|(name, size)| {
                    (
                        folder.join(name),
                        Stamp {
                            id: (1, 1),
                            written: 8,
                            size: *size,
                        },
                    )
                })
                .collect(),
        };
        if incomplete {
            sample
                .details
                .record(&folder, &folder.join("Cache"), QUOTA, None, 0);
        }
        sample
            .roots
            .entry(root)
            .or_default()
            .groups
            .insert(folder, group);
        sample
    }

    #[test]
    fn partial_with_no_uncertain_paths_keeps_the_actual_reason() {
        let before = reading(&[("prefs", 3)], true);
        let after = reading(&[("prefs", 5)], false);
        let (rows, partial, notes) = comparison(&before, &after);
        assert!(partial && !rows[0].complete);
        assert_eq!((rows[0].modified, rows[0].uncertain), (1, 0));
        assert_eq!(notes[0].group, rows[0].path);
        assert_eq!((notes[0].stage, notes[0].reason.as_str()), (1, QUOTA));
        assert!(notes[0].location.ends_with("Cache"));
        // The warning must remain discoverable even for folders without changes.
        let (rows, partial, notes) = comparison(&before, &before);
        assert!(rows.is_empty() && partial && !notes.is_empty());
    }

    #[test]
    fn uncertain_paths_are_labelled_with_the_missing_reading_and_excluded() {
        let before = reading(&[("old", 3)], true);
        let after = reading(&[("new", 5)], true);
        let (rows, _, notes) = comparison(&before, &after);
        assert_eq!(
            (
                rows[0].uncertain,
                rows[0].added,
                rows[0].removed,
                rows[0].delta()
            ),
            (2, 0, 0, 0)
        );
        assert!(
            notes.iter().any(|n| n.stage == 1
                && n.reason == UNKNOWN_ADDITION
                && n.location.ends_with("new"))
        );
        assert!(
            notes.iter().any(|n| n.stage == 2
                && n.reason == UNKNOWN_REMOVAL
                && n.location.ends_with("old"))
        );
    }

    #[test]
    fn a_large_folder_cannot_hide_other_causes_and_truncation() {
        let mut notes = Details::default();
        for _ in 0..MAX_DETAILS + 3 {
            notes.record(
                Path::new("One"),
                Path::new("One/cache"),
                UNKNOWN_REMOVAL,
                None,
                2,
            );
        }
        notes.error(
            Path::new("Two"),
            Path::new("Two/private"),
            &io::Error::from_raw_os_error(5),
        );
        let notes = notes.finish();
        assert_eq!(notes.len(), MAX_DETAILS);
        assert_eq!(notes[0].reason, OMITTED);
        assert_eq!(notes[2].group, "Two");
        assert_eq!(notes[2].code, Some(5));
    }
}
