//! The report picker owns the selection. A path inside a document cannot
//! authorise removal. Only app-generated files in this account are eligible.
use super::*;
use crate::Core::threads::Lanes;

#[derive(Clone)]
pub(crate) struct SavedReport {
    pub path: PathBuf,
    pub bytes: u64,
    #[cfg(windows)]
    stamp: Option<Stamp>,
    // Reports are deleted on Windows only. A test can list some that could be.
    #[cfg(not(windows))]
    removable: bool,
}

impl SavedReport {
    pub(crate) fn removable(&self) -> bool {
        #[cfg(windows)]
        return self.stamp.is_some();
        #[cfg(not(windows))]
        self.removable
    }

    /// A report for a list on the screen. There is no file behind it.
    #[cfg(test)]
    pub(crate) fn listed(name: &str, bytes: u64, removable: bool) -> Self {
        Self {
            path: name.into(),
            bytes,
            #[cfg(windows)]
            stamp: removable.then_some(Stamp {
                volume: 0,
                index: 0,
                created: 0,
                modified: 0,
                bytes,
            }),
            #[cfg(not(windows))]
            removable,
        }
    }
}

#[cfg(any(windows, test))]
fn managed_report(dir: &Path, path: &Path) -> bool {
    path.parent() == Some(dir)
        && path.extension() == Some(OsStr::new("axn2"))
        && report_sort_key(path).is_some()
        && user_data::destination(dir, path).is_ok_and(|p| p.as_os_str() == path.as_os_str())
}

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    volume: u32,
    index: u64,
    created: u64,
    modified: u64,
    bytes: u64,
}

#[cfg(windows)]
impl Stamp {
    fn read(file: &File) -> io::Result<Self> {
        let info = migration::handle_info(file)?;
        let pair = |hi: u32, lo: u32| (u64::from(hi) << 32) | u64::from(lo);
        let index = pair(info.nFileIndexHigh, info.nFileIndexLow);
        if index == 0 || info.nNumberOfLinks != 1 {
            return Err(invalid("The location could not be verified."));
        }
        Ok(Self {
            volume: info.dwVolumeSerialNumber,
            index,
            created: pair(
                info.ftCreationTime.dwHighDateTime,
                info.ftCreationTime.dwLowDateTime,
            ),
            modified: pair(
                info.ftLastWriteTime.dwHighDateTime,
                info.ftLastWriteTime.dwLowDateTime,
            ),
            bytes: pair(info.nFileSizeHigh, info.nFileSizeLow),
        })
    }
}

pub(crate) fn saved_reports() -> io::Result<Vec<SavedReport>> {
    in_user_scope(|| saved_in(&app_dir()?))
}

fn saved_in(dir: &Path) -> io::Result<Vec<SavedReport>> {
    let guards = storage_parents(dir)?;
    let paths = report_paths_from(dir)?;
    let read = |index: usize| {
        let path = &paths[index];
        let meta = fs::symlink_metadata(path).ok()?;
        if !regular_document(&meta) {
            return None;
        }
        let bytes = meta.len();
        #[cfg(windows)]
        let stamp = if managed_report(dir, path) {
            migration::open_checked(path, false, false)
                .and_then(|file| Stamp::read(&file))
                .ok()
                .filter(|s| s.bytes == bytes)
        } else {
            None
        };
        Some(SavedReport {
            path: path.clone(),
            bytes,
            #[cfg(windows)]
            stamp,
            #[cfg(not(windows))]
            removable: false,
        })
    };
    let mut lanes = Lanes::default();
    let lane = lanes.drive(dir);
    let rows = threads::map_lanes(lanes.media, paths.len(), |_| lane, read);
    revalidate_read_directories(&guards)?;
    Ok(rows.into_iter().flatten().collect())
}

#[cfg(windows)]
pub(crate) fn remove_saved(report: &SavedReport) -> io::Result<()> {
    in_user_scope(|| remove_from(&app_dir()?, report))
}

