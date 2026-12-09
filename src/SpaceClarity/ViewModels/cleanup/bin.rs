//! Only the current Shell inventory supplies identities. UI callbacks pass indices,
//! never paths, and a refreshed list never inherits a selection by position.
use super::{CleanupRow, ConfirmRow, Finding, Rc, RefCell, format_bytes, platform, t};
use platform::BinItem;
use slint::{Model, ModelNotify, ModelTracker};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

pub(super) struct Pending {
    stop: Arc<AtomicBool>,
    rx: mpsc::Receiver<std::io::Result<Vec<BinItem>>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        // Discard the private receiver too. Even a late return from a blocking
        // Shell call cannot overwrite the next expansion.
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(super) enum View {
    Loading(Pending),
    Ready(Vec<BinItem>),
    Failed,
}

fn sorted(mut items: Vec<BinItem>) -> Vec<BinItem> {
    items.sort_unstable_by(|a, b| {
        b.bytes
            .cmp(&a.bytes)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.original_folder.cmp(&b.original_folder))
            .then_with(|| a.identity.cmp(&b.identity))
    });
    items
}

impl View {
    pub(super) fn open(demo: bool) -> Self {
        if demo {
            return Self::Ready(sorted(crate::Core::demo::bin_items()));
        }
        let (tx, rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = stop.clone();
        let started = std::thread::Builder::new()
            .name("bin-list".into())
            .spawn(move || {
                let result =
                    crate::Core::catalog::with_user_access(|| platform::bin_items(&cancel))
                        .and_then(|r| r)
                        .map(|(items, _)| sorted(items));
                let _ = tx.send(result);
            });
        if started.is_err() {
            return Self::Failed;
        }
        Self::Loading(Pending { stop, rx })
    }

    pub(super) fn poll(&mut self) -> bool {
        let Self::Loading(job) = self else {
            return false;
        };
        *self = match job.rx.try_recv() {
            Ok(Ok(items)) => Self::Ready(items),
            Err(mpsc::TryRecvError::Empty) => return false,
            _ => Self::Failed,
        };
        true
    }
}

#[derive(Default)]
pub(super) struct Choice {
    flags: Vec<bool>,
    // Clearing the group opts out of future arrivals in this scan. Clearing
    // individual rows only excludes those Shell identities, even across gaps.
    include_new: bool,
    excluded: HashSet<Vec<u8>>,
    pub count: usize,
    pub bytes: u64,
    pub unknown: usize,
}

impl Choice {
    pub(super) fn all(items: &[BinItem]) -> Self {
        Self {
            flags: vec![true; items.len()],
            include_new: true,
            excluded: HashSet::new(),
            count: items.len(),
            bytes: items
                .iter()
                .filter_map(|i| i.bytes)
                .fold(0u64, u64::saturating_add),
            unknown: items.iter().filter(|i| i.bytes.is_none()).count(),
        }
    }

    pub(super) fn toggle(&mut self, items: &[BinItem], item: i32) -> bool {
        if items.is_empty() {
            return false;
        }
        if item == -1 {
            *self = if self.count == items.len() {
                Self::default()
            } else {
                Self::all(items)
            };
            return true;
        }
        let Some(entry) = items.get(item as usize) else {
            return false;
        };
        self.flags.resize(items.len(), false);
        let flag = &mut self.flags[item as usize];
        *flag = !*flag;
        if *flag {
            self.excluded.remove(entry.identity.as_slice());
            self.count += 1;
            self.bytes = self.bytes.saturating_add(entry.bytes.unwrap_or(0));
            self.unknown += usize::from(entry.bytes.is_none());
        } else {
            if self.include_new {
                self.excluded.insert(entry.identity.clone());
            }
            self.count -= 1;
            self.bytes = self.bytes.saturating_sub(entry.bytes.unwrap_or(0));
            self.unknown -= usize::from(entry.bytes.is_none());
        }
        true
    }

    pub(super) fn selected(&self, items: &[BinItem]) -> Vec<BinItem> {
        items
            .iter()
            .zip(&self.flags)
            .filter(|(_, flag)| **flag)
            .map(|(item, _)| item.clone())
            .collect()
    }

