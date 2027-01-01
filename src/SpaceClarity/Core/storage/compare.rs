//! What grew and what shrank between two saved scans. Nothing on a drive is
//! looked at.
use super::*;
use crate::Core::{
    spacemap::{MapGaps, gap_key},
    threads,
};
use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub delta: i128,
}

pub(crate) fn comparable_maps(a: &SpaceMap, b: &SpaceMap) -> bool {
    !a.truncated && !b.truncated && !a.root.is_empty() && map_key(&a.root) == map_key(&b.root)
}

/// What a folder comparison leaves out when a map could not read everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Uncertainty {
    /// Both maps read every entry.
    None,
    /// What either map could not read is left out, and so are folders that
    /// only one map has if the other one may have missed them.
    Excluded,
    /// A report from an earlier version does not say which folders could not
    /// be read. Only its root and folders found in one map are left out.
    Unlocated,
}

pub(crate) fn comparison_uncertainty(a: &SpaceMap, b: &SpaceMap) -> Uncertainty {
    if a.skipped == 0 && b.skipped == 0 && left_out_once(a, b).is_empty() {
        Uncertainty::None
    } else if a.gaps_located() && b.gaps_located() {
        Uncertainty::Excluded
    } else {
        Uncertainty::Unlocated
    }
}

/// Folders that Settings left out of only one of these maps, by their keys.
fn left_out_once(a: &SpaceMap, b: &SpaceMap) -> Vec<String> {
    let keys = |map: &SpaceMap| -> BTreeSet<String> {
        let excluded = map.coverage.excluded.iter();
        excluded.map(|path| map_key(path)).collect()
    };
    keys(a).symmetric_difference(&keys(b)).cloned().collect()
}

/// How the folders in a path are told apart.
#[derive(Clone, Copy)]
struct Separators {
    /// A key on a drive only has forward slashes. Elsewhere, a backslash can
    /// be part of a name.
    backslash: bool,
}

impl Separators {
    fn of(root: &str) -> Self {
        Self {
            backslash: !on_a_drive(root) && !root.starts_with('/'),
        }
    }

    fn is(self, byte: u8) -> bool {
        byte == b'/' || (self.backslash && byte == b'\\')
    }

    /// Whether this path is the folder itself or something in it.
    fn within(self, path: &str, folder: &str) -> bool {
        path.strip_prefix(folder).is_some_and(|rest| {
            let next = rest.bytes().next();
            next.is_none_or(|byte| self.is(byte))
                || folder.bytes().last().is_some_and(|b| self.is(b))
        })
    }

    /// Puts everything that is in a folder right behind it.
    fn order(self, a: &str, b: &str) -> Ordering {
        let (a, b) = (a.as_bytes(), b.as_bytes());
        let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
        let rank = |key: &[u8]| match key.get(same) {
            None => 0,
            Some(&byte) if self.is(byte) => 1,
            Some(&byte) => 2 + u16::from(byte),
        };
        rank(a).cmp(&rank(b))
    }
}

/// A folder that changed, or that has something in it that did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub path: String,
    /// The size of everything in it at the time of each scan. A folder that
    /// wasn't there has none.
    pub older: Option<u64>,
    pub newer: Option<u64>,
    /// How much it grew, as far as that is known.
    pub delta: i128,
    /// How much of that isn't in one of its folders.
    pub own: i128,
    /// Something in it isn't known, so `delta` may not be everything.
    pub partial: bool,
    /// The place in the list after everything in this folder.
    end: usize,
}

/// The folders that changed, each one before those in it. The locations of
/// cleanup scans are all beside each other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tree {
    pub places: Vec<Place>,
    /// What was added to and removed from single folders. Together they are
    /// the change of the whole drive or folder.
    pub grew: i128,
    pub shrank: i128,
}

