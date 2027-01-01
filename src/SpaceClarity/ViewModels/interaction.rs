//! Exercise the real Slint bindings, event queue and demo workers without a display server.
use super::*;
use slint::{
    Model,
    platform::{PointerEventButton, WindowEvent, WindowEventDispatchResult},
};

#[test]
fn scan_review_cancel_confirm_and_browse_a_snapshot() {
    // The generated component contains a large tree. Use the same stack space as a UI process.
    std::thread::Builder::new()
        .stack_size(12 << 20)
        .spawn(check)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn home_change_uses_observed_endpoints_even_with_sparse_history() {
    let gib = 1u64 << 30;
    let summary = |values: &[u64]| home_history(values.iter().map(|v| v * gib / 100));
    assert_eq!(summary(&[]), ("Space Rewind".into(), "No Readings".into()));
    assert_eq!(
        summary(&[35027]),
        ("Space Rewind".into(), "One reading".into())
    );
    assert_eq!(
        summary(&[35027, 35025, 34677]),
        ("3.5 GiB Less Free".into(), "Across 3 readings".into())
    );
    assert_eq!(summary(&[34677, 35027]).0, "3.5 GiB More Free");
    assert_eq!(summary(&[1000, 0, 1000]).0, "No Change");
    assert_eq!(summary(&[123; 45]).1, "Across 45 readings");
}

fn check_fresh_settings(w: &MainWindow, app: &App) {
    app.page(w, SETTINGS);
    let data = w.global::<SettingsData>();
    let ui = w.global::<Ui>();
    assert!(data.get_recycle() && w.get_recycle_downloads());
    assert!(!data.get_readonly_caches() && !data.get_startup() && !data.get_tray());
    assert!(!data.get_low_space() && !data.get_weekly() && !data.get_paused());
    assert_eq!((data.get_threshold(), data.get_interval()), (10, 30));
    assert_eq!(data.get_project_folders().row_count(), 0);
    let chosen = || {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(4);
        while data.get_choosing_project() {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(2));
            app.prefs.borrow_mut().tick(w);
        }
    };
    data.invoke_add_project();
    chosen();
    assert_eq!(data.get_project_folders().row_count(), 1);
    assert_eq!(
        app.prefs.borrow().settings.project_folders,
        [r"D:\Projects"]
    );
    data.invoke_remove_project(-1);
    data.invoke_remove_project(5);
    assert_eq!(data.get_project_folders().row_count(), 1);
    data.invoke_remove_project(0);
    assert_eq!(data.get_project_folders().row_count(), 0);
    assert!(app.prefs.borrow().settings.project_folders.is_empty());
    // The same folder isn't added a second time.
    for _ in 0..2 {
        data.invoke_add_excluded();
        chosen();
    }
    assert_eq!(data.get_excluded_folders().row_count(), 1);
    assert_eq!(
        app.prefs.borrow().settings.scope().excluded,
        [r"E:\Archive"]
    );
    assert!(data.get_project_folders().row_count() == 0);
    data.invoke_remove_excluded(0);
    assert!(app.prefs.borrow().settings.excluded_folders.is_empty());
    w.set_notice(Default::default());
    data.invoke_browse_rule();
    chosen();
    assert_eq!(data.get_rule_folder(), r"D:\Exports");
    data.set_pattern("test-*.tmp".into());
    data.set_size_mib(11);
    data.set_age_days(44);
    data.invoke_save_rule();
    assert_eq!(data.get_rules().row_count(), 1);
    data.invoke_edit_rule(0);
    assert_eq!(data.get_pattern(), "test-*.tmp");
    assert_eq!(data.get_size_mib(), 11);
    assert!(!data.get_subfolders());
    data.set_age_days(45);
    data.set_subfolders(true);
    data.invoke_save_rule();
    assert!(!data.get_subfolders());
    data.invoke_edit_rule(0);
    assert!(data.get_subfolders());
    let rule = app.prefs.borrow().settings.cleanup_rules[0].clone();
    assert!(rule.days == 45 && rule.subfolders);
    data.invoke_remove_rule(0);
    assert!(app.prefs.borrow().settings.cleanup_rules.is_empty());
    assert_eq!(data.get_report_limit(), 50);
    data.invoke_change("report-limit".into(), 17);
    assert_eq!(app.prefs.borrow().settings.automatic_report_limit, 17);
    assert_eq!(data.get_report_limit(), 17);
    data.invoke_change("report-limit".into(), 50);
    assert_eq!(ui.get_theme(), 0);
    assert!(!ui.get_dark());
    assert_eq!(app.prefs.borrow().settings.theme, "light");
    let light_bg = ui.get_bg();
    data.invoke_change("theme".into(), 1);
    assert!(ui.get_dark());
    assert_eq!(ui.get_theme(), 1);
    assert_eq!(app.prefs.borrow().settings.theme, "dark");
    assert_ne!(ui.get_bg(), light_bg);
    shots::snapshot(w).unwrap();
    app.page(w, HOME);
    assert!(ui.get_dark());
    shots::snapshot(w).unwrap();
    app.page(w, SETTINGS);
    assert_eq!(ui.get_theme(), 1);
    data.invoke_change("theme".into(), 0);
    assert!(!ui.get_dark());
    assert_eq!(ui.get_bg(), light_bg);
    assert_eq!(ui.get_theme(), 0);
    assert_eq!(app.prefs.borrow().settings.theme, "light");
    assert_eq!(app.prefs.borrow().settings.language, "auto");

    // Turning on alerts should activate the tray, without changing cleanup.
    data.invoke_change("low-space".into(), 0);
    assert!(data.get_low_space() && data.get_tray());
    data.invoke_change("tray".into(), 0);
    assert!(!data.get_low_space() && !data.get_tray());
    assert!(data.get_recycle() && w.get_recycle_downloads());
    app.page(w, HOME);
}

/// Exercise the small window with and without a notice, and both sides of the
/// change to full-size rows. The wheel is inside the checklist in all cases.
fn check_scan_fits(w: &MainWindow) {
    let previous = w.get_notice();
    for (height, notice) in [(620, ""), (620, "Test notice"), (718, ""), (719, "")] {
        w.window().set_size(slint::PhysicalSize::new(880, height));
        w.set_notice(notice.into());
        let frame = shots::snapshot(w).unwrap();
        assert_eq!((frame.width(), frame.height()), (880, height));
        let wheel = WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(230., 405.),
            delta_x: 0.,
            delta_y: -220.,
        };
        assert_eq!(
            w.window().dispatch_event_with_result(wheel).unwrap(),
            WindowEventDispatchResult::Rejected,
            "scan checklist scrolled at 880 × {height} with notice {notice:?}"
        );
    }
    w.set_notice(previous);
    w.window().set_size(shots::CAPTURE_SIZE);
}

/// Make Room cannot select these locations. The user can still expand either
/// group, choose one item and see exactly what will be deleted.
fn check_developer_review(w: &MainWindow, app: &App) {
    let data = w.global::<CleanupData>();
    let original = data.get_selected_count();
    let generation = app.cleanup.borrow().generation();
    for group in [
        "Developer caches",
        "Project build files",
        "AI models",
        "Your rules",
    ] {
        let header = data
            .get_rows()
            .iter()
            .find(|r| r.title == t(group))
            .unwrap();
        assert!(header.caution && !header.checked && !header.inspect_only && !header.partial);
        data.invoke_expand(header.group_id);
        let item = data
            .get_rows()
            .row_data(header.group_id as usize + 1)
            .unwrap();
        assert_eq!(item.group_id, header.group_id);
        assert!(item.item_id >= 0 && !item.checked && !item.inspect_only);
        let id = item.item_id as usize;
        assert!(!app.cleanup.borrow_mut().apply_plan(w, generation, &[id]));
        assert_eq!(data.get_selected_count(), original);
        data.invoke_toggle(header.group_id, item.item_id);
        assert_eq!(data.get_selected_count(), original + 1);
        data.invoke_review_selection();
        let review = data
            .get_review()
            .iter()
            .find(|r| r.title == item.title)
            .unwrap();
        assert_eq!(review.operation, t("Permanently delete"));
        // The path alone, so that it isn't cut off for the sake of the note.
        assert!(item.detail.starts_with(review.detail.as_str()));
        assert_eq!(
            review.detail,
            app.cleanup.borrow().all()[id]
                .rule
                .path
                .to_string_lossy()
                .as_ref()
        );
        data.invoke_dismiss();
        data.invoke_toggle(header.group_id, item.item_id);
        data.invoke_expand(header.group_id);
        assert_eq!(data.get_selected_count(), original);
    }
    data.set_offset(0.);
}

