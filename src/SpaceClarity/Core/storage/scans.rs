//! The scans in saved reports. The first lines of a file say what was scanned
//! and when. Its folders are only read once two scans are compared.
use super::*;
use crate::Core::threads::Lanes;
use std::io::{BufRead, BufReader};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Scan {
    pub path: PathBuf,
    pub created: chrono::DateTime<chrono::FixedOffset>,
    /// The drive or folder that was mapped, and the size of all of it.
    pub map: Option<(String, u64)>,
    /// The size of everything that a cleanup scan found.
    pub found: Option<u128>,
}

impl Scan {
    pub(crate) fn of(report: &Report, path: PathBuf) -> Self {
        let sizes = report.findings.iter().map(|item| u128::from(item.bytes));
        let map = report.space_map.as_ref();
        Self {
            path,
            created: report.created,
            found: (map.is_none() || !report.findings.is_empty()).then(|| sizes.sum()),
            map: map.map(|map| (map.root.clone(), map.bytes)),
        }
    }
}

/// The longest line that a report needs before its folders.
const LINE: u64 = 1 << 20;

/// What the first lines say, if they are the way SpaceClarity writes them.
fn beginning(path: &Path, file: impl Read) -> io::Result<Option<Scan>> {
    let mut file = BufReader::with_capacity(16 * 1024, file);
    let mut line = String::new();
    let mut read = move |line: &mut String| -> io::Result<bool> {
        line.clear();
        file.by_ref().take(LINE).read_line(line)?;
        Ok(line.ends_with('\n'))
    };
    for expected in pretty::PREFIX.split_inclusive('\n') {
        if !read(&mut line)? || line != expected {
            return Ok(None);
        }
    }
    let mut created = None;
    let (mut found, mut total) = (false, 0u128);
    let mut root = None;
    while read(&mut line)? {
        let text = line.trim_end_matches('\n');
        let field = |name: &str| text.strip_prefix(name);
        let map = if let Some(schema) = field("    schema: ") {
            if schema.parse() != Ok(SCHEMA) {
                return Ok(None);
            }
            continue;
        } else if let Some(time) = field("    created: ^") {
            created = chrono::DateTime::parse_from_rfc3339(time).ok();
            continue;
        } else if let Some(bytes) = field("        bytes: ") {
            let Ok(bytes) = bytes.parse::<u64>() else {
                return Ok(None);
            };
            (found, total) = (true, total + u128::from(bytes));
            continue;
        } else if let Some(name) = field("      root: ") {
            root = serde_axon::from_str::<String>(name).ok();
            continue;
        } else if text == "    space_map: null" {
            None
        } else if let Some(bytes) = field("      bytes: ") {
            let (Some(root), Ok(bytes)) = (root, bytes.parse()) else {
                return Ok(None);
            };
            Some((root, bytes))
        } else {
            continue;
        };
        return Ok(created.map(|created| Scan {
            path: path.to_owned(),
            created,
            found: (map.is_none() || found).then_some(total),
            map,
        }));
    }
    Ok(None)
}

/// The scan in a report, wherever that is.
pub(crate) fn scan_in(path: &Path) -> io::Result<Scan> {
    let (file, length) = open_source(path, REPORT_LIMIT)?;
    match beginning(path, file.take(length)) {
        Ok(Some(scan)) => Ok(scan),
        // Another program may have laid it out differently.
        _ => Ok(Scan::of(&read_report(path)?, path.to_owned())),
    }
}

/// The scans in the reports that SpaceClarity saved, the newest one first. A
/// file that can't be read isn't one.
pub(crate) fn saved_scans() -> io::Result<Vec<Scan>> {
    in_user_scope(|| scans_in_folder(&app_dir()?))
}

fn scans_in_folder(dir: &Path) -> io::Result<Vec<Scan>> {
    let guards = storage_parents(dir)?;
    let paths = report_paths_from(dir)?;
    let mut lanes = Lanes::default();
    let lane = lanes.drive(dir);
    let read = |index: usize| scan_in(&paths[index]).ok();
    let scans = threads::map_lanes(lanes.media, paths.len(), |_| lane, read);
    revalidate_read_directories(&guards)?;
    let mut scans: Vec<_> = scans.into_iter().flatten().collect();
    scans.sort_by_key(|scan| std::cmp::Reverse(scan.created));
    Ok(scans)
}

