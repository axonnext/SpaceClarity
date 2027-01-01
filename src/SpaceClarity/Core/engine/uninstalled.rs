//! The app's own uninstaller does the uninstalling. Only a fresh inventory of
//! folders in AppData that had the app's name before is reviewed here later.
//! These capabilities never come from imported files or the presentation.
use super::*;
use crate::Core::footprint::Removal;
#[cfg(any(windows, test))]
use follow::{Follow, Look};
use std::sync::Mutex;

#[cfg(any(windows, test))]
mod follow;

const CHECK_FAILED: &str = "Removal could not be verified. No files were moved.";
#[cfg(windows)]
const STILL_INSTALLED: &str = "Still installed. Finish uninstalling and check again.";
#[cfg(any(windows, test))]
const OPENED: &str = "Finish uninstalling in the window that opened. SpaceClarity goes on by itself when the app is gone.";
const NONE: &str = "No eligible leftovers were found.";
#[cfg(windows)]
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

#[cfg(any(windows, test))]
fn product_code(value: &str) -> bool {
    value.len() == 38
        && value.bytes().enumerate().all(|(i, b)| match i {
            0 => b == b'{',
            37 => b == b'}',
            9 | 14 | 19 | 24 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// The program that an uninstall command starts, and what it is given.
/// Without quotes, a space can belong to the path or end it. Windows takes
/// the first file that fits, such as C:\Program.exe. This takes the last.
#[cfg(any(windows, test))]
pub(crate) fn command(line: &str) -> Option<(PathBuf, String)> {
    let line = line.trim();
    let program = |name: &str| {
        let path = Path::new(name);
        (name.to_ascii_lowercase().ends_with(".exe")
            && regular_absolute(path)
            && catalog::local_volume(path)
            && fs::metadata(path).is_ok_and(|meta| meta.is_file()))
        .then(|| path.to_owned())
    };
    if let Some(rest) = line.strip_prefix('"') {
        let (name, args) = rest.split_once('"')?;
        return Some((program(name)?, args.trim().to_owned()));
    }
    [line.len()]
        .into_iter()
        .chain(line.rmatch_indices(' ').map(|(end, _)| end))
        .find_map(|end| Some((program(&line[..end])?, line[end..].trim().to_owned())))
}

/// Windows Installer and rundll32 are usually registered without their path.
/// An ordinary Windows Installer entry opens its change and repair window, so
/// the app is taken off by its product code instead.
#[cfg(any(windows, test))]
fn windows_command(system: &Path, key: &str, line: &str) -> Option<(PathBuf, String)> {
    let line = line.trim();
    let (name, args) = line
        .split_once([' ', '/'])
        .map_or((line, ""), |(name, _)| (name, line[name.len()..].trim()));
    let name = name.trim_matches('"').to_ascii_lowercase();
    let args = match name.strip_suffix(".exe").unwrap_or(&name) {
        "msiexec" => {
            let plain = args.to_ascii_lowercase().replace([' ', '"'], "");
            let code = key.to_ascii_lowercase();
            let usual = ["/i", "/x"]
                .iter()
                .any(|option| plain.strip_prefix(option) == Some(code.as_str()));
            if product_code(key) && usual {
                format!("/x {key} /norestart")
            } else {
                args.to_owned()
            }
        }
        "rundll32" => args.to_owned(),
        _ => return None,
    };
    let program = system.join(if name.starts_with("msi") {
        "msiexec.exe"
    } else {
        "rundll32.exe"
    });
    (!args.is_empty()).then_some((program, args))
}

/// One entry in the list of installed apps that Windows keeps.
#[cfg(any(windows, test))]
#[derive(Clone, Default)]
struct Registration {
    view: u32,
    key: String,
    name: String,
    folder: Option<PathBuf>,
    /// How its uninstaller is started. An app that Windows doesn't let people
    /// uninstall has none.
    start: Option<(PathBuf, String)>,
}

#[cfg(any(windows, test))]
impl Registration {
    fn inside(&self, programs: &[PathBuf]) -> bool {
        self.folder
            .iter()
            .chain(self.start.iter().map(|(program, _)| program))
            .any(|path| {
                programs
                    .iter()
                    .any(|folder| catalog::underneath(path, folder))
            })
    }
}

/// The app's entry. The Apps page can know an app by its program folder only,
/// so an entry from there counts if no other has the name. Nothing is started
/// when more than one fits.
#[cfg(any(windows, test))]
fn choose(mut all: Vec<Registration>, app: &str, programs: &[PathBuf]) -> Option<Registration> {
    if all.iter().any(|entry| entry.name.eq_ignore_ascii_case(app)) {
        all.retain(|entry| entry.name.eq_ignore_ascii_case(app));
        if all.len() > 1 {
            all.retain(|entry| entry.inside(programs));
        }
    } else {
        all.retain(|entry| entry.inside(programs));
    }
    (all.len() == 1).then(|| all.remove(0))
}

#[cfg(windows)]
fn hive(view: u32) -> windows_sys::Win32::System::Registry::HKEY {
    use windows_sys::Win32::System::Registry::*;
    if view == 0 {
        HKEY_CURRENT_USER
    } else {
        HKEY_LOCAL_MACHINE
    }
}

/// Every app that Windows lists for this account and for everyone.
#[cfg(windows)]
fn registered(stop: &AtomicBool) -> Result<Vec<Registration>, ()> {
    use windows_sys::Win32::System::Registry::*;
    let mut found = Vec::new();
    for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY, 0] {
        found.extend(listed(hive(view), UNINSTALL, view, stop)?);
    }
    Ok(found)
}

/// The apps in one of the lists. An entry that can't be read is left out.
#[cfg(windows)]
fn listed(
    hive: windows_sys::Win32::System::Registry::HKEY,
    list: &str,
    view: u32,
    stop: &AtomicBool,
) -> Result<Vec<Registration>, ()> {
    use crate::Core::catalog::system::{inventory_string, open, string, subkey_name, switched_on};
    let system = platform::system_folder().map_err(|_| ())?;
    let mut found = Vec::new();
    let Some(root) = open(hive, list, view)? else {
        return Ok(found);
    };
    let mut buf = vec![0; 256];
    for i in 0.. {
        if i > 32_768 || stopped(stop) {
            return Err(());
        }
        let Some(key) = subkey_name(&root, i, &mut buf)? else {
            break;
        };
        let Ok(Some(entry)) = open(hive, &format!(r"{list}\{key}"), view) else {
            continue;
        };
        let Ok(Some(name)) = inventory_string(&entry, "DisplayName") else {
            continue;
        };
        let folder = string(&entry, "InstallLocation")
            .map(|path| platform::long_path(Path::new(path.trim().trim_matches('"'))))
            .filter(|path| path.is_absolute());
        let fixed = switched_on(&entry, "NoRemove") || switched_on(&entry, "SystemComponent");
        let start = string(&entry, "UninstallString")
            .filter(|_| !fixed)
            .and_then(|line| windows_command(&system, &key, &line).or_else(|| command(&line)));
        found.push(Registration {
            view,
            key,
            name,
            folder,
            start,
        });
    }
    Ok(found)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Start = 1,
    Check,
    Pick,
    Confirm,
    Done,
}

/// How far an app is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Waiting,
    /// Its uninstaller was opened.
    Open,
    Gone,
    Kept,
}

impl State {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Waiting => "Waiting",
            Self::Open => "Uninstalling",
            Self::Gone => "Uninstalled",
            Self::Kept => "Still installed",
        }
    }
}