fn wait_for_report(app: &App, w: &MainWindow) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while w.global::<ReportsData>().get_working() || w.global::<ReportsData>().get_filtering() {
        assert!(
            std::time::Instant::now() < deadline,
            "report worker did not finish"
        );
        app.reports.borrow_mut().tick(w);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

// A saved map is indexed off the UI thread before it replaces the view.
fn wait_for_map(app: &App, w: &MainWindow) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while w.global::<MapData>().get_opening() {
        assert!(
            std::time::Instant::now() < deadline,
            "saved map was not indexed"
        );
        app.map.borrow_mut().tick(w, &app.history);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

/// The three prices on the costs page.
enum Price {
    Here,
    Other,
    Cloud,
}

impl Price {
    fn set(&self, data: &CostData, text: &str) {
        match self {
            Self::Here => data.set_here(text.into()),
            Self::Other => data.set_other(text.into()),
            Self::Cloud => data.set_cloud(text.into()),
        }
    }
}

fn check() {
    shots::install().unwrap();
    let w = MainWindow::new().unwrap();
    w.window().set_size(shots::CAPTURE_SIZE);
    let mut app = App::new(true, false, Settings::default(), None, false);
    let rx = app.bind(&w);
    let render = || {
        let pixels = shots::snapshot(&w).unwrap();
        assert_eq!(
            slint::PhysicalSize::new(pixels.width(), pixels.height()),
            shots::CAPTURE_SIZE
        );
        let frame = pixels.as_slice();
        assert!(
            frame.iter().any(|p| p.a == 255 && *p != frame[0]),
            "page {} rendered a blank or transparent frame",
            w.get_page()
        );
    };
    let dispatch = |app: &mut App| {
        for event in rx.try_iter() {
            app.event(&w, event).unwrap();
        }
        app.tick(&w);
    };
    let finish = |app: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(15);
        while app.job.is_some() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(30));
            dispatch(app);
        }
    };
    app.page(&w, HOME);
    w.show().unwrap();
    check_fresh_settings(&w, &app);
    let home = w.global::<Drives>();
    assert_eq!(home.get_lifetime().as_str(), "0 B");
    jobs::check_fast_scan(&w);
    render();
    // Navigating home leaves the selected drive alone. Opening its history
    // control chooses the system drive and the same time range as the summary.
    w.invoke_tool(REWIND);
    dispatch(&mut app);
    let timeline = w.global::<TimelineData>();
    timeline.invoke_action("drive".into(), 1);
    timeline.invoke_action("range".into(), 7);
    assert_eq!(timeline.get_drive(), 1);
    w.invoke_navigate(HOME);
    dispatch(&mut app);
    render();
    assert_eq!(app.history.borrow().drive(), "D:");
    let position = slint::LogicalPosition::new(832., 386.);
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        w.window().dispatch_event(event);
    }
    dispatch(&mut app);
    assert_eq!((w.get_page(), w.get_section()), (INSIGHTS, REWIND));
    assert_eq!((timeline.get_drive(), timeline.get_days()), (0, 30));
    w.invoke_navigate(HOME);
    dispatch(&mut app);
    render();
    let position = slint::LogicalPosition::new(258., 665.);
    let button = PointerEventButton::Left;
    w.window()
        .dispatch_event(WindowEvent::PointerMoved { position });
    for event in [
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        assert_eq!(
            w.window().dispatch_event_with_result(event).unwrap(),
            WindowEventDispatchResult::Accepted,
            "the scan button did not consume the pointer event"
        );
    }
    dispatch(&mut app);
    assert_eq!(w.get_page(), PROGRESS);
    w.global::<ProgressData>().invoke_view_results();
    dispatch(&mut app);
    assert_eq!(w.get_page(), PROGRESS);
    assert!(!w.get_scanned());
    w.global::<ProgressData>().invoke_cancel();
    dispatch(&mut app);
    finish(&mut app);
    assert!(!w.get_scanned());
    assert_eq!(w.get_page(), HOME);
    let scan_start = Instant::now();
    w.global::<Drives>().invoke_scan();
    dispatch(&mut app);
    let progress = w.global::<ProgressData>();
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut saw_partial = false;
    let mut last_fraction = 0.;
    while !progress.get_complete() {
        assert_eq!(w.get_page(), PROGRESS);
        assert!(w.get_busy() && !w.get_scanned());
        let fraction = progress.get_fraction();
        assert!(fraction >= last_fraction);
        last_fraction = fraction;
        if !saw_partial
            && fraction > 0.
            && fraction < 1.
            && progress.get_rows().iter().any(|r| r.active)
        {
            render();
            saw_partial = true;
        }
        assert!(Instant::now() < deadline && app.job.is_some());
        std::thread::sleep(Duration::from_millis(20));
        dispatch(&mut app);
    }
    assert!(
        saw_partial,
        "the user must see a real intermediate scan update"
    );
    assert!(scan_start.elapsed() >= Duration::from_secs(5));
    assert!(!w.global::<MapData>().get_ready());
    assert!(!w.global::<ReportsData>().get_has_map());
    assert!(w.global::<ReportsData>().get_has_cleanup());
    assert!(!w.get_busy() && w.get_scanned() && app.job.is_none());
    assert_eq!(w.get_page(), PROGRESS);
    assert_eq!(progress.get_fraction(), 1.);
    // Eight categories on either side.
    assert_eq!(progress.get_rows().row_count(), 16);
    assert!(progress.get_rows().iter().all(|r| r.done && !r.active));
    check_scan_fits(&w);
    let total: u64 = crate::Core::demo::findings().iter().map(|r| r.bytes).sum();
    assert_eq!(progress.get_amount().as_str(), format_bytes(total));
    render();
    // Keep pumping the real event loop past the old three-second deadline.
    let caption = progress.get_caption();
    let hold_until = Instant::now() + Duration::from_millis(4100);
    while Instant::now() < hold_until {
        std::thread::sleep(Duration::from_millis(80));
        slint::platform::update_timers_and_animations();
        dispatch(&mut app);
        assert_eq!(w.get_page(), PROGRESS);
        assert!(progress.get_complete() && app.job.is_none());
        assert_eq!(progress.get_caption(), caption);
    }
    render();
    // Click the rendered View Results button to open the cleanup review.
    let position = slint::LogicalPosition::new(590., 706.);
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        w.window().dispatch_event(event);
    }
    dispatch(&mut app);
    assert!(app.job.is_none() && w.get_scanned());
    assert_eq!(w.get_page(), RESULTS);
    check_developer_review(&w, &app);
    render();
    let click = |x, y| {
        // Let Slint finish laying out the overlay and its focus target.
        render();
        render();
        let position = slint::LogicalPosition::new(x, y);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            w.window().dispatch_event(event);
        }
    };
    let press = |key: slint::platform::Key| {
        let text = slint::SharedString::from(key);
        for event in [
            WindowEvent::KeyPressed { text: text.clone() },
            WindowEvent::KeyReleased { text },
        ] {
            w.window().dispatch_event(event);
        }
    };
    // Switch through all tools in the same simulated session. Browsing reports,
    // monitoring and scenario planning must never trigger a cleanup.
    for section in REWIND..=COMPARE {
        w.invoke_tool(section);
        dispatch(&mut app);
        assert_eq!((w.get_page(), w.get_section()), (INSIGHTS, section));
        render();
        assert!(app.job.is_none());
        assert!(!w.global::<CleanupData>().get_confirming());
        if section == REWIND {
            let timeline = w.global::<TimelineData>();
            assert!(timeline.get_points().row_count() > 1);
            assert_eq!(timeline.get_ticks().row_data(0).unwrap(), "0");
            assert_eq!(timeline.get_points().row_data(0).unwrap().level, 0.);
            assert!(
                timeline
                    .get_points()
                    .iter()
                    .all(|p| (0.0..=1.0).contains(&p.level))
            );
            assert!(timeline.get_points().iter().any(|p| p.loss && p.level > 0.));
            timeline.invoke_action("inspect".into(), 0);
            assert!(!timeline.get_trail().is_empty());
            let users = timeline
                .get_rows()
                .iter()
                .position(|row| row.label == "Users" && row.expandable)
                .unwrap();
            timeline.invoke_action("children".into(), users as i32);
            assert!(timeline.get_inside_folder());
            assert_eq!(timeline.get_rows().row_data(0).unwrap().label, "Demo");
            timeline.invoke_action("children".into(), 0);
            assert!(
                timeline
                    .get_rows()
                    .iter()
                    .any(|r| r.label == "Projects" && r.expandable)
            );
            timeline.invoke_action("parent".into(), 0);
            timeline.invoke_action("parent".into(), 0);
            assert!(!timeline.get_inside_folder());
            timeline.invoke_action("range".into(), 7);
            timeline.invoke_action("seek".into(), 0);
            assert_eq!(timeline.get_cursor(), 0);
            timeline.invoke_action("step".into(), 1);
            assert_eq!(timeline.get_cursor(), 1);
            timeline.invoke_action("range".into(), 30);
        }
        if section == HEALTH {
            let data = w.global::<TimelineData>();
            assert!(data.get_has_health());
            // The SSD with Windows on it comes first, and the hard disk is on
            // the second tab.
            assert_eq!((data.get_kinds().row_count(), data.get_kind()), (2, 0));
            assert_eq!(data.get_devices().row_count(), 1);
            assert_eq!(data.get_write_totals().row_count(), 3);
            assert_eq!((data.get_verdict_level(), data.get_disk()), (1, false));
            assert_eq!(data.get_facts().row_data(0).unwrap().result, "41 °C");
            assert_eq!(data.get_tbw(), 600);
            data.invoke_action("rating".into(), 1600);
            assert_eq!(data.get_tbw(), 1600);
            click(388., 167.);
            assert_eq!((data.get_kind(), data.get_disk()), (1, true));
            assert_eq!(
                data.get_devices().row_data(0).unwrap(),
                "D:   ·   Hard Disk"
            );
            assert_eq!((data.get_verdict_level(), data.get_tbw()), (2, 0));
            let replaced = data.get_sectors().row_data(0).unwrap();
            assert_eq!((replaced.result.as_str(), replaced.warm), ("8", true));
            click(255., 167.);
            assert_eq!((data.get_kind(), data.get_tbw()), (0, 1600));
        }
        if section == GOAL {
            let plan = w.global::<PlannerData>();
            assert!(plan.get_scanned());
            plan.invoke_change("goal".into(), 15);
            plan.invoke_change("suggest".into(), 0);
            assert!(plan.get_can_review());
            assert!(plan.get_candidates().row_count() > 0);
            // The box shows what is planned, whether it was clicked itself
            // or the rest of its row.
            let first = || {
                let picture = shots::snapshot(&w).unwrap();
                let rows = picture.as_slice().chunks_exact(picture.width() as usize);
                let look: Vec<_> = rows
                    .skip(322)
                    .take(26)
                    .map(|r| r[386..420].to_vec())
                    .collect();
                (plan.get_candidates().row_data(0).unwrap().picked, look)
            };
            let planned = first();
            assert!(planned.0);
            click(403., 335.);
            let left_out = first();
            assert!(!left_out.0 && left_out.1 != planned.1);
            click(600., 335.);
            assert!(first() == planned);
        }
        if section == SIMULATE {
            let plan = w.global::<PlannerData>();
            assert_eq!(plan.get_drives().row_count(), 2);
            plan.invoke_change("transfer".into(), 999);
            assert!(plan.get_warning());
            plan.invoke_change("reset".into(), 0);
            assert_eq!(plan.get_transfer(), 0);
        }
        if section == APPS {
            let f = w.global::<FootprintData>();
            assert!(f.get_apps().row_count() > 1);
            f.invoke_filter("Steam".into());
            assert!(f.get_apps().row_count() > 0);
            f.invoke_choose(0);
            assert!(f.get_parts().row_count() > 0);
            assert_eq!(f.get_warning().as_str(), "Skipped Entries  3");
            click(1080., 759.);
            assert!(f.get_show_issues());
            assert_eq!(f.get_issues().row_count(), 3);
            assert!(
                f.get_issues()
                    .row_data(0)
                    .unwrap()
                    .reason
                    .contains("Windows Error 5")
            );
            click(165., 405.);
            assert_eq!(f.get_issue_index(), 1);
            f.invoke_inspect("32".into());
            assert_eq!(f.get_issue_index(), 0);
            assert_eq!(f.get_issues().row_count(), 1);
            assert!(
                f.get_issues()
                    .row_data(0)
                    .unwrap()
                    .reason
                    .contains("Windows Error 32")
            );
            f.invoke_inspect("no such app or location".into());
            assert_eq!(f.get_issues().row_count(), 0);
            render();
            f.invoke_inspect("STUDIO".into());
            assert_eq!(f.get_issues().row_count(), 1);
            click(1090., 170.);
            assert!(!f.get_show_issues());
            assert_eq!(f.get_query().as_str(), "Steam");
            f.invoke_filter("".into());
            f.invoke_choose(0);
            // Escape closes the location, also after Tab. Nothing behind it
            // can be reached.
            click(800., 355.);
            assert!(f.get_path().contains("Northwind"));
            click(568., 34.);
            assert!(f.get_path().is_empty() && w.get_page() == INSIGHTS);
            click(800., 355.);
            render();
            press(slint::platform::Key::Tab);
            press(slint::platform::Key::Escape);
            dispatch(&mut app);
            assert!(f.get_path().is_empty());
            // Two apps are marked, and uninstalled in one go.
            render();
            click(55., 326.);
            click(55., 382.);
            assert_eq!((f.get_marks(), f.get_uninstall_stage()), (2, 0));
            render();
            click(990., 177.);
            assert_eq!(
                (f.get_uninstall_stage(), f.get_targets().row_count()),
                (1, 2)
            );
            assert_eq!(f.get_app_name(), "Northwind Valley, Studio Canvas");
            assert_eq!(f.get_current_app(), "");
            render();
            click(1091., 739.);
            assert_eq!(
                (f.get_uninstall_stage(), f.get_leftovers().row_count()),
                (3, 6)
            );
            assert_eq!(f.get_leftover_size(), "");
            render();
            click(66., 286.);
            assert_eq!(f.get_leftover_size(), "645.0 MiB");
            f.invoke_uninstall(-1);
            render();
            // The marks stay until they are cleared.
            assert_eq!((f.get_marks(), f.get_uninstall_stage()), (2, 0));
            click(845., 177.);
            assert_eq!(f.get_marks(), 0);
            assert!(f.get_apps().iter().all(|app| !app.marked));
            // Without marks, it is the app on display.
            f.invoke_uninstall(0);
            assert_eq!(f.get_current_app(), "Northwind Valley");
            f.invoke_uninstall(-1);
        }
        if section == MONITOR {
            let a = w.global::<ActivityData>();
            assert!(!a.get_monitoring() && !a.get_tracking());
            let deadline = Instant::now() + Duration::from_secs(5);
            a.invoke_primary_action(section);
            while !a.get_has_data() {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
                dispatch(&mut app);
            }
            assert!(a.get_monitoring() && a.get_partial());
            assert!(a.get_arrows() && !a.get_folders().row_data(0).unwrap().partial);
            click(1080., 760.);
            assert!(a.get_show_issues());
            assert_eq!(a.get_issues().row_count(), 3);
            click(300., 248.);
            assert_eq!(a.get_issue_scope(), 1);
            assert_eq!(a.get_issues().row_count(), 2);
            a.invoke_issue_filter(1, "3048".into());
            let page = a.get_issues();
            assert_eq!(page.row_count(), 1);
            assert!(page.row_data(0).unwrap().reason.contains("Windows Error 5"));
            a.invoke_issue_filter(1, Default::default());
            click(490., 248.);
            assert_eq!(a.get_issue_scope(), 2);
            assert_eq!(a.get_issues().row_count(), 1);
            assert!(
                a.get_issues()
                    .row_data(0)
                    .unwrap()
                    .location
                    .contains("Cache")
            );
            click(1080., 170.);
            assert!(!a.get_show_issues() && a.get_monitoring());
            click(900., 460.);
            assert!(a.get_show_issues() && a.get_issue_scope() == 3);
            click(130., 248.);
            assert_eq!(a.get_issues().row_count(), 3);
            w.invoke_escape();
            dispatch(&mut app);
            assert!(!a.get_show_issues());
            a.invoke_primary_action(section);
            assert!(!a.get_monitoring() && a.get_has_data());
            render();
        }
    }
    // The menu is in alphabetical order, and each name opens its own tool.
    let names: Vec<_> = w.get_tool_names().iter().collect();
    assert_eq!(
        names,
        [
            "Apps",
            "Compare",
            "Drive Health",
            "Duplicates",
            "Forecast",
            "Installs",
            "Live Activity",
            "Make Room",
            "Regrowth",
            "Rewind",
            "Simulator"
        ]
    );
    let mut opened = Vec::new();
    for x in (35..1150).step_by(11) {
        click(x as f32, 108.);
        dispatch(&mut app);
        if opened.last() != Some(&w.get_section()) {
            opened.push(w.get_section());
        }
    }
    assert_eq!(
        opened,
        [
            APPS, COMPARE, HEALTH, DUPLICATES, FORECAST, INSTALL, MONITOR, GOAL, REGROWTH, REWIND,
            SIMULATE
        ]
    );
    check_compare(&w, &mut app, &click, &dispatch);
    check_system(&w, &mut app, &click, &dispatch);
    // Only an explicit Start Tracking on the visible page can use the picked
    // installer. Neither a display path nor the obsolete launch callback can.
    w.invoke_tool(INSTALL);
    dispatch(&mut app);
    let a = w.global::<ActivityData>();
    let settle = |app: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(6);
        while a.get_installer_busy() || a.get_tracking() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
            dispatch(app);
        }
    };
    a.set_installer_path("untrusted.exe".into());
    a.invoke_primary_action(INSTALL);
    assert!(!a.get_tracking());
    a.invoke_installer_action("choose".into());
    a.invoke_primary_action(INSTALL);
    assert!(!a.get_tracking());
    settle(&mut app);
    assert!(a.get_installer_path().ends_with("Studio-Setup.exe"));
    assert_eq!(a.get_label(), "Studio-Setup");
    a.invoke_installer_action("clear".into());
    assert!(a.get_installer_path().is_empty() && a.get_label().is_empty());
    a.set_label("Studio".into());
    a.invoke_installer_action("choose".into());
    settle(&mut app);
    assert_eq!(a.get_label(), "Studio");
    a.invoke_installer_action("run".into());
    assert!(!a.get_tracking());
    w.invoke_navigate(HOME);
    dispatch(&mut app);
    a.invoke_primary_action(INSTALL);
    assert!(!a.get_tracking());
    w.invoke_tool(INSTALL);
    dispatch(&mut app);
    a.invoke_primary_action(INSTALL);
    assert_eq!(a.get_step(), 1);
    a.invoke_primary_action(INSTALL);
    a.invoke_installer_action("clear".into());
    assert!(!a.get_installer_path().is_empty());
    let deadline = Instant::now() + Duration::from_secs(5);
    while a.get_step() == 1 {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
        dispatch(&mut app);
    }
    assert_eq!(a.get_step(), 2);
    render();
    a.invoke_primary_action(INSTALL);
    assert!(a.get_tracking());
    w.invoke_navigate(HOME);
    dispatch(&mut app);
    settle(&mut app);
    w.invoke_tool(INSTALL);
    dispatch(&mut app);
    assert!(a.get_has_data() && a.get_context().contains("Studio"));
    assert!(a.get_arrows() && !a.get_folders().row_data(0).unwrap().partial);
    assert_eq!(a.get_history_count(), 1);
    assert!(!a.get_tracking() && a.get_installer_path().is_empty());
    assert!(
        !a.get_folders()
            .row_data(2)
            .unwrap()
            .detail
            .contains("0 uncertain")
    );
    click(235., 167.);
    assert!(a.get_show_issues() && a.get_issue_scope() == 0);
    assert_eq!(a.get_issues().row_count(), 4);
    click(1080., 170.);
    click(900., 587.);
    assert!(a.get_show_issues() && a.get_issue_scope() == 3);
    assert_eq!(a.get_issues().row_count(), 1);
    let issue = a.get_issues().row_data(0).unwrap();
    assert!(issue.location.contains("Profiles") && issue.reason.contains("Windows Error 5"));
    assert!(issue.detail.contains("0 B") && issue.detail.contains("3"));
    click(1080., 170.);
    assert!(!a.get_show_issues());
    render();
    a.invoke_installer_action("choose".into());
    settle(&mut app);
    a.invoke_primary_action(INSTALL);
    a.invoke_secondary_action(INSTALL);
    assert!(!a.get_tracking() && a.get_installer_path().is_empty());
    assert_eq!(a.get_history_count(), 1);

    // Duplicates: only the reviewed copies reach the job, and one always stays.
    w.invoke_tool(DUPLICATES);
    dispatch(&mut app);
    let d = w.global::<DuplicateData>();
    let settle = |app: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(6);
        while d.get_busy() || d.get_picking() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
            dispatch(app);
        }
    };
    assert!(!d.get_ready() && d.get_rows().row_count() == 0);
    assert_eq!(d.get_places().row_count(), 4);
    d.set_place(1);
    d.invoke_options();
    d.invoke_search();
    assert!(d.get_busy());
    d.invoke_cancel();
    settle(&mut app);
    assert!(!d.get_ready() && d.get_rows().row_count() == 0);
    assert_eq!(d.get_warning(), "Search cancelled.");
    d.invoke_search();
    settle(&mut app);
    assert!(d.get_ready() && d.get_warning().is_empty() && !d.get_any());
    let total = d.get_rows().row_count();
    let copy = |row: usize| d.get_rows().row_data(row).unwrap();
    assert!(copy(0).heading && !copy(1).heading && copy(4).heading);
    click(401., 325.);
    click(700., 373.);
    assert!(copy(1).picked && copy(2).picked);
    assert!(!copy(3).picked && !copy(3).enabled);
    click(401., 421.);
    assert!(!copy(3).picked);
    assert_eq!(d.get_selected(), "2 files   ·   13.0 GiB");
    // In dark mode, the handle of a scroll bar is drawn over Slint's own, in a
    // colour that can be seen. It can still be pulled, and goes with the list.
    let handle = || {
        let picture = shots::snapshot(&w).unwrap();
        let column = picture.as_slice().iter().skip(1141);
        let column = column.step_by(picture.width() as usize).enumerate();
        let seen: Vec<_> = column
            .filter(|(y, p)| (260..720).contains(y) && (p.r, p.g, p.b) == (90, 118, 117))
            .map(|(y, _)| y)
            .collect();
        (seen.first().copied().unwrap_or(0), seen.len())
    };
    let pull = |from: f32, to: f32| {
        let at = |y| slint::LogicalPosition::new(1141., y);
        for event in [
            WindowEvent::PointerMoved { position: at(from) },
            WindowEvent::PointerPressed {
                position: at(from),
                button,
            },
            WindowEvent::PointerMoved { position: at(to) },
            WindowEvent::PointerReleased {
                position: at(to),
                button,
            },
        ] {
            w.window().dispatch_event(event);
        }
        handle()
    };
    assert_eq!(handle(), (0, 0));
    w.global::<Ui>().invoke_apply_theme(1);
    let (top, length) = handle();
    assert!(top.abs_diff(275) < 3 && length > 150, "{top} {length}");
    let (lower, same) = pull(300., 360.);
    assert!(lower.abs_diff(top + 60) < 4 && same.abs_diff(length) < 4);
    assert!(pull(360., 300.).0.abs_diff(top) < 4);
    w.global::<Ui>().invoke_apply_theme(0);
    // Without a review, nothing can be accepted.
    d.invoke_accept();
    assert!(rx.try_recv().is_err());
    click(1057., 753.);
    assert!(d.get_confirming());
    assert_eq!(d.get_review().row_count(), 2);
    w.invoke_navigate(HOME);
    dispatch(&mut app);
    assert_eq!(w.get_page(), INSIGHTS);
    w.invoke_escape();
    dispatch(&mut app);
    assert!(!d.get_confirming() && app.job.is_none() && copy(1).picked);
    let going = [copy(1).detail, copy(2).detail];
    let generation = app.duplicates.borrow().generation();
    d.invoke_review_selection();
    d.invoke_accept();
    assert!(!d.get_confirming());
    dispatch(&mut app);
    assert!(app.job.is_some());
    finish(&mut app);
    assert!(progress.get_complete() && progress.get_cleaning());
    // An answer that comes twice finds another list.
    assert_ne!(app.duplicates.borrow().generation(), generation);
    progress.invoke_view_results();
    dispatch(&mut app);
    assert_eq!(w.get_page(), DONE);
    let receipt = w.global::<DoneData>();
    assert!(receipt.get_recycled_only() && !receipt.get_has_skips());
    assert_eq!(receipt.get_recycled_amount(), "13.0 GiB");
    assert_eq!(receipt.get_amount(), "0 B");
    render();
    w.invoke_tool(DUPLICATES);
    dispatch(&mut app);
    render();
    // One copy is left of that file, so its whole group is gone.
    assert_eq!(d.get_rows().row_count(), total - 4);
    assert!(!d.get_any());
    assert!(
        d.get_rows()
            .iter()
            .all(|row| row.title != "Archive.zip" || !going.contains(&row.detail))
    );
    // Identical folders are one row each, and go with everything in them.
    let folders = d
        .get_rows()
        .iter()
        .position(|row| row.title.starts_with("2 identical folders"));
    let folders = folders.unwrap();
    assert!(copy(folders).title.contains("412 files"));
    assert_eq!(copy(folders + 1).title, "Holiday 2024");
    d.invoke_toggle(copy(folders + 1).group, 1);
    assert_eq!(d.get_selected(), "412 files   ·   8.3 GiB");
    d.invoke_review_selection();
    let row = d.get_review().row_data(0).unwrap();
    assert_eq!(row.detail, r"D:\Backups   ·   412 files");
    d.invoke_dismiss();
    d.invoke_clear();
    // Samples can be enough for the search, and copies can become hard links.
    // Then one stays on every drive.
    click(50., 434.);
    assert!(d.get_samples() && !d.get_ready());
    d.invoke_search();
    settle(&mut app);
    assert!(d.get_ready() && d.get_rows().row_count() == total);
    assert!(copy(0).title.starts_with("3 probable copies"));
    assert!(
        d.get_rows()
            .iter()
            .any(|row| row.title.starts_with("2 copies"))
    );
    d.invoke_extras();
    assert!(copy(3).picked && copy(3).note.ends_with("Recycle Bin"));
    d.invoke_act(1);
    assert!(!copy(3).picked && !copy(3).enabled && copy(3).note.ends_with("Other Drive"));
    assert!(copy(2).picked && copy(2).note.ends_with("Hard Link"));
    assert_eq!(d.get_selected(), "5 files   ·   12.0 GiB");
    render();
    click(1057., 753.);
    assert!(d.get_confirming() && d.get_action() == 1);
    assert_eq!(d.get_review().row_count(), 5);
    render();
    d.invoke_accept();
    dispatch(&mut app);
    assert!(app.job.is_some());
    finish(&mut app);
    assert_eq!(progress.get_completion_title(), "Copies Replaced");
    progress.invoke_view_results();
    dispatch(&mut app);
    assert_eq!((w.get_page(), receipt.get_task()), (DONE, 3));
    assert_eq!(receipt.get_repacked_amount(), "12.0 GiB");
    assert_eq!(receipt.get_repacked_files(), "5");
    assert!(receipt.get_space_title().ends_with("C:"));
    render();
    w.invoke_tool(DUPLICATES);
    dispatch(&mut app);
    // What has several names now stays, beside its copy on the other drive.
    assert_eq!(d.get_rows().row_count(), 9);
    // Folders can't become links, so they are only listed for the other action.
    d.invoke_act(0);
    assert_eq!(d.get_rows().row_count(), 12);
    let archive = d
        .get_rows()
        .iter()
        .position(|row| row.title == "Archive.zip")
        .unwrap();
    assert!(!copy(archive).enabled && copy(archive).note.ends_with("Stays"));
    assert!(copy(archive + 1).enabled);
    d.invoke_toggle_samples();
    app.demo_space = DEMO_SPACE;
    // The demo's folder has no two equal files.
    d.invoke_choose_folder();
    settle(&mut app);
    assert_eq!(d.get_place(), 4);
    assert!(!d.get_ready());
    d.invoke_search();
    settle(&mut app);
    assert!(d.get_ready() && d.get_rows().row_count() == 0);
    render();
    app.findings(&w, crate::Core::demo::findings());

    // Make Room can also compress. Only folders that the search found, and
    // that this window may change, can be chosen.
    w.invoke_tool(GOAL);
    dispatch(&mut app);
    let plan = w.global::<PlannerData>();
    let c = w.global::<CompactData>();
    let settle = |app: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(6);
        while c.get_busy() || c.get_picking() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
            dispatch(app);
        }
    };
    let place = |row: usize| c.get_places().row_data(row).unwrap();
    click(335., 169.);
    assert_eq!(plan.get_mode(), 1);
    assert!(!c.get_searched() && c.get_places().row_count() == 0);
    assert_eq!(plan.get_selected(), "0 B");
    assert!(plan.get_warning() && !c.get_can_review());
    c.invoke_accept();
    c.invoke_review_selection();
    assert!(!c.get_confirming() && rx.try_recv().is_err());
    click(189., 497.);
    assert!(c.get_busy());
    c.invoke_cancel();
    settle(&mut app);
    assert!(!c.get_searched() && c.get_warning() == "Search cancelled.");
    // Another drive stops the search, and shows nothing of it.
    c.invoke_find();
    plan.invoke_change("drive".into(), 1);
    assert!(c.get_busy() && c.get_stopping());
    settle(&mut app);
    assert!(!c.get_searched() && c.get_places().row_count() == 0);
    assert!(c.get_warning().is_empty());
    plan.invoke_change("drive".into(), 0);
    c.invoke_find();
    settle(&mut app);
    assert!(c.get_searched() && c.get_warning().is_empty());
    assert_eq!(c.get_places().row_count(), 5);
    assert!(place(0).enabled && place(1).packed && place(2).locked);
    c.invoke_pick(1);
    c.invoke_pick(2);
    assert!(!c.get_can_review());
    click(800., 352.);
    assert!(place(0).picked && c.get_can_review());
    assert_eq!(plan.get_selected(), "4.3 GiB");
    assert!(!plan.get_warning());
    render();
    // Another method frees another amount in the same folders.
    let names: Vec<_> = c.get_methods().iter().collect();
    assert_eq!(names, ["LZNT1", "XPRESS4K", "XPRESS8K", "XPRESS16K", "LZX"]);
    let about = c.get_note();
    for (method, amount) in [(0, "2.3 GiB"), (4, "5.5 GiB"), (3, "4.3 GiB")] {
        c.invoke_choose_method(method);
        assert_eq!(c.get_method(), method);
        assert!(place(0).picked && c.get_can_review());
        assert_eq!(
            (plan.get_selected(), place(0).amount),
            (amount.into(), amount.into())
        );
        assert_eq!(c.get_note() == about, method == 3);
        render();
    }
    click(1060., 753.);
    assert!(c.get_confirming() && !c.get_undoing());
    assert_eq!(c.get_review().row_count(), 1);
    w.invoke_navigate(HOME);
    dispatch(&mut app);
    assert_eq!(w.get_page(), INSIGHTS);
    w.invoke_escape();
    dispatch(&mut app);
    assert!(!c.get_confirming() && app.job.is_none() && place(0).picked);
    for (undo, heading, before, after) in [
        (false, "Compression Complete", "14.0 GiB", "18.3 GiB"),
        (true, "Decompression Complete", "18.3 GiB", "14.0 GiB"),
    ] {
        let row = c
            .get_places()
            .iter()
            .position(|p| p.name == "Example")
            .unwrap();
        assert_eq!(place(row).packed, undo);
        if undo {
            c.invoke_undo(row as i32);
        } else {
            c.invoke_review_selection();
        }
        assert_eq!(c.get_undoing(), undo);
        render();
        c.invoke_accept();
        dispatch(&mut app);
        assert!(app.job.is_some() && !c.get_confirming());
        finish(&mut app);
        assert_eq!(progress.get_completion_title(), heading);
        progress.invoke_view_results();
        dispatch(&mut app);
        let receipt = w.global::<DoneData>();
        assert_eq!(w.get_page(), DONE);
        assert_eq!(receipt.get_task(), if undo { 2 } else { 1 });
        assert_eq!(receipt.get_repacked_amount(), "4.3 GiB");
        assert_eq!(receipt.get_heading(), heading);
        assert!(receipt.get_space_title().ends_with("C:"));
        assert!(receipt.get_before().starts_with(before));
        assert!(receipt.get_after().starts_with(after));
        // Nothing was removed, so the last scan still stands.
        assert!(w.get_scanned());
        render();
        w.invoke_tool(GOAL);
        dispatch(&mut app);
        assert!(!c.get_can_review());
    }
    // Each drive has its own folders, and a chosen one is looked into.
    plan.invoke_change("drive".into(), 1);
    assert!(!c.get_searched() && c.get_places().row_count() == 0);
    c.invoke_choose_folder();
    settle(&mut app);
    assert!(c.get_searched());
    let added = c.get_places().iter().find(|p| p.name == "Raw").unwrap();
    assert!(!added.enabled && !added.packed);
    render();
    // A folder on another drive leaves nothing of this one on the list, also
    // when the search is stopped. The drive can be new since the page opened.
    app.planner.borrow_mut().lose_drive(0);
    assert_eq!(plan.get_sources().row_count(), 2);
    app.planner
        .borrow_mut()
        .compact
        .choose(r"C:\Users\Demo\Documents\Survey maps");
    dispatch(&mut app);
    assert_eq!((plan.get_source(), plan.get_sources().row_count()), (0, 2));
    assert!(c.get_busy() && c.get_places().row_count() == 0);
    c.invoke_cancel();
    settle(&mut app);
    assert!(!c.get_searched() && c.get_warning() == "Search cancelled.");
    app.planner.borrow_mut().compact.choose(r"X:\Nowhere");
    dispatch(&mut app);
    assert!(!c.get_busy());
    assert_eq!(w.get_notice(), "Free space is unavailable for this drive.");
    w.set_notice("".into());
    plan.invoke_change("drive".into(), 0);
    plan.invoke_change("mode".into(), 0);

    // The simulator can also compare what old files cost.
    w.invoke_tool(SIMULATE);
    dispatch(&mut app);
    let c = w.global::<CostData>();
    let way = |row: usize| c.get_ways().row_data(row).unwrap();
    assert!(!plan.get_comparing());
    click(403., 167.);
    assert!(plan.get_comparing() && c.get_mapped());
    assert_eq!(c.get_heading(), "Cost over 3 years");
    assert!(
        c.get_summary()
            .contains("files on C: haven’t changed for 1 year.")
    );
    let lowest: Vec<_> = c.get_ways().iter().map(|way| way.lowest).collect();
    assert_eq!(lowest, [false, true, false]);
    assert_eq!((way(0).name, way(2).share), ("Keep them on C:".into(), 1.));
    assert!(way(1).share < way(0).share && way(0).share < 1.);
    assert!(c.get_folders().row_count() > 3);
    render();
    // Cloud storage costs more with every year, and a drive doesn't.
    let before = [way(0).cost, way(2).cost];
    c.set_period(4);
    c.invoke_change();
    assert_eq!(c.get_heading(), "Cost over 10 years");
    assert!(way(0).cost == before[0] && way(2).cost != before[1]);
    // Prices are typed in, and nothing is compared without them.
    for price in [Price::Here, Price::Other, Price::Cloud] {
        price.set(&c, "");
    }
    c.invoke_change();
    assert!(
        c.get_ways()
            .iter()
            .all(|way| way.cost == "—" && !way.lowest)
    );
    assert_eq!(way(2).note, "Type in its price to compare it.");
    click(294., 527.);
    for key in ["1", ",", "5"] {
        let text = slint::SharedString::from(key);
        w.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        w.window().dispatch_event(WindowEvent::KeyReleased { text });
    }
    assert_eq!(c.get_cloud(), "1,5");
    assert!(way(2).cost != "—" && way(2).note.ends_with("each month"));
    // One cost alone isn't the lowest of several.
    assert!(!way(2).lowest);
    Price::Here.set(&c, "200");
    c.invoke_change();
    assert!(way(2).lowest);
    // Older and larger files are fewer, down to none.
    let choices = |age, size| {
        c.set_age(age);
        c.set_size(size);
        c.invoke_change();
        c.get_summary()
    };
    assert_ne!(choices(0, 0), choices(1, 1));
    assert_eq!(choices(4, 3), "No files on C: are this old and this large.");
    assert!(c.get_ways().row_count() == 0 && c.get_folders().row_count() == 0);
    render();
    choices(1, 1);
    plan.invoke_change("drive".into(), 1);
    assert_eq!(way(0).name, "Keep them on D:");
    assert!(c.get_folders().iter().all(|f| f.path.starts_with("D:")));
    // A drive that wasn't scanned yet is scanned in Disk Atlas.
    c.set_mapped(false);
    c.set_ways(Default::default());
    click(764., 525.);
    dispatch(&mut app);
    let atlas = w.global::<MapData>();
    assert_eq!(w.get_page(), MAP);
    let settle = |app: &mut App| {
        let deadline = Instant::now() + Duration::from_secs(15);
        while atlas.get_busy() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
            dispatch(app);
        }
    };
    settle(&mut app);
    assert!(atlas.get_source_root().starts_with("D:"));
    // The page also takes up a scan that ends while it is open.
    app.map.borrow_mut().scan_drive(&w, 'D');
    assert!(atlas.get_busy());
    app.open_tool(&w, SIMULATE);
    assert!(c.get_mapped());
    assert_eq!(way(0).name, "Keep them on D:");
    c.set_ways(Default::default());
    settle(&mut app);
    assert_eq!(way(0).name, "Keep them on D:");
    plan.invoke_change("drive".into(), 0);
    plan.invoke_change("costs".into(), 0);

    // What is marked on the map is reviewed, goes, and is taken off the map.
    w.invoke_navigate(MAP);
    dispatch(&mut app);
    atlas.invoke_scan(0);
    settle(&mut app);
    assert!(atlas.get_source_root().starts_with("C:"));
    let file = |row: usize| atlas.get_files().row_data(row).unwrap();
    let place = |name: &str| {
        atlas
            .get_files()
            .iter()
            .position(|f| f.title == name)
            .unwrap()
    };
    let users = || {
        atlas
            .get_folders()
            .iter()
            .find(|f| f.title == "Users")
            .unwrap()
    };
    assert!(atlas.get_choosing() && atlas.get_marks() == 0);
    let before = users().amount;
    click(805., 285.);
    assert!(file(0).marked && !file(1).marked);
    assert_eq!(atlas.get_marked(), "1 file   ·   10.2 GiB");
    // Windows, programs and the account's own folders stay.
    let program = place("World.dat");
    assert!(!file(program).free);
    atlas.invoke_mark(program as i32);
    atlas.invoke_discard(true, program as i32);
    atlas.invoke_discard(false, users().entry);
    assert!(atlas.get_marks() == 1 && !atlas.get_confirming() && !users().free);
    atlas.invoke_mark(place("Example.pak") as i32);
    render();
    click(880., 752.);
    assert!(atlas.get_confirming() && atlas.get_caution());
    assert_eq!(atlas.get_review().row_count(), 2);
    render();
    // Nothing behind the review can be used, and Escape closes it.
    w.invoke_navigate(HOME);
    dispatch(&mut app);
    assert_eq!(w.get_page(), MAP);
    w.invoke_escape();
    dispatch(&mut app);
    assert!(!atlas.get_confirming() && atlas.get_marks() == 2);
    atlas.invoke_accept();
    assert!(rx.try_recv().is_err());
    let generation = app.map.borrow().generation();
    atlas.invoke_browse(users().entry);
    assert!(!atlas.get_at_root() && atlas.get_marks() == 2);
    let folder = atlas.get_location();
    atlas.invoke_review_marks();
    atlas.invoke_accept();
    dispatch(&mut app);
    assert!(app.job.is_some());
    finish(&mut app);
    progress.invoke_view_results();
    dispatch(&mut app);
    assert_eq!(w.get_page(), DONE);
    let receipt = w.global::<DoneData>();
    assert!(receipt.get_recycled_only() && !receipt.get_has_skips());
    assert_eq!(receipt.get_recycled_amount(), "14.0 GiB");
    // The same folder is open, and nothing is marked on the new map.
    w.invoke_navigate(MAP);
    dispatch(&mut app);
    assert_ne!(app.map.borrow().generation(), generation);
    assert_eq!(atlas.get_location(), folder);
    assert!(atlas.get_marks() == 0 && atlas.get_live() == atlas.get_saved());
    atlas.invoke_browse(-1);
    assert_ne!(users().amount, before);
    assert!(atlas.get_files().iter().all(|f| f.title != "Example.pak"));
    // A folder is taken from its menu, with everything in it.
    let games = atlas
        .get_folders()
        .iter()
        .find(|f| f.title == "Games")
        .unwrap();
    assert!(games.free);
    atlas.invoke_discard(false, games.entry);
    let row = atlas.get_review().row_data(0).unwrap();
    assert!(atlas.get_confirming() && row.title == "Games" && row.detail.contains("files"));
    atlas.invoke_accept();
    dispatch(&mut app);
    finish(&mut app);
    w.invoke_navigate(MAP);
    dispatch(&mut app);
    assert!(atlas.get_folders().iter().all(|f| f.title != "Games"));
    render();
    app.demo_space = DEMO_SPACE;
    app.findings(&w, crate::Core::demo::findings());

    w.invoke_tool(GOAL);
    dispatch(&mut app);
    w.global::<PlannerData>().invoke_review();
    dispatch(&mut app);
    assert_eq!(w.get_page(), RESULTS);
    assert!(app.job.is_none() && !w.global::<CleanupData>().get_confirming());
    assert!(w.global::<CleanupData>().get_selected_count() > 0);
    // Ask to quit after confirmation but before the event loop receives the
    // worker result. Simulate the last tick without stopping this test platform.
    w.global::<CleanupData>().invoke_review_selection();
    w.global::<CleanupData>().invoke_accept();
    dispatch(&mut app);
    assert!(app.job.is_some());
    app.event(&w, Event::Quit).unwrap();
    assert!(app.exit_requested && !app.ready_to_exit());
    app.event(&w, Event::Scan).unwrap();
    // Keep this test event loop running to check the normal receipt.
    app.exit_requested = false;
    finish(&mut app);
    assert_eq!(w.get_page(), PROGRESS);
    assert!(progress.get_complete() && progress.get_cleaning());
    progress.invoke_view_results();
    dispatch(&mut app);
    assert_eq!(w.get_page(), DONE);
    let outcome = w.global::<DoneData>();
    assert!(outcome.get_has_skips() && outcome.get_skip_rows().row_count() > 0);
    assert_eq!(
        outcome.get_skipped().as_str(),
        crate::Core::number(outcome.get_skip_rows().row_count() as u128)
    );
    w.set_notice(Default::default());
    click(755., 256.);
    assert!(outcome.get_show_skips());
    assert_eq!(outcome.get_skip_index(), 0);
    assert!(outcome.get_skip_rows().row_count() > 1);
    click(200., 339.);
    assert_eq!(outcome.get_skip_index(), 1);
    render();
    assert!(
        !outcome
            .get_skip_rows()
            .row_data(0)
            .unwrap()
            .advice
            .is_empty()
    );
    w.invoke_escape();
    dispatch(&mut app);
    assert!(!outcome.get_show_skips());
    assert!(!w.get_scanned());
    // Restore the normal demo defaults to exercise independent manual choices.
    app.findings(&w, crate::Core::demo::findings());
    app.view_results(&w);
    // Exercise the seven-button header with and without room for icons.
    for size in [slint::PhysicalSize::new(880, 620), shots::CAPTURE_SIZE] {
        w.window().set_size(size);
        let frame = shots::snapshot(&w).unwrap();
        assert_eq!(frame.width(), size.width);
        let position = slint::LogicalPosition::new(size.width as f32 - 55., 33.);
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            w.window().dispatch_event(event);
        }
        dispatch(&mut app);
        assert_eq!(w.get_page(), ABOUT);
        w.set_notice(Default::default());
        // Check the rendered marks and the only button in both themes.
        // The page names this licence and the version in full.
        assert_eq!(env!("CARGO_PKG_LICENSE"), "GPL-3.0-only");
        assert_eq!(w.get_version(), env!("CARGO_PKG_VERSION"));
        let licence_requests = Rc::new(std::cell::Cell::new(0));
        let count = licence_requests.clone();
        w.on_open_licence(move || count.set(count.get() + 1));
        let cx = size.width as usize / 2;
        let cy = size.height as usize / 2;
        let press = |dx: f32, dy: f32| {
            let position = slint::LogicalPosition::new(cx as f32 + dx, cy as f32 + dy);
            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
            ] {
                w.window().dispatch_event(event);
            }
        };
        for theme in [1, 0] {
            w.global::<Ui>().invoke_apply_theme(theme);
            let about = shots::snapshot(&w).unwrap();
            let pixels = about.as_slice();
            let stride = size.width as usize;
            // The GPLv3 logo is at the top right, and the AXON Next logo in the
            // last of the three credits.
            let part = |top: usize, height: usize, left: usize, width: usize| {
                let rows = pixels.chunks_exact(stride).skip(top).take(height);
                rows.flat_map(move |row| &row[left..left + width])
            };
            let red = part(cy - 149, 72, cx + 200, 140);
            assert!(
                red.filter(|p| p.r > 155 && p.g < 65 && p.b < 65).count() > 500,
                "missing red GNU GPLv3 logo"
            );
            let wordmark = || part(cy - 4, 94, cx + 57, 282);
            assert!(
                wordmark().any(|p| p.r > 180 && p.g < 85 && p.b < 145),
                "missing AXON Next red lighting"
            );
            assert!(
                wordmark().any(|p| p.g > 170 && p.r < 190 && p.b < 90),
                "missing AXON Next circuit traces"
            );
            licence_requests.set(0);
            // No logo is a button, except Slint's own credit.
            for (dx, dy) in [(270., -113.), (-310., -113.), (-300., 40.), (200., 40.)] {
                press(dx, dy);
                assert_eq!(licence_requests.get(), 0);
                assert_eq!(w.get_page(), ABOUT);
            }
            press(-290., 193.);
            assert_eq!(licence_requests.get(), 1);
            assert_eq!(w.get_page(), ABOUT);
        }
        // Help opens from Settings, on the left of the other buttons.
        w.invoke_navigate(SETTINGS);
        dispatch(&mut app);
        w.set_notice(Default::default());
        let help_requests = Rc::new(std::cell::Cell::new(0));
        let count = help_requests.clone();
        w.on_open_help(move || count.set(count.get() + 1));
        for theme in [1, 0] {
            w.global::<Ui>().invoke_apply_theme(theme);
            let settings = shots::snapshot(&w).unwrap();
            if size == shots::CAPTURE_SIZE {
                // The language list has the outline that cards and buttons have.
                let outline = w.global::<Ui>().get_outline();
                let rows = settings.as_slice().chunks_exact(size.width as usize);
                let edge = rows.skip(450).take(250).map(|row| row[46]).filter(|p| {
                    (p.r, p.g, p.b) == (outline.red(), outline.green(), outline.blue())
                });
                assert!(edge.count() > 20, "missing outline of a drop-down list");
            }
            help_requests.set(0);
            press(cx as f32 - 560., 104. - cy as f32);
            assert_eq!(help_requests.get(), 1);
            assert_eq!(w.get_page(), SETTINGS);
        }
        w.set_notice(Default::default());
        w.invoke_navigate(RESULTS);
        dispatch(&mut app);
        assert_eq!(w.get_page(), RESULTS);
    }
    w.set_notice(Default::default());
    let c = w.global::<CleanupData>();
    let original = c.get_selected_count();
    assert!(original > 0);
    let bin = c
        .get_rows()
        .iter()
        .find(|row| row.title == "Recycle Bin")
        .unwrap();
    assert!(!bin.inspect_only && !bin.checked && !bin.partial && bin.caution);
    let headers = c.get_rows().row_count();
    let group = bin.group_id as usize;
    click(180., 209. + bin.group_id as f32 * 66.);
    assert_eq!(c.get_rows().row_count(), headers + 117);
    let child = c.get_rows().row_data(group + 1).unwrap();
    assert!(child.bin_item && !child.checked && !child.inspect_only && !child.browse);
    assert_eq!(child.detail.as_str(), r"C:\Users\Demo\Videos");
    assert_eq!(c.get_selected_count(), original);
    c.invoke_review_selection();
    assert!(c.get_bin_count().is_empty());
    assert!(!c.get_review().iter().any(|r| r.title == "Recycle Bin"));
    c.invoke_dismiss();
    c.invoke_toggle(bin.group_id, -1);
    assert!(c.get_rows().row_data(group + 1).unwrap().checked);
    assert_eq!(c.get_selected_count(), original + 1);
    render();
    let top = 209. + bin.group_id as f32 * 66. + c.get_offset();
    click(87., top + 66.);
    assert!(!c.get_rows().row_data(group + 1).unwrap().checked);
    assert!(c.get_rows().row_data(group).unwrap().partial);
    assert_eq!(c.get_selected_count(), original + 1);
    c.invoke_review_selection();
    assert_eq!(c.get_bin_count().as_str(), "116");
    assert!(!c.get_review().iter().any(|r| r.title == child.title));
    assert!(c.get_review().iter().any(|r| r.title == "Project archives"));
    c.invoke_dismiss();
    c.invoke_expand(bin.group_id);
    assert_eq!(c.get_rows().row_count(), headers);
    assert!(c.get_rows().row_data(group).unwrap().partial);
    c.invoke_expand(bin.group_id);
    assert!(!c.get_rows().row_data(group + 1).unwrap().checked);
    assert!(c.get_rows().row_data(group + 2).unwrap().checked);
    if group + 1 < headers {
        let after = group + 118;
        let old = c.get_rows().row_data(after).unwrap();
        c.invoke_toggle(old.group_id, -1);
        assert_ne!(c.get_rows().row_data(after).unwrap().checked, old.checked);
        c.invoke_toggle(old.group_id, -1);
    }
    c.invoke_toggle(bin.group_id, -1);
    assert!(c.get_rows().row_data(group + 117).unwrap().checked);
    c.invoke_toggle(bin.group_id, -1);
    assert_eq!(c.get_selected_count(), original);
    c.invoke_expand(bin.group_id);
    c.set_offset(0.);
    // The Recycle Bin uses the same checkbox, review, and single confirmation
    // as every other selectable category. No job can run at selection time.
    click(51., 209. + bin.group_id as f32 * 66.);
    assert_eq!(c.get_selected_count(), original + 1);
    assert!(!c.get_confirming() && app.job.is_none() && rx.try_recv().is_err());
    click(1010., 748.);
    assert!(c.get_confirming());
    assert_eq!(c.get_bin_count().as_str(), "117");
    let review = c.get_review();
    assert_eq!(review.row_count(), original as usize + 1 + 117);
    let first = review.row_data(0).unwrap();
    assert_eq!(first.title.as_str(), "Recycle Bin");
    assert_eq!(first.operation.as_str(), "Delete Selected Items");
    assert!(first.detail.contains("117"));
    assert!(review.iter().any(|r| r.title == t("Discord cache")));
    c.invoke_toggle(bin.group_id, -1);
    assert_eq!(c.get_selected_count(), original + 1);
    click(626., 633.);
    assert!(!c.get_confirming() && c.get_bin_count().is_empty());
    c.invoke_accept();
    dispatch(&mut app);
    assert!(app.job.is_none() && !c.get_confirming());
    assert_eq!(c.get_selected_count(), original + 1);
    c.invoke_toggle(bin.group_id, -1);
    assert_eq!(c.get_selected_count(), original);
    c.invoke_review_selection();
    assert!(c.get_bin_count().is_empty());
    assert!(!c.get_review().iter().any(|r| r.title == "Recycle Bin"));
    w.invoke_escape();
    dispatch(&mut app);
    assert!(!c.get_confirming());
    // A previously queued cleanup from an older scan is ignored.
    let generation = app.cleanup.borrow().generation();
    let old_rows = app.cleanup.borrow().selected();
    app.event(
        &w,
        Event::Clean(
            old_rows,
            w.get_recycle_downloads(),
            false,
            generation.wrapping_sub(1),
        ),
    )
    .unwrap();
    assert!(app.job.is_none());
    c.invoke_toggle(bin.group_id, -1);
    // Exercise both the Windows group and individual locations through the
    // rendered demo. Only the two reviewed locations may reach the demo job.
    let windows = c
        .get_rows()
        .iter()
        .find(|row| row.title == t(cleanup::caption("Windows leftovers").0))
        .unwrap();
    assert!(windows.caution && !windows.inspect_only && !windows.checked && !windows.partial);
    let win = windows.group_id;
    c.invoke_expand(win);
    render();
    c.set_offset(-66. * win as f32);
    render();
    let locations = || {
        c.get_rows()
            .iter()
            .filter(|row| row.group_id == win && row.item_id >= 0)
            .collect::<Vec<_>>()
    };
    assert_eq!(locations().len(), 7);
    assert!(
        locations()
            .iter()
            .all(|row| !row.checked && !row.inspect_only)
    );
    let top = 209. + win as f32 * 66. + c.get_offset();
    click(51., top);
    assert!(locations().iter().all(|row| row.checked));
    click(51., top);
    assert!(locations().iter().all(|row| !row.checked));
    let chosen = ["System crash dump", "Archived error reports"];
    for label in chosen {
        let index = locations()
            .iter()
            .position(|r| r.title == t(label))
            .unwrap();
        let y = top + (index + 1) as f32 * 66.;
        click(87., y);
        assert!(locations()[index].checked);
        click(180., y);
        assert!(!locations()[index].checked);
        click(87., y);
    }
    render();
    assert!(c.get_rows().row_data(win as usize).unwrap().partial);
    assert_eq!(c.get_selected_count(), original + 3);
    assert!(rx.try_recv().is_err() && app.job.is_none());
    c.invoke_review_selection();
    render();
    assert!(c.get_confirming() && c.get_windows_selected());
    for row in locations() {
        let reviewed = c.get_review().iter().find(|item| item.title == row.title);
        assert_eq!(
            reviewed.is_some(),
            chosen.iter().any(|label| row.title == t(label))
        );
        if let Some(item) = reviewed {
            assert_eq!(item.operation, t("Permanently delete"));
        }
    }
    c.invoke_dismiss();
    assert!(!c.get_windows_selected() && rx.try_recv().is_err());
    let expected = c.get_selected_size();
    c.invoke_review_selection();
    click(822., 633.);
    assert!(!c.get_confirming());
    c.invoke_accept();
    let action = rx.try_recv().unwrap();
    let Event::Clean(rows, ..) = &action else {
        panic!("Expected a single cleanup job")
    };
    assert_eq!(rows.len(), original as usize + 3);
    let selected_windows: Vec<_> = rows
        .iter()
        .filter(|row| row.rule.group == "Windows leftovers")
        .map(|row| row.rule.label.as_str())
        .collect();
    assert_eq!(selected_windows.len(), chosen.len());
    assert!(chosen.iter().all(|name| selected_windows.contains(name)));
    assert!(rx.try_recv().is_err());
    let cleanup_start = Instant::now();
    app.event(&w, action).unwrap();
    assert!(app.job.is_some());
    render();
    assert!(progress.get_cleaning() && !progress.get_complete());
    progress.invoke_view_results();
    dispatch(&mut app);
    assert_eq!(w.get_page(), PROGRESS);
    let mut partial = false;
    while app.job.is_some() {
        assert!(cleanup_start.elapsed() < Duration::from_secs(15));
        std::thread::sleep(Duration::from_millis(50));
        dispatch(&mut app);
        if progress.get_fraction() > 0. && progress.get_fraction() < 1. && !partial {
            partial = true;
            render();
        }
    }
    assert!(partial && cleanup_start.elapsed() >= Duration::from_secs(5));
    assert_eq!(w.get_page(), PROGRESS);
    assert!(progress.get_cleaning() && progress.get_complete());
    assert_eq!(progress.get_fraction(), 1.);
    render();
    for _ in 0..40 {
        dispatch(&mut app);
    }
    assert_eq!(w.get_page(), PROGRESS);
    w.set_notice(Default::default());
    click(590., 566.);
    dispatch(&mut app);
    render();
    assert_eq!(w.get_page(), DONE);
    assert!(!outcome.get_has_skips() && outcome.get_skip_rows().row_count() == 0);
    assert!(w.global::<DoneData>().get_simulated());
    assert_eq!(w.global::<DoneData>().get_amount(), expected);
    assert_eq!(home.get_lifetime(), expected);
    assert_eq!(
        home.get_lifetime(),
        w.global::<SettingsData>().get_lifetime()
    );
    assert!(!w.get_scanned());
    w.global::<DoneData>().invoke_preview();
    render();
    w.invoke_navigate(REPORTS);
    dispatch(&mut app);
    let r = w.global::<ReportsData>();
    // Simulate the path returned by Open Report instead of a platform file picker.
    r.set_dialogs(true);
    app.reports.borrow_mut().open_file(
        &w,
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(storage::SAMPLE_NAME),
    );
    wait_for_report(&app, &w);
    r.set_dialogs(false);
    assert_eq!(
        r.get_source().as_str(),
        format!("{}  ·  {}", t("Report file"), storage::SAMPLE_NAME)
    );
    render();
    assert!(r.get_loaded());
    assert!(r.get_plain_view() && r.get_plain_text().contains("ExampleSetup.exe"));
    assert!(!r.get_plain_text().contains("axondoc"));
    let count = r.get_rows().row_count();
    r.invoke_filter("Edge".into());
    render();
    assert_eq!(r.get_rows().row_count(), 1);
    r.invoke_filter("".into());
    render();
    assert_eq!(r.get_rows().row_count(), count);
    // Activate the rendered Drive Mapped card, not just its Rust callback.
    r.invoke_select_tab(1);
    render();
    let report = app.reports.borrow().saved_map().unwrap();
    let recorded = report.space_map.as_ref().unwrap();
    assert_eq!(r.get_mapped_size().as_str(), format_bytes(recorded.bytes));
    assert_eq!(r.get_rows().row_count(), recorded.folders.len());
    r.invoke_select_tab(2);
    render();
    assert_eq!(r.get_rows().row_count(), recorded.largest.len());
    click(980., 289.);
    dispatch(&mut app);
    // The map page opens at once and shows the saved map when it is indexed.
    assert_eq!(w.get_page(), MAP);
    wait_for_map(&app, &w);
    render();
    assert!(!w.global::<MapData>().get_busy());
    assert!(w.global::<MapData>().get_saved());
    // A newer saved map replaces one that is still being indexed, and
    // cancelling an unfinished one keeps the current view.
    let elsewhere = |root: &str| {
        let mut copy = (*report).clone();
        copy.space_map.as_mut().unwrap().root = root.into();
        std::sync::Arc::new(copy)
    };
    let shown = w.global::<MapData>().get_source_root();
    app.map.borrow_mut().show_saved(&w, elsewhere(r"E:\"));
    app.map.borrow_mut().show_saved(&w, report.clone());
    assert!(w.global::<MapData>().get_busy() && w.global::<MapData>().get_opening());
    wait_for_map(&app, &w);
    assert_eq!(w.global::<MapData>().get_source_root(), shown);
    app.map.borrow_mut().show_saved(&w, elsewhere(r"F:\"));
    w.global::<MapData>().invoke_cancel();
    assert!(!w.global::<MapData>().get_busy() && !w.global::<MapData>().get_opening());
    std::thread::sleep(Duration::from_millis(50));
    app.map.borrow_mut().tick(&w, &app.history);
    assert_eq!(w.global::<MapData>().get_source_root(), shown);
    assert!(w.global::<MapData>().get_saved());
    assert!(!w.global::<MapData>().get_live());
    assert!(app.cleanup.borrow().all().is_empty());
    // Saved maps use recorded file names only, even when opened on another computer.
    let saved = w.global::<MapData>();
    let location = saved.get_location();
    let current_text = r.get_plain_text();
    saved.invoke_view_text(0);
    render();
    assert!(saved.get_show_text() && !saved.get_plain_text().is_empty());
    assert!(!saved.get_plain_text().contains("axondoc"));
    saved.invoke_view_text(-1);
    render();
    assert!(!saved.get_show_text() && saved.get_plain_text().is_empty());
    assert_eq!(saved.get_location(), location);
    assert_eq!(r.get_plain_text(), current_text);
    if saved.get_folders().iter().any(|f| f.entry == -1) {
        saved.invoke_file_scope(true);
        assert!(saved.get_direct() && !saved.get_live());
        assert_ne!(saved.get_file_status().as_str(), t("Loading…"));
    }
    // A stale callback cannot close the document while browsing its map.
    r.invoke_close_report();
    assert!(r.get_loaded());
    w.invoke_navigate(REPORTS);
    dispatch(&mut app);
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(storage::SAMPLE_NAME);
    let original = std::fs::read(&path).unwrap();
    r.set_dialogs(true);
    // Replacing an open report must release its map, even without clicking
    // Close Report.
    assert!(w.global::<MapData>().get_saved());
    r.invoke_select_tab(0);
    r.set_selected(r.get_rows().row_data(0).unwrap());
    app.reports.borrow_mut().open_file(&w, path.clone());
    wait_for_report(&app, &w);
    assert!(!w.global::<MapData>().get_ready());
    assert!(r.get_loaded() && r.get_has_map());
    assert!(r.get_selected().path.is_empty());
    r.invoke_browse_map();
    dispatch(&mut app);
    wait_for_map(&app, &w);
    assert!(w.global::<MapData>().get_saved());
    w.invoke_navigate(REPORTS);
    dispatch(&mut app);
    r.set_dialogs(true);
    r.invoke_select_tab(0);
    r.invoke_filter("Edge".into());
    r.set_selected(r.get_rows().row_data(0).unwrap());
    r.set_show_details(true);
    r.invoke_close_report();
    assert!(
        r.get_loaded(),
        "a modal must protect the underlying document"
    );
    r.set_show_details(false);
    r.invoke_close_report();
    assert!(!r.get_loaded() && !r.get_has_map());
    assert!(r.get_query().is_empty());
    assert!(r.get_selected().path.is_empty() && r.get_source().is_empty());
    assert_eq!(r.get_rows().row_count(), 0);
    assert!(app.reports.borrow().saved_map().is_none());
    assert!(!w.global::<MapData>().get_saved() && !w.global::<MapData>().get_ready());
    assert_eq!(w.get_page(), REPORTS);
    render();
    // Superseded report filters cannot overwrite a more recent search.
    let mut many = storage::sample_report().unwrap();
    many.findings = vec![many.findings[0].clone(); 4100];
    many.findings[4000].path = "only-this-result".into();
    app.reports.borrow_mut().load(&w, many, String::new());
    r.invoke_select_tab(0);
    r.invoke_filter("obsolete-query".into());
    r.invoke_filter("only-this-result".into());
    wait_for_report(&app, &w);
    assert_eq!(r.get_rows().row_count(), 1);
    assert_eq!(r.get_rows().row_data(0).unwrap().path, "only-this-result");
    r.invoke_close_report();
    // Even a completed read must not restore a session closed by the user.
    app.reports.borrow_mut().open_file(&w, path.clone());
    assert!(r.get_working());
    app.reports.borrow_mut().close(&w);
    wait_for_report(&app, &w);
    assert!(!r.get_loaded());
    // Select All marks every report that can be deleted, and no other file.
    let saved = storage::SavedReport::listed;
    app.reports.borrow_mut().list(
        &w,
        vec![
            saved(
                "Disk-Atlas-C-8-Files-2026-12-06_13-04-36-0600.axn2",
                1 << 20,
                true,
            ),
            saved("mine.axn2", 4 << 20, false),
            saved(
                "Cleanup-Scan-2-Findings-2026-12-06_13-04-36-0600.axn2",
                2 << 20,
                true,
            ),
        ],
    );
    w.set_notice(Default::default());
    r.invoke_show_saved();
    let marked = || r.get_marked().iter().collect::<Vec<_>>();
    assert!(r.get_show_history() && r.get_unmarked());
    assert_eq!(marked(), [false; 3]);
    let area = w.window().size();
    let below = (
        area.width as f32 / 2. - 350.,
        area.height as f32 / 2. + 168.,
    );
    click(below.0, below.1);
    assert_eq!(marked(), [true, false, true]);
    assert_eq!(r.get_marked_names().row_count(), 2);
    assert!(r.get_marked_names().iter().all(|n| !n.contains("mine")));
    assert_eq!(r.get_marked_size(), "3.0 MiB");
    // With everything marked there is nothing left to select.
    assert!(!r.get_unmarked());
    click(below.0, below.1);
    assert_eq!(marked(), [true, false, true]);
    // One report can be left out again. The button isn't there while a
    // confirmation is open, and the demo has no authority to remove a file.
    r.invoke_toggle_report(0);
    assert!(r.get_unmarked());
    r.set_confirm_marked(true);
    click(below.0, below.1);
    r.invoke_remove_report();
    assert_eq!(marked(), [false, false, true]);
    assert!(r.get_show_history() && !r.get_working());
    r.set_confirm_marked(false);
    click(below.0, below.1);
    assert_eq!(marked(), [true, false, true]);
    // Escape closes the list, wherever Tab has led.
    for tabs in 0..14 {
        r.set_show_history(true);
        render();
        render();
        for _ in 0..tabs {
            press(slint::platform::Key::Tab);
        }
        press(slint::platform::Key::Escape);
        dispatch(&mut app);
        assert!(!r.get_show_history(), "after {tabs} times Tab");
    }
    // So does the list of past cleanups, which another page also closes.
    for tabs in 0..2 {
        r.invoke_show_cleanups();
        assert!(r.get_view_cleanups() && r.get_cleanups().row_count() >= 2);
        render();
        render();
        for _ in 0..tabs {
            press(slint::platform::Key::Tab);
        }
        press(slint::platform::Key::Escape);
        dispatch(&mut app);
        assert!(!r.get_view_cleanups(), "after {tabs} times Tab");
    }
    r.invoke_show_cleanups();
    app.page(&w, MAP);
    app.page(&w, REPORTS);
    assert!(!r.get_view_cleanups());
    // A list that is opened again starts without a selection.
    r.invoke_show_saved();
    assert_eq!(marked(), [false; 3]);
    r.set_show_history(false);
    app.reports.borrow_mut().list(&w, Vec::new());
    // The picker and its confirmation can be rendered with synthetic labels.
    r.set_history(slint::ModelRc::new(VecModel::from(vec![
        slint::SharedString::from(
            "64 MiB  ·  Disk-Atlas-C-1000-Files-2026-10-10_10-10-10-0600.axn2",
        ),
    ])));
    r.set_removable(slint::ModelRc::new(VecModel::from(vec![true])));
    r.set_show_history(true);
    render();
    r.set_removal_index(0);
    render();
    // The demo has no authority to remove any file.
    r.invoke_remove_report();
    assert!(!r.get_working());
    r.set_removal_index(-1);
    r.set_marked(slint::ModelRc::new(VecModel::from(vec![true])));
    r.set_marked_names(r.get_history());
    r.set_marked_size("64 MiB".into());
    r.set_confirm_marked(true);
    render();
    r.invoke_remove_report();
    assert!(!r.get_working());
    r.set_show_history(false);
    // Reopening the picker never inherits an earlier selection or consent.
    r.invoke_show_saved();
    assert!(!r.get_confirm_marked() && r.get_marked_names().row_count() == 0);
    r.set_show_history(false);
    r.set_history(Default::default());
    r.set_removable(Default::default());
    // A reopened report must start fresh. Closing it must not remove a
    // separately scanned map.
    app.map.borrow_mut().demo_map(&w);
    app.page(&w, MAP);
    let map = w.global::<MapData>();
    let biggest = map.get_files().row_count();
    // Run a coverage view with synthetic errors. No row can activate a Shell path.
    click(1100., 104.);
    assert!(map.get_show_coverage() && map.get_scan_notes().row_count() == 0);
    click(1100., 104.);
    assert!(!map.get_show_coverage());
    app.map.borrow_mut().demo_coverage(&w);
    assert!(map.get_show_coverage());
    assert_eq!(map.get_scan_notes().row_count(), 5);
    assert_eq!(map.get_note_index(), 0);
    click(630., 295.);
    assert_eq!(map.get_note_index(), 1);
    // The counter, the cause rows and the inline warning all lead to the
    // matching records, with selection reset even if the old index was valid.
    click(164., 360.);
    assert_eq!(map.get_note_filter(), 1);
    assert_eq!(map.get_note_index(), 0);
    assert_eq!(map.get_scan_notes().row_count(), 2);
    assert!(
        map.get_scan_notes()
            .row_data(0)
            .unwrap()
            .kind
            .contains("Windows Error 5")
    );
    click(158., 400.);
    assert_eq!(map.get_note_filter(), 2);
    assert_eq!(map.get_scan_notes().row_count(), 1);
    assert!(
        map.get_scan_notes()
            .row_data(0)
            .unwrap()
            .value
            .contains("System Volume Information")
    );
    click(160., 448.);
    assert_eq!(map.get_note_filter(), 3);
    assert_eq!(map.get_scan_notes().row_count(), 1);
    let busy = map.get_scan_notes().row_data(0).unwrap();
    assert!(busy.advice.contains("rescan") && busy.kind.contains("32"));
    click(359., 168.);
    assert_eq!(map.get_scan_notes().row_count(), 5);
    click(1100., 104.);
    assert!(!map.get_show_coverage());
    // The banner is a summary. Only the details view contains the paths.
    assert_eq!(map.get_warning().as_str(), "Unreadable Entries  2");
    click(1080., 192.); // View Entries
    assert!(map.get_show_coverage());
    assert!(
        map.get_scan_notes()
            .row_data(0)
            .unwrap()
            .value
            .contains("System Volume Information")
    );
    assert_eq!(
        (map.get_note_filter(), map.get_scan_notes().row_count()),
        (1, 2)
    );
    click(1100., 104.);
    assert!(!map.get_show_coverage());
    // A save confirmation neither hides a persistent error permanently nor
    // lets navigation clicks leak through the overlay.
    let saved = std::path::Path::new(
        r"D:\Users\Demo\AppData\Local\SpaceClarity\Disk-Atlas-C-36420-Files-2026-12-06_18-45-03-0700.axn2",
    );
    report_saved(&w, saved);
    assert!(w.get_save_popup_visible() && w.get_notice().is_empty());
    assert_eq!(w.get_saved_report_path().as_str(), saved.to_str().unwrap());
    render();
    assert!(w.get_save_popup_visible());
    click(519., 34.);
    dispatch(&mut app);
    assert!(w.get_save_popup_visible() && w.get_page() == MAP);
    click(768., 483.);
    assert!(!w.get_save_popup_visible() && w.get_saved_report_path().is_empty());
    w.set_notice("Other warning".into());
    for detail in [
        crate::Core::storage::ReportDetail::AutomaticSummary,
        crate::Core::storage::ReportDetail::SizeLimited,
    ] {
        super::map::report_written(
            &w,
            crate::Core::storage::ReportWrite {
                path: saved.to_path_buf(),
                detail,
            },
        );
        assert!(!w.get_saved_report_detail().is_empty());
        assert!(w.get_saved_report_detail().contains("1,000"));
        assert_eq!(w.get_saved_report_path().as_str(), saved.to_str().unwrap());
        render();
    }
    report_saved(&w, saved);
    assert!(w.get_saved_report_detail().is_empty());
    render();
    w.window().dispatch_event(WindowEvent::KeyPressed {
        text: slint::platform::Key::Escape.into(),
    });
    w.window().dispatch_event(WindowEvent::KeyReleased {
        text: slint::platform::Key::Escape.into(),
    });
    dispatch(&mut app);
    assert!(!w.get_save_popup_visible() && w.get_notice() == "Other warning");
    w.set_notice(Default::default());
    app.map.borrow_mut().demo_map(&w);
    assert_eq!(map.get_scan_notes().row_count(), 0);
    // Open the system row, both usage controls, then ordinary files. Returning
    // to Biggest Files must drop every temporary list, including from the ring.
    click(440., 545.);
    assert!(map.get_system() && !map.get_usage());
    assert!(map.get_direct());
    assert_eq!(map.get_files().row_count(), 3);
    assert_eq!(
        map.get_files().row_data(0).unwrap().path.as_str(),
        r"C:\pagefile.sys"
    );
    assert_eq!(map.get_location().as_str(), "Local Disk (C:)");
    assert!(map.get_file_details().contains("3 files"));
    assert!(
        map.get_files()
            .row_data(0)
            .unwrap()
            .advice
            .contains("virtual memory")
    );
    click(680., 263.);
    assert!(map.get_usage() && !map.get_system());
    assert_eq!(map.get_difference().as_str(), "1.5 GiB");
    click(1094., 201.);
    assert!(!map.get_usage() && !map.get_direct());
    click(440., 640.);
    assert!(map.get_usage());
    click(440., 688.);
    assert!(map.get_direct() && !map.get_system() && !map.get_usage());
    assert_eq!(map.get_files().row_count(), 100);
    assert_eq!(
        map.get_files().row_data(0).unwrap().title.as_str(),
        "Recovery.log"
    );
    assert!(map.get_file_status().is_empty());
    let row = |title: &str| {
        let row = map.get_folders().iter().find(|row| row.title == title);
        row.unwrap_or_else(|| panic!("no row {title}")).tint
    };
    let file = |title: &str| {
        let file = map.get_files().iter().find(|file| file.title == title);
        file.unwrap_or_else(|| panic!("no file {title}")).tint
    };
    assert_eq!(file("Recovery.log"), row("Files in This Folder"));
    click(1094., 201.);
    assert!(!map.get_direct());
    assert_eq!(map.get_files().row_count(), biggest);
    // A file has the colour of its folder on the left, also in an open folder.
    assert_eq!(file("Lake footage.mkv"), row("Users"));
    assert_eq!(file("World.dat"), row("ProgramData"));
    assert_eq!(file("pagefile.sys"), row("System Files"));
    click(166., 376.);
    assert!(map.get_direct() && map.get_system());
    assert_eq!(file("pagefile.sys"), row("System Files"));
    click(415., 308.);
    assert!(!map.get_direct());
    assert_eq!(map.get_location().as_str(), r"C:\Users");
    assert_eq!(file("Lake footage.mkv"), row("Demo"));
    assert_eq!(file("World.dat"), file("pagefile.sys"));
    assert_ne!(file("World.dat"), row("Demo"));
    map.invoke_browse(-1);
    assert!(map.get_at_root());
    assert_eq!(file("World.dat"), row("ProgramData"));
    // File types: kinds first, then the extensions of one kind. The list on
    // the right follows the choice.
    let picked = |app: &App, heading: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while map.get_file_heading() != heading {
            assert!(Instant::now() < deadline, "no files for {heading}");
            std::thread::sleep(Duration::from_millis(2));
            app.map.borrow_mut().tick(&w, &app.history);
        }
    };
    click(150., 144.);
    assert_eq!(map.get_view(), 1);
    let sizes: f32 = map.get_folders().iter().map(|row| row.fraction).sum();
    assert!((sizes - 1.).abs() < 0.001);
    assert_eq!(map.get_folders().row_data(0).unwrap().title, "Programs");
    assert_eq!(map.get_files().row_count(), biggest);
    // In this view, it has the colour of its type.
    assert_eq!(file("Lake footage.mkv"), row("Videos"));
    assert_eq!(file("World.dat"), row("Data Files"));
    click(415., 305.);
    picked(&app, "Programs");
    let ending = |title: &str| title.rsplit('.').next().unwrap().to_owned();
    for file in map.get_files().iter().take(50) {
        let own = format!(".{}", ending(&file.title));
        assert_eq!(file.tint, row(&own), "{}", file.title);
    }
    assert_eq!(
        map.get_location().as_str(),
        "Programs   ·   Local Disk (C:)"
    );
    assert!(map.get_direct() && !map.get_at_root() && !map.get_has_usage());
    let programs = map.get_files().row_count();
    assert!(programs < biggest);
    assert_eq!(map.get_type_chosen(), -1);
    render();
    let dll = map.get_folders().row_data(0).unwrap();
    assert_eq!(dll.title, ".dll");
    click(415., 305.);
    picked(&app, ".dll");
    assert_eq!(map.get_type_chosen(), dll.entry);
    assert!(map.get_files().row_count() < programs);
    assert!(
        map.get_files()
            .iter()
            .take(50)
            .all(|file| file.title.ends_with(".dll"))
    );
    render();
    // The arrow goes back to the kinds first.
    click(55., 262.);
    assert!(map.get_at_root() && !map.get_direct());
    assert_eq!(map.get_files().row_count(), biggest);
    // The folder stays the same from one view to the other.
    map.invoke_show_view(0);
    for _ in 0..3 {
        let first = map.get_folders().row_data(0).unwrap();
        map.invoke_browse(first.entry);
    }
    assert_eq!(map.get_location().as_str(), r"C:\Users\Demo\Videos");
    let size = map.get_folder_size();
    map.invoke_show_view(1);
    assert_eq!(map.get_location().as_str(), r"C:\Users\Demo\Videos");
    assert_eq!(map.get_folder_size(), size);
    assert_eq!(map.get_folders().row_data(0).unwrap().title, "Videos");
    render();
    map.invoke_browse(-1);
    assert_eq!(map.get_location().as_str(), r"C:\Users\Demo");
    map.invoke_show_view(0);
    map.invoke_browse(-1);
    map.invoke_browse(-1);
    assert!(map.get_at_root());
    // A search goes through the whole map. Its button takes the focus, and
    // the list follows every letter.
    let settled = |app: &App, details: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !map.get_file_details().contains(details) {
            assert!(Instant::now() < deadline, "{}", map.get_file_details());
            std::thread::sleep(Duration::from_millis(2));
            app.map.borrow_mut().tick(&w, &app.history);
        }
    };
    click(1125., 200.);
    assert!(map.get_searching());
    settled(&app, "36,420 files");
    render();
    for letter in ["c", "a", "c", "h", "e"] {
        w.window().dispatch_event(WindowEvent::KeyPressed {
            text: letter.into(),
        });
        w.window().dispatch_event(WindowEvent::KeyReleased {
            text: letter.into(),
        });
    }
    assert_eq!(map.get_search_text(), "cache");
    settled(&app, "1 folder   ·   920 files");
    let first = map.get_files().row_data(0).unwrap();
    assert!(first.folder && first.path == r"C:\ProgramData\Package Cache");
    render();
    // A folder that was found opens in the map, and the search stays.
    click(950., 370.);
    assert_eq!(map.get_location().as_str(), r"C:\ProgramData\Package Cache");
    assert!(map.get_searching() && map.get_direct());
    assert_eq!(map.get_search_text(), "cache");
    // So it does while the map is explored.
    map.invoke_browse(-1);
    assert_eq!(map.get_location().as_str(), r"C:\ProgramData");
    assert!(map.get_searching() && map.get_files().row_data(0).unwrap().folder);
    map.invoke_browse(-1);
    // Type and size narrow it down. A file is only selected.
    let folders = map
        .get_search_types()
        .iter()
        .position(|name| name == "Folders");
    assert_eq!(folders, Some(1));
    let videos = map
        .get_search_types()
        .iter()
        .position(|name| name == "Videos");
    map.set_search_text(Default::default());
    map.set_search_type(videos.unwrap() as i32);
    map.set_search_least(4);
    map.invoke_search();
    settled(&app, "2 files");
    map.invoke_choose_file(1);
    assert_eq!(map.get_selected_file(), 1);
    assert!(map.get_at_root());
    // What was found also follows the view beside it.
    assert_eq!(file("Trail camera.mp4"), row("Users"));
    map.invoke_show_view(1);
    assert_eq!(file("Trail camera.mp4"), row("Videos"));
    assert_eq!(map.get_selected_file(), 1);
    map.invoke_show_view(0);
    assert_eq!(file("Trail camera.mp4"), row("Users"));
    assert!(
        map.get_files()
            .row_data(1)
            .unwrap()
            .path
            .ends_with("Trail camera.mp4")
    );
    // So do the largest size, the owner and a regular expression.
    map.set_search_type(0);
    map.set_search_least(0);
    map.set_search_most(1);
    map.invoke_search();
    let files = crate::Core::demo::atlas(std::path::Path::new("C:"))
        .unwrap()
        .largest;
    let small = files.iter().filter(|file| file.bytes <= 1 << 20).count();
    settled(&app, &crate::Core::localise::file_count(small as u64));
    map.set_search_most(0);
    map.invoke_search();
    settled(&app, "36,420 files");
    assert!(map.get_owned());
    click(1060., 244.);
    for letter in ["t", "r", "u", "s", "t"] {
        w.window().dispatch_event(WindowEvent::KeyPressed {
            text: letter.into(),
        });
        w.window().dispatch_event(WindowEvent::KeyReleased {
            text: letter.into(),
        });
    }
    assert_eq!(map.get_search_owner(), "trust");
    let windows = files
        .iter()
        .filter(|file| file.path.starts_with(r"C:\Windows"));
    settled(
        &app,
        &crate::Core::localise::file_count(windows.count() as u64),
    );
    assert!(
        map.get_files()
            .iter()
            .take(50)
            .all(|file| file.path.starts_with(r"C:\Windows"))
    );
    map.set_search_owner(Default::default());
    // An expression that isn't complete leaves the list as it is.
    map.set_search_text(r"^(trail|lake) \w+\.(mkv|mp4)$".into());
    click(1086., 202.);
    assert!(map.get_search_regex());
    settled(&app, "2 files");
    map.set_search_text("(".into());
    map.invoke_search();
    assert_eq!(
        map.get_file_status(),
        "This isn’t a valid regular expression."
    );
    assert_eq!(map.get_files().row_count(), 2);
    render();
    click(1086., 202.);
    assert!(!map.get_search_regex());
    map.set_search_text("no such file".into());
    map.invoke_search();
    settled(&app, "0 files");
    assert_eq!(map.get_file_status(), "No Matching Entries");
    render();
    for event in [
        WindowEvent::KeyPressed {
            text: slint::platform::Key::Escape.into(),
        },
        WindowEvent::KeyReleased {
            text: slint::platform::Key::Escape.into(),
        },
    ] {
        w.window().dispatch_event(event);
    }
    assert!(!map.get_searching() && !map.get_direct());
    assert_eq!(map.get_files().row_count(), biggest);
    render();
    // In the treemap, the file that is selected in the list has an outline.
    let blocks = w.global::<BlockData>();
    click(242., 144.);
    assert_eq!(map.get_view(), 2);
    render();
    let picture = || blocks.get_picture().size();
    let full = picture();
    assert!(full.width > 650 && full.height > 350, "{full:?}");
    assert!(map.get_folders().row_count() == 0 && !map.get_total().is_empty());
    let place = |block: &MapBlock| (block.x, block.y, block.width, block.height);
    let marked = blocks.get_marked();
    assert!(marked.shown);
    let middle = (marked.x + marked.width / 2., marked.y + marked.height / 2.);
    let block = blocks.invoke_at(0, middle.0, middle.1);
    assert_eq!(block.title, map.get_files().row_data(0).unwrap().title);
    assert!(block.amount.contains("Videos") && block.detail == r"C:\Users\Demo\Videos");
    assert_eq!(block.tint, map.get_files().row_data(0).unwrap().tint);
    // A click on a block lists its folder's files, with this one selected,
    // also when it is far down the list.
    let selected = || {
        map.get_files()
            .row_data(map.get_selected_file() as usize)
            .unwrap()
    };
    let mut far = false;
    for x in (4..full.width).step_by(7) {
        let (x, y) = (x as f32, 60.);
        let block = blocks.invoke_at(0, x, y);
        assert!(block.shown);
        if block.folder || block.title == "Other Entries" {
            continue;
        }
        click(42. + x, 286. + y);
        assert_eq!(
            (selected().title, selected().tint),
            (block.title.clone(), block.tint)
        );
        assert_eq!(place(&blocks.get_marked()), place(&block));
        assert!(map.get_direct() && map.get_at_root());
        if map.get_selected_file() > 40 {
            far = true;
            break;
        }
    }
    assert!(far);
    render();
    // A folder that is opened on the other view is shown here as well.
    map.invoke_show_view(0);
    map.invoke_browse(map.get_folders().row_data(0).unwrap().entry);
    map.invoke_show_view(2);
    assert_eq!(map.get_location(), r"C:\Users");
    render();
    click(56., 262.);
    assert!(map.get_at_root() && map.get_view() == 2);
    // The picture always has the size that the window leaves for it.
    w.window().set_size(slint::PhysicalSize::new(900, 640));
    for _ in 0..3 {
        shots::snapshot(&w).unwrap();
    }
    assert!(picture().width < full.width && picture().height < full.height);
    w.window().set_size(shots::CAPTURE_SIZE);
    for _ in 0..3 {
        shots::snapshot(&w).unwrap();
    }
    assert_eq!(picture(), full);
    // The menu has the layouts and the labels, and the settings keep them.
    // A new layout puts the blocks in other places.
    let settings = || app.prefs.borrow().settings.clone();
    map.invoke_file_scope(false);
    let before = blocks.get_marked();
    assert!(before.shown && blocks.get_layout() == 0);
    assert!(blocks.get_types().row_count() == 0 && blocks.get_folders().row_count() == 0);
    click(590., 264.);
    click(495., 408.);
    assert_eq!(
        (blocks.get_layout(), settings().treemap_layout.as_str()),
        (1, "squarified")
    );
    assert_ne!(place(&before), place(&blocks.get_marked()));
    click(495., 537.);
    assert!(blocks.get_show_types() && settings().treemap_types);
    assert!(blocks.get_types().iter().any(|label| label.title == ".mkv"));
    click(495., 567.);
    assert!(blocks.get_show_folders() && settings().treemap_folders);
    let heading = blocks
        .get_folders()
        .iter()
        .find(|label| label.title == "Users")
        .unwrap();
    let folder = blocks.invoke_at(0, heading.x + 9., heading.y + 5.);
    assert!(folder.folder && folder.title == "Users" && folder.detail == r"C:\");
    render();
    click(12., 790.);
    // Every step goes one folder closer to the selected file, or one back.
    assert!(blocks.get_closer() && map.get_at_root());
    let mut locations = Vec::new();
    for _ in 0..3 {
        click(160., 752.);
        locations.push(map.get_location());
        assert!(blocks.get_marked().shown);
    }
    assert_eq!(
        locations,
        [r"C:\Users", r"C:\Users\Demo", r"C:\Users\Demo\Videos"]
    );
    assert!(!blocks.get_closer() && map.get_selected_file() == 0);
    render();
    click(199., 752.);
    assert_eq!(map.get_location(), r"C:\Users\Demo");
    click(238., 752.);
    assert!(map.get_at_root() && blocks.get_closer());
    blocks.invoke_change("treemap-layout".into(), 0);
    blocks.invoke_change("treemap-types".into(), 0);
    blocks.invoke_change("treemap-folders".into(), 0);
    assert_eq!(place(&before), place(&blocks.get_marked()));
    assert!(blocks.get_types().row_count() == 0 && blocks.get_folders().row_count() == 0);
    categories(&app, &w);
    map.invoke_show_view(0);
    assert!(picture().width == 0 && map.get_total().is_empty());
    render();
    app.page(&w, REPORTS);
    // Returning to Reports resets the demo file picker. Simulate picking the
    // fixture again, as in the initial report test.
    r.set_dialogs(true);
    app.reports.borrow_mut().open_file(&w, path.clone());
    wait_for_report(&app, &w);
    assert!(r.get_loaded());
    assert_eq!(r.get_rows().row_count(), count);
    r.invoke_close_report();
    assert!(w.global::<MapData>().get_ready());
    r.set_dialogs(false);
    // Open-with sessions can close a report and open another without
    // acquiring any of the main application's cleanup capabilities.
    {
        let viewer = MainWindow::new().unwrap();
        let isolated = App::new(false, true, Settings::default(), None, false);
        let _events = isolated.bind(&viewer);
        isolated.page(&viewer, REPORTS);
        viewer.window().set_size(shots::CAPTURE_SIZE);
        viewer.show().unwrap();
        assert_eq!(viewer.get_page(), REPORTS);
        let data = viewer.global::<ReportsData>();
        for _ in 0..2 {
            isolated
                .reports
                .borrow_mut()
                .open_file(&viewer, path.clone());
            wait_for_report(&isolated, &viewer);
            assert!(data.get_loaded() && data.get_standalone());
            assert!(data.get_document_view() && !data.get_other_document());
            assert!(
                data.get_document_rows()
                    .iter()
                    .any(|row| row.path.contains("ExampleSetup.exe"))
            );
            data.invoke_select_tab(0);
            assert!(!data.get_document_view());
            data.invoke_select_tab(4);
            assert!(data.get_document_view() && !data.get_plain_view());
            data.invoke_select_tab(5);
            assert!(data.get_plain_view() && data.get_plain_text().contains("ExampleSetup.exe"));
            data.invoke_close_report();
            assert!(!data.get_plain_view() && data.get_plain_text().is_empty());
            assert!(!data.get_loaded() && data.get_standalone() && data.get_dialogs());
            isolated.page(&viewer, HOME);
            assert_eq!(viewer.get_page(), REPORTS);
        }
        let crate::Core::document::Opened::Other(other) = crate::Core::document::parse(
            r#"axondoc{document_type:"spaceclarity/settings" data:{tray:true language:"vi"}}"#,
        )
        .unwrap() else {
            unreachable!()
        };
        isolated
            .reports
            .borrow_mut()
            .load_document(&viewer, other, "settings.axn2".into());
        assert!(data.get_loaded() && data.get_document_view() && data.get_other_document());
        assert_eq!(data.get_document_rows().row_count(), 2);
        assert!(data.get_plain_view() && data.get_plain_text().contains("Language"));
        assert!(data.get_plain_text().contains("vi") && !data.get_plain_text().contains("axondoc"));
        data.invoke_select_tab(4);
        assert!(!data.get_plain_view() && data.get_document_view());
        data.invoke_select_tab(5);
        assert!(data.get_plain_view());
        assert!(
            data.get_document_rows()
                .iter()
                .any(|r| r.label == "Language" && r.path == "vi")
        );
        assert!(isolated.cleanup.borrow().all().is_empty() && !data.get_has_map());
        data.invoke_close_report();
        assert!(!data.get_loaded() && data.get_document_rows().row_count() == 0);
        viewer.hide().unwrap();
    }
    assert_eq!(std::fs::read(path).unwrap(), original);
    dispatch(&mut app);
    // Full launcher profiles disclose the effect before a cleanup can start.
    let mut launcher = crate::Core::demo::findings()
        .into_iter()
        .find(|f| f.rule.group == "Applications")
        .unwrap();
    launcher.rule.action = crate::Core::catalog::Action::LauncherProfile;
    launcher.rule.running = true;
    launcher.rule.default_selected = false;
    launcher.rule.detail = crate::Core::catalog::LAUNCHER_DETAIL.into();
    launcher.rule.label = "Steam browser cache".into();
    launcher.rule.path = PathBuf::from(r"C:\Users\Demo\AppData\Local\Steam\htmlcache");
    app.findings(&w, vec![launcher]);
    app.view_results(&w);
    assert_eq!(c.get_selected_count(), 0);
    c.invoke_toggle(0, -1);
    assert_eq!(c.get_selected_count(), 1);
    assert_eq!(
        c.get_rows().row_data(0).unwrap().detail,
        t("Clearing Steam or Epic browser data may sign you out.")
    );
    c.invoke_review_selection();
    render();
    assert!(c.get_confirming() && c.get_launcher_selected());
    let reviewed = c.get_review().row_data(0).unwrap();
    assert!(
        reviewed
            .title
            .contains(t("This application is running. Close it before cleanup.").as_str())
    );
    assert!(
        reviewed
            .detail
            .starts_with(t(crate::Core::catalog::LAUNCHER_DETAIL).as_str())
    );
    assert!(reviewed.detail.ends_with("htmlcache"));
    c.invoke_dismiss();
    assert!(!c.get_launcher_selected() && !c.get_confirming());
    // AppData still needs an explicit choice, even after a prior preselected group.
    let folders: Vec<_> = crate::Core::demo::findings()
        .into_iter()
        .filter(|f| f.rule.action == crate::Core::catalog::Action::Leftover)
        .collect();
    assert_eq!(folders.len(), 2);
    app.findings(&w, folders.clone());
    app.view_results(&w);
    let generation = app.cleanup.borrow().generation();
    let settings = w.global::<SettingsData>();
    let header = c.get_rows().row_data(0).unwrap();
    assert!(header.caution && !header.inspect_only && !header.checked);
    assert!(!app.cleanup.borrow_mut().apply_plan(&w, generation, &[0]));
    assert_eq!(c.get_selected_count(), 0);
    c.invoke_expand(0);
    let first = c.get_rows().row_data(1).unwrap();
    let chosen = &folders[first.item_id as usize];
    assert!(!first.inspect_only && !first.checked);
    assert!(first.detail.starts_with(t(&chosen.rule.detail).as_str()));
    assert!(
        first
            .detail
            .ends_with(chosen.rule.path.to_string_lossy().as_ref())
    );
    click(87., 275.);
    assert!(c.get_rows().row_data(0).unwrap().partial);
    assert_eq!(c.get_selected_count(), 1);
    for recycle in [false, true] {
        assert_ne!(settings.get_recycle(), recycle);
        c.invoke_review_selection();
        let old_action = c.get_leftover_action();
        assert!(!old_action.is_empty());
        // A changed preference requires a fresh confirmation of the new action.
        settings.invoke_change("recycle".into(), 0);
        c.invoke_accept();
        render();
        assert!(c.get_confirming() && rx.try_recv().is_err());
        let operation = t(if recycle {
            "Send to Recycle Bin"
        } else {
            "Permanently delete"
        });
        assert_ne!(old_action, operation);
        assert_eq!(c.get_leftover_action(), operation);
        assert_eq!(c.get_review().row_count(), 1);
        let row = c.get_review().row_data(0).unwrap();
        assert_eq!(row.operation, operation);
        assert_eq!(
            (row.title, row.detail),
            (first.title.clone(), first.detail.clone())
        );
        c.invoke_toggle(0, -1);
        c.invoke_accept();
        assert!(!c.get_confirming() && c.get_leftover_action().is_empty());
        let Event::Clean(rows, mode, _, scan) = rx.try_recv().unwrap() else {
            panic!("Expected one reviewed AppData folder")
        };
        assert_eq!((mode, scan), (recycle, generation));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].rule.path, chosen.rule.path);
        assert!(rx.try_recv().is_err());
    }
    c.invoke_toggle(0, -1);
    assert_eq!(c.get_selected_count(), 2);
    c.invoke_toggle(0, -1);
    assert_eq!(c.get_selected_count(), 0);
    // A synthetic inspection-only action still cannot become a deletion, even
    // if its displayed group also accepts manually reviewed folders.
    let mut entry = crate::Core::demo::findings().remove(0);
    entry.rule.action = crate::Core::catalog::Action::InspectOnly;
    entry.rule.group = "Unverified app folders".into();
    entry.rule.default_selected = true;
    app.findings(&w, vec![entry]);
    app.view_results(&w);
    assert!(w.get_scanned());
    assert!(c.get_rows().row_data(0).unwrap().inspect_only);
    c.invoke_toggle(0, -1);
    c.invoke_expand(0);
    c.invoke_toggle(0, 0);
    c.invoke_review_selection();
    assert_eq!(c.get_selected_count(), 0);
    assert!(!c.get_confirming());
    // A Recycle Bin that Windows could not list during the scan stays in the
    // review, with nothing to select until opening it lists the bin again.
    let bin = crate::Core::demo::findings()
        .into_iter()
        .find(|f| f.rule.action == crate::Core::catalog::Action::RecycleBin)
        .unwrap();
    app.findings(
        &w,
        vec![crate::Core::engine::Finding::unlisted_bin(bin.rule.clone())],
    );
    app.view_results(&w);
    let row = c.get_rows().row_data(0).unwrap();
    assert!(row.inspect_only && !row.checked);
    assert!(
        row.detail
            .as_str()
            .starts_with(&t("Could not list the Recycle Bin."))
    );
    c.invoke_toggle(0, -1);
    c.invoke_review_selection();
    assert_eq!(c.get_selected_count(), 0);
    assert!(!c.get_confirming());
    render();
    app.page(&w, SETTINGS);
    assert!(!settings.get_readonly_caches());
    settings.invoke_change("readonly-caches".into(), 0);
    assert!(settings.get_readonly_caches());
    assert!(!w.get_scanned());
    assert!(!w.get_notice().is_empty());
    render();
    settings.invoke_change("readonly-caches".into(), 0);
    assert!(!settings.get_readonly_caches());
    // A second cleanup adds only confirmed permanent removals. The extra
    // bytes sent to the Recycle Bin still occupy space.
    let previous = app.prefs.borrow().settings.lifetime_bytes;
    app.finish(
        &w,
        Outcome {
            bytes: 1 << 30,
            recycled_bytes: 3 << 30,
            recycled_files: 1,
            removed: 2,
            ..Default::default()
        },
    );
    app.page(&w, HOME);
    render();
    assert_eq!(
        home.get_lifetime().as_str(),
        format_bytes(previous + (1 << 30))
    );
    assert_eq!(home.get_lifetime(), settings.get_lifetime());
    app.page(&w, SETTINGS);
    // Reproduce a folder failure independently of malformed settings. Use
    // real pointer events on the first switch with the notice present.
    w.set_notice(Default::default());
    app.prefs.borrow_mut().session_only = true;
    app.prefs.borrow_mut().refresh(&w);
    assert!(settings.get_folder_blocked());
    assert!(home.get_lifetime().is_empty());
    assert!(!settings.get_blocked() || settings.get_privacy_review());
    assert!(settings.get_recycle());
    render();
    // Hit the centre of the switch instead of the last pixel of its label.
    render();
    click(540., 284.);
    assert!(
        !settings.get_recycle(),
        "in-memory preference must be editable"
    );
    assert!(w.get_notice().is_empty());
    assert!(!app.prefs.borrow().save_pending());
    app.page(&w, HOME);
    app.page(&w, SETTINGS);
    assert!(!settings.get_recycle() && settings.get_folder_blocked());
    settings.invoke_change("readonly-caches".into(), 0);
    assert!(settings.get_readonly_caches());
    app.prefs.borrow_mut().session_only = false;
    app.prefs.borrow_mut().blocked = true;
    app.prefs.borrow_mut().refresh(&w);
    render();
    assert!(!settings.get_folder_blocked() && settings.get_blocked());
    settings.invoke_change("recycle".into(), 0);
    assert!(
        settings.get_recycle(),
        "an unreadable file must not lock session edits"
    );
    assert!(settings.get_blocked() && !app.prefs.borrow().save_pending());
    // Simulate an elevated window in the isolated backend. Confirmation of
    // replacing damaged settings is independent of the user's Windows role.
    app.prefs.borrow_mut().blocked = false;
    app.prefs.borrow_mut().elevated = true;
    app.prefs.borrow_mut().refresh(&w);
    render();
    assert!(settings.get_elevated());
    settings.invoke_change("recycle".into(), 0);
    assert!(!settings.get_recycle());
    settings.invoke_change("readonly-caches".into(), 0);
    assert!(!settings.get_readonly_caches());
    check_settings_fit(&w, &mut app);
    w.hide().unwrap();
}

