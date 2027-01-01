//! Read-only attribution. No paths or classifications here can become cleanup actions.
use crate::Core::{
    catalog::{local_volume, shared_app_data, steam},
    spacemap::{
        self, DirGuard, Entry, Frame,
        walk::{self, Begin, Folder, Opened, Parts, Survey},
    },
    threads::{self, Lanes},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
};

const MAX_ROOTS: usize = 4096;
const MAX_DISCOVERY: usize = 32_768;
const MAX_ENTRIES: usize = 1_000_000;
const MAX_PARTS: usize = 16_384;
const MAX_DEPTH: usize = 64;
const MAX_MANIFEST_BYTES: u64 = 32 * 1024 * 1024;
const SHARED: &str = "Shared components";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) enum Kind {
    Essential,
    Workshop,
    User,
    Shared,
    Cache,
    Logs,
    Unknown,
}
use Kind::*;

#[derive(Debug)]
pub(crate) struct Part {
    pub kind: Kind,
    pub folder: PathBuf,
    pub bytes: u64,
    pub files: u64,
}

#[derive(Debug)]
pub(crate) struct Profile {
    pub name: String,
    pub bytes: u64,
    pub files: u64,
    pub parts: Vec<Part>,
    /// None for a folder that no installed app was found for.
    pub removal: Option<Removal>,
}

/// What helps to uninstall an app. None of it says how, or which files go.
#[derive(Clone, Debug, Default)]
pub(crate) struct Removal {
    /// Steam's number for a game, and the file that is there while it is
    /// installed.
    pub game: Option<(u32, PathBuf)>,
    /// The folder that an app from the Microsoft Store has for its data.
    pub package: Option<PathBuf>,
    /// The app's program folders.
    pub programs: Vec<PathBuf>,
}

#[derive(Debug, Default)]
pub(crate) struct Inventory {
    pub apps: Vec<Profile>,
    pub skipped: usize,
    pub issues: Vec<Issue>,
    pub limited: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Issue {
    pub path: String,
    pub app: String,
    pub reason: &'static str,
    pub os_error: Option<i32>,
}

const MAX_ISSUES: usize = 4096;
const MAX_ISSUE_BYTES: usize = 16 * 1024 * 1024;
const DEPTH_LIMIT: &str = "The folder depth limit was reached.";
const LENGTH_LIMIT: &str = "The path exceeds the scan length limit.";
const MANIFEST: &str = "The Steam manifest was invalid or could not be read.";

// Scan-wide diagnostics never participate in the selection or cleanup model.
// Keep the true count even if the list runs out of display space.
#[derive(Debug, Clone, Default)]
struct Issues {
    total: usize,
    rows: Vec<Issue>,
    bytes: usize,
}
impl Issues {
    fn add(&mut self, path: &Path, app: &str, reason: &'static str, os_error: Option<i32>) {
        self.total += 1;
        if self.rows.len() >= MAX_ISSUES || self.bytes >= MAX_ISSUE_BYTES {
            return;
        }
        let path = spacemap::safe_display(&path.to_string_lossy());
        let app = if title(app) {
            spacemap::safe_display(app)
        } else {
            String::new()
        };
        let bytes = path.len() + app.len();
        if bytes > MAX_ISSUE_BYTES - self.bytes {
            return;
        }
        self.bytes += bytes;
        self.rows.push(Issue {
            path,
            app,
            reason,
            os_error,
        });
    }
    /// Add what another thread noted.
    fn append(&mut self, more: Issues) {
        self.total += more.total - more.rows.len();
        for issue in more.rows {
            self.total += 1;
            let bytes = issue.path.len() + issue.app.len();
            if self.rows.len() < MAX_ISSUES && self.bytes + bytes <= MAX_ISSUE_BYTES {
                self.bytes += bytes;
                self.rows.push(issue);
            }
        }
    }
    fn error(&mut self, path: &Path, app: &str, e: &io::Error) {
        self.add(path, app, spacemap::inventory_error(e), e.raw_os_error());
    }
    fn listing(&mut self, path: &Path, app: &str, e: &io::Error) {
        let reason = match spacemap::inventory_error(e) {
            "The entry could not be read."
            | "This is a link, junction or special folder that cannot be scanned safely." => {
                "The directory listing could not be completed."
            }
            other => other,
        };
        self.add(path, app, reason, e.raw_os_error());
    }
}

fn check(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) {
        Err(io::ErrorKind::Interrupted.into())
    } else {
        Ok(())
    }
}

fn key(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(path.to_string_lossy().replace('/', "\\").to_lowercase())
    }
    #[cfg(not(windows))]
    {
        path.to_owned()
    }
}

fn acceptable(path: &Path) -> bool {
    path.parent().is_some()
        && path.as_os_str().len() <= 2048
        && path.components().count() <= MAX_DEPTH
        && local_volume(path)
}

fn title(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 240 && !name.chars().any(char::is_control)
}

fn alias(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Folder,
    Installed,
    Known,
    Game,
}

struct Root {
    path: PathBuf,
    name: String,
    kind: Kind,
    source: Source,
}

struct Plan<'a> {
    stop: &'a AtomicBool,
    roots: BTreeMap<PathBuf, Root>,
    aliases: HashMap<String, String>,
    /// Steam games and apps from the Microsoft Store, by their names.
    removals: HashMap<String, Removal>,
    /// The names of the apps that Windows lists, with where they are.
    installed: Vec<(String, Vec<PathBuf>)>,
    remaining: usize,
    /// Manifests are read on several threads, which share this allowance.
    manifest_bytes: AtomicU64,
    manifests_limited: AtomicBool,
    issues: Issues,
    limited: bool,
}
impl<'a> Plan<'a> {
    fn new(stop: &'a AtomicBool) -> Self {
        Self {
            stop,
            roots: BTreeMap::new(),
            aliases: HashMap::new(),
            removals: HashMap::new(),
            installed: Vec::new(),
            remaining: MAX_DISCOVERY,
            manifest_bytes: AtomicU64::new(MAX_MANIFEST_BYTES),
            manifests_limited: AtomicBool::new(false),
            issues: Issues::default(),
            limited: false,
        }
    }

    fn budget(&mut self) -> io::Result<bool> {
        check(self.stop)?;
        if self.remaining == 0 {
            self.limited = true;
            return Ok(false);
        }
        self.remaining -= 1;
        Ok(true)
    }

