# Using Insights in SpaceClarity

For a first look, run `spaceclarity.exe --demo`, select **Scan My PC**, then open **Insights**. Demo mode uses fictional readings and simulated cleanup. To try a real scan, close the demo and start SpaceClarity normally. The tools below are in the order of the menu, which is alphabetical in every language. You can use the planner as soon as a scan finishes. The timeline, forecast and regrowth views become more useful with repeated observations.

## 1. [Application Storage Footprint](docs/17-app-footprint.png)

Search for an app or game and select it to see the folders associated with it. Look for essential files, user data, caches, logs, shared components and Steam Workshop content. The list uses Windows registration information, known folders and Steam manifests, including discoverable additional libraries. Expand the location details to check the actual paths.

These associations are estimates. A shared location may support several applications. The read-only inventory avoids links and cloud placeholders and uses file identities to avoid counting known duplicates. You can cancel a scan. Inaccessible folders and limits, including a ceiling of one million entries, can make an inventory partial. Choose **View Entries** to inspect skipped paths and the recorded reasons. Scanning leaves the app and its files in place. To remove apps, see below.

### Uninstall apps and review their leftovers

In **Insights → Apps**, choose **Scan Apps**. To uninstall one app, select it, check the name above the list of folders and choose **Uninstall** at the top of the page. To uninstall several, [check the box](docs/17b-apps-marked.png) beside each one. The button then shows their number. **Clear Selection** starts over. There is no box for shared components, a folder that no installed app was found for, or SpaceClarity itself.

Nothing has started on the [next page](docs/17c-uninstall.png), so **Cancel** leaves the apps alone. Choose **Uninstall** there. SpaceClarity starts each app’s own uninstaller, the way Windows Settings does, or asks Steam to uninstall a game. With several apps, it opens one uninstaller after the other and shows which apps are **Waiting**, **Uninstalling**, **Uninstalled** or **Still Installed**.

Go through each uninstaller as usual. SpaceClarity notices by itself when an app is gone and goes on with the next one. If you close an uninstaller without finishing, that app stays and the next one follows. **Skip This App** goes on without waiting. **Stop** opens no more uninstallers. One that is still open can be finished, and **Check for Leftovers** then looks again.

An app is found in Windows’ list of installed apps by its name or its program folder. Its uninstaller runs with your own account, also if SpaceClarity runs as administrator, and asks for administrator rights itself if it needs them. If more than one entry fits, or the app has no uninstaller that can be started, **Installed Apps** in Windows Settings opens instead, and **Copy App Name** puts the name on the clipboard for the search box there. An app from the Microsoft Store opens its own page in Windows Settings, where you choose **Uninstall**. An app counts as gone once it is no longer in Windows’ list, Steam’s file for the game is gone, or Windows has removed the app’s folder in `Packages`. If SpaceClarity can’t tell, it moves nothing.

The [leftover review](docs/17d-app-leftovers.png) lists the caches, logs and settings that the apps left in the Local, LocalLow and Roaming AppData folders of your account, with all of the apps in one list. Apps that are still installed are named above it and left alone. A folder counts as the app’s if it has the app’s name or that of its program folder. Capital letters, spaces and punctuation make no difference, so `obs-studio` belongs to OBS Studio. It must have been there before you uninstalled the app. Folders that another installed app has the name of, folders of browsers and those of companies with several apps, such as Microsoft or Adobe, are left out. **Caches** are folders with names such as `Cache`, `Code Cache` or `GPUCache`, without documents that someone put there. **Logs** are log files, text files and crash dumps in folders such as `logs` or `Crashpad`. **Settings** are configuration files directly in the app’s folder, such as `settings.json`, `config.ini` or a file with the app’s own name. Anything whose name mentions a profile, session, account, password, token, cookie, history, bookmark, backup or saved game stays, and so does everything else in the app’s folder. The size is that of the files that can go. The folder itself stays.

