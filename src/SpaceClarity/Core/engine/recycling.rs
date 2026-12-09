//! A failed recycle is never permission to delete. The one exception requires
//! a distinct Shell size-limit result and the user's consent for that item.
use super::*;

pub(super) type Verify = Arc<dyn Fn() -> bool + Send + Sync>;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Destination {
    Recycled,
    ConfirmedPermanent,
}

fn request(
    cancel: &AtomicBool,
    attempt: impl FnOnce() -> io::Result<()>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> io::Result<Destination> {
    if stopped(cancel) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    match attempt() {
        Ok(()) => Ok(Destination::Recycled),
        Err(error) => {
            if !platform::recycle_too_large(&error) || stopped(cancel) || !ask(&error) {
                return Err(error);
            }
            if stopped(cancel) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            Ok(Destination::ConfirmedPermanent)
        }
    }
}

/// Both attempts use independently opened file handles. The file may be
/// replaced while the size-limit dialog is visible, even on the same volume.
pub(super) fn download(
    rule: &Rule,
    entry: &Entry,
    cancel: &AtomicBool,
    attempt: impl FnOnce() -> io::Result<()>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> io::Result<Destination> {
    if !rule.action.is_download() || rule.path != entry.path || entry.stamp.directory {
        return Err(changed());
    }
    let destination = request(cancel, attempt, ask)?;
    if destination == Destination::ConfirmedPermanent {
        inspect_live(rule, entry, false, false)?;
    }
    Ok(destination)
}

/// Check the entire reviewed namespace, including empty directories. A
/// matching total, directory timestamp or file identity alone is insufficient.
fn unchanged(review: &Review, cancel: &AtomicBool, shell: bool) -> bool {
    let Review::Files {
        reviewed,
        protected,
        root,
        entries,
        dirs,
        ..
    } = review
    else {
        return false;
    };
    let path = &reviewed.path;
    let root_matches = || open(path, Access::Inventory).is_ok_and(|(_, current)| current == *root);
    if stopped(cancel) || !reviewed.leftover_target() || !root_matches() {
        return false;
    }
    let frame = if shell {
        Frame::open_recycle_root(path)
    } else {
        Frame::open(path, 0, None)
    };
    let Ok(frame) = frame else { return false };
    let mut pending: HashMap<_, _> = entries
        .iter()
        .chain(dirs)
        .map(|e| (e.path.as_path(), &e.stamp))
        .collect();
    if pending.len() != entries.len() + dirs.len() || entries.is_empty() {
        return false;
    }
    // The regular inventory reader permits sharing. Probe each child using
    // recycle access as well to reject locked files and active writers.
    let result = walk(
        frame,
        Walk::Leftover(protected, reviewed.min_age_days),
        cancel,
        None,
        |path, stamp, _| {
            if pending.remove(path.as_path()) != Some(&stamp)
                || !open(&path, Access::Recycle).is_ok_and(|(_, current)| current == stamp)
            {
                return None;
            }
            Some(())
        },
    );
    result.is_some() && pending.is_empty() && root_matches() && !stopped(cancel)
}

/// Caller holds the root's parent chain for the entire operation. Only the
/// reviewed root is passed to Windows and it gets one normal Restore entry.
pub(super) fn folder(
    row: &Finding,
    cancel: &Arc<AtomicBool>,
    transfer: impl FnOnce(&Path, &fs::File, Verify) -> io::Result<()>,
    ask: impl FnOnce(&io::Error) -> bool,
) -> io::Result<Destination> {
    let Review::Files {
        reviewed,
        root,
        entries,
        ..
    } = &*row.review
    else {
        return Err(changed());
    };
    let path = &reviewed.path;
    if !reviewed.leftover_target()
        || rule_key(reviewed) != rule_key(&row.rule)
        || row.files != entries.len() as u64
        || row.bytes
            != entries
                .iter()
                .fold(0u64, |sum, e| sum.saturating_add(e.stamp.bytes))
    {
        return Err(changed());
    }
    let (handle, current) = open(path, Access::Recycle)?;
    if current != *root
        || !current.directory
        || !current.cleanup_allowed()
        || !unchanged(&row.review, cancel, false)
    {
        return Err(changed());
    }
    let review = Arc::clone(&row.review);
    // Shell callbacks own their data. They never capture a borrowed UI or
    // worker pointer. The final rewalk happens immediately before the move.
    let token = Arc::clone(cancel);
    let verify: Verify = Arc::new(move || {
        catalog::with_user_access(|| unchanged(&review, &token, true)).unwrap_or(false)
    });
    let destination = request(cancel, || transfer(path, &handle, verify), ask)?;
    if destination == Destination::ConfirmedPermanent && !unchanged(&row.review, cancel, false) {
        return Err(changed());
    }
    Ok(destination)
}