impl Tree {
    /// The folders directly in this one, or the first ones of all. The one
    /// that changed most comes first.
    pub(crate) fn children(&self, folder: Option<usize>) -> Vec<usize> {
        let (mut next, end) = match folder {
            Some(folder) => (folder + 1, self.places[folder].end),
            None => (0, self.places.len()),
        };
        let mut found = Vec::new();
        while next < end {
            found.push(next);
            next = self.places[next].end;
        }
        self.sort(&mut found);
        found
    }

    /// Whether something in one of its folders changed.
    pub(crate) fn has_folders(&self, folder: usize) -> bool {
        self.places[folder].end > folder + 1
    }

    pub(crate) fn sort(&self, places: &mut [usize]) {
        threads::sort(places, |&a, &b| {
            let (a, b) = (&self.places[a], &self.places[b]);
            let size = |place: &Place| place.delta.unsigned_abs();
            size(b).cmp(&size(a)).then_with(|| a.path.cmp(&b.path))
        });
    }
}

/// A folder in one or both of the maps, and what is known about it.
struct Found<'a> {
    key: &'a str,
    rows: [Option<&'a Folder>; 2],
    /// The maps that could not read this place, or not all of it.
    entry: [bool; 2],
    /// A file directly in it has no size in one of the maps.
    unsized_files: bool,
    /// Something in it isn't known, however deep.
    partial: bool,
    /// Only one of the maps leaves this very folder out.
    left_out: bool,
}

/// The numbers of a folder while they are put together.
#[derive(Clone, Copy, Default)]
struct Sum {
    above: Option<usize>,
    /// The maps that could not read this place or one that it is in.
    hidden: [bool; 2],
    left_out: bool,
    /// The sizes of the folders in it, in each map.
    folders: [i128; 2],
    /// What is known about the change of those folders.
    inside: i128,
    delta: i128,
    known: bool,
    partial: bool,
    changed: bool,
}

/// Compare two maps of the same drive or folder.
///
/// The files directly in a folder are its total without the totals of the
/// folders in it. That way, a folder that only one of the maps could read
/// doesn't look like a change of those above it, and the rest of them can
/// still be compared.
pub(crate) fn tree(older: &SpaceMap, newer: &SpaceMap) -> Tree {
    let maps = [older, newer];
    let root = map_key(&newer.root);
    let separators = Separators::of(&root);
    // Each folder's key, the map it is in and its row there.
    let mut keys: Vec<(String, usize, usize)> = Vec::new();
    for (side, map) in maps.into_iter().enumerate() {
        let key = |rows: &[Folder]| rows.iter().map(|row| map_key(&row.path)).collect();
        let mut row = 0;
        keys.reserve(map.folders.len());
        let Ok(()) = threads::batches(&map.folders, 4096, key, |found: Vec<String>| {
            for key in found {
                keys.push((key, side, row));
                row += 1;
            }
            Ok::<_, std::convert::Infallible>(())
        });
    }
    threads::sort(&mut keys, |a, b| {
        (separators.order(&a.0, &b.0)).then_with(|| (a.1, a.2).cmp(&(b.1, b.2)))
    });
    let same: Vec<_> = keys.chunk_by(|a, b| a.0 == b.0).collect();
    let pair = Pair {
        maps,
        gaps: maps.map(SpaceMap::gaps),
        once: left_out_once(older, newer),
        separators,
    };
    let mut folders = Vec::with_capacity(same.len());
    let Ok(()) = threads::batches(
        &same,
        4096,
        |rows| rows.iter().map(|same| pair.find(same)).collect::<Vec<_>>(),
        |found| {
            folders.extend(found);
            Ok::<_, std::convert::Infallible>(())
        },
    );
    let sums = pair.sums(&folders);
    collect(&folders, &sums)
}

/// Two maps, and where they don't know everything.
struct Pair<'a> {
    maps: [&'a SpaceMap; 2],
    gaps: [MapGaps; 2],
    /// Folders that only one of them leaves out.
    once: Vec<String>,
    separators: Separators,
}

