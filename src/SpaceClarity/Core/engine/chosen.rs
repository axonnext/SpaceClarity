//! Files and folders that somebody chose on the map go to the Recycle Bin.
//! Each has to be as the map has it, so nothing goes that wasn't shown.
use super::*;
use catalog::guarded::Guarded;
use whole::{Retired, Transfer, Whole, retire_file};

/// The heading for these on the progress and results pages.
pub(crate) const GROUP: &str = "Disk Atlas";

const LINKED: Explanation = (
    "The file has other names, so removing this one frees nothing.",
    "Hard links are names for the same file. It goes with the last one.",
);

const DIFFERENT: Explanation = (
    "The size isn’t what the map shows.",
    "Scan the drive again to see what is there now.",
);

/// An item as the map has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Item {
    pub(crate) path: PathBuf,
    pub(crate) folder: bool,
    pub(crate) bytes: u64,
    /// How many files it is.
    pub(crate) files: u64,
}

/// Move the items to the Recycle Bin. Also returns what is no longer there.
pub(crate) fn recycle(
    items: &[Item],
    cancel: &Arc<AtomicBool>,
    progress: &Progress,
    confirm: fn(&str) -> bool,
) -> (Outcome, HashSet<PathBuf>) {
    let ask = |item: &Item, error: &io::Error| {
        platform::ask_oversized(error, &item.path, item.bytes, item.folder, confirm)
    };
    // The signed-in user's own access applies, also in an administrator window.
    catalog::with_user_access(|| {
        recycle_with(
            items,
            &Guarded::new(),
            (cancel, progress),
            platform::recycle_file_checked,
            &platform::recycle_folder_checked,
            ask,
        )
    })
    .unwrap_or_else(|_| {
        let mut out = Outcome::default();
        for item in items {
            out.skip(item.path.to_string_lossy().into_owned(), GUARD);
        }
        out.messages.push(t(
            "Could not verify your Windows account. Reopen SpaceClarity and scan again.",
        ));
        (out, HashSet::new())
    })
}

fn recycle_with(
    items: &[Item],
    guarded: &Guarded,
    (cancel, progress): (&Arc<AtomicBool>, &Progress),
    transfer: impl Fn(&Path, &fs::File) -> io::Result<()>,
    transfer_folder: Transfer<'_>,
    ask: impl Fn(&Item, &io::Error) -> bool,
) -> (Outcome, HashSet<PathBuf>) {
    let mut out = Outcome::default();
    let mut gone = HashSet::new();
    let total = items.iter().map(|item| item.files.max(1)).sum();
    progress.prepare([(GROUP, total)]);
    let mut finished = 0;
    // One at a time, because Windows may ask about each one.
    for item in items {
        let name = item.path.to_string_lossy();
        if stopped(cancel) {
            out.skip(name.into_owned(), CANCELLED);
            continue;
        }
        let leaf = item.path.file_name().unwrap_or_default().to_string_lossy();
        progress.start(GROUP, &safe_display(&leaf));
        let ask = |error: &io::Error| ask(item, error);
        let retired = if guarded.keep(&name, item.folder) {
            Err(GUARD)
        } else if item.folder {
            retire_folder(item, (cancel, progress), transfer_folder, ask)
        } else {
            retire(item, cancel, &transfer, ask)
        };
        match retired {
            Ok(retired) => retired.record(&item.path, &mut out, &mut gone),
            Err(explanation) => out.skip(name.into_owned(), explanation),
        }
        finished += item.files.max(1);
        if !stopped(cancel) {
            progress.finish_location(finished, 0);
        }
    }
    if out.recycled_files > 0 {
        out.messages
            .push(t("{} file(s) moved to the Recycle Bin.").replacen(
                "{}",
                &crate::Core::number(out.recycled_files.into()),
                1,
            ));
    }
    (out, gone)
}

