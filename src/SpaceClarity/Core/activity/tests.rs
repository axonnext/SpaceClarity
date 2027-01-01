use super::*;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::AtomicU64,
    time::{SystemTime, UNIX_EPOCH},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "spaceclarity-activity-{}-{}-{}",
            NEXT.fetch_add(1, Ordering::Relaxed),
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn roots(&self) -> inventory::Roots {
        inventory::Roots {
            paths: vec![self.0.clone()],
            partial: false,
            ..Default::default()
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn process_rates_require_the_same_instance_and_monotonic_counters() {
    let counters = |rows: &[(u32, u64, u64)]| Counters {
        rows: rows
            .iter()
            .map(|&(pid, born, bytes)| ((pid, born), ("Writer.exe".into(), bytes)))
            .collect(),
        ..Default::default()
    };
    let old = counters(&[(1, 1, 100), (2, 10, 200), (3, 1, 200), (4, 1, 100)]);
    let now = counters(&[
        (1, 1, 300),
        (2, 11, 700),
        (3, 1, 100),
        (4, 1, 100),
        (5, 1, 800),
    ]);
    assert!(process_deltas(&old, &now, 0).is_empty());
    let changes = process_deltas(&old, &now, 2500);
    assert_eq!(
        changes,
        [ProcessWrite {
            label: "Writer.exe".into(),
            pid: 1,
            bytes: 200,
            bytes_per_second: 80
        }]
    );
}

#[test]
fn compares_observed_file_metadata_and_groups_by_application() {
    let dir = Fixture::new();
    let roots = dir.roots();
    let app = dir.0.join("Editor");
    fs::create_dir_all(app.join("Cache")).unwrap();
    fs::write(app.join("Cache/part"), b"ab").unwrap();
    fs::write(app.join("old"), b"xyz").unwrap();
    fs::write(app.join("unchanged"), b"x").unwrap();
    let stop = AtomicBool::new(false);
    let before = inventory::read(&roots, &stop, true).unwrap();
    fs::write(app.join("Cache/part"), b"abcdef").unwrap();
    fs::remove_file(app.join("old")).unwrap();
    fs::write(app.join("new"), b"12").unwrap();
    fs::create_dir(dir.0.join("Player")).unwrap();
    fs::write(dir.0.join("Player/song"), b"1234").unwrap();
    let after = inventory::read(&roots, &stop, true).unwrap();
    let (rows, partial) = inventory::changes(&before, &after);
    assert!(!partial);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].label, "Player");
    assert_eq!(rows[0].added, 1);
    let row = &rows[1];
    assert_eq!(row.label, "Editor");
    assert_eq!((row.before, row.after, row.delta()), (6, 9, 3));
    assert_eq!(
        (row.added, row.removed, row.modified, row.uncertain),
        (1, 1, 1, 0)
    );
    assert!(row.complete);
    assert!(inventory::changes(&after, &after).0.is_empty());
}

#[test]
fn apps_installed_for_one_account_are_listed_one_by_one() {
    let dir = Fixture::new();
    let programs = dir.0.join("Programs");
    let write = |path: &str, bytes: &[u8]| {
        let path = programs.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    };
    let stop = AtomicBool::new(false);
    let read = || inventory::read(&dir.roots(), &stop, true).unwrap();
    let shown = |old: &inventory::Inventory, new: &inventory::Inventory| {
        let (rows, partial) = inventory::changes(old, new);
        assert!(!partial);
        rows.into_iter()
            .map(|row| (row.label.clone(), row.path.clone(), row.delta()))
            .collect::<Vec<_>>()
    };
    let row = |name: &str, delta| {
        let path = programs.join(name).to_string_lossy().into_owned();
        (name.to_owned(), path, delta)
    };
    // The first of them also makes the shared folder.
    let none = read();
    write("Editor/app.exe", b"12345");
    let first = read();
    assert_eq!(shown(&none, &first), [row("Editor", 5)]);
    write("Player/Data/song", b"1234");
    write("Editor/app.exe", b"12345678");
    let second = read();
    assert_eq!(shown(&first, &second), [row("Player", 4), row("Editor", 3)]);
    // Files beside the apps belong to none of them.
    write("notes.txt", b"12");
    let path = programs.to_string_lossy().into_owned();
    assert_eq!(shown(&second, &read()), [("Programs".to_owned(), path, 2)]);
}