#[cfg(windows)]
fn remove_from(dir: &Path, report: &SavedReport) -> io::Result<()> {
    let path = &report.path;
    let changed = || invalid("The saved report changed. Review it again.");
    if !managed_report(dir, path) {
        return Err(changed());
    }
    let expected = report.stamp.ok_or_else(changed)?;
    let guards = storage_parents(dir)?;
    // Authorisation comes from the confirmed listing and this handle, never
    // from the bytes inside the file. Even a destroyed header or an old, large
    // report can be removed without allocating, reading or decoding its contents.
    let file = migration::open_checked(path, false, true)?;
    if Stamp::read(&file)? != expected {
        return Err(changed());
    }
    revalidate_read_directories(&guards)?;
    crate::Core::spacemap::verify_read_path(&file, path)?;
    if Stamp::read(&file)? != expected || !privacy::private_owner_acl(&file)? {
        return Err(changed());
    }
    crate::Core::engine::fs_guard::remove(&file, path, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removal_only_accepts_generated_names_directly_inside_the_account() {
        let fixture = super::super::tests::Fixture::new();
        let dir = &fixture.0;
        let name = "Disk-Atlas-D-8-Files-2026-12-06_13-04-36.005-0600-1.axn2";
        assert!(managed_report(dir, &dir.join(name)));
        assert!(!managed_report(dir, &dir.join("other").join(name)));
        for reserved in [
            "custom.axn2",
            "history.axn2",
            "settings.axn2",
            "installations.axn2",
            SAMPLE_NAME,
        ] {
            assert!(!managed_report(dir, &dir.join(reserved)));
        }
        assert!(!managed_report(dir, &dir.join(name).with_extension("txt")));
    }

    #[cfg(windows)]
    #[test]
    fn removal_refuses_replacements_and_non_reports() {
        let fixture = super::super::tests::Fixture::new();
        let dir = &fixture.0;
        let report = sample_report().unwrap();
        let path = publish_report(dir, &export_stem(&report, SystemTime::now()), &report).unwrap();
        let first = saved_in(dir).unwrap().pop().unwrap();
        assert!(first.removable());
        assert_eq!(first.bytes, fs::metadata(&path).unwrap().len());
        let original = dir.join("first.bak");
        fs::rename(&path, &original).unwrap();
        write_report(&path, &report).unwrap();
        assert!(remove_from(dir, &first).is_err());
        assert_eq!(read_report(&path).unwrap(), report);
        let current = saved_in(dir).unwrap().pop().unwrap();
        remove_from(dir, &current).unwrap();
        assert!(!path.exists());
        assert!(original.exists());
        let path = dir.join("custom.axn2");
        atomic_write(&path, "axondoc{note:42}", false).unwrap();
        let unrelated = saved_in(dir).unwrap().pop().unwrap();
        assert!(remove_from(dir, &unrelated).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "axondoc{note:42}");
    }

    #[cfg(windows)]
    #[test]
    fn confirmed_removal_of_damaged_unsupported_and_oversized_reports_never_parses() {
        let fixture = super::super::tests::Fixture::new();
        let dir = &fixture.0;
        let report = sample_report().unwrap();
        let path = dir.join(format!("{}.axn2", export_stem(&report, SystemTime::now())));
        let encoded = encode_report(&report).unwrap();
        let mut later = report.clone();
        later.schema += 1;
        for content in [
            String::new(),
            "damaged header".to_owned(),
            encoded[..encoded.floor_char_boundary(encoded.len() / 2)].to_owned(),
            encode_report(&later).unwrap(),
        ] {
            atomic_write(&path, &content, false).unwrap();
            assert!(read_report(&path).is_err());
            let current = saved_in(dir).unwrap().pop().unwrap();
            assert!(current.removable());
            remove_from(dir, &current).unwrap();
            assert!(!path.exists());
        }
        atomic_write(&path, pretty::PREFIX, false).unwrap();
        OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(REPORT_LIMIT as u64 + 1)
            .unwrap();
        let large = saved_in(dir).unwrap().pop().unwrap();
        assert!(large.removable());
        assert_eq!(large.bytes, REPORT_LIMIT as u64 + 1);
        remove_from(dir, &large).unwrap();
        assert!(!path.exists());
    }

    #[cfg(windows)]
    #[test]
    fn confirmed_removal_refuses_changes_and_hard_links() {
        let fixture = super::super::tests::Fixture::new();
        let dir = &fixture.0;
        let path = dir.join("Cleanup-Scan-2-Findings-2026-12-06_13-04-36-0600.axn2");
        atomic_write(&path, "first", false).unwrap();
        let listed = saved_in(dir).unwrap().pop().unwrap();
        fs::write(&path, "changed").unwrap();
        assert!(remove_from(dir, &listed).is_err());
        let latest = saved_in(dir).unwrap().pop().unwrap();
        let alias = dir.join("other.txt");
        fs::hard_link(&path, &alias).unwrap();
        assert!(!saved_in(dir).unwrap().pop().unwrap().removable());
        assert!(remove_from(dir, &latest).is_err());
        assert!(path.exists());
        assert_eq!(fs::read(&alias).unwrap(), b"changed");
    }
}
