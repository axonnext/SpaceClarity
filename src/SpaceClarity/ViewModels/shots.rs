use super::*;
use slint::Model;
use slint::platform::{
    self as sp,
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
};
use std::{fs, path::Path};

pub(super) const CAPTURE_SIZE: slint::PhysicalSize = slint::PhysicalSize::new(1180, 800);

struct Headless;
impl sp::Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn sp::WindowAdapter>, slint::PlatformError> {
        Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
    }
}
pub(super) fn install() -> Result<(), String> {
    sp::set_platform(Box::new(Headless)).map_err(|e| e.to_string())
}

pub(super) fn snapshot(
    w: &MainWindow,
) -> Result<slint::SharedPixelBuffer<slint::Rgba8Pixel>, slint::PlatformError> {
    sp::update_timers_and_animations();
    w.window().take_snapshot()
}

fn save(dir: &Path, name: &str, bytes: &[u8], width: u32, height: u32) -> Result<(), String> {
    use image::ImageEncoder;
    let path = dir.join(format!("{name}.png"));
    let file = fs::File::create_new(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    image::codecs::png::PngEncoder::new(file)
        .write_image(bytes, width, height, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())
}
pub(super) fn capture(app: &mut App, w: &MainWindow, dir: &Path) -> Result<(), String> {
    if !app.demo {
        return Err("Screenshots require a demo session.".into());
    }
    // Exercise the actual language selection and refresh in isolated UI captures.
    if std::env::var_os("SPACECLARITY_FR_CA_SHOTS").is_some() {
        let slot = crate::Core::localise::menu()
            .iter()
            .position(|(code, _)| code.replace('_', "-").eq_ignore_ascii_case("fr-CA"))
            .ok_or("Missing Canadian French language file")?;
        w.global::<SettingsData>()
            .invoke_change("language".into(), slot as i32);
        app.event(w, Event::Language)?;
    }
    if std::env::var_os("SPACECLARITY_DARK_SHOTS").is_some() {
        app.prefs.borrow_mut().settings.theme = "dark".into();
        app.prefs.borrow_mut().refresh(w);
    }
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    w.window().set_size(CAPTURE_SIZE);
    w.show().map_err(|e| e.to_string())?;
    let snap = |name: &str| -> Result<(), String> {
        // Let virtual lists settle before saving Slint's straight RGBA pixels.
        for _ in 0..2 {
            snapshot(w).map_err(|e| e.to_string())?;
        }
        let pixels = snapshot(w).map_err(|e| e.to_string())?;
        save(
            dir,
            name,
            pixels.as_bytes(),
            pixels.width(),
            pixels.height(),
        )
    };
    // The demo's existing total is in memory only. Use the same preference
    // that supplies Home and Settings after a real cleanup.
    {
        let mut prefs = app.prefs.borrow_mut();
        prefs.settings.lifetime_bytes = 8_372_403_200;
        prefs.refresh(w);
    }
    snap("01-home")?;
    // Capture the sparse-history case with the same Home component and formatter.
    let gib = 1u64 << 30;
    let drives = w.global::<Drives>();
    drives.set_system(capacity(
        format!("{} (C:)", t("System drive")),
        Some((34677 * gib / 100, 92414 * gib / 100)),
    ));
    show_home_history(
        w,
        [35027, 35025, 34677]
            .into_iter()
            .map(|v: u64| v * gib / 100),
    );
    snap("01b-home-history")?;
    app.drives(w);
    jobs::show_demo(w, false);
    w.set_busy(true);
    w.set_page(PROGRESS);
    snap("02-scanning")?;
    jobs::show_scan_summary(w, false);
    w.set_busy(false);
    app.findings(w, crate::Core::demo::findings());
    snap("02b-scan-complete")?;
    jobs::show_scan_summary(w, true);
    w.set_notice(t("Some account folders could not be verified. Results are incomplete and were not saved. Reopen SpaceClarity and scan again.").into());
    snap("02c-partial")?;
    w.set_notice(Default::default());
    jobs::show_scan_summary(w, false);
    app.event(w, Event::ViewResults)?;
    snap("03-results")?;
    let cleanup = w.global::<CleanupData>();
    let windows = cleanup
        .get_rows()
        .iter()
        .find(|row| row.title == t(cleanup::caption("Windows leftovers").0))
        .ok_or("Missing Windows leftovers group")?;
    cleanup.invoke_expand(windows.group_id);
    for label in ["Windows temporary files", "Archived error reports"] {
        let location = cleanup
            .get_rows()
            .iter()
            .find(|row| row.group_id == windows.group_id && row.title == t(label))
            .ok_or("Missing Windows cleanup location")?;
        cleanup.invoke_toggle(windows.group_id, location.item_id);
    }
    snapshot(w).map_err(|e| e.to_string())?;
    cleanup.set_offset(-66. * windows.group_id as f32);
    snap("03c-windows-leftovers")?;
    // Return to the original defaults before capturing the other reviews.
    cleanup.invoke_toggle(windows.group_id, -1);
    cleanup.invoke_toggle(windows.group_id, -1);
    cleanup.invoke_expand(windows.group_id);
    cleanup.set_offset(0.);
    let leftover = cleanup
        .get_rows()
        .iter()
        .find(|row| row.title == t(cleanup::caption("Leftover app folders").0))
        .ok_or("Missing AppData choices")?;
    cleanup.invoke_expand(leftover.group_id);
    let item = cleanup
        .get_rows()
        .iter()
        .find(|r| r.group_id == leftover.group_id && r.item_id >= 0)
        .ok_or("Missing AppData location")?;
    cleanup.invoke_toggle(leftover.group_id, item.item_id);
    snapshot(w).map_err(|e| e.to_string())?;
    cleanup.set_offset(-66. * (leftover.group_id - 1).max(0) as f32);
    snap("04d-appdata")?;
    cleanup.invoke_toggle(leftover.group_id, item.item_id);
    cleanup.invoke_expand(leftover.group_id);
    cleanup.set_offset(0.);
    let bin = cleanup
        .get_rows()
        .iter()
        .find(|row| row.title == t("Recycle Bin"))
        .ok_or("Missing bin checkbox")?;
    cleanup.invoke_expand(bin.group_id);
    cleanup.invoke_toggle(bin.group_id, 0);
    cleanup.invoke_toggle(bin.group_id, 2);
    snapshot(w).map_err(|e| e.to_string())?;
    cleanup.set_offset(-66. * bin.group_id as f32);
    snap("03b-recycle-bin")?;
    cleanup.invoke_review_selection();
    if cleanup.get_bin_count().is_empty() || cleanup.get_review().row_count() < 2 {
        return Err("Missing mixed cleanup review".into());
    }
    snap("04c-empty-bin")?;
    cleanup.invoke_dismiss();
    cleanup.invoke_toggle(bin.group_id, 0);
    cleanup.invoke_toggle(bin.group_id, 2);
    cleanup.invoke_expand(bin.group_id);
    cleanup.set_offset(0.);
    for (section, name) in [
        (REWIND, "12-space-rewind"),
        (GOAL, "13-make-room"),
        (SIMULATE, "14-simulator"),
        (REGROWTH, "15-regrowth"),
        (FORECAST, "16-forecast"),
        (APPS, "17-app-footprint"),
        (INSTALL, "18-installation-tracker"),
        (MONITOR, "19-live-monitor"),
        (DUPLICATES, "20-duplicate-files"),
    ] {
        app.open_tool(w, section);
        if section == INSTALL {
            // Use the demo-only session to exercise the same selection and baseline flow.
            let data = w.global::<ActivityData>();
            data.invoke_installer_action("choose".into());
            let deadline = Instant::now() + Duration::from_secs(5);
            while data.get_installer_busy() {
                if Instant::now() > deadline {
                    return Err("Demo selection timed out".into());
                }
                std::thread::sleep(Duration::from_millis(5));
                app.activity.borrow_mut().tick(w);
            }
            snap("18a-installer-selected")?;
            data.invoke_primary_action(INSTALL);
            while data.get_step() != 2 {
                if Instant::now() > deadline {
                    return Err("Demo baseline timed out".into());
                }
                std::thread::sleep(Duration::from_millis(5));
                app.activity.borrow_mut().tick(w);
            }
            snap("18b-setup-in-progress")?;
            while data.get_tracking() {
                if Instant::now() > deadline {
                    return Err("Demo comparison timed out".into());
                }
                std::thread::sleep(Duration::from_millis(5));
                app.activity.borrow_mut().tick(w);
            }
            if !data.get_has_data() {
                return Err("Missing automatic comparison".into());
            }
        }
        if section == MONITOR {
            app.activity.borrow_mut().preview(w, section);
        }
        if section == GOAL {
            let plan = w.global::<PlannerData>();
            let data = w.global::<CompactData>();
            plan.invoke_change("mode".into(), 1);
            data.invoke_find();
            let deadline = Instant::now() + Duration::from_secs(5);
            while data.get_busy() {
                if Instant::now() > deadline {
                    return Err("Demo search timed out".into());
                }
                std::thread::sleep(Duration::from_millis(5));
                app.planner.borrow_mut().tick(w);
            }
            data.invoke_pick(0);
            snap("13b-compress")?;
            plan.invoke_change("mode".into(), 0);
        }
        if section == SIMULATE {
            let plan = w.global::<PlannerData>();
            plan.invoke_change("costs".into(), 1);
            snap("14b-storage-costs")?;
            plan.invoke_change("costs".into(), 0);
        }
        if section == DUPLICATES {
            let data = w.global::<DuplicateData>();
            data.set_place(1);
            data.invoke_options();
            data.invoke_search();
            let deadline = Instant::now() + Duration::from_secs(5);
            while data.get_busy() {
                if Instant::now() > deadline {
                    return Err("Demo search timed out".into());
                }
                std::thread::sleep(Duration::from_millis(5));
                app.duplicates.borrow_mut().tick(w);
            }
            data.invoke_extras();
            data.invoke_review_selection();
            if data.get_review().row_count() == 0 {
                return Err("Missing duplicate files".into());
            }
            snap("20b-review-copies")?;
            data.invoke_dismiss();
            data.invoke_act(1);
            snap("20c-hard-links")?;
            data.invoke_act(0);
            data.invoke_extras();
        }
        snap(name)?;
        if matches!(section, INSTALL | MONITOR) {
            let data = w.global::<ActivityData>();
            data.invoke_inspect(-1);
            if !data.get_show_issues() || data.get_issues().row_count() == 0 {
                return Err("Missing measurement details".into());
            }
            snap(if section == INSTALL {
                "18d-tracker-details"
            } else {
                "19b-monitor-details"
            })?;
            data.set_show_issues(false);
        }
        if section == APPS {
            let data = w.global::<FootprintData>();
            data.invoke_inspect(Default::default());
            if !data.get_show_issues() || data.get_issues().row_count() != 3 {
                return Err("Missing skipped app entries".into());
            }
            snap("17b-skipped-entries")?;
            data.set_show_issues(false);
        }
    }
    app.page(w, RESULTS);
    app.cleanup.borrow_mut().show_review(w);
    snapshot(w).map_err(|e| e.to_string())?;
    w.global::<CleanupData>().set_offset(-460.);
    snap("04-review")?;
    app.cleanup.borrow_mut().show_confirm(w);
    snap("04b-confirm")?;
    app.cleanup.borrow_mut().close_confirm(w);
    app.map.borrow_mut().demo_map(w);
    app.page(w, MAP);
    snap("05-space-map")?;
    let map = w.global::<MapData>();
    map.invoke_browse(-4);
    if !map.get_system() || map.get_files().row_count() != 3 {
        return Err("Missing system files".into());
    }
    snap("05f-system-files")?;
    map.invoke_browse(-5);
    if !map.get_usage() {
        return Err("Missing drive usage".into());
    }
    snap("05g-drive-usage")?;
    map.invoke_file_scope(true);
    if !map.get_direct() || map.get_files().row_count() != 100 {
        return Err("Missing folder files".into());
    }
    snap("05b-folder-files")?;
    map.invoke_file_scope(false);
    map.invoke_show_view(1);
    snap("05h-file-types")?;
    map.invoke_show_view(0);
    map.invoke_open_search(true);
    map.set_search_text("*.dng".into());
    map.invoke_search();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !map.get_file_details().contains("967") {
        if Instant::now() > deadline {
            return Err("Search timed out".into());
        }
        std::thread::sleep(Duration::from_millis(5));
        app.map.borrow_mut().tick(w, &app.history);
    }
    snap("05i-search")?;
    map.invoke_open_search(false);
    // The page has to be drawn once before it knows how large the blocks can be.
    map.invoke_show_view(2);
    for _ in 0..2 {
        snapshot(w).map_err(|e| e.to_string())?;
    }
    if w.global::<BlockData>().get_picture().size().width < 600 {
        return Err("Missing treemap".into());
    }
    snap("05j-treemap")?;
    let blocks = w.global::<BlockData>();
    let labels = |layout| {
        blocks.invoke_change("treemap-layout".into(), layout);
        blocks.invoke_change("treemap-types".into(), 0);
        blocks.invoke_change("treemap-folders".into(), 0);
    };
    labels(1);
    snap("05k-treemap-labels")?;
    labels(0);
    map.invoke_show_view(0);
    app.map.borrow_mut().demo_coverage(w);
    snap("05c-scan-details")?;
    map.invoke_filter_notes(1);
    if map.get_scan_notes().row_count() != 2 {
        return Err("Unreadable path filter mismatch".into());
    }
    snap("05d-unreadable")?;
    map.set_show_coverage(false);
    report_saved(
        w,
        Path::new(
            r"C:\Users\Demo\AppData\Local\SpaceClarity\Auto-Disk-Atlas-C-36420-Files-2026-12-06_18-45-03-0700.axn2",
        ),
    );
    snap("05e-report-saved")?;
    w.set_saved_report_path(Default::default());
    jobs::show_demo(w, true);
    w.set_busy(true);
    w.set_page(PROGRESS);
    snap("06-cleaning")?;
    w.set_busy(false);
    app.before = app.space();
    // A private demonstration of three different outcomes, never a real cleanup.
    let mut preview = jobs::demo_result();
    preview.skips = vec![
        crate::Core::engine::SkippedItem {
            title: "session-42.tmp".into(),
            name: r"C:\Users\Demo\AppData\Local\Temp\session-42.tmp".into(),
            reason: "The file is in use.",
            advice: "Close the app using it, then scan again.",
        },
        crate::Core::engine::SkippedItem {
            title: "data_1".into(),
            name: r"C:\Users\Demo\AppData\Roaming\discord\Cache\data_1".into(),
            reason: "The item changed or is no longer eligible.",
            advice: "Leave it alone unless a new scan offers it for review.",
        },
        crate::Core::engine::SkippedItem {
            title: "setup.log".into(),
            name: r"C:\Users\Demo\AppData\Local\Temp\setup.log".into(),
            reason: "Access was denied.",
            advice: "Leave it in place. Do not override its permissions.",
        },
    ];
    preview.skipped = preview.skips.len() as u64;
    preview.removed -= preview.skipped;
    preview.bytes -= 12 * 1024 * 1024;
    let total = preview.removed + preview.skipped;
    let status = crate::Core::engine::progress::Status {
        ready: true,
        total,
        finished: total,
        ..Default::default()
    };
    jobs::show_cleanup_end(w, &status, &preview, false);
    let result = app.finish(w, preview);
    snap("06b-cleanup-complete")?;
    app.event(w, Event::ViewResults)?;
    snap("07-done")?;
    let done = w.global::<DoneData>();
    done.set_show_skips(true);
    snap("07b-skipped-items")?;
    done.set_show_skips(false);
    let card = card::render_receipt(&result);
    save(
        dir,
        "08-share-card",
        card.as_raw(),
        card.width(),
        card.height(),
    )?;
    app.page(w, REPORTS);
    w.global::<ReportsData>().invoke_select_tab(4);
    snap("09-scan-reports")?;
    saved_reports_preview(w, &snap)?;
    app.page(w, SETTINGS);
    snap("10-settings")?;
    // Show the Windows privacy control, then a session-only warning.
    let prefs = w.global::<SettingsData>();
    prefs.set_privacy_review(true);
    snap("10a-settings-data")?;
    prefs.set_privacy_review(false);
    prefs.set_folder_blocked(true);
    prefs.set_session_notice(
        t(super::settings::SESSION_NOTICE)
            .replacen("{}", r"C:\Users\Demo\AppData\Local\SpaceClarity", 1)
            .into(),
    );
    snap("10b-settings-session")?;
    prefs.set_folder_blocked(false);
    prefs.set_tray(true);
    prefs.set_weekly(true);
    prefs.set_weekly_delayed(true);
    snap("10c-weekly-delayed")?;
    app.prefs.borrow_mut().refresh(w);
    app.page(w, ABOUT);
    snap("11-about")?;
    w.global::<ReportsData>().set_standalone(true);
    app.reports.borrow_mut().load(
        w,
        storage::sample_report().map_err(|e| e.to_string())?,
        storage::SAMPLE_NAME.into(),
    );
    app.page(w, REPORTS);
    snap("sample-report")?;
    let example = storage::encode(
        &Settings {
            tray: true,
            weekly: true,
            low_space: true,
            recycle_downloads: true,
            lifetime_bytes: 8372403200,
            ..Default::default()
        },
        "spaceclarity/settings",
        65536,
    )
    .map_err(|e| e.to_string())?;
    let crate::Core::document::Opened::Other(doc) =
        crate::Core::document::parse(&example).map_err(|e| e.to_string())?
    else {
        return Err("Expected settings document".into());
    };
    app.reports
        .borrow_mut()
        .load_document(w, doc, "settings.axn2".into());
    snap("09b-document")?;
    w.hide().map_err(|e| e.to_string())
}

// No filesystem access or removal stamps. The demo only renders the picker.
fn saved_reports_preview(
    w: &MainWindow,
    snap: &impl Fn(&str) -> Result<(), String>,
) -> Result<(), String> {
    use slint::{ModelRc, SharedString, VecModel};

    let data = w.global::<ReportsData>();
    let entries = [
        "12.0 MiB  ·  Auto-Disk-Atlas-C-216475-Files-2026-12-11_08-55-03-0700.axn2",
        "112.0 KiB  ·  Auto-Cleanup-Scan-28-Findings-2026-12-11_08-46-17-0700.axn2",
        "36.0 MiB  ·  Disk-Atlas-D-185323-Files-2026-12-10_11-16-14.705-0700.axn2",
        "72.0 MiB  ·  Disk-Atlas-C-358621-Files-2026-12-09_07-34-52.611-0700.axn2",
        "96.0 KiB  ·  Auto-Cleanup-Scan-16-Findings-2026-12-09_07-30-28-0700.axn2",
        "52.0 MiB  ·  Disk-Atlas-D-267418-Files-2026-12-08_09-18-42.701-0700.axn2",
    ]
    .map(SharedString::from);
    let marked = vec![entries[3].clone(), entries[5].clone()];
    data.set_history(ModelRc::new(VecModel::from(entries.to_vec())));
    data.set_removable(ModelRc::new(VecModel::from(vec![true; entries.len()])));
    data.set_saved_size("172.2 MiB".into());
    data.set_marked(ModelRc::new(VecModel::from(vec![
        false, false, false, true, false, true,
    ])));
    data.set_marked_names(ModelRc::new(VecModel::from(marked)));
    data.set_marked_size("124.0 MiB".into());
    data.set_unmarked(true);
    data.set_show_history(true);
    snap("09c-saved-reports")?;
    data.set_show_history(false);
    data.set_history(Default::default());
    data.set_removable(Default::default());
    data.set_saved_size(Default::default());
    data.set_marked(Default::default());
    data.set_marked_names(Default::default());
    data.set_marked_size(Default::default());
    data.set_unmarked(false);
    Ok(())
}