#[test]
fn replacements_with_the_same_size_are_modifications_even_with_unchanged_time() {
    let dir = Fixture::new();
    let path = dir.0.join("program");
    fs::write(&path, b"old").unwrap();
    let written = fs::metadata(&path).unwrap().modified().unwrap();
    let stop = AtomicBool::new(false);
    let before = inventory::read(&dir.roots(), &stop, true).unwrap();
    let swap = dir.0.join("replacement");
    fs::write(&swap, b"new").unwrap();
    fs::File::options()
        .write(true)
        .open(&swap)
        .unwrap()
        .set_modified(written)
        .unwrap();
    fs::remove_file(&path).unwrap();
    fs::rename(swap, &path).unwrap();
    let after = inventory::read(&dir.roots(), &stop, true).unwrap();
    let (rows, partial) = inventory::changes(&before, &after);
    assert!(!partial);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].modified, rows[0].delta()), (1, 0));
}

#[test]
fn too_deep_subtrees_are_marked_partial_and_omitted() {
    let dir = Fixture::new();
    let mut deep = dir.0.join("App");
    for _ in 0..34 {
        deep.push("d");
    }
    fs::create_dir_all(&deep).unwrap();
    let stop = AtomicBool::new(false);
    let before = inventory::read(&dir.roots(), &stop, true).unwrap();
    fs::write(deep.join("unmeasured"), b"1234").unwrap();
    let after = inventory::read(&dir.roots(), &stop, true).unwrap();
    let (rows, partial) = inventory::changes(&before, &after);
    assert!(partial && rows.is_empty());
}

#[test]
fn missing_or_cancelled_inventory_never_looks_like_mass_deletion() {
    let dir = Fixture::new();
    let root = dir.0.join("Apps");
    fs::create_dir_all(root.join("Viewer")).unwrap();
    fs::write(root.join("Viewer/cache"), b"1234").unwrap();
    let roots = inventory::Roots {
        paths: vec![root.clone()],
        partial: false,
        ..Default::default()
    };
    let stop = AtomicBool::new(false);
    let before = inventory::read(&roots, &stop, false).unwrap();
    fs::rename(&root, dir.0.join("moved")).unwrap();
    let after = inventory::read(&roots, &stop, false).unwrap();
    let (rows, partial) = inventory::changes(&before, &after);
    assert!(partial && !rows[0].complete);
    assert_eq!(
        (rows[0].removed, rows[0].uncertain, rows[0].delta()),
        (0, 1, 0)
    );
    assert!(inventory::read(&roots, &stop, true).is_err());
    stop.store(true, Ordering::Release);
    assert_eq!(
        inventory::read(&roots, &stop, true).err().unwrap().kind(),
        io::ErrorKind::Interrupted
    );
}

#[cfg(unix)]
#[test]
fn link_target_changes_are_never_observed() {
    let dir = Fixture::new();
    let outside = Fixture::new();
    let app = dir.0.join("Viewer");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("old"), b"1234").unwrap();
    let stop = AtomicBool::new(false);
    let before = inventory::read(&dir.roots(), &stop, true).unwrap();
    fs::remove_file(app.join("old")).unwrap();
    fs::write(outside.0.join("other"), b"abc").unwrap();
    std::os::unix::fs::symlink(&outside.0, app.join("old")).unwrap();
    let after = inventory::read(&dir.roots(), &stop, true).unwrap();
    let (rows, partial, notes) = inventory::comparison(&before, &after);
    assert!(partial && !rows[0].complete);
    assert!(notes.iter().any(|n| n.stage == 2
        && n.location.ends_with("old")
        && n.reason == "Link recorded without following its target."));
    assert_eq!(
        (
            rows[0].added,
            rows[0].removed,
            rows[0].uncertain,
            rows[0].delta()
        ),
        (0, 0, 1, 0)
    );
}

