use super::*;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

fn empty() -> History {
    let mut h = History::open(true, false);
    h.clear();
    h
}

fn read(at: u64, path: &str, bytes: u64, mapped: bool) -> Reading {
    Reading {
        at,
        path: path.to_owned(),
        label: "Cache".to_owned(),
        bytes,
        mapped,
    }
}

#[test]
fn demo_is_isolated_and_switching_drive_filters_every_view() {
    let mut h = History::open(true, false);
    assert!(h.file.is_none());
    assert_eq!(h.drives(), ["C:", "D:"]);
    let points = h.points(30);
    assert_eq!(points.len(), 31);
    assert_eq!(points.last().unwrap().free, 14 << 30);
    assert!(h.drivers(7).iter().any(|d| d.sudden));
    assert!(h.drivers(7).iter().any(|d| d.recurring));
    assert_eq!(h.regrowth().len(), 5);
    h.select_drive(1);
    assert_eq!(h.drive(), "D:");
    assert_eq!(h.points(7).last().unwrap().free, 212 << 30);
    assert!(h.regrowth().is_empty());
    assert!(h.drivers(30).iter().all(|d| d.path.starts_with("D:")));
    assert!(h.forecast(30).unwrap().rate > 0.);
    h.clear();
    assert_eq!(h.drive(), "C:");
    assert!(h.regrowth().is_empty());
    assert!(h.data.points.is_empty());
}

#[test]
fn disabled_and_standalone_never_record_and_retention_removes_old_samples() {
    let mut h = History::open(true, false);
    h.set_retention(7);
    assert!(h.points(0).len() <= 8);
    h.set_retention(3);
    assert_eq!(h.retention(), 7);
    h.set_retention(0);
    h.record_capacity(Some((1, 11)));
    assert!(h.points(0).is_empty());
    h.set_retention(30);
    h.record_capacity(Some((1, 11)));
    assert_eq!(h.points(0).len(), 1);
    let mut separate = History::open(true, true);
    separate.set_periodic(true);
    separate.record_capacity(Some((7, 42)));
    assert!(!separate.writable() && !separate.periodic() && separate.points(30).is_empty());
}

#[test]
fn axon_round_trip_rejects_wrong_schema_kind_and_leading_space() {
    static INDEX: AtomicU64 = AtomicU64::new(0);
    let tmp = std::env::temp_dir().join(format!(
        "spaceclarity-history-{}-{}-{}",
        std::process::id(),
        now(),
        INDEX.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&tmp).unwrap();
    let path = tmp.join("history.axn2");
    let mut original = demo::sample(now());
    original.periodic = true;
    original.save(&path).unwrap();
    let bytes = fs::read_to_string(&path).unwrap();
    assert!(bytes.starts_with("axondoc{\n  document_type: \"spaceclarity/history\""));
    let reread = Journal::load(&path).unwrap();
    assert_eq!(reread.points, original.points);
    assert_eq!(reread.readings.len(), original.readings.len());
    assert_eq!(reread.receipts.len(), original.receipts.len());
    assert!(reread.periodic);
    for invalid in [
        format!(" {bytes}"),
        bytes.replace(KIND, "spaceclarity/scan-report"),
        bytes.replacen("schema: 1", "schema: 2", 1),
    ] {
        fs::write(&path, &invalid).unwrap();
        assert!(Journal::load(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), invalid);
    }
    fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn history_caps_are_readable_under_the_axon_value_budget() {
    let mut data = Journal::default();
    let at = now();
    for i in 0..MAX_POINTS + 5 {
        data.observe_drive(at - i as u64, "C:", 1, 10, 20);
    }
    for i in 0..MAX_READINGS + 7 {
        data.readings
            .push(read(at, &format!(r"C:\Cache\{i}"), 100, false));
    }
    for i in 0..MAX_RECEIPTS + 9 {
        data.receipts.push(Recovery {
            at,
            path: format!(r"C:\Cache\{i}"),
            label: "Cache".into(),
            cleared: 100,
            remaining: 9,
        });
    }
    data.prune(at);
    assert_eq!(
        (data.points.len(), data.readings.len(), data.receipts.len()),
        (MAX_POINTS, MAX_READINGS, MAX_RECEIPTS)
    );
    let text = storage::encode(&data, KIND, LIMIT).unwrap();
    let loaded: Journal = storage::decode_doc(&text, KIND, LIMIT).unwrap();
    assert_eq!(loaded.points, data.points);
}

#[test]
fn changes_match_locations_not_duplicate_labels_and_never_invent_missing_values() {
    let mut h = empty();
    h.data.readings = vec![
        read(10, r"C:\First", 100, false),
        read(10, r"C:\Second", 500, false),
        read(10, r"C:\Lost", 100, false),
        read(11, r"C:\First", 999, true),
        read(20, r"C:\FIRST", 300, false),
        read(20, r"C:\Second", 400, false),
        read(20, r"D:\Other", 789, false),
    ];
    let rows = h.changes(10, 20);
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].delta, rows[1].delta), (200, -100));
    assert_eq!(rows[0].scope, "Scan");
    assert!(h.changes(20, 10).is_empty());
}

