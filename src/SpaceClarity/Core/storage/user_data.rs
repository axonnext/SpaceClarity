//! Resolve the effective account's data folder. Windows keeps it in the
//! account's own profile, %LOCALAPPDATA%\SpaceClarity, where no other account
//! can create, claim or hold it. Every Windows build uses that folder, a
//! development build included, so develop in a disposable account. Builds for
//! other systems, which are for development only, keep it beside the executable.
use super::*;

#[cfg(windows)]
mod recovery;

pub(super) const EXAMPLE: &str = include_str!("../../../../demo-sample_report.axn2");
pub(super) fn report_name(name: &OsStr) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("axn2"))
        && !name.eq_ignore_ascii_case(SAMPLE_NAME)
        && !name.eq_ignore_ascii_case(PROVISIONAL)
        && !STATE_DOCUMENTS.iter().any(|n| name.eq_ignore_ascii_case(n))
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
    account: String,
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

// The folder that holds each account's data folder.
#[cfg(all(windows, not(test)))]
fn data_root() -> io::Result<PathBuf> {
    privacy::local_app_data()
}

#[cfg(any(not(windows), test))]
fn data_root() -> io::Result<PathBuf> {
    install_dir()
}

#[cfg(windows)]
const FOLDER: &str = "SpaceClarity";

#[cfg(windows)]
fn account_dir(root: &Path, _account: &str) -> PathBuf {
    root.join(FOLDER)
}

