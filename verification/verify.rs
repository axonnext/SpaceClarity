// SPDX-License-Identifier: GPL-3.0-only
//! Build from the repository root using the Windows resources in verification/verify.rc.
//! See docs/WINDOWS-VERIFICATION.md for the cross-build commands.
//! Run only named non-destructive cases. Never run an unfiltered test binary.
use std::{
    env, io,
    process::{Command, ExitCode},
};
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
        "Application data rejects collisions and missing Data directories",
        "Core::storage::user_data::tests::installed_data_rejects_collisions_and_unprovisioned_roots",
    ),
    (
        "The account’s installed settings reopen after a restart",
        "Core::storage::user_data::tests::installed_data_reopens_the_same_account_directory",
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
];

fn passed(status: bool, output: &str) -> bool {
    status
        && output
            .lines()
            .any(|line| line.starts_with("test result: ok. 1 passed; 0 failed; 0 ignored;"))
}

fn check() -> io::Result<bool> {
    let suite = env::current_exe()?.with_file_name("SpaceClarity-Windows-Tests.exe");
    println!("SpaceClarity 0.14.6  |  Windows verification\n");
    println!("These checks use test files and an isolated registry key.");
    println!("They do not change startup settings or clean your PC.\n");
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
}
