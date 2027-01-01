//! What a file is for. Windows, programs and games have folders of their own,
//! and everything in there belongs to them. Anywhere else, the type of the
//! file decides. Only the path is looked at.
use super::kinds::{Kind, kind_of};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum Purpose {
    Games,
    Videos,
    Photos,
    Music,
    Documents,
    Apps,
    System,
    Other,
}

impl Purpose {
    pub(crate) const ALL: [Self; 8] = [
        Self::Games,
        Self::Videos,
        Self::Photos,
        Self::Music,
        Self::Documents,
        Self::Apps,
        Self::System,
        Self::Other,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Games => "Games",
            Self::Videos => "Videos",
            Self::Photos => "Photos",
            Self::Music => "Music",
            Self::Documents => "Documents",
            Self::Apps => "Apps",
            Self::System => "System",
            Self::Other => "Other",
        }
    }

    /// What a file is for that isn't in a folder of Windows, an app or a game.
    fn of_type(kind: Kind) -> Self {
        match kind {
            Kind::Game => Self::Games,
            Kind::Video => Self::Videos,
            Kind::Picture => Self::Photos,
            Kind::Music => Self::Music,
            Kind::Document => Self::Documents,
            Kind::Program => Self::Apps,
            Kind::System => Self::System,
            Kind::Archive
            | Kind::DiskImage
            | Kind::Development
            | Kind::Data
            | Kind::Temporary
            | Kind::Other => Self::Other,
        }
    }
}

/// Folders of Windows, directly on a drive. Another Windows can be on any.
const WINDOWS: [&str; 14] = [
    "windows",
    "windows.old",
    "$windows.~bt",
    "$windows.~ws",
    "$winreagent",
    "$sysreset",
    "$getcurrent",
    "boot",
    "config.msi",
    "efi",
    "esd",
    "perflogs",
    "recovery",
    "system volume information",
];

/// Folders of programs, directly on a drive.
const PROGRAMS: [&str; 5] = [
    "program files",
    "program files (x86)",
    "program files (arm)",
    "programdata",
    "msocache",
];

/// Folders where apps keep their own files, wherever they are.
const APPS: [&str; 3] = ["appdata", "windowsapps", "wpsystem"];

/// Folders of launchers and games, wherever they are. The last ones are large
/// games that are usually among the programs.
const GAMES: [&str; 27] = [
    "games",
    "steamapps",
    "steamlibrary",
    "epic games",
    "xboxgames",
    "modifiablewindowsapps",
    "gog games",
    "ea games",
    "origin games",
    "riot games",
    "ubisoft games",
    "rockstar games",
    "amazon games",
    "my games",
    "saved games",
    ".minecraft",
    "battlestate games",
    "call of duty",
    "diablo iii",
    "diablo iv",
    "genshin impact",
    "hearthstone",
    "overwatch",
    "roblox",
    "starcitizen",
    "starcraft ii",
    "world of warcraft",
];

/// Browsers and many other apps have small files of the same types as games.
const GAME_DATA: u64 = 64 << 20;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Windows,
    Games,
    Apps,
    /// Files that were deleted. What they were doesn't matter any more.
    Bin,
    Own,
}

/// Whose folder a file is in.
fn place(path: &str) -> Place {
    let known = |names: &[&str], name: &str| names.iter().any(|own| name.eq_ignore_ascii_case(own));
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    let mut folders = path.split(['\\', '/']).filter(|name| !name.is_empty());
    // The last one is the file itself.
    folders.next_back();
    let drive = path.as_bytes().get(1) == Some(&b':');
    if drive {
        folders.next();
    }
    let mut found = Place::Own;
    let mut accounts = false;
    for (depth, name) in folders.enumerate() {
        if depth == 0 && drive {
            if known(&WINDOWS, name) {
                return Place::Windows;
            }
            if name.eq_ignore_ascii_case("$recycle.bin") {
                return Place::Bin;
            }
            if known(&PROGRAMS, name) {
                found = Place::Apps;
                continue;
            }
            accounts = name.eq_ignore_ascii_case("users");
        }
        // A game is often in the folder of an app, such as Steam's.
        if known(&GAMES, name) {
            return Place::Games;
        }
        // Many tools have a folder like `.nuget` beside the account's own ones.
        if known(&APPS, name) || (accounts && depth == 2 && name.starts_with('.')) {
            found = Place::Apps;
        }
    }
    found
}

