//! The Slint models are views over a single scan. Only its original, unmodified
//! findings can reach the cleanup worker, never a path or action from the UI.
mod bin;
use super::{CleanupData, CleanupRow, ConfirmRow, MainWindow};
use crate::Controls::symbol;
use crate::Core::localise::diagnostic;
use crate::Core::{
    catalog::{Action, CUSTOM, DEVELOPERS, MODELS, PROJECTS},
    engine::Finding,
    format_bytes,
    localise::t,
    number, platform,
    spacemap::safe_display,
};
use slint::{ComponentHandle, Image, Model, VecModel};
use std::{cell::RefCell, collections::BTreeMap, path::Path, rc::Rc};

pub(super) fn caption(group: &str) -> (&str, &str) {
    match group {
        "Temporary" => (
            "Temporary files",
            "Files apps leave behind while they work. Only files older than a day are included.",
        ),
        "Browsers" => (
            "Browser caches",
            "Saved copies of web content. Your bookmarks, passwords and browsing history stay in place.",
        ),
        "Applications" => (
            "App caches",
            "Cached files that applications can rebuild when you next use them.",
        ),
        MODELS => (
            MODELS,
            "Check each local model. You may need to download it again.",
        ),
        CUSTOM => (
            CUSTOM,
            "Review files matching the rules you saved in Settings.",
        ),
        DEVELOPERS => (
            DEVELOPERS,
            "Close your development tools first. Some files may need to be downloaded again.",
        ),
        PROJECTS => (
            PROJECTS,
            "Review each project before deleting its build files. The next build may take longer.",
        ),
        "Crash reports" => (
            "Crash reports",
            "Diagnostic files kept after Windows or an application stops unexpectedly.",
        ),
        "Shader caches" => (
            "Graphics shader caches",
            "Compiled graphics data. Games may briefly stutter while rebuilding it.",
        ),
        "Recycle Bin" => (
            "Recycle Bin",
            "Only checked items will be permanently deleted.",
        ),
        "Windows leftovers" => (
            "Windows leftovers",
            "Selected Windows files will be permanently deleted.",
        ),
        "Old installers" => (
            "Old installers",
            "Setup files at least a week old, directly in Downloads. Subfolders are excluded.",
        ),
        "Large downloads" | "Downloads" => (
            "Large downloads",
            "Large files left in Downloads. These could be personal files.",
        ),
        "Steam games" => (
            "Unplayed Steam games",
            "Games you haven’t played recently. Steam handles the uninstallation.",
        ),
        "Hibernation" => (
            "Hibernation file",
            "Turning hibernation off frees this space and also disables Fast Startup.",
        ),
        "Windows.old" => (
            "Previous Windows installation",
            "Windows Storage can remove the files kept for rolling back an upgrade.",
        ),
        "Unverified app folders" => (
            "Unverified app folders",
            "The installed app list is incomplete. Check each folder for files you still need.",
        ),
        "Leftover app folders" => (
            "Leftover app folders",
            "AppData folders may contain saved settings, games or other personal data.",
        ),
        _ => (group, "Expand this category to review its items."),
    }
}

struct Group {
    name: String,
    caution: bool,
    inspect_only: bool,
    readonly_count: u64,
    ids: Vec<usize>,
    size: u64,
}

fn groups_for(findings: &[Finding]) -> Vec<Group> {
    let mut categories = BTreeMap::new();
    for (id, f) in findings.iter().enumerate() {
        let category = categories.entry(&f.rule.group).or_insert_with(|| Group {
            name: f.rule.group.clone(),
            caution: false,
            inspect_only: true,
            readonly_count: 0,
            ids: Vec::new(),
            size: 0,
        });
        category.inspect_only &= f.rule.action.inspect_only();
        category.readonly_count = category.readonly_count.saturating_add(f.readonly_files());
        category.caution |= f.rule.requires_review() || f.readonly_files() != 0;
        category.ids.push(id);
        category.size = category.size.saturating_add(f.bytes);
    }
    let mut groups: Vec<_> = categories.into_values().collect();
    for group in &mut groups {
        group.ids.sort_by(|&a, &b| {
            findings[b]
                .bytes
                .cmp(&findings[a].bytes)
                .then_with(|| findings[a].rule.label.cmp(&findings[b].rule.label))
        });
    }
    groups.sort_by(|a, b| {
        a.caution
            .cmp(&b.caution)
            .then_with(|| b.size.cmp(&a.size))
            .then_with(|| a.name.cmp(&b.name))
    });
    groups
}

fn operation(f: &Finding, recycle: bool) -> &'static str {
    match f.rule.action {
        Action::RecycleBin => "Delete selected items",
        action if action.recycles(recycle) => "Send to Recycle Bin",
        action if action.inspect_only() => "Inspect only",
        _ if f.readonly_files() != 0 => "Delete including read-only cache files",
        Action::Steam(_) => "Open Steam uninstaller",
        Action::WindowsOld => "Open Windows storage settings",
        Action::DockerCache => "Prune Docker build cache",
        Action::Hibernate => "Turn off hibernation and Fast Startup",
        _ => "Permanently delete",
    }
}

fn folder(f: &Finding) -> Option<&Path> {
    match f.rule.action {
        Action::Tree
        | Action::SystemTree
        | Action::Cache
        | Action::LauncherProfile
        | Action::InspectOnly
        | Action::Leftover
        | Action::OwnFiles
        | Action::Steam(_)
        | Action::WindowsOld => Some(&f.rule.path),
        Action::Installer
        | Action::LargeDownload
        | Action::File
        | Action::Hibernate
        | Action::DockerCache => f.rule.path.parent(),
        Action::RecycleBin => None,
    }
}

fn clears_launcher_profile(f: &Finding) -> bool {
    f.rule.action == Action::LauncherProfile
}

fn item_title(f: &Finding) -> slint::SharedString {
    let name = f.rule.display_label();
    if f.rule.running {
        format!(
            "{name} · {}",
            t("This application is running. Close it before cleanup.")
        )
        .into()
    } else {
        name.into()
    }
}