    fn insert(&mut self, path: PathBuf, name: &str, kind: Kind, source: Source) {
        let path = crate::Core::platform::native(&path);
        if !title(name) || !acceptable(&path) {
            let reason = if !title(name) {
                "The app name was missing or invalid."
            } else if path.as_os_str().len() > 2048 {
                LENGTH_LIMIT
            } else if path.components().count() > MAX_DEPTH {
                DEPTH_LIMIT
            } else {
                "The path is outside the local scan scope."
            };
            self.issues.add(&path, name, reason, None);
            return;
        }
        let k = key(&path);
        if let Some(current) = self.roots.get_mut(&k) {
            if current.source > source {
                return;
            }
            if current.source == source {
                if !current.name.eq_ignore_ascii_case(name) {
                    current.name = SHARED.into();
                    current.kind = Shared;
                }
                return;
            }
        } else if self.roots.len() >= MAX_ROOTS {
            self.limited = true;
            return;
        }
        self.roots.insert(
            k,
            Root {
                path,
                name: name.into(),
                kind,
                source,
            },
        );
    }

    fn remember(&mut self, name: &str, folder: &str) {
        if !title(name) || !title(folder) {
            return;
        }
        for value in [name, folder] {
            let k = alias(value);
            if k.len() >= 3 {
                self.aliases
                    .entry(k)
                    .and_modify(|known| {
                        if !known.eq_ignore_ascii_case(name) {
                            known.clear();
                        }
                    })
                    .or_insert_with(|| name.to_string());
            }
        }
    }

    // Enumeration is handle-based on Windows, including the discovery pass.
    fn children(&mut self, path: &Path) -> io::Result<Vec<PathBuf>> {
        self.discover_entries(path, false)
    }

    fn discover_entries(&mut self, path: &Path, manifests: bool) -> io::Result<Vec<PathBuf>> {
        if !self.budget()? || !acceptable(path) {
            return Ok(vec![]);
        }
        let guards = match spacemap::hold_read_directories(path) {
            Ok(guards) => guards,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    self.issues.error(path, "", &e);
                }
                return Ok(vec![]);
            }
        };
        let mut dir = match Frame::open(path, None) {
            Ok(dir) => dir,
            Err(e) => {
                self.issues.error(path, "", &e);
                return Ok(vec![]);
            }
        };
        let mut items = Vec::new();
        while self.budget()? {
            match dir.next_inventory(|p, r, code| self.issues.add(p, "", r, code)) {
                Ok(Some(Entry::Directory(p, _))) if !manifests => items.push(p),
                Ok(Some(Entry::File(p, ..)))
                    if manifests
                        && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("acf")) =>
                {
                    items.push(p)
                }
                Ok(Some(_)) => (),
                Ok(None) => break,
                Err(e) => {
                    self.issues.listing(path, "", &e);
                    break;
                }
            }
        }
        spacemap::revalidate_read_directories(&guards)?;
        Ok(items)
    }

    fn folders(&mut self, parent: &Path, default: Kind) -> io::Result<()> {
        for path in self.children(parent)? {
            check(self.stop)?;
            let Some(leaf) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = leaf.to_lowercase();
            if matches!(
                lower.as_str(),
                "programs"
                    | "packages"
                    | "temp"
                    | "windowsapps"
                    | "modifiablewindowsapps"
                    | "windows nt"
                    | "windows defender"
                    | "windows sidebar"
            ) {
                continue;
            }
            let mut kind = default;
            let name = match lower.as_str() {
                "discord" => "Discord",
                "code" | "microsoft vs code" => "Visual Studio Code",
                "slack" => "Slack",
                "steam" => "Steam",
                "spotify" => "Spotify",
                "mozilla firefox" => "Mozilla Firefox",
                "common files" | "common" | "package cache" | "microsoft" | "google"
                | "mozilla" => {
                    kind = Shared;
                    SHARED
                }
                _ if shared_app_data(leaf) => {
                    kind = Shared;
                    SHARED
                }
                _ => {
                    let matched = self
                        .aliases
                        .get(&alias(leaf))
                        .filter(|name| !name.is_empty());
                    if matched.is_none() && default == User {
                        kind = Unknown;
                    }
                    matched.map_or(leaf, String::as_str)
                }
            }
            .to_owned();
            self.insert(path, &name, kind, Source::Folder);
        }
        Ok(())
    }

    // Only read bounded, regular manifests. A library path never grants permission
    // to open a UNC share, to follow a junction, or to run an uninstall command.
    fn document(&self, path: &Path) -> io::Result<Option<steam::Value>> {
        if !acceptable(path) || self.stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let guards =
            spacemap::hold_read_directories(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
        let mut opts = fs::OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::*;
            opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
                .share_mode(FILE_SHARE_READ);
        }
        let meta = fs::symlink_metadata(path)?;
        if !meta.is_file() || meta.is_symlink() {
            return Ok(None);
        }
        let file = opts.open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.is_symlink() {
            return Ok(None);
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::*;
            if meta.file_attributes()
                & (FILE_ATTRIBUTE_REPARSE_POINT
                    | FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
                    | FILE_ATTRIBUTE_RECALL_ON_OPEN)
                != 0
            {
                return Ok(None);
            }
            spacemap::verify_read_path(&file, path)?;
        }
        let size = meta.len();
        if size > 4 * 1024 * 1024
            || self
                .manifest_bytes
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                    left.checked_sub(size)
                })
                .is_err()
        {
            self.manifests_limited.store(true, Ordering::Relaxed);
            return Ok(None);
        }
        let mut bytes = Vec::new();
        file.take(size + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != size {
            return Ok(None);
        }
        spacemap::revalidate_read_directories(&guards)?;
        Ok(steam::parse(&bytes))
    }

    fn steam(&mut self, base: &Path) -> io::Result<()> {
        if !acceptable(base) || !self.budget()? {
            return Ok(());
        }
        let mut libraries = BTreeMap::from([(key(base), base.to_owned())]);
        if let Ok(Some(doc)) = self.document(&base.join("steamapps/libraryfolders.vdf"))
            && let Some(rows) = doc.get("libraryfolders").and_then(steam::Value::object)
        {
            for (number, entry) in rows {
                if !self.budget()? {
                    break;
                }
                if number.parse::<u32>().is_err() {
                    continue;
                }
                if let Some(s) = entry.field("path").or_else(|| entry.string()) {
                    let path = Path::new(s);
                    if acceptable(&path.join("steamapps")) {
                        libraries.insert(key(path), path.to_owned());
                    }
                }
            }
        }
        let mut games = HashMap::new();
        for library in libraries.values() {
            check(self.stop)?;
            let apps = library.join("steamapps");
            let mut manifests = Vec::new();
            for file in self.discover_entries(&apps, true)? {
                if !self.budget()? {
                    break;
                }
                let Some(id) = file
                    .file_name()
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.strip_prefix("appmanifest_"))
                    .and_then(|s| s.strip_suffix(".acf"))
                    .and_then(|s| s.parse::<u32>().ok())
                    .filter(|id| *id > 0)
                else {
                    continue;
                };
                manifests.push((id, file));
            }
            let mut lanes = Lanes::default();
            let lane = lanes.drive(&apps);
            let documents = threads::map_lanes(
                lanes.media,
                manifests.len(),
                |_| lane,
                |i| self.document(&manifests[i].1),
            );
            for ((id, file), document) in manifests.into_iter().zip(documents) {
                let doc = match document {
                    Ok(Some(doc)) => doc,
                    Ok(None) => {
                        self.issues.add(&file, "Steam", MANIFEST, None);
                        continue;
                    }
                    Err(e) => {
                        self.issues.error(&file, "Steam", &e);
                        continue;
                    }
                };
                let Some(data) = doc.get("AppState") else {
                    continue;
                };
                let (Some(name), Some(dir)) = (data.field("name"), data.field("installdir")) else {
                    continue;
                };
                if data.field("appid").and_then(|s| s.parse::<u32>().ok()) != Some(id)
                    || !title(name)
                    || !steam::safe_name(dir)
                {
                    continue;
                }
                self.remember(name, dir);
                games.insert(id.to_string(), name.to_owned());
                if id != 228980 {
                    self.removals.entry(name.to_lowercase()).or_default().game =
                        Some((id, file.clone()));
                }
                self.insert(
                    apps.join("common").join(dir),
                    name,
                    if id == 228980 { Shared } else { Essential },
                    Source::Game,
                );
            }
        }
        self.limited |= self.manifests_limited.load(Ordering::Relaxed);
        for lib in libraries.values() {
            for (sub, kind) in [
                ("workshop/content", Workshop),
                ("shadercache", Cache),
                ("compatdata", User),
            ] {
                self.game_data(&lib.join("steamapps").join(sub), kind, &games)?;
            }
        }
        for account in self.children(&base.join("userdata"))? {
            if account
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.parse::<u64>().is_ok())
            {
                self.game_data(&account, User, &games)?;
            }
        }
        Ok(())
    }

    /// What was found for uninstalling the app with this name.
    fn removal(&self, name: &str) -> Option<Removal> {
        if name == SHARED {
            return None;
        }
        let name = name.to_lowercase();
        let mut removal = self.removals.get(&name).cloned().unwrap_or_default();
        removal.programs = self
            .roots
            .values()
            .filter(|root| root.kind == Essential && root.name.to_lowercase() == name)
            .map(|root| root.path.clone())
            .collect();
        let inside = |path: &PathBuf| {
            let path = key(path);
            removal
                .programs
                .iter()
                .any(|folder| path.starts_with(key(folder)))
        };
        let known = removal.game.is_some()
            || removal.package.is_some()
            || self
                .installed
                .iter()
                .any(|(app, paths)| app.to_lowercase() == name || paths.iter().any(inside));
        known.then_some(removal)
    }

    fn game_data(
        &mut self,
        parent: &Path,
        kind: Kind,
        games: &HashMap<String, String>,
    ) -> io::Result<()> {
        for folder in self.children(parent)? {
            check(self.stop)?;
            if let Some(id) = folder.file_name().and_then(|s| s.to_str())
                && let Some(name) = games.get(id)
            {
                self.insert(folder, name, kind, Source::Game);
            }
        }
        Ok(())
    }
}

