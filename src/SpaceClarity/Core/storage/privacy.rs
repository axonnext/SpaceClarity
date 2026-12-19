//! Inspect the directory's own DACL, independently of volume capability.
//! Only change permissions on a checked, user-owned, single-link document.
use super::*;
use std::{
    ffi::OsString,
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_INSUFFICIENT_BUFFER, ERROR_NO_TOKEN, GENERIC_ALL, GENERIC_READ, GENERIC_WRITE,
        LocalFree,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            GetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT, SetSecurityInfo,
        },
        *,
    },
    Storage::FileSystem::*,
    System::{
        SystemServices::{ACCESS_ALLOWED_ACE_TYPE, ACCESS_DENIED_ACE_TYPE},
        Threading::{GetCurrentProcess, GetCurrentThread, OpenProcessToken, OpenThreadToken},
    },
    UI::Shell::GetUserProfileDirectoryW,
};

struct Descriptor(PSECURITY_DESCRIPTOR);
impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: Every descriptor constructor in this file transfers a LocalAlloc allocation.
        unsafe {
            LocalFree(self.0);
        }
    }
}

// Elevated windows enter the verified desktop user's scope before accessing
// user data files. Use that effective identity.
fn effective_token() -> io::Result<OwnedHandle> {
    let mut token = null_mut();
    // SAFETY: request a real query-only handle. The caller owns it afterwards.
    unsafe {
        if OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &mut token) == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_NO_TOKEN as i32) {
                return Err(error);
            }
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(OwnedHandle::from_raw_handle(token))
    }
}

/// The effective account's local application data folder. Windows records
/// each profile folder for the machine, so a launch without the loaded
/// registry hive, such as runas /noprofile, finds the same folder.
pub(super) fn local_app_data() -> io::Result<PathBuf> {
    let token = effective_token()?;
    let mut buffer = vec![0u16; 260];
    loop {
        let mut len = buffer.len() as u32;
        // SAFETY: the buffer holds len UTF-16 units and the token stays open.
        if unsafe { GetUserProfileDirectoryW(token.as_raw_handle(), buffer.as_mut_ptr(), &mut len) }
            != 0
        {
            break;
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER as i32)
            || len as usize <= buffer.len()
            || len > 32_768
        {
            return Err(error);
        }
        buffer.resize(len as usize, 0);
    }
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .ok_or_else(|| invalid("Windows did not provide a usable local folder."))?;
    let profile = PathBuf::from(OsString::from_wide(&buffer[..end]));
    if !profile.is_absolute() {
        return Err(invalid("Windows did not provide a usable local folder."));
    }
    final_directory(&profile.join("AppData").join("Local"))
}

// A profile can sit behind a junction, for example a Users folder moved to
// another drive. Use the folder's real location, so the parent checks never
// meet a link. Reject anything but a local drive path.
fn final_directory(path: &Path) -> io::Result<PathBuf> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let mut buffer = vec![0u16; 512];
    let len = loop {
        // SAFETY: the buffer is writable for exactly the passed number of
        // UTF-16 units and the File remains open throughout the call.
        let len = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        } as usize;
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        if len < buffer.len() {
            break len;
        }
        if len > 32_768 {
            return Err(invalid("Windows did not provide a usable local folder."));
        }
        buffer.resize(len + 1, 0);
    };
    let text = String::from_utf16(&buffer[..len]).map_err(invalid)?;
    let local = text
        .strip_prefix(r"\\?\")
        .filter(|rest| {
            let bytes = rest.as_bytes();
            bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\"
        })
        .ok_or_else(|| invalid("Windows did not provide a usable local folder."))?;
    let metadata = file.metadata()?;
    if !metadata.is_dir() {
        return Err(invalid("Windows did not provide a usable local folder."));
    }
    Ok(PathBuf::from(local))
}

