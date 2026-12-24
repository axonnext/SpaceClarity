<h1 align="center">
  <img src="assets/spaceclarity-wordmark.svg" alt="SpaceClarity" width="448">
</h1>

<div align="center">

[![version 0.16.7](https://img.shields.io/badge/version-0.16.7-4c6ef5)](CHANGELOG.md)
[![Windows 10 and 11 x64](https://img.shields.io/badge/Windows-10%20%26%2011%20x64-3776ab)](docs/WINDOWS-VERIFICATION.md)
[![Rust 1.96 or newer](https://img.shields.io/badge/Rust-1.96%2B-dea584)](#build-from-source)
[![serde_axon 1.2.0](https://img.shields.io/badge/serde__axon-1.2.0-dea584)](https://crates.io/crates/serde_axon/1.2.0)
[![licence GPL-3.0-only](https://img.shields.io/badge/licence-GPL--3.0--only-blue)](LICENSE)

</div>

Last week you had plenty of room on your drive. Today there’s barely enough space for an update. You open File Explorer and find that your largest folder is still the one holding years of photographs. It was just as large last week. So where did the space go?

Sorting folders by size tells you which ones take up the most room today. To find out what changed, you need an earlier measurement of the same drive. A game update might have added several gigabytes overnight, or a browser cache might have been growing a little every day. Either could go unnoticed for weeks in a list sorted by size.

[Roomy](https://github.com/krezio/roomy), a disk cleanup utility by krezio, inspired some of SpaceClarity’s features. SpaceClarity was written independently in Rust. You can compare saved scans, see which folders grew and check how much of the space you recovered is still free a week later.

Sometimes the best answer is to leave the files alone. If you need room for a game, you might decide to move an older one to another drive. SpaceClarity lets you work out how much room that would leave on both drives before you move anything. If you do choose to clean up, you can review the proposed action for each item before confirming.

## About the project

SpaceClarity is a free, open-source disk space analyser and cleanup utility for 64-bit Windows 10 and 11. Its desktop interface is built with [Slint](https://slint.dev/). Settings, scan reports and editable translations use [AXON Next](https://github.com/axonnext/AXONNext).

Windows builds use an NSIS installer. See [Install on Windows](#install-on-windows) for downloads and setup. Linux development builds support the demo and report viewer. Live scanning and cleanup currently require Windows.

## Where the space went

Disk Atlas shows how a drive’s contents are divided among folders. You can follow a large folder down to its subfolders or inspect the files stored directly inside it. Comparing two saved maps of the same location helps narrow down what changed between scans.

[![Disk Atlas showing a 224.1 GiB drive map, folder sizes and the largest files in a demo session](docs/05-space-map.png)](docs/05-space-map.png)

*Disk Atlas with fictional data. [Browse all 57 screenshots](docs/SCREENSHOTS.md).*

The same scan has two more views. **File Types** shows how much of a folder is videos, pictures or game files, and **Treemap** draws every file as a block, so the largest ones stand out wherever they are.

| File Types | Treemap |
| --- | --- |
| [![File Types with a coloured ring, the size of each type and the biggest files](docs/05h-file-types.png)](docs/05h-file-types.png) | [![Treemap with every file on the drive as a shaded block in the colour of its type](docs/05j-treemap.png)](docs/05j-treemap.png) |

## How much space do you need?

Suppose you have 14 GiB free and want to install a 15 GiB game while keeping 2 GiB in reserve. **Make Room** works out that you need another 3 GiB. Protect the categories you want to keep, then choose **Suggest a Plan**. You can change the selection before you review it.

If you’d rather not delete anything, choose **Compress**. SpaceClarity finds games and programs that Windows can store in less space, and shows about how much each folder would free. Their files stay in place and open as before. **Duplicates** finds files that you have more than once.

| Plan a cleanup | See what changed |
| --- | --- |
| [![Make Room suggesting how to free another 3 GiB](docs/13-make-room.png)](docs/13-make-room.png) | [![Space Rewind showing a 30-day decline in free space and changes by folder](docs/12-space-rewind.png)](docs/12-space-rewind.png) |
| **Make Room** works backwards from your goal. | **Rewind** shows when space disappeared and which folders grew. |

| Compress games and programs | Find files you have twice |
| --- | --- |
| [![Compress showing how much space each folder would free with the chosen method](docs/13b-compress.png)](docs/13b-compress.png) | [![Duplicate files in groups, with a checkbox for each copy that can go](docs/20-duplicate-files.png)](docs/20-duplicate-files.png) |
| Choose between five methods. **Decompress** undoes it. | One copy of each file always stays. |

## Explore a drive or review a cleanup

* **Disk Atlas** maps a drive, ranks the largest files and lists anything the scan couldn’t read. [Search](docs/05i-search.png) finds files and folders by name, type, owner and size. [Drive Usage](docs/05g-drive-usage.png) explains why the file sizes you see can differ from the space Windows reports as used.
* **Scan My PC** checks specific locations such as caches, temporary folders, Downloads and the Recycle Bin. Expand a category to inspect individual items. Scanning alone never deletes files.
* **Review Cleanup** lists what will be permanently deleted, sent to the Recycle Bin or handed over to another application. After cleanup, [View Skipped Items](docs/07b-skipped-items.png) explains what stayed behind and why.

> [!IMPORTANT]
> **Recycle Bin** starts unchecked. Expand the list and select only what you want to delete permanently. New items stay unchecked when the list refreshes. Stopping cleanup cannot undo actions already completed.

| Choose individual items | Review the proposed actions |
| --- | --- |
| [![Expanded Recycle Bin with a checkbox for each item](docs/03b-recycle-bin.png)](docs/03b-recycle-bin.png) | [![Confirmation showing paths, sizes and cleanup actions in a simulated session](docs/04b-confirm.png)](docs/04b-confirm.png) |

## Follow changes over time

The nine [Insights tools](INSIGHTS.md) use scan results, recorded drive readings and the scenarios you enter.

| Question | Open in Insights |
| --- | --- |
| Which folders belong to an application or Steam game? | [Apps](docs/17-app-footprint.png) |
| Which files do I have more than once? | [Duplicates](docs/20-duplicate-files.png) |
| When might this drive run out of space? | [Forecast](docs/16-forecast.png) |
| What changed while an installer was running? | [Installs](docs/18-installation-tracker.png) |
| Which processes are writing data right now? | [Live Activity](docs/19-live-monitor.png) |
| How much do I need to clear for an installation? | [Make Room](docs/13-make-room.png) |
| How much of the space I cleared has filled up again? | [Regrowth](docs/15-regrowth.png) |
| When did the drive start filling up? | [Rewind](docs/12-space-rewind.png) |
| Would moving files to another drive leave enough room on both? | [Simulator](docs/14-simulator.png) |
| What does it cost to keep files I rarely use? | [Simulator → Costs](docs/14b-storage-costs.png) |

## Install on Windows

Look for `SpaceClarity-0.16.7-Windows-x64-Setup.exe` under **Assets** on the [Releases page](https://github.com/axonnext/SpaceClarity/releases). If a release has yet to be published, signed-in testers can download `spaceclarity-windows-x64-setup` under **Artifacts** on a successful [Windows workflow run](https://github.com/axonnext/SpaceClarity/actions/workflows/windows.yml). Extract the workflow download and run the setup executable inside. Ordinary workflow builds are unsigned.

Run Setup and approve the Windows administrator prompt. Setup checks the computer, shows what will change and installs SpaceClarity for all accounts in `%ProgramFiles%\SpaceClarity`. It creates a shared desktop shortcut and adds SpaceClarity, Help and the uninstaller to the Start menu. Select **Open SpaceClarity** on the last page to start the app straight away. The box starts unchecked.

Run the installer for the same version again to open **Maintenance**.

* **Repair program and Help** replaces missing or changed files, refreshes the uninstaller and restores shortcuts.
* **Check installed files** compares all 14 installed files, including the uninstaller, with this package and checks their permissions. You can copy the results without changing any installed files.
* **Restore shortcuts only** checks the installation before recreating the desktop and Start menu links.
* **Remove SpaceClarity** removes the program and its shortcuts. You can also uninstall from **Settings → Apps**.

Updates keep your existing installation folder and restore missing shortcuts. Setup leaves a shortcut pointing to another program alone. Your settings, history, saved reports and added languages survive updates, repairs and removal.

If the uninstaller can’t remove one of its files, a shortcut it made or itself, it stops and names the item. SpaceClarity then stays in **Settings → Apps**: close the program that uses the item and uninstall again. If only the entry in **Settings → Apps** can’t be removed, the uninstaller says so. Run Setup to restore the entry, then uninstall again. Added languages and an old `Data` folder stay in the program folder on purpose, and the uninstaller doesn’t report them.

If an update is interrupted, for example by a power cut, run Setup again. It puts the earlier files back and then installs its own version.

If the program files are still in `%ProgramFiles%\SpaceClarity` but Windows no longer lists SpaceClarity in **Settings → Apps**, run Setup again to repair the files and restore the entry. During recovery, Setup stops if it finds unrelated items alongside the program files, apart from the `Data` and `Languages` folders.

Only one SpaceClarity Setup or uninstaller can run on a PC at a time, in any session. A second one says so and closes without changing anything. Just before changing any file, Setup and the uninstaller read the registered installation again. If something else installed, updated or removed SpaceClarity while the window was open, they stop without changing anything.

To explore the app with fictional files and simulated cleanup, open PowerShell in the application folder and run

```powershell
.\spaceclarity.exe --demo
```

Choose **Scan My PC**, wait for **Scan Complete**, then select **View Results**. Open **Insights → Make Room** to try the 15 GiB game example. You can also open the bundled report directly with `.\spaceclarity.exe --sample-report`.

## Storage and privacy

SpaceClarity saves settings, history and reports in each Windows account’s own folder, `%USERPROFILE%\AppData\Local\SpaceClarity`. Paste that into the Explorer address bar to open yours. It’s usually the same folder as `%LOCALAPPDATA%\SpaceClarity`. If the account’s Local AppData folder was moved elsewhere, SpaceClarity still uses the folder in the profile, in every session, so an account’s documents are never split between two places. Only your account and Windows itself can open it, and uninstalling SpaceClarity leaves it in place. SpaceClarity reads and writes AXON Next files with [serde_axon](https://crates.io/crates/serde_axon/1.2.0). The **Report Saved** message shows the path in use.

Open **Reports → Saved Reports** to see how much space the reports use. Select one or more reports, check their names and confirm to delete them permanently. Open a saved report and select **Choose Baseline** to compare it with an earlier scan of the same location.

Automatic Disk Atlas reports keep folder totals and up to 1,000 of the largest files. For the full file list, choose **Save Report** on the live map. SpaceClarity saves a summary if the list would put the report over 512 MiB. Automatic saves pause at 50 reports or 1 GiB. You can change the count in **Settings → Automatic Reports**. SpaceClarity keeps existing reports until you choose to delete them.

If you used the 0.14.5 test build, SpaceClarity looks in the current account’s old `Desktop\spaceclarity` folder. It moves valid settings, history and AXON Next scan reports after verifying the copy. Text and PNG exports stay there and can be copied separately.

If you used 0.14.6, 0.14.7 or 0.14.8, each account’s first launch moves every file from its old folder in the installation’s `Data` folder, then removes the emptied folder. The old folder is `Data\<SID>`, named with your account’s security identifier, or `Data\<SID>-` followed by 32 hexadecimal digits if 0.14.8 recorded that folder for your account. SpaceClarity uses an old folder only if your account owns it and only your account and Windows can open it.

Settings, history and installation comparisons move before the window opens. Reports, text copies and result cards follow one at a time while the notice bar shows progress, and other SpaceClarity windows can start meanwhile. SpaceClarity verifies each copy before deleting the original. If the new folder already has a file with the same name, SpaceClarity deletes the old copy only when the two are identical. A different file stays in the old folder. A file another program holds open is tried twice more, 5 seconds apart, and then at every later launch. A file larger than 512 MiB, an encrypted file, a file with alternate data streams, a linked file, a file another account owns and a subfolder also stay. SpaceClarity copies only a file’s main contents, so it never moves a file that holds anything else. SpaceClarity then says that some documents remain. [Storage and privacy](REFERENCE.md#storage-and-privacy) has commands that list your actual old and new folders, each document that remains and why.

To back up, fully exit SpaceClarity and copy `%USERPROFILE%\AppData\Local\SpaceClarity`. While any old folder still holds documents, copy that folder as well. Keep both backups until you’ve opened SpaceClarity and checked your settings, history and reports.

Reports can contain personal file and folder names. To share cleanup totals without exposing those paths, use the [PNG result card](docs/08-share-card.png). See [Storage and privacy](REFERENCE.md#storage-and-privacy) for file locations, permissions and naming conventions.

## Translations

The [Languages](Languages) folder contains editable AXON Next files for English, Canadian French, Brazilian Portuguese, Russian, Simplified Chinese and Vietnamese. You can add a language without recompiling.

Start with [English](Languages/en.axn2) and follow the [translation guide](docs/TRANSLATING.md). Restart SpaceClarity and select the progress line under **Settings → Application → Language** to find missing entries or incorrect placeholders.

## Source layout

```text
src/SpaceClarity/
  Core/         Scanning, cleanup, Steam libraries, file safety checks and reports
  ViewModels/   Screen state, selections, background jobs and user actions
  Controls/     Shared buttons, fields, labels, progress bar, spinner, icons and logos
  MainWindow/   Slint window, page layouts, event loop, tray and prompts
  main.rs       Application entry point and command-line options
installer/      NSIS installer and Windows packaging script
```

[main.rs](src/SpaceClarity/main.rs) declares four Rust modules, one for each folder. The [view models](src/SpaceClarity/ViewModels/mod.rs) keep track of your selections. The [core](src/SpaceClarity/Core/mod.rs) checks each file again before cleanup. If a file is too large for the Recycle Bin, the [main window](src/SpaceClarity/MainWindow/mod.rs) asks whether to delete it permanently. Without an explicit yes, the file stays where it is. The [controls](src/SpaceClarity/Controls/mod.rs) draw the progress indicator and the result card.

## Build from source

SpaceClarity uses Rust 2024 and [Slint](https://slint.dev/). On 64-bit Windows, install stable Rust 1.96 or newer with the MSVC toolchain, the Visual Studio C++ build tools and the Windows SDK. Run these commands in PowerShell from the repository root.

```powershell
cargo test --locked --all-targets
cargo build --release --locked
```

The repository’s `.cargo/config.toml` links the C runtime statically, so SpaceClarity runs on Windows without the Visual C++ Redistributable. A Cargo build looks for language files in a `Languages` folder beside the executable. Cargo doesn’t create that folder, so the build shows English only. The build keeps settings, history and reports in the same `%USERPROFILE%\AppData\Local\SpaceClarity` folder as the installed app. Run development builds in a disposable standard Windows account, so they can’t change the installed app’s preferences, history or reports. For a full Windows test, build and run Setup. Launch the installed copy from Start.

To build the installer from a clean checkout, use PowerShell 7 and install 7-Zip in its default location. Run the following from the repository root, in one window. The first line gives this build an identity, which the application and the setup helper both record. The packaging script reads it from both files without running them, so it never packages a file left from an earlier or failed build. `prepare-nsis.ps1` downloads and verifies the pinned NSIS compiler and its 64-bit resources. When Debian’s main archive no longer has the resource package, it uses the permanent copy on `snapshot.debian.org`. `build.ps1` builds the Rust helper and packages the release.

```powershell
$env:SPACECLARITY_BUILD_ID = "local-$(Get-Date -Format yyyyMMdd-HHmmss)"
cargo build --release --locked
$compiler = ./.github/workflows/prepare-nsis.ps1
./installer/build.ps1 -CompilerPath $compiler
```

If NSIS 3.12 or later is already on your PATH with the amd64 Unicode stubs and plug-ins, run `./installer/build.ps1` directly. Setup requires the native x64 target.

The setup executable is written to `target\installer\SpaceClarity-0.16.7-Windows-x64-Setup.exe`.

## Guides and contributions

* [Screenshot gallery](docs/SCREENSHOTS.md) · [Command-line reference](REFERENCE.md#command-line) · [Windows checks](docs/WINDOWS-VERIFICATION.md)
* [Contributing](CONTRIBUTING.md) · [Version history](CHANGELOG.md) · [Build and signing notes](packaging/SIGNING.md)

The [illustrated help file](SpaceClarity-Help.html) opens in a web browser and works offline.

## Licence

SpaceClarity is free software under the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`).
