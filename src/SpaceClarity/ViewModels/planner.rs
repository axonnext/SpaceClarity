//! The two planning screens can prepare a selection but never run a cleanup.
use super::{
    MainWindow, PlanCandidate, PlanDrive, PlannerData, RESULTS, Shared, cleanup,
    compact::CompactState,
    costs::{CostState, Scans},
};
use crate::Core::{
    format_bytes,
    localise::t,
    planner::{self, Candidate, Drive, Exclusion, GIB, PlanError, Scenario},
    platform,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{collections::BTreeSet, rc::Rc, time::Duration};

fn strings(values: impl Iterator<Item = String>) -> ModelRc<SharedString> {
    Rc::new(VecModel::from(
        values.map(SharedString::from).collect::<Vec<_>>(),
    ))
    .into()
}

/// A plan is only useful with every drive in it, so this waits longer than
/// Home does. A drive that is stuck is left out.
const DRIVE_WAIT: Duration = Duration::from_secs(1);

fn drives(demo: bool, [system, games]: [(u64, u64); 2]) -> Vec<Drive> {
    if demo {
        return vec![
            Drive {
                letter: 'C',
                free: system.0,
                total: system.1,
                volume: Some("demo-system".into()),
            },
            Drive {
                letter: 'D',
                free: games.0,
                total: games.1,
                volume: Some("demo-games".into()),
            },
        ];
    }
    let mut result: Vec<Drive> = vec![];
    let spaces = platform::drive_spaces(DRIVE_WAIT);
    for path in std::iter::once(platform::system_drive()).chain(platform::drives()) {
        let Some(letter) = planner::letter(&path) else {
            continue;
        };
        if !platform::local_capacity_drive(&path) || result.iter().any(|d| d.letter == letter) {
            continue;
        }
        let Some(&(_, (free, total))) = spaces.iter().find(|(drive, _)| *drive == path) else {
            continue;
        };
        if total == 0 || free > total {
            continue;
        }
        let volume = planner::volume_id(letter);
        if volume.is_some() && result.iter().any(|d| d.volume == volume) {
            continue;
        }
        result.push(Drive {
            letter,
            free,
            total,
            volume,
        });
    }
    result
}

pub(super) struct PlannerState {
    demo: bool,
    cleanup: Shared<cleanup::CleanupState>,
    demo_space: [(u64, u64); 2],
    generation: Option<u64>,
    recycle: bool,
    section: i32,
    disks: Vec<Drive>,
    plan_drive: usize,
    sim_drive: usize,
    goal: u64,
    purpose: i32,
    cache_only: bool,
    reserve: u64,
    groups: Vec<String>,
    category: usize,
    protected: BTreeSet<String>,
    choices: Vec<Candidate>,
    picked: BTreeSet<usize>,
    changes: Vec<Scenario>,
    include: bool,
    /// Make room by compressing files instead of deleting some.
    compressing: bool,
    pub(super) compact: CompactState,
    /// Compare what files cost instead of simulating changes.
    comparing: bool,
    costs: CostState,
}

impl PlannerState {
    pub(super) fn new(demo: bool, cleanup: Shared<cleanup::CleanupState>, scans: Scans) -> Self {
        Self {
            demo,
            cleanup,
            demo_space: super::DEMO_SPACE,
            generation: None,
            recycle: false,
            section: 1,
            disks: vec![],
            plan_drive: 0,
            sim_drive: 0,
            goal: 15 * GIB,
            purpose: 0,
            cache_only: false,
            reserve: 2 * GIB,
            groups: vec![],
            category: 0,
            protected: BTreeSet::new(),
            choices: vec![],
            picked: BTreeSet::new(),
            changes: vec![],
            include: false,
            compressing: false,
            compact: CompactState::new(demo),
            comparing: false,
            costs: CostState::new(demo, scans),
        }
    }

    /// The drive that the simulator is about.
    pub(super) fn sim_letter(&self) -> Option<char> {
        self.disks.get(self.sim_drive).map(|disk| disk.letter)
    }

    pub(super) fn draw_costs(&self, w: &MainWindow) {
        if let Some(letter) = self.sim_letter() {
            self.costs.draw(w, letter);
        }
    }

    /// The drive that needs room.
    pub(super) fn plan_letter(&self) -> Option<char> {
        self.disks.get(self.plan_drive).map(|disk| disk.letter)
    }

    pub(super) fn tick(&mut self, w: &MainWindow) {
        let (chosen, changed) = self.compact.tick(w);
        // A folder on another drive makes room there.
        if let Some(drive) = chosen {
            let place = |disks: &[Drive]| disks.iter().position(|disk| disk.letter == drive);
            // The drive can be newer than the list.
            if place(&self.disks).is_none() {
                self.refresh(w, self.section);
            }
            if let Some(index) = place(&self.disks) {
                if index != self.plan_drive {
                    self.plan_drive = index;
                    self.rebuild(true);
                }
                self.compact.find(w, drive);
            } else {
                w.set_notice(t("Free space is unavailable for this drive.").into());
            }
        }
        if changed {
            self.draw(w);
        }
        // Disk Atlas can finish a scan while this page is open.
        if self.comparing
            && w.get_page() == super::INSIGHTS
            && w.get_section() == super::SIMULATE
            && self
                .sim_letter()
                .is_some_and(|drive| self.costs.outdated(drive))
        {
            self.draw_costs(w);
        }
    }

    /// As if this drive hadn't been there when the page was opened.
    #[cfg(test)]
    pub(super) fn lose_drive(&mut self, index: usize) {
        self.disks.remove(index);
        self.plan_drive = 0;
    }

    pub(super) fn set_demo_space(&mut self, space: [(u64, u64); 2]) {
        self.demo_space = space;
    }

    fn destinations(&self) -> Vec<usize> {
        let Some(from) = self.disks.get(self.sim_drive) else {
            return Vec::new();
        };
        self.disks
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                (from.volume.is_some() && d.volume.is_some() && d.volume != from.volume)
                    .then_some(i)
            })
            .collect()
    }

    fn reset_scenarios(&mut self) {
        self.changes = self
            .disks
            .iter()
            .map(|from| Scenario {
                destination: self.disks.iter().position(|d| {
                    from.volume.is_some() && d.volume.is_some() && d.volume != from.volume
                }),
                ..Default::default()
            })
            .collect();
        self.include = false;
    }

    pub(super) fn refresh(&mut self, w: &MainWindow, section: i32) {
        self.section = section;
        let fresh = drives(self.demo, self.demo_space);
        let changed = !fresh
            .iter()
            .map(|d| (d.letter, &d.volume))
            .eq(self.disks.iter().map(|d| (d.letter, &d.volume)));
        self.disks = fresh;
        if changed {
            self.plan_drive = 0;
            self.sim_drive = 0;
            self.reset_scenarios();
            if self.demo && self.disks.len() > 1 {
                self.changes[0].transfer = 24 * GIB;
                self.changes[0].add = 16 * GIB;
                self.changes[0].delete = 4 * GIB;
            }
        }
        let generation = self.cleanup.borrow().generation();
        let new_scan =
            self.generation != Some(generation) || self.recycle != w.get_recycle_downloads();
        if new_scan || changed {
            self.generation = Some(generation);
            self.recycle = w.get_recycle_downloads();
            self.category = 0;
            self.protected = self
                .cleanup
                .borrow()
                .all()
                .iter()
                .filter(|f| !f.rule.auto_selectable())
                .map(|f| f.rule.group.clone())
                .collect();
            self.include = false;
        }
        self.rebuild(new_scan || changed);
        self.costs.name(w);
        self.draw(w);
    }

    fn rebuild(&mut self, suggest: bool) {
        let Some(d) = self.disks.get(self.plan_drive) else {
            self.choices.clear();
            self.groups.clear();
            self.picked.clear();
            return;
        };
        let cleanup = self.cleanup.borrow();
        let findings = cleanup.all();
        self.choices = planner::candidates(findings, d, self.recycle, &self.protected);
        if self.cache_only {
            planner::caches_only(&mut self.choices, findings);
        }
        self.groups = self
            .choices
            .iter()
            .filter(|r| matches!(r.exclusion, None | Some(Exclusion::Protected)))
            .map(|r| findings[r.index].rule.group.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        self.category = self.category.min(self.groups.len().saturating_sub(1));
        if suggest {
            self.picked = planner::suggest(
                &self.choices,
                planner::target(self.goal, self.reserve, self.purpose == 3).saturating_sub(d.free),
            );
        } else {
            self.picked = self
                .choices
                .iter()
                .filter(|r| r.exclusion.is_none() && self.picked.contains(&r.index))
                .map(|r| r.index)
                .collect();
        }
        if self.picked.is_empty() {
            self.include = false;
        }
    }

    fn change(&mut self, w: &MainWindow, key: &str, value: i32) {
        if key == "refresh"
            || self.generation != Some(self.cleanup.borrow().generation())
            || self.recycle != w.get_recycle_downloads()
        {
            self.refresh(w, self.section);
            return;
        }
        if self.disks.is_empty() || value < 0 {
            return;
        }
        let i = value as usize;
        let bytes = u64::from(value.clamp(0, 1_048_576) as u32) * GIB;
        match key {
            "mode" => self.compressing = value == 1,
            "costs" => self.comparing = value == 1,
            "drive" if i < self.disks.len() && self.section == 2 => self.sim_drive = i,
            "drive" if i < self.disks.len() => {
                self.plan_drive = i;
                self.category = 0;
                self.include = false;
                self.rebuild(true);
            }
            "purpose" if value <= 3 => {
                self.purpose = value;
                self.goal = [15, 10, 5, 20][i] * GIB;
                self.rebuild(true);
            }
            "strategy" if value <= 1 => {
                self.cache_only = value == 1;
                self.category = 0;
                self.rebuild(true);
            }
            "goal" => {
                self.goal = bytes;
                self.rebuild(true);
            }
            "reserve" => {
                self.reserve = bytes;
                if self.section == 1 {
                    self.rebuild(true);
                }
            }
            "category" if i < self.groups.len() => self.category = i,
            "protect" => {
                if let Some(group) = self.groups.get(self.category) {
                    if i != 0 {
                        self.protected.insert(group.clone());
                    } else {
                        self.protected.remove(group);
                    }
                    self.rebuild(false);
                }
            }
            "suggest" => self.rebuild(true),
            "pick" if self.section == 1 => {
                let Some(position) = self
                    .choices
                    .iter()
                    .position(|r| r.index == i && r.exclusion.is_none())
                else {
                    return;
                };
                if !self.picked.insert(i) {
                    self.picked.remove(&i);
                }
                if self.picked.is_empty() {
                    self.include = false;
                }
                // Mutate only the chosen row so long lists retain focus and scroll position.
                let data = w.global::<PlannerData>();
                let model = data.get_candidates();
                if let Some(mut row) = model.row_data(position) {
                    row.picked = self.picked.contains(&i);
                    model.set_row_data(position, row);
                }
                self.summary(w, &data, &self.disks[self.plan_drive]);
                return;
            }
            "add" => self.changes[self.sim_drive].add = bytes,
            "remove" => self.changes[self.sim_drive].delete = bytes,
            "transfer" => self.changes[self.sim_drive].transfer = bytes,
            "destination" => {
                if let Some(&dest) = self.destinations().get(i) {
                    self.changes[self.sim_drive].destination = Some(dest);
                }
            }
            "include" => self.include = i != 0 && !self.picked.is_empty(),
            "reset" => self.reset_scenarios(),
            _ => return,
        }
        self.draw(w);
    }

    fn summary(&self, w: &MainWindow, data: &PlannerData<'_>, disk: &Drive) -> u64 {
        let mut selected = planner::selected_size(&self.choices, &self.picked);
        data.set_can_review(w.get_scanned() && selected > 0 && selected <= disk.total - disk.free);
        if self.section == 2 {
            data.set_selected(format_bytes(selected).into());
            return selected;
        }
        if self.compressing {
            selected = self.compact.gain().min(disk.total - disk.free);
        }
        data.set_selected(format_bytes(selected).into());
        data.set_available(format_bytes(disk.free).into());
        let budget = disk.free.saturating_add(selected).min(disk.total);
        let target = planner::target(self.goal, self.reserve, self.purpose == 3);
        data.set_target_size(format_bytes(target).into());
        data.set_post_clean(format_bytes(budget).into());
        let coverage = |value: u64| {
            if target == 0 {
                1.
            } else {
                (value.min(target) as f64 / target as f64) as f32
            }
        };
        data.set_covered(coverage(disk.free));
        data.set_projected_coverage(coverage(budget));
        let expense = if self.purpose == 3 { 0 } else { self.goal };
        let gap = target.saturating_sub(budget);
        data.set_resulting(if budget < expense {
            "—".into()
        } else {
            format_bytes(budget - expense).into()
        });
        data.set_warning(gap > 0);
        data.set_status(if gap > 0 {
            format!("{}  ·  {}", t("Still needed"), format_bytes(gap)).into()
        } else if disk.free >= target {
            t("You already have enough space.").into()
        } else {
            format!(
                "{}  ·  {} {}",
                t("Goal met"),
                format_bytes(budget.saturating_sub(expense)),
                t("kept free")
            )
            .into()
        });
        selected
    }

    pub(super) fn draw(&mut self, w: &MainWindow) {
        let data = w.global::<PlannerData>();
        data.set_mode(self.compressing.into());
        data.set_comparing(self.comparing);
        if let Some(drive) = self.plan_letter() {
            self.compact.select(drive);
        }
        self.compact.refresh(w);
        data.set_sources(strings(self.disks.iter().map(|d| format!("{}:", d.letter))));
        data.set_scanned(w.get_scanned());
        let Some(disk) = self.disks.get(self.plan_drive) else {
            data.set_can_review(false);
            data.set_candidates(Default::default());
            data.set_drives(Default::default());
            return;
        };
        let selected = self.summary(w, &data, disk);
        data.set_reserve((self.reserve / GIB) as i32);
        if self.section == 2 {
            data.set_source(self.sim_drive as i32);
            self.draw_simulator(&data, selected);
            if self.comparing {
                self.draw_costs(w);
            }
            return;
        }
        data.set_source(self.plan_drive as i32);
        data.set_categories(strings(
            self.groups.iter().map(|g| t(cleanup::caption(g).0)),
        ));
        data.set_category(if self.groups.is_empty() {
            -1
        } else {
            self.category as i32
        });
        data.set_protected(
            self.groups
                .get(self.category)
                .is_some_and(|g| self.protected.contains(g)),
        );
        data.set_purpose(self.purpose);
        data.set_strategy(i32::from(self.cache_only));
        data.set_goal((self.goal / GIB) as i32);
        let cleanup = self.cleanup.borrow();
        let rows = self
            .choices
            .iter()
            .map(|r| {
                let f = &cleanup.all()[r.index];
                let reason = match r.exclusion {
                    Some(Exclusion::Protected) => Some("Protected"),
                    Some(Exclusion::Recycling) => Some("Sent to Recycle Bin"),
                    Some(Exclusion::ReviewOnly) => Some("Review only"),
                    Some(Exclusion::Unknown) => Some("Allocation unknown"),
                    None if !r.automatic => Some("Manual selection"),
                    _ => None,
                };
                let category = t(cleanup::caption(&f.rule.group).0);
                let note = if let Some(reason) = reason {
                    format!("{} · {}", t(reason), category)
                } else {
                    category
                };
                PlanCandidate {
                    id: r.index as i32,
                    label: f.rule.display_label().into(),
                    note: note.into(),
                    size: if r.exclusion.is_none() || r.exclusion == Some(Exclusion::Protected) {
                        format_bytes(r.bytes).into()
                    } else {
                        "—".into()
                    },
                    enabled: r.exclusion.is_none(),
                    picked: self.picked.contains(&r.index),
                }
            })
            .collect::<Vec<_>>();
        data.set_candidates(Rc::new(VecModel::from(rows)).into());
    }

    fn draw_simulator(&self, data: &PlannerData<'_>, selected: u64) {
        let destinations = self.destinations();
        let source = self.changes[self.sim_drive];
        data.set_destinations(strings(
            destinations
                .iter()
                .map(|&id| format!("{}:", self.disks[id].letter)),
        ));
        data.set_destination(
            destinations
                .iter()
                .position(|&id| Some(id) == source.destination)
                .map_or(-1, |i| i as i32),
        );
        data.set_add((source.add / GIB) as i32);
        data.set_remove((source.delete / GIB) as i32);
        data.set_transfer((source.transfer / GIB) as i32);
        data.set_use_plan(self.include);
        data.set_summary(
            format!(
                "{}:  ·  {} {}",
                self.disks[self.plan_drive].letter,
                format_bytes(selected),
                t("planned")
            )
            .into(),
        );
        let mut changes = self.changes.clone();
        if self.include {
            changes[self.plan_drive].delete =
                changes[self.plan_drive].delete.saturating_add(selected);
        }
        let outcome = planner::project(&self.disks, &changes, self.reserve);
        let mut installed = 0u64;
        let mut deleted = 0u64;
        let mut moved = 0u64;
        for c in &changes {
            installed = installed.saturating_add(c.add);
            deleted = deleted.saturating_add(c.delete);
            moved = moved.saturating_add(c.transfer);
        }
        data.set_total_add(format_bytes(installed).into());
        data.set_total_delete(format_bytes(deleted).into());
        data.set_total_move(format_bytes(moved).into());
        data.set_net(if outcome.is_err() {
            "—".into()
        } else if installed == deleted {
            t("No change").into()
        } else {
            format!(
                "{}{}",
                if deleted > installed { "+" } else { "−" },
                format_bytes(installed.abs_diff(deleted))
            )
            .into()
        });
        let warning = match &outcome {
            Err(PlanError::Space) => Some("Not enough space for these changes."),
            Err(PlanError::Destination) => Some("Choose a different local volume."),
            Err(PlanError::Source) => Some("Moves and deletions exceed the data on a drive."),
            Ok(after) if after.iter().any(|p| p.shortfall > 0) => {
                Some("A drive would fall below your reserve.")
            }
            _ => None,
        };
        data.set_warning(warning.is_some());
        data.set_status(t(warning.unwrap_or("All drives meet your free-space reserve.")).into());
        let rows = self
            .disks
            .iter()
            .enumerate()
            .map(|(i, d)| {
                let projected = outcome.as_ref().ok().map(|p| p[i]);
                let delta = match projected {
                    Some(p) if p.shortfall > 0 => {
                        format!("{}  {}", t("Still needed"), format_bytes(p.shortfall))
                    }
                    Some(p) if p.free != d.free => format!(
                        "{}{}",
                        if p.free > d.free { "+" } else { "−" },
                        format_bytes(p.free.abs_diff(d.free))
                    ),
                    Some(_) => t("No change"),
                    None => "—".into(),
                };
                PlanDrive {
                    label: format!("{}:   ·   {}", d.letter, format_bytes(d.total)).into(),
                    before: format_bytes(d.free).into(),
                    after: projected.map_or_else(|| "—".into(), |p| format_bytes(p.free).into()),
                    current: (d.free as f64 / d.total as f64) as f32,
                    projected: projected.map_or(0., |p| (p.free as f64 / d.total as f64) as f32),
                    low: projected.is_none_or(|p| p.shortfall > 0),
                    valid: projected.is_some(),
                    delta: delta.into(),
                }
            })
            .collect::<Vec<_>>();
        data.set_drives(Rc::new(VecModel::from(rows)).into());
    }

    fn apply(&self, w: &MainWindow) -> bool {
        if self.section != 1
            || self.recycle != w.get_recycle_downloads()
            || !w.global::<PlannerData>().get_can_review()
        {
            return false;
        }
        let Some(generation) = self.generation else {
            return false;
        };
        let ids = self.picked.iter().copied().collect::<Vec<_>>();
        self.cleanup.borrow_mut().apply_plan(w, generation, &ids)
    }
}

pub(super) fn bind(w: &MainWindow, state: Shared<PlannerState>) {
    let data = w.global::<PlannerData>();
    let weak = w.as_weak();
    let s = state.clone();
    data.on_change(move |key, value| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().change(&w, key.as_str(), value);
        }
    });
    let weak = w.as_weak();
    data.on_review(move || {
        let Some(w) = weak.upgrade() else { return };
        let applied = state.borrow().apply(&w);
        if applied {
            w.invoke_navigate(RESULTS);
        } else {
            w.set_notice(t("Scan again to refresh the plan.").into());
        }
    });
    let weak = w.as_weak();
    data.on_scan(move || {
        if let Some(w) = weak.upgrade() {
            w.invoke_scan();
        }
    });
}
