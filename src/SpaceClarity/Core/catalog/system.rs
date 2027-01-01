//! Read the current user's shell folders and the operating system's installed application inventory.
use super::*;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FILETIME,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::core::GUID;

pub(crate) fn folder(id: &GUID) -> Option<PathBuf> {
    let mut ptr = null_mut();
    let result =
        unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut ptr) };
    if ptr.is_null() {
        return None;
    }
    let path = if result >= 0 {
        // A successful shell call transfers a NUL-terminated, task-allocated string to us.
        let mut len = 0;
        unsafe {
            while *ptr.add(len) != 0 {
                len += 1;
            }
            Some(PathBuf::from(OsString::from_wide(
                std::slice::from_raw_parts(ptr, len),
            )))
        }
    } else {
        None
    };
    unsafe { CoTaskMemFree(ptr.cast()) };
    path.filter(|p| p.is_absolute())
}

const PROGRAM_FOLDERS: &[GUID] = &[FOLDERID_ProgramFilesX86, FOLDERID_ProgramFiles];
const PERSONAL_FOLDERS: &[GUID] = &[
    FOLDERID_Desktop,
    FOLDERID_Documents,
    FOLDERID_Pictures,
    FOLDERID_Music,
    FOLDERID_Videos,
    FOLDERID_Favorites,
    FOLDERID_SavedGames,
    FOLDERID_Contacts,
    FOLDERID_Links,
];

/// Where people keep their own files.
const OWN_FILES: &[GUID] = &[
    FOLDERID_Desktop,
    FOLDERID_Documents,
    FOLDERID_Downloads,
    FOLDERID_Music,
    FOLDERID_Pictures,
    FOLDERID_Videos,
];

/// Folders that Windows has a name for. Programs look for them there.
const FIXED_PLACES: &[GUID] = &[
    FOLDERID_CameraRoll,
    FOLDERID_Contacts,
    FOLDERID_Desktop,
    FOLDERID_Documents,
    FOLDERID_Downloads,
    FOLDERID_Favorites,
    FOLDERID_Links,
    FOLDERID_LocalAppData,
    FOLDERID_LocalAppDataLow,
    FOLDERID_Music,
    FOLDERID_Objects3D,
    FOLDERID_Pictures,
    FOLDERID_Playlists,
    FOLDERID_Profile,
    FOLDERID_Public,
    FOLDERID_PublicDesktop,
    FOLDERID_PublicDocuments,
    FOLDERID_PublicDownloads,
    FOLDERID_PublicMusic,
    FOLDERID_PublicPictures,
    FOLDERID_PublicVideos,
    FOLDERID_RoamingAppData,
    FOLDERID_SavedGames,
    FOLDERID_SavedPictures,
    FOLDERID_SavedSearches,
    FOLDERID_Screenshots,
    FOLDERID_SkyDrive,
    FOLDERID_SkyDriveDocuments,
    FOLDERID_SkyDrivePictures,
    FOLDERID_UserProfiles,
    FOLDERID_Videos,
];

pub(super) fn fixed_places() -> Vec<PathBuf> {
    FIXED_PLACES.iter().filter_map(folder).collect()
}

/// Windows, and what is installed for every account.
pub(super) fn installed_places() -> Vec<PathBuf> {
    let Some(places) = locations() else {
        return PROGRAM_FOLDERS.iter().filter_map(folder).collect();
    };
    let shared = [places.windows, places.common];
    shared.into_iter().chain(places.programs).collect()
}

pub(super) fn own_files() -> Vec<PathBuf> {
    OWN_FILES.iter().filter_map(folder).collect()
}

