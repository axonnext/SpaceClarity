//! What starts with Windows. An item is turned off the way Task Manager does
//! it: Windows has a list of items that it leaves out. Programs stay as they
//! are, and turning an item on again brings everything back.
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Source {
    Registry,
    Folder,
    Store,
    Task,
    Service,
}

impl Source {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Registry => "Registry",
            Self::Folder => "Startup folder",
            Self::Store => "Microsoft Store",
            Self::Task => "Task Scheduler",
            Self::Service => "Service",
        }
    }

    /// The part of the list that it is in.
    pub(crate) fn group(self) -> Group {
        match self {
            Self::Registry | Self::Folder | Self::Store => Group::Programs,
            Self::Task => Group::Tasks,
            Self::Service => Group::Services,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Group {
    Programs,
    Tasks,
    Services,
}

impl Group {
    pub(crate) const ALL: [Self; 3] = [Self::Programs, Self::Tasks, Self::Services];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Programs => "Programs",
            Self::Tasks => "Scheduled tasks",
            Self::Services => "Services",
        }
    }

    pub(crate) fn note(self) -> &'static str {
        match self {
            Self::Programs => "Open when you sign in.",
            Self::Tasks => "Run when Windows starts or when you sign in.",
            Self::Services => "Run in the background. Turned off, they only start when needed.",
        }
    }
}

/// Why an item can't be turned off or on right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Lock {
    #[default]
    Free,
    /// It starts for every account on the computer.
    Administrator,
    /// Whoever manages the computer has set it.
    Policy,
}

/// Which list of programs in the registry an item is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Run {
    User,
    Computer,
    /// The one for 32-bit programs.
    Small,
}

/// How an item is found again.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Place {
    Run {
        list: Run,
        name: String,
    },
    /// A program that a policy starts.
    Policy {
        list: Run,
        name: String,
    },
    Folder {
        everyone: bool,
        name: String,
    },
    Store {
        family: String,
        task: String,
    },
    Task {
        path: String,
    },
    Service {
        name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub place: Place,
    pub source: Source,
    pub name: String,
    pub maker: String,
    /// What Windows runs, as it is registered.
    pub command: String,
    pub file: Option<PathBuf>,
    /// The program isn't there any more.
    pub missing: bool,
    /// It starts for every account on the computer.
    pub everyone: bool,
    pub on: bool,
    pub lock: Lock,
}

#[derive(Debug, Default)]
pub(crate) struct Found {
    pub items: Vec<Item>,
    /// Where nothing could be read.
    pub gaps: Vec<Source>,
}

/// The items in the order in which they are listed.
fn sorted(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by_cached_key(|item| {
        let name = item.name.to_lowercase();
        (item.source.group(), name, item.place.clone())
    });
    items
}

/// Windows keeps twelve bytes about an item. The first says whether it is off,
/// and the last eight when it was turned off.
#[cfg(any(windows, test))]
fn allowed(state: Option<&[u8]>) -> bool {
    state
        .and_then(|bytes| bytes.first())
        .is_none_or(|first| first & 1 == 0)
}

/// The same twelve bytes for an item that is turned on or off now. `time` is
/// in the units of Windows.
#[cfg(any(windows, test))]
fn state(on: bool, before: Option<&[u8]>, time: u64) -> Vec<u8> {
    let first = before.and_then(|bytes| bytes.first()).unwrap_or(&2) & !1 | 2;
    let mut bytes = vec![if on { first } else { first | 1 }, 0, 0, 0];
    bytes.extend(if on { 0 } else { time }.to_le_bytes());
    bytes
}

#[cfg(windows)]
pub(crate) use native::{load, turn};

#[cfg(not(windows))]
pub(crate) fn load() -> Found {
    Found::default()
}

