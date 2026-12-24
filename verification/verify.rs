// SPDX-License-Identifier: GPL-3.0-only
//! Build from the repository root using the Windows resources in verification/verify.rc.
//! See docs/WINDOWS-VERIFICATION.md for the build commands.
//! Run only named non-destructive cases. Never run an unfiltered test binary.
//! This list is the only list of these checks. The guide runs this program.
use std::{
    env, io,
    process::{Command, ExitCode},
};

// The version of the source this verifier was built from, so its report
// can't name another release.
fn version() -> &'static str {
    let manifest = include_str!("../Cargo.toml");
    manifest
        .split("\n[")
        .find(|section| section.starts_with("[package]") || section.starts_with("package]"))
        .and_then(|package| {
            package.lines().find_map(|line| {
                let value = line.trim().strip_prefix("version")?.trim_start();
                value.strip_prefix('=')?.trim().strip_prefix('"')?.strip_suffix('"')
            })
        })
        .unwrap_or("unknown")
}

const CHECKS: &[(&str, &str)] = &[
    (
        "Standard Windows account",
        "Core::platform::startup::native::tests::native_token_matches_session_policy",
    ),
    (
        "Startup registration and rollback in a temporary key",
        "Core::platform::startup::native::tests::volatile_registry_round_trip_and_rollback",
    ),
    (
        "Single-instance activation",
        "MainWindow::instance::imp::interactive_duplicates_wake_once_and_background_duplicates_stay_quiet",
    ),
    (
        "Standard and administrator scan coverage",
        "Core::catalog::catalogue_fixtures::readable_windows_targets_are_offered_in_both_modes_and_only_preselected_when_elevated",
    ),
    (
        "Windows Shell item identity",
        "Core::platform::win::recycle::tests::guard_rejects_permanent_deletion_and_another_files_identity",
    ),
    (
        "Recycle Bin size error detection",
        "Core::platform::tests::only_a_specific_shell_size_failure_allows_an_item_prompt",
    ),
    (
        "Intact AppData folder handoff",
        "Core::engine::tests::recycle_leftover_hands_off_one_intact_directory_including_empty_children",
    ),
    (
        "Folder changed after review",
        "Core::engine::tests::leftover_rechecks_children_at_handoff_and_after_oversize_consent",
    ),
    (
        "Oversized folder consent",
        "Core::engine::tests::oversized_folder_requires_fresh_consent_and_matching_contents",
    ),
    (
        "Oversized download consent",
        "Core::engine::tests::oversized_download_is_permanent_only_after_consent_and_fresh_verification",
    ),
    (
        "Account data never replaces or adopts an existing entry",
        "Core::storage::user_data::tests::account_data_never_replaces_or_adopts_an_existing_entry",
    ),
    (
        "The account’s settings reopen after a restart",
        "Core::storage::user_data::tests::account_data_reopens_the_same_account_directory",
    ),
    (
        "Top-level installers and skipped links",
        "Core::catalog::catalogue_fixtures::download_frames_limit_installers_to_root_and_skip_links",
    ),
    (
        "Incomplete application inventory",
        "Core::catalog::catalogue_fixtures::partial_app_inventory_retains_known_names_and_allows_manual_review",
    ),
    (
        "Live Activity and Install Tracker availability",
        "ViewModels::activity::tests::windows_activity_is_available_in_every_process_role",
    ),
    (
        "Elevated installer confirmation without running setup",
        "Core::platform::win::installer::tests::only_an_elevated_handoff_needs_consent_for_the_exact_selection",
    ),
    (
        "Disk Atlas beyond 40 files",
        "Core::spacemap::tests::aggregates_folders_and_orders_biggest_files",
    ),
    (
        "Read an AXON Next document over 64 MiB as plain text",
        "Core::document::tests::markup_free_viewer_accepts_a_document_larger_than_64_mib",
    ),
    (
        "Ten Windows icon sizes and matching app artwork",
        "Controls::card::tests::packaged_and_exported_icons_have_native_tray_and_explorer_frames",
    ),
    (
        "Circular logo on result cards",
        "Controls::card::tests::result_card_uses_the_multicolour_storage_ring",
    ),
    (
        "Windows display languages for Canadian French and English",
        "Core::localise::tests::windows_display_language_ids_select_the_matching_translation",
    ),
    (
        "Duplicate copies replaced with hard links",
        "Core::engine::duplicates::tests::copies_become_other_names_for_the_one_that_stays",
    ),
    (
        "Compression with every method",
        "Core::engine::compact::tests::windows_stores_a_file_with_every_method",
    ),
    (
        "The owner of a file",
        "Core::platform::owner::tests::a_file_has_the_account_that_made_it",
    ),
];

