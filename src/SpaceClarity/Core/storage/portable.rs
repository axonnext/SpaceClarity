//! The executable's own directory is the only root for SpaceClarity state.
//! Never use the working directory, the Desktop or the profile as a fallback.
use super::*;

pub(super) const EXAMPLE: &str = include_str!("../../../../demo-sample_report.axn2");
pub(super) fn report_name(name: &OsStr) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("axn2"))
        && ![
            SAMPLE_NAME,
            "settings.axn2",
            "history.axn2",
            "installations.axn2",
        ]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n))
}

/// A CLI file name can specify the managed directory explicitly, but never
/// changes where the application puts documents or names a state file.
pub(super) fn destination(dir: &Path, path: &Path) -> io::Result<PathBuf> {
    checked_destination(dir, path, false)
}

pub(super) fn text_destination(dir: &Path, path: &Path) -> io::Result<PathBuf> {
    checked_destination(dir, path, true)
}

fn checked_destination(dir: &Path, path: &Path, text: bool) -> io::Result<PathBuf> {
    let name = path
        .file_name()
        .filter(|n| {
            if text {
                Path::new(n)
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
                    && !n.eq_ignore_ascii_case("ThirdParty.txt")
                    && !n.eq_ignore_ascii_case("SHA256SUMS.txt")
            } else {
                report_name(n)
            }
        })
        .ok_or_else(|| {
            invalid(if text {
                "Choose a new .txt report name."
            } else {
                "Choose a new .axn2 report name."
            })
        })?;
    if path.parent().is_some_and(|p| {
        !p.as_os_str().is_empty() && !p.as_os_str().eq_ignore_ascii_case(dir.as_os_str())
    }) {
        return Err(invalid(format!(
            "Use a file name or a path inside {}",
            dir.display()
        )));
    }
    let result = dir.join(name);
    if !crate::Core::engine::fs_guard::regular_absolute(&result)
        || name.to_string_lossy().contains([':', '/', '\\'])
    {
        return Err(invalid("Invalid report name."));
    }
    Ok(result)
}

// Pick one root for the session. Re-check it for every operation, without
// switching destinations when permissions change or a Data entry appears.
#[cfg(windows)]
struct Location {
    dir: PathBuf,
    private: bool,
    guards: Vec<DirGuard>,
}

#[cfg(windows)]
static LOCATION: std::sync::OnceLock<Location> = std::sync::OnceLock::new();

#[cfg(windows)]
pub(super) fn private_storage() -> bool {
    LOCATION.get().is_some_and(|location| location.private)
}

// A root settings file may have been saved when creation of Data failed.
// Do not lose it on the next launch just because permissions changed.
#[cfg(any(windows, test))]
fn try_private_child(root_settings: bool, privacy: io::Result<bool>) -> bool {
    !root_settings
        && match privacy {
            Ok(private) => !private,
            Err(e) => e.kind() == io::ErrorKind::PermissionDenied,
        }
}

#[cfg(windows)]
fn has_settings(dir: &Path) -> bool {
    // A damaged or unreadable document must still go through the normal
    // read error and explicit replacement flow. Never follow a link here.
    !matches!(
        fs::symlink_metadata(dir.join("settings.axn2")),
        Err(e) if e.kind() == io::ErrorKind::NotFound
    )
}

#[cfg(windows)]
impl Location {
    fn select(root: &Path) -> io::Result<Self> {
        let mut guards = storage_parents(root)?;
        let data = root.join("Data");
        let root_settings = has_settings(root);
        let privacy = privacy::directory(root);
        let root_private = matches!(privacy, Ok(true));
        if matches!(fs::symlink_metadata(&data), Err(e) if e.kind() == io::ErrorKind::NotFound)
            && try_private_child(root_settings, privacy)
        {
            revalidate_read_directories(&guards)?;
            // Creating a private subfolder is an optimisation. A provider
            // may permit files but deny new folders or custom descriptors.
            let _ = private::create_directory(&data);
        }

        // An unusable Data entry (including links) stays untouched. Only
        // inspect or probe its contents after pinning the ordinary directory.
        let child = DirGuard::open_read(&data).ok();
        let prefer_data = child.is_some() && (!root_settings || has_settings(&data));
        let probe_child = || {
            revalidate_read_directories(&guards)?;
            child
                .as_ref()
                .ok_or_else(|| invalid("Data folder changed"))?
                .revalidate()?;
            private::probe(&data)
        };
        let use_data = if prefer_data && probe_child().is_ok() {
            true
        } else {
            revalidate_read_directories(&guards)?;
            match private::probe(root) {
                Ok(()) => false,
                Err(_) if !prefer_data && child.is_some() => {
                    probe_child()?;
                    true
                }
                Err(error) => return Err(error),
            }
        };

        let (dir, private) = if use_data {
            guards.push(child.ok_or_else(|| invalid("Data folder changed"))?);
            let verified = privacy::private_child(&data, false).is_ok();
            (data, verified)
        } else {
            (root.to_path_buf(), root_private)
        };
        let result = Self {
            dir,
            private,
            guards,
        };
        result.validate()?;
        Ok(result)
    }

    fn validate(&self) -> io::Result<()> {
        // ACLs are advisory. Recheck the pinned identities and final paths
        // on every access and let each I/O operation enforce current rights.
        revalidate_read_directories(&self.guards)
    }
}