#[cfg(not(windows))]
fn account_dir(root: &Path, account: &str) -> PathBuf {
    root.join("Data").join(account)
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
    if let Err(unused) = FIXTURE.set(root) {
        fs::remove_dir(unused)?;
    }
    Ok(FIXTURE.get().unwrap().clone())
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
    fn select(root: &Path, create: bool) -> io::Result<Self> {
        let account = account_key()?;
        let mut guards = storage_parents(root)?;
        let dir = account_dir(root, &account);
        revalidate_read_directories(&guards)?;
        // Only this account can create a folder in its own profile. Never
        // adopt or repair an existing folder that is not private.
        #[cfg(windows)]
        privacy::private_child(&dir, create)?;
        // Builds for other systems have no installer and keep the files below
        // the executable.
        #[cfg(not(windows))]
        {
            let container = root.join("Data");
            if create {
                create_development_directory(&container)?;
            }
            guards.push(DirGuard::open_read(&container)?);
            revalidate_read_directories(&guards)?;
            if create {
                create_development_directory(&dir)?;
            }
        }
        guards.push(DirGuard::open_read(&dir)?);
        let selected = Self {
            account,
            dir,
            guards,
        };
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

// Folders that 0.14.6 to 0.14.8 kept under the installation's Data folder.
#[cfg(all(windows, not(test)))]
fn legacy_folders(account: &str) -> io::Result<recovery::Legacy> {
    Ok(recovery::legacy(&install_dir()?.join("Data"), account))
}

pub(super) fn resolve() -> io::Result<PathBuf> {
    let root = data_root()?;
    if LOCATION.get().is_none() {
        let location = Location::select(&root, true)?;
        // Move files from the old shared folder first. They can include the
        // marker that records a finished Desktop import from 0.14.5.
        #[allow(unused_mut)]
        let mut held: Vec<&str> = Vec::new();
        #[cfg(all(windows, not(test)))]
        match legacy_folders(&location.account) {
            Ok(legacy) => {
                held.extend(migration::import_installed(&legacy.folders, &location.dir));
                if legacy.unresolved {
                    held.extend(STATE_DOCUMENTS);
                    migration::unresolved();
                }
            }
            Err(_) => {
                held.extend(STATE_DOCUMENTS);
                migration::unresolved();
            }
        }
        held.extend(migration::import_previous(&location.dir)?);
        // Until a previous version's document has moved, or where its folder
        // could not be checked, keep new ones from taking its place.
        hold(&location.dir, &held);
        let _ = recover_provisional(&location.dir);
        let _ = LOCATION.set(location);
        // Reports, text copies and cards follow, without the settings lock.
        #[cfg(all(windows, not(test)))]
        migration::after_first();
    }
    let location = LOCATION
        .get()
        .ok_or_else(|| invalid("Missing installed data folder."))?;
    if location.account != account_key()? || location.dir != account_dir(&root, &location.account) {
        return Err(invalid("The current account changed. Reopen SpaceClarity."));
    }
    location.validate()?;
    Ok(location.dir.clone())
}

/// The account's data folder as SpaceClarity resolves it in every session,
/// without creating or checking anything.
pub(super) fn folder() -> io::Result<PathBuf> {
    Ok(account_dir(&data_root()?, &account_key()?))
}

pub(super) fn saved_display() -> io::Result<(String, String)> {
    match Location::select(&data_root()?, false) {
        Ok(location) => {
            let display = saved_display_in(&location.dir);
            location.validate()?;
            Ok(display)
        }
        // A report opened before the first full launch can still use the
        // display preferences kept in the old folder, without moving them.
        #[cfg(all(windows, not(test)))]
        Err(e) if e.kind() == io::ErrorKind::NotFound => legacy_folders(&account_key()?)?
            .folders
            .first()
            .map(|dir| saved_display_in(dir))
            .ok_or(e),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_output_cannot_claim_a_pending_settings_filename() {
        let root = super::super::tests::Fixture::new();
        let dir = &root.0;
        for name in [PROVISIONAL, "SETTINGS.Provisional.AXN2"] {
            assert!(destination(dir, Path::new(name)).is_err());
            assert!(destination(dir, &dir.join(name)).is_err());
        }
        assert!(!dir.join(PROVISIONAL).exists());
    }

    #[test]
    fn report_list_excludes_pending_settings_but_keeps_custom_reports() {
        let root = super::super::tests::Fixture::new();
        let dir = &root.0;
        let custom = dir.join("review.provisional.axn2");
        fs::write(&custom, EXAMPLE).unwrap();
        let pending = dir.join(PROVISIONAL);
        write_settings_at(&pending, &Settings::default()).unwrap();
        assert_eq!(report_paths_from(dir).unwrap(), vec![custom]);
        assert_eq!(read_settings_at(&pending).unwrap(), Settings::default());
    }

    #[test]
    fn account_data_reopens_the_same_account_directory() {
        let root = super::super::tests::Fixture::new();
        let account = account_key().unwrap();
        assert!(Location::select(&root.0, false).is_err());
        let selected = Location::select(&root.0, true).unwrap();
        assert_eq!(selected.dir, account_dir(&root.0, &account));
        #[cfg(windows)]
        assert_eq!(selected.dir, root.0.join("SpaceClarity"));
        let settings = Settings {
            threshold_gb: 37,
            ..Settings::default()
        };
        write_settings_in(&selected.dir, &settings).unwrap();
        drop(selected);
        let reopened = Location::select(&root.0, false).unwrap();
        assert_eq!(settings_from(&reopened.dir).unwrap(), settings);
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 1);
    }

    #[test]
    fn account_data_never_replaces_or_adopts_an_existing_entry() {
        let root = super::super::tests::Fixture::new();
        let dir = account_dir(&root.0, &account_key().unwrap());
        fs::create_dir_all(dir.parent().unwrap()).unwrap();
        fs::write(&dir, b"keep").unwrap();
        assert!(Location::select(&root.0, true).is_err());
        assert_eq!(fs::read(&dir).unwrap(), b"keep");
        // A folder with inherited permissions is not private to the account.
        #[cfg(windows)]
        {
            fs::remove_file(&dir).unwrap();
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("keep.txt"), b"keep").unwrap();
            assert!(Location::select(&root.0, true).is_err());
            assert_eq!(fs::read(dir.join("keep.txt")).unwrap(), b"keep");
        }
    }
}
