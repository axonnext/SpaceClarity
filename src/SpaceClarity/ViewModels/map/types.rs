//! Space by kind of file, and by extension within one kind.
use super::{FolderIndex, MapFolder, chart, file_count, format_bytes, t};
use crate::Core::spacemap::{
    SpaceMap,
    kinds::{FileTypes, Kind},
};
use slint::{Color, Model, ModelTracker};
use std::rc::Rc;

/// The bytes and the number of files of every type, in the types' own order.
pub(super) type Tally = Vec<(u64, u64)>;

/// Add up the recorded files in a folder and the folders inside it.
pub(super) fn tally(map: &SpaceMap, index: &FolderIndex, folder: usize) -> Tally {
    let mut sums = vec![(0u64, 0u64); index.types.types().len()];
    let mut add = |file: usize| {
        if let Some(sum) = index.types.of(file).and_then(|place| sums.get_mut(place)) {
            sum.0 = sum.0.saturating_add(map.largest[file].bytes);
            sum.1 += 1;
        }
    };
    if folder == index.root {
        // Every file on the list is on the drive, also in a folder that has
        // no row of its own.
        (0..map.largest.len()).for_each(add);
    } else {
        for folder in index.within(folder) {
            index.files_in(folder).iter().copied().for_each(&mut add);
        }
    }
    sums
}

struct Row {
    title: String,
    note: String,
    bytes: u64,
    entry: i32,
    tint: Color,
}

pub(super) struct TypeList {
    rows: Vec<Row>,
    scale: u64,
    /// Whether the rows are kinds, which have fixed colours.
    kinds: bool,
}

impl TypeList {
    /// The kinds of file in a folder of this size, the largest first.
    pub(super) fn kinds(types: &FileTypes, tally: &Tally, total: u64) -> Self {
        let mut sums = [(0u64, 0u64); Kind::ALL.len()];
        for (&(kind, _), &(bytes, files)) in types.types().iter().zip(tally) {
            let sum = &mut sums[kind as usize];
            sum.0 = sum.0.saturating_add(bytes);
            sum.1 += files;
        }
        let mut rows: Vec<_> = Kind::ALL
            .into_iter()
            .zip(sums)
            .filter(|&(_, (_, files))| files > 0)
            .map(|(kind, (bytes, files))| Row {
                title: t(kind.label()),
                note: file_count(files),
                bytes,
                entry: kind as i32,
                tint: chart::kind_colour(kind),
            })
            .collect();
        // Kinds of the same size keep their own order.
        rows.sort_by_key(|row| std::cmp::Reverse(row.bytes));
        let known = rows
            .iter()
            .fold(0u64, |sum, row| sum.saturating_add(row.bytes));
        // A short report names only its largest files. Its totals are complete.
        let unnamed = total.saturating_sub(known);
        if unnamed > 0 {
            rows.push(Row {
                title: t("Files without recorded names"),
                note: String::new(),
                bytes: unnamed,
                entry: -2,
                tint: chart::rgb(chart::UNNAMED),
            });
        }
        Self {
            rows,
            scale: total.max(known),
            kinds: true,
        }
    }

    /// The extensions of one kind, the largest first.
    pub(super) fn extensions(types: &FileTypes, tally: &Tally, kind: Kind) -> Self {
        let mut found: Vec<_> = types
            .types()
            .iter()
            .zip(tally)
            .enumerate()
            .filter(|&(_, (&(other, _), &(_, files)))| other == kind && files > 0)
            .map(|(place, ((_, name), &(bytes, files)))| (place, name, bytes, files))
            .collect();
        found.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(b.1)));
        let scale = found
            .iter()
            .fold(0u64, |sum, row| sum.saturating_add(row.2));
        let rows = found
            .into_iter()
            .enumerate()
            .map(|(row, (place, name, bytes, files))| Row {
                title: extension_label(name),
                note: file_count(files),
                bytes,
                entry: place as i32,
                tint: chart::colour(row),
            })
            .collect();
        Self {
            rows,
            scale,
            kinds: false,
        }
    }

    /// The extensions that have a colour of their own, in the order of the rows.
    pub(super) fn names(&self, types: &FileTypes) -> Rc<[String]> {
        let name = |row: &Row| types.types()[row.entry as usize].1.clone();
        let coloured = self.rows.iter().take(chart::COLOURS.len());
        coloured.map(name).collect()
    }
}