/// The names in a test executable's `--list` output.
fn inventory(listing: &str) -> Vec<&str> {
    listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .collect()
}

/// Checks this list names that the test executable doesn't have exactly
/// once, such as a test that was renamed.
fn absent<'a>(names: &[&str]) -> Vec<(&'a str, &'a str)> {
    CHECKS
        .iter()
        .copied()
        .filter(|(_, test)| names.iter().filter(|name| *name == test).count() != 1)
        .collect()
}

// A check that couldn't establish its result in this session doesn't pass.
fn passed(status: bool, output: &str) -> bool {
    status
        && !output.lines().any(|line| line.starts_with("INCONCLUSIVE:"))
        && output
            .lines()
            .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;"))
}

fn check() -> io::Result<bool> {
    let suite = env::current_exe()?.with_file_name("SpaceClarity-Windows-Tests.exe");
    println!("SpaceClarity {}  |  Windows verification\n", version());
    println!("These checks use test files and an isolated registry key.");
    println!("They do not change startup settings or clean your PC.\n");
    // Compare this list with the tests the executable actually contains
    // before running any of them.
    let listing = Command::new(&suite).arg("--list").output()?;
    let listed = String::from_utf8_lossy(&listing.stdout);
    let missing = absent(&inventory(&listed));
    if !listing.status.success() || !missing.is_empty() {
        eprintln!("The test executable doesn't match this verifier. Build both from the same source.");
        for (label, test) in missing {
            eprintln!("  MISSING   {label}\n            {test}");
        }
        return Ok(false);
    }
    let mut count = 0;
    for &(label, test) in CHECKS {
        let result = Command::new(&suite)
            .args([
                test,
                "--exact",
                "--test-threads=1",
                "--color",
                "never",
                "--nocapture",
            ])
            .output()?;
        let out = String::from_utf8_lossy(&result.stdout);
        if test == CHECKS[0].1 && !out.contains("elevated false") {
            eprintln!(
                "Unable to verify a standard session. Open this verifier without administrator privileges."
            );
            eprintln!("{out}{}", String::from_utf8_lossy(&result.stderr));
            return Ok(false);
        }
        if passed(result.status.success(), &out) {
            println!("  PASS   {label}");
            count += 1;
        } else {
            eprintln!(
                "  FAIL   {label}\n{out}{}",
                String::from_utf8_lossy(&result.stderr)
            );
        }
    }
    println!("\n{count} of {} checks passed.", CHECKS.len());
    println!(
        "Sign-in, UAC, real folder restoration and oversized prompts still require the interactive checks in docs/WINDOWS-VERIFICATION.md."
    );
    Ok(count == CHECKS.len())
}

fn main() -> ExitCode {
    let result = check().unwrap_or_else(|e| {
        eprintln!("Could not run Windows checks. Keep both verification executables together. {e}");
        false
    });
    if !env::args_os().any(|arg| arg == "--no-pause") {
        println!("Press Enter to close.");
        let _ = io::stdin().read_line(&mut String::new());
    }
    if result {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[test]
fn every_check_must_exist_once_in_the_compiled_inventory() {
    let mut listing: String = CHECKS.iter().map(|(_, test)| format!("{test}: test\n")).collect();
    listing.push_str("Core::other::tests::unrelated: test\n\n22 tests, 0 benchmarks\n");
    assert!(absent(&inventory(&listing)).is_empty());
    // A renamed test is reported, and so is a name listed twice.
    let renamed = listing.replace(CHECKS[10].1, "Core::storage::renamed");
    assert_eq!(absent(&inventory(&renamed)), [CHECKS[10]]);
    let twice = format!("{listing}{}: test\n", CHECKS[3].1);
    assert_eq!(absent(&inventory(&twice)), [CHECKS[3]]);
    // Names are unique within this list too.
    for (i, (_, test)) in CHECKS.iter().enumerate() {
        assert!(!CHECKS[i + 1..].iter().any(|(_, other)| other == test), "{test}");
    }
}

#[test]
fn the_report_names_the_version_being_verified() {
    let version = version();
    assert!(version.split('.').count() == 3 && version.split('.').all(|part| part.parse::<u32>().is_ok()));
}

#[test]
fn require_one_real_pass() {
    let ok = "test result: ok. 1 passed; 0 failed; 0 ignored; 4 filtered out;";
    assert!(passed(true, ok));
    assert!(!passed(false, ok));
    assert!(!passed(
        true,
        "test result: ok. 0 passed; 0 failed; 0 ignored;"
    ));
    assert!(!passed(
        true,
        "test result: FAILED. 0 passed; 1 failed; 0 ignored;"
    ));
    let skipped = format!("INCONCLUSIVE: this test needs a standard, non-elevated session.\n{ok}");
    assert!(!passed(true, &skipped));
}