/// What a file of this type is for.
pub(super) fn purpose(path: &str, bytes: u64, kind: Kind) -> Purpose {
    if kind == Kind::System {
        return Purpose::System;
    }
    match place(path) {
        Place::Windows => Purpose::System,
        Place::Games => Purpose::Games,
        Place::Apps if kind == Kind::Game && bytes >= GAME_DATA => Purpose::Games,
        Place::Apps => Purpose::Apps,
        Place::Bin => Purpose::Other,
        Place::Own => Purpose::of_type(kind),
    }
}

/// What a single file on the drive or in the folder `root` is for.
pub(crate) fn purpose_of(root: &str, path: &str, bytes: u64) -> Purpose {
    purpose(path, bytes, kind_of(root, path, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_comes_before_the_type() {
        for (path, bytes, expected) in [
            (r"C:\Users\Me\Videos\Trip.mp4", 9, Purpose::Videos),
            (r"C:\Users\Me\Pictures\Lake.HEIC", 9, Purpose::Photos),
            (r"D:\Music\Song.flac", 9, Purpose::Music),
            (r"D:\Work\Plan.docx", 9, Purpose::Documents),
            (r"C:\Users\Me\Downloads\Setup.exe", 9, Purpose::Apps),
            (r"C:\Users\Me\Downloads\Archive.zip", 9, Purpose::Other),
            (r"C:\Users\Me\Projects\tool\main.rs", 9, Purpose::Other),
            (r"C:\Windows\Media\Alarm01.wav", 9, Purpose::System),
            (r"c:/windows/Web/Wallpaper/img0.jpg", 9, Purpose::System),
            (r"D:\Windows.old\Users\Me\Trip.mp4", 9, Purpose::System),
            (r"C:\pagefile.sys", 9, Purpose::System),
            (r"C:\Program Files\Editor\sample.mp4", 9, Purpose::Apps),
            (r"C:\ProgramData\Tool\manual.pdf", 9, Purpose::Apps),
            (
                r"C:\Users\Me\AppData\Local\Chat\image.png",
                9,
                Purpose::Apps,
            ),
            (
                r"C:\Program Files (x86)\Steam\steam.exe",
                9,
                Purpose::Apps,
            ),
            (
                r"C:\Program Files (x86)\Steam\steamapps\common\Race\race.exe",
                9,
                Purpose::Games,
            ),
            (r"E:\XboxGames\Race\Content\intro.mp4", 9, Purpose::Games),
            (r"C:\Program Files\Epic Games\a.dll", 9, Purpose::Games),
            (
                r"C:\Users\Me\AppData\Roaming\.minecraft\saves\level.dat",
                9,
                Purpose::Games,
            ),
            (r"C:\Users\Me\Saved Games\slot1.sav", 9, Purpose::Games),
            (
                r"C:\Program Files (x86)\World of Warcraft\Data\data.001",
                9,
                Purpose::Games,
            ),
            (
                r"C:\Users\Me\.ollama\models\blobs\sha256-1a2b",
                9,
                Purpose::Apps,
            ),
            (r"C:\Users\Me\Code\tool\.git\1.pack", 9, Purpose::Other),
            (r"D:\Backup\.hidden\Trip.mp4", 9, Purpose::Videos),
            (r"E:\Old disk\level.vpk", 9, Purpose::Games),
            (r"C:\$Recycle.Bin\S-1-5\$RA1B2C3.mp4", 9, Purpose::Other),
            (r"\\?\C:\Windows\explorer.exe", 9, Purpose::System),
            // Only directly on the drive, these belong to Windows.
            (r"D:\Backup\Windows\Trip.mp4", 9, Purpose::Videos),
            (r"D:\Backup\Recovery\Plan.pdf", 9, Purpose::Documents),
            // A file isn't a folder, whatever its name is.
            (r"D:\Games", 9, Purpose::Other),
            ("/home/me/Trip.mp4", 9, Purpose::Videos),
            ("", 9, Purpose::Other),
        ] {
            assert_eq!(purpose_of(r"C:\", path, bytes), expected, "{path}");
        }
        // Browsers have small files of this type, and games have large ones.
        let pack = r"C:\Program Files\Something\resources.pak";
        assert_eq!(purpose_of(r"C:\", pack, GAME_DATA - 1), Purpose::Apps);
        assert_eq!(purpose_of(r"C:\", pack, GAME_DATA), Purpose::Games);
    }

    #[test]
    fn purposes_are_listed_in_the_order_of_their_numbers() {
        for (number, purpose) in Purpose::ALL.into_iter().enumerate() {
            assert_eq!(purpose as usize, number);
        }
        for names in [&WINDOWS[..], &PROGRAMS, &APPS, &GAMES] {
            assert!(names.iter().all(|name| *name == name.to_lowercase()));
        }
    }
}
