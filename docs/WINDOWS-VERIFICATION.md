# SpaceClarity 0.50.7 on Windows

Run the Windows x64 installer on a disposable Windows 10 or 11 system and approve the administrator prompt. Launch SpaceClarity from Start. Run the source-level checks below from a separate checkout of the same version.

These are verification instructions. A successful cross-build or a run on Linux does not verify Windows sign-in, UAC or Shell behaviour. Record each test separately on a disposable Windows 10 or 11 x64 account. For cleanup checks, use a virtual machine with a restore point and no personal data.

## Run the Windows source checks

Open a standard, non-elevated **PowerShell** window in the repository root of a fresh checkout, with the [Windows build tools](../README.md#build-from-source) installed. The commands below build the console test binary, locate it through Cargo and build the verifier beside it, in `target\verify`. The verifier holds the only list of these checks. It first compares that list with the tests the binary actually contains, then runs each check on its own and requires exactly one pass. Use the desktop checklist below for installer and app interactions.

```powershell
# PowerShell, from the repository root, as a standard user.
$ErrorActionPreference = 'Stop'
$messages = & cargo test --locked --bin spaceclarity --no-run --message-format=json
if ($LASTEXITCODE -ne 0) { throw 'Could not build the Windows test binary.' }
$tests = @($messages | ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.target.name -eq 'spaceclarity' -and $_.executable })
if ($tests.Count -ne 1) { throw 'Expected one SpaceClarity test executable.' }
$out = New-Item -ItemType Directory -Force -Path 'target\verify'
$exe = Join-Path $out 'SpaceClarity-Windows-Tests.exe'
Copy-Item -LiteralPath $tests[0].executable -Destination $exe -Force
& rustc --edition 2024 -O verification\verify.rs -o (Join-Path $out 'Verify-Windows.exe')
if ($LASTEXITCODE -ne 0) { throw 'Could not build the verifier.' }
& (Join-Path $out 'Verify-Windows.exe') --no-pause
if ($LASTEXITCODE -ne 0) { throw 'A Windows check is missing or failed.' }
```

The first check reads the current access token. An administrator account using a normal PowerShell window usually runs with a non-elevated token. Elevation can cause user-only fixture checks to return early, so the verifier stops before counting those results. If the test binary and the verifier come from different sources, it names each check the binary doesn’t contain and runs none of them.

The registry test uses a new volatile key named `HKCU\Software\SpaceClarity-RegistryTest-…`. It verifies quoted Unicode commands, read-back, rollback after a failed save, conflicts and a simulated disabled entry. It removes the key on exit. The real sign-in and Windows approval keys stay unchanged. The instance test uses process-specific objects.

The language check tests how SpaceClarity translates Windows display language IDs into interface languages. It leaves your Windows preferences unchanged. Check the app and report viewer under real display languages in step 6 below.

The document check parses a synthetic AXON Next file larger than 64 MiB in memory and verifies that the reader extracts the label and value. The desktop checks below cover how the app displays that text. Other checks use synthetic data in the test account’s temporary folder. They exercise Windows Shell item identities, locking, the size error code, cancellation, changed contents and the complete directory handoff. The folder handoff uses a simulated bin. The confirmation tests supply predetermined answers. They cannot establish that Windows actually displayed a prompt or restored a folder.

The installer smoke test uses four disposable standard accounts. It checks account-specific saves and reopens, migration from the previous version’s Desktop folder and from its `Data` folder, including a recorded alternate folder, repair, removal and reinstallation at the same path, and reinstallation over a copy whose registration was deleted. Its final line names only the cases it established. If Windows still has an account’s registry hive loaded when the launch without a profile runs, that case is reported as inconclusive and left out of the pass.

## Verify the administrator token

In an elevated **PowerShell** window in the same disposable environment and repository root, run these two checks against the test binary built above. Expect `elevated true` in the first result and one passing test per command. The second check verifies that the personal-data scope ends after an operation. If a linked account is unavailable, it verifies that the scope refuses entry. Only an interactive check can distinguish that refusal from a successful combined scan.

```powershell
# PowerShell, elevated.
$exe = (Resolve-Path 'target\verify\SpaceClarity-Windows-Tests.exe').Path
& $exe 'Core::platform::startup::native::tests::native_token_matches_session_policy' --exact --nocapture
& $exe 'Core::catalog::access::tests::user_scope_reverts_after_success_error_and_nested_access' --exact
```

## Check the circular logo

Launch the installed SpaceClarity from Start or the desktop shortcut in the test account. Look for the five-colour ring, three bars and drive on the executable in Explorer, the taskbar, the title bar, the app header and About. Enable the tray option, close the main window and reopen it from the notification area. Check the icon at the available display scales with both light and dark Windows themes. Confirm that the teal handle remains visible against the taskbar and notification area, even at the smallest icon size. Open the offline help and compare its tab icon, header, illustration and screenshots with the app. Use a demo cleanup to check the result card without touching real files.

## Check About and offline help

1. Open **About**. Confirm that the card starts with the icon, the SpaceClarity name and **Version 0.50.7**, and that the red GNU GPLv3 logo is at the top right. The sentence below them names the GNU General Public License, version 3 only. Check that Rust, Slint and AXON Next each have a box with their logo and one line of text. The AXON Next logo has the angular emblem on the left, red and green circuits, smooth edges and nothing behind its letters. In both themes at 880 × 620 and 1180 × 800, click the GPLv3, Rust and AXON Next logos. Confirm that no browser, document or other screen opens. Tab through the controls and confirm that **Read GPLv3** takes focus while those three logos do not. Check that `LICENSE` contains the full GNU GPL version 3 text. At the minimum window size, verify that the whole card is visible in Light and Dark modes and in every language.
2. Disconnect from the network. Select **Read GPLv3** in **About** and confirm the browser opens the local `GPLv3.html` page. Follow a link to a numbered section. Open **Settings** and select **Open Help**. Confirm that the default browser opens the local **SpaceClarity Help** guide for **0.50.7**. Enlarge and reduce a screenshot, then follow a topic link. Check that the guide’s **GPL-3.0-only** link opens the same local licence.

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

**Upgrade from an earlier version.** Install 0.19.2 or 0.20.1. Save a report and, in 0.20.1, an extra project folder. Exit SpaceClarity, including the tray process. Run the 0.50.7 installer. Confirm that Setup offers **Update SpaceClarity**. Complete the update, reopen the app and check **About** for 0.50.7. Check that the project folder, report and lifetime cleanup total remain available. Run a scan and verify eight categories in each column. Running the 0.50.7 installer a second time should open Maintenance.

**Upgrade from 0.14.5.** In a disposable account, use the old version to save settings, history and a scan report. Leave a text export and PNG card in its `Desktop\spaceclarity` folder. Upgrade in place and start the new version normally as the same account. Compare the AXON Next documents in `%LOCALAPPDATA%\SpaceClarity` with the originals. Check that the settings were read before defaults were created, the migrated report opens and the exports remain on the Desktop. Repeat with a conflicting filename and verify both differing files survive. In a fresh account, start 0.50.7 and confirm it creates no data folder on the Desktop.

Record the app version, Windows build, token status, fixture sizes, expected and observed results, and any exact error. Mark unexercised cases as pending. Restore the VM snapshot after testing.

## Check editable language files

While offline, open `Languages/SpaceClarity-Translation-Guide.html` in a browser. Confirm that the screenshots load and that **Save nl.axn2** offers the Dutch practice file. Cancel the download for this check. Follow **Settings → Open Help** and choose **How to Translate SpaceClarity** under **Edit or add a translation**. Confirm that the same tutorial opens and the HTML file does not appear in the language menu.

Use a disposable machine for these checks. Edit a working copy of each translation and copy it into the installed Languages folder with administrator permission. Other accounts can see installed translation changes. Keep a backup of any translations you edit. Before each restart, close all report windows and exit the tray app.

1. Launch the executable from a different working directory. Choose **English**. Change only the `home.scan_my_pc` value in the copy’s `Languages/en.axn2` to `"Scan This Computer"`. Restart and check the Home button. Restore the original English file and confirm the button returns to **Scan My PC** after restarting.
2. Add `Languages/nl.axn2` with the following contents. Verify that **Nederlands** appears after restarting and that the Home button changes when selected.

   ```text
   axondoc{
     language: {
       code: "nl"
       name: "Nederlands"
       translator: ""
       same_as_english: []
     }
     home: {
       scan_my_pc: "Computer doorzoeken"
     }
   }
   ```

3. Select the progress line and verify that **Translation Details** identifies the missing keys. The translated count should be one. Add `common: { item_number: "Onderdeel" }` inside the document. After restarting, check for a missing placeholder. Correct the text to `"Onderdeel {}"` and verify that the completed count increases by one on the next launch.
4. With **Nederlands** saved, move `nl.axn2` outside `Languages` and restart. Verify English appears and the saved preference remains `"nl"`. Restore the file, restart and confirm the Dutch button returns. Repeat with a malformed document and check the file diagnostic.
5. In the test copy, duplicate `fr-CA.axn2` as `fr_CA.axn2`. Restart and confirm the conflict is listed in **Translation Details** and neither duplicate wins. Remove the extra file and restart to restore the choice.

## Folder exclusions and Shell prompts

Use a disposable Windows 10 or 11 installation and synthetic files. Repeat the prompt checks on both versions of Windows.

* Before a test account’s first launch, have an administrator create `SpaceClarity` in the account’s `AppData\Local` folder. Verify that the startup notice tells the user to rename the folder, reopen SpaceClarity and copy their files into the new folder. Confirm that the original owner, permissions and contents remain unchanged.
* Include a read-only subfolder in an otherwise eligible leftover tree. Verify the scan explains the exclusion and keeps the whole tree out of cleanup. In a separate cache folder, confirm that an emptied, customised read-only directory retains its marker.
* Where a test drive reports a zero root identifier, compare Disk Atlas with an otherwise eligible cleanup location on the same drive. Check that the scan names the excluded drive only once and never offers to clean the uncertain location.
* In Recycle Bin properties, try both states of **Display delete confirmation dialog**. Recycle one disposable file and one folder from the application. Check that any Shell prompt stays with the application when it is visible. Cancel once and verify that the selected item remains. Repeat with a test item larger than the test bin quota. Decline permanent deletion and verify that the original remains. A missing or ambiguous Shell result must never authorise permanent deletion.

## Native source checks

The Windows workflow runs `cargo test --locked --all-targets` and checks for the named registry and access-token results. GitHub-hosted runners are elevated. A test that needs a standard, non-elevated session prints a line beginning `INCONCLUSIVE:` there instead of passing quietly. The workflow collects each such test and runs it again as a disposable standard user, where it must pass without that line. The verifier above treats that line as a failure too. A separate opted-in job step exercises the actual Recycle Bin on a disposable GitHub-hosted Windows runner. Start the Windows workflow with `run_recycle_fixture` enabled and `sign_release` disabled for a private test. Each of the following tests must run once and pass.

* `Core::platform::win::recycle::tests::guarded_shell_recycles_only_the_ci_fixture` recycles a synthetic file.
* `Core::platform::win::recycle::tests::guarded_shell_recycles_only_the_ci_folder` recycles one synthetic directory.

These two tests are ignored in ordinary runs. Do not override their runner checks on a personal PC. The hosted tests do not verify interactive sign-in, UAC prompts or a particular desktop’s Recycle Bin limits.


## Rebuild the standalone verifier

To cross-build the verifier and its test binary on Linux, use these commands in a **POSIX shell** (`sh` or `bash`) from the source root, with the Rust Windows GNU target, MinGW-w64 and Python 3 installed. The icon comes from the same file as the installed application. The test binary must come from the same source as the verifier and must sit beside it as `SpaceClarity-Windows-Tests.exe`.

```sh
# sh or bash, from the repository root.
set -e
mkdir -p target
x86_64-w64-mingw32-windres -i verification/verify.rc -O coff -o target/verify-icon.o
rustc --edition 2024 --target x86_64-pc-windows-gnu -C linker=x86_64-w64-mingw32-gcc -C link-arg=target/verify-icon.o -O -C strip=symbols verification/verify.rs -o verification/Verify-Windows.exe
tests=$(CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc \
  cargo test --locked --bin spaceclarity --no-run --target x86_64-pc-windows-gnu --message-format=json |
  python3 -c 'import json, sys
found = [m["executable"] for m in map(json.loads, sys.stdin)
         if m.get("reason") == "compiler-artifact" and m["profile"]["test"]
         and m["target"]["name"] == "spaceclarity" and m.get("executable")]
assert len(found) == 1, "Expected one SpaceClarity test executable."
print(found[0])')
cp "$tests" verification/SpaceClarity-Windows-Tests.exe
```

Copy both executables from `verification` to the Windows test account together, and run `Verify-Windows.exe` there from a standard, non-elevated session.

## Additional checks for 0.20 and 0.21

Use a disposable Windows account and synthetic files. For older build files, set both the creation time and the last write time to eight days ago. Give each test file a different size so you can recognise it in the totals.

* **Scan layout.** Run `--demo`. At the minimum window size, check that **Looking Around Your PC** shows 16 categories in two columns of eight without clipping. Expand [Project Build Files](03d-project-build-files.png), [Developer Caches](03e-developer-caches.png), [AI Models](03f-ai-models.png) and [Your Rules](03g-your-rules.png). All four should start unchecked. Check the paths and permanent removal warning in **Review Cleanup**, then cancel.
* **Project folders.** In a live session, use [Settings → Cleanup → Project Folders](10d-project-folders.png) to add a local folder outside the default search folders. Restart and check that the path persists. Check rejection of the same path, the default `Projects` root, a drive root, Documents itself, Downloads, AppData and a junction. Confirm that a repository in local `Documents\GitHub` is found automatically and can be added separately without double counting. Add 16 valid folders and try a seventeenth. **Remove** should change only the list. Run a new scan from Home after editing it.
* **Project detection.** In the added folder, build a small Rust project with `cargo build` and `cargo build --release`, and set the creation and last write times of everything in `target` to eight days ago. **Project Build Files** should list two entries, `target\debug` and `target\release`. Repeat the build and scan again: that entry should be gone. Check the [other project layouts](../REFERENCE.md#which-generated-files-qualify) using the matching project files. Confirm that the scan leaves all files in place.
* **Review and recheck.** Rename `Cargo.toml` after scanning. Confirm removal of only the test project and verify the files stay in place. Restore the file and scan again. Remove the build: the program directly in `target\debug` stays, and `cargo build` makes the rest again without an error. Repeat while a file in `target\debug\deps` is open in another program, and check that `cargo build` still works afterwards.
* **Overlapping locations.** In a disposable Windows profile, use a custom temporary folder that contains a saved project folder. Confirm that the one-day Temporary rule skips this folder and that the project still requires review. On a volume supporting 8.3 file names, verify that a saved short path to a folder inside Documents outside its GitHub subtree is excluded.
* **Developer caches.** Put test data in `%LOCALAPPDATA%\npm-cache\_cacache` and `%APPDATA%\Docker Desktop\GPUCache`. Check that each appears once in Developer Caches. Compare with sibling files outside those caches. Check that Docker data disks, Cargo sources, editor settings and read-only package archives stay out of the selection even with read-only cache cleanup enabled. Check all four new categories in standard and administrator sessions. Weekly checks and suggested plans should skip them.
* **Installed dependencies.** In a local `Documents\GitHub\Site` project, run `npm install` with a package or two and set the times in `node_modules` to eight days ago. `node_modules` should be listed as one entry. Rename the lockfile, scan again and check that it is no longer listed. Restore the lockfile, remove the packages and run `npm ci`: the project works again. A `node_modules` made by pnpm shouldn’t be listed.
* **Package and testing caches.** Use the [cache locations and file patterns](../REFERENCE.md#which-developer-caches-qualify) to check pnpm, Bun, Deno, uv, vcpkg, NuGet, Maven, Playwright, Puppeteer, Cypress and Selenium. Give Maven one locally installed and one remotely tracked package. Only the remote archive should qualify. Browser profile folders, cookies and browsing history must stay out of the selection.
* **Docker.** Use a disposable Docker Desktop installation with a local build cache. Launch SpaceClarity normally and compare the estimate with the reclaimable build cache in `docker system df`. A disconnected engine, an elevated session or a zero estimate should omit that row. Confirm a prune only in the disposable environment. Check that Docker keeps images, containers, volumes and cache used within the last seven days.
* **Local models.** Put a dummy `.gguf` file next to a configuration file in `%USERPROFILE%\.lmstudio\models\Example\Demo`. Confirm that only the weights go. Add test files for a model in `%USERPROFILE%\.cache\huggingface\hub\models--example--demo\blobs`, a `.pt` file in `%USERPROFILE%\.cache\whisper` and a `.safetensors` file of 20 MiB in `C:\ComfyUI\models\checkpoints`, with an empty `C:\ComfyUI\custom_nodes`. Each should be an entry of its own that you can select. A Hugging Face dataset should be missing.
* **Saved rules.** In [Settings → Cleanup → Your Rules](10e-your-rules.png), select a dedicated local scratch folder and add `*.bak` with a minimum size of 1 MiB and age of 7 days. Test an old 2 MiB matching file, a smaller file, a new file, one in a subfolder and one with a different extension. Only the first should appear. Restart, edit the pattern and scan again. Check duplicate rejection, the 32-rule limit and removal of a rule without removing its files. Add a rule for Downloads: **Review Cleanup** says **Send to Recycle Bin** for it, also with recycling turned off in Settings, and the file is in the Recycle Bin afterwards. A folder in AppData, OneDrive, Windows or Program Files is refused. With the pattern `setup*`, an old `setup.exe` isn’t found. With `*.exe`, it is.
* **Terminal cleanup.** Run `spaceclarity.exe --clean --preview --category rules` against the isolated rule above. Expect the same matching file and no writes to the scratch folder. Repeat with `--apply` and decline the prompt. Check that `--apply` without a category, `--apply --demo` and `--apply --category rules --yes` fail without deleting anything. With a rule for Downloads only, the list says **Recycle Bin** and the phrase starts with `RECYCLE`. Confirm an interactive run only when the list contains disposable files.
* **Cleanup History.** Compare the [Reports list](09d-cleanup-history.png) with the desktop and command-line results after restarting. Confirm that `cleanups.axn2` contains totals without filenames or paths, that recycled files and app handoffs add no freed bytes and that the newest 500 records are retained. Cancel a cleanup before the first file: it isn’t listed. Open the list and press **Escape**: it closes. Open it again, go to Home and back to Reports: the reports are shown.
* **Drive Health.** In [Drive Health](17c-drive-health.png), refresh a drive twice. Check the source and the measured intervals. Verify missing data is displayed as unavailable. Confirm that partitions of one drive share a reading. With history enabled, restart and check retention. Compare the lifetime writes of an NVMe drive and its rated TBW where supported. Type a number under **Rated TBW** without saving it and choose another drive: the field shows that drive’s own rating. A projected endurance estimate requires at least a day of measurements. See also the [checks for 0.50](#additional-checks-for-050).
* **Rewind folders.** Map a small drive in Disk Atlas with history enabled. Enlarge a file two folders below the root and map the drive again. Select the later reading in [What Changed?](12b-rewind-folders.png), expand the parent and child, verify the size change, then use **Back** to return one level. The amounts end at the same edge in rows with and without an arrow. A single map must not manufacture a comparison.
* **Uninstall.** Install a small app with its own setup program, for example Notepad++, and start it once. In Insights → Apps, scan the apps, select it and choose [Uninstall](17c-uninstall.png). **Cancel** leaves the app alone. Start again and confirm: the app’s own uninstaller opens, and Windows asks for an administrator if the uninstaller needs one. Finish it: SpaceClarity notices by itself that the app is gone. The [leftover review](17d-app-leftovers.png) starts unchecked and lists the app’s caches, logs and settings in AppData. Change one of the files after the review and verify that it stays. Selected files go to the Recycle Bin and everything else remains. Repeat from an administrator window, with a Windows Installer app and with a Steam game. There is no box for **Shared Components** and SpaceClarity.
* **Symbolic links.** Use identical test files on two local volumes. Compare the hard-link and [symbolic-link selections](20d-symbolic-links.png). Turn off Developer Mode and start SpaceClarity normally: with **Replace with Symbolic Links** selected, a note says that Windows only lets administrators make them. Restart as administrator from Home: the note is gone and the second path becomes a symbolic link to the unchecked original. Repeat with Developer Mode on and without administrator rights. Verify that a changed target and a disconnected volume each leave the copy in place.
* **Reports and missing folders.** Save a live `--scan-report` with an eligible project in an added folder. Repeat with a new output name and `--map` pointing elsewhere. Both reports should include that project. Rename the added folder and scan again: the scan is complete, its report is saved and the project isn’t in it. Restore the folder and take away your account’s permission to list it. The scan page says **Partial** for **Project Build Files**, a note names Settings, and the report is still saved.
* **Languages.** Check the 1,381 entries and 100% completion in each of the eleven installed languages. Inspect the category names, warnings and folder buttons in both themes, including the smallest window.

## Additional checks for 0.50.1 to 0.50.7

* **Categories in the treemap.** Map C: in Disk Atlas, open **Treemap** and choose **Categories** under **View**. [Each box](05n-treemap-categories.png) has a name, a size and a percentage, and the percentages add up to 100. **System** is about as large as the folder `Windows` with `pagefile.sys` and `hiberfil.sys`. Select **Games**: the list on the right has files from your games only. Select the box again: **Biggest Files** is back. Choose another layout, start SpaceClarity again and open the page: it is as you left it, and **All Files** still has its own layout. Open a folder with only two or three categories and go through the layouts: **Squarified**, **Hilbert** and **Moore** each look different.
* **Tabs.** In Insights, System, Drive Health, Make Room, Simulator, Disk Atlas and Reports, there is a line between every two tabs. Make the window as small as it gets and go through the languages: every name in the menu of Insights can be read in full.
* **Startup items.** Open [System → Startup Items](22b-startup-items.png) in a normal session and compare the programs with **Startup apps** in Task Manager: the names and the state are the same. Turn one of your own programs off. Task Manager shows it as disabled, and it doesn’t start after you sign out and in again. Turn it on again: it does. Turn one off in Task Manager and choose **Refresh**: the list follows. Do the same with a shortcut in `shell:startup` and with an app from the Microsoft Store that starts at sign-in.
* **Items for all users.** An item with **All Users** and a service can’t be changed in a normal session. Choose **Restart as Administrator**: SpaceClarity opens with the same list, and now they can. Turn off a service of a program that you can do without. In `services.msc` it is set to **Manual**, and after a restart of the PC it isn’t running until its program needs it. Turn it on again: it is **Automatic**, and one with a delayed start still has that.
* **Tasks.** In Task Scheduler, make a task that starts a program when you sign in. It is listed under **Scheduled Tasks**. Turn it off: Task Scheduler shows it as disabled. No task from `\Microsoft\Windows\` is listed.
* **A program that is gone.** Under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, add a value with the path of a program that doesn’t exist. It is marked **File Not Found**. Delete the value again.
* **Right-click menu.** Install 7-Zip or another program with entries in File Explorer’s menu, and Visual Studio Code or another one with a command for files and folders. Open [System → Right-Click Menu](22-right-click-menu.png). Turn the command off and right-click a file: it isn’t in the menu any more, and the file still opens with a double-click. Turn it on again: it’s back. Choose **Folders** beside the search field and turn it off there. It is still in the menu of files, and under **Everywhere** the list says **Off In: Folders**.
* **Restarting File Explorer.** Turn off the entry of 7-Zip. A line at the bottom asks for a restart. Choose **Restart File Explorer**: the open folder windows close, the taskbar comes back and the entry is gone. Turn it on again and repeat. In an administrator window, a message says to use Task Manager instead.
* **Windows 11.** Turn off an app from the Microsoft Store that has an entry in the new menu, such as **Edit with Clipchamp** or **Open in Terminal**. After a restart of File Explorer, it’s in neither the new menu nor under **Show more options**.
* **Another account.** Sign in with a second account: the entries are still in its menu, and its own items start as before.
* **Compare.** Map a small drive in Disk Atlas. Add a folder with a large file, delete another folder, make a third one bigger and map the drive again. [Insights → Compare](21-compare.png) opens with these two scans. The first folder is **New**, the second **Deleted**, and the third shows both sizes. **Grew** and **Shrank** add up to the change at the top. Open the third folder with **›** to find where the file is, and go back. The search finds it from the top as well.
* **Compare drive C:.** Map it once in a normal and once in an administrator session. The page says that the data is partial, and folders that only the administrator can read aren’t listed as new. Map a folder and compare that. Choose **Open Report** and pick a report that you copied to another folder: it’s compared with the ones that are saved. Pick `settings.axn2`: a message says that it can’t be opened as a scan report.

## Additional checks for 0.50

* **SSD and hard disk.** Open [Drive Health](17c-drive-health.png) on a PC with Windows on an SSD and a second, hard disk. The page opens with **SSD Endurance** and has a tab **HDD Endurance**. The tab changes everything on the page. Compare the temperature, the power-on time and the sectors on the [tab of the hard disk](17e-hard-disk.png) with another program for SMART values. On a PC with one drive there are no tabs, and on one with Windows on a hard disk **HDD Endurance** comes first. With two SSDs, a list at the right chooses between them.
* **USB drives.** Connect a hard disk in a USB case. If the case doesn’t pass the numbers on, the page says **Not Reported** and shows dashes. If Windows can’t tell the type, the drive is under **Other Drives**. Unplug it and choose **Refresh Drives**: its tab is gone. Leave a second hard disk alone until it goes to sleep and open the page: it stays asleep.
* **Several apps.** Install three small apps, one of them with a Windows Installer package. In Insights → Apps, [check their boxes](17b-apps-marked.png) and choose **Uninstall (3)**. Their uninstallers open one after the other. Finish the first. Close the second without uninstalling: the app is **Still Installed** and the third follows. While the third is open, choose **Stop**, finish it and choose **Check for Leftovers**. The review has the leftovers of both removed apps and names the one that stayed. Repeat with an app from the Microsoft Store: its page in Windows Settings opens.
* **Removing from the map.** Map a small drive with test files in Disk Atlas. [Check](05l-disk-atlas-marked.png) a file in the list, and a file and a folder found with the search. The line at the bottom adds them up. Choose [Review Selection](05m-review-marked.png), then **Move to Recycle Bin**. They are in the bin, the map shows the new sizes without a scan, and Windows can restore them. Right-click another folder on the left and choose **Move to Recycle Bin**: the review has only that one. Change a file after the scan and try to remove it: it is skipped with a reason. Windows, Program Files, the folder of SpaceClarity, Documents itself and everything on a saved map have no box you can use, and the right-click menu doesn’t offer to move them.
* **Identical folders.** Copy a folder with subfolders, one read-only file and one empty folder to another place. **Find Duplicates** lists the two as **2 identical folders**. Rename one file in the copy and search again: the folder isn’t listed as identical, and its other files are. Undo that, move one of the folders to the Recycle Bin and restore it. With **Replace with Hard Links**, the list has the files.
* **Excluded folders.** In [Settings → Excluded Folders](10f-excluded-folders.png), add a folder with test files that a rule, a project search and Duplicates would find. After new scans, none of its files is listed in Cleanup or Duplicates, and Disk Atlas has it under **Scan Details** as **Excluded in Settings**. The folder that it is in has no box there. **Rewind** doesn’t list the folder as deleted. Remove it from the list, scan again and check that everything is back and that Rewind doesn’t list it as new. Exclude one of your personal folders too: **Duplicates** leaves it out with **Personal Folders** and searches it if you choose the folder itself.
* **Rules with subfolders.** Turn on **Include Subfolders** for a rule. It finds the matching files further down, but none in a folder that starts with a dot. A folder with AppData, Windows or Program Files somewhere below it is refused.
* **Git.** In a repository with a committed `vendor` folder and a `composer.lock`, set all times to eight days ago. **Project Build Files** doesn’t list the folder. Remove it from the repository with `git rm -r --cached vendor` and scan again: it is listed.
* **Models.** With Ollama, run `ollama cp` to give a model a second name. Both names are one entry. Remove it and check that the other models still work. Set `OLLAMA_MODELS` or `HF_HOME` to a folder on another drive for your account and start SpaceClarity again: the models there are listed.
* **Languages.** Choose Japanese, Korean and Chinese in turn. All the text on a page has the same font, and the result card has every letter. With Windows set to German, Spanish, Japanese, Korean or Turkish, **Windows (Auto)** selects that language.

## Additional checks for 0.17 to 0.19

* **Size of the window.** Set a screen of 1920 × 1080 pixels to 150% and start SpaceClarity: all of the window is above the taskbar, and you can see **Scan My PC**. Select it and check that every category is visible without scrolling. Turn on **Keep SpaceClarity in the System Tray**, move the window to a second screen and close it. Disconnect that screen and open SpaceClarity from the notification area: the window is on the screen that’s left.
* **Paths.** Run **Scan My PC** without `--demo`. Open **Browser Caches** and **Graphics Shader Caches** in Cleanup: every path has backslashes only, and Steam’s folder is written as in File Explorer. Choose **Review Cleanup**: the paths of browser caches are shown in full. Compare the report of an earlier version with the new one in Insights → Compare: only real changes are listed.
* **Boxes in Make Room.** In Insights → Make Room, choose **Suggest a Plan**. Click the box of the first location, then its name: the box is ticked again, and **Planned Cleanup** counts it.
* **What came back.** Clean a cache, for example **Graphics Shader Caches**, and scan again. Insights → Regrowth shows **0 B back** and **100% retained** for each location that is still empty, and not **Pending**. Insights → Rewind lists them under **What Changed?** with a minus sign.
* **New and deleted folders.** Map a drive in Disk Atlas. Create a folder directly on the drive with a file of 1 GiB in it and map the drive again. Insights → Rewind lists the folder with +1.0 GiB. Delete it and map the drive once more: over the whole range, it isn’t listed any more.
* **Apps for one account.** Track an installer that puts its app in `AppData\Local\Programs`, for example the user setup of Visual Studio Code. The comparison lists the app’s own folder, not **Programs**.
* **The selected file in the treemap.** In light mode, map C: in Disk Atlas, open **Treemap** and turn **Folders** on under **View**. Select a file in **Biggest Files**: its block has a white outline with a dark line around it. Turn **Folders** off again and switch to dark mode: the outline can be seen there too.
* **Dialogs.** Select **Saved Reports** in Reports. The whole window behind the dialog is darker, including the buttons at the top. Press **Tab** a few times, then **Escape**: the dialog closes. Do the same in Insights → Apps with a folder of an app.
* **Dark mode.** Choose **Dark** under **Appearance**. In Cleanup, Disk Atlas and Reports, every list that is longer than its page has a scroll bar that you can see. Expand the Recycle Bin with a deleted folder in it: the symbol of the folder has a light line and a dark inside.
* **Amounts in one column.** In Insights → Installs, open a comparison in which a folder has an arrow. The amounts under **Change** end at the same edge in every row.
* **Long numbers.** Map C: in Disk Atlas. The number of files below the ring has commas, as it has under **Files Measured** in **Scan Details** and in the saved report.
* **Categories with no findings.** Turn hibernation off with `powercfg /hibernate off` in an administrator’s Command Prompt and scan a PC without Steam. **Looking Around Your PC…** lists eight categories on each side. When the scan is complete, each of them has a tick, and **Hibernation** and **Steam Games** show 0 B. Turn hibernation back on with `powercfg /hibernate on`.
* **Texts in small windows.** Make the window as small as it gets. In every language, open the search in Disk Atlas: the hint in the search field and the two lists of sizes aren’t cut off. Do the same with Insights → Installs after a comparison, and with Settings.
* **A library in a folder of games.** With Steam installed, add a library in a new folder `D:\Games` and install a small game there. In Insights → Make Room → Compress, choose D: and **Find Folders**: the game is listed by its name, and there is no entry with the name `steamapps`.
* **A folder of your own.** Select **Choose Folder…** and pick `D:\Games`. `Games` is on the list, and the games inside it aren’t. Start **Search Again** and choose another drive right away: the search stops and the list of that drive is empty.
* **Another language.** In Settings, turn **Include read-only files in rebuildable caches** on, so a message comes up at the top. Choose another language: the message is in that language too.
* **Drawings.** At 100, 125 and 150 percent display scale, look at the ring in Disk Atlas, the ring during a scan and the check marks in Cleanup. Their edges are smooth at every window size.

## Additional checks for 0.16.6

* **Every report at once.** Save three reports. In Explorer, copy one of them in `%LOCALAPPDATA%\SpaceClarity` and name the copy `mine.axn2`. In Reports → Saved Reports, `mine.axn2` has no check box. Choose **Select All**: every other report is marked and the button turns grey. Clear one check box: the button is available again. Choose it once more, then **Delete Selected Reports**, and confirm. Only `mine.axn2` is left in the list.

## Additional checks for 0.16.5

* **Outlines.** In Settings, Insights → Duplicates and Insights → Simulator, buttons, cards, drop-down lists and text fields have an outline that you can see in Light and Dark modes. Click into a text field: the coloured line at its bottom edge is complete. Open a drop-down list and choose an entry with the arrow keys and **Enter**.

## Additional checks for 0.16.1

* **Colours of files.** Map C: in Disk Atlas. In **Folders**, every file in **Biggest Files** has the colour of the folder on the left that it is in. Open a folder: the files outside it turn grey. In **File Types**, a file has the colour of its type and, after you open a type, that of its extension. In **Treemap**, it has the colour of its block.

## Additional checks for 0.16.0

Use a disposable Windows 10 or 11 virtual machine with a restore point. In **PowerShell**, as a standard user, make three equal files for the first checks:

```powershell
$folder = New-Item -ItemType Directory "$env:USERPROFILE\Documents\SC-Copies"
$words = [Text.Encoding]::UTF8.GetBytes('Space and time, drive and folder. ' * 90000)
foreach ($name in 'one.txt', 'two.txt', 'three.txt') { [IO.File]::WriteAllBytes("$folder\$name", $words) }
Get-FileHash "$folder\*"
```

* **Copies in the Recycle Bin.** In Insights → Duplicates, leave **Personal Folders** and select **Find Duplicates**. The three files are one group. Select **Select Extra Copies**, review and confirm. Two files are in the Recycle Bin and one is still in `SC-Copies`. Restore them in the Recycle Bin.
* **Hard links.** Search again, choose **Replace with Hard Links** and confirm the two extra copies. In PowerShell, `fsutil hardlink list "$folder\one.txt"` lists all three names, `Get-FileHash "$folder\*"` shows the same hashes as before and the file’s dates haven’t changed. No file that begins with `~SpaceClarity` is left. Add a line to `two.txt` in Notepad: `one.txt` shows it too. Search again: the group is gone.
* **A copy that changes.** Delete the folder, make the files again and search. Before you confirm the review, change one character of a selected copy. It stays where it is, and **View Skipped Items** says that it changed.
* **Compression.** In Insights → Make Room → Compress, select **Choose Folder…** and pick `SC-Copies`. For each of the five methods, compress the folder, run `compact /q "$folder\*"` and `Get-FileHash "$folder\*"`, then select **Decompress**. The files get smaller, their hashes and dates stay the same and they take up as much as before at the end. After LZNT1, `(Get-Item "$folder\one.txt").Attributes` includes **Compressed**. On a FAT32 or exFAT drive, the search says that Windows can only compress files on NTFS drives.
* **A game.** Compress an installed game with XPRESS16K and start it. It runs as before. While it runs, its open files are skipped with **The file is in use.**
* **Drive scans as administrator.** Map C: in a standard session and note the size of a few folders under `Users` and `Program Files`. Choose **Home → Restart as Administrator** and map C: again. The scan takes less time, the bar fills up from left to right and those folders have the same sizes, apart from files that changed in between. **Folders**, **File Types** and **Treemap** show their results without another scan.
* **Owners.** Open the search in Disk Atlas, type `SYSTEM` into **Owner** (Windows shows this account under another name in some languages). In Task Manager → **Details**, the number of threads of `spaceclarity.exe` rises while the search runs. A second search by owner shows its results at once. Compare the owner of a few results with `(Get-Acl -LiteralPath 'PATH').Owner`.
* **Costs.** In Insights → Simulator → **Costs**, the prices show the currency of the Windows region. Choose a drive that you haven’t scanned: the page offers to map it.
* **Order of the tools.** In every language, the tools in Insights are in alphabetical order. In Vietnamese, **Ứng dụng** comes last.

Delete `SC-Copies` afterwards.

## Additional checks for 0.15.3

Use a disposable Windows 10 or 11 virtual machine with a restore point, and a real PC with a hard disk if you have one. Commands are labelled with the shell they need.

* **Threads.** Open Task Manager, choose **Details**, add the **Threads** column and find `spaceclarity.exe`. Map C: in the Disk Atlas. The number of threads rises while the map is made and falls again afterwards, and the window stays responsive throughout. Map a hard disk: only a few threads are added. Repeat with a program that keeps the processor busy, and on battery power: SpaceClarity uses fewer threads. In PowerShell in the installation folder, run the example under [Command line](../REFERENCE.md#command-line) twice with two new names, without `'--demo'` and with `'--map', 'C:\Windows\Fonts'`. Compare the two reports in Reports: the folders show no change.
* **The same results.** Scan with 0.15.2 and with this version, one straight after the other. Cleanup lists the same locations and sizes, apart from files that Windows or an app changed in between.
* **A shortened temporary path.** Create an account with a name longer than eight characters, such as `Alexandria Fox`, and sign in. In **Command Prompt**, `echo %TEMP%` shows a path with `~1`. Scan My PC ends with **Scan Complete** and lists **Temporary Files** once. In PowerShell in the installation folder, the example under [Command line](../REFERENCE.md#command-line) without `'--demo'` saves its report.
* **A sleeping drive.** Let an external hard disk go to sleep, then open Home and Insights → Make Room. The window opens and stays responsive, and the drive’s free space appears once the disk has started.
* **A moved temporary folder.** In **PowerShell as administrator**, with the new Setup in the current folder:

  ```powershell
  $real = New-Item -ItemType Directory "$env:SystemDrive\SC-Temp"
  $null = New-Item -ItemType Junction "$env:SystemDrive\SC-Link" -Value $real.FullName
  $env:TEMP = $env:TMP = "$env:SystemDrive\SC-Link"
  & .\SpaceClarity-0.15.3-Windows-x64-Setup.exe
  ```

  Setup installs or repairs SpaceClarity, and **Check installed files** finds no differences. Close PowerShell, then delete `SC-Link` and `SC-Temp`.
* **An interrupted update.** With 0.15.2 installed, start the update in a virtual machine and turn the machine off while Setup shows **Checking SHA-256 digests and applying the verified files…**. Repeat it a few times at different moments. After each restart, run Setup again. It finishes, SpaceClarity starts and `%ProgramFiles%\SpaceClarity` has no `.SpaceClarity-transaction` folder.
* **A damaged program file.** In **PowerShell as administrator**, in a disposable installation:

  ```powershell
  [IO.File]::WriteAllBytes("$env:ProgramFiles\SpaceClarity\spaceclarity.exe", [byte[]](1..64))
  $setup = Start-Process .\SpaceClarity-0.15.3-Windows-x64-Setup.exe '/S' -Wait -PassThru
  $setup.ExitCode
  ```

  The exit code is 0 and SpaceClarity starts again.
* **Small windows.** Start `spaceclarity.exe --demo` and drag the window to its smallest size. In Cleanup and in **Review Cleanup**, the scrollbar stays clear of the cards and the sizes. In the Disk Atlas, choose **Drive Usage**: the scrollbar stays clear of **224.1 GiB** and **222.6 GiB**. In Insights → Apps it stays clear of each size and file count. Choose **Русский**: Cleanup’s three buttons and **Выбрано для очистки** are complete. Choose **Français (Canada)**: the eight tabs in Insights are complete, and in Live Activity a folder with one change reads **1 modifié** and **1 supprimé**.

## Additional checks for 0.15.2

* Upgrade an existing 0.15.1 installation with saved settings, history, a report and a custom language. Confirm the folder is unchanged, the missing desktop shortcut returns and **Open SpaceClarity** starts unchecked. Launch from the desktop as a standard user and verify the saved items.
* Run the same package again. Verify that **Check installed files** succeeds and leaves installed files unchanged. In a disposable installation, change one byte of the uninstaller without changing its length. Check that verification detects the change. Repair and repeat verification. Repeat with an incorrect file permission and with a missing Help file.
* Confirm that **Restore shortcuts only** recreates missing links without rewriting program files. Choose **Remove SpaceClarity** and verify personal files survive removal.
* Try saving a command-line report as `settings.provisional.axn2` and check that the request is refused. Confirm a recovery file with this name never appears in Reports. With several readings in one second, compare the Space Rewind chart and the displayed change.

## Additional checks for 0.15.1

Use the same disposable virtual machine. Commands are labelled with the shell they need.

* **Counts and sizes.** In **PowerShell**, run `New-Item -ItemType Directory "$env:PUBLIC\SC-Count"; [IO.File]::WriteAllBytes("$env:PUBLIC\SC-Count\one.bin", [byte[]]::new(1048575))`. Map C: in the Disk Atlas and open `Users\Public\SC-Count`: the folder reads **1 file** and `one.bin` reads **1.0 MiB**. Choose **Русский** in Settings: the folder reads **Файлов: 1**. Add 21 more files with `1..21 | % { [IO.File]::WriteAllBytes("$env:PUBLIC\SC-Count\$_.bin", [byte[]]::new(10)) }`, scan again and confirm **Файлов: 22**. Delete `SC-Count` afterwards.
* **Longer translations.** Start `spaceclarity.exe --demo` and choose **Русский**. On Home, no badge runs under **Главная**. In Cleanup, **На ваше усмотрение** is complete. In the Disk Atlas, **Сведения о сканировании** shows **C:\** beside its heading, and **Файлы в этой папке** and **Использование диска** are complete with **Самые большие файлы** on the line below. In Insights, the Simulator shows **Сейчас свободно** and Regrowth shows amounts such as **648.5 MiB вернулось** in full. Choose **Português (Brasil)**: Home’s Space Rewind button reads **24.9 GiB a menos**.

## Additional checks for 0.15.0

Use a disposable Windows 10 or 11 virtual machine with a restore point. Commands are labelled with the shell they need.

* **Moving old account files.** In a disposable account, use 0.14.8 to save settings, history and a report. In the account’s folder under the installation’s `Data` folder, add a file with a second data stream and, where EFS is available, an encrypted file:

  ```powershell
  # PowerShell, as the test account.
  $old = Join-Path $env:ProgramFiles "SpaceClarity\Data\$([Security.Principal.WindowsIdentity]::GetCurrent().User.Value)"
  Set-Content -LiteralPath "$old\streams.txt" -Value 'main'
  Set-Content -LiteralPath "$old\streams.txt" -Stream extra -Value 'second stream'
  Set-Content -LiteralPath "$old\private.txt" -Value 'encrypted'
  cipher /e "$old\private.txt"
  ```

  Upgrade and start SpaceClarity as the account. Confirm that the settings, history and report open from `%LOCALAPPDATA%\SpaceClarity`, that both test files are still in the old folder with their contents, and that the notice mentions encrypted files and files with alternate data streams.
* **The backup and recovery guide.** Use two disposable standard accounts, A and B, with 0.14.8 installed. Before A first starts 0.14.8, sign in as B and create a folder in the installation’s `Data` folder named with A’s security identifier, which `whoami /user` shows when run as A. Start 0.14.8 as A and save settings and two reports. 0.14.8 puts them in a folder named with A’s SID followed by a hyphen and 32 hexadecimal digits. As A, add an oversized file and a locked document to that folder, then upgrade to this version as an administrator:

  ```powershell
  # PowerShell, as A. Replace the folder name with the one 0.14.8 made.
  $old = "$env:ProgramFiles\SpaceClarity\Data\<SID>-<32 digits>"
  $big = [IO.File]::Create("$old\big.bin"); $big.SetLength(513MB); $big.Dispose()
  Copy-Item -LiteralPath (Get-ChildItem -LiteralPath $old -Filter '*.axn2' | Where-Object Name -ne 'settings.axn2')[0].FullName "$old\locked.axn2"
  $held = [IO.File]::Open("$old\locked.axn2", 'Open', 'Read', 'None')
  ```

  Keep that window open, start this version as A and confirm that it says some documents remain. Exit SpaceClarity. Copy one moved report from `%LOCALAPPDATA%\SpaceClarity` back into the old folder unchanged, and put a file named `differs.axn2` in each folder with different contents. Run the commands under [Storage and privacy](../REFERENCE.md#storage-and-privacy) that list old folders. They show the new folder, show A’s suffix folder as an old folder, and report B’s folder as not A’s. They list `big.bin` as larger than 512 MiB, `locked.axn2` as not moved yet, the copied report as identical and `differs.axn2` as different. Back up both folders as the guide describes. Close the PowerShell window that holds `locked.axn2` and start SpaceClarity again. `locked.axn2` moves, the identical copy is deleted, and `big.bin` and `differs.axn2` stay in the old folder. Follow the guide to keep the old `differs.axn2`: move the new folder’s copy into the backup and reopen SpaceClarity. The old copy moves and the new folder holds the old contents. Delete `big.bin` and start SpaceClarity once more: the old folder is removed.
* **Moving many old documents.** In a disposable account with 0.14.8 installed, save settings and a report, then fill the account’s folder under `Data` with many small files and a few large ones:

  ```powershell
  # PowerShell, as the test account.
  $old = Join-Path $env:ProgramFiles "SpaceClarity\Data\$([Security.Principal.WindowsIdentity]::GetCurrent().User.Value)"
  1..20000 | ForEach-Object { Set-Content -LiteralPath "$old\copy-$_.txt" -Value "copy $_" }
  1..3 | ForEach-Object { $f = [IO.File]::Create("$old\large-$_.bin"); $f.SetLength(300MB); $f.Dispose() }
  ```

  Upgrade, then start SpaceClarity as the account and time how long the window takes to appear. It shows your saved preferences at once, and the notice bar counts the documents as they move. While it counts, run `& "$env:ProgramFiles\SpaceClarity\spaceclarity.exe" --scan-report during.axn2 --demo` in **PowerShell** as the same account and time it: it finishes without waiting for the move. Open Task Manager and confirm that SpaceClarity’s memory stays far below the size of the large files. Exit before the count finishes: SpaceClarity closes within a few seconds, and the next launch moves the rest. Record each measured time.
* **A moved Local AppData folder.** In a disposable account that has used SpaceClarity, point the Local AppData folder elsewhere, then sign out and in again:

  ```powershell
  # PowerShell, as the test account. Restore the value afterwards.
  $folders = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders'
  $null = New-Item -ItemType Directory -Path "$env:USERPROFILE\MovedLocal"
  Set-ItemProperty -LiteralPath $folders -Name 'Local AppData' -Value '%USERPROFILE%\MovedLocal' -Type ExpandString
  ```

  Start SpaceClarity and save a report. **Report Saved** shows the report in `%USERPROFILE%\AppData\Local\SpaceClarity`, with your earlier settings and history, and no `SpaceClarity` folder appears in `MovedLocal`. Sign out, run the `runas /noprofile` check from the 0.14.9 checks below and confirm that its report is in the same folder. Make the folder unwritable for a moment, for example by renaming it while SpaceClarity is closed and creating a file of the same name, and confirm that the session-only notice names the full path. Then delete that file and rename the folder back. Restore the value to `%USERPROFILE%\AppData\Local` and sign out and in again.
* **Installed file permissions.** After installing, run `icacls "C:\Program Files\SpaceClarity\spaceclarity.exe"` and `icacls "C:\Program Files\SpaceClarity\Languages\en.axn2"` in **Command Prompt**. Each should list only SYSTEM and Administrators with full control, Users with read and execute, and OWNER RIGHTS with read control, none of them inherited. As a standard user, confirm that Windows refuses to open `spaceclarity.exe` for writing. As an administrator, give Users modify rights on `ThirdParty.txt` and run Setup again: it replaces the file and protects it again. Give Users modify rights on a file of your own in the folder instead: Setup refuses the update and changes nothing.
* **A refused or failed update.** With 0.14.8 installed and its `Data` folder present, record `icacls "C:\Program Files\SpaceClarity\Data"`. Put a copy of `en.axn2` named `zz-test.axn2` in `Languages`, give Users full control of it, and run this Setup: it refuses. Then hold the uninstaller open and run Setup again: it stops.

  ```powershell
  # PowerShell, elevated. Close the window afterwards to release the file.
  $held = [IO.File]::Open("$env:ProgramFiles\SpaceClarity\uninstall.exe", 'Open', 'Read', 'Read')
  ```

  After each attempt, compare `icacls` on `Data` with the recorded output, confirm that **Settings → Apps** still shows 0.14.8, and as a standard account that has never used SpaceClarity, start 0.14.8 and confirm that it creates the account’s folder in `Data`.
* **Incomplete removal.** With SpaceClarity installed and an added language in `Languages`, hold the uninstaller open in **PowerShell**, elevated, with `$held = [IO.File]::Open("$env:ProgramFiles\SpaceClarity\uninstall.exe", 'Open', 'Read', 'Read')`, and uninstall from **Settings → Apps**. The uninstaller names `uninstall.exe` and says to run it again. SpaceClarity is still listed in **Settings → Apps**. Run `$held.Dispose()` and uninstall again: it finishes, and the added language and any old `Data` folder stay without a warning. Next, install again and deny Everyone the right to delete the registration in Registry Editor (`HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SpaceClarity`, **Permissions → Advanced → Add**, type Deny, **Delete**). Uninstall: the files go, and the uninstaller says that Windows still lists SpaceClarity. Remove the denial, run Setup, then uninstall: nothing is left.
* **A copy that Windows no longer lists.** Install SpaceClarity, then delete its entry in Registry Editor (`HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\SpaceClarity`). It disappears from **Settings → Apps** while its files stay in `%ProgramFiles%\SpaceClarity`. Start SpaceClarity and run Setup with the same folder: it asks you to exit SpaceClarity first. Exit it, put an empty file named `version.dll` in the program folder and run Setup again: it names `version.dll`, says that only SpaceClarity’s own files, `Data` and `Languages` can remain, and changes nothing. Delete `version.dll` and run Setup again: it finishes, SpaceClarity is back in **Settings → Apps**, every installed file is protected as after a new installation and an added language is unchanged. Uninstall from **Settings → Apps**: the program files go.
* **One Setup at a time.** With SpaceClarity installed, open Setup and leave it on the first page. Start Setup again, and the uninstaller from Start: each says another Setup or uninstaller is running and closes. Open the uninstaller and leave its confirmation page open, then start Setup: it refuses in the same way. Next, on a PC without SpaceClarity, open this Setup and leave it on the first page. Run the 0.14.9 Setup, which doesn’t take part in this, to the end. Continue the first Setup: before it changes any file, it says SpaceClarity changed while its window was open, and it changes nothing.
* **Shortcuts.** Install on a clean machine. Confirm the shared desktop shortcut and Start menu entries for SpaceClarity, Help and removal appear automatically. Delete the desktop shortcut, run repair and verify it returns. Repeat with **Restore shortcuts only**. In a second test, point the desktop and Start menu shortcuts at Notepad. Verify Setup leaves these unrelated shortcuts alone during repair and removal.
* **Names exactly as found.** In a disposable account, put an old installer named `Scan my PC.msi` in Downloads and an old AppData folder named `Scan my PC`. Scan, expand both groups and confirm the confirmation shows `Scan my PC` with a lowercase “my” in every language. Rename a test file to include a right-to-left override, for example with `Rename-Item -LiteralPath setup.msi -NewName "invoice$([char]0x202E)fdp.msi"` in **PowerShell**. Confirm that the review, confirmation and cleanup log show `�` in place of the override character.
* **Lost access.** Map a disposable folder that contains a subfolder holding a known file. Deny your account access to the subfolder with `icacls <subfolder> /deny "%USERNAME%":(OI)(CI)R` in **Command Prompt**, map again and compare the two reports: neither the subfolder’s parent nor the root shows a change, and other folders keep theirs. Remove the denial with `icacls <subfolder> /remove:d "%USERNAME%"`, map again and compare again. Check that Space Rewind shows no change for these folders either.
* **Responsiveness.** Save a report of a live map of a drive with hundreds of thousands of folders using **Save Report**. Open it with **Browse Saved Disk Atlas**, note how long **Loading…** lasts, and choose **Cancel** once to confirm that the previous view returns. Then move quickly through many folders and confirm that the window keeps responding. Next, hold the account’s lock while you start a scan, open Space Rewind and change history options:

  ```powershell
  # PowerShell, as the same account.
  $lock = [IO.File]::Open("$env:LOCALAPPDATA\SpaceClarity\.spaceclarity-lock", 'Open', 'ReadWrite', 'ReadWrite')
  $lock.Lock(0, 1); Start-Sleep -Seconds 20; $lock.Dispose()
  ```

  The window keeps responding, and any history change that couldn’t be saved says so. Finally, with periodic readings on, connect a slow USB drive and confirm that the window keeps responding while Windows reads it. Record each measured delay.

## Additional checks for 0.14.9

* On a clean Windows 10 or 11 virtual machine, or in Windows Sandbox, without the Visual C++ Redistributable, run Setup. Review the program folder and install to the default location. Start and close SpaceClarity, repair it with the same installer and uninstall it. Confirm that no step reports a missing DLL.
* From a Visual Studio developer prompt, run `dumpbin /dependents` on `spaceclarity.exe` and on the setup helper extracted from Setup. Confirm that neither lists `VCRUNTIME140.dll` or `MSVCP140.dll`.
* As an administrator, run this in **Command Prompt**:

  ```bat
  icacls "C:\Program Files\SpaceClarity" /grant Users:M
  ```

  Run Setup again and confirm that it explains that other accounts may be able to change the installation folder and that an administrator must undo the change. Uninstall from **Settings → Apps** and confirm that the message says SpaceClarity was not removed. Run the commands under **Program folder permissions** in [Storage and privacy](../REFERENCE.md#storage-and-privacy), then confirm that the update and removal succeed.
* Sign out of a disposable account that has used SpaceClarity before. As an administrator, run this in **Command Prompt**, replacing `<account>` with the account name. The percent variable and the quoting are Command Prompt syntax and don’t work in PowerShell.

  ```bat
  runas /noprofile /user:%COMPUTERNAME%\<account> "\"C:\Program Files\SpaceClarity\spaceclarity.exe\" --scan-report check.axn2 --demo"
  ```

  Sign in to that account and confirm that `check.axn2` is in its `%LOCALAPPDATA%\SpaceClarity` folder.
* In a disposable account, use 0.14.8 to save settings, history, a scan report, a text copy and a result card. Upgrade to 0.14.9 as an administrator. In **Command Prompt**, run `icacls "C:\Program Files\SpaceClarity\Data"` and confirm that Authenticated Users have only `(RX)`, with no right to add a folder. Start SpaceClarity as the account. Confirm that all five files open from `%LOCALAPPDATA%\SpaceClarity` and that the account’s folder under `Data` is gone. Repeat from 0.14.8, but before starting 0.14.9, sign in as the account and run these in **Command Prompt**. In PowerShell, the parentheses would be read as expressions.

  ```bat
  mkdir "%LOCALAPPDATA%\SpaceClarity"
  icacls "%LOCALAPPDATA%\SpaceClarity" /inheritance:r /grant:r *S-1-3-4:(OI)(CI)F *S-1-5-18:(OI)(CI)F
  ```

  Copy `settings.axn2` from the old folder into it and change one value. Start SpaceClarity and confirm that it says some documents remain in your old folder, that it uses the changed setting and that the original settings file stays in the old folder.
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