/// An app that was chosen on the Apps page.
#[derive(Clone)]
pub(crate) struct Target {
    pub(crate) app: String,
    pub(crate) state: State,
    #[cfg_attr(not(windows), allow(dead_code))]
    removal: Removal,
    #[cfg(windows)]
    registration: Option<Registration>,
    /// What the app's folders in AppData can be called.
    #[cfg(windows)]
    names: Vec<String>,
    #[cfg(windows)]
    before: Vec<(PathBuf, Identity)>,
}

impl Target {
    pub(crate) fn new(app: String, removal: Removal) -> Self {
        Self {
            app,
            state: State::Waiting,
            removal,
            #[cfg(windows)]
            registration: None,
            #[cfg(windows)]
            names: vec![],
            #[cfg(windows)]
            before: vec![],
        }
    }
}

/// What the window asks for and shows while the uninstallers run.
#[derive(Default)]
pub(crate) struct Watch {
    pub(crate) stop: AtomicBool,
    /// Go on without waiting for the app whose turn it is.
    pub(crate) skip: AtomicBool,
    shown: Mutex<Option<(Vec<State>, &'static str)>>,
}

impl Watch {
    #[cfg(any(windows, test))]
    fn show(&self, targets: &[Target], notice: &'static str) {
        let states = targets.iter().map(|target| target.state).collect();
        *self.shown.lock().unwrap_or_else(|e| e.into_inner()) = Some((states, notice));
    }

