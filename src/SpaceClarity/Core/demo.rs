use crate::Core::{
    catalog::{Action, CUSTOM, DEVELOPERS, MODELS, PROJECTS, Rule},
    engine::{
        Finding,
        compact::Place,
        duplicates::{Copied, Found},
    },
    spacemap::{BigFile, Folder, SpaceMap},
    storage::Report,
};
use std::path::{Path, PathBuf};

pub fn findings() -> Vec<Finding> {
    use Action::*;
    [
        (
            "temp",
            "Temporary",
            "Temporary files",
            "Temporary files older than one day.",
            r"C:\Users\Demo\AppData\Local\Temp",
            Tree,
            true,
            680_000_000,
            1210,
        ),
        (
            "browser",
            "Browsers",
            "Edge cache",
            "Cached web content. Your bookmarks and logins are kept.",
            r"C:\Users\Demo\AppData\Local\Microsoft\Edge\User Data\Default\Cache",
            Cache,
            true,
            1_780_000_000,
            4250,
        ),
        (
            "apps",
            "Applications",
            "Discord cache",
            "Downloaded application content that can be rebuilt.",
            r"C:\Users\Demo\AppData\Roaming\discord\Cache",
            Cache,
            true,
            490_000_000,
            303,
        ),
        (
            "crash",
            "Crash reports",
            "Crash dumps",
            "Diagnostic information from applications that closed unexpectedly.",
            r"C:\Users\Demo\AppData\Local\CrashDumps",
            Tree,
            true,
            144_000_000,
            3,
        ),
        (
            "gpu",
            "Shader caches",
            "DirectX shader cache",
            "Games can recompile shaders after cleanup.",
            r"C:\Users\Demo\AppData\Local\D3DSCache",
            Cache,
            true,
            2_600_000_000,
            316,
        ),
        (
            "browser-firefox",
            "Browsers",
            "Firefox cache",
            "Cached web content. Your bookmarks and logins are kept.",
            r"C:\Users\Demo\AppData\Local\Mozilla\Firefox\Profiles\Demo\cache2",
            Cache,
            true,
            640_000_000,
            1810,
        ),
        (
            "npm",
            DEVELOPERS,
            "npm",
            "Rebuildable cached files. Close the application to release files in use.",
            r"C:\Users\Demo\AppData\Local\npm-cache\_cacache",
            Tree,
            false,
            470_000_000,
            872,
        ),
        (
            "rust-incremental",
            PROJECTS,
            "Rust — DemoProject",
            "Unchanged for at least 7 days. The next build takes longer.",
            r"C:\Users\Demo\Projects\DemoProject\target\debug",
            Tree,
            false,
            3_140_000_000,
            1846,
        ),
        (
            "model",
            MODELS,
            "LM Studio — Granite-Q4",
            "Model weights only. Back up custom models before permanently deleting them.",
            r"C:\Users\Demo\.lmstudio\models\Demo\Granite-Q4",
            Tree,
            false,
            4_257_000_000,
            1,
        ),
        (
            "custom",
            CUSTOM,
            "*.bak",
            "Review files matching the rules you saved in Settings.",
            r"D:\Exports",
            Tree,
            false,
            250_000_000,
            4,
        ),
        (
            "recycle",
            "Recycle Bin",
            "Recycle Bin",
            "Only checked items will be permanently deleted.",
            r"",
            RecycleBin,
            false,
            3_720_000_000,
            117,
        ),
        (
            "steam",
            "Steam games",
            "Example game",
            "Steam manages the uninstall and asks for confirmation.",
            r"C:\Games\steamapps\common\Example",
            Steam(1),
            false,
            13_280_000_000,
            1,
        ),
    ]
    .into_iter()
    .map(
        |(id, group, label, detail, path, action, default_selected, bytes, files)| {
            let f = Finding::demo(
                Rule {
                    id: id.into(),
                    running: false,
                    group: group.into(),
                    label: label.into(),
                    detail: detail.into(),
                    path: PathBuf::from(path),
                    action,
                    default_selected,
                    min_age_days: match id {
                        "temp" => 1,
                        "rust-incremental" => 7,
                        _ => 0,
                    },
                    min_bytes: 0,
                    reach: Default::default(),
                },
                bytes,
                files,
            );
            if f.rule.action == RecycleBin {
                f.with_bin_items(bin_items())
            } else {
                f
            }
        },
    )
    .chain(demo_installers())
    .chain(demo_personal())
    .chain(demo_windows())
    .chain([demo_hibernation()])
    .collect()
}

