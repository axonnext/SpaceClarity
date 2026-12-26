# Using Insights in SpaceClarity

For a first look, run `spaceclarity.exe --demo`, select **Scan My PC**, then open **Insights**. Demo mode uses fictional readings and simulated cleanup. To try a real scan, close the demo and start SpaceClarity normally. The tools below are in the order of the menu, which is alphabetical in every language. You can use the planner as soon as a scan finishes. The timeline, forecast and regrowth views become more useful with repeated observations.

## 1. [Application Storage Footprint](docs/17-app-footprint.png)

Search for an app or game and select it to see the folders associated with it. Look for essential files, user data, caches, logs, shared components and Steam Workshop content. The list uses Windows registration information, known folders and Steam manifests, including discoverable additional libraries. Expand the location details to check the actual paths.

These associations are estimates. A shared location may support several applications. The read-only inventory avoids links and cloud placeholders and uses file identities to avoid counting known duplicates. You can cancel a scan. Inaccessible folders and limits, including a ceiling of one million entries, can make an inventory partial. Choose **View Entries** to inspect skipped paths and the recorded reasons. This view cannot uninstall an app or remove its files.

## 2. [Duplicates](docs/20-duplicate-files.png)

Under **Look In**, choose your personal folders (Desktop, Documents, Downloads, Music, Pictures and Videos), all drives, one drive or a folder of your own. **Smallest File** starts at 1 MiB, so that many small files don’t hide the ones that matter. Then select **Find Duplicates**.

SpaceClarity only compares files of the same size. It reads their beginnings and ends first, and all of a file only if those match. **Check only samples of files over 64 MiB** is quicker for large videos and disk images: it reads four samples of 1 MiB from each of them. Files that match only in their samples are marked as probable copies. The search changes nothing, and files that are only in the cloud aren’t downloaded for it.

Each group lists its copies, the oldest first. **Select Extra Copies** selects every copy but one, or you can select them yourself. One copy of each file always stays. A read-only file can’t be selected, nor can one that already has several names, because removing it would free nothing.

Choose what happens to the selected copies.

* **Move to Recycle Bin.** The space is free once you empty the bin.
* **[Replace with Hard Links](docs/20c-hard-links.png).** Every name stays where it is, and all of them lead to one file that takes up space once. Changing the file under one name changes it under all of them. A hard link can’t lead to another drive, so one copy stays on each.

[Review the selection](docs/20b-review-copies.png) before you confirm. SpaceClarity then compares each copy, byte for byte, with the one that stays, while no program can change either. If they differ or one has changed since the search, both stay as they are, and **View Skipped Items** gives the reason. The results show how much space hard links freed.

Windows, programs, app data and game libraries aren’t searched. Two of their files can be the same and both be needed.

## 3. [Storage Forecast](docs/16-forecast.png)

Compare the 7, 30 and 90-day trends. A positive growth rate means used space is increasing. A large difference between windows is a reason to inspect Rewind for a recent download or installation. The forecast uses the last reading on each UTC day and needs at least three distinct days. An improving or flat trend has no projected fill date.

The 95% interval describes uncertainty in the fitted growth rate. The confidence indicator also considers the number, spacing and duration of observations. A one-off change can still distort the forecast. With periodic readings, tray notifications and low-space reminders enabled, a reliable recent trend can warn that the system drive may reach your threshold within a week. This shares the daily reminder limit.

## 4. [Install Tracker](docs/18-installation-tracker.png)

Select **Choose Installer** and pick a local Windows `.exe` or `.msi` that you trust. Check the path and edit the proposed name if needed. Click **Start Tracking** once. SpaceClarity measures the folders, opens the installer and waits for it to finish. Complete any Windows prompts and setup screens as usual. The comparison appears automatically. You can switch tabs while tracking.

In a standard session, Windows may ask for administrator approval during setup. In an administrator session, SpaceClarity records the baseline and asks whether to launch the exact selected installer with administrator rights. Check its path. **No** is the default and skips launch and comparison. Only approve software you trust.

From selection until Windows accepts the handoff, the file is held open to prevent ordinary overwrites and renames. Clear the selection before updating the installer. Cancelling the picker retains your earlier choice. A rejected replacement clears it.

Use **Cancel Tracking** to stop observation. An installer that has already opened will keep running. SpaceClarity must remain open to complete the comparison. In demo mode, [Choose Installer](docs/18a-installer-selected.png) fills in a fictional path. Click **Start Tracking** for a [simulated session](docs/18b-setup-in-progress.png).

SpaceClarity watches the Windows process and recognisable setup helpers that outlive their parent. A launcher that delegates its work to a detached service or an unrecognised helper may appear to finish early. Exit codes are a signal from the installer and cannot independently confirm that an app was installed. SpaceClarity accepts zero as success and warns about pending restarts for codes 1641 and 3010. The comparison covers changes observed before any restart. If Windows provides no usable process information, setup fails or the installer reports cancellation, SpaceClarity shows a notice and skips the comparison.

Review additions, edits and removals alongside the system drive’s free-space change. Running other installers at the same time makes the results harder to interpret.

The tracker compares file metadata in local and roaming application data, shared program data and both Program Files folders. An app that is installed for your account only, in `AppData\Local\Programs`, is listed under its own name. It allows up to 80,000 entries or four seconds per root for each pass. A partial comparison excludes uncertain paths. Choose **View Details** for the comparison or select a flagged folder to inspect its recorded issues. Folder totals use logical file lengths. Other processes, compression and changes outside the watched folders can all affect the drive reading. A label records what you were doing and cannot prove which process changed a file. There is no rollback operation.

## 5. [Live Activity](docs/19-live-monitor.png)