struct User(Vec<usize>);
impl User {
    fn current() -> io::Result<Self> {
        let token = effective_token()?;
        // SAFETY: query the owned token's user and keep the SID in an aligned buffer.
        unsafe {
            let mut needed = 0;
            GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut needed);
            if !(size_of::<TOKEN_USER>()..=65536).contains(&(needed as usize)) {
                return Err(io::Error::last_os_error());
            }
            let mut bytes = vec![0usize; (needed as usize).div_ceil(size_of::<usize>())];
            if GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                bytes.as_mut_ptr().cast(),
                needed,
                &mut needed,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(bytes))
        }
    }
    fn sid(&self) -> PSID {
        // SAFETY: aligned buffer populated by GetTokenInformation, kept alive by self.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

/// Use the effective token (including a verified impersonated account).
/// Windows formats a SID using only ASCII digits, dashes and the S prefix.
pub(super) fn account_key() -> io::Result<String> {
    let user = User::current()?;
    let mut raw = null_mut();
    // SAFETY: the token owns a valid SID and the API returns a NUL-terminated
    // string that must be released with LocalFree.
    unsafe {
        if ConvertSidToStringSidW(user.sid(), &mut raw) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut len = 0;
        while *raw.add(len) != 0 {
            len += 1;
        }
        let name = String::from_utf16(std::slice::from_raw_parts(raw, len));
        LocalFree(raw.cast());
        name.map_err(invalid)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scope {
    DataRoot,
    PrivateChild,
    Document,
}

fn private_acl(file: &File, user: &User, scope: Scope) -> io::Result<bool> {
    let (mut owner, mut acl, mut raw) = (null_mut(), null_mut(), null_mut());
    // SAFETY: descriptor owns all returned pointers through the final ACE check.
    unsafe {
        let code = GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut raw,
        );
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        let sd = Descriptor(raw);
        if owner.is_null() || EqualSid(owner, user.sid()) == 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "The current user does not own this folder or file.",
            ));
        }
        if acl.is_null() || IsValidAcl(acl) == 0 {
            return Ok(false);
        }
        let (mut control, mut revision) = (0, 0);
        if GetSecurityDescriptorControl(sd.0, &mut control, &mut revision) == 0 {
            return Err(io::Error::last_os_error());
        }
        if scope != Scope::DataRoot && control & SE_DACL_PROTECTED == 0 {
            return Ok(false);
        }
        for i in 0..(*acl).AceCount {
            let mut ptr = null_mut();
            if GetAce(acl, i.into(), &mut ptr) == 0 {
                return Err(io::Error::last_os_error());
            }
            let header = &*ptr.cast::<ACE_HEADER>();
            if (scope != Scope::PrivateChild && u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0)
                || u32::from(header.AceType) == ACCESS_DENIED_ACE_TYPE
            {
                continue;
            }
            // Unknown grant types are inconclusive, never assume they are private.
            if u32::from(header.AceType) != ACCESS_ALLOWED_ACE_TYPE
                || usize::from(header.AceSize) < size_of::<ACCESS_ALLOWED_ACE>()
            {
                return Ok(false);
            }
            let ace = &*ptr.cast::<ACCESS_ALLOWED_ACE>();
            let sid = std::ptr::addr_of!(ace.SidStart).cast_mut().cast();
            if EqualSid(sid, user.sid()) != 0
                || IsWellKnownSid(sid, WinLocalSystemSid) != 0
                || IsWellKnownSid(sid, WinCreatorOwnerRightsSid) != 0
                || (scope == Scope::DataRoot
                    && IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0)
            {
                continue;
            }
            // A private child in a shared root rejects even list-only and
            // inherit-only grants to other accounts, including administrators.
            if scope == Scope::PrivateChild {
                return Ok(false);
            }
            let writes = GENERIC_ALL
                | GENERIC_WRITE
                | FILE_ADD_FILE
                | FILE_ADD_SUBDIRECTORY
                | FILE_DELETE_CHILD
                | DELETE
                | WRITE_DAC
                | WRITE_OWNER
                | FILE_WRITE_ATTRIBUTES
                | FILE_WRITE_EA;
            if ace.Mask
                & (if scope == Scope::DataRoot {
                    writes
                } else {
                    writes | GENERIC_READ | FILE_READ_DATA
                })
                != 0
            {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

#[cfg(test)]
pub(super) fn directory(dir: &Path) -> io::Result<bool> {
    let handle = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES | FILE_TRAVERSE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(dir)?;
    crate::Core::spacemap::verify_read_path(&handle, dir)?;
    if !private::supports_acl(&handle)? {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "This drive does not support Windows file permissions.",
        ));
    }
    private_acl(&handle, &User::current()?, Scope::DataRoot)
}

pub(super) fn private_owner_acl(file: &File) -> io::Result<bool> {
    private_acl(file, &User::current()?, Scope::DataRoot)
}

/// Names the folder itself, which need not be in %LOCALAPPDATA% when the
/// Local AppData folder was moved.
pub(crate) const ACCOUNT_FOLDER_RECOVERY: &str = "Rename the folder {}, reopen SpaceClarity and copy your files into the new folder. The old folder’s ownership and permissions were left unchanged.";

fn folder_recovery(path: &Path) -> String {
    ACCOUNT_FOLDER_RECOVERY.replacen("{}", &path.display().to_string(), 1)
}

/// The caller pins the parent chain and verifies the child again after
/// pinning it. Never infer privacy from a successful create or a familiar name.
pub(super) fn private_child(path: &Path, create: bool) -> io::Result<()> {
    // A conflicting folder may deny the initial open, before we can inspect
    // its owner. Give the same recovery advice without claiming to know why.
    check_private_child(path, create).map_err(|e| {
        if e.kind() == io::ErrorKind::PermissionDenied {
            io::Error::new(e.kind(), folder_recovery(path))
        } else {
            e
        }
    })
}

fn check_private_child(path: &Path, create: bool) -> io::Result<()> {
    if create
        && let Err(error) = private::create_directory(path)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(error);
    }
    let handle = OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES | FILE_TRAVERSE)
        .custom_flags(
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL,
        )
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: handle stays open through the path, volume and DACL checks.
    if unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let attrs = info.dwFileAttributes;
    if attrs & FILE_ATTRIBUTE_DIRECTORY == 0
        || attrs
            & (FILE_ATTRIBUTE_REPARSE_POINT
                | FILE_ATTRIBUTE_DEVICE
                | FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)
            != 0
    {
        return Err(invalid("Expected a local, ordinary data folder."));
    }
    crate::Core::spacemap::verify_read_path(&handle, path)?;
    if !private::supports_acl(&handle)? {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "This drive does not support Windows file permissions.",
        ));
    }
    if !private_acl(&handle, &User::current()?, Scope::PrivateChild)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "The data folder is not private to your account. Its permissions were left unchanged.",
        ));
    }
    Ok(())
}

