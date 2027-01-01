// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

// The four source directories are also the four top-level Rust modules.
#[allow(non_snake_case)]
mod Controls;
#[allow(non_snake_case)]
mod Core;
#[allow(non_snake_case)]
mod MainWindow;
#[allow(non_snake_case)]
mod ViewModels;

use Controls::card;
#[cfg(test)]
use Core::format_bytes;
use Core::{demo, document, engine, localise, platform, spacemap, storage};
#[cfg(windows)]
use MainWindow::instance;
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
/// Opens the page with what starts with Windows. A window that restarts as
/// administrator from there comes back to it.
pub(crate) const STARTUP_ITEMS: &str = "--startup-items";
const HELP: &str = "SpaceClarity — Windows disk analyser and cleaner\n\n\
spaceclarity                        Open the desktop app\n\
spaceclarity --demo                 Open the app with fictional data\n\
spaceclarity --background           Start in the tray if enabled\n\
spaceclarity --startup-items        Open the list of what starts with Windows\n\
spaceclarity --scan-report NAME.axn2 [--map DIRECTORY] [--demo]  Save in your account data folder\n\
spaceclarity --scan-report NAME.txt [--map DIRECTORY] [--demo]  Save a readable report\n\
    Reports map the system drive unless --map specifies a directory.\n\
spaceclarity --export-text FILE.axn2 NAME.txt   Create a readable copy\n\
spaceclarity FILE.axn2               View an AXON Next document\n\
spaceclarity --open-report FILE.axn2 View a saved scan report\n\
spaceclarity --sample-report         View the bundled example report\n\
spaceclarity --compare OLDER.axn2 NEWER.axn2\n\
spaceclarity --shots DIRECTORY      Save screenshots of the demo screens\n\
spaceclarity --export-icon FILE.ico\n\
spaceclarity --version\n\nspaceclarity --clean --preview [--category NAME] [--demo]\n\
spaceclarity --clean --apply --category NAME [--yes]\n\
Categories include safe, temporary, applications, browsers, shaders, crashes, projects, developers, models and rules.\n\
Preview removes nothing. Apply permanently deletes matching files after confirmation.\n\
The --yes switch is only available for routine categories. Reports remain read-only.";

fn report(path: PathBuf, map: Option<PathBuf>, demo_mode: bool) -> Result<(), String> {
    let stop = AtomicBool::new(false);
    let mut without = Core::catalog::LeftOut::default();
    let findings = if demo_mode {
        demo::findings()
    } else {
        if !cfg!(windows) {
            return Err("A live cleanup scan requires Windows.".into());
        }
        let scope = storage::report_scope().map_err(|e| e.to_string())?;
        without = scope.left_out();
        let scan = engine::scan(&stop, &scope);
        if !scan.gaps.is_empty() {
            eprintln!("{}", Core::cli::GAPS);
        }
        scanned(scan)?
    };
    let mut report = storage::Report::new(&findings, None);
    drop(findings);
    let map_of = |root: &Path| {
        spacemap::scan_for_report(root, &stop, &without).map_err(|error| error.to_string())
    };
    report.space_map = Some(match (demo_mode, map) {
        (true, Some(root)) => {
            demo::map_for(&root).ok_or_else(|| "The demo has two drives, C: and D:.".to_owned())?
        }
        (true, None) => demo::map(),
        // %TEMP% in a command can be the folder's short form.
        (_, Some(root)) => map_of(&platform::long_path(&root))?,
        (false, None) => map_of(&platform::system_drive())?,
    });
    let saved = storage::write_cli_report(&path, &report).map_err(|e| e.to_string())?;
    if saved.detail == storage::ReportDetail::SizeLimited {
        eprintln!(
            "The full list exceeds 512 MiB. Saved folder totals and up to 1,000 largest files."
        );
    }
    if report.space_map.as_ref().is_some_and(|map| map.truncated) {
        eprintln!(
            "Some names could not be represented in the report. Their sizes are included in the totals."
        );
    }
    println!("Saved {}", saved.path.display());
    Ok(())
}