Everything starts unchecked. Select the locations to clear, choose **Review Selection** and check the paths again. **Back** lets you change the selection. **Move to Recycle Bin** checks once more that the apps are gone and that the files are as you saw them. Missing, changed, locked, linked or read-only files are skipped. If Windows cannot recycle a file, SpaceClarity leaves it in place. This action never falls back to permanent deletion. Restore recycled files through the Windows Recycle Bin. Reinstalling the app is a separate step.

## 2. [Compare](docs/21-compare.png)

Disk Atlas saves a report of every scan. As soon as there are two of the same drive or folder, **Insights → Compare** shows what changed between them.

The page opens with the last two scans of the drive or folder that you scanned last. Choose another one at the top. **Older Scan** and **Newer Scan** list all of its scans with their time and size. **Cleanup**, at the end of the list at the top, compares what two runs of **Scan My PC** found. For a report that isn’t in SpaceClarity’s own folder, choose **Open Report**. A new scan is on the list as soon as it’s saved.

* **On the left** is the change of the whole drive or folder and its size in both scans. **Grew** adds up everything that was added, and **Shrank** everything that went away.
* **On the right** are the folders that changed, the biggest change first, each with its path, the change and its size in both scans. **New** means that only the newer scan has the folder, and **Deleted** that only the older one does. A folder that was moved or renamed is both.
* **[›](docs/21b-compare-folder.png)** opens a folder to show which of the folders in it changed, and **Back** goes up again. **Files in This Folder** is the change of the files that are directly in the open folder.
* **The search** finds changed folders by name or path, however deep they are. Select a row to see its full path and the time of both scans.

Compare reads the two reports and nothing on the drive, so it also works for a drive that isn’t connected. A report has the size of every folder, but only of the 1,000 largest files. That’s why the list has folders and not files.

