//! What the simulator says about the costs of keeping old files. It only
//! reads what Disk Atlas found when it last scanned a drive.
use super::{CostData, CostFolder, CostWay, Event, MainWindow, Shared};
use crate::Core::{
    costs::{self, Files},
    demo, format_bytes,
    localise::{count, t},
    platform,
    spacemap::today,
};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{cell::RefCell, collections::BTreeMap, path::Path, rc::Rc, sync::mpsc};

/// The files of each drive that was scanned since the program started.
pub(super) type Scans = Shared<BTreeMap<char, Rc<Files>>>;

/// How many days ago a file last changed, at least.
const AGES: [(u32, &str); 5] = [
    (182, "6 months"),
    (365, "1 year"),
    (730, "2 years"),
    (1095, "3 years"),
    (1826, "5 years"),
];
const PERIODS: [(u32, &str); 5] = [
    (1, "1 year"),
    (2, "2 years"),
    (3, "3 years"),
    (5, "5 years"),
    (10, "10 years"),
];
const SIZES: [u64; 4] = [costs::LEAST, 10 << 20, 100 << 20, 1 << 30];

pub(super) struct CostState {
    demo: bool,
    scans: Scans,
    /// What the page was drawn from.
    shown: RefCell<Option<Rc<Files>>>,
}

fn names(values: impl Iterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        values.map(SharedString::from).collect::<Vec<_>>(),
    ))
}

/// What was chosen from a list.
fn chosen<T: Copy>(list: &[T], number: i32) -> T {
    let number = usize::try_from(number).unwrap_or(0);
    list[number.min(list.len() - 1)]
}

/// Fill in a phrase whose blanks are in the same order in every language.
fn fill(phrase: String, parts: &[&str]) -> String {
    parts
        .iter()
        .fold(phrase, |phrase, part| phrase.replacen("{}", part, 1))
}

impl CostState {
    pub(super) fn new(demo: bool, scans: Scans) -> Self {
        Self {
            demo,
            scans,
            shown: RefCell::default(),
        }
    }

    /// Whether a drive was scanned again since the page was drawn.
    pub(super) fn outdated(&self, letter: char) -> bool {
        match (self.scans.borrow().get(&letter), &*self.shown.borrow()) {
            (Some(last), Some(shown)) => !Rc::ptr_eq(last, shown),
            (last, shown) => last.is_some() != shown.is_some(),
        }
    }

    /// The files of a drive, if it was scanned.
    fn files(&self, letter: char) -> Option<Rc<Files>> {
        if let Some(files) = self.scans.borrow().get(&letter) {
            return Some(files.clone());
        }
        // The example drives never have to be scanned first.
        let map = self
            .demo
            .then(|| demo::atlas(Path::new(&format!("{letter}:"))))??;
        let files = Rc::new(Files::new(&map));
        self.scans.borrow_mut().insert(letter, files.clone());
        Some(files)
    }

    /// The choices, in the language shown.
    pub(super) fn name(&self, w: &MainWindow) {
        let ui = w.global::<CostData>();
        ui.set_ages(names(AGES.iter().map(|(_, name)| t(name))));
        ui.set_periods(names(PERIODS.iter().map(|(_, name)| t(name))));
        ui.set_sizes(names(
            SIZES
                .iter()
                .map(|&size| format_bytes(size).replace(".0", "")),
        ));
    }

