//! Configure COM before creating the elevated desktop or any of its workers.
//! A worker may impersonate the linked standard account, so the identity on
//! outgoing proxy calls has to follow its thread token on every call.

use super::Handle;
use std::{
    io,
    marker::PhantomData,
    mem::{size_of, size_of_val},
    ptr::{null, null_mut},
    rc::Rc,
};
use windows_sys::Win32::{
    Security::{
        ACL, ACL_REVISION, AccessCheck, AddAccessAllowedAce, CreateWellKnownSid, DuplicateToken,
        GENERIC_MAPPING, GetTokenInformation, InitializeAcl, PRIVILEGE_SET, PSECURITY_DESCRIPTOR,
        SE_DACL_PRESENT, SECURITY_DESCRIPTOR, SECURITY_MAX_SID_SIZE, SecurityIdentification,
        TOKEN_DUPLICATE, TOKEN_PRIMARY_GROUP, TOKEN_QUERY, TOKEN_USER, TokenPrimaryGroup,
        TokenUser, WinLocalSystemSid,
    },
    System::{
        Com::{
            COINIT_APARTMENTTHREADED, COM_RIGHTS_EXECUTE, COM_RIGHTS_EXECUTE_LOCAL, CoInitializeEx,
            CoInitializeSecurity, CoUninitialize, EOAC_DYNAMIC_CLOAKING, RPC_C_AUTHN_LEVEL_DEFAULT,
            RPC_C_IMP_LEVEL_IMPERSONATE,
        },
        SystemServices::SECURITY_DESCRIPTOR_REVISION,
        Threading::{GetCurrentProcess, OpenProcessToken},
    },
};

// Keep the original STA alive until after the GUI shuts down. COM requires
// CoUninitialize on the thread that successfully called CoInitializeEx.
#[must_use]
pub(crate) struct Apartment(PhantomData<Rc<()>>);
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

const LOCAL_CALL: u32 = COM_RIGHTS_EXECUTE | COM_RIGHTS_EXECUTE_LOCAL;