fn wait_for<T>(mut poll: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(value) = poll() {
            return value;
        }
        assert!(Instant::now() < deadline, "worker timed out");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn synthetic_workers_observe_one_automatic_session_and_monitor_cancellation() {
    let mut monitor = Monitor::start(true).unwrap();
    let snapshot = wait_for(|| monitor.poll());
    assert!(!snapshot.processes.is_empty() && !snapshot.locations.is_empty());
    assert!(!monitor.is_finished());
    let stop = monitor.stop.clone();
    drop(monitor);
    assert!(stop.load(Ordering::Acquire));

    let (tx, rx) = mpsc::channel();
    let mut tracker = Tracker::start(true, "  Test installation  ".into(), move |_| {
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        Ok(SetupOutcome::Exited(0))
    })
    .unwrap();
    assert!(matches!(wait_for(|| tracker.poll()), TrackEvent::Running));
    assert!(
        tracker.poll().is_none(),
        "comparison started before setup exited"
    );
    tx.send(()).unwrap();
    assert!(matches!(
        wait_for(|| tracker.poll()),
        TrackEvent::Comparing { restart: false }
    ));
    let TrackEvent::Complete(report, None) = wait_for(|| tracker.poll()) else {
        panic!("expected sample result")
    };
    assert!(report.simulated);
    assert_eq!(report.label, "Test installation");
    assert!(tracker.poll().is_none());
    assert_eq!(session_label(" \n\t"), "Installation");
    assert_eq!(session_label(&"ü".repeat(300)).chars().count(), MAX_LABEL);
}

#[test]
fn axon_history_is_typed_bounded_and_preserves_unreadable_documents() {
    let dir = Fixture::new();
    let path = dir.0.join(FILE_NAME);
    let stop = AtomicBool::new(false);
    assert!(read_history(&path).unwrap().is_empty());
    let mut report = sample_install_report();
    assert!(update_history(&path, &report, &stop).is_err());
    assert!(!path.exists());
    report.simulated = false;
    report.after_free = None;
    for number in 0..=HISTORY {
        report.label = format!("安装 {number}");
        update_history(&path, &report, &stop).unwrap();
    }
    let sessions = read_history(&path).unwrap();
    assert_eq!(sessions.len(), HISTORY);
    assert_eq!(sessions[0], report);
    assert_eq!(sessions[HISTORY - 1].label, "安装 1");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("axondoc{") && text.contains(DOC_TYPE));
    assert!(update_history(&path, &report, &AtomicBool::new(true)).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
    let other = text.replace(DOC_TYPE, "spaceclarity/settings");
    fs::write(&path, &other).unwrap();
    assert!(update_history(&path, &report, &stop).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), other);
}

/// A session with `details` short observations and `rows` changed folders.
fn detailed_session(number: usize, details: usize, rows: usize) -> InstallReport {
    let mut report = sample_install_report();
    report.simulated = false;
    report.label = format!("Session {number}");
    report.observations = (0..details)
        .map(|i| Observation {
            location: format!("{i}"),
            reason: "r".into(),
            stage: 1,
            ..Default::default()
        })
        .collect();
    report.locations = vec![LocationChange::default(); rows];
    report
}

fn parses_within(text: &str, values: usize) -> bool {
    let mut options = serde_axon::Options::default();
    options.allow_header_profiles = false;
    options.limits.max_input = text.len();
    options.limits.max_values = values;
    options.limits.max_depth = 16;
    serde_axon::from_str_value_with(text, options).is_ok()
}

