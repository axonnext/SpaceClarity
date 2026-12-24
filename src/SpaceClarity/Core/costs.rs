//! What it costs to keep files that haven't changed for a long time: where
//! they are, on another drive or in cloud storage.
use super::{
    catalog,
    spacemap::{SpaceMap, system_file},
};
use std::{collections::HashMap, path::Path};

/// Smaller files don't add up to much, and there can be millions of them.
pub(crate) const LEAST: u64 = 1 << 20;
/// Drives and cloud storage are sold by this many bytes.
const TERABYTE: f64 = 1e12;
/// How many folders are listed.
const FOLDERS: usize = 100;

struct Kept {
    bytes: u64,
    changed: u32,
    folder: u32,
}

/// The files of a drive that could be kept somewhere else, from its last scan.
#[derive(Default)]
pub(crate) struct Files {
    files: Vec<Kept>,
    folders: Vec<String>,
}

/// Files that are old and large enough, and the folders they are in.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Choice {
    pub(crate) files: u64,
    pub(crate) bytes: u64,
    /// The one with the most of these files first.
    pub(crate) folders: Vec<(String, u64)>,
}

/// The folder that a file is in. The root of a drive keeps its separator.
fn folder_of(path: &str) -> &str {
    let end = path.rfind(['\\', '/']).unwrap_or(0);
    &path[..if end == 2 { 3 } else { end }]
}

/// Whether Windows needs the files in this folder to be where they are.
fn windows_own(folder: &str) -> bool {
    match folder.split(['\\', '/']).nth(1) {
        None | Some("") => false,
        Some(top) => catalog::windows_folder(top) || catalog::part_of_windows(Path::new(folder)),
    }
}

impl Files {
    pub(crate) fn new(map: &SpaceMap) -> Self {
        let mut found = Self::default();
        let mut known: HashMap<&str, Option<u32>> = HashMap::new();
        // Nobody can say how old a file is without the day of its last change.
        let large = map
            .largest
            .iter()
            .filter(|file| file.bytes >= LEAST && file.changed > 0);
        for file in large {
            let folder = folder_of(&file.path);
            let place = *known.entry(folder).or_insert_with(|| {
                if windows_own(folder) {
                    return None;
                }
                found.folders.push(folder.to_owned());
                u32::try_from(found.folders.len() - 1).ok()
            });
            if let Some(folder) = place
                && !system_file(&map.root, &file.path)
            {
                found.files.push(Kept {
                    bytes: file.bytes,
                    changed: file.changed,
                    folder,
                });
            }
        }
        found
    }

    /// The files of at least this size that last changed on or before a day.
    pub(crate) fn choose(&self, day: u32, least: u64) -> Choice {
        let mut choice = Choice::default();
        let mut sums = vec![0u64; self.folders.len()];
        for file in &self.files {
            if file.bytes >= least && file.changed <= day {
                choice.files += 1;
                choice.bytes = choice.bytes.saturating_add(file.bytes);
                let sum = &mut sums[file.folder as usize];
                *sum = sum.saturating_add(file.bytes);
            }
        }
        choice.folders = self
            .folders
            .iter()
            .zip(sums)
            .filter(|&(_, bytes)| bytes > 0)
            .map(|(folder, bytes)| (folder.clone(), bytes))
            .collect();
        choice
            .folders
            .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        choice.folders.truncate(FOLDERS);
        choice
    }
}

/// The three ways to keep files, in the order they are shown: on this drive,
/// on another one and in cloud storage.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Costs {
    /// `None` without a price.
    pub(crate) totals: [Option<f64>; 3],
    /// What cloud storage costs each month.
    pub(crate) month: Option<f64>,
    /// The way that costs the least, if there is anything to compare.
    pub(crate) lowest: Option<usize>,
}

/// The prices are for a terabyte. A drive is paid for once, and cloud storage
/// every month.
pub(crate) fn costs(bytes: u64, prices: [Option<f64>; 3], years: u32) -> Costs {
    let size = bytes as f64 / TERABYTE;
    let [here, other, month] = prices.map(|price| price.map(|price| price * size));
    let cloud = month.map(|month| month * 12.0 * f64::from(years));
    let totals = [here, other, cloud];
    let known = || {
        totals
            .iter()
            .enumerate()
            .filter_map(|(way, &cost)| Some((way, cost?)))
    };
    let lowest = if bytes > 0 && known().count() > 1 {
        known()
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(way, _)| way)
    } else {
        None
    };
    Costs {
        totals,
        month,
        lowest,
    }
}