#[cfg(not(windows))]
pub(crate) fn turn(_: &Item, _: bool) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Items for the demo, on a computer that doesn't exist.
pub(crate) fn demo() -> Found {
    let item = |place, source, name: &str, maker: &str, command: &str, on| {
        let everyone = matches!(
            place,
            Place::Run {
                list: Run::Computer | Run::Small,
                ..
            } | Place::Service { .. }
        );
        Item {
            place,
            source,
            name: name.into(),
            maker: maker.into(),
            command: command.into(),
            file: None,
            missing: false,
            everyone,
            on,
            lock: Lock::Free,
        }
    };
    let run = |list, name: &str| Place::Run {
        list,
        name: name.into(),
    };
    let mut items = vec![
        item(
            run(Run::Computer, "AudioPanel"),
            Source::Registry,
            "Audio Control Panel",
            "Northwind Audio",
            r#""C:\Program Files\Northwind Audio\panel.exe" /tray"#,
            true,
        ),
        item(
            run(Run::User, "CloudDrive"),
            Source::Registry,
            "Cloud Drive",
            "Contoso",
            r#""C:\Users\Demo\AppData\Local\Cloud Drive\drive.exe" /background"#,
            true,
        ),
        item(
            run(Run::User, "LumenChat"),
            Source::Registry,
            "Lumen Chat",
            "Lumen Labs",
            r"C:\Users\Demo\AppData\Local\Lumen Chat\Update.exe --processStart Lumen.exe",
            true,
        ),
        item(
            Place::Folder {
                everyone: false,
                name: "Field Journal.lnk".into(),
            },
            Source::Folder,
            "Field Journal",
            "Litware",
            r"C:\Program Files\Field Journal\journal.exe",
            false,
        ),
        item(
            run(Run::User, "OrbitBrowser"),
            Source::Registry,
            "Orbit Browser",
            "Orbit",
            r#""C:\Program Files\Orbit\orbit.exe" --no-startup-window"#,
            false,
        ),
        item(
            Place::Store {
                family: "PocketRadio_demo".into(),
                task: "RadioTray".into(),
            },
            Source::Store,
            "Pocket Radio",
            "Fabrikam",
            "",
            true,
        ),
        item(
            run(Run::Small, "ScannerHelper"),
            Source::Registry,
            "Scanner Helper",
            "",
            r"C:\Program Files (x86)\Scanner\helper.exe",
            true,
        ),
        item(
            run(Run::User, "Steam"),
            Source::Registry,
            "Steam",
            "Valve Corporation",
            r#""C:\Program Files (x86)\Steam\steam.exe" -silent"#,
            true,
        ),
        item(
            Place::Task {
                path: r"\OrbitUpdate".into(),
            },
            Source::Task,
            "Orbit Update",
            "Orbit",
            r#""C:\Program Files\Orbit\updater.exe" /check"#,
            true,
        ),
        item(
            Place::Task {
                path: r"\Studio Canvas\Helper".into(),
            },
            Source::Task,
            "Studio Canvas Helper",
            "Studio Canvas",
            r#""C:\Program Files\Studio Canvas\helper.exe""#,
            false,
        ),
        item(
            Place::Service {
                name: "NorthwindAnticheat".into(),
            },
            Source::Service,
            "Northwind Valley Anti-Cheat",
            "Northwind Games",
            r#""C:\Program Files\Northwind Valley\service.exe""#,
            true,
        ),
        item(
            Place::Service {
                name: "PrinterMonitor".into(),
            },
            Source::Service,
            "Printer Monitor",
            "Litware",
            r#""C:\Program Files\Litware\monitor.exe" -service"#,
            true,
        ),
    ];
    // What a leftover of an uninstalled program looks like.
    for item in &mut items {
        item.missing = item.name == "Scanner Helper";
    }
    Found {
        items: sorted(items),
        gaps: Vec::new(),
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use crate::Core::{
        catalog::with_user_access,
        platform::{
            self,
            about::{about, expanded, find_program, of_windows, told},
            registry::{Data, Hive, Key},
            services::{self, Start},
            tasks,
        },
        system::{About, file_behind, gone, link, named_file, packages, stem},
        threads::{self, Lanes},
    };
    use std::{
        fs, io,
        path::Path,
        time::{SystemTime, UNIX_EPOCH},
    };
    use windows_sys::Win32::UI::Shell::{FOLDERID_CommonStartup, FOLDERID_Startup};

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
    const SERVICES: &str = r"SYSTEM\CurrentControlSet\Services";
    /// Marks a service that was turned off here. The number says whether its
    /// start was delayed.
    const MARK: &str = "SpaceClarityStartup";
    const DELAYED: u32 = 2;

    impl Run {
        fn hive(self) -> Hive {
            match self {
                Self::User => Hive::User,
                Self::Computer => Hive::Computer,
                Self::Small => Hive::Small,
            }
        }

        /// Where Windows keeps the state of what is in this list.
        fn approvals(self) -> (Hive, String) {
            let (hive, leaf) = match self {
                Self::User => (Hive::User, "Run"),
                Self::Computer => (Hive::Computer, "Run"),
                Self::Small => (Hive::Computer, "Run32"),
            };
            (hive, format!(r"{APPROVED}\{leaf}"))
        }
    }

    fn folder_approvals(everyone: bool) -> (Hive, String) {
        let hive = if everyone { Hive::Computer } else { Hive::User };
        (hive, format!(r"{APPROVED}\StartupFolder"))
    }

    /// Without this folder, nothing starts from it.
    fn startup_folder(everyone: bool) -> Option<PathBuf> {
        let id = if everyone {
            FOLDERID_CommonStartup
        } else {
            FOLDERID_Startup
        };
        crate::Core::catalog::system::folder(&id)
    }

    /// An item before anything is known about its program.
    struct Raw {
        place: Place,
        source: Source,
        name: String,
        maker: String,
        command: String,
        on: bool,
        lock: Lock,
        /// The name is one that people know, and stays.
        named: bool,
    }

    /// What Windows has for a value in one of its lists.
    fn approval(approvals: &Option<Key>, name: &str) -> bool {
        let data = approvals.as_ref().and_then(|key| key.get(name).ok()?);
        match data {
            Some(Data::Bytes(bytes)) => allowed(Some(&bytes)),
            _ => true,
        }
    }

    fn for_everyone(everyone: bool, admin: bool) -> Lock {
        if everyone && !admin {
            Lock::Administrator
        } else {
            Lock::Free
        }
    }

    fn list(run: Run, admin: bool) -> io::Result<Vec<Raw>> {
        let mut found = Vec::new();
        let everyone = run != Run::User;
        if let Some(key) = Key::open(run.hive(), RUN)? {
            let (hive, path) = run.approvals();
            let approvals = Key::open(hive, &path)?;
            for name in key.names()? {
                let Some(command) = key.text(&name).filter(|text| !text.trim().is_empty()) else {
                    continue;
                };
                found.push(Raw {
                    on: approval(&approvals, &name),
                    place: Place::Run {
                        list: run,
                        name: name.clone(),
                    },
                    source: Source::Registry,
                    name,
                    maker: String::new(),
                    command,
                    lock: for_everyone(everyone, admin),
                    named: false,
                });
            }
        }
        // Policies are the same for 32-bit programs.
        if run != Run::Small
            && let Some(key) = Key::open(run.hive(), POLICY)?
        {
            for name in key.names()? {
                found.extend(key.text(&name).map(|command| Raw {
                    place: Place::Policy {
                        list: run,
                        name: name.clone(),
                    },
                    source: Source::Registry,
                    name: name.clone(),
                    maker: String::new(),
                    command,
                    on: true,
                    lock: Lock::Policy,
                    named: false,
                }));
            }
        }
        Ok(found)
    }

    fn shortcuts(everyone: bool, admin: bool) -> io::Result<Vec<Raw>> {
        let Some(folder) = startup_folder(everyone) else {
            return Ok(Vec::new());
        };
        let entries = match fs::read_dir(&folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let (hive, path) = folder_approvals(everyone);
        let approvals = Key::open(hive, &path)?;
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let small = entry
                .metadata()
                .is_ok_and(|meta| meta.is_file() && meta.len() < 1 << 20);
            if name.eq_ignore_ascii_case("desktop.ini") || !entry.path().is_file() {
                continue;
            }
            let shortcut = Path::new(&name)
                .extension()
                .is_some_and(|ending| ending.eq_ignore_ascii_case("lnk"));
            let target = (shortcut && small)
                .then(|| link::read(&fs::read(entry.path()).ok()?))
                .flatten()
                .filter(|link| !link.file.is_empty());
            let command = match target {
                Some(link) => format!("\"{}\" {}", link.file, link.args)
                    .trim_end()
                    .to_owned(),
                None => format!("\"{}\"", entry.path().display()),
            };
            found.push(Raw {
                on: approval(&approvals, &name),
                name: Path::new(&name)
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                place: Place::Folder { everyone, name },
                source: Source::Folder,
                maker: String::new(),
                command,
                lock: for_everyone(everyone, admin),
                named: true,
            });
        }
        Ok(found)
    }

    fn store_path(family: &str, task: &str) -> String {
        format!(r"{}\SystemAppData\{family}\{task}", packages::MODEL)
    }

    fn store() -> io::Result<Vec<Raw>> {
        let mut found = Vec::new();
        for package in packages::all()? {
            for task in &package.manifest.tasks {
                let Some(key) = Key::open(Hive::User, &store_path(&package.family, &task.id))?
                else {
                    continue;
                };
                // An app has to have run once before Windows keeps a state.
                let Some(state) = key.number("State") else {
                    continue;
                };
                let file = package.folder.join(&task.file);
                let several = package.manifest.tasks.len() > 1;
                let name = Some(task.name.as_str())
                    .filter(|name| several && !name.is_empty() && !name.starts_with("ms-resource:"))
                    .unwrap_or(&package.name);
                found.push(Raw {
                    place: Place::Store {
                        family: package.family.clone(),
                        task: task.id.clone(),
                    },
                    source: Source::Store,
                    name: name.to_owned(),
                    maker: package.maker.clone(),
                    command: format!("\"{}\"", file.display()),
                    on: matches!(state, 2 | 4),
                    lock: if state > 2 { Lock::Policy } else { Lock::Free },
                    named: true,
                });
            }
        }
        Ok(found)
    }

    fn scheduled(admin: bool) -> io::Result<Vec<Raw>> {
        let found = tasks::at_startup()?.into_iter().map(|task| Raw {
            lock: if admin || tasks::changeable(&task.path) {
                Lock::Free
            } else {
                Lock::Administrator
            },
            place: Place::Task { path: task.path },
            source: Source::Task,
            name: task.name,
            // A person's own tasks have the name of the account.
            maker: Some(task.author)
                .filter(|author| !author.contains(['\\', '$', '@']))
                .unwrap_or_default(),
            command: task.command,
            on: task.on,
            named: true,
        });
        Ok(found.collect())
    }

    fn services(admin: bool) -> io::Result<Vec<Raw>> {
        const PROGRAM: u32 = 0x30;
        const OF_AN_ACCOUNT: u32 = 0x40;
        let Some(list) = Key::open(Hive::Computer, SERVICES)? else {
            return Ok(Vec::new());
        };
        let mut found = Vec::new();
        for name in list.keys()? {
            let Ok(Some(key)) = list.inside(&name) else {
                continue;
            };
            let kind = key.number("Type").unwrap_or(0);
            let start = key.number("Start").unwrap_or(u32::MAX);
            let on = start == 2;
            if kind & PROGRAM == 0
                || kind & OF_AN_ACCOUNT != 0
                || !(on || start == 3 && key.has(MARK))
            {
                continue;
            }
            let Some(command) = key.text("ImagePath") else {
                continue;
            };
            let title = key.text("DisplayName").and_then(|name| told(&name));
            found.push(Raw {
                name: title.unwrap_or_else(|| name.clone()),
                place: Place::Service { name },
                source: Source::Service,
                maker: String::new(),
                command,
                on,
                lock: for_everyone(true, admin),
                named: true,
            });
        }
        Ok(found)
    }

    /// The path of a service can begin like one inside Windows' own folder.
    fn service_path(command: &str) -> String {
        let windows = platform::about::expanded("%SystemRoot%");
        let command = command.trim();
        let plain = command.strip_prefix(r"\??\").unwrap_or(command).to_owned();
        for (start, folder) in [(r"\SystemRoot\", ""), (r"System32\", r"System32\")] {
            if plain
                .get(..start.len())
                .is_some_and(|begins| begins.eq_ignore_ascii_case(start))
            {
                return format!(r"{windows}\{folder}{}", &plain[start.len()..]);
            }
        }
        plain
    }

    fn describe(raw: Raw) -> Option<Item> {
        let line = if raw.source == Source::Service {
            service_path(&raw.command)
        } else {
            raw.command.clone()
        };
        let line = expanded(&line);
        let file = file_behind(&line, &|name| find_program(name));
        let about = file.as_deref().and_then(about);
        let windows = |file| of_windows(file, about.as_ref());
        if raw.source == Source::Service && file.as_deref().is_some_and(windows) {
            return None;
        }
        let missing = file.is_none() && gone(&line).is_some();
        let About { name, maker, .. } = about.unwrap_or_default();
        let shown = if raw.named || name.is_empty() {
            // Programs without a description often have a long made-up name.
            Some(raw.name.clone())
                .filter(|name| !name.trim().is_empty())
                .or_else(|| file.as_deref().map(|file| stem(&file.to_string_lossy())))
                .unwrap_or_default()
        } else {
            name
        };
        Some(Item {
            everyone: match &raw.place {
                Place::Run { list, .. } | Place::Policy { list, .. } => *list != Run::User,
                Place::Folder { everyone, .. } => *everyone,
                Place::Service { .. } => true,
                Place::Store { .. } | Place::Task { .. } => false,
            },
            place: raw.place,
            source: raw.source,
            name: shown,
            maker: if maker.is_empty() { raw.maker } else { maker },
            command: raw.command,
            file,
            missing,
            on: raw.on,
            lock: raw.lock,
        })
    }

    /// Everything that starts with Windows. An administrator window reads
    /// what belongs to the account with the account's own access.
    pub(crate) fn load() -> Found {
        let admin = platform::elevation().unwrap_or(false);
        type Read = Box<dyn Fn() -> io::Result<Vec<Raw>> + Sync>;
        let own = |read: fn(bool) -> io::Result<Vec<Raw>>| -> Read {
            Box::new(move || with_user_access(|| read(admin))?)
        };
        let sources: [(Source, Read); 7] = [
            (Source::Registry, own(|admin| list(Run::User, admin))),
            (
                Source::Registry,
                Box::new(move || {
                    let mut found = list(Run::Computer, admin)?;
                    found.extend(list(Run::Small, admin)?);
                    Ok(found)
                }),
            ),
            (Source::Folder, own(|admin| shortcuts(false, admin))),
            (Source::Folder, Box::new(move || shortcuts(true, admin))),
            (Source::Store, own(|_| store())),
            (Source::Task, Box::new(move || scheduled(admin))),
            (Source::Service, Box::new(move || services(admin))),
        ];
        let mut gaps = Vec::new();
        let mut all = Vec::new();
        let read = threads::map(sources.len(), |index| (sources[index].1)());
        for ((source, _), result) in sources.iter().zip(read) {
            match result {
                Ok(found) => all.extend(found),
                Err(_) if !gaps.contains(source) => gaps.push(*source),
                Err(_) => (),
            }
        }
        // Most of the time goes into the version details of the programs.
        let mut lanes = Lanes::default();
        let places: Vec<_> = all
            .iter()
            .map(|raw| {
                let line = expanded(&raw.command);
                let path = named_file(&line).map(Path::new);
                lanes.drive(path.unwrap_or(Path::new(r"C:\")))
            })
            .collect();
        let all: Vec<_> = all
            .into_iter()
            .map(|raw| std::sync::Mutex::new(Some(raw)))
            .collect();
        let items = threads::map_lanes(
            lanes.media,
            all.len(),
            |index| places[index],
            |index| {
                let raw = all[index].lock().ok()?.take()?;
                describe(raw)
            },
        );
        Found {
            items: sorted(items.into_iter().flatten().collect()),
            gaps,
        }
    }

    /// This moment, counted as Windows does: in steps of 100 nanoseconds
    /// since 1601.
    fn now() -> u64 {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let since = since.unwrap_or_default();
        since.as_secs() * 10_000_000
            + u64::from(since.subsec_nanos()) / 100
            + 116_444_736_000_000_000
    }

    fn approve(hive: Hive, path: &str, name: &str, on: bool) -> io::Result<()> {
        let key = Key::make(hive, path)?;
        let before = match key.get(name)? {
            Some(Data::Bytes(bytes)) => Some(bytes),
            _ => None,
        };
        key.set(name, &Data::Bytes(state(on, before.as_deref(), now())))?;
        if approval(&Some(key), name) == on {
            Ok(())
        } else {
            Err(changed())
        }
    }

    fn changed() -> io::Error {
        io::Error::other("The item changed. Refresh the list and try again.")
    }

    /// The same item has to be there still.
    fn check(there: bool) -> io::Result<()> {
        there.then_some(()).ok_or_else(changed)
    }

    fn own(on: bool, item: &Item) -> io::Result<()> {
        match &item.place {
            Place::Run { list, name } => {
                let key = Key::open(list.hive(), RUN)?;
                let command = key.and_then(|key| key.text(name));
                check(command.as_deref() == Some(item.command.as_str()))?;
                let (hive, path) = list.approvals();
                approve(hive, &path, name, on)
            }
            Place::Folder { everyone, name } => {
                let folder = startup_folder(*everyone);
                check(folder.is_some_and(|folder| folder.join(name).is_file()))?;
                let (hive, path) = folder_approvals(*everyone);
                approve(hive, &path, name, on)
            }
            Place::Store { family, task } => {
                let key = Key::change(Hive::User, &store_path(family, task))?;
                let key = key.ok_or_else(changed)?;
                check(key.number("State").is_some_and(|state| state <= 2))?;
                if on {
                    key.set("State", &Data::Number(2))?;
                    key.set("UserEnabledStartupOnce", &Data::Number(1))?;
                } else {
                    let seconds = crate::Core::now() as u32;
                    key.set("State", &Data::Number(1))?;
                    key.set("LastDisabledTime", &Data::Number(seconds))?;
                }
                check((key.number("State") == Some(2)) == on)
            }
            Place::Policy { .. } | Place::Task { .. } | Place::Service { .. } => {
                Err(io::ErrorKind::InvalidInput.into())
            }
        }
    }

    /// Only an administrator gets here. The mark says that the service
    /// started with Windows before, for as long as it is turned off.
    fn service(name: &str, on: bool) -> io::Result<()> {
        let path = format!(r"{SERVICES}\{name}");
        let key = Key::change(Hive::Computer, &path)?.ok_or_else(changed)?;
        let start = key.number("Start");
        if on {
            check(key.has(MARK) && matches!(start, Some(2 | 3)))?;
            let start = match key.number(MARK) {
                Some(DELAYED) => Start::Delayed,
                _ => Start::WithWindows,
            };
            services::turn(name, start)?;
            key.unset(MARK)
        } else {
            check(start == Some(2))?;
            let delayed = key
                .number("DelayedAutostart")
                .is_some_and(|value| value != 0);
            key.set(MARK, &Data::Number(if delayed { DELAYED } else { 1 }))?;
            services::turn(name, Start::Manual).inspect_err(|_| {
                let _ = key.unset(MARK);
            })
        }
    }

    /// Turn an item on or off.
    pub(crate) fn turn(item: &Item, on: bool) -> io::Result<()> {
        if item.lock != Lock::Free {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        match &item.place {
            Place::Task { path } => check(tasks::turn(path, on)? == on),
            Place::Service { name } => service(name, on),
            Place::Run { .. } | Place::Folder { .. } if item.everyone => own(on, item),
            _ => with_user_access(|| own(on, item))?,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::Core::platform::registry::Scratch;

        #[test]
        fn an_item_is_turned_off_and_on_in_the_list_of_windows() {
            let scratch = Scratch::new("approve");
            let path = scratch.path("Run");
            let on = |name| approval(&Key::open(Hive::User, &path).unwrap(), name);
            assert!(on("App"));
            approve(Hive::User, &path, "App", false).unwrap();
            assert!(!on("App") && on("Other"));
            let key = Key::open(Hive::User, &path).unwrap().unwrap();
            let Some(Data::Bytes(bytes)) = key.get("App").unwrap() else {
                panic!("the state is made of bytes")
            };
            assert_eq!((bytes.len(), bytes[0]), (12, 3));
            assert_ne!(bytes[4..], [0; 8]);
            approve(Hive::User, &path, "App", true).unwrap();
            assert!(on("App"));
            assert_eq!(
                key.get("App").unwrap(),
                Some(Data::Bytes([[2, 0, 0, 0], [0; 4], [0; 4]].concat()))
            );
        }

        #[test]
        fn the_path_of_a_service_is_written_in_full() {
            let windows = expanded("%SystemRoot%");
            for (command, path) in [
                (r"\SystemRoot\System32\a.exe -x", r"\System32\a.exe -x"),
                (r"system32\svchost.exe -k a", r"\System32\svchost.exe -k a"),
            ] {
                assert_eq!(service_path(command), windows.clone() + path);
            }
            assert_eq!(service_path(r"\??\C:\App\a.exe"), r"C:\App\a.exe");
            assert_eq!(service_path(r#""C:\App\a.exe""#), r#""C:\App\a.exe""#);
        }

        #[test]
        fn the_list_of_this_computer_can_be_read() {
            let found = load();
            for item in &found.items {
                assert!(!item.name.is_empty(), "{item:?}");
            }
            assert!(!found.gaps.contains(&Source::Service));
            // Each part by itself, with whatever access this test has.
            for run in [Run::User, Run::Computer, Run::Small] {
                assert!(list(run, false).is_ok(), "{run:?}");
            }
            assert!(shortcuts(false, false).is_ok() && shortcuts(true, false).is_ok());
            assert!(store().is_ok());
            if platform::inconclusive_without_standard_session() {
                return;
            }
            for source in [Source::Registry, Source::Folder, Source::Store] {
                assert!(!found.gaps.contains(&source), "{source:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_byte_says_whether_an_item_is_off() {
        for first in [2, 6, 0] {
            assert!(allowed(Some(&[first, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        }
        for first in [3, 7, 1] {
            assert!(!allowed(Some(&[first, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8])));
        }
        assert!(allowed(None) && allowed(Some(&[])));
        // Windows' other marks in it stay.
        let off = state(false, Some(&[6, 0, 0, 0]), 0x0102);
        assert_eq!(off, [7, 0, 0, 0, 2, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            state(true, Some(&off), 9),
            [6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(state(true, None, 9)[0], 2);
        assert_eq!(state(false, None, 9)[0], 3);
    }

    #[test]
    fn the_demo_shows_every_kind_of_item() {
        let found = demo();
        assert_eq!(sorted(found.items.clone()), found.items);
        for group in Group::ALL {
            let of_group = |item: &&Item| item.source.group() == group;
            let items: Vec<_> = found.items.iter().filter(of_group).collect();
            assert!(items.iter().any(|item| item.on), "{group:?}");
        }
        assert!(found.items.iter().any(|item| item.missing));
        assert!(found.items.iter().any(|item| !item.on));
    }
}