#[test]
fn the_value_limit_covers_every_valid_history() {
    // Every session with every permitted detail and changed folder needs
    // more bytes than a history may have, but still fits the value limit.
    let most = History {
        schema: 1,
        sessions: (0..HISTORY)
            .map(|n| detailed_session(n, 4097, MAX_ROWS))
            .collect(),
    };
    let text = crate::Core::storage::encode(&most, DOC_TYPE, 16 << 20).unwrap();
    assert!(text.len() > DOC_LIMIT);
    assert!(parses_within(&text, DOC_VALUES));
    // The largest history the writer can save reopens, though the general
    // limit refuses it.
    let largest = History {
        schema: 1,
        sessions: (0..HISTORY).map(|n| detailed_session(n, 2600, 0)).collect(),
    };
    let text = crate::Core::storage::encode(&largest, DOC_TYPE, DOC_LIMIT).unwrap();
    assert!(text.len() > DOC_LIMIT - DOC_LIMIT / 20);
    assert!(!parses_within(&text, 64 * 1024));
    validate_document(&text).unwrap();
    let dir = Fixture::new();
    let path = dir.0.join(FILE_NAME);
    crate::Core::storage::atomic_write(&path, &text, true).unwrap();
    let sessions = read_history(&path).unwrap();
    assert_eq!(sessions.len(), HISTORY);
    assert!(sessions.iter().all(|s| s.observations.len() == 2600));
}

#[test]
fn every_saved_history_reopens_through_the_thirteenth_detailed_session() {
    let dir = Fixture::new();
    let path = dir.0.join(FILE_NAME);
    let stop = AtomicBool::new(false);
    for number in 1..=HISTORY + 1 {
        let report = detailed_session(number, 3500, 0);
        update_history(&path, &report, &stop).unwrap();
        // The third and fourth writes used to save a history the reader refused.
        let sessions = read_history(&path).unwrap();
        assert_eq!(sessions.len(), number.min(HISTORY), "write {number}");
        assert_eq!(sessions[0].label, report.label);
        assert_eq!(sessions[0].locations, report.locations);
        if number <= 4 {
            assert!(sessions.iter().all(|s| s.observations.len() == 3500));
        } else {
            // Past the byte limit, details are shortened and marked as such.
            assert!(
                sessions
                    .iter()
                    .all(|s| s.observations.len() == 3500 || s.details_limited)
            );
        }
    }
    let sessions = read_history(&path).unwrap();
    assert_eq!(sessions.last().unwrap().label, "Session 2");
    assert!(sessions.iter().any(|s| s.details_limited));
}

#[test]
fn a_history_the_previous_limit_refused_is_read_and_extended() {
    // 0.14.9 could write this history, but not read it again.
    let history = History {
        schema: 1,
        sessions: (0..3).map(|n| detailed_session(n, 3500, 0)).collect(),
    };
    let text = crate::Core::storage::encode(&history, DOC_TYPE, DOC_LIMIT).unwrap();
    assert!(!parses_within(&text, 64 * 1024));
    let dir = Fixture::new();
    let path = dir.0.join(FILE_NAME);
    crate::Core::storage::atomic_write(&path, &text, true).unwrap();
    assert_eq!(read_history(&path).unwrap().len(), 3);
    let report = detailed_session(9, 3500, 0);
    update_history(&path, &report, &AtomicBool::new(false)).unwrap();
    let sessions = read_history(&path).unwrap();
    assert_eq!(sessions.len(), 4);
    assert_eq!(sessions[0], report);
}

#[test]
fn other_documents_keep_the_general_value_limit() {
    let history = History {
        schema: 1,
        sessions: (0..3).map(|n| detailed_session(n, 3500, 0)).collect(),
    };
    let text = crate::Core::storage::encode(&history, DOC_TYPE, DOC_LIMIT).unwrap();
    // Rewind now stores subfolders and drive counters. It has a separate
    // bound, while settings still use the general document limit.
    let settings = "spaceclarity/settings";
    let unrelated = text.replace(DOC_TYPE, settings);
    let error = crate::Core::storage::decode_doc::<History>(&unrelated, settings, DOC_LIMIT)
        .err()
        .unwrap();
    assert!(error.to_string().contains("too many values"), "{error}");
}