/// A registered app whose entry can't be opened or read is listed under
/// View Entries with the reason. Its folder can still be found by name, and
/// each file counts once.
#[cfg(windows)]
const REGISTRY_KEY: &str = "The installed app registry key could not be opened.";
#[cfg(windows)]
const REGISTRY_DETAILS: &str = "An installed app’s details could not be read from the registry.";

/// The apps registered in one uninstall list. A missing optional value is
/// normal. One that is there but can't be read is reported, never mistaken
/// for an app that isn't installed.
#[cfg(windows)]
fn installed(
    plan: &mut Plan<'_>,
    hive: windows_sys::Win32::System::Registry::HKEY,
    list: &str,
    view: u32,
    shown: &Path,
    programs: &[PathBuf],
) -> io::Result<()> {
    use crate::Core::catalog::system::{inventory_string, open_key, string, subkey_name};
    let root = match open_key(hive, list, view) {
        Ok(Some(k)) => k,
        Ok(None) => return Ok(()),
        Err(code) => {
            plan.issues
                .add(shown, "", REGISTRY_KEY, i32::try_from(code).ok());
            return Ok(());
        }
    };
    let mut buf = vec![0; 256];
    for index in 0.. {
        if !plan.budget()? {
            break;
        }
        let sub = match subkey_name(&root, index, &mut buf) {
            Ok(Some(k)) => k,
            Ok(None) => break,
            Err(_) => {
                plan.issues.add(
                    shown,
                    "",
                    "The installed app registry list could not be read.",
                    None,
                );
                break;
            }
        };
        let entry = shown.join(&sub);
        let k = match open_key(hive, &format!(r"{list}\{sub}"), view) {
            Ok(Some(k)) => k,
            // Removed while the list was read.
            Ok(None) => continue,
            Err(code) => {
                plan.issues
                    .add(&entry, "", REGISTRY_KEY, i32::try_from(code).ok());
                continue;
            }
        };
        let name = match inventory_string(&k, "DisplayName") {
            Ok(Some(name)) if title(&name) => name,
            // Windows components and updates often have no name to show.
            Ok(_) => continue,
            Err(()) => {
                plan.issues.add(&entry, "", REGISTRY_DETAILS, None);
                continue;
            }
        };
        plan.remember(&name, &name);
        let uninstaller = string(&k, "UninstallString")
            .and_then(|line| crate::Core::engine::uninstalled::command(&line))
            .map(|(program, _)| program);
        plan.installed
            .push((name.clone(), uninstaller.into_iter().collect()));
        let path = match inventory_string(&k, "InstallLocation") {
            Ok(Some(path)) => path,
            Ok(None) => continue,
            Err(()) => {
                plan.issues.add(&entry, &name, REGISTRY_DETAILS, None);
                continue;
            }
        };
        let path = crate::Core::platform::long_path(Path::new(path.trim().trim_matches('"')));
        // An uninstall key can be written by a normal user. Only accept a
        // descendant of an installation container; never crawl an arbitrary
        // registry-provided home directory, drive, or system folder.
        if acceptable(&path)
            && programs.iter().any(|base| {
                let base = key(base);
                let k = key(&path);
                k != base && k.starts_with(base)
            })
        {
            if let Some(leaf) = path.file_name().and_then(|s| s.to_str()) {
                plan.remember(&name, leaf);
            }
            if let Some((_, paths)) = plan.installed.last_mut() {
                paths.push(path.clone());
            }
            plan.insert(path, &name, Essential, Source::Installed);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn discover(plan: &mut Plan<'_>) -> io::Result<()> {
    use crate::Core::catalog::system::{folder, steam_folder};
    use windows_sys::Win32::{System::Registry::*, UI::Shell::*};
    let local = folder(&FOLDERID_LocalAppData);
    let programs = [
        folder(&FOLDERID_ProgramFiles),
        folder(&FOLDERID_ProgramFilesX86),
        local.as_ref().map(|p| p.join("Programs")),
    ];
    let containers: Vec<PathBuf> = programs.iter().flatten().cloned().collect();
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    for (hive, view) in [
        (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
        (HKEY_CURRENT_USER, 0),
    ] {
        let branch = match view {
            KEY_WOW64_64KEY => "HKEY_LOCAL_MACHINE (64-bit)",
            KEY_WOW64_32KEY => "HKEY_LOCAL_MACHINE (32-bit)",
            _ => "HKEY_CURRENT_USER",
        };
        let registry = PathBuf::from(format!(r"{branch}\{UNINSTALL}"));
        installed(plan, hive, UNINSTALL, view, &registry, &containers)?;
    }
    let mut steam = BTreeMap::new();
    if let Some(path) = steam_folder()
        && acceptable(&path)
    {
        steam.insert(key(&path), path);
    }
    for base in programs.iter().flatten() {
        let p = base.join("Steam");
        steam.insert(key(&p), p);
    }
    for base in steam.values() {
        plan.steam(base)?;
    }
    for (base, kind) in programs
        .iter()
        .flatten()
        .map(|p| (p.clone(), Essential))
        .chain(
            [
                (local.clone(), User),
                (folder(&FOLDERID_RoamingAppData), User),
                (folder(&FOLDERID_LocalAppDataLow), User),
                (folder(&FOLDERID_ProgramData), Shared),
                (folder(&FOLDERID_SavedGames), User),
                (
                    folder(&FOLDERID_Documents).map(|p| p.join("My Games")),
                    User,
                ),
            ]
            .into_iter()
            .filter_map(|(base, k)| base.map(|p| (p, k))),
        )
    {
        plan.folders(&base, kind)?;
        for (sub, name) in [
            ("Google/Chrome", "Google Chrome"),
            ("Microsoft/Edge", "Microsoft Edge"),
            ("Mozilla/Firefox", "Mozilla Firefox"),
            ("Microsoft/Teams", "Microsoft Teams"),
            ("Microsoft/OneDrive", "Microsoft OneDrive"),
            ("Microsoft/VisualStudio", "Visual Studio"),
        ] {
            plan.insert(base.join(sub), name, kind, Source::Known);
        }
    }
    if let Some(local) = local {
        for package in plan.children(&local.join("Packages"))? {
            let Some(folder) = package.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let name = folder
                .rsplit_once('_')
                .map_or(folder, |(prefix, _)| prefix)
                .to_owned();
            plan.removals
                .entry(name.to_lowercase())
                .or_default()
                .package = Some(package.clone());
            plan.insert(package, &name, User, Source::Folder);
        }
    }
    Ok(())
}

fn classify(parent: Kind, path: &Path, directory: bool) -> Kind {
    if parent == Workshop || parent == Cache || parent == Logs {
        return parent;
    }
    if !directory {
        return if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("log"))
        {
            Logs
        } else {
            parent
        };
    }
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return parent;
    };
    match name.to_ascii_lowercase().as_str() {
        "cache" | "caches" | "cache_data" | "code cache" | "gpucache" | "shadercache"
        | "shader cache" | "dawncache" | "webcache" | "htmlcache" | "localcache"
        | "cachestorage" | "cache2" => Cache,
        "log" | "logs" | "crash reports" | "crashdumps" | "crashpad" => Logs,
        "profiles" | "user data" | "saves" | "saved games" | "userdata" | "localstate"
        | "roamingstate" => User,
        "redist" | "_commonredist" | "shared" => Shared,
        _ => parent,
    }
}

/// What a folder counts as.
struct Spot {
    kind: Kind,
    /// The folder that gave it this kind.
    category: Arc<Path>,
    depth: usize,
}

/// What one folder holds. Files are matched with the other folders later.
struct Counted {
    kind: Kind,
    category: Arc<Path>,
    /// Log files count for the folder they are in.
    folder: Arc<Path>,
    /// Identity, size and whether it is a log.
    files: Vec<((u64, u64), u64, bool)>,
    issues: Issues,
}

impl Counted {
    fn new(path: &Path, kind: Kind, category: Arc<Path>) -> Self {
        Self {
            kind,
            folder: if *category == *path {
                category.clone()
            } else {
                path.into()
            },
            category,
            files: Vec::new(),
            issues: Issues::default(),
        }
    }
}

/// Reads the folders of every app.
struct Meter<'a> {
    plan: &'a Plan<'a>,
    roots: &'a [&'a Root],
    limit: usize,
    entries: AtomicUsize,
    limited: AtomicBool,
}