fn with_permissions(apply: impl FnOnce(PSECURITY_DESCRIPTOR) -> io::Result<()>) -> io::Result<()> {
    // Absolute descriptors refer to their component buffers. Keep all of them
    // in this frame until COM has copied the policy. Each token query returns
    // one pointer-aligned header and at most one SECURITY_MAX_SID_SIZE SID.
    let mut user = [0usize; 24];
    let mut group = [0usize; 24];
    let mut system = [0u32; (SECURITY_MAX_SID_SIZE as usize).div_ceil(4)];
    let mut acl = [0u32; 48]; // ACL header plus two maximum-size allowed ACEs.
    let mut token = null_mut();
    let mut len = 0;
    // SAFETY: All out buffers have the advertised size and native alignment.
    // The returned SIDs stay in their query buffers. The ACL copies both SIDs.
    unsafe {
        check(OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_QUERY | TOKEN_DUPLICATE,
            &mut token,
        ))?;
        let token = Handle(token);
        check(GetTokenInformation(
            token.0,
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of_val(&user) as u32,
            &mut len,
        ))?;
        check(GetTokenInformation(
            token.0,
            TokenPrimaryGroup,
            group.as_mut_ptr().cast(),
            size_of_val(&group) as u32,
            &mut len,
        ))?;
        let owner = (*user.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        let primary = (*group.as_ptr().cast::<TOKEN_PRIMARY_GROUP>()).PrimaryGroup;
        len = size_of_val(&system) as u32;
        check(CreateWellKnownSid(
            WinLocalSystemSid,
            null_mut(),
            system.as_mut_ptr().cast(),
            &mut len,
        ))?;
        let dacl = acl.as_mut_ptr().cast::<ACL>();
        check(InitializeAcl(dacl, size_of_val(&acl) as u32, ACL_REVISION))?;
        for sid in [owner, system.as_mut_ptr().cast()] {
            check(AddAccessAllowedAce(dacl, ACL_REVISION, LOCAL_CALL, sid))?;
        }
        let mut descriptor = SECURITY_DESCRIPTOR {
            Revision: SECURITY_DESCRIPTOR_REVISION as u8,
            Control: SE_DACL_PRESENT,
            Owner: owner,
            Group: primary,
            Dacl: dacl,
            ..Default::default()
        };
        let sd = (&raw mut descriptor).cast();
        // Check the actual permission, including the caller's SID, before
        // installing this process-wide policy. COM requires an absolute SD
        // with an owner and group, no SACL, and a non-null DACL for privacy.
        let mut client = null_mut();
        check(DuplicateToken(token.0, SecurityIdentification, &mut client))?;
        let client = Handle(client);
        let mut privileges = PRIVILEGE_SET::default();
        let mut privilege_len = size_of::<PRIVILEGE_SET>() as u32;
        let (mut granted, mut allowed) = (0, 0);
        check(AccessCheck(
            sd,
            client.0,
            LOCAL_CALL,
            &GENERIC_MAPPING::default(),
            &mut privileges,
            &mut privilege_len,
            &mut granted,
            &mut allowed,
        ))?;
        if allowed == 0 || granted & LOCAL_CALL != LOCAL_CALL {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        apply(sd)
    }
}

fn hresult(operation: &str, hr: i32) -> io::Result<()> {
    if hr < 0 {
        return Err(io::Error::other(format!(
            "{operation} failed (0x{:08X})",
            hr as u32
        )));
    }
    Ok(())
}

pub(crate) fn enable() -> io::Result<Apartment> {
    hresult("CoInitializeEx", unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32)
    })?;
    let apartment = Apartment(PhantomData);
    with_permissions(|sd| {
        // Leave authentication package negotiation to COM. Never ignore
        // RPC_E_TOO_LATE: an existing policy may have disabled cloaking.
        hresult("CoInitializeSecurity", unsafe {
            CoInitializeSecurity(
                sd,
                -1,
                null(),
                null(),
                RPC_C_AUTHN_LEVEL_DEFAULT,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                null(),
                EOAC_DYNAMIC_CLOAKING as u32,
                null(),
            )
        })
    })?;
    Ok(apartment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::{
        Foundation::RPC_E_TOO_LATE,
        Security::{ACCESS_ALLOWED_ACE, EqualSid, GetAce, IsWellKnownSid},
        System::SystemServices::ACCESS_ALLOWED_ACE_TYPE,
    };

    #[test]
    fn callbacks_allow_only_local_calls_by_this_account_and_system() {
        // Inspect the real descriptor without changing the test process's COM policy.
        with_permissions(|sd| unsafe {
            let sd = &*sd.cast::<SECURITY_DESCRIPTOR>();
            assert!(!sd.Owner.is_null() && !sd.Group.is_null() && sd.Sacl.is_null());
            assert_eq!(sd.Control, SE_DACL_PRESENT);
            assert!(!sd.Dacl.is_null());
            assert_eq!((*sd.Dacl).AceCount, 2);
            for i in 0..2 {
                let mut entry = null_mut();
                check(GetAce(sd.Dacl, i, &mut entry))?;
                let ace = entry.cast::<ACCESS_ALLOWED_ACE>();
                assert_eq!((*ace).Header.AceType, ACCESS_ALLOWED_ACE_TYPE as u8);
                assert_eq!((*ace).Mask, LOCAL_CALL);
                let sid = (&raw mut (*ace).SidStart).cast();
                if i == 0 {
                    assert_ne!(EqualSid(sid, sd.Owner), 0);
                } else {
                    assert_ne!(IsWellKnownSid(sid, WinLocalSystemSid), 0);
                }
            }
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn previously_initialised_security_cannot_be_treated_as_cloaked() {
        assert!(hresult("CoInitializeSecurity", RPC_E_TOO_LATE).is_err());
        assert!(hresult("CoInitializeEx", 1).is_ok());
    }
}
