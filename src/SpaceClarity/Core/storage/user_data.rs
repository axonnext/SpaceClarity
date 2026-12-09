//! Resolve installed application data independently of the executable and working directory.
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

// Hold the selected directory and its parent chain for the session. An account
// change or a replaced folder cannot redirect a later operation.
struct Location {
    dir: PathBuf,
    #[cfg(windows)]
    private: bool,
    guards: Vec<DirGuard>,
}

static LOCATION: std::sync::OnceLock<Location> = std::sync::OnceLock::new();

#[cfg(windows)]
pub(super) fn private_storage() -> bool {
    LOCATION.get().is_some_and(|location| location.private)
}

#[cfg(all(windows, not(test)))]
pub(super) fn desktop() -> io::Result<PathBuf> {
    use windows_sys::Win32::UI::Shell::FOLDERID_Desktop;
    crate::Core::catalog::system::folder(&FOLDERID_Desktop)
        .ok_or_else(|| invalid("Windows could not locate the Desktop for this account."))
}

// Non-Windows command-line development builds use a Desktop below HOME.
// The Windows release always resolves the registered Windows known folder.
#[cfg(not(any(windows, test)))]
pub(super) fn desktop() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .ok_or_else(|| invalid("Cannot locate the account's home folder."))?;
    Ok(home.join("Desktop"))
}

#[cfg(test)]
pub(super) fn desktop() -> io::Result<PathBuf> {
    // The test executable never reads or writes anyone's real Desktop.
    static FIXTURE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    if let Some(desktop) = FIXTURE.get() {
        return Ok(desktop.clone());
    }
    let path = loop {
        let stamp = SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "spaceclarity-test-desktop-{}-{stamp}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
            Ok(()) => break path,
        }
    };
    if let Err(unused) = FIXTURE.set(path) {
        fs::remove_dir(unused)?;
    }
    Ok(FIXTURE.get().unwrap().clone())
}

impl Location {
    fn select(desktop: &Path, install: &Path) -> io::Result<Self> {
        let mut guards = storage_parents(desktop)?;
        let program = DirGuard::open_read(install)?;
        if guards.iter().any(|guard| guard.same_directory(&program)) {
            return Err(invalid(
                "The data folder is inside the program installation.",
            ));
        }
        let dir = desktop.join(APP_FOLDER);
        revalidate_read_directories(&guards)?;
        match fs::symlink_metadata(&dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                #[cfg(windows)]
                let created = match private::create_directory(&dir) {
                    Err(_)
                        if privacy::directory(desktop)
                            .is_err_and(|e| e.kind() == io::ErrorKind::Unsupported) =>
                    {
                        fs::create_dir(&dir)
                    }
                    result => result,
                };
                #[cfg(not(windows))]
                let created = {
                    use std::os::unix::fs::DirBuilderExt;
                    fs::DirBuilder::new().mode(0o700).create(&dir)
                };
                if let Err(e) = created
                    && e.kind() != io::ErrorKind::AlreadyExists
                {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
            Ok(_) => {}
        }
        let child = DirGuard::open_read(&dir)?;
        if child.same_directory(&program) {
            return Err(invalid("The data folder is the program installation."));
        }
        guards.push(child);
        revalidate_read_directories(&guards)?;
        #[cfg(windows)]
        private::probe(&dir)?;
        Ok(Self {
            #[cfg(windows)]
            private: privacy::private_child(&dir, false).is_ok(),
            dir,
            guards,
        })
    }
}

pub(super) fn resolve() -> io::Result<PathBuf> {
    let desktop = desktop()?;
    if LOCATION.get().is_none() {
        let program = std::env::current_exe()?;
        let install = program
            .parent()
            .ok_or_else(|| invalid("Missing installation folder."))?;
        let _ = LOCATION.set(Location::select(&desktop, install)?);
    }
    let location = LOCATION
        .get()
        .ok_or_else(|| invalid("Missing Desktop data folder."))?;
    if location.dir != desktop.join(APP_FOLDER) {
        return Err(invalid(
            "The account's Desktop changed. Reopen SpaceClarity.",
        ));
    }
    revalidate_read_directories(&location.guards)?;
    Ok(location.dir.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_data_reopens_the_same_desktop_directory() {
        let desktop = super::super::tests::Fixture::new();
        let install = super::super::tests::Fixture::new();
        let location = Location::select(&desktop.0, &install.0).unwrap();
        assert_eq!(location.dir, desktop.0.join("spaceclarity"));
        let settings = Settings {
            threshold_gb: 37,
            ..Settings::default()
        };
        write_settings_in(&location.dir, &settings).unwrap();
        drop(location);
        let reopened = Location::select(&desktop.0, &install.0).unwrap();
        assert_eq!(settings_from(&reopened.dir).unwrap(), settings);
        assert_eq!(fs::read_dir(&install.0).unwrap().count(), 0);
    }

    #[test]
    fn installed_data_rejects_collisions_and_installation_overlap() {
        let desktop = super::super::tests::Fixture::new();
        let install = super::super::tests::Fixture::new();
        let dir = desktop.0.join(APP_FOLDER);
        assert!(Location::select(&desktop.0, &desktop.0).is_err());
        assert!(!dir.exists());
        fs::write(&dir, b"keep").unwrap();
        assert!(Location::select(&desktop.0, &install.0).is_err());
        assert_eq!(fs::read(&dir).unwrap(), b"keep");
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
        assert!(Location::select(&desktop.0, &dir).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    }
}
