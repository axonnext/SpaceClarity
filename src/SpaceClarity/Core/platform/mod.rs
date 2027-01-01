//! Operating-system services. Interactive decisions are supplied by the caller.
/// Read-only Shell metadata. These strings are for display only, never cleanup targets.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BinItem {
    /// Opaque absolute Shell PIDL used only for comparisons in this live session.
    pub identity: Vec<u8>,
    pub name: String,
    /// Empty when Windows does not expose the original location.
    pub original_folder: String,
    pub bytes: Option<u64>,
    /// None when Windows did not report whether the item is a folder.
    pub folder: Option<bool>,
}

impl BinItem {
    /// Only an item whose type is known can be chosen for permanent
    /// deletion, so a folder is never removed as if it were a file.
    pub fn selectable(&self) -> bool {
        self.folder.is_some()
    }
}

/// Outcomes are in the same order as the reviewed items, including duplicates
/// of a display name. Only the live Shell identities determine membership.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BinStatus {
    Removed,
    Retained,
    Unverified,
}

#[derive(Debug)]
pub struct BinRemoval {
    pub bytes: u64,
    pub states: Vec<BinStatus>,
}

pub(crate) mod compression;
mod estimate;
pub(crate) mod owner;
mod spaces;
pub use spaces::{drive_spaces, known_drive_spaces, late_drive_space};
// The registration policy is also tested against an in-memory backend.
pub(crate) mod startup;

/// The same path, with this system's own separators between its folders.
/// Windows takes `C:\Users/Alex` too, and locations joined from
/// `Google/Chrome`, registered by Steam or typed in a command can have both.
pub(crate) fn native(path: &std::path::Path) -> std::path::PathBuf {
    path.components().collect()
}

/// A program that runs, with the number of the one that started it.
#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Running {
    pub id: u32,
    pub parent: u32,
    /// The name of its file.
    pub name: String,
}

/// How the computer is powered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Mains,
    Battery,
    /// Windows is saving the battery.
    Saver,
}

/// Processor time since the computer started, added up over every processor.
#[derive(Clone, Copy, Debug)]
pub struct ProcessorTime {
    pub total: u64,
    pub idle: u64,
    /// The part of it that went to this program.
    pub own: u64,
}

#[cfg(windows)]
mod win;
#[cfg(windows)]
pub use win::*;

#[cfg(not(windows))]
mod other {
    use std::{
        io,
        path::{Path, PathBuf},
    };