    pub(super) fn reconcile(&mut self, old: &[BinItem], new: &[BinItem]) {
        // Only an explicit expansion before Review Cleanup reaches this code.
        // New rows can join that review. An already confirmed list is immutable.
        let prior = std::mem::take(self);
        self.include_new = prior.include_new;
        self.excluded = prior.excluded;
        if !self.include_new && prior.count == 0 {
            return;
        }
        let mut present = HashSet::with_capacity(new.len());
        let mut ambiguous = HashSet::new();
        for item in new {
            if !present.insert(item.identity.as_slice()) {
                ambiguous.insert(item.identity.as_slice());
            }
        }
        let location = |i: &BinItem| (i.original_folder.to_lowercase(), i.name.to_lowercase());
        let mut disappeared = HashSet::new();
        let mut previous = HashMap::with_capacity(old.len());
        for (index, item) in old.iter().enumerate() {
            let id = item.identity.as_slice();
            let checked = prior.flags.get(index).copied().unwrap_or(false);
            if previous.insert(id, (item, checked)).is_some() {
                ambiguous.insert(id);
            }
            if !present.contains(id) {
                disappeared.insert(location(item));
            }
        }
        for (idx, item) in new.iter().enumerate() {
            let id = item.identity.as_slice();
            if id.is_empty() || ambiguous.contains(id) || self.excluded.contains(id) {
                continue;
            }
            let checked = match previous.get(id) {
                Some(&(before, checked)) => checked && before == item,
                // A matching display path can veto a possible replacement,
                // but never proves the identity of an item to be deleted.
                None => self.include_new && !disappeared.contains(&location(item)),
            };
            if checked {
                self.toggle(new, idx as i32);
            }
        }
    }
}

pub(super) fn model(
    mut headers: Vec<CleanupRow>,
    group: usize,
    finding: &Finding,
    choice: Rc<RefCell<Choice>>,
    view: Option<&View>,
) -> slint::ModelRc<CleanupRow> {
    let (title, detail) = match view {
        Some(View::Loading(_)) => ("Loading…", ""),
        Some(View::Failed) => (
            "Could not list the Recycle Bin.",
            "Close and reopen this section to try again.",
        ),
        _ if finding.bin_items().is_empty() => ("The Recycle Bin is empty.", ""),
        _ => {
            return Rc::new(Rows {
                headers: RefCell::new(headers),
                group,
                finding: finding.clone(),
                choice,
                notify: Default::default(),
            })
            .into();
        }
    };
    headers.insert(
        group + 1,
        CleanupRow {
            group_id: group as i32,
            item_id: i32::MAX,
            inspect_only: true,
            title: t(title).into(),
            detail: t(detail).into(),
            ..Default::default()
        },
    );
    Rc::new(slint::VecModel::from(headers)).into()
}

// Only build visible Slint rows, even for a bin with thousands of items.
struct Rows {
    headers: RefCell<Vec<CleanupRow>>,
    group: usize,
    finding: Finding,
    choice: Rc<RefCell<Choice>>,
    notify: ModelNotify,
}

impl Rows {
    fn header(&self, row: usize) -> Option<usize> {
        let len = self.finding.bin_items().len();
        if row <= self.group {
            Some(row)
        } else if row - self.group > len {
            Some(row - len)
        } else {
            None
        }
    }
}

fn display(text: &str) -> slint::SharedString {
    text.replace(
        |c: char| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'),
        "�",
    )
    .into()
}

fn location(item: &BinItem) -> slint::SharedString {
    if item.original_folder.is_empty() {
        t("Unknown location").into()
    } else {
        display(&item.original_folder)
    }
}
fn size(item: &BinItem) -> slint::SharedString {
    item.bytes
        .map(format_bytes)
        .unwrap_or_else(|| t("Unavailable"))
        .into()
}

impl Model for Rows {
    type Data = CleanupRow;
    fn row_count(&self) -> usize {
        self.headers.borrow().len() + self.finding.bin_items().len()
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &self.notify
    }
    fn row_data(&self, row: usize) -> Option<CleanupRow> {
        if let Some(i) = self.header(row) {
            return self.headers.borrow().get(i).cloned();
        }
        let index = row - self.group - 1;
        let item = self.finding.bin_items().get(index)?;
        Some(CleanupRow {
            group_id: self.group as i32,
            item_id: index as i32,
            bin_item: true,
            is_folder: item.folder,
            checked: self
                .choice
                .borrow()
                .flags
                .get(index)
                .copied()
                .unwrap_or(false),
            title: display(&item.name),
            detail: location(item),
            amount: size(item),
            ..Default::default()
        })
    }
    fn set_row_data(&self, row: usize, data: CleanupRow) {
        if let Some(i) = self.header(row) {
            let mut headers = self.headers.borrow_mut();
            let Some(header) = headers.get_mut(i) else {
                return;
            };
            *header = data;
        }
        self.notify.row_changed(row);
    }
}

pub(super) struct Review {
    pub summary: Vec<ConfirmRow>,
    pub selected: Finding,
}
impl Model for Review {
    type Data = ConfirmRow;
    fn row_count(&self) -> usize {
        self.summary.len() + self.selected.bin_items().len()
    }
    fn model_tracker(&self) -> &dyn ModelTracker {
        &()
    }
    fn row_data(&self, row: usize) -> Option<ConfirmRow> {
        if row == 0 {
            return self.summary.first().cloned();
        }
        let items = self.selected.bin_items();
        if let Some(item) = items.get(row - 1) {
            Some(ConfirmRow {
                title: display(&item.name),
                detail: location(item),
                amount: size(item),
                operation: t(if item.folder {
                    "Delete folder and contents"
                } else {
                    "Permanently delete"
                })
                .into(),
            })
        } else {
            self.summary.get(row - items.len()).cloned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn initial_selection_includes_unknown_sizes_and_clearing_all_survives_refresh() {
        let mut items = crate::Core::demo::bin_items();
        items.truncate(3);
        items[1].bytes = None;
        items[2].bytes = Some(0);
        let mut choice = Choice::all(&items);
        assert_eq!(choice.selected(&items), items);
        assert_eq!(
            (choice.count, choice.unknown, choice.bytes),
            (3, 1, 1_430_000_000)
        );
        assert!(choice.toggle(&items, -1));
        let mut newer = items.clone();
        newer.reverse();
        newer.push(crate::Core::demo::bin_items().remove(3));
        choice.reconcile(&items, &newer);
        assert!(choice.selected(&newer).is_empty());
        assert_eq!((choice.count, choice.unknown, choice.bytes), (0, 0, 0));
    }

    #[test]
    fn new_rows_join_an_explicit_refresh_without_overriding_manual_exclusions() {
        let items = crate::Core::demo::bin_items();
        let mut choice = Choice::all(&items[..1]);
        assert!(choice.toggle(&items[..1], 0));
        // An individual exclusion is different from clearing the group.
        choice.reconcile(&items[..1], &items[1..2]);
        assert_eq!(choice.selected(&items[1..2]), items[1..2]);
        choice.reconcile(&items[1..2], &items[..3]);
        assert_eq!(choice.selected(&items[..3]), items[1..3]);
        assert!(choice.toggle(&items[..3], -1));
        assert!(choice.toggle(&items[..3], -1));
        assert!(choice.toggle(&items[..3], 0));
        choice.reconcile(&items[..3], &items[..4]);
        assert_eq!(choice.selected(&items[..4]), items[..1]);
    }

    #[test]
    fn pending_results_are_private_to_each_expansion() {
        let (sender, rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let mut view = View::Loading(Pending {
            stop: stop.clone(),
            rx,
        });
        assert!(!view.poll());
        drop(view);
        assert!(stop.load(Ordering::Relaxed));
        assert!(sender.send(Ok(vec![])).is_err());
        let (sender, rx) = mpsc::sync_channel(1);
        let mut view = View::Loading(Pending {
            stop: Default::default(),
            rx,
        });
        drop(sender);
        assert!(view.poll());
        assert!(matches!(view, View::Failed));
    }

    #[test]
    fn unchanged_identities_survive_reordering_but_ambiguous_replacements_stay_unchecked() {
        let original = crate::Core::demo::bin_items();
        let mut choice = Choice::default();
        assert!(choice.toggle(&original, -1));
        assert_eq!((choice.count, choice.bytes), (117, 3_720_000_000));
        let mut new = original[..4].to_vec();
        new[0].identity = vec![33, 55, 77];
        new[1].bytes = None;
        new[2].name = "Renamed".into();
        new.reverse();
        choice.reconcile(&original, &new);
        assert_eq!(choice.selected(&new), vec![original[3].clone()]);
        assert!(!choice.toggle(&new, i32::MAX));
        assert!(choice.toggle(&new, 2));
        assert_eq!(choice.unknown, 1);
        assert_eq!(size(&new[2]).as_str(), t("Unavailable"));
        assert_eq!(display("doc\u{202e}x\n").as_str(), "doc�x�");
        choice.reconcile(&new, &[]);
        assert_eq!(choice.count, 0);
    }
}