fn protect(file: &File) -> io::Result<()> {
    let mut raw = null_mut();
    // SAFETY: the fixed descriptor remains live during the synchronous handle update.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            private::POLICY,
            SDDL_REVISION_1,
            &mut raw,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let sd = Descriptor(raw);
        let (mut present, mut acl, mut defaulted) = (0, null_mut(), 0);
        if GetSecurityDescriptorDacl(sd.0, &mut present, &mut acl, &mut defaulted) == 0
            || present == 0
            || acl.is_null()
        {
            return Err(invalid("Missing privacy policy"));
        }
        let code = SetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            acl,
            null_mut(),
        );
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
    }
    Ok(())
}

fn repair(path: &Path, user: &User, guards: &[DirGuard]) -> io::Result<bool> {
    let file = OpenOptions::new()
        .access_mode(GENERIC_READ | WRITE_DAC)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
        .open(path)?;
    if !regular_document(&file.metadata()?) {
        return Err(invalid("Expected an ordinary file"));
    }
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file remains open without write/delete sharing until verification completes.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.nNumberOfLinks != 1
        || info.dwFileAttributes & (FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_REPARSE_POINT) != 0
    {
        return Err(invalid("Linked or offline file"));
    }
    crate::Core::spacemap::verify_read_path(&file, path)?;
    if private_acl(&file, user, Scope::Document)? {
        return Ok(false);
    }
    let name = path
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| invalid("Invalid file name"))?;
    let limit = match name {
        "settings.axn2" => SETTINGS_LIMIT,
        "history.axn2" => crate::Core::history::LIMIT,
        "installations.axn2" => crate::Core::activity::DOC_LIMIT,
        _ => REPORT_LIMIT,
    };
    if file.metadata()?.len() > limit as u64 {
        return Err(invalid("Oversized document"));
    }
    let mut text = String::new();
    (&file).take(limit as u64 + 1).read_to_string(&mut text)?;
    match name {
        "settings.axn2" => decode_doc::<Settings>(&text, SETTINGS_TYPE, limit)?.validate()?,
        "history.axn2" => crate::Core::history::validate_document(&text)?,
        "installations.axn2" => crate::Core::activity::validate_document(&text)?,
        _ => version(decode_report(&text)?.schema)?,
    }
    revalidate_read_directories(guards)?;
    crate::Core::spacemap::verify_read_path(&file, path)?;
    protect(&file)?;
    if !private_acl(&file, user, Scope::Document)? {
        return Err(invalid("Could not verify the new permissions"));
    }
    Ok(true)
}