/// Only a complete scan becomes a report. A report never records a location
/// it could not check as empty.
fn scanned(scan: engine::Scan) -> Result<Vec<engine::Finding>, String> {
    match scan.status {
        engine::ScanStatus::Complete => Ok(scan.findings),
        engine::ScanStatus::Partial => Err(
            "Some cleanup locations could not be checked, so no report was saved. Run the command again in a normal session of your Windows account."
                .into(),
        ),
        engine::ScanStatus::Failed => Err(
            "Could not find or check the Windows cleanup locations, so no report was saved."
                .into(),
        ),
        engine::ScanStatus::Cancelled => {
            Err("The scan stopped before it finished, so no report was saved.".into())
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ReportInput {
    File(PathBuf),
    Sample,
}

impl ReportInput {
    fn from_args(args: &[OsString]) -> Option<Self> {
        match args {
            [flag, path] if flag == "--open-report" => Some(Self::File(PathBuf::from(path))),
            [flag] if flag == "--sample-report" => Some(Self::Sample),
            [path]
                if Path::new(path)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("axn2")) =>
            {
                Some(Self::File(PathBuf::from(path)))
            }
            _ => None,
        }
    }

    fn read(&self) -> Result<document::Opened, String> {
        use localise::t;
        match self {
            Self::File(path) => document::read(path).map_err(|error| {
                format!(
                    "{}\n{}\n\n{error}",
                    t("Could not open AXON Next document"),
                    path.display()
                )
            }),
            Self::Sample => storage::sample_report()
                .map(document::Opened::Scan)
                .map_err(|error| format!("{}\n\n{error}", t("Could not open scan report"))),
        }
    }
}

fn open_report(source: ReportInput) -> Result<(), String> {
    let display = storage::saved_display();
    localise::set_language(&display.1);
    let report = source.read()?;
    let path = match source {
        ReportInput::File(p) => p.to_string_lossy().into_owned(),
        ReportInput::Sample => storage::SAMPLE_NAME.into(),
    };
    ViewModels::run_report(report, path, display)
}

fn desktop(
    demo: bool,
    background: bool,
    startup_items: bool,
    shots: Option<PathBuf>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        // Independent demo instances never signal, read settings from, or activate a live session.
        let _instance = if demo {
            None
        } else {
            let Some(lock) = instance::enter(!background).map_err(|e| e.to_string())? else {
                return Ok(());
            };
            Some(lock)
        };
        // Set the COM proxy identity policy before the GUI creates any COM
        // objects. Keep its apartment alive throughout the elevated session.
        let _com = if !demo && platform::elevation().map_err(|e| e.to_string())? {
            Some(platform::cloaking::enable().map_err(|e| e.to_string())?)
        } else {
            None
        };
        if !demo {
            std::panic::set_hook(Box::new(|p| log_error(&p.to_string())));
        }
        ViewModels::run(demo, background, startup_items, shots)
    }
    #[cfg(not(windows))]
    {
        if demo {
            return ViewModels::run(true, false, startup_items, shots);
        }
        let _ = background;
        Err("The desktop app runs on Windows 10 and 11.".into())
    }
}

// Panic logging is best-effort. A concurrent panic must never wait behind a
// writer doing I/O. A poisoned guard is skipped instead of entering it again.
#[cfg(any(windows, test))]
fn try_log(lock: &std::sync::Mutex<()>, write: impl FnOnce()) {
    if let Ok(_guard) = lock.try_lock() {
        write();
    }
}

#[cfg(test)]
#[test]
fn panic_logging_skips_busy_and_poisoned_writers() {
    let lock = std::sync::Mutex::new(());
    let held = lock.lock().unwrap();
    try_log(&lock, || panic!("re-entrant writer"));
    drop(held);
    let mut ran = false;
    try_log(&lock, || ran = true);
    assert!(ran);
    let _ = std::panic::catch_unwind(|| try_log(&lock, || panic!("fixture")));
    assert!(lock.is_poisoned());
    try_log(&lock, || panic!("poisoned writer"));
}

#[cfg(windows)]
fn log_error(message: &str) {
    static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
    try_log(&WRITER, || {
        // Never open a log using administrator rights. Only a verified
        // matching desktop account can record an elevated failure.
        let _ = crate::Core::catalog::with_user_access(|| {
            if let Ok(dir) = storage::app_dir() {
                // The panic hook includes the source location and message.
                // Keep both for the matching desktop account, even after UAC.
                let _ = storage::append_crash_log(&dir, message);
            }
        });
    });
}

// An incompatible pair cannot be reported as a successful zero-change comparison.
fn comparison_notice(
    older: &storage::Report,
    newer: &storage::Report,
) -> Result<Option<&'static str>, String> {
    match (&older.space_map, &newer.space_map) {
        (Some(a), Some(b)) if a.truncated || b.truncated => {
            Err("Choose two non-truncated maps to compare.".into())
        }
        (Some(a), Some(b)) if !storage::comparable_maps(a, b) => Err(format!(
            "Choose two maps of the same location. The reports cover {} and {}.",
            spacemap::safe_display(&a.root),
            spacemap::safe_display(&b.root)
        )),
        (Some(a), Some(b)) => Ok(match storage::comparison_uncertainty(a, b) {
            storage::Uncertainty::None => None,
            storage::Uncertainty::Excluded => Some(
                "Partial maps. Folders found in only one map, and folders with entries that could not be read, are omitted.",
            ),
            storage::Uncertainty::Unlocated => Some(
                "Partial maps. A report from an earlier version does not record which folders could not be read, so some changes may come from those folders. Folders found in only one map are omitted.",
            ),
        }),
        (Some(_), None) | (None, Some(_))
            if older.findings.is_empty() || newer.findings.is_empty() =>
        {
            Err(
                "Choose two maps of the same location or two reports with comparable scan results."
                    .into(),
            )
        }
        _ => Ok(None),
    }
}