// For display only. Every operation uses the finding's original path.
fn display_path(f: &Finding) -> String {
    safe_display(&f.rule.path.to_string_lossy())
}

/// Whether the note about a location has its path in front of it. The
/// confirmation leaves the note out, so that the path has all the room.
fn noted(f: &Finding) -> bool {
    matches!(
        f.rule.group.as_str(),
        DEVELOPERS | PROJECTS | MODELS | CUSTOM
    )
}

fn detail(f: &Finding) -> slint::SharedString {
    if f.rule.action == Action::RecycleBin {
        format!(
            "{} {} · {}",
            t("Items selected"),
            number(f.files.into()),
            t("All drives")
        )
        .into()
    } else if f.rule.group == "Unverified app folders" && f.rule.action == Action::Leftover {
        format!(
            "{} · {} · {}",
            t("This folder may still be in use."),
            t(&f.rule.detail),
            display_path(f)
        )
        .into()
    } else if f.rule.path.as_os_str().is_empty() {
        t(&f.rule.detail).into()
    } else if noted(f) && !f.rule.detail.is_empty() {
        // Projects can have identical names. Keep the location first.
        format!("{} · {}", display_path(f), t(&f.rule.detail)).into()
    } else if (matches!(f.rule.action, Action::Steam(_) | Action::InspectOnly)
        || clears_launcher_profile(f)
        || f.rule.action.can_recycle()
        || f.rule.action.windows_cleanup())
        && !matches!(f.rule.detail.as_str(), "" | "Permanently delete")
    {
        format!("{} · {}", t(&f.rule.detail), display_path(f)).into()
    } else {
        display_path(f).into()
    }
}

pub(super) fn initial_selection(f: &Finding, elevated: bool) -> bool {
    // Permanent deletion from the Recycle Bin always requires an explicit choice.
    if f.rule.action == Action::RecycleBin {
        return false;
    }
    // Only an elevated scan can preselect the fixed Windows targets.
    // These entries still require review and are never eligible for a plan.
    f.readonly_files() == 0
        && (f.rule.auto_selectable()
            || (elevated && f.rule.default_selected && f.rule.windows_target().is_some()))
}

#[derive(Default)]
pub(super) struct CleanupState {
    generation: u64,
    demo: bool,
    findings: Vec<Finding>,
    groups: Vec<Group>,
    chosen: Vec<bool>,
    expanded: Option<usize>,
    bin_view: Option<bin::View>,
    bin_choice: Rc<RefCell<bin::Choice>>,
    // A change to the recycle preference requires reviewing the new actions.
    reviewed_recycle: Option<bool>,
}

impl CleanupState {
    pub(super) fn new(demo: bool) -> Self {
        Self {
            demo,
            ..Default::default()
        }
    }

    pub(super) fn load(&mut self, w: &MainWindow, findings: Vec<Finding>) {
        self.generation = self.generation.wrapping_add(1);
        self.close_confirm(w);
        self.expanded = None;
        self.bin_view = None;
        self.initialise_selection(findings, w.global::<super::SettingsData>().get_elevated());
        self.refresh(w);
        w.global::<CleanupData>().set_offset(0.);
    }

    fn initialise_selection(&mut self, findings: Vec<Finding>, elevated: bool) {
        let elevated = elevated && !self.demo;
        self.groups = groups_for(&findings);
        self.chosen = findings
            .iter()
            .map(|f| initial_selection(f, elevated))
            .collect();
        self.bin_choice = Default::default();
        self.findings = findings;
    }

    pub(super) fn all(&self) -> &[Finding] {
        &self.findings
    }

    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    // The Windows Storage handoff is available even when every protected
    // location is unreadable. A report or demo must never launch it.
    fn can_review_storage(&self, page: i32, scanned: bool) -> bool {
        !self.demo && scanned && page == super::RESULTS && self.reviewed_recycle.is_none()
    }

    /// Only choose indices from the exact scan seen by the planner. Opening
    /// the normal results page still requires review and a separate confirmation.
    pub(super) fn apply_plan(&mut self, w: &MainWindow, generation: u64, ids: &[usize]) -> bool {
        if generation != self.generation
            || ids.is_empty()
            || w.get_busy()
            || !w.get_scanned()
            || w.global::<CleanupData>().get_confirming()
            || ids.iter().any(|&id| {
                self.findings.get(id).is_none_or(|f| {
                    !f.rule.action.removes_files()
                        || (f.rule.requires_review() && !f.rule.action.is_download())
                        || f.readonly_files() != 0
                        || f.allocated_bytes().is_none_or(|bytes| bytes == 0)
                        || f.rule.action.recycles(w.get_recycle_downloads())
                })
            })
        {
            return false;
        }
        self.bin_view = None;
        self.bin_choice.borrow_mut().clear();
        self.chosen.fill(false);
        for &id in ids {
            self.chosen[id] = true;
        }
        self.expanded = None;
        w.global::<CleanupData>().set_offset(0.);
        self.refresh(w);
        true
    }

    pub(super) fn totals(&self) -> (u64, u64) {
        self.groups.iter().fold((0u64, 0u64), |(safe, review), g| {
            if g.inspect_only {
                (safe, review)
            } else if g.caution {
                (
                    safe,
                    g.ids
                        .iter()
                        .filter(|&&id| !self.findings[id].rule.action.inspect_only())
                        .fold(review, |sum, &id| {
                            sum.saturating_add(self.findings[id].bytes)
                        }),
                )
            } else {
                (safe.saturating_add(g.size), review)
            }
        })
    }

    fn picked(&self) -> impl Iterator<Item = &Finding> {
        self.findings
            .iter()
            .zip(&self.chosen)
            .filter_map(|(f, &checked)| (checked && !f.rule.action.inspect_only()).then_some(f))
    }

    pub(super) fn selected(&self) -> Vec<Finding> {
        self.picked()
            .map(|f| {
                if f.rule.action == Action::RecycleBin {
                    f.with_bin_items(self.bin_choice.borrow().selected(f.bin_items()))
                } else {
                    f.clone()
                }
            })
            .collect()
    }

