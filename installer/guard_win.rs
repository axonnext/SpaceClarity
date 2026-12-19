// SPDX-License-Identifier: GPL-3.0-only
//! Narrow Win32 boundary for the stand-alone, 64-bit Setup guard.
use super::{Check, Reason, Role, guard_policy};
use std::ffi::{OsStr, OsString, c_void};
use std::fs::File;
use std::io;
use std::os::windows::{
    ffi::{OsStrExt, OsStringExt},
    io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle},
};
use std::path::Path;
use std::ptr::null_mut;

type Ptr = *mut c_void;

#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: Ptr,
    inherit: i32,
}
#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    exe: [u16; 260],
}
#[repr(C)]
#[derive(Default)]
struct StandardInfo {
    allocation_size: i64,
    end_of_file: i64,
    links: u32,
    pending: u8,
    directory: u8,
}

// x64 layouts of SECURITY_ATTRIBUTES, PROCESSENTRY32W, FILE_STANDARD_INFO.
const _: () = {
    assert!(size_of::<SecurityAttributes>() == 24);
    assert!(size_of::<ProcessEntry>() == 568);
    assert!(std::mem::offset_of!(ProcessEntry, exe) == 44);
    assert!(size_of::<StandardInfo>() == 24);
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateDirectoryW(path: *const u16, attributes: *const SecurityAttributes) -> i32;
    fn LocalFree(memory: Ptr) -> Ptr;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumeInformationW(
        root: *const u16,
        volume: *mut u16,
        volume_len: u32,
        serial: *mut u32,
        component: *mut u32,
        flags: *mut u32,
        filesystem: *mut u16,
        length: u32,
    ) -> i32;
    fn GetSystemDirectoryW(dir: *mut u16, size: u32) -> u32;
    fn CompareStringOrdinal(
        left: *const u16,
        len1: i32,
        right: *const u16,
        len2: i32,
        ignore_case: i32,
    ) -> i32;
    fn GetFinalPathNameByHandleW(handle: RawHandle, path: *mut u16, size: u32, flags: u32) -> u32;
    fn GetFileInformationByHandleEx(handle: RawHandle, class: i32, info: Ptr, size: u32) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> RawHandle;
    fn Process32FirstW(snapshot: RawHandle, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: RawHandle, entry: *mut ProcessEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
    fn GetExitCodeProcess(process: RawHandle, code: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(
        process: RawHandle,
        flags: u32,
        path: *mut u16,
        length: *mut u32,
    ) -> i32;
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn GetSecurityInfo(
        handle: RawHandle,
        kind: i32,
        requested: u32,
        owner: *mut Ptr,
        group: *mut Ptr,
        dacl: *mut Ptr,
        sacl: *mut Ptr,
        sd: *mut Ptr,
    ) -> u32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        out: *mut Ptr,
        size: *mut u32,
    ) -> i32;
    fn GetSecurityDescriptorControl(sd: Ptr, control: *mut u16, revision: *mut u32) -> i32;
    fn IsValidSid(sid: Ptr) -> i32;
    fn GetLengthSid(sid: Ptr) -> u32;
    fn IsValidAcl(acl: Ptr) -> i32;
    fn GetAclInformation(acl: Ptr, info: Ptr, length: u32, class: i32) -> i32;
    fn SetKernelObjectSecurity(handle: RawHandle, requested: u32, sd: Ptr) -> i32;
}
#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetFolderPathW(parent: Ptr, id: i32, token: Ptr, flags: u32, out: *mut u16) -> i32;
}

fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}
fn terminated(value: &[u16]) -> OsString {
    OsString::from_wide(value.split(|c| *c == 0).next().unwrap_or_default())
}
fn same(a: &OsStr, b: &OsStr) -> bool {
    // SAFETY: compare two live, terminated strings with ordinal case folding.
    unsafe { CompareStringOrdinal(wide(a).as_ptr(), -1, wide(b).as_ptr(), -1, 1) == 2 }
}