#[test]
fn only_a_complete_cleanup_scan_becomes_a_report() {
    let findings = demo::findings();
    let scan = |status| engine::Scan {
        findings: findings.clone(),
        status,
        empty: vec![],
        gaps: vec![],
    };
    assert_eq!(
        scanned(scan(engine::ScanStatus::Complete)).unwrap().len(),
        findings.len()
    );
    assert!(
        scanned(engine::Scan {
            findings: vec![],
            status: engine::ScanStatus::Complete,
            empty: vec![],
            gaps: vec![],
        })
        .unwrap()
        .is_empty()
    );
    for (status, reason) in [
        (engine::ScanStatus::Partial, "could not be checked"),
        (engine::ScanStatus::Failed, "Could not find or check"),
        (engine::ScanStatus::Cancelled, "stopped before it finished"),
    ] {
        let error = scanned(scan(status)).unwrap_err();
        assert!(error.contains(reason) && error.contains("no report was saved"));
    }
}

#[test]
fn cli_distinguishes_incompatible_and_partial_maps_from_identical_scans() {
    let mut a = storage::Report::new(&[], Some(demo::map()));
    let mut b = a.clone();
    a.space_map.as_mut().unwrap().skipped = 0;
    b.space_map.as_mut().unwrap().skipped = 0;
    assert_eq!(comparison_notice(&a, &b), Ok(None));
    b.space_map.as_mut().unwrap().skipped = 1;
    let unlocated = comparison_notice(&a, &b).unwrap().unwrap();
    assert!(unlocated.contains("earlier version"));
    let map = b.space_map.as_mut().unwrap();
    map.unreadable = vec![crate::Core::spacemap::sample_gap(&map.root)];
    let excluded = comparison_notice(&a, &b).unwrap().unwrap();
    assert!(excluded.contains("could not be read") && !excluded.contains("earlier version"));
    b.space_map.as_mut().unwrap().truncated = true;
    assert!(comparison_notice(&a, &b).is_err());
    let map = b.space_map.as_mut().unwrap();
    map.truncated = false;
    map.root = "D:\\temp\u{202e}x\n".into();
    let message = comparison_notice(&a, &b).unwrap_err();
    assert!(message.contains('\u{fffd}'));
    assert!(!message.contains(['\n', '\u{202e}']));
    b.space_map = None;
    assert!(comparison_notice(&a, &b).is_err());
    assert!(comparison_notice(&b, &a).is_err());
    assert_eq!(comparison_notice(&b, &b), Ok(None));
}

