# SpaceClarity changes

[Project overview](README.md) · [Detailed version history](REFERENCE.md#version-numbering) · [Verification notes](REFERENCE.md#verification)

These notes cover development from 0.14 to 0.50. Recorded versions describe the project’s history and do not imply that a signed installer or release is available.

## 0.50.7

**Treemap.** With only a few blocks, as in **Categories**, **Hilbert** looked exactly like **Squarified**. Its curve now starts at the lower left and goes up, across and back down, so the two always differ. With two blocks, **Moore** was the same as **Squarified** too. It now puts one above the other.

## 0.50.6

**Treemap** has a second view. Choose **Categories** under **View** to see one large box each for games, videos, photos, music, documents, apps, Windows itself and everything else, with its size and its share of the drive. Select a box to list its files. SpaceClarity remembers which of the two views you chose.

## 0.50.5

**Tests.** A test of identical folders failed on a PC that made two folders too quickly for the clock of Windows. That one and five others no longer depend on it. SpaceClarity itself works as in 0.50.4.

## 0.50.4

**Tabs.** A thin line between the tabs shows where one ends and the next one begins, and every name has the same space on both sides.

## 0.50.3

**Compare** is new in **Insights**. Choose two scans of the same drive or folder, and it shows what grew, what shrank, what is new and what was deleted. Open a folder to see which of the folders in it changed, or search all of them. It also compares what two cleanup scans found. Until now, you compared scans in **Reports** with **Choose Baseline**, which is no longer there.

**Partial scans.** New and deleted folders are listed even if a scan couldn’t read every folder on the drive. Until now, they were left out, and so was every folder with something unreadable in it.

## 0.50.2

**Right-Click Menu** is new under **System**. It lists the entries that programs have added to the menu in File Explorer. Each one has a switch to turn it off and on again, everywhere or only for files, folders, drives, the desktop or the empty space in a folder. Nothing is deleted, and only your account is affected.

## 0.50.1

**Startup Items** is new. It lists the programs, scheduled tasks and services that start with Windows. Each one has a switch to turn it off and on again. You’ll find it under **System**, a new page between **Insights** and **Settings**.

## 0.50.0

**Project Build Files** knows what 31 tools leave in a project. New are Autotools, Clojure, Composer, Dune, Elixir, Godot, Haskell, Jupyter, Leiningen, Meson, Mill, Pants, Pixi, Rails, React Native, Rebar3, sbt, Swift, Terraform, Visual Studio and Zig. For Python, Gradle, Maven, Flutter, .NET, Unity and Unreal Engine, more is found than before, such as the caches of mypy, pytest and Ruff. A folder with files that Git keeps versions of is never offered.

**AI Models** lists the models of 13 programs. New are Coqui TTS, Jan, Keras, OpenAI CLIP, PyTorch and TensorFlow Hub. Models of Ollama can be removed. Until now, only the size of all of them together was shown. Models that you moved to another drive with a variable such as `HF_HOME` or `OLLAMA_MODELS` are found.

**Browsers and apps.** SpaceClarity cleans the caches of 49 browsers and 59 apps and game launchers. Until now, it knew 8 browsers and 11 apps. **Old App Updates** are setup files that apps keep after an update.

**Your Rules** can include subfolders. Turn on **Include Subfolders** in a rule.

**Excluded Folders** are new in Settings. Cleanup, Disk Atlas and Duplicates leave them and everything in them out of their scans.

**Disk Atlas** moves files and folders to the Recycle Bin. Check files in the list on the right, or files and folders in the results of a search, choose **Review Selection** and confirm. For a folder on the left, right-click it and choose **Move to Recycle Bin**. The map shows the new sizes without another scan. Windows, installed programs and the account’s own folders can’t be chosen.

**Duplicates** finds identical folders. One of them goes to the Recycle Bin as a whole after every file in it was compared with the one that stays.

**Drive Health** shows the SMART status, temperature, errors, power-on time and power cycles of each drive. For an SSD, it adds the spare blocks and the endurance, now also for SATA drives from Samsung, Crucial, Micron and Intel. For a hard disk, it adds the sectors that were replaced, wait to be replaced or can’t be read. The type of the drive that Windows is on comes first, and the other type has a tab of its own.

**Apps** uninstalls several apps at once. Check their boxes and choose **Uninstall**. The uninstallers open one after the other, and SpaceClarity notices by itself when an app is gone. Until now, you had to choose **Check for Leftovers** after each app. The leftovers of all of them are in one list. Apps from the Microsoft Store open their own page in Windows Settings.

**Languages.** German, Spanish, Japanese, Korean and Turkish are new, which makes eleven. Japanese, Korean and Chinese use the fonts that Windows has for them.

**Fixes**

* Models of TensorFlow Hub no longer go with the temporary files. They are listed under **AI Models**.
* The result card lacked four Chinese characters, so words such as 压缩 had gaps.
* In the smallest window, the notes on the categories in **Cleanup** and some names in **Apps**, **Reports** and **Settings** were cut off in French, Portuguese, Russian, Vietnamese and English.

## 0.21.7

**Space Rewind.** Inside a folder under **What Changed?**, the **Back** button is level with the name of the folder.

## 0.21.6

**Drive Health.** In English, **Last 7 Days**, **Lifetime Writes**, **SSD Endurance**, **Set Rating** and the other names on the page are written with capital letters like everywhere else in the app. So are **Check for Leftovers** in **Apps** and two names in **Cleanup** and **Settings**.

## 0.21.5

**Languages.** In French, Portuguese, Russian and Vietnamese, the notes on **Project Build Files**, **Developer Caches**, **AI Models** and **Your Rules** fit into a small window, and so does **Replace with Symbolic Links** in French and Russian.

## 0.21.4

**Cleanup.** **Confirm Cleanup** shows only the path under each project, cache, model and rule. Until now, a note followed it that was cut off after a few words.

## 0.21.3

**Space Rewind.** The amounts under **What Changed?** are in one column. Until now, those of folders that you can open were further to the left.

## 0.21.2

**Cleanup History.** A cleanup that did nothing isn’t listed any more, long numbers have commas and **Escape** closes the list. When you come back to **Reports**, the reports are shown. Until now, the list was still open and lacked your latest cleanup.

## 0.21.1

**Drive Health.** **Rated TBW** always shows the rating of the drive you’ve chosen. Until now, a number that you had typed for one drive stayed there for the next one.

## 0.21.0

**Apps.** **Uninstall** starts the app’s own uninstaller, or Steam’s for a game. Until now, it opened Windows Settings for everything but Windows Installer apps, and there you had to look for the app yourself. Afterwards, SpaceClarity finds the caches, logs and settings of many more apps, for example Discord, Spotify and OBS Studio. The button is only active if the app can be uninstalled.

## 0.20.9

**Developer Caches.** The cache of Deno is found. Until now, SpaceClarity looked for it in the wrong folder. That of ccache is also found in the roaming AppData folder. Android Studio, the JetBrains apps, LM Studio, GPT4All and ComfyUI are marked while they’re running, like other apps.

## 0.20.8

**Your Rules.** Rules can be used in Desktop, Documents, Downloads, Music, Pictures and Videos. What they find there goes to the Recycle Bin. AppData, Windows, Program Files, OneDrive and Dropbox stay blocked. Folders with ordinary names such as History or Network are accepted. Programs, shortcuts, databases and keys only match a pattern that names their type, such as `*.exe`.

## 0.20.7

**AI Models.** Models from Hugging Face can be removed, and those of ModelScope, Whisper and ComfyUI are found. Each model has an entry of its own. Until now, the models from Hugging Face could only be looked at, and all models of GPT4All were a single entry.

## 0.20.6

**Duplicates.** **Replace with Symbolic Links** works in an administrator window. Until now, it failed on almost every PC, because Windows only lets administrators make symbolic links unless Developer Mode is on, and SpaceClarity didn’t use its administrator rights for this step. If your account can’t make them, the page says so and what to do.

## 0.20.5

**Scan.** A folder from **Project Folders** or **Your Rules** that was deleted, or is on a drive that isn’t connected, no longer spoils a scan. Until now, the whole scan counted as incomplete, so no report was saved and nothing went into the history. Projects are searched on several threads and without the limit of 250,000 files that a few large projects reached.

## 0.20.4

**Project Build Files.** Each project has one entry, or one for each profile of a Rust project. Until now, a single project could fill the page with a dozen folders. A build is listed once nothing in it has changed for seven days. Until now, old files were taken out of builds that were still in use.

## 0.20.3

**Project Build Files.** Rust projects that were built with Cargo 1.100 or later are found, and so are the builds that Visual Studio makes with CMake. Until now, next to nothing was listed for them.

## 0.20.2

**Project Build Files.** A Rust or Node.js project still works after a cleanup. Until now, only part of a build was removed. Cargo then stopped with an error such as “could not find native static library”, and npm said that everything was installed although most of the files were missing.

## 0.20.1

**Cleanup** now shows eight categories in each column. AI Models and Your Rules join Project Build Files and Developer Caches. All four start unchecked and stay out of weekly checks and suggested cleanup plans.

1. **Project Build Files** recognises generated files from Rust, Node.js, Python, .NET, CMake, Maven, Gradle, Flutter, Unity and Unreal Engine. The scan now includes local projects under `Documents\GitHub`, more Rust `target` output and installed Node.js dependencies in `node_modules` for projects with a lockfile. The seven-day minimum still applies.
2. **Developer Caches** brings npm, pip, Yarn, NuGet and Visual Studio Code together with compiler, editor and package caches. New locations include Maven, pnpm, Bun, Deno, uv, vcpkg, NuGet packages, Playwright, Cypress, Puppeteer, Selenium and Docker Desktop. Docker handles its own eligible build cache.
3. **AI Models** lists local model weights for review. Shared Ollama and Hugging Face stores are shown for inspection. The scan never sends a file to a model provider.
4. **Your Rules** in Settings lets you save a local folder, filename pattern, minimum size and minimum age. Review the matches on the Cleanup page.
5. **Cleanup History** in Reports lists the last 500 cleanup results. It keeps recycled files and skipped items separate from the space freed.
6. **Drive Health** in Insights compares write counters for today and the last 7 and 30 days. An SSD endurance estimate appears when enough information is available.
7. **What Changed?** in Rewind opens recorded subfolders so you can follow a change through a drive.
8. **Uninstall** in Apps starts the Windows removal process. After removal, review eligible caches, logs and settings separately before moving them to the Recycle Bin.
9. **Command-line cleanup** offers a preview and explicit confirmation. Open Help for the commands and available categories.
10. **Symbolic links** in Duplicates can replace matching copies across local drives. Review the destination before replacing each copy. Moving or disconnecting the target breaks the link.

All six language files now contain 1,232 entries, up by 71 since 0.20.0. Reports, settings and histories continue to use AXON Next. Earlier scan reports remain readable.

## 0.20.0

**Project Build Files** lists generated files at least seven days old in recognised Rust, Node.js, Python, .NET, CMake, Maven, Gradle, Unity, Unreal Engine and Flutter projects. Open **Settings → Cleanup → Project Folders** to add local folders to the scan. Command-line reports use the same saved list.

**Developer Caches** now includes npm, pip, Yarn, NuGet and Visual Studio Code, previously under App Caches. The new checks cover other package managers, compilers, development environments and Docker Desktop’s rendering caches.

Both categories start unchecked and stay out of weekly checks and suggested plans. Review the paths before confirming permanent deletion. A future build may take longer or need to download packages again.

**Languages** now have 1,161 entries each. All six bundled languages include the 16 new entries.

## 0.19.2

**Scan.** In a small window too, **Looking Around Your PC** shows all twelve categories at once. Until now, you had to scroll to the last two.

## 0.19.1

**Window.** On a small screen, the window opens in a size that fits. Until now, its lower part with the buttons was below the taskbar, for example on a laptop with 1920 × 1080 pixels at 150%. If you close the window to the notification area and then disconnect the screen it was on, it opens on another one.

## 0.19.0

**Cleanup.** **Confirm Cleanup** shows the locations in full. Until now, longer paths were cut off although there was room for them.

## 0.18.9

**Installs.** An app that is installed for your account only, in `AppData\Local\Programs`, is listed under its own name in **Installs** and **Live Activity**. Until now, all of these apps were a single folder with the name Programs.

## 0.18.8

**What Changed?** Folders directly on a drive that are new, or were deleted, since the last scan in Disk Atlas are listed too. Until now, only folders that both scans had found were compared, so a new folder with 100 GiB in it wasn’t mentioned.

## 0.18.7

**What Came Back?** If nothing came back to a location after a cleanup, the next scan says so and shows it as 100% retained. Until now, it stayed on **Pending** for ever. **What Changed?** lists the locations that were emptied as well.

## 0.18.6

**Progress bars.** The bars in Disk Atlas, **Duplicates**, **Compress** and **Apps** are teal like the rest of the app. They used to be blue.

## 0.18.5

**Space Rewind.** With only one reading, the page tells you to run a scan. Until now, it asked you to choose a later reading, although there was none.

## 0.18.4

**Apps.** Folders that Windows keeps for all apps, such as `CrashDumps` and `D3DSCache`, are part of **Shared Components**. Until now, they were listed as apps.

## 0.18.3

**Reports.** If you choose a baseline that isn’t a scan report, such as `settings.axn2`, the message says so. Until now, it complained about a date.

## 0.18.2

**Make Room.** The check boxes always show what is in the plan. Until now, a box could stay empty although its location was in the plan, if you clicked the box first and then its row. These boxes, and the ones for **Keep This Category** and **Include Planned Cleanup**, are teal like all the others.

## 0.18.1

**Locations.** Paths are written the way Windows writes them. Until now, many of them had both kinds of slashes, such as `C:\Users\Alex\AppData\Local\Google/Chrome/User Data`, in **Cleanup**, **Apps**, **Reports** and the lists in **Insights**. Steam’s folder is no longer in small letters. Earlier reports and readings are shown in the same way, so comparisons with them still match.

## 0.18.0

**Treemap.** The selected file has an outline that can be seen everywhere. Until now, it was white on white in light mode while the names of folders were shown.

## 0.17.9

**Dialogs.** **Saved Reports**, and **Location** in **Apps**, darken the whole window like every other dialog. Until now, a bright edge was left around the page. **Escape** closes both of them, also after you’ve used **Tab**.

## 0.17.8

**Dark mode.** Scroll bars, the folder symbol and the check mark in **Report Saved** are now easy to see. Scroll bars and the check mark were almost as dark as the page, and the folder symbol was nearly white.

## 0.17.7

**Layout.** In **Installs** and **Live Activity**, all amounts are in one column, also if a row has an arrow. The colour squares above the chart in **Space Rewind** are level with their names, and the texts on the left of the result card start at the same edge.

## 0.17.6

**Numbers.** Numbers over 999 have commas everywhere, for example 36,420 files. Until now, only some of the numbers in **Reports** had them.

## 0.17.5

**Scan.** **Looking Around Your PC** always lists the same twelve categories, six on each side. Until now, a category was missing if your PC had nothing in it. It now shows 0 B once the scan is complete.

## 0.17.4

**Languages.** When you change the language, the message at the top of the window changes with the rest of it.

## 0.17.3

**Layout.** Some texts were cut off in small windows, or in other languages: the hint in the search of Disk Atlas and its lists of sizes, notes in the folder list of **Installs**, and the translation status in **Settings**. They fit now.

## 0.17.2

**Compress.** A folder that you choose stands for everything inside it. Games in it are no longer listed as well, so their savings don’t count twice.

## 0.17.1

**Compress.** Another drive stops the search on the one before. Until now that search went on, and its result was thrown away. A folder that you choose on another drive starts with an empty list, also on a drive that you connected after opening the page.

## 0.17.0

**Compress.** Games in a Steam library inside a folder such as `D:\Games` are listed one by one. Until now the whole library was a single entry with the name `steamapps`. Games in a launcher’s folder there, such as `D:\Games\Epic Games`, are listed one by one too.

## 0.16.9

**Drawings.** The ring in Disk Atlas, the one that shows the progress of a scan or cleanup, check marks, symbols, the AXON Next logo and the preview of the result card had rough edges at some window sizes and display scales. They are now drawn in exactly the size in which you see them.

## 0.16.8

**Tests.** Two tests of the duplicate search failed on a PC that wrote files too quickly for the clock of Windows. They no longer depend on it. SpaceClarity itself works as in 0.16.7.

## 0.16.7

**Outlines.** In dark mode, buttons, cards, drop-down lists and text fields have a lighter outline, so they stand out from the page there too.

## 0.16.6

**Reports.** **Select All** marks every report in **Saved Reports**, so you can delete them all at once.

**Languages.** Language files now have 1,145 entries. The new one is `reports.select_all`. No other key or English text has changed.

## 0.16.5

**Outlines.** Buttons, cards, drop-down lists and text fields have a darker outline, so they stand out from the page, most of all in light mode.

## 0.16.4

**Settings.** **Open Help** is now in **Settings**, to the left of **Automatic Reports**.

**Languages.** Language files have 1,144 entries again. `navigation.open_help` is back with the button. No other key or English text has changed.

## 0.16.3

**About.** The **Open Help** button is gone. Open the guide from the Start menu: **SpaceClarity Help** is in the SpaceClarity folder.

**Languages.** Language files now have 1,143 entries. The text of the button, `navigation.open_help`, was removed. No other key or English text has changed.

## 0.16.2

**About.** The page has a new layout. The name, version and licence are at the top beside the GPLv3 logo. Below them, Rust, Slint and AXON Next each have a box of their own. **Read GPLv3** opens the full licence and **Open Help** the guide. AXON Next has its new logo.

**Languages.** Language files now have 1,144 entries. The six new ones are in the section `about`. No earlier key or English text has changed.

## 0.16.1

**Disk Atlas.** In **Folders**, the files in **Biggest Files** had the colours of their types, but on the left the same colours stand for folders. A video could look as if it belonged to ProgramData. Now a file always has the colour of what it belongs to in the view on the left: its folder, its type or, while a type is open, its extension. It is grey if that has no colour of its own.

## 0.16.0

**Duplicates.** A new Insights tool finds files with the same contents in your personal folders, in a folder you choose, on one drive or on every drive. Move the copies you select to the Recycle Bin, or replace them with hard links, so that every name leads to one file that takes up space once. One copy of each file always stays, and SpaceClarity compares the files again, byte for byte, before it moves or replaces a copy. Checking only samples of files over 64 MiB is an option that starts off, and files that match only in their samples are marked as probable copies. Windows, programs, app data and game libraries aren’t searched.

**File types and treemap.** Disk Atlas shows the same scan in three ways. **Folders** is the ring it had before. **File Types** shows how much space videos, pictures, game files and ten other types take up in the current folder and everything inside it, down to single extensions and their files. **Treemap** draws every file as a block in the colour of its type. Choose between four layouts (Rows, Squarified, Hilbert and Moore), zoom in, and turn on labels for file types and folders. Select a block to see its folder’s files. **Biggest Files** uses the same colours.

**Search.** The magnifier in Disk Atlas finds files and folders on the map by name, type, owner, and smallest and largest size. A name can have `*` and `?` in it or be a regular expression.

**Drive scans.** When SpaceClarity runs as administrator, Disk Atlas reads the table of files of a local NTFS drive instead of opening every folder. If anything about the table isn’t as expected, it opens the folders as before. The progress bar fills up until the scan is done, and one scan serves **Folders**, **File Types**, **Treemap** and the comparison of costs.

**Compress.** Make Room can free space without deleting anything. **Compress** finds games and programs that Windows can store in less space and estimates the savings from samples of their files. It compresses the folders you select with LZNT1, XPRESS4K, XPRESS8K, XPRESS16K or LZX. Files keep their names, dates and contents and open as before, and **Decompress** undoes it.

**Costs.** The Simulator compares what it costs to keep files that haven’t changed for six months to five years where they are, on another drive or in cloud storage, with prices that you type in. No files are moved.

**Insights.** The tools are in alphabetical order in every language.

**Speed.** The search for duplicates, hard links, compression and the search by owner use several threads. Their number adapts to the drive and the PC, as it does for scans.

**Languages.** Language files now have 1,138 entries. The new ones are in the sections `compress`, `costs`, `disk_atlas`, `duplicates`, `map` and `navigation`. No earlier key or English text has changed.

**Dependencies.** Regular expressions use the `regex` crate 1.13.2, which is written in Rust.

## 0.15.3

**Speed.** SpaceClarity now uses several processor cores at once to scan, map drives, measure app storage, compare folders during an installation, delete files permanently, and open, compare, search, sort and export large reports. The number of threads adapts to your PC while they work. It follows the processor, the kind of drive and what other programs are using, and falls on battery power, in battery saver and during the weekly check. A hard disk starts with one thread and gets more only if that is faster. The results are the same with any number. Files still go to the Recycle Bin one at a time, because Windows may ask about each one.

**Scanning.** Windows can give programs a shortened path for the temporary folder, such as `C:\Users\ALEXAN~1\AppData\Local\Temp`. On those accounts every scan ended as incomplete and the weekly check never finished. SpaceClarity now writes the path out in full. It does the same for an app registered with a shortened path, so the app’s folder is no longer offered as a leftover.

**Home and Make Room.** The window no longer freezes while a drive that is asleep or failing takes its time to answer. Home shows the drive’s free space as soon as it arrives.

**Setup.** Setup works when the temporary folder or a whole profile was moved to another drive and a junction left in its place. An old file that is still in use no longer makes a finished update fail or blocks the next one. After an update was interrupted, for example by a power cut, Setup puts the earlier files back and carries on instead of refusing to run, and the uninstaller deletes what was left behind. An unattended repair replaces a damaged program file even when Windows can’t read its version.

**Small windows and translations.** The scrollbar no longer touches or covers sizes in Cleanup, its confirmation, **Drive Usage** and Insights → Apps. Buttons, tabs, headings and hints that a small window cut off in French, Portuguese or Russian now show in full. French and Portuguese use the singular for one added, edited or removed file in Live Activity’s folder changes.

**Languages.** In translation files, `labels.added`, `labels.edited` and `labels.removed` are replaced by `labels.count_added`, `labels.count_added_one`, `labels.count_edited`, `labels.count_edited_one`, `labels.count_removed` and `labels.count_removed_one`. Language files now have 972 entries.

## 0.15.2

* Windows Setup creates a shared desktop shortcut automatically. Run the same version again to repair the program and Help, check installed files, restore shortcuts or remove SpaceClarity. Updates and repairs keep your settings, history and reports.
* **Check installed files** checks the contents and permissions of all 14 installed files, including the uninstaller.
* **Space Rewind** now shows a change that matches the chart when several scans finish in the same second. Selecting a folder opens its own history even if another folder has the same displayed name.
* **Reports** keeps the settings recovery file out of the report list. Command-line exports also reserve that filename, and comparison output keeps unusual folder names on one line.

## 0.15.1

**Counts.** A count of one now reads correctly wherever a number is followed by what it counts: **1 file** instead of **1 files** in the Disk Atlas, Insights → Apps, Reports and the cleanup results, **1 location** in Reports, **1 skipped** in the results and on the share card, and **≈ 1 day** in Forecast. Each language words a count as one phrase, so Russian no longer joins a number to the wrong form of its noun and shows **Файлов: 22** instead of **22 файлов**.

**Sizes.** A size just under the next unit is shown in that unit, for example **1.0 MiB** instead of **1024.0 KiB**.

**Longer translations.** Text that a longer translation used to cut off or cover now shows in full. The demo badge in the window header is hidden when it would run under the first button. In Cleanup, the **Your Call** badge fits its translation. In the Disk Atlas, **Scan Details** keeps the scanned drive visible beside **Drive Mapped**, **Biggest Files** moves below **Files in This Folder** or **Drive Usage** when both don’t fit on one line, and the note under **Biggest Files** continues on a second line. In Insights, the Simulator’s **Free Now** and **Projected** labels and the amounts in Regrowth and the other lists show in full. The Russian hint for an installation name and the Portuguese headline on Home’s Space Rewind button are shorter so they fit.

**Screenshots.** The `--shots` capture of Home with a short history names the system drive in the selected language.

**Languages.** In translation files, `labels.files`, `labels.locations`, `labels.location_selected`, `labels.locations_selected`, `labels.readings` and `labels.skipped` are replaced by `labels.count_file`, `labels.count_files`, `labels.count_location`, `labels.count_locations`, `labels.count_location_selected`, `labels.count_locations_selected`, `labels.count_readings`, `labels.count_skipped` and `labels.count_skipped_one`. Each is one phrase for a number and what it counts. The phrase for exactly one is written out with the number 1, and every other phrase keeps `{}` for the number. Language files now have 969 entries.

## 0.15.0

**Cleanup.** Stopping a cleanup now also stops a Recycle Bin removal that SpaceClarity is still preparing, and nothing is handed to Windows after you stop. If Windows has already started, SpaceClarity checks afterwards which items are really gone. A Recycle Bin item whose type Windows doesn’t report is marked **Unknown Type** and can be inspected but not selected. A Recycle Bin that can’t be read is listed as unavailable instead of disappearing from the results. Names found on disk, such as installers, downloads and app folders, appear exactly as written and are never translated, and a name with right-to-left or other control characters can’t rearrange the text around it. An installed app whose registered location uses a variable such as `%ProgramFiles%` is no longer offered as a leftover. Old installers show how long ago the file was added or changed on this PC instead of a download date.

**Background and command-line scans.** A weekly check or a `--scan-report` command that couldn’t find or check every location is reported as incomplete. It saves nothing and the weekly check tries again.

**Upgrading from earlier versions.** A file from 0.14.5 to 0.14.8 is deleted from its old folder only after SpaceClarity has verified its copy. An encrypted file and a file with alternate data streams stay where they are. Settings, history and installation comparisons move before the window opens. Reports, text copies and result cards follow one at a time while the notice bar shows progress, and other SpaceClarity windows can start meanwhile. A document in use is tried again twice in the same session, then at every later launch. Until your earlier settings can move, the preferences you change are kept separately and combined with them when they arrive. [Storage and privacy](REFERENCE.md#storage-and-privacy) has commands that list your old and new folders, each document left behind and why, and explains how to back up both.

**Settings and storage.** SpaceClarity never replaces a settings file it can’t read without asking first. Windows signed in to the same account in different sessions take turns saving, so a change in one never undoes a change in another. SpaceClarity uses the `AppData\Local\SpaceClarity` folder in your profile in every session, even if your Local AppData folder was moved, and any message about the folder names its full path.

**Disk Atlas and Space Rewind.** A folder that SpaceClarity could read in one map but not in the other no longer looks like a change in comparisons or in Space Rewind. A large saved map opens without freezing the window, and history changes are saved in the background.

**Install Tracker.** A history of 12 large sessions can be read back. If the saved history can’t be read, Install Tracker says so and reads it again later, instead of showing only the newest session.

**Insights → Apps.** An installed app whose registry entry Windows won’t open, or whose details can’t be read, is listed under **View Entries** instead of being skipped silently.

**Reports.** The document viewer stores each repeated name once and has a size limit. Text copies are written as they are produced, and one that would grow too large leaves no partial file behind.

**Languages.** A language file larger than 1 MiB is reported and skipped, and every other language still loads. In translation files, `ages.downloaded_day_ago` and `ages.downloaded_days_ago` become `ages.added_day_ago` and `ages.added_days_ago`, and `demo.example_game` is removed, because the demo’s Steam game now keeps its name like any other game.

**Setup.** Setup gives each installed file its own protected permissions, and checks that a reused folder protects what it passes on and lets standard users run the app. Only one Setup or uninstaller runs at a time, and each checks the registered installation again before changing anything. Setup replaces or removes only shortcuts it made that still open SpaceClarity. An update that is refused or fails leaves the earlier version’s `Data` folder as it was. If Windows no longer lists SpaceClarity but its program files are still in its folder, Setup replaces them as an update would and lists SpaceClarity again. If the uninstaller can’t remove a file, a shortcut, itself or its entry in **Settings → Apps**, it stops and says how to finish.

**Building and verification.** Packaging accepts only an application and setup helper from the same build, and checks both import tables of each for a Visual C++ runtime dependency. The release workflows compare their file lists in order and require the static runtime setting. The Windows verification guide runs from a fresh checkout and covers every change above.

**Dependencies.** serde_json, which only Slint’s build tools use, is updated to 1.0.157.

## 0.14.9

SpaceClarity and its setup helper no longer need the Visual C++ Redistributable, so installation, updates and removal work on a clean copy of Windows. If the helper cannot start, Setup says so and shows the Windows error code.

When an update or removal stops because the installation folder’s owner or permissions have changed, Setup explains what changed and that an administrator must undo it. The uninstaller says that SpaceClarity was not removed. [Storage and privacy](REFERENCE.md#storage-and-privacy) lists the commands that restore the folder.

Each Windows account now keeps its settings, history, reports, text copies and result cards in its own `%LOCALAPPDATA%\SpaceClarity` folder, which other accounts can’t open or claim. The first launch moves the account’s files from its folder in the installation’s `Data` folder. Setup no longer creates `Data`. If an earlier version created it, Setup stops accounts from adding folders there. Automatic reports keep saving when the settings file cannot be read, with the default limit of 50.

The Canadian French translation keeps colons, question marks and quotation marks on the same line as the preceding word.

## 0.14.8

Recycle Bin items start unchecked. Open the list to choose what to remove. Anything added after the scan stays unchecked and is marked **Added since the scan**.

Disk Atlas keeps folder totals and up to 1,000 of the largest files in an automatic report. Choose **Save Report** on the live map to keep the full list when it fits. **Settings → Automatic Reports** lets you limit the number of automatic saves. When the limit is reached, existing reports stay on disk. You can remove several reports together, including damaged reports that can no longer be opened.

Setup uses a native 64-bit helper to check the installation folder. Installation, repair and removal work without Windows PowerShell. Setup explains folder problems in the selected language. The application keeps using its own private account folder if another Windows account has already claimed the usual name.

## 0.14.7

SpaceClarity checks both the creation and modification dates before removing temporary files. Steam and Epic browser sessions stay unselected until you choose them. Scans allow other programs to save files in the folders being checked.

Saved Reports shows how much space your reports occupy. You can delete a saved report after confirming your choice. Space Rewind retains history changes made by overlapping standard and administrator windows.

Setup preserves additional translation files during reinstallation. You can choose whether to create a shared desktop shortcut.

## 0.14.6

SpaceClarity now saves settings, reports, history and exported cards in a separate folder for each Windows account under the installed application’s `Data` directory. Upgrades and uninstalls preserve saved data. The app checks the previous Desktop location for settings, history and scan reports when it starts using the new folder. [Storage and privacy](REFERENCE.md#storage-and-privacy) explains which files move and where to find them.

## 0.14.5

The Windows x64 installer installs SpaceClarity for all Windows accounts. In 0.14.5, settings, history and saved reports went into each account’s `Desktop\spaceclarity`.

SpaceClarity uses four Rust modules that match the [source layout](README.md#source-layout). Core handles scanning, cleanup and storage. ViewModels tracks the state of each screen. Controls draws the shared interface elements. MainWindow handles the desktop window, tray and confirmation prompts.

The Windows verifier now looks up the tests by their new module names. If the Recycle Bin cannot accept a large item and no confirmation is available, SpaceClarity leaves that item untouched.

## 0.14.4

The About card started with the version and licence link. The main window header already identified SpaceClarity, so removing the repeated icon and name shortened the card by 128 pixels. The dark theme used the same layout.

## 0.14.3

The About screen gained GNU’s red GPLv3 logo. The **GPL-3.0-only** text opens the offline licence. The image is decorative.

## 0.14.2

A new transparent AXON Next logo replaced the previous banner between the Rust and Slint credits.

## 0.14.1

The [offline translation tutorial](Languages/SpaceClarity-Translation-Guide.html) joined the editable files in the Languages folder. The Help guide links to it.

## 0.14.0

The desktop application and standalone report viewer began loading editable AXON Next language files at startup. Translators can change wording, add languages and inspect incomplete entries without rebuilding the app.

For earlier work, see the [0.13 series and previous changes](REFERENCE.md#what-changed-in-0134).
