//! Optional, read-only checks, with a shared daily notification budget.
use super::tray::Tray;
use crate::Core::now;
use crate::Core::{engine, localise::t, platform, storage::Settings};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const DAY: u64 = 86_400;
const WEEK: u64 = 7 * DAY;
const GIB: u64 = 1 << 30;
const REVIEW_BUDGET: Duration = Duration::from_secs(30 * 60);
const RETRY_WHEN_IDLE: u64 = 30 * 60;
const FAILURE_DELAYS: [u64; 4] = [2 * 3600, 8 * 3600, DAY, WEEK];

fn ready(last: u64, interval: u64, time: u64) -> bool {
    last == 0 || time.saturating_sub(last) >= interval
}

/// A forecast is supplementary to an actual threshold crossing. An uncertain
/// or stale trend cannot trigger a notification.
fn approaching(free: u64, threshold: u64, daily: Option<u64>) -> bool {
    free >= threshold
        && daily.is_some_and(|rate| rate > 0 && free - threshold <= rate.saturating_mul(7))
}

struct Job {
    stop: Arc<AtomicBool>,
    started: Instant,
    timed_out: bool,
    /// The bytes found by a complete scan. Anything else is retried later.
    result: mpsc::Receiver<Option<u64>>,
}

/// Only a complete scan counts as this week's review.
fn weekly_total(scan: engine::Scan) -> Option<u64> {
    (scan.status == engine::ScanStatus::Complete).then(|| {
        scan.findings
            .iter()
            .fold(0u64, |n, f| n.saturating_add(f.bytes))
    })
}

pub struct Background {
    worker: Option<Job>,
    weekly_failures: usize,
    next_space: Option<Instant>,
    space_policy: Option<(u64, u32)>,
    last_poll: Option<Instant>,
}

impl Background {
    pub fn new() -> Self {
        Self {
            worker: None,
            weekly_failures: 0,
            next_space: None,
            space_policy: None,
            last_poll: None,
        }
    }

    pub fn pause(settings: &mut Settings) {
        settings.snooze_until = now().saturating_add(DAY);
    }

    pub fn cancel(&mut self) {
        if let Some(job) = &self.worker {
            job.stop.store(true, Ordering::Release);
        }
    }

    // Preserve the next deadline in Settings. Consecutive unsuccessful
    // attempts fall back to the ordinary weekly cadence within this session.
    fn defer_weekly(&mut self, settings: &mut Settings, time: u64, failed: bool) {
        let delay = if failed {
            let delay = FAILURE_DELAYS[self.weekly_failures];
            self.weekly_failures = (self.weekly_failures + 1).min(FAILURE_DELAYS.len() - 1);
            delay
        } else {
            RETRY_WHEN_IDLE
        };
        settings.next_weekly_retry = time.saturating_add(delay);
    }

    fn update_space_policy(&mut self, settings: &Settings) {
        let policy = settings
            .low_space
            .then_some((settings.threshold_gb, settings.interval_minutes));
        if self.space_policy != policy {
            self.next_space = None;
            self.space_policy = policy;
        }
    }