    fn unsupported<T>() -> io::Result<T> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "This feature requires Windows",
        ))
    }

    pub fn recycle_bin_totals() -> io::Result<(u64, u64)> {
        unsupported()
    }
    pub fn bin_items(
        _: &std::sync::atomic::AtomicBool,
    ) -> io::Result<(Vec<super::BinItem>, (u64, u64))> {
        unsupported()
    }
    pub fn delete_bin_items(
        _: &[super::BinItem],
        _: &std::sync::atomic::AtomicBool,
    ) -> io::Result<super::BinRemoval> {
        unsupported()
    }
    pub fn recycle_file_checked(_: &Path, _: &std::fs::File) -> io::Result<()> {
        unsupported()
    }
    pub fn recycle_folder_checked(
        _: &Path,
        _: &std::fs::File,
        _: std::sync::Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> io::Result<()> {
        unsupported()
    }
    pub fn steam_uninstall(_: u32) -> io::Result<()> {
        unsupported()
    }
    pub fn windows_storage() -> io::Result<()> {
        unsupported()
    }
    pub fn open_licence() -> io::Result<()> {
        unsupported()
    }
    pub fn open_help() -> io::Result<()> {
        unsupported()
    }
    pub fn update_state() -> io::Result<bool> {
        Ok(false)
    }
    pub fn set_hibernation(_: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn open_folder(_: &Path) -> io::Result<()> {
        unsupported()
    }
    pub fn elevation() -> io::Result<bool> {
        unsupported()
    }
    pub fn standard_session_blocked() -> bool {
        false
    }
    #[cfg(test)]
    pub fn inconclusive_without_standard_session() -> bool {
        false
    }
    pub fn restart_as_admin(_: bool) -> io::Result<()> {
        unsupported()
    }
    pub fn local_capacity_drive(_: &Path) -> bool {
        false
    }
    pub fn drives() -> Vec<PathBuf> {
        Vec::new()
    }
    pub fn disk_space(_: &Path) -> io::Result<(u64, u64)> {
        unsupported()
    }
    pub fn system_drive() -> PathBuf {
        PathBuf::from("/")
    }
    pub fn long_path(path: &Path) -> PathBuf {
        path.to_owned()
    }
    pub fn idle_seconds() -> u64 {
        0
    }
    pub fn on_ac_power() -> bool {
        false
    }
    pub fn power() -> super::Power {
        super::Power::Mains
    }
    pub fn processor_time() -> Option<super::ProcessorTime> {
        None
    }
    pub fn work_in_background() {}
    pub fn seek_penalty(_: &Path) -> Option<bool> {
        Some(false)
    }
    pub fn money(amount: f64) -> String {
        format!("${amount:.2}")
    }
    pub fn hard_links(_: char) -> bool {
        true
    }
    pub(crate) fn symbolic_link(target: &Path, link: &Path) -> io::Result<()> {
        std::os::unix::fs::symlink(target, link)
    }
    pub(crate) fn symbolic_links() -> bool {
        true
    }
}

#[cfg(not(windows))]
pub use other::*;

/// Whether Windows refused a symbolic link because the account isn't allowed
/// to make any, rather than because of the file or its drive.
pub(crate) fn links_refused(error: &std::io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(1314)
}

/// A Win32 error string, quota warning or generic "file too large" result
/// is never sufficient to ask for destructive fallback. Only the Shell
/// adapter constructs this marker after verifying the original still exists.
#[derive(Debug)]
struct RecycleTooLarge;
impl std::fmt::Display for RecycleTooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The selected item is too large for the Recycle Bin.")
    }
}
impl std::error::Error for RecycleTooLarge {}

#[cfg(any(windows, test))]
pub(crate) fn oversized_error() -> std::io::Error {
    std::io::Error::other(RecycleTooLarge)
}

pub(crate) fn recycle_too_large(error: &std::io::Error) -> bool {
    error.get_ref().is_some_and(|e| e.is::<RecycleTooLarge>())
}

pub(crate) fn ask_oversized(
    error: &std::io::Error,
    path: &std::path::Path,
    bytes: u64,
    folder: bool,
    ask: impl FnOnce(&str) -> bool,
) -> bool {
    use crate::Core::{format_bytes, localise::t, spacemap::safe_display};
    if !recycle_too_large(error) {
        return false;
    }
    // A misleading, truncated or directionally spoofed path cannot identify
    // an item for a second, irreversible decision.
    let Some(name) = path.to_str() else {
        return false;
    };
    if name.is_empty() || safe_display(name) != name {
        return false;
    }
    let reason = if folder {
        t("This folder is too large for the Recycle Bin.")
    } else {
        t("This file is too large for the Recycle Bin.")
    };
    ask(&format!(
        "{reason}\n\n{name}\n{}  ({bytes} B)\n\n{}",
        format_bytes(bytes),
        t("Permanently delete this item? This cannot be undone.")
    ))
}

// Retry only transient Win32 token-query failures. Never substitute a privilege
// level for an error or keep a stale answer after a failed check.
#[cfg(any(windows, test))]
fn checked_elevation(mut query: impl FnMut() -> std::io::Result<bool>) -> std::io::Result<bool> {
    for wait in [5, 20] {
        match query() {
            // ERROR_NOT_ENOUGH_MEMORY, ERROR_OUTOFMEMORY, ERROR_BUSY,
            // ERROR_RETRY and ERROR_NO_SYSTEM_RESOURCES.
            Err(e) if matches!(e.raw_os_error(), Some(8 | 14 | 170 | 1237 | 1450)) => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
            }
            result => return result,
        }
    }
    query()
}

/// T is a freshly enumerated Shell item on Windows and a harmless token in tests.
#[cfg(any(windows, test))]
struct BinSnapshot<T> {
    bytes: u64,
    items: Vec<(BinItem, T)>,
}

