# SpaceClarity 0.13.0 and Roomy cleanup coverage

SpaceClarity covers the ten cleanup categories shown in the supplied Roomy GitHub screenshot. Its drive mapping feature is called **Disk Atlas**. **The two apps can return different results on the same PC.** Differences include the initial shader selection and what a standard Windows account can see. The table covers a foreground **Scan My PC** run. Drive mapping is a separate operation. It does not establish identical results on Windows.

## What appears in cleanup

“Checked” means the initial choice in the review list. Nothing is removed by scanning. A result needs an eligible item on the current PC. A checked category can still contain a file that Windows refuses to remove. Cache findings that include read-only files require manual selection.

| Roomy category | SpaceClarity default | What the user can review or do |
| --- | --- | --- |
| 1. Windows Update, Delivery Optimization and Windows temporary files | Checked when elevated | Scans downloaded updates, the Delivery Optimization cache and Windows Temp files at least a day old. Roomy requires an administrator scan for this group. SpaceClarity can also show readable targets unchecked in a standard session. **Restart as Administrator** allows a new scan with administrator permissions. |
| 2. App and launcher caches | Steam and Epic browser data start unchecked | Discord, Spotify, VS Code, Slack, Teams, npm, pip, Yarn and NuGet. Launcher coverage includes Steam, Epic Games Launcher, Battle.net, EA app, Ubisoft Connect, Riot Client and GOG Galaxy. **Clearing Steam or Epic browser data may sign you out.** |
| 3. Browser caches | Checked | Chrome, Edge, Brave, Vivaldi, Firefox and Opera. SpaceClarity also checks Chromium, Opera GX and supported preview builds. The rules target cache directories within recognised profiles. |
| 4. Temporary files, crash dumps, error reports and Recycle Bin | Unchecked for the Recycle Bin | User Temp files must be at least a day old. Crash dumps and Windows Error Reporting records have separate rules. System minidumps, MEMORY.DMP and archived or queued system reports use the administrator defaults above. Expand **Recycle Bin** to choose what to delete. New entries stay unchecked. Only a complete, itemised inventory across drives is offered. Checked bin items are permanently deleted after confirmation. |
| 5. GPU shader caches | **Checked by design** | Roomy starts these unchecked. SpaceClarity follows the requested checked default for NVIDIA, AMD, Intel, DirectX and Steam. Includes NVIDIA and AMD OpenGL locations, AMD’s Vulkan cache and Steam library shader caches. Games can rebuild shaders on the next launch. |
| 6. Old installers and large downloads | Unchecked | Installers must be at least 7 days past creation and modification. Supported extensions are EXE, MSI, MSIX, MSIXBUNDLE, APPX and APPXBUNDLE. Only installers directly in Downloads qualify. **Large Downloads** searches Downloads and its subfolders for other files at least 250 MiB and untouched for 30 days, using the newest creation, modification or access time. Installer extensions are excluded at every depth. |
| 7. Inactive Steam games | Unchecked | Uses Steam’s reported size of at least 1 GiB. A known play date must be at least 60 days old. An absent, zero or invalid date appears as **No play date recorded**. It does not prove inactivity. A measurable installation is required. Choosing a game sends the uninstall request to Steam. |
| 8. Previous Windows installation | Unchecked | Select **Windows.old** to open Windows Storage for review. Windows handles removal. Removing the previous installation can prevent rollback. |
| 9. Leftover AppData folders | Unchecked | Looks for unmatched folders in Local, LocalLow and Roaming with at least 50 MiB and no changes to the folder or its contents for 90 days. A missing registry match cannot prove an uninstall. An incomplete app list produces **Unverified App Folders**. Review saved data before choosing a folder. With recycling enabled, the reviewed folder goes to the Recycle Bin intact. |
| 10. Hibernation file | Unchecked | SpaceClarity asks Windows to disable hibernation, which also disables Fast Startup. **Turn Hibernation Back On** in Settings reverses the setting. The size shown depends on the actual hibernation file. |

