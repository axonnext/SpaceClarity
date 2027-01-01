//! The treemap with one large box for all files that are for the same thing,
//! such as games, with its name, its size and its share of the folder on
//! display.
use super::{
    super::{BlockData, BlockKind, MainWindow, MapBox},
    BATCH, FolderIndex, MapState, Wanted, chart,
    find::{Filter, Pick},
    layout::{Course, Layout, Space, divide},
    tree::Canvas,
    workers,
};
use crate::Core::{
    format_bytes,
    localise::{capitals, file_count, t},
    spacemap::{SpaceMap, purpose::Purpose},
};
use slint::{Color, ComponentHandle, ModelRc, VecModel};

/// The bytes and the number of files for each purpose.
type Sums = [(u64, u64); Purpose::ALL.len()];

/// Add up the recorded files in a folder and the folders inside it.
fn sums(map: &SpaceMap, index: &FolderIndex, folder: usize) -> Sums {
    let add = |sums: &mut Sums, file: usize| {
        let sum = &mut sums[index.types.purpose(file) as usize];
        sum.0 = sum.0.saturating_add(map.largest[file].bytes);
        sum.1 += 1;
    };
    let parts = if folder == index.root {
        // Every file on the list is on the drive, also in a folder that has
        // no row of its own.
        let files = map.largest.len();
        workers::map(files.div_ceil(BATCH), |batch| {
            let mut sums = Sums::default();
            let start = batch * BATCH;
            (start..files.min(start + BATCH)).for_each(|file| add(&mut sums, file));
            sums
        })
    } else {
        let folders = index.within(folder);
        let batches: Vec<_> = folders.chunks(BATCH).collect();
        workers::map(batches.len(), |batch| {
            let mut sums = Sums::default();
            for &folder in batches[batch] {
                let files = index.files_in(folder).iter();
                files.for_each(|&file| add(&mut sums, file));
            }
            sums
        })
    };
    parts.into_iter().fold(Sums::default(), |mut all, part| {
        for (sum, more) in all.iter_mut().zip(part) {
            sum.0 = sum.0.saturating_add(more.0);
            sum.1 += more.1;
        }
        all
    })
}

/// What one box stands for.
struct Group {
    /// Nothing is known about files whose names a short report leaves out.
    purpose: Option<Purpose>,
    bytes: u64,
    files: u64,
}

impl Group {
    fn title(&self) -> String {
        t(self
            .purpose
            .map_or("Files without recorded names", Purpose::label))
    }

    fn tint(&self) -> Color {
        self.purpose
            .map_or(chart::rgb(chart::UNNAMED), chart::purpose_colour)
    }
}

/// A rectangle as the window measures it: where it begins, and how large it is.
type Place = [f32; 4];

/// The boxes on display, the largest first.
pub(super) struct Boxes {
    /// For everything on the map, and not for one of its folders.
    whole: bool,
    groups: Vec<Group>,
    /// What all of them take up.
    total: u64,
    places: Vec<Place>,
}

impl Boxes {
    fn new(map: &SpaceMap, index: &FolderIndex, folder: usize, bytes: u64) -> Self {
        let mut groups: Vec<_> = Purpose::ALL
            .into_iter()
            .zip(sums(map, index, folder))
            .filter(|&(_, (bytes, _))| bytes > 0)
            .map(|(purpose, (bytes, files))| Group {
                purpose: Some(purpose),
                bytes,
                files,
            })
            .collect();
        let known = groups
            .iter()
            .fold(0u64, |sum, group| sum.saturating_add(group.bytes));
        if bytes > known {
            groups.push(Group {
                purpose: None,
                bytes: bytes - known,
                files: 0,
            });
        }
        // Groups of the same size keep their own order.
        groups.sort_by_key(|group| std::cmp::Reverse(group.bytes));
        Self {
            whole: folder == index.root,
            groups,
            total: bytes.max(known),
            places: Vec::new(),
        }
    }