    /// How far each app is, if that changed since the last time.
    pub(crate) fn news(&self) -> Option<(Vec<State>, &'static str)> {
        self.shown.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

/// What was opened for an app.
#[cfg(any(windows, test))]
enum Opened {
    /// Its uninstaller, followed if Windows starts it for this program.
    Uninstaller(Option<Follow>),
    /// A page of Windows Settings, and what to do there.
    Settings(&'static str),
    /// The person said no, or nothing could be opened.
    Nothing,
}

pub(crate) struct Session {
    pub(crate) targets: Vec<Target>,
    pub(crate) stage: Stage,
    pub(crate) notice: &'static str,
    pub(crate) rows: Vec<Bucket>,
    pub(crate) moved: u64,
    pub(crate) skipped: u64,
    demo: bool,
}

pub(crate) struct Bucket {
    /// Which of the apps left it.
    pub(crate) app: usize,
    pub(crate) label: &'static str,
    pub(crate) path: PathBuf,
    pub(crate) bytes: u64,
    pub(crate) selected: bool,
    #[cfg(any(windows, test))]
    entries: Vec<Entry>,
    #[cfg(any(windows, test))]
    root: Option<(PathBuf, Identity)>,
}

impl Session {
    pub(crate) fn new(targets: Vec<Target>, demo: bool) -> Self {
        let notice = if targets.len() == 1 {
            "This opens the app’s own uninstaller. Remaining caches, logs and settings are shown here afterwards."
        } else {
            "This opens each app’s own uninstaller, one after the other. Remaining caches, logs and settings are shown here afterwards."
        };
        Self {
            targets,
            demo,
            stage: Stage::Start,
            notice,
            rows: Vec::new(),
            moved: 0,
            skipped: 0,
        }
    }

    /// Whether an app was taken off, so that the list isn't right any more.
    pub(crate) fn changed(&self) -> bool {
        !self.demo && self.targets.iter().any(|app| app.state == State::Gone)
    }

    pub(crate) fn toggle(&mut self, index: usize) {
        if self.stage == Stage::Pick
            && let Some(row) = self.rows.get_mut(index)
        {
            row.selected = !row.selected;
        }
    }

    pub(crate) fn next(&mut self, watch: &Watch) {
        if stopped(&watch.stop) {
            return;
        }
        if self.stage == Stage::Pick {
            if self.rows.iter().any(|r| r.selected) {
                self.stage = Stage::Confirm;
                self.notice = "Move the selected leftovers to the Recycle Bin? Removing settings resets your preferences for the app.";
            }
            return;
        }
        if self.demo {
            self.simulate();
            return;
        }
        #[cfg(windows)]
        {
            let result = match self.stage {
                Stage::Start => self.uninstall(watch),
                Stage::Check => self.check(watch),
                Stage::Confirm => catalog::with_user_access(|| self.recycle(&watch.stop))
                    .unwrap_or(Err(CHECK_FAILED)),
                _ => Ok(()),
            };
            if let Err(message) = result {
                self.notice = message;
                if self.stage == Stage::Confirm {
                    self.rows.clear();
                    self.stage = Stage::Check;
                }
            }
        }
        #[cfg(not(windows))]
        {
            self.notice = CHECK_FAILED;
        }
    }

    fn simulate(&mut self) {
        match self.stage {
            Stage::Start => {
                for (app, target) in self.targets.iter_mut().enumerate() {
                    target.state = State::Gone;
                    let left = [
                        ("Caches", "Cache", 645 << 20),
                        ("Logs", "Logs", 12 << 20),
                        ("Settings", "Settings.ini", 24 << 10),
                    ];
                    self.rows.extend(left.map(|(label, leaf, bytes)| Bucket {
                        app,
                        label,
                        path: format!(r"C:\Users\Demo\AppData\Local\{}\{leaf}", target.app).into(),
                        bytes,
                        selected: false,
                        #[cfg(any(windows, test))]
                        entries: vec![],
                        #[cfg(any(windows, test))]
                        root: None,
                    }));
                }
                self.review();
            }
            Stage::Confirm => {
                self.rows.clear();
                self.stage = Stage::Done;
                self.notice = "This demo leaves your files untouched.";
            }
            _ => {}
        }
    }

    pub(crate) fn back(&mut self) {
        if self.stage == Stage::Confirm {
            self.review();
        }
    }

    fn review(&mut self) {
        if self.rows.is_empty() {
            self.stage = Stage::Done;
            self.notice = NONE;
        } else {
            self.stage = Stage::Pick;
            self.notice = "Select only the remaining files you no longer need. Saved games and personal folders are excluded.";
        }
    }

    /// Give every app its turn, until the person stops.
    #[cfg(any(windows, test))]
    fn turns<L: Look>(
        &mut self,
        watch: &Watch,
        mut gone: impl FnMut(&Target) -> bool,
        mut open: impl FnMut(&Target) -> Opened,
        mut look: impl FnMut(&Target, Option<Follow>) -> L,
        mut pause: impl FnMut(),
    ) {
        for index in 0..self.targets.len() {
            if stopped(&watch.stop) {
                return;
            }
            // One uninstaller can take another app along.
            if gone(&self.targets[index]) {
                self.targets[index].state = State::Gone;
                continue;
            }
            self.targets[index].state = State::Open;
            watch.show(&self.targets, OPENED);
            let follow = match open(&self.targets[index]) {
                Opened::Uninstaller(follow) => follow,
                Opened::Settings(notice) => {
                    watch.show(&self.targets, notice);
                    None
                }
                Opened::Nothing => {
                    self.targets[index].state = State::Kept;
                    continue;
                }
            };
            let mut look = look(&self.targets[index], follow);
            let Some(state) = follow::turn(watch, &mut look, &mut pause) else {
                return;
            };
            drop(look);
            self.targets[index].state = state;
        }
    }

    #[cfg(windows)]
    fn uninstall(&mut self, watch: &Watch) -> Result<(), &'static str> {
        catalog::with_user_access(|| {
            let all = registered(&watch.stop).unwrap_or_default();
            for target in &mut self.targets {
                let programs = &target.removal.programs;
                target.registration = choose(all.clone(), &target.app, programs);
                target.names = names(&target.app, target.registration.as_ref(), programs);
                target.before = roots(&target.names, false, &watch.stop);
            }
        })
        .map_err(|_| CHECK_FAILED)?;
        if stopped(&watch.stop) {
            return Ok(());
        }
        let gone = |target: &Target| target.is_gone(&watch.stop);
        let open = |target: &Target| {
            catalog::with_user_access(|| target.open()).unwrap_or(Opened::Nothing)
        };
        let look = |target: &Target, follow| Turn {
            target: target.clone(),
            follow,
            stop: &watch.stop,
        };
        let pause = || std::thread::sleep(std::time::Duration::from_secs(1) / follow::ROUNDS);
        self.turns(watch, gone, open, look, pause);
        self.stage = Stage::Check;
        if stopped(&watch.stop) {
            for target in &mut self.targets {
                if target.state != State::Gone {
                    target.state = State::Kept;
                }
            }
            self.notice = "Stopped. An uninstaller that is still open can be finished. Then check for leftovers here.";
            return Ok(());
        }
        self.check(watch)
    }

    /// Look for what the apps left behind.
    #[cfg(windows)]
    fn check(&mut self, watch: &Watch) -> Result<(), &'static str> {
        self.rows.clear();
        let found = catalog::with_user_access(|| {
            let states: Vec<_> = self
                .targets
                .iter()
                .map(|app| app.gone(&watch.stop))
                .collect();
            for (target, gone) in self.targets.iter_mut().zip(&states) {
                target.state = if *gone == Ok(true) {
                    State::Gone
                } else {
                    State::Kept
                };
            }
            watch.show(&self.targets, "Looking for leftovers…");
            if !states.contains(&Ok(true)) {
                let unsure = states.iter().all(|gone| gone.is_err());
                return Err(if unsure {
                    CHECK_FAILED
                } else {
                    STILL_INSTALLED
                });
            }
            let protected = protected_directories().map_err(|_| CHECK_FAILED)?;
            let mut rows = vec![];
            for (app, path, id) in self.after(&watch.stop) {
                let found = buckets(app, &path, &id, &protected, &watch.stop);
                rows.extend(found.map_err(|_| CHECK_FAILED)?);
            }
            Ok(rows)
        });
        self.rows = found.map_err(|_| CHECK_FAILED)??;
        self.review();
        Ok(())
    }

    /// The folders in AppData of the apps that are gone, each of them once.
    #[cfg(windows)]
    fn after(&self, stop: &AtomicBool) -> Vec<(usize, PathBuf, Identity)> {
        let mut found: Vec<(usize, PathBuf, Identity)> = vec![];
        for (app, target) in self.targets.iter().enumerate() {
            if target.state != State::Gone {
                continue;
            }
            for (path, id) in roots(&target.names, true, stop) {
                let known = found.iter().any(|(_, other, _)| *other == path);
                let root = (path, id);
                if !known && target.before.contains(&root) {
                    found.push((app, root.0, root.1));
                }
            }
        }
        found
    }

    #[cfg(windows)]
    fn recycle(&mut self, stop: &AtomicBool) -> Result<(), &'static str> {
        // An app can have been installed again in the meantime.
        for target in &mut self.targets {
            if target.state == State::Gone && !target.gone(stop).map_err(|()| CHECK_FAILED)? {
                target.state = State::Kept;
                return Err(STILL_INSTALLED);
            }
        }
        let roots = self.after(stop);
        let protected = protected_directories().map_err(|_| CHECK_FAILED)?;
        for row in self.rows.iter().filter(|r| r.selected) {
            let root = row
                .root
                .as_ref()
                .filter(|(path, id)| roots.iter().any(|(_, p, i)| p == path && i == id))
                .ok_or(CHECK_FAILED)?;
            if protected.contains(&root.1) {
                return Err(CHECK_FAILED);
            }
        }
        for row in self.rows.iter().filter(|r| r.selected) {
            for entry in &row.entries {
                if stopped(stop)
                    || recycle_one(row, entry, &protected, platform::recycle_file_checked).is_err()
                {
                    self.skipped += 1;
                } else {
                    self.moved += 1;
                }
            }
        }
        self.stage = Stage::Done;
        self.notice = "Only verified files were moved to the Recycle Bin. Review any skipped files before trying again.";
        self.rows.clear();
        Ok(())
    }
}

/// The app whose turn it is.
#[cfg(windows)]
struct Turn<'a> {
    target: Target,
    follow: Option<Follow>,
    stop: &'a AtomicBool,
}