pub fn check_drive(path: &Path, root: &Path) -> Check<bool> {
    let drive = wide(root);
    let mut fs = [0u16; 64];
    let mut system = [0u16; 260];
    // SAFETY: buffers are sized in WCHARs and unused outputs are optional.
    unsafe {
        if GetDriveTypeW(drive.as_ptr()) != 3 {
            return Err(Reason::FixedDrive.into());
        }
        if GetVolumeInformationW(
            drive.as_ptr(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            fs.as_mut_ptr(),
            fs.len() as u32,
        ) == 0
            || !["NTFS", "ReFS"]
                .iter()
                .any(|f| terminated(&fs).eq_ignore_ascii_case(f))
        {
            return Err(Reason::FileSystem.into());
        }
        let size = GetSystemDirectoryW(system.as_mut_ptr(), system.len() as u32);
        if size < 3 || size as usize >= system.len() {
            return Err(Reason::FixedDrive.into());
        }
        // Query both Desktop locations without creating any shell folders.
        for id in [0x10, 0x19] {
            let mut desktop = [0u16; 260];
            if SHGetFolderPathW(null_mut(), id | 0x4000, null_mut(), 0, desktop.as_mut_ptr()) == 0 {
                let previous = Path::new(&terminated(&desktop)).join("spaceclarity");
                if path
                    .ancestors()
                    .any(|p| same(p.as_os_str(), previous.as_os_str()))
                {
                    return Err(Reason::Desktop.into());
                }
            }
        }
    }
    Ok(same(root.as_os_str(), &OsString::from_wide(&system[..3])))
}

pub fn check_path(file: &File, path: &Path) -> Check {
    let mut result = vec![0u16; 32768];
    // SAFETY: the handle remains open and the buffer has room for the reported length.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            result.as_mut_ptr(),
            result.len() as u32,
            0,
        )
    } as usize;
    let prefix = [92, 92, 63, 92]; // extended DOS path prefix
    if len <= 4
        || len >= result.len()
        || !result.starts_with(&prefix)
        || !same(path.as_os_str(), &OsString::from_wide(&result[4..len]))
    {
        return Err(Reason::PlainPath.at(path));
    }
    Ok(())
}

pub fn single_link(file: &File) -> bool {
    let mut info = StandardInfo::default();
    // SAFETY: FileStandardInfo (1) writes a FILE_STANDARD_INFO to our buffer.
    unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            1,
            (&raw mut info).cast(),
            size_of::<StandardInfo>() as u32,
        ) != 0
            && info.links == 1
            && info.pending == 0
            && info.directory == 0
    }
}

struct Descriptor(Ptr);
impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: both constructors transfer ownership of a LocalAlloc descriptor.
        unsafe {
            LocalFree(self.0);
        }
    }
}

pub fn create(path: &Path, policy: &str) -> Check {
    let mut raw = null_mut();
    // SAFETY: use a fixed SDDL policy and keep the descriptor alive through creation.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(policy).as_ptr(),
            1,
            &mut raw,
            null_mut(),
        ) == 0
        {
            return Err(Reason::Create.at(path));
        }
        let sd = Descriptor(raw);
        let attributes = SecurityAttributes {
            length: size_of::<SecurityAttributes>() as u32,
            descriptor: sd.0,
            inherit: 0,
        };
        if CreateDirectoryW(wide(path).as_ptr(), &attributes) == 0 {
            return Err(Reason::Create.at(path));
        }
    }
    Ok(())
}

/// Apply a fixed SDDL policy to an object held open with the access the
/// requested parts need. SetKernelObjectSecurity changes this object only,
/// so Windows never walks into anything below it.
fn apply(file: &File, policy: &str, parts: u32) -> bool {
    let mut raw = null_mut();
    // SAFETY: use a fixed SDDL policy and keep the descriptor alive through the call.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide(policy).as_ptr(),
            1,
            &mut raw,
            null_mut(),
        ) == 0
        {
            return false;
        }
        let sd = Descriptor(raw);
        SetKernelObjectSecurity(file.as_raw_handle(), parts, sd.0) != 0
    }
}