// Keep these synthetic paths independent of the host's Windows installation.
fn demo_windows() -> impl Iterator<Item = Finding> {
    use crate::Core::catalog::WindowsTarget::*;
    [
        (Updates, 460_000_000, 42),
        (Delivery, 212_000_000, 12),
        (Temp, 93_000_000, 205),
        (Minidumps, 24_000_000, 3),
        (MemoryDump, 318_000_000, 1),
        (Archived, 7_000_000, 8),
        (Queued, 2_000_000, 2),
    ]
    .into_iter()
    .map(|(target, bytes, files)| {
        let (label, relative, detail, min_age_days, action) = target.spec();
        let root = match target {
            Archived | Queued => r"C:\ProgramData",
            _ => r"C:\Windows",
        };
        let path = format!(r"{root}\{}", relative.replace('/', r"\"));
        Finding::demo(
            Rule {
                id: format!("windows:{path}"),
                running: false,
                group: "Windows leftovers".into(),
                label: label.into(),
                detail: detail.into(),
                path: PathBuf::from(path),
                action,
                default_selected: false,
                min_age_days,
                min_bytes: 0,
                reach: Default::default(),
            },
            bytes,
            files,
        )
    })
}

/// The file that Disk Atlas shows among the demo's system files.
fn demo_hibernation() -> Finding {
    Finding::demo(
        Rule {
            id: "hibernation".into(),
            running: false,
            group: "Hibernation".into(),
            label: "Hibernation file".into(),
            detail: "Disabling hibernation also disables Fast Startup. You can enable hibernation again in Settings.".into(),
            path: r"C:\hiberfil.sys".into(),
            action: Action::Hibernate,
            default_selected: false,
            min_age_days: 0,
            min_bytes: 0,
            reach: Default::default(),
        },
        1_700_000_000,
        1,
    )
}

fn demo_installers() -> impl Iterator<Item = Finding> {
    [
        ("Blender-4.3-windows-x64.msi", 730_000_000),
        ("OBS-Studio-Installer.exe", 159_000_000),
        ("VSCodeUserSetup-x64.exe", 108_000_000),
        ("Inkscape-x64.msi", 98_000_000),
        ("Audacity-Setup-x64.exe", 65_000_000),
        ("KiCad-Setup.exe", 60_000_000),
        ("Git-x64.exe", 57_000_000),
        ("VLC-win64.exe", 44_000_000),
        ("python-amd64.exe", 31_000_000),
        ("Node-x64.msi", 29_000_000),
        ("7z-x64.exe", 1_600_000),
    ]
    .into_iter()
    .zip([46, 12, 38, 74, 29, 9, 53, 91, 26, 15, 63])
    .map(|((name, bytes), days)| {
        Finding::demo(
            Rule {
                id: format!("download:{name}"),
                running: false,
                group: "Old installers".into(),
                label: name.into(),
                detail: format!("Added or changed {days} days ago."),
                path: PathBuf::from(format!(r"C:\Users\Demo\Downloads\{name}")),
                action: Action::Installer,
                default_selected: false,
                min_age_days: 7,
                min_bytes: 0,
                reach: Default::default(),
            },
            bytes,
            1,
        )
    })
}

fn demo_personal() -> impl Iterator<Item = Finding> {
    [
        (
            "Field recordings.zip",
            r"C:\Users\Demo\Downloads\Field recordings.zip",
            "Untouched for 62 days.",
            Action::LargeDownload,
            695_000_000,
            1,
        ),
        (
            "Photo Studio Classic",
            r"C:\Users\Demo\AppData\Roaming\Photo Studio Classic",
            "Last changed 145 days ago. Review for saved data.",
            Action::Leftover,
            318_000_000,
            86,
        ),
        (
            "Trail Journal",
            r"C:\Users\Demo\AppData\Local\Trail Journal",
            "Last changed 210 days ago. Review for saved data.",
            Action::Leftover,
            95_000_000,
            18,
        ),
    ]
    .into_iter()
    .map(|(name, path, detail, action, bytes, files)| {
        let (group, min_age_days, mib) = if action == Action::LargeDownload {
            ("Large downloads", 30, 250)
        } else {
            ("Leftover app folders", 90, 50)
        };
        Finding::demo(
            Rule {
                id: format!("{group}:{path}"),
                running: false,
                group: group.into(),
                label: name.into(),
                detail: detail.into(),
                path: path.into(),
                action,
                default_selected: false,
                min_age_days,
                min_bytes: mib << 20,
                reach: Default::default(),
            },
            bytes,
            files,
        )
    })
}

/// The example drives have separate contents. The saved sample document represents an older scan.
pub fn map() -> SpaceMap {
    example_map(
        r"C:\",
        &[
            ("", 239_000_000_000, 36420),
            ("Users", 105_000_000_000, 13500),
            (r"Users\Demo", 105_000_000_000, 13500),
            (r"Users\Demo\Videos", 57_000_000_000, 550),
            (r"Users\Demo\Downloads", 35_000_000_000, 6450),
            (r"Users\Demo\AppData", 13_000_000_000, 6500),
            ("Program Files", 52_000_000_000, 7600),
            ("Windows", 39_000_000_000, 10400),
            ("Games", 24_000_000_000, 1300),
            ("ProgramData", 11_000_000_000, 3400),
            ("$Recycle.Bin", 3_720_000_000, 117),
        ],
        &[
            (r"Users\Demo\Videos\Lake footage.mkv", 11_000_000_000),
            (r"Users\Demo\Downloads\Archive.zip", 7_000_000_000),
            (r"Users\Demo\Downloads\Windows-media.iso", 5_700_000_000),
            (r"Games\Example.pak", 4_000_000_000),
            (r"Users\Demo\Videos\Trail camera.mp4", 3_960_000_000),
            (r"ProgramData\Simulator\World.dat", 2_700_000_000),
            ("pagefile.sys", 2_140_000_000),
            ("hiberfil.sys", 1_700_000_000),
            ("swapfile.sys", 260_000_000),
            ("Recovery.log", 89_000_000),
            ("Setup.log", 52_000_000),
            ("BootTrace.etl", 30_000_000),
        ],
    )
}

/// A simulated drive map never opens a path on the computer.
pub fn map_for(path: &Path) -> Option<SpaceMap> {
    match path
        .to_str()?
        .trim_end_matches(['/', '\\'])
        .to_ascii_uppercase()
        .as_str()
    {
        "C:" => Some(map()),
        "D:" => Some(example_map(
            r"D:\",
            &[
                ("", 790_000_000_000, 30140),
                ("SteamLibrary", 487_000_000_000, 25130),
                (r"SteamLibrary\steamapps", 487_000_000_000, 25130),
                ("Footage", 231_000_000_000, 1035),
                ("Backups", 72_000_000_000, 3975),
            ],
            &[
                (r"Footage\Riverside master.mov", 46_200_000_000),
                (r"Backups\Archive-03.zip", 25_600_000_000),
                (r"SteamLibrary\steamapps\Worlds.pak", 13_000_000_000),
            ],
        )),
        _ => None,
    }
}

/// A folder of an example drive: its path, its size and number of files, and
/// the names and extensions that its own files take in turn.
type Example<'a> = (&'a str, u64, u64, &'a [(&'a str, &'a str)]);

const DRIVE_C: [Example; 25] = [
    ("", 0, 0, &[("Install", "log"), ("Boot", "etl")]),
    (
        r"Users\Demo\Videos",
        0,
        0,
        &[("Clip", "mp4"), ("Clip", "mkv"), ("Cover", "jpg")],
    ),
    (
        r"Users\Demo\Videos\Lake house",
        18_000_000_000,
        140,
        &[
            ("Lake house", "mov"),
            ("Lake house", "mp4"),
            ("Sound", "wav"),
        ],
    ),
    (
        r"Users\Demo\Videos\Screen recordings",
        9_000_000_000,
        260,
        &[("Recording", "mp4"), ("Recording", "mkv")],
    ),
    (
        r"Users\Demo\Downloads",
        0,
        0,
        &[
            ("Setup", "exe"),
            ("Archive", "zip"),
            ("Manual", "pdf"),
            ("Package", "msi"),
            ("Backup", "7z"),
            ("Table", "xlsx"),
            ("Poster", "png"),
        ],
    ),
    (
        r"Users\Demo\Downloads\Photos",
        8_000_000_000,
        2900,
        &[("IMG", "dng"), ("IMG", "jpg"), ("IMG", "heic")],
    ),
    (
        r"Users\Demo\Downloads\Music",
        3_100_000_000,
        420,
        &[("Track", "flac"), ("Track", "mp3")],
    ),
    (
        r"Users\Demo\AppData\Local",
        9_000_000_000,
        4600,
        &[
            ("index", "db"),
            ("cache", "bin"),
            ("update", "tmp"),
            ("module", "dll"),
            ("session", "log"),
        ],
    ),
    (
        r"Users\Demo\AppData\Roaming",
        4_000_000_000,
        1900,
        &[
            ("history", "sqlite"),
            ("plugin", "dll"),
            ("settings", "json"),
        ],
    ),
    (
        "Program Files",
        0,
        0,
        &[("library", "dll"), ("program", "exe"), ("resource", "dat")],
    ),
    (
        r"Program Files\Studio",
        21_000_000_000,
        2600,
        &[
            ("library", "dll"),
            ("scene", "blend"),
            ("texture", "png"),
            ("studio", "exe"),
            ("sample", "wav"),
        ],
    ),
    (
        r"Program Files\Model viewer",
        12_000_000_000,
        1200,
        &[("model", "onnx"), ("library", "dll"), ("mesh", "glb")],
    ),
    (
        r"Program Files\Photo editor",
        9_500_000_000,
        1900,
        &[("library", "dll"), ("sample", "tif"), ("editor", "exe")],
    ),
    (
        r"Program Files\Office suite",
        5_500_000_000,
        1700,
        &[("library", "dll"), ("suite", "exe"), ("template", "docx")],
    ),
    (
        "Windows",
        0,
        0,
        &[("system", "exe"), ("setup", "log"), ("letters", "ttf")],
    ),
    (
        r"Windows\System32",
        14_000_000_000,
        4800,
        &[
            ("system", "dll"),
            ("system", "exe"),
            ("driver", "sys"),
            ("language", "mui"),
            ("events", "evtx"),
        ],
    ),
    (
        r"Windows\WinSxS",
        17_000_000_000,
        4300,
        &[
            ("component", "dll"),
            ("component", "exe"),
            ("component", "cat"),
        ],
    ),
    (
        r"Windows\Installer",
        4_000_000_000,
        300,
        &[("package", "msi"), ("patch", "msp"), ("package", "cab")],
    ),
    ("Games", 0, 0, &[("level", "pak"), ("voice", "bank")]),
    (
        r"Games\Example",
        13_000_000_000,
        700,
        &[
            ("level", "pak"),
            ("texture", "ucas"),
            ("voice", "bank"),
            ("game", "dll"),
        ],
    ),
    (
        r"Games\Racing",
        5_500_000_000,
        400,
        &[("track", "pak"), ("engine", "bank"), ("race", "exe")],
    ),
    (
        "ProgramData",
        0,
        0,
        &[("state", "dat"), ("service", "log"), ("package", "msi")],
    ),
    (
        r"ProgramData\Simulator",
        5_000_000_000,
        900,
        &[("region", "dat"), ("terrain", "bin"), ("flight", "log")],
    ),
    (
        r"ProgramData\Package Cache",
        4_000_000_000,
        1400,
        &[("package", "msi"), ("package", "cab"), ("setup", "exe")],
    ),
    (
        "$Recycle.Bin",
        0,
        0,
        &[("$R", "mp4"), ("$R", "zip"), ("$R", "exe"), ("$R", "jpg")],
    ),
];

const DRIVE_D: [Example; 12] = [
    (
        r"SteamLibrary\steamapps",
        0,
        0,
        &[("depot", "bin"), ("manifest", "acf")],
    ),
    (
        r"SteamLibrary\steamapps\common",
        455_000_000_000,
        24000,
        &[
            ("level", "vpk"),
            ("sound", "wem"),
            ("engine", "dll"),
            ("save", "dat"),
        ],
    ),
    (
        r"SteamLibrary\steamapps\common\Worlds",
        152_000_000_000,
        6100,
        &[
            ("world", "ucas"),
            ("world", "pak"),
            ("voice", "bank"),
            ("story", "bk2"),
        ],
    ),
    (
        r"SteamLibrary\steamapps\common\Harbour City",
        118_000_000_000,
        4200,
        &[("city", "rpf"), ("radio", "bank"), ("script", "dll")],
    ),
    (
        r"SteamLibrary\steamapps\common\Deep Field",
        96_000_000_000,
        2700,
        &[("sector", "ba2"), ("voice", "fsb"), ("scene", "bik")],
    ),
    (
        r"SteamLibrary\steamapps\common\Northwind Valley",
        47_000_000_000,
        9421,
        &[("valley", "bundle"), ("music", "ogg"), ("texture", "dds")],
    ),
    (
        r"SteamLibrary\steamapps\workshop",
        14_000_000_000,
        1100,
        &[("mod", "vpk"), ("mod", "zip"), ("preview", "jpg")],
    ),
    (
        "Footage",
        0,
        0,
        &[
            ("Clip", "mov"),
            ("Clip", "mp4"),
            ("Sound", "wav"),
            ("Still", "jpg"),
        ],
    ),
    (
        r"Footage\Raw",
        120_000_000_000,
        610,
        &[("Take", "braw"), ("Take", "mov"), ("Sound", "wav")],
    ),
    (
        r"Footage\Exports",
        38_000_000_000,
        90,
        &[("Export", "mp4"), ("Export", "mov")],
    ),
    (
        "Backups",
        0,
        0,
        &[
            ("Backup", "vhdx"),
            ("Archive", "zip"),
            ("Backup", "tibx"),
            ("Archive", "7z"),
        ],
    ),
    (
        r"Backups\Photo disc",
        9_000_000_000,
        3600,
        &[("IMG", "dng"), ("IMG", "jpg"), ("IMG", "tif")],
    ),
];

/// An example drive with all of its folders.
fn with_folders(path: &Path) -> Option<(SpaceMap, &'static [Example<'static>])> {
    let mut map = map_for(path)?;
    let examples: &[Example] = if map.root == r"C:\" {
        &DRIVE_C
    } else {
        &DRIVE_D
    };
    let place = |folder: &str| format!("{}{folder}", map.root);
    let added: Vec<_> = examples
        .iter()
        .filter(|(_, bytes, ..)| *bytes > 0)
        .map(|&(folder, bytes, files, _)| Folder {
            path: place(folder),
            bytes,
            files,
            ..Default::default()
        })
        .collect();
    map.folders.extend(added);
    Some((map, examples))
}