#[cfg(windows)]
impl Look for Turn<'_> {
    fn gone(&mut self) -> bool {
        self.target.is_gone(self.stop)
    }
    fn open(&mut self) -> Option<bool> {
        let follow = self.follow.as_mut()?;
        follow.open(&platform::running().ok()?, std::process::id())
    }
    fn busy(&mut self) -> bool {
        platform::installer_at_work()
    }
}

#[cfg(windows)]
impl Target {
    /// Open the app's uninstaller, or where Windows Settings has it.
    fn open(&self) -> Opened {
        let start = self
            .registration
            .as_ref()
            .and_then(|entry| entry.start.as_ref());
        let started = match (&self.removal.game, start) {
            (Some((id, _)), _) => platform::steam_uninstall(*id).map(|()| None),
            (None, Some((program, args))) => {
                let before = platform::running();
                platform::start_uninstaller(program, args).map(|()| {
                    // It may hand over to a copy right away.
                    let mut follow = Follow::new(program, &before.ok()?);
                    follow.open(&platform::running().ok()?, std::process::id());
                    Some(follow)
                })
            }
            (None, None) => Err(io::ErrorKind::NotFound.into()),
        };
        match started {
            Ok(follow) => return Opened::Uninstaller(follow),
            // The question for an administrator was answered with no.
            Err(error) if platform::declined(&error) => return Opened::Nothing,
            Err(_) => (),
        }
        // Windows has a page for each app from the Microsoft Store.
        let family = self.removal.package.as_deref().and_then(package_family);
        match platform::installed_apps(family) {
            Ok(()) if family.is_some() => {
                Opened::Settings("Choose Uninstall on the page that opened in Windows Settings.")
            }
            Ok(()) => Opened::Settings("Find this app in Windows Settings and choose Uninstall."),
            Err(_) => Opened::Nothing,
        }
    }

    /// The account's own view of Windows is only taken for a moment.
    fn is_gone(&self, stop: &AtomicBool) -> bool {
        matches!(catalog::with_user_access(|| self.gone(stop)), Ok(Ok(true)))
    }

    /// Whether the app is gone, as far as Windows, Steam or the Store say.
    fn gone(&self, stop: &AtomicBool) -> Result<bool, ()> {
        let missing = |path: &Path| match fs::symlink_metadata(path) {
            Ok(_) => Ok(false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
            Err(_) => Err(()),
        };
        if let Some((_, manifest)) = &self.removal.game {
            return missing(manifest);
        }
        if let Some(previous) = &self.registration {
            // An update can change the name of an entry, or the entry of a name.
            let key = format!(r"{UNINSTALL}\{}", previous.key);
            let view = previous.view;
            return Ok(catalog::system::open(hive(view), &key, view)?.is_none()
                && !registered(stop)?
                    .iter()
                    .any(|entry| entry.name.eq_ignore_ascii_case(&previous.name)));
        }
        missing(self.removal.package.as_ref().ok_or(())?)
    }
}

/// The name that Windows has for an app from the Microsoft Store. Its folder
/// for data is called that.
#[cfg(any(windows, test))]
fn package_family(folder: &Path) -> Option<&str> {
    let family = folder.file_name()?.to_str()?;
    let (name, publisher) = family.rsplit_once('_')?;
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
    (name.chars().all(plain)
        && !name.is_empty()
        && publisher.len() == 13
        && publisher.chars().all(|c| c.is_ascii_alphanumeric()))
    .then_some(family)
}

/// What the app's folders in AppData can be called: the name on the Apps
/// page, the name Windows lists it by, or that of its program folder.
#[cfg(any(windows, test))]
fn names(app: &str, entry: Option<&Registration>, programs: &[PathBuf]) -> Vec<String> {
    // Many apps are in a folder with one of these names.
    const USUAL: [&str; 14] = [
        "app",
        "application",
        "bin",
        "client",
        "current",
        "desktop",
        "install",
        "program",
        "programs",
        "release",
        "win32",
        "win64",
        "x64",
        "x86",
    ];
    let folders = programs
        .iter()
        .filter_map(|path| path.file_name()?.to_str())
        .filter(|name| !USUAL.contains(&name.to_ascii_lowercase().as_str()));
    [app]
        .into_iter()
        .chain(entry.map(|entry| entry.name.as_str()))
        .chain(folders)
        .map(str::to_owned)
        .collect()
}

#[cfg(windows)]
fn roots(names: &[String], after: bool, stop: &AtomicBool) -> Vec<(PathBuf, Identity)> {
    catalog::uninstall_folders(names, after, stop)
        .into_iter()
        .filter_map(|root| {
            if unsafe_root(&root) {
                return None;
            }
            let _guard = CleanupPins::new(&root).ok()?;
            let id = directory_identity(&root).ok()?;
            Some((root, id))
        })
        .collect()
}

/// What something at the top of an app's folder is, by its name.
#[cfg(any(windows, test))]
fn bucket_for(path: &Path, app: &str) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?.to_lowercase();
    match name.as_str() {
        "cache"
        | "caches"
        | "cache_data"
        | "code cache"
        | "gpucache"
        | "shadercache"
        | "shader cache"
        | "dawncache"
        | "dawngraphitecache"
        | "dawnwebgpucache"
        | "grshadercache"
        | "graphitedawncache"
        | "webcache"
        | "htmlcache"
        | "localcache"
        | "cacheddata"
        | "cachedextensionvsixs" => return Some("Caches"),
        "log" | "logs" | "crash reports" | "crashdumps" | "crashes" | "crashpad" => {
            return Some("Logs");
        }
        "preferences" => return Some("Settings"),
        _ => (),
    }
    let (stem, kind) = name.rsplit_once('.')?;
    let settings = match kind {
        "ini" | "cfg" | "conf" | "config" => true,
        "axn2" | "json" | "toml" | "xml" | "yaml" | "yml" => {
            stem == app.to_lowercase()
                || ["config", "option", "preference", "prefs", "setting"]
                    .iter()
                    .any(|word| stem.contains(word))
        }
        _ => false,
    };
    settings.then_some("Settings")
}

