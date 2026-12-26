# SpaceClarity 0.19.2 reference and development history

[Project overview](README.md) · [Cleanup](#review-a-cleanup) · [Reports](#read-and-compare-reports) · [Storage](#storage-and-privacy) · [Settings](#settings-and-background-checks) · [Command line](#command-line) · [Verification](#verification)

This reference describes the Windows installation. For a downloaded copy of the source, start with the [Windows build instructions](README.md#build-from-source). Earlier version notes describe the behaviour at the time of each change.

SpaceClarity shows what occupies a Windows drive and lets you review cleanup actions before anything is deleted. The scanner, cleanup engine, report handling and Windows integration are written in Rust. Slint compiles the [window](src/SpaceClarity/MainWindow) and [control](src/SpaceClarity/Controls) definitions into Rust at build time and draws the desktop window with its software renderer.

## Start here

Choose **Settings → Open Help** to open the [illustrated guide](SpaceClarity-Help.html) in your default browser. The guide works offline. Select any screenshot to enlarge it.

A native 64-bit helper checks the installation folder’s ownership, permissions and path during installation, repair and removal. A reused folder must also protect the files it passes rights on to, and standard users must be able to open it and read and run its files. After copying, Setup gives every installed file its own protected permissions: only Administrators and Windows can change it, and every user can read and run it. An update first checks anything it would keep, such as an extra dictionary. Setup displays the reason for a rejected folder in the setup language. A folder that still holds SpaceClarity’s own files after Windows stopped listing it in **Settings → Apps** is reinstalled in place: Setup replaces those files, protects them and registers SpaceClarity again. Anything else in it apart from `Data` and `Languages` still stops Setup. If an update is interrupted, for example by a power cut, run Setup again: it puts the earlier files back and then installs its own version. Setup preserves user-added language files on reinstall when they are ordinary .axn2 files with names distinct from the bundled dictionaries and only administrators can change them. Only one SpaceClarity Setup or uninstaller runs on a PC at a time, in any session. Each reads the registered installation again just before it changes a file, and stops without changing anything if another program installed, updated or removed SpaceClarity while its window was open. The uninstaller also checks again that SpaceClarity isn’t running.

Run `SpaceClarity-0.19.2-Windows-x64-Setup.exe` and approve the administrator prompt. A new installation uses `%ProgramFiles%\SpaceClarity`. Setup creates the shared desktop shortcut and Start menu entries for the program, offline Help and uninstaller. Updates and repairs restore missing shortcuts. Setup leaves unrelated shortcuts in place. The **Open SpaceClarity** box on the last page starts unchecked. [Installation instructions and downloads](README.md#install-on-windows).

Run the installer again for the installed version to repair the program and Help, check the installed files, restore shortcuts or remove SpaceClarity. Setup checks file permissions and compares SHA-256 digests for the program, twelve bundled resources and the uninstaller. It generates a fresh copy of the uninstaller in a temporary folder for comparison. Setup copies the results to the clipboard only when you choose **Copy details**.

For an unattended check, run the matching installer with `/S /VERIFY`. Exit code 0 means the files passed, 4 means Setup found differences and 1 indicates a failed check or an incompatible installation. Use `/S /RESTORELINKS` to restore shortcuts only after the files pass verification. Running the matching installer with `/S` alone performs a repair.

Settings, history, reports, text copies and exported result cards go in each Windows account’s own `%LOCALAPPDATA%\SpaceClarity` folder. Uninstalling through Windows Settings keeps these files, and a later installation uses them again. See [Storage and privacy](#storage-and-privacy).

The Windows workflow produces an unsigned test installer. Signing is a separate optional step on the protected branch. See [Build and signing notes](packaging/SIGNING.md).

## Licence

Choose **About → Read GPLv3** to open the [full licence](GPLv3.html) in your browser without an internet connection. The [plain-text copy](LICENSE) is in the same folder.

SpaceClarity is free software. You may redistribute it and modify it under the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`). It comes without warranty, to the extent permitted by law.

This build uses Slint under its GPL-3.0-only option. The [third-party notices](ThirdParty.txt) preserve the terms for dependencies and artwork, including the MIT or Apache-2.0 choice for `serde_axon` 1.2.0. The [Roomy MIT notice](notices/Roomy-MIT.txt) is included.

## Version numbering

SpaceClarity uses **major.minor.bugfix**. See the [change log](CHANGELOG.md) for the release history.

## What changed in 0.19.2

**Scan.** If the page is less than 583 pixels high, it uses smaller drawings and rows. That is enough for six rows even in the smallest window.

## What changed in 0.19.1

**Window.** SpaceClarity asks Windows on which screen a new window would open, and how much of that screen the taskbar leaves free. At 100%, the window normally has 1120 × 760 pixels inside its frame, and at least 880 × 620. If you open it again from the notification area, it’s where it was, unless its screen has changed since.

## What changed in 0.19.0

**Cleanup.** Each row of **Confirm Cleanup** gives its path all the room that the action on the right leaves. Point at a path that is still too long to read all of it.

## What changed in 0.18.9

**Installs.** `AppData\Local\Programs` is read like the Program Files folders: each folder in it is an app of its own, with its own share of the limit on entries. Files directly in it are listed under **Programs**. Comparisons that were saved before stay as they are.

## What changed in 0.18.8

**What Changed?** For each drive, `history.axn2` holds the names of the folders that were directly on it at the last scan in Disk Atlas. A folder that wasn’t among them starts at 0 B at the time of that scan. One that isn’t there any more ends at 0 B. A folder that couldn’t be read at the time counts as neither new nor deleted. The first scan with this version makes the list, so new folders are found from the second one on.

## What changed in 0.18.7

**What Came Back?** A scan notes which locations it could read without finding anything to clean, and which ones no longer exist. If something was found or cleaned there before, the history gets a reading of 0 B, once for as long as the location stays empty. A location that couldn’t be checked stays on **Pending**. To see whether a place still exists, SpaceClarity looks it up folder by folder, without opening it, following links or asking a network drive.

## What changed in 0.18.6

**Progress bars.** While a search doesn’t know yet how many files there are, a part of the bar moves along it, as before.

## What changed in 0.18.5

**Space Rewind.** The hint appears whenever the chosen range has fewer than two readings.

## What changed in 0.18.4

**Apps.** This applies to the folders `Comms`, `ConnectedDevicesPlatform`, `CrashDumps`, `D3DSCache`, `ElevatedDiagnostics`, `IsolatedStorage`, `Microsoft Help`, `Microsoft_Corporation`, `PlaceholderTileLogoFolder`, `Publishers` and `VirtualStore`. A scan never offers any of them as a leftover either.

## What changed in 0.18.3

**Reports.** The type of the document is checked before its contents. The settings, the drive history and the installation history are in the same folder as the reports, so they are easy to pick by mistake.

## What changed in 0.18.2

**Make Room.** A click on the box and a click on the rest of the row do the same thing, and the box follows the plan after either of them, also when you ask for another plan.

## What changed in 0.18.1

**Locations.** Windows accepts both kinds of slashes, so cleanup always worked on the right folders. Steam registers its own folder in small letters and with forward slashes. SpaceClarity asks the drive how its name is written, unless a link is in the way. The paths in reports and histories from earlier versions are converted when they are read. The files of the reports don’t change. The history is saved in the new form together with the next reading.

## What changed in 0.18.0

**Treemap.** The outline is white with a thin dark line around it, so it stands out from blocks of every colour and from the gaps between folders, in light and dark mode.

## What changed in 0.17.9

**Dialogs.** All six dialogs that cover the window use the same shade over the page behind them. While **Saved Reports** or **Location** is open, the buttons at the top can’t be used.

## What changed in 0.17.8

**Dark mode.** In dark mode, Slint draws the handle of a scroll bar in white with an opacity of 8 percent. SpaceClarity draws it again in the same place, in the colour of outlines. The folder symbol has a second drawing for dark mode. The Recycle Bin list, the installer in **Installs**, the search results in Disk Atlas and the treemap use it.

## What changed in 0.17.7

**Layout.** If one of the folders in **Installs** or **Live Activity** has an arrow, every row leaves room for one, and so does the heading of the column.

## What changed in 0.17.6

**Numbers.** One function writes every number that the app shows, in every language, in a text copy of a report and on the result card. Numbers that identify something, such as process IDs and Windows error codes, have no commas. Neither have the numbers in saved `.axn2` files.

## What changed in 0.17.5

**Scan.** The checklist has a row for each of the twelve categories, whether or not this PC has a location for it. Windows.old is counted in **Windows Leftovers**, and **Unverified App Folders** takes the place of **Leftover App Folders** if the list of installed apps was incomplete. If an administrator window can’t use your account’s own access, the categories in your own folders say **Partial**, and so does the heading.

## What changed in 0.17.4

**Languages.** The message at the top of the window stayed in the language in which it had come up. It now changes with the language, unless it has a path, a number or a text from Windows in it.

## What changed in 0.17.3

**Layout.** Every page was drawn in all six languages and in windows from 880 × 620 pixels, the smallest size, to 1900 × 1000, and every text that didn’t fit was listed. The hint in the search of Disk Atlas and the notes in **Installs** now get smaller letters if they are too long, as other labels do. In the smallest windows, the list of files in Disk Atlas is a little wider, so **Smallest Size** and **Largest Size** fit in every language.

## What changed in 0.17.2

**Compress.** A folder chosen with **Choose Folder…** takes the place of the folders inside it and around it, whether the search found them or you chose them earlier. No file is on the list twice, so **Estimated Savings** is right however many folders you select.

## What changed in 0.17.1

**Compress.** A search belongs to the drive it was started for. If the plan changes to another drive, the search stops at once and the list is empty. If you choose a folder on a drive that wasn’t connected when Make Room was opened, the list of drives is read again. Until now, nothing happened.

## What changed in 0.17.0

**Compress.** Every game that Steam has a manifest for is an entry of its own, and a folder with such games in it is never one. Folders with the names that launchers use (`Epic Games`, `GOG Games`, `XboxGames`, `Riot Games`, `EA Games`, `Ubisoft Games` and `Games`) can be inside each other.

## What changed in 0.16.9

**Drawings.** Slint’s software renderer takes single pixels from a picture that doesn’t have the size in which it is shown. The rings, the AXON Next logo and the preview of the result card are now calculated for the exact number of pixels on the screen. Check marks and symbols are drawn from their SVG shapes in the size needed, so the copies that were made of them at build time are gone.

## What changed in 0.16.8

**Tests.** Two tests of the duplicate search changed a file right after they had created it and expected a new modification time. Windows can give both writes the same one. The tests now set a later time themselves. SpaceClarity compares the contents of the files as well, so a copy that differs stays in either case.

## What changed in 0.16.7

**Outlines.** In dark mode, the outline of buttons, cards, drop-down lists and text fields has a contrast of about 3 to 1 with the card, up from 2.3 to 1. Light mode is the same as in 0.16.5.

## What changed in 0.16.6

**Reports.** [Saved Reports](docs/09c-saved-reports.png) has a **Select All** button below the check boxes. It marks every report that SpaceClarity can delete. **Delete Selected Reports** then lists them and asks before it deletes them permanently, as before.

**Languages.** Language files now have 1,145 entries. The new one is `reports.select_all`. No other key or English text has changed.

## What changed in 0.16.5

**Outlines.** The outline of a button or a card had a contrast of 1.3 to 1 with white, and drop-down lists and text fields had almost none. All of them now have about 1.8 to 1 in light mode. In dark mode they have about 2.3 to 1 instead of 1.6 to 1. The rules inside a card are as light as before.

## What changed in 0.16.4

**Settings.** [Settings](docs/10-settings.png) has the **Open Help** button now, to the left of **Automatic Reports**. It opens the guide in your default browser, like **SpaceClarity Help** in the Start menu.

**Languages.** Language files have 1,144 entries again. `navigation.open_help` is back with the button. No other key or English text has changed.

## What changed in 0.16.3

**About.** The [About page](docs/11-about.png) lost its **Open Help** button. Setup puts **SpaceClarity Help** in the SpaceClarity folder of the Start menu. The guide is the file `SpaceClarity-Help.html` in the installation folder, so you can also open it there.

**Languages.** Language files now have 1,143 entries. `navigation.open_help` was removed with the button. A language file that still has it works as before, and the translation details list it as an unknown key. No other key or English text has changed.

## What changed in 0.16.2

**About.** The page names the licence in a full sentence, and the button **Read GPLv3** replaces the small link beside the version. The logos of the GPLv3, Rust and AXON Next do nothing when you select them. The Slint logo opens Slint’s website.

**AXON Next logo.** The [new logo](assets/axon-next.png) has the same size as the one before, 3456 × 1152 pixels. SpaceClarity scales it once to the size it has on your screen, so its fine lines have smooth edges at every display scale.

**Languages.** Language files now have 1,144 entries. The six new ones are in the section `about`. No earlier key or English text has changed.

## What changed in 0.16.1

**Disk Atlas.** Folders and file types share some colours, so a colour in the list of files now always means the same as in the view beside it. In **Folders**, that is the entry of the open folder that contains the file. In **File Types**, it is the type, or the extension while a type is open. In **Treemap**, it is the type. The list changes its colours together with the view, also while it shows what a search found.

## What changed in 0.16.0

**Duplicates.** [Insights → Duplicates](INSIGHTS.md#2-duplicates) finds files with the same contents. It compares files of the same size, first by 32 KiB at their beginnings and ends and then by a 128-bit checksum of everything in them, or of four samples of 1 MiB if samples are enough for files over 64 MiB. That only decides what the list shows. Before a copy moves to the Recycle Bin or becomes a hard link, SpaceClarity opens it and the copy that stays, keeps other programs from changing either and compares every byte. A new hard link first gets a temporary name in the same folder and then takes the place of the copy in one step, so there is a complete file under that name at any time. The file that stays keeps its dates.

**Disk Atlas.** The map has three views, a search and colours that follow the file type. See [Disk Atlas and Reports](#disk-atlas-and-reports). When SpaceClarity runs as administrator, it reads the table of files (the MFT) of a local NTFS drive directly and compares a sample of folders with what Windows lists in them. If the two don’t match, or anything in the table is damaged or unknown, it opens the folders one by one as before. It never writes to the drive this way. The result is the same map: a hard-linked file counts once per name, links aren’t followed and online-only files count with their size. The progress bar follows the part of the table that has been read, or how much of the used space the files found so far take up.

**Compress.** [Insights → Make Room → Compress](INSIGHTS.md#compress-instead-of-deleting) has Windows store files in less space. LZNT1 is the compression that Explorer offers under **Advanced Attributes**. XPRESS and LZX are the methods of `compact /exe`. The estimates come from up to 96 samples of 64 KiB per folder, which SpaceClarity compresses in memory with every method, so another method shows its amounts without a new search.

**Costs.** [Insights → Simulator → Costs](INSIGHTS.md#compare-what-storage-costs) compares prices that you type in for files of the last scan that haven’t changed for a long time.

**Insights.** The tools are in alphabetical order in every language. Each language sorts them by its own rules.

**Languages.** Language files now have 1,138 entries. The new ones are in the sections `compress`, `costs`, `disk_atlas`, `duplicates`, `map` and `navigation`. No earlier key or English text has changed.

## What changed in 0.15.3

**Speed.** Scans, drive maps, app storage, the folder readings of Install Tracker and Live Activity, permanent deletion and large reports use several threads, and their number adapts while they work. [How many threads SpaceClarity uses](#how-many-threads-spaceclarity-uses) has the limits. The results, their order and the saved reports are the same with any number.

**Scanning.** Windows gives programs a shortened path for the temporary folder when the account’s folder name is longer than eight characters or has a space. SpaceClarity found the folder under its full name as well, could not match the two and reported every scan as incomplete, so the weekly check never finished and `--scan-report` failed. Shortened paths of the temporary folder, Steam and installed apps are now written out in full. An app registered with a shortened path is recognised again and its folder is no longer offered as a leftover.

**Home and Make Room.** Reading the free space of a drive that is asleep or failing no longer holds up the window. Home shows what it knows and adds the drive as soon as it answers.

**Setup.** Setup follows a junction or a mounted drive on the way to its temporary folder. An old file that is still in use no longer fails an update that has otherwise finished: the next Setup or the uninstaller deletes it. After an interrupted update, Setup puts the earlier files back before it continues, and **Check installed files** lists what is missing. Setup still stops, and changes nothing, if its `.SpaceClarity-transaction` folder holds anything it didn’t put there. An unattended repair goes by the registered version when Windows can’t read the version of a damaged program file.

**Small windows and translations.** Lists leave room for their scrollbar in Cleanup, its confirmation, Saved Reports, the Disk Atlas and Insights → Apps. At the smallest window size, the buttons, tabs, headings and hints that French, Portuguese and Russian needed more room for are complete. French and Portuguese use the singular for one added, edited or removed file in Live Activity’s folder changes.

**Languages.** In translation files, `labels.added`, `labels.edited` and `labels.removed` are replaced by `labels.count_added`, `labels.count_added_one`, `labels.count_edited`, `labels.count_edited_one`, `labels.count_removed` and `labels.count_removed_one`. Each is one phrase for a number and what it counts, like the `count_` entries added in 0.15.1. Language files now have 972 entries.

## What changed in 0.15.2

Space Rewind uses the last scan in each second for both the chart and the change in disk usage. It follows the original folder path when two names look identical on screen. Reports excludes the temporary settings recovery file, and the command line reserves that filename for settings. Comparisons display control characters in folder names as replacement characters.

The installer adds the maintenance options described above. The desktop shortcut is created automatically. Repair and updates restore missing shortcuts and keep existing account data.

## What changed in 0.15.1

**Counts.** A count of one now reads correctly wherever a number is followed by what it counts: **1 file** instead of **1 files** in the Disk Atlas, Insights → Apps, Reports and the cleanup results, **1 location** in Reports, **1 skipped** in the results and on the share card, and **≈ 1 day** in Forecast. Each language words a count as one phrase, so Russian no longer joins a number to the wrong form of its noun and shows **Файлов: 22** instead of **22 файлов**.

**Sizes.** A size just under the next unit is shown in that unit, for example **1.0 MiB** instead of **1024.0 KiB**.

**Longer translations.** Text that a longer translation used to cut off or cover now shows in full. The demo badge in the window header is hidden when it would run under the first button. In Cleanup, the **Your Call** badge fits its translation. In the Disk Atlas, **Scan Details** keeps the scanned drive visible beside **Drive Mapped**, **Biggest Files** moves below **Files in This Folder** or **Drive Usage** when both don’t fit on one line, and the note under **Biggest Files** continues on a second line. In Insights, the Simulator’s **Free Now** and **Projected** labels and the amounts in Regrowth and the other lists show in full. The Russian hint for an installation name and the Portuguese headline on Home’s Space Rewind button are shorter so they fit.

**Screenshots.** The `--shots` capture of Home with a short history names the system drive in the selected language.

**Languages.** In translation files, `labels.files`, `labels.locations`, `labels.location_selected`, `labels.locations_selected`, `labels.readings` and `labels.skipped` are replaced by `labels.count_file`, `labels.count_files`, `labels.count_location`, `labels.count_locations`, `labels.count_location_selected`, `labels.count_locations_selected`, `labels.count_readings`, `labels.count_skipped` and `labels.count_skipped_one`. Each is one phrase for a number and what it counts. The phrase for exactly one is written out with the number 1, and every other phrase keeps `{}` for the number. Language files now have 969 entries.

## What changed in 0.15.0

**Cleanup.** Stopping a cleanup now also stops a Recycle Bin removal that SpaceClarity is still preparing, and nothing is handed to Windows after you stop. If Windows has already started, SpaceClarity checks afterwards which items are really gone. A Recycle Bin item whose type Windows doesn’t report is marked **Unknown Type** and can be inspected but not selected. A Recycle Bin that can’t be read is listed as unavailable instead of disappearing from the results. Names found on disk, such as installers, downloads and app folders, appear exactly as written and are never translated, and a name with right-to-left or other control characters can’t rearrange the text around it. An installed app whose registered location uses a variable such as `%ProgramFiles%` is no longer offered as a leftover. Old installers show how long ago the file was added or changed on this PC instead of a download date.

**Background and command-line scans.** A weekly check or a `--scan-report` command that couldn’t find or check every location is reported as incomplete. It saves nothing and the weekly check tries again.

**Upgrading from earlier versions.** A file from 0.14.5 to 0.14.8 is deleted from its old folder only after SpaceClarity has verified its copy. An encrypted file and a file with alternate data streams stay where they are. Settings, history and installation comparisons move before the window opens. Reports, text copies and result cards follow one at a time while the notice bar shows progress, and other SpaceClarity windows can start meanwhile. A document in use is tried again twice in the same session, then at every later launch. Until your earlier settings can move, the preferences you change are kept separately and combined with them when they arrive. [Storage and privacy](#storage-and-privacy) has commands that list your old and new folders, each document left behind and why, and explains how to back up both.

**Settings and storage.** SpaceClarity never replaces a settings file it can’t read without asking first. Windows signed in to the same account in different sessions take turns saving, so a change in one never undoes a change in another. SpaceClarity uses the `AppData\Local\SpaceClarity` folder in your profile in every session, even if your Local AppData folder was moved, and any message about the folder names its full path.

**Disk Atlas and Space Rewind.** A folder that SpaceClarity could read in one map but not in the other no longer looks like a change in comparisons or in Space Rewind. A large saved map opens without freezing the window, and history changes are saved in the background.

**Install Tracker.** A history of 12 large sessions can be read back. If the saved history can’t be read, Install Tracker says so and reads it again later, instead of showing only the newest session.

**Insights → Apps.** An installed app whose registry entry Windows won’t open, or whose details can’t be read, is listed under **View Entries** instead of being skipped silently.

**Reports.** The document viewer stores each repeated name once and has a size limit. Text copies are written as they are produced, and one that would grow too large leaves no partial file behind.

**Languages.** A language file larger than 1 MiB is reported and skipped, and every other language still loads. In translation files, `ages.downloaded_day_ago` and `ages.downloaded_days_ago` become `ages.added_day_ago` and `ages.added_days_ago`, and `demo.example_game` is removed, because the demo’s Steam game now keeps its name like any other game.

**Setup.** Setup gives each installed file its own protected permissions, and checks that a reused folder protects what it passes on and lets standard users run the app. Only one Setup or uninstaller runs at a time, and each checks the registered installation again before changing anything. Setup replaces or removes only shortcuts it made that still open SpaceClarity. An update that is refused or fails leaves the earlier version’s `Data` folder as it was. If Windows no longer lists SpaceClarity but its program files are still in its folder, Setup replaces them as an update would and lists SpaceClarity again. If the uninstaller can’t remove a file, a shortcut, itself or its entry in **Settings → Apps**, it stops and says how to finish.

**Building and verification.** Packaging accepts only an application and setup helper from the same build, and checks both import tables of each for a Visual C++ runtime dependency. The release workflows compare their file lists in order and require the static runtime setting. The Windows verification guide runs from a fresh checkout and covers every change above.

**Dependencies.** serde_json, which only Slint’s build tools use, is updated to 1.0.157.

## What changed in 0.14.9

SpaceClarity and its setup helper no longer need the Visual C++ Redistributable, so installation, updates and removal work on a clean copy of Windows. If the helper cannot start, Setup says so and shows the Windows error code.

When an update or removal stops because the installation folder’s owner or permissions have changed, Setup explains what changed and that an administrator must undo it. The uninstaller says that SpaceClarity was not removed. [Storage and privacy](#storage-and-privacy) lists the commands that restore the folder.

Each Windows account now keeps its settings, history, reports, text copies and result cards in its own `%LOCALAPPDATA%\SpaceClarity` folder, which other accounts can’t open or claim. The first launch moves the account’s files from its folder in the installation’s `Data` folder. Setup no longer creates `Data`. If an earlier version created it, Setup stops accounts from adding folders there. Automatic reports keep saving when the settings file cannot be read, with the default limit of 50.

The Canadian French translation keeps colons, question marks and quotation marks on the same line as the preceding word.

## What changed in 0.14.8

Recycle Bin items start unchecked. Open the list to choose what to remove. Anything added after the scan stays unchecked and is marked **Added since the scan**.

Disk Atlas keeps folder totals and up to 1,000 of the largest files in an automatic report. Choose **Save Report** on the live map to keep the full list when it fits. **Settings → Automatic Reports** lets you limit the number of automatic saves. When the limit is reached, existing reports stay on disk. You can remove several reports together, including damaged reports that can no longer be opened.

Setup uses a native 64-bit helper to check the installation folder. Installation, repair and removal work without Windows PowerShell. Setup explains folder problems in the selected language. The application keeps using its own private account folder if another Windows account has already claimed the usual name.

## What changed in 0.14.7

SpaceClarity checks both the creation and modification dates before removing temporary files. Steam and Epic browser sessions stay unselected until you choose them. Scans allow other programs to save files in the folders being checked.

Saved Reports shows how much space your reports occupy. You can delete a saved report after confirming your choice. Space Rewind retains history changes made by overlapping standard and administrator windows.

Setup preserves additional translation files during reinstallation. You can choose whether to create a shared desktop shortcut.

## What changed in 0.14.6

The installed app stores each account’s documents under `Data\<SID>`. Use `whoami /user` to find the current account’s Windows security identifier. See [Storage and privacy](#storage-and-privacy) for upgrade and backup instructions.

## What changed in 0.14.5

The [entry point](src/SpaceClarity/main.rs) now loads the four modules directly from their own folders. The [core](src/SpaceClarity/Core/mod.rs) can run independently of Slint. The [view models](src/SpaceClarity/ViewModels/mod.rs) pass decisions from the [desktop window](src/SpaceClarity/MainWindow/mod.rs) to the engine. The [controls](src/SpaceClarity/Controls/mod.rs) render the spinner and result card. The 21 named Windows checks use the new module paths.

Use a disposable Windows account to test separately from your own settings and reports. Open **About** to check the installed version. Use `spaceclarity.exe --demo` to explore a simulated session.

## What changed in 0.14.4

The About card started with the version and **GPL-3.0-only** link. The SpaceClarity name and icon appeared once, in the window header. The shorter card kept the GPLv3 logo, **Open Help** button and credits together in both themes.

## What changed in 0.14.3

The About screen gained GNU’s official red GPLv3 logo below the version and licence. The logo is decorative. **GPL-3.0-only** opened the licence and **Open Help** the illustrated guide. Both documents work offline. See the [artwork notice](notices/GPLv3-logo.txt).

## What changed in 0.14.2

**About** showed a new transparent AXON Next logo between Rust and the Slint credit. SpaceClarity embedded the original 3456 × 1152 PNG and scaled it to fit the existing 288 × 96 area.

## What changed in 0.14.1

The [translation tutorial](Languages/SpaceClarity-Translation-Guide.html) now ships in the `Languages` folder beside the six editable translations. You can also open it from **Edit or add a translation** in the offline Help guide.

## What changed in 0.14.0

The app and standalone report viewer read editable AXON Next [language files](#edit-or-add-a-language) when they start. You can change the wording or add a language without rebuilding SpaceClarity. Select the progress line beneath the language menu to see which entries still need work.

## What changed in 0.13.4

The licence label beside the version in **About** and the licence link in the offline guide both opened `GPLv3.html`.

## What changed in 0.13.3

The licence appeared beside the version in **About**.

## What changed in 0.13.2

The earlier About screen introduced the original AXON Next banner beside the Rust logo. Both graphics were embedded in the executable. **Open Help** linked directly to the HTML guide beside SpaceClarity.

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

The first normal launch creates `settings.axn2` if the file is missing and the folder is writable. You don’t have to change a switch first. Recycling starts on for selected downloads and eligible AppData leftovers. [Settings and background checks](#settings-and-background-checks) explains which controls depend on other choices.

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

* **Settings.** The storage location notice has moved to the [offline help](SpaceClarity-Help.html#files). Settings still warns when changes can last only for this session or when other accounts might have access. [Protect Existing Files](docs/10a-settings-data.png) remains available where Windows supports file permissions.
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

* **Settings and Reports.** You can edit preferences and save scan reports automatically in standard and administrator sessions.
* **Install Tracker and Live Activity.** Both work in administrator sessions. After recording the baseline, Install Tracker asks before launching the selected installer with administrator rights. Choose **No** to leave the installer closed.
* **Cleanup.** Old Installers included subfolders of Downloads from 0.9.0 through 0.10.0. Unverified App Folders are available for manual selection with a warning. A standard scan shows readable Windows leftovers with their checkboxes clear.
* **Disk Atlas and Document Viewer.** Biggest Files lists the measured files in size order, including those below the previous top 40. The map can retain more than 400,000 folder rows. This release added support for opening and saving AXON Next reports larger than 64 MiB. Larger reports take more memory, disk space and time to process.

## Features added in 0.8.0

* **Lifetime Bytes Removed** appears on [Home](docs/01-home.png) and in Settings. Each confirmed permanent removal contributes once. Items sent to the Recycle Bin, skipped files and requests handed to other apps do not count. The change in free space can differ from this total. Demo sessions use a separate total in memory.
* **Whole AppData folders** go to the Recycle Bin as one item when recycling is enabled. Check the entire folder before selecting it. To recover a recycled folder, select it in the Windows Recycle Bin and choose **Restore**.
* **Oversized items** have a separate Windows confirmation. Check the path and size. Choose **No** to keep the item. **Yes** authorises permanent removal of that item after another check. This cannot be undone.
* **Restart as Administrator** lets Windows grant access to additional locations. Where SpaceClarity can verify the same signed-in desktop account, its personal files are scanned with ordinary permissions. See [Review Windows Leftovers](#review-windows-leftovers).

## Features added in 0.7.0

* **Read an AXON Next document.** Version 0.7.0 introduced the formatted Document view for reports, settings and history alongside searchable tables and comparisons. Version 0.10.0 opens [Plain Text](#read-and-compare-reports) first.
* **Save a text copy.** Version 0.7.0 added dated `.txt` copies of reports and maps. In 0.10.0, use **Save Text Copy** in **Reports**. The [command line](#command-line) also accepts a new text filename of your choice.
* **Start at sign-in.** In **Settings**, enable **Start with Windows** to open SpaceClarity in the tray when you sign in. This is optional and starts off.
* **Review older AppData folders.** Expand [Leftover App Folders](docs/04d-appdata.png) and check the last change date, location and contents. The scanner also shows file ages for downloads. In 0.9.0 the **Unverified App Folders** category also supports manual selection.
* **Check game launcher caches.** Version 0.7.0 added launcher cache layouts that excluded account data, saved games and credentials. [Version 0.10.1](#what-changed-in-0101) expanded Steam and Epic web cache cleanup to include cookies and saved sessions.

## Review Windows Leftovers

[Windows Leftovers](docs/03c-windows-leftovers.png) covers seven locations. Standard scans list the locations you can read and leave them unchecked. Administrator scans start with eligible locations checked. Clear anything you need to keep, especially diagnostics. **Deletion of Windows leftovers is permanent.**

1. From **Home**, choose **Scan My PC**, then **View Results**. Expand **Windows Leftovers**. If Windows denies access, choose **Restart as Administrator** on Home, approve the Windows prompt and scan again.
2. Check only the locations you want to clean. Look for downloaded Windows updates, the Delivery Optimization cache, Windows temporary files, system minidumps, the system crash dump, archived error reports and queued error reports. Keep dumps and reports you still need for troubleshooting.
3. Choose **Review Cleanup**. Read the permanent deletion warning and check the other selected categories too. Choose **Clean Selected Items** to permanently remove the reviewed Windows files. SpaceClarity keeps the folders, skips read-only files even when the cache override is on, and leaves new or changed files alone. Open **View Skipped Items** on the results screen to investigate any skips.

| Location | Which files qualify |
| --- | --- |
| Downloaded Windows Updates and Delivery Optimization Cache | Both creation and modification must be at least a day ago. Let active downloads finish before cleanup. Windows may download the files again. SpaceClarity skips both caches if the update installer is busy, Windows Update requires a restart or its status cannot be checked. Finish the update, restart if required and scan again. |
| Windows Temporary Files | Only files created and last modified at least a day ago. |
| System Minidumps and System Crash Dump | All eligible files in the Minidump directory, regardless of extension, and the separate `MEMORY.DMP` file. No minimum age. |
| Archived Error Reports and Queued Error Reports | No minimum age. Removing queued reports can discard reports that Windows has yet to send. |

If Windows asks for a different account or SpaceClarity cannot verify the signed-in desktop user, the administrator scan covers only Windows locations. Reopen normally to scan your personal files. **Previous Windows Installation** and **Hibernation** remain separate options in ordinary scans. Windows handles removal of the previous installation through Storage settings.

When the signed-in desktop account matches the verified administrator session, SpaceClarity uses ordinary user permissions for personal files, settings and reports. Otherwise the account running SpaceClarity handles settings, history and reports. Personal cleanup and weekly personal cache checks require a verified desktop account. Windows checks each proposed removal against the permissions on that file.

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

Search by app name, path or reason. Select a row to read a long path and use **Copy Path** to copy it. When Windows supplies an error code, the details include it. A link can appear here because following it could count the same files twice. If Windows denied access to a folder, the app’s measured size may be low. An installed app whose registry entry Windows wouldn’t open, or whose name or location couldn’t be read, is listed with its registry path. SpaceClarity still finds its folder by name in the usual program folders, and counts each file only once even when two sources name the same folder.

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

A fresh scan leaves **Recycle Bin** unchecked. Select only items you want to remove permanently. Starting another scan resets the selection.

Click the [Recycle Bin row or its arrow](docs/03b-recycle-bin.png) to expand it. Compare the original folders if two entries have the same name. Windows may omit a location or size. If it doesn’t say whether an entry is a file or a folder, the entry is marked **Unknown Type** and can’t be selected, even with the whole category, so a folder is never deleted as if it were a file. If Windows could not list the bin during the scan, the row says so instead of looking empty. Expand it to list the bin again. Click the row again to collapse it. Reopening the row refreshes the Windows Shell listing and preserves your choices for matching items. Items added since the scan appear unchecked with an **Added since the scan** label. Selecting the whole category covers only the items already listed. Changed entries and possible replacements stay unchecked. Recheck the list before confirming. The main checkbox shows a partial selection if you have cleared some entries. Clear the whole category to keep everything.

Choose [Review Cleanup](docs/04c-empty-bin.png) to check the selected bin items alongside the other actions. Choose **Cancel** to make changes. **Clean Selected Items** permanently removes the checked bin entries. This cannot be undone. Items that arrive after review stay in the bin. SpaceClarity processes the bin first. Downloads and AppData folders recycled during the same cleanup stay in the bin.

Saved reports omit individual bin entries. Saved reports and demo sessions cannot delete anything from your real Recycle Bin. An administrator session can work with the signed-in user’s bin only after the desktop account is verified.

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

**Settings → Protect Existing Files** can restrict access to recognised documents after confirmation. Live Activity continues from the first deferred process when a reading runs over budget. The application update client has been removed.

## Earlier changes in 0.3.11

Version 0.3.11 removed the Recycle Bin from cleanup selections. Version 0.3.16 gave it a separate button. Version 0.3.17 restored the checkbox and combined review. Version 0.3.18 added individual checkboxes. Version 0.14.8 leaves all entries unchecked until you select them.

In 0.3.11, suspected leftover app folders were restricted to inspection and all administrator cleanup actions started unchecked. See [the changes in 0.9.0](#what-changed-in-090) and [Windows Leftovers](#review-windows-leftovers) for the current rules.

See [Windows verification](docs/WINDOWS-VERIFICATION.md) for the checks that require a Windows test environment.

## Space Rewind

[Space Rewind](docs/12-space-rewind.png) compares every reading with the first one in the selected range. All bars rise from the same bottom edge, with zero at the lower left. The graph-paper grid makes it easier to compare heights. The colour legend identifies mint as free space gained and amber as free space lost.

Select a bar to see the free space at that moment and the signed change. A white outline marks the selected bar. A short horizontal line on the baseline means the free space matches the first reading. For example, a drop from 350.9 GiB to 349.2 GiB gives an amber bar and a readout of −1.7 GiB. An equal gain produces a mint bar of the same height and a readout of +1.7 GiB.

## Disk Atlas and Reports

* [Disk Atlas](docs/05-space-map.png) shows how folders share the space in a drive or directory. Hover over a coloured segment to read its name and size. Select a folder segment or row to explore it. The eight largest entries get individual colours. **Other Entries** groups the remainder, with each folder still available in the list. **Biggest Files** compares each file to the largest file in the scan and gives it the colour of the folder on the left that it is in. A grey file is in another folder, or in one without a colour of its own.
* [File Types](docs/05h-file-types.png) shows what the current folder and everything inside it consists of. Select a type to see its extensions and files, and an extension to see only its files. Each file has the colour of its type, or of its extension once a type is open. SpaceClarity goes by the extension and never opens a file for this. A saved report without its full file list counts the rest under **Files Without Recorded Names**.
* [Treemap](docs/05j-treemap.png) draws every file of the drive or folder as a block that is as large as its share of the space. Point to a block to read its path and size. Select it to see its folder’s files in the right panel. Under **View**, choose a [layout and labels](docs/05k-treemap-labels.png). Every folder is a rectangle, and the layout decides how its files and folders fill it. **Rows** puts them in rows along the longer side. **Squarified** makes blocks as square as possible, which are easier to compare. **Hilbert** and **Moore** follow a curve that keeps neighbours in the order of size together. **Zoom In** goes one folder closer to the selected block, **Zoom Out** goes back a folder and **Reset Zoom** shows everything. SpaceClarity saves the layout and the labels in `settings.axn2`.
* [Search](docs/05i-search.png) opens with the magnifier beside **Biggest Files** and looks through the whole map. A name finds everything that contains it. With `*` or `?`, the whole name has to match, and with a `\` or `/`, the whole path is searched. The `.*` button turns on [regular expressions](https://docs.rs/regex/1.13.2/regex/#syntax). Capital letters make no difference. Narrow the results by type, by smallest and largest size, and by **Owner**, which takes an account’s name or part of it. The first search by owner asks Windows about every file that fits otherwise, so it takes longer than the next ones. A saved map can come from another computer, so it can’t be searched by owner.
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

Choose **Reports → Open Report** and select `demo-sample_report.axn2` in the installation folder to explore a fictional scan.

## English interface in 0.3.2

English headings, navigation, controls and report labels now use title case. For example, select **Insights → Make Room** to plan a cleanup or **Reports → Open Report** to explore a saved scan. Descriptions and warnings keep their usual sentence capitalisation. Existing settings and reports need no conversion.

## Windows settings save fix in 0.3.1

Version 0.3.0 could report Windows error 32 if another program held a compatible write handle to a parent folder. The same routine saves settings after cleanup, when you change preferences and when SpaceClarity records a reminder. The warning can therefore appear on different screens.

SpaceClarity now allows compatible directory writers while checking the directory’s identity and path before saving. If the file itself is temporarily locked, settings get three more attempts while the app is running. Each attempt uses the most recent preferences. A successful save clears its own warning. A persistent lock still results in a warning and the previous file stays intact.

To check the fix, start this build normally. Change a preference, wait a few seconds and restart the app to check that the change was saved. You can switch the preference back afterwards. There is no need to run cleanup again. A missed lifetime total from an earlier session cannot be reconstructed reliably from a scan report.

## Explore the Insights tools

Select **Insights** to switch between the nine tools. To see them with fictional history, start `spaceclarity.exe --demo` and run a scan. For a complete walkthrough, see [Using Insights](INSIGHTS.md).

| Tab | What it does |
|---|---|
| [Apps](docs/17-app-footprint.png) | Explore application and Steam game folders and [inspect skipped entries](docs/17b-skipped-entries.png). |
| [Duplicates](docs/20-duplicate-files.png) | Find files with the same contents. Move copies to the Recycle Bin or [replace them with hard links](docs/20c-hard-links.png). |
| [Forecast](docs/16-forecast.png) | Compare 7, 30 and 90-day growth rates, uncertainty and estimated time to capacity. |
| [Installs](docs/18-installation-tracker.png) | Choose a local installer and click Start Tracking. The comparison appears automatically after setup. [Review a partial comparison](docs/18d-tracker-details.png). |
| [Live Activity](docs/19-live-monitor.png) | Compare process I/O with independent directory and drive measurements. [Inspect missing readings](docs/19b-monitor-details.png). |
| [Make Room](docs/13-make-room.png) | Set a storage goal and reserve, protect categories and prepare a selection for review, or [compress games and programs](docs/13b-compress.png). |
| [Regrowth](docs/15-regrowth.png) | Check how much data reappeared in each location after cleanup. |
| [Rewind](docs/12-space-rewind.png) | Play back measured drive readings and inspect changes by location. |
| [Simulator](docs/14-simulator.png) | Preview changes across local drives, including transfers and installation space, or [compare what storage costs](docs/14b-storage-costs.png). |

![Space Rewind with demonstration readings](docs/12-space-rewind.png)

## Review a cleanup

1. On [Home](docs/01-home.png), choose **Scan My PC**. [Looking Around Your PC…](docs/02-scanning.png) shows the current location and a running total. The checklist has the same twelve categories on every PC and stays visible for at least five seconds. The saved report covers cleanup locations only. Choose **Cancel Scan** to stop early.
2. When the heading changes to [Scan Complete](docs/02b-scan-complete.png), the checklist stays in place and the button changes to **View Results**. If **Report Saved** appears, choose **Close** or press **Escape**. Read the category sizes, total found, locations checked and entries examined at your own pace. The message “No files were removed.” confirms that the scan left your files alone. Choose **View Results** to open **Safe to Clean**.
3. Review [categories and sizes](docs/03-results.png). Under **App Caches**, leave Steam and Epic web caches unchecked to keep their cookies and saved sessions. [Expand a downloads category](docs/04-review.png) to select individual files. Expand the [Recycle Bin](docs/03b-recycle-bin.png) and check only the items you want to remove. Expand [Windows Leftovers](docs/03c-windows-leftovers.png) to review locations selected for permanent deletion. Inspect [Leftover App Folders](docs/04d-appdata.png) before manually selecting any you no longer need. Check **Unverified App Folders** carefully. The installed application list was incomplete, so an application may still need them.
4. Choose **Review Cleanup**. Read the [confirmation list](docs/04b-confirm.png), including the actions for permanent deletion, recycling and opening another application. Choose **Cancel** to revise the selection or **Clean Selected Items** to proceed.
5. Follow the [cleanup progress](docs/06-cleaning.png). Quick cleanups take about five seconds. **Stop Cleanup** stops further work where possible. Changes already made stay in effect. The [finished screen](docs/06b-cleanup-complete.png) stays open until you choose **View Cleanup Results**.
6. Check [Cleanup Results](docs/07-done.png). If anything was skipped, choose [View Skipped Items](docs/07b-skipped-items.png) to see what happened and whether another attempt makes sense. A file in use may be removable after you close its app. Leave protected items alone. Choose **Scan Again** to check what is still eligible and review the new selection before confirming. The list does not delete or retry anything.
7. Choose **Preview Result Card** to copy the [PNG receipt](docs/08-share-card.png) or save a dated copy in the account data folder. The card contains totals and drive capacity readings. It omits usernames, paths and the private list of skipped items.

If SpaceClarity cannot identify the Windows scan locations or verify the application folder, the scan stops and shows an error. Failed or cancelled scans skip the summary.

For a broader view, open [Disk Atlas](docs/05-space-map.png). Choosing a different drive starts a map. For the current drive, select **Map Drive** or **Rescan**. Browse folder totals and inspect all measured files across the drive, largest first. For an individual folder, select **Files in This Folder** to see its own files. You can copy paths and open live local folders in Explorer. Logical totals count a hard-linked file once per path. [Scan Details](docs/05c-scan-details.png) explains any gaps.

### What the scanner checks

| Area | What to review |
| --- | --- |
| Temporary files and diagnostics | Temporary files created and last modified at least a day ago, crash dumps and Windows Error Reporting data. |
| Recycle Bin | All entries start unchecked. Items added while reviewing remain unchecked. Check your selection in [Review Cleanup](docs/04c-empty-bin.png) before confirming permanent removal. Unchecked items stay in the bin. |
| Browsers | Specific cache directories for Chrome, Chromium, Edge, Brave, Vivaldi, Firefox and Opera. The browser’s password and bookmark stores are outside these rules. |
| Applications | Caches for apps such as Discord, Spotify, Slack, Teams and VS Code, package managers including npm, pip, Yarn and NuGet, and game launchers including Steam, Epic, Battle.net, EA, Ubisoft Connect, Riot and GOG. Steam and Epic web caches start unchecked. Selecting them can sign you out. |
| Graphics Shader Caches | NVIDIA, AMD, Intel, DirectX and Steam caches. AMD checks include DirectX, OpenGL and Vulkan cache folders. Eligible caches start checked, like Browser Caches and Temporary Files. Clear the checkbox before **Review Cleanup** to keep them. Games may stutter briefly while they rebuild deleted shaders. |
| Downloads | Old Installers checks for setup files directly in Downloads that were added or changed at least seven days ago. SpaceClarity takes the later of each file’s creation and last change on this PC, so copying a file or editing it restarts its age, and it shows that age rather than a download date. Large Downloads checks Downloads and its subfolders for other files of at least 250 MiB untouched for 30 days. It excludes recognised installer extensions. Both groups start unchecked. In Settings, choose whether selected downloads go to the Recycle Bin or are permanently deleted. |
| Steam Games | Steam must report at least 1 GiB installed. The list includes games last played at least 60 days ago and games with an unknown play date. They start unchecked. Steam handles uninstall requests. |
| Leftover App Folders | Check the folder in Explorer before selecting it. The age and lack of an installed app match cannot tell you whether a folder contains valuable files. |
| Windows-managed items | Expand **Windows Leftovers** to select individual locations for permanent cleanup. Standard scans show readable locations unchecked. Administrator scans preselect eligible locations. Windows Storage is also available. Previous Windows installations open in Windows Storage for review. Disabling hibernation requires elevation and also disables Fast Startup. Settings offers a way to restore hibernation. |

For ordinary file cleanup, SpaceClarity rechecks the identity, location, length and modification time of reviewed files before removal. Replaced files, links, multiply linked files and files Windows refuses to open for cleanup are skipped. A recycling failure never authorises automatic permanent deletion.

**Names appear exactly as found.** Downloads, AppData folders and Steam games are listed under their own names, even when a name matches text from the interface, in every language. The review, confirmation, cleanup log, reports and Space Rewind never translate them. A character that could hide or reverse part of a name or path, such as a right-to-left override, appears as `�`. Two names that differ only in such a character look the same but stay separate, and cleanup always uses each item’s real path.

**Read-only cache files.** By default, read-only files are excluded. In Settings, turn on **Include Read-Only Files in Rebuildable Caches** and scan again from Home. This only applies to designated browser, webview and graphics caches. Locations with read-only files start unchecked. The confirmation shows how many read-only files you selected. Deletion is permanent. If Windows does not support the operation, or the file has changed, SpaceClarity skips it. It never clears the read-only attribute as a fallback. Downloads, saved app data, temporary files and all seven Windows locations keep their read-only protection.

**Leftover App Folders.** SpaceClarity compares installed app names and locations with folders on disk. It can offer unmatched folders under Local, LocalLow and Roaming AppData that contain at least 50 MiB and have been untouched for at least 90 days. An unregistered application may still use one. Check the displayed age, open the folder in Explorer and back up any settings, saved games or other personal data you need. These folders start unchecked and require manual selection.

**Choose a destination before cleanup.** In Settings, **Send Downloads and Eligible AppData Leftovers to the Recycle Bin** starts on. SpaceClarity sends selected downloads and whole eligible AppData folders to the bin. If you switch it off, cleanup permanently deletes the reviewed files in those categories. If the reviewed folder contents change before handoff, the folder is skipped. Windows Leftovers and other cleanup actions keep their own rules.

**If an item is too large for the bin**, Windows asks whether to permanently delete that specific file or folder. **No** is the default. Decline or close the prompt to keep the item. **Yes** allows permanent deletion only after SpaceClarity checks the item again. Other recycling errors cause a skip. See **View Skipped Items** on the results screen.

**Unverified App Folders.** If the installed app list is incomplete or empty, SpaceClarity still excludes known matches and puts eligible unmatched folders in a separate group. An installation location that starts with a variable such as `%LOCALAPPDATA%` is placed using the folders Windows reports for your account, so the folder that contains it never appears as a leftover. A location SpaceClarity can’t place, such as an unknown variable or a relative path, also makes the list incomplete. Check the path and contents in Explorer. Select only folders you recognise and no longer need. The warning also appears at confirmation. The app checks the folder again before cleanup and skips it if it no longer qualifies. Suggested plans cannot select these folders.

### How many threads SpaceClarity uses

Reading folders is mostly waiting for the drive, so SpaceClarity reads several at once. While it works, it compares speeds about four times a second, tries a higher or lower number of threads and keeps the faster one.

| Work | Threads |
| --- | --- |
| Solid-state drive | Starts with half of the processors that are free and can use them all. |
| Hard disk | Starts with one and tries up to four. Many hard disks are fastest with one. |
| Network or removable drive, or one Windows can’t describe | Starts with two and tries up to eight. |
| Large reports, sorting, the treemap and searches by name, type or size | Uses every processor that is free. |

Scans, the search for duplicates, hard links, compression, permanent deletion and the search by owner all follow the drive they work on in this way.

SpaceClarity never uses more than 16 threads for one task. With more than two processors, one stays free for the window. What other programs are using is left to them, but at least a quarter of the processors keep working. On battery power SpaceClarity uses up to half of the processors, and in battery saver a quarter. The weekly check uses a quarter and runs at Windows’ background priority, so it gives way to anything else that needs the drive. Tasks that run at the same time share the processors, and each drive has a number of its own. There is nothing to set.

Files go to the Recycle Bin one at a time, because Windows may ask about each one. The results are the same with any number of threads.

The receipt separates permanently removed bytes, files moved to the Recycle Bin, requests sent to other apps, completed system actions and skipped items. File and map totals use logical sizes. Compression, sparse allocation, recycled files and other disk activity can make the change in available space differ from the removal total. Opening Steam or Windows Storage records a handoff without assuming that another app removed anything.

## Read and compare reports

**Manage reports.** Open [Reports → Saved Reports](docs/09c-saved-reports.png) to see the total and each file’s size. Choose **Delete Report** for one file, or mark several and choose **Delete Selected Reports**. **Select All** marks every report that has a check box. Check the names, count and size before confirming. Deletion is permanent. SpaceClarity rechecks the file’s identity, permissions and location. A changed file is left in place. You can remove a damaged or oversized generated report without opening it. Custom documents, preferences and history are excluded.

**Automatic reports.** The app saves complete cleanup scans and a summary of each live drive map. Disk Atlas includes folder totals and up to 1,000 of the largest files. A saved summary only shows recorded paths. To keep the entire file index, choose **Save Report** while the live map is open. A manual save or command-line AXON export falls back to a summary if the full report would exceed 512 MiB. If the folder totals alone exceed the limit, the save fails. Existing files larger than 512 MiB cannot be opened here.

**Limit automatic saves.** In **Settings → Automatic Reports**, choose a maximum of 1 to 500 reports. The default is 50. Automatic saving pauses when the next report would exceed this count or 1 GiB in total. Only the new automatic reports with the `Auto-` prefix count towards these limits. Existing reports are never deleted to make space. Remove old automatic reports to resume or use **Save Report** to keep a manual copy. At 1 GiB of total report storage, the Reports page also prompts you to review your files.

1. In [Reports](docs/09-scan-reports.png), select **Open Report** and choose a file. To try the bundled report, select [demo-sample_report.axn2](demo-sample_report.axn2) in the installation folder. Use **Saved Reports** for your own saved scans and maps.
2. **View Reports** opens with **Plain Text** selected. SpaceClarity displays the contents without markup. Scroll through it, select a passage, or use **Copy Text** to copy the text. For long documents, use the page controls to move between pages and **Copy Page** to copy only the current page.
3. Choose **Document** for a formatted view. Search **Cleanup Candidates** for cleanup findings. For a drive map, use **Folders** or **Largest Files**. The viewer shows tabs and totals only for the data in the report. The bundled example includes both kinds of data. Select a row to see and copy its full path.
4. Choose **Close Report** when you’re finished. For [settings, history and other documents](docs/09b-document.png), choose **Close**. Reading settings does not apply them. The original file stays intact.

![View Reports showing the bundled scan in Plain Text](docs/sample-report.png)

### Read the drive measurements

Open a **Disk Atlas** report under **Reports → Saved Reports**. A **Scan My PC** report contains cleanup findings only.

* **Folders** shows the size and file count of each mapped folder, including its subfolders. Look at the top-level folder for the total. Adding the rows together would count some files more than once.
* **Largest Files** lists measured files by size, largest first. Use **Search Report** to find a filename or part of its path. Large files can be essential to Windows or your apps. Their presence here does not make them cleanup candidates.
* In a report table, **Drive Mapped** shows the combined logical size of the measured files. Select the card or focus it and press **Enter** or **Space** to open the saved map. In **Plain Text** or **Document**, choose **Browse Saved Disk Atlas**. This works in the main window and in a separate **View Reports** window. The map uses the readings in the report, even if the original files have changed. A large saved map takes a moment to prepare. **Loading…** appears while it does, and **Cancel** keeps the current view. Once it opens, moving between folders doesn’t search the whole file list again.

**Drive Mapped** can differ from the used space Windows shows. Compression, hard links and files the scanner could not read can affect the figures. Use **View Entries** on a partial map to inspect recorded access errors.

**Compare two scans.** Run two scans with this build. Open the second report, select **Choose Baseline** and open the first. **Changes** shows signed differences. Compare maps of the same root or compare two cleanup scans. Each folder total already includes its descendants, so adding parent and child changes would count some files twice. Cleanup comparisons measure changes in eligible candidates. Select **Clear Baseline** to leave the second report open.

**Compare partial maps.** A folder that SpaceClarity could not read in one map would otherwise look deleted, and then look like new growth once access returns. When either map is partial, **Changes** leaves out every folder that contains an unreadable entry in either map, along with each folder above it up to the root, and any folder found in only one map. Other folders keep their changes. Maps saved by earlier versions count their unreadable entries without recording where they were. When such a map is compared, only its root is left out and the comparison says that some changes may come from folders that could not be read. Space Rewind and growth readings also leave out any folder that contained an unreadable entry when it was mapped.

**Open a report in a separate window.** Drop a document onto `spaceclarity.exe` to open **View Reports** alongside the main window. Opening a saved document cannot authorise cleanup or start a scan. SpaceClarity can open AXON Next documents larger than 64 MiB. Available memory can limit very large documents.

### Save an optional copy

You can read the entire document in SpaceClarity without saving a copy. Once a report opens, **View Reports** offers two ways to save a copy.

* **Save Report** creates another `.axn2` copy of the open scan report. The original stays intact. The `created` field records the instant of the scan. Saving a copy changes the time in the filename only.
* **Save Text Copy** writes a readable `.txt` copy of the open document for use outside SpaceClarity. Check for private paths and account details before sharing either format.

SpaceClarity saves copies in the [account data folder](#storage-and-privacy). The original scan time stays in the report.

### Report filenames

Automatic saves use `Auto-Cleanup-Scan-` for **Scan My PC** and `Auto-Disk-Atlas-` for **Disk Atlas**. Saving a copy of a report containing both kinds of data, such as the bundled example, uses `Combined-Scan-`. These examples show a scan taken on 7 December 2026 at 2:30 p.m. local time, with a UTC offset of −07:00.

| Report | Example filename |
| --- | --- |
| Cleanup scan | `Auto-Cleanup-Scan-12-Findings-2026-12-07_14-30-00-0700.axn2` |
| Disk Atlas | `Auto-Disk-Atlas-C-82543-Files-2026-12-07_14-30-00-0700.axn2` |
| Combined report copy | `Combined-Scan-C-12-Findings-82543-Files-2026-12-07_14-30-00-0700.axn2` |

**Findings** counts the entries saved in the report. A single finding can cover many files. The live list of Recycle Bin items stays out of the report. **Files** counts mapped files. Map names use a drive letter or the word `Folder`. The generated name omits personal folder and account names.

Automatic saves use the scan time. **Save Report** and **Save Text Copy** use the local time you save the copy, including milliseconds. For example, `Cleanup-Scan-12-Findings-2026-12-07_14-35-04.123-0700.axn2` is a later copy of a scan with 12 findings. If a name is already taken, SpaceClarity adds a number. The [command line](#command-line) still accepts a filename you supply.

Text copies of reports use the same pattern with `.txt`. Text copies of other AXON Next documents show the number of rows displayed in the viewer. For example, `AXON-Document-12-Rows-2026-12-07_14-35-04.123-0700.txt` contains 12 displayed rows. A count of one uses `1-Finding`, `1-File` or `1-Row`.

**Saved Reports** orders reports by time, taking the recorded UTC offset into account. You can open a custom filename with **Open Report**.

### Storage and privacy

A normal launch creates a missing `settings.axn2` with the initial preferences before you change anything. Opening a report in a standalone window or starting a demo session does not create a settings file. If you see a session-only warning, changes last until you exit. SpaceClarity asks for confirmation before replacing a settings file it couldn’t read.

SpaceClarity uses [serde_axon 1.2.0](https://crates.io/crates/serde_axon/1.2.0) from crates.io for settings and scan reports. `Cargo.lock` pins the package and registry checksum.

Each Windows account keeps its documents in the `AppData\Local\SpaceClarity` folder inside its profile folder, `%USERPROFILE%\AppData\Local\SpaceClarity`, normally `C:\Users\<account>\AppData\Local\SpaceClarity`. Paste `%USERPROFILE%\AppData\Local\SpaceClarity` into the Explorer address bar to open yours. It’s usually the same folder as `%LOCALAPPDATA%\SpaceClarity`. SpaceClarity finds the profile folder through the record Windows keeps of every profile, so it uses the same folder in every session, with or without the account’s registry profile loaded. If the account’s Local AppData folder was moved elsewhere, SpaceClarity still uses the folder in the profile, so an account’s documents are never split between two places. If the profile’s `AppData\Local` folder is itself a link to another drive, SpaceClarity uses the folder it leads to. The **Report Saved** popup, and any message about a problem with the folder, show its full path. SpaceClarity creates the folder on first use and gives access only to your account and Windows itself. It never uses an existing folder with another owner or other permissions. The installed `Languages` folder, offline help and bundled report stay in the installation folder.

On upgrade from 0.14.5, SpaceClarity looks in the current account’s old `Desktop\spaceclarity` folder until it has moved everything it can. It moves valid settings, history and AXON Next scan reports, using the rules below. Text and PNG exports stay there and can be copied separately.

On upgrade from 0.14.6, 0.14.7 or 0.14.8, each account’s first launch moves every file from its old folder in the installation’s `Data` folder, then removes the emptied folder. An account can have two old folders. One is `Data\<SID>`, named with the account’s security identifier (SID). The other is `Data\<SID>-` followed by 32 hexadecimal digits, which 0.14.8 made when another account already held the first name. 0.14.8 recorded the digits under `HKCU\Software\SpaceClarity\DataFolders`, and that folder holds the newer files, so SpaceClarity moves it first. SpaceClarity uses an old folder only if the current account owns it, it isn’t a link and only that account and Windows can open it. It never follows a folder with a similar name that is missing from the record, and never one another account made.

Settings, history and installation comparisons move first, before the window opens, so SpaceClarity starts with your own preferences. Reports, text copies and result cards follow one at a time while the notice bar shows how many have moved. Each file is copied through a 64 KiB buffer, so a large report never needs much memory, and other SpaceClarity windows can start and save meanwhile. One window at a time moves an account’s documents, holding the hidden, empty file `.spaceclarity-moving-lock` in the data folder. A window or command that starts meanwhile leaves the work to it. If you exit while documents are moving, SpaceClarity finishes the one in hand and moves the rest at the next launch.

SpaceClarity verifies each copy before deleting the original:

* **Same name, same contents.** If `%LOCALAPPDATA%\SpaceClarity` already holds an identical file, SpaceClarity deletes the old copy. This also completes a move that stopped part way.
* **Same name, different contents.** Both files stay. SpaceClarity never replaces a file in the new folder.
* **In use or unreadable.** The file stays. A file another program holds open is tried twice more, 5 seconds apart, and every later launch tries again.
* **Never moved.** A file larger than 512 MiB, an encrypted (EFS) file, a file with alternate data streams, a linked file, a file another account owns and a subfolder stay where they are. SpaceClarity copies only a file’s main contents, so it checks before copying, and again before deleting, that the file holds nothing else.

When any file stays behind, SpaceClarity says that some documents remain. To list the folders SpaceClarity uses, every document left in them and the reason for each, open PowerShell as your usual account and run the following commands. They only read. For a custom installation, change the first line.

```powershell
$program = "$env:ProgramFiles\SpaceClarity"
$me = [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
$sidType = [Security.Principal.SecurityIdentifier]
$new = Join-Path $env:USERPROFILE 'AppData\Local\SpaceClarity'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'spaceclarity'
# 0.14.8 recorded here any alternate folder it made for your account.
$recorded = @()
$key = Get-Item -LiteralPath 'HKCU:\Software\SpaceClarity\DataFolders' -ErrorAction Ignore
if ($key) {
    foreach ($name in $key.GetValueNames()) {
        $token = $key.GetValue($name)
        if ($token -is [byte[]] -and $token.Length -eq 16) {
            $recorded += "$me-" + (($token | ForEach-Object { $_.ToString('x2') }) -join '')
        }
    }
}
$old = @(Get-ChildItem -LiteralPath "$program\Data" -Directory -Force -ErrorAction Ignore |
    Where-Object { $_.Name -eq $me -or $_.Name -in $recorded })
if (!(Test-Path -LiteralPath "$new\.spaceclarity-desktop-migrated")) {
    $old += @(Get-Item -LiteralPath $desktop -Force -ErrorAction Ignore)
}
if (Test-Path -LiteralPath $new) { "New folder: $new" } else { "New folder: $new (created at the next launch)" }
foreach ($folder in $old) {
    $acl = Get-Acl -LiteralPath $folder.FullName -ErrorAction Ignore
    $onDesktop = $folder.FullName -eq $desktop
    if ($folder.LinkType) { "A link, never used by SpaceClarity: $($folder.FullName)"; continue }
    if (!$acl -or $acl.GetOwner($sidType).Value -ne $me) { "Not yours, never used by SpaceClarity: $($folder.FullName)"; continue }
    $others = @($acl.GetAccessRules($true, $true, $sidType) | Where-Object {
        $_.AccessControlType -eq 'Allow' -and $_.IdentityReference.Value -notin @($me, 'S-1-5-18', 'S-1-3-4') })
    if (!$onDesktop -and (!$acl.AreAccessRulesProtected -or $others.Count -gt 0)) {
        "Not private to you, so SpaceClarity left it unused: $($folder.FullName)"
        continue
    }
    "Old folder: $($folder.FullName)"
    foreach ($file in Get-ChildItem -LiteralPath $folder.FullName -Force) {
        $copy = Join-Path $new $file.Name
        $fileAcl = Get-Acl -LiteralPath $file.FullName -ErrorAction Ignore
        $reason = if ($file.PSIsContainer) { 'a folder. Only files move.' }
        elseif ($onDesktop -and $file.Extension -ne '.axn2') { 'an export. Copy it yourself if you need it.' }
        elseif ($file.LinkType) { 'a link. SpaceClarity never follows one.' }
        elseif (!$fileAcl -or $fileAcl.GetOwner($sidType).Value -ne $me) { 'owned by another account, or its permissions cannot be read.' }
        elseif ($file.Attributes -band [IO.FileAttributes]::Encrypted) { 'encrypted.' }
        elseif (@(Get-Item -LiteralPath $file.FullName -Stream * -ErrorAction Ignore).Count -gt 1) { 'has alternate data streams.' }
        elseif ($file.Length -gt 512MB) { 'larger than 512 MiB.' }
        elseif (Test-Path -LiteralPath $copy) {
            $a = (Get-FileHash -LiteralPath $file.FullName -ErrorAction Ignore).Hash
            $b = (Get-FileHash -LiteralPath $copy -ErrorAction Ignore).Hash
            if (!$a -or !$b) { 'in use or unreadable, so it cannot be compared with the file with this name in the new folder.' }
            elseif ($a -eq $b) { 'identical to the file with this name in the new folder.' }
            else { 'different from the file with this name in the new folder.' }
        }
        elseif ($onDesktop) { 'not moved. It was in use, unreadable or not private to you, or is not a valid SpaceClarity document.' }
        else { 'not moved yet. It was in use, unreadable or not private to you. Reopen SpaceClarity to try again.' }
        "  $($file.Name): $reason"
    }
}
```

For a document that is identical to the one in the new folder, you can delete the old copy. For a different document, open both with **Reports → Open Report** and decide which to keep. To use the old one, fully exit SpaceClarity, move the new folder’s file into your backup and reopen SpaceClarity, which then moves the old file. Copy any document SpaceClarity never moves yourself if you need it. Once an old folder is empty, the next launch removes it.

A program started without your Windows profile, for example with `runas /noprofile`, still finds the same folder, because Windows records the location of every profile for the whole PC. Such a program can’t read the record of an old folder with a random suffix, so that folder moves at your next normal launch. An account that has never signed in has no profile folder yet. Its settings last until SpaceClarity exits, and reports can’t be saved until the account signs in normally.

If an earlier version’s settings can’t be moved yet, for example because the file is in use, SpaceClarity keeps your preferences in `settings.provisional.axn2` instead of creating new settings. The same applies when it can’t check the old folders at all, such as in a launch without your profile. When the old settings arrive, SpaceClarity keeps every preference you changed in the meantime, takes the rest from the old file and adds the bytes removed in the meantime to the old lifetime total. Until an earlier history has moved, SpaceClarity saves no new Space Rewind history or Install Tracker sessions, so neither can take the old one’s place. Reports still save as usual.

Every window that saves your settings, history or automatic reports takes turns through the hidden, empty files `.spaceclarity-lock` and `.spaceclarity-reports-lock` in the data folder. This covers a standard and an administrator window, and windows in different Windows sessions signed in to the same account. A window that finds the folder busy tries again. After a cleanup, only the bytes removed are added to the lifetime total, so another window’s total is never lost. If the settings file becomes unreadable while SpaceClarity is open, SpaceClarity stops saving it and asks before replacing it.

Before backing up, fully exit SpaceClarity and copy `%USERPROFILE%\AppData\Local\SpaceClarity`. The **Report Saved** popup shows the full path. While the commands above list an old folder, copy that folder as well, because it may hold the only copy of a document. Keep both backups until you’ve opened SpaceClarity and checked your settings, history and reports. Uninstalling keeps each account’s folder, and a later installation in any folder uses it again.

**Startup after uninstall.** Setup removes matching startup commands for accounts signed in during removal. If you were signed out, sign in and open **Task Manager → Startup apps**. Disable the old SpaceClarity entry if present. To remove it altogether, open Registry Editor and look under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`. Remove only the value called `SpaceClarity` if its data is exactly the quoted path of the removed executable followed by ` --background`, for example `"C:\Program Files\SpaceClarity\spaceclarity.exe" --background`. Leave the key and all other entries alone. If you have reinstalled SpaceClarity, use **Settings → Start with Windows** in the current installation instead.

**Program folder permissions.** Setup gives the installation folder and its `Languages` folder fixed permissions: full control for SYSTEM and Administrators, read and run for Users. Setup no longer creates `Data`. If an earlier version created it, Setup lets each signed-in account list it and open its own old folder but never add a folder. Setup makes that change last, once the new files are in place and protected. If the update stops before then, for example because of an unsuitable `Languages` folder or a file it can’t replace, the earlier version keeps its `Data` folder exactly as it was. If Setup can’t confirm the new permissions, it puts the previous ones back. The folders inside keep their own permissions. The uninstaller removes the program’s files and the shortcuts it made first, then itself, then its entry in **Settings → Apps**. If it can’t remove any of these, it stops at once and names what is left. Until the uninstaller itself is gone, SpaceClarity stays registered, so you can close whatever holds the file and uninstall again. If only the registration can’t be removed, the uninstaller says so: run Setup, which restores the entry, then uninstall again. An uninstaller started in place, from the program folder with `_?=`, can’t delete itself, so Windows removes it at the next restart, and a new installation replaces it before then. Added languages, an old `Data` folder and each account’s data folder are kept on purpose and are never reported as failures.

Before an update or repair, Setup checks the owner and permissions of the installation folder, its `Languages` folder, an old `Data` folder and every folder above them. If any of them changed after installation, Setup refuses to continue. Removal checks the same folders except `Data`. The uninstaller never opens `Data`. It leaves that folder, and any old account files in it, exactly as they are, and removes the installation folder only if nothing else is left in it. The uninstaller deletes files with administrator rights, so a folder that other accounts can change is never trusted.

To restore the permissions that Setup applies, open PowerShell as an administrator and run the following commands. For a custom installation, change the first line. The commands first check that every folder is the original: no folder in the path is a link or junction, SYSTEM, Administrators or TrustedInstaller still owns each folder, as Setup requires, and `Data` holds the empty `.spaceclarity-data-v1` file that Setup checks for. If any check fails, they stop before changing anything.

```powershell
$program = "$env:ProgramFiles\SpaceClarity"
$protected = 'O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;RC;;;OW)'
$listOnly = 'O:BAG:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;;0x1200a9;;;AU)'
$trusted = @('S-1-5-18', 'S-1-5-32-544', 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464')
$folders = @(($program, $protected), ("$program\Languages", $protected))
if (Test-Path -LiteralPath "$program\Data") { $folders += , ("$program\Data", $listOnly) }
# Check every folder first. Nothing changes unless all of them pass.
for ($path = Split-Path -Parent $program; $path; $path = Split-Path -Parent $path) {
    if ((Get-Item -LiteralPath $path -Force).LinkType) { throw "$path is a link. Put the original folder back first." }
}
foreach ($folder in $folders) {
    $item = Get-Item -LiteralPath $folder[0] -Force
    if (!$item.PSIsContainer -or $item.LinkType) { throw "$($folder[0]) is not the original folder." }
    $owner = (Get-Acl -LiteralPath $folder[0]).GetOwner([Security.Principal.SecurityIdentifier]).Value
    if ($owner -notin $trusted) { throw "$($folder[0]) is owned by another account." }
}
if (Test-Path -LiteralPath "$program\Data") {
    $marker = Get-Item -LiteralPath "$program\Data\.spaceclarity-data-v1" -Force -ErrorAction Ignore
    if (!$marker -or $marker.PSIsContainer -or $marker.LinkType -or $marker.Length -ne 0) {
        throw 'This Data folder was not made by SpaceClarity.'
    }
}
foreach ($folder in $folders) {
    $acl = Get-Acl -LiteralPath $folder[0]
    $acl.SetSecurityDescriptorSddlForm($folder[1], 'Owner, Group, Access')
    Set-Acl -LiteralPath $folder[0] -AclObject $acl
}
```

If a check fails, don’t change the permissions by other means, because the folder may have been replaced. An administrator must put the original folder back in its place, or check the contents before doing anything else. To start again, have each account copy any documents it still needs from its old folder in `Data`, then delete the installation folder as an administrator and run Setup. A changed folder above the installation folder, such as `Program Files`, needs its original permissions back.

Reports can contain private file paths. Windows limits access to each account’s data folder. A full drive or damaged folder permissions can prevent a save. If SpaceClarity says that its folder isn’t private to your account, rename the folder that the message names, reopen SpaceClarity and copy your files into the new folder.

Copying documents can change their permissions. On drives with Windows file permissions, choose **Settings → Protect Existing Files**, read the scope and confirm with **Protect Files**. This checks settings, both history files and automatically named scan and map reports in the active data directory only. It skips linked, offline, invalid, inaccessible and other users’ files. The result counts changed and skipped documents. Already protected files need no change. The tool leaves the folder permissions, document contents, custom filenames, bundled example and all other directories alone.

| Document | File name or pattern | AXON document type |
| --- | --- | --- |
| Preferences | `settings.axn2` | `spaceclarity/settings` |
| Drive history | `history.axn2` | `spaceclarity/history` |
| Installation comparisons | `installations.axn2` | `spaceclarity/installations` |
| Cleanup scan | `Auto-Cleanup-Scan-*.axn2` | `spaceclarity/scan-report` |
| Disk Atlas | `Auto-Disk-Atlas-*.axn2` | `spaceclarity/scan-report` |
| Manual copies and older reports | `Cleanup-Scan-*.axn2` or `Disk-Atlas-*.axn2` | `spaceclarity/scan-report` |
| Combined report copy | `Combined-Scan-*.axn2` | `spaceclarity/scan-report` |
| Bundled report | `demo-sample_report.axn2` | `spaceclarity/scan-report` |

Every new AXON Next file begins with `axondoc`. Settings, drive history, installation comparisons and scan reports all use indented, multiline text. A text editor shows the field names and AXON Next syntax. To read the values without markup, choose **Reports → Open Report** and use **Plain Text**.

In a scan report, `created` takes a native AXON Next date-time. The caret introduces the value, `T` separates the date and time, and the signed offset reflects the local time zone at the time of the scan. The value has no quotation marks.

```text
created: ^2026-12-05T17:54:48-06:00
```

Scan reports have a specific document type and schema. You can also read [settings and history](docs/09b-document.png) in **View Reports**. Choose **Close** to leave that view. **Saved Reports** excludes the bundled document and the three files containing private application state. **Open Report** can read a report from another location without changing the original.

Scan reports save automatically in ordinary and administrator sessions when the account data folder is writable. Demo preferences stay in memory. Reports and history can include personal folder names and paths. Review them before sharing or share just the result card.

## Settings and background checks

[Settings](docs/10-settings.png) includes the cleanup destination for downloads and eligible AppData folders, appearance, language, tray behaviour and reminders. The language list starts with **Windows (Auto)**, **English** and **Français (Canada)**.

Under **Application → Language**, the default **Windows (Auto)** follows your Windows display language. French (Canada) (`fr-CA`) selects **Français (Canada)**. English (Canada) (`en-CA`) selects **English**. SpaceClarity also supports Russian, Simplified Chinese, Vietnamese and Brazilian Portuguese. SpaceClarity looks for the specific language and region, then the base language, then English. With the files supplied, French (France) (`fr-FR`) therefore uses English. Your region and keyboard layout have no effect on this choice.

A language you choose manually overrides automatic selection in both the app and the standalone report viewer. From the French interface, open **Paramètres → Application → Langue** and choose **English** to use English or **Windows (auto)** to follow Windows again.

Under **Application → Appearance**, choose **Light** (the default) or **Dark**. The app changes immediately and saves your choice in `settings.axn2`. The standalone report viewer uses the same preference. Changing the Windows colour mode or display language leaves your appearance unchanged.

**Which controls can I use?** An off switch can still be clicked. The tray, startup, read-only cache cleanup, low-space notifications and weekly checks start off. **Below** and **Check Every** start at 10 GiB and 30 minutes. You can change either value at any time. Changing them alone leaves notifications and the tray off. Turn on **Notify Me When the System Drive Is Low on Space** when you’re ready to receive alerts. **Pause Reminders for One Day** becomes available when either the low-space notification or the weekly check is on. Turning on either check also enables the tray.

**Start with Windows** is available in both session types with writable settings. It applies to the account running SpaceClarity. If you entered credentials for a different administrator, check which account you intend to register. Enable it to register this copy under the current user’s `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` key. Windows starts the executable with `--background` at sign-in. This also enables the tray. A disabled Windows startup entry stays disabled until you enable it in **Windows Settings → Apps → Startup**. SpaceClarity leaves unrelated entries alone. Use Windows Settings to uninstall SpaceClarity. To install an update, exit the app and run the newer setup executable.

- **Low space** checks the system drive every 30 or 60 minutes at a threshold of 1 to 500 GiB.
- **Weekly cache review** requires a verified desktop account. It waits for five minutes of inactivity and AC power. It stops on activity, battery power or a 30-minute timeout. After repeated timeouts it waits longer between attempts. A review that could not check every location counts as a failed attempt rather than as nothing found, so the week stays due. It can remind you when it finds at least 1 GiB.
- Both checks share a limit of one reminder in 24 hours. The tray menu can pause reminders for a day. Opening a notification starts a fresh review. Background checks never run cleanup.

When periodic readings and low-space reminders are both on, a sufficiently reliable recent trend can also warn when the system drive is projected to reach the threshold within a week. This shares the existing daily reminder limit. History settings are under **Insights → Rewind → History**.

Drive history is saved in the background, one change at a time and in the order the changes were made, so a slow drive or another SpaceClarity window using the account’s files never holds up the window. A new history setting shows straight away. If it can’t be saved, the previous setting returns with the reason. When you exit, SpaceClarity waits for waiting history changes to be saved.

### Edit or add a language

Open [How to Translate SpaceClarity](Languages/SpaceClarity-Translation-Guide.html) to try a short German translation, check your progress and learn how to create your own language file.

Open the installation’s `Languages` folder. Settings and reports are kept separately, in each account’s `%USERPROFILE%\AppData\Local\SpaceClarity` folder. Updating a file in Program Files requires administrator permission. Edit a working copy first and keep it as a backup. The six supplied language files are [English](Languages/en.axn2), [Canadian French](Languages/fr-CA.axn2), [Brazilian Portuguese](Languages/pt-BR.axn2), [Russian](Languages/ru.axn2), [Vietnamese](Languages/vi.axn2) and [Simplified Chinese](Languages/zh-CN.axn2).

1. To change a translation, open its file in a UTF-8 text editor. To add a language, copy `en.axn2` to a new file in the same folder. For German, use `de.axn2`, set `code` to `"de"` and set `name` to `"Deutsch"`. You can add your name under `translator`.
2. Keep `axondoc{` at the start, preserve the section and entry names and edit the text in quotation marks. Keep every `{}` placeholder where its value belongs. In `common.item_number`, for instance, `"Item {}"` could become `"Eintrag {}"`.
3. If a translation should be identical to the English text, list its full key in `language.same_as_english`. See [fr-CA.axn2](Languages/fr-CA.axn2) for examples such as `"common.total"`. Leave English text that still needs translating off this list.
4. Save as UTF-8. Exit the app completely, including its tray icon, and close any standalone report windows. Reopen SpaceClarity, choose the language and select the progress line under **Settings → Application → Language**. **Translation Details** lists problems by key so you can find the relevant section in your editor.

SpaceClarity checks the files directly inside `Languages` at startup. A file can be up to 1 MiB, and each supplied file is under 100 KiB. A larger file is skipped without being read in full and listed in **Translation Details**, and every other language loads as usual. The filename must match the language code. Use one file per code. For example, `fr_CA.axn2` and `fr-CA.axn2` conflict. If the language you selected becomes unavailable, SpaceClarity uses English and retains your saved choice. Restore the file and restart to use it again.

The progress total comes from the English entries built into this version. Missing or blank text, invalid values, incorrect placeholders and unmarked copies of English do not count towards completion. Extra keys cannot raise the percentage. For an unusable entry, SpaceClarity tries the local English text and then its built-in English copy. A complete translation still needs a human review for meaning and fit.

### Update checks

This test build contains no update client, release feed, or updater preferences. The release signing workflow is separate from the application.

## Command line

When a script needs the exit code, wait for the desktop process explicitly. In PowerShell, run this example in the installation folder with a new file name.

```powershell
$job = Start-Process -FilePath .\spaceclarity.exe -ArgumentList '--scan-report', 'review.axn2', '--demo' -Wait -PassThru
if ($job.ExitCode -ne 0) { throw "Report export failed with exit code $($job.ExitCode)." }
```

Quote paths containing spaces. Use `--scan-report NAME [--map DIRECTORY] [--demo]` with a new `.axn2` or `.txt` output name. The command saves cleanup findings and maps the system drive by default. It saves a report only when it could check every cleanup location. If it could not find the locations, could not check some of them or was stopped, it saves nothing and exits with an error, so a missing location is never recorded as empty. Supply `--map DIRECTORY` to change the mapping location. With `--demo`, both the findings and the map are fictional. For `--export-text`, give the path to an existing AXON Next document and a new `.txt` output name. A full output path must point inside the account data folder. SpaceClarity rejects other output directories, reserved document names and existing files. A bare output name always refers to this data folder, even if the command runs from elsewhere.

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

The Windows build produces `target/release/spaceclarity.exe`. It keeps settings, history and reports in the same `%USERPROFILE%\AppData\Local\SpaceClarity` folder as the installed app, and it shows English only, because Cargo doesn’t create a `Languages` folder beside it. Run development builds in a disposable standard Windows account, so they can’t change the installed app’s preferences, history or reports. To cross-compile from Linux, install the `x86_64-pc-windows-gnu` Rust target and MinGW-w64 tools, then run the following command.

```sh
cargo build --release --locked --target x86_64-pc-windows-gnu
```

On Linux, install the Fontconfig development files and pkg-config before building. For development on Linux, the demo and standalone report viewer can run from source. Only the Windows x64 release is shipped and supported. For translation development, see the [translation guide](docs/TRANSLATING.md). The screenshot command uses Slint’s `MinimalSoftwareWindow` to render the demo off screen without a Windows desktop.

```sh
cargo run --locked -- --demo
cargo run --locked -- --sample-report
cargo run --locked -- --shots new-screenshots
```

### Build the Windows installer

Follow [Build from source](README.md#build-from-source) to prepare NSIS with the amd64 Unicode stubs and plug-ins. The resulting `target\installer\SpaceClarity-0.19.2-Windows-x64-Setup.exe` includes the application, native setup helper, help pages, bundled report, languages and licence files. See [Build and signing notes](packaging/SIGNING.md) and [Dependency history](DEPENDENCIES.md).

## Verification

### Verification for 0.14.9

The Windows workflow runs the native unit and CLI integration tests, builds the executable and packages the installer. New unit tests cover the data folder in the account’s profile, an existing folder that SpaceClarity didn’t create, moving every file from an old account folder and automatic saves with an unreadable settings file. The packaging script rejects an executable or setup helper that imports the Visual C++ runtime. The installer test checks that Setup creates no Data folder and locks one kept from 0.14.8, and that an account’s 0.14.8 files move into its profile. It also starts the app as a standard user without a loaded profile, and with a data folder that an administrator created. The release input check compares every list of installed files with the NSIS manifest. On Linux, 335 unit and interaction tests and 2 command-line integration tests passed. The Windows build of the application, its tests and the setup helper compiled without warnings. Consult the [workflow run](https://github.com/axonnext/SpaceClarity/actions/workflows/windows.yml) for the result of a specific commit. The [Windows checks](docs/WINDOWS-VERIFICATION.md) describe the interactive checks for the installed app.

### Verification for 0.14.8

The Windows workflow runs the native unit and CLI integration tests, builds the executable and packages the installer. Consult the [workflow run](https://github.com/axonnext/SpaceClarity/actions/workflows/windows.yml) for the result of a specific commit. The [Windows checks](docs/WINDOWS-VERIFICATION.md) describe the interactive checks for the installed app.

### Verification for 0.14.4

The Slint interaction test covers the updated About layout at 880 × 620 and 1180 × 800 in both themes. It checks that the GPLv3 logo does nothing when clicked, the licence text opens the licence and **Open Help** opens the guide. Native Windows testing remains pending.

### Verification for 0.14.3

The Slint interaction test checks the GPLv3 artwork in both themes at 880 × 620 and 1180 × 800. It clicks three points on the logo, then checks the licence text and Help button separately. The [manual checklist](docs/WINDOWS-VERIFICATION.md) covers the same controls on Windows. Native Windows testing remains pending.

### Verification for 0.14.0

The Linux test run passed 304 unit and interaction tests plus one command-line integration test. A separate comparison confirmed that all 858 original entries in each of the six languages retained their values. Each file now has 887 entries.

In a disposable copy of the Linux build, changing only the Home heading in `Languages/en.axn2` and relaunching changed only that heading on the rendered screen. With the folder removed, Home matched the original English rendering. A Canadian French file with two usable entries and a missing placeholder showed 2/887 and 885 remaining. Restoring the complete file brought the count back to 887/887. These checks used the same executable throughout.

The [Windows language checks](docs/WINDOWS-VERIFICATION.md#check-editable-language-files) cover startup discovery, edits made without recompiling, translation progress and fallback in a disposable copy.

### Verification for 0.13.4

The interface test clicks **GPL-3.0-only** and **Open Help** at 880 × 620 and 1180 × 800. It checks that each click requests only the intended document without launching a browser. It also checks the banner in both themes. The [Windows checks](docs/WINDOWS-VERIFICATION.md) include opening the actual guide on Windows.

### Verification for 0.9.1

All 274 application tests passed on Linux, including the result card colour check and the comparison between the exported icon and the Windows resource.

The tray requests that resource at the system’s small-icon size. The offline guide includes 43 fresh screenshots and 34 verified internal link targets. Interactive checks in Explorer and the Windows notification area remain pending. See [Windows verification](docs/WINDOWS-VERIFICATION.md#check-the-circular-logo).

### Verification for 0.9.0

The 0.9.0 test run on Linux passed all 273 application tests (272 unit tests and one integration test).

A synthetic 85,260,332-byte AXON Next report passed through the application’s text exporter. All 405,000 folder paths and 1,050,000 file paths matched the inputs in order. This checks large document handling. It does not measure a live Windows drive or exercise Explorer permissions.

### Historical verification for 0.8.0

All 266 application tests passed on Linux (265 unit tests and one integration test).

### Historical verification for 0.7.0

All 255 unit tests and the command-line integration test passed on Linux. The Slint interaction test went from a scan through reviewed cleanup, opened a saved report, switched between its document and tables, then opened a settings document in the isolated viewer. Separate checks covered startup registration and rollback with simulated registry data, launcher cache discovery, AppData eligibility, changed files and failed recycling. The command-line test verified plain-text exports and refused to overwrite existing files. The Windows x64 application and its test code passed cross-compilation checks. All 43 screenshots in the offline guide were regenerated with the Slint software renderer.

The 0.7.0 checks used simulated Windows operations.

### Historical verification for 0.6.1

All 230 unit tests and the command-line integration test passed on Linux. Temporary fixtures covered cleanup in each of the seven Windows locations, including recent files, new arrivals, changes made after a scan, cancellation and directory preservation. The rendered Slint test selected and cleared the Windows group, checked two locations, cancelled the first review and confirmed only the chosen Windows locations alongside the existing selections. Windows Update responses were simulated. Other tests cover cache profiles, protected folders, system-file indexing, usage differences in both directions and AXON Next reports. The interaction test opens the new rows and checks how to return to Biggest Files. Activity tests cover 143 simulated unavailable processes, an incomplete folder reading with no individually identified exclusions, separate reading failures and storage limits. Interaction tests open the details from the rendered controls, filter the list and return to the original view.

The Apps test opens View Entries from the banner, selects a different row, searches by error code and app name, checks the empty state and verifies that Back to Apps preserves the original app search. Additional checks cover links, unreadable Steam manifests, sanitised paths and the limit on retained details. The interface test renders an active location partway through the scan, verifies that a quick scan lasts at least five seconds, checks that the final counts remain visible and clicks **View Results** to open **Safe to Clean**. Other checks cover cancellation, empty results and setup errors. The Disk Atlas test filters unreadable paths by cause, checks the Windows error code and opens the list from the map. It dismisses the report popup with both Close and Escape and checks that an unrelated warning survives. It also opens Scan Details, changes the selected path, returns to the chart, clicks the Files in This Folder row, returns to Biggest Files, clicks the corresponding chart segment and navigates into another folder. Separate checks cover isolation of saved file lists, size ordering, cancellation, skipped links and listing limits. The shader cache tests check default selection across graphics vendors and confirm that clearing the shader checkbox leaves Browser Caches and Temporary Files selected. The Slint interaction test clicks the Recycle Bin row and a file checkbox, checks the partial selection and verifies that Review Cleanup excludes the unchecked entry. It closes and reopens the category, exercises the main checkbox, cancels a review and simulates a combined cleanup. The same test checks that a fast cleanup takes at least five seconds, the finished screen waits for input and **View Cleanup Results** opens the receipt. It opens **View Skipped Items** after a stopped cleanup and checks that a new receipt clears the previous list. It also exercises the other cleanup categories, all eight Insights tabs, Settings, a saved report and its drive map.

A separate Linux check for 0.4.0 used 400 links back to the scan root, one readable file and one file inside a directory with no read permission. The scan recorded the 400 references once, measured the readable file and reported the one inaccessible folder. Restoring access on the fixture and rescanning counted both files and left no unreadable entries. This test uses synthetic data.

Tests with simulated Shell objects cover duplicate names, replaced items, new arrivals, changed metadata, missing entries, interrupted operations and verification of the remaining items. These tests exercise the selection logic without deleting any personal files. The Windows x64 test code passed cross-compilation checks. The screenshots were rendered from the compiled interface using Slint’s software renderer. The system font and window frame can vary on Windows.

See [Windows verification](docs/WINDOWS-VERIFICATION.md) for the remaining Windows checks. The [release signing instructions](packaging/SIGNING.md) cover certificate provisioning and verification.

## Credits

The **About** screen displays the **Made with Slint** credit using the official `AboutSlint` widget. SpaceClarity’s interface uses [Slint 1.19.1](https://slint.dev/). The cleanup workflow draws on [Roomy by krezio](https://github.com/krezio/roomy). See the [Roomy MIT notice](notices/Roomy-MIT.txt), [dependency notices](notices/Dependencies.txt), [interface font licence](assets/FONT-LICENSE.txt) and [display font licence](assets/DISPLAY-FONT-LICENSE.txt).