    fn update_totals(&self, w: &MainWindow) {
        let (count, size) = self.picked().fold((0, 0u64), |(n, size), f| {
            let bytes = if f.rule.action == Action::RecycleBin {
                self.bin_choice.borrow().bytes
            } else {
                f.bytes
            };
            (n + 1, size.saturating_add(bytes))
        });
        let data = w.global::<CleanupData>();
        data.set_selected_count(count);
        let prefix = if self.bin_choice.borrow().unknown > 0 {
            "≥ "
        } else {
            ""
        };
        data.set_selected_size(format!("{prefix}{}", format_bytes(size)).into());
    }

    fn bin_id(&self, group: &Group) -> Option<usize> {
        let [id] = group.ids.as_slice() else {
            return None;
        };
        (self.findings[*id].rule.action == Action::RecycleBin).then_some(*id)
    }

    fn checks(&self, group: &Group) -> (bool, bool) {
        if let Some(id) = self.bin_id(group) {
            let n = self.bin_choice.borrow().count;
            let len = self.findings[id].bin_items().len();
            return (n > 0 && n == len, n > 0 && n < len);
        }
        let checked = group.ids.iter().filter(|&&id| self.chosen[id]).count();
        let count = group
            .ids
            .iter()
            .filter(|&&id| !self.findings[id].rule.action.inspect_only())
            .count();
        (
            checked > 0 && checked == count,
            checked > 0 && checked < count,
        )
    }

    pub(super) fn refresh(&mut self, w: &MainWindow) {
        let data = w.global::<CleanupData>();
        let mut rows = Vec::new();
        let mut listing = None;
        for (i, g) in self.groups.iter().enumerate() {
            let (title, note) = caption(&g.name);
            let (checked, partial) = self.checks(g);
            let expanded = self.expanded == Some(i);
            let bin_id = self.bin_id(g);
            rows.push(CleanupRow {
                group_id: i as i32,
                item_id: -1,
                title: t(title).into(),
                detail: if let Some(id) = bin_id {
                    self.bin_caption(id)
                } else if g.name == "Windows leftovers" && !self.demo && !w.global::<super::SettingsData>().get_elevated() {
                    t("Windows may require administrator access. Restart as Administrator from Home if access is denied.").into()
                } else if g.ids.iter().any(|&id| clears_launcher_profile(&self.findings[id])) {
                    t("Clearing Steam or Epic browser data may sign you out.").into()
                } else if g.readonly_count > 0 {
                    format!("{} · {}", t("Read-only cache files"), number(g.readonly_count.into())).into()
                } else {
                    t(note).into()
                },
                inspect_only: g.inspect_only
                    || bin_id.is_some_and(|id| {
                        self.bin_view.is_some() || self.findings[id].bin_items().is_empty()
                    }),
                amount: format_bytes(g.size).into(),
                icon: category_icon(&g.name),
                caution: g.caution,
                expanded,
                checked,
                partial,
                browse: false,
                ..Default::default()
            });
            if expanded && let Some(id) = bin_id {
                listing = Some((i, id));
            } else if expanded {
                rows.extend(g.ids.iter().map(|&id| {
                    let f = &self.findings[id];
                    CleanupRow {
                        group_id: i as i32,
                        item_id: id as i32,
                        title: item_title(f),
                        detail: detail(f),
                        inspect_only: f.rule.action.inspect_only(),
                        amount: format_bytes(f.bytes).into(),
                        checked: self.chosen[id],
                        browse: !self.demo && folder(f).is_some(),
                        ..Default::default()
                    }
                }));
            }
        }
        data.set_rows(if let Some((group, id)) = listing {
            bin::model(
                rows,
                group,
                &self.findings[id],
                self.bin_choice.clone(),
                self.bin_view.as_ref(),
            )
        } else {
            Rc::new(VecModel::from(rows)).into()
        });
        data.set_bin_loading(matches!(self.bin_view, Some(bin::View::Loading(_))));
        self.update_totals(w);
        if data.get_confirming() {
            self.show_confirm(w);
        }
    }

    fn bin_caption(&self, id: usize) -> slint::SharedString {
        let f = &self.findings[id];
        // Not an empty bin. Opening the section lists it again.
        if !f.bin_listed() {
            return format!(
                "{} {}",
                t("Could not list the Recycle Bin."),
                t("Open this section to try again.")
            )
            .into();
        }
        let n = self.bin_choice.borrow().count;
        format!(
            "{} {}/{} · {}",
            t("Items selected"),
            number(n as u128),
            number(f.files.into()),
            t("Only checked items will be permanently deleted.")
        )
        .into()
    }

    fn update_bin(&mut self, i: usize, id: usize) {
        if let Some(bin::View::Ready(items)) = self.bin_view.take() {
            let previous = &self.findings[id];
            self.bin_choice
                .borrow_mut()
                .reconcile(previous.bin_items(), &items);
            self.findings[id] = previous.with_bin_items(items);
            self.groups[i].size = self.findings[id].bytes;
            self.chosen[id] = self.bin_choice.borrow().count > 0;
        }
    }

    pub(super) fn tick_bin(&mut self, w: &MainWindow) {
        if self.bin_view.is_none() {
            return;
        }
        if w.get_page() != super::RESULTS || w.get_busy() {
            self.bin_view = None;
            self.expanded = None;
            self.refresh(w);
            return;
        }
        if self.bin_view.as_mut().is_some_and(bin::View::poll)
            && let Some(i) = self.expanded
            && let Some(id) = self.bin_id(&self.groups[i])
        {
            if matches!(self.bin_view, Some(bin::View::Failed)) {
                self.chosen[id] = false;
                self.bin_choice.borrow_mut().clear();
            } else {
                self.update_bin(i, id);
            }
            self.refresh(w);
            w.global::<CleanupData>().set_offset(-(i as f32) * 66.);
        }
    }

