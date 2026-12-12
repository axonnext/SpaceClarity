//! Sign-in is a per-user opt-in. Never infer consent from copied preferences,
//! repair the registry on launch, or write Explorer's StartupApproved values.
use crate::Core::localise::t;
use std::io;

const LIMIT: usize = 260;

fn command(exe: &str) -> io::Result<String> {
    if exe.is_empty() || exe.contains(['"', '\0']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let cmd = format!("\"{exe}\" --background");
    if cmd.encode_utf16().count() > LIMIT {
        return Err(io::Error::other(t(
            "This path is too long for Windows startup.",
        )));
    }
    Ok(cmd)
}

fn changed() -> io::Error {
    io::Error::other(t(
        "Startup changed elsewhere. Review the setting and try again.",
    ))
}

// Explorer stores a DWORD followed by a FILETIME. Missing means no override.
// Treat unknown data as inconclusive, never as permission to run.
fn approved(data: Option<&[u8]>) -> io::Result<bool> {
    match data {
        None => Ok(true),
        Some(bytes) if bytes.len() == 12 => match bytes[..4] {
            [2 | 6, 0, 0, 0] => Ok(true),
            [3 | 7, 0, 0, 0] => Ok(false),
            _ => Err(io::ErrorKind::InvalidData.into()),
        },
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
enum Entry {
    Vacant,
    Current,
    Moved(String),
    Foreign,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(crate) struct Snapshot {
    exe: String,
    entry: Entry,
    allowed: bool,
}

impl Snapshot {
    fn classify(
        exe: String,
        previous: &str,
        value: Option<&str>,
        allowed: bool,
        gone: impl FnOnce(&str) -> bool,
    ) -> io::Result<Self> {
        let here = command(&exe)?;
        let entry = match value {
            None => Entry::Vacant,
            Some(s) if s == here => Entry::Current,
            Some(s) if command(previous).is_ok_and(|old| old == s) && gone(previous) => {
                Entry::Moved(s.to_owned())
            }
            _ => Entry::Foreign,
        };
        Ok(Self {
            exe,
            entry,
            allowed,
        })
    }

    pub(crate) fn current(&self) -> bool {
        self.entry == Entry::Current
    }

    pub(crate) fn active(&self) -> bool {
        self.current() && self.allowed
    }

    pub(crate) fn can_toggle(&self) -> bool {
        self.entry != Entry::Foreign && (!self.current() || self.allowed)
    }

    pub(crate) fn removable(&self) -> bool {
        matches!(self.entry, Entry::Moved(_)) || (self.current() && !self.allowed)
    }

    pub(crate) fn note(&self) -> String {
        match self.entry {
            Entry::Foreign => {
                t("Another startup entry uses this name. It has been left unchanged.")
            }
            _ if !self.allowed => {
                t("Windows has disabled startup. Enable SpaceClarity in Settings → Apps → Startup.")
            }
            Entry::Moved(_) => {
                t("The startup entry points to an earlier location. Turn startup on to update it.")
            }
            _ => t("Open SpaceClarity in the tray when I sign in."),
        }
    }

    /// Use the exact executable only. Never use a path from settings as a new target.
    fn commit(
        &self,
        enable: bool,
        mut replace: impl FnMut(Option<&str>, Option<&str>) -> io::Result<()>,
        verify: impl FnOnce() -> io::Result<()>,
        save: impl FnOnce(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        let here = command(&self.exe)?;
        let before = match &self.entry {
            Entry::Vacant if enable => None,
            Entry::Current if !enable || self.allowed => Some(here.as_str()),
            Entry::Moved(old) => Some(old.as_str()),
            _ => return Err(changed()),
        };
        let after = enable.then_some(here.as_str());
        // The Run value can outlive deleted user settings. A fresh
        // opt-in may just need to restore the local tray preference.
        if before == after {
            verify()?;
            return save(&self.exe);
        }
        replace(before, after)?;
        // The saved preference and tray are committed only after a read-back.
        // Rollback must not overwrite a third-party change made in the meantime.
        if let Err(error) = verify().and_then(|()| save(if enable { &self.exe } else { "" })) {
            if let Err(rollback) = replace(after, before) {
                return Err(io::Error::other(format!(
                    "{error} {} {rollback}",
                    t(
                        "Could not restore the previous startup entry. Check Windows startup settings."
                    )
                )));
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(windows)]
pub(crate) use native::{read, update};

#[cfg(not(windows))]
pub(crate) fn read(_: &str) -> io::Result<Snapshot> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
pub(crate) fn update(
    _: &Snapshot,
    _: &str,
    _: bool,
    _: impl FnOnce(&str) -> io::Result<()>,
) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(windows)]
mod native {
    use super::*;
    use crate::Core::platform::win::{ordinary_local_path, wide};
    use std::{
        path::Path,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
        System::Registry::*,
    };

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVAL: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const NAME: &str = "SpaceClarity";

    struct Key(HKEY);
    impl Drop for Key {
        fn drop(&mut self) {
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }

    fn check(code: u32) -> io::Result<()> {
        if code == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }

    fn open(path: &str) -> io::Result<Option<Key>> {
        let mut h = null_mut();
        let result = unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide(path).as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut h,
            )
        };
        if matches!(result, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND) {
            return Ok(None);
        }
        check(result)?;
        Ok(Some(Key(h)))
    }

    fn query(key: &Key, expected: u32) -> io::Result<Option<Vec<u8>>> {
        // Query exact bytes, including the terminating NUL. Do not expand,
        // truncate or normalize a command belonging to a different program.
        let mut bytes = vec![0u8; (LIMIT + 1) * 2];
        let mut size = bytes.len() as u32;
        let mut kind = 0;
        let code = unsafe {
            RegQueryValueExW(
                key.0,
                wide(NAME).as_ptr(),
                null(),
                &mut kind,
                bytes.as_mut_ptr(),
                &mut size,
            )
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(code)?;
        if kind != expected || size as usize > bytes.len() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        bytes.truncate(size as usize);
        Ok(Some(bytes))
    }

    fn value(key: &Key) -> io::Result<Option<String>> {
        let Some(bytes) = query(key, REG_SZ)? else {
            return Ok(None);
        };
        if bytes.len() % 2 != 0 || !bytes.ends_with(&[0, 0]) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let units: Vec<_> = bytes[..bytes.len() - 2]
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .collect();
        String::from_utf16(&units)
            .map(Some)
            .map_err(|_| io::ErrorKind::InvalidData.into())
    }

    fn gone(old: &str) -> bool {
        // Do not follow arbitrary network or device paths from a copied document.
        let Ok(path) = ordinary_local_path(Path::new(old)) else {
            return false;
        };
        path.to_str() == Some(old)
            && matches!(std::fs::symlink_metadata(path), Err(e) if matches!(e.raw_os_error(), Some(2 | 3)))
    }

    pub(crate) fn read(previous: &str) -> io::Result<Snapshot> {
        if cfg!(test) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let path = ordinary_local_path(&std::env::current_exe()?)?;
        let exe = path
            .into_os_string()
            .into_string()
            .map_err(|_| io::ErrorKind::InvalidData)?;
        let entry = open(RUN)?.as_ref().map(value).transpose()?.flatten();
        let approval = open(APPROVAL)?
            .as_ref()
            .map(|k| query(k, REG_BINARY))
            .transpose()?
            .flatten();
        Snapshot::classify(
            exe,
            previous,
            entry.as_deref(),
            approved(approval.as_deref())?,
            gone,
        )
    }

    fn replace(before: Option<&str>, after: Option<&str>) -> io::Result<()> {
        if cfg!(test) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut h = null_mut();
        check(unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                wide(RUN).as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                null(),
                &mut h,
                null_mut(),
            )
        })?;
        replace_value(&Key(h), before, after)
    }

    // Localise all value writes to this handle. Native tests pass a brand-new
    // volatile key and cannot enter the live Run-key path above.
    fn replace_value(key: &Key, before: Option<&str>, after: Option<&str>) -> io::Result<()> {
        if value(key)?.as_deref() != before {
            return Err(changed());
        }
        let name = wide(NAME);
        match after {
            Some(cmd) => {
                let bytes = wide(cmd);
                check(unsafe {
                    RegSetValueExW(
                        key.0,
                        name.as_ptr(),
                        0,
                        REG_SZ,
                        bytes.as_ptr().cast(),
                        (bytes.len() * 2) as u32,
                    )
                })
            }
            None => check(unsafe { RegDeleteValueW(key.0, name.as_ptr()) }),
        }
    }

    pub(crate) fn update(
        shown: &Snapshot,
        previous: &str,
        enable: bool,
        save: impl FnOnce(&str) -> io::Result<()>,
    ) -> io::Result<()> {
        // The single-instance guard is per installation directory. Serialize writes
        // from separate copies in this session, including any rollback.
        use windows_sys::Win32::{
            Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
            System::Threading::CreateMutexW,
        };
        let gate_name = wide(r"Local\SpaceClarity-8e36e983-RunEdit");
        let gate = unsafe { CreateMutexW(null(), 0, gate_name.as_ptr()) };
        if gate.is_null() {
            return Err(io::Error::last_os_error());
        }
        let busy = unsafe { GetLastError() == ERROR_ALREADY_EXISTS };
        let result = (|| {
            if busy || read(previous)? != *shown {
                return Err(changed());
            }
            shown.commit(
                enable,
                replace,
                || {
                    let actual = read(previous)?;
                    if (enable && actual.current() && actual.exe == shown.exe)
                        || (!enable && actual.entry == Entry::Vacant)
                    {
                        Ok(())
                    } else {
                        Err(changed())
                    }
                },
                save,
            )
        })();
        unsafe {
            CloseHandle(gate);
        }
        result
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::{SystemTime, UNIX_EPOCH};

        /// This key is never a startup location. Attach the cleanup guard only
        /// after Windows has confirmed we created the key in this test.
        struct Scratch(String);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let status = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(&self.0).as_ptr()) };
                if !std::thread::panicking() {
                    check(status).unwrap();
                }
            }
        }

        #[test]
        fn volatile_registry_round_trip_and_rollback() -> io::Result<()> {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = format!(
                r"Software\SpaceClarity-RegistryTest-{}-{stamp}",
                std::process::id()
            );
            let mut raw = null_mut();
            let mut disposition = 0;
            check(unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide(&path).as_ptr(),
                    0,
                    null(),
                    REG_OPTION_VOLATILE,
                    KEY_QUERY_VALUE | KEY_SET_VALUE,
                    null(),
                    &mut raw,
                    &mut disposition,
                )
            })?;
            let key = Key(raw);
            assert_eq!(
                disposition, REG_CREATED_NEW_KEY,
                "refusing to reuse an existing key"
            );
            let scratch = Scratch(path);
            let read_back = || -> io::Result<Option<String>> {
                value(&open(&scratch.0)?.ok_or(io::ErrorKind::NotFound)?)
            };
            let exe = r"D:\App Folder\Données 📂\SpaceClarity.exe";
            let expected = command(exe)?;
            let replace =
                |before: Option<&str>, after: Option<&str>| replace_value(&key, before, after);
            let check_enabled = || {
                assert_eq!(read_back()?.as_deref(), Some(expected.as_str()));
                Ok(())
            };
            let initial =
                Snapshot::classify(exe.into(), "", read_back()?.as_deref(), true, |_| panic!())?;
            let failure = initial.commit(true, replace, check_enabled, |_| {
                Err(io::ErrorKind::PermissionDenied.into())
            });
            assert_eq!(failure.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(read_back()?, None);
            initial.commit(true, replace, check_enabled, |saved| {
                assert_eq!(saved, exe);
                Ok(())
            })?;
            // An outdated snapshot must not overwrite or remove a newer value.
            assert!(replace(None, Some("different")).is_err());
            assert!(replace(Some("different"), None).is_err());
            check_enabled()?;
            let active =
                Snapshot::classify(exe.into(), "", read_back()?.as_deref(), true, |_| panic!())?;
            assert!(active.active());
            active.commit(
                false,
                replace,
                || {
                    assert_eq!(read_back()?, None);
                    Ok(())
                },
                |saved| {
                    assert!(saved.is_empty());
                    Ok(())
                },
            )?;
            let mut disabled = [0_u8; 12];
            disabled[0] = 3;
            check(unsafe {
                RegSetValueExW(
                    key.0,
                    wide(NAME).as_ptr(),
                    0,
                    REG_BINARY,
                    disabled.as_ptr(),
                    disabled.len() as u32,
                )
            })?;
            assert!(!approved(query(&key, REG_BINARY)?.as_deref())?);
            assert!(replace(None, Some(&expected)).is_err());
            assert_eq!(
                query(&key, REG_BINARY)?.as_deref(),
                Some(disabled.as_slice())
            );
            drop(key);
            drop(scratch);
            Ok(())
        }

        #[test]
        fn native_token_matches_session_policy() -> io::Result<()> {
            use std::os::windows::io::{FromRawHandle, OwnedHandle};
            use windows_sys::Win32::{
                Security::{
                    GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_QUERY, TokenElevationType,
                    TokenElevationTypeDefault, TokenElevationTypeFull, TokenElevationTypeLimited,
                },
                System::Threading::{GetCurrentProcess, OpenProcessToken},
            };
            let mut handle = null_mut();
            if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) } == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: OpenProcessToken returned a fresh, owned token handle.
            let _owned = unsafe { OwnedHandle::from_raw_handle(handle) };
            let mut kind: TOKEN_ELEVATION_TYPE = 0;
            let bytes = size_of::<TOKEN_ELEVATION_TYPE>() as u32;
            let mut returned = 0;
            if unsafe {
                GetTokenInformation(
                    handle,
                    TokenElevationType,
                    (&raw mut kind).cast(),
                    bytes,
                    &mut returned,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            assert_eq!(bytes, returned);
            let elevated = crate::Core::platform::elevation()?;
            // Default tokens are unsplit and may belong to either role.
            if kind != TokenElevationTypeDefault {
                assert_eq!(
                    kind,
                    if elevated {
                        TokenElevationTypeFull
                    } else {
                        TokenElevationTypeLimited
                    }
                );
            }
            assert_eq!(
                crate::Core::platform::startup_elevation(|_| None)?,
                Some(elevated)
            );
            assert_eq!(crate::Core::platform::standard_session_blocked(), elevated);
            assert_eq!(
                read("").unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
            println!("Windows token type {kind}, elevated {elevated}");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const HERE: &str = r"C:\App Folder\📂\SpaceClarity.exe";
    const OLD: &str = r"D:\Old\SpaceClarity.exe";

    fn snapshot(value: Option<&str>, allowed: bool, missing: bool) -> Snapshot {
        Snapshot::classify(HERE.to_owned(), OLD, value, allowed, |_| missing).unwrap()
    }

    #[test]
    fn sign_in_uses_one_quoted_path_and_one_fixed_argument() {
        assert_eq!(command(HERE).unwrap(), format!(r#""{HERE}" --background"#));
        assert!(command("").is_err());
        assert!(command("x\0y").is_err());
        assert!(command("x\" --demo").is_err());
        let available = LIMIT - "\"\" --background".len();
        assert!(command(&"a".repeat(available)).is_ok());
        assert!(command(&format!("{}📂", "a".repeat(available - 1))).is_err());
    }

    #[test]
    fn approval_is_read_only_and_unknown_states_fail_closed() {
        assert!(approved(None).unwrap());
        for code in [2, 3, 6, 7] {
            let mut data = [0; 12];
            data[0] = code;
            assert_eq!(approved(Some(&data)).unwrap(), matches!(code, 2 | 6));
        }
        assert!(approved(Some(&[2])).is_err());
        assert!(approved(Some(&[0; 12])).is_err());
        let disabled = snapshot(Some(&command(HERE).unwrap()), false, false);
        assert!(!disabled.active() && !disabled.can_toggle() && disabled.removable());
        let enabled = snapshot(Some(&command(HERE).unwrap()), true, false);
        assert!(enabled.active() && enabled.can_toggle() && !enabled.removable());
    }

    #[test]
    fn copied_preferences_never_claim_a_live_or_unrecognized_entry() {
        let old = command(OLD).unwrap();
        let extra = format!("{old} --demo");
        for candidate in [
            snapshot(Some(&old), true, false),
            snapshot(Some(&extra), true, true),
            Snapshot::classify(HERE.into(), "", Some(&old), true, |_| panic!()).unwrap(),
            snapshot(Some("unrelated.exe"), true, true),
        ] {
            assert!(!candidate.active() && !candidate.can_toggle() && !candidate.removable());
            for enable in [false, true] {
                assert!(
                    candidate
                        .commit(enable, |_, _| panic!(), || panic!(), |_| panic!())
                        .is_err()
                );
            }
        }
        let moved = snapshot(Some(&old), true, true);
        assert!(!moved.active() && moved.can_toggle() && moved.removable());
        let new = command(HERE).unwrap();
        moved
            .commit(
                true,
                |before, after| {
                    assert_eq!((before, after), (Some(old.as_str()), Some(new.as_str())));
                    Ok(())
                },
                || Ok(()),
                |path| {
                    assert_eq!(path, HERE);
                    Ok(())
                },
            )
            .unwrap();
    }

    #[test]
    fn registration_and_removal_roll_back_when_verification_or_saving_fails() {
        let here = command(HERE).unwrap();
        let old = command(OLD).unwrap();
        for (enable, original) in [
            (true, None),
            (false, Some(here.as_str())),
            (true, Some(old.as_str())),
        ] {
            for fail_verify in [false, true] {
                let state = snapshot(original, true, true);
                let value = RefCell::new(original.map(str::to_owned));
                let error = state.commit(
                    enable,
                    |before, after| {
                        assert_eq!(value.borrow().as_deref(), before);
                        *value.borrow_mut() = after.map(str::to_owned);
                        Ok(())
                    },
                    || {
                        assert_eq!(value.borrow().as_deref(), enable.then_some(here.as_str()));
                        if fail_verify { Err(changed()) } else { Ok(()) }
                    },
                    |path| {
                        assert!(!fail_verify);
                        assert_eq!(path, if enable { HERE } else { "" });
                        Err(io::ErrorKind::PermissionDenied.into())
                    },
                );
                assert!(error.is_err());
                assert_eq!(value.borrow().as_deref(), original);
            }
        }
    }

    #[test]
    fn registry_failure_prevents_save_and_rollback_cannot_clobber_an_external_edit() {
        let state = snapshot(None, true, false);
        assert!(
            state
                .commit(true, |_, _| Err(changed()), || panic!(), |_| panic!())
                .is_err()
        );
        let mut writes = 0;
        let err = state
            .commit(
                true,
                |_, _| {
                    writes += 1;
                    if writes == 1 { Ok(()) } else { Err(changed()) }
                },
                || Err(io::Error::other("readback failed")),
                |_| panic!(),
            )
            .unwrap_err();
        assert_eq!(writes, 2);
        assert!(err.to_string().contains(&t(
            "Could not restore the previous startup entry. Check Windows startup settings."
        )));
    }
}