fn run(args: Vec<OsString>) -> Result<(), String> {
    if args.first().is_some_and(|v| v == "--clean") {
        return Core::cli::clean(&args[1..]);
    }
    if let Some(source) = ReportInput::from_args(&args) {
        return open_report(source);
    }
    let is = |i: usize, s: &str| args.get(i).is_some_and(|a| a == s);
    match args.len() {
        0 => desktop(false, false, false, None),
        1 if is(0, "--demo") => desktop(true, false, false, None),
        1 if is(0, "--background") => desktop(false, true, false, None),
        1 if is(0, STARTUP_ITEMS) => desktop(false, false, true, None),
        1 if is(0, "--help") || is(0, "-h") => {
            println!("{HELP}");
            Ok(())
        }
        1 if is(0, "--version") => {
            println!("SpaceClarity {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        2 if is(0, "--shots") => desktop(true, false, false, Some((&args[1]).into())),
        2 if is(0, "--export-icon") => {
            card::save_icon(Path::new(&args[1])).map_err(|e| e.to_string())
        }
        3 if is(0, "--export-text") => {
            let opened = document::read(Path::new(&args[1])).map_err(|e| e.to_string())?;
            let path =
                document::save_text(&opened, Path::new(&args[2])).map_err(|e| e.to_string())?;
            println!("Saved {}", path.display());
            Ok(())
        }
        3 if is(0, "--compare") => {
            let older =
                storage::read_report(&PathBuf::from(&args[1])).map_err(|e| e.to_string())?;
            let newer =
                storage::read_report(&PathBuf::from(&args[2])).map_err(|e| e.to_string())?;
            if let Some(warning) = comparison_notice(&older, &newer)? {
                eprintln!("{warning}");
            }
            for diff in storage::compare(&older, &newer) {
                println!(
                    "{:+} bytes  {}",
                    diff.delta,
                    spacemap::safe_display(&diff.path)
                );
            }
            Ok(())
        }
        _ if args.len() >= 2 && is(0, "--scan-report") => {
            let mut demo = false;
            let mut map = None;
            let mut i = 2;
            while i < args.len() {
                if is(i, "--demo") && !demo {
                    demo = true;
                    i += 1;
                } else if is(i, "--map") && i + 1 < args.len() && map.is_none() {
                    map = Some(PathBuf::from(&args[i + 1]));
                    i += 2;
                } else {
                    return Err(HELP.into());
                }
            }
            report((&args[1]).into(), map, demo)
        }
        _ => Err(HELP.into()),
    }
}

fn main() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::{
            GetErrorMode, SEM_FAILCRITICALERRORS, SetErrorMode,
        };
        // SAFETY: Set the process policy once, before starting workers, keeping
        // the inherited flags. Empty removable drives should return errors
        // to the capacity probes instead of opening a blocking system dialog.
        unsafe { SetErrorMode(GetErrorMode() | SEM_FAILCRITICALERRORS) };
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(windows)]
    let has_console = !args.is_empty()
        && unsafe {
            windows_sys::Win32::System::Console::AttachConsole(u32::MAX) != 0
                || !windows_sys::Win32::System::Console::GetConsoleWindow().is_null()
        };
    #[cfg(windows)]
    let desktop_launch = args.is_empty()
        || ["--demo", STARTUP_ITEMS]
            .iter()
            .any(|flag| args == [OsString::from(flag)])
        || (!has_console && ReportInput::from_args(&args).is_some());
    if let Err(err) = run(args) {
        eprintln!("{err}");
        #[cfg(windows)]
        if desktop_launch {
            MainWindow::show_error(&err);
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_dispatch_saves_and_reopens_only_in_account_data() {
        let dir = storage::app_dir().unwrap();
        let report = dir.join("cli test report.axn2");
        let text = dir.join("cli test export.txt");
        let scan_text = dir.join("cli test scan.txt");
        let outside = dir.parent().unwrap().join("cli outside report.axn2");
        let command =
            |args: &[&std::ffi::OsStr]| run(args.iter().copied().map(OsString::from).collect());
        let save =
            |name: &std::ffi::OsStr| command(&["--scan-report".as_ref(), name, "--demo".as_ref()]);

        save(report.file_name().unwrap()).unwrap();
        let original = std::fs::read(&report).unwrap();
        let scan = storage::read_report(&report).unwrap();
        assert!(
            scan.findings
                .iter()
                .any(|finding| finding.bytes > u32::MAX.into())
        );
        command(&["--compare".as_ref(), report.as_os_str(), report.as_os_str()]).unwrap();
        assert!(save(report.as_os_str()).is_err());
        assert!(save("settings.axn2".as_ref()).is_err());
        assert!(save(outside.as_os_str()).is_err());
        assert!(!outside.exists());
        let export = || {
            command(&[
                "--export-text".as_ref(),
                report.as_os_str(),
                text.file_name().unwrap(),
            ])
        };
        export().unwrap();
        assert!(
            std::fs::read_to_string(&text)
                .unwrap()
                .contains("Archive.zip")
        );
        assert!(export().is_err());
        save(scan_text.file_name().unwrap()).unwrap();
        assert!(
            std::fs::read_to_string(&scan_text)
                .unwrap()
                .contains("Archive.zip")
        );
        assert_eq!(std::fs::read(&report).unwrap(), original);
        for file in [text, scan_text, report] {
            std::fs::remove_file(file).unwrap();
        }
    }

    #[test]
    fn switches_never_fall_through_to_live_cleanup() {
        assert!(run(vec!["--clean".into()]).is_err());
        assert!(
            run(vec![
                "--scan-report".into(),
                "x.axn2".into(),
                "--noninteractive-delete".into()
            ])
            .is_err()
        );
    }
    #[test]
    fn report_launches_accept_exact_arguments_and_preserve_paths() {
        let path = OsString::from(r"C:\Scan reports\Été.AXN2");
        let file = ReportInput::File(PathBuf::from(&path));
        assert_eq!(
            ReportInput::from_args(std::slice::from_ref(&path)),
            Some(file)
        );
        assert_eq!(
            ReportInput::from_args(&["--open-report".into(), path.clone()]),
            Some(ReportInput::File(path.clone().into()))
        );
        assert_eq!(
            ReportInput::from_args(&["--sample-report".into()]),
            Some(ReportInput::Sample)
        );
        assert_eq!(ReportInput::from_args(&["--open-report".into()]), None);
        assert_eq!(
            ReportInput::from_args(&["--sample-report".into(), path.clone()]),
            None
        );
        assert_eq!(
            ReportInput::from_args(&["--scan-report".into(), path]),
            None
        );
    }

    #[test]
    fn direct_load_reports_missing_files_and_loads_the_real_sample() {
        let root =
            std::env::temp_dir().join(format!("spaceclarity-missing-{}", std::process::id()));
        let missing = root.join("report.axn2");
        let err = ReportInput::File(missing.clone()).read().unwrap_err();
        assert!(err.contains(missing.to_string_lossy().as_ref()));
        assert!(
            matches!(ReportInput::Sample.read().unwrap(),document::Opened::Scan(r) if r.space_map.is_some())
        );
    }

    #[test]
    fn direct_file_view_decodes_reports_and_rejects_invalid_input_without_modifying_files() {
        use std::{
            fs,
            time::{SystemTime, UNIX_EPOCH},
        };
        let stem = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "spaceclarity-report-input-{}-{stem}",
            std::process::id()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("My report.AXN2");
        let input = ReportInput::File(path.clone());
        let saved = storage::sample_report().unwrap();
        storage::write_report(&path, &saved).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert_eq!(input.read().unwrap(), document::Opened::Scan(saved));
        assert_eq!(fs::read(&path).unwrap(), bytes);
        for text in [r#"{document_type:"settings" data:{}}"#, "{malformed"] {
            fs::write(&path, text).unwrap();
            assert!(input.read().is_err());
            assert_eq!(fs::read(&path).unwrap(), text.as_bytes());
        }
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn size_labels_use_binary_units() {
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KiB");
        // Sizes just under the next unit never read 1024.0.
        assert_eq!(format_bytes(1_048_575), "1.0 MiB");
        assert_eq!(format_bytes(1_048_473), "1023.9 KiB");
        assert_eq!(format_bytes((1 << 30) - 1), "1.0 GiB");
        assert_eq!(format_bytes((1 << 40) - (1 << 20)), "1.0 TiB");
        assert_eq!(format_bytes(u64::MAX), "16.0 EiB");
    }
}
