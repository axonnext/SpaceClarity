# Translating SpaceClarity

[Project overview](../README.md) · [Language files](../Languages) · [Illustrated offline tutorial](../Languages/SpaceClarity-Translation-Guide.html)

You can translate a single button and see the result on the next launch. The application reads the installed `Languages` folder, normally at `%ProgramFiles%\SpaceClarity\Languages`. Edit a working copy outside Program Files. Copy it into the installed Languages folder with administrator permission when you are ready to test. Keep your working copy as a backup for upgrades. If you are building SpaceClarity from source, follow [Build from source](../README.md#build-from-source) and run Setup before testing translations on Windows. Setup installs the six dictionaries in the `Languages` folder that every account on the PC shares. A Cargo build has no `Languages` folder beside it, so it shows English only. Language files are separate from account data. Each account’s settings, history and reports stay in its own `%USERPROFILE%\AppData\Local\SpaceClarity` folder, which SpaceClarity creates at the account’s first launch and Setup never changes. Copy your updated dictionary into the installed `Languages` folder, then fully exit and reopen the installed application.

## Try a German translation

In a test copy, open `Languages` and create `de.axn2` with the following contents. If you already have a German translation, keep it and use another copy for this exercise.

```text
axondoc{
  language: {
    code: "de"
    name: "Deutsch"
    translator: ""
    same_as_english: ["common.details"]
  }

  navigation: {
    home: "Startseite"
    reports: "Berichte"
  }

  home: {
    scan_my_pc: "PC durchsuchen"
    make_room: "Platz schaffen"
    headline: "Mehr Platz auf dem PC"
  }

  common: {
    details: "Details"
  }

  rewind: {
    readings: "{} Messungen"
  }
}
```

Save as UTF-8 without a byte order mark. Check that the filename ends with `.axn2` rather than `.axn2.txt`. Exit the app from the tray, close report windows and start the app again. Choose **Settings → Application → Language → Deutsch**. The Home button should now read **PC durchsuchen**. Untranslated labels still appear in English.

## Translate the remaining entries

Copy [en.axn2](../Languages/en.axn2) to a working folder. Update the language code and name, transfer your translated entries and replace your test file with the expanded version. Keep one file for each language code.

* Translate the text between quotation marks. Keep the section names and keys unchanged.
* Preserve every `{}` placeholder. SpaceClarity fills it in when it displays a count, path or other value.
* Entries under `labels` whose keys start with `count_` are whole phrases for a number and what it counts. The phrase for exactly one, such as `count_file`, is written out with the number 1 and has no placeholder. Word the other phrase so it fits any number. The Russian file uses `"Файлов: {}"`. The same goes for `disk_atlas.one_folder` and `disk_atlas.folder_count`. `costs.summary_one` also has placeholders for the drive, the time and the size, in the same order as in English.
* When a translation intentionally matches English, list its full key in `same_as_english`. The example uses `common.details` because German also uses “Details.”
* Save your changes and restart the app. Select the progress line under the language menu to open **Translation Details**. Check each listed key, then read the translated screens for meaning and fit.

For an unusable entry, SpaceClarity checks the editable English file and then its built-in English text. A complete progress count cannot catch a mistranslation.

A language file can be up to 1 MiB. Each bundled file is under 100 KiB. SpaceClarity skips a larger file without reading it in full, lists it under **Translation Details** as too large and loads every other language as usual.

## Including a language in a release

A translator can test a new language locally without a rebuild. To ship it with the Windows installer, add it to the repository’s [Languages folder](../Languages) and to `ResourceFiles` in [SpaceClarity.nsi](../installer/SpaceClarity.nsi), the list that Setup installs and the uninstaller removes. Add the file name to these lists too:

* `BUILT_IN` in [setup_guard.rs](../installer/setup_guard.rs), so that installing into a folder kept after removal never overwrites a user’s own file with that name, and Setup replaces the file in a copy that Windows no longer lists;
* `$languageFiles` in [windows.yml](../.github/workflows/windows.yml), [sign-windows.yml](../.github/workflows/sign-windows.yml), [extract-installer-payload.ps1](../.github/workflows/extract-installer-payload.ps1), [verify-release.ps1](../.github/workflows/verify-release.ps1) and [check-release-inputs.ps1](../tests/check-release-inputs.ps1);
* `$assets` in [test-installer.ps1](../.github/workflows/test-installer.ps1).

The Windows workflow compares every list with `ResourceFiles`, in the same order, and stops if one differs. No list states a number of languages, so nothing else needs counting.

The unit tests read the bundled dictionaries from `ResourceFiles` too, through `build.rs`, so they cover a new language without a code change. Each bundled dictionary must load without problems, provide every key with the same `{}` placeholders as English and appear in the language menu. Canadian French comes first after English, and the other languages follow by name. One test lists the expected menu order, so add the new language code there. The tests also load a seventh, made-up language alongside the bundled ones, and check that a language file larger than 1 MiB is reported and skipped while the others still load. Run `cargo test` before submitting.

For the illustrated walkthrough, open `Languages\SpaceClarity-Translation-Guide.html` in your browser after downloading the project. The page includes the German practice file and works offline.
