//! Read-only capacity arithmetic. Only indices into a reviewed scan can leave
//! the planner. A hypothetical install, deletion or move has no filesystem API.
use crate::Core::{catalog::Action, engine::Finding};
use std::collections::BTreeSet;

pub(crate) const GIB: u64 = 1 << 30;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Drive {
    pub letter: char,
    pub free: u64,
    pub total: u64,
    // A volume GUID distinguishes real drives from additional letters for
    // the same volume. Unknown identities cannot be transfer endpoints.
    pub volume: Option<String>,
}

pub(crate) fn letter(path: &std::path::Path) -> Option<char> {
    let name = path.to_str()?;
    let path = name.strip_prefix(r"\\?\").unwrap_or(name).as_bytes();
    match path {
        [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic() => {
            Some(char::from(drive.to_ascii_uppercase()))
        }
        _ => None,
    }
}

#[cfg(windows)]
pub(crate) fn volume_id(letter: char) -> Option<String> {
    use windows_sys::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    let mut name = [0u16; 64];
    // SAFETY: the local drive root is terminated and the writable buffer has
    // exactly the number of UTF-16 code units passed to the synchronous call.
    if unsafe {
        GetVolumeNameForVolumeMountPointW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32)
    } == 0
    {
        return None;
    }
    let end = name.iter().position(|&u| u == 0)?;
    String::from_utf16(&name[..end])
        .ok()
        .map(|s| s.to_ascii_lowercase())
}

#[cfg(not(windows))]
pub(crate) fn volume_id(_: char) -> Option<String> {
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exclusion {
    ReviewOnly,
    Recycling,
    Unknown,
    Protected,
}

#[derive(Clone, Debug)]
pub(crate) struct Candidate {
    pub index: usize,
    pub bytes: u64,
    pub automatic: bool,
    pub exclusion: Option<Exclusion>,
}

pub(crate) fn candidates(
    findings: &[Finding],
    drive: &Drive,
    recycle: bool,
    protected: &BTreeSet<String>,
) -> Vec<Candidate> {
    let mut seen = BTreeSet::new();
    let mut rows = Vec::new();
    for (index, finding) in findings.iter().enumerate() {
        let r = &finding.rule;
        if letter(&r.path) != Some(drive.letter) || !seen.insert(&r.path) {
            continue;
        }
        let bytes = finding.allocated_bytes().unwrap_or(0);
        let exclusion = if !r.action.removes_files()
            || (r.requires_review() && !r.action.is_download())
            || finding.readonly_files() > 0
        {
            Some(Exclusion::ReviewOnly)
        } else if r.action.recycles(recycle) {
            Some(Exclusion::Recycling)
        } else if bytes == 0 || bytes > drive.total.saturating_sub(drive.free) {
            Some(Exclusion::Unknown)
        } else if protected.contains(&r.group) {
            Some(Exclusion::Protected)
        } else {
            None
        };
        rows.push(Candidate {
            index,
            bytes,
            exclusion,
            automatic: r.auto_selectable(),
        });
    }
    rows.sort_by_key(|r| {
        (
            r.exclusion.is_some(),
            !r.automatic,
            std::cmp::Reverse(r.bytes),
            r.index,
        )
    });
    rows
}

/// A requested free-space target stays on disk. A planned installation or
/// download consumes its size in addition to the reserve.
pub(crate) fn target(size: u64, reserve: u64, free_only: bool) -> u64 {
    if free_only {
        size.max(reserve)
    } else {
        size.saturating_add(reserve)
    }
}

pub(crate) fn caches_only(rows: &mut Vec<Candidate>, findings: &[Finding]) {
    rows.retain(|row| findings[row.index].rule.action == Action::Cache);
}

/// Use the fewest largest low-risk locations, preferring the smallest single
/// location that covers the remaining gap. Personal data stays manual.
pub(crate) fn suggest(rows: &[Candidate], mut shortfall: u64) -> BTreeSet<usize> {
    let mut eligible: Vec<_> = rows
        .iter()
        .filter(|r| r.exclusion.is_none() && r.automatic)
        .collect();
    eligible.sort_by_key(|r| (r.bytes, r.index));
    let mut result = BTreeSet::new();
    while shortfall > 0 && !eligible.is_empty() {
        let index = eligible
            .partition_point(|r| r.bytes < shortfall)
            .min(eligible.len() - 1);
        let row = eligible.swap_remove(index);
        result.insert(row.index);
        shortfall = shortfall.saturating_sub(row.bytes);
        // When a single row was large enough we're done. Otherwise we popped
        // the last (largest) row and the remainder is still sorted.
    }
    result
}

pub(crate) fn selected_size(rows: &[Candidate], selected: &BTreeSet<usize>) -> u64 {
    rows.iter()
        .filter(|r| r.exclusion.is_none() && selected.contains(&r.index))
        .fold(0u64, |sum, r| sum.saturating_add(r.bytes))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Scenario {
    pub add: u64,
    pub delete: u64,
    pub transfer: u64,
    pub destination: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlanError {
    Source,
    Destination,
    Space,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Projection {
    pub free: u64,
    pub shortfall: u64,
}

/// Manual inputs describe *allocated* GiB on disk. A move consumes exactly the
/// same amount on its destination as it frees on the source. Calculations use
/// original usage, so incoming bytes cannot also be counted as outgoing space.
pub(crate) fn project(
    drives: &[Drive],
    changes: &[Scenario],
    reserve: u64,
) -> Result<Vec<Projection>, PlanError> {
    if drives.len() != changes.len() {
        return Err(PlanError::Destination);
    }
    let mut incoming = vec![0u128; drives.len()];
    for (i, (d, c)) in drives.iter().zip(changes).enumerate() {
        let used = d.total.checked_sub(d.free).ok_or(PlanError::Source)?;
        if u128::from(c.delete) + u128::from(c.transfer) > u128::from(used) {
            return Err(PlanError::Source);
        }
        if c.transfer > 0 {
            let to = c.destination.ok_or(PlanError::Destination)?;
            let other = drives.get(to).ok_or(PlanError::Destination)?;
            if i == to || d.volume.is_none() || other.volume.is_none() || d.volume == other.volume {
                return Err(PlanError::Destination);
            }
            incoming[to] += u128::from(c.transfer);
        }
    }
    drives
        .iter()
        .zip(changes)
        .enumerate()
        .map(|(i, (d, c))| {
            let available = u128::from(d.free) + u128::from(c.delete);
            // The destination must have room to receive the move before any of
            // its own outbound transfers are credited (no impossible cycles).
            if incoming[i] > available {
                return Err(PlanError::Space);
            }
            let free = (available + u128::from(c.transfer) - incoming[i])
                .checked_sub(u128::from(c.add))
                .ok_or(PlanError::Space)? as u64;
            Ok(Projection {
                free,
                shortfall: reserve.saturating_sub(free),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disk(letter: char, free: u64) -> Drive {
        Drive {
            letter,
            free,
            total: 100,
            volume: Some(letter.to_string()),
        }
    }
    #[test]
    fn goal_context_and_cache_strategy_are_independent() {
        assert_eq!(target(16, 5, false), 21);
        assert_eq!(target(16, 5, true), 16);
        assert_eq!(target(2, 5, true), 5);
        assert_eq!(target(u64::MAX, 1, false), u64::MAX);
        let items = crate::Core::demo::findings();
        let drive = Drive {
            total: 256 * GIB,
            free: 14 * GIB,
            ..disk('C', 0)
        };
        let mut rows = candidates(&items, &drive, false, &BTreeSet::new());
        caches_only(&mut rows, &items);
        assert!(!rows.is_empty());
        assert!(
            rows.iter()
                .all(|r| items[r.index].rule.action == Action::Cache)
        );
    }

    #[test]
    fn projection_conserves_moves_and_uses_reserve_on_every_volume() {
        let drives = [disk('C', 10), disk('D', 35), disk('E', 50)];
        let changes = [
            Scenario {
                transfer: 20,
                destination: Some(1),
                add: 8,
                delete: 2,
            },
            Scenario::default(),
            Scenario {
                transfer: 10,
                destination: Some(1),
                ..Default::default()
            },
        ];
        let p = project(&drives, &changes, 15).unwrap();
        assert_eq!(
            p.iter().map(|v| v.free).collect::<Vec<_>>(),
            vec![24, 5, 60]
        );
        assert_eq!(p[1].shortfall, 10);
    }
    #[test]
    fn projections_reject_aliases_overbooking_and_arithmetic_overflow() {
        let mut drives = [disk('C', 10), disk('D', 5)];
        let mut changes = [
            Scenario {
                transfer: 12,
                destination: Some(1),
                ..Default::default()
            },
            Scenario::default(),
        ];
        assert_eq!(project(&drives, &changes, 0), Err(PlanError::Space));
        drives[1].volume = drives[0].volume.clone();
        assert_eq!(project(&drives, &changes, 0), Err(PlanError::Destination));
        changes[0].delete = u64::MAX;
        assert_eq!(project(&drives, &changes, 0), Err(PlanError::Source));
    }
    #[test]
    fn suggestion_skips_protected_and_manual_items_and_trims_overshoot() {
        let rows = [10, 8, 4, 20, 50]
            .into_iter()
            .enumerate()
            .map(|(index, bytes)| Candidate {
                index,
                bytes,
                automatic: index != 4,
                exclusion: (index == 3).then_some(Exclusion::Protected),
            })
            .collect::<Vec<_>>();
        assert_eq!(suggest(&rows, 13), BTreeSet::from([0, 2]));
        assert!(suggest(&rows, 0).is_empty());
        assert_eq!(selected_size(&rows, &suggest(&rows, 99)), 22);
    }
    #[test]
    fn stale_review_only_or_system_rules_never_fund_automatic_suggestions() {
        let mut row = crate::Core::demo::findings().remove(0);
        let drive = Drive {
            total: 256 * GIB,
            free: 14 * GIB,
            ..disk('C', 0)
        };
        for action in [
            Action::RecycleBin,
            Action::InspectOnly,
            Action::Leftover,
            Action::LauncherProfile,
            Action::SystemTree,
            Action::File,
        ] {
            row.rule.action = action;
            row.rule.default_selected = true;
            let rows = candidates(std::slice::from_ref(&row), &drive, false, &BTreeSet::new());
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].exclusion, Some(Exclusion::ReviewOnly));
            assert!(!rows[0].automatic);
            assert!(suggest(&rows, 1).is_empty());
        }
    }

    #[test]
    fn only_live_file_removal_can_fund_a_plan() {
        let mut items = crate::Core::demo::findings();
        items.push(items[0].clone());
        let drive = Drive {
            total: 256 * GIB,
            free: 14 * GIB,
            ..disk('C', 0)
        };
        let rows = candidates(&items, &drive, true, &BTreeSet::from(["Temporary".into()]));
        assert!(rows.iter().all(|r| r.index != items.len() - 1));
        for row in &rows {
            let rule = &items[row.index].rule;
            if rule.action.is_download() {
                assert_eq!(row.exclusion, Some(Exclusion::Recycling));
            }
            if matches!(rule.action, Action::Steam(_)) {
                assert_eq!(row.exclusion, Some(Exclusion::ReviewOnly));
            }
            if rule.group == "Temporary" {
                assert_eq!(row.exclusion, Some(Exclusion::Protected));
            }
        }
        // The demo now has one saved rule on D:. Its matches must never
        // contribute to a suggested cleanup, even with recycling disabled.
        let manual = candidates(&items, &disk('D', 0), false, &BTreeSet::new());
        assert_eq!(manual.len(), 1);
        assert_eq!(
            items[manual[0].index].rule.group,
            crate::Core::catalog::CUSTOM
        );
        assert_eq!(manual[0].exclusion, Some(Exclusion::ReviewOnly));
        assert!(!manual[0].automatic);
        assert!(candidates(&items, &disk('E', 0), false, &BTreeSet::new()).is_empty());
        assert_eq!(letter(std::path::Path::new(r"\\?\d:\data")), Some('D'));
        assert_eq!(letter(std::path::Path::new(r"\\server\share")), None);
    }
}