pub(super) fn extension_label(name: &str) -> String {
    if name.is_empty() {
        t("No extension")
    } else {
        format!(".{name}")
    }
}

impl chart::Shares for TypeList {
    fn scale(&self) -> u64 {
        self.scale
    }

    fn bytes(&self, row: usize) -> u64 {
        self.rows[row].bytes
    }

    fn coloured(&self) -> usize {
        if self.kinds {
            self.rows.len()
        } else {
            chart::COLOURS.len()
        }
    }
}

impl Model for TypeList {
    type Data = MapFolder;

    fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }

    fn row_data(&self, row: usize) -> Option<MapFolder> {
        let row = self.rows.get(row)?;
        Some(MapFolder {
            free: false,
            entry: row.entry,
            title: row.title.as_str().into(),
            path: row.note.as_str().into(),
            amount: format_bytes(row.bytes).into(),
            portion: chart::portion(row.bytes, self.scale).into(),
            fraction: if self.scale == 0 {
                0.
            } else {
                (row.bytes as f64 / self.scale as f64) as f32
            },
            tint: row.tint,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::chart::Shares as _;
    use super::*;
    use crate::Core::spacemap::BigFile;

    fn sample() -> SpaceMap {
        let mut map = crate::Core::demo::map();
        map.largest.push(BigFile {
            path: r"C:\Users\Demo\Downloads\notes".into(),
            bytes: 10,
            ..Default::default()
        });
        map
    }

    #[test]
    fn kinds_add_up_to_the_folder_with_what_a_short_report_leaves_out() {
        let map = sample();
        let index = FolderIndex::new(&map);
        let all = tally(&map, &index, index.root);
        let list = TypeList::kinds(&index.types, &all, map.bytes);
        assert_eq!(list.scale(), map.bytes);
        let sum: u64 = (0..list.row_count()).map(|row| list.bytes(row)).sum();
        assert_eq!(sum, map.bytes);
        // Largest first, with the files that have no name at the end.
        assert_eq!(list.row_data(0).unwrap().title, t("Videos"));
        assert_eq!(list.row_data(0).unwrap().entry, Kind::Video as i32);
        let last = list.row_data(list.row_count() - 1).unwrap();
        assert_eq!(last.entry, -2);
        assert_eq!(last.title, t("Files without recorded names"));
        // Every row has a slice of its own.
        assert_eq!(chart::slices(&list).len(), list.row_count());
        // A folder without a row still counts for the drive.
        let data = (0..list.row_count())
            .map(|row| list.row_data(row).unwrap())
            .find(|row| row.entry == Kind::Data as i32)
            .unwrap();
        assert_eq!(data.amount, format_bytes(2_700_000_000));
    }

    #[test]
    fn a_folder_counts_only_what_is_inside_it() {
        let map = sample();
        let index = FolderIndex::new(&map);
        let demo = map
            .folders
            .iter()
            .position(|folder| folder.path == r"C:\Users\Demo")
            .unwrap();
        let inside = tally(&map, &index, demo);
        let list = TypeList::extensions(&index.types, &inside, Kind::Video);
        let rows: Vec<_> = (0..list.row_count())
            .map(|row| list.row_data(row).unwrap())
            .collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[0].title.as_str(), rows[1].title.as_str()),
            (".mkv", ".mp4")
        );
        assert_eq!(list.scale(), 11_000_000_000 + 3_960_000_000);
        // An entry is the position of its type, for finding its files.
        let (kind, name) = &index.types.types()[rows[0].entry as usize];
        assert_eq!((*kind, name.as_str()), (Kind::Video, "mkv"));
        let other = TypeList::extensions(&index.types, &inside, Kind::Other);
        assert_eq!(other.row_data(0).unwrap().title, t("No extension"));
        assert_eq!(
            TypeList::extensions(&index.types, &inside, Kind::System).row_count(),
            0
        );
        // An old report's files can add up to more than their folder.
        let list = TypeList::kinds(&index.types, &inside, 5);
        assert!((0..list.row_count()).all(|row| list.row_data(row).unwrap().entry >= 0));
        assert!(list.scale() > 5);
    }
}
