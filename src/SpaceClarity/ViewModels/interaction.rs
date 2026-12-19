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
    assert!(progress.get_rows().row_count() > 0);
    assert!(progress.get_rows().iter().all(|r| r.done && !r.active));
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
    let position = slint::LogicalPosition::new(590., 686.);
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
    // Switch through all tools in the same simulated session. Browsing reports,
    // monitoring and scenario planning must never trigger a cleanup.
    for section in REWIND..=MONITOR {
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
            timeline.invoke_action("range".into(), 7);
            timeline.invoke_action("seek".into(), 0);
            assert_eq!(timeline.get_cursor(), 0);
            timeline.invoke_action("step".into(), 1);
            assert_eq!(timeline.get_cursor(), 1);
            timeline.invoke_action("range".into(), 30);
        }
        if section == GOAL {
            let plan = w.global::<PlannerData>();
            assert!(plan.get_scanned());
            plan.invoke_change("goal".into(), 15);
            plan.invoke_change("suggest".into(), 0);
            assert!(plan.get_can_review());
            assert!(plan.get_candidates().row_count() > 0);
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
        outcome.get_skip_rows().row_count().to_string()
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
        // Check the rendered marks and the independent pointer targets in both themes.
        let requests = Rc::new(std::cell::Cell::new(0));
        let count = requests.clone();
        w.on_open_help(move || count.set(count.get() + 1));
        assert_eq!(w.get_licence().as_str(), "GPL-3.0-only");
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
            let mark = pixels
                .chunks_exact(stride)
                .skip(cy - 73)
                .take(60)
                .flat_map(|row| &row[cx - 60..cx + 60]);
            assert!(
                mark.filter(|p| p.r > 155 && p.g < 65 && p.b < 65).count() > 500,
                "missing red GNU GPLv3 logo"
            );
            let footer = &pixels[(cy + 80) * stride..];
            assert!(
                footer.iter().any(|p| p.r > 180 && p.g < 85 && p.b < 145),
                "missing AXON Next red lighting"
            );
            assert!(
                footer.iter().any(|p| p.g > 170 && p.r < 190 && p.b < 90),
                "missing AXON Next circuit traces"
            );
            licence_requests.set(0);
            requests.set(0);
            for (dx, dy) in [(-45., -67.), (0., -43.), (45., -21.)] {
                press(dx, dy);
                assert_eq!((licence_requests.get(), requests.get()), (0, 0));
                assert_eq!(w.get_page(), ABOUT);
            }
            press(25., -95.);
            assert_eq!((licence_requests.get(), requests.get()), (1, 0));
            press(0., 26.);
            assert_eq!((licence_requests.get(), requests.get()), (1, 1));
            assert_eq!(w.get_page(), ABOUT);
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
        false,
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
    app.reports.borrow_mut().open_file(&w, path.clone(), true);
    wait_for_report(&app, &w);
    assert!(!r.get_baseline().is_empty());
    // Replacing an open report must release its map and comparison, even
    // without clicking Close Report. A baseline alone keeps the current map.
    assert!(w.global::<MapData>().get_saved());
    r.invoke_select_tab(0);
    r.set_selected(r.get_rows().row_data(0).unwrap());
    app.reports.borrow_mut().open_file(&w, path.clone(), false);
    wait_for_report(&app, &w);
    assert!(!w.global::<MapData>().get_ready());
    assert!(r.get_loaded() && r.get_has_map());
    assert!(r.get_baseline().is_empty() && r.get_selected().path.is_empty());
    r.invoke_browse_map();
    dispatch(&mut app);
    wait_for_map(&app, &w);
    assert!(w.global::<MapData>().get_saved());
    w.invoke_navigate(REPORTS);
    dispatch(&mut app);
    r.set_dialogs(true);
    app.reports.borrow_mut().open_file(&w, path.clone(), true);
    wait_for_report(&app, &w);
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
    assert!(r.get_baseline().is_empty() && r.get_query().is_empty());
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
    app.reports.borrow_mut().open_file(&w, path.clone(), false);
    assert!(r.get_working());
    app.reports.borrow_mut().close(&w);
    wait_for_report(&app, &w);
    assert!(!r.get_loaded());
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
    click(1080., 166.); // View Entries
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
    click(440., 539.);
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
    click(680., 246.);
    assert!(map.get_usage() && !map.get_system());
    assert_eq!(map.get_difference().as_str(), "1.5 GiB");
    click(1094., 184.);
    assert!(!map.get_usage() && !map.get_direct());
    click(440., 637.);
    assert!(map.get_usage());
    click(440., 686.);
    assert!(map.get_direct() && !map.get_system() && !map.get_usage());
    assert_eq!(map.get_files().row_count(), 3);
    assert_eq!(
        map.get_files().row_data(0).unwrap().title.as_str(),
        "Recovery.log"
    );
    assert!(map.get_file_status().contains('3'));
    click(1094., 184.);
    assert!(!map.get_direct());
    assert_eq!(map.get_files().row_count(), biggest);
    click(166., 368.);
    assert!(map.get_direct() && map.get_system());
    click(415., 292.);
    assert!(!map.get_direct());
    assert_eq!(map.get_location().as_str(), r"C:\Users");
    map.invoke_browse(-1);
    assert!(map.get_at_root());
    app.page(&w, REPORTS);
    // Returning to Reports resets the demo file picker. Simulate picking the
    // fixture again, as in the initial report test.
    r.set_dialogs(true);
    app.reports.borrow_mut().open_file(&w, path.clone(), false);
    wait_for_report(&app, &w);
    assert!(r.get_loaded() && r.get_baseline().is_empty());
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
                .open_file(&viewer, path.clone(), false);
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