#[cfg(any(windows, test))]
fn allowed(label: &str, relative: &Path) -> bool {
    let Some(name) = relative.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if relative.iter().any(|part| {
        part.to_str().is_none_or(|s| {
            let s = s.to_ascii_lowercase();
            s.starts_with('.')
                || [
                    "cookie",
                    "history",
                    "profile",
                    "bookmarks",
                    "session",
                    "password",
                    "login",
                    "token",
                    "account",
                    "savegame",
                    "credential",
                    "backup",
                ]
                .iter()
                .any(|sensitive| s.contains(sensitive))
        })
    }) {
        return false;
    }
    let name = name.to_ascii_lowercase();
    let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
    match label {
        "Settings" => relative.iter().count() == 1,
        "Logs" => name.contains(".log") || matches!(kind, "dmp" | "mdmp" | "etl" | "txt"),
        // Anything but a document that someone put there.
        "Caches" => !matches!(
            kind,
            "doc"
                | "docx"
                | "odp"
                | "ods"
                | "odt"
                | "pdf"
                | "ppt"
                | "pptx"
                | "rtf"
                | "xls"
                | "xlsx"
        ),
        _ => false,
    }
}

/// The app's caches, logs and settings, with every file that can go.
#[cfg(any(windows, test))]
fn buckets(
    owner: usize,
    path: &Path,
    id: &Identity,
    protected: &ProtectedDirectories,
    stop: &AtomicBool,
) -> io::Result<Vec<Bucket>> {
    let _root = CleanupPins::new(path)?;
    if directory_identity(path)? != *id || protected.contains(id) {
        return Err(changed());
    }
    let app = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(changed)?;
    let bucket = |label, place: PathBuf, entries: Vec<Entry>| Bucket {
        app: owner,
        label,
        bytes: entries
            .iter()
            .fold(0, |sum, entry| sum.saturating_add(entry.stamp.bytes)),
        path: place,
        selected: false,
        entries,
        root: Some((path.to_owned(), id.clone())),
    };
    let mut rows = vec![];
    let mut folders = vec![];
    let mut items: Vec<_> = fs::read_dir(path)?
        .flatten()
        .map(|item| item.path())
        .collect();
    items.sort();
    for item in items {
        let relative = Path::new(item.file_name().ok_or_else(changed)?);
        let Some(label) = bucket_for(relative, app).filter(|label| {
            // A folder's own name, or that of a settings file.
            *label != "Settings" || allowed(label, relative)
        }) else {
            continue;
        };
        let Ok((_, stamp)) = open(&item, Access::Inventory) else {
            continue;
        };
        if !stamp.cleanup_allowed() || stamp.readonly && !stamp.directory {
            continue;
        }
        if stamp.directory == (label == "Settings") {
            continue;
        }
        if stamp.directory {
            folders.push((label, item));
        } else {
            rows.push(bucket(
                label,
                item.clone(),
                vec![Entry { path: item, stamp }],
            ));
        }
    }
    let rules: Vec<_> = folders
        .iter()
        .map(|(label, folder)| Rule {
            id: String::new(),
            label: (*label).into(),
            detail: String::new(),
            running: false,
            path: folder.clone(),
            action: Action::Tree,
            group: "Applications".into(),
            default_selected: false,
            min_age_days: 0,
            min_bytes: 0,
            reach: Default::default(),
        })
        .collect();
    let measured = measure::Locations::new(&rules, Some(protected), stop, None, false).read(
        0..rules.len(),
        false,
        |next| {
            std::iter::from_fn(next)
                .take(rules.len())
                .collect::<Vec<_>>()
        },
    );
    if stopped(stop) || measured.len() != rules.len() {
        return Err(changed());
    }
    let mut known = HashSet::new();
    for (rule, measured) in rules.into_iter().zip(measured) {
        let (label, folder) = folders.remove(0);
        let Some(found) = measure::finding(rule, measured, &mut known, Some(protected), false)
        else {
            continue;
        };
        let Some(Review::Files { entries, .. }) = Arc::into_inner(found.review) else {
            continue;
        };
        let entries: Vec<_> = entries
            .into_iter()
            .filter(|entry| {
                entry
                    .path
                    .strip_prefix(path)
                    .is_ok_and(|relative| allowed(label, relative))
            })
            .collect();
        if !entries.is_empty() {
            rows.push(bucket(label, folder, entries));
        }
    }
    rows.sort_by(|a, b| a.label.cmp(b.label).then_with(|| a.path.cmp(&b.path)));
    Ok(rows)
}