/// What happened to a checked selection at the hand-over to Windows.
#[cfg(any(windows, test))]
enum Handoff {
    /// A stop request came first. Nothing reached Windows.
    Cancelled,
    /// Windows received the batch, or preparing it failed. Either way the
    /// Recycle Bin must be read again before reporting anything.
    Attempted(std::io::Result<()>),
}

/// Queue each target, then submit the batch once. A stop request is honoured
/// before every item and one last time immediately before submission. A
/// queued batch that is never submitted is discarded with its owner.
#[cfg(any(windows, test))]
fn submit_batch<T>(
    targets: &[&T],
    stopped: &dyn Fn() -> bool,
    mut enqueue: impl FnMut(&T) -> std::io::Result<()>,
    submit: impl FnOnce() -> std::io::Result<()>,
) -> Handoff {
    for &target in targets {
        if stopped() {
            return Handoff::Cancelled;
        }
        if let Err(e) = enqueue(target) {
            return Handoff::Attempted(Err(e));
        }
    }
    if stopped() {
        return Handoff::Cancelled;
    }
    Handoff::Attempted(submit())
}

/// Validate the entire selection before passing *any* live object to the Shell.
/// Never reconstruct an object from a name, a stored PIDL, or a report.
/// `stop` is the cleanup's own stop request. It applies until submission.
#[cfg(any(windows, test))]
fn checked_bin_delete<T>(
    selected: &[BinItem],
    stop: &std::sync::atomic::AtomicBool,
    mut read: impl FnMut(&std::sync::atomic::AtomicBool) -> std::io::Result<BinSnapshot<T>>,
    remove: impl FnOnce(&[&T], &dyn Fn() -> bool) -> Handoff,
) -> std::io::Result<BinRemoval> {
    use std::{
        collections::HashMap,
        io::{Error, ErrorKind},
        sync::atomic::{AtomicBool, Ordering},
    };
    let changed = || Error::other("The Recycle Bin changed. Reopen it and review your selection.");
    if selected.is_empty() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let before = read(stop)?;
    let mut remaining = HashMap::with_capacity(before.items.len());
    for (item, object) in &before.items {
        if item.identity.is_empty()
            || remaining
                .insert(item.identity.as_slice(), (item, object))
                .is_some()
        {
            return Err(changed());
        }
    }
    let mut targets = Vec::with_capacity(selected.len());
    for expected in selected {
        // Removing the key also rejects repeated selections.
        let (actual, object) = remaining
            .remove(expected.identity.as_slice())
            .ok_or_else(changed)?;
        if actual != expected || !actual.selectable() {
            return Err(changed());
        }
        targets.push(object);
    }

    // A stop request that arrived while the selection was being read and
    // queued keeps the whole batch from Windows.
    let stopped = || stop.load(Ordering::Relaxed);
    let submitted = match remove(&targets, &stopped) {
        Handoff::Cancelled => return Err(ErrorKind::Interrupted.into()),
        Handoff::Attempted(result) => result.is_ok(),
    };
    // Re-read once even on a Shell error or a later stop request. An
    // interrupted batch may have removed some items. Never retry it or
    // claim unverified removals.
    let after = read(&AtomicBool::new(false))?;
    let mut checked: HashMap<_, _> = selected
        .iter()
        .enumerate()
        .map(|(i, item)| (item.identity.as_slice(), i))
        .collect();
    let mut states = vec![BinStatus::Unverified; selected.len()];
    let mut unrelated_change = false;
    let mut seen = std::collections::HashSet::with_capacity(after.items.len());
    for (item, _) in &after.items {
        if item.identity.is_empty() || !seen.insert(item.identity.as_slice()) {
            return Err(changed());
        }
        if let Some(i) = checked.remove(item.identity.as_slice()) {
            if item != &selected[i] {
                return Err(changed());
            }
            states[i] = BinStatus::Retained;
        } else {
            // Other programs can add or restore files during a Shell operation.
            // Retain verified survivors, but do not credit an ambiguous removal
            // or an aggregate change to this cleanup.
            unrelated_change |= remaining
                .remove(item.identity.as_slice())
                .is_none_or(|(expected, _)| expected != item);
        }
    }
    let bytes = if submitted
        && !checked.is_empty()
        && !unrelated_change
        && remaining.is_empty()
        && let Some(bytes) = before.bytes.checked_sub(after.bytes)
    {
        for &i in checked.values() {
            states[i] = BinStatus::Removed;
        }
        bytes
    } else {
        0
    };
    Ok(BinRemoval { bytes, states })
}

