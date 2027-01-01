//! Read the registry, and change single values in it.
use super::wide;
use std::{
    io,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_PATH_NOT_FOUND,
        ERROR_SUCCESS,
    },
    System::Registry::*,
};

/// Where a path in the registry begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Hive {
    User,
    Computer,
    /// The part that 32-bit programs see as the computer's.
    Small,
}

impl Hive {
    /// An administrator window only works for the account that it runs with,
    /// so `HKEY_CURRENT_USER` is the right one there as well.
    fn root(self) -> (HKEY, REG_SAM_FLAGS) {
        match self {
            Self::User => (HKEY_CURRENT_USER, 0),
            Self::Computer => (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
            Self::Small => (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Data {
    Text(String),
    /// Text with the names of variables in it, such as `%ProgramFiles%`.
    Expand(String),
    Number(u32),
    Bytes(Vec<u8>),
    Other,
}

impl Data {
    pub(crate) fn text(self) -> Option<String> {
        match self {
            Self::Text(text) | Self::Expand(text) => Some(text),
            _ => None,
        }
    }
}

pub(crate) struct Key(HKEY);

// SAFETY: a key can be used from any thread.
unsafe impl Send for Key {}
unsafe impl Sync for Key {}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle is open and belongs to this value alone.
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

fn missing(code: u32) -> bool {
    matches!(code, ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND)
}

fn decode(kind: REG_VALUE_TYPE, bytes: Vec<u8>) -> Data {
    let text = |bytes: &[u8]| {
        let units = bytes.as_chunks().0.iter().copied().map(u16::from_le_bytes);
        // Programs often leave out the zero at the end, or add several.
        let units: Vec<_> = units.take_while(|&unit| unit != 0).collect();
        String::from_utf16_lossy(&units)
    };
    match (kind, bytes.as_slice()) {
        (REG_SZ, bytes) => Data::Text(text(bytes)),
        (REG_EXPAND_SZ, bytes) => Data::Expand(text(bytes)),
        (REG_DWORD, &[a, b, c, d]) => Data::Number(u32::from_le_bytes([a, b, c, d])),
        (REG_BINARY, _) => Data::Bytes(bytes),
        _ => Data::Other,
    }
}

impl Key {
    /// Open a key to read it. `None` if there is no such key.
    pub(crate) fn open(hive: Hive, path: &str) -> io::Result<Option<Self>> {
        let (root, view) = hive.root();
        Self::enter(root, path, KEY_READ | view)
    }

    /// Open a key inside this one to read it.
    pub(crate) fn inside(&self, name: &str) -> io::Result<Option<Self>> {
        // The view of 32-bit programs is a different tree already.
        Self::enter(self.0, name, KEY_READ | KEY_WOW64_64KEY)
    }

    fn enter(parent: HKEY, path: &str, rights: REG_SAM_FLAGS) -> io::Result<Option<Self>> {
        let mut key = null_mut();
        // SAFETY: the path ends with a zero, and the parent is open.
        let code = unsafe { RegOpenKeyExW(parent, wide(path).as_ptr(), 0, rights, &mut key) };
        if missing(code) {
            return Ok(None);
        }
        check(code)?;
        Ok(Some(Self(key)))
    }

    /// Open a key to change its values. It is made if it isn't there.
    pub(crate) fn make(hive: Hive, path: &str) -> io::Result<Self> {
        let (root, view) = hive.root();
        let mut key = null_mut();
        // SAFETY: the path ends with a zero.
        check(unsafe {
            RegCreateKeyExW(
                root,
                wide(path).as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                KEY_QUERY_VALUE | KEY_SET_VALUE | view,
                null(),
                &mut key,
                null_mut(),
            )
        })?;
        Ok(Self(key))
    }

    /// Open a key that is there already to change its values.
    pub(crate) fn change(hive: Hive, path: &str) -> io::Result<Option<Self>> {
        let (root, view) = hive.root();
        Self::enter(root, path, KEY_QUERY_VALUE | KEY_SET_VALUE | view)
    }

    /// The names of the keys in this one.
    pub(crate) fn keys(&self) -> io::Result<Vec<String>> {
        let mut found = Vec::new();
        // No key has a longer name than this.
        let mut name = [0u16; 256];
        for index in 0.. {
            let mut length = name.len() as u32;
            // SAFETY: the name has room for the length given.
            let code = unsafe {
                RegEnumKeyExW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut length,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if code == ERROR_NO_MORE_ITEMS {
                break;
            }
            check(code)?;
            // A name that isn't Unicode can't be opened by it again.
            found.extend(String::from_utf16(&name[..length as usize]));
        }
        Ok(found)
    }

    /// The names of the values in this key.
    pub(crate) fn names(&self) -> io::Result<Vec<String>> {
        let mut found = Vec::new();
        let mut name = vec![0u16; 16_384];
        for index in 0.. {
            let mut length = name.len() as u32;
            // SAFETY: the name has room for the length given.
            let code = unsafe {
                RegEnumValueW(
                    self.0,
                    index,
                    name.as_mut_ptr(),
                    &mut length,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if code == ERROR_NO_MORE_ITEMS {
                break;
            }
            check(code)?;
            found.extend(String::from_utf16(&name[..length as usize]));
        }
        Ok(found)
    }

    /// The value of this name. An empty name is the key's own value.
    pub(crate) fn get(&self, name: &str) -> io::Result<Option<Data>> {
        let name = wide(name);
        let mut bytes = vec![0u8; 512];
        loop {
            let (mut kind, mut size) = (0, bytes.len() as u32);
            // SAFETY: the name ends with a zero, and the buffer has the size given.
            let code = unsafe {
                RegQueryValueExW(
                    self.0,
                    name.as_ptr(),
                    null(),
                    &mut kind,
                    bytes.as_mut_ptr(),
                    &mut size,
                )
            };
            // No value that is needed here is longer than a megabyte.
            if code == ERROR_MORE_DATA && size < 1 << 20 {
                bytes.resize((size as usize).max(bytes.len() * 2), 0);
                continue;
            }
            if missing(code) {
                return Ok(None);
            }
            check(code)?;
            bytes.truncate(size as usize);
            return Ok(Some(decode(kind, bytes)));
        }
    }

    /// The text of a value, if it is one and can be read.
    pub(crate) fn text(&self, name: &str) -> Option<String> {
        self.get(name).ok()??.text()
    }

    pub(crate) fn number(&self, name: &str) -> Option<u32> {
        match self.get(name).ok()?? {
            Data::Number(number) => Some(number),
            _ => None,
        }
    }

    pub(crate) fn has(&self, name: &str) -> bool {
        matches!(self.get(name), Ok(Some(_)))
    }

    pub(crate) fn set(&self, name: &str, data: &Data) -> io::Result<()> {
        let units = |text: &str| wide(text).into_iter().flat_map(u16::to_le_bytes).collect();
        let (kind, bytes): (_, Vec<u8>) = match data {
            Data::Text(text) => (REG_SZ, units(text)),
            Data::Expand(text) => (REG_EXPAND_SZ, units(text)),
            Data::Number(number) => (REG_DWORD, number.to_le_bytes().to_vec()),
            Data::Bytes(bytes) => (REG_BINARY, bytes.clone()),
            Data::Other => return Err(io::ErrorKind::InvalidInput.into()),
        };
        // SAFETY: the name ends with a zero, and the buffer has the size given.
        check(unsafe {
            RegSetValueExW(
                self.0,
                wide(name).as_ptr(),
                0,
                kind,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        })
    }

    /// Delete a value. It doesn't matter if there is none.
    pub(crate) fn unset(&self, name: &str) -> io::Result<()> {
        // SAFETY: the name ends with a zero.
        match unsafe { RegDeleteValueW(self.0, wide(name).as_ptr()) } {
            code if missing(code) => Ok(()),
            code => check(code),
        }
    }

    fn empty(&self) -> bool {
        self.keys().is_ok_and(|keys| keys.is_empty())
            && self.names().is_ok_and(|names| names.is_empty())
    }
}

/// Take away keys that nothing is left in, from the last one in the path up to
/// `top`, which stays.
pub(crate) fn tidy(hive: Hive, top: &str, path: &str) {
    let (root, view) = hive.root();
    let mut path = path;
    while path.len() > top.len() && path.starts_with(top) {
        match Key::open(hive, path) {
            Ok(Some(key)) if key.empty() => (),
            _ => return,
        }
        // Windows itself refuses to delete a key with others in it.
        // SAFETY: the path ends with a zero.
        if unsafe { RegDeleteKeyExW(root, wide(path).as_ptr(), view, 0) } != ERROR_SUCCESS {
            return;
        }
        let Some((above, _)) = path.rsplit_once('\\') else {
            return;
        };
        path = above;
    }
}

/// A key for tests, which is gone afterwards.
#[cfg(test)]
pub(crate) struct Scratch(pub(crate) String);

#[cfg(test)]
impl Scratch {
    pub(crate) fn new(name: &str) -> Self {
        let path = format!(r"Software\SpaceClarity-Test-{name}-{}", std::process::id());
        let scratch = Self(path);
        scratch.clear();
        drop(Key::make(Hive::User, &scratch.0).unwrap());
        scratch
    }

    pub(crate) fn path(&self, inside: &str) -> String {
        format!(r"{}\{inside}", self.0)
    }

    fn clear(&self) {
        // SAFETY: the path ends with a zero, and names a key of this test.
        unsafe {
            RegDeleteTreeW(HKEY_CURRENT_USER, wide(&self.0).as_ptr());
        }
    }
}

#[cfg(test)]
impl Drop for Scratch {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_back_as_they_were_written() {
        let scratch = Scratch::new("values");
        let key = Key::make(Hive::User, &scratch.path("one")).unwrap();
        let long = "é".repeat(3_000);
        for (name, data) in [
            ("", Data::Text("own".into())),
            ("text", Data::Text(long)),
            ("expand", Data::Expand(r"%ProgramFiles%\App".into())),
            ("number", Data::Number(7)),
            ("bytes", Data::Bytes(vec![3, 0, 0, 0, 9])),
        ] {
            assert_eq!(key.get(name).unwrap(), None);
            key.set(name, &data).unwrap();
            assert_eq!(key.get(name).unwrap(), Some(data));
        }
        assert_eq!(key.text("").unwrap(), "own");
        assert_eq!((key.number("number"), key.number("text")), (Some(7), None));
        let mut names = key.names().unwrap();
        names.sort();
        assert_eq!(names, ["", "bytes", "expand", "number", "text"]);
        key.unset("text").unwrap();
        key.unset("text").unwrap();
        assert!(!key.has("text") && key.has("bytes"));
        assert!(
            Key::open(Hive::User, &scratch.path("two"))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn only_empty_keys_are_taken_away() {
        let scratch = Scratch::new("tidy");
        for path in [r"a\b\c", r"a\kept", r"x\y"] {
            drop(Key::make(Hive::User, &scratch.path(path)).unwrap());
        }
        let y = Key::make(Hive::User, &scratch.path(r"x\y")).unwrap();
        y.set("", &Data::Text(String::new())).unwrap();
        for path in [r"a\b\c", r"x\y"] {
            tidy(Hive::User, &scratch.0, &scratch.path(path));
        }
        let there = |path: &str| {
            let key = Key::open(Hive::User, &scratch.path(path)).unwrap();
            key.is_some()
        };
        assert!(!there(r"a\b") && there(r"a\kept") && there(r"x\y"));
        tidy(Hive::User, &scratch.0, &scratch.path(r"a\kept"));
        assert!(!there("a"));
        // The key that the search ends at stays, also when it is empty.
        y.unset("").unwrap();
        drop(y);
        tidy(Hive::User, &scratch.0, &scratch.path(r"x\y"));
        assert!(Key::open(Hive::User, &scratch.0).unwrap().is_some());
    }
}
