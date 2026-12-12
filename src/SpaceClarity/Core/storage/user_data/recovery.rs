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
        return Err(invalid(privacy::ACCOUNT_FOLDER_RECOVERY));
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
        return Err(invalid(privacy::ACCOUNT_FOLDER_RECOVERY));
    }
    Ok(Some(token))
}

/// Old folders that this account owns and keeps private: the one named with
/// its SID and any alternate recorded in its profile. Another account's
/// folder, a link or a damaged record is never followed.
pub(super) fn legacy(container: &Path, sid: &str) -> Vec<PathBuf> {
    find(container, sid, || {
        let id = identity(container)?;
        read(sid, &utf16(&id))
    })
}

fn find(
    container: &Path,
    sid: &str,
    record: impl FnOnce() -> io::Result<Option<Token>>,
) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let usual = container.join(sid);
    if privacy::private_child(&usual, false).is_ok() {
        found.push(usual);
    }
    // Without the loaded profile, a later launch moves the alternate folder.
    if let Ok(Some(token)) = record() {
        let alternate = container.join(format!("{sid}-{:032x}", u128::from_be_bytes(token)));
        if privacy::private_child(&alternate, false).is_ok() {
            found.push(alternate);
        }
    }
    found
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
        assert!(find(&root.0, &sid, || Ok(Some(token))).is_empty());
        // A folder with inherited permissions is never treated as private.
        fs::create_dir(&usual).unwrap();
        fs::create_dir(&alternate).unwrap();
        assert!(find(&root.0, &sid, || Ok(Some(token))).is_empty());
        fs::remove_dir(&usual).unwrap();
        fs::remove_dir(&alternate).unwrap();
        privacy::private_child(&usual, true).unwrap();
        privacy::private_child(&alternate, true).unwrap();
        assert_eq!(find(&root.0, &sid, || Ok(None)), [usual.clone()]);
        assert_eq!(
            find(&root.0, &sid, || Ok(Some(token))),
            [usual.clone(), alternate]
        );
        // An unreadable record still finds the usual folder.
        let unloaded = || Err(io::Error::from(io::ErrorKind::NotFound));
        assert_eq!(find(&root.0, &sid, unloaded), [usual]);
    }

    #[test]
    fn a_missing_data_folder_has_no_old_folders() {
        let root = Fixture::new();
        let sid = account_key().unwrap();
        assert!(legacy(&root.0.join("Data"), &sid).is_empty());
    }
}
