# SpaceClarity changes

[Project overview](README.md) · [Detailed version history](REFERENCE.md#version-numbering) · [Verification notes](REFERENCE.md#verification)

These notes cover the 0.14 development series. Recorded versions describe the project’s history and do not imply that a signed installer or release is available.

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

The [About card](docs/11-about.png) now starts with the version and licence link. The main window header already identifies SpaceClarity, so removing the repeated icon and name shortened the card by 128 pixels. The [dark theme](docs/11-about-dark.png) uses the same layout.

## 0.14.3

The About screen gained GNU’s red GPLv3 logo. The **GPL-3.0-only** text opens the offline licence. The image is decorative.

## 0.14.2

A new transparent [AXON Next logo](assets/axon-next.png) replaced the previous banner between the Rust and Slint credits.

## 0.14.1

The [offline translation tutorial](Languages/SpaceClarity-Translation-Guide.html) joined the editable files in the Languages folder. The Help guide links to it.

## 0.14.0

The desktop application and standalone report viewer began loading editable AXON Next language files at startup. Translators can change wording, add languages and inspect incomplete entries without rebuilding the app.

For earlier work, see the [0.13 series and previous changes](REFERENCE.md#what-changed-in-0134).
