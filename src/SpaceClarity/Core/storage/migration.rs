//! Import documents written by earlier Windows versions before new defaults
//! are created: 0.14.5 used the Desktop, 0.14.6 to 0.14.8 the Data folder.
use super::*;

static INCOMPLETE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static INSTALLED_INCOMPLETE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn pending() -> bool {
    INCOMPLETE.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn installed_pending() -> bool {
    INSTALLED_INCOMPLETE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Move each old account folder under the installation's Data folder into
/// the account's own folder. An old folder never stops the app from saving,
/// and anything left behind stays in place for a later launch to retry.
#[cfg(all(windows, not(test)))]
pub(super) fn import_installed(folders: &[PathBuf], dest: &Path) {
    let mut complete = true;
    for folder in folders {
        complete &= settings_transaction(dest, || move_folder(folder, dest)).unwrap_or(false);
    }
    INSTALLED_INCOMPLETE.store(!complete, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(not(all(windows, not(test))))]
pub(super) fn import_previous(_: &Path) -> io::Result<()> {
    // Unit tests exercise an explicit fixture, never the user's Desktop.
    Ok(())
}

#[cfg(all(windows, not(test)))]
pub(super) fn import_previous(dest: &Path) -> io::Result<()> {
    let marker = dest.join(".spaceclarity-desktop-migrated");
    if marker.try_exists()? {
        return Ok(());
    }
    settings_transaction(dest, || {
        if marker.try_exists()? {
            return Ok(());
        }
        let Some(desktop) =
            crate::Core::catalog::system::folder(&windows_sys::Win32::UI::Shell::FOLDERID_Desktop)
        else {
            return Ok(());
        };
        let previous = desktop.join("spaceclarity");
        // An unavailable Desktop or a locked old document must not prevent
        // the installed app from saving its own settings and reports.
        let complete = match migrate(&previous, dest) {
            Ok(complete) => complete,
            Err(_) => false,
        };
        INCOMPLETE.store(!complete, std::sync::atomic::Ordering::Relaxed);
        if complete {
            match atomic_write(&marker, "0.14.5\n", false) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                result => result?,
            }
        }
        Ok(())
    })
}

#[cfg(any(windows, test))]
pub(super) fn validated_source(mut file: &File, name: &str) -> io::Result<String> {
    let limit = match name {
        "settings.axn2" => SETTINGS_LIMIT,
        "history.axn2" => crate::Core::history::LIMIT,
        "installations.axn2" => crate::Core::activity::DOC_LIMIT,
        _ => REPORT_LIMIT,
    };
    let length = file.metadata()?.len();
    if length > limit as u64 {
        return Err(invalid("Oversized SpaceClarity document"));
    }
    let mut text = String::new();
    text.try_reserve_exact(length as usize)
        .map_err(io::Error::other)?;
    (&mut file).take(length + 1).read_to_string(&mut text)?;
    if text.len() as u64 != length {
        return Err(invalid("Document changed during migration"));
    }
    match name {
        "settings.axn2" => {
            let mut settings: Settings = decode_doc(&text, SETTINGS_TYPE, limit)?;
            if settings.theme == "auto" {
                settings.theme = "light".into();
            }
            settings.validate()?;
        }
        "history.axn2" => crate::Core::history::validate_document(&text)?,
        "installations.axn2" => crate::Core::activity::validate_document(&text)?,
        _ => {
            validate_report(decode_report(&text)?)?;
        }
    }
    Ok(text)
}

#[cfg(any(windows, test))]
fn verified_copy(dest: &Path, text: &str) -> io::Result<File> {
    verified_bytes(dest, text.as_bytes())
}

#[cfg(any(windows, test))]
fn verified_bytes(dest: &Path, bytes: &[u8]) -> io::Result<File> {
    match atomic_bytes(dest, bytes, false) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        result => result?,
    }
    // Also finishes an interrupted migration if the copy is already complete.
    // Hold the published file against writes and replacement until removal of
    // the old handle finishes. A different destination is always preserved.
    #[cfg(windows)]
    let mut file = open_checked(dest, false, false)?;
    #[cfg(not(windows))]
    let mut file = open_document(dest)?;
    let mismatch = || {
        io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Different document already exists",
        )
    };
    if file.metadata()?.len() != bytes.len() as u64 {
        return Err(mismatch());
    }
    let mut buffer = [0u8; 8192];
    for chunk in bytes.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..chunk.len()])?;
        if &buffer[..chunk.len()] != chunk {
            return Err(mismatch());
        }
    }
    Ok(file)
}

