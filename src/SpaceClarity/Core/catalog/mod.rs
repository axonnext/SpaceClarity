//! Read-only discovery. Only programme-defined actions can be produced by this catalogue.
use std::collections::HashSet;
use std::fs::{self, Metadata};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

mod access;
#[cfg(windows)]
pub(crate) use access::with_own_access;
pub(crate) use access::{
    ThreadAccess, thread_access, user_access_active, user_access_available, with_user_access,
};
mod developer;
pub(crate) mod guarded;
pub(crate) use developer::prune_docker_cache;
mod custom;
mod models;
pub(crate) use custom::{
    CleanupRule, LeftOut, MAX_LEFT_OUT, ScanScope, accepts_custom, valid_rule_folder,
};
pub(crate) const MODELS: &str = "AI models";
const TEMPORARY: &str = "Temporary";
pub(crate) const CUSTOM: &str = "Your rules";
mod look;
mod programs;
mod projects;
#[cfg(windows)]
pub(crate) use projects::standard_project_folder;
pub(crate) use projects::{
    accepts_project_file, all_or_nothing, enters_folder, goes_first, makes_read_only,
    removes_folder, valid_project_folder,
};
pub(crate) const PROJECTS: &str = "Project build files";
pub(crate) const DEVELOPERS: &str = "Developer caches";
pub(crate) mod steam;
#[cfg(windows)]
pub(crate) mod system;

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Action {
    Tree,
    /// Fixed Windows locations. Only explicitly reviewed regular files may be removed.
    SystemTree,
    /// Rebuildable cache trees eligible for the read-only cache setting.
    Cache,
    /// Whole Steam or Epic browser profiles include cookies and saved sessions.
    LauncherProfile,
    /// Individual system crash dump, subject to the same review as Windows folders.
    File,
    Installer,
    LargeDownload,
    /// An old, unmatched AppData folder. Always requires manual review.
    Leftover,
    /// Files in a personal folder that match one of the person's own rules.
    /// They always go to the Recycle Bin.
    OwnFiles,
    /// Informational rows without a live inventory never authorise removal.
    InspectOnly,
    RecycleBin,
    Steam(u32),
    WindowsOld,
    Hibernate,
    DockerCache,
}

impl Action {
    pub fn is_download(self) -> bool {
        matches!(self, Self::Installer | Self::LargeDownload)
    }

    pub fn can_recycle(self) -> bool {
        self.is_download() || matches!(self, Self::Leftover | Self::OwnFiles)
    }

    /// Whether this goes to the Recycle Bin, with the choice from Settings.
    pub fn recycles(self, setting: bool) -> bool {
        self == Self::OwnFiles || (setting && self.can_recycle())
    }

    pub fn inspect_only(self) -> bool {
        self == Self::InspectOnly
    }

    pub fn windows_cleanup(self) -> bool {
        matches!(self, Self::SystemTree | Self::File)
    }

    pub fn needs_review(self) -> bool {
        self.inspect_only()
            || self.windows_cleanup()
            || self.can_recycle()
            || matches!(
                self,
                Self::Steam(_)
                    | Self::DockerCache
                    | Self::Hibernate
                    | Self::WindowsOld
                    | Self::RecycleBin
                    | Self::LauncherProfile
            )
    }

    pub fn directory(self) -> bool {
        matches!(
            self,
            Self::Tree
                | Self::SystemTree
                | Self::Cache
                | Self::Leftover
                | Self::LauncherProfile
                | Self::OwnFiles
        )
    }

    pub fn removes_files(self) -> bool {
        !self.inspect_only() && (self.directory() || self.is_download() || self == Self::File)
    }
}

/// Groups whose item labels are names found on disk or in a Steam manifest.
/// A saved report keeps the group, so it identifies these names after a scan.
const LITERAL_GROUPS: [&str; 8] = [
    CUSTOM,
    MODELS,
    PROJECTS,
    "Old installers",
    "Large downloads",
    "Leftover app folders",
    "Unverified app folders",
    "Steam games",
];

pub(crate) fn literal_group(group: &str) -> bool {
    LITERAL_GROUPS.contains(&group)
}

/// A literal name is never looked up as interface text, even if it matches a
/// translated label. Characters that could hide or reorder it are made visible.
pub(crate) fn display_label(label: &str, literal: bool) -> String {
    if literal {
        crate::Core::spacemap::safe_display(label)
    } else {
        crate::Core::localise::t(label)
    }
}

#[derive(Clone, Debug)]
pub struct Rule {
    pub id: String,
    pub label: String,
    pub detail: String,
    /// Snapshot for the review screen. Never authorises an operation.
    pub running: bool,
    pub path: PathBuf,
    pub action: Action,
    pub group: String,
    pub default_selected: bool,
    pub min_age_days: u64,
    pub min_bytes: u64,
    pub reach: Reach,
}

/// What an entry covers in its folder, apart from what its kind says.
#[derive(Clone, Debug, Default)]
pub struct Reach {
    /// The only files that it is for, if their names don't tell.
    pub files: Vec<PathBuf>,
    /// One of Your Rules can include the folders inside.
    pub subfolders: bool,
    /// Folders inside that Settings leaves out.
    pub without: Vec<PathBuf>,
}

impl Rule {
    /// Whether it only goes as a whole, with this folder inside.
    fn whole_with(&self, folder: &Path) -> bool {
        !self.action.removes_files()
            || matches!(self.action, Action::Leftover | Action::LauncherProfile)
            || all_or_nothing(self)
            || self.reach.files.iter().any(|file| underneath(file, folder))
    }
}

/// Take what Settings leaves out of scans off the list.
fn leave_out(rules: &mut Vec<Rule>, folders: &[PathBuf]) {
    rules.retain_mut(|rule| {
        // The Recycle Bin isn't in one place.
        rule.path.as_os_str().is_empty()
            || folders.iter().all(|folder| {
                if underneath(&rule.path, folder) {
                    return false;
                }
                if !underneath(folder, &rule.path) {
                    return true;
                }
                let part = !rule.whole_with(folder);
                if part {
                    rule.reach.without.push(folder.clone());
                }
                part
            })
    });
}

/// The catalogue and cleanup engine share the same target definitions.
/// Absolute base directories come only from live Windows discovery.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowsTarget {
    Updates,
    Delivery,
    Temp,
    Minidumps,
    MemoryDump,
    Archived,
    Queued,
}

impl WindowsTarget {
    pub(crate) const ALL: [Self; 7] = [
        Self::Updates,
        Self::Delivery,
        Self::Temp,
        Self::Minidumps,
        Self::MemoryDump,
        Self::Archived,
        Self::Queued,
    ];

    pub(crate) fn spec(self) -> (&'static str, &'static str, &'static str, u64, Action) {
        // The Update Agent can report an idle installer during a download.
        // Protect recent payloads independently of the live busy/reboot check.
        const UPDATE: &str = "Older than one day. Windows may download these files again.";
        const DUMP: &str = "Deleting dumps removes information used to diagnose crashes.";
        match self {
            Self::Updates => (
                "Downloaded Windows updates",
                "SoftwareDistribution/Download",
                UPDATE,
                1,
                Action::SystemTree,
            ),
            Self::Delivery => (
                "Delivery Optimization cache",
                "ServiceProfiles/NetworkService/AppData/Local/Microsoft/Windows/DeliveryOptimization/Cache",
                UPDATE,
                1,
                Action::SystemTree,
            ),
            Self::Temp => (
                "Windows temporary files",
                "Temp",
                "Temporary files older than one day.",
                1,
                Action::SystemTree,
            ),
            Self::Minidumps => ("System minidumps", "Minidump", DUMP, 0, Action::SystemTree),
            Self::MemoryDump => ("System crash dump", "MEMORY.DMP", DUMP, 0, Action::File),
            Self::Archived => (
                "Archived error reports",
                "Microsoft/Windows/WER/ReportArchive",
                "Deletes archived Windows error reports.",
                0,
                Action::SystemTree,
            ),
            Self::Queued => (
                "Queued error reports",
                "Microsoft/Windows/WER/ReportQueue",
                "Deletes pending reports before Windows can send them.",
                0,
                Action::SystemTree,
            ),
        }
    }

    pub(crate) fn accepts(self, root: &Path, path: &Path) -> bool {
        match self {
            Self::MemoryDump => path == root,
            _ => path.strip_prefix(root).is_ok_and(|rel| {
                !rel.as_os_str().is_empty()
                    && rel
                        .components()
                        .all(|p| matches!(p, std::path::Component::Normal(_)))
            }),
        }
    }
}

impl Rule {
    /// Shape check in addition to exact live rule, root and file identity checks.
    pub(crate) fn windows_target(&self) -> Option<WindowsTarget> {
        if !self.action.windows_cleanup() || self.group != "Windows leftovers" {
            return None;
        }
        WindowsTarget::ALL.into_iter().find(|target| {
            let (label, rel, _, age, action) = target.spec();
            self.label == label
                && self.path.ends_with(rel)
                && self.action == action
                && self.min_age_days == age
        })
    }

    pub(crate) fn leftover_target(&self) -> bool {
        self.action == Action::Leftover
            && matches!(
                self.group.as_str(),
                "Leftover app folders" | "Unverified app folders"
            )
            && !self.default_selected
            && self.min_age_days == LEFTOVER_DAYS
            && self.min_bytes == LEFTOVER_BYTES
            && self.path.file_name().and_then(|s| s.to_str()) == Some(self.label.as_str())
    }

    /// The label is a name found on disk or in a Steam manifest, not interface text.
    pub fn literal_label(&self) -> bool {
        matches!(self.group.as_str(), PROJECTS | MODELS | CUSTOM)
            || matches!(
                self.action,
                Action::Installer | Action::LargeDownload | Action::Leftover | Action::Steam(_)
            )
    }

    /// The label as the interface shows it. Never use it to locate anything:
    /// every filesystem operation uses `path`.
    pub fn display_label(&self) -> String {
        display_label(&self.label, self.literal_label())
    }

    pub fn requires_review(&self) -> bool {
        self.action.needs_review()
            || matches!(
                self.group.as_str(),
                "Windows leftovers" | PROJECTS | DEVELOPERS | MODELS | CUSTOM
            )
    }

    /// Low-risk defaults eligible for automated plans. The cleanup viewer
    /// handles the reviewed Recycle Bin inventory separately.
    pub fn auto_selectable(&self) -> bool {
        self.default_selected && !self.requires_review() && self.action.removes_files()
    }

    #[cfg(test)]
    pub fn weekly(&self) -> bool {
        self.auto_selectable()
            && matches!(
                self.group.as_str(),
                "Temporary" | "Browsers" | "Applications" | "Crash reports"
            )
    }
}

pub(crate) const LAUNCHER_DETAIL: &str = "Clears the entire launcher browser cache, including cookies and saved sessions. You may need to sign in again.";
const MIB: u64 = 1024 * 1024;
const DAY: u64 = 86_400;
const LEFTOVER_DAYS: u64 = 90;
const LEFTOVER_BYTES: u64 = 50 * MIB;
const INSTALLER_DAYS: u64 = 7;
const DOWNLOAD_DAYS: u64 = 30;
const LARGE_DOWNLOAD: u64 = 250 * MIB;
// Exact disposable leaves only. A Chromium profile also contains passwords,
// offline application data, signed-in sessions and extension storage.
const CACHE_NAMES: [&str; 3] = ["Cache", "Code Cache", "GPUCache"];
const GRAPHICS_NAMES: [&str; 7] = [
    "ShaderCache",
    "GrShaderCache",
    "GraphiteDawnCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GPUPersistentCache",
];

fn web_leaf(name: &str) -> bool {
    CACHE_NAMES
        .into_iter()
        .chain(GRAPHICS_NAMES)
        .any(|part| name.eq_ignore_ascii_case(part))
}

fn private_web_data(name: &str) -> bool {
    [
        "Local Storage",
        "Session Storage",
        "IndexedDB",
        "Network",
        "Service Worker",
        "File System",
        "Saved Games",
        "Saves",
        "Storage",
        "Extensions",
        "Accounts",
        "Cookies",
        "Login Data",
        "User Data Backup",
        "Saved",
        "SaveGames",
        "Game Data",
        "Downloads",
        "Documents",
        "Archive",
        "Archives",
        "Backup",
        "Backups",
    ]
    .iter()
    .any(|protected| name.eq_ignore_ascii_case(protected))
}