/// The reports of two scans, to compare them.
pub(crate) fn read_scans(paths: [&Path; 2]) -> io::Result<[Report; 2]> {
    let read = |index: usize| in_user_scope(|| read_report(paths[index]));
    let mut reports = threads::map(2, read).into_iter();
    let mut next = || reports.next().ok_or_else(|| invalid("Missing report"))?;
    Ok([next()?, next()?])
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;

    fn map(root: &str, bytes: u64) -> SpaceMap {
        SpaceMap {
            root: root.into(),
            bytes,
            files: 2,
            folders: vec![Folder {
                path: root.into(),
                bytes,
                files: 2,
                ..Folder::default()
            }],
            ..SpaceMap::default()
        }
    }

    fn finding(path: &str, bytes: u64) -> ReportItem {
        ReportItem {
            id: format!("Temporary/{path}"),
            label: "\n    space_map: null\n".into(),
            path: path.into(),
            bytes,
            ..ReportItem::default()
        }
    }

    #[test]
    fn the_first_lines_say_the_same_as_the_whole_report() {
        let mut reports = vec![
            storage_sample(),
            Report::new(&[], None),
            Report::new(&[], Some(map(r"D:\", u64::MAX))),
            Report::new(&[], Some(map("C:\\Users\\Zoë \"X\"\n\u{202e}", 7))),
        ];
        let mut cleanup = Report::new(&[], None);
        cleanup.findings = (0..700)
            .map(|n| finding(&format!(r"C:\Temp\{n}"), u64::MAX - n))
            .collect();
        reports.push(cleanup.clone());
        cleanup.space_map = Some(map("/home/ann", 90));
        cleanup.space_map.as_mut().unwrap().coverage.excluded = vec!["/home/ann/x".into()];
        reports.push(cleanup);
        for report in reports {
            let text = encode_report(&report).unwrap();
            let path = Path::new("a.axn2");
            let scan = beginning(path, text.as_bytes()).unwrap().unwrap();
            assert_eq!(scan, Scan::of(&report, path.into()));
            // A file that ends too soon isn't a scan.
            let end = text.find("\n    space_map: ").unwrap();
            assert_eq!(beginning(path, &text.as_bytes()[..end]).unwrap(), None);
        }
    }

    fn storage_sample() -> Report {
        sample_report().unwrap()
    }

    #[test]
    fn saved_scans_come_newest_first_and_without_other_documents() {
        let folder = Fixture::new();
        let dir = &folder.0;
        let report = |day: u32, map| {
            let mut report = Report::new(&[], map);
            let time = format!("2026-12-{day:02}T10:00:00-07:00");
            report.created = chrono::DateTime::parse_from_rfc3339(&time).unwrap();
            report
        };
        let old = report(3, Some(map(r"C:\", 100)));
        let new = report(9, Some(map(r"C:\", 300)));
        let cleanup = report(5, None);
        write_report(&dir.join("z.axn2"), &old).unwrap();
        write_report(&dir.join("a.axn2"), &new).unwrap();
        write_report(&dir.join("m.axn2"), &cleanup).unwrap();
        // The same report in another layout.
        let text = encode_report(&old)
            .unwrap()
            .replace("    created", "     created");
        fs::write(dir.join("other.axn2"), text).unwrap();
        for (name, text) in [
            ("settings.axn2", "axondoc{\n}\n"),
            (
                "broken.axn2",
                "axondoc{\n  document_type: \"spaceclarity/scan-report\"\n",
            ),
            ("empty.axn2", ""),
            ("notes.txt", pretty::PREFIX),
        ] {
            fs::write(dir.join(name), text).unwrap();
        }
        let scans = scans_in_folder(dir).unwrap();
        let names: Vec<_> = scans.iter().map(|scan| leaf(&scan.path)).collect();
        assert_eq!(names[..2], ["a.axn2", "m.axn2"]);
        let mut last = names[2..].to_vec();
        last.sort();
        assert_eq!(last, ["other.axn2", "z.axn2"]);
        assert_eq!(scans[0].map, Some((r"C:\".into(), 300)));
        assert_eq!((&scans[1].map, scans[1].found), (&None, Some(0)));
        let [older, newer] = read_scans([&scans[2].path, &scans[0].path]).unwrap();
        assert_eq!((older, newer), (old, new));
        assert!(read_scans([&scans[2].path, &dir.join("empty.axn2")]).is_err());
    }

    fn leaf(path: &Path) -> String {
        path.file_name().unwrap().to_string_lossy().into_owned()
    }
}