/// What a folder got since an earlier scan, in MiB. Without a number, the
/// whole folder is new. One that the example doesn't have was deleted.
type Since = (&'static str, Option<i64>);

/// Earlier scans of the example drives: how many minutes ago they were, and
/// what changed since. The last two weeks and the last 30 days add up to what
/// Space Rewind says about them.
const EARLIER: [(&str, i64, &[Since]); 5] = [
    (r"C:\", 26, &[]),
    (r"D:\", 41, &[]),
    (
        r"C:\",
        20_150,
        &[
            (r"Games\Example", Some(8_192)),
            (r"Games\Puzzle box", Some(-3_072)),
            (r"Users\Demo\Downloads\Photos", None),
            (r"Users\Demo\Downloads", Some(-679)),
            (r"Users\Demo\Videos\Lake house", Some(2_048)),
            (r"Users\Demo\AppData\Local", Some(-2_660)),
            (r"Windows\WinSxS", Some(420)),
        ],
    ),
    (
        r"C:\",
        43_190,
        &[
            (r"Games\Example", Some(8_192)),
            (r"Games\Puzzle box", Some(-3_072)),
            (r"Users\Demo\Downloads\Photos", None),
            (r"Users\Demo\Downloads", Some(3_377)),
            (r"Users\Demo\Videos\Lake house", Some(4_352)),
            (r"Users\Demo\AppData\Local", Some(-2_660)),
            (r"Windows\WinSxS", Some(920)),
            (r"Program Files\Studio", Some(6_350)),
        ],
    ),
    (
        r"D:\",
        43_205,
        &[
            (r"SteamLibrary\steamapps\common\Worlds", Some(12_600)),
            (r"Footage\Raw", Some(6_800)),
            (r"Footage\Exports", Some(-2_504)),
        ],
    ),
];

/// Saved scans of the example drives with their names, the newest one first.
pub(crate) fn scans() -> Vec<(String, Report)> {
    let now = chrono::Local::now().fixed_offset();
    let scan = |&(root, minutes, since): &(&str, i64, &[Since])| {
        let (mut map, _) = with_folders(Path::new(root))?;
        map.largest.clear();
        for &(folder, grew) in since {
            let path = format!("{root}{folder}");
            let place = map.folders.iter().position(|row| row.path == path);
            let all = place.map_or(0, |place| map.folders[place].bytes as i64);
            let bytes = grew.map_or(all, |grew| grew << 20);
            if place.is_none() {
                map.folders.push(Folder {
                    path: path.clone(),
                    ..Default::default()
                });
            }
            let before = |now: u64| now.checked_add_signed(-bytes).unwrap_or(0);
            for row in &mut map.folders {
                let above = row.path.trim_end_matches('\\');
                if path
                    .strip_prefix(above)
                    .is_some_and(|rest| matches!(rest.chars().next(), None | Some('\\')))
                {
                    row.bytes = before(row.bytes);
                }
            }
            map.bytes = before(map.bytes);
            map.used_bytes = map.used_bytes.map(before);
            if grew.is_none() {
                map.folders.retain(|row| row.path != path);
            }
        }
        let mut report = Report::new(&[], Some(map));
        report.created = now - chrono::TimeDelta::minutes(minutes);
        Some((format!("{root}{minutes}"), report))
    };
    EARLIER.iter().filter_map(scan).collect()
}

/// An example drive with every file named, like the map after a scan. Files
/// that the short lists leave out get numbered names and made-up sizes, which
/// add up to what is left of their folder.
pub fn atlas(path: &Path) -> Option<SpaceMap> {
    let (mut map, examples) = with_folders(path)?;
    let mut named = Vec::new();
    for &(folder, _, _, names) in examples {
        let folder = format!("{}{folder}", map.root);
        let inside = |path: &str| {
            path.rsplit_once('\\').is_some_and(|(above, name)| {
                !name.is_empty() && above == folder.trim_end_matches('\\')
            })
        };
        let row = map.folders.iter().find(|row| row.path == folder)?;
        let (mut bytes, mut files) = (row.bytes, row.files);
        for child in map.folders.iter().filter(|row| inside(&row.path)) {
            bytes -= child.bytes;
            files -= child.files;
        }
        for file in map.largest.iter().filter(|file| inside(&file.path)) {
            bytes -= file.bytes;
            files -= 1;
        }
        // A few large files and many small ones, as in most folders.
        let share = |file: u64| (file as f64 + 8.0).powf(-1.1);
        let all: f64 = (0..files).map(share).sum();
        let mut left = bytes;
        for file in (0..files).rev() {
            let size = match file {
                0 => left,
                _ => ((bytes as f64 * share(file) / all) as u64).min(left),
            };
            left -= size;
            let (name, extension) = names[file as usize % names.len()];
            let folder = folder.trim_end_matches('\\');
            named.push(BigFile {
                path: format!(r"{folder}\{name} {:04}.{extension}", file + 1),
                bytes: size,
                ..Default::default()
            });
        }
    }
    map.largest.extend(named);
    map.largest
        .sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    let today = crate::Core::spacemap::today();
    for file in &mut map.largest {
        file.changed = today - age(&file.path);
    }
    Some(map)
}

/// How many days ago an example file last changed. Most of a folder is about
/// as old as the rest of it.
fn age(path: &str) -> u32 {
    let usual = [
        ("Footage", 620),
        ("Backups", 560),
        ("Videos", 540),
        ("Pictures", 800),
        ("Downloads", 420),
        ("Documents", 300),
        ("Program Files", 260),
        ("steamapps", 210),
        ("Games", 160),
    ];
    let (_, days) = usual
        .into_iter()
        .find(|(folder, _)| path.contains(folder))
        .unwrap_or(("", 20));
    let spread = path.bytes().fold(7u32, |sum, byte| {
        sum.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    days * (40 + spread % 120) / 100
}

fn example_map(root: &str, entries: &[(&str, u64, u64)], files: &[(&str, u64)]) -> SpaceMap {
    let folders = entries
        .iter()
        .map(|(p, bytes, files)| Folder {
            path: format!("{root}{p}"),
            bytes: *bytes,
            files: *files,
            ..Default::default()
        })
        .collect();
    let largest: Vec<_> = files
        .iter()
        .map(|(p, bytes)| BigFile {
            path: format!("{root}{p}"),
            bytes: *bytes,
            ..Default::default()
        })
        .collect();
    SpaceMap {
        truncated: false,
        root: root.into(),
        bytes: entries[0].1,
        files: entries[0].2,
        skipped: 0,
        coverage: Default::default(),
        unreadable: Vec::new(),
        folders,
        system_files: largest
            .iter()
            .filter(|f| crate::Core::spacemap::system_file(root, &f.path))
            .cloned()
            .collect(),
        used_bytes: Some(entries[0].1 + 1_590_000_000),
        largest,
    }
}

/// The account that owns a file of the example.
pub fn owner(path: &str) -> &'static str {
    let inside = |folder: &str| path.starts_with(folder);
    if inside(r"C:\Users\Demo") || inside(r"D:\") {
        r"DEMO-PC\Demo"
    } else if inside(r"C:\Windows") {
        r"NT SERVICE\TrustedInstaller"
    } else if path.ends_with(".sys") {
        r"NT AUTHORITY\SYSTEM"
    } else {
        r"BUILTIN\Administrators"
    }
}

/// The example account's own folders, which stay.
pub fn guarded() -> crate::Core::catalog::guarded::Guarded {
    let own = [
        "",
        r"\AppData\Local",
        r"\AppData\Roaming",
        r"\Desktop",
        r"\Documents",
        r"\Downloads",
        r"\Music",
        r"\Pictures",
        r"\Videos",
    ];
    let own = own.map(|folder| format!(r"C:\Users\Demo{folder}").into());
    crate::Core::catalog::guarded::Guarded::of(&[], &own)
}

/// Files with the same contents in one of the example's folders, as a search
/// there finds them.
pub fn duplicates(folders: &[&str], least: u64, samples: bool) -> Found {
    let groups: [(u64, u64, &[Copied]); 8] = [
        (
            412,
            8_900_000_000,
            &[
                (r"C:\Users\Demo\Pictures\Holiday 2024", 610, false),
                (r"D:\Backups\Holiday 2024", 604, false),
            ],
        ),
        (
            0,
            11_000_000_000,
            &[
                (r"C:\Users\Demo\Videos\Lake footage.mkv", 96, false),
                (r"D:\Footage\Lake footage.mkv", 94, false),
            ],
        ),
        (
            0,
            7_000_000_000,
            &[
                (r"C:\Users\Demo\Downloads\Archive.zip", 210, false),
                (
                    r"C:\Users\Demo\Documents\Old laptop\Archive.zip",
                    203,
                    false,
                ),
                (r"D:\Backups\Archive-01.zip", 188, false),
            ],
        ),
        (
            0,
            5_700_000_000,
            &[
                (r"C:\Users\Demo\Downloads\Windows-media.iso", 47, false),
                (r"C:\Users\Demo\Downloads\Windows-media (1).iso", 45, false),
            ],
        ),
        (
            0,
            76_000_000,
            &[
                (r"C:\Users\Demo\Music\Workshop recording.m4a", 320, false),
                (r"C:\Users\Demo\Desktop\Workshop recording.m4a", 311, false),
            ],
        ),
        (
            0,
            48_300_000,
            &[
                (
                    r"C:\Users\Demo\Pictures\Camera Roll\IMG_4127.dng",
                    402,
                    false,
                ),
                (
                    r"C:\Users\Demo\Documents\Cabin album\IMG_4127.dng",
                    390,
                    false,
                ),
                (r"D:\Backups\Photo disc\IMG_4127.dng", 377, true),
            ],
        ),
        (
            0,
            36_000_000,
            &[
                (r"C:\Users\Demo\Documents\Trail guide.pdf", 130, false),
                (r"C:\Users\Demo\Downloads\Trail guide.pdf", 129, false),
            ],
        ),
        (
            0,
            240_000,
            &[
                (r"C:\Users\Demo\Documents\Invoice template.docx", 501, false),
                (r"C:\Users\Demo\Desktop\Invoice template.docx", 88, false),
            ],
        ),
    ];
    let groups = groups
        .into_iter()
        .filter(|&(_, bytes, _)| bytes >= least)
        .map(|(files, bytes, twins)| {
            let inside = |path: &str| folders.iter().any(|folder| path.starts_with(folder));
            let twins = twins.iter().copied().filter(|&(path, ..)| inside(path));
            (files, bytes, twins.collect())
        })
        .collect();
    let files = folders
        .iter()
        .map(|folder| match *folder {
            r"C:\" => 96_210,
            r"D:\" => 41_873,
            r"C:\Users\Demo\" => 18_432,
            _ => 1_204,
        })
        .sum();
    Found::demo(groups, files, samples)
}

/// Folders on an example drive that Windows could store in less space.
pub fn compact(drive: char, added: &[PathBuf]) -> Vec<Place> {
    let row = |name: &str, path: &str, [bytes, gain, saved]: [u64; 3], locked| {
        // The amounts are for XPRESS16K. This is what the others usually save.
        let amounts = |usual: u64| [54, 81, 93, 100, 128].map(|part| usual * 10_000 * part);
        Place {
            name: name.into(),
            path: path.into(),
            bytes: bytes * 1_000_000,
            gains: amounts(gain),
            saved: saved * 1_000_000,
            again: amounts(saved),
            locked,
        }
    };
    let mut places = if drive == 'C' {
        vec![
            row("Example", r"C:\Games\Example", [13_000, 4_650, 0], false),
            row("Racing", r"C:\Games\Racing", [5_500, 40, 1_720], false),
            row(
                "Studio",
                r"C:\Program Files\Studio",
                [21_000, 7_900, 0],
                true,
            ),
            row(
                "Model viewer",
                r"C:\Program Files\Model viewer",
                [12_000, 4_120, 0],
                true,
            ),
            row(
                "Photo editor",
                r"C:\Program Files\Photo editor",
                [9_500, 3_380, 0],
                true,
            ),
        ]
    } else {
        let game = |name: &str, sizes| {
            let path = format!(r"D:\SteamLibrary\steamapps\common\{name}");
            row(name, &path, sizes, false)
        };
        vec![
            game("Harbour City", [118_000, 33_040, 0]),
            game("Deep Field", [96_000, 28_700, 0]),
            game("Worlds", [152_000, 21_400, 0]),
            game("Northwind Valley", [47_000, 0, 12_600]),
        ]
    };
    for path in added {
        let text = path.to_string_lossy();
        let name = text.rsplit('\\').next().unwrap_or(&text);
        // Footage is compressed by the camera already.
        let sizes = if drive == 'C' {
            [3_200, 1_900, 0]
        } else {
            [120_000, 0, 0]
        };
        places.push(row(name, &text, sizes, false));
    }
    places
}

/// Synthetic identities only. Demo jobs never call the Windows Shell.
pub fn bin_items() -> Vec<crate::Core::platform::BinItem> {
    let root = r"C:\Users\Demo";
    let mut rows = Vec::new();
    for (name, folder, bytes, is_dir) in [
        (
            "Lake footage - rough cut.mp4",
            "Videos",
            1_430_000_000,
            false,
        ),
        ("Project archives", "Documents", 863_000_000, true),
        (
            "Flight simulator setup.exe",
            "Downloads",
            504_000_000,
            false,
        ),
        ("Winter photos.zip", "Downloads", 252_000_000, false),
        ("Draft exports", "Pictures", 119_000_000, true),
        ("Workshop recording.m4a", "Music", 76_000_000, false),
        ("Trail guide.pdf", "Documents", 36_000_000, false),
    ] {
        rows.push(crate::Core::platform::BinItem {
            identity: vec![1, rows.len() as u8],
            name: name.into(),
            original_folder: format!(r"{root}\{folder}"),
            bytes: Some(bytes),
            folder: Some(is_dir),
        });
    }
    for n in 0..110 {
        rows.push(crate::Core::platform::BinItem {
            identity: vec![2, n],
            name: format!("IMG_{}.jpg", 4020 + u32::from(n)),
            original_folder: format!(r"{root}\Pictures\Camera Roll"),
            bytes: Some(4_000_000),
            folder: Some(false),
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_drives_name_every_file_and_add_up() {
        for drive in ["C:", "D:"] {
            let map = atlas(Path::new(drive)).unwrap();
            assert_eq!(map.largest.len() as u64, map.files);
            assert_eq!(map.largest.iter().map(|f| f.bytes).sum::<u64>(), map.bytes);
            assert!(map.largest.is_sorted_by(|a, b| a.bytes >= b.bytes));
            let names: std::collections::HashSet<_> = map.largest.iter().map(|f| &f.path).collect();
            assert_eq!(names.len(), map.largest.len());
            // Every folder holds what its files take up.
            for folder in &map.folders {
                let start = format!(r"{}\", folder.path.trim_end_matches('\\'));
                let inside = map.largest.iter().filter(|f| f.path.starts_with(&start));
                let (bytes, files) = inside.fold((0, 0), |(b, n), f| (b + f.bytes, n + 1));
                assert_eq!((bytes, files), (folder.bytes, folder.files), "{start}");
            }
            // The short lists still come first.
            let short = map_for(Path::new(drive)).unwrap();
            assert_eq!(map.largest[..3], short.largest[..3]);
            assert_eq!(map.system_files, short.system_files);
        }
        assert!(atlas(Path::new("E:")).is_none());
    }
}
