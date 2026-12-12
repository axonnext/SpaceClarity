// SPDX-License-Identifier: GPL-3.0-only
//! Stand-alone x64 guard embedded in Setup and the uninstaller.
//! NSIS passes a fixed operation and the selected path in the environment.
//! Return a stable status and only a path or session number for localisation.

mod guard_policy;
mod guard_win;

use guard_policy::Role;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

type Check<T = ()> = Result<T, (Reason, String)>;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
#[repr(i32)]
enum Reason {
    FixedDrive = 10,
    FileSystem = 11,
    Desktop = 12,
    PlainPath = 13,
    Access = 14,
    Owner = 15,
    Rights = 16,
    Occupied = 17,
    Running = 18,
    Process = 19,
    Unexpected = 20,
    DataAcl = 22,
    Marker = 23,
    Dictionary = 24,
    Conflict = 25,
    Create = 26,
}

impl Reason {
    fn at(self, path: &Path) -> (Self, String) {
        let detail = path.to_string_lossy().chars().filter(|c| {
            !c.is_control() && !matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }).collect();
        (self, detail)
    }
}

impl From<Reason> for (Reason, String) {
    fn from(value: Reason) -> Self {
        (value, String::new())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Verify,
    Install,
    Repair,
    Remove,
}

const PROGRAM_ACL: &str =
    "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;RC;;;OW)";
// Signed-in accounts may still list a Data folder kept from an earlier
// version and open their own old folder in it, but never add a folder.
const DATA_ACL: &str = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;;0x1200a9;;;AU)";
const BUILT_IN: [&str; 6] = [
    "en.axn2",
    "fr-CA.axn2",
    "pt-BR.axn2",
    "ru.axn2",
    "vi.axn2",
    "zh-CN.axn2",
];

fn exists(path: &Path) -> Check<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Reason::Access.at(path)),
    }
}

fn checked_handle(path: &Path, directory: bool) -> Check<File> {
    checked_handle_with(path, directory, 0)
}

fn checked_handle_with(path: &Path, directory: bool, extra: u32) -> Check<File> {
    // Inspect the entry itself and keep it pinned against renames. File
    // checks also require a single hard link and no concurrent writers.
    let file = OpenOptions::new()
        .access_mode((if directory { 0x20080 } else { 0x80 }) | extra) // READ_CONTROL, FILE_READ_ATTRIBUTES
        .custom_flags(0x02200000) // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT
        .share_mode(if directory { 3 } else { 1 })
        .open(path)
        .map_err(|_| Reason::Access.at(path))?;
    let meta = file.metadata().map_err(|_| Reason::Access.at(path))?;
    if meta.file_attributes() & 0x400 != 0
        || meta.is_dir() != directory
        || (!directory && (!meta.is_file() || !guard_win::single_link(&file)))
    {
        return Err(Reason::PlainPath.at(path));
    }
    guard_win::check_path(&file, path)?;
    Ok(file)
}

fn directory(path: &Path, role: Role) -> Check<File> {
    let file = checked_handle(path, true)?;
    guard_win::permissions(&file, path, role)?;
    Ok(file)
}

fn retained_layout(path: &Path) -> Check {
    for entry in fs::read_dir(path).map_err(|_| Reason::Access.at(path))? {
        let entry = entry.map_err(|_| Reason::Access.at(path))?;
        match entry.file_name().to_str() {
            Some("Data" | "Languages") => (),
            _ => return Err(Reason::Unexpected.at(&entry.path())),
        }
        // A file, link or junction cannot stand in for a retained directory.
        checked_handle(&entry.path(), true)?;
    }
    Ok(())
}

fn retained_languages(path: &Path) -> Check {
    for entry in fs::read_dir(path).map_err(|_| Reason::Access.at(path))? {
        let item = entry.map_err(|_| Reason::Access.at(path))?.path();
        let Some(name) = item.file_name() else {
            return Err(Reason::Dictionary.at(&item));
        };
        if !item
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("axn2"))
            || checked_handle(&item, false).is_err()
        {
            return Err(Reason::Dictionary.at(&item));
        }
        if BUILT_IN.iter().any(|b| name.eq_ignore_ascii_case(b)) {
            return Err(Reason::Conflict.at(&item));
        }
    }
    Ok(())
}