#[cfg(test)]
mod tests {
    use super::{
        BinItem, BinSnapshot, BinStatus, Handoff, checked_bin_delete, checked_elevation,
        submit_batch,
    };
    use std::{
        cell::Cell,
        io,
        sync::atomic::{AtomicBool, Ordering},
    };

    fn submitted(result: io::Result<()>) -> Handoff {
        Handoff::Attempted(result)
    }

    #[test]
    fn only_a_specific_shell_size_failure_allows_an_item_prompt() {
        use super::{ask_oversized, oversized_error};
        use std::path::Path;
        let path = Path::new(r"D:\Test\one.bin");
        for error in [
            io::Error::from_raw_os_error(223), // ERROR_FILE_TOO_LARGE
            io::Error::from_raw_os_error(0x8027_0037u32 as i32),
            io::Error::from_raw_os_error(5),
            io::Error::other(oversized_error().to_string()),
        ] {
            assert!(!ask_oversized(&error, path, 10, false, |_| panic!()));
        }
        let too_big = oversized_error();
        for invalid in ["", "a\nb", "a\u{202e}b"] {
            assert!(!ask_oversized(
                &too_big,
                Path::new(invalid),
                10,
                false,
                |_| panic!()
            ));
        }
        let long = format!(r"D:\{}one.bin", "Archive\\".repeat(90));
        assert!(!ask_oversized(
            &too_big,
            Path::new(&long),
            64,
            false,
            |message| {
                assert!(message.contains(&long));
                false
            }
        ));
        for folder in [false, true] {
            for answer in [false, true] {
                assert_eq!(
                    ask_oversized(&too_big, path, 8192, folder, |message| {
                        assert!(message.contains(path.to_str().unwrap()));
                        assert!(message.contains("8192 B"));
                        assert!(message.contains(if folder { "folder" } else { "file" }));
                        assert!(message.contains("cannot be undone"));
                        answer
                    }),
                    answer
                );
            }
            // A declined callback must never authorise deletion.
            assert!(!ask_oversized(&too_big, path, 8192, folder, |_| false));
        }
    }

    fn item(id: u8) -> BinItem {
        BinItem {
            identity: vec![id],
            name: "same.txt".into(),
            original_folder: "Downloads".into(),
            bytes: Some(8),
            folder: Some(false),
        }
    }

    fn snapshot(ids: &[u8]) -> BinSnapshot<u8> {
        BinSnapshot {
            bytes: ids.len() as u64 * 8,
            items: ids.iter().map(|&id| (item(id), id)).collect(),
        }
    }

    #[test]
    fn bin_delete_passes_only_checked_live_objects_even_with_duplicate_names() {
        let mut views = [snapshot(&[1, 2, 3, 4]), snapshot(&[4, 2])].into_iter();
        let result = checked_bin_delete(
            &[item(3), item(1)],
            &AtomicBool::new(false),
            |_| Ok(views.next().unwrap()),
            |targets, _| {
                assert_eq!(targets, &[&3, &1]);
                submitted(Ok(()))
            },
        );
        let result = result.unwrap();
        assert_eq!(result.bytes, 16);
        assert_eq!(result.states, [BinStatus::Removed; 2]);
        assert_eq!(views.len(), 0);
    }

