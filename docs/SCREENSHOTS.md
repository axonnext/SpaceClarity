# SpaceClarity screenshots

[Project overview](../README.md) · [Using Insights](../INSIGHTS.md) · [Translate SpaceClarity](TRANSLATING.md)

These 79 images use fictional data from the demo. Select any screenshot to open the full-size PNG.

[Home and scanning](#home-and-scanning) · [Cleanup](#cleanup) · [Disk Atlas](#disk-atlas) · [Reports](#reports) · [Planning and history](#planning-and-history) · [Duplicates](#duplicates) · [Applications and activity](#applications-and-activity) · [System](#system) · [Settings and About](#settings-and-about)

## Home and scanning

Start a scan, watch the 16 categories finish in two columns of eight and review the totals before opening the results.

| Home | Drive history |
| --- | --- |
| [![Home shows 14 GiB free on the system drive and a second drive labelled Games.](01-home.png)](01-home.png) | [![Home shows 346.8 GiB free, with 3.5 GiB less free across three readings.](01b-home-history.png)](01b-home-history.png) |

| Scan in progress | Scan Complete |
| --- | --- |
| [![Scan in progress with completed categories and the current check highlighted.](02-scanning.png)](02-scanning.png) | [![Scan Complete shows final totals and a View Results button.](02b-scan-complete.png)](02b-scan-complete.png) |

[![A partial scan identifies unavailable locations. Its results are excluded from saved reports.](02c-partial.png)](02c-partial.png)

[Back to top](#spaceclarity-screenshots)

## Cleanup

Expand a category to change individual selections. The confirmation screen lists the action for each item.

| Cleanup results by category | Recycle Bin selections |
| --- | --- |
| [![Cleanup categories with checkboxes, size estimates and a selected total.](03-results.png)](03-results.png) | [![The expanded Recycle Bin shows individual checkboxes beside files and folders.](03b-recycle-bin.png)](03b-recycle-bin.png) |

| Windows Leftovers | Old Installers |
| --- | --- |
| [![Windows Leftovers expanded with Windows Temporary Files and Archived Error Reports selected.](03c-windows-leftovers.png)](03c-windows-leftovers.png) | [![Old Installers expanded with three checked installers and several unchecked entries.](04-review.png)](04-review.png) |

| Project Build Files | Developer Caches |
| --- | --- |
| [![A Rust project with its debug build listed for review.](03d-project-build-files.png)](03d-project-build-files.png) | [![The npm cache listed separately from App Caches.](03e-developer-caches.png)](03e-developer-caches.png) |

| AI Models | Your Rules |
| --- | --- |
| [![A local model listed for manual review.](03f-ai-models.png)](03f-ai-models.png) | [![Files matching a saved backup rule in the Exports folder.](03g-your-rules.png)](03g-your-rules.png) |

| Leftover App Folders | Review Cleanup |
| --- | --- |
| [![Leftover App Folders expanded with one AppData folder selected for review.](04d-appdata.png)](04d-appdata.png) | [![Demo confirmation lists selected paths, actions, sizes, Cancel and Simulate.](04b-confirm.png)](04b-confirm.png) |

| Confirm Recycle Bin selections | Cleanup in progress |
| --- | --- |
| [![The shared cleanup confirmation includes the selected Recycle Bin items alongside other cleanup actions.](04c-empty-bin.png)](04c-empty-bin.png) | [![Cleanup progress with the current cache, progress bar, reviewed item count and Stop Cleanup.](06-cleaning.png)](06-cleaning.png) |

| Cleanup Complete | Cleanup Results |
| --- | --- |
| [![The finished cleanup screen with the View Cleanup Results button.](06b-cleanup-complete.png)](06b-cleanup-complete.png) | [![Simulated Cleanup Results with three skipped items, the amount removed and free space before and after.](07-done.png)](07-done.png) |

| Skipped items | Shareable result card |
| --- | --- |
| [![Three skipped items with names, reasons and suggested next steps.](07b-skipped-items.png)](07b-skipped-items.png) | [![Result card showing the amount permanently removed, file count and free-space readings.](08-share-card.png)](08-share-card.png) |

[Back to top](#spaceclarity-screenshots)

## Disk Atlas

Follow a folder down to individual files, see what kinds of files take up the space or look at every file at once. Scan Details shows the limits of the measurements.

| Drive map | Files in This Folder |
| --- | --- |
| [![Disk Atlas with a coloured ring, folder sizes and a ranking of the biggest files.](05-space-map.png)](05-space-map.png) | [![Disk Atlas with Files in This Folder selected and the matching files in the right panel.](05b-folder-files.png)](05b-folder-files.png) |

| System Files | Drive Usage |
| --- | --- |
| [![System Files selected on the drive map with individual Windows files ranked by size.](05f-system-files.png)](05f-system-files.png) | [![Drive Usage compares the space Windows reports as used with the total size of mapped files.](05g-drive-usage.png)](05g-drive-usage.png) |

| File Types | Treemap |
| --- | --- |
| [![File Types with a ring of file types, their sizes and the biggest files on the drive in the same colours.](05h-file-types.png)](05h-file-types.png) | [![Treemap with every file on the drive as a shaded block, coloured by type, and a legend below it.](05j-treemap.png)](05j-treemap.png) |

| Treemap with categories | Treemap with labels |
| --- | --- |
| [![Treemap with one large box each for apps, videos, games, Windows itself, photos, music, documents and everything else, with their sizes and shares of the drive.](05n-treemap-categories.png)](05n-treemap-categories.png) | [![The treemap with a heading for each large folder and the extensions of the largest files.](05k-treemap-labels.png)](05k-treemap-labels.png) |

[![Search results in Disk Atlas for files found by name, with fields for the type, owner, smallest and largest size.](05i-search.png)](05i-search.png)

| Remove files from the map | Review the selection |
| --- | --- |
| [![Disk Atlas with three of the biggest files checked and their total above the buttons Review Selection and Clear Selection.](05l-disk-atlas-marked.png)](05l-disk-atlas-marked.png) | [![The review of three files with their paths and sizes before they go to the Recycle Bin.](05m-review-marked.png)](05m-review-marked.png) |

| Scan Details | Unreadable Entries |
| --- | --- |
| [![Disk Atlas scan details with coverage counts and reasons for individual entries.](05c-scan-details.png)](05c-scan-details.png) | [![Unreadable Entries showing the affected paths, a selected location and the reason it could not be measured.](05d-unreadable.png)](05d-unreadable.png) |

[Back to top](#spaceclarity-screenshots)

## Reports

The bundled report contains fictional cleanup findings and a drive map. You can also read other AXON Next documents.

| Saved report location | Standalone viewer |
| --- | --- |
| [![Report Saved shows a Disk Atlas report in the demo account’s AppData\Local\SpaceClarity folder.](05e-report-saved.png)](05e-report-saved.png) | [![View Reports showing the bundled scan in Plain Text in a separate window.](sample-report.png)](sample-report.png) |

| Scan report | Settings document |
| --- | --- |
| [![View Reports showing the Document tab for a demo scan. The Open Report button is disabled in a demo session.](09-scan-reports.png)](09-scan-reports.png) | [![View Reports showing the contents of settings.axn2 without markup.](09b-document.png)](09b-document.png) |

[![Cleanup History includes desktop and command-line runs, with the amount of space freed.](09d-cleanup-history.png)](09d-cleanup-history.png)

[![Saved Reports shows the space used by each report, the files selected for removal and the Select All button.](09c-saved-reports.png)](09c-saved-reports.png)

[Back to top](#spaceclarity-screenshots)

## Planning and history

Compare measurements with [Rewind](../INSIGHTS.md), plan a cleanup, compress games and programs or try a hypothetical transfer.

| Compare | Changes in a folder |
| --- | --- |
| [![Compare shows that drive C: grew by 11.6 GiB between two scans, with the folders that changed most.](21-compare.png)](21-compare.png) | [![Compare inside a folder, with Downloads and Videos larger than a month earlier and AppData smaller.](21b-compare-folder.png)](21b-compare-folder.png) |

| Space Rewind | Make Room |
| --- | --- |
| [![A 30-day Rewind chart with amber bars above a zero baseline and a list of folder changes.](12-space-rewind.png)](12-space-rewind.png) | [![Make Room proposes 3 GiB of cleanup to install a 15 GiB game while keeping 2 GiB free.](13-make-room.png)](13-make-room.png) |

| Compress | Storage costs |
| --- | --- |
| [![Compress lists games and programs with the space each would free, the chosen method and a folder that is compressed already.](13b-compress.png)](13b-compress.png) | [![Costs compares keeping old files on this drive, on another drive and in cloud storage, with prices typed in on the left.](14b-storage-costs.png)](14b-storage-costs.png) |

| Storage Simulator | Regrowth |
| --- | --- |
| [![Storage Simulator compares current and projected capacity for two drives after a simulated transfer.](14-simulator.png)](14-simulator.png) | [![Regrowth shows 58% retained with a breakdown of space still clear and space that returned.](15-regrowth.png)](15-regrowth.png) |

[![Rewind shows changes in subfolders of a mapped folder.](12b-rewind-folders.png)](12b-rewind-folders.png)

| Drive Health for an SSD | Drive Health for a hard disk |
| --- | --- |
| [![Drive Health with the SMART status, temperature, write totals and an SSD endurance estimate.](17c-drive-health.png)](17c-drive-health.png) | [![Drive Health with the tab HDD Endurance, the SMART status Warning and the number of replaced sectors.](17e-hard-disk.png)](17e-hard-disk.png) |

### Storage Forecast

[![Storage Forecast shows a projected 21 days until full, alongside three daily growth estimates.](16-forecast.png)](16-forecast.png)

[Back to top](#spaceclarity-screenshots)

## Duplicates

Find files and folders with the same contents and choose what happens to the extra copies.

| Duplicate files | Review the copies |
| --- | --- |
| [![Groups of equal folders and files with their places and dates, a checkbox for each copy and the space the extra copies take up.](20-duplicate-files.png)](20-duplicate-files.png) | [![The review of the selected copies with their folders and sizes, Cancel and Simulate.](20b-review-copies.png)](20b-review-copies.png) |

[![Symbolic links review showing each selected copy and the original it will point to.](20d-symbolic-links.png)](20d-symbolic-links.png)

[![Duplicate files with hard links chosen for the selected copies and a note on what that means.](20c-hard-links.png)](20c-hard-links.png)

[Back to top](#spaceclarity-screenshots)

## Applications and activity

Check what belongs to an application and inspect gaps in the measurements before drawing conclusions.

| Application Storage Footprint | Skipped entries |
| --- | --- |
| [![An app selected in the inventory with a colour breakdown for essential files, Workshop content, caches and user data.](17-app-footprint.png)](17-app-footprint.png) | [![Skipped Entries with a searchable list of locations and reasons, and details for the selected entry.](17b-skipped-entries.png)](17b-skipped-entries.png) |

[![The list of apps with two boxes checked and the button Uninstall (2).](17b-apps-marked.png)](17b-apps-marked.png)

| Uninstall | Review leftovers |
| --- | --- |
| [![The page that starts the uninstallers of two apps, one after the other.](17c-uninstall.png)](17c-uninstall.png) | [![The caches, logs and settings of both apps, available for review after uninstalling them.](17d-app-leftovers.png)](17d-app-leftovers.png) |

| Choose an installer | Track setup |
| --- | --- |
| [![An installer path and optional name filled in with the Start Tracking button enabled.](18a-installer-selected.png)](18a-installer-selected.png) | [![Setup in Progress with Complete Setup highlighted and Cancel Tracking available.](18b-setup-in-progress.png)](18b-setup-in-progress.png) |

| Installation comparison | Comparison details |
| --- | --- |
| [![Installation summary shows changed folders, files and the drive’s free-space change with a Partial warning.](18-installation-tracker.png)](18-installation-tracker.png) | [![Install Tracker measurement details showing an affected location and the reason the comparison is incomplete.](18d-tracker-details.png)](18d-tracker-details.png) |

| Live Activity | Measurement details |
| --- | --- |
| [![Live Monitor showing process write rates, free space and recent changes in three folders.](19-live-monitor.png)](19-live-monitor.png) | [![Live Monitor measurement details showing process and folder filters and the selected issue.](19b-monitor-details.png)](19b-monitor-details.png) |

[Back to top](#spaceclarity-screenshots)

## System

Turn off entries in File Explorer’s menu and programs that start with Windows. Nothing is deleted.

| Right-Click Menu | Startup Items |
| --- | --- |
| [![Right-Click Menu lists entries by app with the places where they appear and a switch for each.](22-right-click-menu.png)](22-right-click-menu.png) | [![Startup Items lists programs that open at sign-in with their makers, commands and a switch for each.](22b-startup-items.png)](22b-startup-items.png) |

[Back to top](#spaceclarity-screenshots)

## Settings and About

Compare the light and dark themes and see how SpaceClarity handles a folder where it cannot save settings.

| Light theme | Dark theme |
| --- | --- |
| [![Settings split into Cleanup, Application and Background Checks with the recycling switch on.](10-settings.png)](10-settings.png) | [![SpaceClarity Settings with Dark selected under Appearance, showing the Cleanup, Application and Background Checks controls.](10-dark.png)](10-dark.png) |

| Protect existing files | Session-only settings |
| --- | --- |
| [![Settings with the Protect Existing Files option available.](10a-settings-data.png)](10a-settings-data.png) | [![An amber notice in Settings says changes last until exit and asks you to check write access to the SpaceClarity folder, named by its full path.](10b-settings-session.png)](10b-settings-session.png) |

| Weekly check | Project Folders |
| --- | --- |
| [![Settings indicates that the weekly cache check will retry when the computer is idle.](10c-weekly-delayed.png)](10c-weekly-delayed.png) | [![Project Folders shows the default search locations and controls for adding local development folders.](10d-project-folders.png)](10d-project-folders.png) |

| Your Rules | Excluded Folders |
| --- | --- |
| [![Your Rules in Settings with a folder, filename pattern, minimum size, age and the switch for subfolders.](10e-your-rules.png)](10e-your-rules.png) | [![Excluded Folders in Settings with two folders and the button Add Folder.](10f-excluded-folders.png)](10f-excluded-folders.png) |

| About in light mode | About in dark mode |
| --- | --- |
| [![SpaceClarity 0.50.7 About screen with the version, the licence, the red GNU GPLv3 logo, boxes for Rust, Slint and AXON Next, and the button Read GPLv3.](11-about.png)](11-about.png) | [![Dark About screen showing 0.50.7, the GPLv3 logo, the boxes for Rust, Slint and AXON Next, and the button Read GPLv3.](11-about-dark.png)](11-about-dark.png) |

[Back to top](#spaceclarity-screenshots)
