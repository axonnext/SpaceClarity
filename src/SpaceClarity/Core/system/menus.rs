//! The menu that a right-click opens in File Explorer, and which entries
//! programs have added to it. An entry is turned off for this account only,
//! with a setting that Windows has for it. The program's own registration
//! stays as it is, and turning the entry on again takes the setting away.
use std::path::PathBuf;

/// What the menu is opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Spot {
    Files,
    /// Only certain types of files.
    Types,
    Folders,
    /// The empty space in a folder.
    Background,
    Desktop,
    Drives,
}

impl Spot {
    pub(crate) const ALL: [Self; 6] = [
        Self::Files,
        Self::Types,
        Self::Folders,
        Self::Background,
        Self::Desktop,
        Self::Drives,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Files => "All files",
            Self::Types => "Certain file types",
            Self::Folders => "Folders",
            Self::Background => "Empty space in a folder",
            Self::Desktop => "Desktop",
            Self::Drives => "Drives",
        }
    }
}

/// A command in the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Command {
    /// What it is registered for, such as `*` or `Directory\Background`.
    pub class: String,
    /// Its name there.
    pub verb: String,
    pub spot: Spot,
    pub on: bool,
}

/// How an entry gets into the menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// It stands in the registry, for each spot on its own.
    Commands(Vec<Command>),
    /// A program draws it when the menu opens. Windows can leave out a program
    /// everywhere, but not in one spot.
    Program { class: String, on: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub way: Way,
    pub name: String,
    /// The name is one of SpaceClarity's own texts, for what Windows itself
    /// calls by a name in every language.
    pub known: bool,
    /// The app that it belongs to.
    pub app: String,
    pub maker: String,
    /// The program or library behind it.
    pub file: Option<PathBuf>,
    pub spots: Vec<Spot>,
    /// The types of files it is for, such as `.mp4`.
    pub types: Vec<String>,
    /// It is only in the menu while Shift is held down.
    pub shift: bool,
    /// It is a part of Windows.
    pub windows: bool,
    /// It was turned off for everyone, which only an administrator can undo.
    pub locked: bool,
    /// Its program isn't there any more. Windows still shows a command.
    pub missing: bool,
}

impl Entry {
    /// Whether it is in the menu of a spot, or in any menu.
    pub(crate) fn on(&self, spot: Option<Spot>) -> bool {
        match &self.way {
            Way::Program { on, .. } => *on,
            Way::Commands(all) => all
                .iter()
                .any(|command| command.on && spot.is_none_or(|spot| command.spot == spot)),
        }
    }

    /// The spots where it is turned off although it is on in others.
    pub(crate) fn off_in(&self) -> Vec<Spot> {
        let mut spots = self.spots.clone();
        if !self.on(None) {
            return Vec::new();
        }
        spots.retain(|&spot| !self.on(Some(spot)));
        spots
    }
}

/// Take over a change that was made to an entry. Whether File Explorer has to
/// start again for it.
pub(crate) fn changed(entries: &mut [Entry], index: usize, spot: Option<Spot>, on: bool) -> bool {
    let Some(entry) = entries.get_mut(index) else {
        return false;
    };
    let class = match &mut entry.way {
        Way::Commands(all) => {
            // One registration can stand for two spots.
            let same: Vec<_> = all
                .iter()
                .filter(|command| spot.is_none_or(|spot| command.spot == spot))
                .map(|command| command.class.clone())
                .collect();
            for command in all.iter_mut() {
                if same.contains(&command.class) {
                    command.on = on;
                }
            }
            return false;
        }
        Way::Program { class, .. } => class.clone(),
    };
    // The same program can draw entries under another name.
    for entry in entries {
        if let Way::Program { class: own, on: is } = &mut entry.way
            && *own == class
        {
            *is = on;
            entry.locked &= !on;
        }
    }
    true
}

/// The entries in the order in which they are listed: by app, and those of
/// Windows last.
fn sorted(mut entries: Vec<Entry>) -> Vec<Entry> {
    entries.sort_by_cached_key(|entry| {
        (
            entry.windows,
            entry.app.to_lowercase(),
            entry.name.to_lowercase(),
            entry.spots.clone(),
        )
    });
    entries
}

#[derive(Debug, Default)]
pub(crate) struct Found {
    pub entries: Vec<Entry>,
    /// Not everything could be read.
    pub partial: bool,
}

/// Verbs that Windows needs for itself. Without them, a double-click could
/// stop working.
#[cfg(any(windows, test))]
fn vital(verb: &str) -> bool {
    const VITAL: [&str; 12] = [
        "open",
        "opennew",
        "opennewprocess",
        "opennewtab",
        "opennewwindow",
        "explore",
        "openas",
        "find",
        "printto",
        "runas",
        "runasuser",
        "ddeexec",
    ];
    VITAL.iter().any(|name| verb.eq_ignore_ascii_case(name))
}