/// The DACL an object had before Setup changed it, with its protection.
struct Saved {
    sd: Descriptor,
    parts: u32,
}

fn saved_dacl(file: &File) -> Option<Saved> {
    let mut raw = null_mut();
    // SAFETY: GetSecurityInfo returns a self-relative descriptor that this
    // function owns and frees through Descriptor.
    unsafe {
        if GetSecurityInfo(
            file.as_raw_handle(),
            1,
            4, // DACL_SECURITY_INFORMATION
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut raw,
        ) != 0
            || raw.is_null()
        {
            return None;
        }
        let sd = Descriptor(raw);
        let (mut control, mut revision) = (0u16, 0u32);
        if GetSecurityDescriptorControl(sd.0, &mut control, &mut revision) == 0 {
            return None;
        }
        // SE_DACL_PROTECTED selects PROTECTED_ rather than
        // UNPROTECTED_DACL_SECURITY_INFORMATION.
        let protection = if control & 0x1000 != 0 {
            0x8000_0000
        } else {
            0x2000_0000
        };
        Some(Saved {
            sd,
            parts: 4 | protection,
        })
    }
}

/// Replace the DACL of a checked Data folder held open with WRITE_DAC. If the
/// new permissions can't be confirmed, the folder gets its previous DACL back.
pub fn lock(file: &File, path: &Path, policy: &str) -> Check {
    let saved = saved_dacl(file).ok_or_else(|| Reason::DataAcl.at(path))?;
    // DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION
    let result = if apply(file, policy, 0x8000_0004) {
        permissions(file, path, Role::LockedData)
    } else {
        Err(Reason::DataAcl.at(path))
    };
    if result.is_err() {
        // SAFETY: the saved descriptor stays alive through the call.
        unsafe { SetKernelObjectSecurity(file.as_raw_handle(), saved.parts, saved.sd.0) };
    }
    result
}

/// Give a file Setup has just written its own owner and protected DACL,
/// held open with WRITE_DAC and WRITE_OWNER, then check the result. The
/// file no longer depends on what its folder passes on, or on which
/// account Windows makes the owner of new files.
pub fn protect(file: &File, path: &Path, policy: &str) -> Check {
    // OWNER, DACL and PROTECTED_DACL_SECURITY_INFORMATION
    if !apply(file, policy, 0x8000_0005) {
        return Err(Reason::Protect.at(path));
    }
    permissions(file, path, Role::Installed)
}