#[cfg(any(windows, test))]
fn recycle_one(
    row: &Bucket,
    entry: &Entry,
    protected: &ProtectedDirectories,
    transfer: impl FnOnce(&Path, &fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let (path, id) = row.root.as_ref().ok_or_else(changed)?;
    let relative = entry.path.strip_prefix(path).map_err(|_| changed())?;
    if !allowed(row.label, relative)
        || !entry.path.starts_with(&row.path)
        || row.path.parent() != Some(path)
        || path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|app| bucket_for(&row.path, app))
            != Some(row.label)
        || entry.stamp.directory
        || entry.stamp.readonly
        || !entry.stamp.cleanup_allowed()
    {
        return Err(changed());
    }
    let parent = entry.path.parent().ok_or_else(changed)?;
    let _pin = CleanupPins::new(parent)?;
    if directory_identity(path)? != *id {
        return Err(changed());
    }
    for ancestor in parent
        .ancestors()
        .take_while(|ancestor| ancestor.starts_with(path))
    {
        if protected.contains(&directory_identity(ancestor)?) {
            return Err(changed());
        }
    }
    let (file, now) = open(&entry.path, Access::Recycle)?;
    if now != entry.stamp {
        return Err(changed());
    }
    transfer(&entry.path, &file)
}

#[cfg(test)]
mod tests {
    use super::super::tests::Fixture;
    use super::*;