// Each account keeps its data in its own profile, so Setup never creates
// Data. A Data folder kept from 0.14.6 to 0.14.8 holds old account folders
// until each account moves its files. Check it, then stop every account
// adding a folder there.
fn check_data(path: &Path, lock: bool) -> Check {
    if !exists(path)? {
        return Ok(());
    }
    let data = checked_handle_with(path, true, if lock { 0x40000 } else { 0 })?; // WRITE_DAC
    guard_win::permissions(&data, path, Role::Data)?;
    let marker = path.join(".spaceclarity-data-v1");
    let file = checked_handle(&marker, false).map_err(|_| Reason::Marker.at(&marker))?;
    if file
        .metadata()
        .map_err(|_| Reason::Marker.at(&marker))?
        .len()
        != 0
    {
        return Err(Reason::Marker.at(&marker));
    }
    if lock {
        guard_win::lock(&data, path, DATA_ACL)?;
    }
    Ok(())
}

fn check(mode: Mode, raw: &str) -> Check {
    let raw = raw.trim_end_matches('\\');
    if !guard_policy::fixed_path(raw) {
        return Err(Reason::FixedDrive.into());
    }
    let path = Path::new(raw);
    let root = Path::new(&raw[..3]);
    let system_drive = guard_win::check_drive(path, root)?;
    let mut parents = path.ancestors().skip(1).collect::<Vec<_>>();
    parents.reverse();
    let mut pins = Vec::new();
    for parent in parents {
        let role = if parent == root && system_drive {
            Role::WindowsRoot
        } else {
            Role::Ancestor
        };
        pins.push(directory(parent, role)?);
    }
    let existing = exists(path)?;
    if existing
        && !fs::symlink_metadata(path)
            .map_err(|_| Reason::Access.at(path))?
            .is_dir()
    {
        return Err(Reason::Occupied.at(path));
    }
    if matches!(mode, Mode::Repair | Mode::Remove) {
        guard_win::check_running(&path.join("spaceclarity.exe"))?;
    }
    if !existing {
        if matches!(mode, Mode::Remove | Mode::Verify) {
            return Ok(());
        }
        guard_win::create(path, PROGRAM_ACL)?;
    }
    let _program = directory(path, Role::Program)?;
    let reuse = existing && matches!(mode, Mode::Install | Mode::Verify);
    if reuse {
        retained_layout(path)?;
    }
    if mode != Mode::Remove {
        // Never let a directory-page check change a folder.
        check_data(&path.join("Data"), mode != Mode::Verify)?;
    }
    let languages = path.join("Languages");
    if !exists(&languages)? {
        if matches!(mode, Mode::Remove | Mode::Verify) {
            return Ok(());
        }
        guard_win::create(&languages, PROGRAM_ACL)?;
    }
    let _languages = directory(&languages, Role::Program)?;
    if reuse {
        retained_languages(&languages)?;
    }
    Ok(())
}

fn main() {
    let mode = match std::env::args().nth(1).as_deref() {
        Some("Verify") => Mode::Verify,
        Some("Install") => Mode::Install,
        Some("Repair") => Mode::Repair,
        Some("Remove") => Mode::Remove,
        _ => std::process::exit(1),
    };
    let path = std::env::var("SPACECLARITY_SETUP_DEST").unwrap_or_default();
    if let Err((reason, detail)) = check(mode, &path) {
        if !detail.is_empty() {
            // nsExec recognises UTF-16 output. Session identifiers contain
            // only ASCII digits, even when a single digit long.
            let bytes = if reason == Reason::Running {
                detail.into_bytes()
            } else {
                detail.encode_utf16().flat_map(u16::to_le_bytes).collect()
            };
            let mut out = io::stdout().lock();
            let _ = out.write_all(&bytes).and_then(|()| out.flush());
        }
        std::process::exit(reason as i32);
    }
}