pub fn permissions(file: &File, path: &Path, role: Role) -> Check {
    // Name what failed in terms of the object being checked.
    let (owner_reason, rights_reason, usable_reason) = match role {
        Role::Data | Role::LockedData => (Reason::Owner, Reason::DataAcl, Reason::DataAcl),
        Role::Installed => (Reason::Protect, Reason::Protect, Reason::Protect),
        Role::Kept => (Reason::Item, Reason::Item, Reason::Item),
        _ => (Reason::Owner, Reason::Rights, Reason::Unusable),
    };
    let (mut owner, mut acl, mut raw) = (null_mut(), null_mut(), null_mut());
    // SAFETY: SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION.
    // GetSecurityInfo owns the returned SID and ACL inside the local descriptor.
    // Check both Windows structures before borrowing their variable-length data.
    unsafe {
        if GetSecurityInfo(
            file.as_raw_handle(),
            1,
            5,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut raw,
        ) != 0
        {
            return Err(Reason::Access.at(path));
        }
        let sd = Descriptor(raw);
        if owner.is_null() || IsValidSid(owner) == 0 {
            return Err(owner_reason.at(path));
        }
        let owner_trusted = guard_policy::trusted(std::slice::from_raw_parts(
            owner.cast(),
            GetLengthSid(owner) as usize,
        ));
        let (mut control, mut revision) = (0u16, 0u32);
        if acl.is_null()
            || IsValidAcl(acl) == 0
            || GetSecurityDescriptorControl(sd.0, &mut control, &mut revision) == 0
        {
            return Err(Reason::Access.at(path));
        }
        // AclSizeInformation reports ACE count, bytes in use (including
        // the eight-byte ACL header) and spare space. Exclude the spare area.
        let mut info = [0u32; 3];
        if GetAclInformation(
            acl,
            info.as_mut_ptr().cast(),
            std::mem::size_of_val(&info) as u32,
            2,
        ) == 0
            || !(8..=65535).contains(&info[1])
            || info[0] > u32::from(u16::MAX)
        {
            return Err(Reason::Access.at(path));
        }
        let count = info[0] as u16;
        let entries = &std::slice::from_raw_parts(acl.cast::<u8>(), info[1] as usize)[8..];
        // A kept item may belong to the administrator who added it, as long as
        // OWNER RIGHTS stops that account changing its permissions. Everything
        // else must belong to a trusted account.
        if !owner_trusted && !(role == Role::Kept && guard_policy::owner_limited(entries, count)) {
            return Err(owner_reason.at(path));
        }
        if !guard_policy::permitted(entries, count, role, control & 0x1000 != 0) {
            return Err(rights_reason.at(path));
        }
        if let Some(folder) = role.usable()
            && !guard_policy::usable(entries, count, folder)
        {
            return Err(usable_reason.at(path));
        }
    }
    Ok(())
}

fn check_process(pid: u32, installed: &Path) -> Check {
    // SAFETY: only a query handle is requested. Its owner keeps it alive
    // across the image lookup and session check. No process is modified.
    unsafe {
        let raw = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
        if raw.is_null() {
            if io::Error::last_os_error().raw_os_error() == Some(87) {
                return Ok(());
            } // exited
            return Err(Reason::Process.into());
        }
        let _process = OwnedHandle::from_raw_handle(raw);
        let mut image = vec![0u16; 32768];
        let mut len = image.len() as u32;
        if QueryFullProcessImageNameW(raw, 0, image.as_mut_ptr(), &mut len) == 0 {
            let mut code = 0;
            if GetExitCodeProcess(raw, &mut code) != 0 && code != 259 {
                return Ok(());
            }
            return Err(Reason::Process.into());
        }
        if same(
            &OsString::from_wide(&image[..len as usize]),
            installed.as_os_str(),
        ) {
            let mut session = 0;
            if ProcessIdToSessionId(pid, &mut session) == 0 {
                return Err(Reason::Process.into());
            }
            return Err((Reason::Running, session.to_string()));
        }
    }
    Ok(())
}

pub fn check_running(installed: &Path) -> Check {
    // SAFETY: the owning snapshot stays open while Toolhelp populates the
    // appropriately sized PROCESSENTRY32W on each call.
    unsafe {
        let raw = CreateToolhelp32Snapshot(2, 0); // TH32CS_SNAPPROCESS
        if raw as isize == -1 {
            return Err(Reason::Process.into());
        }
        let _snapshot = OwnedHandle::from_raw_handle(raw);
        let mut entry: ProcessEntry = std::mem::zeroed();
        entry.size = size_of::<ProcessEntry>() as u32;
        if Process32FirstW(raw, &mut entry) == 0 {
            return Err(Reason::Process.into());
        }
        loop {
            if terminated(&entry.exe).eq_ignore_ascii_case("spaceclarity.exe") {
                check_process(entry.pid, installed)?;
            }
            if Process32NextW(raw, &mut entry) == 0 {
                if io::Error::last_os_error().raw_os_error() == Some(18) {
                    return Ok(());
                }
                return Err(Reason::Process.into());
            }
        }
    }
}
