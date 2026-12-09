# SpaceClarity changes

[Project overview](README.md) · [Detailed version history](REFERENCE.md#version-numbering) · [Verification notes](REFERENCE.md#verification)

These notes cover the 0.14 development series. Recorded versions describe the project’s history and do not imply that a signed installer or release is available.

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
