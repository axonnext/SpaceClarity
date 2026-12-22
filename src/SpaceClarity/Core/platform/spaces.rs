//! Free and total space of the local drives. A hard disk that is asleep, or a
//! failing drive, can take seconds to answer. Each drive is asked on a thread
//! of its own, so it never holds up the window or the other drives.
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::Builder,
    time::{Duration, Instant},
};

/// Free and total bytes.
pub type Space = (u64, u64);

#[derive(Default)]
struct Drive {
    last: Option<Space>,
    /// Asked, but it hasn't answered yet.
    asked: bool,
    /// Nobody waits for the answer any more.
    late: bool,
}

#[derive(Default)]
struct Spaces {
    drives: Mutex<BTreeMap<PathBuf, Drive>>,
    answered: Condvar,
    changed: AtomicBool,
}

static SPACES: LazyLock<Arc<Spaces>> = LazyLock::new(Arc::default);

impl Spaces {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<PathBuf, Drive>> {
        self.drives.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self, paths: &[PathBuf]) -> Vec<(PathBuf, Space)> {
        let drives = self.lock();
        paths
            .iter()
            .filter_map(|path| Some((path.clone(), drives.get(path)?.last?)))
            .collect()
    }

    fn ask(
        self: &Arc<Self>,
        paths: &[PathBuf],
        wait: Duration,
        read: impl Fn(&Path) -> Option<Space> + Clone + Send + 'static,
    ) -> Vec<(PathBuf, Space)> {
        for path in paths {
            let mut drives = self.lock();
            let drive = drives.entry(path.clone()).or_default();
            if drive.asked {
                // Never let threads pile up behind a drive that is stuck.
                continue;
            }
            drive.asked = true;
            drop(drives);
            let (spaces, path, ask) = (self.clone(), path.clone(), read.clone());
            let key = path.clone();
            let started = Builder::new()
                .name("drive-space".into())
                .spawn(move || spaces.answer(&path, ask(&path)));
            if started.is_err() {
                self.answer(&key, read(&key));
            }
        }
        let end = Instant::now() + wait;
        let mut drives = self.lock();
        loop {
            let waiting = |path| drives.get(path).is_some_and(|drive| drive.asked);
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || !paths.iter().any(waiting) {
                break;
            }
            drives = self
                .answered
                .wait_timeout(drives, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        for path in paths {
            if let Some(drive) = drives.get_mut(path) {
                drive.late |= drive.asked;
            }
        }
        drop(drives);
        self.known(paths)
    }

    fn answer(&self, path: &Path, space: Option<Space>) {
        let late = self
            .lock()
            .insert(
                path.to_owned(),
                Drive {
                    last: space,
                    ..Drive::default()
                },
            )
            .is_some_and(|drive| drive.late);
        self.changed.fetch_or(late, Ordering::Release);
        self.answered.notify_all();
    }
}

fn local() -> Vec<PathBuf> {
    super::drives()
        .into_iter()
        .filter(|path| super::local_capacity_drive(path))
        .collect()
}

/// Ask every local drive, and give them up to `wait` to answer. A drive that
/// takes longer has its last known reading, or is left out.
pub fn drive_spaces(wait: Duration) -> Vec<(PathBuf, Space)> {
    SPACES.ask(&local(), wait, |path| super::disk_space(path).ok())
}

/// The last readings, without asking again.
pub fn known_drive_spaces() -> Vec<(PathBuf, Space)> {
    SPACES.known(&local())
}

/// Whether a drive has answered since `drive_spaces` stopped waiting for it.
pub fn late_drive_space() -> bool {
    SPACES.changed.swap(false, Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{atomic::AtomicUsize, mpsc};

    #[test]
    fn a_sleeping_drive_holds_up_neither_the_caller_nor_the_other_drives() {
        let spaces = Arc::new(Spaces::default());
        let paths = ["awake", "asleep", "empty"].map(PathBuf::from);
        let (wake, asleep) = mpsc::channel::<()>();
        let asleep = Arc::new(Mutex::new(asleep));
        let asked = Arc::new(AtomicUsize::new(0));
        let read = {
            let asked = asked.clone();
            move |path: &Path| match path.to_str().unwrap() {
                "awake" => Some((1, 2)),
                "asleep" => {
                    asked.fetch_add(1, Ordering::SeqCst);
                    asleep.lock().unwrap().recv().unwrap();
                    Some((3, 4))
                }
                _ => None,
            }
        };
        let short = Duration::from_millis(40);
        let start = Instant::now();
        let first = spaces.ask(&paths, short, read.clone());
        assert!(start.elapsed() < Duration::from_secs(5));
        assert_eq!(first, [(PathBuf::from("awake"), (1, 2))]);
        assert!(!spaces.changed.load(Ordering::SeqCst));
        // It is not asked again while it is still waking up.
        spaces.ask(&paths, short, read.clone());
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        wake.send(()).unwrap();
        let start = Instant::now();
        while !spaces.changed.swap(false, Ordering::SeqCst) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(1));
        }
        let both = [
            (PathBuf::from("awake"), (1, 2)),
            (PathBuf::from("asleep"), (3, 4)),
        ];
        assert_eq!(spaces.known(&paths), both);
        // The last reading stays until there is a new one.
        assert_eq!(spaces.ask(&paths, short, read.clone()), both);
        wake.send(()).unwrap();
        // An answer in time is not a late one.
        while spaces.lock()[&paths[1]].asked {
            std::thread::sleep(Duration::from_millis(1));
        }
        spaces.changed.store(false, Ordering::SeqCst);
        wake.send(()).unwrap();
        assert_eq!(spaces.ask(&paths, Duration::from_secs(20), read), both);
        assert!(!spaces.changed.load(Ordering::SeqCst));
    }
}
