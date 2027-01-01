//! The colours in the list of files. A colour means a folder in one view of the
//! map and a type of file in another, so a file always has the colour of what
//! it belongs to in the view beside the list.
use super::{FolderList, chart, kind_of, parent_of};
use crate::Core::spacemap::{
    kinds::{Kind, extension},
    purpose::purpose_of,
};
use slint::Color;
use std::rc::Rc;

#[derive(Clone, Default)]
pub(super) enum Legend {
    /// Every type of file has its own colour.
    #[default]
    Kinds,
    /// Everything that is for the same thing, such as games, has one colour.
    Purposes,
    /// The largest extensions of one type have a colour, in this order.
    Extensions(Kind, Rc<[String]>),
    /// The largest entries of the open folder have a colour.
    Folders(Rc<FolderList>),
}

impl Legend {
    /// What has no colour in the view beside the list is grey here as well.
    pub(super) fn colour(&self, path: &str, bytes: u64) -> Color {
        let kind = || kind_of(parent_of(path).unwrap_or_default(), path, bytes);
        let row = match self {
            Self::Kinds => return chart::kind_colour(kind()),
            Self::Purposes => {
                let root = parent_of(path).unwrap_or_default();
                return chart::purpose_colour(purpose_of(root, path, bytes));
            }
            Self::Extensions(open, names) => (kind() == *open)
                .then(|| extension(path))
                .and_then(|own| names.iter().position(|name| *name == own)),
            Self::Folders(folders) => folders.row_of(path),
        };
        row.map_or(chart::rgb(chart::REST), chart::colour)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{BigFile, FolderIndex, LegendItem, Report, SpaceMap, types};
    use super::*;
    use crate::Core::spacemap::Folder;
    use slint::Model;
    use std::sync::Arc;

    fn folders(map: SpaceMap, open: &str) -> Rc<FolderList> {
        let index = FolderIndex::new(&map);
        let current = map
            .folders
            .iter()
            .position(|folder| folder.path == open)
            .unwrap_or(index.root);
        let report = Arc::new(Report::new(&[], Some(map)));
        Rc::new(FolderList::new(report, &index, current))
    }

    fn drive(folders: &[(&str, u64)], files: &[(&str, u64)]) -> SpaceMap {
        SpaceMap {
            root: r"C:\".into(),
            files: files.len() as u64,
            bytes: files.iter().map(|&(_, bytes)| bytes).sum(),
            folders: folders
                .iter()
                .map(|&(path, bytes)| Folder {
                    path: path.into(),
                    bytes,
                    files: 1,
                    ..Default::default()
                })
                .collect(),
            largest: files
                .iter()
                .map(|&(path, bytes)| BigFile {
                    path: path.into(),
                    bytes,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn a_file_has_the_colour_of_the_folder_it_is_in() {
        // The fourth folder has the same colour as videos in the other views.
        let map = drive(
            &[
                (r"C:\Users", 900),
                (r"C:\Windows", 500),
                (r"C:\Program Files", 400),
                (r"C:\ProgramData", 300),
                (r"C:\Users\Alex", 700),
                (r"C:\Users\Alexander", 200),
            ],
            &[
                (r"C:\Users\Alex\Film.mkv", 700),
                (r"C:\Users\Alexander\Film.mkv", 200),
                (r"C:\ProgramData\Data.bin", 300),
                (r"C:\Windows\Clip.mp4", 500),
                (r"C:\Program Files\App.exe", 400),
                (r"C:\Loose.mp4", 100),
            ],
        );
        let list = folders(map.clone(), r"C:\");
        let shown = |title: &str| {
            let row = list.iter().find(|row| row.title == title);
            row.unwrap_or_else(|| panic!("{title}")).tint
        };
        let legend = Legend::Folders(list.clone());
        let video = chart::kind_colour(Kind::Video);
        assert_eq!(shown("ProgramData"), video);
        for (path, title) in [
            (r"C:\Users\Alex\Film.mkv", "Users"),
            (r"C:\Users\Alexander\Film.mkv", "Users"),
            (r"C:\ProgramData\Data.bin", "ProgramData"),
            (r"C:\Windows\Clip.mp4", "Windows"),
            (r"C:\Program Files\App.exe", "Program Files"),
            (r"C:\Loose.mp4", "Files in This Folder"),
        ] {
            assert_eq!(legend.colour(path, 1), shown(title), "{path}");
        }
        assert_ne!(legend.colour(r"C:\Users\Alex\Film.mkv", 700), video);
        assert_eq!(Legend::Kinds.colour(r"C:\Users\Alex\Film.mkv", 700), video);

        // An open folder has colours for what is in it. A name that only
        // begins like another one is a different folder.
        let list = folders(map, r"C:\Users");
        let legend = Legend::Folders(list.clone());
        let grey = chart::rgb(chart::REST);
        for (path, colour) in [
            (r"C:\Users\Alex\Film.mkv", chart::colour(0)),
            (r"C:\Users\Alexander\Film.mkv", chart::colour(1)),
            (r"C:\ProgramData\Data.bin", grey),
            (r"C:\UsersOld\Film.mkv", grey),
            (r"C:\Loose.mp4", grey),
        ] {
            assert_eq!(legend.colour(path, 1), colour, "{path}");
        }
    }

    #[test]
    fn every_file_of_the_example_agrees_with_the_list_beside_it() {
        let map = crate::Core::demo::map();
        let index = FolderIndex::new(&map);
        for open in [r"C:\", r"C:\Users", r"C:\Users\Demo", r"C:\Games"] {
            let list = folders(map.clone(), open);
            let current = map.folders.iter().position(|folder| folder.path == open);
            let current = current.unwrap_or(index.root);
            let legend = Legend::Folders(list.clone());
            let system = |path: &str| {
                list.split_system && crate::Core::spacemap::system_file(&map.root, path)
            };
            for file in &map.largest {
                // Climb up to the folder that is listed. A folder further down
                // can be without a row of its own on the map.
                let mut path = parent_of(&file.path).unwrap();
                let mut at = loop {
                    match map.folders.iter().position(|folder| folder.path == path) {
                        Some(folder) => break folder,
                        None if path == map.root => break index.root,
                        None => path = parent_of(path).unwrap(),
                    }
                };
                let direct = parent_of(&file.path) == Some(index.path(&map, current));
                let mut below = None;
                while at != current && at != index.root {
                    below = Some(at);
                    at = index.parents[at];
                }
                let expected = list.entries.iter().position(|item| match *item {
                    _ if at != current => false,
                    LegendItem::Child(child) => below == Some(child),
                    LegendItem::System => direct && system(&file.path),
                    LegendItem::Direct => direct && !system(&file.path),
                    LegendItem::Grouped | LegendItem::Unmapped => false,
                });
                let expected = expected.map_or(chart::rgb(chart::REST), |row| {
                    list.row_data(row).unwrap().tint
                });
                assert_eq!(
                    legend.colour(&file.path, file.bytes),
                    expected,
                    "{}",
                    file.path
                );
            }
        }
    }

    #[test]
    fn files_of_grouped_folders_have_the_colour_of_their_row() {
        let mut map = drive(
            &[(r"C:\Users", 900), (r"C:\Windows", 50)],
            &[(r"C:\Users\a.mp4", 900)],
        );
        // Eight more folders, so that Windows has no colour of its own.
        for number in 0..8 {
            map.folders.push(Folder {
                path: format!(r"C:\{number}"),
                bytes: 100,
                files: 1,
                ..Default::default()
            });
        }
        map.folders.push(Folder {
            path: r"C:\".into(),
            bytes: 2_250,
            files: 12,
            grouped_bytes: 500,
            grouped_files: 1,
        });
        (map.bytes, map.files) = (2_250, 12);
        let list = folders(map, r"C:\");
        let row = |wanted: fn(&LegendItem) -> bool| list.entries.iter().position(wanted);
        assert_eq!(row(|item| matches!(item, LegendItem::Grouped)), Some(1));
        let legend = Legend::Folders(list.clone());
        assert_eq!(legend.colour(r"C:\Small\deep\b.mp4", 1), chart::colour(1));
        let grey = chart::rgb(chart::REST);
        assert_eq!(legend.colour(r"C:\Windows\c.mp4", 1), grey);
    }

    #[test]
    fn a_file_has_the_colour_of_its_extension_while_a_type_is_open() {
        let map = drive(
            &[],
            &[
                (r"C:\a.mkv", 900),
                (r"C:\b.MP4", 800),
                (r"C:\c.avi", 700),
                (r"C:\d.wmv", 600),
                (r"C:\e.exe", 500),
                (r"C:\f.ts", 400),
            ],
        );
        let index = FolderIndex::new(&map);
        let tally = types::tally(&map, &index, index.root);
        let list = types::TypeList::extensions(&index.types, &tally, Kind::Video);
        let legend = Legend::Extensions(Kind::Video, list.names(&index.types));
        for (path, row) in [
            (r"C:\a.mkv", 0),
            (r"C:\b.MP4", 1),
            (r"C:\c.avi", 2),
            (r"C:\d.wmv", 3),
        ] {
            let tint = list.row_data(row).unwrap().tint;
            assert_eq!(legend.colour(path, 1), tint, "{path}");
        }
        // Not a video, or at least not this one.
        let grey = chart::rgb(chart::REST);
        assert_eq!(legend.colour(r"C:\e.exe", 500), grey);
        assert_eq!(legend.colour(r"C:\f.ts", 400), grey);
    }
}