/// A price as people type it: with a point or a comma, and maybe the sign of
/// their currency before or after it.
pub(crate) fn price(text: &str) -> Option<f64> {
    let part = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',');
    let start = text.find(part)?;
    let end = text.rfind(part)? + 1;
    if text[..start].contains(['-', '−']) {
        return None;
    }
    let number: String = text[start..end]
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\'')
        .collect();
    if !number.chars().all(part) {
        return None;
    }
    let marks: Vec<_> = number.match_indices(['.', ',']).collect();
    // Several of the same mark only divide a long number into groups.
    let point = marks
        .last()
        .filter(|(_, last)| marks.len() == 1 || marks.iter().any(|(_, mark)| mark != last));
    let (whole, rest) = match point {
        Some(&(at, _)) => (&number[..at], &number[at + 1..]),
        None => (number.as_str(), ""),
    };
    let whole = whole.replace(['.', ','], "");
    let value: f64 = format!("{whole}.{rest}0").parse().ok()?;
    (value.is_finite() && value < 1e9 && !(whole.is_empty() && rest.is_empty())).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::spacemap::BigFile;

    fn map(files: &[(&str, u64, u32)]) -> SpaceMap {
        SpaceMap {
            root: r"C:\".into(),
            largest: files
                .iter()
                .map(|&(path, bytes, changed)| BigFile {
                    path: path.into(),
                    bytes,
                    changed,
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn only_old_and_large_files_that_can_be_moved_are_counted() {
        const MIB: u64 = 1 << 20;
        let files = Files::new(&map(&[
            (r"C:\Videos\a.mkv", 900 * MIB, 100),
            (r"C:\Videos\b.mkv", 300 * MIB, 200),
            (r"C:\Photos\c.dng", 400 * MIB, 100),
            (r"C:\disc.iso", 50 * MIB, 90),
            (r"C:\hiberfil.sys", 9000 * MIB, 1),
            (r"C:\Windows\Installer\d.msi", 700 * MIB, 1),
            (r"C:\$Recycle.Bin\S-1\e.zip", 700 * MIB, 1),
            (r"C:\Photos\unknown.dng", 700 * MIB, 0),
            (r"C:\Photos\small.jpg", MIB - 1, 1),
        ]));
        let all = files.choose(200, MIB);
        assert_eq!((all.files, all.bytes), (4, 1650 * MIB));
        assert_eq!(
            all.folders,
            [
                (r"C:\Videos".to_owned(), 1200 * MIB),
                (r"C:\Photos".to_owned(), 400 * MIB),
                (r"C:\".to_owned(), 50 * MIB),
            ]
        );
        let old = files.choose(100, 100 * MIB);
        assert_eq!((old.files, old.bytes), (2, 1300 * MIB));
        assert_eq!(files.choose(50, MIB), Choice::default());
        assert_eq!(folder_of("/home/me/file"), "/home/me");
    }

    #[test]
    fn costs_follow_the_size_and_the_years() {
        let found = costs(500_000_000_000, [Some(100.0), Some(30.0), Some(8.0)], 3);
        assert_eq!(found.totals, [Some(50.0), Some(15.0), Some(144.0)]);
        assert_eq!((found.month, found.lowest), (Some(4.0), Some(1)));
        // One price alone is nothing to compare, and neither is nothing.
        let one = costs(500_000_000_000, [None, Some(30.0), None], 3);
        assert_eq!((one.totals[1], one.lowest), (Some(15.0), None));
        assert_eq!(costs(0, [Some(1.0); 3], 1).lowest, None);
        let free = costs(1 << 40, [Some(0.0), Some(0.0), None], 10);
        assert_eq!(free.lowest, Some(0));
    }

    #[test]
    fn prices_can_be_typed_in_many_ways() {
        for (text, expected) in [
            ("100", 100.0),
            (" 7,50 ", 7.5),
            ("4.995", 4.995),
            ("$1,299.99", 1299.99),
            ("1.299,99 €", 1299.99),
            ("1 299,99", 1299.99),
            ("1,234,567", 1_234_567.0),
            ("CA$ 30", 30.0),
            (".5", 0.5),
            ("5.", 5.0),
            ("0", 0.0),
        ] {
            assert_eq!(price(text), Some(expected), "{text}");
        }
        for text in ["", "  ", "abc", "-5", "1e5", "5/7", ".", "99999999999999"] {
            assert_eq!(price(text), None, "{text}");
        }
    }
}
