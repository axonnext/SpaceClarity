// SPDX-License-Identifier: GPL-3.0-only
//! Stand-alone x64 guard embedded in Setup and the uninstaller.
//! NSIS passes a fixed operation and the selected path in the environment.
//! Return a stable status and only a path or session number for localisation.

mod desktop;
mod guard_policy;
mod guard_win;
mod maintenance;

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
    Unusable = 27,
    Item = 28,
    Protect = 29,
    Interrupted = 30,
    Audit = 31,
    Deployment = 32,
    Launch = 33,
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
    // The previews and file check never create or change a directory.
    Preview,
    Inspect,
    Verify,
    Install,
    Repair,
    Remove,
    // After Setup has written its files: protect each one and check it.
    Confirm,
}

const PROGRAM_ACL: &str =
    "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;RC;;;OW)";
// Signed-in accounts may still list a Data folder kept from an earlier
// version and open their own old folder in it, but never add a folder.
const DATA_ACL: &str = "O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;;0x1200a9;;;AU)";
// Each installed file gets the rights its folder gives new files, explicitly:
// only administrators and Windows may change it, and every user may read
// and run it.
const INSTALLED_ACL: &str = "O:BAG:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;RC;;;OW)";
const BUILT_IN: [&str; 11] = [
    "de.axn2",
    "en.axn2",
    "es.axn2",
    "fr-CA.axn2",
    "ja.axn2",
    "ko.axn2",
    "pt-BR.axn2",
    "ru.axn2",
    "tr.axn2",
    "vi.axn2",
    "zh-CN.axn2",
];
// Every file Setup writes. Match ResourceFiles, EXE_NAME and the
// uninstaller in SpaceClarity.nsi.
const PROGRAM_FILES: [&str; 7] = [
    "spaceclarity.exe",
    "uninstall.exe",
    "demo-sample_report.axn2",
    "ThirdParty.txt",
    "SpaceClarity-Help.html",
    "LICENSE",
    "GPLv3.html",
];
const GUIDE: &str = "SpaceClarity-Translation-Guide.html";

// The build this helper belongs to. installer/build.ps1 finds it in the file
// without running the helper and requires the same build as the application.
const BUILD_ID: &str = match option_env!("SPACECLARITY_BUILD_ID") {
    Some(id) => id,
    None => "",
};
static BUILD_MARK: [u8; 128] = build_mark(BUILD_ID.as_bytes());

const fn build_mark(id: &[u8]) -> [u8; 128] {
    const PREFIX: &[u8] = b"SPACECLARITY-BUILD:";
    let mut mark = [0; 128];
    let mut i = 0;
    while i < PREFIX.len() {
        mark[i] = PREFIX[i];
        i += 1;
    }
    let mut j = 0;
    // Keep a terminating zero. installer/build.ps1 rejects a longer value.
    while j < id.len() && i + j < mark.len() - 1 {
        mark[i + j] = id[j];
        j += 1;
    }
    mark
}

fn named(list: &[&str], name: &std::ffi::OsStr) -> bool {
    list.iter().any(|item| name.eq_ignore_ascii_case(item))
}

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

// Returns whether the folder still holds an earlier copy's program files.
fn retained_layout(path: &Path) -> Check<bool> {
    let mut earlier = false;
    for entry in fs::read_dir(path).map_err(|_| Reason::Access.at(path))? {
        let entry = entry.map_err(|_| Reason::Access.at(path))?;
        let (item, name) = (entry.path(), entry.file_name());
        match name.to_str() {
            // A file, link or junction cannot stand in for a retained directory.
            Some("Data" | "Languages") => drop(checked_handle(&item, true)?),
            // Checked already. Setup clears it before it writes any file.
            Some(maintenance::TRANSACTION) => {}
            // An uninstaller run in place can't remove itself. Setup replaces
            // it and protects it like every file it installs.
            _ if name.eq_ignore_ascii_case(PROGRAM_FILES[1]) => replaced(&item)?,
            // A copy that Windows no longer lists, for example because its
            // registration was deleted. Setup replaces its files as an update
            // would, then protects them and registers the copy again.
            _ if named(&PROGRAM_FILES, &name) => {
                replaced(&item)?;
                earlier = true;
            }
            _ => return Err(Reason::Unexpected.at(&item)),
        }
    }
    Ok(earlier)
}