fn retire(
    item: &Item,
    cancel: &AtomicBool,
    transfer: impl FnOnce(&Path, &fs::File) -> io::Result<()>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> Result<Retired, Explanation> {
    let failed = |error: io::Error| recycling::failure(&error, cancel);
    let parent = item.path.parent().ok_or(GUARD)?;
    let _above = CleanupPins::new(parent).map_err(failed)?;
    let opened = open(&item.path, Access::Recycle);
    let (file, now) = opened.map_err(|error| {
        if fs_guard::linked(&item.path) {
            LINKED
        } else {
            failed(error)
        }
    })?;
    if now.directory || !now.cleanup_allowed() {
        return Err(CHANGED);
    }
    if now.bytes != item.bytes {
        return Err(DIFFERENT);
    }
    retire_file(&item.path, &file, &now, cancel, transfer, ask).map_err(failed)
}

fn retire_folder(
    item: &Item,
    (cancel, progress): (&Arc<AtomicBool>, &Progress),
    transfer: Transfer<'_>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> Result<Retired, Explanation> {
    let failed = |error: io::Error| recycling::failure(&error, cancel);
    let parent = item.path.parent().ok_or(GUARD)?;
    let above = CleanupPins::new(parent).map_err(failed)?;
    let (handle, folder) = Whole::read(&item.path, None, cancel).map_err(failed)?;
    if (folder.files().len() as u64, folder.bytes()) != (item.files, item.bytes) {
        return Err(DIFFERENT);
    }
    folder
        .retire(handle, &above, (cancel, progress), transfer, ask)
        .map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::{super::tests::Fixture, *};

    fn item(path: PathBuf, folder: bool, bytes: u64, files: u64) -> Item {
        Item {
            path,
            folder,
            bytes,
            files,
        }
    }

    fn write(path: &Path, length: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![7; length]).unwrap();
    }

    /// Everything that Windows would take ends up in one folder.
    fn run(root: &Path, items: &[Item], full: Option<bool>) -> (Outcome, HashSet<PathBuf>) {
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let place = |path: &Path| bin.join(path.file_name().unwrap());
        let file = |path: &Path, _: &fs::File| match full {
            Some(_) => Err(platform::oversized_error()),
            None => fs::rename(path, place(path)),
        };
        let folder: Transfer<'_> = &|path, handle, verify| {
            assert!(verify());
            file(path, handle)
        };
        let guarded = Guarded::of(&[root.join("Windows")], &[root.join("Documents")]);
        let watch = (&Arc::new(AtomicBool::new(false)), &Progress::default());
        let ask = |_: &Item, _: &io::Error| full.unwrap();
        let result = recycle_with(items, &guarded, watch, file, folder, ask);
        let state = watch.1.snapshot();
        assert_eq!(state.finished, state.total);
        result
    }

    #[test]
    fn files_and_folders_go_if_they_are_as_the_map_shows_them() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        let fixture = Fixture::new();
        let root = &fixture.0;
        write(&root.join("film"), 500);
        write(&root.join("project/a"), 20);
        write(&root.join("project/more/b"), 30);
        write(&root.join("grown"), 90);
        write(&root.join("other/a"), 10);
        let items = [
            item(root.join("film"), false, 500, 1),
            item(root.join("project"), true, 50, 2),
            // The map has other sizes for these two, and this one is gone.
            item(root.join("grown"), false, 80, 1),
            item(root.join("other"), true, 10, 2),
            item(root.join("nothing"), false, 5, 1),
        ];
        let (out, gone) = run(root, &items, None);
        let done = (out.removed, out.recycled_files, out.skipped);
        assert_eq!(done, (3, 3, 3), "{:?}", out.skips);
        assert_eq!((out.recycled_bytes, out.bytes), (550, 0));
        assert_eq!(gone, [root.join("film"), root.join("project")].into());
        assert!(root.join("bin/project/more/b").exists());
        assert!(root.join("grown").exists() && root.join("other/a").exists());
        let reasons: Vec<_> = out.skips.iter().map(|skip| skip.reason).collect();
        let missing = file_failure(&io::ErrorKind::NotFound.into()).0;
        assert_eq!(reasons, [DIFFERENT.0, DIFFERENT.0, missing]);
    }

    #[test]
    fn what_has_to_stay_is_refused_whatever_the_window_asked_for() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        for name in ["Windows/a", "Documents/a", "first", "folder/linked"] {
            write(&root.join(name), 10);
        }
        fs::hard_link(root.join("first"), root.join("second")).unwrap();
        fs::hard_link(root.join("folder/linked"), root.join("third")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("first"), root.join("shortcut")).unwrap();
        let mut items = vec![
            item(root.join("Windows/a"), false, 10, 1),
            item(root.join("Windows"), true, 10, 1),
            item(root.join("Documents"), true, 10, 1),
            item(root.join("first"), false, 10, 1),
            item(root.join("folder"), true, 10, 1),
            // A folder isn't a file, and the other way round.
            item(root.join("folder"), false, 10, 1),
            item(root.join("third"), true, 10, 1),
        ];
        if cfg!(unix) {
            items.push(item(root.join("shortcut"), false, 10, 1));
        }
        let (out, gone) = run(root, &items, None);
        assert_eq!((out.removed, out.skipped), (0, items.len() as u64));
        assert!(gone.is_empty());
        let reasons: Vec<_> = out.skips.iter().map(|skip| skip.reason).collect();
        assert_eq!(reasons[..4], [GUARD.0, GUARD.0, GUARD.0, LINKED.0]);
        // What is in one of these folders can go.
        let inside = item(root.join("Documents/a"), false, 10, 1);
        assert_eq!(run(root, &[inside], None).0.removed, 1);
    }

    #[test]
    fn an_item_too_large_for_the_recycle_bin_needs_a_yes() {
        if platform::inconclusive_without_standard_session() {
            return;
        }
        for yes in [false, true] {
            let fixture = Fixture::new();
            let root = &fixture.0;
            write(&root.join("film"), 500);
            write(&root.join("project/more/b"), 30);
            let items = [
                item(root.join("film"), false, 500, 1),
                item(root.join("project"), true, 30, 1),
            ];
            let (out, gone) = run(root, &items, Some(yes));
            let expected = if yes { (2, 0, 530) } else { (0, 2, 0) };
            let done = (out.removed, out.skipped, out.bytes);
            assert_eq!(done, expected, "{:?}", out.skips);
            assert_eq!(gone.len(), if yes { 2 } else { 0 });
            assert_eq!(root.join("film").exists(), !yes);
            assert_eq!(root.join("project/more/b").exists(), !yes);
        }
    }

    #[test]
    fn a_stop_leaves_the_rest() {
        let fixture = Fixture::new();
        let root = &fixture.0;
        write(&root.join("a"), 5);
        write(&root.join("b"), 5);
        let stop = Arc::new(AtomicBool::new(false));
        let file = |path: &Path, _: &fs::File| {
            stop.store(true, Ordering::Relaxed);
            fs::remove_file(path)
        };
        let folder: Transfer<'_> = &|_, _, _| panic!("no folder was chosen");
        let items = ["a", "b"].map(|name| item(root.join(name), false, 5, 1));
        let none = Guarded::of(&[], &[]);
        let watch = (&stop, &Progress::default());
        let (out, gone) = recycle_with(&items, &none, watch, file, folder, |_, _| false);
        assert_eq!((out.removed, out.skipped, gone.len()), (1, 1, 1));
        assert_eq!(out.skips[0].reason, CANCELLED.0);
        assert!(root.join("b").exists());
    }
}