    #[test]
    fn bin_delete_preflights_every_target_before_submitting_any() {
        let mut changed = item(2);
        changed.original_folder = "Elsewhere".into();
        for selected in [
            vec![],
            vec![item(1), item(3)],
            vec![item(1), changed],
            vec![item(1), item(1)],
        ] {
            assert!(
                checked_bin_delete(
                    &selected,
                    &AtomicBool::new(false),
                    |_| Ok(snapshot(&[1, 2])),
                    |_, _| panic!()
                )
                .is_err()
            );
        }
        assert!(
            checked_bin_delete(
                &[item(1)],
                &AtomicBool::new(false),
                |_| Ok(snapshot(&[1, 1])),
                |_, _| panic!()
            )
            .is_err()
        );
        assert!(
            checked_bin_delete(
                &[item(1)],
                &AtomicBool::new(false),
                |_| Err::<BinSnapshot<u8>, _>(io::ErrorKind::Other.into()),
                |_, _| panic!()
            )
            .is_err()
        );
    }

    #[test]
    fn unrelated_bin_changes_preserve_verified_survivors_without_crediting_bytes() {
        for ids in [vec![1, 3, 4], vec![1], vec![1, 4]] {
            let mut views = [snapshot(&[1, 2, 3]), snapshot(&ids)].into_iter();
            let result = checked_bin_delete(
                &[item(2), item(1)],
                &AtomicBool::new(false),
                |_| Ok(views.next().unwrap()),
                |_, _| submitted(Ok(())),
            )
            .unwrap();
            assert_eq!(result.bytes, 0);
            assert_eq!(result.states, [BinStatus::Unverified, BinStatus::Retained]);
            assert_eq!(views.len(), 0);
        }
    }

    #[test]
    fn bin_delete_verifies_identities_and_never_retries_a_failed_batch() {
        for ids in [vec![2, 2], vec![1, 1, 2]] {
            let mut views = [snapshot(&[1, 2]), snapshot(&ids)].into_iter();
            assert!(
                checked_bin_delete(
                    &[item(1)],
                    &AtomicBool::new(false),
                    |_| Ok(views.next().unwrap()),
                    |_, _| submitted(Ok(()))
                )
                .is_err()
            );
        }
        let mut views = [snapshot(&[1, 2, 3]), snapshot(&[2, 3])].into_iter();
        let result = checked_bin_delete(
            &[item(2), item(1)],
            &AtomicBool::new(false),
            |_| Ok(views.next().unwrap()),
            |_, _| submitted(Err(io::ErrorKind::Interrupted.into())),
        )
        .unwrap();
        assert_eq!(result.bytes, 0);
        assert_eq!(result.states, [BinStatus::Retained, BinStatus::Unverified]);
    }

    #[test]
    fn bin_partial_success_is_mapped_by_identity_in_review_order() {
        let mut views = [snapshot(&[1, 2, 3]), snapshot(&[2, 3])].into_iter();
        let result = checked_bin_delete(
            &[item(2), item(1)],
            &AtomicBool::new(false),
            |_| Ok(views.next().unwrap()),
            |_, _| submitted(Ok(())),
        )
        .unwrap();
        assert_eq!(result.bytes, 8);
        assert_eq!(result.states, [BinStatus::Retained, BinStatus::Removed]);
    }

    /// Run a deletion of items 1 and 2 from a bin holding 1, 2 and 3. `at`
    /// picks the moment the stop request arrives. Returns the result, the
    /// number of queued items, submissions and snapshots.
    fn stop_at(at: &str) -> (io::Result<Vec<BinStatus>>, usize, usize, usize) {
        let stop = AtomicBool::new(false);
        let (queued, submissions, reads) = (Cell::new(0), Cell::new(0), Cell::new(0));
        let result = checked_bin_delete(
            &[item(1), item(2)],
            &stop,
            |flag| {
                reads.set(reads.get() + 1);
                if reads.get() == 1 {
                    if at == "snapshot" {
                        stop.store(true, Ordering::Relaxed);
                    }
                    Ok(snapshot(&[1, 2, 3]))
                } else {
                    // Reconciliation always runs to completion.
                    assert!(!flag.load(Ordering::Relaxed));
                    Ok(snapshot(&[3]))
                }
            },
            |targets, stopped| {
                submit_batch(
                    targets,
                    stopped,
                    |_| {
                        queued.set(queued.get() + 1);
                        if (at == "queue" && queued.get() == 1)
                            || (at == "last item" && queued.get() == targets.len())
                        {
                            stop.store(true, Ordering::Relaxed);
                        }
                        Ok(())
                    },
                    || {
                        submissions.set(submissions.get() + 1);
                        if at == "submission" {
                            stop.store(true, Ordering::Relaxed);
                        }
                        Ok(())
                    },
                )
            },
        );
        (
            result.map(|removal| removal.states),
            queued.get(),
            submissions.get(),
            reads.get(),
        )
    }