#[test]
fn map_readings_exclude_nested_rows_and_skip_truncated_snapshots() {
    let mut h = empty();
    let mut map = crate::Core::demo::map();
    map.truncated = true;
    h.record_map(&map);
    assert!(h.data.readings.is_empty());
    map.truncated = false;
    h.record_map(&map);
    assert!(h.data.readings.iter().any(|r| r.label == "Users"));
    assert!(
        h.data
            .readings
            .iter()
            .all(|r| r.mapped && r.path.matches('\\').count() == 1)
    );
}

#[test]
fn regrowth_uses_residual_bytes_and_most_recent_confirmed_cleanup() {
    let mut h = empty();
    let user_file = crate::Core::demo::findings().remove(0);
    let mut receipt = Recovery::new(&user_file, user_file.bytes - 30);
    assert_eq!(receipt.remaining, 30);
    receipt.at = 100;
    let path = receipt.path.clone();
    h.data.receipts.push(receipt.clone());
    h.data.readings.push(read(100, &path, 500, false));
    h.data.readings.push(read(105, &path, 10_000, true));
    assert_eq!(h.regrowth()[0].measured, 0);
    h.data.readings.push(read(110, &path, 75, false));
    assert_eq!(h.regrowth()[0].returned, 45);
    receipt.at = 120;
    h.data.receipts.push(receipt);
    h.data.prune(120);
    assert_eq!(h.regrowth().len(), 1);
    assert_eq!(h.regrowth()[0].measured, 0);
    h.data.readings.push(read(130, &path, 10, false));
    assert_eq!(h.regrowth()[0].returned, 0);
}

#[test]
fn forecast_uses_elapsed_time_and_will_not_project_flat_or_improving_space() {
    let mut h = empty();
    for day in [1, 2] {
        h.data
            .observe_drive(day * DAY + 3600, "C:", 1, 1000 - day * 10, 1200);
    }
    assert!(h.forecast(30).is_none());
    for day in [4, 7, 8, 9, 12, 16, 17] {
        // A transient reading earlier the same UTC day must not bias the fit.
        h.data.observe_drive(day * DAY, "C:", 1, 10, 1200);
        h.data
            .observe_drive(day * DAY + 3600, "C:", 1, 1000 - day * 10, 1200);
    }
    let f = h.forecast(30).unwrap();
    assert!((f.rate - 10.).abs() < 0.00001);
    assert_eq!(f.samples, 9);
    assert!((f.days_left.unwrap() - 83.).abs() < 0.00001);
    assert!(f.low <= f.rate && f.high >= f.rate);
    for p in &mut h.data.points {
        p.free = 900;
    }
    assert!(h.forecast(30).unwrap().days_left.is_none());
    for p in &mut h.data.points {
        p.free = p.at / DAY;
    }
    assert!(h.forecast(30).unwrap().rate < 0.);
    assert!(h.forecast(30).unwrap().days_left.is_none());
}

#[test]
fn reassigned_letter_resets_only_the_changed_volume() {
    let mut h = empty();
    h.data.observe_drive(100, "C:", 10, 10, 100);
    h.data.observe_drive(100, "D:", 11, 10, 100);
    h.data.readings.push(read(100, r"C:\Cache", 500, false));
    h.data.readings.push(read(100, r"D:\Cache", 300, false));
    h.data.observe_drive(200, "C:", 12, 60, 100);
    assert_eq!(h.points(7).len(), 1);
    assert_eq!(h.data.readings.len(), 1);
    assert_eq!(h.data.readings[0].path, r"D:\Cache");
    h.data.observe_drive(300, "C:", 12, 60, 200);
    assert_eq!(h.points(7).len(), 1);
}