pub(super) fn locations() -> Option<Locations> {
    use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
    let mut buf = vec![0u16; 32768];
    let len = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    let windows = PathBuf::from(OsString::from_wide(&buf[..len]));
    // Resolve the machine-wide ProgramData path from HKLM. Only the SystemDrive token is
    // needed on the default installation; derive that token from Windows itself.
    let system_root = windows.ancestors().last()?;
    let configured = open(
        HKEY_LOCAL_MACHINE,
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList",
        KEY_WOW64_64KEY,
    )
    .ok()
    .flatten()
    .and_then(|k| string(&k, "ProgramData"));
    let common = configured
        .as_deref()
        .and_then(|s| {
            if s.get(..13)
                .is_some_and(|p| p.eq_ignore_ascii_case(r"%SystemDrive%"))
            {
                let rest = s[13..].trim_start_matches(['\\', '/']);
                if rest.contains('%') {
                    return None;
                }
                Some(system_root.join(rest))
            } else if !s.contains('%') && Path::new(s).is_absolute() {
                Some(PathBuf::from(s))
            } else {
                None
            }
        })
        .filter(|p| local_volume(p))
        .unwrap_or_else(|| system_root.join("ProgramData"));
    Some(Locations {
        profile: folder(&FOLDERID_Profile),
        local: folder(&FOLDERID_LocalAppData)?,
        roaming: folder(&FOLDERID_RoamingAppData)?,
        low: folder(&FOLDERID_LocalAppDataLow),
        downloads: folder(&FOLDERID_Downloads),
        documents: folder(&FOLDERID_Documents),
        windows,
        common,
        programs: PROGRAM_FOLDERS.iter().filter_map(folder).collect(),
        personal: PERSONAL_FOLDERS.iter().filter_map(folder).collect(),
        own: own_files(),
    })
}

pub(super) fn user_temp() -> Option<PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::GetTempPathW;
    let mut buffer = vec![0u16; 32768];
    let size = unsafe { GetTempPathW(buffer.len() as u32, buffer.as_mut_ptr()) } as usize;
    if size == 0 || size >= buffer.len() {
        return None;
    }
    let path = PathBuf::from(OsString::from_wide(&buffer[..size]));
    // By its full name, TEMP is the usual folder that is already listed, or
    // a folder of its own that can be opened.
    local_volume(&path).then(|| crate::Core::platform::long_path(&path))
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(Some(0)).collect()
}

pub(crate) struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

pub(crate) fn open(parent: HKEY, path: &str, view: u32) -> Result<Option<Key>, ()> {
    open_key(parent, path, view).map_err(|_| ())
}

