# SpaceClarity 0.14.9 on Windows

Run the Windows x64 installer on a disposable Windows 10 or 11 system and approve the administrator prompt. Launch SpaceClarity from Start. Run the source-level checks below from a separate checkout of the same version.

These are verification instructions. A successful cross-build or a run on Linux does not verify Windows sign-in, UAC or Shell behaviour. Record each test separately on a disposable Windows 10 or 11 x64 account. For cleanup checks, use a virtual machine with a restore point and no personal data.

## Run the Windows source checks

Open a standard PowerShell window in the repository root with the [Windows build tools](../README.md#build-from-source) installed. The following commands build the console test binary, locate it through Cargo, and run the named tests. Use the desktop checklist below for installer and app interactions.

```powershell
$ErrorActionPreference = 'Stop'
$messages = & cargo test --locked --bin spaceclarity --no-run --message-format=json
if ($LASTEXITCODE -ne 0) { throw 'Could not build the Windows test binary.' }
$tests = @($messages | ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.target.name -eq 'spaceclarity' -and $_.executable })
if ($tests.Count -ne 1) { throw 'Expected one SpaceClarity test executable.' }
$exe = $tests[0].executable
$cases = @(
  'Core::platform::startup::native::tests::native_token_matches_session_policy'
  'Core::platform::startup::native::tests::volatile_registry_round_trip_and_rollback'
  'MainWindow::instance::imp::interactive_duplicates_wake_once_and_background_duplicates_stay_quiet'
  'Core::catalog::catalogue_fixtures::readable_windows_targets_are_offered_in_both_modes_and_only_preselected_when_elevated'
  'Core::platform::win::recycle::tests::guard_rejects_permanent_deletion_and_another_files_identity'
  'Core::platform::tests::only_a_specific_shell_size_failure_allows_an_item_prompt'
  'Core::engine::tests::recycle_leftover_hands_off_one_intact_directory_including_empty_children'
  'Core::engine::tests::leftover_rechecks_children_at_handoff_and_after_oversize_consent'
  'Core::engine::tests::oversized_folder_requires_fresh_consent_and_matching_contents'
  'Core::engine::tests::oversized_download_is_permanent_only_after_consent_and_fresh_verification'
  'Core::storage::user_data::tests::installed_data_rejects_collisions_and_unprovisioned_roots'
  'Core::storage::user_data::tests::installed_data_reopens_the_same_account_directory'
  'Core::catalog::catalogue_fixtures::download_frames_limit_installers_to_root_and_skip_links'
  'Core::catalog::catalogue_fixtures::partial_app_inventory_retains_known_names_and_allows_manual_review'
  'ViewModels::activity::tests::windows_activity_is_available_in_every_process_role'
  'Core::platform::win::installer::tests::only_an_elevated_handoff_needs_consent_for_the_exact_selection'
  'Core::spacemap::tests::aggregates_folders_and_orders_biggest_files'
  'Core::document::tests::markup_free_viewer_accepts_a_document_larger_than_64_mib'
  'Controls::card::tests::packaged_and_exported_icons_have_native_tray_and_explorer_frames'
  'Controls::card::tests::result_card_uses_the_multicolour_storage_ring'
  'Core::localise::tests::windows_display_language_ids_select_the_matching_translation'
)
foreach ($case in $cases) {
  & $exe $case --exact --test-threads=1 --color never --nocapture |
    Tee-Object -Variable output
  if ($LASTEXITCODE -ne 0 -or !($output -match '^test result: ok\. 1 passed; 0 failed; 0 ignored;')) {
    throw "Missing or failed Windows check $case"
  }
  if ($case -eq $cases[0] -and !($output -match 'elevated false')) {
    throw 'Run the full set from a non-elevated PowerShell window.'
  }
}
"Passed $($cases.Count) checks on $([Environment]::OSVersion.VersionString)"
```

The first check reads the current access token. An administrator account using a normal PowerShell window usually runs with a non-elevated token. Elevation can cause user-only fixture checks to return early, so the loop stops before counting those results.

The registry test uses a new volatile key named `HKCU\Software\SpaceClarity-RegistryTest-…`. It verifies quoted Unicode commands, read-back, rollback after a failed save, conflicts and a simulated disabled entry. It removes the key on exit. The real sign-in and Windows approval keys stay unchanged. The instance test uses process-specific objects.

The language check tests how SpaceClarity translates Windows display language IDs into interface languages. It leaves your Windows preferences unchanged. Check the app and report viewer under real display languages in step 6 below.

The document check parses a synthetic AXON Next file larger than 64 MiB in memory and verifies that the reader extracts the label and value. The desktop checks below cover how the app displays that text. Other checks use synthetic data in the test account’s temporary folder. They exercise Windows Shell item identities, locking, the size error code, cancellation, changed contents and the complete directory handoff. The folder handoff uses a simulated bin. The confirmation tests supply predetermined answers. They cannot establish that Windows actually displayed a prompt or restored a folder.

The installer smoke test uses two disposable standard accounts. It checks account-specific saves and reopens, migration from the previous version’s Desktop folder, repair, removal and reinstallation at the same path.

## Verify the administrator token

In an elevated PowerShell window in the same disposable environment, set `$exe` to the full test executable path reported by Cargo above. Run these two checks. Expect `elevated true` in the first result and one passing test per command. The second check verifies that the personal-data scope ends after an operation. If a linked account is unavailable, it verifies that the scope refuses entry. Only an interactive check can distinguish that refusal from a successful combined scan.

```powershell
& $exe 'Core::platform::startup::native::tests::native_token_matches_session_policy' --exact --nocapture
& $exe 'Core::catalog::access::tests::user_scope_reverts_after_success_error_and_nested_access' --exact
```

## Check the circular logo

Launch the installed SpaceClarity from Start or the desktop shortcut in the test account. Look for the five-colour ring, three bars and drive on the executable in Explorer, the taskbar, the title bar, the app header and About. Enable the tray option, close the main window and reopen it from the notification area. Check the icon at the available display scales with both light and dark Windows themes. Confirm that the teal handle remains visible against the taskbar and notification area, even at the smallest icon size. Open the offline help and compare its tab icon, header, illustration and screenshots with the app. Use a demo cleanup to check the result card without touching real files.

## Check About and offline help

1. Open **About**. Confirm the SpaceClarity name and icon appear only in the window header. Check that the card starts with the version and licence. Confirm **0.14.9** and **GPL-3.0-only** appear together. Look for the red GNU GPLv3 logo below the version. In both themes at 880 × 620 and 1180 × 800, click the left, centre and right of the logo. Confirm that no browser, document or other screen opens. Tab through the controls and confirm the licence text takes focus while the logo does not. Check that `LICENSE` contains the full GNU GPL version 3 text. Check that the Rust logo sits beside **Rust** and the AXON Next logo appears between Rust and the Slint credit. Check for the angular emblem on the left, red and green illuminated circuits and transparent spaces between the letters. The previous dark frame should be absent. At the minimum window size, verify that the banner, the Rust logo and label, the Slint credit and **Open Help** are visible in Light and Dark modes.
2. Disconnect from the network. Select **GPL-3.0-only** in **About** and confirm the browser opens the local `GPLv3.html` page. Follow a link to a numbered section. Return to **About** and select **Open Help**. Confirm that the default browser opens the local **SpaceClarity Help** guide for **0.14.9**. Enlarge and reduce a screenshot, then follow a topic link. Check that the guide’s **GPL-3.0-only** link opens the same local licence.

## Verify the desktop application

1. **Sign-in.** Start the app normally. Enable **Start with Windows**, exit fully and sign out. Sign back in and verify a single tray icon and no foreground window. Disable the entry in Windows Startup Apps, sign in again and check that the app respects the change. Re-enable it in Windows, switch off startup in SpaceClarity and check the next sign-in.
2. **Administrator scans.** Scan normally. Check that readable Windows leftovers with eligible files appear unchecked. Decline **Restart as Administrator** once and verify that nothing was removed. Approve it on the second attempt using the same account. Verify that the combined review contains personal items and the eligible Windows locations, with only the latter group changing its selection default. Cancel the review. Repeat with another administrator’s credentials if available. Check that personal cleanup and weekly personal checks stay out of that session.
3. **Whole folders.** In the disposable profile, use a uniquely named, unmatched AppData folder containing at least 50 MiB, a nested file and an empty subfolder. All modification dates, including those of the directories, must be older than 90 days. Enable recycling for downloads and AppData, clear every other category, including the existing Recycle Bin selection, and select only that folder. Check that Explorer shows one restorable folder in the Recycle Bin. Restore it and compare the full tree and hashes. Repeat with a new file added after the scan. The changed tree must remain in place.
4. **Oversized items.** In the disposable environment, use an eligible old installer on a volume with a smaller Recycle Bin allowance than the file. Keep recycling enabled and review only that file. When the Shell reports the specific size error, check the path, size and default **No** in the second confirmation. Test **No**, **Cancel** and Escape on separate attempts. The original file must remain. Use **Yes** only on an expendable fixture and verify the permanent-removal receipt. A generic failure or a lock must never trigger that prompt. If the Shell returns a different error, record the result as unverified for the size prompt.
5. **Lifetime total.** Compare Home and Settings before cleanup, after recycling and after permanently removing a known test file. Recycling alone must leave the total unchanged. A confirmed permanent removal must increase it by the recorded bytes. Reopen SpaceClarity normally and check that the value persists.
6. **Settings and reports.** Open **Settings → Application → Language**. Check that **Windows (Auto)**, **English** and **Français (Canada)** come first. Verify that **Português (Brasil)**, **Tiếng Việt**, **Русский** and **简体中文** are also available. Verify the default remains **Windows (Auto)**.

   With **Windows (Auto)** selected, start the app and open a report separately under each Windows display language. Check both windows against the table.

   | Windows display language | Expected interface |
   | --- | --- |
   | French (Canada) (`fr-CA`) | Français (Canada) |
   | English (Canada) (`en-CA`) | English |
   | French (France) (`fr-FR`) | English (fallback) |

   Verify that the saved preference remains `language: "auto"`. Changing only the region or keyboard layout must leave the app language unchanged. On the `fr-CA` account, choose **English**, restart and confirm that both windows use English. Choose **Windows (Auto)** again and check that Canadian French returns.

   On the `en-CA` account, select **Français (Canada)** in **Settings → Application → Language**. Verify **Accueil**, **Rapports** and **Paramètres**, restart and check that the language is still selected. Confirm that `settings.axn2` in the account’s `%LOCALAPPDATA%\SpaceClarity` folder contains `language: "fr-CA"`. Open a report directly and check the viewer language. Under **Paramètres → Application → Langue**, select **English** to switch back. In both session types, change the language, switch recycling off and back on, then save a scan. Close the saved-report popup and reopen the file in Reports. Exit fully, reopen this copy and verify the changes and history. Check the tray and sign-in preference under the launching account. Test the same desktop account first. If another administrator is available, repeat using a disposable account with its own data folder in its profile.
7. **Account data in the profile.** As the test account, save a scan and a text copy. Verify the settings, history and reports in `%LOCALAPPDATA%\SpaceClarity`, and reopen the saved scan. In the folder’s **Properties → Security → Advanced**, check that the test account is the owner and that only OWNER RIGHTS and SYSTEM have access. Repeat as a second standard account. Confirm that its files are in its own profile and that it cannot open the first account’s folder. Check both the default Program Files installation and a custom installation on a local fixed drive, and confirm that neither installation folder contains `Data`. Uninstall through Windows Settings and verify that both account folders survive. Reinstall to a different location and reopen the original documents.
8. **Install Tracker and Live Activity.** Use a trusted test installer. Start tracking in an elevated session. After the baseline, decline the launch and verify that setup stays closed. Repeat and approve the exact installer. Verify automatic comparison after completion. Start Live Activity, observe the counters, inspect any partial readings and stop monitoring. Repeat in an ordinary session.
9. **Downloads and unverified folders.** In the disposable Downloads folder, place one test installer at the top level and another in a subfolder. Set their creation and modification times to more than seven days ago. Only the top-level file should appear in **Old Installers**, unchecked. In the subfolder, compare a ZIP and an EXE that are each at least 250 MiB and whose creation, modification and access times are all more than 30 days old. Only the ZIP should appear in **Large Downloads**, unchecked. If the installed app list is incomplete, inspect **Unverified App Folders**, select a test folder and verify the warning in Review Cleanup. Cancel and confirm the folder remains. Never create this condition by damaging the registry.
10. **Large maps.** In **Disk Atlas**, map a disposable volume with more than 40 files and, where resources allow, more than 400,000 folders. Compare measured paths and counts with a known inventory. Check that you can open files in the current folder, inspect any unreadable entries and return to the parent folder.
11. **View Reports.** In a normal English session, choose **Reports**. With no report open, check that the page heading is **Reports** and the prompt reads “Open a report to read it as plain text here.” Choose **Open Report** and select `demo-sample_report.axn2`. Confirm the heading changes to **View Reports** and **Plain Text** opens automatically. Read the scan time, findings, paths and sizes inside SpaceClarity. Check that the page shows no AXON field syntax such as `axondoc{` or `document_type:`. Compare the first and last entries with the report tables. Check that the bundled example has **Cleanup Candidates**, **Folders**, **Largest Files**, both candidate totals and **Drive Mapped**. From **Plain Text**, choose **Browse Saved Disk Atlas** and verify the recorded folders open without a scan. Select **Close Report** and check that the **Reports** heading returns. Drop the same file onto `spaceclarity.exe` and check that the window title is **View Reports — SpaceClarity** and the heading is **View Reports**. Use **Disk Atlas** to map a disposable drive, disconnect it and reopen the report from the account data folder. Verify that no new scan starts. Repeat with a report larger than 64 MiB when available. Reading a document should never require exporting a copy or opening an external editor.
12. **Other AXON Next documents.** Use **Open Report** to open a test copy of `settings.axn2` containing values different from the active preferences. Confirm that **View Reports** displays readable labels and values, that closing it leaves preferences unchanged and that no new file is required. Try a malformed document and verify that the app explains where parsing failed without applying any values.
13. **Names and layout.** Run **Scan My PC** with a known eligible cleanup candidate. Use **Disk Atlas** to map a disposable test drive in the same session. Check the names begin with `Cleanup-Scan-` and `Disk-Atlas-` respectively. Verify the counts, the mapped drive letter and local timestamps. Open the bundled report through **Open Report** in a normal session and choose **Save Report**. Expect `Combined-Scan-C-7-Findings-20700-Files-` and the local time of the copy. In Notepad, turn off word wrap. Look for indented field names and one path per line. Check that the bundled file contains `created: ^2026-12-05T17:54:48-06:00`. In the two fresh reports, verify that the unquoted value begins with a caret, separates the date and time with `T` and includes the local UTC offset in effect at scan time. Verify that the scan time is the value itself, without a numeric timestamp or trailing date comment. Save a copy of a fresh scan, then confirm the new filename shows the local save time, the document still records the same scan instant and **Saved Reports** orders the files by time.
14. **Separate desktop reports.** In the disposable profile on the system drive, create a uniquely named folder with a 1 MiB file and a subfolder containing a 3 MiB file. Put both outside the cleanup locations. Run **Home → Scan My PC** with an eligible cleanup candidate. Open the result in **Reports**. Check that the cleanup table and candidate totals are available, with no drive map, map tabs or **Browse Saved Disk Atlas** button. Confirm that the fixture paths are absent. Open **Disk Atlas** and map the system drive. Open its report and confirm that it has no **Cleanup Candidates** tab or candidate totals. Search **Folders** for the unique name. The parent should show two files totalling 4 MiB and the subfolder one file totalling 3 MiB. Search **Largest Files** for the same name and check both full paths and sizes, with the larger file first. Clear the search, compare the root size and file count with **Drive Mapped** and open the saved map from that card. Check both mouse and keyboard activation. Rename the test folder, restart the app and reopen the same file. Confirm the original names and totals remain without a new scan. Repeat by dropping the file onto the executable. Check any unreadable entries through **View Entries**. Run **Scan My PC** again and verify that the saved cleanup report still excludes the map.
15. **Command-line reports.** Run `--scan-report review.axn2` with an eligible cleanup candidate. Verify that the report includes both the findings and a system drive map by default. Repeat with a new filename and `--map DIRECTORY` pointing to the renamed fixture folder. Verify the 4 MiB total, two files and specified root. Run `--scan-report example.axn2 --demo` and verify that both the findings and the drive map are fictional. Try a missing root and confirm that the command reports an error and does not claim a successful save.
16. **Steam and Epic browser data.** On a disposable account with no real launcher sign-ins, create synthetic files named `Cookies` and `Sessions/test` inside both `%LOCALAPPDATA%\Steam\htmlcache` and `%LOCALAPPDATA%\EpicGamesLauncher\Saved\webcache_4147`. Add a control file under `Saved\Other\webcache_4147`. Check that the two launcher results start unchecked and include the synthetic browser data in their totals. The control file must be outside the selection. Check the two launcher results and confirm the sign-out warning remains visible even when the launchers are running. Uncheck both and confirm that the review excludes them. Cancel the review. Clearing actual cookies and sessions can sign users out.
17. **Settings layout.** Open **Settings** at 1120 × 760, then resize the window to 1180 × 800 and to the minimum 880 × 620. These are logical window dimensions. Repeat at 100%, 125% and 150% Windows display scaling on a screen that can accommodate each size. Check that the page has no horizontal or vertical scrollbar and that the mouse wheel does not move the page. Verify that every available control is visible, the labels are legible and the language and appearance selectors, startup switch, reminder interval and pause button remain reachable. Test the threshold and both intervals with the low-space reminder off and on. Change the language and repeat with longer labels.
18. **Settings notices.** In disposable accounts, repeat the minimum-size check with a folder privacy warning, a session-only warning and an unreadable settings file. Verify the warning text and any associated action are visible without overlap. When offered, open **Replace Settings** and **Protect Existing Files**, then cancel each confirmation. Check **Remove Startup Entry** when available. Confirm that dismissing a notice or returning from a confirmation leaves every applicable setting reachable.
19. **First launch.** Open the installed app’s files from a fresh disposable account. Open the bundled report in its standalone window and run `--demo` separately. Exit each session and confirm neither created `settings.axn2`. Start SpaceClarity normally and check for that file before changing any preference. Confirm it begins with `axondoc`. Repeat with an existing `%LOCALAPPDATA%\SpaceClarity` folder that SpaceClarity created. Check that exactly one settings file appears in it. Verify that a damaged test file stays intact until you explicitly agree to replace it.
20. **Initial preferences.** Verify that recycling is on and read-only cache cleanup, the tray, startup, low-space alerts and weekly checks are off. Confirm the low-space controls show 10 GiB and 30 minutes. With alerts still off, change the threshold and interval. Confirm neither the alert nor the tray switches on. Then enable the alert and check that the chosen values remain in place. Check that either reminder enables the pause button and that turning both off disables it. Exit including the tray and reopen. Check the saved values without running cleanup.
21. **Appearance.** Launch SpaceClarity in a fresh test account with Windows in dark mode. Under **Settings → Application → Appearance**, verify that the only choices are **Light** and **Dark**, with **Light** selected. Check that `settings.axn2` contains `theme: "light"` and `language: "auto"`. Choose **Dark**, then **Light**. After each selection, check the immediate change, switch the Windows app colour mode, exit SpaceClarity fully and reopen it. Confirm the chosen appearance persists in the app and in a separately opened report.

    In a disposable copy, exit fully and change only the saved theme to `theme: "auto"` to simulate an older installation. With Windows in dark mode, open a standalone report and then start the app normally. Both should use **Light**. Verify that the other preferences remain intact and the app shows no settings error. Repeat with existing `"dark"` and `"light"` values and verify that both windows honour each saved choice. On a French (Canada) account, confirm that `language: "auto"` still selects Canadian French in both modes.

    Inspect Home, the scan and cleanup review, Disk Atlas, Reports, all Insights tabs, Settings and About. Check menus, input fields, focus outlines, warnings, disabled controls and graph labels. Repeat the minimum-size and notice checks in dark mode. Open a settings document with a different appearance value as a report and confirm it has no effect on the active preference.

**Upgrade from 0.14.5.** In a disposable account, use the old version to save settings, history and a scan report. Leave a text export and PNG card in its `Desktop\spaceclarity` folder. Upgrade in place and start the new version normally as the same account. Compare the AXON Next documents in `%LOCALAPPDATA%\SpaceClarity` with the originals. Check that the settings were read before defaults were created, the migrated report opens and the exports remain on the Desktop. Repeat with a conflicting filename and verify both differing files survive. In a fresh account, start 0.14.9 and confirm it creates no data folder on the Desktop.

Record the app version, Windows build, token status, fixture sizes, expected and observed results, and any exact error. Mark unexercised cases as pending. Restore the VM snapshot after testing.

## Check editable language files

While offline, open `Languages/SpaceClarity-Translation-Guide.html` in a browser. Confirm that the screenshots load and that **Save de.axn2** offers the German practice file. Cancel the download for this check. Follow **About → Open Help** and choose **How to Translate SpaceClarity** under **Edit or add a translation**. Confirm that the same tutorial opens and the HTML file does not appear in the language menu.

Use a disposable machine for these checks. Edit a working copy of each translation and copy it into the installed Languages folder with administrator permission. Other accounts can see installed translation changes. Keep a backup of any translations you edit. Before each restart, close all report windows and exit the tray app.

1. Launch the executable from a different working directory. Choose **English**. Change only the `home.scan_my_pc` value in the copy’s `Languages/en.axn2` to `"Scan This Computer"`. Restart and check the Home button. Restore the original English file and confirm the button returns to **Scan My PC** after restarting.
2. Add `Languages/de.axn2` with the following contents. Verify that **Deutsch** appears after restarting and that the Home button changes when selected.

   ```text
   axondoc{
     language: {
       code: "de"
       name: "Deutsch"
       translator: ""
       same_as_english: []
     }
     home: {
       scan_my_pc: "Computer durchsuchen"
     }
   }
   ```

3. Select the progress line and verify that **Translation Details** identifies the missing keys. The translated count should be one. Add `common: { item_number: "Eintrag" }` inside the document. After restarting, check for a missing placeholder. Correct the text to `"Eintrag {}"` and verify that the completed count increases by one on the next launch.
4. With **Deutsch** saved, move `de.axn2` outside `Languages` and restart. Verify English appears and the saved preference remains `"de"`. Restore the file, restart and confirm the German button returns. Repeat with a malformed document and check the file diagnostic.
5. In the test copy, duplicate `fr-CA.axn2` as `fr_CA.axn2`. Restart and confirm the conflict is listed in **Translation Details** and neither duplicate wins. Remove the extra file and restart to restore the choice.

## Folder exclusions and Shell prompts

Use a disposable Windows 10 or 11 installation and synthetic files. Repeat the prompt checks on both versions of Windows.

* Before a test account’s first launch, have an administrator create `SpaceClarity` in the account’s `AppData\Local` folder. Verify that the startup notice tells the user to rename the folder, reopen SpaceClarity and copy their files into the new folder. Confirm that the original owner, permissions and contents remain unchanged.
* Include a read-only subfolder in an otherwise eligible leftover tree. Verify the scan explains the exclusion and keeps the whole tree out of cleanup. In a separate cache folder, confirm that an emptied, customised read-only directory retains its marker.
* Where a test drive reports a zero root identifier, compare Disk Atlas with an otherwise eligible cleanup location on the same drive. Check that the scan names the excluded drive only once and never offers to clean the uncertain location.
* In Recycle Bin properties, try both states of **Display delete confirmation dialog**. Recycle one disposable file and one folder from the application. Check that any Shell prompt stays with the application when it is visible. Cancel once and verify that the selected item remains. Repeat with a test item larger than the test bin quota. Decline permanent deletion and verify that the original remains. A missing or ambiguous Shell result must never authorise permanent deletion.

## Native source checks

The Windows workflow runs `cargo test --locked --all-targets` and checks for the named registry and access-token results. A separate opted-in job step exercises the actual Recycle Bin on a disposable GitHub-hosted Windows runner. Start the Windows workflow with `run_recycle_fixture` enabled and `sign_release` disabled for a private test. Each of the following tests must run once and pass.

* `Core::platform::win::recycle::tests::guarded_shell_recycles_only_the_ci_fixture` recycles a synthetic file.
* `Core::platform::win::recycle::tests::guarded_shell_recycles_only_the_ci_folder` recycles one synthetic directory.

These two tests are ignored in ordinary runs. Do not override their runner checks on a personal PC. The hosted tests do not verify interactive sign-in, UAC prompts or a particular desktop’s Recycle Bin limits.


## Rebuild the standalone verifier

Use the following commands from the source root with the Rust Windows GNU target and MinGW-w64 installed. The icon comes from the same file as the installed application.

```sh
x86_64-w64-mingw32-windres -i verification/verify.rc -O coff -o target/verify-icon.o
rustc --edition 2024 --target x86_64-pc-windows-gnu -C linker=x86_64-w64-mingw32-gcc -C link-arg=target/verify-icon.o -O -C strip=symbols verification/verify.rs -o verification/Verify-Windows.exe
```

## Additional checks for 0.14.9

* On a clean Windows 10 or 11 virtual machine, or in Windows Sandbox, without the Visual C++ Redistributable, run Setup. Choose another folder on the directory page, then go back and install to the default folder. Start SpaceClarity, update it with the same installer and uninstall it. Confirm that no step reports a missing DLL.
* From a Visual Studio developer prompt, run `dumpbin /dependents` on `spaceclarity.exe` and on the setup helper extracted from Setup. Confirm that neither lists `VCRUNTIME140.dll` or `MSVCP140.dll`.
* As an administrator, run `icacls "C:\Program Files\SpaceClarity" /grant Users:M`. Run Setup again and confirm that it explains that other accounts may be able to change the installation folder and that an administrator must undo the change. Uninstall from **Settings → Apps** and confirm that the message says SpaceClarity was not removed. Run the commands under **Program folder permissions** in [Storage and privacy](../REFERENCE.md#storage-and-privacy), then confirm that the update and removal succeed.
* Sign out of a disposable account that has used SpaceClarity before. As an administrator, run `runas /noprofile /user:%COMPUTERNAME%\<account> "\"C:\Program Files\SpaceClarity\spaceclarity.exe\" --scan-report check.axn2 --demo"`. Sign in to that account and confirm that `check.axn2` is in its `%LOCALAPPDATA%\SpaceClarity` folder.
* In a disposable account, use 0.14.8 to save settings, history, a scan report, a text copy and a result card. Upgrade to 0.14.9 as an administrator. Run `icacls "C:\Program Files\SpaceClarity\Data"` and confirm that Authenticated Users have only `(RX)`, with no right to add a folder. Start SpaceClarity as the account. Confirm that all five files open from `%LOCALAPPDATA%\SpaceClarity` and that the account’s folder under `Data` is gone. Repeat from 0.14.8, but before starting 0.14.9, sign in as the account and run `mkdir "%LOCALAPPDATA%\SpaceClarity"` and `icacls "%LOCALAPPDATA%\SpaceClarity" /inheritance:r /grant:r *S-1-3-4:(OI)(CI)F *S-1-5-18:(OI)(CI)F`. Copy `settings.axn2` from the old folder into it and change one value. Start SpaceClarity and confirm that it says some documents remain in your old folder, that it uses the changed setting and that the original settings file stays in the old folder.
* As a second standard account, try to create a folder in the installation’s `Data` folder from Explorer and confirm that Windows refuses.
* Exit SpaceClarity and change `theme: "light"` to `theme: "blue"` in `settings.axn2`. Start SpaceClarity and confirm that it reports that the settings could not be read. Run **Scan My PC** and confirm that the automatic report is saved.
* Choose **Français (Canada)** and open **Reports**. Select two saved reports and choose to remove them. Confirm that the question mark stays on the same line as the last word at every window width.

## Additional checks for 0.14.8

* In a disposable account, run a standard scan. Verify that the Recycle Bin starts unchecked. Select the current entries and add a synthetic file to the bin from Explorer. Refresh the row and verify that the new file is marked **Added since the scan** and remains unchecked. Cancel cleanup.
* Map a test drive with more than 1,000 files. Check that the automatic report lists up to 1,000 of the largest files. Choose **Save Report** on the live map and compare the folder totals and file count with the automatic report.
* With a fresh account, set **Settings → Automatic Reports** to 1. Run two scans. Verify that the first report remains unchanged, the second automatic save pauses and a manual save still works. Restart the app to verify the setting.
* Using disposable generated reports, damage one copy, keep another and mark two for removal. Verify the names and total in the confirmation. Cancel, then repeat and confirm. Verify that only those two files disappear. Check that a file replaced after selection is preserved.
* Test Setup, repair and removal in a Windows environment that restricts PowerShell scripts. Verify the installer uses its native helper, reports rejected folders in the selected language and explains which user files remain after removal.
* Test with two disposable Windows accounts. Verify that each account’s reports are in its own `%LOCALAPPDATA%\SpaceClarity` folder, stay there after signing out and back in, and cannot be opened by the other account.
* With startup enabled in a signed-out test account, uninstall from a different account. Check the [manual cleanup instructions](../REFERENCE.md#storage-and-privacy) after signing in again.