#[test]
fn warning_rate_uses_only_fresh_system_data_from_the_last_thirty_days() {
    let mut h = empty();
    // A large older change on the system drive must not bias today's trend.
    h.data.observe_drive(DAY, "C:", 1, 5, 2000);
    for day in 11..=41 {
        h.data
            .observe_drive(day * DAY, "C:", 1, 1000 - 10 * day, 2000);
        h.data
            .observe_drive(day * DAY, "D:", 2, 100 + day * 15, 2000);
    }
    h.select_drive(1);
    assert_eq!(h.drive(), "D:");
    assert!(h.forecast(30).unwrap().rate < 0.);
    assert_eq!(h.system_warning_rate(41 * DAY), Some(10));
    assert_eq!(h.system_warning_rate(42 * DAY), Some(10));
    assert_eq!(h.system_warning_rate(42 * DAY + 1), None);
    assert_eq!(h.system_warning_rate(41 * DAY - 1), None);
    assert_eq!(h.drive(), "D:");
}

#[test]
fn warning_rate_rejects_insufficient_negative_and_uncertain_growth() {
    let mut h = empty();
    assert_eq!(h.system_warning_rate(0), None);
    for day in 1..=4 {
        h.data
            .observe_drive(day * DAY, "C:", 1, 1000 - 10 * day, 2000);
    }
    assert_eq!(h.system_warning_rate(4 * DAY), None);
    h.data.observe_drive(5 * DAY, "C:", 1, 950, 2000);
    assert_eq!(h.system_warning_rate(5 * DAY), Some(10));
    for p in &mut h.data.points {
        p.free = 1000 - p.free;
    }
    assert_eq!(h.system_warning_rate(5 * DAY), None);
    for (p, size) in h.data.points.iter_mut().zip([980, 310, 850, 200, 810]) {
        p.free = size;
    }
    assert!(h.forecast(30).unwrap().rate > 0.);
    assert_eq!(h.system_warning_rate(5 * DAY), None);
}

#[test]
fn expanded_trail_separates_scopes_and_limits_visible_period() {
    let mut h = empty();
    for at in 1..=30 {
        h.data.readings.push(read(at, r"C:\Cache", at * 2, false));
        h.data.readings.push(read(at, r"C:\Cache", at * 5, true));
    }
    let trail = h.trail(r"C:\CACHE", "Map", 2, 26);
    assert_eq!(trail.len(), 20);
    assert_eq!(trail[0], (7, 35));
    assert_eq!(trail[19], (26, 130));
    assert_eq!(h.trail(r"C:\Cache", "Scan", 4, 5), [(4, 8), (5, 10)]);
    assert!(h.trail(r"C:\Cache", "", 4, 5).is_empty());
    assert!(h.trail(r"C:\Cache", "Map", 9, 5).is_empty());
}

