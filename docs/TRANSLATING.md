# Translating SpaceClarity

[Project overview](../README.md) · [Language files](../Languages) · [Illustrated offline tutorial](../Languages/SpaceClarity-Translation-Guide.html)

You can translate a single button and see the result on the next launch. The application reads the installed `Languages` folder, normally at `%ProgramFiles%\SpaceClarity\Languages`. Edit a working copy outside Program Files. Copy it into the installed Languages folder with administrator permission when you are ready to test. Keep your working copy as a backup for upgrades. If you are building SpaceClarity from source, follow [Build from source](../README.md#build-from-source) and run Setup before testing translations on Windows. Setup installs the eleven dictionaries in the `Languages` folder that every account on the PC shares. A Cargo build has no `Languages` folder beside it, so it shows English only. Language files are separate from account data. Each account’s settings, history and reports stay in its own `%USERPROFILE%\AppData\Local\SpaceClarity` folder, which SpaceClarity creates at the account’s first launch and Setup never changes. Copy your updated dictionary into the installed `Languages` folder, then fully exit and reopen the installed application.

## Try a Dutch translation

In a test copy, open `Languages` and create `nl.axn2` with the following contents. If you already have a Dutch translation, keep it and use another copy for this exercise.

```text
axondoc{
  language: {
    code: "nl"
    name: "Nederlands"
    translator: ""
    same_as_english: ["common.details"]
  }

  navigation: {
    home: "Startpagina"
    reports: "Rapporten"
  }

  home: {
    scan_my_pc: "Mijn pc scannen"
    make_room: "Ruimte vrijmaken"
    headline: "Meer ruimte op uw pc"
  }

  common: {
    details: "Details"
  }

  rewind: {
    readings: "{} metingen"
  }
}
```

Save as UTF-8 without a byte order mark. Check that the filename ends with `.axn2` rather than `.axn2.txt`. Exit the app from the tray, close report windows and start the app again. Choose **Settings → Application → Language → Nederlands**. The Home button should now read **Mijn pc scannen**. Untranslated labels still appear in English.

The practice file supplies 7 of the 1,381 required entries in SpaceClarity 0.50.7. That leaves 1,374 entries. The percentage still reads 0% because the app rounds down.

## Updating a translation for 0.50.7

The eleven bundled dictionaries now contain 1,381 entries each, 81 more than in 0.50.0 and 236 more than in 0.19.2. Compare your file with [en.axn2](../Languages/en.axn2) and open **Translation Details** to find missing keys.

* In `categories`, `cleanup` and `settings`, check Project Build Files, Developer Caches, AI Models, Your Rules and Excluded Folders. Preserve literal folder names, patterns such as `*.bak`, the `*` and `?` wildcards and the MiB unit.
* In `disk_atlas`, check the texts for moving files and folders to the Recycle Bin. A hard link is one of several names for the same file.
* In `map`, use short names for the categories of the treemap. They are headings in large boxes, in capital letters. `{}` stands for a percentage.
* In `compare`, an older scan is compared with a newer one of the same drive or folder. Check that Grew and Shrank go well with an amount such as +5 GiB.
* In `system`, use the names that Windows itself has for its entries in the right-click menu, such as Give Access To, and for the parts of the list of startup items, such as Task Scheduler.
* In `reports`, check that Cleanup History distinguishes a command-line cleanup from a desktop cleanup. Keep terminal switches such as `--clean --preview` unchanged.
* In `navigation`, `health` and `rewind`, check the Drive Health tabs, the SMART status with its reasons, and the folder controls under What Changed? A sector is a small part of a hard disk. Keep SSD endurance estimates distinct from free-space forecasts.
* In `apps` and `duplicates`, distinguish uninstalling apps from recycling their leftovers and distinguish a symbolic link from a hard link. Identical folders have the same files in them. Check the confirmation screens before testing any action with real files.

## Translate the remaining entries

Copy [en.axn2](../Languages/en.axn2) to a working folder. Update the language code and name, transfer your translated entries and replace your test file with the expanded version. Keep one file for each language code.

* Translate the text between quotation marks. Keep the section names and keys unchanged.
* Preserve every `{}` placeholder. SpaceClarity fills it in when it displays a count, path or other value.
* Entries under `labels` whose keys start with `count_` are whole phrases for a number and what it counts. The phrase for exactly one, such as `count_file`, is written out with the number 1 and has no placeholder. Word the other phrase so it fits any number. The Russian file uses `"Файлов: {}"`. The same goes for `disk_atlas.one_folder` and `disk_atlas.folder_count`. `costs.summary_one` also has placeholders for the drive, the time and the size, in the same order as in English.
* When a translation intentionally matches English, list its full key in `same_as_english`. The example uses `common.details` because Dutch also uses “Details.”
* Save your changes and restart the app. Select the progress line under the language menu to open **Translation Details**. Check each listed key, then read the translated screens for meaning and fit.

For an unusable entry, SpaceClarity checks the editable English file and then its built-in English text. A complete progress count cannot catch a mistranslation.

A language file can be up to 1 MiB. Each bundled file is under 120 KiB. SpaceClarity skips a larger file without reading it in full, lists it under **Translation Details** as too large and loads every other language as usual.

## Including a language in a release

A translator can test a new language locally without a rebuild. To ship it with the Windows installer, add it to the repository’s [Languages folder](../Languages) and to `ResourceFiles` in [SpaceClarity.nsi](../installer/SpaceClarity.nsi), the list that Setup installs and the uninstaller removes. Add the file name to these lists too:

* `BUILT_IN` in [setup_guard.rs](../installer/setup_guard.rs), so that installing into a folder kept after removal never overwrites a user’s own file with that name, and Setup replaces the file in a copy that Windows no longer lists;
* `$languageFiles` in [windows.yml](../.github/workflows/windows.yml), [sign-windows.yml](../.github/workflows/sign-windows.yml), [extract-installer-payload.ps1](../.github/workflows/extract-installer-payload.ps1), [verify-release.ps1](../.github/workflows/verify-release.ps1) and [check-release-inputs.ps1](../tests/check-release-inputs.ps1);
* `FILES` in [maintenance.rs](../installer/maintenance.rs), which checks and replaces the installed files;
* `$assets` in [test-installer.ps1](../.github/workflows/test-installer.ps1).

The Windows workflow compares the lists in the scripts with `ResourceFiles`, in the same order, and stops if one differs. Also add one to the number of files that [build.ps1](../installer/build.ps1) expects. For a language that needs its own characters, see `font` in [localise.rs](../src/SpaceClarity/Core/localise.rs) and the fonts of the result card in [card.rs](../src/SpaceClarity/Controls/card.rs).

The unit tests read the bundled dictionaries from `ResourceFiles` too, through `build.rs`, so they cover a new language without a code change. Each bundled dictionary must load without problems, provide every key with the same `{}` placeholders as English and appear in the language menu. Canadian French comes first after English, and the other languages follow by name. One test lists the expected menu order, so add the new language code there. The tests also load a made-up language alongside the bundled ones, and check that a language file larger than 1 MiB is reported and skipped while the others still load. Run `cargo test` before submitting.

For the illustrated walkthrough, open `Languages\SpaceClarity-Translation-Guide.html` in your browser after downloading the project. The page includes the Dutch practice file and works offline.