/// The verb that a double-click runs. The list of a class can begin with it.
#[cfg(any(windows, test))]
fn first_verb(list: &str) -> &str {
    list.split([',', ' '])
        .find(|verb| !verb.is_empty())
        .unwrap_or("")
}

/// Programs can leave it to Windows to name a few verbs.
#[cfg(any(windows, test))]
fn usual_name(verb: &str) -> Option<&'static str> {
    const NAMES: [&str; 4] = ["Edit", "Play", "Preview", "Print"];
    let mut names = NAMES.into_iter();
    names.find(|name| verb.eq_ignore_ascii_case(name))
}

/// A name without the sign for the key that chooses it. Two of them are the
/// sign itself.
#[cfg(any(windows, test))]
fn without_mark(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut letters = name.trim().chars().peekable();
    while let Some(letter) = letters.next() {
        if letter == '&' {
            out.extend(letters.next_if_eq(&'&'));
        } else {
            out.push(letter);
        }
    }
    // Some languages add the key in brackets, such as "Öffnen (&O)".
    if let Some(start) = out.rfind('(')
        && out.ends_with(')')
        && out[start..].chars().count() == 3
        && name.contains("(&")
    {
        out.truncate(start);
    }
    out.trim().to_owned()
}

/// The parts of Windows' own menu that are drawn by a program. Their classes
/// have no names that people know.
#[cfg(any(windows, test))]
const WINDOWS: [(&str, &str); 17] = [
    (
        "{09A47860-11B0-4DA5-AFA5-26D86198A780}",
        "Scan with Microsoft Defender",
    ),
    ("{F81E9010-6EA4-11CE-A7FF-00AA003CA9F6}", "Give access to"),
    ("{E2BF9676-5F8F-435C-97EB-11607A5BEDF7}", "Share"),
    ("{7AD84985-87B4-4A16-BE58-8B72A5B390F7}", "Cast to device"),
    (
        "{596AB062-B4D2-4215-9F74-E9109B0A8153}",
        "Restore previous versions",
    ),
    (
        "{3DAD6C5D-2167-4CAE-9914-F99E41C12CFA}",
        "Include in library",
    ),
    ("{7BA4C740-9E81-11CF-99D3-00AA004AE837}", "Send to"),
    ("{F3D06E7C-1E45-4A26-847E-F9FCDEE59BE0}", "Copy as path"),
    ("{470C0EBD-5D73-4D58-9CED-E91E22E23282}", "Pin to Start"),
    (
        "{A2A9545D-A0C2-42B4-9708-A0B2BADD77C8}",
        "Pin to Start menu",
    ),
    ("{90AA3A4E-1CBA-4233-B8BB-535773D48449}", "Pin to taskbar"),
    (
        "{1D27F844-3A1F-4410-85AC-14651078412D}",
        "Troubleshoot compatibility",
    ),
    ("{D969A300-E7FF-11D0-A93B-00A0C90F2719}", "New (submenu)"),
    ("{FFE2A43C-56B9-4BF5-9A79-CC6D4285608A}", "Rotate pictures"),
    ("{E61BF828-5E63-4287-BEF1-60B1A4FDE0E3}", "Work Folders"),
    (
        "{474C98EE-CF3D-41F5-80E3-4AAB0AB04301}",
        "Always available offline",
    ),
    ("{A470F8CF-A1E8-4F65-8335-227475AA5C46}", "File ownership"),
];

#[cfg(windows)]
pub(crate) use native::{load, turn};

#[cfg(not(windows))]
pub(crate) fn load() -> Found {
    Found::default()
}