impl<'a> Pair<'a> {
    /// These are the rows of one folder, with their key, map and number.
    fn find(&self, same: &'a [(String, usize, usize)]) -> Found<'a> {
        let key = same[0].0.as_str();
        // The folder index uses the first observation per path.
        let row = |side: usize| {
            let row = same.iter().find(|row| row.1 == side)?;
            Some(&self.maps[side].folders[row.2])
        };
        let mut found = Found {
            key,
            rows: [row(0), row(1)],
            entry: [false; 2],
            unsized_files: false,
            partial: false,
            left_out: false,
        };
        for folder in &self.once {
            let within = |a: &str, b: &str| self.separators.within(a, b);
            found.partial |= within(key, folder) || within(folder, key);
            found.left_out |= folder == key;
        }
        if self.gaps.iter().any(|gaps| !gaps.is_empty()) {
            let key = gap_key(key);
            for (gaps, entry) in self.gaps.iter().zip(&mut found.entry) {
                let (around, here, files) = gaps.about(&key);
                found.partial |= around;
                found.unsized_files |= files;
                *entry = here;
            }
        }
        found
    }

    fn sums(&self, folders: &[Found]) -> Vec<Sum> {
        let mut sums: Vec<Sum> = Vec::with_capacity(folders.len());
        // The folders that the next one may be in.
        let mut open: Vec<usize> = Vec::new();
        for (place, found) in folders.iter().enumerate() {
            while let Some(&above) = open.last()
                && !self.separators.within(found.key, folders[above].key)
            {
                open.pop();
            }
            let above = open.last().copied();
            open.push(place);
            let around = above.map(|above| sums[above]).unwrap_or_default();
            let hidden = [0, 1].map(|side| around.hidden[side] || found.entry[side]);
            let left_out = around.left_out || found.left_out;
            if let Some(above) = above {
                for side in [0, 1] {
                    sums[above].folders[side] += size(found.rows[side]);
                }
            }
            // A folder is new or gone if the other map would have had it.
            let missing = |side: usize| self.maps[side].gaps_located() && !hidden[side];
            let known = !left_out
                && match found.rows {
                    [Some(_), Some(_)] => !found.entry.contains(&true) && !found.unsized_files,
                    [None, _] => missing(0),
                    [_, None] => missing(1),
                };
            sums.push(Sum {
                above,
                hidden,
                left_out,
                known,
                partial: found.partial || !known,
                ..Sum::default()
            });
        }
        // What is in a folder comes after it, so it is known by then.
        for place in (0..sums.len()).rev() {
            let [older, newer] = folders[place].rows.map(size);
            let sum = &mut sums[place];
            sum.delta = if !sum.partial {
                newer - older
            } else if sum.known {
                sum.inside + (newer - sum.folders[1]) - (older - sum.folders[0])
            } else {
                sum.inside
            };
            sum.changed |= sum.delta != 0;
            let (above, delta, changed) = (sum.above, sum.delta, sum.changed);
            if let Some(above) = above {
                sums[above].inside += delta;
                sums[above].changed |= changed;
            }
        }
        sums
    }
}

fn size(row: Option<&Folder>) -> i128 {
    row.map_or(0, |row| i128::from(row.bytes))
}

fn collect(folders: &[Found], sums: &[Sum]) -> Tree {
    let mut tree = Tree::default();
    // Where each folder that changed is in the list.
    let mut listed = vec![usize::MAX; sums.len()];
    let mut above = Vec::new();
    for (place, (found, sum)) in folders.iter().zip(sums).enumerate() {
        if !sum.changed {
            continue;
        }
        let own = sum.delta - sum.inside;
        *(if own > 0 {
            &mut tree.grew
        } else {
            &mut tree.shrank
        }) += own;
        let [older, newer] = found.rows;
        let Some(row) = newer.or(older) else { continue };
        listed[place] = tree.places.len();
        above.push(sum.above.map(|above| listed[above]));
        tree.places.push(Place {
            path: row.path.clone(),
            older: older.map(|row| row.bytes),
            newer: newer.map(|row| row.bytes),
            delta: sum.delta,
            own,
            partial: sum.partial,
            end: tree.places.len() + 1,
        });
    }
    for place in (0..tree.places.len()).rev() {
        if let Some(above) = above[place] {
            let end = tree.places[place].end;
            let folder = &mut tree.places[above];
            folder.end = folder.end.max(end);
        }
    }
    tree
}

/// Compare what two cleanup scans found. The rule ID and the path say which
/// location is the same, in small or capital letters.
pub(crate) fn locations(older: &Report, newer: &Report) -> Tree {
    // The path that is shown, and the size in each report.
    type Location = (String, [Option<u64>; 2]);
    let mut found: BTreeMap<(String, String), Location> = BTreeMap::new();
    for (side, report) in [older, newer].into_iter().enumerate() {
        for item in &report.findings {
            let display = if item.path.is_empty() {
                &item.label
            } else {
                &item.path
            };
            let row = found
                .entry((item.id.clone(), display.to_lowercase()))
                .or_default();
            // Show the newer path.
            row.0.clone_from(display);
            let bytes = &mut row.1[side];
            *bytes = Some(bytes.unwrap_or(0).saturating_add(item.bytes));
        }
    }
    let mut tree = Tree::default();
    for (path, [older, newer]) in found.into_values() {
        let delta = i128::from(newer.unwrap_or(0)) - i128::from(older.unwrap_or(0));
        if delta > 0 {
            tree.grew += delta;
        } else if delta < 0 {
            tree.shrank += delta;
        } else {
            continue;
        }
        tree.places.push(Place {
            path,
            older,
            newer,
            delta,
            own: delta,
            partial: false,
            end: tree.places.len() + 1,
        });
    }
    tree
}

/// Everything that is known for sure. A folder's change has those of the
/// folders in it, so they must not be added up.
pub fn compare(older: &Report, newer: &Report) -> Vec<Change> {
    let tree = match (&older.space_map, &newer.space_map) {
        (Some(a), Some(b)) if comparable_maps(a, b) => tree(a, b),
        (Some(_), Some(_)) => return Vec::new(),
        (Some(_), None) | (None, Some(_))
            if older.findings.is_empty() || newer.findings.is_empty() =>
        {
            return Vec::new();
        }
        _ => locations(older, newer),
    };
    let mut known: Vec<usize> = (0..tree.places.len())
        .filter(|&place| !tree.places[place].partial && tree.places[place].delta != 0)
        .collect();
    tree.sort(&mut known);
    let change = |place: usize| Change {
        path: tree.places[place].path.clone(),
        delta: tree.places[place].delta,
    };
    known.into_iter().map(change).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::spacemap::sample_gap;

    fn map(root: &str, rows: &[(&str, u64)], gaps: &[&str]) -> SpaceMap {
        let folder = |&(path, bytes): &(&str, u64)| Folder {
            path: path.into(),
            bytes,
            files: 1,
            ..Folder::default()
        };
        SpaceMap {
            root: root.into(),
            bytes: rows[0].1,
            folders: rows.iter().map(folder).collect(),
            skipped: gaps.len() as u64,
            unreadable: gaps.iter().map(|path| sample_gap(path)).collect(),
            ..SpaceMap::default()
        }
    }

    /// The path, the change and whether that may not be all, of these places.
    fn shown(tree: &Tree, places: &[usize]) -> Vec<(String, i128, bool)> {
        let row = |&place: &usize| {
            let place = &tree.places[place];
            (place.path.clone(), place.delta, place.partial)
        };
        places.iter().map(row).collect()
    }

    fn row(path: &str, delta: i128, partial: bool) -> (String, i128, bool) {
        (path.into(), delta, partial)
    }

    #[test]
    fn a_drive_that_could_not_be_read_everywhere_still_says_what_grew() {
        // Windows never lets a standard account read this folder.
        let locked = r"C:\System Volume Information";
        let older = map(
            r"C:\",
            &[
                (r"C:\", 1_000),
                (r"C:\Games", 500),
                (r"C:\Games\Old", 400),
                (r"C:\Users", 300),
                (r"C:\Users\Ann", 300),
                (r"C:\Users\Ann\Music", 200),
            ],
            &[locked, r"C:\Users\Ann\Private"],
        );
        let newer = map(
            r"C:\",
            &[
                (r"C:\", 9_060),
                (r"C:\Games", 8_100),
                (r"C:\Games\New", 8_000),
                (r"C:\Games\New\Data", 7_000),
                (r"C:\Users", 960),
                (r"C:\Users\Ann", 960),
                (r"C:\Users\Ann\Music", 150),
                (r"C:\Users\Ann\Private", 700),
                (r"C:\Users\Ann\Private\Letters", 600),
            ],
            &[locked],
        );
        let tree = tree(&older, &newer);
        // A new game, one that is gone, less music and 200 bytes less right in
        // C:\. The private folder can be read now, but nobody knows whether it
        // is bigger. Ann's own files grew by 10.
        assert_eq!(shown(&tree, &[0]), [row(r"C:\", 7_600 - 40 - 200, true)]);
        let root = tree.children(Some(0));
        assert_eq!(
            shown(&tree, &root),
            [row(r"C:\Games", 7_600, false), row(r"C:\Users", -40, true)]
        );
        assert_eq!(
            shown(&tree, &tree.children(Some(root[0]))),
            [
                row(r"C:\Games\New", 8_000, false),
                row(r"C:\Games\Old", -400, false)
            ]
        );
        let ann = tree.children(Some(root[1]));
        assert_eq!(shown(&tree, &ann), [row(r"C:\Users\Ann", -40, true)]);
        assert_eq!(tree.places[ann[0]].own, 10);
        assert_eq!(
            shown(&tree, &tree.children(Some(ann[0]))),
            [row(r"C:\Users\Ann\Music", -50, false)]
        );
        assert!(tree.has_folders(ann[0]) && !tree.has_folders(ann[0] + 1));
        assert_eq!(tree.places[0].own, -200);
        assert_eq!((tree.grew, tree.shrank), (8_010, -650));
        assert!(
            tree.places
                .iter()
                .all(|place| !place.path.contains("Private"))
        );
        // The command line leaves out what may not be everything.
        let report = |map| Report::new(&[], Some(map));
        let changes = compare(&report(older), &report(newer));
        let paths: Vec<_> = changes.iter().map(|change| change.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                r"C:\Games\New",
                r"C:\Games",
                r"C:\Games\New\Data",
                r"C:\Games\Old",
                r"C:\Users\Ann\Music"
            ]
        );
    }

    /// A folder of a made-up drive: whether it is there at the time of each
    /// scan, whether the scan can open it, and the size of its own files.
    #[derive(Clone, Copy, Default)]
    struct Real {
        above: Option<usize>,
        there: [bool; 2],
        locked: [bool; 2],
        files: [u64; 2],
    }

    #[test]
    fn every_known_change_is_counted_once_however_folders_come_and_go() {
        let mut number = 11u64;
        let mut next = |below: u64| {
            number = number.wrapping_mul(6364136223846793005).wrapping_add(99);
            (number >> 33) % below
        };
        let (mut known_changes, mut unknown_changes, mut whole) = (0, 0, 0);
        for round in 0..300 {
            // Names that sort before and after a separator.
            let names = ["A", "A B", "A-1", "A.x", "Å", "b", "B"];
            let mut paths = vec![r"C:\".to_owned()];
            let mut drive = vec![Real {
                there: [true; 2],
                files: [50, 60],
                ..Real::default()
            }];
            for _ in 0..60 {
                let above = next(drive.len() as u64) as usize;
                let name = names[next(names.len() as u64) as usize];
                let path = format!(r"{}\{name}", paths[above].trim_end_matches('\\'));
                if paths.contains(&path) {
                    continue;
                }
                let around = drive[above].there;
                let gone = next(6) as usize;
                let size = next(500);
                let folder = Real {
                    above: Some(above),
                    there: [0, 1].map(|scan| around[scan] && gone != scan),
                    // In every third round, both scans can open everything.
                    locked: [0, 1].map(|_| round % 3 != 0 && next(14) == 0),
                    files: [size, if next(2) == 0 { size } else { next(500) }],
                };
                if folder.there != [false; 2] {
                    drive.push(folder);
                    paths.push(path);
                }
            }
            let up =
                |folder: usize| std::iter::successors(Some(folder), |&folder| drive[folder].above);
            // What a scan could open, and what is behind something it couldn't.
            let hidden = |scan: usize, folder: usize| {
                up(folder).any(|folder| drive[folder].there[scan] && drive[folder].locked[scan])
            };
            let seen =
                |scan: usize, folder: usize| drive[folder].there[scan] && !hidden(scan, folder);
            let scans = [0, 1].map(|scan| {
                let mut rows = Vec::new();
                let mut gaps = Vec::new();
                for (folder, path) in paths.iter().enumerate() {
                    if seen(scan, folder) {
                        let inside = (0..drive.len())
                            .filter(|&other| seen(scan, other) && up(other).any(|f| f == folder));
                        let bytes = inside.map(|other| drive[other].files[scan]).sum::<u64>();
                        rows.push((path.as_str(), bytes));
                    } else if drive[folder].there[scan]
                        && drive[folder].locked[scan]
                        && drive[folder].above.is_none_or(|above| seen(scan, above))
                    {
                        gaps.push(path.as_str());
                    }
                }
                map(r"C:\", &rows, &gaps)
            });
            let change = |folder: usize| {
                let sizes = [0, 1].map(|scan| {
                    i128::from(u64::from(drive[folder].there[scan]) * drive[folder].files[scan])
                });
                sizes[1] - sizes[0]
            };
            let known = |folder: usize| {
                [0, 1].map(|scan| !hidden(scan, folder)) == [true; 2]
                    && (seen(0, folder) || seen(1, folder))
            };
            let tree = tree(&scans[0], &scans[1]);
            for (place, row) in tree.places.iter().enumerate() {
                let folder = paths.iter().position(|path| *path == row.path).unwrap();
                let all: Vec<_> = (0..drive.len())
                    .filter(|&other| up(other).any(|f| f == folder))
                    .collect();
                let sum = |only: &dyn Fn(usize) -> bool| -> i128 {
                    all.iter().filter(|&&f| only(f)).map(|&f| change(f)).sum()
                };
                assert_eq!(row.delta, sum(&known), "{round} {}", row.path);
                if !row.partial {
                    assert_eq!(row.delta, sum(&|_| true), "{round} {}", row.path);
                    whole += 1;
                }
                let inside: i128 = (tree.children(Some(place)).iter())
                    .map(|&child| tree.places[child].delta)
                    .sum();
                assert_eq!(row.delta, inside + row.own);
                assert!(row.delta != 0 || tree.has_folders(place));
            }
            for (folder, path) in paths.iter().enumerate().filter(|&(f, _)| change(f) != 0) {
                let listed = tree.places.iter().find(|row| row.path == *path);
                if known(folder) {
                    assert_eq!(listed.unwrap().own, change(folder), "{round} {path}");
                    known_changes += 1;
                } else {
                    assert!(listed.is_none_or(|row| row.own == 0 && row.partial));
                    unknown_changes += 1;
                }
            }
            let total = tree.places.first().map_or(0, |root| root.delta);
            assert_eq!(tree.grew + tree.shrank, total);
            // The other way round, everything that grew shrank.
            let back = super::tree(&scans[1], &scans[0]);
            assert_eq!((back.grew, back.shrank), (-tree.shrank, -tree.grew));
            assert_eq!(super::tree(&scans[0], &scans[0]), Tree::default());
        }
        assert!(known_changes > 3_000 && unknown_changes > 300 && whole > 3_000);
    }

    #[test]
    fn a_file_without_a_size_only_affects_its_own_folder() {
        let rows = |notes: u64, music: u64| {
            [
                (r"C:\Ann", 100 + notes + music),
                (r"C:\Ann\Notes", notes),
                (r"C:\Ann\Music", music),
            ]
        };
        let older = map(r"C:\Ann", &rows(10, 20), &[]);
        let mut newer = map(r"C:\Ann", &rows(40, 90), &[]);
        newer.skipped = 1;
        newer.unreadable = vec![crate::Core::spacemap::sample_file_gap(
            r"C:\Ann\Notes\today.txt",
        )];
        let tree = tree(&older, &newer);
        let root = tree.children(Some(0));
        assert_eq!(shown(&tree, &[0]), [row(r"C:\Ann", 70, true)]);
        assert_eq!(shown(&tree, &root), [row(r"C:\Ann\Music", 70, false)]);
    }

    #[test]
    fn folders_on_a_network_drive_and_outside_windows_are_found_in_each_other() {
        for (root, separator) in [(r"\\server\share", '\\'), ("/home/ann", '/'), ("/", '/')] {
            let path = |names: &[&str]| {
                let mut path = root.trim_end_matches(separator).to_owned();
                for name in names {
                    path.push(separator);
                    path.push_str(name);
                }
                path
            };
            let (music, new) = (path(&["Music"]), path(&["Music", "New"]));
            // On Linux, a backslash is part of a name.
            let other = path(&[if separator == '/' {
                r"Music\Old"
            } else {
                "Music Old"
            }]);
            let older = map(root, &[(root, 30), (&music, 10), (&other, 20)], &[]);
            let rows = [(root, 85), (&music, 60), (&new, 50), (&other, 25)];
            let newer = map(root, &rows, &[]);
            let tree = tree(&older, &newer);
            let top = tree.children(Some(0));
            assert_eq!(
                shown(&tree, &top),
                [row(&music, 50, false), row(&other, 5, false)],
                "{root}"
            );
            assert_eq!(
                shown(&tree, &tree.children(Some(top[0]))),
                [row(&new, 50, false)]
            );
            assert!(tree.children(Some(top[1])).is_empty());
        }
    }

    #[test]
    fn locations_of_cleanup_scans_are_beside_each_other() {
        let report = |rows: &[(&str, &str, u64)]| {
            let mut report = Report::new(&[], None);
            let item = |&(id, path, bytes): &(&str, &str, u64)| ReportItem {
                id: id.into(),
                label: "Cache".into(),
                path: path.into(),
                bytes,
                ..ReportItem::default()
            };
            report.findings = rows.iter().map(item).collect();
            report
        };
        let older = report(&[("a", r"C:\Temp", 100), ("b", r"C:\Old", 70), ("c", "", 5)]);
        let newer = report(&[("a", r"c:\temp", 400), ("d", r"C:\New", 20), ("c", "", 5)]);
        let tree = locations(&older, &newer);
        let all = tree.children(None);
        assert_eq!(
            shown(&tree, &all),
            [
                row(r"c:\temp", 300, false),
                row(r"C:\Old", -70, false),
                row(r"C:\New", 20, false)
            ]
        );
        assert_eq!((tree.grew, tree.shrank), (320, -70));
        assert_eq!(tree.places[all[1]].newer, None);
        assert_eq!(tree.places[all[2]].older, None);
        assert!(all.iter().all(|&place| !tree.has_folders(place)));
    }
}