/// As `open`, keeping the Windows error code of a key that exists but
/// can't be opened, such as one this account may not read.
pub(crate) fn open_key(parent: HKEY, path: &str, view: u32) -> Result<Option<Key>, u32> {
    let mut handle = null_mut();
    let code =
        unsafe { RegOpenKeyExW(parent, wide(path).as_ptr(), 0, KEY_READ | view, &mut handle) };
    match code {
        ERROR_SUCCESS => Ok(Some(Key(handle))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        code => Err(code),
    }
}

pub(crate) fn string(key: &Key, name: &str) -> Option<String> {
    inventory_string(key, name).ok().flatten()
}

/// Whether a number that stands for yes or no is there and says yes.
pub(crate) fn switched_on(key: &Key, name: &str) -> bool {
    let name = wide(name);
    let mut value = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    let code = unsafe {
        RegGetValueW(
            key.0,
            null(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut bytes,
        )
    };
    code == ERROR_SUCCESS && value != 0
}

// Missing optional fields are common. A present field that we cannot read
// must not be interpreted as evidence that an application is uninstalled.
pub(crate) fn inventory_string(key: &Key, name: &str) -> Result<Option<String>, ()> {
    let name = wide(name);
    let mut bytes = 0;
    let flags = RRF_NOEXPAND | RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let code = unsafe {
        RegGetValueW(
            key.0,
            null(),
            name.as_ptr(),
            flags,
            null_mut(),
            null_mut(),
            &mut bytes,
        )
    };
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if code != ERROR_SUCCESS || bytes == 0 || bytes > 65_536 || !bytes.is_multiple_of(2) {
        return Err(());
    }
    let mut buffer = vec![0u16; bytes as usize / 2];
    let code = unsafe {
        RegGetValueW(
            key.0,
            null(),
            name.as_ptr(),
            flags,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if code != ERROR_SUCCESS || !bytes.is_multiple_of(2) {
        return Err(());
    }
    let value = buffer.get(..bytes as usize / 2).ok_or(())?;
    let len = value.iter().position(|v| *v == 0).ok_or(())?;
    if value[len..].iter().any(|&unit| unit != 0) {
        return Err(());
    }
    String::from_utf16(&value[..len]).map(Some).map_err(|_| ())
}

/// The folder as its name is written on the drive. Steam registers its own
/// in small letters.
fn as_written(path: PathBuf) -> PathBuf {
    // Without a link or junction anywhere in the path, looking the name up
    // can't lead anywhere else.
    let Some(_guards) = hold(&path) else {
        return path;
    };
    let written = path.canonicalize().ok().and_then(|found| {
        let name = found.to_str()?.strip_prefix(r"\\?\")?;
        same_path(Path::new(name), &path).then(|| PathBuf::from(name))
    });
    written.unwrap_or(path)
}

/// The folder that Steam registered for this account.
pub(crate) fn steam_folder() -> Option<PathBuf> {
    let key = open(HKEY_CURRENT_USER, r"Software\Valve\Steam", 0)
        .ok()
        .flatten()?;
    let path = string(&key, "SteamPath")?;
    Some(as_written(crate::Core::platform::long_path(Path::new(
        &path,
    ))))
}

pub(super) fn steam_root(loc: &Locations) -> Option<PathBuf> {
    steam_folder()
        .into_iter()
        .chain(loc.programs.iter().map(|p| p.join("Steam")))
        .find(|p| hold(&p.join("steamapps")).is_some())
}

#[derive(PartialEq, Eq)]
struct KeyInfo {
    subkeys: u32,
    longest: u32,
    changed: u64,
}

fn key_info(key: &Key) -> Result<KeyInfo, ()> {
    let mut count = 0;
    let mut longest = 0;
    let mut changed = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let status = unsafe {
        RegQueryInfoKeyW(
            key.0,
            null_mut(),
            null_mut(),
            null(),
            &mut count,
            &mut longest,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
            &mut changed,
        )
    };
    if status != ERROR_SUCCESS || longest as usize >= MAX_KEY_BUFFER {
        return Err(());
    }
    Ok(KeyInfo {
        subkeys: count,
        longest,
        changed: (u64::from(changed.dwHighDateTime) << 32) | u64::from(changed.dwLowDateTime),
    })
}

const MAX_KEY_BUFFER: usize = 32_768;

pub(crate) fn subkey_name(
    root: &Key,
    index: u32,
    buf: &mut Vec<u16>,
) -> Result<Option<String>, ()> {
    loop {
        let mut len = buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                root.0,
                index,
                buf.as_mut_ptr(),
                &mut len,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        };
        match status {
            ERROR_NO_MORE_ITEMS => return Ok(None),
            // RegEnumKeyExW need not return the required size on this error.
            // Grow our reusable buffer and retry the *same* index.
            ERROR_MORE_DATA if buf.len() < MAX_KEY_BUFFER => {
                buf.resize((buf.len() * 2).clamp(2, MAX_KEY_BUFFER), 0);
            }
            ERROR_SUCCESS if len > 0 && (len as usize) < buf.len() => {
                let name = String::from_utf16(&buf[..len as usize]).map_err(|_| ())?;
                if name.contains(['\0', '\\']) {
                    return Err(());
                }
                return Ok(Some(name));
            }
            _ => return Err(()),
        }
    }
}

fn collect_uninstall_names(
    root: &Key,
    view: u32,
    stop: &AtomicBool,
    installed: &mut InstalledApps,
) -> Result<(), ()> {
    let before = key_info(root)?;
    let mut buf = vec![0; before.longest as usize + 1];
    for index in 0..before.subkeys {
        if cancelled(stop) {
            return Err(());
        }
        let subkey = match subkey_name(root, index, &mut buf) {
            Ok(Some(name)) => name,
            Ok(None) => return Err(()), // Removed during enumeration.
            Err(()) => {
                installed.partial = true;
                continue;
            }
        };
        let key = open(root.0, &subkey, view).ok().flatten();
        installed.record(&subkey, |field| {
            inventory_string(key.as_ref().ok_or(())?, field)
        });
    }
    if cancelled(stop) || key_info(root)? != before {
        return Err(());
    }
    Ok(())
}

/// The apps in Windows' lists of installed apps.
pub(super) fn registered_names(loc: &Locations, stop: &AtomicBool) -> Option<InstalledApps> {
    // Missing shell-folder paths leave gaps in both installation detection
    // and redirected personal-folder protection. Flag these results for explicit review.
    let mut installed = InstalledApps {
        partial: loc.programs.len() != PROGRAM_FOLDERS.len()
            || loc.personal.len() != PERSONAL_FOLDERS.len()
            || loc.downloads.is_none(),
        ..Default::default()
    };
    installed.add_tokens(loc);
    for (token, id) in [
        ("PROGRAMFILES", &FOLDERID_ProgramFiles),
        ("PROGRAMW6432", &FOLDERID_ProgramFiles),
        ("PROGRAMFILES(X86)", &FOLDERID_ProgramFilesX86),
    ] {
        if let Some(path) = folder(id) {
            installed.tokens.push((token, path));
        }
    }
    let mut machine = false;
    for (hive, view) in [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, 0),
    ] {
        if cancelled(stop) {
            return None;
        }
        let root = match open(
            hive,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
            view,
        ) {
            Ok(Some(root)) => root,
            Ok(None) => continue, // An unused view need not have an Uninstall key.
            Err(()) => {
                installed.partial = true;
                continue;
            }
        };
        if collect_uninstall_names(&root, view, stop, &mut installed).is_err() {
            // Retain the subset already read and still consult the other views.
            installed.partial = true;
        }
        if hive == HKEY_LOCAL_MACHINE && !installed.names.is_empty() {
            machine = true;
        }
    }
    installed.partial |= !machine;
    Some(installed)
}

/// Those, and what is in the folders for programs.
pub(super) fn installed_names(
    loc: &Locations,
    stop: &AtomicBool,
    access: Discovery,
) -> Option<InstalledApps> {
    let mut installed = registered_names(loc, stop)?;
    let programs = loc.local.join("Programs");
    let packages = loc.local.join("Packages");
    for root in loc.programs.iter().chain([&programs, &packages]) {
        if cancelled(stop) {
            return None;
        }
        // A name alone is enough to exclude. Do not descend into individual
        // applications or follow links in these supplemental install locations.
        if let Err(e) = access.collect_program_names(root, root == &packages, stop, &mut installed)
        {
            let optional = root == &programs || root == &packages;
            if !optional || e.kind() != std::io::ErrorKind::NotFound {
                installed.partial = true;
            }
        }
    }
    (!cancelled(stop)).then_some(installed)
}

/// Snapshot executable names once per foreground scan. Never opens or terminates a process.
pub(super) fn mark_running(rows: &mut [Rule]) {
    let Ok(running) = crate::Core::platform::running() else {
        return;
    };
    let names = running.into_iter().map(|mut process| {
        process.name.make_ascii_lowercase();
        process.name
    });
    mark_running_names(rows, &names.collect());
}

fn mark_running_names(rows: &mut [Rule], names: &HashSet<String>) {
    for rule in rows {
        if !matches!(
            rule.group.as_str(),
            "Applications" | "Browsers" | DEVELOPERS | MODELS
        ) {
            continue;
        }
        // An AI model has the name of the app before its own.
        let label = rule
            .label
            .split_once(" — ")
            .map_or(&*rule.label, |(app, _)| app);
        let exe = match label {
            "Visual Studio Code" => "code.exe",
            "Visual Studio" => "devenv.exe",
            "Android Studio" => "studio64.exe",
            "IntelliJ IDEA" => "idea64.exe",
            "PyCharm" => "pycharm64.exe",
            "WebStorm" => "webstorm64.exe",
            "PhpStorm" => "phpstorm64.exe",
            "GoLand" => "goland64.exe",
            "Rider" => "rider64.exe",
            "CLion" => "clion64.exe",
            "RustRover" => "rustrover64.exe",
            "DataGrip" => "datagrip64.exe",
            "RubyMine" => "rubymine64.exe",
            "DataSpell" => "dataspell64.exe",
            "LM Studio" => "lm studio.exe",
            "GPT4All" => "chat.exe",
            "ComfyUI" => "comfyui.exe",
            "Docker Desktop" => "docker desktop.exe",
            "VSCodium" => "vscodium.exe",
            "Cursor" => "cursor.exe",
            "Windsurf" => "windsurf.exe",
            "Visual Studio Code Insiders" => "code-insiders.exe",
            _ => match programs::process(label) {
                Some(exe) => exe,
                None => continue,
            },
        };
        rule.running = names.contains(exe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_process_snapshot_preserves_session_warnings() {
        let mut rule = crate::Core::demo::findings()
            .into_iter()
            .find(|f| f.rule.group == "Applications")
            .unwrap()
            .rule;
        rule.action = crate::Core::catalog::Action::LauncherProfile;
        rule.detail = crate::Core::catalog::LAUNCHER_DETAIL.into();
        for (label, exe) in [
            ("Steam browser cache", "steam.exe"),
            ("Epic Games Launcher", "epicgameslauncher.exe"),
        ] {
            rule.label = label.into();
            mark_running_names(
                std::slice::from_mut(&mut rule),
                &HashSet::from([exe.to_owned()]),
            );
            assert!(rule.running && !rule.auto_selectable());
            assert_eq!(rule.detail, crate::Core::catalog::LAUNCHER_DETAIL);
            mark_running_names(std::slice::from_mut(&mut rule), &HashSet::new());
            assert!(!rule.running);
            assert_eq!(rule.detail, crate::Core::catalog::LAUNCHER_DETAIL);
        }
    }

    // Use read-only system keys. Tests never modify an uninstall record.
    #[test]
    fn a_folder_registered_in_small_letters_is_shown_as_it_is_written() {
        let temp = crate::Core::platform::long_path(&std::env::temp_dir());
        let folder = temp.join(format!("SpaceClarity Library {}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let shown = as_written(folder.clone());
        for registered in [
            folder.to_str().unwrap().to_lowercase(),
            folder.to_str().unwrap().replace('\\', "/"),
        ] {
            let path = crate::Core::platform::long_path(Path::new(&registered));
            assert_eq!(as_written(path).as_os_str(), shown.as_os_str());
        }
        assert_eq!(shown.file_name(), folder.file_name());
        fs::remove_dir(&folder).unwrap();
        // A folder that isn't there any more keeps its registered name.
        assert_eq!(as_written(folder.clone()).as_os_str(), folder.as_os_str());
    }

    #[test]
    fn native_registry_enumeration_retries_the_same_index_and_distinguishes_end() {
        let root = open(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            KEY_WOW64_64KEY,
        )
        .unwrap()
        .unwrap();
        let info = key_info(&root).unwrap();
        assert!(info.subkeys > 0 && info.longest > 0);
        let mut tiny = vec![0u16; 1];
        let first = subkey_name(&root, 0, &mut tiny).unwrap().unwrap();
        assert!(tiny.len() > 1);
        let mut sized = vec![0u16; info.longest as usize + 1];
        assert_eq!(subkey_name(&root, 0, &mut sized).unwrap(), Some(first));
        assert_eq!(subkey_name(&root, info.subkeys, &mut sized).unwrap(), None);
        assert!(
            collect_uninstall_names(
                &root,
                KEY_WOW64_64KEY,
                &AtomicBool::new(true),
                &mut InstalledApps::default()
            )
            .is_err()
        );
    }

    #[test]
    fn native_registry_reads_distinguish_missing_values_from_wrong_types() {
        let root = open(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            KEY_WOW64_64KEY,
        )
        .unwrap()
        .unwrap();
        assert!(inventory_string(&root, "ProductName").unwrap().is_some());
        assert_eq!(
            inventory_string(&root, "SpaceClarity test missing field").unwrap(),
            None
        );
        // Windows 10+ stores this value as a DWORD. It cannot be a label.
        assert!(inventory_string(&root, "CurrentMajorVersionNumber").is_err());
    }
}
