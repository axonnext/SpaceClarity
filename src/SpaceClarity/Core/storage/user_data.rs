//! Resolve the effective account's data folder below the installed executable.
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

// Pin the account directory and all its ancestors for the session.
struct Location {
    dir: PathBuf,
    guards: Vec<DirGuard>,
}

static LOCATION: std::sync::OnceLock<Location> = std::sync::OnceLock::new();

#[cfg(windows)]
pub(super) fn private_storage() -> bool {
    LOCATION
        .get()
        .is_some_and(|location| location.validate().is_ok())
}

#[cfg(windows)]
fn account_key() -> io::Result<String> {
    privacy::account_key()
}

#[cfg(not(windows))]
fn account_key() -> io::Result<String> {
    Ok("User".into())
}

#[cfg(not(test))]
fn install_dir() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    executable
        .parent()
        .map(Path::to_owned)
        .ok_or_else(|| invalid("Missing installation folder."))
}

#[cfg(test)]
fn install_dir() -> io::Result<PathBuf> {
    // Isolate unit tests from real data and from other test processes.
    static FIXTURE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    if let Some(root) = FIXTURE.get() {
        return Ok(root.clone());
    }
    let root = loop {
        let stamp = SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "spaceclarity-test-install-{}-{stamp}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
            Ok(()) => break path,
        }
    };
    fs::create_dir(root.join("Data"))?;
    if let Err(unused) = FIXTURE.set(root) {
        fs::remove_dir(unused.join("Data"))?;
        fs::remove_dir(unused)?;
    }
    Ok(FIXTURE.get().unwrap().clone())
}

fn account_dir(install: &Path) -> io::Result<PathBuf> {
    Ok(install.join("Data").join(account_key()?))
}

#[cfg(not(windows))]
fn create_development_directory(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

impl Location {
    fn select(install: &Path, create: bool) -> io::Result<Self> {
        let container = install.join("Data");
        let mut guards = storage_parents(install)?;
        // Windows Setup provisions this container. Non-Windows development
        // builds have no installer and may create it below the executable.
        #[cfg(not(windows))]
        if create {
            revalidate_read_directories(&guards)?;
            create_development_directory(&container)?;
        }
        guards.push(DirGuard::open_read(&container)?);
        let dir = account_dir(install)?;
        revalidate_read_directories(&guards)?;
        #[cfg(windows)]
        privacy::private_child(&dir, create)?;
        #[cfg(not(windows))]
        if create {
            create_development_directory(&dir)?;
        }
        guards.push(DirGuard::open_read(&dir)?);
        let selected = Self { dir, guards };
        selected.validate()?;
        #[cfg(windows)]
        if create {
            private::probe(&selected.dir)?;
        }
        Ok(selected)
    }

    fn validate(&self) -> io::Result<()> {
        revalidate_read_directories(&self.guards)?;
        #[cfg(windows)]
        privacy::private_child(&self.dir, false)?;
        Ok(())
    }
}

pub(super) fn resolve() -> io::Result<PathBuf> {
    let install = install_dir()?;
    if LOCATION.get().is_none() {
        let location = Location::select(&install, true)?;
        migration::import_previous(&location.dir)?;
        let _ = LOCATION.set(location);
    }
    let location = LOCATION
        .get()
        .ok_or_else(|| invalid("Missing installed data folder."))?;
    if location.dir != account_dir(&install)? {
        return Err(invalid("The current account changed. Reopen SpaceClarity."));
    }
    location.validate()?;
    Ok(location.dir.clone())
}

pub(super) fn saved_display() -> io::Result<(String, String)> {
    let location = Location::select(&install_dir()?, false)?;
    let display = saved_display_in(&location.dir);
    location.validate()?;
    Ok(display)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_data_reopens_the_same_account_directory() {
        let install = super::super::tests::Fixture::new();
        fs::create_dir(install.0.join("Data")).unwrap();
        let selected = Location::select(&install.0, true).unwrap();
        assert_eq!(
            selected.dir,
            install.0.join("Data").join(account_key().unwrap())
        );
        let settings = Settings {
            threshold_gb: 37,
            ..Settings::default()
        };
        write_settings_in(&selected.dir, &settings).unwrap();
        drop(selected);
        let reopened = Location::select(&install.0, false).unwrap();
        assert_eq!(settings_from(&reopened.dir).unwrap(), settings);
        assert_eq!(fs::read_dir(&install.0).unwrap().count(), 1);
    }

    #[test]
    fn installed_data_rejects_collisions_and_unprovisioned_roots() {
        let install = super::super::tests::Fixture::new();
        let container = install.0.join("Data");
        assert!(Location::select(&install.0, false).is_err());
        #[cfg(windows)]
        assert!(Location::select(&install.0, true).is_err());
        assert!(!container.exists());
        fs::create_dir(&container).unwrap();
        let dir = account_dir(&install.0).unwrap();
        assert!(Location::select(&install.0, false).is_err());
        assert!(!dir.exists());
        fs::write(&dir, b"keep").unwrap();
        assert!(Location::select(&install.0, true).is_err());
        assert_eq!(fs::read(&dir).unwrap(), b"keep");
    }
}