    fn expand(&mut self, w: &MainWindow, i: usize) {
        if self.reviewed_recycle.is_some() || i >= self.groups.len() {
            return;
        }
        self.expanded = (self.expanded != Some(i)).then_some(i);
        self.bin_view = None;
        if self.expanded.is_some()
            && let Some(id) = self.bin_id(&self.groups[i])
        {
            self.bin_view = Some(bin::View::open(self.demo));
            if matches!(self.bin_view, Some(bin::View::Ready(_))) {
                self.update_bin(i, id);
            }
            if matches!(self.bin_view, Some(bin::View::Failed)) {
                self.chosen[id] = false;
                self.bin_choice.borrow_mut().clear();
            }
        }
        self.refresh(w);
        // Only one open category, so all preceding rows are headers.
        w.global::<CleanupData>().set_offset(-(i as f32) * 66.);
    }

    fn change(&mut self, i: usize, item: i32) -> bool {
        if self.reviewed_recycle.is_some() {
            return false;
        }
        let Some(g) = self.groups.get(i) else {
            return false;
        };
        if g.inspect_only {
            return false;
        }
        if let Some(id) = self.bin_id(g) {
            if self.bin_view.is_some() || (item != -1 && self.expanded != Some(i)) {
                return false;
            }
            let mut choice = self.bin_choice.borrow_mut();
            if !choice.toggle(self.findings[id].bin_items(), item) {
                return false;
            }
            self.chosen[id] = choice.count > 0;
            return true;
        }
        if item == -1 {
            let enable = !self.checks(g).0;
            for &id in &g.ids {
                self.chosen[id] = enable && !self.findings[id].rule.action.inspect_only();
            }
        } else if self.expanded == Some(i) && g.ids.contains(&(item as usize)) {
            if self.findings[item as usize].rule.action.inspect_only() {
                return false;
            }
            self.chosen[item as usize] ^= true;
        } else {
            return false;
        }
        true
    }

    fn toggle(&mut self, w: &MainWindow, i: usize, item: i32) {
        if !self.change(i, item) {
            return;
        }
        // Preserve the viewport and keyboard focus even in a long Downloads list.
        let model = w.global::<CleanupData>().get_rows();
        let (checked, partial) = self.checks(&self.groups[i]);
        let index = i + self
            .expanded
            .filter(|&e| e < i)
            .map_or(0, |_| model.row_count().saturating_sub(self.groups.len()));
        if let Some(mut header) = model.row_data(index) {
            if let Some(id) = self.bin_id(&self.groups[i]) {
                header.detail = self.bin_caption(id);
            }
            header.checked = checked;
            header.partial = partial;
            model.set_row_data(index, header);
        }
        if self.expanded == Some(i) && self.bin_id(&self.groups[i]).is_some() {
            if item == -1 {
                self.refresh(w);
            } else {
                let k = index + 1 + item as usize;
                if let Some(row) = model.row_data(k) {
                    model.set_row_data(k, row);
                }
            }
        } else if self.expanded == Some(i) {
            for (pos, &id) in self.groups[i].ids.iter().enumerate() {
                if item != -1 && item as usize != id {
                    continue;
                }
                let k = index + pos + 1;
                if let Some(mut row) = model.row_data(k) {
                    row.checked = self.chosen[id];
                    model.set_row_data(k, row);
                }
            }
        }
        self.update_totals(w);
    }

    pub(super) fn show_review(&mut self, w: &MainWindow) {
        if !self.demo {
            return;
        }
        if let Some(i) = self.groups.iter().position(|g| {
            g.ids
                .iter()
                .any(|&id| self.findings[id].rule.action == Action::Installer)
        }) {
            for &id in self.groups[i].ids.iter().take(3) {
                self.chosen[id] = true;
            }
            self.expanded = None;
            self.expand(w, i);
        }
    }

    pub(super) fn show_confirm(&mut self, w: &MainWindow) {
        if matches!(self.bin_view, Some(bin::View::Loading(_))) {
            return;
        }
        let recycle = w.get_recycle_downloads();
        let selection = self.selected();
        let rows: Vec<_> = crate::Core::engine::cleanup_order(&selection)
            .map(|f| ConfirmRow {
                title: item_title(f),
                detail: if noted(f) {
                    display_path(f).into()
                } else {
                    detail(f)
                },
                amount: format_bytes(f.bytes).into(),
                operation: t(operation(f, recycle)).into(),
            })
            .collect();
        if rows.is_empty() {
            return self.close_confirm(w);
        }
        self.reviewed_recycle = Some(recycle);
        let data = w.global::<CleanupData>();
        data.set_launcher_selected(selection.iter().any(|f| clears_launcher_profile(f)));
        data.set_windows_selected(selection.iter().any(|f| f.rule.action.windows_cleanup()));
        data.set_unverified_selected(selection.iter().any(|f| {
            f.rule.group == "Unverified app folders" && f.rule.action == Action::Leftover
        }));
        data.set_leftover_action(
            selection
                .iter()
                .find(|f| f.rule.action == Action::Leftover)
                .map(|f| t(operation(f, recycle)).into())
                .unwrap_or_default(),
        );
        data.set_bin_count(
            selection
                .iter()
                .find(|f| f.rule.action == Action::RecycleBin)
                .map(|f| number(f.files.into()).into())
                .unwrap_or_default(),
        );
        let readonly = self
            .picked()
            .fold(0u64, |n, f| n.saturating_add(f.readonly_files()));
        data.set_readonly_count(if readonly == 0 {
            Default::default()
        } else {
            number(readonly.into()).into()
        });
        data.set_review(
            if let Some(selected) = selection
                .into_iter()
                .find(|f| f.rule.action == Action::RecycleBin)
            {
                Rc::new(bin::Review {
                    summary: rows,
                    selected,
                })
                .into()
            } else {
                Rc::new(VecModel::from(rows)).into()
            },
        );
        data.set_confirming(true);
    }

    pub(super) fn close_confirm(&mut self, w: &MainWindow) {
        self.reviewed_recycle = None;
        let data = w.global::<CleanupData>();
        data.set_confirming(false);
        data.set_launcher_selected(false);
        data.set_windows_selected(false);
        data.set_unverified_selected(false);
        data.set_leftover_action(Default::default());
        data.set_bin_count(Default::default());
        data.set_review(Default::default());
    }