    /// Give every box its share of the room.
    fn arrange(&mut self, canvas: Canvas, layout: Layout) {
        let scale = f64::from(canvas.scale);
        let pixels = |length: f32| (f64::from(length) * scale).round();
        let space = Space {
            right: pixels(canvas.width),
            bottom: pixels(canvas.height),
            ..Default::default()
        };
        self.places = vec![Place::default(); self.groups.len()];
        let total: f64 = self.groups.iter().map(|group| group.bytes as f64).sum();
        // Something that isn't a number is never true in a comparison.
        if !(total > 0.0 && space.width() >= 1.0 && space.height() >= 1.0) {
            return;
        }
        let sizes = self.groups.iter().map(|group| group.bytes).enumerate();
        let places = &mut self.places;
        divide(
            layout,
            Course::new(layout, space),
            space,
            total,
            sizes,
            &mut |group: usize, part: Space, _| {
                // Two boxes beside each other have the same edge, which lies
                // between two pixels of the screen.
                let edge = |at: f64| (at.round() / scale) as f32;
                let (left, top) = (edge(part.left), edge(part.top));
                let (right, bottom) = (edge(part.right), edge(part.bottom));
                places[group] = [left, top, right - left, bottom - top];
            },
        );
    }

    /// The box at this place.
    fn at(&self, x: f32, y: f32) -> Option<usize> {
        self.places.iter().position(|&[left, top, width, height]| {
            (left..left + width).contains(&x) && (top..top + height).contains(&y)
        })
    }

    fn rows(&self) -> Vec<MapBox> {
        let row = |(group, &[x, y, width, height]): (&Group, &Place)| {
            let title = group.title();
            let portion = chart::portion(group.bytes, self.total);
            let share = if self.whole {
                t("{} of storage").replacen("{}", &portion, 1)
            } else {
                portion.clone()
            };
            MapBox {
                entry: group.purpose.map_or(-1, |purpose| purpose as i32),
                heading: capitals(&title).into(),
                title: title.into(),
                amount: format_bytes(group.bytes).into(),
                share: share.into(),
                portion: portion.into(),
                detail: if group.purpose.is_some() {
                    file_count(group.files).into()
                } else {
                    Default::default()
                },
                tint: group.tint(),
                x,
                y,
                width,
                height,
            }
        };
        self.groups.iter().zip(&self.places).map(row).collect()
    }
}

impl MapState {
    pub(super) fn show_boxes(&mut self, w: &MainWindow, map: &SpaceMap) {
        let (bytes, _) = self.totals_here(map);
        let boxes = Boxes::new(map, &self.index, self.current, bytes);
        let named: Vec<_> = boxes
            .groups
            .iter()
            .filter(|group| group.bytes as f64 >= boxes.total as f64 * 0.001)
            .map(|group| BlockKind {
                title: group.title().into(),
                tint: group.tint(),
            })
            .collect();
        w.global::<BlockData>()
            .set_kinds(ModelRc::new(VecModel::from(named)));
        self.boxes = Some(boxes);
        self.draw_boxes(w);
    }

    pub(super) fn draw_boxes(&mut self, w: &MainWindow) {
        let (canvas, layout) = (self.canvas, self.look.layout);
        let Some(boxes) = &mut self.boxes else {
            return;
        };
        boxes.arrange(canvas, layout);
        let ui = w.global::<BlockData>();
        ui.set_boxes(ModelRc::new(VecModel::from(boxes.rows())));
        ui.set_revision(ui.get_revision().wrapping_add(1));
        self.mark(w);
    }

    pub(super) fn box_at(&self, x: f32, y: f32) -> i32 {
        let found = self.boxes.as_ref().and_then(|boxes| boxes.at(x, y));
        found.map_or(-1, |found| found as i32)
    }

    /// The box whose files are listed.
    pub(super) fn chosen_box(&self) -> Option<usize> {
        let chosen = Some(self.chosen?);
        let mut groups = self.boxes.as_ref()?.groups.iter();
        groups.position(|group| group.purpose == chosen)
    }