    #[test]
    fn an_item_of_unknown_type_is_never_deleted() {
        let mut unknown = snapshot(&[1, 2]);
        unknown.items[0].0.folder = None;
        let mut selected = item(1);
        selected.folder = None;
        let result = checked_bin_delete(
            &[selected],
            &AtomicBool::new(false),
            |_| Ok(snapshot_like(&unknown)),
            |_, _| panic!("an unknown type must never reach Windows"),
        );
        assert!(result.is_err());
        // The type became unknown after the item was chosen.
        let result = checked_bin_delete(
            &[item(1)],
            &AtomicBool::new(false),
            |_| Ok(snapshot_like(&unknown)),
            |_, _| panic!("a changed type must never reach Windows"),
        );
        assert!(result.is_err());
    }

    fn snapshot_like(view: &BinSnapshot<u8>) -> BinSnapshot<u8> {
        BinSnapshot {
            bytes: view.bytes,
            items: view.items.clone(),
        }
    }

    #[test]
    fn a_stop_request_before_submission_keeps_the_batch_from_windows() {
        for (at, expected_queued) in [("snapshot", 0), ("queue", 1), ("last item", 2)] {
            let (result, queued, submissions, reads) = stop_at(at);
            assert_eq!(
                result.unwrap_err().kind(),
                io::ErrorKind::Interrupted,
                "{at}"
            );
            assert_eq!(
                (queued, submissions, reads),
                (expected_queued, 0, 1),
                "{at}"
            );
        }
    }

    #[test]
    fn a_stop_request_after_submission_still_reconciles_the_bin() {
        let (result, queued, submissions, reads) = stop_at("submission");
        assert_eq!(result.unwrap(), [BinStatus::Removed; 2]);
        assert_eq!((queued, submissions, reads), (2, 1, 2));
        let (result, _, submissions, reads) = stop_at("never");
        assert_eq!(result.unwrap(), [BinStatus::Removed; 2]);
        assert_eq!((submissions, reads), (1, 2));
    }

    #[test]
    fn a_failed_enqueue_is_reconciled_without_submitting() {
        let stop = AtomicBool::new(false);
        let (submissions, reads) = (Cell::new(0), Cell::new(0));
        let result = checked_bin_delete(
            &[item(1), item(2)],
            &stop,
            |_| {
                reads.set(reads.get() + 1);
                Ok(snapshot(&[1, 2]))
            },
            |targets, stopped| {
                submit_batch(
                    targets,
                    stopped,
                    |_| Err(io::ErrorKind::Other.into()),
                    || {
                        submissions.set(submissions.get() + 1);
                        Ok(())
                    },
                )
            },
        )
        .unwrap();
        assert_eq!(result.states, [BinStatus::Retained; 2]);
        assert_eq!((submissions.get(), reads.get()), (0, 2));
    }

    #[test]
    fn a_transient_token_error_recovers_only_on_a_verified_answer() {
        for elevated in [false, true] {
            let mut calls = 0;
            let answer = checked_elevation(|| {
                calls += 1;
                if calls == 1 {
                    Err(io::Error::from_raw_os_error(1237))
                } else {
                    Ok(elevated)
                }
            });
            assert_eq!(answer.unwrap(), elevated);
            assert_eq!(calls, 2);
        }
    }

    #[test]
    fn a_failed_token_check_preserves_the_error_and_bounds_retries() {
        for (code, expected) in [(5, 1), (6, 1), (170, 3), (1450, 3)] {
            let mut calls = 0;
            let result = checked_elevation(|| {
                calls += 1;
                Err(io::Error::from_raw_os_error(code))
            });
            assert_eq!(result.unwrap_err().raw_os_error(), Some(code));
            assert_eq!(calls, expected);
        }
    }
}