Live Activity works in both standard and administrator sessions. Windows can still prevent access to individual processes. Select **View Details** to investigate partial readings.

Choose **Start Monitoring**, do the work you want to observe, then choose **Stop Monitoring**. Switching tabs leaves the monitor running. Stop it explicitly or exit SpaceClarity. **Clear** dismisses the last snapshot when stopped.

The app samples process write counters and system drive capacity about every two seconds. It matches a process by ID and start time. Folder checks run separately about every ten seconds and include Downloads and Videos alongside the installation roots. Each folder pass allows up to 12,000 entries or 550 milliseconds per root.

Live Activity now reads past 4,096 processes. When a reading runs out of time or memory, the worker measures the same group again to calculate changes, then resumes the snapshot at the first deferred process. Each pass has a one-second time budget checked between system calls and an 8 MiB accounting budget for process entries and labels. The display lists up to 40 writers. If either snapshot was incomplete or a counter could not be read, the app flags the interval as partial. The footer distinguishes sampling in batches from unreadable process counters. If Windows supplies the counters but withholds the programme name, the row shows the process ID. A process that starts and exits between readings can still go unseen.

A process can overwrite existing bytes or write to a device or network. Even a high write rate can leave free space unchanged. The folder measurements can help you investigate a change, but simultaneous activity alone cannot identify its cause.

## 6. [Make Room](docs/13-make-room.png)

Choose a drive and a goal. For example, a 15 GiB game with a 2 GiB reserve needs 17 GiB free before installation. If you have 14 GiB free, the planner looks for 3 GiB to clear. For a simple free-space target, the larger of the target and reserve applies.

Choose the fewest locations or restrict suggestions to caches. Protect categories you want to keep, then choose **Suggest a Plan**. Change individual selections and check the remaining shortfall. Downloads require a manual decision. The planner and simulator exclude the Recycle Bin and suspected leftover app folders. To include the bin, review the checked items under **Recycle Bin** in a scan of your account and choose [Review Cleanup](docs/04c-empty-bin.png). SpaceClarity handles the bin before recycling any downloads in the same cleanup. The planner uses estimated disk allocation and excludes unavailable estimates, read-only findings and actions that would hand work to another app or send files to the Recycle Bin. Shared hard links can reduce the estimate.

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

## 7. [Regrowth](docs/15-regrowth.png)

After a confirmed permanent cleanup, run another scan to see how much space stayed clear. The comparison uses the latest removal recorded for each location and subtracts the estimated amount left behind. A location that had 2 GiB removed and subsequently gained 500 MiB has kept roughly three quarters of that recovery.

A location stays pending until the next scan can check it. If there is nothing to clean in it then, or it no longer exists, 100% is retained. Growth counts up to the amount originally cleared. New cache entries and regenerated copies can look alike, so this measurement cannot identify which files returned.

## 8. [Space Rewind](docs/12-space-rewind.png)

Choose a drive and a time range. Select a bar to jump to a reading, or press **Play** to follow the changes in order. **Back** and **Next** step through individual readings.

The first reading in the range is the reference point. The scale starts at zero in the bottom-left corner. All bars rise from the bottom edge, and the graph-paper grid lets you compare the size of each change. A white outline marks the selected bar. A short horizontal mark on the baseline means free space was the same as at the start of the range. The colour legend shows which way free space moved. Mint means a gain and amber means a loss.

For example, if the range starts at 350.9 GiB free, a reading of 349.2 GiB shows −1.7 GiB in amber. A reading of 352.6 GiB shows +1.7 GiB in mint. Both bars have the same height because both readings are 1.7 GiB from the starting value. Select either bar to check the signed change and actual free space. Use **What Changed?** to investigate which folders grew or shrank. Select a location to inspect its recent measurements.

The Home summary compares the system drive’s first and last recorded values in the latest 30-day window. Select the summary to open that same range in Rewind. Visiting Home by itself preserves the drive you selected in Insights.

The time ranges cover 24 hours, 7, 30, 90 or 365 days, subject to retention. A rise of at least 1 GiB and 25% within two days counts as sudden. Growth on at least three different days counts as recurring if the net change is positive. A gap in the readings stays unknown. The app compares matching locations and keeps different volumes separate when it detects a drive change. A folder directly on the drive that is new, or gone, since the last scan in Disk Atlas is listed as well.

**Scan My PC** measures eligible cleanup data. To record whole-folder sizes, open **Disk Atlas** and map a drive separately. A cache can appear inside a mapped folder, so adding the two changes together could double-count the same files. Each scan keeps up to 80 location readings, prioritising previously cleaned locations and large findings. Each map can add readings of the 48 largest top-level folders, and of those that are gone.

## 9. [Storage Simulator](docs/14-simulator.png)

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

* `history.axn2` holds up to 3,200 capacity samples, 3,200 location readings and 200 cleanup records. Older readings can be thinned or dropped before the retention period expires.
* `installations.axn2` holds the latest 12 installation comparisons with up to 160 changed locations per session. Live process readings stay in memory. If Install Tracker can’t read the file, for example because another program has it open, it says so and reads it again the next time you open Install Tracker, or as soon as a new comparison has been saved. A comparison that couldn’t be saved stays at the top of the list until you exit.
* Clearing drive history leaves saved reports and installation summaries intact. These files can include local paths. Check them before sharing.

Both standard and administrator sessions can save history. SpaceClarity uses the verified desktop account’s ordinary permissions when available. Otherwise the account running SpaceClarity saves its own reports and history. Demo data and external report viewing do not write live history. Each document starts with `axondoc{` and uses a separate document type. The app reads and writes these files with the pinned crates.io release of `serde_axon` 1.2.0. Opening a saved document cannot authorise cleanup.