// An extra dictionary must be an ordinary file that only trusted accounts
// can change, because SpaceClarity shows its text to every account.
fn dictionary(item: &Path) -> Check {
    if !item
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("axn2"))
    {
        return Err(Reason::Dictionary.at(item));
    }
    let file =
        checked_handle_with(item, false, 0x20000).map_err(|_| Reason::Dictionary.at(item))?; // READ_CONTROL
    guard_win::permissions(&file, item, Role::Kept)
}

// In an earlier copy, the bundled dictionaries and the guide are its own and
// are replaced. After a removal, a file with a bundled name is someone's own.
fn retained_languages(path: &Path, earlier: bool) -> Check {
    for entry in fs::read_dir(path).map_err(|_| Reason::Access.at(path))? {
        let item = entry.map_err(|_| Reason::Access.at(path))?.path();
        let Some(name) = item.file_name() else {
            return Err(Reason::Dictionary.at(&item));
        };
        if earlier && (named(&BUILT_IN, name) || name.eq_ignore_ascii_case(GUIDE)) {
            replaced(&item)?;
            continue;
        }
        if named(&BUILT_IN, name) && checked_handle(&item, false).is_ok() {
            return Err(Reason::Conflict.at(&item));
        }
        dictionary(&item)?;
    }
    Ok(())
}

// A file Setup is about to replace must be an ordinary file with a single
// name. Replacing it keeps its permissions, so Confirm then protects it.
fn replaced(item: &Path) -> Check {
    checked_handle(item, false)
        .map(drop)
        .map_err(|_| Reason::Item.at(item))
}

// Anything else in the folder stays as it is, so check it now. A link or
// junction can't stand in for a file or folder.
fn kept(item: &Path) -> Check {
    let meta = fs::symlink_metadata(item).map_err(|_| Reason::Access.at(item))?;
    if meta.file_attributes() & 0x400 != 0 {
        return Err(Reason::Item.at(item));
    }
    let directory = meta.is_dir();
    let handle = checked_handle_with(item, directory, if directory { 0 } else { 0x20000 })
        .map_err(|_| Reason::Item.at(item))?;
    guard_win::permissions(&handle, item, Role::Kept)
}

// An update replaces the installed files in place. Check everything else
// it leaves in the folder first.
fn repair_layout(path: &Path) -> Check {
    for entry in fs::read_dir(path).map_err(|_| Reason::Access.at(path))? {
        let entry = entry.map_err(|_| Reason::Access.at(path))?;
        let (item, name) = (entry.path(), entry.file_name());
        match name.to_str() {
            // Each is checked in full below.
            Some("Data" | "Languages") => drop(checked_handle(&item, true)?),
            Some(maintenance::TRANSACTION) => {}
            _ if named(&PROGRAM_FILES, &name) => replaced(&item)?,
            _ => kept(&item)?,
        }
    }
    Ok(())
}

fn repair_languages(path: &Path) -> Check {
    for entry in fs::read_dir(path).map_err(|_| Reason::Access.at(path))? {
        let entry = entry.map_err(|_| Reason::Access.at(path))?;
        let (item, name) = (entry.path(), entry.file_name());
        if named(&BUILT_IN, &name) || name.eq_ignore_ascii_case(GUIDE) {
            replaced(&item)?;
        } else {
            dictionary(&item)?;
        }
    }
    Ok(())
}

fn interrupted(path: &Path) -> (Reason, String) {
    Reason::Interrupted.at(&path.join(maintenance::TRANSACTION))
}

// Every file Setup wrote gets its protected permissions, which are then
// checked. The folders themselves were checked before anything was written.
fn protect_installed(path: &Path) -> Check {
    let languages = path.join("Languages");
    let files = PROGRAM_FILES.iter().map(|name| path.join(name)).chain(
        BUILT_IN
            .iter()
            .chain([&GUIDE])
            .map(|name| languages.join(name)),
    );
    for file in files {
        // READ_CONTROL, WRITE_DAC and WRITE_OWNER
        let handle =
            checked_handle_with(&file, false, 0xe0000).map_err(|_| Reason::Protect.at(&file))?;
        guard_win::protect(&handle, &file, INSTALLED_ACL)?;
    }
    Ok(())
}

