//! What stays where it is when somebody chooses files and folders by hand:
//! Windows, installed programs, this program, the folders that Windows has a
//! name for, and what Settings leaves out of scans. Paths are text here, as a
//! map has them.
use super::*;

/// What Windows keeps at the top of a drive, besides names that begin with a
/// dollar sign. Installed programs and an older Windows can be on any drive.
const TOP: [&str; 21] = [
    "boot",
    "bootmgr",
    "bootnxt",
    "bootsect.bak",
    "config.msi",
    "documents and settings",
    "dumpstack.log",
    "dumpstack.log.tmp",
    "efi",
    "hiberfil.sys",
    "msocache",
    "pagefile.sys",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "swapfile.sys",
    "system volume information",
    "windows",
    "windows.old",
    "windowsapps",
];

/// Folders with these names belong to apps and games.
const OWNED: [&str; 11] = [
    "appdata",
    "ea games",
    "epic games",
    "games",
    "gog galaxy",
    "gog games",
    "riot games",
    "steamapps",
    "ubisoft games",
    "wpsystem",
    "xboxgames",
];

pub(crate) struct Guarded {
    /// Everything in these stays.
    whole: Vec<String>,
    /// What is in these can go, but not the folder itself.
    places: Vec<String>,
}

/// One spelling for a path, whatever its separators and capitals are.
fn key(path: &str) -> String {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let path = path.replace('/', "\\").to_lowercase();
    path.trim_end_matches('\\').to_owned()
}

/// Whether a path is this folder, or is in it.
fn inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

impl Guarded {
    /// With the access of the signed-in user, whose folders these are.
    pub(crate) fn new() -> Self {
        #[cfg(windows)]
        let (mut whole, places) = (system::installed_places(), system::fixed_places());
        #[cfg(not(windows))]
        let (mut whole, places) = (Vec::new(), Vec::new());
        let program = std::env::current_exe().and_then(|exe| exe.canonicalize());
        whole.extend(program.ok().and_then(|exe| Some(exe.parent()?.to_owned())));
        whole.extend(crate::Core::storage::app_dir().ok());
        let scope = crate::Core::storage::report_scope().unwrap_or_default();
        whole.extend(scope.left_out().folders().iter().cloned());
        Self::of(&whole, &places)
    }

    pub(crate) fn of(whole: &[PathBuf], places: &[PathBuf]) -> Self {
        let keys = |paths: &[PathBuf]| {
            let keys = paths.iter().map(|path| key(&path.to_string_lossy()));
            keys.filter(|key| !key.is_empty()).collect()
        };
        Self {
            whole: keys(whole),
            places: keys(places),
        }
    }

    /// Whether this file or folder has to stay, or something in the folder.
    pub(crate) fn keep(&self, path: &str, folder: bool) -> bool {
        let path = key(path);
        if let Some((_, below)) = path.split_once(':') {
            let first = below.trim_start_matches('\\').split('\\').next();
            let first = first.unwrap_or_default();
            if first.is_empty() || first.starts_with('$') || TOP.contains(&first) {
                return true;
            }
        } else if path.is_empty() {
            return true;
        }
        self.whole.iter().any(|place| inside(&path, place))
            || (folder && (self.whole.iter().chain(&self.places)).any(|place| inside(place, &path)))
    }
}

/// Whether an app or a game may need this.
pub(crate) fn owned(path: &str) -> bool {
    key(path).split('\\').any(|name| OWNED.contains(&name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_programs_and_their_folders_stay() {
        let whole = [r"C:\Windows", r"E:\Apps\SpaceClarity"].map(PathBuf::from);
        let places = [r"C:\Users\Demo", r"C:\Users\Demo\Documents", r"D:\Photos"];
        let guarded = Guarded::of(&whole, &places.map(PathBuf::from));
        for path in [
            r"C:\",
            "c:",
            r"C:\Windows\explorer.exe",
            r"c:/windows/System32/x.dll",
            r"\\?\C:\WINDOWS\Temp\a",
            r"D:\Program Files (x86)\Old\big.pak",
            r"D:\$Recycle.Bin\S-1\$R1.mkv",
            r"C:\pagefile.sys",
            r"C:\DumpStack.log.tmp",
            r"E:\Apps\SpaceClarity\Data\x.axn2",
            "",
        ] {
            assert!(guarded.keep(path, false), "{path}");
            assert!(guarded.keep(path, true), "{path}");
        }
        // The folders themselves stay, and so do the ones that they are in.
        for path in [
            r"C:\Users",
            r"C:\Users\Demo\",
            r"c:\users\demo\DOCUMENTS",
            r"D:\Photos",
            r"E:\Apps",
        ] {
            assert!(guarded.keep(path, true), "{path}");
        }
        for path in [
            r"C:\Users\Demo\Documents\Old",
            r"C:\Users\Demo\AppData\Local\Game",
            r"C:\Windows tips",
            r"D:\Photos\2019",
            r"D:\Backup\Windows",
            r"E:\Apps\SpaceClarity 2",
        ] {
            assert!(!guarded.keep(path, true), "{path}");
            assert!(!guarded.keep(path, false), "{path}");
        }
        assert!(!guarded.keep("/home/someone/file", false));
    }

    #[test]
    fn apps_and_games_are_known_by_the_folders_they_use() {
        assert!(owned(r"C:\Users\Demo\AppData\Roaming\Tool\big.db"));
        assert!(owned(r"D:/SteamLibrary/steamapps/common/Game/a.pak"));
        assert!(!owned(r"D:\Videos\steamapps clip.mp4"));
        assert!(!owned(r"C:\Users\Demo\Downloads\setup.exe"));
    }
}