If a scan couldn’t read every folder, the page says **Partial data. Uncertain paths are excluded.** On drive C: that is nearly always so. Compare leaves out a folder that only one of the scans could read, and marks the folders above it as **Partial**. [More about partial scans](REFERENCE.md#compare-two-scans).

## 3. [Drive Health](docs/17c-drive-health.png)

Open **Insights → Drive Health** to see how your drives are doing. If Windows is on an SSD, the page opens with **SSD Endurance**. If your PC also has hard disks, choose the tab **HDD Endurance** at the top to see them. If Windows is on a hard disk, **HDD Endurance** comes first. With only one type of drive there are no tabs. With several drives of the same type, choose one from the list at the right. A drive that Windows can’t tell the type of, which happens with older USB cases, is under **Other Drives**. Two drive letters on the same drive share a reading. A drive that was unplugged comes back to the page when you connect it again.

**SMART Status** sums up what the drive says about itself.

| Status | What it means |
| --- | --- |
| Good | The drive reports no problems. |
| Warning | The drive is too hot, damaged sectors were replaced, some data couldn’t be read, or an SSD has written as much as it was made for. The line below says which. Back up your files. |
| At Risk | The drive reports that it may fail soon, has almost no spare blocks left or can only be read. Back up your files now. |
| Not Reported | The drive or its USB case doesn’t pass these numbers on. That says nothing about the drive. |

Beside it are the **Temperature**, the **Errors**, meaning data that couldn’t be read, the **Power-On Time** in hours and the **Power Cycles**. A dash means that the drive doesn’t report a number. SpaceClarity reads NVMe drives with their own table and SATA drives, including hard disks, with their numbered attributes. It uses only those that mean the same with every maker. This doesn’t need an administrator window, writes nothing to the drive and doesn’t wake up a hard disk that is asleep.

* **SSD Endurance.** Flash cells wear out as they are written. An NVMe drive reports the percentage of its endurance that it has used, its **Available Spare** blocks and its lifetime reads and writes. SATA drives from Samsung, Crucial, Micron and Intel report a part of this. **Rated TBW** is the manufacturer’s write endurance rating in decimal terabytes. Enter it and choose **Set Rating**, or keep 0 to use the drive’s reported wear. With a rating, SpaceClarity subtracts lifetime writes from the rating. Without one, it projects the remaining writes from the proportion of endurance already used. It divides the remaining writes by the observed daily write rate. An estimate needs at least a day of comparable intervals, a positive write rate and a usable rating or wear figure. Reaching a rating does not mean the drive will fail.
* **HDD Endurance.** Writing doesn’t wear out a hard disk, but its sectors can go bad, and the disk then uses spare ones instead. **Replaced Sectors** counts those, **Sectors Waiting to Be Replaced** are hard to read, and **Unreadable Sectors** couldn’t be read at all. All three should be 0. If they go up, back up your files and replace the drive.

**Refresh Drives** asks for fresh numbers. The time beside the source is that of the last reading. With local history enabled, SpaceClarity takes a reading when it starts and when you open Drive Health. Choose **History → Start Periodic Readings** to take further readings every 30 minutes while SpaceClarity is running. The readings are kept in the current account’s `history.axn2`. Turning history off or clearing it also removes these counters and any endurance ratings you entered.

* **Written Today** uses your local calendar day. **Last 7 Days** and **Last 30 Days** use rolling periods ending at the current time. SpaceClarity subtracts successive readings taken entirely within each period. A dash means there is no comparable pair. An interval spanning midnight can count towards the week without being assigned to today. No bytes are guessed for a missing interval. **Measured Time** gives the length of comparable intervals in the 30-day period.
* **SMART** as the source shows what the drive has written in its life, including writes made while SpaceClarity was closed. **Windows Disk Counters** are a fallback for drives that don’t report it. They give no lifetime total. SpaceClarity skips comparisons across a restart, a change of source or a decrease in the counter.

The page covers up to 16 fixed drives with a drive letter, a usable identifier and readable counters. Some storage controllers, virtual disks and permissions prevent readings. SpaceClarity keeps a local identifier derived from the model and serial number, so a reassigned drive letter alone does not join two drives’ readings. Raw serial numbers are not saved. It keeps up to 224 readings per drive for at most 30 days, or less if you chose shorter retention. Older readings are condensed while preserving counter breaks.

A drive can fail without any warning. A good status doesn’t replace a backup.

## 4. [Duplicates](docs/20-duplicate-files.png)

Under **Look In**, choose your personal folders (Desktop, Documents, Downloads, Music, Pictures and Videos), all drives, one drive or a folder of your own. **Smallest File** starts at 1 MiB, so that many small files don’t hide the ones that matter. Then select **Find Duplicates**.

SpaceClarity only compares files of the same size. It reads their beginnings and ends first, and all of a file only if those match. **Check only samples of files over 64 MiB** is quicker for large videos and disk images: it reads four samples of 1 MiB from each of them. Files that match only in their samples are marked as probable copies. The search changes nothing, and files that are only in the cloud aren’t downloaded for it.

**Identical folders** come up as one group, with a box for each folder. They have the same files with the same names in the same subfolders. SpaceClarity shows the biggest folders that are the same, so the files and folders inside them aren’t listed on their own unless there is another copy somewhere else. Folders that a tool fills for one project, such as `node_modules` or `.git`, only count as part of a bigger folder.

Each group lists its copies, the oldest first. **Select Extra Copies** selects every copy but one, or you can select them yourself. One copy of each file and folder always stays. A read-only file can’t be selected, nor can one that already has several names, because removing it would free nothing.

Choose what happens to the selected copies. Links are for single files only. While you have chosen one of them, the list shows the files instead of the folders.

* **Move to Recycle Bin.** The space is free once you empty the bin. A folder goes as one item, together with its read-only files.
* **[Replace with Hard Links](docs/20c-hard-links.png).** Every name stays where it is, and all of them lead to one file that takes up space once. Changing the file under one name changes it under all of them. A hard link can’t lead to another drive, so one copy stays on each.
* **[Replace with Symbolic Links](docs/20d-symbolic-links.png).** Keep one original and point the selected copies to its full path, even on another local drive.

[Review the selection](docs/20b-review-copies.png) before you confirm. SpaceClarity then compares each copy, byte for byte, with the one that stays, while no program can change either. For a folder, that means every file in it, and if one doesn’t match, the whole folder stays. If they differ or one has changed since the search, both stay as they are, and **View Skipped Items** gives the reason. The results show how much space the completed link replacements freed.

Windows, programs, app data and game libraries aren’t searched. Two of their files can be the same and both be needed. The search also leaves out your [Excluded Folders](REFERENCE.md#excluded-folders), unless you choose one of them under **Look In**.

### Replace duplicate copies with symbolic links

In **Insights → Duplicates**, choose **All Drives** to compare files on different local drives, then choose **Find Duplicates**. Under **Selected Copies**, choose **Replace with Symbolic Links**. Leave the original you want to keep unchecked. **Select Extra Copies** keeps one copy per group. If several remain, the first unchecked copy in the list is the target. [Review Selection](docs/20d-symbolic-links.png) shows the path of each copy and an arrow pointing to its target. Check both paths before choosing **Replace Copies**.

Hard links require a copy on the same volume. A symbolic link points to the original by its full path, so it can cross drives. Editing the file through the link changes the original. Moving or renaming the original, changing its drive letter or disconnecting the drive can leave a broken link. Keep an independent backup if you need one. Replacing a copy with a link does not put it in the Recycle Bin. To make the files independent again, copy the target to a new regular file, verify the copy and replace the link with it.

The search can use samples, but replacement always compares every byte against the reviewed target. SpaceClarity creates a temporary link beside the copy, verifies its destination and checks the copy again before renaming the link into place. An unavailable target, an unsupported file system or a failed replacement leaves the original copy in place. A stop request cancels outstanding work and keeps completed replacements. The demo simulates these actions without changing files.

**Windows only lets administrators make symbolic links, unless Developer Mode is on.** If your account can’t make them, a note under **Selected Copies** says so before you choose anything. Restart SpaceClarity as administrator from Home, or turn on **Developer Mode** in Windows Settings, where a search for “developer” finds it. An administrator window still reads, compares and replaces the files with your own account’s access. Only making the link itself uses the administrator rights.

## 5. [Storage Forecast](docs/16-forecast.png)

Compare the 7, 30 and 90-day trends. A positive growth rate means used space is increasing. A large difference between windows is a reason to inspect Rewind for a recent download or installation. The forecast uses the last reading on each UTC day and needs at least three distinct days. An improving or flat trend has no projected fill date.

The 95% interval describes uncertainty in the fitted growth rate. The confidence indicator also considers the number, spacing and duration of observations. A one-off change can still distort the forecast. With periodic readings, tray notifications and low-space reminders enabled, a reliable recent trend can warn that the system drive may reach your threshold within a week. This shares the daily reminder limit.

## 6. [Install Tracker](docs/18-installation-tracker.png)

Select **Choose Installer** and pick a local Windows `.exe` or `.msi` that you trust. Check the path and edit the proposed name if needed. Click **Start Tracking** once. SpaceClarity measures the folders, opens the installer and waits for it to finish. Complete any Windows prompts and setup screens as usual. The comparison appears automatically. You can switch tabs while tracking.

In a standard session, Windows may ask for administrator approval during setup. In an administrator session, SpaceClarity records the baseline and asks whether to launch the exact selected installer with administrator rights. Check its path. **No** is the default and skips launch and comparison. Only approve software you trust.

From selection until Windows accepts the handoff, the file is held open to prevent ordinary overwrites and renames. Clear the selection before updating the installer. Cancelling the picker retains your earlier choice. A rejected replacement clears it.

Use **Cancel Tracking** to stop observation. An installer that has already opened will keep running. SpaceClarity must remain open to complete the comparison. In demo mode, [Choose Installer](docs/18a-installer-selected.png) fills in a fictional path. Click **Start Tracking** for a [simulated session](docs/18b-setup-in-progress.png).

SpaceClarity watches the Windows process and recognisable setup helpers that outlive their parent. A launcher that delegates its work to a detached service or an unrecognised helper may appear to finish early. Exit codes are a signal from the installer and cannot independently confirm that an app was installed. SpaceClarity accepts zero as success and warns about pending restarts for codes 1641 and 3010. The comparison covers changes observed before any restart. If Windows provides no usable process information, setup fails or the installer reports cancellation, SpaceClarity shows a notice and skips the comparison.

Review additions, edits and removals alongside the system drive’s free-space change. Running other installers at the same time makes the results harder to interpret.

The tracker compares file metadata in local and roaming application data, shared program data and both Program Files folders. An app that is installed for your account only, in `AppData\Local\Programs`, is listed under its own name. It allows up to 80,000 entries or four seconds per root for each pass. A partial comparison excludes uncertain paths. Choose **View Details** for the comparison or select a flagged folder to inspect its recorded issues. Folder totals use logical file lengths. Other processes, compression and changes outside the watched folders can all affect the drive reading. A label records what you were doing and cannot prove which process changed a file. There is no rollback operation.

## 7. [Live Activity](docs/19-live-monitor.png)

Live Activity works in both standard and administrator sessions. Windows can still prevent access to individual processes. Select **View Details** to investigate partial readings.

Choose **Start Monitoring**, do the work you want to observe, then choose **Stop Monitoring**. Switching tabs leaves the monitor running. Stop it explicitly or exit SpaceClarity. **Clear** dismisses the last snapshot when stopped.

The app samples process write counters and system drive capacity about every two seconds. It matches a process by ID and start time. Folder checks run separately about every ten seconds and include Downloads and Videos alongside the installation roots. Each folder pass allows up to 12,000 entries or 550 milliseconds per root.

Live Activity now reads past 4,096 processes. When a reading runs out of time or memory, the worker measures the same group again to calculate changes, then resumes the snapshot at the first deferred process. Each pass has a one-second time budget checked between system calls and an 8 MiB accounting budget for process entries and labels. The display lists up to 40 writers. If either snapshot was incomplete or a counter could not be read, the app flags the interval as partial. The footer distinguishes sampling in batches from unreadable process counters. If Windows supplies the counters but withholds the programme name, the row shows the process ID. A process that starts and exits between readings can still go unseen.

A process can overwrite existing bytes or write to a device or network. Even a high write rate can leave free space unchanged. The folder measurements can help you investigate a change, but simultaneous activity alone cannot identify its cause.

## 8. [Make Room](docs/13-make-room.png)

Choose a drive and a goal. For example, a 15 GiB game with a 2 GiB reserve needs 17 GiB free before installation. If you have 14 GiB free, the planner looks for 3 GiB to clear. For a simple free-space target, the larger of the target and reserve applies.

Choose the fewest locations or restrict suggestions to caches. Protect categories you want to keep, then choose **Suggest a Plan**. Change individual selections and check the remaining shortfall. Downloads require a manual decision. The planner and simulator exclude the Recycle Bin, suspected leftover app folders, Project Build Files, Developer Caches, AI Models and Your Rules. To include the bin, review the checked items under **Recycle Bin** in a scan of your account and choose [Review Cleanup](docs/04c-empty-bin.png). SpaceClarity handles the bin before recycling any downloads in the same cleanup. The planner uses estimated disk allocation and excludes unavailable estimates, read-only findings and actions that would hand work to another app or send files to the Recycle Bin. Shared hard links can reduce the estimate.

To review [Project Build Files and Developer Caches](REFERENCE.md#project-build-files-and-developer-caches), run **Scan My PC** from Home and choose **View Results**. Both start unchecked. A build can recreate the files, so the space you recover may fill up again. [AI Models](REFERENCE.md#ai-models) and matches for [Your Rules](docs/03g-your-rules.png) are also available for manual review here. Create rules in [Settings](docs/10e-your-rules.png) before scanning.

**Review Selection** takes you to the existing cleanup workflow. Verify the items and their actions before confirming. A new scan invalidates the old selection. The actual change in free space can differ from the estimate, especially if an app is still writing files.

### Compress instead of deleting

Select **Compress** at the top of Make Room to free space without deleting anything. **Find Folders** looks for games and programs on the drive, and **Choose Folder…** adds one of your own, which takes the place of any folders inside it or around it. SpaceClarity reads samples of the files and shows about how much space [each folder would free](docs/13b-compress.png). Pick a **Method**, select folders until the goal is met and choose **Review Selection**.

| Method | What it does |
| --- | --- |
| LZNT1 | The standard NTFS compression. It usually saves the least, but files stay compressed when programs change them. The drive needs clusters of 4 KiB or less. |
| XPRESS4K, XPRESS8K, XPRESS16K | Each saves more than the one before it, and the first is the fastest. SpaceClarity starts with XPRESS16K. |
| LZX | Saves the most, but takes the longest to compress and to open. |

Files keep their names, places, dates and contents, and Windows unpacks what a program reads. With the XPRESS methods and LZX, Windows stores a file as before once a program changes it. After a large update, search again to see whether it’s worth compressing the folder another time.

Files that are compressed already, such as videos, pictures and archives, stay as they are. So do the disks of virtual machines. Databases and logs change often, so only LZNT1 compresses them. Close the games and programs in these folders first, because files in use are skipped. Folders under `Program Files` need an administrator window. All of this only works on NTFS drives.

A compressed folder shows how much it saves. **Decompress** stores its files as they were, also if another program compressed them.

## 9. [Regrowth](docs/15-regrowth.png)

After a confirmed permanent cleanup, run another scan to see how much space stayed clear. The comparison uses the latest removal recorded for each location and subtracts the estimated amount left behind. A location that had 2 GiB removed and subsequently gained 500 MiB has kept roughly three quarters of that recovery.

A location stays pending until the next scan can check it. If there is nothing to clean in it then, or it no longer exists, 100% is retained. A location in one of your [Excluded Folders](REFERENCE.md#excluded-folders) is taken off the list. Growth counts up to the amount originally cleared. New cache entries and regenerated copies can look alike, so this measurement cannot identify which files returned.

## 10. [Space Rewind](docs/12-space-rewind.png)

Choose a drive and a time range. Select a bar to jump to a reading, or press **Play** to follow the changes in order. **Back** and **Next** step through individual readings.

The first reading in the range is the reference point. The scale starts at zero in the bottom-left corner. All bars rise from the bottom edge, and the graph-paper grid lets you compare the size of each change. A white outline marks the selected bar. A short horizontal mark on the baseline means free space was the same as at the start of the range. The colour legend shows which way free space moved. Mint means a gain and amber means a loss.

For example, if the range starts at 350.9 GiB free, a reading of 349.2 GiB shows −1.7 GiB in amber. A reading of 352.6 GiB shows +1.7 GiB in mint. Both bars have the same height because both readings are 1.7 GiB from the starting value. Select either bar to check the signed change and actual free space. Use **What Changed?** to investigate which folders grew or shrank. Select a location to inspect its recent measurements.

The Home summary compares the system drive’s first and last recorded values in the latest 30-day window. Select the summary to open that same range in Rewind. Visiting Home by itself preserves the drive you selected in Insights.

The time ranges cover 24 hours, 7, 30, 90 or 365 days, subject to retention. A rise of at least 1 GiB and 25% within two days counts as sudden. Growth on at least three different days counts as recurring if the net change is positive. A gap in the readings stays unknown. The app compares matching locations and keeps different volumes separate when it detects a drive change. A folder directly on the drive that is new, or gone, since the last scan in Disk Atlas is listed as well. Adding or removing an [excluded folder](REFERENCE.md#excluded-folders) isn’t a change: the readings of that folder and the ones it is in start again.

**Scan My PC** measures eligible cleanup data. To record whole-folder sizes, open **Disk Atlas** and map a drive separately. A cache can appear inside a mapped folder, so adding the two changes together could double-count the same files. Each scan keeps up to 80 location readings, prioritising previously cleaned locations and large findings. Each map can add readings of the 48 largest top-level folders, and of those that are gone.

### [Opening folders in What Changed?](docs/12b-rewind-folders.png)

Map the same drive in **Disk Atlas** at least twice with local history enabled. Open **Insights → Rewind**, choose the drive and time range, then select a later reading. Under **What Changed?**, use **›** on a mapped folder to open its changed subfolders. You can also choose the row and then **Subfolders**. Open another level to narrow the change down to a particular folder. The **Back** button above the folder list goes up one level. The controls below the chart move between readings.

The chart still shows drive capacity. The folder list compares stored measurements from the first and last available maps within the selected interval. File sizes in a folder already include its subfolders. Files directly in the parent folder and folders outside the recorded sample can explain a difference between the parent’s change and the changes listed below it. An omitted subfolder counts as added or removed only when the other map has a complete list for its parent.

The journal keeps up to 48 top-level locations and prioritises larger subfolders within a combined limit of 2,048 folder totals per map. The nested index keeps up to 128 maps, 8,192 folder totals and 768 KiB of path text across drives, subject to the selected retention period. Truncated maps and branches affected by unreadable entries are excluded. A single map, older history without these details or capacity readings alone cannot provide a comparison. Looking through recorded paths never opens those folders or selects files for cleanup.

## 11. [Storage Simulator](docs/14-simulator.png)

Enter hypothetical installation, deletion and transfer sizes for each drive. Choose a destination for a transfer. Switch drives to enter another scenario and optionally include the planner selection. A move adds space to the source and consumes the same amount at the destination. Look for a reserve warning on either drive.

For example, starting with 14 GiB free, moving 24 GiB away, deleting 4 GiB and installing 16 GiB would leave 26 GiB free. The destination would lose 24 GiB of free space. **Reset All Drives** clears the scenario. The simulator never moves, installs or deletes files.

### Compare what storage costs

Select **Costs** at the top of the Simulator to see what it [costs to keep files that you rarely use](docs/14b-storage-costs.png). Choose a drive that you have scanned in Disk Atlas since you started SpaceClarity. Then choose how long the files haven’t changed, from 6 months to 5 years, how large they are at least, and a period from 1 to 10 years.

Type in **Your Prices** for a terabyte: what this drive cost, what another drive costs, and what cloud storage costs each month. The page works out what it costs to keep the files where they are, move them to another drive or move them to cloud storage, and marks the lowest. **Where They Are** lists the folders that hold them. Files that Windows needs are left out.

A drive is paid for once and cloud storage every month, so the period matters. The prices last until you exit. This only compares costs. No files are moved.

## Local data and controls

SpaceClarity keeps settings, history, reports and exported result cards in `%USERPROFILE%\AppData\Local\SpaceClarity`, a separate folder in the profile of each Windows account that uses the app. See [Storage and privacy](README.md#storage-and-privacy). If the data folder is unavailable, session-only preferences expire on exit. To back up your documents, exit the app and copy the data folder.

To read a saved history or installation document, open its `.axn2` file in **Reports**. The in-app viewer shows plain text. Viewing a file leaves the original document and your current preferences unchanged.

Open **Insights → Rewind → History** to set retention to off, 7, 30, 90 or 365 days. The default is 90 days. Confirm before clearing history or shortening retention. Scans, maps and cleanup can record observations. Optional half-hourly capacity readings are off by default and require SpaceClarity to be running.

* `history.axn2` holds up to 3,200 capacity samples, 3,200 location readings and 200 cleanup records for Regrowth, together with drive counters and folder measurements. Older readings can be thinned or dropped before the retention period expires.
* `installations.axn2` holds the latest 12 installation comparisons with up to 160 changed locations per session. Live process readings stay in memory. If Install Tracker can’t read the file, for example because another program has it open, it says so and reads it again the next time you open Install Tracker, or as soon as a new comparison has been saved. A comparison that couldn’t be saved stays at the top of the list until you exit.
* [Reports → Cleanup History](docs/09d-cleanup-history.png) shows the latest 500 cleanups in `cleanups.axn2`. It includes [command-line cleanups](README.md#preview-cleanup-in-a-terminal) and stores totals without filenames or paths. Recycling files and opening another application do not count as space freed.
* Clearing drive history leaves cleanup history, saved reports and installation summaries intact. These files can include local paths. Check them before sharing.

Both standard and administrator sessions can save history. SpaceClarity uses the verified desktop account’s ordinary permissions when available. Otherwise the account running SpaceClarity saves its own reports and history. Demo data and external report viewing do not write live history. Each document starts with `axondoc{` and uses a separate document type. The app reads and writes these files with the pinned crates.io release of `serde_axon` 1.2.0. Opening a saved document cannot authorise cleanup.