    fn accept(&mut self, w: &MainWindow) -> bool {
        if !w.global::<CleanupData>().get_confirming() || self.reviewed_recycle.is_none() {
            return false;
        }
        if self.reviewed_recycle != Some(w.get_recycle_downloads()) {
            self.show_confirm(w);
            return false;
        }
        self.close_confirm(w);
        self.chosen.contains(&true)
    }
}

pub(super) fn bind(
    w: &MainWindow,
    state: Rc<RefCell<CleanupState>>,
    tx: std::sync::mpsc::Sender<super::Event>,
) {
    let data = w.global::<CleanupData>();
    data.set_demo(state.borrow().demo);
    data.set_tick(symbol(0));
    data.set_up(symbol(1));
    data.set_down(symbol(2));
    data.set_external(symbol(3));
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_toggle(move |i, id| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().toggle(&w, i as usize, id);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_expand(move |i| {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().expand(&w, i as usize);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_browse(move |id| {
        let Some(w) = weak.upgrade() else {
            return;
        };
        let state = s.borrow();
        if state.demo || state.reviewed_recycle.is_some() {
            return;
        }
        if let Some(dir) = state.all().get(id as usize).and_then(folder)
            && let Err(error) = platform::open_folder(dir)
        {
            w.set_notice(diagnostic(error).into());
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_review_storage(move || {
        let Some(w) = weak.upgrade() else { return };
        if !s.borrow().can_review_storage(w.get_page(), w.get_scanned())
            || w.get_busy()
            || w.get_save_popup_visible()
            || w.global::<CleanupData>().get_confirming()
            || w.global::<super::SettingsData>().get_hibernating()
            || w.global::<super::ReportsData>().get_standalone()
        {
            return;
        }
        // The URI is fixed by the platform layer. No finding is selected,
        // no cleanup is requested and no bytes are credited by this action.
        if let Err(error) = platform::windows_storage() {
            w.set_notice(diagnostic(error).into());
        }
    });
    let weak = w.as_weak();
    data.on_rescan(move || {
        if let Some(w) = weak.upgrade()
            && !w.global::<CleanupData>().get_confirming()
        {
            w.invoke_scan();
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_review_selection(move || {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().show_confirm(&w);
        }
    });
    let (s, weak) = (state.clone(), w.as_weak());
    data.on_dismiss(move || {
        if let Some(w) = weak.upgrade() {
            s.borrow_mut().close_confirm(&w);
        }
    });
    let weak = w.as_weak();
    data.on_accept(move || {
        let Some(w) = weak.upgrade() else {
            return;
        };
        let mut state = state.borrow_mut();
        if w.get_page() == super::RESULTS && w.get_scanned() && !w.get_busy() && state.accept(&w) {
            // Only the shared confirmation can issue a cleanup. Freeze the exact checked rows.
            let _ = tx.send(super::Event::Clean(
                state.selected(),
                w.get_recycle_downloads(),
                w.global::<super::SettingsData>().get_readonly_caches(),
                state.generation,
            ));
        }
    });
}

fn category_icon(name: &str) -> Image {
    symbol(category_index(name))
}

// Labels can select a built-in drawing but never supply SVG path data.
fn category_index(name: &str) -> usize {
    match name {
        "Recycle Bin" => 4,
        "Browsers" => 5,
        "Applications" | DEVELOPERS => 6,
        "Shader caches" => 7,
        "Crash reports" => 8,
        "Old installers" | "Large downloads" | "Downloads" => 9,
        "Hibernation" => 10,
        "Steam games" => 11,
        "Temporary" => 12,
        _ => 13,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_warnings_do_not_depend_on_display_text_or_process_state() {
        let mut item = crate::Core::demo::findings()
            .into_iter()
            .find(|f| f.rule.group == "Applications")
            .unwrap();
        item.rule.action = Action::LauncherProfile;
        item.rule.default_selected = true;
        item.rule.detail.clear();
        for running in [true, false] {
            item.rule.running = running;
            assert!(clears_launcher_profile(&item));
            assert!(!initial_selection(&item, false) && !initial_selection(&item, true));
            let mut state = CleanupState::default();
            state.initialise_selection(vec![item.clone()], false);
            assert_eq!(state.totals(), (0, item.bytes));
        }
        item.rule.action = Action::Cache;
        item.rule.detail = crate::Core::catalog::LAUNCHER_DETAIL.into();
        assert!(!clears_launcher_profile(&item));
        assert!(initial_selection(&item, false));
    }

    #[test]
    fn category_names_cannot_supply_svg_markup_or_external_resources() {
        let fallback = category_index("");
        for label in [
            r#"Browsers"/><image href="file:///outside.svg"/>"#,
            "M1 1h2",
            "https://example.invalid/icon.svg",
        ] {
            assert_eq!(category_index(label), fallback);
        }
        assert_ne!(category_index("Browsers"), fallback);
    }

    fn sample() -> CleanupState {
        let mut state = CleanupState::new(true);
        state.initialise_selection(crate::Core::demo::findings(), false);
        state
    }

    #[test]
    fn safe_and_review_totals_are_independent_of_selection() {
        let mut state = sample();
        let (safe, review) = state.totals();
        assert_eq!(
            safe + review,
            state
                .all()
                .iter()
                .filter(|f| !f.rule.action.inspect_only())
                .map(|f| f.bytes)
                .sum::<u64>()
        );
        assert!(state.picked().all(|f| f.rule.default_selected));
        assert_eq!(
            safe,
            state
                .picked()
                .filter(|f| !f.rule.requires_review())
                .map(|f| f.bytes)
                .sum::<u64>()
        );
        let i = state
            .groups
            .iter()
            .position(|g| g.name == "Old installers")
            .unwrap();
        state.expanded = Some(i);
        let id = state.groups[i].ids[0];
        let original = state.selected().len();
        assert!(state.change(i, id as i32));
        assert_eq!(state.selected().len(), original + 1);
        assert_eq!(state.checks(&state.groups[i]), (false, true));
        assert!(state.change(i, -1));
        assert_eq!(state.checks(&state.groups[i]), (true, false));
        assert!(state.change(i, -1));
        assert_eq!(state.selected().len(), original);
        assert_eq!(state.totals(), (safe, review));
    }

    #[test]
    fn shared_models_never_disable_or_join_independent_model_cleanup() {
        let model = crate::Core::demo::findings()
            .into_iter()
            .find(|r| r.rule.group == MODELS)
            .unwrap();
        let mut shared = model.clone();
        shared.rule.action = Action::InspectOnly;
        shared.rule.label = "Ollama".into();
        let mut state = CleanupState::new(false);
        state.initialise_selection(vec![model.clone(), shared], true);
        assert_eq!(state.totals(), (0, model.bytes));
        assert!(state.change(0, -1));
        assert_eq!(state.selected().len(), 1);
        assert_eq!(state.checks(&state.groups[0]), (true, false));
        assert!(!state.chosen[1]);
    }

    #[test]
    fn developer_locations_require_a_choice_even_when_elevated() {
        for group in [
            "Developer caches",
            "Project build files",
            "AI models",
            "Your rules",
        ] {
            let mut item = crate::Core::demo::findings()
                .into_iter()
                .find(|f| f.rule.group == group)
                .unwrap();
            assert!(!item.rule.default_selected && item.rule.requires_review());
            assert_eq!(operation(&item, true), "Permanently delete");
            assert!(detail(&item).starts_with(&display_path(&item)));
            assert!(detail(&item).ends_with(&t(&item.rule.detail)));
            // Even a stale default must not turn a reviewed rule into a safe one.
            item.rule.default_selected = true;
            for elevated in [false, true] {
                let mut state = CleanupState::new(false);
                state.initialise_selection(vec![item.clone()], elevated);
                assert_eq!(state.totals(), (0, item.bytes));
                assert!(state.selected().is_empty());
                assert!(state.groups[0].caution && !state.groups[0].inspect_only);
                state.expanded = Some(0);
                assert!(state.change(0, 0));
                assert_eq!(state.selected()[0].rule.path, item.rule.path);
                assert!(state.change(0, -1));
                assert!(state.selected().is_empty());
            }
        }
    }

    #[test]
    fn shader_cache_starts_checked_and_can_be_cleared_independently() {
        let mut state = sample();
        let group = state
            .groups
            .iter()
            .position(|g| g.name == "Shader caches")
            .unwrap();
        assert_eq!(state.checks(&state.groups[group]), (true, false));
        assert!(state.change(group, -1));
        assert_eq!(state.checks(&state.groups[group]), (false, false));
        for category in ["Browsers", "Temporary"] {
            let g = state.groups.iter().find(|g| g.name == category).unwrap();
            assert_eq!(state.checks(g), (true, false));
        }
    }

    #[test]
    fn inspection_only_cannot_be_selected_or_counted_even_with_a_stale_default() {
        let mut f = crate::Core::demo::findings().remove(0);
        f.rule.action = Action::InspectOnly;
        f.rule.default_selected = true;
        assert!(!initial_selection(&f, false));
        assert_eq!(folder(&f), Some(f.rule.path.as_path()));
        let mut state = CleanupState {
            groups: groups_for(std::slice::from_ref(&f)),
            findings: vec![f],
            chosen: vec![false],
            expanded: Some(0),
            ..Default::default()
        };
        assert!(!state.change(0, -1));
        assert!(!state.change(0, 0));
        state.chosen[0] = true;
        assert!(state.selected().is_empty());
        assert_eq!(state.totals(), (0, 0));
    }

    #[test]
    fn bin_requires_opt_in_and_stays_out_of_plans_and_saved_reports() {
        let mut state = sample();
        let group = state
            .groups
            .iter()
            .position(|g| g.name == "Recycle Bin")
            .unwrap();
        let id = state.groups[group].ids[0];
        let original = state.selected().len();
        assert!(state.groups[group].caution && !state.groups[group].inspect_only);
        assert!(!state.findings[id].rule.default_selected && !state.chosen[id]);
        assert_eq!(state.checks(&state.groups[group]), (false, false));
        assert!(
            state
                .selected()
                .iter()
                .all(|f| f.rule.action != Action::RecycleBin)
        );
        assert!(state.change(group, -1));
        assert!(state.chosen[id]);
        assert_eq!(state.checks(&state.groups[group]), (true, false));
        let bin = state
            .selected()
            .into_iter()
            .find(|f| f.rule.action == Action::RecycleBin)
            .unwrap();
        assert_eq!(bin.bin_items(), state.findings[id].bin_items());
        assert_eq!((bin.files, bin.bytes), (117, 3_720_000_000));
        assert!(!bin.rule.auto_selectable());
        assert!(!initial_selection(&bin.with_bin_items(Vec::new()), false));
        assert!(state.change(group, -1));
        assert_eq!(state.selected().len(), original);
        assert!(state.change(group, -1));
        assert!(state.chosen[id]);
        assert_eq!(state.selected().len(), original + 1);
        state.reviewed_recycle = Some(true);
        assert!(!state.change(group, -1));
        state.reviewed_recycle = None;
        state.expanded = Some(group);
        assert!(state.change(group, 0));
        assert!(state.chosen[id]);
        assert_eq!(state.checks(&state.groups[group]), (false, true));
        let partial = state
            .selected()
            .into_iter()
            .find(|f| f.rule.action == Action::RecycleBin)
            .unwrap();
        assert_eq!(partial.files, 116);
        assert_eq!(partial.bytes, 3_720_000_000 - 1_430_000_000);
        assert!(state.change(group, -1));
        assert!(state.change(group, -1));
        assert!(!state.chosen[id]);
        let report = crate::Core::storage::Report::new(state.all(), None);
        assert!(
            report
                .findings
                .iter()
                .all(|f| f.id != state.findings[id].rule.id)
        );
    }

    #[test]
    fn a_fresh_scan_clears_bin_choices_even_with_a_stale_default() {
        let mut entry = crate::Core::demo::findings()
            .into_iter()
            .find(|f| f.rule.action == Action::RecycleBin)
            .unwrap();
        entry.rule.default_selected = true;
        assert!(!entry.rule.auto_selectable() && !entry.rule.weekly());
        let mut state = CleanupState::default();
        for elevated in [false, true, false] {
            state.initialise_selection(vec![entry.clone()], elevated);
            assert!(state.selected().is_empty());
            assert_eq!(state.checks(&state.groups[0]), (false, false));
            assert!(state.change(0, -1));
            assert_eq!(state.selected()[0].bin_items(), entry.bin_items());
        }
    }

    #[test]
    fn refreshed_bin_preserves_exclusions_by_identity_and_never_inherits_by_position() {
        let mut state = sample();
        let group = state
            .groups
            .iter()
            .position(|g| g.name == "Recycle Bin")
            .unwrap();
        let id = state.groups[group].ids[0];
        state.expanded = Some(group);
        let mut current = state.findings[id].bin_items().to_vec();
        assert!(state.change(group, -1));
        assert!(state.change(group, 0));
        let excluded = current[0].clone();
        current.reverse();
        let mut added = excluded.clone();
        added.identity = vec![33, 22, 11];
        current.insert(0, added.clone());
        state.bin_view = Some(bin::View::Ready(current));
        state.update_bin(group, id);
        assert_eq!(state.checks(&state.groups[group]), (false, true));
        let frozen = state
            .selected()
            .into_iter()
            .find(|f| f.rule.action == Action::RecycleBin)
            .unwrap();
        assert_eq!(frozen.files, 116);
        assert!(!frozen.bin_items().contains(&excluded));
        assert!(!frozen.bin_items().contains(&added));
        assert!(state.change(group, -1));
        assert_eq!(state.bin_choice.borrow().count, 118);
        assert_eq!(frozen.files, 116);
    }

    #[test]
    fn windows_storage_is_limited_to_live_unconfirmed_results_even_when_empty() {
        let mut state = CleanupState::new(false);
        assert!(state.can_review_storage(super::super::RESULTS, true));
        assert!(!state.can_review_storage(super::super::RESULTS, false));
        assert!(!state.can_review_storage(super::super::REPORTS, true));
        assert!(!CleanupState::new(true).can_review_storage(super::super::RESULTS, true));
        state.reviewed_recycle = Some(false);
        assert!(!state.can_review_storage(super::super::RESULTS, true));
    }

    #[test]
    fn found_names_are_shown_as_written_and_cleanup_keeps_the_real_paths() {
        // Interface text that English already shows differently.
        let key = "Scan my PC";
        assert_ne!(t(key), key);
        let findings = crate::Core::demo::findings();
        let found = |pick: fn(Action) -> bool| {
            findings
                .iter()
                .find(|f| pick(f.rule.action))
                .unwrap()
                .clone()
        };
        for pick in [
            (|a| a == Action::Installer) as fn(Action) -> bool,
            |a| a == Action::LargeDownload,
            |a| a == Action::Leftover,
            |a| matches!(a, Action::Steam(_)),
        ] {
            let mut f = found(pick);
            f.rule.label = key.into();
            assert_eq!(item_title(&f), key);
        }
        // Interface labels are still translated.
        let mut cache = found(|a| a == Action::Cache);
        cache.rule.label = key.into();
        assert_eq!(item_title(&cache), t(key));
        // Names that differ only in an invisible character look alike but
        // stay separate, and each keeps its own path for the cleanup.
        let mut rows = Vec::new();
        for name in [
            "notes\u{200e}.zip",
            "notes\u{200f}.zip",
            "notes\u{202e}piz.exe",
        ] {
            let mut f = found(|a| a == Action::LargeDownload);
            f.rule.label = name.into();
            f.rule.path = format!(r"C:\Users\Demo\Downloads\{name}").into();
            f.rule.id = format!("Large downloads/{}", f.rule.path.to_string_lossy());
            rows.push(f);
        }
        assert_eq!(item_title(&rows[0]), "notes\u{fffd}.zip");
        assert_eq!(item_title(&rows[0]), item_title(&rows[1]));
        assert_eq!(item_title(&rows[2]), "notes\u{fffd}piz.exe");
        for f in &rows {
            let text = detail(f);
            assert!(
                !text.contains(['\u{200e}', '\u{200f}', '\u{202e}']),
                "{text}"
            );
            assert!(text.ends_with(&safe_display(&f.rule.path.to_string_lossy())));
        }
        let mut state = CleanupState::new(false);
        state.initialise_selection(rows.clone(), false);
        assert_eq!((state.groups.len(), state.groups[0].ids.len()), (1, 3));
        state.expanded = Some(0);
        for id in 0..3 {
            assert!(state.change(0, id));
        }
        let mut chosen: Vec<_> = state
            .selected()
            .iter()
            .map(|f| f.rule.path.clone())
            .collect();
        chosen.sort();
        let mut expected: Vec<_> = rows.iter().map(|f| f.rule.path.clone()).collect();
        expected.sort();
        assert_eq!(chosen, expected);
    }

    #[test]
    fn steam_review_shows_play_history_alongside_the_installation_path() {
        let mut f = crate::Core::demo::findings()
            .into_iter()
            .find(|f| matches!(f.rule.action, Action::Steam(_)))
            .unwrap();
        for history in [
            "Last played 91 days ago. Steam will handle the uninstallation.",
            "No play date recorded. Steam will handle the uninstallation.",
        ] {
            f.rule.detail = history.into();
            let text = detail(&f);
            assert!(text.starts_with(t(history).as_str()));
            assert!(text.ends_with(f.rule.path.to_string_lossy().as_ref()));
            assert!(!initial_selection(&f, false));
        }
    }

    #[test]
    fn personal_items_show_scan_age_and_path_in_review() {
        let findings = crate::Core::demo::findings();
        for (action, age) in [
            (Action::Installer, "Added or changed 46 days ago."),
            (Action::LargeDownload, "Untouched for 62 days."),
            (
                Action::Leftover,
                "Last changed 145 days ago. Review for saved data.",
            ),
        ] {
            let f = findings.iter().find(|f| f.rule.action == action).unwrap();
            assert!(!initial_selection(f, false));
            assert_eq!(detail(f), format!("{} · {}", t(age), f.rule.path.display()));
        }
    }

    #[test]
    fn unverified_folders_warn_and_allow_individual_and_group_review_in_both_modes() {
        let mut f = crate::Core::demo::findings()
            .into_iter()
            .find(|f| f.rule.action == Action::Leftover)
            .unwrap();
        f.rule.group = "Unverified app folders".into();
        assert!(detail(&f).starts_with(t("This folder may still be in use.").as_str()));
        assert!(detail(&f).ends_with(f.rule.path.to_string_lossy().as_ref()));
        for elevated in [false, true] {
            let mut state = CleanupState::new(false);
            state.initialise_selection(vec![f.clone()], elevated);
            assert!(!state.groups[0].inspect_only && state.groups[0].caution);
            assert!(state.selected().is_empty());
            state.expanded = Some(0);
            assert!(state.change(0, 0));
            assert_eq!(state.selected().len(), 1);
            assert!(state.change(0, -1));
            assert!(state.selected().is_empty());
        }
    }

    #[test]
    fn only_elevated_scans_preselect_fixed_windows_targets() {
        let mut rows: Vec<_> = crate::Core::demo::findings()
            .into_iter()
            .filter(|f| f.rule.action.windows_cleanup())
            .collect();
        assert_eq!(rows.len(), 7);
        for f in &mut rows {
            // Use host separators so the same rule shape check runs on Unix and Windows.
            f.rule.path = f.rule.path.to_string_lossy().replace('\\', "/").into();
            assert_eq!(
                f.rule.min_age_days,
                u64::from(matches!(
                    f.rule.label.as_str(),
                    "Windows temporary files"
                        | "Downloaded Windows updates"
                        | "Delivery Optimization cache"
                ))
            );
            assert!(!initial_selection(f, true));
            f.rule.default_selected = true;
            assert!(initial_selection(f, true));
            assert!(!initial_selection(f, false) && !f.rule.auto_selectable());
            assert!(f.rule.requires_review());
        }
        for (demo, elevated, count) in [(false, true, 7), (false, false, 0), (true, true, 0)] {
            let mut state = CleanupState::new(demo);
            state.initialise_selection(rows.clone(), elevated);
            assert_eq!(state.selected().len(), count);
        }
        rows[0].rule.path = "elsewhere".into();
        assert!(!initial_selection(&rows[0], true));
    }

    #[test]
    fn standard_and_demo_windows_locations_require_opt_in_even_with_stale_defaults() {
        let mut findings: Vec<_> = crate::Core::demo::findings()
            .into_iter()
            .filter(|f| f.rule.action.windows_cleanup())
            .collect();
        for action in [Action::SystemTree, Action::File] {
            assert!(findings.iter().any(|f| f.rule.action == action));
        }
        for f in &mut findings {
            assert!(!f.rule.default_selected);
            f.rule.default_selected = true;
            assert!(!initial_selection(f, false));
            assert_eq!(operation(f, true), "Permanently delete");
            assert_eq!(operation(f, false), "Permanently delete");
            assert!(detail(f).ends_with(f.rule.path.to_string_lossy().as_ref()));
        }
        let bytes: u64 = findings.iter().map(|f| f.bytes).sum();
        for demo in [false, true] {
            let mut state = CleanupState::new(demo);
            state.initialise_selection(findings.clone(), demo);
            assert_eq!(state.groups.len(), 1);
            assert!(state.groups[0].caution && !state.groups[0].inspect_only);
            assert_eq!(state.totals(), (0, bytes));
            assert!(state.selected().is_empty());
            assert!(state.change(0, -1));
            assert_eq!(state.selected().len(), findings.len());
            state.expanded = Some(0);
            let dump = findings
                .iter()
                .position(|f| f.rule.action == Action::File)
                .unwrap();
            assert!(state.change(0, dump as i32));
            assert_eq!(state.checks(&state.groups[0]), (false, true));
            assert_eq!(state.selected().len(), findings.len() - 1);
            assert!(state.picked().all(|f| f.rule.action == Action::SystemTree));
            assert!(state.change(0, -1));
            assert!(state.change(0, -1));
            assert!(state.change(0, dump as i32));
            state.reviewed_recycle = Some(true);
            assert!(!state.change(0, -1));
            assert!(!state.change(0, dump as i32));
            assert_eq!(state.selected().len(), 1);
            assert_eq!(state.selected()[0].rule.path, findings[dump].rule.path);
        }
    }

    #[test]
    fn reject_stale_or_unreviewed_selection_changes() {
        let mut state = sample();
        let i = state
            .groups
            .iter()
            .position(|g| g.name == "Browsers")
            .unwrap();
        let id = state.groups[i].ids[0] as i32;
        assert!(!state.change(i, id));
        state.expanded = Some(i);
        assert!(!state.change(i, -2));
        assert!(!state.change(i, state.groups[i + 1].ids[0] as i32));
        state.reviewed_recycle = Some(false);
        assert!(!state.change(i, id));
        assert!(!state.change(i, -1));
    }

    #[test]
    fn recycle_preference_only_affects_personal_categories() {
        let mut item = sample().findings.remove(0);
        item.rule.action = Action::Tree;
        item.rule.group = "Temporary".into();
        assert_eq!(operation(&item, true), "Permanently delete");
        item.rule.group = "Leftover app folders".into();
        assert_eq!(operation(&item, true), "Permanently delete");
        item.rule.group = "Renamed".into();
        item.rule.action = Action::InspectOnly;
        assert_eq!(operation(&item, true), "Inspect only");
        assert_eq!(operation(&item, false), "Inspect only");
        for action in [Action::Leftover, Action::Installer, Action::LargeDownload] {
            item.rule.action = action;
            assert_eq!(operation(&item, true), "Send to Recycle Bin");
            assert_eq!(operation(&item, false), "Permanently delete");
            assert!(!initial_selection(&item, true));
        }
        item.rule.action = Action::RecycleBin;
        assert_eq!(operation(&item, true), "Delete selected items");
        assert_eq!(operation(&item, false), "Delete selected items");
    }
}