#[test]
fn rewind_has_its_own_value_limit_below_the_installation_log_limit() {
    let kind = "spaceclarity/history";
    for (n, fits) in [(70_000, true), (170_000, false)] {
        let text = crate::Core::storage::encode(&vec![1u8; n], kind, DOC_LIMIT).unwrap();
        let result =
            crate::Core::storage::decode_doc::<Vec<u8>>(&text, kind, crate::Core::history::LIMIT);
        if fits {
            assert_eq!(result.unwrap().len(), n);
        } else {
            let error = result.unwrap_err();
            assert!(error.to_string().contains("too many values"), "{error}");
        }
    }
}

#[test]
fn a_held_installation_history_is_never_replaced_by_a_new_one() {
    let dir = Fixture::new();
    let path = dir.0.join(FILE_NAME);
    let stop = AtomicBool::new(false);
    crate::Core::storage::hold(&dir.0, &["installations.axn2"]);
    let error = update_history(&path, &detailed_session(1, 1, 0), &stop).unwrap_err();
    assert!(error.to_string().contains("not been moved yet"), "{error}");
    assert!(!path.exists());
    crate::Core::storage::hold(&dir.0, &[]);
    update_history(&path, &detailed_session(2, 1, 0), &stop).unwrap();
    assert_eq!(read_history(&path).unwrap().len(), 1);
}

#[test]
fn an_invalid_new_session_leaves_every_saved_detail_alone() {
    let dir = Fixture::new();
    let path = dir.0.join(FILE_NAME);
    let stop = AtomicBool::new(false);
    update_history(&path, &detailed_session(1, 3500, 0), &stop).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    let mut invalid = detailed_session(2, 10, 0);
    invalid.finished = invalid.started - 1;
    assert!(update_history(&path, &invalid, &stop).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), text);
}

#[test]
fn cancelled_failed_or_unobservable_installers_do_not_create_reports() {
    for outcome in [
        Ok(SetupOutcome::NoProcess),
        Ok(SetupOutcome::Incomplete),
        Ok(SetupOutcome::Exited(1602)),
        Ok(SetupOutcome::Exited(1223)),
        Ok(SetupOutcome::Exited(1603)),
        Err(io::Error::from_raw_os_error(1223)),
        Err(io::ErrorKind::PermissionDenied.into()),
    ] {
        let mut tracker = Tracker::start(true, "unconfirmed".into(), move |_| outcome).unwrap();
        assert!(matches!(wait_for(|| tracker.poll()), TrackEvent::Running));
        assert!(matches!(wait_for(|| tracker.poll()), TrackEvent::Failed(_)));
        assert!(tracker.poll().is_none());
    }
}

#[test]
fn incomplete_observation_does_not_report_a_missing_process() {
    let message = |outcome| {
        let (tx, _rx) = mpsc::channel();
        track(true, "setup".into(), &AtomicBool::new(false), &tx, |_| {
            Ok(outcome)
        })
        .unwrap_err()
        .to_string()
    };
    assert_ne!(
        message(SetupOutcome::Incomplete),
        message(SetupOutcome::NoProcess)
    );
}

#[test]
fn restart_exit_codes_flag_the_automatic_comparison() {
    for code in [1641, 3010] {
        let mut tracker = Tracker::start(true, "reboot".into(), move |_| {
            Ok(SetupOutcome::Exited(code))
        })
        .unwrap();
        assert!(matches!(wait_for(|| tracker.poll()), TrackEvent::Running));
        assert!(matches!(
            wait_for(|| tracker.poll()),
            TrackEvent::Comparing { restart: true }
        ));
        assert!(matches!(
            wait_for(|| tracker.poll()),
            TrackEvent::Complete(_, None)
        ));
    }
}

