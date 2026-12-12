//! Only a selection returned by the native picker can supply a live launch target.
//! Never read it back from a label, history entry, report or text field.
use super::{ActivityData, ActivityState, INSTALL, MainWindow, Session, Tracker, t};
use crate::Core::activity::SetupOutcome;
use crate::Core::localise::diagnostic;
use slint::ComponentHandle;
use std::{io, path::Path, sync::mpsc, thread};

// An installer must have a faithful, single-line display name. Keep ordinary
// international text, but reject invisible controls that reorder the name or
// hide its extension, and paths that would need lossy UTF-16 replacement.
#[cfg(any(windows, test))]
fn validate_display_path(path: &Path) -> io::Result<()> {
    if path.to_str().is_none_or(|name| name.chars().any(|c| {
        c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    })) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, t("Choose a local .exe or .msi installer.")));
    }
    Ok(())
}

#[derive(Clone)]
enum Choice {
    Sample,
    #[cfg(windows)]
    Local(std::sync::Arc<crate::Core::platform::Installer>),
}

impl Choice {
    fn path(&self) -> &Path {
        match self {
            Self::Sample => Path::new(r"C:\Users\Demo\Downloads\Studio-Setup.exe"),
            #[cfg(windows)]
            Self::Local(file) => file.path(),
        }
    }

    fn name(&self) -> String {
        match self {
            Self::Sample => "Studio-Setup".into(),
            #[cfg(windows)]
            Self::Local(file) => file
                .path()
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        }
    }
}

#[derive(Default)]
pub(super) struct InstallerState {
    choice: Option<Choice>,
    pending: Option<mpsc::Receiver<io::Result<Option<Choice>>>>,
}

impl InstallerState {
    fn task(
        &mut self,
        work: impl FnOnce() -> io::Result<Option<Choice>> + Send + 'static,
    ) -> io::Result<()> {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("Installer handoff".into())
            .spawn(move || {
                let _ = tx.send(work());
            })?;
        self.pending = Some(rx);
        Ok(())
    }

    pub(super) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub(super) fn selected(&self) -> bool {
        self.choice.is_some()
    }

    fn pick(&mut self, demo: bool) -> io::Result<()> {
        self.task(move || {
            if demo {
                return Ok(Some(Choice::Sample));
            }
            #[cfg(windows)]
            {
                use crate::Core::catalog;
                use windows_sys::Win32::UI::Shell::FOLDERID_Downloads;
                let mut picker = rfd::FileDialog::new();
                // Follow a redirected local Downloads folder. Let the native
                // picker choose its default when the folder is unavailable.
                if let Ok(Some(downloads)) = catalog::with_user_access(|| {
                    catalog::system::folder(&FOLDERID_Downloads)
                        .filter(|path| catalog::local_volume(path) && path.is_dir())
                }) {
                    picker = picker.set_directory(downloads);
                }
                let file = picker
                    .set_title(t("Choose installer"))
                    .add_filter("Windows", &["exe", "msi"])
                    .pick_file();
                let selected = file
                    .map(|path| {
                        validate_display_path(&path)?;
                        let installer = crate::Core::platform::Installer::select(path)?;
                        validate_display_path(installer.path())?;
                        Ok::<_, io::Error>(installer)
                    })
                    .transpose()?;
                Ok(selected.map(|v| Choice::Local(std::sync::Arc::new(v))))
            }
            #[cfg(not(windows))]
            Err(io::ErrorKind::Unsupported.into())
        })
    }