#[test]
fn a_cached_history_path_cannot_redirect_later_writes() {
    let mut h = empty();
    let root = std::env::temp_dir().join(format!(
        "spaceclarity-cached-history-{}",
        std::process::id()
    ));
    fs::create_dir(&root).unwrap();
    let path = root.join("history.axn2");
    fs::write(&path, "sentinel").unwrap();
    h.file = Some(path.clone());
    h.clear();
    assert!(!h.error.is_empty());
    assert_eq!(fs::read_to_string(&path).unwrap(), "sentinel");
    fs::remove_file(path).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
fn retention_drops_serials_only_after_the_last_relevant_observation() {
    let mut data = Journal {
        days: 7,
        ..Default::default()
    };
    data.observe_drive(DAY, "C:", 1, 100, 200);
    data.observe_drive(DAY, "D:", 2, 100, 200);
    data.readings.push(read(3 * DAY, r"d:\Cache", 1, false));
    data.prune(9 * DAY);
    assert!(data.points.is_empty());
    assert_eq!(data.volumes.len(), 1);
    assert_eq!(data.volumes[0].serial, 2);
    data.prune(11 * DAY);
    assert!(data.volumes.is_empty());
}

#[test]
fn regrowth_priority_uses_the_same_case_matching_as_the_history_view() {
    let mut h = empty();
    h.data.receipts.push(Recovery {
        at: now().saturating_sub(1),
        path: r"C:\CACHE".into(),
        label: "Cache".into(),
        cleared: 30,
        remaining: 0,
    });
    let mut report = Report::new(&[], None);
    for i in 0..PER_SCAN {
        report.findings.push(crate::Core::storage::ReportItem {
            path: format!(r"C:\other\{i}"),
            bytes: 100,
            ..Default::default()
        });
    }
    report.findings.push(crate::Core::storage::ReportItem {
        path: r"C:\Cache".into(),
        bytes: 1,
        ..Default::default()
    });
    h.record_scan(&report, None);
    assert_eq!(h.regrowth()[0].returned, 1);
}

#[test]
fn stale_windows_commit_only_their_own_change_and_respect_current_history_options() {
    // In unit tests app_dir resolves to a new, process-private installation.
    let mut tray = History::open(false, false);
    let mut admin = History::open(false, false);
    let file = tray.file.clone().expect("writable test journal");
    assert_eq!(admin.file.as_ref(), Some(&file));
    assert!(!file.exists());

    tray.set_periodic(true);
    admin.update(|data| {
        data.receipts.push(Recovery {
            at: now(),
            path: r"C:\Cache".into(),
            label: "Cache".into(),
            cleared: 64,
            remaining: 10,
        });
        true
    });
    assert!(admin.periodic(), "{}", admin.error);
    assert!(tray.data.receipts.is_empty());
    tray.update(|data| {
        data.readings.push(read(now(), r"C:\Cache", 15, false));
        data.readings
            .push(read(now() - 8 * DAY, r"C:\Old", 1, false));
        true
    });
    assert_eq!(tray.data.receipts.len(), 1, "{}", tray.error);

    // The older snapshot lacks both readings. Shortening retention must
    // discard only the expired one and preserve the other writer's receipt.
    admin.set_retention(7);
    assert_eq!(admin.data.readings.len(), 1, "{}", admin.error);
    assert_eq!(admin.data.readings[0].bytes, 15);
    tray.set_periodic(false);
    assert_eq!(tray.retention(), 7);
    assert_eq!(tray.data.readings.len(), 1);
    assert!(admin.periodic());

    // A scheduled sample based on a stale option must not restart sampling.
    admin.record_capacity(Some((100, 200)));
    assert!(!admin.periodic());
    assert!(admin.data.points.is_empty());
    assert_eq!(admin.data.receipts.len(), 1);

    admin.clear();
    tray.set_periodic(true);
    assert!(tray.data.readings.is_empty() && tray.data.receipts.is_empty());
    assert_eq!(tray.retention(), 7);
    assert!(tray.periodic());

    admin.set_retention(0);
    tray.record_cleanup(
        &[Recovery {
            at: now(),
            path: r"C:\New".into(),
            label: "Another cache".into(),
            cleared: 10,
            remaining: 0,
        }],
        None,
    );
    assert_eq!(tray.retention(), 0, "{}", tray.error);
    let reopened = History::open(false, false);
    assert!(reopened.error.is_empty(), "{}", reopened.error);
    assert_eq!(reopened.retention(), 0);
    assert!(!reopened.periodic());
    assert!(reopened.data.points.is_empty());
    assert!(reopened.data.readings.is_empty() && reopened.data.receipts.is_empty());
    // Recording can resume from the other window without reopening this one.
    admin.set_retention(30);
    tray.record_map(&crate::Core::demo::map());
    assert_eq!(tray.retention(), 30, "{}", tray.error);
    assert!(!tray.data.readings.is_empty());
    assert!(tray.data.receipts.is_empty());
    storage::in_user_scope(|| fs::remove_file(&file)).unwrap();
}

#[test]
fn invalid_journal_is_preserved_if_changed_between_load_and_save() {
    let dir = std::env::temp_dir().join(format!(
        "spaceclarity-history-invalid-{}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("history.axn2");
    let before = Journal::transact(&dir, |_| false).unwrap();
    assert_eq!(before.days, 90);
    fs::write(&path, "unreadable").unwrap();
    let result = Journal::transact(&dir, |_| panic!("invalid document must not be edited"));
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "unreadable");
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[cfg(windows)]
#[test]
fn simultaneous_history_changes_are_serialised_before_loading() {
    let dir = std::env::temp_dir().join(format!(
        "spaceclarity-history-concurrent-{}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        for name in [r"C:\First", r"C:\Second"] {
            let (start, dir) = (&start, &dir);
            scope.spawn(move || {
                start.wait();
                Journal::transact(dir, |data| {
                    data.readings.push(read(now(), name, 10, false));
                    true
                })
                .unwrap();
            });
        }
    });
    let path = dir.join("history.axn2");
    let saved = Journal::load(&path).unwrap();
    assert_eq!(saved.readings.len(), 2);
    assert!(saved.readings.iter().any(|r| r.path == r"C:\First"));
    assert!(saved.readings.iter().any(|r| r.path == r"C:\Second"));
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}