    pub fn tick(
        &mut self,
        settings: &mut Settings,
        tray: Option<&Tray>,
        history: &crate::Core::history::History,
    ) -> bool {
        self.update_space_policy(settings);
        if !settings.weekly {
            self.weekly_failures = 0;
        }
        let time = now();
        if (!settings.weekly && !settings.low_space) || tray.is_none() {
            self.cancel();
            self.next_space = None;
            return false;
        }
        if self
            .last_poll
            .is_some_and(|p| p.elapsed() < Duration::from_secs(1))
        {
            return false;
        }
        self.last_poll = Some(Instant::now());
        let tray = tray.unwrap();
        let mut changed = false;
        let can_notify = time >= settings.snooze_until && ready(settings.last_alert, DAY, time);
        let can_scan = settings.weekly
            && can_notify
            && platform::idle_seconds() >= 300
            && platform::on_ac_power();

        if let Some(job) = &mut self.worker {
            if !can_scan {
                job.stop.store(true, Ordering::Release);
            }
            match job.result.try_recv() {
                Ok(result) => {
                    if job.stop.load(Ordering::Acquire) {
                        let timed_out = job.timed_out;
                        self.defer_weekly(settings, time, timed_out);
                    } else if result.is_none() {
                        // A scan that could not check every location never
                        // counts as zero. Keep this week's review due.
                        self.defer_weekly(settings, time, true);
                    } else if let Some(bytes) = result {
                        self.weekly_failures = 0;
                        settings.last_weekly = time;
                        settings.next_weekly_retry = 0;
                        if bytes >= GIB && can_notify {
                            if tray.notify(
                                &t("Cache review"),
                                &format!(
                                    "{} • {}",
                                    crate::Core::format_bytes(bytes),
                                    t("Open to review")
                                ),
                            ) {
                                settings.last_alert = time;
                            }
                        }
                    }
                    self.worker = None;
                    changed = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    self.defer_weekly(settings, time, true);
                    changed = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if job.started.elapsed() >= REVIEW_BUDGET
                        && !job.stop.swap(true, Ordering::AcqRel)
                    {
                        job.timed_out = true;
                    }
                }
            }
        }

        if settings.low_space
            && can_notify
            && ready(settings.last_alert, DAY, time)
            && self.next_space.is_none_or(|date| Instant::now() >= date)
        {
            self.next_space = Instant::now().checked_add(Duration::from_secs(
                settings.interval_minutes.clamp(30, 60) as u64 * 60,
            ));
            if let Ok((free, _)) = platform::disk_space(&platform::system_drive()) {
                let floor = settings.threshold_gb.clamp(1, 500) * GIB;
                let message = if free < floor {
                    Some((
                        t("Low disk space"),
                        format!("{} • {}", crate::Core::format_bytes(free), t("Free space")),
                    ))
                } else if history.periodic()
                    && approaching(free, floor, history.system_warning_rate(time))
                {
                    Some((
                        t("Storage forecast"),
                        format!(
                            "{} · {}",
                            crate::Core::format_bytes(floor),
                            t("Free space may reach your limit within a week.")
                        ),
                    ))
                } else {
                    None
                };
                if let Some((title, body)) = message
                    && tray.notify(&title, &body)
                {
                    settings.last_alert = time;
                    changed = true;
                }
            }
        }
        if settings.weekly && settings.last_weekly == 0 {
            settings.last_weekly = time;
            return true;
        }
        if can_scan
            && self.worker.is_none()
            && ready(settings.last_weekly, WEEK, time)
            && time >= settings.next_weekly_retry
            && ready(settings.last_alert, DAY, time)
        {
            let stop = Arc::new(AtomicBool::new(false));
            let token = stop.clone();
            let (send, result) = mpsc::channel();
            let started = thread::Builder::new()
                .name("Weekly cache review".into())
                .spawn(move || {
                    #[cfg(windows)]
                    {
                        use windows_sys::Win32::System::Threading::{
                            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
                        };
                        // SAFETY: the pseudo-handle belongs to this dedicated worker.
                        // Its background scheduling mode ends with the thread.
                        unsafe {
                            SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN)
                        };
                    }
                    let _ = send.send(weekly_total(engine::scan_weekly(&token)));
                });
            if started.is_err() {
                self.defer_weekly(settings, time, true);
                return true;
            }
            self.worker = Some(Job {
                stop,
                started: Instant::now(),
                timed_out: false,
                result,
            });
        }
        changed
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_timeouts_back_off_without_penalising_user_activity() {
        let mut bg = Background::new();
        let mut s = Settings::default();
        let mut now = 100;
        for delay in [7200, 28800, DAY, WEEK, WEEK] {
            bg.defer_weekly(&mut s, now, false);
            assert_eq!(s.next_weekly_retry, now + 1800);
            now = s.next_weekly_retry;
            bg.defer_weekly(&mut s, now, true);
            assert_eq!(s.next_weekly_retry, now + delay);
            assert_eq!(s.last_weekly, 0);
            now = s.next_weekly_retry;
        }
        bg.defer_weekly(&mut s, u64::MAX, true);
        assert_eq!(s.next_weekly_retry, u64::MAX);
    }

    #[test]
    fn low_space_changes_invalidate_only_the_previous_deadline() {
        let mut bg = Background::new();
        let mut s = Settings {
            low_space: true,
            weekly: true,
            ..Settings::default()
        };
        bg.update_space_policy(&s);
        for change in 0..3 {
            let deadline = Instant::now() + Duration::from_secs(1800);
            bg.next_space = Some(deadline);
            bg.update_space_policy(&s);
            assert_eq!(bg.next_space, Some(deadline));
            match change {
                0 => s.threshold_gb += 1,
                1 => s.interval_minutes = 60,
                _ => s.low_space = false,
            }
            bg.update_space_policy(&s);
            assert!(bg.next_space.is_none());
        }
    }

    #[test]
    fn only_a_complete_weekly_scan_counts_and_others_stay_due() {
        let findings = crate::Core::demo::findings();
        let total = findings.iter().map(|f| f.bytes).sum::<u64>();
        let scan = |status| engine::Scan {
            findings: findings.clone(),
            status,
        };
        assert_eq!(
            weekly_total(scan(engine::ScanStatus::Complete)),
            Some(total)
        );
        assert_eq!(
            weekly_total(engine::Scan {
                findings: vec![],
                status: engine::ScanStatus::Complete
            }),
            Some(0)
        );
        for status in [
            engine::ScanStatus::Partial,
            engine::ScanStatus::Failed,
            engine::ScanStatus::Cancelled,
        ] {
            assert_eq!(weekly_total(scan(status)), None);
        }
        // A failed review leaves the week due and backs off.
        let mut bg = Background::new();
        let mut s = Settings {
            weekly: true,
            last_weekly: 100,
            ..Settings::default()
        };
        bg.defer_weekly(&mut s, 1_000, true);
        assert_eq!(s.last_weekly, 100);
        assert_eq!(s.next_weekly_retry, 1_000 + FAILURE_DELAYS[0]);
    }

    #[test]
    fn forecast_requires_a_valid_trend_and_a_close_threshold() {
        assert!(approaching(17 * GIB, 10 * GIB, Some(GIB)));
        assert!(!approaching(18 * GIB, 10 * GIB, Some(GIB)));
        assert!(!approaching(10 * GIB, 10 * GIB, None));
        assert!(!approaching(10 * GIB, 10 * GIB, Some(0)));
        assert!(!approaching(8 * GIB, 10 * GIB, Some(GIB)));
    }

    #[test]
    fn cooldown_survives_clock_changes_and_exact_boundary() {
        assert!(ready(0, DAY, 5));
        assert!(!ready(100, DAY, 90));
        assert!(!ready(100, DAY, 100 + DAY - 1));
        assert!(ready(100, DAY, 100 + DAY));
    }
}