/// Browser test runs can leave a real profile under a project or package
/// store. Keep its data and SQLite sidecars even inside an eligible cache.
fn browser_profile_component(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let base = ["-journal", "-shm", "-wal"]
        .into_iter()
        .find_map(|suffix| lower.strip_suffix(suffix))
        .unwrap_or(&lower);
    matches!(
        base,
        "user data"
            | "user-data"
            | "profiles"
            | "default"
            | "guest profile"
            | "session storage"
            | "local storage"
            | "indexeddb"
            | "cookies"
            | "history"
            | "login data"
            | "web data"
            | "favicons"
            | "bookmarks"
            | "bookmarks.bak"
            | "local state"
            | "cookies.sqlite"
            | "places.sqlite"
            | "favicons.sqlite"
            | "formhistory.sqlite"
            | "logins.json"
            | "key4.db"
            | "sessionstore.jsonlz4"
            | "sessionstore-backups"
    ) || base
        .strip_prefix("profile ")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn chromium_profile(path: &Path) -> bool {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
    matches!(name, "Default" | "Guest Profile")
        || name
            .strip_prefix("Profile ")
            .is_some_and(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()))
}

struct Locations {
    local: PathBuf,
    roaming: PathBuf,
    low: Option<PathBuf>,
    downloads: Option<PathBuf>,
    documents: Option<PathBuf>,
    windows: PathBuf,
    common: PathBuf,
    programs: Vec<PathBuf>,
    personal: Vec<PathBuf>,
    /// Desktop, Documents, Downloads, Music, Pictures and Videos.
    own: Vec<PathBuf>,
    profile: Option<PathBuf>,
}

impl Locations {
    /// Whether people keep their own files in this folder.
    fn own_folder(&self, folder: &Path) -> bool {
        self.own.iter().any(|own| underneath(folder, own))
    }
}

fn cancelled(flag: &AtomicBool) -> bool {
    flag.load(Ordering::Relaxed)
}

