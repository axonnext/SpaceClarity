use crate::Core::{
    catalog::{Action, Rule},
    engine::Finding,
    spacemap::{BigFile, Folder, SpaceMap},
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
                    min_age_days: u64::from(id == "temp"),
                    min_bytes: 0,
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
            },
            bytes,
            files,
        )
    })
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
