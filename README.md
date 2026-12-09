<h1 align="center">
  <img src="assets/spaceclarity-wordmark.svg" alt="SpaceClarity" width="448">
</h1>

<div align="center">

[![version 0.14.5](https://img.shields.io/badge/version-0.14.5-4c6ef5)](CHANGELOG.md)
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

Version 0.14.5 is an unsigned test build. The Windows executables were cross-compiled and still need testing on Windows. Linux development builds support the demo and report viewer. Live scanning and cleanup currently require Windows.

## Where the space went

Disk Atlas shows how a drive’s contents are divided among folders. You can follow a large folder down to its subfolders or inspect the files stored directly inside it. Comparing two saved maps of the same location helps narrow down what changed between scans.

[![Disk Atlas showing a 224.1 GiB drive map, folder sizes and the largest files in a demo session](docs/05-space-map.png)](docs/05-space-map.png)

*Disk Atlas with fictional data. [Browse all 45 screenshots](docs/SCREENSHOTS.md).*

## How much space do you need?

Suppose you have 14 GiB free and want to install a 15 GiB game while keeping 2 GiB in reserve. **Make Room** works out that you need another 3 GiB. Protect the categories you want to keep, then choose **Suggest a Plan**. You can change the selection before you review it.

| Plan a cleanup | See what changed |
| --- | --- |
| [![Make Room suggesting how to free another 3 GiB](docs/13-make-room.png)](docs/13-make-room.png) | [![Space Rewind showing a 30-day decline in free space and changes by folder](docs/12-space-rewind.png)](docs/12-space-rewind.png) |
| **Make Room** works backwards from your goal. | **Rewind** shows when space disappeared and which folders grew. |

## Explore a drive or review a cleanup

* **Disk Atlas** maps a drive, ranks the largest files and lists anything the scan couldn’t read. [Drive Usage](docs/05g-drive-usage.png) explains why the file sizes you see can differ from the space Windows reports as used.
* **Scan My PC** checks specific locations such as caches, temporary folders, Downloads and the Recycle Bin. Expand a category to inspect individual items. Scanning alone never deletes files.
* **Review Cleanup** lists what will be permanently deleted, sent to the Recycle Bin or handed over to another application. After cleanup, [View Skipped Items](docs/07b-skipped-items.png) explains what stayed behind and why.

> [!IMPORTANT]
> Recycle Bin items start selected in a standard-user scan. Expand **Recycle Bin** and untick anything you want to keep. Confirming cleanup permanently deletes the selected bin items. Stopping a cleanup cannot undo completed actions.

| Choose individual items | Review the proposed actions |
| --- | --- |
| [![Expanded Recycle Bin with a checkbox for each item](docs/03b-recycle-bin.png)](docs/03b-recycle-bin.png) | [![Confirmation showing paths, sizes and cleanup actions in a simulated session](docs/04b-confirm.png)](docs/04b-confirm.png) |

## Follow changes over time

The eight [Insights tools](INSIGHTS.md) use scan results, recorded drive readings and the scenarios you enter.

| Question | Open in Insights |
| --- | --- |
| When did the drive start filling up? | [Rewind](docs/12-space-rewind.png) |
| How much do I need to clear for an installation? | [Make Room](docs/13-make-room.png) |
| Would moving files to another drive leave enough room on both? | [Simulator](docs/14-simulator.png) |
| How much of the space I cleared has filled up again? | [Regrowth](docs/15-regrowth.png) |
| When might this drive run out of space? | [Forecast](docs/16-forecast.png) |
| Which folders belong to an application or Steam game? | [Apps](docs/17-app-footprint.png) |
| What changed while an installer was running? | [Installs](docs/18-installation-tracker.png) |
| Which processes are writing data right now? | [Live Activity](docs/19-live-monitor.png) |

## Try SpaceClarity

The portable ZIP includes the Windows executable. If you downloaded the source alone, follow the [build instructions](#build-from-source).

If you already have the portable Windows package, extract the entire ZIP into a writable folder you trust. Keep the files together and run `spaceclarity.exe` as a standard user. No installer is required.

To explore the app with fictional files and simulated cleanup, open PowerShell in the application folder and run

```powershell
.\spaceclarity.exe --demo
```

Choose **Scan My PC**, wait for **Scan Complete**, then select **View Results**. Open **Insights → Make Room** to try the 15 GiB game example. You can also open the bundled report directly with `.\spaceclarity.exe --sample-report`.

## Storage and privacy

SpaceClarity saves settings, history and reports beside the executable or in its `Data` subfolder. It reads and writes AXON Next files with [serde_axon](https://crates.io/crates/serde_axon/1.2.0). Open a saved report and select **Choose Baseline** to compare it with an earlier scan of the same location.

Reports can contain personal file and folder names. To share cleanup totals without exposing those paths, use the [PNG result card](docs/08-share-card.png). See [Storage and privacy](REFERENCE.md#storage-and-privacy) for file locations, permissions and naming conventions.

## Translations

The [Languages](Languages) folder contains editable AXON Next files for English, Canadian French, Brazilian Portuguese, Russian, Simplified Chinese and Vietnamese. You can add a language without recompiling.

Start with [English](Languages/en.axn2) and follow the [translation guide](docs/TRANSLATING.md). Restart SpaceClarity and select the progress line under **Settings → Application → Language** to find missing entries or incorrect placeholders.

## Source layout

```text
src/SpaceClarity/
  Core/         Scanning, cleanup, Steam libraries, file safety checks and reports
  ViewModels/   Screen state, selections, background jobs and user actions
  Controls/     Shared buttons, labels, progress bar, spinner, icons and logo
  MainWindow/   Slint window, page layouts, event loop, tray and prompts
  main.rs       Application entry point and command-line options
```

[main.rs](src/SpaceClarity/main.rs) declares four Rust modules, one for each folder. The [view models](src/SpaceClarity/ViewModels/mod.rs) keep track of your selections. The [core](src/SpaceClarity/Core/mod.rs) checks each file again before cleanup. If a file is too large for the Recycle Bin, the [main window](src/SpaceClarity/MainWindow/mod.rs) asks whether to delete it permanently. Without an explicit yes, the file stays where it is. The [controls](src/SpaceClarity/Controls/mod.rs) draw the progress indicator and the result card.

## Build from source

SpaceClarity uses Rust 2024 and [Slint](https://slint.dev/). On 64-bit Windows, install stable Rust 1.96 or newer with the MSVC toolchain, the Visual Studio C++ build tools and the Windows SDK. Run these commands in PowerShell from the repository root.

```powershell
cargo test --locked --all-targets
cargo build --release --locked
```

Copy the portable files beside the executable, then launch the demo.

```powershell
$out = ".\target\release"
Copy-Item -Path .\Languages -Destination $out -Recurse -Force
Copy-Item -Path .\SpaceClarity-Help.html, .\demo-sample_report.axn2, .\ThirdParty.txt, .\LICENSE, .\GPLv3.html -Destination $out
& "$out\spaceclarity.exe" --demo
```

## Guides and contributions

* [Screenshot gallery](docs/SCREENSHOTS.md) · [Command-line reference](REFERENCE.md#command-line) · [Windows checks](docs/WINDOWS-VERIFICATION.md)
* [Contributing](CONTRIBUTING.md) · [Version history](CHANGELOG.md) · [Build and signing notes](packaging/SIGNING.md)

The [illustrated help file](SpaceClarity-Help.html) opens in a web browser and works offline.

## Licence

SpaceClarity is free software under the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`).