fn is_link(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn is_system(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 4 != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

// Check the namespace before touching the filesystem. Redirected shell folders and Steam
// library paths may refer to a network share; discovery is confined to local volumes.
pub(crate) fn local_volume(path: &Path) -> bool {
    if !crate::Core::engine::fs_guard::regular_absolute(path) {
        return false;
    }
    #[cfg(windows)]
    {
        matches!(drive_type(path), Some(2 | 3 | 6))
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// What Windows says about the drive of a path. 1 is a drive that isn't there.
#[cfg(windows)]
fn drive_type(path: &Path) -> Option<u32> {
    use std::path::Prefix;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    let letter = match prefix.kind() {
        Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
        _ => return None,
    };
    if !letter.is_ascii_alphabetic() {
        return None;
    }
    let root = [u16::from(letter), 58, 92, 0];
    Some(unsafe { GetDriveTypeW(root.as_ptr()) })
}

/// Whether a folder from Settings was deleted, or is on a drive that isn't
/// connected. There is nothing to clean in it then.
fn absent(folder: &Path) -> bool {
    if local_volume(folder) {
        // Windows reports 21 for a drive without a disk in it.
        return fs::symlink_metadata(folder).is_err_and(|e| {
            e.kind() == std::io::ErrorKind::NotFound || (cfg!(windows) && e.raw_os_error() == Some(21))
        });
    }
    #[cfg(windows)]
    {
        crate::Core::engine::fs_guard::regular_absolute(folder) && drive_type(folder) == Some(1)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Whether a folder of this name belongs to OneDrive or Dropbox. What is
/// deleted there goes from every other device as well.
fn synced_folder(name: &str) -> bool {
    ["OneDrive", "Dropbox"].iter().any(|service| {
        name.get(..service.len()).is_some_and(|start| {
            // Work accounts have their own, such as OneDrive - Contoso.
            start.eq_ignore_ascii_case(service)
                && matches!(name[service.len()..].chars().next(), None | Some(' '))
        })
    })
}

fn trusted(path: &Path) -> bool {
    if !local_volume(path) {
        return false;
    }
    let ancestors: Vec<_> = path.ancestors().collect();
    ancestors
        .into_iter()
        .rev()
        .all(|p| fs::symlink_metadata(p).is_ok_and(|m| !is_link(&m)))
}

fn hold(path: &Path) -> Option<Vec<crate::Core::spacemap::DirGuard>> {
    if !local_volume(path) {
        return None;
    }
    crate::Core::spacemap::hold_read_directories(path).ok()
}

/// Both discovery passes are observational. Before cleanup we also probe
/// the location for an existing writer, then revalidate each listing.
#[derive(Clone, Copy)]
enum Discovery {
    Scan,
    Recheck,
}

impl Discovery {
    fn observe<T>(
        self,
        parent: &Path,
        read: impl FnOnce(fs::ReadDir) -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        if !local_volume(parent) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        let guards = match self {
            Self::Scan => crate::Core::spacemap::hold_read_directories(parent)?,
            Self::Recheck => crate::Core::spacemap::hold_directories(parent)?,
        };
        let observations = read(fs::read_dir(parent)?)?;
        crate::Core::spacemap::revalidate_read_directories(&guards)?;
        Ok(observations)
    }

    fn directories(self, parent: &Path, stop: &AtomicBool) -> Vec<PathBuf> {
        if cancelled(stop) {
            return vec![];
        }
        self.observe(parent, |entries| {
            Ok(entries
                .take_while(|_| !cancelled(stop))
                .flatten()
                .filter_map(|e| {
                    let m = fs::symlink_metadata(e.path()).ok()?;
                    (m.is_dir() && !is_link(&m)).then(|| e.path())
                })
                .collect())
        })
        .unwrap_or_default()
    }

    fn collect_program_names(
        self,
        root: &Path,
        packages: bool,
        stop: &AtomicBool,
        installed: &mut InstalledApps,
    ) -> std::io::Result<()> {
        let observed = self.observe(root, |entries| {
            let mut found = InstalledApps::default();
            for entry in entries.take_while(|_| !cancelled(stop)) {
                let Ok(Ok(name)) = entry.map(|e| e.file_name().into_string()) else {
                    found.partial = true;
                    continue;
                };
                found.add_name(if packages {
                    name.split('_').next().unwrap_or(&name)
                } else {
                    &name
                });
            }
            Ok(found)
        })?;
        installed.names.extend(observed.names);
        installed.partial |= observed.partial;
        Ok(())
    }
}

fn folded(path: &Path) -> Vec<String> {
    path.components()
        .map(|c| {
            // Disk and VerbatimDisk are two spellings of the same local
            // drive. A redirected folder and TEMP may use opposite forms.
            #[cfg(windows)]
            if let std::path::Component::Prefix(prefix) = c {
                use std::path::Prefix;
                if let Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) = prefix.kind() {
                    return format!("{}:", char::from(letter.to_ascii_lowercase()));
                }
            }
            c.as_os_str().to_string_lossy().to_lowercase()
        })
        .collect()
}

/// Whether two paths name the same place, however they are written.
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    folded(a) == folded(b)
}

/// Whether two paths name the same folder, or one that is inside the other.
pub(crate) fn overlap(a: &Path, b: &Path) -> bool {
    underneath(a, b) || underneath(b, a)
}

/// Desktop, Documents, Downloads, Music, Pictures and Videos, on local drives.
pub(crate) fn personal_folders() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let folders = system::own_files();
        // A folder inside another one is read with it.
        folders
            .iter()
            .enumerate()
            .filter(|&(i, path)| {
                local_volume(path)
                    && !folders.iter().enumerate().any(|(j, other)| {
                        underneath(path, other) && (i > j || !same_path(path, other))
                    })
            })
            .map(|(_, path)| path.clone())
            .collect()
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// Windows, installed programs and the folders where they keep their own files.
pub(crate) fn program_places() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        system::locations().map_or_else(Vec::new, |places| {
            let Locations {
                local,
                roaming,
                low,
                windows,
                common,
                programs,
                ..
            } = places;
            [local, roaming, windows, common]
                .into_iter()
                .chain(low)
                .chain(programs)
                .collect()
        })
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// Folders whose own folders are games, by the names that launchers use.
const GAME_FOLDERS: [&str; 7] = [
    "Epic Games",
    "GOG Games",
    "XboxGames",
    "Riot Games",
    "EA Games",
    "Ubisoft Games",
    "Games",
];

/// A game or program, by its name and folder.
type Installed = (String, PathBuf);

/// Games and programs that are installed on a drive. Windows' own programs are
/// left out.
pub(crate) fn installed_folders(drive: char, stop: &AtomicBool) -> Vec<Installed> {
    let on_drive =
        |path: &Path| crate::Core::planner::letter(path).is_some_and(|letter| letter == drive);
    let mut games: Vec<Installed> = Vec::new();
    let mut folders = Vec::new();
    let top = [(PathBuf::from(format!(r"{drive}:\")), true)];
    #[cfg(not(windows))]
    let others: Vec<(PathBuf, bool)> = Vec::new();
    #[cfg(windows)]
    let others: Vec<_> = system::locations().map_or_else(Vec::new, |places| {
        if let Some(root) = system::steam_root(&places) {
            games = steam::installed(&root, stop);
        }
        let own = places.local.join("Programs");
        places
            .programs
            .into_iter()
            .chain([own])
            .map(|path| (path, false))
            .collect()
    });
    for (base, top) in top.into_iter().chain(others) {
        if on_drive(&base) {
            children(&base, top, stop, &mut folders);
        }
    }
    for found in [&mut games, &mut folders] {
        found.retain(|(_, path)| on_drive(path) && trusted(path));
    }
    separate(games, folders)
}

/// Every game that Steam has a manifest for, and the folders beside them. No
/// folder on this list is inside another one, where it would count twice.
fn separate(games: Vec<Installed>, folders: Vec<Installed>) -> Vec<Installed> {
    let place = |(name, path): Installed| (folded(&path), name, path);
    let inside = |a: &[String], b: &[String]| a.len() > b.len() && a.starts_with(b);
    let games: Vec<_> = games.into_iter().map(place).collect();
    // A folder with such games in it is a library, and no program.
    let library = |folder: &[String]| games.iter().any(|(game, ..)| inside(game, folder));
    let folders: Vec<_> = folders
        .into_iter()
        .map(place)
        .filter(|(folder, ..)| !library(folder))
        .collect();
    // The name from a game's manifest comes before that of its folder.
    let mut seen = HashSet::new();
    let mut all: Vec<_> = games.into_iter().chain(folders).collect();
    all.retain(|(folder, ..)| seen.insert(folder.clone()));
    all.iter()
        .filter(|(folder, ..)| !all.iter().any(|(other, ..)| inside(folder, other)))
        .map(|(_, name, path)| (name.clone(), path.clone()))
        .collect()
}

/// The folders in `base` that aren't links, by name.
fn folders_in(base: &Path) -> impl Iterator<Item = Installed> {
    let entries = fs::read_dir(base).ok().into_iter().flatten().flatten();
    entries.filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let path = entry.path();
        fs::symlink_metadata(&path)
            .is_ok_and(|meta| meta.is_dir() && !is_link(&meta))
            .then_some((name, path))
    })
}

fn known(name: &str, names: &[&str]) -> bool {
    names.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// Add the folders of programs in `base`. At the top of a drive, only the
/// folders where launchers keep their games count.
fn children(base: &Path, top: bool, stop: &AtomicBool, found: &mut Vec<Installed>) {
    const WINDOWS_OR_STEAM: [&str; 4] = [
        "Common Files",
        "Internet Explorer",
        "ModifiableWindowsApps",
        "Steam",
    ];
    if cancelled(stop) || !trusted(base) {
        return;
    }
    for (name, path) in folders_in(base) {
        if known(&name, &GAME_FOLDERS) {
            games_in(&path, found);
        } else if !top
            && !name.to_ascii_lowercase().starts_with("windows")
            && !known(&name, &WINDOWS_OR_STEAM)
        {
            found.push((name, path));
        }
    }
}

/// Add the games in a folder of games. It can have those of launchers in it.
fn games_in(base: &Path, found: &mut Vec<Installed>) {
    for (name, path) in folders_in(base) {
        if known(&name, &GAME_FOLDERS) {
            games_in(&path, found);
        } else {
            found.push((name, path));
        }
    }
}

/// Whether only administrators can change the files in this folder, unless a
/// program allows others to.
pub(crate) fn program_files(path: &Path) -> bool {
    #[cfg(windows)]
    {
        system::locations()
            .is_some_and(|places| places.programs.iter().any(|base| underneath(path, base)))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// Whether a folder of this name at the top of a drive belongs to Windows.
pub(crate) fn windows_folder(name: &str) -> bool {
    let known = [
        "Windows",
        "Windows.old",
        "System Volume Information",
        "Recovery",
        "Boot",
        "EFI",
        "Config.Msi",
    ];
    name.starts_with('$') || known.iter().any(|known| name.eq_ignore_ascii_case(known))
}

/// Whether this folder is a whole drive, or belongs to Windows itself.
pub(crate) fn part_of_windows(path: &Path) -> bool {
    let Some(top) = path.ancestors().filter(|p| p.parent().is_some()).last() else {
        return true;
    };
    if windows_folder(&top.file_name().unwrap_or_default().to_string_lossy()) {
        return true;
    }
    #[cfg(windows)]
    if let Some(places) = system::locations()
        && (underneath(path, &places.windows) || underneath(&places.windows, path))
    {
        return true;
    }
    path.ancestors().any(|part| {
        part.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case("WindowsApps"))
    })
}

pub(crate) fn underneath(path: &Path, root: &Path) -> bool {
    let p = folded(path);
    p.starts_with(&folded(root))
}

fn installer(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|s| {
        matches!(
            s.to_ascii_lowercase().as_str(),
            "exe" | "msi" | "msix" | "msixbundle" | "appx" | "appxbundle"
        )
    })
}

fn age_ok(time: SystemTime, now: SystemTime, days: u64) -> bool {
    now.duration_since(time)
        .ok()
        .is_some_and(|d| d >= Duration::from_secs(days * DAY))
}

struct Catalogue<'a> {
    access: Discovery,
    rules: Vec<Rule>,
    seen: HashSet<Vec<String>>,
    loc: &'a Locations,
    stop: &'a AtomicBool,
    now: SystemTime,
}

impl Catalogue<'_> {
    fn add(
        &mut self,
        group: &str,
        label: &str,
        detail: &str,
        path: PathBuf,
        action: Action,
        default_selected: bool,
        min_age_days: u64,
        min_bytes: u64,
    ) {
        // The lists of known caches join several folders at once.
        let path = crate::Core::platform::native(&path);
        // Shell folders can be relocated anywhere. Exclude both a personal folder and any
        // apparent cache tree containing it, including a redirected Documents or Downloads.
        let protected = self
            .loc
            .personal
            .iter()
            .chain(self.loc.downloads.iter().filter(|_| !action.is_download()));
        if cancelled(self.stop)
            || !trusted(&path)
            || (protected.into_iter().any(|p| overlap(p, &path))
                && !(group == PROJECTS && projects::authorised_project_location(self.loc, &path)))
            || !self.seen.insert(folded(&path))
        {
            return;
        }
        let id = format!("{group}/{}", path.to_string_lossy().to_lowercase());
        self.rules.push(Rule {
            id,
            group: group.into(),
            label: label.into(),
            detail: detail.into(),
            running: false,
            path,
            action,
            default_selected,
            min_age_days,
            min_bytes,
            reach: Default::default(),
        });
    }

    fn cache(&mut self, group: &str, label: &str, path: PathBuf) {
        self.cache_rule(group, label, path, Action::Cache);
    }

    // Preserve read-only files in package archives, offline data and locations
    // inferred from directory layout, even if the writable files are disposable.
    fn ordinary_app_cache(&mut self, label: &str, path: PathBuf) {
        self.cache_rule("Applications", label, path, Action::Tree);
    }

    fn cache_rule(&mut self, group: &str, label: &str, path: PathBuf, action: Action) {
        self.add(
            group,
            label,
            "Rebuildable cached files. Close the application to release files in use.",
            path,
            action,
            true,
            0,
            0,
        );
    }

    fn shader_cache(&mut self, label: &str, path: PathBuf) {
        self.add(
            "Shader caches",
            label,
            "Compiled graphics data. Games may briefly stutter while rebuilding it.",
            path,
            Action::Cache,
            true,
            0,
            0,
        );
    }

    fn web_cache(&mut self, group: &str, label: &str, root: &Path) {
        if cancelled(self.stop) || !trusted(root) {
            return;
        }
        for leaf in CACHE_NAMES.into_iter().chain(GRAPHICS_NAMES) {
            self.cache(group, label, root.join(leaf));
        }
        self.cache(group, label, root.join("Shared Dictionary/cache"));
    }

    fn routine(&mut self) {
        self.add(
            "Temporary",
            "User temporary files",
            "Files last changed at least one day ago.",
            self.loc.local.join("Temp"),
            Action::Tree,
            true,
            1,
            0,
        );
        self.browsers();
        self.apps();
        for (label, rel) in [
            ("Application crash dumps", "CrashDumps"),
            ("Windows Error Reporting", "Microsoft/Windows/WER"),
        ] {
            self.add(
                "Crash reports",
                label,
                "Diagnostic files saved after a crash.",
                self.loc.local.join(rel),
                Action::Tree,
                true,
                0,
                0,
            );
        }
    }

    #[cfg(any(windows, test))]
    fn configured_temp(&mut self, temp: PathBuf, projects: &[String]) {
        // TEMP and TMP can be customised. Limit a second, non-default cache root to
        // dedicated Temp/Tmp folders and keep it out of system and installation trees.
        let temp_name = temp.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if ["temp", "tmp"]
            .iter()
            .any(|v| temp_name.eq_ignore_ascii_case(v))
            && !projects::overlaps_workspace(self.loc, &temp, projects)
            && !self
                .loc
                .programs
                .iter()
                .chain([&self.loc.windows, &self.loc.common])
                .any(|protected| underneath(&temp, protected) || underneath(protected, &temp))
        {
            self.add(
                "Temporary",
                "User temporary files",
                "Files last changed at least one day ago.",
                temp,
                Action::Tree,
                true,
                1,
                0,
            );
        }
    }

    fn shaders(&mut self) {
        for (label, rel) in [
            ("DirectX", "D3DSCache"),
            ("NVIDIA", "NVIDIA/DXCache"),
            ("NVIDIA", "NVIDIA/GLCache"),
            ("NVIDIA", "NVIDIA Corporation/NV_Cache"),
            ("AMD", "AMD/DxCache"),
            ("AMD", "AMD/DxcCache"),
            ("AMD", "AMD/GLCache"),
            ("AMD", "AMD/VkCache"),
            ("Intel", "Intel/ShaderCache"),
        ] {
            self.shader_cache(label, self.loc.local.join(rel));
        }
        self.shader_cache(
            "NVIDIA",
            self.loc.common.join("NVIDIA Corporation/NV_Cache"),
        );
        if let Some(low) = &self.loc.low {
            for (label, rel) in [
                ("NVIDIA", "NVIDIA/PerDriverVersion/DXCache"),
                ("NVIDIA", "NVIDIA/PerDriverVersion/GLCache"),
                ("Intel", "Intel/ShaderCache"),
            ] {
                self.shader_cache(label, low.join(rel));
            }
        }
    }

    fn system(&mut self, elevated: bool) {
        let locations = self.loc;
        if let Some(root) = locations.windows.ancestors().last() {
            self.system_at(root, elevated);
        }
    }

    // Read every accessible fixed target under the actual process permissions.
    // Elevation affects defaults, never which locations may be measured.
    // The Windows.old and hibernation handoffs have their own Windows prompts.
    fn system_at(&mut self, root: &Path, elevated: bool) {
        for target in WindowsTarget::ALL {
            let (label, rel, detail, age, action) = target.spec();
            let base = match target {
                WindowsTarget::Archived | WindowsTarget::Queued => &self.loc.common,
                _ => &self.loc.windows,
            };
            self.add(
                "Windows leftovers",
                label,
                detail,
                base.join(rel),
                action,
                elevated,
                age,
                0,
            );
        }
        self.add(
            "Windows.old",
            "Previous Windows installation",
            "Open Windows Storage to review removal. This can remove the option to roll back.",
            root.join("Windows.old"),
            Action::WindowsOld,
            false,
            0,
            0,
        );
        self.add(
            "Hibernation",
            "Hibernation file",
            "Disabling hibernation also disables Fast Startup. You can enable hibernation again in Settings.",
            root.join("hiberfil.sys"),
            Action::Hibernate,
            false,
            0,
            0,
        );
    }

    fn downloads(&mut self) {
        let Some(root) = &self.loc.downloads else {
            return;
        };
        if !trusted(root) || root.parent().is_none() {
            return;
        }
        // A redirected Downloads folder could be a user's Desktop, their entire profile, or Windows.
        let loc = self.loc;
        if loc
            .personal
            .iter()
            .any(|p| underneath(p, root) || underneath(root, p))
            || loc
                .programs
                .iter()
                .chain([&loc.windows, &loc.local, &loc.roaming, &loc.common])
                .any(|p| underneath(root, p) || underneath(p, root))
        {
            return;
        }
        for file in look::downloads(root, self.now, self.stop) {
            let name = file
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let days = file.days;
            if file.installer {
                let detail = format!("Added or changed {days} days ago.");
                self.add(
                    "Old installers",
                    &name,
                    &detail,
                    file.path,
                    Action::Installer,
                    false,
                    INSTALLER_DAYS,
                    0,
                );
            } else {
                let detail = format!("Untouched for {days} days.");
                self.add(
                    "Large downloads",
                    &name,
                    &detail,
                    file.path,
                    Action::LargeDownload,
                    false,
                    DOWNLOAD_DAYS,
                    LARGE_DOWNLOAD,
                );
            }
        }
    }

    fn leftovers(&mut self, installed: &InstalledApps) {
        // A missing uninstall record does not invalidate the names we did read.
        // Keep uncertainty visible in the group and in the review identity. In
        // both cases only a complete, live file inventory can be selected.
        let group = if installed.partial || installed.names.is_empty() {
            "Unverified app folders"
        } else {
            "Leftover app folders"
        };
        let mut names = Vec::new();
        let mut paths = Vec::new();
        for root in self.loc.app_data() {
            for path in self.access.directories(root, self.stop) {
                let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned)
                else {
                    continue;
                };
                if excluded_leftover(&name, &installed.names)
                    || self
                        .loc
                        .personal
                        .iter()
                        .chain(self.loc.downloads.iter())
                        .any(|p| underneath(p, &path) || underneath(&path, p))
                    || installed.locations.iter().any(|p| underneath(p, &path))
                {
                    continue;
                }
                names.push(name);
                paths.push(path);
            }
        }
        let ages = look::old_trees(&paths, self.now, self.stop);
        for ((name, path), age) in names.into_iter().zip(paths).zip(ages) {
            let Some(days) = age else {
                continue;
            };
            let detail = format!("Last changed {days} days ago. Review for saved data.");
            self.add(
                group,
                &name,
                &detail,
                path,
                Action::Leftover,
                false,
                LEFTOVER_DAYS,
                LEFTOVER_BYTES,
            );
        }
    }
}

/// Each readable label is useful even if another field or an entire registry
/// view is inaccessible. Name matching can exclude, never authorise.
#[derive(Default)]
struct InstalledApps {
    names: HashSet<String>,
    locations: HashSet<PathBuf>,
    partial: bool,
    /// Variables an installation location may start with, and the verified
    /// folders they stand for. Used only to exclude folders from cleanup.
    tokens: Vec<(&'static str, PathBuf)>,
}

impl InstalledApps {
    /// Folders that Windows reported for this account and computer.
    fn add_tokens(&mut self, loc: &Locations) {
        self.tokens.extend([
            ("LOCALAPPDATA", loc.local.clone()),
            ("APPDATA", loc.roaming.clone()),
            ("PROGRAMDATA", loc.common.clone()),
            ("ALLUSERSPROFILE", loc.common.clone()),
            ("SYSTEMROOT", loc.windows.clone()),
            ("WINDIR", loc.windows.clone()),
        ]);
        if let Some(drive) = loc.windows.ancestors().last()
            && drive != loc.windows
        {
            self.tokens.push(("SYSTEMDRIVE", drive.to_owned()));
        }
        if let Some(profile) = &loc.profile {
            self.tokens.push(("USERPROFILE", profile.clone()));
        }
    }

    /// Place an InstallLocation value, for exclusion only. `None` means no
    /// location. An error means a location SpaceClarity can't place, such as
    /// an unknown variable or a relative path, which could contain any folder.
    fn install_location(&self, value: &str) -> Option<Result<PathBuf, ()>> {
        let value = value.trim();
        let value = value
            .strip_prefix('"')
            .and_then(|v| v.strip_suffix('"'))
            .unwrap_or(value)
            .trim();
        if value.is_empty() {
            return None;
        }
        let (mut path, rest) = match value.strip_prefix('%') {
            Some(rest) => {
                let Some((name, rest)) = rest.split_once('%') else {
                    return Some(Err(()));
                };
                let Some((_, base)) = self
                    .tokens
                    .iter()
                    .find(|(token, _)| token.eq_ignore_ascii_case(name))
                else {
                    return Some(Err(()));
                };
                (base.clone(), rest)
            }
            None => {
                let path = Path::new(value);
                // A later variable or a parent folder could point anywhere.
                if !path.is_absolute()
                    || value.contains('%')
                    || path
                        .components()
                        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
                {
                    return Some(Err(()));
                }
                return Some(Ok(crate::Core::platform::long_path(path)));
            }
        };
        // Either separator. Never climb out of the folder it starts from.
        for part in rest.split(['\\', '/']).filter(|p| !p.is_empty()) {
            if matches!(part, "." | "..") || part.contains(['%', ':']) {
                return Some(Err(()));
            }
            path.push(part);
        }
        // Folders are compared by their full names.
        Some(Ok(crate::Core::platform::long_path(&path)))
    }

    fn add_name(&mut self, label: &str) {
        let full = norm(label);
        if full.len() >= 3 {
            self.names.insert(full);
        }
        for word in label.split(|c: char| !c.is_alphanumeric()) {
            let word = norm(word);
            if word.len() >= 4 {
                self.names.insert(word);
            }
        }
    }

    fn record(&mut self, subkey: &str, read: impl Fn(&str) -> Result<Option<String>, ()>) {
        // The key name itself can identify an application whose values are protected.
        self.add_name(subkey);
        for field in ["DisplayName", "Publisher", "InstallLocation"] {
            match read(field) {
                Ok(Some(value)) if field == "InstallLocation" => {
                    let place = self.install_location(&value);
                    if let Some(Ok(location)) = &place {
                        self.locations.insert(location.clone());
                        // The value may name the folder in its short form.
                        if let Some(name) = location.file_name().and_then(|n| n.to_str()) {
                            self.add_name(name);
                        }
                    }
                    // A location that can't be placed may contain any folder,
                    // so no folder is confirmed as a leftover.
                    self.partial |= matches!(place, Some(Err(())));
                    let last = value
                        .trim()
                        .trim_matches('"')
                        .rsplit(['\\', '/'])
                        .find(|p| !p.is_empty())
                        .map(str::to_owned);
                    if let Some(name) = last {
                        self.add_name(&name);
                    }
                }
                Ok(Some(value)) => self.add_name(&value),
                Ok(None) => {} // Optional and absent is distinct from present but unreadable.
                Err(()) => self.partial = true,
            }
        }
    }
}

fn norm(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether Windows keeps this folder in AppData for every app.
pub(crate) fn shared_app_data(name: &str) -> bool {
    const SHARED: [&str; 11] = [
        "Comms",
        "ConnectedDevicesPlatform",
        "CrashDumps",
        "D3DSCache",
        "ElevatedDiagnostics",
        "IsolatedStorage",
        "Microsoft Help",
        "Microsoft_Corporation",
        "PlaceholderTileLogoFolder",
        "Publishers",
        "VirtualStore",
    ];
    known(name, &SHARED)
}

/// The folders in AppData that have one of an app's names. A profile path or
/// registry value is never a deletion target. After the app was uninstalled,
/// a live check also rules out what another installed app has the name of.
#[cfg(windows)]
pub(crate) fn uninstall_folders(names: &[String], after: bool, stop: &AtomicBool) -> Vec<PathBuf> {
    let Some(loc) = system::locations() else {
        return vec![];
    };
    let installed = if after {
        // What is left of the app's own program folder doesn't count.
        let Some(others) = system::registered_names(&loc, stop) else {
            return vec![];
        };
        others
    } else {
        InstalledApps::default()
    };
    loc.app_folders(names, &installed, stop)
}

impl Locations {
    /// The three AppData folders. A redirected one must never turn a drive,
    /// the person's home folder or an installation directory into a cleanup
    /// scope.
    fn app_data(&self) -> impl Iterator<Item = &PathBuf> {
        [Some(&self.local), Some(&self.roaming), self.low.as_ref()]
            .into_iter()
            .flatten()
            .filter(|root| {
                root.parent().is_some()
                    && self.profile.as_ref().is_some_and(|p| !underneath(p, root))
                    && !self
                        .programs
                        .iter()
                        .chain([&self.windows, &self.common])
                        .any(|p| overlap(root, p))
            })
    }

    /// The Apps page counts folders for an app by the same names.
    #[cfg(any(windows, test))]
    fn app_folders(
        &self,
        names: &[String],
        installed: &InstalledApps,
        stop: &AtomicBool,
    ) -> Vec<PathBuf> {
        let wanted: HashSet<_> = names
            .iter()
            .map(|name| norm(name))
            .filter(|name| name.chars().count() >= 3)
            .collect();
        self.app_data()
            .flat_map(|root| Discovery::Recheck.directories(root, stop))
            .filter(|path| {
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    return false;
                };
                let known_as = norm(name);
                wanted.contains(&known_as)
                    && !installed.names.contains(&known_as)
                    && !shared_folder(name)
                    && !name.to_lowercase().contains("browser")
                    && trusted(path)
                    && !self
                        .personal
                        .iter()
                        .chain(&self.downloads)
                        .chain(&installed.locations)
                        .any(|other| overlap(path, other))
            })
            .collect()
    }
}

/// Whether a folder in AppData belongs to Windows, a driver, a browser or a
/// company with several apps.
fn shared_folder(name: &str) -> bool {
    const NEVER: &[&str] = &[
        "Microsoft",
        "Windows",
        "Packages",
        "Temp",
        "Programs",
        "Package Cache",
        "MicrosoftEdge",
        "History",
        "Application Data",
        "NVIDIA",
        "NVIDIA Corporation",
        "AMD",
        "ATI",
        "Intel",
        "Realtek",
        "npm",
        "npm-cache",
        "pip",
        "Yarn",
        "NuGet",
        "pnpm",
        "pnpm-cache",
        "JetBrains",
        "ccache",
        "go-build",
        "pypoetry",
        "Composer",
        "node-gyp",
        "Python",
        "Java",
        "Sun",
        "Oracle",
        "Adobe",
        "Google",
        "Mozilla",
        "BraveSoftware",
        "Opera Software",
        "Vivaldi",
        "Chromium",
        "Electronic Arts",
        "Roomy",
        "SpaceClarity",
        "Framecalm",
        "SquirrelTemp",
        "Downloaded Installations",
        "MicrosoftEdgeUpdate",
        "OneDrive",
    ];
    name.starts_with(['.', '{']) || shared_app_data(name) || known(name, NEVER)
}

fn excluded_leftover(name: &str, installed: &HashSet<String>) -> bool {
    // Not every one of these is in the list of installed apps.
    const APPS: &[&str] = &[
        "Docker",
        "Docker Desktop",
        "VSCodium",
        "Cursor",
        "Windsurf",
        "Steam",
        "discord",
        "discordptb",
        "discordcanary",
        "Spotify",
        "Slack",
        "Code",
        "Code - Insiders",
        "Battle.net",
        "EpicGamesLauncher",
        "Ubisoft Game Launcher",
        "Riot Games",
        "GOG.com",
    ];
    let n = norm(name);
    n.chars().count() < 4
        || shared_folder(name)
        || known(name, APPS)
        || installed
            .iter()
            .any(|i| i.contains(&n) || (i.len() >= 4 && n.contains(i)))
}

#[cfg(test)]
fn old_tree(path: &Path, now: SystemTime, stop: &AtomicBool) -> Option<u64> {
    look::old_trees(&[path.to_owned()], now, stop)[0]
}

pub fn discover_scoped(stop: &AtomicBool, weekly: bool, scope: &ScanScope) -> Vec<Rule> {
    discover(stop, weekly, Discovery::Recheck, scope)
        .map(|found| found.rules)
        .unwrap_or_default()
}

/// The locations a scan can check.
pub struct Discovered {
    pub rules: Vec<Rule>,
    /// An administrator window could not use the account's own access, so
    /// only the system locations were found.
    pub restricted: bool,
    /// The categories for which not every folder from Settings, or not every
    /// project, could be searched.
    pub gaps: Vec<&'static str>,
}

/// None means Windows discovery failed. An empty catalogue can be legitimate,
/// for example when there are no elevated system locations to inspect.
pub fn discover_for_scan(stop: &AtomicBool, weekly: bool, scope: &ScanScope) -> Option<Discovered> {
    discover(stop, weekly, Discovery::Scan, scope)
}

fn discover(
    stop: &AtomicBool,
    weekly: bool,
    access: Discovery,
    scope: &ScanScope,
) -> Option<Discovered> {
    #[cfg(windows)]
    {
        let elevated = crate::Core::platform::elevation().ok()?;
        let loc = system::locations()?;
        let mut c = Catalogue {
            access,
            rules: vec![],
            seen: HashSet::new(),
            loc: &loc,
            stop,
            now: SystemTime::now(),
        };
        if !weekly {
            // Reserve fixed OS paths first in both modes. A redirected profile
            // must never turn them into ordinary user cache rules.
            c.system(elevated);
        }
        let mut restricted = false;
        let mut gaps = Vec::new();
        if !cancelled(stop) {
            let personal = with_user_access(|| {
                c.routine();
                if let Some(temp) = system::user_temp()
                    && !custom::overlaps_rule(&temp, &scope.rules)
                {
                    c.configured_temp(temp, &scope.projects);
                }
                if weekly {
                    c.rules.retain(Rule::auto_selectable);
                    return;
                }
                if cancelled(stop) {
                    return;
                }
                c.developer_caches();
                if !c.project_build_files(&scope.projects, &scope.left_out()) {
                    gaps.push(PROJECTS);
                }
                // ComfyUI is often unpacked at the top of a drive.
                let places: Vec<_> = crate::Core::platform::drives()
                    .into_iter()
                    .chain(scope.projects.iter().map(PathBuf::from))
                    .filter(|place| local_volume(place))
                    .collect();
                c.ai_models(&places, &|name| std::env::var_os(name).map(PathBuf::from));
                if !c.custom_rules(&scope.rules) {
                    gaps.push(CUSTOM);
                }
                system::mark_running(&mut c.rules);
                c.shaders();
                c.rules.push(Rule {
                    id: "recycle-bin".into(),
                    group: "Recycle Bin".into(),
                    label: "Recycle Bin".into(),
                    detail: "Only checked items will be permanently deleted.".into(),
                    path: PathBuf::new(),
                    action: Action::RecycleBin,
                    running: false,
                    default_selected: false,
                    min_age_days: 0,
                    min_bytes: 0,
                    reach: Default::default(),
                });
                c.downloads();
                if let Some(root) = system::steam_root(&loc) {
                    steam::discover(&mut c, &root);
                }
                if let Some(names) = system::installed_names(&loc, stop, access) {
                    c.leftovers(&names);
                }
            });
            if personal.is_err() && !elevated {
                return None;
            }
            restricted = personal.is_err();
        }
        leave_out(&mut c.rules, scope.left_out().folders());
        Some(Discovered {
            rules: c.rules,
            restricted,
            gaps,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (stop, weekly, access, scope);
        Some(Discovered {
            rules: Vec::new(),
            restricted: false,
            gaps: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn verbatim_drive_spelling_cannot_bypass_personal_folder_checks() {
        let docs = Path::new(r"C:\Users\Test\Documents");
        let alt = Path::new(r"\\?\c:\Users\Test\Documents");
        assert_eq!(folded(docs), folded(alt));
        assert!(underneath(&alt.join("Temp"), docs));
        assert!(underneath(&docs.join("Temp"), alt));
        assert!(!underneath(
            Path::new(r"\\?\D:\Users\Test\Documents\Temp"),
            docs
        ));
        assert!(!underneath(
            Path::new(r"\\?\C:\Users\Test\Documents2\Temp"),
            docs
        ));
    }
    #[test]
    fn folder_names_are_conservative() {
        let installed = HashSet::from(["acmeeditor".into(), "腾讯".into()]);
        for name in [
            "Microsoft",
            "SpaceClarity",
            "sPaCeClArItY",
            "数据",
            "腾讯游戏助手",
            "ACME Editor 2",
            "acme",
            "{unlisted}",
            ".config",
        ] {
            assert!(excluded_leftover(name, &installed), "{name}");
        }
        assert!(!excluded_leftover("OldUnrecognisedApp", &installed));
    }
    #[test]
    fn installer_extensions_are_exact() {
        assert!(installer(Path::new("backup.MSIXBUNDLE")));
        assert!(!installer(Path::new("backup.exe.txt")));
    }
    #[test]
    fn size_and_age_boundaries() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100 * DAY);
        assert!(age_ok(now - Duration::from_secs(7 * DAY), now, 7));
        assert!(!age_ok(now - Duration::from_secs(7 * DAY - 1), now, 7));
        assert!(!age_ok(now + Duration::from_secs(1), now, 7));
        assert!(!underneath(
            Path::new("alpha/programs2"),
            Path::new("alpha/programs")
        ));
    }
}

#[cfg(test)]
mod catalogue_fixtures {
    use super::*;
    pub(super) struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    pub(super) fn fixture() -> (Fixture, Locations) {
        let root = crate::Core::platform::long_path(&std::env::temp_dir()).join(format!(
            "spaceclarity-catalogue-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let loc = Locations {
            local: root.join("Local"),
            roaming: root.join("Roaming"),
            low: Some(root.join("Low")),
            common: root.join("ProgramData"),
            windows: root.join("Windows"),
            downloads: Some(root.join("Downloads")),
            documents: Some(root.join("Documents")),
            programs: vec![],
            personal: vec![root.join("Documents")],
            own: vec![root.join("Documents"), root.join("Downloads")],
            profile: Some(root.clone()),
        };
        (Fixture(root), loc)
    }
    pub(super) fn catalogue<'a>(loc: &'a Locations, stop: &'a AtomicBool) -> Catalogue<'a> {
        Catalogue {
            access: Discovery::Recheck,
            rules: vec![],
            seen: HashSet::new(),
            loc,
            stop,
            now: SystemTime::now(),
        }
    }

    #[test]
    fn games_are_listed_one_by_one_in_whatever_folder_they_are() {
        let (fixture, _) = fixture();
        for folder in [
            "Games/Chess/Data",
            "Games/Epic Games/Racing",
            "Games/Library/steamapps/common/Pinball",
            "Games/Library/steamapps/common/Unknown",
            "Editor/Games",
            "Windows Mail",
        ] {
            fs::create_dir_all(fixture.0.join(folder)).unwrap();
        }
        let steam = || {
            let path = fixture.0.join("Games/Library/steamapps/common/Pinball");
            vec![("Pinball Deluxe".to_owned(), path)]
        };
        let names = |top, games| {
            let mut found = Vec::new();
            children(&fixture.0, top, &AtomicBool::new(false), &mut found);
            let found = separate(games, found);
            let mut names: Vec<_> = found.into_iter().map(|(name, _)| name).collect();
            names.sort();
            names
        };
        assert_eq!(names(true, steam()), ["Chess", "Pinball Deluxe", "Racing"]);
        // Without a manifest, a library is as good as any other folder.
        assert_eq!(names(true, Vec::new()), ["Chess", "Library", "Racing"]);
        assert_eq!(
            names(false, steam()),
            ["Chess", "Editor", "Pinball Deluxe", "Racing"]
        );
    }

    #[test]
    fn a_folder_is_on_the_list_once_and_not_inside_another_one() {
        let list = |paths: &[&str]| -> Vec<Installed> {
            let name = |path: &str| path.rsplit('/').next().unwrap().to_owned();
            paths.iter().map(|path| (name(path), path.into())).collect()
        };
        let games = vec![("Manifest".to_owned(), PathBuf::from("/a/library/one"))];
        let folders = list(&[
            "/a/library",
            "/a/library/one",
            "/b/two",
            "/b/two/three",
            "/b/tw",
        ]);
        let names: Vec<_> = separate(games, folders)
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        assert_eq!(names, ["Manifest", "two", "tw"]);
    }

    #[cfg(windows)]
    #[test]
    fn downloads_and_leftover_walks_allow_ordinary_directory_writers() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::*;
        let (_fixture, loc) = fixture();
        let root = loc.downloads.as_ref().unwrap();
        let nested = root.join("project");
        fs::create_dir_all(&nested).unwrap();
        let writer = |p: &Path| {
            fs::OpenOptions::new()
                .access_mode(FILE_ADD_FILE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(p)
                .unwrap()
        };
        let _writers = [writer(root), writer(&nested)];
        let file = nested.join("archive.zip");
        let pending = nested.join("archive.part");
        fs::File::create(&pending)
            .unwrap()
            .set_len(250 * MIB)
            .unwrap();
        let pins = hold(root).unwrap();
        let cursor = crate::Core::spacemap::Frame::open(&nested, None).unwrap();
        fs::rename(&pending, &file).unwrap();
        cursor.guard.revalidate().unwrap();
        crate::Core::spacemap::revalidate_read_directories(&pins).unwrap();
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.access = Discovery::Scan;
        c.now += Duration::from_secs(100 * DAY + DAY / 2);
        c.downloads();
        assert_eq!(c.rules.len(), 1);
        assert_eq!(c.rules[0].path, file);
        assert_eq!(old_tree(root, c.now, &stop), Some(100));
    }

    #[test]
    fn download_frames_limit_installers_to_root_and_skip_links() {
        let (fixture, loc) = fixture();
        let root = loc.downloads.as_ref().unwrap();
        fs::create_dir_all(root.join("project")).unwrap();
        fs::write(root.join("setup.msi"), b"installer").unwrap();
        for ext in ["exe", "MSI", "msix", "MsixBundle", "appx", "appxbundle"] {
            fs::write(root.join(format!("project/nested.{ext}")), b"nested").unwrap();
        }
        fs::File::create(root.join("project/editor.EXE"))
            .unwrap()
            .set_len(250 * MIB)
            .unwrap();
        fs::File::create(root.join("project/archive.zip"))
            .unwrap()
            .set_len(250 * MIB)
            .unwrap();
        fs::write(root.join("small.txt"), b"small").unwrap();
        let outside = fixture.0.join("outside.exe");
        fs::write(&outside, b"external").unwrap();
        fs::hard_link(&outside, root.join("linked.exe")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.join("alias.exe")).unwrap();
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.now += Duration::from_secs(31 * DAY + DAY / 2);
            c.downloads();
            assert_eq!(c.rules.len(), 2);
            for (file, action, age) in [
                (
                    "setup.msi",
                    Action::Installer,
                    "Added or changed 31 days ago.",
                ),
                (
                    "project/archive.zip",
                    Action::LargeDownload,
                    "Untouched for 31 days.",
                ),
            ] {
                let row = c.rules.iter().find(|r| r.path == root.join(file)).unwrap();
                assert_eq!(row.action, action);
                assert_eq!(row.detail, age);
                assert!(!row.default_selected);
            }
        }
    }

    #[test]
    fn an_installer_copied_here_is_as_old_as_its_copy() {
        let (_fixture, loc) = fixture();
        let root = loc.downloads.as_ref().unwrap();
        fs::create_dir_all(root).unwrap();
        let copy = root.join("setup.exe");
        let file = fs::File::create(&copy).unwrap();
        // The copy keeps the original's last change, 40 days before the copy.
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(40 * DAY))
            .unwrap();
        drop(file);
        let stop = AtomicBool::new(false);
        // Three days after the copy it is not an old installer, whatever the
        // date of its last change.
        let mut c = catalogue(&loc, &stop);
        c.now += Duration::from_secs(3 * DAY);
        c.downloads();
        assert!(c.rules.is_empty());
        let mut c = catalogue(&loc, &stop);
        c.now += Duration::from_secs(31 * DAY + DAY / 2);
        c.downloads();
        let row = c.rules.iter().find(|r| r.path == copy).unwrap();
        assert_eq!(row.detail, "Added or changed 31 days ago.");
        // The threshold stays apart from the wording.
        assert_eq!(row.min_age_days, 7);
    }

    #[test]
    fn large_download_uses_the_newest_access_and_ignores_recent_files() {
        let (_fixture, loc) = fixture();
        let root = loc.downloads.as_ref().unwrap().join("project");
        fs::create_dir_all(&root).unwrap();
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.now += Duration::from_secs(61 * DAY);
        for (name, idle) in [("archive.zip", 42), ("active.zip", 29)] {
            let file = fs::File::create(root.join(name)).unwrap();
            file.set_len(250 * MIB).unwrap();
            file.set_times(
                fs::FileTimes::new()
                    .set_accessed(c.now - Duration::from_secs(idle * DAY + DAY / 2)),
            )
            .unwrap();
        }
        c.downloads();
        assert_eq!(c.rules.len(), 1);
        let row = &c.rules[0];
        assert_eq!(row.label, "archive.zip");
        assert_eq!(row.detail, "Untouched for 42 days.");
        assert_eq!(row.action, Action::LargeDownload);
        assert!(row.requires_review() && !row.default_selected && !row.auto_selectable());
    }

    #[test]
    fn replaced_download_cannot_supply_metadata_for_an_old_directory_entry() {
        let (_fixture, loc) = fixture();
        let root = loc.downloads.as_ref().unwrap();
        fs::create_dir(root).unwrap();
        let path = root.join("setup.msi");
        fs::write(&path, b"old").unwrap();
        let mut frame = crate::Core::spacemap::Frame::open(root, None).unwrap();
        let entry = frame.next().unwrap().unwrap();
        assert!(crate::Core::engine::fs_guard::enumerated_metadata(&entry).is_ok());
        fs::rename(&path, root.join("previous")).unwrap();
        fs::write(&path, b"new").unwrap();
        assert!(crate::Core::engine::fs_guard::enumerated_metadata(&entry).is_err());
    }

    #[test]
    fn named_browser_profiles_need_a_real_marker_and_exclude_backups() {
        let (_fixture, loc) = fixture();
        let root = loc.local.join("Microsoft/Edge/User Data");
        for profile in ["Profile Work", "Profile Work Backup", "Profile Other"] {
            let dir = root.join(profile);
            fs::create_dir_all(dir.join("Cache/Cache_Data")).unwrap();
            fs::create_dir_all(dir.join("Code Cache")).unwrap();
            fs::create_dir_all(dir.join("Local Storage")).unwrap();
            if profile != "Profile Other" {
                fs::write(dir.join("Preferences"), b"{}").unwrap();
            }
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            root.join("Profile Work/Preferences"),
            root.join("Profile Other/Preferences"),
        )
        .unwrap();
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.browsers();
            assert_eq!(c.rules.len(), 2);
            for name in ["Cache", "Code Cache"] {
                let path = root.join("Profile Work").join(name);
                let row = c.rules.iter().find(|r| r.path == path).unwrap();
                assert_eq!(row.action, Action::Tree);
                assert!(row.auto_selectable());
            }
        }
    }

    #[test]
    fn every_listed_cache_provider_is_discovered_and_rechecked() {
        let (fixture, loc) = fixture();
        let steam = fixture.0.join("Steam");
        let examples = [
            ("Applications", "Discord", &loc.roaming, "discord/Cache"),
            (
                "Applications",
                "Spotify",
                &loc.local,
                "Spotify/Browser/Cache",
            ),
            (
                "Developer caches",
                "Visual Studio Code",
                &loc.roaming,
                "Code/CachedData",
            ),
            ("Applications", "Slack", &loc.roaming, "Slack/Code Cache"),
            (
                "Applications",
                "Microsoft Teams Classic",
                &loc.roaming,
                "Microsoft/Teams/GPUCache",
            ),
            (
                "Applications",
                "Microsoft Teams",
                &loc.local,
                "Packages/MSTeams_8wekyb3d8bbwe/LocalCache/Microsoft/MSTeams/EBWebView/WV2Profile1/Cache",
            ),
            ("Developer caches", "npm", &loc.local, "npm-cache/_cacache"),
            ("Developer caches", "pip", &loc.local, "pip/Cache"),
            ("Developer caches", "Yarn", &loc.local, "Yarn/Cache"),
            ("Developer caches", "NuGet", &loc.local, "NuGet/v3-cache"),
            (
                "Applications",
                "Steam browser cache",
                &loc.local,
                "Steam/htmlcache",
            ),
            (
                "Applications",
                "Epic Games Launcher",
                &loc.local,
                "EpicGamesLauncher/Saved/webcache_4147",
            ),
            (
                "Applications",
                "Battle.net",
                &loc.local,
                "Battle.net/BrowserCaches/123/GPUCache",
            ),
            (
                "Applications",
                "EA app",
                &loc.local,
                "Electronic Arts/EA Desktop/CEF/BrowserCache/EADesktop/Code Cache",
            ),
            (
                "Applications",
                "Ubisoft Connect",
                &loc.local,
                "Ubisoft Game Launcher/Code Cache",
            ),
            (
                "Applications",
                "Riot Client",
                &loc.local,
                "Riot Games/Riot Client/GPUCache",
            ),
            (
                "Applications",
                "GOG Galaxy",
                &loc.local,
                "GOG.com/Galaxy/panel/GPUCache",
            ),
            (
                "Browsers",
                "Google Chrome",
                &loc.local,
                "Google/Chrome/User Data/Default/Cache",
            ),
            (
                "Browsers",
                "Microsoft Edge",
                &loc.local,
                "Microsoft/Edge/User Data/Profile 2/Code Cache",
            ),
            (
                "Browsers",
                "Brave",
                &loc.local,
                "BraveSoftware/Brave-Browser/User Data/Default/Cache",
            ),
            (
                "Browsers",
                "Vivaldi",
                &loc.local,
                "Vivaldi/User Data/Default/GPUCache",
            ),
            (
                "Browsers",
                "Mozilla Firefox",
                &loc.local,
                "Mozilla/Firefox/Profiles/profile.default/cache2",
            ),
            (
                "Browsers",
                "Opera",
                &loc.local,
                "Opera Software/Opera Stable/Cache",
            ),
            ("Shader caches", "NVIDIA", &loc.local, "NVIDIA/DXCache"),
            ("Shader caches", "AMD", &loc.local, "AMD/DxCache"),
            ("Shader caches", "AMD", &loc.local, "AMD/DxcCache"),
            ("Shader caches", "AMD", &loc.local, "AMD/GLCache"),
            ("Shader caches", "AMD", &loc.local, "AMD/VkCache"),
            ("Shader caches", "Intel", &loc.local, "Intel/ShaderCache"),
            ("Shader caches", "DirectX", &loc.local, "D3DSCache"),
            (
                "Shader caches",
                "Steam shader cache",
                &steam,
                "steamapps/shadercache",
            ),
        ];
        for (_, _, base, leaf) in examples {
            fs::create_dir_all(base.join(leaf)).unwrap();
        }
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.routine();
            c.developer_caches();
            c.shaders();
            steam::discover(&mut c, &steam);
            assert_eq!(c.rules.len(), examples.len());
            for (group, label, base, leaf) in examples {
                let path = base.join(leaf);
                let row = c
                    .rules
                    .iter()
                    .find(|r| r.path == path)
                    .unwrap_or_else(|| panic!("Missing {label}: {path:?}"));
                assert_eq!(row.group, group);
                assert_eq!(row.label, label);
                // Shown and saved with one kind of separator.
                #[cfg(windows)]
                {
                    let shown = row.path.to_string_lossy();
                    assert!(!shown.contains('/'), "{shown}");
                    assert_eq!(row.id, format!("{group}/{}", shown.to_lowercase()));
                }
                // Interface text, and never the last part of its own path. Older
                // histories rely on that to recognise a name found on disk.
                assert!(!row.literal_label() && !literal_group(&row.group));
                assert_ne!(row.path.file_name().and_then(|n| n.to_str()), Some(label));
                let profile = group == DEVELOPERS
                    || matches!(label, "Steam browser cache" | "Epic Games Launcher");
                assert_eq!(row.auto_selectable(), !profile);
                assert_eq!(row.weekly(), !profile && group != "Shader caches");
            }
        }
    }

    #[test]
    fn browser_profiles_and_provider_saves_have_separate_roots() {
        let (_fixture, loc) = fixture();
        let rels = [
            "Google/Chrome/User Data/Default/Cache",
            "Google/Chrome/User Data/Profile 2/Code Cache",
            "Google/Chrome/User Data/Guest Profile/GPUCache",
            "Google/Chrome/User Data/Unrelated/Cache",
            "Google/Chrome/User Data/Default/Extensions",
            "Spotify/Data",
            "Spotify/Storage",
            "Battle.net/profile/Cache/Cache_Data",
            "Battle.net/profile/GPUCache",
            "Battle.net/custom/cache",
        ];
        for rel in rels {
            fs::create_dir_all(loc.local.join(rel)).unwrap();
        }
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.routine();
        let names: HashSet<_> = c.rules.iter().map(|r| r.path.clone()).collect();
        for rel in [
            rels[0],
            rels[1],
            rels[2],
            rels[5],
            "Battle.net/profile/Cache",
            rels[8],
        ] {
            assert!(names.contains(&loc.local.join(rel)), "{rel}");
        }
        for rel in [rels[3], rels[4], rels[6], rels[9]] {
            assert!(!names.contains(&loc.local.join(rel)), "{rel}");
        }
        assert!(c.rules.iter().all(Rule::weekly));
    }
    #[test]
    fn additional_profiles_only_target_named_disposable_leaves() {
        let (_fixture, loc) = fixture();
        let expected = [
            loc.local.join("Google/Chrome Beta/User Data/Profile 12/DawnWebGPUCache"),
            loc.local.join("Google/Chrome SxS/User Data/DawnGraphiteCache"),
            loc.local.join("Microsoft/Edge Dev/User Data/Default/DawnCache"),
            loc.local.join("Packages/Mozilla.Firefox_n80bbvh6b1yt2/LocalCache/Local/Mozilla/Firefox/Profiles/abc/cache2"),
            loc.local.join("Opera Software/Opera GX Stable/Default/Cache"),
            loc.roaming.join("Opera Software/Opera Stable/Default/Code Cache"),
            loc.roaming.join("Code - Insiders/CachedData"),
            loc.roaming.join("discord/DawnGraphiteCache"),
            loc.local.join("Spotify/Browser/Default/Code Cache"),
            loc.local.join("Packages/SpotifyAB.SpotifyMusic_zpdnekdrzrea0/LocalCache/Spotify/Browser/abc123/Cache"),
            loc.local.join("Battle.net/BrowserCaches/73131118/GPUCache"),
            loc.local.join("Battle.net/BrowserCaches/stray/GPUCache"),
            loc.local.join("Electronic Arts/EA Desktop/CEF/BrowserCache/EADesktop/Code Cache"),
        ];
        for path in &expected {
            fs::create_dir_all(path).unwrap();
        }
        fs::create_dir_all(expected[9].join("Cache_Data")).unwrap();
        for unrelated in [
            loc.local
                .join("Microsoft/Edge Dev/User Data/Default/Service Worker/CacheStorage"),
            loc.local
                .join("Google/Chrome Beta/User Data/Profile Backup/Cache"),
            loc.local.join("Spotify/Browser/abc123/Cache"),
            loc.local.join("Spotify/Storage"),
            loc.local
                .join("Spotify/Browser/Local Storage/Cache/Cache_Data"),
            loc.local.join("Battle.net/BrowserCaches/454321/Cache"),
            loc.local
                .join("Battle.net/BrowserCaches/73131118/Local Storage/Cache/Cache_Data"),
            loc.local
                .join("Electronic Arts/EA Desktop/CEF/BrowserCache/EADesktop/Network"),
            loc.roaming.join("Code - Insiders/User/workspaceStorage"),
        ] {
            fs::create_dir_all(unrelated).unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            &loc.roaming,
            loc.local.join("Spotify/Browser/Default/GPUCache"),
        )
        .unwrap();
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.routine();
            c.developer_caches();
            let actual: HashSet<_> = c.rules.iter().map(|r| &r.path).collect();
            assert_eq!(actual, expected.iter().collect());
            assert_eq!(c.rules.len(), expected.len());
            assert!(
                c.rules
                    .iter()
                    .any(|r| r.path == expected[9] && r.action == Action::Tree)
            );
            assert!(c.rules.iter().all(|r| if r.group == DEVELOPERS {
                !r.weekly() && !r.auto_selectable()
            } else {
                r.weekly() && r.auto_selectable()
            }));
            assert!(
                c.rules
                    .iter()
                    .filter(|r| matches!(r.label.as_str(), "EA app" | "Battle.net"))
                    .all(|r| r.action == Action::Tree)
            );
        }
    }

    #[test]
    fn low_integrity_shader_paths_respect_personal_folders_and_cancellation() {
        let (_fixture, mut loc) = fixture();
        let low = loc.low.as_ref().unwrap();
        let cache = low.join("NVIDIA/PerDriverVersion/DXCache");
        fs::create_dir_all(&cache).unwrap();
        fs::create_dir_all(low.join("NVIDIA/PerDriverVersion/Profiles")).unwrap();
        loc.personal.push(cache.join("Documents"));
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.shaders();
        assert!(c.rules.is_empty());
        loc.personal.clear();
        stop.store(true, Ordering::Relaxed);
        let mut cancelled = catalogue(&loc, &stop);
        cancelled.shaders();
        assert!(cancelled.rules.is_empty());
        loc.low = None;
        stop.store(false, Ordering::Relaxed);
        let mut missing = catalogue(&loc, &stop);
        missing.shaders();
        assert!(missing.rules.is_empty());
    }

    #[test]
    fn a_redirected_personal_folder_disqualifies_a_cache_tree() {
        let (_fixture, mut loc) = fixture();
        let cache = loc.local.join("Spotify/Data");
        loc.personal.push(cache.join("My Documents"));
        fs::create_dir_all(cache.join("My Documents")).unwrap();
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.apps();
        assert!(!c.rules.iter().any(|r| r.path == cache));
    }
    #[test]
    fn names_found_on_disk_are_literal_and_interface_labels_never_match_a_path() {
        let (fixture, loc) = fixture();
        let stop = AtomicBool::new(false);
        // Interface text that English already shows differently, so no
        // language switch is needed to see a translation happen.
        let key = "Scan my PC";
        assert_ne!(crate::Core::localise::t(key), key);
        let downloads = loc.downloads.as_ref().unwrap();
        fs::create_dir_all(downloads).unwrap();
        fs::write(downloads.join(format!("{key}.msi")), b"installer").unwrap();
        fs::File::create(downloads.join(key))
            .unwrap()
            .set_len(250 * MIB)
            .unwrap();
        let folder = loc.local.join(key);
        fs::create_dir_all(&folder).unwrap();
        fs::File::create(folder.join("old.dat"))
            .unwrap()
            .set_len(LEFTOVER_BYTES)
            .unwrap();
        for rel in ["Temp", "CrashDumps", "Microsoft/Windows/WER", "D3DSCache"] {
            fs::create_dir_all(loc.local.join(rel)).unwrap();
        }
        fs::create_dir(fixture.0.join("Windows.old")).unwrap();
        fs::write(fixture.0.join("hiberfil.sys"), b"fixture").unwrap();
        for rel in ["SoftwareDistribution/Download", "Temp", "Minidump"] {
            fs::create_dir_all(loc.windows.join(rel)).unwrap();
        }
        fs::write(loc.windows.join("MEMORY.DMP"), b"fixture").unwrap();
        let mut c = catalogue(&loc, &stop);
        c.now += Duration::from_secs(120 * DAY);
        c.downloads();
        c.leftovers(&InstalledApps::default());
        c.routine();
        c.shaders();
        c.system_at(&fixture.0, true);
        let found: Vec<_> = c
            .rules
            .iter()
            .filter(|r| r.literal_label())
            .map(|r| (r.action, r.label.as_str()))
            .collect();
        assert_eq!(found.len(), 3);
        for expected in [
            (Action::Installer, "Scan my PC.msi"),
            (Action::LargeDownload, key),
            (Action::Leftover, key),
        ] {
            assert!(found.contains(&expected), "{expected:?}");
        }
        for rule in &c.rules {
            // A saved report keeps only the group, which must agree.
            assert_eq!(
                rule.literal_label(),
                literal_group(&rule.group),
                "{}",
                rule.label
            );
            let leaf = rule.path.file_name().and_then(|n| n.to_str());
            if rule.literal_label() {
                assert_eq!(rule.display_label(), rule.label);
                assert_eq!(leaf, Some(rule.label.as_str()));
            } else {
                assert_eq!(rule.display_label(), crate::Core::localise::t(&rule.label));
                assert_ne!(leaf, Some(rule.label.as_str()), "{}", rule.label);
            }
        }
        // Found names, temporary files and crash reports, a shader cache and
        // the Windows locations.
        assert_eq!(c.rules.len(), 3 + 3 + 1 + 6);
        // A Steam game keeps its manifest name, slashes and all.
        let mut game = c.rules[0].clone();
        (game.action, game.group, game.label) = (
            Action::Steam(70),
            "Steam games".into(),
            "Fate/Scan my PC".into(),
        );
        assert!(game.literal_label() && literal_group(&game.group));
        assert_eq!(game.display_label(), "Fate/Scan my PC");
        // Characters that could hide an extension or reverse the name are shown.
        for (name, shown) in [
            ("invoice\u{202e}fdp.exe", "invoice\u{fffd}fdp.exe"),
            ("a\u{2066}b\u{2069}c", "a\u{fffd}b\u{fffd}c"),
            ("tab\tline\nbreak", "tab\u{fffd}line\u{fffd}break"),
        ] {
            game.label = name.into();
            assert_eq!(game.display_label(), shown);
        }
    }

    #[test]
    fn steam_and_epic_offer_whole_profiles_once_and_recheck_the_exact_roots() {
        let (_fixture, loc) = fixture();
        let roots = [
            "Steam/htmlcache",
            "EpicGamesLauncher/Saved/webcache",
            "EpicGamesLauncher/Saved/webcache_4147",
            "EpicGamesLauncher/Saved/WEBcache-dev",
            "EpicGamesLauncher/Saved/webcacheV2",
        ]
        .map(|path| loc.local.join(path));
        for root in &roots {
            fs::create_dir_all(root.join("Default/Cache")).unwrap();
            fs::create_dir_all(root.join("Network")).unwrap();
            fs::write(root.join("Network/Cookies"), b"fixture").unwrap();
            fs::write(root.join("index"), b"index").unwrap();
            fs::write(root.join("data_0"), b"segment").unwrap();
        }
        let saved = loc.local.join("EpicGamesLauncher/Saved");
        fs::create_dir_all(saved.join("config/webcache/Default/Cache")).unwrap();
        fs::create_dir_all(saved.join("other-webcache/GPUCache")).unwrap();
        fs::create_dir_all(loc.local.join("Steam/other/htmlcache")).unwrap();
        fs::write(saved.join("webcache.txt"), b"file").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&roots[0], saved.join("webcache-link")).unwrap();
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.apps();
            assert_eq!(c.rules.len(), roots.len());
            for root in &roots {
                let rule = c.rules.iter().find(|r| &r.path == root).unwrap();
                assert_eq!(rule.action, Action::LauncherProfile);
                assert!(rule.requires_review() && !rule.default_selected);
                assert!(!rule.auto_selectable() && !rule.weekly());
                assert!(rule.detail.contains("cookies and saved sessions"));
                assert!(rule.detail.contains("sign in again"));
            }
        }

        // A former cache location must disappear from review if its directory
        // has been replaced with a regular file.
        fs::rename(&roots[0], loc.local.join("Steam/previous")).unwrap();
        fs::write(&roots[0], b"replacement").unwrap();
        let mut c = catalogue(&loc, &stop);
        c.access = Discovery::Recheck;
        c.apps();
        assert_eq!(c.rules.len(), roots.len() - 1);
        assert!(!c.rules.iter().any(|r| r.path == roots[0]));
    }

    #[test]
    fn nested_launcher_profiles_require_cache_evidence_and_skip_private_trees() {
        let (_fixture, loc) = fixture();
        let expected = [
            "Battle.net/a/b/c/d/e/f/Code Cache",
            "Electronic Arts/EA Desktop/new/GPUCache",
            "Ubisoft Game Launcher/new/Code Cache",
            "Riot Games/Riot Client/embedded/Cache",
            "GOG.com/Galaxy/panel/GPUCache",
            "GOG.com/Galaxy/panel/Cache",
        ]
        .map(|p| loc.local.join(p));
        for path in &expected {
            fs::create_dir_all(path).unwrap();
        }
        fs::create_dir_all(expected[3].join("Cache_Data")).unwrap();
        for rel in [
            "Battle.net/a/b/c/d/e/f/g/GPUCache",
            "Electronic Arts/EA Desktop/Saves/Code Cache",
            "Ubisoft Game Launcher/unsure/Cache",
            "Riot Games/Riot Client/embedded/Cache/Code Cache",
            "GOG.com/Galaxy/Downloads/GPUCache",
        ] {
            fs::create_dir_all(loc.local.join(rel)).unwrap();
        }
        #[cfg(unix)]
        {
            fs::create_dir_all(loc.roaming.join("GPUCache")).unwrap();
            std::os::unix::fs::symlink(&loc.roaming, loc.local.join("Battle.net/link")).unwrap();
        }
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut c = catalogue(&loc, &stop);
            c.access = access;
            c.apps();
            assert_eq!(c.rules.len(), expected.len());
            assert_eq!(
                c.rules.iter().map(|r| &r.path).collect::<HashSet<_>>(),
                expected.iter().collect()
            );
            for rule in &c.rules {
                assert_eq!(rule.action, Action::Tree);
            }
        }
    }

    #[test]
    fn readable_windows_targets_are_offered_in_both_modes_and_only_preselected_when_elevated() {
        let (fixture, loc) = fixture();
        fs::create_dir(fixture.0.join("Windows.old")).unwrap();
        fs::write(fixture.0.join("hiberfil.sys"), b"fixture").unwrap();
        for rel in [
            "SoftwareDistribution/Download",
            "ServiceProfiles/NetworkService/AppData/Local/Microsoft/Windows/DeliveryOptimization/Cache",
            "Temp",
            "Minidump",
        ] {
            fs::create_dir_all(loc.windows.join(rel)).unwrap();
        }
        fs::write(loc.windows.join("MEMORY.DMP"), b"fixture").unwrap();
        for rel in [
            "Microsoft/Windows/WER/ReportArchive",
            "Microsoft/Windows/WER/ReportQueue",
        ] {
            fs::create_dir_all(loc.common.join(rel)).unwrap();
        }
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut standard = catalogue(&loc, &stop);
            standard.access = access;
            standard.system_at(&fixture.0, false);
            assert_eq!(standard.rules.len(), 9);
            assert_eq!(
                standard
                    .rules
                    .iter()
                    .filter_map(Rule::windows_target)
                    .collect::<Vec<_>>(),
                WindowsTarget::ALL
            );
            assert!(standard.rules.iter().all(|r| r.requires_review()
                && !r.auto_selectable()
                && !r.weekly()
                && !r.default_selected));
            let mut elevated = catalogue(&loc, &stop);
            elevated.access = access;
            elevated.system_at(&fixture.0, true);
            assert_eq!(elevated.rules.len(), 9);
            assert_eq!(
                elevated.rules.iter().filter(|r| r.default_selected).count(),
                7
            );
            for row in &elevated.rules {
                assert_eq!(row.default_selected, row.windows_target().is_some());
                let mut renamed = row.clone();
                renamed.group = "Renamed".into();
                renamed.default_selected = true;
                assert!(renamed.requires_review() && !renamed.auto_selectable());
                assert!(row.requires_review() && !row.auto_selectable() && !row.weekly());
                if let Some(target) = row.windows_target() {
                    assert_eq!(
                        row.min_age_days,
                        u64::from(matches!(
                            target,
                            WindowsTarget::Temp | WindowsTarget::Updates | WindowsTarget::Delivery
                        ))
                    );
                }
            }
        }
        let root = loc.windows.join("Minidump");
        assert!(WindowsTarget::Minidumps.accepts(&root, &root.join("nested/report.txt")));
        assert!(!WindowsTarget::Minidumps.accepts(&root, &root.join("../outside.dmp")));
        assert!(!WindowsTarget::Minidumps.accepts(&root, &root));
    }

    #[test]
    fn combined_scan_keeps_both_temp_roots_without_promoting_personal_rules() {
        let (fixture, loc) = fixture();
        let stop = AtomicBool::new(false);
        fs::create_dir_all(loc.windows.join("Temp")).unwrap();
        fs::create_dir_all(loc.local.join("Temp")).unwrap();
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut combined = catalogue(&loc, &stop);
            combined.access = access;
            combined.system_at(&fixture.0, true);
            combined.routine();
            assert_eq!(combined.rules.len(), 2);
            assert_eq!(
                combined.rules[0].windows_target(),
                Some(WindowsTarget::Temp)
            );
            assert_eq!(combined.rules[1].action, Action::Tree);
            assert_eq!(combined.rules[1].path, loc.local.join("Temp"));
            assert!(combined.rules[1].windows_target().is_none());
            assert!(!combined.rules[0].auto_selectable());
            assert!(combined.rules[1].auto_selectable());
            let mut standard = catalogue(&loc, &stop);
            standard.access = access;
            standard.system_at(&fixture.0, false);
            standard.routine();
            assert_eq!(standard.rules.len(), 2);
            assert!(standard.rules[0].windows_target().is_some());
            assert!(!standard.rules[0].default_selected);
            assert_eq!(standard.rules[1].id, combined.rules[1].id);
        }
    }

    #[test]
    fn shader_caches_are_preselected_on_manual_scans_only() {
        let (_fixture, loc) = fixture();
        let paths = [
            loc.local.join("D3DSCache"),
            loc.local.join("AMD/DxCache"),
            loc.local.join("Intel/ShaderCache"),
            loc.local.join("NVIDIA/GLCache"),
            loc.common.join("NVIDIA Corporation/NV_Cache"),
            loc.low
                .as_ref()
                .unwrap()
                .join("NVIDIA/PerDriverVersion/DXCache"),
            loc.low
                .as_ref()
                .unwrap()
                .join("NVIDIA/PerDriverVersion/GLCache"),
            loc.low.as_ref().unwrap().join("Intel/ShaderCache"),
        ];
        for path in &paths {
            fs::create_dir_all(path).unwrap();
        }
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.shaders();
        assert_eq!(c.rules.len(), paths.len());
        for rule in c.rules {
            assert_eq!(rule.action, Action::Cache);
            assert!(rule.auto_selectable());
            assert!(!rule.weekly());
        }
    }

    #[cfg(unix)]
    #[test]
    fn passive_discovery_discards_observations_if_the_directory_changes() {
        let (_fixture, loc) = fixture();
        fs::create_dir(&loc.local).unwrap();
        let result = Discovery::Scan.observe(&loc.local, |_| {
            fs::rename(&loc.local, &loc.roaming)?;
            fs::create_dir(&loc.local)?;
            Ok("stale observation")
        });
        assert!(result.is_err());
    }

    #[test]
    fn partial_app_inventory_retains_known_names_and_allows_manual_review() {
        let (_fixture, loc) = fixture();
        let mut installed = InstalledApps::default();
        installed.record("FirstKnown", |_| Ok(None));
        assert!(!installed.partial);
        // An unreadable key and a corrupt individual value do not hide the
        // remaining fields, the inaccessible key's own name or later entries.
        installed.record("ProtectedVendor", |_| Err(()));
        installed.record("RecordWithBadField", |field| match field {
            "DisplayName" => Ok(Some("Working App".into())),
            "Publisher" => Err(()),
            "InstallLocation" => Ok(Some("Apps/PackageName".into())),
            _ => unreachable!(),
        });
        installed.record("ReadableLater", |_| Ok(None));
        assert!(installed.partial);
        for name in [
            "FirstKnown",
            "ProtectedVendor",
            "Working App",
            "PackageName",
            "ReadableLater",
        ] {
            assert!(excluded_leftover(name, &installed.names), "{name}");
        }
        for name in [
            "ProtectedVendor",
            "ReadableLater",
            "UnidentifiedFolder",
            "SpaceClarity",
        ] {
            let dir = loc.local.join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::File::create(dir.join("fixture.dat"))
                .unwrap()
                .set_len(50 * MIB)
                .unwrap();
        }
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.access = Discovery::Scan;
        c.now += Duration::from_secs(91 * DAY + DAY / 2);
        c.leftovers(&installed);
        assert_eq!(c.rules.len(), 1);
        let row = &c.rules[0];
        assert_eq!(row.label, "UnidentifiedFolder");
        assert_eq!(row.group, "Unverified app folders");
        assert_eq!(row.action, Action::Leftover);
        assert!(row.action.needs_review());
        assert!(!row.default_selected && row.action.can_recycle() && row.action.removes_files());
        assert!(!row.weekly() && !row.auto_selectable());
        assert!(row.leftover_target());
        assert_eq!(
            row.detail,
            "Last changed 91 days ago. Review for saved data."
        );
        // A different inventory status cannot silently change a review.
        let mut recheck = catalogue(&loc, &stop);
        recheck.now = c.now;
        installed.partial = false;
        recheck.leftovers(&installed);
        assert_eq!(recheck.rules.len(), 1);
        assert_eq!(recheck.rules[0].action, Action::Leftover);
        assert_ne!(recheck.rules[0].id, row.id);
        let complete = &recheck.rules[0];
        assert!(!complete.default_selected);
        assert_eq!(
            complete.detail,
            "Last changed 91 days ago. Review for saved data."
        );
        assert!(!complete.action.inspect_only() && complete.requires_review());
        assert!(complete.action.can_recycle() && complete.action.removes_files());
        assert!(complete.action.directory() && complete.leftover_target());
        assert!(!complete.action.is_download() && !complete.weekly());
        assert_eq!((complete.min_age_days, complete.min_bytes), (90, 50 * MIB));
        for mut rule in [row.clone(), complete.clone()] {
            rule.default_selected = true;
            assert!(!rule.auto_selectable() && !rule.leftover_target());
        }
    }

    #[test]
    fn an_uninstalled_app_has_the_folders_with_its_names() {
        let (_fixture, mut loc) = fixture();
        let stop = AtomicBool::new(false);
        let low = loc.profile.as_ref().unwrap().join("AppData/LocalLow");
        loc.low = Some(low.clone());
        let own = [
            loc.local.join("obs-studio"),
            loc.roaming.join("OBS Studio"),
            loc.roaming.join("discord"),
            low.join("obsstudio"),
        ];
        for folder in own.iter().cloned().chain([
            loc.local.join("obs-studio-plugins"),
            loc.local.join("Studio"),
            loc.local.join("Mozilla"),
            loc.local.join("Orbit Browser"),
            loc.local.join("CrashDumps"),
            loc.roaming.join("bin"),
        ]) {
            fs::create_dir_all(folder).unwrap();
        }
        let mut installed = InstalledApps::default();
        installed.add_name("Visual Studio Code");
        let find = |loc: &Locations, names: &[&str], installed: &InstalledApps| {
            let names: Vec<_> = names.iter().map(|&name| name.into()).collect();
            loc.app_folders(&names, installed, &stop)
        };
        let obs = ["OBS Studio 31.0", "OBS Studio"];
        assert_eq!(
            find(&loc, &obs, &installed),
            [own[0].clone(), own[1].clone(), own[3].clone()]
        );
        assert_eq!(find(&loc, &["Discord"], &installed), [own[2].clone()]);
        // Not a company's folder, one that Windows made or a short name.
        for name in ["Mozilla", "Orbit Browser", "CrashDumps", "Studio", "ob"] {
            assert!(find(&loc, &[name], &installed).is_empty(), "{name}");
        }
        // Another app that is still installed has the name or is in there.
        installed.add_name("Discord");
        assert!(find(&loc, &["Discord"], &installed).is_empty());
        installed.locations.insert(own[0].join("Program"));
        assert_eq!(
            find(&loc, &obs, &installed),
            [own[1].clone(), own[3].clone()]
        );
        loc.roaming = loc.profile.clone().unwrap();
        assert_eq!(find(&loc, &obs, &installed), [own[3].clone()]);
    }

    #[test]
    fn leftover_age_and_size_cover_the_entire_tree_and_links_invalidate_it() {
        let (_fixture, loc) = fixture();
        let root = loc.local.join("UnusedApp");
        fs::create_dir_all(root.join("Data")).unwrap();
        let data = root.join("Data/archive.dat");
        let file = fs::File::create(&data).unwrap();
        let stop = AtomicBool::new(false);
        let now = SystemTime::now() + Duration::from_secs(140 * DAY);
        let set_age = |days| {
            file.set_modified(now - Duration::from_secs(days * DAY + DAY / 2))
                .unwrap()
        };
        file.set_len(LEFTOVER_BYTES - 1).unwrap();
        set_age(100);
        assert_eq!(old_tree(&root, now, &stop), None);
        file.set_len(LEFTOVER_BYTES).unwrap();
        set_age(89);
        assert_eq!(old_tree(&root, now, &stop), None);
        set_age(90);
        assert_eq!(old_tree(&root, now, &stop), Some(90));
        assert_eq!(old_tree(&root, now, &AtomicBool::new(true)), None);
        fs::hard_link(&data, loc.local.join("external.dat")).unwrap();
        assert_eq!(old_tree(&root, now, &stop), None);
    }

    #[test]
    fn installation_locations_with_variables_or_quotes_exclude_their_folders() {
        let (_fixture, loc) = fixture();
        let stop = AtomicBool::new(false);
        let location = loc.local.join("DifferentVendor/Tools/Product");
        fs::create_dir_all(&location).unwrap();
        fs::File::create(location.join("old.dat"))
            .unwrap()
            .set_len(LEFTOVER_BYTES)
            .unwrap();
        let leftovers = |value: &str| {
            let mut installed = InstalledApps::default();
            installed.add_tokens(&loc);
            let value = value.to_owned();
            installed.record("Product", move |key| {
                Ok((key == "InstallLocation").then(|| value.clone()))
            });
            let mut c = catalogue(&loc, &stop);
            c.now += Duration::from_secs(120 * DAY);
            c.leftovers(&installed);
            (installed.partial, c.rules)
        };
        // The folder that contains the installation is never a leftover, with
        // either separator, any case and with or without quotes.
        for value in [
            r"%LOCALAPPDATA%\DifferentVendor\Tools\Product",
            "\"%localappdata%/DifferentVendor/Tools/Product/\"",
            &location.display().to_string(),
        ] {
            let (partial, rules) = leftovers(value);
            assert!(!partial, "{value}");
            assert!(rules.is_empty(), "{value}");
        }
        // A missing value names nothing.
        let (partial, rules) = leftovers("  ");
        assert!(!partial);
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].group, "Leftover app folders");
        // A location that can't be placed may contain the folder, so it is
        // only offered for review, never confirmed as a leftover.
        for value in [
            r"%MYAPPS%\DifferentVendor",
            r"Apps\DifferentVendor",
            r"%LOCALAPPDATA%\..\Roaming\Vendor",
            r"%LOCALAPPDATA%\Vendor\%VERSION%",
            "%LOCALAPPDATA",
        ] {
            let (partial, rules) = leftovers(value);
            assert!(partial, "{value}");
            assert!(
                rules
                    .iter()
                    .all(|r| r.group == "Unverified app folders" && !r.auto_selectable()),
                "{value}"
            );
        }
    }

    // Windows gives TEMP in its short form for a long user name, and some
    // installers register a short path.
    #[cfg(windows)]
    #[test]
    fn a_short_path_is_matched_by_its_full_name() {
        use crate::Core::platform::{long_path, short_path};
        let (_fixture, mut loc) = fixture();
        let stop = AtomicBool::new(false);
        for folder in ["Temp", "Different Vendor/Product folder"] {
            fs::create_dir_all(loc.local.join(folder)).unwrap();
        }
        loc.local = long_path(&loc.local);
        let location = loc.local.join("Different Vendor").join("Product folder");
        fs::File::create(location.join("old.dat"))
            .unwrap()
            .set_len(LEFTOVER_BYTES)
            .unwrap();
        let (Some(temp), Some(value)) =
            (short_path(&loc.local.join("Temp")), short_path(&location))
        else {
            println!("This volume keeps no short names.");
            return;
        };
        // The same folder is listed once.
        let mut c = catalogue(&loc, &stop);
        c.routine();
        c.configured_temp(long_path(&temp), &[]);
        let listed = c.rules.iter().filter(|r| r.group == "Temporary").count();
        assert_eq!(listed, 1);
        // An app registered by a short path keeps its folder.
        let leftovers = |value: Option<&PathBuf>| {
            let mut installed = InstalledApps::default();
            installed.record("{key}", |field| {
                Ok(value
                    .filter(|_| field == "InstallLocation")
                    .map(|p| p.display().to_string()))
            });
            let mut c = catalogue(&loc, &stop);
            c.now += Duration::from_secs(120 * DAY);
            c.leftovers(&installed);
            (c.rules.len(), installed.names)
        };
        assert_eq!(leftovers(None).0, 1);
        let (offered, names) = leftovers(Some(&value));
        assert_eq!(offered, 0);
        assert!(names.contains("productfolder"));
    }

    #[test]
    fn installed_subfolders_and_redirected_personal_data_are_excluded_from_leftovers() {
        let (_fixture, mut loc) = fixture();
        let mut installed = InstalledApps::default();
        let location = loc.local.join("DifferentVendor/Tools/Product");
        installed.record("Product", |key| {
            Ok((key == "InstallLocation").then(|| location.display().to_string()))
        });
        loc.personal
            .push(loc.local.join("PersonalData/CustomDesktop"));
        for dir in [
            location,
            loc.local.join("PersonalData"),
            loc.roaming.join("UnmatchedEditor"),
            loc.low.as_ref().unwrap().join("OtherVendor"),
        ] {
            fs::create_dir_all(&dir).unwrap();
            fs::File::create(dir.join("old.dat"))
                .unwrap()
                .set_len(LEFTOVER_BYTES)
                .unwrap();
        }
        let stop = AtomicBool::new(false);
        let mut c = catalogue(&loc, &stop);
        c.now += Duration::from_secs(120 * DAY);
        c.leftovers(&installed);
        assert_eq!(c.rules.len(), 2);
        assert!(
            c.rules
                .iter()
                .all(|r| r.leftover_target() && !r.path.starts_with(&loc.local))
        );
        let mut c = catalogue(&loc, &stop);
        c.now += Duration::from_secs(120 * DAY);
        c.leftovers(&InstalledApps::default());
        assert!(!c.rules.is_empty());
        assert!(c.rules.iter().all(|r| r.group == "Unverified app folders"
            && r.leftover_target()
            && !r.auto_selectable()));
    }

    #[test]
    fn supplemental_names_survive_partial_inventory_without_following_packages() {
        let (_fixture, loc) = fixture();
        let packages = loc.local.join("Packages");
        fs::create_dir_all(packages.join("Fabrikam.Reader_abcdef/Unrelated")).unwrap();
        let stop = AtomicBool::new(false);
        for access in [Discovery::Scan, Discovery::Recheck] {
            let mut installed = InstalledApps {
                partial: true,
                ..Default::default()
            };
            access
                .collect_program_names(&packages, true, &stop, &mut installed)
                .unwrap();
            assert!(excluded_leftover("Fabrikam", &installed.names));
            assert!(!excluded_leftover("Unrelated", &installed.names));
            assert!(installed.partial);
        }
    }

    #[test]
    fn only_known_rebuildable_locations_have_cache_authority() {
        let (_fixture, loc) = fixture();
        let stop = AtomicBool::new(false);
        for name in [
            "Temp",
            "CrashDumps",
            "pip/Cache",
            "Spotify/Data",
            "D3DSCache",
            "Battle.net/profile/Cache/Cache_Data",
            "Google/Chrome/User Data/Default/Cache",
        ] {
            fs::create_dir_all(loc.local.join(name)).unwrap();
        }
        let mut c = catalogue(&loc, &stop);
        c.routine();
        c.developer_caches();
        c.shaders();
        let paths = |action| {
            c.rules
                .iter()
                .filter(|r| r.action == action)
                .map(|r| r.path.clone())
                .collect::<HashSet<_>>()
        };
        assert_eq!(
            paths(Action::Cache),
            HashSet::from([
                loc.local.join("D3DSCache"),
                loc.local.join("Google/Chrome/User Data/Default/Cache"),
            ])
        );
        assert_eq!(paths(Action::Tree).len(), 5);
        assert!(Action::Cache.directory() && Action::Cache.removes_files());
        assert!(!Action::Cache.can_recycle());
    }
}