#[cfg(windows)]
pub(super) fn resolve(root: &Path) -> io::Result<PathBuf> {
    if LOCATION.get().is_none() {
        // Do not hold an initialisation lock across filesystem calls. The
        // panic logger can also request this path, and two jobs can race.
        let _ = LOCATION.set(Location::select(root)?);
    }
    let location = LOCATION
        .get()
        .ok_or_else(|| invalid("No portable folder"))?;
    location.validate()?;
    Ok(location.dir.clone())
}

#[test]
fn portable_storage_uses_root_when_acl_checks_are_unavailable_or_settings_exist() {
    assert!(!try_private_child(false, Ok(true)));
    assert!(try_private_child(false, Ok(false)));
    assert!(try_private_child(
        false,
        Err(io::ErrorKind::PermissionDenied.into())
    ));
    assert!(!try_private_child(true, Ok(false)));
    assert!(!try_private_child(
        true,
        Err(io::ErrorKind::PermissionDenied.into())
    ));
    for kind in [io::ErrorKind::Unsupported, io::ErrorKind::Other] {
        assert!(!try_private_child(false, Err(kind.into())));
    }
}

#[cfg(all(test, windows))]
#[test]
fn shared_portable_root_uses_protected_data_across_restarts_without_migrating_files() {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            SECURITY_ATTRIBUTES,
        },
        Storage::FileSystem::CreateDirectoryW,
    };
    if crate::Core::platform::standard_session_blocked() {
        return;
    }
    let path = std::env::temp_dir().join(format!(
        "spaceclarity-shared-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let name = wide(&path).unwrap();
    let mut raw = std::ptr::null_mut();
    // SAFETY: use a synthetic, non-local SID for the unrelated writer.
    // The descriptor is only used for a new, disposable fixture.
    unsafe {
        assert_ne!(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                windows_sys::w!(
                    "D:P(A;;FA;;;OW)(A;;FA;;;SY)(A;;FW;;;S-1-5-21-1307812574-2651469863-1927637945-2647)"
                ),
                SDDL_REVISION_1,
                &mut raw,
                std::ptr::null_mut()
            ),
            0
        );
        let attr = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: raw,
            bInheritHandle: 0,
        };
        let made = CreateDirectoryW(name.as_ptr(), &attr);
        LocalFree(raw);
        assert_ne!(made, 0);
    }
    let file = path.join("unrelated.txt");
    fs::write(&file, "unchanged").unwrap();
    if private::supports_acl(&File::open(&file).unwrap()).unwrap() {
        assert!(!privacy::directory(&path).unwrap());
        let selected = Location::select(&path).unwrap();
        assert_eq!(selected.dir, path.join("Data"));
        assert!(selected.private);
        let settings = Settings {
            recycle_downloads: true,
            threshold_gb: 37,
            ..Settings::default()
        };
        write_settings_in(&selected.dir, &settings).unwrap();
        assert!(fs::rename(&selected.dir, path.join("redirect")).is_err());
        drop(selected);
        let reopened = Location::select(&path).unwrap();
        assert_eq!(settings_from(&reopened.dir).unwrap(), settings);
        assert_eq!(fs::read(&file).unwrap(), b"unchanged");
        assert!(!privacy::directory(&path).unwrap());
        drop(reopened);
        // Even when both copies exist, an established Data takes priority.
        write_settings_in(&path, &Settings::default()).unwrap();
        assert_eq!(Location::select(&path).unwrap().dir, path.join("Data"));
        fs::remove_dir_all(path.join("Data")).unwrap();
        // A root settings document pins the choice across restarts.
        let root = Location::select(&path).unwrap();
        assert_eq!(root.dir, path);
        assert!(!root.private);
        write_settings_in(&root.dir, &settings).unwrap();
        drop(root);
        assert_eq!(
            settings_from(&Location::select(&path).unwrap().dir).unwrap(),
            settings
        );
    } else {
        let root = Location::select(&path).unwrap();
        assert_eq!(root.dir, path);
        assert!(!root.private);
        write_settings_in(&root.dir, &Settings::default()).unwrap();
        assert_eq!(settings_from(&root.dir).unwrap(), Settings::default());
    }
    fs::remove_dir_all(&path).unwrap();
}

#[cfg(all(test, windows))]
#[test]
fn portable_storage_ignores_collisions_and_reuses_writable_shared_data() {
    if crate::Core::platform::standard_session_blocked() {
        return;
    }
    let root = std::env::temp_dir().join(format!(
        "spaceclarity-data-choice-{}-{}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    let data = root.join("Data");
    fs::write(&data, b"leave this file intact").unwrap();
    assert_eq!(Location::select(&root).unwrap().dir, root);
    assert_eq!(fs::read(&data).unwrap(), b"leave this file intact");
    fs::remove_file(&data).unwrap();

    let other = root.join("Unrelated");
    fs::create_dir(&other).unwrap();
    if std::os::windows::fs::symlink_dir(&other, &data).is_ok() {
        assert_eq!(Location::select(&root).unwrap().dir, root);
        assert_eq!(fs::read_dir(&other).unwrap().count(), 0);
        fs::remove_dir(&data).unwrap();
    }
    fs::create_dir(&data).unwrap();
    let selected = Location::select(&root).unwrap();
    assert_eq!(selected.dir, data);
    assert_eq!(fs::read_dir(&data).unwrap().count(), 0);
    let settings = Settings {
        threshold_gb: 81,
        ..Settings::default()
    };
    write_settings_in(&selected.dir, &settings).unwrap();
    drop(selected);
    assert_eq!(
        settings_from(&Location::select(&root).unwrap().dir).unwrap(),
        settings
    );
    fs::remove_dir_all(&root).unwrap();
}