/// What changed between two scans, folder by folder, in a search and with
/// other scans.
fn check_compare(
    w: &MainWindow,
    app: &mut App,
    click: &dyn Fn(f32, f32),
    dispatch: &dyn Fn(&mut App),
) {
    w.invoke_tool(COMPARE);
    dispatch(app);
    let data = w.global::<CompareData>();
    let rows = || -> Vec<(String, String, String)> {
        let row = |row: TimelineRow| (row.label.into(), row.value.into(), row.note.into());
        data.get_rows().iter().map(row).collect()
    };
    let is = |label: &str, value: &str, note: &str| -> (String, String, String) {
        (label.into(), value.into(), note.into())
    };
    let labels = || rows().into_iter().map(|row| row.0).collect::<Vec<_>>();
    assert!(data.get_listed() && !data.get_busy() && !data.get_dialogs());
    let places: Vec<_> = data.get_places().iter().collect();
    assert_eq!(places, [r"C:\", r"D:\"]);
    // The last two scans of the drive that was scanned last.
    assert_eq!(
        (data.get_place(), data.get_older(), data.get_newer()),
        (0, 0, 0)
    );
    assert_eq!(data.get_older_scans().row_count(), 2);
    assert_eq!(data.get_newer_scans().row_count(), 1);
    assert_eq!(data.get_change(), "+11.6 GiB");
    assert_eq!(
        (data.get_grew(), data.get_shrank()),
        ("+17.9 GiB".into(), "−6.3 GiB".into())
    );
    assert!(data.get_grew_share() == 1. && data.get_shrank_share() < 0.5);
    assert_eq!(labels(), ["Users", "Games", "Windows"]);
    // The second row's arrow, and back.
    click(1108., 385.);
    assert!(data.get_inside_folder() && data.get_heading() == r"C:\Games");
    assert_eq!(
        rows(),
        [
            is("Example", "+8.0 GiB", "4.1 GiB → 12.1 GiB"),
            is("Puzzle box", "−3.0 GiB", "Deleted")
        ]
    );
    assert!(!data.get_openable());
    data.invoke_inspect(1);
    let trail = data.get_trail();
    assert!(trail.starts_with("Older Scan") && trail.ends_with('—'));
    click(1088., 223.);
    assert!(!data.get_inside_folder());
    assert_eq!(labels()[0], "Users");
    // A search goes through all folders. What it finds can be opened, too.
    data.set_query(" DOWNLOADS ".into());
    data.invoke_search();
    assert_eq!(
        rows(),
        [
            is("Photos", "+7.5 GiB", "New"),
            is("Downloads", "+6.8 GiB", "25.8 GiB → 32.6 GiB")
        ]
    );
    data.invoke_children(0);
    assert!(!data.get_inside_folder(), "nothing in this folder changed");
    data.invoke_children(1);
    assert!(data.get_inside_folder() && data.get_query().is_empty());
    assert_eq!(
        rows(),
        [
            is("Photos", "+7.5 GiB", "New"),
            is("Files in This Folder", "−679.0 MiB", "")
        ]
    );
    data.set_query("nowhere".into());
    data.invoke_search();
    assert!(rows().is_empty() && data.get_empty() == "No Matching Entries");
    // An older scan, and then the time between the two older ones.
    data.invoke_pick_older(1);
    assert!(data.get_query().is_empty() && !data.get_inside_folder());
    assert_eq!(data.get_change(), "+24.5 GiB");
    assert_eq!(data.get_newer_scans().row_count(), 2);
    data.invoke_pick_newer(1);
    assert_eq!((data.get_older(), data.get_newer()), (1, 1));
    assert_eq!(data.get_change(), "+12.9 GiB");
    // A newer scan has to be newer than the older one.
    data.invoke_pick_newer(2);
    data.invoke_pick_older(9);
    data.invoke_pick_older(-1);
    assert_eq!(data.get_change(), "+12.9 GiB");
    data.invoke_pick_older(0);
    assert_eq!((data.get_older(), data.get_newer()), (0, 0));
    assert_eq!(data.get_change(), "+11.6 GiB");
    data.invoke_pick_place(1);
    assert_eq!(
        (data.get_place(), data.get_change()),
        (1, "+16.5 GiB".into())
    );
    assert_eq!(labels(), ["SteamLibrary", "Footage"]);
    shots::snapshot(w).unwrap();
    // Without two scans of the same drive, the page says how to get them.
    data.set_places(Default::default());
    click(590., 512.);
    dispatch(app);
    assert_eq!(w.get_page(), MAP);
}

/// Turn startup items and entries of the right-click menu off and on again.
fn check_system(
    w: &MainWindow,
    app: &mut App,
    click: &dyn Fn(f32, f32),
    dispatch: &dyn Fn(&mut App),
) {
    w.invoke_navigate(SYSTEM);
    dispatch(app);
    assert_eq!(w.get_page(), SYSTEM);
    let data = w.global::<SystemData>();
    let names: Vec<_> = data.get_names().iter().collect();
    assert_eq!(names, ["Right-Click Menu", "Startup Items"]);
    let row = |title: &str| {
        let rows = data.get_rows();
        let found = rows.iter().find(|row| !row.header && row.title == title);
        found.unwrap()
    };
    assert!(data.get_ready() && !data.get_busy() && !data.get_restart());
    assert_eq!(data.get_summary(), "8 On   ·   3 Off");
    assert!(row("Archive Box").on && !row("Share a Cloud Link").on);
    // The first switch.
    click(1102., 366.);
    assert!(!row("Archive Box").on);
    assert_eq!(data.get_summary(), "7 On   ·   4 Off");
    // File Explorer only looks for this kind of entry when it starts.
    assert!(data.get_restart());
    data.invoke_restart_explorer();
    assert!(!data.get_restart());
    click(1102., 366.);
    assert!(row("Archive Box").on);
    // An entry that is off in one place is still there in the others.
    let bench = row("Open with Code Bench");
    assert!(bench.on && bench.warning.starts_with("Off In: "));
    let spots: Vec<_> = data.get_spots().iter().collect();
    assert_eq!(spots.len(), 8);
    let spot = |name: &str| spots.iter().position(|spot| spot == name).unwrap() as i32;
    data.set_spot(spot("Drives"));
    data.invoke_filter();
    assert!(!row("Open with Code Bench").on && row("Archive Box").on);
    data.invoke_turn(row("Open with Code Bench").index);
    assert!(row("Open with Code Bench").on);
    data.set_spot(spot("Turned Off"));
    data.invoke_filter();
    let off: Vec<_> = data.get_rows().iter().filter(|row| !row.header).collect();
    assert!(off.iter().all(|row| !row.on || !row.warning.is_empty()));
    assert!(off.iter().any(|row| row.title == "Open with Code Bench"));
    data.set_spot(0);
    data.set_query(".mp3".into());
    data.invoke_filter();
    let found: Vec<_> = data.get_rows().iter().map(|row| row.title).collect();
    assert_eq!(
        found,
        [
            "Pocket Radio",
            "Add to the Playlist",
            "Play with Pocket Radio"
        ]
    );
    data.set_query("  LITWARE".into());
    data.invoke_filter();
    assert!(
        data.get_rows()
            .iter()
            .any(|row| row.title == "Open with Code Bench")
    );
    data.set_query("nothing like it".into());
    data.invoke_filter();
    assert_eq!(data.get_rows().row_count(), 0);
    data.set_query(Default::default());
    data.invoke_filter();
    data.invoke_turn(-1);
    data.invoke_turn(1000);
    // The other tab keeps its own search.
    click(870., 108.);
    assert_eq!(data.get_section(), 1);
    assert_eq!(data.get_summary(), "9 On   ·   3 Off");
    let titles: Vec<_> = data.get_rows().iter().filter(|row| row.header).collect();
    let titles: Vec<_> = titles.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Programs", "Scheduled Tasks", "Services"]);
    assert!(row("Audio Control Panel").on && row("Scanner Helper").warning == "File Not Found");
    click(1102., 366.);
    assert!(!row("Audio Control Panel").on);
    data.set_query("steam".into());
    data.invoke_filter();
    assert_eq!(data.get_rows().row_count(), 2);
    shots::snapshot(w).unwrap();
    data.invoke_pick(0);
    assert!(data.get_query().is_empty() && data.get_rows().row_count() > 2);
    data.invoke_pick(7);
    assert_eq!(data.get_section(), 0);
    data.invoke_pick(1);
    assert_eq!(data.get_query(), "steam");
    data.set_query(Default::default());
    data.invoke_filter();
    data.invoke_turn(row("Audio Control Panel").index);
    assert!(row("Audio Control Panel").on);
    assert!(app.job.is_none() && !data.get_changing());
}

/// Exercise the minimum and preferred sizes in the existing headless session.
/// There must be no scrolling between the first and last settings.
fn check_settings_fit(w: &MainWindow, app: &mut App) {
    let data = w.global::<SettingsData>();
    app.prefs.borrow_mut().settings.weekly = true;
    app.prefs.borrow_mut().refresh(w);
    assert_eq!(w.get_page(), SETTINGS);
    w.window().dispatch_event(WindowEvent::PointerExited);
    for (name, width, height, notice, extra, removable) in [
        ("small", 880, 620, false, false, false),
        ("privacy", 880, 620, true, false, true),
        ("stacked", 880, 620, true, true, true),
        ("dark", 880, 620, true, true, true),
        ("preferred", 1120, 760, false, false, false),
        ("normal", 1180, 800, false, false, false),
    ] {
        let dark = name == "dark";
        data.invoke_change("theme".into(), if dark { 1 } else { 0 });
        assert_eq!(w.global::<Ui>().get_dark(), dark);
        w.window().set_size(slint::PhysicalSize::new(width, height));
        w.set_notice(if extra {
            "Test notice".into()
        } else {
            Default::default()
        });
        data.set_privacy_review(true);
        data.set_shared_folder(notice);
        data.set_startup_remove(removable);
        data.set_startup_enabled(true);
        data.set_low_space(true);
        data.set_language(0);
        data.set_recycle(false);
        // Keep the comparison independent of switch animations.
        shots::snapshot(w).unwrap();
        std::thread::sleep(Duration::from_millis(140));
        let frame = shots::snapshot(w).unwrap();
        assert_eq!((frame.width(), frame.height()), (width, height));
        if let Some(dir) = std::env::var_os("SPACECLARITY_TEST_SCREENSHOTS") {
            use image::ImageEncoder;
            let path = std::path::Path::new(&dir).join(format!("settings-{name}.png"));
            let file = std::fs::File::create_new(path).unwrap();
            image::codecs::png::PngEncoder::new(file)
                .write_image(
                    frame.as_bytes(),
                    width,
                    height,
                    image::ExtendedColorType::Rgba8,
                )
                .unwrap();
        }
        let wheel = WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(38., 340.),
            delta_x: 0.,
            delta_y: -290.,
        };
        assert_eq!(
            w.window().dispatch_event_with_result(wheel).unwrap(),
            WindowEventDispatchResult::Rejected,
            "page scrolled at {name}"
        );
        if height == 620 {
            // A pointer click on the bottom row must work even with two notices.
            let position = slint::LogicalPosition::new(650., 573.);
            let button = PointerEventButton::Left;
            let paused = data.get_paused();
            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
                WindowEvent::PointerExited,
            ] {
                w.window().dispatch_event(event);
            }
            assert_ne!(
                data.get_paused(),
                paused,
                "bottom control unreachable at {name}"
            );
        }
    }
}

