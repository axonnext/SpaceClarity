# Translating SpaceClarity

[Project overview](../README.md) · [Language files](../Languages) · [Illustrated offline tutorial](../Languages/SpaceClarity-Translation-Guide.html)

You can translate a single button and see the result on the next launch. The application reads the `Languages` folder beside the executable. If you built SpaceClarity from source, that folder is normally `target\release\Languages`. A change to the copy in the repository only appears after you copy the updated file beside the running application.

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
* When a translation intentionally matches English, list its full key in `same_as_english`. The example uses `common.details` because German also uses “Details.”
* Save your changes and restart the app. Select the progress line under the language menu to open **Translation Details**. Check each listed key, then read the translated screens for meaning and fit.

For an unusable entry, SpaceClarity checks the editable English file and then its built-in English text. A complete progress count cannot catch a mistranslation.

## Including a language in a release

A translator can test a new language locally without a rebuild. To include it in every portable package, add the file to the repository’s [Languages folder](../Languages) and update the file lists in the [build workflow](../.github/workflows/windows.yml), [signing workflow](../.github/workflows/sign-windows.yml), [release verifier](../.github/workflows/verify-release.ps1) and [release input tests](../tests/check-release-inputs.ps1). Keep the expected file counts and [signing notes](../packaging/SIGNING.md) in step.

For the illustrated walkthrough, open `Languages\SpaceClarity-Translation-Guide.html` in your browser after downloading the project. The page includes the German practice file and works offline.