### What the scan includes

- **App caches.** SpaceClarity checks Spotify’s streaming and browser caches while leaving its offline Storage folder alone. It looks for VS Code’s CachedData and CachedExtensionVSIXs, npm’s _cacache, pip and Yarn caches, and NuGet’s v3-cache. It recognises classic Teams and supported WebView profiles in newer Teams.
- **Launcher caches.** Both apps target the entire contents of `%LOCALAPPDATA%\Steam\htmlcache` and each `webcache*` folder directly under `%LOCALAPPDATA%\EpicGamesLauncher\Saved`. In SpaceClarity these entries start unchecked because they include cookies and saved sessions. For the other launchers, recognised browser cache layouts determine eligibility.
- **Actual removals.** The recycle setting applies to selected downloads and AppData folders. When Windows specifically reports that an item is too large to recycle, permanent removal needs a separate decision. Files that changed since review or cannot be opened can remain in place. Opening Steam or Windows Storage is a handoff and does not establish that any space was freed.

## Disk Atlas

Open **Disk Atlas**, choose a drive and select **Map Drive** if needed. Select a folder to see what it contains. **Files in This Folder** lists files directly inside the current folder. **Biggest Files** ranks files across the scanned drive. SpaceClarity uses coloured charts and lets you inspect incomplete coverage through **View Entries**. In the saved report, choose **Browse Saved Disk Atlas** to see what the map recorded. Older reports may lack paths for unreadable entries, in which case a fresh scan is needed.

## Evidence and Windows verification

The reference is the supplied category table and Roomy’s [scanner](https://github.com/krezio/roomy/blob/main/src/Roomy/Core/Scanner.cs), [Steam manifest reader](https://github.com/krezio/roomy/blob/main/src/Roomy/Core/Steam.cs) and [leftover finder](https://github.com/krezio/roomy/blob/main/src/Roomy/Core/LeftoverFinder.cs). Those links follow Roomy’s main branch and can change.

| Behaviour | SpaceClarity source |
| --- | --- |
| Locations, provider names, ages, sizes and selection rules | [Core/catalog/mod.rs](../src/SpaceClarity/Core/catalog/mod.rs), [Core/catalog/system.rs](../src/SpaceClarity/Core/catalog/system.rs), [Core/catalog/steam.rs](../src/SpaceClarity/Core/catalog/steam.rs) |
| Initial choices, item selection and review | [ViewModels/cleanup.rs](../src/SpaceClarity/ViewModels/cleanup.rs), [ViewModels/cleanup/bin.rs](../src/SpaceClarity/ViewModels/cleanup/bin.rs) |
| File inventory, rechecks, recycling and external actions | [Core/engine/mod.rs](../src/SpaceClarity/Core/engine/mod.rs), [Core/engine/recycling.rs](../src/SpaceClarity/Core/engine/recycling.rs), [Core/platform/win.rs](../src/SpaceClarity/Core/platform/win.rs), [Core/platform/win/recycle.rs](../src/SpaceClarity/Core/platform/win/recycle.rs) |
| Hibernation controls | [ViewModels/settings.rs](../src/SpaceClarity/ViewModels/settings.rs) |
| Map traversal, folder contents, largest files and coverage details | [Core/spacemap/mod.rs](../src/SpaceClarity/Core/spacemap/mod.rs), [ViewModels/map.rs](../src/SpaceClarity/ViewModels/map.rs) |

This is a source comparison. For a side-by-side check, use the same disposable Windows profile, drive contents, permissions and application versions. Record the paths and initial selections in each app before either one removes anything. Exercise Windows prompts, Recycle Bin restoration, Steam and Windows Storage separately. [Windows verification instructions](WINDOWS-VERIFICATION.md) cover the native checks. No side-by-side Windows run is claimed here.