// Each account keeps its data in its own profile, so Setup never creates
// Data. A Data folder kept from 0.14.6 to 0.14.8 holds old account folders
// until each account moves its files. Every check before writing files
// only reads it: the earlier version still needs accounts to add folders.
// Once the new files are written and protected, stop every account adding
// a folder there.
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
    if matches!(mode, Mode::Preview | Mode::Repair | Mode::Remove) {
        guard_win::check_running(&path.join("spaceclarity.exe"))?;
    }
    if !existing {
        match mode {
            Mode::Inspect | Mode::Preview | Mode::Remove | Mode::Verify => return Ok(()),
            Mode::Confirm => return Err(Reason::Protect.at(path)),
            Mode::Install | Mode::Repair => guard_win::create(path, PROGRAM_ACL)?,
        }
    }
    // Removal only needs the folder itself to stay protected. Everything
    // else needs a folder whose new files are protected and usable.
    let role = if mode == Mode::Remove {
        Role::Removal
    } else {
        Role::Program
    };
    let _program = directory(path, role)?;
    // Setup can finish or undo an earlier run that stopped part way. Only a
    // folder with something else in it stops this one.
    if mode != Mode::Confirm && maintenance::leftover(path).is_err() {
        return Err(interrupted(path));
    }
    let reuse = existing && matches!(mode, Mode::Install | Mode::Verify);
    let earlier = if reuse { retained_layout(path)? } else { false };
    if earlier {
        // Setup is about to replace the earlier copy's program.
        guard_win::check_running(&path.join("spaceclarity.exe"))?;
    }
    if matches!(mode, Mode::Preview | Mode::Repair) {
        repair_layout(path)?;
    }
    if matches!(
        mode,
        Mode::Verify | Mode::Preview | Mode::Install | Mode::Repair
    ) {
        // Read only. A later check or a failed copy can still leave the
        // earlier version installed.
        check_data(&path.join("Data"), false)?;
    }
    let languages = path.join("Languages");
    if !exists(&languages)? {
        match mode {
            Mode::Inspect | Mode::Preview | Mode::Remove | Mode::Verify => return Ok(()),
            Mode::Confirm => return Err(Reason::Protect.at(&languages)),
            Mode::Install | Mode::Repair => guard_win::create(&languages, PROGRAM_ACL)?,
        }
    }
    let _languages = directory(&languages, role)?;
    if reuse {
        retained_languages(&languages, earlier)?;
    }
    if matches!(mode, Mode::Preview | Mode::Repair) {
        repair_languages(&languages)?;
    }
    if mode == Mode::Confirm {
        protect_installed(path)?;
        // The new version is in place, so the earlier one no longer needs
        // to add folders to Data.
        check_data(&path.join("Data"), true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_build_identity_is_recorded_with_a_terminating_zero() {
        let mark = build_mark(b"abc-1.2_3");
        assert!(mark.starts_with(b"SPACECLARITY-BUILD:abc-1.2_3\0"));
        let long = build_mark(&[b'x'; 200]);
        assert_eq!(long[127], 0);
        assert_eq!(build_mark(b"")[..20], *b"SPACECLARITY-BUILD:\0");
    }

    // Confirm protects exactly the files the installer writes.
    #[test]
    fn protected_files_match_the_installer_manifest() {
        let script = include_str!("SpaceClarity.nsi");
        let quoted = |line: &str| -> Vec<String> {
            line.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect()
        };
        let mut root = vec![];
        let mut languages = vec![];
        for line in script.lines().map(str::trim) {
            if line.starts_with("!insertmacro ${action} ") {
                match quoted(line).as_slice() {
                    [dir, file] if dir == "." => root.push(file.clone()),
                    [dir, file] if dir == "Languages" => languages.push(file.clone()),
                    other => panic!("unexpected resource line {other:?}"),
                }
            } else if line.starts_with("!define EXE_NAME ") {
                root.push(quoted(line)[0].clone());
            } else if line.starts_with("WriteUninstaller ") {
                let target = quoted(line)[0].clone();
                root.push(
                    target
                        .trim_start_matches("$PLUGINSDIR\\payload\\")
                        .to_string(),
                );
            }
        }
        let sorted = |mut list: Vec<String>| {
            list.sort_by_key(|n| n.to_ascii_lowercase());
            list
        };
        let expected_root = sorted(PROGRAM_FILES.iter().map(|n| n.to_string()).collect());
        let expected_languages = sorted(
            BUILT_IN
                .iter()
                .chain([&GUIDE])
                .map(|n| n.to_string())
                .collect(),
        );
        assert_eq!(sorted(root), expected_root);
        assert_eq!(sorted(languages), expected_languages);
    }

    // A copy that Windows no longer lists is replaced in place. Anything that
    // isn't SpaceClarity's still stops Setup, and after a removal a file with
    // a bundled dictionary's name is still someone's own.
    #[test]
    fn an_earlier_copy_is_replaced_and_anything_else_still_stops_setup() {
        let made = std::env::temp_dir().join(format!("spaceclarity-guard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&made);
        fs::create_dir(&made).unwrap();
        // The checks compare each path with the one Windows reports for it.
        let full = fs::canonicalize(&made).unwrap();
        let root = Path::new(full.to_str().unwrap().trim_start_matches(r"\\?\")).to_path_buf();
        let languages = root.join("Languages");
        fs::create_dir(&languages).unwrap();
        let write = |path: &Path| fs::write(path, b"x").unwrap();
        // A folder kept after a removal, with an uninstaller that ran in place.
        write(&root.join("uninstall.exe"));
        assert_eq!(retained_layout(&root), Ok(false));
        write(&languages.join("en.axn2"));
        assert_eq!(
            retained_languages(&languages, false).unwrap_err().0,
            Reason::Conflict
        );
        // The rest of an earlier copy.
        for name in PROGRAM_FILES {
            write(&root.join(name));
        }
        write(&languages.join(GUIDE));
        assert_eq!(retained_layout(&root), Ok(true));
        // What an interrupted Setup left is cleared before anything is written.
        fs::create_dir_all(root.join(maintenance::TRANSACTION).join("old")).unwrap();
        assert_eq!(retained_layout(&root), Ok(true));
        assert_eq!(retained_languages(&languages, true), Ok(()));
        let stray = root.join("version.dll");
        write(&stray);
        assert_eq!(retained_layout(&root), Err(Reason::Unexpected.at(&stray)));
        fs::remove_dir_all(&made).unwrap();
    }
}

// Pass only status codes, counts and names from the fixed resource list to
// the localised wizard. The staging directory is relative to this helper,
// never supplied by the command line or an inherited environment variable.
fn run() -> Check {
    let raw = std::env::var("SPACECLARITY_SETUP_DEST").unwrap_or_default();
    let path = Path::new(&raw);
    // In two parts, because a string in NSIS can't hold all of it.
    let manifest = ["SPACECLARITY_HASHES", "SPACECLARITY_HASHES_2"]
        .map(|part| std::env::var(part).unwrap_or_default())
        .join(";");
    let op = std::env::args().nth(1).unwrap_or_default();
    let mode = match op.as_str() {
        "Verify" => Mode::Verify,
        "Preview" => Mode::Preview,
        "Install" => Mode::Install,
        "Repair" => Mode::Repair,
        "Remove" => Mode::Remove,
        "Confirm" => Mode::Confirm,
        "Audit" | "Open" => {
            check(Mode::Inspect, &raw)?;
            let source = std::env::current_exe()
                .map_err(|_| Reason::Audit)?
                .with_file_name("payload");
            let report = maintenance::audit(path, &source, &manifest, |file, name| {
                guard_win::permissions(file, name, Role::Installed).is_ok()
            })
            .map_err(|_| Reason::Audit)?;
            if op == "Open" {
                if !maintenance::complete(&report) {
                    return Err(Reason::Audit.into());
                }
                desktop::open(path).map_err(|_| Reason::Launch)?;
            } else {
                print!("{report}");
            }
            return Ok(());
        }
        "Deploy" | "Replace" => {
            let source = std::env::current_exe()
                .map_err(|_| Reason::Deployment)?
                .with_file_name("payload");
            let preflight = if op == "Deploy" {
                Mode::Install
            } else {
                Mode::Repair
            };
            check(preflight, &raw)?;
            maintenance::recover(path).map_err(|_| interrupted(path))?;
            let report =
                maintenance::deploy(path, &source, &manifest).map_err(|_| Reason::Deployment)?;
            print!("{report}");
            return Ok(());
        }
        // The person has confirmed the removal.
        "Discard" => {
            check(Mode::Remove, &raw)?;
            return maintenance::discard(path).map_err(|_| interrupted(path));
        }
        _ => std::process::exit(1),
    };
    check(mode, &raw)
}

fn main() {
    std::hint::black_box(&BUILD_MARK);
    if let Err((reason, detail)) = run() {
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