impl Meter<'_> {
    fn full(&self) -> bool {
        let full = self.entries.load(Ordering::Relaxed) >= self.limit;
        if full {
            self.limited.store(true, Ordering::Relaxed);
        }
        full
    }
}

impl Survey for Meter<'_> {
    /// The app, and the folders that lead to it.
    type Tree = (usize, Vec<DirGuard>);
    type Place = Spot;
    type Found = Counted;
    type Output = io::Result<Vec<Counted>>;

    fn begin(&self, index: usize) -> Begin<Self> {
        let root = self.roots[index];
        if self.full() {
            return Begin::Done(Ok(Vec::new()));
        }
        let category: Arc<Path> = root.path.as_path().into();
        let mut found = Counted::new(&root.path, root.kind, category.clone());
        let opened = spacemap::hold_read_directories(&root.path).and_then(|guards| {
            let frame = Frame::open(&root.path, None);
            // A folder that disappears after its parents were opened is
            // reported. One that was never there isn't.
            frame
                .map(|frame| (guards, frame))
                .inspect_err(|e| found.issues.error(&root.path, &root.name, e))
        });
        match opened {
            Ok((guards, frame)) => Begin::Walk {
                tree: (index, guards),
                root: frame,
                place: Spot {
                    kind: root.kind,
                    category,
                    depth: 1,
                },
                found,
            },
            Err(e) => {
                if found.issues.total == 0 && e.kind() != io::ErrorKind::NotFound {
                    found.issues.error(&root.path, &root.name, &e);
                }
                Begin::Done(Ok(vec![found]))
            }
        }
    }

    fn open(
        &self,
        tree: &Self::Tree,
        path: &Path,
        expected: Option<u64>,
        spot: &Spot,
    ) -> Opened<Counted> {
        let mut found = Counted::new(path, spot.kind, spot.category.clone());
        match Frame::open(path, expected) {
            Ok(frame) => Opened::Folder(frame, found),
            Err(e) => {
                found.issues.error(path, &self.roots[tree.0].name, &e);
                Opened::Skip(Some(found))
            }
        }
    }

    fn list(
        &self,
        tree: &Self::Tree,
        folder: &mut Folder<'_, Self>,
        spot: &Spot,
        found: &mut Counted,
    ) -> io::Result<()> {
        let name = &self.roots[tree.0].name;
        let issues = &mut found.issues;
        while !self.full() {
            folder.go_on()?;
            let entry = match folder.next_inventory(|p, r, code| issues.add(p, name, r, code)) {
                Ok(Some(entry)) => entry,
                Ok(None) => break,
                Err(e) => {
                    issues.listing(folder.path(), name, &e);
                    break;
                }
            };
            self.entries.fetch_add(1, Ordering::Relaxed);
            match entry {
                Entry::Skipped => (), // The inventory callback already recorded it.
                Entry::Directory(path, expected) => {
                    let deep = spot.depth >= MAX_DEPTH;
                    if deep || path.as_os_str().len() > 2048 {
                        let reason = if deep { DEPTH_LIMIT } else { LENGTH_LIMIT };
                        issues.add(&path, name, reason, None);
                        self.limited.store(true, Ordering::Relaxed);
                        continue;
                    }
                    if self.plan.roots.contains_key(&key(&path)) {
                        continue;
                    }
                    if !crate::Core::engine::fs_guard::regular_absolute(&path) {
                        issues.add(&path, name, "The location could not be verified.", None);
                        continue;
                    }
                    let kind = classify(spot.kind, &path, true);
                    let category = if kind == spot.kind {
                        spot.category.clone()
                    } else {
                        path.as_path().into()
                    };
                    let depth = spot.depth + 1;
                    folder.enter(
                        path,
                        expected,
                        Spot {
                            kind,
                            category,
                            depth,
                        },
                    );
                }
                Entry::File(path, len, id, _) => {
                    if id.1 == 0 {
                        issues.add(
                            &path,
                            name,
                            "This file has no reliable identity for counting it once.",
                            None,
                        );
                        continue;
                    }
                    let log = classify(spot.kind, &path, false) != spot.kind;
                    found.files.push((id, len, log));
                }
            }
        }
        Ok(())
    }

    fn files(&self, _: &Self::Tree, _: Vec<Entry>) -> io::Result<Counted> {
        unreachable!("app storage never opens a file")
    }

    fn finish(
        &self,
        _: usize,
        tree: &Self::Tree,
        found: io::Result<Parts<Counted>>,
    ) -> Self::Output {
        let found = found?;
        spacemap::revalidate_read_directories(&tree.1)?;
        let mut folders = Vec::new();
        found.all(|folder| folders.push(folder));
        Ok(folders)
    }
}