#[test]
fn cancellation_before_handoff_never_runs_setup() {
    let (tx, rx) = mpsc::channel();
    assert!(
        track(
            true,
            "stop".into(),
            &AtomicBool::new(true),
            &tx,
            |_| panic!("cancelled launch")
        )
        .is_err()
    );
    assert!(rx.try_recv().is_err());
}

#[test]
fn dropping_tracker_interrupts_wait_without_a_second_launch() {
    let (done, observed) = mpsc::channel();
    let mut tracker = Tracker::start(true, "stop".into(), move |stop| {
        let until = Instant::now() + Duration::from_secs(5);
        while !stop.load(Ordering::Acquire) && Instant::now() < until {
            thread::sleep(Duration::from_millis(5));
        }
        done.send(stop.load(Ordering::Acquire)).unwrap();
        Ok(SetupOutcome::Incomplete)
    })
    .unwrap();
    assert!(matches!(wait_for(|| tracker.poll()), TrackEvent::Running));
    drop(tracker);
    assert!(observed.recv_timeout(Duration::from_secs(6)).unwrap());
}

#[test]
fn process_snapshot_reads_past_4096_and_ranks_late_writers() {
    let stop = AtomicBool::new(false);
    let collect = |factor: u64| {
        let mut ids = 0..=8192;
        collect_counters(
            &stop,
            || Ok(ids.next()),
            |pid| Some((7, "Task.exe".into(), factor * u64::from(pid))),
            || false,
            PROCESS_BUDGET,
        )
    };
    let before = collect(1);
    let after = collect(2);
    assert!(!incomplete_interval(&before, &after));
    assert_eq!(after.rows.len(), 8192);
    let ranked = process_deltas(&before, &after, 1000);
    assert_eq!(ranked.len(), 40);
    assert_eq!((ranked[0].pid, ranked[39].pid), (8192, 8153));
}

#[test]
fn process_sampling_distinguishes_exact_end_from_budget_and_native_failure() {
    let stop = AtomicBool::new(false);
    for (end, partial) in [
        (Ok(None), false),
        (Ok(Some(2)), true),
        (Err(io::Error::other("snapshot failed")), true),
    ] {
        let mut ids = [Ok(Some(1)), end].into_iter();
        let sample = collect_counters(
            &stop,
            || ids.next().unwrap(),
            |pid| {
                assert_eq!(pid, 1);
                Some((7, "abc".into(), 3))
            },
            || false,
            ENTRY_COST + 3,
        );
        assert_eq!(sample.rows.len(), 1);
        assert_eq!(sample.partial, partial);
        assert_eq!(incomplete_interval(&sample, &Counters::default()), partial);
        assert_eq!(incomplete_interval(&Counters::default(), &sample), partial);
    }
    let sample = collect_counters(&stop, || Ok(Some(1)), |_| None, || false, 2 * ENTRY_COST);
    assert_eq!(sample.unreadable, 2);
    assert!(sample.partial);
    let sample = collect_counters(
        &stop,
        || Ok(Some(1)),
        |_| Some((7, "too long".into(), 3)),
        || false,
        ENTRY_COST + 1,
    );
    assert!(sample.partial && sample.rows.is_empty());
}

#[test]
fn process_sampling_respects_cancellation_deadlines_and_unavailable_processes() {
    let stop = AtomicBool::new(false);
    let expired = collect_counters(&stop, || panic!(), |_| panic!(), || true, PROCESS_BUDGET);
    assert!(expired.partial);
    let mut ids = [0, 1, 2].into_iter();
    let denied = collect_counters(
        &stop,
        || Ok(ids.next()),
        |pid| (pid == 2).then(|| (7, "ok".into(), 4)),
        || false,
        PROCESS_BUDGET,
    );
    assert!(!denied.partial);
    assert_eq!((denied.unreadable, denied.rows.len()), (1, 1));
    assert!(incomplete_interval(&denied, &Counters::default()));
    let cancelled = collect_counters(
        &stop,
        || {
            stop.store(true, Ordering::Release);
            Ok(Some(7))
        },
        |_| panic!(),
        || false,
        PROCESS_BUDGET,
    );
    assert!(cancelled.partial && cancelled.rows.is_empty());
    let stopped = collect_counters(&stop, || panic!(), |_| panic!(), || false, PROCESS_BUDGET);
    assert!(stopped.partial && stopped.rows.is_empty());
}