/// The treemap with one box for all games, all videos and so on.
fn categories(app: &App, w: &MainWindow) {
    let (map, blocks) = (w.global::<MapData>(), w.global::<BlockData>());
    let click = |x: f32, y: f32| {
        let position = slint::LogicalPosition::new(x, y);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            w.window().dispatch_event(event);
        }
        shots::snapshot(w).unwrap();
    };
    let settings = || app.prefs.borrow().settings.clone();
    let boxes = || blocks.get_boxes().iter().collect::<Vec<MapBox>>();
    let chosen = || {
        let chosen = usize::try_from(blocks.get_marked_box()).ok()?;
        Some(boxes()[chosen].title.to_string())
    };
    assert!(!blocks.get_categories() && boxes().is_empty());
    click(590., 264.);
    click(570., 310.);
    assert!(blocks.get_categories() && settings().treemap_categories);
    click(12., 790.);
    shots::snapshot(w).unwrap();
    // The boxes take the place of the blocks.
    assert_eq!(blocks.get_picture().size().width, 0);
    let all = boxes();
    assert_eq!(all.len(), 8);
    assert_eq!(
        (all[0].title.as_str(), all[0].heading.as_str()),
        ("Apps", "APPS")
    );
    assert!(
        all.iter()
            .all(|found| found.width > 30. && found.height > 15.)
    );
    assert_eq!(chosen(), None);
    // The files on the right have the colours of the boxes.
    let video = all.iter().find(|found| found.title == "Videos").unwrap();
    let first = map.get_files().row_data(0).unwrap();
    assert_eq!(
        (first.title.as_str(), first.tint),
        ("Lake footage.mkv", video.tint)
    );
    // A click lists what is in a box, and another one brings all files back.
    let games = all.iter().find(|found| found.title == "Games").unwrap();
    let at = (games.x + games.width / 2., games.y + games.height / 2.);
    let (number, biggest) = (
        blocks.invoke_box_at(0, at.0, at.1),
        map.get_files().row_count(),
    );
    assert_eq!(all[number as usize].title, "Games");
    click(42. + at.0, 286. + at.1);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !map.get_file_details().starts_with(games.detail.as_str()) {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(std::time::Duration::from_millis(2));
        app.map.borrow_mut().tick(w, &app.history);
    }
    assert_eq!(
        (chosen().as_deref(), map.get_file_heading().as_str()),
        (Some("Games"), "Games")
    );
    assert!(
        map.get_files()
            .iter()
            .take(50)
            .all(|file| file.tint == games.tint)
    );
    click(42. + at.0, 286. + at.1);
    assert!(chosen().is_none() && !map.get_direct());
    assert_eq!(map.get_files().row_count(), biggest);
    // Files and categories each keep their own layout.
    assert_eq!(blocks.get_layout(), 1);
    blocks.invoke_change("treemap-layout".into(), 0);
    let layouts = |settings: crate::Core::storage::Settings| {
        (settings.treemap_layout, settings.treemap_categories_layout)
    };
    assert_eq!(layouts(settings()), ("rows".into(), "rows".into()));
    assert_ne!(boxes()[0].width, all[0].width);
    blocks.invoke_change("treemap-layout".into(), 1);
    assert_eq!(layouts(settings()), ("rows".into(), "squarified".into()));
    assert_eq!(boxes()[0].width, all[0].width);
    // Hilbert's curve begins at the lower left, and squarified boxes at the top.
    click(590., 264.);
    click(570., 439.);
    click(12., 790.);
    assert_eq!(layouts(settings()).1, "hilbert");
    assert!(boxes()[0].y > 100. && all[0].y == 0.);
    blocks.invoke_change("treemap-layout".into(), 1);
    // A folder has boxes for what is in it, and its own total.
    map.invoke_show_view(0);
    assert!(boxes().is_empty());
    map.invoke_browse(map.get_folders().row_data(0).unwrap().entry);
    map.invoke_show_view(2);
    assert!(boxes().len() < 8 && boxes()[0].title == "Videos");
    assert!(boxes().iter().all(|found| found.share == found.portion));
    shots::snapshot(w).unwrap();
    map.invoke_browse(-1);
    assert!(map.get_at_root() && boxes().len() == 8);
    blocks.invoke_change("treemap-categories".into(), 0);
    assert!(boxes().is_empty() && blocks.get_layout() == 0);
    shots::snapshot(w).unwrap();
    assert!(blocks.get_picture().size().width > 600);
}