#[derive(Default)]
struct Count {
    seen: HashSet<(u64, u64)>,
    parts: BTreeMap<(String, Kind, PathBuf), (u64, u64)>,
    issues: Issues,
    limited: bool,
}

impl Count {
    /// Add an app's folders. A file with several names counts for the first.
    fn add(&mut self, root: &Root, folders: Vec<Counted>) {
        for folder in folders {
            self.issues.append(folder.issues);
            if self.parts.len() >= MAX_PARTS {
                self.limited |= !folder.files.is_empty();
                continue;
            }
            let mut sums = [(0u64, 0u64); 2];
            for (id, len, log) in folder.files {
                if self.seen.insert(id) {
                    let (bytes, files) = &mut sums[usize::from(log)];
                    *bytes = bytes.saturating_add(len);
                    *files += 1;
                }
            }
            for ((bytes, files), (kind, path)) in sums
                .into_iter()
                .zip([(folder.kind, &folder.category), (Logs, &folder.folder)])
            {
                if files == 0 {
                    continue;
                }
                let part = self
                    .parts
                    .entry((root.name.clone(), kind, path.to_path_buf()))
                    .or_default();
                part.0 = part.0.saturating_add(bytes);
                part.1 += files;
            }
        }
    }

    fn finish(self) -> Inventory {
        let mut grouped = BTreeMap::new();
        for ((name, kind, folder), (bytes, files)) in self.parts {
            let app = grouped
                .entry(name.to_lowercase())
                .or_insert_with(|| Profile {
                    name,
                    bytes: 0,
                    files: 0,
                    parts: vec![],
                    removal: None,
                });
            app.bytes = app.bytes.saturating_add(bytes);
            app.files += files;
            app.parts.push(Part {
                kind,
                folder,
                bytes,
                files,
            });
        }
        let mut apps: Vec<_> = grouped.into_values().collect();
        for app in &mut apps {
            app.parts.sort_by_key(|part| std::cmp::Reverse(part.bytes));
        }
        apps.sort_by_key(|app| std::cmp::Reverse(app.bytes));
        Inventory {
            apps,
            skipped: self.issues.total,
            issues: self.issues.rows,
            limited: self.limited,
        }
    }
}

fn measure(plan: &Plan<'_>, limit: usize) -> io::Result<Inventory> {
    check(plan.stop)?;
    let mut count = Count {
        issues: plan.issues.clone(),
        limited: plan.limited,
        ..Default::default()
    };
    // Explicit application/game locations get first claim on hard links.
    let mut roots: Vec<_> = plan.roots.values().collect();
    roots.sort_by_key(|root| std::cmp::Reverse(root.source));
    let mut lanes = Lanes::default();
    let places: Vec<_> = roots.iter().map(|root| lanes.drive(&root.path)).collect();
    let meter = Meter {
        plan,
        roots: &roots,
        limit,
        entries: AtomicUsize::new(0),
        limited: AtomicBool::new(false),
    };
    let threads = threads::Plan::new(lanes.media);
    walk::walk(&meter, threads, &places, plan.stop, |next| {
        for root in &roots {
            let folders = next().ok_or(io::ErrorKind::Interrupted)?;
            count.add(root, folders?);
        }
        io::Result::Ok(())
    })?;
    check(plan.stop)?;
    count.limited |= meter.limited.load(Ordering::Relaxed);
    let mut inventory = count.finish();
    for app in &mut inventory.apps {
        app.removal = plan.removal(&app.name);
    }
    Ok(inventory)
}

pub(crate) fn scan(stop: &AtomicBool) -> io::Result<Inventory> {
    #[cfg(windows)]
    {
        let mut plan = Plan::new(stop);
        discover(&mut plan)?;
        measure(&plan, MAX_ENTRIES)
    }
    #[cfg(not(windows))]
    {
        check(stop)?;
        Err(io::ErrorKind::Unsupported.into())
    }
}