pub(crate) fn protect_existing_state() -> io::Result<PrivacyReport> {
    let dir = app_dir()?;
    let guards = storage_parents(&dir)?;
    // Folder ownership is unrelated to whether an individual document is
    // ours to protect. repair() verifies each document's owner and link count.
    let volume = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&dir)?;
    crate::Core::spacemap::verify_read_path(&volume, &dir)?;
    if !private::supports_acl(&volume)? {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "This drive does not support Windows file permissions.",
        ));
    }
    let user = User::current()?;
    let mut report = PrivacyReport::default();
    for entry in fs::read_dir(&dir)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                report.record(OsStr::new("Directory entry"), Err(error));
                continue;
            }
        };
        let path = entry.path();
        if !super::privacy_candidate(&path) {
            continue;
        }
        report.record(&entry.file_name(), repair(&path, &user, &guards));
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn account_data_lives_in_the_effective_profile() {
        let local = local_app_data().unwrap();
        assert!(local.is_absolute() && local.is_dir());
        let tail = local
            .components()
            .rev()
            .take(2)
            .map(|part| part.as_os_str().to_string_lossy().to_ascii_lowercase())
            .collect::<Vec<_>>();
        assert_eq!(tail, ["local", "appdata"]);
        // The resolved folder has no link left in its path.
        storage_parents(&local).unwrap();
    }

    #[test]
    fn private_child_requires_an_ordinary_owner_only_folder_and_never_repairs_collisions() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            return;
        }
        let path = std::env::temp_dir().join(format!(
            "spaceclarity-child-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let parent = Folder(path);
        let guards = storage_parents(&parent.0).unwrap();
        let child = parent.0.join("Data");
        assert_eq!(
            private_child(&child, false).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        let probe = parent.0.join("probe");
        fs::write(&probe, b"untouched").unwrap();
        if !private::supports_acl(&File::open(&probe).unwrap()).unwrap() {
            return;
        }
        assert!(private_child(&probe, true).is_err());
        assert_eq!(fs::read(&probe).unwrap(), b"untouched");

        // Both callers must verify the resulting descriptor, including the
        // one that gets ERROR_ALREADY_EXISTS.
        std::thread::scope(|scope| {
            let other = scope.spawn(|| private_child(&child, true));
            private_child(&child, true).unwrap();
            other.join().unwrap().unwrap();
        });
        let pinned = DirGuard::open_read(&child).unwrap();
        private_child(&child, false).unwrap();
        assert!(directory(&child).unwrap());
        write_settings_in(&child, &Settings::default()).unwrap();
        assert_eq!(settings_from(&child).unwrap(), Settings::default());
        private::check_acl(&child.join("settings.axn2"));
        pinned.revalidate().unwrap();

        // A protected DACL with a third party's list grant is acceptable on
        // the app root but not on a child designated for private storage.
        let visible = parent.0.join("Visible");
        let name = wide(&visible).unwrap();
        let mut raw = null_mut();
        // SAFETY: the descriptor and path remain live through CreateDirectoryW.
        unsafe {
            assert_ne!(
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    windows_sys::w!("D:P(A;;FA;;;OW)(A;;FA;;;SY)(A;;FR;;;WD)"),
                    SDDL_REVISION_1,
                    &mut raw,
                    null_mut(),
                ),
                0
            );
            let sd = Descriptor(raw);
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: 0,
            };
            assert_ne!(CreateDirectoryW(name.as_ptr(), &attributes), 0);
        }
        assert!(directory(&visible).unwrap());
        let conflict = private_child(&visible, true).unwrap_err();
        assert_eq!(conflict.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(conflict.to_string(), folder_recovery(&visible));
        assert!(conflict.to_string().contains(&*visible.to_string_lossy()));
        assert_eq!(
            private_child(&visible, false).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        if std::os::windows::fs::symlink_dir(&child, parent.0.join("Alias")).is_ok() {
            assert!(private_child(&parent.0.join("Alias"), true).is_err());
        }
        revalidate_read_directories(&guards).unwrap();
    }

    #[test]
    fn permissions_preserve_content_and_reject_linked_or_foreign_files() {
        if crate::Core::platform::inconclusive_without_standard_session() {
            // Exercise the fixture under the account that owns the test files.
            return;
        }
        let path = std::env::temp_dir().join(format!(
            "spaceclarity-privacy-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let folder = Folder(path);
        let guards = storage_parents(&folder.0).unwrap();
        let user = User::current().unwrap();
        let path = folder.0.join("settings.axn2");
        let content = encode(&Settings::default(), SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        fs::write(&path, &content).unwrap();
        if !private::supports_acl(&File::open(&path).unwrap()).unwrap() {
            assert_eq!(
                directory(&folder.0).unwrap_err().kind(),
                io::ErrorKind::Unsupported
            );
            return;
        }
        let second = folder.0.join("unrelated");
        fs::hard_link(&path, &second).unwrap();
        assert!(repair(&path, &user, &guards).is_err());
        fs::remove_file(second).unwrap();
        repair(&path, &user, &guards).unwrap();
        private::check_acl(&path);
        assert!(!repair(&path, &user, &guards).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), content);
        let foreign = folder.0.join("history.axn2");
        fs::write(&foreign, &content).unwrap();
        assert!(repair(&foreign, &user, &guards).is_err());
        assert_eq!(fs::read_to_string(foreign).unwrap(), content);
    }
}
