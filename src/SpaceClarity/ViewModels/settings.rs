use super::{MainWindow, SettingsData, Ui};
use crate::Core::localise::diagnostic;
use crate::MainWindow::tray::Tray;
use crate::{
    Core::{
        format_bytes,
        localise::{self, set_language, t},
        number,
        platform::{self, startup},
        storage::{self, Settings},
    },
    MainWindow::background::Background,
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::{
    cell::RefCell,
    io,
    rc::Rc,
    thread,
    time::{Duration, Instant},
};

const THEMES: [&str; 2] = ["light", "dark"];

pub(super) fn apply_theme(w: &MainWindow, name: &str) {
    let index = THEMES.iter().position(|v| *v == name).unwrap_or(0);
    w.global::<Ui>().invoke_apply_theme(index as i32);
}

pub(super) const SESSION_NOTICE: &str =
    "Changes last until you exit. Check that you can write to {}.";

/// The session-only warning, naming the account's actual data folder.
pub(super) fn session_notice() -> String {
    t(SESSION_NOTICE).replacen("{}", &storage::data_folder_display(), 1)
}

// A directory or file may remain busy beyond the short retries in storage.
// Keep one deadline, never a snapshot of settings that could go stale.
const RETRY_MS: [u64; 3] = [250, 750, 2_000];

// Explorer's notification area may not be ready at sign-in. This runs
// before the event loop starts and never delays interactive launches.
pub(super) fn initial_tray<T>(
    background: bool,
    mut create: impl FnMut() -> io::Result<T>,
    mut wait: impl FnMut(Duration),
) -> io::Result<T> {
    if background {
        for ms in [250, 750, 1_500, 2_500] {
            if let Ok(tray) = create() {
                return Ok(tray);
            }
            wait(Duration::from_millis(ms));
        }
    }
    create()
}

#[derive(Default)]
struct SettingsSave {
    pending: Option<(Instant, usize)>,
    warning: Option<String>,
}

impl SettingsSave {
    fn due(&mut self, now: Instant) -> Option<usize> {
        let (at, attempt) = self.pending?;
        if now < at {
            return None;
        }
        self.pending = None;
        Some(attempt)
    }

    fn schedule(&mut self, now: Instant, attempt: usize) {
        self.pending = RETRY_MS
            .get(attempt)
            .map(|&ms| (now + Duration::from_millis(ms), attempt + 1));
    }

    fn recovered(&mut self, current: &str, replacing: bool) -> bool {
        self.pending = None;
        self.warning.take().as_deref() == Some(current)
            || (replacing && current.starts_with(&format!("{} ", t("Could not read settings."))))
    }
}

pub(super) struct Preferences {
    pub(super) settings: Settings,
    pub(super) tray: Option<Tray>,
    pub(super) blocked: bool,
    pub(super) session_only: bool,
    demo: bool,
    pub(super) elevated: bool,
    hibernation: Option<thread::JoinHandle<io::Result<()>>>,
    picking: Folder,
    project_picker: Option<thread::JoinHandle<Result<Option<String>, &'static str>>>,
    #[cfg(windows)]
    protection: Option<thread::JoinHandle<io::Result<storage::PrivacyReport>>>,
    save_state: SettingsSave,
    /// Bytes removed in this session that the saved total doesn't include
    /// yet. Only the receipt itself is retried, never a resave of cached
    /// preferences, so another window's receipts are never lost.
    removed_pending: u64,
    removed_state: SettingsSave,
    startup: Option<startup::Snapshot>,
    last_startup_check: Instant,
}

impl Preferences {
    pub(super) fn new(settings: Settings, tray: Option<Tray>, demo: bool, blocked: bool) -> Self {
        // A failed check grants neither the administrator UI nor permission
        // to edit the account’s settings. Demo and standalone sessions stay isolated.
        let role = if cfg!(windows) && !demo {
            platform::elevation()
        } else {
            Ok(false)
        };
        Self {
            settings,
            tray,
            demo,
            blocked: blocked || role.is_err(),
            session_only: false,
            elevated: matches!(role, Ok(true)),
            hibernation: None,
            picking: Folder::Project,
            project_picker: None,
            #[cfg(windows)]
            protection: None,
            save_state: SettingsSave::default(),
            removed_pending: 0,
            removed_state: SettingsSave::default(),
            startup: None,
            last_startup_check: Instant::now(),
        }
    }

    /// Count permanently removed bytes. Demo and session-only preferences
    /// stay in memory. Otherwise the receipt is added under the account's
    /// lock, and a busy lock retries the receipt alone.
    pub(super) fn add_removed(&mut self, w: &MainWindow, bytes: u64) {
        if self.demo || self.session_only {
            self.settings.lifetime_bytes = self.settings.lifetime_bytes.saturating_add(bytes);
            return;
        }
        self.removed_pending = self.removed_pending.saturating_add(bytes);
        if !self.blocked {
            self.flush_removed(w, 0);
        }
    }

    fn flush_removed(&mut self, w: &MainWindow, attempt: usize) {
        self.removed_state.pending = None;
        if self.removed_pending == 0 || self.demo || self.session_only || self.blocked {
            return;
        }
        match storage::add_removed(self.removed_pending) {
            Ok(total) => {
                self.settings.lifetime_bytes = total;
                self.removed_pending = 0;
            }
            Err(error) if storage::unreadable_settings(&error) => {
                // Only an explicit replacement may overwrite these settings.
                self.blocked = true;
                w.set_notice(
                    format!("{} {}", t("Could not read settings."), diagnostic(error)).into(),
                );
            }
            Err(error) => {
                if storage::temporary_lock(&error) {
                    self.removed_state.schedule(Instant::now(), attempt);
                    if attempt > 0 {
                        return;
                    }
                }
                w.set_notice(
                    format!(
                        "{} {}",
                        t("Could not update the lifetime total."),
                        diagnostic(error)
                    )
                    .into(),
                );
            }
        }
    }

    pub(super) fn refresh(&mut self, w: &MainWindow) {
        self.refresh_startup(w);
        let ui = w.global::<SettingsData>();
        let s = &self.settings;
        apply_theme(w, &s.theme);
        w.set_recycle_downloads(s.recycle_downloads);
        ui.set_demo(self.demo);
        ui.set_elevated(self.elevated);
        ui.set_hibernating(self.hibernating());
        ui.set_blocked(self.blocked);
        let normal = !self.demo && !self.blocked && !self.session_only;
        ui.set_privacy_review(cfg!(windows) && normal);
        ui.set_folder_blocked(self.session_only);
        if self.session_only {
            ui.set_session_notice(session_notice().into());
        }
        #[cfg(windows)]
        ui.set_shared_folder(normal && !storage::private_storage());
        ui.set_recycle(s.recycle_downloads);
        ui.set_readonly_caches(s.include_readonly_caches);
        ui.set_rules(string_model(s.cleanup_rules.iter().map(|r| {
            let subfolders = if r.subfolders {
                format!("  ·  {}", t("with subfolders"))
            } else {
                String::new()
            };
            format!(
                "{}  ·  ≥ {} MiB  ·  ≥ {} {}{subfolders}\n{}",
                crate::Core::spacemap::safe_display(&r.pattern),
                r.minimum_mib,
                r.days,
                t("days"),
                crate::Core::spacemap::safe_display(&r.folder)
            )
        })));
        ui.set_project_folders(string_model(
            s.project_folders
                .iter()
                .map(|path| crate::Core::spacemap::safe_display(path)),
        ));
        ui.set_excluded_folders(string_model(
            s.excluded_folders
                .iter()
                .map(|path| crate::Core::spacemap::safe_display(path)),
        ));
        ui.set_choosing_project(self.project_picker.is_some());
        ui.set_lifetime(format_bytes(s.lifetime_bytes.saturating_add(self.removed_pending)).into());
        ui.set_tray(s.tray);
        ui.set_low_space(s.low_space);
        ui.set_weekly(s.weekly);
        ui.set_weekly_delayed(s.weekly && s.next_weekly_retry > crate::Core::now());
        ui.set_threshold(s.threshold_gb as i32);
        ui.set_report_limit(s.automatic_report_limit as i32);
        ui.set_interval(s.interval_minutes as i32);
        ui.set_paused(s.snooze_until > crate::Core::now());
        let languages = localise::menu();
        let selected = languages
            .iter()
            .position(|(tag, _)| {
                tag.replace('_', "-")
                    .eq_ignore_ascii_case(&s.language.replace('_', "-"))
            })
            .unwrap_or(1);
        // Leave the open dropdown alone when an unrelated setting changes.
        let current = ui.get_languages();
        if current.row_count() != languages.len()
            || current
                .iter()
                .zip(&languages)
                .any(|(label, (_, name))| label.as_str() != name)
        {
            ui.set_languages(string_model(languages.into_iter().map(|(_, name)| name)));
        }
        ui.set_language(selected as i32);
        ui.set_language_progress(localise::progress().into());
    }

    fn startup_available(&self) -> bool {
        cfg!(all(windows, not(test))) && !self.demo && !self.blocked && !self.session_only
    }

    fn previous(&self) -> &str {
        if self.settings.startup {
            &self.settings.startup_path
        } else {
            ""
        }
    }

    fn refresh_startup(&mut self, w: &MainWindow) {
        let ui = w.global::<SettingsData>();
        self.last_startup_check = Instant::now();
        let mut note = t("Open SpaceClarity in the tray when I sign in.");
        self.startup = if self.startup_available() {
            match storage::in_user_scope(|| startup::read(self.previous())) {
                Ok(status) => {
                    note = status.note();
                    Some(status)
                }
                Err(e) => {
                    note = format!(
                        "{} {}",
                        t("Could not check Windows startup."),
                        diagnostic(e)
                    );
                    None
                }
            }
        } else {
            None
        };
        let status = self.startup.as_ref();
        ui.set_startup(status.is_some_and(startup::Snapshot::active) && self.settings.tray);
        ui.set_startup_enabled(status.is_some_and(startup::Snapshot::can_toggle));
        ui.set_startup_remove(
            status.is_some_and(startup::Snapshot::removable)
                || (!self.settings.tray && status.is_some_and(startup::Snapshot::current)),
        );
        ui.set_startup_note(note.into());
    }

    // Do not apply these changes using the general settings retry queue. A
    // retry may otherwise follow a failed registry change or a newer decision.
    fn set_startup(&mut self, w: &MainWindow, action: &str) -> io::Result<()> {
        if !self.startup_available() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let shown = self
            .startup
            .as_ref()
            .ok_or_else(|| io::Error::other(t("Could not check Windows startup.")))?;
        let enable = action == "startup" && !(shown.current() && self.settings.tray);
        let mut next = self.settings.clone();
        if action == "tray" {
            edit(&mut next, "tray", 0);
        }
        next.startup = enable;
        next.tray |= enable;
        // Keep the previous tray alive until both writes succeed. A newly
        // created icon is dropped automatically on every early return.
        let tray = if next.tray && self.tray.is_none() {
            Some(Tray::new()?)
        } else {
            None
        };
        storage::in_user_scope(|| {
            startup::update(shown, self.previous(), enable, |path| {
                next.startup_path = path.to_owned();
                storage::save_settings(&next)
            })
        })?;
        if !next.tray {
            self.tray = None;
        } else if tray.is_some() {
            self.tray = tray;
        }
        self.settings = next;
        if self.save_state.recovered(w.get_notice().as_str(), false) {
            w.set_notice(Default::default());
        }
        Ok(())
    }

    pub(super) fn save(&mut self, w: &MainWindow) {
        self.persist(w, 0, false);
        self.refresh(w);
    }

    fn persist(&mut self, w: &MainWindow, attempt: usize, replacing: bool) {
        self.save_state.pending = None;
        if self.demo || self.session_only || self.blocked != replacing {
            return;
        }
        // A replacement writes the total shown, including this session's receipts.
        let mut settings = self.settings.clone();
        let result = if replacing {
            settings.lifetime_bytes = settings.lifetime_bytes.saturating_add(self.removed_pending);
            storage::replace_settings(&settings)
        } else {
            storage::save_settings(&settings)
        };
        match result {
            Ok(()) => {
                if self
                    .save_state
                    .recovered(w.get_notice().as_str(), replacing)
                {
                    w.set_notice(Default::default());
                }
                if replacing {
                    self.settings.lifetime_bytes = settings.lifetime_bytes;
                    self.removed_pending = 0;
                }
                self.blocked = false;
            }
            Err(error) if !replacing && storage::unreadable_settings(&error) => {
                // The settings became unreadable after they were loaded. Only
                // an explicit replacement may overwrite them.
                self.blocked = true;
                let warning = format!("{} {}", t("Could not read settings."), diagnostic(error));
                w.set_notice(warning.as_str().into());
                self.save_state.warning = Some(warning);
            }
            Err(error) => {
                // Replacing an unreadable document always needs explicit confirmation.
                // Never queue that operation for a later time.
                if !replacing && storage::temporary_lock(&error) {
                    self.save_state.schedule(Instant::now(), attempt);
                    if attempt > 0 {
                        // Leave the first warning in place, respecting dismissal
                        // or a more recent notice from another part of the app.
                        return;
                    }
                }
                let warning = format!("{} {}", t("Could not save settings."), diagnostic(error));
                w.set_notice(warning.as_str().into());
                self.save_state.warning = Some(warning);
            }
        }
    }

    pub(super) fn save_pending(&self) -> bool {
        self.save_state.pending.is_some()
    }

    pub(super) fn hibernating(&self) -> bool {
        self.hibernation.is_some()
    }

    // Windows can wait indefinitely for UAC or powercfg. No UI thread waits
    // for a running command, and repeated clicks cannot queue a second one.
    fn begin_hibernation(
        &mut self,
        command: impl FnOnce() -> io::Result<()> + Send + 'static,
    ) -> io::Result<()> {
        if self.demo || self.hibernating() {
            return Ok(());
        }
        self.hibernation = Some(
            thread::Builder::new()
                .name("Restore hibernation".into())
                .spawn(command)?,
        );
        Ok(())
    }

    fn poll_hibernation(&mut self) -> Option<io::Result<()>> {
        if !self.hibernation.as_ref()?.is_finished() {
            return None;
        }
        Some(
            self.hibernation.take()?.join().unwrap_or_else(|_| {
                Err(io::Error::other("Hibernation command stopped unexpectedly"))
            }),
        )
    }

    /// The folders to leave out of scans, or those with projects, and how
    /// many there can be.
    fn folders(&mut self, excluded: bool) -> (&mut Vec<String>, usize) {
        if excluded {
            (
                &mut self.settings.excluded_folders,
                crate::Core::catalog::MAX_LEFT_OUT,
            )
        } else {
            (&mut self.settings.project_folders, 16)
        }
    }

    fn projects_changed(&mut self, w: &MainWindow) {
        if w.get_scanned() {
            w.set_scanned(false);
            w.set_notice(t("Scan again from Home to apply the folder settings.").into());
        }
        self.save(w);
    }

    pub(super) fn tick(&mut self, w: &MainWindow) {
        if self
            .project_picker
            .as_ref()
            .is_some_and(|job| job.is_finished())
            && let Some(job) = self.project_picker.take()
        {
            w.global::<SettingsData>().set_choosing_project(false);
            let selected = job.join().unwrap_or(Err(INVALID_PROJECT));
            if !self.blocked && !w.get_busy() && w.get_page() == super::SETTINGS {
                let excluding = self.picking == Folder::Excluded;
                match selected {
                    Ok(Some(folder)) if self.picking == Folder::Rule => {
                        w.global::<SettingsData>().set_rule_folder(folder.into());
                    }
                    Ok(Some(folder)) => {
                        let path = std::path::Path::new(&folder);
                        let (list, most) = self.folders(excluding);
                        if list.iter().any(|p| {
                            let other = std::path::Path::new(p);
                            crate::Core::catalog::same_path(other, path)
                                || (excluding && crate::Core::catalog::underneath(path, other))
                        }) {
                            w.set_notice(t("This folder is already covered.").into());
                        } else if list.len() < most {
                            list.push(folder);
                            self.projects_changed(w);
                        }
                    }
                    Ok(None) => (),
                    Err(message) => w.set_notice(t(message).into()),
                }
            }
        }
        if w.get_page() == super::SETTINGS
            && self.startup_available()
            && self.last_startup_check.elapsed() >= Duration::from_secs(3)
        {
            self.refresh_startup(w);
        }
        #[cfg(windows)]
        if self
            .protection
            .as_ref()
            .is_some_and(|job| job.is_finished())
            && let Some(job) = self.protection.take()
        {
            w.global::<SettingsData>().set_protecting(false);
            let message = match job.join() {
                Ok(Ok(report)) => {
                    let mut failures = report
                        .failures
                        .iter()
                        .map(|failure| {
                            if let Some((file, reason)) = failure.rsplit_once(" — ") {
                                format!("{file} — {}", diagnostic(reason))
                            } else {
                                failure.clone()
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    if report.skipped > report.failures.len() {
                        failures.push_str(&format!(
                            "\n\n{} {}",
                            t("Additional files skipped"),
                            number((report.skipped - report.failures.len()) as u128)
                        ));
                    }
                    w.global::<SettingsData>()
                        .set_failure_details(failures.into());
                    format!(
                        "{} {}   {} {}",
                        t("Files protected"),
                        number(report.changed as u128),
                        t("Files skipped"),
                        number(report.skipped as u128)
                    )
                }
                Ok(Err(error)) => diagnostic(error),
                Err(_) => t("Could not protect files."),
            };
            w.set_notice(message.into());
        }
        if let Some(attempt) = self.save_state.due(Instant::now()) {
            self.persist(w, attempt, false);
        }
        if let Some(attempt) = self.removed_state.due(Instant::now()) {
            self.flush_removed(w, attempt);
            self.refresh(w);
        }
        let ui = w.global::<SettingsData>();
        if let Some(result) = self.poll_hibernation() {
            ui.set_hibernating(false);
            let notice = match result {
                Ok(()) => t("Hibernation enabled."),
                Err(e) => e.to_string(),
            };
            w.set_notice(notice.into());
        }
        let now = crate::Core::now();
        let delayed = self.settings.weekly && self.settings.next_weekly_retry > now;
        if ui.get_weekly_delayed() != delayed {
            ui.set_weekly_delayed(delayed);
        }
        let paused = self.settings.snooze_until > now;
        if ui.get_paused() != paused {
            ui.set_paused(paused);
        }
    }

    fn apply(&mut self, next: &Settings) -> io::Result<()> {
        if self.demo {
            return Ok(());
        }
        let new_tray = if next.tray && self.tray.is_none() {
            Some(Tray::new()?)
        } else {
            None
        };
        if !next.tray {
            self.tray = None;
        } else if new_tray.is_some() {
            self.tray = new_tray;
        }
        Ok(())
    }

    pub(super) fn change(&mut self, w: &MainWindow, action: &str, value: i32) -> bool {
        let stopping_tray = action == "tray" && self.settings.tray && self.startup_available();
        if matches!(action, "startup" | "remove-startup")
            || (stopping_tray
                && self
                    .startup
                    .as_ref()
                    .map_or(self.settings.startup, startup::Snapshot::current))
        {
            if let Err(e) = self.set_startup(w, action) {
                // Settings that became unreadable are replaced only with consent.
                if storage::unreadable_settings(&e) {
                    self.blocked = true;
                }
                w.set_notice(
                    format!(
                        "{} {}",
                        t("Could not change Windows startup."),
                        diagnostic(e)
                    )
                    .into(),
                );
            }
            self.refresh(w);
            return false;
        }
        let mut next = self.settings.clone();
        edit(&mut next, action, value);
        if self.settings == next {
            return false;
        }
        if let Err(e) = self.apply(&next) {
            w.set_notice(diagnostic(e).into());
            self.refresh(w);
            return false;
        }
        let language_changed = next.language != self.settings.language;
        self.settings = next;
        if language_changed {
            set_language(&self.settings.language);
        }
        self.save(w);
        language_changed
    }

    fn replace(&mut self, w: &MainWindow) {
        if self.blocked {
            self.persist(w, 0, true);
            self.refresh(w);
        }
    }
}

fn edit(s: &mut Settings, action: &str, value: i32) {
    match action {
        "readonly-caches" => s.include_readonly_caches = !s.include_readonly_caches,
        "recycle" => s.recycle_downloads = !s.recycle_downloads,
        "tray" => {
            s.tray = !s.tray;
            if !s.tray {
                s.low_space = false;
                s.weekly = false;
            }
        }
        "low-space" => s.low_space = !s.low_space,
        "weekly" => {
            s.weekly = !s.weekly;
            if s.weekly {
                s.last_weekly = crate::Core::now();
                s.next_weekly_retry = 0;
            }
        }
        "theme" => {
            if let Some(theme) = THEMES.get(value as usize) {
                s.theme = (*theme).into();
            }
        }
        "treemap-categories" => s.treemap_categories = value != 0,
        "treemap-layout" => {
            if let Some(&layout) = Settings::LAYOUTS.get(value as usize) {
                // Files and categories each keep their own.
                let chosen = if s.treemap_categories {
                    &mut s.treemap_categories_layout
                } else {
                    &mut s.treemap_layout
                };
                *chosen = layout.into();
            }
        }
        "treemap-types" => s.treemap_types = !s.treemap_types,
        "treemap-folders" => s.treemap_folders = !s.treemap_folders,
        "report-limit" => s.automatic_report_limit = value.clamp(1, 500) as u32,
        "threshold" => s.threshold_gb = value.clamp(1, 500) as u64,
        "interval" if matches!(value, 30 | 60) => s.interval_minutes = value as u32,
        "pause" if s.low_space || s.weekly => {
            if s.snooze_until > crate::Core::now() {
                s.snooze_until = 0;
            } else {
                Background::pause(s);
            }
        }
        "language" => {
            if let Some((tag, _)) = localise::menu().get(value as usize) {
                s.language.clone_from(tag);
            }
        }
        _ => return,
    }
    s.tray |= s.low_space || s.weekly;
}

fn string_model(items: impl IntoIterator<Item = String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

const INVALID_PROJECT: &str = "Choose a local development folder outside protected locations.";

/// What a folder is chosen for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Folder {
    #[default]
    Project,
    Rule,
    Excluded,
}

fn pick_project(demo: bool, purpose: Folder) -> Result<Option<String>, &'static str> {
    if demo {
        return Ok(Some(
            match purpose {
                Folder::Project => r"D:\Projects",
                Folder::Rule => r"D:\Exports",
                Folder::Excluded => r"E:\Archive",
            }
            .into(),
        ));
    }
    #[cfg(windows)]
    {
        use crate::Core::catalog;
        let Some(folder) = rfd::FileDialog::new()
            .set_title(t(match purpose {
                Folder::Project => "Project folders",
                Folder::Rule => "Your rules",
                Folder::Excluded => "Excluded folders",
            }))
            .pick_folder()
        else {
            return Ok(None);
        };
        catalog::with_user_access(|| {
            if !catalog::local_volume(&folder) {
                return Err(INVALID_PROJECT);
            }
            let path = platform::long_path(&folder);
            if purpose != Folder::Project {
                if purpose == Folder::Rule && !catalog::valid_rule_folder(&path) {
                    return Err("Choose a folder on a local drive, outside Windows, Program Files, AppData, OneDrive and Dropbox.");
                }
                return path
                    .to_str()
                    .map(|s| Some(s.to_owned()))
                    .ok_or(INVALID_PROJECT);
            }
            if !catalog::valid_project_folder(&path) {
                return Err(INVALID_PROJECT);
            }
            if catalog::standard_project_folder(&path) {
                return Err("This folder is already covered.");
            }
            path.to_str()
                .map(|s| Some(s.to_owned()))
                .ok_or(INVALID_PROJECT)
        })
        .map_err(|_| INVALID_PROJECT)?
    }
    #[cfg(not(windows))]
    Err(INVALID_PROJECT)
}

pub(super) fn bind(w: &MainWindow, state: Rc<RefCell<Preferences>>) {
    state.borrow_mut().refresh(w);
    let ui = w.global::<SettingsData>();
    let project_window = w.as_weak();
    let project_state = state.clone();
    let browse = move |purpose: Folder| {
        let Some(w) = project_window.upgrade() else {
            return;
        };
        let mut prefs = project_state.borrow_mut();
        if w.get_busy() || prefs.blocked || prefs.project_picker.is_some() {
            return;
        }
        let full = match purpose {
            Folder::Project if prefs.settings.project_folders.len() >= 16 => {
                Some("You can add up to 16 project folders.")
            }
            Folder::Excluded
                if prefs.settings.excluded_folders.len() >= crate::Core::catalog::MAX_LEFT_OUT =>
            {
                Some("You can exclude up to 50 folders.")
            }
            _ => None,
        };
        if let Some(full) = full {
            w.set_notice(t(full).into());
            return;
        }
        let demo = prefs.demo;
        match thread::Builder::new()
            .name("Project folder".into())
            .spawn(move || pick_project(demo, purpose))
        {
            Ok(job) => {
                prefs.picking = purpose;
                prefs.project_picker = Some(job);
                w.global::<SettingsData>().set_choosing_project(true);
            }
            Err(e) => w.set_notice(diagnostic(e).into()),
        }
    };
    let (browse_rule, browse_excluded) = (browse.clone(), browse.clone());
    ui.on_add_project(move || browse(Folder::Project));
    ui.on_browse_rule(move || browse_rule(Folder::Rule));
    ui.on_add_excluded(move || browse_excluded(Folder::Excluded));
    let weak = w.as_weak();
    let rules = state.clone();
    ui.on_edit_rule(move |i| {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<SettingsData>();
        let prefs = rules.borrow();
        let item = usize::try_from(i)
            .ok()
            .and_then(|i| prefs.settings.cleanup_rules.get(i));
        data.set_edit_index(if item.is_some() { i } else { -1 });
        data.set_rule_folder(item.map_or("", |r| &r.folder).into());
        data.set_pattern(item.map_or("*.bak", |r| &r.pattern).into());
        data.set_age_days(item.map_or(30, |r| r.days as i32));
        data.set_size_mib(item.map_or(1, |r| r.minimum_mib as i32));
        data.set_subfolders(item.is_some_and(|r| r.subfolders));
    });
    let weak = w.as_weak();
    let rules = state.clone();
    ui.on_save_rule(move || {
        let Some(w) = weak.upgrade() else { return };
        let data = w.global::<SettingsData>();
        let mut prefs = rules.borrow_mut();
        if w.get_busy() || prefs.blocked || prefs.project_picker.is_some() {
            return;
        }
        let item = crate::Core::catalog::CleanupRule {
            folder: data.get_rule_folder().to_string(),
            pattern: data.get_pattern().trim().to_owned(),
            minimum_mib: data.get_size_mib() as u64,
            days: data.get_age_days() as u64,
            subfolders: data.get_subfolders(),
        };
        let edit = data.get_edit_index();
        let list = &mut prefs.settings.cleanup_rules;
        if !item.valid()
            || list
                .iter()
                .enumerate()
                .any(|(i, r)| r == &item && edit != i as i32)
        {
            w.set_notice(t("Enter a unique rule with a specific file name or pattern.").into());
            return;
        }
        if edit < 0 && list.len() < 32 {
            list.push(item);
        } else if let Some(old) = list.get_mut(edit as usize) {
            *old = item;
        } else {
            w.set_notice(t("You can save up to 32 rules.").into());
            return;
        }
        w.set_scanned(false);
        prefs.save(&w);
        drop(prefs);
        data.invoke_edit_rule(-1);
    });
    let weak = w.as_weak();
    let rules = state.clone();
    ui.on_remove_rule(move |index| {
        let Some(w) = weak.upgrade() else { return };
        let mut prefs = rules.borrow_mut();
        if w.get_busy()
            || prefs.blocked
            || prefs.project_picker.is_some()
            || index as usize >= prefs.settings.cleanup_rules.len()
        {
            return;
        }
        prefs.settings.cleanup_rules.remove(index as usize);
        w.set_scanned(false);
        prefs.save(&w);
        drop(prefs);
        w.global::<SettingsData>().invoke_edit_rule(-1);
    });
    let project_window = w.as_weak();
    let project_state = state.clone();
    let remove = move |excluded: bool, index: i32| {
        let Some(w) = project_window.upgrade() else {
            return;
        };
        let mut prefs = project_state.borrow_mut();
        let Ok(i) = usize::try_from(index) else {
            return;
        };
        if !w.get_busy()
            && !prefs.blocked
            && prefs.project_picker.is_none()
            && i < prefs.folders(excluded).0.len()
        {
            prefs.folders(excluded).0.remove(i);
            prefs.projects_changed(&w);
        }
    };
    let remove_excluded = remove.clone();
    ui.on_remove_project(move |index| remove(false, index));
    ui.on_remove_excluded(move |index| remove_excluded(true, index));
    let details_window = w.as_weak();
    ui.on_inspect_language(move || {
        let Some(w) = details_window.upgrade() else {
            return;
        };
        let mut rows = localise::details();
        if rows.is_empty() {
            rows.push(t("No issues found"));
        }
        w.global::<SettingsData>()
            .set_language_details(string_model(rows));
    });
    let weak = w.as_weak();
    let prefs = state.clone();
    #[cfg(windows)]
    {
        let window = w.as_weak();
        let prefs = state.clone();
        ui.on_protect_state(move || {
            let Some(w) = window.upgrade() else { return };
            let mut state = prefs.borrow_mut();
            if state.demo
                || state.blocked
                || state.session_only
                || w.get_busy()
                || state.protection.is_some()
            {
                return;
            }
            match thread::Builder::new()
                .name("Document permissions".into())
                .spawn(|| storage::in_user_scope(storage::protect_existing_state))
            {
                Ok(worker) => {
                    state.protection = Some(worker);
                    w.global::<SettingsData>()
                        .set_failure_details(Default::default());
                    w.global::<SettingsData>().set_protecting(true);
                }
                Err(e) => w.set_notice(diagnostic(e).into()),
            }
        });
    }
    ui.on_change(move |action, value| {
        let Some(w) = weak.upgrade() else { return };
        if action == "readonly-caches" && w.get_busy() {
            return;
        }
        let before = prefs.borrow().settings.include_readonly_caches;
        let changed = prefs.borrow_mut().change(&w, action.as_str(), value);
        if before != prefs.borrow().settings.include_readonly_caches && w.get_scanned() {
            // A previously reviewed scan no longer has the current eligibility rules.
            w.set_scanned(false);
            if w.get_notice().is_empty() {
                w.set_notice(t("Scan again from Home to apply the cache setting.").into());
            }
        }
        // The shell can now safely borrow preferences to refresh the other pages.
        if changed {
            w.invoke_language_changed();
        }
    });
    let weak = w.as_weak();
    let prefs = state.clone();
    ui.on_replace(move || {
        if let Some(w) = weak.upgrade() {
            prefs.borrow_mut().replace(&w);
        }
    });
    let weak = w.as_weak();
    let prefs = state.clone();
    ui.on_hibernate(move || {
        if let Some(w) = weak.upgrade()
            && !w.get_busy()
        {
            let mut prefs = prefs.borrow_mut();
            if let Err(e) = prefs.begin_hibernation(|| platform::set_hibernation(true)) {
                w.set_notice(diagnostic(e).into());
            }
            w.global::<SettingsData>()
                .set_hibernating(prefs.hibernating());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn automatic_report_limit_is_bounded_independently_of_drive_history() {
        let mut settings = Settings::default();
        assert_eq!(settings.automatic_report_limit, 50);
        for (requested, expected) in [(-1, 1), (1, 1), (24, 24), (700, 500)] {
            edit(&mut settings, "report-limit", requested);
            assert_eq!(settings.automatic_report_limit, expected);
            assert_eq!(settings.threshold_gb, 10);
        }
    }

    #[test]
    fn delayed_explorer_only_retries_on_silent_launch_and_gives_up_after_five_seconds() {
        let mut attempts = 0;
        let mut waited = Duration::ZERO;
        let failed = initial_tray(
            true,
            || {
                attempts += 1;
                Err::<(), _>(io::Error::other("no icon"))
            },
            |delay| waited += delay,
        );
        assert!(failed.is_err());
        assert_eq!((attempts, waited), (5, Duration::from_secs(5)));
        let mut attempts = 0;
        let tray = initial_tray(
            true,
            || {
                attempts += 1;
                if attempts == 2 {
                    Ok(42)
                } else {
                    Err(io::Error::other("no icon"))
                }
            },
            |_| {},
        );
        assert_eq!(tray.unwrap(), 42);
        assert!(
            initial_tray(
                false,
                || Err::<(), _>(io::Error::other("no icon")),
                |_| panic!()
            )
            .is_err()
        );
    }

    #[test]
    fn isolated_or_test_preferences_cannot_request_a_live_sign_in_change() {
        for (demo, blocked) in [(true, false), (false, true), (false, false)] {
            let mut prefs = Preferences::new(Settings::default(), None, demo, blocked);
            assert!(!prefs.startup_available());
            prefs.session_only = true;
            assert!(!prefs.startup_available());
            prefs.elevated = true;
            assert!(!prefs.startup_available());
        }
    }

    #[test]
    fn settings_retries_are_bounded_coalesced_and_cancelled_on_recovery() {
        let mut state = SettingsSave::default();
        let start = Instant::now();
        state.schedule(start, 0);
        state.schedule(start + Duration::from_millis(100), 0);
        let mut now = start + Duration::from_millis(100);
        for (index, delay) in RETRY_MS.iter().enumerate() {
            now += Duration::from_millis(*delay);
            assert_eq!(state.due(now - Duration::from_millis(1)), None);
            assert_eq!(state.due(now), Some(index + 1));
            assert_eq!(state.due(now), None);
            state.schedule(now, index + 1);
        }
        assert!(state.pending.is_none());
        state.schedule(now, 0);
        assert!(!state.recovered("Other notice", false));
        assert!(state.pending.is_none());
    }

    #[test]
    fn success_clears_only_the_matching_settings_warning() {
        let mut state = SettingsSave::default();
        state.warning = Some("Settings warning".into());
        assert!(!state.recovered("Report warning", false));
        assert!(!state.recovered("Settings warning", false));
        state.warning = Some("Settings warning".into());
        assert!(state.recovered("Settings warning", false));
        let load_error = format!("{} details", t("Could not read settings."));
        assert!(!state.recovered(&load_error, false));
        assert!(state.recovered(&load_error, true));
        assert!(!state.recovered("Report warning", true));
    }

    #[test]
    fn only_windows_sharing_and_lock_violations_trigger_delayed_settings_retries() {
        for code in [5, 32, 33, 80, 112] {
            assert_eq!(
                storage::temporary_lock(&io::Error::from_raw_os_error(code)),
                cfg!(windows) && matches!(code, 32 | 33)
            );
        }
        assert!(!storage::temporary_lock(&io::Error::other(
            "settings error"
        )));
        // Another window holds the account's document lock.
        assert!(storage::temporary_lock(&io::ErrorKind::WouldBlock.into()));
    }

    #[test]
    fn hibernation_runs_once_in_the_background_and_propagates_errors() {
        use std::time::{Duration, Instant};
        let mut prefs = Preferences::new(Settings::default(), None, false, false);
        let (send, recv) = mpsc::channel();
        prefs
            .begin_hibernation(move || {
                recv.recv_timeout(Duration::from_secs(3)).unwrap();
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            })
            .unwrap();
        assert!(prefs.hibernating());
        assert!(prefs.poll_hibernation().is_none());
        prefs
            .begin_hibernation(|| panic!("duplicate command started"))
            .unwrap();
        send.send(()).unwrap();
        let wait = |prefs: &mut Preferences| {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                if let Some(result) = prefs.poll_hibernation() {
                    return result;
                }
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
        };
        assert_eq!(
            wait(&mut prefs).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!prefs.hibernating());
        assert!(prefs.poll_hibernation().is_none());
        // A failed operation releases its slot so that the user can try again.
        prefs.begin_hibernation(|| Ok(())).unwrap();
        wait(&mut prefs).unwrap();
        assert!(!prefs.hibernating());
    }

    #[test]
    fn demo_never_runs_commands_but_unreadable_preferences_do_not_lock_them() {
        let mut demo = Preferences::new(Settings::default(), None, true, false);
        demo.begin_hibernation(|| panic!("demo must not run a command"))
            .unwrap();
        assert!(!demo.hibernating());
        for elevated in [false, true] {
            let mut prefs = Preferences::new(Settings::default(), None, false, true);
            prefs.elevated = elevated;
            // Only the closure is invoked. Never alter actual hibernation settings.
            let (sent, received) = mpsc::channel();
            prefs
                .begin_hibernation(move || {
                    sent.send(()).unwrap();
                    Ok(())
                })
                .unwrap();
            received.recv_timeout(Duration::from_secs(5)).unwrap();
            prefs.hibernation.take().unwrap().join().unwrap().unwrap();
            assert!(prefs.blocked && !prefs.save_pending());
        }
    }

    #[test]
    fn disabling_tray_disables_all_dependent_tasks() {
        let mut s = Settings::default();
        // Generic preference edits must never grant sign-in consent.
        edit(&mut s, "startup", 0);
        assert!(!s.startup && !s.tray);
        for action in ["weekly", "low-space"] {
            edit(&mut s, action, 0);
            assert!(s.tray);
        }
        assert!(s.last_weekly > 0);
        edit(&mut s, "pause", 0);
        assert!(s.snooze_until > crate::Core::now());
        edit(&mut s, "pause", 0);
        assert_eq!(s.snooze_until, 0);
        edit(&mut s, "tray", 0);
        assert!(!s.tray && !s.weekly && !s.low_space && !s.startup);
    }

    #[test]
    fn appearance_and_alert_values_do_not_enable_monitoring() {
        let mut s = Settings::default();
        edit(&mut s, "threshold", 42);
        edit(&mut s, "interval", 60);
        assert_eq!((s.threshold_gb, s.interval_minutes), (42, 60));
        for (index, name) in [(1, "dark"), (-1, "dark"), (2, "dark"), (0, "light")] {
            edit(&mut s, "theme", index);
            assert_eq!(s.theme, name);
        }
        assert!(!s.low_space && !s.tray && !s.weekly);
    }

    #[test]
    fn appearance_offers_only_light_and_dark() {
        let menu = include_str!("../MainWindow/settings.slint");
        assert!(menu.contains(r#"model: [Ui.tr("Light"), Ui.tr("Dark")]"#));
        assert!(menu.contains("model: SettingsData.languages;"));
        assert_eq!(super::THEMES, ["light", "dark"]);
        let mut s = Settings::default();
        assert_eq!(s.theme, "light");
        edit(&mut s, "theme", 1);
        edit(&mut s, "language", 2);
        assert_eq!(s.theme, "dark");
        edit(&mut s, "theme", 0);
        assert_eq!(s.language, "fr-CA");
    }

    #[test]
    fn language_menu_matches_the_stored_language_tags() {
        let menu = crate::Core::localise::menu();
        let tags = menu.iter().map(|(tag, _)| tag.as_str()).collect::<Vec<_>>();
        assert_eq!(tags[..3], ["auto", "en", "fr-CA"]);
        let mut settings = Settings::default();
        for (index, (tag, label)) in menu.iter().enumerate() {
            assert!(!label.is_empty());
            edit(&mut settings, "language", index as i32);
            assert_eq!(&settings.language, tag);
        }
    }

    #[test]
    fn manual_canadian_french_round_trips_and_can_be_deselected() {
        let mut s = Settings::default();
        assert_eq!(s.language, "auto");
        edit(&mut s, "language", 2);
        assert_eq!(s.language, "fr-CA");
        let serialized = crate::Core::storage::encode(&s, "spaceclarity/settings", 65536).unwrap();
        assert!(serialized.contains(r#"language: "fr-CA""#));
        edit(&mut s, "language", 1);
        assert_eq!(s.language, "en");
        edit(&mut s, "language", 0);
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn intervals_and_language_stay_in_supported_ranges() {
        let mut s = Settings::default();
        edit(&mut s, "low-space", 0);
        edit(&mut s, "threshold", 999);
        edit(&mut s, "interval", 60);
        edit(&mut s, "interval", 70);
        let menu = crate::Core::localise::menu();
        edit(&mut s, "language", menu.len() as i32 - 1);
        edit(&mut s, "language", menu.len() as i32);
        edit(&mut s, "language", -1);
        assert_eq!((s.threshold_gb, s.interval_minutes), (500, 60));
        assert_eq!(s.language, menu.last().unwrap().0);
    }
}