    fn file(path: &Path) -> PathBuf {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"demo").unwrap();
        path.to_owned()
    }

    #[test]
    fn a_windows_installer_app_is_taken_off_by_its_product_code() {
        let system = Path::new("System32");
        let installer = system.join("msiexec.exe");
        let key = "{FE6390AB-502B-4C7F-B996-EE08624D008F}";
        let start = |line: String| windows_command(system, key, &line);
        let usual = Some((installer.clone(), format!("/x {key} /norestart")));
        assert_eq!(start(format!("MsiExec.exe /I{key}")), usual);
        assert_eq!(start(format!("msiexec /x {key}")), usual);
        assert_eq!(start(format!("MsiExec.exe /X\"{key}\"")), usual);
        // What an app adds or changes is kept.
        for args in [
            format!("/x {key} REMOVE=ALL"),
            "/x {00000000-0000-0000-0000-000000000000}".into(),
        ] {
            assert_eq!(
                start(format!("msiexec.exe {args}")),
                Some((installer.clone(), args))
            );
        }
        assert_eq!(
            start("RunDll32 Setup.dll,Remove 7".into()),
            Some((system.join("rundll32.exe"), "Setup.dll,Remove 7".into()))
        );
        for line in ["", "msiexec.exe", "tool.exe /x", "cmd.exe /c rmdir"] {
            assert_eq!(start(line.into()), None, "{line}");
        }
        for value in [
            "",
            "{}",
            "abc",
            "{FE6390AB-502B-4C7F-B996-EE08624D008Z}",
            "{FE6390AB-502B-4C7F-B996-EE08624D008F}/quiet",
        ] {
            assert!(!product_code(value));
        }
    }

    #[test]
    fn an_uninstall_command_is_split_after_the_program() {
        let fixture = Fixture::new();
        let program = file(&fixture.0.join("My App/un install.exe"));
        file(&fixture.0.join("My"));
        file(&fixture.0.join("My App/notes.txt"));
        let shown = program.display();
        let split = |args: &str| Some((program.clone(), args.to_owned()));
        assert_eq!(command(&format!("\"{shown}\"")), split(""));
        assert_eq!(
            command(&format!("\"{shown}\"  /S _?=C:\\App ")),
            split("/S _?=C:\\App")
        );
        assert_eq!(command(&format!("{shown}")), split(""));
        assert_eq!(
            command(&format!(" {shown} --uninstall -x")),
            split("--uninstall -x")
        );
        // The first file that fits would be somebody else's program.
        file(&fixture.0.join("My App/un.exe"));
        assert_eq!(command(&format!("{shown} /S")), split("/S"));
        let folder = fixture.0.join("My App");
        for line in [
            String::new(),
            "\"".into(),
            "uninstall.exe /S".into(),
            "winget uninstall App".into(),
            format!("\"{shown}"),
            format!("\"{}\"", folder.display()),
            format!("\"{}\"", folder.join("notes.txt").display()),
            format!("\"{}\"", folder.join("missing.exe").display()),
            format!("\"{}\"", folder.join("../My App/un.exe").display()),
        ] {
            assert_eq!(command(&line), None, "{line}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn an_app_that_windows_keeps_has_no_uninstaller_to_start() {
        use windows_sys::Win32::{Foundation::ERROR_SUCCESS, System::Registry::*};
        let fixture = Fixture::new();
        let program = file(&fixture.0.join("My App/uninstall.exe"));
        let top = format!(
            r"Software\SpaceClarity-Test-uninstall-{}",
            std::process::id()
        );
        let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let code = "{FE6390AB-502B-4C7F-B996-EE08624D008F}";
        let set = |key: &str, name: &str, kind: u32, value: &[u8]| {
            let path = wide(&format!(r"{top}\{key}"));
            // SAFETY: names end with a NUL and the value has its exact length.
            let result = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    wide(name).as_ptr(),
                    kind,
                    value.as_ptr().cast(),
                    value.len() as u32,
                )
            };
            assert_eq!(result, ERROR_SUCCESS);
        };
        let text = |key: &str, name: &str, value: &str| {
            let value: Vec<_> = wide(value).into_iter().flat_map(u16::to_ne_bytes).collect();
            set(key, name, REG_SZ, &value);
        };
        let own = format!("\"{}\" /remove", program.display());
        for (key, name, line) in [
            ("App", "My App", own.as_str()),
            ("Kept", "Kept App", &own),
            ("Part", "Part of an App", &own),
            (code, "Installer App", &format!("MsiExec.exe /I{code}")),
            ("Nameless", "", &own),
            ("Bare", "Bare App", "winget uninstall bare"),
        ] {
            if !name.is_empty() {
                text(key, "DisplayName", name);
            }
            text(key, "UninstallString", line);
        }
        text(
            "App",
            "InstallLocation",
            &format!("\"{}\"", fixture.0.join("My App").display()),
        );
        set("App", "NoRemove", REG_DWORD, &0u32.to_ne_bytes());
        set("Kept", "NoRemove", REG_DWORD, &1u32.to_ne_bytes());
        set("Part", "SystemComponent", REG_DWORD, &1u32.to_ne_bytes());
        let stop = AtomicBool::new(false);
        let found = listed(HKEY_CURRENT_USER, &top, 0, &stop);
        let cancelled = listed(HKEY_CURRENT_USER, &top, 0, &AtomicBool::new(true));
        let missing = listed(HKEY_CURRENT_USER, &format!(r"{top}\Missing"), 0, &stop);
        // SAFETY: the test's own key, which nothing else uses.
        unsafe {
            assert_eq!(
                RegDeleteTreeW(HKEY_CURRENT_USER, wide(&top).as_ptr()),
                ERROR_SUCCESS
            );
            RegDeleteKeyExW(HKEY_CURRENT_USER, wide(&top).as_ptr(), 0, 0);
        }
        assert!(cancelled.is_err());
        assert!(missing.unwrap().is_empty());
        let mut found = found.unwrap();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let system = platform::system_folder().unwrap();
        let expected = [
            ("Bare App", None),
            (
                "Installer App",
                Some((system.join("msiexec.exe"), format!("/x {code} /norestart"))),
            ),
            ("Kept App", None),
            ("My App", Some((program.clone(), "/remove".to_owned()))),
            ("Part of an App", None),
        ];
        assert_eq!(found.len(), expected.len());
        for (entry, (name, start)) in found.iter().zip(expected) {
            assert_eq!(entry.name, name);
            assert_eq!(entry.start, start, "{name}");
        }
        assert_eq!(found[3].folder.as_deref(), program.parent());
        assert_eq!(choose(found, "my app", &[]).unwrap().key, "App");
    }

    #[test]
    fn only_one_entry_can_be_the_app() {
        let programs = [PathBuf::from("/Programs/Canvas")];
        let entry = |key: &str, name: &str, folder: &str, program: &str| Registration {
            key: key.into(),
            name: name.into(),
            folder: (!folder.is_empty()).then(|| folder.into()),
            start: (!program.is_empty()).then(|| (program.into(), String::new())),
            ..Default::default()
        };
        let found = |entries: &[Registration], app: &str| {
            choose(entries.to_vec(), app, &programs).map(|entry| entry.key)
        };
        let other = entry(
            "other",
            "Notes",
            "/Programs/Notes",
            "/Programs/Notes/un.exe",
        );
        let named = entry("named", "Canvas 3.1", "", "/Cache/setup.exe");
        let placed = entry("placed", "Canvas", "/Programs/Canvas", "");
        let starts = entry(
            "starts",
            "Canvas 3.1 (64-bit)",
            "",
            "/Programs/Canvas/un.exe",
        );
        assert_eq!(found(&[], "Canvas"), None);
        assert_eq!(found(std::slice::from_ref(&other), "Canvas"), None);
        assert_eq!(
            found(&[other.clone(), named.clone()], "canvas 3.1").unwrap(),
            "named"
        );
        // The page has the name of the program folder.
        assert_eq!(
            found(&[other.clone(), starts.clone()], "Canvas").unwrap(),
            "starts"
        );
        assert_eq!(
            found(&[starts.clone(), placed.clone()], "Canvas").unwrap(),
            "placed"
        );
        // Two entries in one folder, or two with the same name.
        assert_eq!(
            found(&[starts.clone(), named.clone()], "Painter").unwrap(),
            "starts"
        );
        assert_eq!(found(&[starts, placed.clone()], "Painter"), None);
        let twin = entry("twin", "Canvas", "/Programs/Old", "");
        assert_eq!(
            found(&[twin.clone(), placed.clone()], "Canvas").unwrap(),
            "placed"
        );
        assert_eq!(found(&[twin.clone(), twin], "Canvas"), None);
        let known = names(
            "Canvas",
            Some(&placed),
            &["/Programs/Studio".into(), "/Canvas/bin".into()],
        );
        assert_eq!(known, ["Canvas", "Canvas", "Studio"]);
    }

    fn targets(names: &[&str]) -> Vec<Target> {
        let target = |&name: &&str| Target::new(name.into(), Removal::default());
        names.iter().map(target).collect()
    }

    #[test]
    fn demo_uninstall_requires_manual_review_and_separate_confirmation() {
        let watch = Watch::default();
        let mut session = Session::new(targets(&["Studio Canvas", "Notes"]), true);
        assert!(session.stage == Stage::Start);
        session.next(&watch);
        assert!(session.stage == Stage::Pick);
        let owners: Vec<_> = session.rows.iter().map(|row| row.app).collect();
        assert_eq!(owners, [0, 0, 0, 1, 1, 1]);
        assert!(session.rows.iter().all(|r| !r.selected));
        session.next(&watch);
        assert!(session.stage == Stage::Pick);
        session.toggle(usize::MAX);
        session.toggle(0);
        session.next(&watch);
        assert!(session.stage == Stage::Confirm);
        session.toggle(1);
        assert!(!session.rows[1].selected);
        session.back();
        assert!(session.stage == Stage::Pick);
        session.next(&watch);
        session.next(&watch);
        assert!(session.stage == Stage::Done);
        assert_eq!(session.moved, 0);
        assert!(!session.changed());
    }

    /// An app that is gone or not, without an uninstaller to follow.
    struct Still(bool);

    impl Look for Still {
        fn gone(&mut self) -> bool {
            self.0
        }
        fn open(&mut self) -> Option<bool> {
            None
        }
        fn busy(&mut self) -> bool {
            false
        }
    }

    #[test]
    fn apps_are_uninstalled_one_after_the_other() {
        use std::cell::RefCell;
        let watch = Watch::default();
        let mut session = Session::new(targets(&["A", "B", "C", "D", "E"]), false);
        // B goes along with A. The person says no to C and cancels D.
        let gone = RefCell::new(HashSet::new());
        let opened = RefCell::new(Vec::new());
        session.turns(
            &watch,
            |target| gone.borrow().contains(&target.app),
            |target| {
                opened.borrow_mut().push(target.app.clone());
                match target.app.as_str() {
                    "C" => Opened::Nothing,
                    "E" => Opened::Settings("There"),
                    _ => Opened::Uninstaller(None),
                }
            },
            |target, _| {
                match target.app.as_str() {
                    "A" => gone.borrow_mut().extend(["A".to_owned(), "B".to_owned()]),
                    "D" => watch.skip.store(true, Ordering::Relaxed),
                    _ => {
                        // What the window shows during the last one's turn.
                        let (states, notice) = watch.news().unwrap();
                        assert_eq!(
                            states[1..],
                            [State::Gone, State::Kept, State::Kept, State::Open]
                        );
                        assert_eq!(notice, "There");
                        gone.borrow_mut().insert(target.app.clone());
                    }
                }
                Still(gone.borrow().contains(&target.app))
            },
            || (),
        );
        assert_eq!(*opened.borrow(), ["A", "C", "D", "E"]);
        let states: Vec<_> = session.targets.iter().map(|target| target.state).collect();
        let (gone, kept) = (State::Gone, State::Kept);
        assert_eq!(states, [gone, gone, kept, kept, gone]);
        assert!(session.changed());
        // Once stopped, no further uninstaller is opened.
        watch.stop.store(true, Ordering::Relaxed);
        let mut session = Session::new(targets(&["A"]), false);
        let never = |_: &Target| -> Opened { panic!("stopped") };
        session.turns(&watch, |_| false, never, |_, _| Still(false), || ());
        assert!(session.targets[0].state == State::Waiting && !session.changed());
    }

    #[test]
    fn a_store_app_has_a_page_of_its_own_in_settings() {
        let family = |name: &str| package_family(Path::new(name)).map(str::to_owned);
        let known = "Microsoft.WindowsCalculator_8wekyb3d8bbwe";
        assert_eq!(family(&format!("Packages/{known}")).as_deref(), Some(known));
        for name in [
            "Calculator",
            "Calculator_8wekyb3d8bbw",
            "_8wekyb3d8bbwe",
            "A&B_8wekyb3d8bbwe",
            "A?x_8wekyb3d8bbwe",
        ] {
            assert_eq!(family(name), None, "{name}");
        }
    }

    #[test]
    fn leftover_review_excludes_private_data_and_rechecks_every_file() {
        let fixture = Fixture::new();
        let root = fixture.0.join("Studio Canvas");
        for name in [
            "Settings.ini",
            "Studio Canvas.xml",
            "app-config.json",
            "Drawings.json",
            "Session.ini",
            "Notes.txt",
            "Cache/sub/file.cache",
            "Cache/f_00001a",
            "Code Cache/js/0123456789abcdef_0",
            "Logs/App.log",
            "Logs/2026-12-01 10.15.txt",
            "Cache/History.bin",
            "Cache/Cookies.tmp",
            "Cache/Account/Cache.bin",
            "Cache/User.docx",
            "Logs/Session.log",
            "Logs/Bookmarks.log",
            "Saves/file.bin",
            "Passwords.cfg",
            "SavedGames/SaveGame.log",
            "Cache/other.cache",
        ] {
            file(&root.join(name));
        }
        fs::hard_link(root.join("Cache/other.cache"), fixture.0.join("shared")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&fixture.0, root.join("Cache/Redirect")).unwrap();
        let own = fixture.0.join("SpaceClarity");
        fs::create_dir(&own).unwrap();
        let protected = ProtectedDirectories {
            installation: directory_identity(&own).unwrap(),
            data: directory_identity(&own).unwrap(),
        };
        let stop = AtomicBool::new(false);
        let id = directory_identity(&root).unwrap();
        let rows = buckets(3, &root, &id, &protected, &stop).unwrap();
        let mut found = Vec::new();
        for row in &rows {
            assert!(!row.selected && row.app == 3);
            assert_eq!(row.bytes, 4 * row.entries.len() as u64);
            for entry in &row.entries {
                let name = entry.path.strip_prefix(&root).unwrap().to_str().unwrap();
                found.push((row.label, name.replace('\\', "/")));
            }
        }
        found.sort();
        let expected = [
            ("Caches", "Cache/f_00001a"),
            ("Caches", "Cache/sub/file.cache"),
            ("Caches", "Code Cache/js/0123456789abcdef_0"),
            ("Logs", "Logs/2026-12-01 10.15.txt"),
            ("Logs", "Logs/App.log"),
            ("Settings", "Settings.ini"),
            ("Settings", "Studio Canvas.xml"),
            ("Settings", "app-config.json"),
        ];
        assert_eq!(
            found,
            expected.map(|(label, name)| (label, name.to_owned()))
        );
        // Caches, code cache, logs, and each of the settings files.
        assert_eq!(rows.len(), 6);
        let log = rows.iter().find(|r| r.label == "Logs").unwrap();
        let expected = root.join("Logs/App.log");
        let moved = log.entries.iter().find(|e| e.path == expected).unwrap();
        recycle_one(log, moved, &protected, |path, _file| {
            assert_eq!(path, expected);
            Ok(())
        })
        .unwrap();
        fs::write(&expected, b"changed since review").unwrap();
        assert!(
            recycle_one(log, moved, &protected, |_, _| panic!(
                "edited file must stay"
            ))
            .is_err()
        );
        for row in &rows {
            for entry in row.entries.iter().filter(|e| e.path != expected) {
                recycle_one(row, entry, &protected, |_, _| Ok(())).unwrap();
            }
        }
        assert_eq!(fs::read(&expected).unwrap(), b"changed since review");
        assert!(buckets(3, &root, &id, &protected, &AtomicBool::new(true)).is_err());
        assert!(
            buckets(
                3,
                &root,
                &directory_identity(&fixture.0).unwrap(),
                &protected,
                &stop
            )
            .is_err()
        );
    }
}
