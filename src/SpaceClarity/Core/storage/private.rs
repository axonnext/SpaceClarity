//! Request owner-only access at creation when the filesystem supports it.
//! Apply the requested permissions only to newly created data files and directories.
use std::{
    fs::File,
    io,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle},
    path::Path,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_INVALID_ACL, ERROR_INVALID_SECURITY_DESCR, GENERIC_READ, GENERIC_WRITE,
        INVALID_HANDLE_VALUE, LocalFree,
    },
    Security::{
        Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1},
        SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        CREATE_NEW, CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_NORMAL,
        FILE_FLAG_DELETE_ON_CLOSE, GetVolumeInformationByHandleW,
    },
    System::SystemServices::FILE_PERSISTENT_ACLS,
};

pub(super) const POLICY: windows_sys::core::PCWSTR = windows_sys::w!("D:P(A;;FA;;;OW)(A;;FA;;;SY)");

fn with_policy<T>(
    directory: bool,
    create: impl FnOnce(&SECURITY_ATTRIBUTES) -> io::Result<T>,
) -> io::Result<T> {
    // OW grants full control to the object's owner. SY grants it to LocalSystem.
    // P blocks inherited read permissions from a shared parent directory.
    // An elevated process can have the Administrators group as its default
    // owner. Explicitly assign ownership to the account named by its token.
    let account = super::privacy::account_key()?;
    let dacl = if directory {
        "D:P(A;OICI;FA;;;OW)(A;OICI;FA;;;SY)"
    } else {
        "D:P(A;;FA;;;OW)(A;;FA;;;SY)"
    };
    let sddl: Vec<u16> = format!("O:{account}{dacl}")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut descriptor = null_mut();
    // SAFETY: sddl is NUL-terminated and stays live. Windows allocates the descriptor.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let result = create(&attributes);
    // SAFETY: ConvertStringSecurityDescriptorToSecurityDescriptorW requires LocalFree.
    unsafe {
        LocalFree(descriptor);
    }
    result
}

pub(super) fn create(path: &Path) -> io::Result<File> {
    create_new(path, FILE_ATTRIBUTE_NORMAL)
}

// Probe the same create and delete rights needed for atomic publication. The
// handle owns deletion, so a racing replacement cannot redirect cleanup.
pub(super) fn probe(dir: &Path) -> io::Result<()> {
    use super::{Ordering, SERIAL};
    loop {
        let n = SERIAL.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".spaceclarity-{}-{n}.tmp", std::process::id()));
        match create_new(&path, FILE_FLAG_DELETE_ON_CLOSE) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => return result.map(drop),
        }
    }
}

fn create_new(path: &Path, flags: u32) -> io::Result<File> {
    let name = super::wide(path)?;
    let open = |attributes: *const SECURITY_ATTRIBUTES| {
        // SAFETY: the name and optional descriptor remain valid through the call.
        // Both attempts require a fresh object and keep the handle exclusive.
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                if flags & FILE_FLAG_DELETE_ON_CLOSE != 0 {
                    GENERIC_READ | GENERIC_WRITE
                } else {
                    GENERIC_WRITE
                },
                0,
                attributes,
                CREATE_NEW,
                flags,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            // SAFETY: this is the sole owner of the successfully created handle.
            Ok(unsafe { File::from_raw_handle(handle) })
        }
    };
    // FAT/exFAT and some providers reject explicit security descriptors.
    // Let the filesystem apply its normal permissions in that case. Never
    // retry a collision by opening or truncating an existing file.
    match with_policy(false, |attributes| open(attributes)) {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::Unsupported
                    | io::ErrorKind::InvalidInput
                    | io::ErrorKind::PermissionDenied
            ) || matches!(
                e.raw_os_error().map(|code| code as u32),
                Some(ERROR_INVALID_SECURITY_DESCR | ERROR_INVALID_ACL)
            ) =>
        {
            open(std::ptr::null())
        }
        result => result,
    }
}

pub(super) fn create_directory(path: &Path) -> io::Result<()> {
    let name = super::wide(path)?;
    with_policy(true, |attributes| {
        // SAFETY: the name and descriptor live until the synchronous call returns.
        // Never apply this policy to a folder which already exists.
        if unsafe { CreateDirectoryW(name.as_ptr(), attributes) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })
}

pub(super) fn supports_acl(file: &File) -> io::Result<bool> {
    let mut flags = 0;
    // SAFETY: the borrowed handle remains live, flags is writable and unused outputs are null.
    if unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(flags & FILE_PERSISTENT_ACLS != 0)
}

#[cfg(test)]
pub(super) fn check_acl(path: &Path) {
    use windows_sys::Win32::Security::{
        DACL_SECURITY_INFORMATION, GetKernelObjectSecurity, GetSecurityDescriptorControl,
        GetSecurityDescriptorDacl, SE_DACL_PROTECTED,
    };
    let file = File::open(path).unwrap();
    if !supports_acl(&file).unwrap() {
        return;
    }
    let mut buffer = [0usize; 512];
    let sd = buffer.as_mut_ptr().cast();
    let (mut needed, mut revision, mut control) = (0, 0, 0);
    let (mut present, mut acl, mut defaulted) = (0, null_mut(), 0);
    // SAFETY: all outputs are valid for the synchronous calls. The aligned
    // buffer owns the returned descriptor and its ACL until the final assertion.
    unsafe {
        assert_ne!(
            GetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                sd,
                size_of_val(&buffer) as u32,
                &mut needed
            ),
            0
        );
        assert_ne!(
            GetSecurityDescriptorControl(sd, &mut control, &mut revision),
            0
        );
        assert_ne!(control & SE_DACL_PROTECTED, 0);
        assert_ne!(
            GetSecurityDescriptorDacl(sd, &mut present, &mut acl, &mut defaulted),
            0
        );
        assert!(present != 0 && !acl.is_null());
        assert_eq!((*acl).AceCount, 2);
    }
}