    pub(super) fn draw(&self, w: &MainWindow, letter: char) {
        let ui = w.global::<CostData>();
        let drive = format!("{letter}:");
        let files = self.files(letter);
        self.shown.replace(files.clone());
        ui.set_mapped(files.is_some());
        ui.set_ways(Default::default());
        ui.set_folders(Default::default());
        ui.set_invitation(
            fill(
                t("Map {} in Disk Atlas to compare what its files cost."),
                &[&drive],
            )
            .into(),
        );
        let Some(files) = files else {
            return;
        };
        let (days, age) = chosen(&AGES, ui.get_age());
        let (years, period) = chosen(&PERIODS, ui.get_period());
        let found = files.choose(today().saturating_sub(days), chosen(&SIZES, ui.get_size()));
        ui.set_heading(fill(t("Cost over {}"), &[&t(period)]).into());
        if found.files == 0 {
            let none = t("No files on {} are this old and this large.");
            ui.set_summary(fill(none, &[&drive]).into());
            return;
        }
        let phrase = count(
            found.files.into(),
            "1 file on {} hasn’t changed for {}. It takes up {}.",
            "{} files on {} haven’t changed for {}. They take up {}.",
        );
        let size = format_bytes(found.bytes);
        ui.set_summary(fill(phrase, &[&drive, &t(age), &size]).into());
        let prices = [ui.get_here(), ui.get_other(), ui.get_cloud()];
        let costs = costs::costs(found.bytes, prices.map(|text| costs::price(&text)), years);
        let most = costs.totals.iter().flatten().copied().fold(0.0, f64::max);
        let month = costs.month.map(platform::money).unwrap_or_default();
        let ways = [
            (
                fill(t("Keep them on {}"), &[&drive]),
                t("What that much of this drive cost you"),
            ),
            (
                t("Move them to another drive"),
                t("What that much of the other drive costs"),
            ),
            (
                t("Move them to cloud storage"),
                fill(t("{} each month"), &[&month]),
            ),
        ];
        let ways: Vec<_> = ways
            .into_iter()
            .zip(costs.totals)
            .enumerate()
            .map(|(way, ((name, note), cost))| CostWay {
                name: name.into(),
                note: match cost {
                    Some(_) => note.into(),
                    None => t("Type in its price to compare it.").into(),
                },
                cost: cost.map_or_else(|| "—".into(), |cost| platform::money(cost).into()),
                share: match cost {
                    Some(cost) if most > 0.0 => (cost / most) as f32,
                    _ => 0.0,
                },
                lowest: costs.lowest == Some(way),
            })
            .collect();
        ui.set_ways(ModelRc::new(VecModel::from(ways)));
        let folders: Vec<_> = found
            .folders
            .into_iter()
            .map(|(path, bytes)| CostFolder {
                path: path.into(),
                size: format_bytes(bytes).into(),
            })
            .collect();
        ui.set_folders(ModelRc::new(VecModel::from(folders)));
    }
}

pub(super) fn bind(
    w: &MainWindow,
    state: Shared<super::planner::PlannerState>,
    demo: bool,
    events: mpsc::Sender<Event>,
) {
    let ui = w.global::<CostData>();
    if demo {
        ui.set_here("100".into());
        ui.set_other("30".into());
        ui.set_cloud("7".into());
    }
    let (weak, planner) = (w.as_weak(), state.clone());
    ui.on_change(move || {
        if let Some(w) = weak.upgrade() {
            planner.borrow().draw_costs(&w);
        }
    });
    ui.on_map_drive(move || {
        if let Some(letter) = state.borrow().sim_letter() {
            let _ = events.send(Event::MapDrive(letter));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_outside_a_list_take_its_first_or_last_entry() {
        assert_eq!(chosen(&SIZES, -1), SIZES[0]);
        assert_eq!(chosen(&SIZES, 2), 100 << 20);
        assert_eq!(chosen(&SIZES, 99), SIZES[3]);
        assert_eq!(fill("{} · {}".into(), &["C:", "{}"]), "C: · {}");
    }

    #[test]
    fn a_page_knows_when_a_drive_was_scanned_again() {
        let scans = Scans::default();
        let state = CostState::new(false, scans.clone());
        assert!(state.files('C').is_none() && !state.outdated('C'));
        scans.borrow_mut().insert('C', Rc::default());
        assert!(state.outdated('C') && !state.outdated('D'));
        state.shown.replace(state.files('C'));
        assert!(!state.outdated('C') && state.outdated('D'));
        scans.borrow_mut().insert('C', Rc::default());
        assert!(state.outdated('C'));
        // Only the example drives need no scan.
        let demo = CostState::new(true, Scans::default());
        assert!(demo.files('D').is_some() && demo.files('Q').is_none());
    }
}
