//! When an app's uninstaller is done. Many copy themselves somewhere else and
//! start the copy, so the end of the program that was started says little.
use super::{State, Watch, stopped};
use crate::Core::platform::Running;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::atomic::Ordering,
};

/// Rounds in a second. An uninstaller can hand over to its copy in less.
pub(super) const ROUNDS: u32 = 5;
/// How long an app can take to disappear from Windows' list after the last
/// window closed.
const SETTLED: u32 = 4 * ROUNDS;
/// How long a last window can stay open after the app is gone.
const PATIENCE: u32 = 15 * ROUNDS;

/// The uninstaller of one app and all that it started.
pub(super) struct Follow {
    before: HashSet<Running>,
    program: String,
    /// Also what has ended since. What it started may only show up later.
    own: HashMap<u32, Running>,
    seen: bool,
}

impl Follow {
    /// `before` is what runs before the uninstaller is started.
    pub(super) fn new(program: &Path, before: &[Running]) -> Self {
        Self {
            before: before.iter().cloned().collect(),
            program: program
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            own: HashMap::new(),
            seen: false,
        }
    }

    /// Whether any of it still runs, or nothing if it was never seen.
    pub(super) fn open(&mut self, now: &[Running], me: u32) -> Option<bool> {
        // From an administrator window, the desktop starts it.
        let starters: HashSet<_> = now
            .iter()
            .filter(|process| process.name.eq_ignore_ascii_case("explorer.exe"))
            .map(|process| process.id)
            .chain([me])
            .collect();
        // Windows gives the numbers of programs that have ended to others.
        for process in now {
            if self.own.get(&process.id).is_some_and(|own| own != process) {
                self.own.remove(&process.id);
            }
        }
        loop {
            let known = self.own.len();
            for process in now {
                if self.before.contains(process) || self.own.contains_key(&process.id) {
                    continue;
                }
                let first = process.name.eq_ignore_ascii_case(&self.program)
                    && starters.contains(&process.parent);
                if first || self.own.contains_key(&process.parent) {
                    self.own.insert(process.id, process.clone());
                }
            }
            if self.own.len() == known {
                break;
            }
        }
        self.seen |= !self.own.is_empty();
        let runs = |process: &Running| self.own.contains_key(&process.id);
        self.seen.then(|| now.iter().any(runs))
    }
}

/// What can be said about the app whose turn it is.
pub(super) trait Look {
    /// Whether the app is gone. This takes longer than the rest.
    fn gone(&mut self) -> bool;
    /// Whether a part of its uninstaller still runs, if that can be told.
    fn open(&mut self) -> Option<bool>;
    /// Whether Windows Installer is at work for any app.
    fn busy(&mut self) -> bool;
}