// Read a checked file held without write sharing. A file that changes size
// while it is read is never copied.
#[cfg(windows)]
fn bounded_bytes(mut file: &File) -> io::Result<Vec<u8>> {
    let length = file.metadata()?.len();
    if length > REPORT_LIMIT as u64 {
        return Err(invalid("Oversized SpaceClarity document"));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length as usize)
        .map_err(io::Error::other)?;
    (&mut file).take(length + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != length {
        return Err(invalid("Document changed during migration"));
    }
    Ok(bytes)
}

#[cfg(windows)]
pub(super) fn handle_info(
    file: &File,
) -> io::Result<windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::*;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns the handle and info has the API's required layout.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

#[cfg(windows)]
pub(super) fn open_checked(path: &Path, directory: bool, remove: bool) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::{Foundation::GENERIC_READ, Storage::FileSystem::*};

    if !crate::Core::engine::fs_guard::regular_absolute(path) {
        return Err(invalid("Expected a local SpaceClarity data path"));
    }
    let file = OpenOptions::new()
        .access_mode(GENERIC_READ | if remove { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ | if directory { FILE_SHARE_WRITE } else { 0 })
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_BACKUP_SEMANTICS,
        )
        .open(path)?;
    let info = handle_info(&file)?;
    let flags = info.dwFileAttributes;
    if flags
        & (FILE_ATTRIBUTE_REPARSE_POINT
            | FILE_ATTRIBUTE_DEVICE
            | FILE_ATTRIBUTE_OFFLINE
            | FILE_ATTRIBUTE_RECALL_ON_OPEN
            | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
        != 0
        || (flags & FILE_ATTRIBUTE_DIRECTORY != 0) != directory
        || (!directory && info.nNumberOfLinks != 1)
        || !privacy::private_owner_acl(&file)?
    {
        return Err(invalid(
            "Expected an ordinary current-user SpaceClarity file or directory",
        ));
    }
    crate::Core::spacemap::verify_read_path(&file, path)?;
    Ok(file)
}

#[cfg(windows)]
fn migrate(previous: &Path, dest: &Path) -> io::Result<bool> {
    let parent = previous
        .parent()
        .ok_or_else(|| invalid("Missing Desktop parent"))?;
    let guards = storage_parents(parent)?;
    let directory = match open_checked(previous, true, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
        result => result?,
    };
    revalidate_read_directories(&guards)?;
    let mut moved = false;
    let mut complete = true;
    for entry in fs::read_dir(previous)? {
        let path = entry?.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("axn2"))
        {
            continue;
        }
        let Some(name) = path.file_name().and_then(OsStr::to_str) else {
            complete = false;
            continue;
        };
        let result = (|| {
            let source = open_checked(&path, false, true)?;
            let text = validated_source(&source, name)?;
            let _copy = verified_copy(&dest.join(name), &text)?;
            revalidate_read_directories(&guards)?;
            crate::Core::engine::fs_guard::remove(&source, &path, false)
        })();
        match result {
            Ok(()) => moved = true,
            // Never mark an incomplete transfer as finished. The original is
            // left alone and can be reviewed before a later launch retries.
            Err(_) => complete = false,
        }
    }
    if moved {
        remove_emptied(previous, directory, &guards)?;
    }
    Ok(complete)
}