    pub(super) fn start(&self, demo: bool, label: String) -> io::Result<Tracker> {
        let choice = self
            .choice
            .clone()
            .ok_or_else(|| io::Error::other(t("Choose a local .exe or .msi installer.")))?;
        Tracker::start(demo, label, move |cancelled| match choice {
            Choice::Sample if demo => {
                for _ in 0..30 {
                    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                        return Err(io::ErrorKind::Interrupted.into());
                    }
                    thread::sleep(std::time::Duration::from_millis(50));
                }
                Ok(SetupOutcome::Exited(0))
            }
            #[cfg(windows)]
            Choice::Local(file) if !demo => {
                file.launch(cancelled, crate::MainWindow::prompts::confirm_admin)
            }
            _ => Err(io::ErrorKind::PermissionDenied.into()),
        })
    }

    fn suggest_name(&self, d: &ActivityData<'_>, next: Option<&Choice>) {
        let current = d.get_label();
        if current.trim().is_empty()
            || self
                .choice
                .as_ref()
                .is_some_and(|c| c.name() == current.as_str())
        {
            d.set_label(next.map(Choice::name).unwrap_or_default().into());
        }
    }

    pub(super) fn clear(&mut self, d: &ActivityData<'_>) {
        self.suggest_name(d, None);
        *self = Self::default();
    }

    // Cancelling the picker keeps the existing choice. If a replacement was
    // rejected, disarm the old installer before the Start button can re-enable.
    fn apply_pick(
        &mut self,
        outcome: io::Result<Option<Choice>>,
        update_label: impl FnOnce(&Self, Option<&Choice>),
    ) -> io::Result<()> {
        match outcome {
            Ok(Some(choice)) => {
                update_label(self, Some(&choice));
                self.choice = Some(choice);
            }
            Ok(None) => (),
            Err(error) => {
                update_label(self, None);
                self.choice = None;
                return Err(error);
            }
        }
        Ok(())
    }

    pub(super) fn poll(&mut self, w: &MainWindow) -> bool {
        let Some(rx) = &self.pending else {
            return false;
        };
        let outcome = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
            Ok(result) => result,
        };
        self.pending = None;
        if let Err(e) = self.apply_pick(outcome, |state, next| {
            state.suggest_name(&w.global::<ActivityData>(), next)
        }) {
            w.set_notice(
                format!("{} {}", t("Could not open the installer."), diagnostic(e)).into(),
            );
        }
        true
    }
}

impl ActivityState {
    pub(super) fn installer_controls(&self, d: &ActivityData<'_>) {
        let file = &self.installer;
        d.set_installer_path(
            file.choice
                .as_ref()
                .map(|c| c.path().to_string_lossy().into_owned())
                .unwrap_or_default()
                .into(),
        );
        d.set_demo_installer(self.demo);
        d.set_installer_busy(file.busy());
        d.set_can_choose(!self.blocked && !file.busy() && matches!(self.tracker, Session::Idle));
    }

    pub(super) fn can_interact(&self, w: &MainWindow) -> bool {
        !self.blocked
            && self.section == INSTALL
            && w.get_page() == super::super::INSIGHTS
            && w.get_section() == INSTALL
            && !self.installer.busy()
            && matches!(self.tracker, Session::Idle)
            && !w.get_busy()
            && !w.global::<super::super::ReportsData>().get_standalone()
    }

    pub(super) fn installer_action(&mut self, w: &MainWindow, action: &str) -> io::Result<()> {
        if self.can_interact(w) {
            match action {
                "choose" => self.installer.pick(self.demo)?,
                "clear" => self.installer.clear(&w.global::<ActivityData>()),
                _ => (),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_replacement_disarms_the_previous_installer_but_cancel_does_not() {
        let mut picker = InstallerState {
            choice: Some(Choice::Sample),
            pending: None,
        };
        picker
            .apply_pick(Ok(None), |_, _| panic!("cancel must preserve the label"))
            .unwrap();
        assert!(picker.selected());
        let denied = io::Error::from(io::ErrorKind::PermissionDenied);
        assert!(
            picker
                .apply_pick(Err(denied), |old, next| {
                    assert!(old.selected() && next.is_none());
                })
                .is_err()
        );
        assert!(!picker.selected());
        assert!(picker.start(true, String::new()).is_err());
    }

    #[test]
    fn installer_path_preserves_international_names_and_rejects_direction_overrides() {
        for name in ["Éditeur-安装.exe", "تثبيت.msi"] {
            assert!(validate_display_path(Path::new(name)).is_ok());
        }
        for name in [
            "setup\u{202e}txt.exe",
            "app\u{2067}.msi",
            "a\nb.exe",
            "a\u{2028}b.exe",
        ] {
            assert!(validate_display_path(Path::new(name)).is_err());
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            let raw = std::ffi::OsString::from_wide(&[0xd800, 46, 101, 120, 101]);
            assert!(validate_display_path(Path::new(&raw)).is_err());
        }
    }
}