/// Wait until an app is gone, or until its uninstaller has ended without
/// that. None if the person wants to stop.
pub(super) fn turn(watch: &Watch, look: &mut impl Look, mut pause: impl FnMut()) -> Option<State> {
    let (mut gone, mut left, mut closed) = (false, 0, 0);
    for round in 0_u32.. {
        if stopped(&watch.stop) {
            break;
        }
        let open = look.open();
        let skip = watch.skip.swap(false, Ordering::Relaxed);
        if skip || round.is_multiple_of(ROUNDS) {
            gone = look.gone();
        }
        // The next uninstaller only has to wait for Windows Installer, which
        // does one app at a time and turns away the others.
        if gone {
            left += 1;
            if skip || (open != Some(true) || left > PATIENCE) && !look.busy() {
                return Some(State::Gone);
            }
        } else {
            closed = if open == Some(false) { closed + 1 } else { 0 };
            if skip || closed > SETTLED && !look.busy() {
                return Some(State::Kept);
            }
        }
        pause();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(processes: &[(u32, u32, &str)]) -> Vec<Running> {
        let process = |&(id, parent, name): &(u32, u32, &str)| Running {
            id,
            parent,
            name: name.into(),
        };
        processes.iter().map(process).collect()
    }

    #[test]
    fn an_uninstaller_is_followed_into_its_copies() {
        const ME: u32 = 10;
        let desktop = (4, 1, "explorer.exe");
        let old = (30, 4, "uninstall.exe");
        let program = Path::new("/Programs/Canvas/Uninstall.exe");
        let mut follow = Follow::new(program, &list(&[desktop, old]));
        let mut open = |now: &[(u32, u32, &str)]| follow.open(&list(now), ME);
        // One that ran before, and another app's.
        assert_eq!(open(&[desktop, old, (31, 7, "uninstall.exe")]), None);
        let first = (32, ME, "uninstall.exe");
        assert_eq!(open(&[desktop, old, first]), Some(true));
        // The copy goes on after the first has ended, also with what it starts.
        let copy = (33, 32, "Un_A.exe");
        assert_eq!(open(&[desktop, old, copy]), Some(true));
        assert_eq!(
            open(&[desktop, (35, 34, "helper.exe"), (34, 33, "cmd.exe")]),
            Some(true)
        );
        assert_eq!(open(&[desktop, old]), Some(false));
        // Its number belongs to another program now, also to what that starts.
        let other = [desktop, (33, 4, "notes.exe"), (36, 33, "help.exe")];
        assert_eq!(open(&other), Some(false));
        // An administrator window lets the desktop start it.
        let mut follow = Follow::new(program, &list(&[desktop, old]));
        let started = (36, 4, "Uninstall.exe");
        assert_eq!(follow.open(&list(&[desktop, old, started]), ME), Some(true));
        // It can have the number of a program that has ended since.
        let mut follow = Follow::new(program, &list(&[desktop, (36, 5, "setup.exe")]));
        assert_eq!(follow.open(&list(&[desktop, started]), ME), Some(true));
        assert_eq!(follow.open(&list(&[desktop]), ME), Some(false));
    }

    /// What is seen in each second, the last of it from then on.
    struct Seen<'a>(&'a [(bool, Option<bool>, bool)], u32);

    impl Seen<'_> {
        fn now(&self) -> (bool, Option<bool>, bool) {
            let second = (self.1.saturating_sub(1) / ROUNDS) as usize;
            self.0[second.min(self.0.len() - 1)]
        }
    }

    impl Look for Seen<'_> {
        fn gone(&mut self) -> bool {
            self.now().0
        }
        fn open(&mut self) -> Option<bool> {
            self.1 += 1;
            self.now().1
        }
        fn busy(&mut self) -> bool {
            self.now().2
        }
    }

    #[test]
    fn the_next_app_waits_until_the_one_before_is_done() {
        let watch = Watch::default();
        let after = |seconds: &[(bool, Option<bool>, bool)]| {
            let mut pauses = 0;
            let end = turn(&watch, &mut Seen(seconds, 0), || {
                pauses += 1;
                assert!(pauses < 200);
            });
            (end, pauses)
        };
        let open = (false, Some(true), false);
        let gone = (true, Some(false), false);
        // Gone before the uninstaller was seen, as for a game of Steam.
        let unseen = [(false, None, false), (true, None, false)];
        assert_eq!(after(&unseen), (Some(State::Gone), ROUNDS));
        assert_eq!(after(&[open, open, gone]), (Some(State::Gone), 2 * ROUNDS));
        // A last window that nobody closes, and Windows Installer.
        let last = (true, Some(true), false);
        assert_eq!(after(&[last]), (Some(State::Gone), PATIENCE));
        let busy = (true, Some(true), true);
        let long = [[busy; 20].as_slice(), &[gone]].concat();
        assert_eq!(after(&long), (Some(State::Gone), 20 * ROUNDS));
        // Closed without uninstalling. An app may need a moment.
        let closed = (false, Some(false), false);
        assert_eq!(
            after(&[open, closed]),
            (Some(State::Kept), ROUNDS + SETTLED)
        );
        assert_eq!(
            after(&[open, closed, closed, gone]),
            (Some(State::Gone), 3 * ROUNDS)
        );
    }

    #[test]
    fn an_app_can_be_skipped_and_the_rest_stopped() {
        let watch = Watch::default();
        let mut never = Seen(&[(false, None, false)], 0);
        let mut pauses = 0;
        let end = turn(&watch, &mut never, || {
            pauses += 1;
            watch.skip.store(pauses == 3, Ordering::Relaxed);
        });
        assert_eq!((end, pauses), (Some(State::Kept), 3));
        // Only one app is skipped.
        assert!(!watch.skip.load(Ordering::Relaxed));
        let end = turn(&watch, &mut never, || {
            watch.stop.store(true, Ordering::Relaxed)
        });
        assert_eq!(end, None);
    }

    #[cfg(windows)]
    #[test]
    fn a_real_program_is_followed_after_it_has_handed_over() {
        use crate::Core::platform::running;
        use std::{
            env, fs,
            process::{Command, Stdio},
            time::{Duration, Instant},
        };
        const PART: &str = "SPACECLARITY_TEST_PART";
        const SIGN: &str = "SPACECLARITY_TEST_SIGN";
        const OWN: &str = "a_real_program_is_followed_after_it_has_handed_over";
        let own = env::current_exe().unwrap();
        // The name that the test program knows this test by.
        let (_, module) = module_path!().split_once("::").unwrap();
        let name = format!("{module}::{OWN}");
        let part = |part: &str, sign: &Path| {
            Command::new(&own)
                .args(["--exact", &name])
                .env(PART, part)
                .env(SIGN, sign)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap()
        };
        let limit = Instant::now() + Duration::from_secs(60);
        let sign = env::var_os(SIGN).map(std::path::PathBuf::from);
        // This test starts itself. The first one hands over to another and
        // ends. That one stays as long as the file is there.
        match (env::var(PART).as_deref(), &sign) {
            (Ok("first"), Some(sign)) => drop(part("copy", sign)),
            (Ok("copy"), Some(sign)) => {
                while sign.exists() && Instant::now() < limit {
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
            _ => {
                let file = format!("spaceclarity-follow-{}", std::process::id());
                let sign = env::temp_dir().join(file);
                fs::write(&sign, b"").unwrap();
                let mut follow = Follow::new(&own, &running().unwrap());
                let mut open = || follow.open(&running().unwrap(), std::process::id());
                let mut first = part("first", &sign);
                while first.try_wait().unwrap().is_none() {
                    assert_eq!(open(), Some(true));
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert_eq!(open(), Some(true));
                fs::remove_file(&sign).unwrap();
                while open() != Some(false) {
                    assert!(Instant::now() < limit);
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }
}
