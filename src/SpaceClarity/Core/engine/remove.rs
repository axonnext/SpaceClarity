//! Remove reviewed files for good, on several threads. Every file is still
//! opened by itself, compared with its review and removed through that same
//! handle. Only the waiting is shared.
use super::*;
use crate::Core::threads::{self, Lanes};
use std::{sync::Mutex, sync::PoisonError, time::Instant};

/// Files that one thread removes at a time.
const BATCH: usize = 32;
/// How long an answer from Windows Update holds.
const UPDATE_CHECK: Duration = Duration::from_secs(2);

/// Where the files are. The pins keep the folder above them in place.
pub(super) struct Location<'a> {
    pub(super) rule: &'a Rule,
    pub(super) pins: &'a CleanupPins<'a>,
    pub(super) cancel: &'a AtomicBool,
    pub(super) include_readonly_caches: bool,
}

/// Do `work` for each item in a folder. The results are in the order of the
/// items.
pub(super) fn each<T: Sync, R: Send>(
    folder: &Path,
    items: &[T],
    work: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let mut lanes = Lanes::default();
    let lane = lanes.drive(folder);
    let batches: Vec<_> = items.chunks(BATCH).collect();
    threads::map_lanes(
        lanes.media,
        batches.len(),
        |_| lane,
        |batch| batches[batch].iter().map(&work).collect::<Vec<_>>(),
    )
    .into_iter()
    .flatten()
    .collect()
}

/// Folders by their depth, the innermost first. None of them is inside
/// another one of the same level, so they don't have to wait for each other.
pub(super) fn levels<'a>(folders: impl Iterator<Item = &'a Entry>) -> Vec<Vec<&'a Entry>> {
    let depth = |entry: &Entry| entry.path.components().count();
    let mut folders: Vec<_> = folders.map(|folder| (depth(folder), folder)).collect();
    folders.sort_by_key(|&(depth, _)| std::cmp::Reverse(depth));
    let mut levels: Vec<(usize, Vec<&'a Entry>)> = Vec::new();
    for (depth, folder) in folders {
        match levels.last_mut() {
            Some((last, level)) if *last == depth => level.push(folder),
            _ => levels.push((depth, vec![folder])),
        }
    }
    levels.into_iter().map(|(_, level)| level).collect()
}

/// Refresh the answer during longer runs. Do not stop Windows services, change
/// permissions or force an update cache open when its state is unknown.
#[derive(Default)]
struct Updates {
    checked: Option<Instant>,
    blocked: Option<Explanation>,
}

impl Updates {
    fn blocked(&mut self, state: impl FnOnce() -> io::Result<bool>) -> Option<Explanation> {
        if self.blocked.is_none()
            && self
                .checked
                .is_none_or(|last| last.elapsed() >= UPDATE_CHECK)
        {
            self.blocked = update_blocked(state());
            self.checked = Some(Instant::now());
        }
        self.blocked
    }
}

pub(super) fn files(
    location: &Location<'_>,
    entries: &[Entry],
    progress: Option<&Progress>,
) -> Vec<Result<(), Explanation>> {
    let &Location {
        rule,
        pins,
        cancel,
        include_readonly_caches,
    } = location;
    if rule.action == Action::OwnFiles {
        // These only ever go to the Recycle Bin.
        return vec![Err(GUARD); entries.len()];
    }
    let updates = matches!(
        rule.windows_target(),
        Some(WindowsTarget::Updates | WindowsTarget::Delivery)
    )
    .then(Mutex::<Updates>::default);
    each(&rule.path, entries, |entry| {
        if stopped(cancel) {
            return Err(CANCELLED);
        }
        if let Some(updates) = &updates {
            // Every thread waits for the answer. None goes on with an old one.
            let blocked = updates
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .blocked(platform::update_state);
            if let Some(reason) = blocked {
                return Err(reason);
            }
            if stopped(cancel) {
                return Err(CANCELLED);
            }
        }
        let result = inspect_pinned(rule, entry, pins, false, include_readonly_caches);
        if let Some(p) = progress {
            p.advance(1);
        }
        result.map_err(|e| removal_failure(rule, &e, cancel))
    })
}

/// Remove folders that this cleanup emptied, the innermost first. `touched`
/// holds the folders that something was removed from. Directories which still
/// contain new, locked or excluded files stay. Returns whether a read-only
/// folder was kept.
pub(super) fn folders<'a>(
    location: &Location<'_>,
    dirs: &'a [Entry],
    touched: &mut HashSet<&'a Path>,
) -> bool {
    let inside = dirs.iter().filter(|dir| {
        dir.path != location.rule.path && catalog::removes_folder(location.rule, &dir.path)
    });
    let mut kept_readonly = false;
    for level in levels(inside) {
        if stopped(location.cancel) {
            break;
        }
        // Explorer may use the marker for folder customisation. Do not
        // silently discard it or treat a folder as a read-only cache file.
        let (kept, level): (Vec<_>, Vec<_>) = level
            .into_iter()
            .filter(|dir| touched.remove(dir.path.as_path()))
            .partition(|dir| dir.stamp.readonly);
        kept_readonly |= !kept.is_empty();
        let removed = each(&location.rule.path, &level, |dir| {
            !stopped(location.cancel)
                && inspect_pinned(location.rule, dir, location.pins, false, false).is_ok()
        });
        for (dir, removed) in level.into_iter().zip(removed) {
            if removed && let Some(parent) = dir.path.parent() {
                touched.insert(parent);
            }
        }
    }
    kept_readonly
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_update_that_starts_stops_the_rest_and_an_answer_is_used_for_a_while() {
        let mut updates = Updates::default();
        let mut asked = 0;
        for _ in 0..3 {
            let state = || {
                asked += 1;
                Ok(false)
            };
            assert!(updates.blocked(state).is_none());
        }
        assert_eq!(asked, 1);
        // The answer is old by now. Windows Update has started.
        updates.checked = Some(Instant::now() - UPDATE_CHECK);
        let reason = updates.blocked(|| Ok(true)).unwrap();
        assert_eq!(Some(reason), update_blocked(Ok(true)));
        // Nothing asks again. Files that are left stay.
        updates.checked = None;
        assert_eq!(updates.blocked(|| unreachable!()), Some(reason));
        // An answer that can't be read is never taken for a quiet one.
        let mut updates = Updates::default();
        let unknown = || Err(io::ErrorKind::PermissionDenied.into());
        assert!(updates.blocked(unknown).is_some());
    }
}
