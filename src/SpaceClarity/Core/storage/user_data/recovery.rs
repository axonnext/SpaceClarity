//! Find the folder an account used under the installation's Data folder
//! before 0.14.9. Each account now keeps its files in its own profile, so
//! this module only reads. It never creates, claims or records a folder.
use super::*;
use std::{os::windows::fs::OpenOptionsExt, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
    Storage::FileSystem::*,
    System::Registry::*,
};

fn utf16(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn check(code: u32) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

// The Data directory survives upgrades, repair, uninstall and reinstall.
// Distinguish installations by the actual pinned directory, not path spelling.
fn identity(container: &Path) -> io::Result<String> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL,
        )
        .open(container)?;
    crate::Core::spacemap::verify_read_path(&file, container)?;
    let info = migration::handle_info(&file)?;
    if info.nFileIndexHigh == 0 && info.nFileIndexLow == 0 {
        return Err(invalid("The Data folder has no file identity."));
    }
    Ok(format!(
        "{:08x}-{:08x}{:08x}-{:08x}{:08x}",
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
        info.ftCreationTime.dwHighDateTime,
        info.ftCreationTime.dwLowDateTime
    ))
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: owned handle from a successful registry open.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

// Open the effective SID explicitly. HKCU can be cached for a different
// security context. A launch without the loaded hive cannot read it.
fn profile(sid: &str) -> io::Result<Key> {
    let mut key = null_mut();
    // SAFETY: the trusted account SID comes from the effective Windows token.
    check(unsafe {
        RegOpenKeyExW(
            HKEY_USERS,
            utf16(sid).as_ptr(),
            0,
            KEY_QUERY_VALUE,
            &mut key,
        )
    })?;
    Ok(Key(key))
}

const SUBKEY: windows_sys::core::PCWSTR = windows_sys::w!("Software\\SpaceClarity\\DataFolders");
type Token = [u8; 16];

// 0.14.8 recorded a random suffix here when another account had already
// taken the folder named with this account's SID.
fn read(sid: &str, value: &[u16]) -> io::Result<Option<Token>> {
    let profile = profile(sid)?;
    let mut token = [0; 16];
    let mut len = token.len() as u32;
    // SAFETY: both names are terminated. Only a fixed-length REG_BINARY is accepted.
    let code = unsafe {
        RegGetValueW(
            profile.0,
            SUBKEY,
            value.as_ptr(),
            RRF_RT_REG_BINARY,
            null_mut(),
            token.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
        return Ok(None);
    }
    check(code)?;
    if len as usize != token.len() {
        return Err(invalid("Unexpected record of an old data folder."));
    }
    Ok(Some(token))
}

/// Old folders that this account owns and keeps private: any alternate
/// recorded in its profile, then the one named with its SID. Another
/// account's folder, a link or a damaged record is never followed.
pub(super) struct Legacy {
    pub folders: Vec<PathBuf>,
    /// Whether an old folder may exist that could not be checked.
    pub unresolved: bool,
}

pub(super) fn legacy(container: &Path, sid: &str) -> Legacy {
    // No Data folder means there is nothing to move.
    match fs::symlink_metadata(container) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return Legacy {
                folders: Vec::new(),
                unresolved: false,
            };
        }
        Err(_) => {
            return Legacy {
                folders: Vec::new(),
                unresolved: true,
            };
        }
        Ok(_) => {}
    }
    find(container, sid, || {
        let id = identity(container)?;
        read(sid, &utf16(&id))
    })
}

fn find(container: &Path, sid: &str, record: impl FnOnce() -> io::Result<Option<Token>>) -> Legacy {
    let mut folders = Vec::new();
    // 0.14.8 recorded an alternate only when it used that folder, so it
    // holds the newest files. Without the loaded profile the record can't be
    // read, so a later launch must look again before anything takes its place.
    let unresolved = match record() {
        Ok(Some(token)) => {
            let alternate = container.join(format!("{sid}-{:032x}", u128::from_be_bytes(token)));
            if privacy::private_child(&alternate, false).is_ok() {
                folders.push(alternate);
            }
            false
        }
        Ok(None) => false,
        Err(_) => true,
    };
    let usual = container.join(sid);
    if privacy::private_child(&usual, false).is_ok() {
        folders.push(usual);
    }
    Legacy {
        folders,
        unresolved,
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::tests::Fixture;
    use super::*;

    #[test]
    fn only_private_folders_of_this_account_count() {
        let root = Fixture::new();
        let sid = account_key().unwrap();
        let token = [7u8; 16];
        let usual = root.0.join(&sid);
        let alternate = root
            .0
            .join(format!("{sid}-{:032x}", u128::from_be_bytes(token)));
        assert!(find(&root.0, &sid, || Ok(Some(token))).folders.is_empty());
        // A folder with inherited permissions is never treated as private.
        fs::create_dir(&usual).unwrap();
        fs::create_dir(&alternate).unwrap();
        assert!(find(&root.0, &sid, || Ok(Some(token))).folders.is_empty());
        fs::remove_dir(&usual).unwrap();
        fs::remove_dir(&alternate).unwrap();
        privacy::private_child(&usual, true).unwrap();
        privacy::private_child(&alternate, true).unwrap();
        let found = find(&root.0, &sid, || Ok(None));
        assert_eq!(
            (found.folders, found.unresolved),
            (vec![usual.clone()], false)
        );
        // The recorded alternate was the folder in use, so it moves first.
        let found = find(&root.0, &sid, || Ok(Some(token)));
        assert_eq!(found.folders, [alternate, usual.clone()]);
        assert!(!found.unresolved);
        // An unreadable record still finds the usual folder, but can't rule
        // out an alternate.
        let unloaded = || Err(io::Error::from(io::ErrorKind::NotFound));
        let found = find(&root.0, &sid, unloaded);
        assert_eq!((found.folders, found.unresolved), (vec![usual], true));
    }

    #[test]
    fn a_missing_data_folder_has_no_old_folders() {
        let root = Fixture::new();
        let sid = account_key().unwrap();
        let found = legacy(&root.0.join("Data"), &sid);
        assert!(found.folders.is_empty() && !found.unresolved);
    }
}
