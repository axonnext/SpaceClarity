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
    // Arrival markers belong to the scan, not to the current selection.
    added: Vec<bool>,
    pub count: usize,
    pub bytes: u64,
    pub unknown: usize,
}

impl Choice {
    pub(super) fn clear(&mut self) {
        self.flags.clear();
        self.count = 0;
        self.bytes = 0;
        self.unknown = 0;
    }

    fn include(&mut self, entry: &BinItem) {
        self.count += 1;
        self.bytes = self.bytes.saturating_add(entry.bytes.unwrap_or(0));
        self.unknown += usize::from(entry.bytes.is_none());
    }

    pub(super) fn toggle(&mut self, items: &[BinItem], item: i32) -> bool {
        if items.is_empty() {
            return false;
        }
        if item == -1 {
            // Select only the items in this inventory, never future arrivals,
            // and never an item whose type Windows did not report.
            let selectable = items.iter().filter(|entry| entry.selectable()).count();
            if selectable == 0 {
                return false;
            }
            let select = self.count != selectable;
            self.clear();
            if select {
                self.flags = items.iter().map(BinItem::selectable).collect();
                for entry in items.iter().filter(|entry| entry.selectable()) {
                    self.include(entry);
                }
            }
            return true;
        }
        let Some(entry) = items.get(item as usize).filter(|entry| entry.selectable()) else {
            return false;
        };
        self.flags.resize(items.len(), false);
        let flag = &mut self.flags[item as usize];
        *flag = !*flag;
        if *flag {
            self.include(entry);
        } else {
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
        // Match by opaque Shell identity only. A replacement at the same path
        // or an item that disappeared and returned needs a fresh choice.
        let prior = std::mem::take(self);
        let mut present = HashSet::with_capacity(new.len());
        let mut ambiguous = HashSet::new();
        for item in new {
            if !present.insert(item.identity.as_slice()) {
                ambiguous.insert(item.identity.as_slice());
            }
        }
        let mut previous = HashMap::with_capacity(old.len());
        for (index, item) in old.iter().enumerate() {
            let id = item.identity.as_slice();
            if previous.insert(id, index).is_some() {
                ambiguous.insert(id);
            }
        }
        self.flags.reserve(new.len());
        self.added.reserve(new.len());
        for item in new {
            let id = item.identity.as_slice();
            let before = previous.get(id).copied();
            self.added
                .push(before.is_none_or(|i| prior.added.get(i) == Some(&true)));
            // An item whose type changed, or became unknown, needs a fresh choice.
            let checked = before.is_some_and(|i| {
                !id.is_empty()
                    && !ambiguous.contains(id)
                    && prior.flags.get(i) == Some(&true)
                    && old[i] == *item
                    && item.selectable()
            });
            self.flags.push(checked);
            if checked {
                self.include(item);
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
    crate::Core::spacemap::safe_display(text).into()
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
        let choice = self.choice.borrow();
        let added = choice.added.get(index) == Some(&true);
        let unknown = !item.selectable();
        let mut detail = location(item).to_string();
        if unknown {
            detail = format!("{} · {detail}", t("Unknown type"));
        }
        if added {
            detail = format!("{} · {detail}", t("Added since the scan"));
        }
        Some(CleanupRow {
            group_id: self.group as i32,
            item_id: index as i32,
            bin_item: true,
            is_folder: item.folder == Some(true),
            unknown_type: unknown,
            // Without a known type the item can't be chosen.
            inspect_only: unknown,
            checked: choice.flags.get(index) == Some(&true),
            caution: added || unknown,
            title: display(&item.name),
            detail: detail.into(),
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
                operation: t(if item.folder == Some(true) {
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
    fn bin_names_and_locations_neutralise_directional_marks_for_display_only() {
        let mut item = crate::Core::demo::bin_items().remove(0);
        item.name = "report\u{061c}\u{200e}\u{200f}.txt".into();
        item.original_folder = "folder\u{200e}".into();
        assert_eq!(display(&item.name), "report���.txt");
        assert_eq!(location(&item), "folder�");
        assert_eq!(item.name, "report\u{061c}\u{200e}\u{200f}.txt");
    }
    #[test]
    fn explicit_select_all_includes_unknown_sizes_and_clearing_all_survives_refresh() {
        let mut items = crate::Core::demo::bin_items();
        items.truncate(3);
        items[1].bytes = None;
        items[2].bytes = Some(0);
        let mut choice = Choice::default();
        assert!(choice.selected(&items).is_empty());
        assert!(choice.toggle(&items, -1));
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
    fn items_of_unknown_type_are_never_chosen_even_by_select_all() {
        let mut items = crate::Core::demo::bin_items();
        items.truncate(4);
        // Project archives is a folder.
        assert_eq!(items[1].folder, Some(true));
        let mut choice = Choice::default();
        assert!(choice.toggle(&items, 1));
        assert_eq!(choice.selected(&items), items[1..2]);
        // Windows stops reporting the folder's attributes during a refresh.
        let mut refreshed = items.clone();
        refreshed[1].folder = None;
        choice.reconcile(&items, &refreshed);
        assert!(choice.selected(&refreshed).is_empty());
        assert!(!choice.toggle(&refreshed, 1));
        assert!(choice.selected(&refreshed).is_empty());
        // Select all chooses every item whose type is known, and only those.
        assert!(choice.toggle(&refreshed, -1));
        let selected = choice.selected(&refreshed);
        assert_eq!(selected.len(), 3);
        assert!(selected.iter().all(BinItem::selectable));
        // A second select all clears them.
        assert!(choice.toggle(&refreshed, -1));
        assert!(choice.selected(&refreshed).is_empty());
        // A bin of only unknown types offers nothing to choose.
        let mut unknown = items[..1].to_vec();
        unknown[0].folder = None;
        assert!(!choice.toggle(&unknown, -1));
        let finding = crate::Core::demo::findings()
            .into_iter()
            .find(|f| f.rule.action == crate::Core::catalog::Action::RecycleBin)
            .unwrap()
            .with_bin_items(refreshed.clone());
        let rows = model(
            vec![Default::default()],
            0,
            &finding,
            Rc::new(RefCell::new(Choice::default())),
            None,
        );
        let row = rows.row_data(2).unwrap();
        assert!(row.unknown_type && row.inspect_only && !row.is_folder);
        assert!(row.detail.as_str().starts_with(&t("Unknown type")));
        assert!(!rows.row_data(1).unwrap().unknown_type);
    }

    #[test]
    fn select_all_applies_only_to_the_current_inventory() {
        let items = crate::Core::demo::bin_items();
        let mut choice = Choice::default();
        assert!(choice.toggle(&items[..2], -1));
        choice.reconcile(&items[..2], &items[..3]);
        assert_eq!(choice.selected(&items[..3]), items[..2]);
        assert_eq!(choice.added, [false, false, true]);
        // Only a second explicit selection includes the new item.
        assert!(choice.toggle(&items[..3], -1));
        assert_eq!(choice.selected(&items[..3]), items[..3]);
        choice.reconcile(&items[..3], &items[1..4]);
        assert_eq!(choice.selected(&items[1..4]), items[1..3]);
        // A previously selected item that was missing on the last refresh
        // must not return checked, even if its identity is unchanged.
        choice.reconcile(&items[1..4], &items[..4]);
        assert_eq!(choice.selected(&items[..4]), items[1..3]);
        assert_eq!(choice.added, [true, false, true, true]);
    }

    #[test]
    fn arrivals_are_marked_before_any_selection_and_across_reordering_and_clear() {
        let items = crate::Core::demo::bin_items();
        let mut choice = Choice::default();
        choice.reconcile(&items[..1], &items[..2]);
        assert!(choice.selected(&items[..2]).is_empty());
        assert!(choice.toggle(&items[..2], 1));
        assert_eq!(choice.selected(&items[..2]), items[1..2]);
        choice.clear();
        let reversed = [items[1].clone(), items[0].clone()];
        choice.reconcile(&items[..2], &reversed);
        let finding = crate::Core::demo::findings()
            .into_iter()
            .find(|f| f.rule.action == crate::Core::catalog::Action::RecycleBin)
            .unwrap()
            .with_bin_items(reversed.to_vec());
        let rows = model(
            vec![Default::default()],
            0,
            &finding,
            Rc::new(RefCell::new(choice)),
            None,
        );
        let arrival = rows.row_data(1).unwrap();
        let original = rows.row_data(2).unwrap();
        assert!(arrival.caution && !arrival.checked);
        assert!(arrival.detail.starts_with(&t("Added since the scan")));
        assert!(arrival.detail.ends_with(&items[1].original_folder));
        assert!(!original.caution && !original.checked);
        assert_eq!(original.detail, location(&items[0]));
    }

    #[test]
    fn duplicate_shell_identities_never_inherit_a_selection() {
        let items = crate::Core::demo::bin_items();
        let duplicate = [items[0].clone(), items[0].clone()];
        let mut choice = Choice::default();
        assert!(choice.toggle(&items[..1], -1));
        choice.reconcile(&items[..1], &duplicate);
        assert!(choice.selected(&duplicate).is_empty());
        assert!(choice.toggle(&duplicate, 1));
        choice.reconcile(&duplicate, &items[..1]);
        assert!(choice.selected(&items[..1]).is_empty());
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
