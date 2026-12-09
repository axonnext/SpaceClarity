# SpaceClarity 0.14.5 reference and development history

[Project overview](README.md) · [Cleanup](#review-a-cleanup) · [Reports](#read-and-compare-reports) · [Storage](#storage-and-privacy) · [Settings](#settings-and-background-checks) · [Command line](#command-line) · [Verification](#verification)

This reference describes the portable test package. For a downloaded copy of the source, start with the [Windows build instructions](README.md#build-from-source). Earlier version notes describe behaviour at the time of each change.

SpaceClarity shows what occupies a Windows drive and lets you review cleanup actions before anything is deleted. The scanner, cleanup engine, report handling and Windows integration are written in Rust. Slint compiles the [window](src/SpaceClarity/MainWindow) and [control](src/SpaceClarity/Controls) definitions into Rust at build time and draws the desktop window with its software renderer.

## Start here

Choose **About → Open Help** to open the [illustrated guide](SpaceClarity-Help.html) in your default browser. The guide works offline. Select any screenshot to enlarge it.

SpaceClarity is a private, portable test build. Each test cycle starts with fresh data. Extract the ZIP into a writable folder on 64-bit Windows 10 or 11. You can use a local drive without NTFS permissions, including an exFAT drive. Keep `spaceclarity.exe`, the `Languages` folder, `SpaceClarity-Help.html`, [demo-sample_report.axn2](demo-sample_report.axn2), `ThirdParty.txt`, `LICENSE` and `GPLv3.html` together. Run the executable as a standard user. For a fictional session, run `spaceclarity.exe --demo`.

This portable build saves settings, history, reports, text copies and exported result cards beside the executable or in the `Data` subfolder of that same directory. See [Storage and privacy](#storage-and-privacy) for how the app chooses between them. Before moving this copy, turn off **Start with Windows**. Exit SpaceClarity completely, including the tray icon, and copy the whole folder. You can enable startup again from the new location. If the folder is read-only, choose a writable location before starting the app.

**Private test build — deliberately unsigned.** Windows may display an unknown publisher. The publisher has reserved production signing for reviewed distribution candidates. Read [why private builds are unsigned](packaging/SIGNING.md#why-private-test-builds-are-unsigned) for the limitations of the checksum list and the checks required before distribution. Native Windows testing is still outstanding.

## Licence

Choose **About → GPL-3.0-only** to open the [full licence](GPLv3.html) in your browser without an internet connection. The [plain-text copy](LICENSE) is in the same folder.

SpaceClarity is free software. You may redistribute it and modify it under the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`). It comes without warranty, to the extent permitted by law.

This build uses Slint under its GPL-3.0-only option. The [third-party notices](ThirdParty.txt) preserve the terms for dependencies and artwork, including the MIT or Apache-2.0 choice for `serde_axon` 1.2.0. The [Roomy MIT notice](notices/Roomy-MIT.txt) is included.

## Version numbering

SpaceClarity uses **major.minor.bugfix**. Major releases advance the first number, new features advance the second, and fixes advance the third. Version 0.5.0 added the unreadable entry list and saved its details in new map reports. Version 0.5.1 removed the first path from the map banner. Version 0.5.2 explained the skipped entries in Application Storage Footprint. Version 0.5.3 explains partial readings in Install Tracker and Live Activity.

## What changed in 0.14.5

The [entry point](src/SpaceClarity/main.rs) now loads the four modules directly from their own folders. The [core](src/SpaceClarity/Core/mod.rs) can run independently of Slint. The [view models](src/SpaceClarity/ViewModels/mod.rs) pass decisions from the [desktop window](src/SpaceClarity/MainWindow/mod.rs) to the engine. The [controls](src/SpaceClarity/Controls/mod.rs) render the spinner and result card. The 21 named Windows checks use the new module paths.

To test this build separately, extract it into its own writable folder. Open **About** and check that the version reads **0.14.5**. You can explore a simulated session with `spaceclarity.exe --demo`.

## What changed in 0.14.4

The [About card](docs/11-about.png) now starts with the version and **GPL-3.0-only** link. The SpaceClarity name and icon appear once in the window header. The shorter card keeps the GPLv3 logo, **Open Help** button and credits together in [both themes](docs/11-about-dark.png).

## What changed in 0.14.3

The [About screen](docs/11-about.png) displays GNU’s official red GPLv3 logo below the version and licence. The logo is decorative. Select **GPL-3.0-only** to open the licence or **Open Help** to read the illustrated guide. Both documents work offline. See [About in dark mode](docs/11-about-dark.png) and the [artwork notice](notices/GPLv3-logo.txt).

## What changed in 0.14.2

**About** shows the new transparent [AXON Next logo](assets/axon-next.png) between Rust and the Slint credit. SpaceClarity embeds the original 3456 × 1152 PNG and scales it to fit the existing 288 × 96 area. Figure 44 in [Help](SpaceClarity-Help.html#about-logo) shows the same artwork.

## What changed in 0.14.1

The [translation tutorial](Languages/SpaceClarity-Translation-Guide.html) now ships in the `Languages` folder beside the six editable translations. You can also open it from **Edit or add a translation** in the offline Help guide.

## What changed in 0.14.0

The app and standalone report viewer read editable AXON Next [language files](#edit-or-add-a-language) when they start. You can change the wording or add a language without rebuilding SpaceClarity. Select the progress line beneath the language menu to see which entries still need work.

## What changed in 0.13.4

The licence label beside the version in **About** and the licence link in the offline guide both open `GPLv3.html`.

## What changed in 0.13.3

The licence appears beside the version in **About**. The portable package includes the full GPLv3 text in `LICENSE`.

## What changed in 0.13.2

The earlier About screen introduced the original AXON Next banner beside the Rust logo. Both graphics are embedded in the executable. **Open Help** links directly to the HTML guide beside SpaceClarity.

## What changed in 0.12.3

**Settings → Application → Appearance** now offers only **Light** and **Dark**. The default is **Light**. If you previously chose a mode manually, SpaceClarity keeps it. If you used automatic appearance, SpaceClarity now opens in **Light**.

The default **Language** setting remains **Windows (Auto)**.

## What changed in 0.12.2

The default language setting, **Windows (Auto)**, now selects **Français (Canada)** when your Windows display language is **French (Canada)** (`fr-CA`). If you’ve chosen a language manually, SpaceClarity keeps your choice.

## What changed in 0.12.1

* **Scan My PC** checks cleanup locations and saves a cleanup report. To measure a whole drive, open **Disk Atlas**, choose a drive and select **Map Drive** if needed. Each operation saves its own report. The [command line](#command-line) still combines cleanup findings with a map of the system drive or a folder you specify.
* **Reports** shows only the tabs and figures supported by the open report. The [bundled example](demo-sample_report.axn2) includes both cleanup findings and a drive map. Choose **Browse Saved Disk Atlas** to explore the recorded folders.
* **Settings → Application → Language** now lists **Windows (Auto)**, **English** and **Français (Canada)** first. The other languages follow. Your saved choice and the default stay the same.

## What changed in 0.12.0

Version 0.12.0 added **Français (Canada)** to **Settings → Application → Language**. Selecting it saves `fr-CA` in `settings.axn2` for both the app and the standalone report viewer.

## What changed in 0.11.0

Version 0.11.0 added an appearance selector that lets you switch modes without restarting SpaceClarity. [Version 0.12.3](#what-changed-in-0123) removed automatic switching.

The first normal launch creates `settings.axn2` in the [portable data folder](#storage-and-privacy) if the file is missing and the folder is writable. You don’t have to change a switch first. Recycling starts on for selected downloads and eligible AppData leftovers. [Settings and background checks](#settings-and-background-checks) explains which controls depend on other choices.

## What changed in 0.10.7

[Settings](docs/10-settings.png) now fits the window without a page scrollbar. You can reach the cleanup, language and background controls even at the minimum window size. Warnings about saving or folder privacy have their own space so they won’t cover a switch.

## What changed in 0.10.6

Version 0.10.6 combined the system drive map with the cleanup scan. [Version 0.12.1](#what-changed-in-0121) separates these operations in the desktop app. You can still open reports that contain both kinds of data.

## What changed in 0.10.5

Reports now store the scan time as an AXON Next date-time. For example, `created: ^2026-12-05T17:54:48-06:00` records the local date, time and UTC offset in a single value. The filename still uses the local date and time in a format Windows accepts.

## What changed in 0.10.4

In **Reports**, choose **Open Report** to browse for a file. Once you open it, the heading changes to **View Reports**. A report opened in a separate window uses the same title.

## What changed in 0.10.3

* **AXON Next formatting.** Newly written `.axn2` files use line breaks and indentation so you can follow the structure in a text editor, even in a large drive map.
* **Report filenames.** Names generated by the app identify the kind of scan, include counts from the report and show the local date, time and UTC offset. See [report filenames](#report-filenames) for examples.

## What changed in 0.10.2

* **Settings.** The storage location notice has moved to the [offline help](SpaceClarity-Help.html#files). The portable folder selection and existing files are unchanged. Settings still warns when changes can last only for this session or when other accounts might have access. [Protect Existing Files](docs/10a-settings-data.png) remains available where Windows supports file permissions.
* **App icon.** The magnifying-glass handle is now a lighter teal in the app, Windows icons and offline help.

## What changed in 0.10.1

* **Steam and Epic web caches.** Under **App Caches**, SpaceClarity now selects the contents of Steam’s `htmlcache` folder and each `webcache*` folder directly inside `EpicGamesLauncher\Saved` by default. This includes cookies and saved sessions. **Cleanup may sign you out.** To keep your sessions, expand **App Caches** and uncheck the relevant locations before you choose **Review Cleanup**.
* **Downloads.** **Old Installers** now checks only the top level of Downloads. **Large Downloads** still checks subfolders and excludes recognised installer extensions at every level. An installer inside a subfolder appears in neither group.

SpaceClarity covers the ten cleanup categories in Roomy’s list and offers drive mapping in **Disk Atlas**. Results can still differ. For example, SpaceClarity preselects eligible graphics shader caches. See the [Roomy feature comparison](docs/ROOMY-PARITY.md) for the defaults, differences in coverage and outstanding Windows checks.

## What changed in 0.10.0

* **Read a saved report.** Go to **Reports → Open Report** and choose a file. [Plain Text](docs/sample-report.png) opens automatically. Scroll, select and copy text without seeing the markup or creating a separate file. The [report guide](#read-and-compare-reports) covers long documents, tables and comparisons.
* **Read a map as text.** In **Disk Atlas**, choose **View as Text** to read the current snapshot. Choose **Back to Map** to return to the chart. Completed live maps still save automatically.
* **Browser caches.** SpaceClarity recognises named Chromium profiles such as `Profile Work` when they contain a regular `Preferences` file. It checks the file’s presence without reading its contents and excludes names that suggest a backup or archive.
* **Steam games.** SpaceClarity uses Steam’s recorded installation size for the 1 GiB threshold. A game can appear even if SpaceClarity could measure fewer bytes on disk. A missing or invalid play date appears as “No play date recorded”. That alone cannot tell you when you last played. You decide whether to ask Steam to uninstall the game.

Version 0.10.0 looked for installers in Downloads subfolders and checked specific cache locations within Steam and Epic browser profiles. [Version 0.10.1](#what-changed-in-0101) changed both rules.

## What changed in 0.9.1

SpaceClarity now uses the circular five-colour magnifying glass throughout the app, Windows icons, exported result cards and offline help. The [vector artwork](assets/logo.svg) defines the design. The header and About screen render the SVG at the current display scale. The window icon and result cards use the 256-pixel PNG from the [Windows icon](assets/spaceclarity.ico). The tray loads icon group 1 from the executable, and `--export-icon` writes an exact copy of the same ten-size ICO.

## What changed in 0.9.0

* **Settings and Reports.** You can edit preferences and save scan reports automatically in standard and administrator sessions. The account used for saving needs write access to the portable folder or its Data subfolder.
* **Install Tracker and Live Activity.** Both work in administrator sessions. After recording the baseline, Install Tracker asks before launching the selected installer with administrator rights. Choose **No** to leave the installer closed.
* **Cleanup.** Old Installers included subfolders of Downloads from 0.9.0 through 0.10.0. Unverified App Folders are available for manual selection with a warning. A standard scan shows readable Windows leftovers with their checkboxes clear.
* **Disk Atlas and Document Viewer.** Biggest Files lists the measured files in size order, including those below the previous top 40. The map can retain more than 400,000 folder rows. This release added support for opening and saving AXON Next reports larger than 64 MiB. Larger reports take more memory, disk space and time to process.
* **Portable storage.** SpaceClarity can save in a writable shared folder even when Windows cannot provide private file permissions. Check who has access before storing sensitive paths there.

## Features added in 0.8.0

* **Lifetime Bytes Removed** appears on [Home](docs/01-home.png) and in Settings. Each confirmed permanent removal contributes once. Items sent to the Recycle Bin, skipped files and requests handed to other apps do not count. The change in free space can differ from this total. Demo sessions use a separate total in memory.
* **Whole AppData folders** go to the Recycle Bin as one item when recycling is enabled. Check the entire folder before selecting it. To recover a recycled folder, select it in the Windows Recycle Bin and choose **Restore**.
* **Oversized items** have a separate Windows confirmation. Check the path and size. Choose **No** to keep the item. **Yes** authorises permanent removal of that item after another check. This cannot be undone.
* **Restart as Administrator** lets Windows grant access to additional locations. Where SpaceClarity can verify the same signed-in desktop account, its personal files are scanned with ordinary permissions. See [Review Windows Leftovers](#review-windows-leftovers).
* **Windows verification** is available separately from the app. Follow the [Windows test instructions](docs/WINDOWS-VERIFICATION.md) to run the named tests with the included console executable. They require no Rust installation.

## Features added in 0.7.0

* **Read an AXON Next document.** Version 0.7.0 introduced the formatted Document view for reports, settings and history alongside searchable tables and comparisons. Version 0.10.0 opens [Plain Text](#read-and-compare-reports) first.
* **Save a text copy.** Version 0.7.0 added dated `.txt` copies of reports and maps. In 0.10.0, use **Save Text Copy** in **Reports**. The [command line](#command-line) also accepts a new text filename of your choice.
* **Start at sign-in.** In **Settings**, enable **Start with Windows** to open this copy in the tray when you sign in. This is optional and starts off. Turn it off before moving the app.
* **Review older AppData folders.** Expand [Leftover App Folders](docs/04d-appdata.png) and check the last change date, location and contents. The scanner also shows file ages for downloads. In 0.9.0 the **Unverified App Folders** category also supports manual selection.
* **Check game launcher caches.** Version 0.7.0 added launcher cache layouts that excluded account data, saved games and credentials. [Version 0.10.1](#what-changed-in-0101) expanded Steam and Epic web cache cleanup to include cookies and saved sessions.

## Review Windows Leftovers

[Windows Leftovers](docs/03c-windows-leftovers.png) covers seven locations. Standard scans list the locations you can read and leave them unchecked. Administrator scans start with eligible locations checked. Clear anything you need to keep, especially diagnostics. **Deletion of Windows leftovers is permanent.**

1. From **Home**, choose **Scan My PC**, then **View Results**. Expand **Windows Leftovers**. If Windows denies access, choose **Restart as Administrator** on Home, approve the Windows prompt and scan again.
2. Check only the locations you want to clean. Look for downloaded Windows updates, the Delivery Optimization cache, Windows temporary files, system minidumps, the system crash dump, archived error reports and queued error reports. Keep dumps and reports you still need for troubleshooting.
3. Choose **Review Cleanup**. Read the permanent deletion warning and check the other selected categories too. Choose **Clean Selected Items** to permanently remove the reviewed Windows files. SpaceClarity keeps the folders, skips read-only files even when the cache override is on, and leaves new or changed files alone. Open **View Skipped Items** on the results screen to investigate any skips.

| Location | Which files qualify |
| --- | --- |
| Downloaded Windows Updates and Delivery Optimization Cache | No minimum age. Windows may download the files again. SpaceClarity skips both caches if the update installer is busy, Windows Update requires a restart or its status cannot be checked. Finish the update, restart if required and scan again. |
| Windows Temporary Files | Files at least one day old. |
| System Minidumps and System Crash Dump | All eligible files in the Minidump directory, regardless of extension, and the separate `MEMORY.DMP` file. No minimum age. |
| Archived Error Reports and Queued Error Reports | No minimum age. Removing queued reports can discard reports that Windows has yet to send. |

If Windows asks for a different account or SpaceClarity cannot verify the signed-in desktop user, the administrator scan covers only Windows locations. Reopen normally to scan your personal files. **Previous Windows Installation** and **Hibernation** remain separate options in ordinary scans. Windows handles removal of the previous installation through Storage settings.

When the signed-in desktop account matches the verified administrator session, SpaceClarity uses ordinary user permissions for personal files and portable saves. Otherwise the account running this copy handles settings, history and reports. Personal cleanup and weekly personal cache checks require a verified desktop account. Windows checks each proposed removal against the permissions on that file.

## Earlier changes in 0.6.0

On **Disk Atlas**, select a drive or choose **Rescan**. SpaceClarity reads directory entries across the drive and lists the files it can measure in descending size order. You can explore Windows.old, Program Files, ProgramData, user folders and the Recycle Bin wherever Windows allows access. Select an ISO, virtual disk or recognised system file to see what it may contain. No item on this screen can be deleted.

* [System Files](docs/05f-system-files.png) lists the paging file, swap file and hibernation file when present at the drive root. These files can also appear in Biggest Files. Their bytes count only once. Files in This Folder lists the remaining direct files.
* [Drive Usage](docs/05g-drive-usage.png) compares space used on the local drive with the logical sizes of the files that the map measured. **Unmapped Space** appears when Windows reports more used space. Select it to see the difference and use **View Entries** for any recorded access failures. A difference cannot identify a particular locked file or tell you how much space cleanup would recover. The opposite difference can occur with hard links, online-only files and compression. A disk quota can also affect the figures.
* New reports keep these measurements when available. Viewing a saved map never queries the original drive.

In 0.6.0, **Scan My PC** checked seven Windows-managed locations during an ordinary manual scan. Version 0.8.0 reserved these locations for administrators. Version 0.9.0 checks them in both modes. It can show update downloads, Delivery Optimization data, Windows temporary files, system minidumps, the main memory dump and both queued and archived error reports. Only readable locations with measured data appear. See [Review Windows Leftovers](#review-windows-leftovers) for the current defaults.

Expanded cache checks include Chrome and Edge preview channels, Chrome for Testing, Firefox from the Microsoft Store, Opera and Opera GX profiles, Chromium graphics caches, Spotify account web caches, VS Code Insiders, Battle.net and EA web profiles, plus NVIDIA and Intel shader locations in LocalLow. Expand **Unplayed Steam Games** for the last recorded play information. The scan cannot attribute a game to a specific player.

## Find out why a reading is partial

Open **Insights → Installs** or **Insights → Live Activity**. Select the amber **Partial** badge or **View Details** at the bottom of the page. Select an amber folder row to go straight to that folder’s issues. **Show All Issues** returns to the full list. Search by name, location or reason, then select a result to read the full explanation. **Copy Path** is available for file and folder locations.

* In [Install Tracker](docs/18d-tracker-details.png), check whether the problem occurred in the baseline or the follow-up. If SpaceClarity could read a file in only one of two incomplete listings, it may be unable to tell whether the file appeared or disappeared. Such paths are excluded from the change totals. A folder can also be partial when **no known paths** were excluded. For example, SpaceClarity may have been unable to list a subfolder in either reading. It cannot count unseen files. Choose **Back to Tracker** to return.
* In [Live Monitor](docs/19b-monitor-details.png), filter by **Process Writes** or **Folder Changes**. Check the process name, process ID (PID), reading and Windows error code when available. A process may have ended between readings or Windows may have denied access. Those two readings are both needed to calculate a write rate. Details stay fixed while you read them. Monitoring continues until you stop it. Choose **Back to Monitor** and reopen the details to inspect the latest reading.

**Why does the change say 0 B when files were edited?** The change is the net difference in the sizes SpaceClarity could compare. An edited file can stay the same size, or one file’s growth can offset another’s shrinkage. A partial reading leaves some activity unmeasured. Other applications may have changed the same folders during setup.

New installation comparisons can retain paths and reasons in `installations.axn2` within the history size limits. Check file paths, account names and process names before sharing history files or screenshots.

## Check skipped entries in Application Storage Footprint

Open **Insights → Apps** and choose **Scan Apps** or **Rescan**. If SpaceClarity skipped any entries, the bottom of the [application overview](docs/17-app-footprint.png) shows the count. Select **View Entries** to see [which locations were skipped and why](docs/17b-skipped-entries.png). The list covers the whole app scan, including locations SpaceClarity checked before it could identify an application.

Search by app name, path or reason. Select a row to read a long path and use **Copy Path** to copy it. When Windows supplies an error code, the details include it. A link can appear here because following it could count the same files twice. If Windows denied access to a folder, the app’s measured size may be low.

The count covers all recorded skips. SpaceClarity keeps up to 4,096 entries with a combined limit of 16 MiB for paths and app names. If the list reaches either limit, the page shows a notice and search covers the retained details. **Back to Apps** returns to the overview. Cancelling a rescan keeps the previous completed scan and its details. This view is read-only.

## What changed in Disk Atlas

The Disk Atlas banner shows the **Unreadable Entries** count. Select **View Entries** to see [the paths SpaceClarity could not measure](docs/05d-unreadable.png). You can also open [Scan Details](docs/05c-scan-details.png) and select **Unreadable Entries** or a specific cause such as **Access Denied**. Select a row to see its location, why SpaceClarity could not read it and what to try next. This list is for inspection. An unreadable entry is not a recommendation to delete anything.

For a busy folder, close the app using it and choose **Rescan**. If Windows denied access to a protected location, leave the permissions alone. One unreadable folder can contain many files, so the map may understate its parent’s size.

* **Links and junctions.** SpaceClarity records the link itself. Following its target could count the same folder twice, cross into another drive or lead back to an ancestor.
* **Offline files.** When Windows supplies a file’s length in the directory listing, SpaceClarity can count that logical size without downloading the file. An online-only file can occupy much less space on the drive. Disk Atlas checks locally available Cloud Files folders by handle. It leaves folders marked offline, unpinned or requiring recall unopened during drive enumeration.

Live details include all recorded paths for unreadable entries, links and other coverage notes. New map reports retain the counts, unreadable paths and reasons. Other coverage notes are available in the live session. Rescanning shows the drive as it is now and cannot reconstruct a previous state.

## Report Saved

The [Report Saved popup](docs/05e-report-saved.png) shows where SpaceClarity saved your scan or map. It appears after an automatic save or when you use **Save Report** in Reports. Choose **Close** or press **Escape** to return to the same screen. The report stays on disk. To find it again, open **Reports → Saved Reports**.

## Choose What to Remove From the Recycle Bin

A fresh standard-user scan checks every eligible Recycle Bin entry across your drives. **Clear the checkbox beside anything you want to keep.** A new scan starts a new selection, so check your choices again before confirming.

Click the [Recycle Bin row or its arrow](docs/03b-recycle-bin.png) to expand it. Compare the original folders if two entries have the same name. Windows may omit a location or size. Click the row again to collapse it. Reopening the row refreshes the Windows Shell listing and preserves your choices for matching items. New entries found during a refresh start checked unless you cleared the whole category. Changed entries and possible replacements stay unchecked. Recheck the list before confirming. The main checkbox shows a partial selection if you have cleared some entries. Clear the whole category to keep everything.

Choose [Review Cleanup](docs/04c-empty-bin.png) to check the selected bin items alongside the other actions. Choose **Cancel** to make changes. **Clean Selected Items** permanently removes the checked bin entries. This cannot be undone. Items that arrive after review stay in the bin. SpaceClarity processes the bin first. Downloads and AppData folders recycled during the same cleanup stay in the bin.

Saved reports omit individual bin entries. Saved reports and demo sessions cannot delete anything from your real Recycle Bin. An administrator session can work with the signed-in user’s bin only after the desktop account is verified.

## Historical folder permissions in 0.3.15

The 0.3.15 release tried to create a protected `Data` directory if the executable’s folder did not have private permissions. On some otherwise writable drives, the app could still use only temporary preferences. Version 0.9.0 checks whether Windows can actually write the files. See [Storage and privacy](#storage-and-privacy) for the current behaviour.

If neither location accepts writes, the [session notice](docs/10b-settings-session.png) explains that changes expire on exit. An unreadable settings document still requires confirmation before replacement.

To check persistence, start the app normally, change **Send Downloads and Eligible AppData Leftovers to the Recycle Bin**, exit fully including the tray icon, and reopen the same executable. Verify the switch before any cleanup. No scan or deletion is needed.

## Changes in 0.3.14

Version 0.3.14 changed how cleanup, Install Tracker and Space Rewind handle files and saved reports. Native Windows testing was still outstanding.

* Cleanup excludes the running app’s directory by identity, recognises alternative drive prefixes and preserves unrelated empty folders. It skips protected and cloud-recall entries. Quitting during cleanup now requests cancellation and processes the result before exiting.
* Install Tracker keeps the selected file open during the baseline. A rejected replacement clears the earlier choice. The app also rejects filenames it cannot display faithfully.
* Report comparisons identify incomplete observations. A replacement report releases the previous saved map and comparison. Rewind playback visits the displayed readings, including short peaks and troughs.
* The history writer rechecks folder permissions. Report exports are ordered by their recorded instants. Icon export refuses to overwrite files.

## Earlier changes in 0.3.13

After you run **Settings → Protect Existing Files**, choose **Review Skipped Files** to see the names and reasons for up to 64 failures. The summary counts every failure. These details stay in memory. If SpaceClarity cannot save in its own folder, Settings explains which kind of folder to use.

Live Activity distinguishes processes sampled in batches from those Windows could not read. Downloads scans now hold each folder open while checking its identity. If Windows cannot confirm your account’s privilege level at startup, you can retry or cancel.

The build also checks the interface graphics before compiling the application.

## Earlier changes in 0.3.12

Version 0.3.12 limited Windows caches, dumps and error reports to inspection at both privilege levels. Version 0.6.1 supersedes that restriction for reviewed files. Windows.old still opens Windows Storage and the hibernation control stays separate.

The app checks the portable folder’s permissions. **Settings → Protect Existing Files** can restrict access to recognised documents in the same folder, after confirmation. Live Activity continues from the first deferred process when a reading runs over budget. The application update client has been removed.

## Earlier changes in 0.3.11

Version 0.3.11 removed the Recycle Bin from cleanup selections. Version 0.3.16 gave it a separate button. Version 0.3.17 restored the checkbox and combined review. Version 0.3.18 added individual checkboxes. In 0.3.24 eligible entries start checked on a fresh standard-user scan.

In 0.3.11, suspected leftover app folders were restricted to inspection and all administrator cleanup actions started unchecked. See [the changes in 0.9.0](#what-changed-in-090) and [Windows Leftovers](#review-windows-leftovers) for the current rules.

See [Windows verification](docs/WINDOWS-VERIFICATION.md) for the checks that require a Windows test environment.

## Space Rewind

[Space Rewind](docs/12-space-rewind.png) compares every reading with the first one in the selected range. All bars rise from the same bottom edge, with zero at the lower left. The graph-paper grid makes it easier to compare heights. The colour legend identifies mint as free space gained and amber as free space lost.

Select a bar to see the free space at that moment and the signed change. A white outline marks the selected bar. A short horizontal line on the baseline means the free space matches the first reading. For example, a drop from 350.9 GiB to 349.2 GiB gives an amber bar and a readout of −1.7 GiB. An equal gain produces a mint bar of the same height and a readout of +1.7 GiB.

## Disk Atlas and Reports

* [Disk Atlas](docs/05-space-map.png) shows how folders share the space in a drive or directory. Hover over a coloured segment to read its name and size. Select a folder segment or row to explore it. The eight largest entries get individual colours. **Other Entries** groups the remainder, with each folder still available in the list. **Biggest Files** compares each file to the largest file in the scan.
* Select [Files in This Folder](docs/05b-folder-files.png) in the list or click its coloured segment. The right panel shows the files stored directly in the current folder, largest first. Files in subfolders are excluded. Select **Biggest Files** to return to the drive-wide list.
* A live map reads the folder when you select it, so the list can differ from the scan. Saved maps use only the paths recorded in the report. Opening a saved map never reads the original folder on your computer.
* Select **View as Text** to read the current map inside SpaceClarity. **Back to Map** returns to the chart. To revisit a completed live map later, open **Reports → Saved Reports**, select its automatically saved report and choose **Browse Saved Disk Atlas**.
* [Reports](docs/09-scan-reports.png) opens documents in Plain Text and keeps the searchable tables and comparisons. **Close Report** clears the open report, filters, baseline and any saved map you were exploring. You can immediately open another document in the same window. Closing a report leaves the file intact.

## Track a third-party installation

Open **Insights → Installs** in a standard or administrator session. Choose a local `.exe` or `.msi` with **Choose Installer**. Check the path, edit the suggested name if needed and click **Start Tracking** once. SpaceClarity measures the folders, launches setup and compares the folders again when setup exits successfully. In an administrator session, SpaceClarity asks you to approve the exact installer before running it with administrator rights. The default is **No**. Declining leaves it closed and skips the comparison. Follow any Windows and installer prompts.

Selecting a file alone never runs it. **Cancel Tracking** stops observation and leaves any running installer alone. In demo mode, **Choose Installer** fills in a fictional path and **Start Tracking** simulates setup. See the [Install Tracker guide](INSIGHTS.md) for completion detection and its limits.

Home and Cleanup now use **Make Room** for the planner shortcut.

## Home drive history in 0.3.5

The [Home summary](docs/01b-home-history.png) compares the first and last recorded free-space values in the 30 days ending at the latest reading. It shows how many readings are available. The large value on the left is the current free space. Select the summary to open the system drive in **Space Rewind** with the same 30-day range. With fewer than two readings, the shortcut shows the history status until a comparison is possible.

## Local time in 0.3.4

SpaceClarity uses the computer’s local time zone for both manual and automatic saves. The report viewer and Insights convert each recorded time using the offset that applied then. The original scan instant stays in the document, so opening the same report in another time zone shows the corresponding local time.

## Navigation and reports in 0.3.3

The top navigation uses outlined buttons with icons and labels. The active page has a solid teal button. Narrow windows make room for the labels by hiding icons when necessary.

Choose **Reports → Open Report** and select `demo-sample_report.axn2` beside the executable to explore a fictional scan.

## English interface in 0.3.2

English headings, navigation, controls and report labels now use title case. For example, select **Insights → Make Room** to plan a cleanup or **Reports → Open Report** to explore a saved scan. Descriptions and warnings keep their usual sentence capitalisation. Existing settings and reports need no conversion.

## Windows settings save fix in 0.3.1

Version 0.3.0 could report Windows error 32 if another program held a compatible write handle to a parent folder. The same routine saves settings after cleanup, when you change preferences and when SpaceClarity records a reminder. The warning can therefore appear on different screens.

SpaceClarity now allows compatible directory writers while checking the directory’s identity and path before saving. If the file itself is temporarily locked, settings get three more attempts while the app is running. Each attempt uses the most recent preferences. A successful save clears its own warning. A persistent lock still results in a warning and the previous file stays intact.

To check the fix, start this build normally. Change a preference, wait a few seconds and restart the app to check that the change was saved. You can switch the preference back afterwards. There is no need to run cleanup again. A missed lifetime total from an earlier session cannot be reconstructed reliably from a scan report.

## Explore the eight new tools

Select **Insights** to switch between the eight views. To see them with fictional history, start `spaceclarity.exe --demo` and run a scan. For a complete walkthrough, see [Using Insights](INSIGHTS.md).

| Tab | What it does |
|---|---|
| [Rewind](docs/12-space-rewind.png) | Play back measured drive readings and inspect changes by location. |
| [Make Room](docs/13-make-room.png) | Set a storage goal and reserve, protect categories and prepare a selection for review. |
| [Simulator](docs/14-simulator.png) | Preview changes across local drives, including transfers and installation space. |
| [Regrowth](docs/15-regrowth.png) | Check how much data reappeared in each location after cleanup. |
| [Forecast](docs/16-forecast.png) | Compare 7, 30 and 90-day growth rates, uncertainty and estimated time to capacity. |
| [Apps](docs/17-app-footprint.png) | Explore application and Steam game folders and [inspect skipped entries](docs/17b-skipped-entries.png). |
| [Installs](docs/18-installation-tracker.png) | Choose a local installer and click Start Tracking. The comparison appears automatically after setup. [Review a partial comparison](docs/18d-tracker-details.png). |
| [Live Activity](docs/19-live-monitor.png) | Compare process I/O with independent directory and drive measurements. [Inspect missing readings](docs/19b-monitor-details.png). |

![Space Rewind with demonstration readings](docs/12-space-rewind.png)

## Review a cleanup

1. On [Home](docs/01-home.png), choose **Scan My PC**. [Looking Around Your PC…](docs/02-scanning.png) shows the current location and a running total. The checklist stays visible for at least five seconds. The saved report covers cleanup locations only. Choose **Cancel Scan** to stop early.
2. When the heading changes to [Scan Complete](docs/02b-scan-complete.png), the checklist stays in place and the button changes to **View Results**. If **Report Saved** appears, choose **Close** or press **Escape**. Read the category sizes, total found, locations checked and entries examined at your own pace. The message “No files were removed.” confirms that the scan left your files alone. Choose **View Results** to open **Safe to Clean**.
3. Review [categories and sizes](docs/03-results.png). Under **App Caches**, uncheck Steam and Epic web caches to keep their cookies and saved sessions. [Expand a downloads category](docs/04-review.png) to select individual files. Expand the [Recycle Bin](docs/03b-recycle-bin.png) and clear the checkboxes for items you want to keep. Expand [Windows Leftovers](docs/03c-windows-leftovers.png) to review locations selected for permanent deletion. Inspect [Leftover App Folders](docs/04d-appdata.png) before manually selecting any you no longer need. Check **Unverified App Folders** carefully. The installed application list was incomplete, so an application may still need them.
4. Choose **Review Cleanup**. Read the [confirmation list](docs/04b-confirm.png), including the actions for permanent deletion, recycling and opening another application. Choose **Cancel** to revise the selection or **Clean Selected Items** to proceed.
5. Follow the [cleanup progress](docs/06-cleaning.png). Quick cleanups take about five seconds. **Stop Cleanup** stops further work where possible. Changes already made stay in effect. The [finished screen](docs/06b-cleanup-complete.png) stays open until you choose **View Cleanup Results**.
6. Check [Cleanup Results](docs/07-done.png). If anything was skipped, choose [View Skipped Items](docs/07b-skipped-items.png) to see what happened and whether another attempt makes sense. A file in use may be removable after you close its app. Leave protected items alone. Choose **Scan Again** to check what is still eligible and review the new selection before confirming. The list does not delete or retry anything.
7. Choose **Preview Result Card** to copy the [PNG receipt](docs/08-share-card.png) or save a dated copy in the active portable data folder. The card contains totals and drive capacity readings. It omits usernames, paths and the private list of skipped items.

If SpaceClarity cannot identify the Windows scan locations or verify the portable folder, the scan stops and shows an error. Failed or cancelled scans skip the summary.

For a broader view, open [Disk Atlas](docs/05-space-map.png). Choosing a different drive starts a map. For the current drive, select **Map Drive** or **Rescan**. Browse folder totals and inspect all measured files across the drive, largest first. For an individual folder, select **Files in This Folder** to see its own files. You can copy paths and open live local folders in Explorer. Logical totals count a hard-linked file once per path. [Scan Details](docs/05c-scan-details.png) explains any gaps.

### What the scanner checks

| Area | What to review |
| --- | --- |
| Temporary files and diagnostics | Old temporary files, crash dumps and Windows Error Reporting data. |
| Recycle Bin | All eligible entries start checked on a fresh standard-user scan. Clear individual checkboxes or the whole category to keep items. Check your selection in [Review Cleanup](docs/04c-empty-bin.png) before confirming permanent removal. Unchecked items stay in the bin. |
| Browsers | Specific cache directories for Chrome, Chromium, Edge, Brave, Vivaldi, Firefox and Opera. The browser’s password and bookmark stores are outside these rules. |
| Applications | Caches for apps such as Discord, Spotify, Slack, Teams and VS Code, package managers including npm, pip, Yarn and NuGet, and game launchers including Steam, Epic, Battle.net, EA, Ubisoft Connect, Riot and GOG. Steam and Epic web caches start checked and may contain sign-in cookies. |
| Graphics Shader Caches | NVIDIA, AMD, Intel, DirectX and Steam caches. AMD checks include DirectX, OpenGL and Vulkan cache folders. Eligible caches start checked, like Browser Caches and Temporary Files. Clear the checkbox before **Review Cleanup** to keep them. Games may stutter briefly while they rebuild deleted shaders. |
| Downloads | Old Installers checks for setup files at least seven days old directly in Downloads. Large Downloads checks Downloads and its subfolders for other files of at least 250 MiB untouched for 30 days. It excludes recognised installer extensions. Both groups start unchecked. In Settings, choose whether selected downloads go to the Recycle Bin or are permanently deleted. |
| Steam Games | Steam must report at least 1 GiB installed. The list includes games last played at least 60 days ago and games with an unknown play date. They start unchecked. Steam handles uninstall requests. |
| Leftover App Folders | Check the folder in Explorer before selecting it. The age and lack of an installed app match cannot tell you whether a folder contains valuable files. |
| Windows-managed items | Expand **Windows Leftovers** to select individual locations for permanent cleanup. Standard scans show readable locations unchecked. Administrator scans preselect eligible locations. Windows Storage is also available. Previous Windows installations open in Windows Storage for review. Disabling hibernation requires elevation and also disables Fast Startup. Settings offers a way to restore hibernation. |

For ordinary file cleanup, SpaceClarity rechecks the identity, location, length and modification time of reviewed files before removal. Replaced files, links, multiply linked files and files Windows refuses to open for cleanup are skipped. A recycling failure never authorises automatic permanent deletion.

**Read-only cache files.** By default, read-only files are excluded. In Settings, turn on **Include Read-Only Files in Rebuildable Caches** and scan again from Home. This only applies to designated browser, webview and graphics caches. Locations with read-only files start unchecked. The confirmation shows how many read-only files you selected. Deletion is permanent. If Windows does not support the operation, or the file has changed, SpaceClarity skips it. It never clears the read-only attribute as a fallback. Downloads, saved app data, temporary files and all seven Windows locations keep their read-only protection.

**Leftover App Folders.** SpaceClarity compares installed app names and locations with folders on disk. It can offer unmatched folders under Local, LocalLow and Roaming AppData that contain at least 50 MiB and have been untouched for at least 90 days. A portable app may still use one. Check the displayed age, open the folder in Explorer and back up any settings, saved games or other personal data you need. These folders start unchecked and require manual selection.

**Choose a destination before cleanup.** In Settings, **Send Downloads and Eligible AppData Leftovers to the Recycle Bin** starts on. SpaceClarity sends selected downloads and whole eligible AppData folders to the bin. If you switch it off, cleanup permanently deletes the reviewed files in those categories. If the reviewed folder contents change before handoff, the folder is skipped. Windows Leftovers and other cleanup actions keep their own rules.

**If an item is too large for the bin**, Windows asks whether to permanently delete that specific file or folder. **No** is the default. Decline or close the prompt to keep the item. **Yes** allows permanent deletion only after SpaceClarity checks the item again. Other recycling errors cause a skip. See **View Skipped Items** on the results screen.

**Unverified App Folders.** If the installed app list is incomplete or empty, SpaceClarity still excludes known matches and puts eligible unmatched folders in a separate group. Check the path and contents in Explorer. Select only folders you recognise and no longer need. The warning also appears at confirmation. The app checks the folder again before cleanup and skips it if it no longer qualifies. Suggested plans cannot select these folders.

The receipt separates permanently removed bytes, files moved to the Recycle Bin, requests sent to other apps, completed system actions and skipped items. File and map totals use logical sizes. Compression, sparse allocation, recycled files and other disk activity can make the change in available space differ from the removal total. Opening Steam or Windows Storage records a handoff without assuming that another app removed anything.

## Read and compare reports

1. In [Reports](docs/09-scan-reports.png), select **Open Report** and choose a file. To try the bundled report, select [demo-sample_report.axn2](demo-sample_report.axn2) beside the executable. Use **Saved Reports** for your own saved scans and maps.
2. **View Reports** opens with **Plain Text** selected. SpaceClarity displays the contents without markup. Scroll through it, select a passage, or use **Copy Text** to copy the text. For long documents, use the page controls to move between pages and **Copy Page** to copy only the current page.
3. Choose **Document** for a formatted view. Search **Cleanup Candidates** for cleanup findings. For a drive map, use **Folders** or **Largest Files**. The viewer shows tabs and totals only for the data in the report. The bundled example includes both kinds of data. Select a row to see and copy its full path.
4. Choose **Close Report** when you’re finished. For [settings, history and other documents](docs/09b-document.png), choose **Close**. Reading settings does not apply them. The original file stays intact.

![View Reports showing the bundled scan in Plain Text](docs/sample-report.png)

### Read the drive measurements

Open a **Disk Atlas** report under **Reports → Saved Reports**. A **Scan My PC** report contains cleanup findings only.

* **Folders** shows the size and file count of each mapped folder, including its subfolders. Look at the top-level folder for the total. Adding the rows together would count some files more than once.
* **Largest Files** lists measured files by size, largest first. Use **Search Report** to find a filename or part of its path. Large files can be essential to Windows or your apps. Their presence here does not make them cleanup candidates.
* In a report table, **Drive Mapped** shows the combined logical size of the measured files. Select the card or focus it and press **Enter** or **Space** to open the saved map. In **Plain Text** or **Document**, choose **Browse Saved Disk Atlas**. This works in the main window and in a separate **View Reports** window. The map uses the readings in the report, even if the original files have changed.

**Drive Mapped** can differ from the used space Windows shows. Compression, hard links and files the scanner could not read can affect the figures. Use **View Entries** on a partial map to inspect recorded access errors.

**Compare two scans.** Run two scans with this build. Open the second report, select **Choose Baseline** and open the first. **Changes** shows signed differences. Compare maps of the same root or compare two cleanup scans. Each folder total already includes its descendants, so adding parent and child changes would count some files twice. Cleanup comparisons measure changes in eligible candidates. Select **Clear Baseline** to leave the second report open.

**Open a report in a separate window.** Drop a document onto `spaceclarity.exe` to open **View Reports** alongside the main window. Opening a saved document cannot authorise cleanup or start a scan. SpaceClarity can open AXON Next documents larger than 64 MiB. Available memory can limit very large documents.

### Save an optional copy

You can read the entire document in SpaceClarity without saving a copy. Once a report opens, **View Reports** offers two ways to save a copy.

* **Save Report** creates another `.axn2` copy of the open scan report. The original stays intact. The `created` field records the instant of the scan. Saving a copy changes the time in the filename only.
* **Save Text Copy** writes a readable `.txt` copy of the open document for use outside SpaceClarity. Check for private paths and account details before sharing either format.

SpaceClarity saves copies in the [active portable data folder](#storage-and-privacy). The original scan time stays in the report.

### Report filenames

Automatic saves use `Cleanup-Scan-` for **Scan My PC** and `Disk-Atlas-` for **Disk Atlas**. Saving a copy of a report containing both kinds of data, such as the bundled example, uses `Combined-Scan-`. These examples show a scan taken on 7 December 2026 at 2:30 p.m. local time, with a UTC offset of −07:00.

| Report | Example filename |
| --- | --- |
| Cleanup scan | `Cleanup-Scan-12-Findings-2026-12-07_14-30-00-0700.axn2` |
| Disk Atlas | `Disk-Atlas-C-82543-Files-2026-12-07_14-30-00-0700.axn2` |
| Combined report copy | `Combined-Scan-C-12-Findings-82543-Files-2026-12-07_14-30-00-0700.axn2` |

**Findings** counts the entries saved in the report. A single finding can cover many files. The live list of Recycle Bin items stays out of the report. **Files** counts mapped files. Map names use a drive letter or the word `Folder`. The generated name omits personal folder and account names.

Automatic saves use the scan time. **Save Report** and **Save Text Copy** use the local time you save the copy, including milliseconds. For example, `Cleanup-Scan-12-Findings-2026-12-07_14-35-04.123-0700.axn2` is a later copy of a scan with 12 findings. If a name is already taken, SpaceClarity adds a number. The [command line](#command-line) still accepts a filename you supply.

Text copies of reports use the same pattern with `.txt`. Text copies of other AXON Next documents show the number of rows displayed in the viewer. For example, `AXON-Document-12-Rows-2026-12-07_14-35-04.123-0700.txt` contains 12 displayed rows. A count of one uses `1-Finding`, `1-File` or `1-Row`.

**Saved Reports** orders reports by time, taking the recorded UTC offset into account. You can open a custom filename with **Open Report**.

### Storage and privacy

A normal launch creates a missing `settings.axn2` with the initial preferences before you change anything. Opening a report in a standalone window or starting a demo session does not create a settings file. If you see a session-only warning, changes last until you exit. SpaceClarity asks for confirmation before replacing a settings file it couldn’t read.

SpaceClarity uses [serde_axon 1.2.0](https://crates.io/crates/serde_axon/1.2.0) from crates.io for settings and scan reports. `Cargo.lock` pins the package and registry checksum.

SpaceClarity first looks for existing settings in a usable `Data` directory, then beside the executable. Without existing settings it reuses a usable `Data` directory. In a shared folder it tries to create a private `Data` directory when the drive supports it. Otherwise it uses the executable’s own folder if writable. SpaceClarity stays inside its own directory and leaves existing files and folder permissions in place. It never redirects saves to AppData, the Desktop or the process’s working directory.

Choosing a private folder is optional. On a shared drive, other people with access might read or alter your reports, settings or executable. Use a location you trust before launching the app with administrator rights. Files on FAT or exFAT cannot have individually protected Windows permissions. A drive that is full, read-only or disconnected can still prevent a save.

Copying documents can change their permissions. On drives with Windows file permissions, choose **Settings → Protect Existing Files**, read the scope and confirm with **Protect Files**. This checks settings, both history files and automatically named scan and map reports in the active data directory only. It skips linked, offline, invalid, inaccessible and other users’ files. The result counts changed and skipped documents. Already protected files need no change. The tool leaves the folder permissions, document contents, custom filenames, bundled example and all other directories alone.

| Document | File name or pattern | AXON document type |
| --- | --- | --- |
| Preferences | `settings.axn2` | `spaceclarity/settings` |
| Drive history | `history.axn2` | `spaceclarity/history` |
| Installation comparisons | `installations.axn2` | `spaceclarity/installations` |
| Cleanup scan | `Cleanup-Scan-*.axn2` | `spaceclarity/scan-report` |
| Disk Atlas | `Disk-Atlas-*.axn2` | `spaceclarity/scan-report` |
| Combined report copy | `Combined-Scan-*.axn2` | `spaceclarity/scan-report` |
| Bundled report | `demo-sample_report.axn2` | `spaceclarity/scan-report` |

Every new AXON Next file begins with `axondoc`. Settings, drive history, installation comparisons and scan reports all use indented, multiline text. A text editor shows the field names and AXON Next syntax. To read the values without markup, choose **Reports → Open Report** and use **Plain Text**.

In a scan report, `created` takes a native AXON Next date-time. The caret introduces the value, `T` separates the date and time, and the signed offset reflects the local time zone at the time of the scan. The value has no quotation marks.

```text
created: ^2026-12-05T17:54:48-06:00
```

Scan reports have a specific document type and schema. You can also read [settings and history](docs/09b-document.png) in **View Reports**. Choose **Close** to leave that view. **Saved Reports** excludes the bundled document and the three files containing private application state. **Open Report** can read a report from another location without changing the original.

Scan reports save automatically in ordinary and administrator sessions when the portable data directory is writable. Demo preferences stay in memory. Reports and history can include personal folder names and paths. Review them before sharing or share just the result card.

## Settings and background checks

[Settings](docs/10-settings.png) includes the cleanup destination for downloads and eligible AppData folders, appearance, language, tray behaviour and reminders. The language list starts with **Windows (Auto)**, **English** and **Français (Canada)**.

Under **Application → Language**, the default **Windows (Auto)** follows your Windows display language. French (Canada) (`fr-CA`) selects **Français (Canada)**. English (Canada) (`en-CA`) selects **English**. SpaceClarity also supports Russian, Simplified Chinese, Vietnamese and Brazilian Portuguese. SpaceClarity looks for the specific language and region, then the base language, then English. With the files supplied, French (France) (`fr-FR`) therefore uses English. Your region and keyboard layout have no effect on this choice.

A language you choose manually overrides automatic selection in both the app and the standalone report viewer. From the French interface, open **Paramètres → Application → Langue** and choose **English** to use English or **Windows (auto)** to follow Windows again.

Under **Application → Appearance**, choose **Light** (the default) or **Dark**. The app changes immediately and saves your choice in `settings.axn2`. The standalone report viewer uses the same preference. Changing the Windows colour mode or display language leaves your appearance unchanged.

**Which controls can I use?** An off switch can still be clicked. The tray, startup, read-only cache cleanup, low-space notifications and weekly checks start off. **Below** and **Check Every** start at 10 GiB and 30 minutes. You can change either value at any time. Changing them alone leaves notifications and the tray off. Turn on **Notify Me When the System Drive Is Low on Space** when you’re ready to receive alerts. **Pause Reminders for One Day** becomes available when either the low-space notification or the weekly check is on. Turning on either check also enables the tray.

**Start with Windows** is available in both session types with writable settings. It applies to the account running SpaceClarity. If you entered credentials for a different administrator, check which account you intend to register. Enable it to register this copy under the current user’s `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` key. Windows starts the executable with `--background` at sign-in. This also enables the tray. A disabled Windows startup entry stays disabled until you enable it in **Windows Settings → Apps → Startup**. SpaceClarity leaves unrelated entries alone. Turn startup off before moving or removing the folder. The portable app has no installer or automatic updater.

- **Low space** checks the system drive every 30 or 60 minutes at a threshold of 1 to 500 GiB.
- **Weekly cache review** requires a verified desktop account. It waits for five minutes of inactivity and AC power. It stops on activity, battery power or a five-minute timeout. It can remind you when it finds at least 1 GiB.
- Both checks share a limit of one reminder in 24 hours. The tray menu can pause reminders for a day. Opening a notification starts a fresh review. Background checks never run cleanup.

When periodic readings and low-space reminders are both on, a sufficiently reliable recent trend can also warn when the system drive is projected to reach the threshold within a week. This shares the existing daily reminder limit. History settings are under **Insights → Rewind → History**.

### Edit or add a language

Open [How to Translate SpaceClarity](Languages/SpaceClarity-Translation-Guide.html) to try a short German translation, check your progress and learn how to create your own language file.

Open the `Languages` folder beside `spaceclarity.exe`. It stays there even if the app saves your settings in `Data`. The six supplied language files are [English](Languages/en.axn2), [Canadian French](Languages/fr-CA.axn2), [Brazilian Portuguese](Languages/pt-BR.axn2), [Russian](Languages/ru.axn2), [Vietnamese](Languages/vi.axn2) and [Simplified Chinese](Languages/zh-CN.axn2).

1. To change a translation, open its file in a UTF-8 text editor. To add a language, copy `en.axn2` to a new file in the same folder. For German, use `de.axn2`, set `code` to `"de"` and set `name` to `"Deutsch"`. You can add your name under `translator`.
2. Keep `axondoc{` at the start, preserve the section and entry names and edit the text in quotation marks. Keep every `{}` placeholder where its value belongs. In `common.item_number`, for instance, `"Item {}"` could become `"Eintrag {}"`.
3. If a translation should be identical to the English text, list its full key in `language.same_as_english`. See [fr-CA.axn2](Languages/fr-CA.axn2) for examples such as `"common.total"`. Leave English text that still needs translating off this list.
4. Save as UTF-8. Exit the app completely, including its tray icon, and close any standalone report windows. Reopen SpaceClarity, choose the language and select the progress line under **Settings → Application → Language**. **Translation Details** lists problems by key so you can find the relevant section in your editor.

SpaceClarity checks the files directly inside `Languages` at startup. The filename must match the language code. Use one file per code. For example, `fr_CA.axn2` and `fr-CA.axn2` conflict. If the language you selected becomes unavailable, SpaceClarity uses English and retains your saved choice. Restore the file and restart to use it again.

The progress total comes from the English entries built into this version. Missing or blank text, invalid values, incorrect placeholders and unmarked copies of English do not count towards completion. Extra keys cannot raise the percentage. For an unusable entry, SpaceClarity tries the local English text and then its built-in English copy. A complete translation still needs a human review for meaning and fit.

### Update checks

This test build contains no update client, release feed, or updater preferences. The release signing workflow is separate from the application.

## Command line

Quote paths containing spaces. Use `--scan-report NAME [--map DIRECTORY] [--demo]` with a new `.axn2` or `.txt` output name. The command saves cleanup findings and maps the system drive by default. Supply `--map DIRECTORY` to change the mapping location. With `--demo`, both the findings and the map are fictional. For `--export-text`, give the path to an existing AXON Next document and a new `.txt` output name. A full output path must point inside the active portable data folder. SpaceClarity rejects other output directories, reserved document names and existing files. A bare output name always refers to this data folder, even if the command runs from elsewhere.

| Command | Result |
| --- | --- |
| `spaceclarity.exe --demo` | Run a fictional desktop session. |
| `spaceclarity.exe --sample-report` | Open the bundled scan in a separate **View Reports** window. |
| `spaceclarity.exe --open-report report.axn2` or `spaceclarity.exe report.axn2` | Read a scan report or another supported AXON Next document. |
| `spaceclarity.exe --background` | Start in the tray when preferences permit it. |
| `spaceclarity.exe --scan-report review.axn2` | Save cleanup findings and a map of the system drive in one report. |
| `spaceclarity.exe --scan-report review.txt` | Save cleanup findings and the system drive map as plain text. |
| `spaceclarity.exe --export-text demo-sample_report.axn2 sample.txt` | Create a readable copy without changing the source document. |
| `spaceclarity.exe --scan-report mapped.axn2 --map "D:\Projects"` | Map the specified drive or directory in place of the system drive. If the scanner cannot open the requested root, the command reports an error. |
| `spaceclarity.exe --scan-report example.axn2 --demo` | Export fictional cleanup findings and a fictional drive map. |
| `spaceclarity.exe --compare baseline.axn2 current.axn2` | Print signed differences in bytes. |
| `spaceclarity.exe --shots DIRECTORY` | Render the demo screens and receipt as PNG files off screen. |
| `spaceclarity.exe --export-icon spaceclarity.ico` | Write a new local ICO with ten sizes from 16 to 256 pixels. Use a standard session. Existing files are never replaced. |
| `spaceclarity.exe --help` or `spaceclarity.exe --version` | Print usage or version information. |

## Build and verify

Use stable Rust 1.96 or later. For the Windows MSVC target, install the C++ build tools and Windows SDK. Run these commands from the source directory.

```sh
cargo test --locked
cargo build --release --locked
```

The Windows build produces `target/release/spaceclarity.exe`. To cross-compile from Linux, install the `x86_64-pc-windows-gnu` Rust target and MinGW-w64 tools, then run the following command.

```sh
cargo build --release --locked --target x86_64-pc-windows-gnu
```

On Linux, install the Fontconfig development files and pkg-config before building. For development on Linux, the demo and standalone report viewer can run from source. Only the Windows x64 release is shipped and supported. To try external translations during development, copy the entire `Languages` folder beside the executable in the build output directory. The screenshot command uses Slint’s `MinimalSoftwareWindow` to render the demo off screen without a Windows desktop.

```sh
cargo run --locked -- --demo
cargo run --locked -- --sample-report
cargo run --locked -- --shots new-screenshots
```

### Build a portable bundle

For a portable build, place the entire `Languages` folder, `SpaceClarity-Help.html`, `demo-sample_report.axn2`, `ThirdParty.txt`, `LICENSE` and `GPLv3.html` beside `spaceclarity.exe`. The [Windows build workflow](.github/workflows/windows.yml) assembles the notices from `notices/*.txt` and `assets/*-LICENSE.txt`. The [release signing guide](packaging/SIGNING.md) explains how to verify the publisher and checksums before first launch.

## Dependency changes in 0.2.3

Slint and its build tools now use 1.19.1. The Windows bindings share one version each of `windows` and `windows-core`. The normal dependency tree dropped from 27 duplicated library names to five on both Windows x64 targets. Three remain when procedural macros are excluded. The [dependency review](DEPENDENCIES.md) lists the versions, their consumers, the full lockfile comparison and the checks that prevent regressions.

## Verification

### Verification for 0.14.5

The Windows x64 application and its verification tools were cross-compiled from the reorganised source with Rust 1.101.0-nightly (c980177d8) and MinGW-w64. The application uses the optimised release profile. The Linux run passed 306 unit tests and one command-line integration test, including the simulated scan, selection, confirmation and report workflow. The standalone verifier’s self-test also passed. The [Windows checks](docs/WINDOWS-VERIFICATION.md) cover the operating system features that still need a native test.

### Verification for 0.14.4

The Windows x64 application and verification executables were rebuilt from source with Rust 1.100.1 and MinGW-w64. The release build uses optimisation level 1 and 64 code generation units. The Slint interaction test covers the updated About layout at 880 × 620 and 1180 × 800 in both themes. It checks that the GPLv3 logo does nothing when clicked, the licence text opens the licence and **Open Help** opens the guide. Native Windows testing remains pending.

### Verification for 0.14.3

The Windows x64 app and verification executables were built from source using Rust 1.100.1 and MinGW-w64. The portable build used the release profile with optimisation level 1 and 64 code generation units. The Slint interaction test checks the GPLv3 artwork in both themes at 880 × 620 and 1180 × 800. It clicks three points on the logo, then checks the licence text and Help button separately. The [manual checklist](docs/WINDOWS-VERIFICATION.md) covers the same controls on Windows. Native Windows testing remains pending.

### Verification for 0.14.2

The portable package uses the existing unsigned 0.14.1 Windows executables. The application and UI test executable now reference the supplied PNG in a read-only data section. The version information and executable checksums were updated directly. A source build uses the same PNG through the existing Slint image reference. The [Windows checklist](docs/WINDOWS-VERIFICATION.md) covers the About screen in both themes. Native Windows testing is pending.

### Verification for 0.14.1

This packaging update reuses the unsigned 0.14.0 Windows binaries with updated version information and PE checksums. The application code and all six translations are unchanged. The release workflow includes the tutorial when it stages and verifies the portable files. Native Windows testing remains pending.

### Verification for 0.14.0

The Linux test run passed 304 unit and interaction tests plus one command-line integration test. A separate comparison confirmed that all 858 original entries in each of the six languages retained their values. Each file now has 887 entries.

In a disposable copy of the Linux build, changing only the Home heading in `Languages/en.axn2` and relaunching changed only that heading on the rendered screen. With the folder removed, Home matched the original English rendering. A Canadian French file with two usable entries and a missing placeholder showed 2/887 and 885 remaining. Restoring the complete file brought the count back to 887/887. These checks used the same executable throughout. The Windows x64 executables were cross-compiled. Native Windows testing is still pending.

The [Windows language checks](docs/WINDOWS-VERIFICATION.md#check-editable-language-files) cover startup discovery, edits made without recompiling, translation progress and fallback in a disposable copy.

### Verification for 0.13.4

The interface test clicks **GPL-3.0-only** and **Open Help** at 880 × 620 and 1180 × 800. It checks that each click requests only the intended document without launching a browser. It also checks the banner in both themes. The [Windows checks](docs/WINDOWS-VERIFICATION.md) include opening the actual guide on Windows.

### Verification for 0.9.1

All 274 application tests passed on Linux, including the result card colour check and the comparison between the exported icon and the Windows resource. The standalone verifier’s parser test also passed. The Windows verifier now includes 20 named checks.

All ten icon sizes in Windows resource group 1 matched the supplied ICO byte for byte in the portable app and both verification executables. The tray requests that resource at the system’s small-icon size. The offline guide includes 43 fresh screenshots and 34 verified internal link targets. Interactive checks in Explorer and the Windows notification area remain pending. See [Windows verification](docs/WINDOWS-VERIFICATION.md#check-the-circular-logo).

### Verification for 0.9.0

The 0.9.0 test run on Linux passed all 273 application tests (272 unit tests and one integration test). The standalone verifier’s result parser also passed its test. The Windows x64 release, console test suite and verifier all cross-compiled. The packaged verifier includes 18 named checks. Native Windows execution and the interactive steps remain pending.

A synthetic 85,260,332-byte AXON Next report passed through the application’s text exporter. All 405,000 folder paths and 1,050,000 file paths matched the inputs in order. This checks large document handling. It does not measure a live Windows drive or exercise Explorer permissions.

The [native Windows guide](docs/WINDOWS-VERIFICATION.md) covers administrator sessions, writable portable drives, uncertain app folders, nested installers, large maps and large documents. Double-click `verification/Verify-Windows.exe` in a disposable standard Windows account for the packaged automated checks. Keep the companion test executable in the same folder. Interactive Windows verification remains outstanding.

### Historical verification for 0.8.0

All 266 application tests passed on Linux (265 unit tests and one integration test). The x64 Windows application and both test executables cross-compiled successfully. Native Windows verification remains outstanding.

In a disposable standard Windows account, double-click `verification/Verify-Windows.exe` to run ten named checks without installing Rust. Keep the other test executable beside it. Follow the interactive checklist for sign-in, administrator approval, oversized items and restoring a recycled folder.

The [Windows checklist](docs/WINDOWS-VERIFICATION.md) covers account permissions, startup, the Recycle Bin, oversized items and lifetime totals. The bundled `verification/SpaceClarity-Windows-Tests.exe` runs selected checks on Windows. Use the named commands in the guide on a disposable account. A successful cross-build alone cannot verify native behaviour.

### Historical verification for 0.7.0

All 255 unit tests and the command-line integration test passed on Linux. The Slint interaction test went from a scan through reviewed cleanup, opened a saved report, switched between its document and tables, then opened a settings document in the isolated viewer. Separate checks covered startup registration and rollback with simulated registry data, launcher cache discovery, AppData eligibility, changed files and failed recycling. The command-line test verified plain-text exports and refused to overwrite existing files. The Windows x64 application and its test code passed cross-compilation checks. All 43 screenshots in the offline guide were regenerated with the Slint software renderer.

The 0.7.0 checks used simulated Windows operations.

### Historical verification for 0.6.1

The Windows x64 executable was cross-compiled on Linux with Rust 1.100.1. The build uses Slint 1.19.1 and the locked crates.io release of `serde_axon` 1.2.0. To reproduce the build options used for the 0.6.1 package, run the following command with the MinGW-w64 toolchain available.

```sh
cargo build --release --target x86_64-pc-windows-gnu --locked -j4 --config 'profile.release.opt-level=1' --config 'profile.release.codegen-units=64' --config 'profile.release.build-override.opt-level=0'
```

All 230 unit tests and the command-line integration test passed on Linux. Temporary fixtures covered cleanup in each of the seven Windows locations, including recent files, new arrivals, changes made after a scan, cancellation and directory preservation. The rendered Slint test selected and cleared the Windows group, checked two locations, cancelled the first review and confirmed only the chosen Windows locations alongside the existing selections. Windows Update responses were simulated. Other tests cover cache profiles, protected folders, system-file indexing, usage differences in both directions and AXON Next reports. The interaction test opens the new rows and checks how to return to Biggest Files. Activity tests cover 143 simulated unavailable processes, an incomplete folder reading with no individually identified exclusions, separate reading failures and storage limits. Interaction tests open the details from the rendered controls, filter the list and return to the original view.

The Apps test opens View Entries from the banner, selects a different row, searches by error code and app name, checks the empty state and verifies that Back to Apps preserves the original app search. Additional checks cover links, unreadable Steam manifests, sanitised paths and the limit on retained details. The interface test renders an active location partway through the scan, verifies that a quick scan lasts at least five seconds, checks that the final counts remain visible and clicks **View Results** to open **Safe to Clean**. Other checks cover cancellation, empty results and setup errors. The Disk Atlas test filters unreadable paths by cause, checks the Windows error code and opens the list from the map. It dismisses the report popup with both Close and Escape and checks that an unrelated warning survives. It also opens Scan Details, changes the selected path, returns to the chart, clicks the Files in This Folder row, returns to Biggest Files, clicks the corresponding chart segment and navigates into another folder. Separate checks cover isolation of saved file lists, size ordering, cancellation, skipped links and listing limits. The shader cache tests check default selection across graphics vendors and confirm that clearing the shader checkbox leaves Browser Caches and Temporary Files selected. The Slint interaction test clicks the Recycle Bin row and a file checkbox, checks the partial selection and verifies that Review Cleanup excludes the unchecked entry. It closes and reopens the category, exercises the main checkbox, cancels a review and simulates a combined cleanup. The same test checks that a fast cleanup takes at least five seconds, the finished screen waits for input and **View Cleanup Results** opens the receipt. It opens **View Skipped Items** after a stopped cleanup and checks that a new receipt clears the previous list. It also exercises the other cleanup categories, all eight Insights tabs, Settings, a saved report and its drive map.

A separate Linux check for 0.4.0 used 400 links back to the scan root, one readable file and one file inside a directory with no read permission. The scan recorded the 400 references once, measured the readable file and reported the one inaccessible folder. Restoring access on the fixture and rescanning counted both files and left no unreadable entries. This test uses synthetic data.

Tests with simulated Shell objects cover duplicate names, replaced items, new arrivals, changed metadata, missing entries, interrupted operations and verification of the remaining items. These tests exercise the selection logic without deleting any personal files. The Windows x64 test code passed cross-compilation checks. The screenshots were rendered from the compiled interface using Slint’s software renderer. The system font and window frame can vary on Windows.

The integration test ran a copy of the executable from a writable test folder and checked its output independently of the current working directory. No live Windows session or cleanup of actual Windows files was run. For a first look, use `spaceclarity.exe --demo`.

See [Windows verification](docs/WINDOWS-VERIFICATION.md) for the remaining Windows checks. The [release signing instructions](packaging/SIGNING.md) cover certificate provisioning and verification.

### Test package integrity

`SHA256SUMS.txt` lists each file in the ZIP except the manifest itself. These hashes can detect changes to individual files. They do not verify the publisher. The ZIP contains no test certificate or signing key.

## Credits

The **About** screen displays the **Made with Slint** credit using the official `AboutSlint` widget. SpaceClarity’s interface uses [Slint 1.19.1](https://slint.dev/). The cleanup workflow draws on [Roomy by krezio](https://github.com/krezio/roomy). See the [Roomy MIT notice](notices/Roomy-MIT.txt), [dependency notices](notices/Dependencies.txt), [interface font licence](assets/FONT-LICENSE.txt) and [display font licence](assets/DISPLAY-FONT-LICENSE.txt).