/// Every file an account kept in its folder under Data belongs to that
/// account and SpaceClarity, including text copies and result cards. Move
/// each one byte for byte, then remove the emptied folder. A conflicting,
/// linked, foreign or oversized entry stays where it is.
#[cfg(windows)]
fn move_folder(previous: &Path, dest: &Path) -> io::Result<bool> {
    let parent = previous
        .parent()
        .ok_or_else(|| invalid("Missing Data folder"))?;
    let guards = storage_parents(parent)?;
    let directory = match open_checked(previous, true, false) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(true),
        result => result?,
    };
    revalidate_read_directories(&guards)?;
    let mut complete = true;
    for entry in fs::read_dir(previous)? {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(OsStr::to_str) else {
            complete = false;
            continue;
        };
        let result = (|| {
            let source = open_checked(&path, false, true)?;
            let bytes = bounded_bytes(&source)?;
            let _copy = verified_bytes(&dest.join(name), &bytes)?;
            revalidate_read_directories(&guards)?;
            crate::Core::engine::fs_guard::remove(&source, &path, false)
        })();
        // Keep the original for a later launch after any failure.
        complete &= result.is_ok();
    }
    remove_emptied(previous, directory, &guards)?;
    Ok(complete)
}

// Windows refuses to remove a nonempty directory. Removal is by verified
// handle and cannot unlink a replacement with the same name.
#[cfg(windows)]
fn remove_emptied(previous: &Path, directory: File, guards: &[DirGuard]) -> io::Result<()> {
    revalidate_read_directories(guards)?;
    let identity = |handle: &File| -> io::Result<_> {
        let i = handle_info(handle)?;
        if i.nFileIndexHigh == 0 && i.nFileIndexLow == 0 {
            return Err(invalid("Missing legacy directory identity"));
        }
        Ok((
            i.dwVolumeSerialNumber,
            i.nFileIndexHigh,
            i.nFileIndexLow,
            i.ftCreationTime.dwHighDateTime,
            i.ftCreationTime.dwLowDateTime,
        ))
    };
    let original = identity(&directory)?;
    drop(directory);
    let removable = open_checked(previous, true, true)?;
    if identity(&removable)? != original {
        return Err(invalid("Previous data directory changed"));
    }
    if let Err(e) = crate::Core::engine::fs_guard::remove(&removable, previous, true)
        && e.raw_os_error() != Some(windows_sys::Win32::Foundation::ERROR_DIR_NOT_EMPTY as i32)
    {
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_before_removal_and_never_replace_an_existing_document() {
        let folder = super::super::tests::Fixture::new();
        let target = folder.0.join("custom.axn2");
        let previous = user_data::EXAMPLE;
        drop(verified_copy(&target, previous).unwrap());
        drop(verified_copy(&target, previous).unwrap());
        let different = previous.replace("axondoc", "axonDoc");
        assert_eq!(different.len(), previous.len());
        assert_eq!(
            verified_copy(&target, &different).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_to_string(&target).unwrap(), previous);
    }

    #[test]
    fn only_recognised_valid_documents_qualify() {
        let folder = super::super::tests::Fixture::new();
        let path = folder.0.join("fixture.axn2");
        let settings = encode(&Settings::default(), SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        atomic_write(&path, &settings, false).unwrap();
        assert_eq!(
            validated_source(&File::open(&path).unwrap(), "settings.axn2").unwrap(),
            settings
        );
        assert!(validated_source(&File::open(&path).unwrap(), "custom.axn2").is_err());
        atomic_write(&path, user_data::EXAMPLE, true).unwrap();
        assert_eq!(
            validated_source(&File::open(&path).unwrap(), "custom.axn2").unwrap(),
            user_data::EXAMPLE
        );
        assert!(validated_source(&File::open(&path).unwrap(), "history.axn2").is_err());
        assert!(validated_source(&File::open(&path).unwrap(), "installations.axn2").is_err());
        atomic_write(&path, "unrelated contents", true).unwrap();
        assert!(validated_source(&File::open(&path).unwrap(), "custom.axn2").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn windows_migrates_valid_files_and_keeps_colliding_unrelated_and_linked_files() {
        if crate::Core::platform::standard_session_blocked() {
            return;
        }
        let fixture = super::super::tests::Fixture::new();
        let old = fixture.0.join("old");
        let new = fixture.0.join("new");
        private::create_directory(&new).unwrap();
        assert!(migrate(&old, &new).unwrap());
        assert!(!old.exists());
        private::create_directory(&old).unwrap();
        atomic_write(&old.join("my report.axn2"), user_data::EXAMPLE, false).unwrap();
        assert!(migrate(&old, &new).unwrap());
        assert!(!old.exists());
        assert_eq!(
            fs::read_to_string(new.join("my report.axn2")).unwrap(),
            user_data::EXAMPLE
        );

        private::create_directory(&old).unwrap();
        let settings = encode(&Settings::default(), SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        atomic_write(&old.join("settings.axn2"), &settings, false).unwrap();
        atomic_write(&old.join("leave.txt"), "mine", false).unwrap();
        atomic_write(&old.join("foreign.axn2"), "mine", false).unwrap();
        atomic_write(&old.join("conflict.axn2"), user_data::EXAMPLE, false).unwrap();
        atomic_write(&new.join("conflict.axn2"), "existing", false).unwrap();
        atomic_write(&old.join("linked.axn2"), user_data::EXAMPLE, false).unwrap();
        fs::hard_link(old.join("linked.axn2"), fixture.0.join("keep.axn2")).unwrap();
        assert!(!migrate(&old, &new).unwrap());
        assert!(!old.join("settings.axn2").exists());
        assert_eq!(
            fs::read_to_string(new.join("settings.axn2")).unwrap(),
            settings
        );
        assert!(old.join("linked.axn2").exists());
        assert!(old.join("foreign.axn2").exists());
        assert!(old.join("leave.txt").exists());
        assert!(old.join("conflict.axn2").exists());
        assert_eq!(
            fs::read_to_string(new.join("conflict.axn2")).unwrap(),
            "existing"
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_moves_every_file_from_an_old_account_folder() {
        if crate::Core::platform::standard_session_blocked() {
            return;
        }
        let fixture = super::super::tests::Fixture::new();
        let old = fixture.0.join("old");
        let new = fixture.0.join("new");
        private::create_directory(&new).unwrap();
        assert!(move_folder(&old, &new).unwrap());
        // An empty old folder is removed as well.
        private::create_directory(&old).unwrap();
        assert!(move_folder(&old, &new).unwrap());
        assert!(!old.exists());

        private::create_directory(&old).unwrap();
        let card = [0x89, b'P', b'N', b'G', 0, 1, 2, 3];
        atomic_bytes(&old.join("Result card.png"), &card, false).unwrap();
        atomic_write(&old.join("report.txt"), "text copy", false).unwrap();
        atomic_write(
            &old.join(".spaceclarity-desktop-migrated"),
            "0.14.5\n",
            false,
        )
        .unwrap();
        // A copy left by an interrupted move finishes the move.
        atomic_write(&old.join("settings.axn2"), "same", false).unwrap();
        atomic_write(&new.join("settings.axn2"), "same", false).unwrap();
        assert!(move_folder(&old, &new).unwrap());
        assert!(!old.exists());
        assert_eq!(fs::read(new.join("Result card.png")).unwrap(), card);
        assert_eq!(
            fs::read_to_string(new.join("report.txt")).unwrap(),
            "text copy"
        );
        assert_eq!(
            fs::read_to_string(new.join(".spaceclarity-desktop-migrated")).unwrap(),
            "0.14.5\n"
        );
        private::check_acl(&new.join("Result card.png"));

        private::create_directory(&old).unwrap();
        atomic_write(&old.join("history.axn2"), "older", false).unwrap();
        atomic_write(&new.join("history.axn2"), "newer", false).unwrap();
        atomic_write(&old.join("linked.axn2"), "linked", false).unwrap();
        fs::hard_link(old.join("linked.axn2"), fixture.0.join("keep.axn2")).unwrap();
        atomic_write(&old.join("moved.axn2"), "moved", false).unwrap();
        assert!(!move_folder(&old, &new).unwrap());
        assert_eq!(
            fs::read_to_string(old.join("history.axn2")).unwrap(),
            "older"
        );
        assert_eq!(
            fs::read_to_string(new.join("history.axn2")).unwrap(),
            "newer"
        );
        assert!(old.join("linked.axn2").exists());
        assert!(!new.join("linked.axn2").exists());
        assert_eq!(fs::read_to_string(new.join("moved.axn2")).unwrap(), "moved");
        assert!(!old.join("moved.axn2").exists());
    }
}
