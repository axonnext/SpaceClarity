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
        literal: false,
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
            literal: false,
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
fn changes_and_trails_use_the_same_last_reading_per_second_and_scope() {
    let mut h = empty();
    let path = r"C:\Cache";
    let gib = 1_u64 << 30;
    h.data.readings = vec![
        read(10, path, gib, false),
        read(10, path, 3 * gib, true),
        read(10, r"C:\CACHE", 4 * gib, false),
        read(20, path, 8 * gib, false),
        read(20, path, 2 * gib, true),
        read(20, path, 4 * gib + 1, false),
    ];
    let changes = h.changes(10, 20);
    assert_eq!(changes.len(), 2);
    for row in &changes {
        let trail = h.trail(&row.path, &row.scope, 10, 20);
        assert_eq!(trail.len(), 2);
        assert_eq!(row.delta, i128::from(trail[1].1) - i128::from(trail[0].1));
        assert!(!row.sudden);
    }
    assert_eq!(changes[0].delta, -i128::from(gib));
    assert_eq!(changes[1].delta, 1);
    h.data.readings.push(read(20, path, 4 * gib, false));
    assert_eq!(h.changes(10, 20).len(), 1);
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
fn folders_made_or_deleted_between_two_maps_are_changes() {
    let gib = 1_u64 << 30;
    let folder = |path: &str, bytes| crate::Core::spacemap::Folder {
        path: path.into(),
        bytes,
        ..Default::default()
    };
    let map = |folders: &[(&str, u64)], unread: &[&str]| crate::Core::spacemap::SpaceMap {
        root: r"C:\".into(),
        skipped: unread.len() as u64,
        folders: folders
            .iter()
            .map(|&(path, bytes)| folder(path, bytes))
            .collect(),
        unreadable: (unread.iter())
            .map(|path| crate::Core::spacemap::sample_gap(path))
            .collect(),
        ..Default::default()
    };
    // Each map is an hour after the one before.
    let run = |maps: &[crate::Core::spacemap::SpaceMap]| {
        let mut h = empty();
        let start = now();
        for (hour, map) in maps.iter().enumerate() {
            h.record_map(map);
            let at = start - (maps.len() - hour) as u64 * 3600;
            for r in h.data.readings.iter_mut().filter(|r| r.at >= start) {
                r.at = at;
            }
            for l in h.data.listings.iter_mut().filter(|l| l.at >= start) {
                l.at = at;
            }
            h.data.readings.sort_by_key(|r| r.at);
        }
        let changes: Vec<_> = (h.changes(start - DAY, now()).into_iter())
            .map(|change| (change.path, change.delta / i128::from(gib)))
            .collect();
        (changes, h)
    };
    let row = |path: &str, delta: i128| (path.to_owned(), delta);
    let games = r"C:\Games";
    let first = map(
        &[(r"C:\Old", 3 * gib), (r"C:\Old\Data", gib), (games, gib)],
        &[],
    );
    let second = map(
        &[(r"C:\New", 5 * gib), (r"C:\New\Data", gib), (games, gib)],
        &[],
    );
    let (changes, h) = run(&[first.clone(), second.clone()]);
    assert_eq!(changes, [row(r"C:\New", 5), row(r"C:\Old", -3)]);
    // The history keeps it, and only the latest list of each drive.
    let text = storage::encode(&h.data, KIND, LIMIT).unwrap();
    let again = Journal::validated(storage::decode_doc(&text, KIND, LIMIT).unwrap()).unwrap();
    assert_eq!(again.listings.len(), 1);
    assert_eq!(again.listings[0].names, ["games", "new"]);
    // Made again later, and unchanged after that.
    let (changes, _) = run(&[first.clone(), second.clone(), first.clone(), first.clone()]);
    assert!(changes.is_empty());
    let (changes, _) = run(&[second.clone(), first.clone(), first.clone()]);
    assert_eq!(changes, [row(r"C:\New", -5), row(r"C:\Old", 3)]);
    // A folder that could not be read isn't new once it can be, and isn't
    // gone while it can't.
    let locked = map(&[(games, gib)], &[r"C:\New", r"C:\old"]);
    assert!(run(&[locked.clone(), second.clone()]).0.is_empty());
    assert!(run(&[first.clone(), locked]).0.is_empty());
    let inside = map(&[(r"C:\New", 0), (games, gib)], &[r"C:\New\Data"]);
    assert!(run(&[inside, second.clone()]).0.is_empty());
    // Nothing is certain if the list of the drive itself has a gap.
    let gap = map(&[(games, gib)], &[r"C:\"]);
    assert!(run(&[gap.clone(), second.clone()]).0.is_empty());
    assert!(run(&[first.clone(), gap]).0.is_empty());
    // An earlier version left no list. What is gone is known all the same.
    let mut h = empty();
    let at = now();
    h.data.readings = vec![read(at - DAY, r"C:\Old", 3 * gib, true)];
    h.record_map(&second);
    let changes = h.changes(at - 2 * DAY, now() + 1);
    assert_eq!(changes.len(), 1);
    assert_eq!(
        (changes[0].path.as_str(), changes[0].delta),
        (r"C:\Old", -3 * i128::from(gib))
    );
}

#[test]
fn a_folder_that_settings_leaves_out_is_not_a_change() {
    let gib = 1_u64 << 30;
    // The machines are 100 GiB, unless they are left out.
    let map = |machines: u64, notes: u64, games: u64| {
        let folder = |(path, size): (&str, u64)| crate::Core::spacemap::Folder {
            path: path.into(),
            bytes: size * gib,
            ..Default::default()
        };
        let folders = [
            (r"C:\Users", machines + notes),
            (r"C:\Users\Sam", machines + notes),
            (r"C:\Users\Sam\Machines", machines),
            (r"C:\Users\Sam\Notes", notes),
            (r"C:\Games", games),
        ];
        crate::Core::spacemap::SpaceMap {
            root: r"C:\".into(),
            folders: folders
                .into_iter()
                .filter(|f| f.1 > 0)
                .map(folder)
                .collect(),
            ..Default::default()
        }
    };
    let machines = &[r"C:\users\Sam/Machines"][..];
    let both = &[machines[0], r"C:\Games"][..];
    // Each map is an hour after the one before.
    let run = |maps: &[(crate::Core::spacemap::SpaceMap, &[&str])]| {
        let mut h = empty();
        h.data.excluded = vec!["d:/archive".into()];
        let start = now();
        for (hour, (map, folders)) in maps.iter().enumerate() {
            let mut map = map.clone();
            map.coverage.excluded = folders.iter().map(|&path| path.into()).collect();
            h.record_map(&map);
            let at = start - (maps.len() - hour) as u64 * 3600;
            let readings = h.data.readings.iter_mut().map(|r| &mut r.at);
            let listings = h.data.listings.iter_mut().map(|l| &mut l.at);
            let frames = h.data.frames.iter_mut().map(|f| &mut f.at);
            for time in readings.chain(listings).chain(frames) {
                if *time >= start {
                    *time = at;
                }
            }
            h.data.readings.sort_by_key(|r| r.at);
        }
        let row = |change: Delta| (change.path, (change.delta / i128::from(gib)) as i64);
        let list = |changes: Vec<Delta>| changes.into_iter().map(row).collect::<Vec<_>>();
        let changes = list(h.changes(start - DAY, now()));
        let tree = h.folder_tree(start - DAY, now());
        (changes, list(tree.children(r"C:\Users\Sam")), h)
    };
    let is = |path: &str, change: i64| vec![(path.to_owned(), change)];
    let (whole, less) = (map(100, 3, 5), map(0, 3, 5));
    // One inside another folder. The notes beside it are still compared.
    let (changes, inside, h) = run(&[(whole.clone(), &[]), (less.clone(), machines)]);
    assert!(changes.is_empty() && inside.is_empty(), "{changes:?}");
    assert_eq!(h.data.excluded, ["d:/archive", "c:/users/sam/machines"]);
    let text = storage::encode(&h.data, KIND, LIMIT).unwrap();
    let again = Journal::validated(storage::decode_doc(&text, KIND, LIMIT).unwrap()).unwrap();
    assert_eq!(again.excluded, h.data.excluded);
    let more = map(0, 4, 5);
    let (changes, inside, _) = run(&[(whole.clone(), &[]), (more.clone(), machines)]);
    assert!(changes.is_empty());
    assert_eq!(inside, is(r"C:\Users\Sam\Notes", 1));
    // While the list stays the same, everything is compared.
    let maps = [
        (whole.clone(), &[][..]),
        (less.clone(), machines),
        (more, machines),
    ];
    assert_eq!(run(&maps).0, is(r"C:\Users", 1));
    // Back on the list of what is mapped.
    let (changes, inside, h) = run(&[(less.clone(), machines), (whole.clone(), &[])]);
    assert!(changes.is_empty() && inside.is_empty(), "{changes:?}");
    assert_eq!(h.data.excluded, ["d:/archive"]);
    // One right in the drive is neither gone nor new.
    let bare = map(0, 3, 0);
    let maps = [
        (less.clone(), machines),
        (bare.clone(), both),
        (less.clone(), machines),
    ];
    assert!(run(&maps[..2]).0.is_empty() && run(&maps).0.is_empty());
    let (changes, ..) = run(&[(less, machines), (bare, machines)]);
    assert_eq!(changes, is(r"C:\Games", -5));
}

#[test]
fn folders_with_unreadable_entries_are_left_out_of_map_readings() {
    let mut map = crate::Core::demo::map();
    map.skipped = 1;
    map.unreadable = vec![crate::Core::spacemap::sample_gap(
        r"C:\Users\Demo\AppData\Locked",
    )];
    let mut h = empty();
    h.record_map(&map);
    let recorded: Vec<_> = h.data.readings.iter().map(|r| r.label.as_str()).collect();
    // Users contains the unreadable folder. Its siblings are reliable.
    assert!(!recorded.contains(&"Users"));
    for sibling in ["Program Files", "Windows", "Games", "ProgramData"] {
        assert!(recorded.contains(&sibling), "{sibling}");
    }
    // Without saved paths for its gaps, no folder of the map is reliable.
    map.unreadable.clear();
    let mut h = empty();
    h.record_map(&map);
    assert!(h.data.readings.is_empty());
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
fn found_names_stay_marked_through_history_and_older_entries_are_recognised() {
    let key = "Scan my PC";
    let game = r"C:\Steam\steamapps\common\Game";
    let temp = r"C:\Users\Demo\AppData\Local\Temp";
    let mut h = empty();
    let mut report = Report::new(&[], None);
    for (group, label, path) in [
        ("Steam games", key, game),
        ("Temporary", "User temporary files", temp),
    ] {
        report.findings.push(crate::Core::storage::ReportItem {
            group: group.into(),
            label: label.into(),
            path: path.into(),
            bytes: 10,
            ..Default::default()
        });
    }
    h.record_scan(&report, &[], LeftOut::default(), None);
    let marked: Vec<_> = h
        .data
        .readings
        .iter()
        .map(|r| (r.path.as_str(), r.literal))
        .collect();
    assert!(marked.contains(&(game, true)) && marked.contains(&(temp, false)));
    // Only a literal name writes the mark, and it survives a reload.
    let text = storage::encode(&h.data, KIND, LIMIT).unwrap();
    assert_eq!(text.matches("literal").count(), 1);
    let loaded: Journal = storage::decode_doc(&text, KIND, LIMIT).unwrap();
    assert!(loaded.readings.iter().any(|r| r.path == game && r.literal));
    // A history written before the mark existed has no such field.
    let older = text.replace("literal: true", "");
    let older: Journal = storage::decode_doc(&older, KIND, LIMIT).unwrap();
    assert!(older.readings.iter().all(|r| !r.literal));

    // Changes and receipts carry the mark. An older download or app folder
    // is recognised by its own name at the end of its path.
    let downloaded = r"C:\Users\Demo\Downloads\Scan my PC";
    let at = now();
    h.data.readings.clear();
    for (when, bytes) in [(at - 2 * DAY, 10), (at - DAY, 30)] {
        for (path, literal) in [(game, true), (downloaded, false), (temp, false)] {
            h.data.readings.push(Reading {
                at: when,
                path: path.into(),
                label: key.into(),
                bytes,
                mapped: false,
                literal,
            });
        }
    }
    let changes = h.changes(at - 3 * DAY, at);
    let shown = |path: &str| changes.iter().find(|d| d.path == path).unwrap().literal;
    assert!(shown(game) && shown(downloaded) && !shown(temp));
    for (path, literal) in [(game, true), (downloaded, false), (temp, false)] {
        h.data.receipts.push(Recovery {
            at: at - 3 * DAY,
            path: path.into(),
            label: key.into(),
            cleared: 10,
            remaining: 0,
            literal,
        });
    }
    let regrowth = h.regrowth();
    let shown = |path: &str| regrowth.iter().find(|r| r.path == path).unwrap().literal;
    assert!(shown(game) && shown(downloaded) && !shown(temp));
    assert!(literal_label(false, key, r"D:\Downloads\Scan my PC\"));
    assert!(!literal_label(false, key, ""));
}

#[test]
fn a_cleanup_by_an_earlier_version_is_compared_with_a_scan_by_this_one() {
    let mut h = empty();
    let (before, path) = (
        r"C:\Users\Alex\AppData\Local\Google/Chrome/User Data\Default\Cache",
        r"C:\Users\Alex\AppData\Local\Google\Chrome\User Data\Default\Cache",
    );
    let at = now();
    h.data.readings.push(read(at - 3 * DAY, before, 100, false));
    h.data.receipts.push(Recovery {
        at: at - 2 * DAY,
        path: before.into(),
        label: "Google Chrome".into(),
        cleared: 100,
        remaining: 0,
        literal: false,
    });
    let saved = storage::encode(&h.data, KIND, LIMIT).unwrap();
    h.data = Journal::validated(storage::decode_doc(&saved, KIND, LIMIT).unwrap()).unwrap();
    let mut report = Report::new(&[], None);
    report.findings.push(crate::Core::storage::ReportItem {
        path: path.into(),
        bytes: 30,
        ..Default::default()
    });
    h.record_scan(&report, &[], LeftOut::default(), None);
    let regrowth = h.regrowth();
    assert_eq!(regrowth.len(), 1);
    assert_eq!(
        (regrowth[0].path.as_str(), regrowth[0].returned),
        (path, 30)
    );
    let changes = h.changes(at - 4 * DAY, now() + 1);
    assert!(changes.iter().all(|change| change.path == path));
    assert_eq!(changes.len(), 1);
}

#[test]
fn a_cleared_place_that_stays_empty_is_measured_by_the_next_scan() {
    let mut h = empty();
    let at = now();
    let (cache, dump) = (r"C:\Cache", r"C:\Windows\MEMORY.DMP");
    let folder = r"C:\Old\Game";
    h.data.readings = vec![
        read(at - 3 * DAY, cache, 100, false),
        read(at - 3 * DAY, folder, 70, false),
        // Sizes from Disk Atlas say nothing about what can be cleaned.
        read(at - 3 * DAY, r"C:\Mapped", 70, true),
        read(at - 3 * DAY, r"C:\Never cleared", 0, false),
    ];
    for path in [cache, dump] {
        h.data.receipts.push(Recovery {
            at: at - 2 * DAY,
            path: path.into(),
            label: "Cache".into(),
            cleared: 100,
            remaining: 0,
            literal: false,
        });
    }
    assert!(h.regrowth().iter().all(|r| r.measured == 0));
    assert_eq!(h.places(), [cache, folder, dump].map(PathBuf::from));
    // Not in the list of a scan, and not known to be empty either.
    let report = Report::new(&[], None);
    h.record_scan(&report, &[], LeftOut::default(), None);
    assert!(h.regrowth().iter().all(|r| r.measured == 0));
    let empty = [cache, dump, folder, r"C:\Mapped", r"C:\Never cleared"].map(PathBuf::from);
    h.record_scan(&report, &empty, LeftOut::default(), None);
    let rows = h.regrowth();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.measured >= at && r.returned == 0));
    let changes: Vec<_> = (h.changes(at - 4 * DAY, now() + 1).into_iter())
        .map(|change| (change.path, change.delta))
        .collect();
    assert_eq!(changes, [(cache.into(), -100), (folder.into(), -70)]);
    // One reading is enough for as long as it stays empty.
    let count = h.data.readings.len();
    h.record_scan(&report, &empty, LeftOut::default(), None);
    assert_eq!(h.data.readings.len(), count);
    assert!(h.places().is_empty());
    // Nobody looks at a folder any more that Settings leaves out.
    let without = LeftOut::of(vec![r"C:\cache".into()]);
    h.record_scan(&report, &[], without, None);
    let rows = h.regrowth();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].path, dump);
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
        literal: false,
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
    h.record_scan(&report, &[], LeftOut::default(), None);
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

    // Each window saves in the background. Settle each change before the
    // other window acts, as two people would.
    tray.set_periodic(true);
    tray.settle();
    admin.update(|data| {
        data.receipts.push(Recovery {
            at: now(),
            path: r"C:\Cache".into(),
            label: "Cache".into(),
            cleared: 64,
            remaining: 10,
            literal: false,
        });
        true
    });
    admin.settle();
    assert!(admin.periodic(), "{}", admin.error);
    assert!(tray.data.receipts.is_empty());
    tray.update(|data| {
        data.readings.push(read(now(), r"C:\Cache", 15, false));
        data.readings
            .push(read(now() - 8 * DAY, r"C:\Old", 1, false));
        true
    });
    tray.settle();
    assert_eq!(tray.data.receipts.len(), 1, "{}", tray.error);

    // The older snapshot lacks both readings. Shortening retention must
    // discard only the expired one and preserve the other writer's receipt.
    admin.set_retention(7);
    admin.settle();
    assert_eq!(admin.data.readings.len(), 1, "{}", admin.error);
    assert_eq!(admin.data.readings[0].bytes, 15);
    tray.set_periodic(false);
    tray.settle();
    assert_eq!(tray.retention(), 7);
    assert_eq!(tray.data.readings.len(), 1);
    assert!(admin.periodic());

    // A scheduled sample based on a stale option must not restart sampling.
    admin.record_capacity(Some((100, 200)));
    admin.settle();
    assert!(!admin.periodic());
    assert!(admin.data.points.is_empty());
    assert_eq!(admin.data.receipts.len(), 1);

    admin.clear();
    admin.settle();
    tray.set_periodic(true);
    tray.settle();
    assert!(tray.data.readings.is_empty() && tray.data.receipts.is_empty());
    assert_eq!(tray.retention(), 7);
    assert!(tray.periodic());

    admin.set_retention(0);
    admin.settle();
    tray.record_cleanup(
        &[Recovery {
            at: now(),
            path: r"C:\New".into(),
            label: "Another cache".into(),
            cleared: 10,
            remaining: 0,
            literal: false,
        }],
        None,
    );
    tray.settle();
    assert_eq!(tray.retention(), 0, "{}", tray.error);
    let reopened = History::open(false, false);
    assert!(reopened.error.is_empty(), "{}", reopened.error);
    assert_eq!(reopened.retention(), 0);
    assert!(!reopened.periodic());
    assert!(reopened.data.points.is_empty());
    assert!(reopened.data.readings.is_empty() && reopened.data.receipts.is_empty());
    // Recording can resume from the other window without reopening this one.
    admin.set_retention(30);
    admin.settle();
    tray.record_map(&crate::Core::demo::map());
    tray.settle();
    assert_eq!(tray.retention(), 30, "{}", tray.error);
    assert!(!tray.data.readings.is_empty());
    assert!(tray.data.receipts.is_empty());
    storage::in_user_scope(|| fs::remove_file(&file)).unwrap();
}

#[test]
fn history_changes_wait_their_turn_without_holding_up_the_window() {
    let mut h = empty();
    h.queue = Some(Queue::start().unwrap());
    let before = h.retention();
    // The first change waits, as it would for a busy account lock or a slow
    // drive. The caller carries on and the next change queues behind it.
    let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
    let (wait, mut first, mut second) = (gate.clone(), h.data.clone(), h.data.clone());
    (first.days, second.days) = (7, 30);
    h.submit(Box::new(move || {
        wait.wait();
        Ok(first)
    }));
    h.submit(Box::new(move || Ok(second)));
    h.poll();
    assert!(h.saving());
    assert_eq!(h.retention(), before);
    gate.wait();
    h.settle();
    // Results arrive in order, and the latest committed state is shown.
    assert_eq!(h.retention(), 30);
    assert!(h.error.is_empty());

    // A requested setting shows while it waits. If it can't be saved, the
    // last committed state returns with the reason.
    h.file = Some(PathBuf::from("elsewhere").join("history.axn2"));
    let wait = gate.clone();
    let current = h.data.clone();
    h.submit(Box::new(move || {
        wait.wait();
        Ok(current)
    }));
    h.set_retention(7);
    h.set_periodic(true);
    assert_eq!(h.retention(), 7);
    gate.wait();
    h.settle();
    assert_eq!(h.retention(), 30);
    assert!(h.error.contains("could not be saved"), "{}", h.error);
}

#[test]
fn a_held_history_is_never_replaced_by_a_new_one() {
    let dir =
        std::env::temp_dir().join(format!("spaceclarity-history-held-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("history.axn2");
    // An earlier version's history waits to be moved here.
    storage::hold(&dir, &["history.axn2"]);
    let recorded = Journal::transact(&dir, |data| {
        data.readings.push(read(now(), r"C:\Held", 10, false));
        true
    })
    .unwrap();
    assert_eq!(recorded.readings.len(), 1);
    assert!(!path.exists());
    // Once nothing is held back, the journal is saved again.
    storage::hold(&dir, &[]);
    Journal::transact(&dir, |data| {
        data.readings.push(read(now(), r"C:\Saved", 10, false));
        true
    })
    .unwrap();
    assert_eq!(Journal::load(&path).unwrap().readings.len(), 1);
    fs::remove_dir_all(dir).unwrap();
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
    // The account's lock file stays in place.
    fs::remove_dir_all(dir).unwrap();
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
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nested_maps_preserve_drive_totals_and_round_trip_the_comparison() {
    let mut h = empty();
    let time = now();
    let collect = |at: u64, items: &[(&str, u64)]| {
        let map = SpaceMap {
            root: r"C:\".into(),
            folders: items
                .iter()
                .map(|(path, bytes)| crate::Core::spacemap::Folder {
                    path: path.to_string(),
                    bytes: *bytes,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let mut frame = branches::Frame::collect(&map, &[read(at, r"C:\Users", items[0].1, true)]);
        frame.at = at;
        frame
    };
    h.data.frames = vec![
        collect(
            time - DAY,
            &[
                (r"C:\Users", 300),
                (r"C:\Users\Sam", 270),
                (r"C:\Users\Sam\Old", 100),
                (r"C:\Users\Sam\Code", 140),
            ],
        ),
        collect(
            time,
            &[
                (r"C:\Users", 600),
                (r"C:\Users\Sam", 560),
                (r"C:\Users\Sam\New", 60),
                (r"C:\Users\Sam\Code", 470),
            ],
        ),
    ];
    h.data.devices = crate::Core::health::demo(time);
    h.data.observe_drive(time - DAY, "C:", 1, 800, 1000);
    h.data.observe_drive(time, "C:", 1, 500, 1000);
    let saved = storage::encode(&h.data, KIND, LIMIT).unwrap();
    h.data = Journal::validated(storage::decode_doc(&saved, KIND, LIMIT).unwrap()).unwrap();
    assert_eq!(h.devices().len(), 2);
    assert!(h.changes(time - DAY, time).is_empty());
    let tree = h.folder_tree(time - DAY, time);
    let top = tree.children(r"c:\USERS");
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].delta, 290);
    let rows = tree.children(&top[0].path);
    let totals: Vec<_> = rows.iter().map(|r| (r.label.as_str(), r.delta)).collect();
    assert_eq!(totals, [("Code", 330), ("Old", -100), ("New", 60)]);
    assert_eq!(
        h.branch_trail(&rows[0].path, time - DAY, time),
        [(time - DAY, 140), (time, 470)]
    );
    assert!(!h.folder_tree(time, time).expandable(r"C:\Users"));
    // Excluded neighbours can no longer be inferred as added or removed.
    for frame in &mut h.data.frames {
        frame
            .nodes
            .iter_mut()
            .find(|r| r.path == r"C:\Users\Sam")
            .unwrap()
            .complete = false;
    }
    let tree = h.folder_tree(time - DAY, time);
    assert_eq!(tree.children(r"C:\Users\Sam").len(), 1);
    h.data.observe_drive(time, "C:", 2, 300, 1000);
    assert!(h.data.frames.is_empty());
    h.clear();
    assert!(h.devices().is_empty());
}

#[test]
fn nested_details_cannot_include_a_skipped_or_truncated_branch() {
    let mut h = empty();
    let mut map = crate::Core::demo::map();
    map.skipped = 1;
    map.unreadable = vec![crate::Core::spacemap::sample_gap(r"C:\Users\Sam\Private")];
    h.record_map(&map);
    assert!(!h.data.frames.is_empty());
    assert!(
        h.data.frames[0]
            .nodes
            .iter()
            .all(|r| !r.path.starts_with(r"C:\Users"))
    );
    h.data.frames.clear();
    map.truncated = true;
    h.record_map(&map);
    assert!(h.data.frames.is_empty());
}