#[test]
fn clipped_snapshots_revisit_each_group_and_reach_the_last_writer() {
    let mut sampler = Sampler::new();
    let mut previous = Counters::default();
    let mut seen = Vec::new();
    let mut snapshots = 0;
    for tick in 0..6 {
        let current = sampler.poll(
            &previous,
            &AtomicBool::new(false),
            || {
                snapshots += 1;
                Ok((1..=5).map(Ok))
            },
            |pid| Some((9, String::new(), u64::from(pid) * tick)),
            || false,
            2 * ENTRY_COST,
        );
        assert!(current.partial && current.batched);
        seen.extend(
            process_deltas(&previous, &current, 1000)
                .into_iter()
                .map(|r| r.pid),
        );
        previous = current;
    }
    seen.sort_unstable();
    assert_eq!(seen, [1, 2, 3, 4, 5]);
    assert_eq!(snapshots, 1);
    assert!(sampler.source.is_none());
}

#[test]
fn unreadable_image_name_keeps_process_counters_without_guessing_a_path() {
    assert_eq!(process_label(42, None), "PID 42");
    assert_eq!(process_label(42, Some(Path::new(""))), "PID 42");
    assert_eq!(
        process_label(42, Some(Path::new("bin/Writer.exe"))),
        "Writer.exe"
    );
    let before = Counters {
        rows: [((42, 8), (process_label(42, None), 70))].into(),
        ..Default::default()
    };
    let after = Counters {
        rows: [((42, 8), (process_label(42, None), 85))].into(),
        ..Default::default()
    };
    let changes = process_deltas(&before, &after, 1000);
    assert_eq!(changes[0].bytes, 15);
    assert_eq!(changes[0].label, "PID 42");
}

#[test]
fn failed_snapshot_and_unreadable_counter_are_not_reported_as_batches() {
    let mut sampler = Sampler::new();
    let cancel = AtomicBool::new(false);
    let failed = sampler.poll(
        &Counters::default(),
        &cancel,
        || Ok([Err(io::Error::other("snapshot unavailable"))].into_iter()),
        |_| panic!("No PID to query"),
        || false,
        PROCESS_BUDGET,
    );
    assert!(failed.partial && !failed.batched);
    let denied = sampler.poll(
        &failed,
        &cancel,
        || Ok([Ok(3)].into_iter()),
        |_| None,
        || false,
        PROCESS_BUDGET,
    );
    assert_eq!(denied.unreadable, 1);
    assert!(!denied.batched);
    assert!(incomplete_interval(&failed, &denied));
}

#[test]
fn old_history_without_observations_and_oversized_issue_lists() {
    let dir = Fixture::new();
    let path = dir.0.join(FILE_NAME);
    let stop = AtomicBool::new(false);
    let mut report = sample_install_report();
    report.simulated = false;
    report.observations.clear();
    update_history(&path, &report, &stop).unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("observations") && !text.contains("details_limited"));
    assert_eq!(read_history(&path).unwrap()[0], report);
    let mut item = sample_install_report().observations.remove(0);
    // Force the raw paths alone over the document budget, independent of layout.
    item.location = "x".repeat(DOC_LIMIT / 3000 + 1);
    report.observations = vec![item; 3000];
    update_history(&path, &report, &stop).unwrap();
    let saved = read_history(&path).unwrap();
    assert_eq!(saved.len(), 2);
    assert!(saved[0].details_limited && !saved[0].observations.is_empty());
    assert_eq!(saved[0].locations, report.locations);
    assert!(saved[1].observations.is_empty());
}