pub(crate) fn demo() -> Inventory {
    let mut count = Count::default();
    count.issues.add(
        Path::new(r"C:\ProgramData\Studio Canvas\Private"),
        "Studio Canvas",
        "Windows denied access to this location.",
        Some(5),
    );
    count.issues.add(
        Path::new(r"C:\Users\Demo\AppData\Local\Orbit Browser\Cache\Session"),
        "Orbit Browser",
        "This location was in use.",
        Some(32),
    );
    count.issues.add(
        Path::new(r"D:\SteamLibrary\steamapps\common\Northwind Valley\Mods"),
        "Northwind Valley",
        "Link recorded without following its target.",
        None,
    );
    for (name, kind, path, mib, files) in [
        (
            "Northwind Valley",
            Essential,
            r"D:\SteamLibrary\steamapps\common\Northwind Valley",
            32_400,
            9421,
        ),
        (
            "Northwind Valley",
            Workshop,
            r"D:\SteamLibrary\steamapps\workshop\content\782410",
            8900,
            1674,
        ),
        (
            "Northwind Valley",
            Cache,
            r"D:\SteamLibrary\steamapps\shadercache\782410",
            2650,
            788,
        ),
        (
            "Northwind Valley",
            User,
            r"C:\Users\Demo\Saved Games\Northwind Valley",
            720,
            98,
        ),
        (
            "Northwind Valley",
            Logs,
            r"C:\Users\Demo\AppData\Local\Northwind Valley\Logs",
            84,
            26,
        ),
        (
            "Studio Canvas",
            Essential,
            r"C:\Program Files\Studio Canvas",
            8820,
            3472,
        ),
        (
            "Studio Canvas",
            Shared,
            r"C:\ProgramData\Studio Canvas",
            1400,
            133,
        ),
        (
            "Studio Canvas",
            Cache,
            r"C:\Users\Demo\AppData\Local\Studio Canvas\Cache",
            4650,
            1360,
        ),
        (
            "Studio Canvas",
            User,
            r"C:\Users\Demo\AppData\Roaming\Studio Canvas",
            1250,
            287,
        ),
        (
            "Orbit Browser",
            User,
            r"C:\Users\Demo\AppData\Local\Orbit Browser\User Data",
            3400,
            728,
        ),
        (
            "Orbit Browser",
            Cache,
            r"C:\Users\Demo\AppData\Local\Orbit Browser\Cache",
            5100,
            3729,
        ),
        (
            "Orbit Browser",
            Essential,
            r"C:\Program Files\Orbit Browser",
            650,
            527,
        ),
        (
            "Steam",
            Essential,
            r"C:\Program Files (x86)\Steam",
            1365,
            1180,
        ),
        (
            "Steam",
            Cache,
            r"C:\Users\Demo\AppData\Local\Steam\htmlcache",
            1820,
            837,
        ),
        (
            "Notes & Co",
            User,
            r"C:\Users\Demo\AppData\Roaming\Notes & Co",
            1094,
            342,
        ),
        (
            "Notes & Co",
            Unknown,
            r"C:\Users\Demo\AppData\Local\Notes & Co",
            365,
            38,
        ),
        (
            "Pocket Radio",
            Cache,
            r"C:\Users\Demo\AppData\Local\Pocket Radio\Cache",
            712,
            1200,
        ),
        (
            "Pocket Radio",
            Essential,
            r"C:\Users\Demo\AppData\Local\Programs\Pocket Radio",
            181,
            402,
        ),
        (
            "Lumen Chat",
            User,
            r"C:\Users\Demo\AppData\Roaming\Lumen Chat",
            492,
            489,
        ),
        (
            "Lumen Chat",
            Cache,
            r"C:\Users\Demo\AppData\Local\Lumen Chat\GPUCache",
            248,
            321,
        ),
        (
            "Field Journal",
            User,
            r"C:\Users\Demo\AppData\Roaming\Field Journal",
            346,
            221,
        ),
    ] {
        count
            .parts
            .insert((name.into(), kind, path.into()), (mib * 1024 * 1024, files));
    }
    let mut inventory = count.finish();
    for app in &mut inventory.apps {
        app.removal = Some(Removal::default());
    }
    inventory
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            static ID: AtomicUsize = AtomicUsize::new(0);
            let p = std::env::temp_dir().join(format!(
                "sc-footprint-{}-{}",
                std::process::id(),
                ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&p).unwrap();
            Self(p)
        }
        fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> PathBuf {
            let p = self.0.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, bytes).unwrap();
            p
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_an_app_that_something_can_uninstall_has_the_button() {
        let fixture = Fixture::new();
        for file in [
            "Programs/Git/git.exe",
            "Programs/Canvas/canvas.exe",
            "Programs/Loose/tool.exe",
            "Data/Canvas/settings.ini",
            "Data/cache-of-something/a.bin",
        ] {
            fixture.write(file, b"123");
        }
        let programs = fixture.0.join("Programs");
        let stop = AtomicBool::new(false);
        let mut plan = Plan::new(&stop);
        plan.folders(&programs, Essential).unwrap();
        plan.folders(&fixture.0.join("Data"), User).unwrap();
        plan.installed = vec![
            (
                "Git version 2.52".into(),
                vec![programs.join("Git/unins000.exe")],
            ),
            ("Canvas".into(), vec![]),
        ];
        let data = measure(&plan, 100).unwrap();
        let removal = |name: &str| {
            let app = data.apps.iter().find(|app| app.name == name).unwrap();
            app.removal.as_ref()
        };
        assert_eq!(removal("Git").unwrap().programs, [programs.join("Git")]);
        assert_eq!(
            removal("Canvas").unwrap().programs,
            [programs.join("Canvas")]
        );
        assert!(removal("Loose").is_none());
        assert!(removal("cache-of-something").is_none());
    }

    #[test]
    fn manifest_files_are_not_registered_as_app_folders() {
        let fixture = Fixture::new();
        let file = fixture.write("appmanifest_42.acf", b"data");
        fixture.write("RealApp/program.exe", b"123");
        let stop = AtomicBool::new(false);
        let mut plan = Plan::new(&stop);
        assert_eq!(plan.discover_entries(&fixture.0, true).unwrap(), vec![file]);
        plan.folders(&fixture.0, Essential).unwrap();
        assert_eq!(plan.roots.len(), 1);
        let data = measure(&plan, 100).unwrap();
        assert_eq!(data.skipped, 0);
        assert_eq!(data.apps[0].name, "RealApp");
    }

    #[test]
    fn folders_that_windows_keeps_for_every_app_are_not_apps() {
        let fixture = Fixture::new();
        fixture.write("CrashDumps/game.exe.1.dmp", b"12345");
        fixture.write("D3DSCache/a/cache.val", b"123");
        fixture.write("RealApp/data", b"1");
        let stop = AtomicBool::new(false);
        let mut plan = Plan::new(&stop);
        plan.folders(&fixture.0, User).unwrap();
        let data = measure(&plan, 100).unwrap();
        let apps: Vec<_> = data
            .apps
            .iter()
            .map(|a| (a.name.as_str(), a.bytes))
            .collect();
        assert_eq!(apps, [(SHARED, 8), ("RealApp", 1)]);
        assert!(data.apps[0].parts.iter().all(|part| part.kind == Shared));
    }

    #[cfg(windows)]
    #[test]
    fn unreadable_registry_entries_are_listed_and_each_file_counts_once() {
        use std::ptr::null_mut;
        use windows_sys::Win32::{
            Foundation::{ERROR_ACCESS_DENIED, ERROR_SUCCESS, LocalFree},
            Security::{
                Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
                DACL_SECURITY_INFORMATION,
            },
            System::Registry::*,
        };
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let f = Fixture::new();
        f.write("Programs/Studio/app.exe", b"12345");
        f.write("Programs/Locked App/data", b"123");
        let top = format!(
            r"Software\SpaceClarity-Test-{}-{}",
            std::process::id(),
            f.0.file_name().unwrap().to_string_lossy()
        );
        let list = format!(r"{top}\Uninstall");
        // SAFETY: each key handle is checked and closed, and every buffer is
        // NUL-terminated or passed with its exact length.
        unsafe {
            let create = |path: &str| {
                let mut key = null_mut();
                let code = RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    wide(path).as_ptr(),
                    0,
                    null_mut(),
                    0,
                    KEY_ALL_ACCESS,
                    std::ptr::null(),
                    &mut key,
                    null_mut(),
                );
                assert_eq!(code, ERROR_SUCCESS);
                key
            };
            let text = |key: HKEY, name: &str, value: &str| {
                let value = wide(value);
                let code = RegSetValueExW(
                    key,
                    wide(name).as_ptr(),
                    0,
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                );
                assert_eq!(code, ERROR_SUCCESS);
            };
            let permissions = |key: HKEY, sddl: &str| {
                let mut sd = null_mut();
                assert_ne!(
                    ConvertStringSecurityDescriptorToSecurityDescriptorW(
                        wide(sddl).as_ptr(),
                        1,
                        &mut sd,
                        null_mut()
                    ),
                    0
                );
                let code = RegSetKeySecurity(key, DACL_SECURITY_INFORMATION, sd);
                LocalFree(sd);
                assert_eq!(code, ERROR_SUCCESS);
            };
            let studio = create(&format!(r"{list}\Studio"));
            text(studio, "DisplayName", "Studio");
            let location = f.0.join("Programs").join("Studio");
            text(studio, "InstallLocation", &location.to_string_lossy());
            RegCloseKey(studio);
            // An entry this account may not read.
            let locked = create(&format!(r"{list}\Locked"));
            text(locked, "DisplayName", "Locked App");
            permissions(locked, "D:P(D;;0x9;;;WD)(A;;KA;;;WD)");
            RegCloseKey(locked);
            // A name stored as a number can't be read as text.
            let mistyped = create(&format!(r"{list}\Mistyped"));
            let number = 1u32.to_ne_bytes();
            assert_eq!(
                RegSetValueExW(
                    mistyped,
                    wide("DisplayName").as_ptr(),
                    0,
                    REG_DWORD,
                    number.as_ptr(),
                    4
                ),
                ERROR_SUCCESS
            );
            RegCloseKey(mistyped);

            let stop = AtomicBool::new(false);
            let mut plan = Plan::new(&stop);
            let shown = PathBuf::from(format!(r"HKEY_CURRENT_USER\{list}"));
            let scanned = installed(
                &mut plan,
                HKEY_CURRENT_USER,
                &list,
                0,
                &shown,
                &[f.0.join("Programs")],
            );
            // The folders found by name include the one the registry named.
            let found = scanned.and_then(|()| plan.folders(&f.0.join("Programs"), Essential));
            let data = found.and_then(|()| measure(&plan, 100));

            let mut opened = null_mut();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide(&format!(r"{list}\Locked")).as_ptr(),
                0,
                0x40000, // WRITE_DAC
                &mut opened,
            ) == ERROR_SUCCESS
            {
                permissions(opened, "D:P(A;;KA;;;WD)");
                RegCloseKey(opened);
            }
            assert_eq!(
                RegDeleteTreeW(HKEY_CURRENT_USER, wide(&top).as_ptr()),
                ERROR_SUCCESS
            );
            RegDeleteKeyW(HKEY_CURRENT_USER, wide(&top).as_ptr());

            let data = data.unwrap();
            let locked = data
                .issues
                .iter()
                .find(|i| Path::new(&i.path) == shown.join("Locked"))
                .expect("the unreadable entry is listed");
            assert_eq!(locked.reason, REGISTRY_KEY);
            assert_eq!(locked.os_error, Some(ERROR_ACCESS_DENIED as i32));
            assert!(data.issues.iter().any(|i| {
                Path::new(&i.path) == shown.join("Mistyped") && i.reason == REGISTRY_DETAILS
            }));
            assert_eq!(data.skipped, 2);
            let apps = data
                .apps
                .iter()
                .map(|a| (a.name.as_str(), a.bytes, a.files))
                .collect::<Vec<_>>();
            assert_eq!(apps, [("Studio", 5, 1), ("Locked App", 3, 1)]);
        }
    }

    #[test]
    fn combines_profiles_breaks_out_caches_and_deduplicates_links() {
        let f = Fixture::new();
        let binary = f.write("Programs/Studio/app.exe", b"12345");
        f.write("Local/Studio/Cache/one", b"1234");
        f.write("Local/Studio/Logs/error.log", b"123");
        f.write("Local/Studio/profile", b"12");
        fs::hard_link(&binary, f.0.join("Local/Studio/link")).unwrap();
        let stop = AtomicBool::new(false);
        let mut plan = Plan::new(&stop);
        plan.remember("Studio", "Studio");
        plan.folders(&f.0.join("Programs"), Essential).unwrap();
        plan.folders(&f.0.join("Local"), User).unwrap();
        plan.insert(
            f.0.join("Programs/Studio"),
            "Studio",
            Essential,
            Source::Installed,
        );
        plan.insert(f.0.join("Programs"), "Vendor", Shared, Source::Folder);
        let data = measure(&plan, 100).unwrap();
        assert_eq!(data.apps.len(), 1);
        let app = &data.apps[0];
        assert_eq!((app.name.as_str(), app.bytes, app.files), ("Studio", 14, 4));
        assert_eq!(
            app.parts
                .iter()
                .map(|p| (p.kind, p.bytes))
                .collect::<Vec<_>>(),
            [(Essential, 5), (Cache, 4), (Logs, 3), (User, 2)]
        );
        assert_eq!(fs::read(binary).unwrap(), b"12345");
        assert!(!data.limited);
    }

    #[test]
    fn game_manifest_joins_external_library_workshop_shaders_and_saves() {
        let f = Fixture::new();
        let lib = f.0.join("Elsewhere");
        f.write(
            "Steam/steamapps/libraryfolders.vdf",
            format!(
                r#""libraryfolders" {{ "1" {{ "path" "{}" }} }}"#,
                lib.to_string_lossy().replace('\\', "\\\\")
            ),
        );
        f.write(
            "Elsewhere/steamapps/appmanifest_77.acf",
            br#""AppState" { "appid" "77" "installdir" "Game" "name" "Test game" }"#,
        );
        f.write(
            "Elsewhere/steamapps/appmanifest_78.acf",
            br#""AppState" { "appid" "78" "installdir" "../wrong" "name" "Bad game" }"#,
        );
        f.write("Elsewhere/steamapps/common/Game/app", b"1234");
        f.write("Elsewhere/steamapps/wrong/file", b"must not count");
        f.write("Elsewhere/steamapps/workshop/content/77/mod", b"123");
        f.write("Elsewhere/steamapps/shadercache/77/cache", b"12");
        f.write("Steam/userdata/12345/77/save", b"1");
        let stop = AtomicBool::new(false);
        let mut plan = Plan::new(&stop);
        plan.steam(&f.0.join("Steam")).unwrap();
        let data = measure(&plan, 100).unwrap();
        assert_eq!(data.apps.len(), 1);
        let app = &data.apps[0];
        assert_eq!(
            (app.name.as_str(), app.bytes, app.files),
            ("Test game", 10, 4)
        );
        assert_eq!(
            app.parts.iter().map(|p| p.kind).collect::<Vec<_>>(),
            [Essential, Workshop, Cache, User]
        );
        // Steam uninstalls it by its number. The manifest is gone afterwards.
        assert_eq!(
            app.removal.as_ref().unwrap().game,
            Some((77, lib.join("steamapps/appmanifest_77.acf")))
        );
    }

    #[test]
    fn conflict_assigned_once_to_shared_and_budgets_are_visible() {
        let f = Fixture::new();
        f.write("common/a", b"a");
        f.write("common/b", b"b");
        let stop = AtomicBool::new(false);
        let mut plan = Plan::new(&stop);
        for name in ["App A", "App B"] {
            plan.insert(f.0.join("common"), name, Essential, Source::Installed);
        }
        let data = measure(&plan, 1).unwrap();
        assert!(data.limited);
        assert_eq!(data.apps[0].name, SHARED);
        assert_eq!(data.apps[0].parts[0].kind, Shared);
        assert_eq!(data.apps[0].bytes, 1);
        plan.remaining = 0;
        assert!(plan.children(&f.0).unwrap().is_empty());
        assert!(plan.limited);
        stop.store(true, Ordering::Relaxed);
        assert_eq!(
            measure(&plan, 100).unwrap_err().kind(),
            io::ErrorKind::Interrupted
        );
    }

    #[cfg(unix)]
    #[test]
    fn neither_nested_links_nor_linked_roots_are_followed() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        f.write("ordinary/keep", b"123");
        f.write("other/private", b"unrelated data");
        symlink(f.0.join("other"), f.0.join("ordinary/link")).unwrap();
        symlink(f.0.join("other"), f.0.join("redirected")).unwrap();
        let stop = AtomicBool::new(false);
        let mut plan = Plan::new(&stop);
        plan.insert(f.0.join("ordinary"), "App", Essential, Source::Folder);
        plan.insert(f.0.join("redirected"), "Link", Unknown, Source::Folder);
        let data = measure(&plan, 100).unwrap();
        assert_eq!(data.apps.len(), 1);
        assert_eq!(data.apps[0].bytes, 3);
        assert_eq!(data.skipped, 2);
        assert_eq!(data.issues.len(), 2);
        assert!(data.issues.iter().any(|i| i.app == "App"
            && Path::new(&i.path) == f.0.join("ordinary/link")
            && i.reason == "Link recorded without following its target."));
        assert!(
            data.issues
                .iter()
                .any(|i| i.app == "Link" && Path::new(&i.path) == f.0.join("redirected"))
        );
    }

    #[test]
    fn skipped_details_preserve_errors_and_totals_when_bounded() {
        let mut issues = Issues::default();
        let error = io::Error::from_raw_os_error(5);
        issues.error(Path::new("folder\\file\nname"), "App", &error);
        assert_eq!(issues.rows[0].os_error, Some(5));
        assert!(!issues.rows[0].path.contains('\n'));
        for _ in 0..MAX_ISSUES + 1 {
            issues.add(Path::new("item"), "", LENGTH_LIMIT, None);
        }
        assert_eq!(issues.rows.len(), MAX_ISSUES);
        assert_eq!(issues.total, MAX_ISSUES + 2);
        let mut limited = Issues {
            bytes: MAX_ISSUE_BYTES - 1,
            ..Default::default()
        };
        limited.add(Path::new("item"), "", LENGTH_LIMIT, None);
        assert_eq!(limited.total, 1);
        assert!(limited.rows.is_empty());
    }

    #[test]
    fn malformed_game_record_has_a_path_even_without_a_measured_app() {
        let f = Fixture::new();
        let file = f.write("steamapps/appmanifest_42.acf", b"invalid");
        let stop = AtomicBool::new(false);
        let mut plan = Plan::new(&stop);
        plan.steam(&f.0).unwrap();
        let data = measure(&plan, 100).unwrap();
        assert!(data.apps.is_empty());
        assert_eq!(data.skipped, 1);
        assert_eq!(data.issues.len(), 1);
        assert_eq!(Path::new(&data.issues[0].path), file);
        assert_eq!(data.issues[0].reason, MANIFEST);
    }

    #[test]
    fn demo_totals_match_visible_parts() {
        let data = demo();
        assert!(data.apps.len() > 5);
        assert_eq!((data.skipped, data.issues.len()), (3, 3));
        for app in data.apps {
            assert_eq!(app.bytes, app.parts.iter().map(|p| p.bytes).sum::<u64>());
            assert_eq!(app.files, app.parts.iter().map(|p| p.files).sum::<u64>());
        }
    }
}