#[cfg(not(windows))]
pub(crate) fn turn(_: &Entry, _: Option<Spot>, _: bool) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Entries for the demo, on a computer that doesn't exist.
pub(crate) fn demo() -> Found {
    fn entry(app: &str, maker: &str, name: &str, way: Way, spots: &[Spot], file: &str) -> Entry {
        Entry {
            way,
            name: name.into(),
            known: false,
            app: app.into(),
            maker: maker.into(),
            file: Some(file.into()),
            spots: spots.to_vec(),
            types: Vec::new(),
            shift: false,
            windows: false,
            locked: false,
            missing: false,
        }
    }
    fn commands(verb: &str, spots: &[(&str, Spot, bool)]) -> Way {
        let commands = spots.iter().map(|&(class, spot, on)| Command {
            class: class.into(),
            verb: verb.into(),
            spot,
            on,
        });
        Way::Commands(commands.collect())
    }
    fn program(number: u32, on: bool) -> Way {
        Way::Program {
            class: format!("{{{number:08X}-0000-4000-8000-000000000000}}"),
            on,
        }
    }
    use Spot::{Background, Desktop, Drives, Files, Folders, Types};
    let radio = r"C:\Program Files\Pocket Radio\radio.exe";
    let studio = r"C:\Program Files\Studio Canvas\canvas.exe";
    let mut entries = vec![
        entry(
            "Archive Box",
            "Fabrikam",
            "Archive Box",
            program(1, true),
            &[Files, Folders, Drives],
            r"C:\Program Files\Archive Box\menu.dll",
        ),
        entry(
            "Cloud Drive",
            "Contoso",
            "Share a Cloud Link",
            program(2, false),
            &[Files, Folders, Background],
            r"C:\Users\Demo\AppData\Local\Cloud Drive\shell.dll",
        ),
        entry(
            "Code Bench",
            "Litware",
            "Open with Code Bench",
            commands(
                "CodeBench",
                &[
                    ("*", Files, true),
                    ("Directory", Folders, true),
                    (r"Directory\Background", Background, false),
                    ("Drive", Drives, false),
                ],
            ),
            &[Files, Folders, Background, Drives],
            r"C:\Program Files\Code Bench\bench.exe",
        ),
        entry(
            "Pocket Radio",
            "Fabrikam",
            "Add to the Playlist",
            commands("Enqueue", &[("PocketRadio.Audio", Types, false)]),
            &[Types],
            radio,
        ),
        entry(
            "Pocket Radio",
            "Fabrikam",
            "Play with Pocket Radio",
            commands("PlayWith", &[("PocketRadio.Audio", Types, true)]),
            &[Types],
            radio,
        ),
        entry(
            "Studio Canvas",
            "Studio Canvas",
            "Edit with Studio Canvas",
            commands("Edit", &[(r"SystemFileAssociations\image", Types, true)]),
            &[Types],
            studio,
        ),
        entry(
            "Studio Canvas",
            "Studio Canvas",
            "Display Settings for Artists",
            program(3, true),
            &[Background, Desktop],
            studio,
        ),
    ];
    for entry in &mut entries {
        let types: &[&str] = match entry.app.as_str() {
            "Pocket Radio" => &[
                ".aac", ".aiff", ".flac", ".m4a", ".mp3", ".ogg", ".opus", ".wav", ".wma",
            ],
            "Studio Canvas" if entry.spots == [Types] => &[".bmp", ".jpg", ".png"],
            _ => &[],
        };
        entry.types = types.iter().map(|&kind| kind.into()).collect();
    }
    let own = [
        (
            "Give access to",
            program(4, false),
            &[Files, Folders, Drives][..],
        ),
        (
            "Restore previous versions",
            program(5, true),
            &[Files, Folders, Drives],
        ),
        (
            "Scan with Microsoft Defender",
            program(6, true),
            &[Files, Folders, Drives],
        ),
        ("Share", program(7, true), &[Files]),
    ];
    entries.extend(own.map(|(name, way, spots)| Entry {
        windows: true,
        known: true,
        file: None,
        ..entry("Windows", "Microsoft Corporation", name, way, spots, "")
    }));
    Found {
        entries: sorted(entries),
        partial: false,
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
            explorer,
            registry::{Data, Hive, Key, tidy},
        },
        system::{
            About, called, file_behind, gone, manifest, packages, packages::Package, picture,
        },
        threads,
    };
    use std::{
        collections::{BTreeMap, BTreeSet, HashMap},
        io,
        path::Path,
    };

    const CLASSES: &str = r"Software\Classes";
    const BLOCKED: &str = r"Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked";
    const CHOICES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts";
    /// With this value, a command is never shown in a menu. Programs can still
    /// use it.
    const HIDDEN: &str = "ProgrammaticAccessOnly";
    const HANDLERS: &str = r"shellex\ContextMenuHandlers";

    /// What is always looked at, and where its menu opens.
    const FIXED: [(&str, &[Spot]); 8] = [
        ("*", &[Spot::Files]),
        ("AllFilesystemObjects", &[Spot::Files, Spot::Folders]),
        ("Directory", &[Spot::Folders]),
        ("Folder", &[Spot::Folders, Spot::Drives]),
        (r"Directory\Background", &[Spot::Background]),
        ("DesktopBackground", &[Spot::Desktop]),
        ("Drive", &[Spot::Drives]),
        ("Unknown", &[Spot::Types]),
    ];

    /// The same key for the account and for the computer. What the account
    /// has comes first.
    struct Pair([Option<Key>; 2]);

    impl Pair {
        fn open(path: &str) -> Self {
            Self([Hive::User, Hive::Computer].map(|hive| Key::open(hive, path).ok().flatten()))
        }

        fn class(path: &str) -> Self {
            Self::open(&format!(r"{CLASSES}\{path}"))
        }

        fn there(&self) -> bool {
            self.0.iter().any(Option::is_some)
        }

        fn inside(&self, name: &str) -> Self {
            Self([0, 1].map(|index| {
                let key = self.0[index].as_ref()?;
                key.inside(name).ok().flatten()
            }))
        }

        fn text(&self, name: &str) -> Option<String> {
            let mut keys = self.0.iter().flatten();
            keys.find_map(|key| key.text(name).filter(|text| !text.is_empty()))
        }

        fn has(&self, name: &str) -> bool {
            self.0.iter().flatten().any(|key| key.has(name))
        }

        /// The names of the keys in both, each of them once.
        fn keys(&self) -> Vec<String> {
            let mut found: BTreeMap<String, String> = BTreeMap::new();
            for key in self.0.iter().flatten() {
                for name in key.keys().unwrap_or_default() {
                    found.entry(name.to_lowercase()).or_insert(name);
                }
            }
            found.into_values().collect()
        }
    }

    /// Each class that is used for types of files, with those types.
    type Kinds = BTreeMap<String, (String, BTreeSet<String>)>;

    /// Which classes have a part in the menu of each type of file.
    fn kinds() -> Kinds {
        let endings: Vec<_> = Pair::open(CLASSES)
            .keys()
            .into_iter()
            .filter(|name| name.starts_with('.') && name.len() > 1)
            .collect();
        let of_one = |index: usize| {
            let ending = &endings[index];
            let key = Pair::class(ending);
            let choice = Key::open(Hive::User, &format!(r"{CHOICES}\{ending}\UserChoice"));
            let chosen = choice.ok().flatten().and_then(|key| key.text("ProgId"));
            let mut classes = vec![ending.clone(), format!(r"SystemFileAssociations\{ending}")];
            classes.extend(chosen.or_else(|| key.text("")));
            classes.extend(
                key.text("PerceivedType")
                    .map(|kind| format!(r"SystemFileAssociations\{kind}")),
            );
            classes
        };
        let mut found = Kinds::new();
        let read = threads::map(endings.len(), of_one);
        for (ending, classes) in endings.iter().zip(read) {
            for class in classes {
                let (_, types) = found
                    .entry(class.to_lowercase())
                    .or_insert_with(|| (class, BTreeSet::new()));
                types.insert(ending.to_lowercase());
            }
        }
        found
    }

    /// A command as it is registered.
    struct Raw {
        class: String,
        verb: String,
        /// Without one, it is called by its verb.
        title: Option<String>,
        command: String,
        /// Everything that can say which app it belongs to, the command first.
        traces: Vec<String>,
        shift: bool,
        on: bool,
    }

    struct Class {
        spots: Vec<Spot>,
        types: Vec<String>,
        verbs: Vec<Raw>,
        /// The classes of the programs that draw entries.
        handlers: Vec<String>,
    }

    /// What runs the command of a verb.
    fn command(verb: &Pair) -> Option<String> {
        let inner = verb.inside("command");
        inner
            .text("")
            .or_else(|| inner.text("DelegateExecute"))
            .or_else(|| verb.text("ExplorerCommandHandler"))
            .or_else(|| verb.inside("DropTarget").text("CLSID"))
    }

    /// A submenu has no command of its own, but those in it do. The picture
    /// beside an entry is often in the program that made it.
    fn traces(verb: &Pair) -> Vec<String> {
        let mut found: Vec<_> = command(verb).into_iter().collect();
        let more = verb.text("ExtendedSubCommandsKey");
        let more = more.map(|path| Pair::class(&format!(r"{path}\shell")));
        for list in [Some(verb.inside("shell")), more].into_iter().flatten() {
            let names = list.keys().into_iter().take(16);
            found.extend(names.filter_map(|name| command(&list.inside(&name))));
        }
        let picture = verb
            .text("Icon")
            .map(|place| format!("\"{}\"", picture(&place)));
        found.extend(picture.filter(|place| place.len() > 2));
        found
    }

    fn verbs(class: &str) -> Vec<Raw> {
        let shell = Pair::class(&format!(r"{class}\shell"));
        if !shell.there() {
            return Vec::new();
        }
        let usual = shell.text("").unwrap_or_default();
        let usual = first_verb(&usual);
        let mut found = Vec::new();
        for verb in shell.keys() {
            if vital(&verb) || verb.eq_ignore_ascii_case(usual) {
                continue;
            }
            let key = shell.inside(&verb);
            // Windows or the program itself keeps these out of the menu.
            let machine = key.0[1].as_ref();
            let silent = [HIDDEN, "LegacyDisable", "HideBasedOnVelocityId"];
            if machine.is_some_and(|key| silent.iter().any(|name| key.has(name)))
                || key.has("LegacyDisable")
            {
                continue;
            }
            let own = key.0[0].as_ref().is_some_and(|key| key.has(HIDDEN));
            let command = command(&key).unwrap_or_default();
            let title = key
                .text("MUIVerb")
                .and_then(|text| told(&text))
                .or_else(|| key.text("").and_then(|text| told(&text)))
                .map(|text| without_mark(&text))
                .filter(|text| !text.is_empty());
            // What is left of an entry whose program is gone.
            if command.is_empty()
                && !key.has("SubCommands")
                && !key.inside("shell").there()
                && !key.has("ExtendedSubCommandsKey")
            {
                continue;
            }
            found.push(Raw {
                class: class.to_owned(),
                title,
                verb,
                command,
                traces: traces(&key),
                shift: key.has("Extended"),
                on: !own,
            });
        }
        found
    }

    fn handlers(class: &str) -> Vec<String> {
        let list = Pair::class(&format!(r"{class}\{HANDLERS}"));
        let mut found = Vec::new();
        for name in list.keys() {
            // The key has the class for its name, or as its value.
            let class =
                manifest::class(&name).or_else(|| manifest::class(&list.inside(&name).text("")?));
            found.extend(class);
        }
        found
    }

    fn classes() -> Vec<Class> {
        let kinds = kinds();
        let mut all: Vec<_> = FIXED
            .iter()
            .map(|&(name, spots)| (name.to_owned(), spots.to_vec(), Vec::new()))
            .collect();
        for (name, types) in kinds.into_values() {
            if !FIXED
                .iter()
                .any(|(fixed, _)| name.eq_ignore_ascii_case(fixed))
            {
                all.push((name, vec![Spot::Types], types.into_iter().collect()));
            }
        }
        let read = threads::map(all.len(), |index| {
            let name = &all[index].0;
            (verbs(name), handlers(name))
        });
        all.into_iter()
            .zip(read)
            .filter(|(_, (verbs, handlers))| !verbs.is_empty() || !handlers.is_empty())
            .map(|((_, spots, types), (verbs, handlers))| Class {
                spots,
                types,
                verbs,
                handlers,
            })
            .collect()
    }

    /// The library with a class in it.
    fn library(class: &str, packages: &[Package]) -> Option<PathBuf> {
        let key = Pair::class(&format!(r"CLSID\{class}"));
        let registered = ["InprocServer32", "LocalServer32"].iter().find_map(|kind| {
            let line = expanded(&key.inside(kind).text("")?);
            file_behind(&line, &|name| find_program(name))
        });
        registered.or_else(|| {
            packages.iter().find_map(|package| {
                let mut classes = package.manifest.classes.iter();
                let (_, file) = classes.find(|(id, _)| id == class)?;
                Some(package.folder.join(file)).filter(|file| file.is_file())
            })
        })
    }

    fn blocked(hive: Hive) -> BTreeSet<String> {
        let key = Key::open(hive, BLOCKED).ok().flatten();
        let names = key.and_then(|key| key.names().ok()).unwrap_or_default();
        names
            .iter()
            .filter_map(|name| manifest::class(name))
            .collect()
    }

    /// The name of an app, from what its program says or where it is.
    fn app(file: &Path, about: Option<&About>) -> String {
        let told = about.and_then(|about| {
            [&about.product, &about.name]
                .into_iter()
                .find(|name| !name.is_empty())
                .cloned()
        });
        told.unwrap_or_else(|| called(&file.to_string_lossy()).to_owned())
    }

    /// Put together what is the same entry in several places.
    fn join(entries: &mut Vec<Entry>, new: Entry) {
        let same = entries.iter_mut().find(|entry| {
            entry.name == new.name
                && entry.app == new.app
                && entry.file == new.file
                && entry.shift == new.shift
                && match (&entry.way, &new.way) {
                    (Way::Commands(a), Way::Commands(b)) => {
                        a[0].verb.eq_ignore_ascii_case(&b[0].verb)
                    }
                    (Way::Program { class: a, .. }, Way::Program { class: b, .. }) => a == b,
                    _ => false,
                }
        });
        let Some(entry) = same else {
            entries.push(new);
            return;
        };
        if let (Way::Commands(all), Way::Commands(more)) = (&mut entry.way, new.way) {
            all.extend(more);
        }
        entry.spots.extend(new.spots);
        entry.spots.sort();
        entry.spots.dedup();
        entry.types.extend(new.types);
        entry.types.sort();
        entry.types.dedup();
    }

    fn spots(kind: &str) -> Vec<Spot> {
        let fixed = FIXED
            .iter()
            .find(|(name, _)| kind.eq_ignore_ascii_case(name));
        fixed.map_or(vec![Spot::Types], |(_, spots)| spots.to_vec())
    }

    fn read() -> Found {
        let (packages, partial) = match packages::all() {
            Ok(packages) => (packages, false),
            Err(_) => (Vec::new(), true),
        };
        let off = [blocked(Hive::User), blocked(Hive::Computer)];
        let on = |class: &str| !off.iter().any(|list| list.contains(class));
        let locked = |class: &str| off[1].contains(class);
        let classes = classes();
        // Many entries are of the same program, so each is asked once.
        let mut wanted: BTreeSet<(bool, &str)> = BTreeSet::new();
        for class in &classes {
            let traces = class.verbs.iter().flat_map(|raw| &raw.traces);
            wanted.extend(traces.map(|text| (manifest::class(text).is_some(), text.as_str())));
            wanted.extend(class.handlers.iter().map(|id| (true, id.as_str())));
        }
        let wanted: Vec<_> = wanted.into_iter().collect();
        let known = threads::map(wanted.len(), |index| {
            let (handler, text) = wanted[index];
            let file = if handler {
                library(&manifest::class(text)?, &packages)
            } else {
                file_behind(&expanded(text), &|name| find_program(name))
            }?;
            let about = about(&file);
            Some((file, about))
        });
        let known: HashMap<&str, (PathBuf, Option<About>)> = wanted
            .iter()
            .zip(known)
            .filter_map(|((_, text), known)| Some((*text, known?)))
            .collect();

        let mut entries = Vec::new();
        for class in &classes {
            for raw in &class.verbs {
                let traces = raw.traces.iter();
                let found: Vec<_> = traces
                    .filter_map(|text| known.get(text.as_str()))
                    .map(|(file, about)| (file, about, of_windows(file, about.as_ref())))
                    .collect();
                // A program of an app says more than the part of Windows that
                // runs it.
                let program = found.iter().find(|(.., windows)| !windows);
                let program = program.or(found.first());
                let windows = program.is_some_and(|(.., windows)| *windows);
                let line = expanded(&raw.command);
                let gone = gone(&line).filter(|_| !known.contains_key(raw.command.as_str()));
                let spot = |spot: &Spot| Command {
                    class: raw.class.clone(),
                    verb: raw.verb.clone(),
                    spot: *spot,
                    on: raw.on,
                };
                let usual = usual_name(&raw.verb).filter(|_| raw.title.is_none());
                let name = (raw.title.clone())
                    .or(usual.map(str::to_owned))
                    .unwrap_or_else(|| raw.verb.clone());
                let entry = Entry {
                    way: Way::Commands(class.spots.iter().map(spot).collect()),
                    known: usual.is_some(),
                    app: match (program, gone) {
                        (Some((.., true)), _) => "Windows".into(),
                        (Some((file, about, _)), _) => app(file, about.as_ref()),
                        (None, Some(path)) => called(path).to_owned(),
                        // Nothing says where it comes from.
                        (None, None) => name.clone(),
                    },
                    name,
                    maker: program
                        .and_then(|(_, about, _)| Some(about.as_ref()?.maker.clone()))
                        .unwrap_or_default(),
                    file: program.map(|(file, ..)| (*file).clone()),
                    spots: class.spots.clone(),
                    types: class.types.clone(),
                    shift: raw.shift,
                    windows,
                    locked: false,
                    missing: gone.is_some(),
                };
                join(&mut entries, entry);
            }
            for id in &class.handlers {
                // Without its library, nothing is drawn.
                let Some((file, about)) = known.get(id.as_str()) else {
                    continue;
                };
                let windows = of_windows(file, about.as_ref());
                let app = if windows {
                    "Windows".to_owned()
                } else {
                    app(file, about.as_ref())
                };
                let name = if windows {
                    // Only those that people know by a name.
                    let known = WINDOWS.iter().find(|(class, _)| class == id);
                    let Some((_, name)) = known else {
                        continue;
                    };
                    (*name).to_owned()
                } else {
                    let own = about.as_ref().map(|about| about.name.clone());
                    own.filter(|name| !name.is_empty())
                        .unwrap_or_else(|| app.clone())
                };
                let entry = Entry {
                    way: Way::Program {
                        class: id.clone(),
                        on: on(id),
                    },
                    name,
                    known: windows,
                    app,
                    maker: about
                        .as_ref()
                        .map(|about| about.maker.clone())
                        .unwrap_or_default(),
                    file: Some(file.clone()),
                    spots: class.spots.clone(),
                    types: class.types.clone(),
                    shift: false,
                    windows,
                    locked: locked(id),
                    missing: false,
                };
                join(&mut entries, entry);
            }
        }
        for package in &packages {
            let mut ids: Vec<_> = package
                .manifest
                .verbs
                .iter()
                .map(|verb| &verb.class)
                .collect();
            ids.sort();
            ids.dedup();
            for verb in &package.manifest.verbs {
                let entry = Entry {
                    way: Way::Program {
                        class: verb.class.clone(),
                        on: on(&verb.class),
                    },
                    name: if ids.len() > 1 && !verb.id.is_empty() {
                        format!("{} ({})", package.name, verb.id)
                    } else {
                        package.name.clone()
                    },
                    known: false,
                    app: package.name.clone(),
                    maker: package.maker.clone(),
                    file: library(&verb.class, &packages),
                    spots: spots(&verb.kind),
                    types: Some(verb.kind.to_lowercase())
                        .filter(|kind| kind.starts_with('.'))
                        .into_iter()
                        .collect(),
                    shift: false,
                    windows: false,
                    locked: locked(&verb.class),
                    missing: false,
                };
                join(&mut entries, entry);
            }
        }
        Found {
            entries: sorted(entries),
            partial,
        }
    }

    /// Every entry that programs have added to the menu, and those of Windows
    /// that people know by a name.
    pub(crate) fn load() -> Found {
        with_user_access(read).unwrap_or(Found {
            entries: Vec::new(),
            partial: true,
        })
    }

    fn hide(classes: &str, command: &Command, on: bool) -> io::Result<()> {
        let path = format!(r"{classes}\{}\shell\{}", command.class, command.verb);
        if !on {
            return Key::make(Hive::User, &path)?.set(HIDDEN, &Data::Text(String::new()));
        }
        if let Some(key) = Key::change(Hive::User, &path)? {
            key.unset(HIDDEN)?;
        }
        // Take away what was only made for this value.
        tidy(Hive::User, classes, &path);
        Ok(())
    }

    fn block(hive: Hive, list: &str, class: &str, name: &str, on: bool) -> io::Result<()> {
        if !on {
            return Key::make(hive, list)?.set(class, &Data::Text(name.to_owned()));
        }
        // Another program can have written it with other braces or letters.
        if let Some(key) = Key::change(hive, list)? {
            for name in key.names()? {
                if manifest::class(&name).as_deref() == Some(class) {
                    key.unset(&name)?;
                }
            }
        }
        Ok(())
    }

    /// Turn an entry on or off, in one spot or in all of them.
    pub(crate) fn turn(entry: &Entry, spot: Option<Spot>, on: bool) -> io::Result<()> {
        match &entry.way {
            Way::Commands(all) => {
                let chosen = all
                    .iter()
                    .filter(|command| spot.is_none_or(|spot| command.spot == spot));
                with_user_access(|| {
                    // One class can stand for two spots. It is changed once.
                    let mut done = BTreeSet::new();
                    for command in chosen {
                        if done.insert(&command.class) {
                            hide(CLASSES, command, on)?;
                        }
                    }
                    Ok(())
                })?
                .inspect(|()| explorer::refresh())
            }
            Way::Program { class, .. } => {
                if on && entry.locked {
                    if !platform::elevation()? {
                        return Err(io::ErrorKind::PermissionDenied.into());
                    }
                    block(Hive::Computer, BLOCKED, class, &entry.name, true)?;
                }
                with_user_access(|| block(Hive::User, BLOCKED, class, &entry.name, on))?
                    .inspect(|()| explorer::refresh())
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::Core::platform::registry::Scratch;

        #[test]
        fn a_command_is_hidden_without_touching_the_rest_of_it() {
            let scratch = Scratch::new("hide");
            let command = |verb: &str| Command {
                class: "Directory".into(),
                verb: verb.into(),
                spot: Spot::Folders,
                on: true,
            };
            let path = |verb: &str| scratch.path(&format!(r"Directory\shell\{verb}"));
            let open = |verb: &str| Key::open(Hive::User, &path(verb)).unwrap();
            // One that is registered for the computer has no key here at first.
            hide(&scratch.0, &command("other"), false).unwrap();
            assert!(open("other").unwrap().has(HIDDEN));
            hide(&scratch.0, &command("other"), true).unwrap();
            assert!(open("other").is_none());
            assert!(
                Key::open(Hive::User, &scratch.path("Directory"))
                    .unwrap()
                    .is_none()
            );
            // One of this account keeps its command.
            let key = Key::make(Hive::User, &path("own")).unwrap();
            key.set("", &Data::Text("Open with &Own".into())).unwrap();
            hide(&scratch.0, &command("own"), false).unwrap();
            assert!(key.has(HIDDEN));
            hide(&scratch.0, &command("own"), true).unwrap();
            assert!(!key.has(HIDDEN));
            assert_eq!(key.text("").as_deref(), Some("Open with &Own"));
        }

        #[test]
        fn a_program_is_left_out_by_its_class() {
            let scratch = Scratch::new("block");
            let list = scratch.path("Blocked");
            let (one, two) = (WINDOWS[0].0, WINDOWS[1].0);
            block(Hive::User, &list, one, "One", false).unwrap();
            let key = Key::open(Hive::User, &list).unwrap().unwrap();
            assert_eq!(key.text(one).as_deref(), Some("One"));
            let small = two.to_lowercase();
            Key::make(Hive::User, &list)
                .unwrap()
                .set(&small, &Data::Text(String::new()))
                .unwrap();
            block(Hive::User, &list, two, "Two", true).unwrap();
            assert_eq!(key.names().unwrap(), [one]);
            block(Hive::User, &list, one, "One", true).unwrap();
            assert!(key.names().unwrap().is_empty());
        }

        #[test]
        fn a_submenu_belongs_to_the_app_of_its_commands() {
            let scratch = Scratch::new("traces");
            let set = |path: &str, name: &str, text: &str| {
                let key = Key::make(Hive::User, &scratch.path(path)).unwrap();
                key.set(name, &Data::Text(text.into())).unwrap();
            };
            let traces = |path: &str| traces(&Pair::open(&scratch.path(path)));
            set("tools", "SubCommands", "");
            set("tools", "Icon", r"C:\Tools\tools.ico,0");
            set(r"tools\shell\one\command", "", r#""C:\Tools\one.exe" "%1""#);
            assert_eq!(
                traces("tools"),
                [r#""C:\Tools\one.exe" "%1""#, r#""C:\Tools\tools.ico""#]
            );
            set(r"plain\command", "", "notepad.exe %1");
            assert_eq!(traces("plain"), ["notepad.exe %1"]);
            set(r"drawn\command", "DelegateExecute", WINDOWS[0].0);
            assert_eq!(traces("drawn"), [WINDOWS[0].0]);
            assert!(traces("nothing").is_empty());
        }

        #[test]
        fn the_menu_of_this_computer_can_be_read() {
            // Also with whatever access this test has.
            let mut found = load();
            found.entries.extend(read().entries);
            for entry in &found.entries {
                assert!(!entry.name.is_empty() && !entry.app.is_empty(), "{entry:?}");
                assert!(!entry.spots.is_empty(), "{entry:?}");
                if let Way::Commands(all) = &entry.way {
                    assert!(all.iter().all(|command| !vital(&command.verb)));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Core::system::manifest::class;

    #[test]
    fn names_lose_the_sign_for_their_key() {
        for (name, shown) in [
            ("Open with &Code", "Open with Code"),
            ("Drag && Drop", "Drag & Drop"),
            ("  &Scan  ", "Scan"),
            ("開く (&O)", "開く"),
            ("Open (x)", "Open (x)"),
            ("", ""),
        ] {
            assert_eq!(without_mark(name), shown);
        }
    }

    #[test]
    fn what_a_double_click_needs_is_never_offered() {
        for verb in ["open", "Open", "runas", "OpenAs", "explore"] {
            assert!(vital(verb), "{verb}");
        }
        for verb in ["VSCode", "print", "openwith", "AddToPlaylistVLC"] {
            assert!(!vital(verb), "{verb}");
        }
        assert_eq!(first_verb("Play,Enqueue"), "Play");
        assert_eq!(first_verb(" none"), "none");
        assert_eq!(first_verb(""), "");
        assert_eq!(usual_name("print"), Some("Print"));
        assert!(usual_name("printto").is_none() && usual_name("VSCode").is_none());
    }

    #[test]
    fn the_known_parts_of_windows_are_all_different() {
        for (index, (id, name)) in WINDOWS.iter().enumerate() {
            assert_eq!(class(id).as_deref(), Some(*id));
            let others = &WINDOWS[index + 1..];
            assert!(
                !others
                    .iter()
                    .any(|(other, label)| other == id || label == name)
            );
        }
    }

    #[test]
    fn an_entry_can_be_off_in_one_spot_only() {
        let found = demo();
        let find = |name: &str| {
            found
                .entries
                .iter()
                .find(|entry| entry.name == name)
                .unwrap()
        };
        let bench = find("Open with Code Bench");
        assert!(bench.on(None) && bench.on(Some(Spot::Files)));
        assert!(!bench.on(Some(Spot::Drives)));
        assert_eq!(bench.off_in(), [Spot::Background, Spot::Drives]);
        let link = find("Share a Cloud Link");
        assert!(!link.on(None) && link.off_in().is_empty());
        // Windows comes after the programs.
        let first = found
            .entries
            .iter()
            .position(|entry| entry.windows)
            .unwrap();
        assert!(found.entries[first..].iter().all(|entry| entry.windows));
        assert_eq!(sorted(found.entries.clone()), found.entries);
    }

    #[test]
    fn a_change_is_taken_over_where_it_counts() {
        let mut entries = demo().entries;
        let find = |entries: &[Entry], name: &str| {
            entries.iter().position(|entry| entry.name == name).unwrap()
        };
        let bench = find(&entries, "Open with Code Bench");
        // Only in one spot.
        assert!(!changed(&mut entries, bench, Some(Spot::Files), false));
        assert!(!entries[bench].on(Some(Spot::Files)) && entries[bench].on(Some(Spot::Folders)));
        changed(&mut entries, bench, None, true);
        assert!(entries[bench].off_in().is_empty() && entries[bench].on(None));
        // One key stands for files and folders.
        if let Way::Commands(all) = &mut entries[bench].way {
            for command in all.iter_mut().take(2) {
                command.class = "AllFilesystemObjects".into();
            }
        }
        changed(&mut entries, bench, Some(Spot::Folders), false);
        assert_eq!(entries[bench].off_in(), [Spot::Files, Spot::Folders]);
        // The same program under two names.
        let link = find(&entries, "Share a Cloud Link");
        let mut twin = entries[link].clone();
        twin.name = "Another Name".into();
        twin.locked = true;
        entries.push(twin);
        assert!(changed(&mut entries, link, None, true));
        assert!(entries[link].on(None));
        assert!(
            entries
                .last()
                .is_some_and(|twin| twin.on(None) && !twin.locked)
        );
    }
}
