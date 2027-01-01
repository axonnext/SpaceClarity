//! One slice per leading entry, with a neutral tail for all remaining rows.
//! The full legend remains virtualised and every directory remains navigable.
use super::{MapFolder, format_bytes, t};
use crate::Core::{
    spacemap::{kinds::Kind, purpose::Purpose},
    threads,
};
use slint::{Color, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer};
use std::f32::consts::TAU;

pub(super) const COLOURS: [u32; 8] = [
    0x09998b, 0x5379d9, 0xf5a448, 0x9367d1, 0xe66976, 0x36b5d4, 0x8cb841, 0xd55b9d,
];
/// What has no colour of its own.
pub(super) const REST: u32 = 0x899da4;
/// Files whose names a short report leaves out.
pub(super) const UNNAMED: u32 = 0xbcc8cb;
const HOLE: f32 = 0.66;

pub(super) fn rgb(value: u32) -> Color {
    Color::from_rgb_u8((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

pub(super) fn colour(row: usize) -> Color {
    rgb(COLOURS.get(row).copied().unwrap_or(REST))
}

/// A kind of file has the same colour wherever it is shown.
pub(super) fn kind_colour(kind: Kind) -> Color {
    rgb(match kind {
        Kind::Video => 0x9367d1,
        Kind::Picture => 0xf5a448,
        Kind::Music => 0xd55b9d,
        Kind::Document => 0x5379d9,
        Kind::Archive => 0xd3b52b,
        Kind::DiskImage => 0xa8754f,
        Kind::Program => 0x09998b,
        Kind::Game => 0x8cb841,
        Kind::Development => 0x36b5d4,
        Kind::Data => 0x5a7a9a,
        Kind::Temporary => 0xe66976,
        Kind::System => 0x4f6d72,
        Kind::Other => REST,
    })
}

/// The same colour as the kind of file that is most like it.
pub(super) fn purpose_colour(purpose: Purpose) -> Color {
    kind_colour(match purpose {
        Purpose::Games => Kind::Game,
        Purpose::Videos => Kind::Video,
        Purpose::Photos => Kind::Picture,
        Purpose::Music => Kind::Music,
        Purpose::Documents => Kind::Document,
        Purpose::Apps => Kind::Program,
        Purpose::System => Kind::System,
        Purpose::Other => Kind::Other,
    })
}

/// A list that a ring can show. Its rows come in order of size.
pub(super) trait Shares: Model<Data = MapFolder> {
    /// The size of the whole ring.
    fn scale(&self) -> u64;
    fn bytes(&self, row: usize) -> u64;
    /// How many rows have a colour of their own. The rest share one.
    fn coloured(&self) -> usize {
        COLOURS.len()
    }
}

pub(super) fn portion(bytes: u64, total: u64) -> String {
    if total == 0 {
        return "—".into();
    }
    let p = 100.0 * bytes as f64 / total as f64;
    if bytes > 0 && p < 0.1 {
        "<0.1%".into()
    } else if bytes < total && p >= 99.95 {
        ">99.9%".into()
    } else if bytes == total || bytes == 0 {
        format!("{p:.0}%")
    } else {
        format!("{p:.1}%")
    }
}

pub(super) fn slices(view: &impl Shares) -> Vec<MapFolder> {
    let (scale, coloured) = (view.scale(), view.coloured());
    if scale == 0 {
        return vec![];
    }
    let mut rows = Vec::new();
    let mut remainder = scale;
    for index in 0..view.row_count().min(coloured) {
        let bytes = view.bytes(index);
        if bytes == 0 {
            break;
        }
        remainder -= bytes;
        rows.push(view.row_data(index).unwrap());
    }
    if remainder > 0 && view.row_count() == coloured + 1 {
        // The neutral segment represents just one item. Give it that item's action.
        rows.push(view.row_data(coloured).unwrap());
    } else if remainder > 0 {
        rows.push(MapFolder {
            title: t("Other entries").into(),
            amount: format_bytes(remainder).into(),
            portion: portion(remainder, scale).into(),
            fraction: (remainder as f64 / scale as f64) as f32,
            tint: rgb(REST),
            entry: -2,
            ..Default::default()
        });
    }
    rows
}

fn clockwise(x: f32, y: f32) -> f32 {
    (x.atan2(-y) / TAU).rem_euclid(1.0)
}

pub(super) fn segment_at(rows: ModelRc<MapFolder>, x: f32, y: f32) -> i32 {
    if !(HOLE..=1.).contains(&x.hypot(y)) {
        return -1;
    }
    let mut angle = clockwise(x, y);
    for (index, item) in rows.iter().enumerate() {
        angle -= item.fraction;
        if angle < 0. || index + 1 == rows.row_count() {
            return index as i32;
        }
    }
    -1
}

/// The ring, this many pixels wide. The renderer doesn't smooth a picture that
/// it has to scale, so the ring is drawn in the size in which it's shown.
pub(super) fn ring(rows: ModelRc<MapFolder>, side: f32) -> Image {
    let side = side.clamp(1., 2048.).round() as u32;
    let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
    let radius = side as f32 * 0.5;
    // Small sectors keep most of their width.
    let widest_gap = side as f32 / 247.;
    let mut end = 0.;
    let arcs: Vec<_> = rows
        .iter()
        .map(|row| {
            let start = end;
            end += row.fraction;
            (start, end, row.tint)
        })
        .collect();
    let paint = |i: usize, px: &mut Rgba8Pixel| {
        let x = (i as u32 % side) as f32 + 0.5 - radius;
        let y = (i as u32 / side) as f32 + 0.5 - radius;
        let r = (x * x + y * y).sqrt();
        let mut coverage = (radius - r).min(r - radius * HOLE) + 0.5;
        if coverage <= 0. {
            return;
        }
        let colour = if arcs.is_empty() {
            Color::from_rgb_u8(230, 238, 235)
        } else {
            let a = clockwise(x, y);
            let i = arcs
                .partition_point(|&(_, end, _)| end <= a)
                .min(arcs.len() - 1);
            let (start, end, tint) = arcs[i];
            if arcs.len() > 1 {
                let distance = (a - start).min(end - a) * TAU * r;
                let gap = ((end - start) * TAU * r * 0.12).min(widest_gap);
                coverage = coverage.min(distance - gap + 0.5);
            }
            tint
        };
        *px = Rgba8Pixel::new(
            colour.red(),
            colour.green(),
            colour.blue(),
            (coverage.clamp(0., 1.) * 255.) as u8,
        );
    };
    // Opening a folder waits for this, so the threads share it in bands.
    let band = (side * side.div_ceil(16)) as usize;
    threads::parts(pixels.make_mut_slice(), band, |first, band| {
        for (i, px) in band.iter_mut().enumerate() {
            paint(first + i, px);
        }
    });
    Image::from_rgba8(pixels)
}

#[cfg(test)]
mod tests {
    use super::super::{FileList, FolderIndex, FolderList};
    use super::*;
    use crate::Core::{
        spacemap::{Folder, SpaceMap},
        storage::Report,
    };
    use slint::VecModel;
    use std::sync::Arc;

    fn view(total: u64, values: &[u64]) -> FolderList {
        let map = SpaceMap {
            root: "/".into(),
            bytes: total,
            files: values.len() as u64,
            folders: values
                .iter()
                .enumerate()
                .map(|(i, &bytes)| Folder {
                    path: format!("/row{i}"),
                    bytes,
                    files: 1,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let index = FolderIndex::new(&map);
        FolderList::new(Arc::new(Report::new(&[], Some(map))), &index, index.root)
    }

    #[test]
    fn ring_preserves_the_tail_and_keeps_individual_rows_browsable() {
        let group = view(100, &[10; 10]);
        let sectors = slices(&group);
        assert_eq!(sectors.len(), COLOURS.len() + 1);
        assert_eq!(sectors.last().unwrap().entry, -2);
        assert_eq!(sectors.last().unwrap().fraction, 0.2);
        assert!((sectors.iter().map(|s| s.fraction).sum::<f32>() - 1.).abs() < 0.00001);
        assert!(group.row_data(9).unwrap().entry >= 0);
        assert_eq!(
            group.row_data(9).unwrap().tint,
            sectors.last().unwrap().tint
        );
        let ninth = slices(&view(81, &[10; 8]));
        assert_eq!(ninth.last().unwrap().entry, -1);
        let residual = slices(&view(100, &[75]));
        assert_eq!(residual[1].entry, -1);
        assert_eq!(residual[1].fraction, 0.25);
    }

    #[test]
    fn ring_uses_the_same_clockwise_order_for_hit_testing_and_rendering() {
        let rows = ModelRc::new(VecModel::from(slices(&view(100, &[40, 35, 25]))));
        assert_eq!(segment_at(rows.clone(), 0., 0.), -1);
        assert_eq!(segment_at(rows.clone(), 0.8, 0.8), -1);
        assert_eq!(segment_at(rows.clone(), 0.8, 0.), 0);
        assert_eq!(segment_at(rows.clone(), 0., 0.8), 1);
        assert_eq!(segment_at(rows, -0.6, -0.6), 2);
    }

    #[test]
    fn the_ring_is_drawn_in_the_size_in_which_it_is_shown() {
        let halves = ModelRc::new(VecModel::from(slices(&view(100, &[50, 50]))));
        for side in [150, 272, 341, 408, 544, 816] {
            let image = ring(halves.clone(), side as f32);
            assert_eq!((image.size().width, image.size().height), (side, side));
            let pixels = image.to_rgba8().unwrap();
            let drawn = |x: f32| {
                let column = (x * side as f32) as u32;
                let pixel = pixels.as_slice()[(side / 2 * side + column) as usize];
                (pixel.a > 0).then(|| Color::from_rgb_u8(pixel.r, pixel.g, pixel.b))
            };
            // The first half is on the right, and there is nothing in the middle.
            assert_eq!(drawn(0.915), Some(colour(0)));
            assert_eq!(drawn(0.085), Some(colour(1)));
            assert_eq!(drawn(0.5), None);
            assert!(pixels.as_slice().iter().any(|p| (64..192).contains(&p.a)));
        }
        assert_eq!(ring(halves, 0.).size().width, 1);
        let empty = ring(Default::default(), 100.).to_rgba8().unwrap();
        assert_eq!(empty.as_slice()[50 * 100 + 8].r, 230);
    }

    #[test]
    fn scales_handle_empty_inconsistent_tiny_and_out_of_order_values() {
        assert!(slices(&view(0, &[0])).is_empty());
        assert!(slices(&view(u64::MAX, &[u64::MAX, 2])).is_empty());
        assert_eq!(portion(0, 0), "—");
        assert_eq!(portion(1, u64::MAX), "<0.1%");
        assert_eq!(portion(u64::MAX - 1, u64::MAX), ">99.9%");
        assert_eq!(portion(10, 10), "100%");
        let mut map = crate::Core::demo::map();
        map.largest.reverse();
        let max_file = FolderIndex::new(&map).max_file;
        let files = FileList::new(Arc::new(Report::new(&[], Some(map))), max_file);
        assert_eq!(files.row_data(files.row_count() - 1).unwrap().fraction, 1.);
        assert!(files.row_data(0).unwrap().fraction < 0.3);
    }
}
