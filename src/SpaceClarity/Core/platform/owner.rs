//! The account that owns a file, by the name that Windows shows for it.

/// Windows' identifier of an account. It is the same for all of its files.
pub(crate) type Account = Box<[u32]>;

#[cfg(windows)]
mod system {
    use super::Account;
    use crate::Core::platform::win::wide;
    use std::{
        ffi::c_void,
        mem::size_of_val,
        ptr::{null, null_mut},
        slice,
    };
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::{
            Authorization::ConvertSidToStringSidW, GetFileSecurityW, GetLengthSid,
            GetSecurityDescriptorOwner, LookupAccountSidW, OWNER_SECURITY_INFORMATION,
        },
    };

    /// Only looks at the file's description. Its contents aren't opened.
    pub(crate) fn owner(path: &str) -> Option<Account> {
        // A long path needs this prefix, and a short one can have it.
        let path = if path.starts_with(r"\\?\") {
            wide(path)
        } else {
            wide(format!(r"\\?\{path}"))
        };
        // The longest identifier has 68 bytes, and what is before it 20.
        let mut description = [0u32; 32];
        let mut needed = 0;
        let (mut account, mut defaulted) = (null_mut(), 0);
        // SAFETY: the path ends with a zero, and the description has the
        // length given. The identifier points into it and has its own length.
        unsafe {
            if GetFileSecurityW(
                path.as_ptr(),
                OWNER_SECURITY_INFORMATION,
                description.as_mut_ptr().cast(),
                size_of_val(&description) as u32,
                &mut needed,
            ) == 0
                || GetSecurityDescriptorOwner(
                    description.as_mut_ptr().cast(),
                    &mut account,
                    &mut defaulted,
                ) == 0
                || account.is_null()
            {
                return None;
            }
            let words = GetLengthSid(account) as usize / 4;
            Some(slice::from_raw_parts(account.cast::<u32>(), words).into())
        }
    }

    /// The account's computer or domain and its name. An account that was
    /// deleted only has its identifier left.
    pub(crate) fn account_name(account: &Account) -> String {
        let id = account.as_ptr().cast::<c_void>().cast_mut();
        let (mut name, mut domain) = ([0u16; 257], [0u16; 257]);
        let (mut length, mut room) = (name.len() as u32, domain.len() as u32);
        let mut kind = 0;
        // SAFETY: the identifier is a copy of one from Windows, and both
        // buffers have the lengths given.
        let known = unsafe {
            LookupAccountSidW(
                null(),
                id,
                name.as_mut_ptr(),
                &mut length,
                domain.as_mut_ptr(),
                &mut room,
                &mut kind,
            )
        } != 0;
        let text = |letters: &[u16], length: u32| {
            String::from_utf16_lossy(&letters[..letters.len().min(length as usize)])
        };
        if known {
            let (domain, name) = (text(&domain, room), text(&name, length));
            return if domain.is_empty() {
                name
            } else {
                format!(r"{domain}\{name}")
            };
        }
        let mut raw = null_mut();
        // SAFETY: the function gives out a text that ends with a zero and has
        // to be freed.
        unsafe {
            if ConvertSidToStringSidW(id, &mut raw) == 0 {
                return String::new();
            }
            let length = (0..).take_while(|&i| *raw.add(i) != 0).count();
            let name = String::from_utf16_lossy(slice::from_raw_parts(raw, length));
            LocalFree(raw.cast());
            name
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::Account;

    pub(crate) fn owner(_: &str) -> Option<Account> {
        None
    }

    pub(crate) fn account_name(_: &Account) -> String {
        String::new()
    }
}

pub(crate) use system::{account_name, owner};

#[cfg(all(windows, test))]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_the_account_that_made_it() {
        let path = std::env::temp_dir().join(format!("sc-owner-{}", std::process::id()));
        std::fs::write(&path, "x").unwrap();
        let account = owner(path.to_str().unwrap()).unwrap();
        let folder = owner(std::env::temp_dir().to_str().unwrap()).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(!account_name(&account).is_empty() && !account_name(&folder).is_empty());
        assert_eq!(owner(path.to_str().unwrap()), None);
        // Windows has a name for this one in every language, and none for the
        // other.
        let administrators: Account = Box::new([0x0201, 0x0500_0000, 32, 544]);
        assert!(account_name(&administrators).contains('\\'));
        let nobody: Account = Box::new([0x0501, 0x0500_0000, 21, 1, 2, 3, 4]);
        assert_eq!(account_name(&nobody), "S-1-5-21-1-2-3-4");
    }
}