    /// List the files in a box, or all files again if it was this one.
    pub(super) fn choose_box(&mut self, w: &MainWindow, entry: i32) {
        let purpose = usize::try_from(entry).ok();
        let Some(&purpose) = purpose.and_then(|entry| Purpose::ALL.get(entry)) else {
            return;
        };
        if self.scan.is_some() || self.boxes.is_none() {
            return;
        }
        if self.chosen == Some(purpose) {
            return self.biggest(w);
        }
        let filter = Filter {
            pick: Pick::Purpose(purpose),
            ..Default::default()
        };
        self.pick(w, Wanted::Purpose(purpose), self.current, filter);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::spacemap::{BigFile, Folder};

    const WINDOW: Canvas = Canvas {
        width: 702.0,
        height: 402.0,
        scale: 1.25,
    };

    fn atlas(drive: &str) -> SpaceMap {
        crate::Core::demo::atlas(std::path::Path::new(drive)).unwrap()
    }

    fn boxes(map: &SpaceMap, folder: &str) -> Boxes {
        let index = FolderIndex::new(map);
        let row = map.folders.iter().position(|row| row.path == folder);
        let bytes = row.map_or(map.bytes, |row| map.folders[row].bytes);
        Boxes::new(map, &index, row.unwrap_or(index.root), bytes)
    }

    #[test]
    fn every_file_is_in_one_box() {
        for (drive, folder) in [
            ("C:", r"C:\"),
            ("D:", r"D:\"),
            ("C:", r"C:\Users\Demo\Downloads"),
        ] {
            let map = atlas(drive);
            let found = boxes(&map, folder);
            let inside = map.folders.iter().find(|row| row.path == folder).unwrap();
            let sum = |of: fn(&Group) -> u64| found.groups.iter().map(of).sum::<u64>();
            assert_eq!(sum(|group| group.bytes), inside.bytes, "{folder}");
            assert_eq!(sum(|group| group.files), inside.files, "{folder}");
            assert!(found.groups.is_sorted_by(|a, b| a.bytes >= b.bytes));
            assert!(found.groups.iter().all(|group| group.purpose.is_some()));
        }
        let map = atlas("C:");
        let found = boxes(&map, r"C:\");
        assert_eq!(found.groups.len(), Purpose::ALL.len());
        let of = |purpose| {
            let group = found.groups.iter().find(|g| g.purpose == Some(purpose));
            group.unwrap().bytes
        };
        // All of Windows' folder and its files directly on the drive.
        assert_eq!(of(Purpose::System), 39_000_000_000 + 4_100_000_000);
        assert_eq!(of(Purpose::Games), 24_000_000_000);
        assert!(of(Purpose::Apps) > 76_000_000_000);
        assert!(of(Purpose::Videos) > 45_000_000_000 && of(Purpose::Videos) < 57_000_000_000);
    }

    #[test]
    fn a_curve_arranges_the_boxes_in_its_own_way() {
        for (drive, folder) in [
            ("C:", r"C:\"),
            ("D:", r"D:\"),
            ("C:", r"C:\Users\Demo\Downloads"),
            ("C:", r"C:\Users\Demo\Videos"),
        ] {
            let mut found = boxes(&atlas(drive), folder);
            assert!(found.groups.len() > 2);
            let [rows, squares, hilbert, moore] = Layout::ALL.map(|layout| {
                found.arrange(WINDOW, layout);
                found.places.clone()
            });
            assert!(squares != hilbert && squares != moore, "{folder}");
            assert!(hilbert != moore && hilbert != rows, "{folder}");
        }
    }

    #[test]
    fn a_box_is_as_large_as_its_share() {
        let mut found = boxes(&atlas("C:"), r"C:\");
        for layout in Layout::ALL {
            found.arrange(WINDOW, layout);
            let size = |&[_, _, width, height]: &Place| f64::from(width) * f64::from(height);
            let all = f64::from(WINDOW.width) * f64::from(WINDOW.height);
            let sum: f64 = found.places.iter().map(size).sum();
            assert!((sum / all - 1.0).abs() < 0.002, "{layout:?} {sum}");
            for (group, place) in found.groups.iter().zip(&found.places) {
                let share = group.bytes as f64 / found.total as f64;
                assert!((size(place) / all - share).abs() < 0.004, "{layout:?}");
            }
            // Each place belongs to one of them.
            for (number, &[x, y, width, height]) in found.places.iter().enumerate() {
                assert_eq!(found.at(x + width / 2.0, y + height / 2.0), Some(number));
                assert!(x >= 0.0 && x + width <= WINDOW.width + 0.5);
                assert!(y >= 0.0 && y + height <= WINDOW.height + 0.5);
            }
        }
        assert_eq!(found.at(-1.0, 5.0), None);
        assert_eq!(found.at(5.0, 1000.0), None);
        let rows = found.rows();
        assert_eq!(rows[0].title, "Apps");
        assert_eq!(rows[0].heading, "APPS");
        assert!(rows[0].share.ends_with("% of storage"), "{}", rows[0].share);
        // In a folder, it's the share of that folder.
        let mut inside = boxes(&atlas("C:"), r"C:\Users\Demo\Downloads");
        inside.arrange(WINDOW, Layout::Squarified);
        let rows = inside.rows();
        assert!(rows.iter().all(|row| row.share == row.portion));
    }

    #[test]
    fn files_without_names_have_a_box_that_cannot_be_opened() {
        let map = SpaceMap {
            root: r"C:\".into(),
            bytes: 1000,
            files: 50,
            largest: vec![BigFile {
                path: r"C:\Film.mkv".into(),
                bytes: 300,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut found = boxes(&map, r"C:\");
        found.arrange(WINDOW, Layout::Squarified);
        let rows = found.rows();
        let shown: Vec<_> = rows
            .iter()
            .map(|row| (row.title.as_str(), row.entry))
            .collect();
        let video = Purpose::Videos as i32;
        assert_eq!(
            shown,
            [("Files Without Recorded Names", -1), ("Videos", video)]
        );
        assert!(rows[0].detail.is_empty() && rows[1].detail == "1 file");
    }

    #[test]
    fn strange_reports_and_sizes_are_harmless() {
        let file = |path: &str, bytes| BigFile {
            path: path.into(),
            bytes,
            ..Default::default()
        };
        let huge = SpaceMap {
            root: "/".into(),
            bytes: 5,
            files: 3,
            folders: vec![Folder {
                path: "/".into(),
                bytes: 5,
                files: 3,
                ..Default::default()
            }],
            largest: vec![
                file("/a.mp4", u64::MAX),
                file("/b.mp4", u64::MAX),
                file("/c.jpg", u64::MAX),
                file("/d.mp3", 1),
                file("/e.txt", 0),
            ],
            ..Default::default()
        };
        let empty = SpaceMap {
            root: "/".into(),
            ..Default::default()
        };
        for (map, count) in [(&huge, 3), (&empty, 0)] {
            let mut found = boxes(map, "/");
            assert_eq!(found.groups.len(), count);
            for (width, height, scale) in [
                (710.0, 390.0, 1.0),
                (1.0, 1.0, 1.0),
                (0.0, 50.0, 1.0),
                (-5.0, 50.0, 2.0),
                (f32::NAN, 50.0, 1.0),
                (300.0, 200.0, 0.0),
            ] {
                for layout in Layout::ALL {
                    found.arrange(
                        Canvas {
                            width,
                            height,
                            scale,
                        },
                        layout,
                    );
                    let rows = found.rows();
                    assert!(rows.iter().all(|row| row.x.is_finite()));
                    assert!(rows.iter().all(|row| row.width >= 0.0 && row.height >= 0.0));
                    found.at(3.0, 3.0);
                }
            }
        }
    }
}
