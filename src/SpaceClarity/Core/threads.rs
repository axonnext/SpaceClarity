//! Work shared between threads. How many work at once follows the computer:
//! its processors, its power, what other programs are using and the kind of
//! drive being read. While the work runs, other numbers are tried and the
//! fastest is kept. The result is the same with one thread as with many.
use crate::Core::{
    catalog::{ThreadAccess, thread_access},
    platform::{self, Power, ProcessorTime},
};
use std::{
    any::Any,
    cmp::Ordering as Order,
    marker::PhantomData,
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    path::{Component, Path, Prefix},
    sync::{
        Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread::{self, Builder, Scope},
    time::{Duration, Instant},
};

/// No work here gets faster with more threads than this.
const MOST: usize = 16;
/// How often the number of threads is looked at again.
const STEP: Duration = Duration::from_millis(120);

/// What the work waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Medium {
    /// Calculations on data that is already in memory.
    Memory,
    /// A drive without moving parts answers many requests at once.
    Solid,
    /// A hard disk. Its heads can only be in one place at a time.
    Disk,
    /// A network or removable drive, or one that Windows can't describe.
    Other,
}

impl Medium {
    pub(crate) fn of(path: &Path) -> Self {
        match platform::seek_penalty(path) {
            Some(false) => Self::Solid,
            Some(true) => Self::Disk,
            None => Self::Other,
        }
    }

    /// The fewest threads, the number to begin with and the most, when
    /// `free` can work at once.
    fn range(self, free: usize) -> (usize, usize, usize) {
        let free = free.clamp(1, MOST);
        match self {
            Self::Memory => (free, free, free),
            Self::Solid => {
                let start = free.div_ceil(2).max(free.min(2)).min(8);
                (start.div_ceil(2), start, free)
            }
            Self::Disk => (1, 1, free.min(4)),
            Self::Other => (1, free.min(2), free.min(8)),
        }
    }
}

/// Finds the number of threads that gets the most done. It compares one
/// number with the next, keeps the better one, and tries again later: the
/// best number changes with the folders being read.
#[derive(Debug)]
struct Tuner {
    medium: Medium,
    least: usize,
    limit: usize,
    /// Work and time with the present number of threads.
    units: f64,
    seconds: f64,
    windows: u32,
    /// The number of threads before the one being tried, and its speed.
    trial: Option<(usize, f64)>,
    /// How long to stay with the present number, and how long after the
    /// next attempt that doesn't help.
    rest: u32,
    patience: u32,
    /// Try fewer threads next.
    fewer: bool,
}

impl Tuner {
    /// Each side of a comparison is measured over this many steps.
    const WINDOWS: u32 = 2;

    fn new(medium: Medium, free: usize) -> Self {
        let (least, limit, _) = medium.range(free);
        Self {
            medium,
            least,
            limit,
            units: 0.0,
            seconds: 0.0,
            windows: 0,
            trial: None,
            rest: 0,
            patience: 1,
            fewer: false,
        }
    }

    fn begin(&mut self, limit: usize) {
        self.limit = limit;
        (self.units, self.seconds, self.windows) = (0.0, 0.0, 0);
    }

    /// Take in what the last step got done. `steady` is false if threads had
    /// nothing to do, which says nothing about their number.
    fn follow(&mut self, units: u64, time: Duration, steady: bool, free: usize) {
        let (_, _, most) = self.medium.range(free);
        if self.medium == Medium::Memory {
            self.limit = most;
            return;
        }
        if self.limit > most {
            // Other programs need the processors now.
            self.trial = None;
            self.begin(most);
            return;
        }
        if !steady || units == 0 || time.is_zero() {
            return;
        }
        self.units += units as f64;
        self.seconds += time.as_secs_f64();
        self.windows += 1;
        if self.windows < Self::WINDOWS {
            return;
        }
        let speed = self.units / self.seconds;
        if let Some((from, before)) = self.trial.take() {
            let gain = speed / before;
            let more = self.limit as f64 / from as f64;
            // More threads must earn their place. Fewer only have to be as fast.
            let kept = if more > 1.0 {
                gain >= 1.0 + (more - 1.0) * 0.2
            } else {
                gain >= 0.97
            };
            if kept {
                self.patience = 1;
                self.begin(self.limit);
            } else {
                self.fewer = !self.fewer;
                self.rest = self.patience;
                self.patience = (self.patience * 2).min(8);
                self.begin(from);
            }
            return;
        }
        if self.rest > 0 {
            // Older work counts for less. The folders have changed since.
            self.rest -= 1;
            self.units /= 2.0;
            self.seconds /= 2.0;
            return;
        }
        let next = if self.fewer {
            (self.limit - (self.limit / 4).max(1).min(self.limit)).max(self.least)
        } else {
            // A large step is easier to tell from chance, while there are few.
            let step = if self.limit < 4 {
                self.limit
            } else {
                self.limit / 2
            };
            (self.limit + step).min(most)
        };
        if next == self.limit {
            self.fewer = !self.fewer;
            return;
        }
        self.trial = Some((self.limit, speed));
        self.begin(next);
    }
}

/// Jobs under way in this program. They share the processors.
static JOBS: AtomicUsize = AtomicUsize::new(0);

struct Turn;
impl Turn {
    fn begin() -> Self {
        JOBS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        JOBS.fetch_sub(1, Ordering::Relaxed);
    }
}

/// How many threads may work at once. `others` is the part of the
/// processors' time that other programs are using, from 0 to 1.
fn allowance(processors: usize, others: f64, power: Power, jobs: usize, background: bool) -> usize {
    // Keep a processor for the window, on a computer with enough of them.
    let own = if processors > 2 {
        processors - 1
    } else {
        processors
    };
    let quarter = processors.div_ceil(4);
    // Leave other programs what they use, but never stop for them.
    let free = (processors as f64 * (1.0 - others.clamp(0.0, 1.0))).round() as usize;
    let mut threads = own.min(free.max(quarter));
    threads = match power {
        Power::Mains => threads,
        Power::Battery => threads.min(processors.div_ceil(2)),
        Power::Saver => threads.min(quarter),
    };
    if background {
        threads = threads.min(quarter);
    }
    threads.div_ceil(jobs.max(1)).clamp(1, MOST)
}

/// Follows what the computer can spare.
struct Budget {
    processors: usize,
    background: bool,
    others: f64,
    last: Option<ProcessorTime>,
}

impl Budget {
    fn new(background: bool) -> Self {
        Self {
            processors: thread::available_parallelism().map_or(1, usize::from),
            background,
            others: 0.0,
            last: platform::processor_time(),
        }
    }

    fn threads(&self) -> usize {
        allowance(
            self.processors,
            self.others,
            platform::power(),
            JOBS.load(Ordering::Relaxed),
            self.background,
        )
    }

    fn measure(&mut self) -> usize {
        let now = platform::processor_time();
        if let (Some(before), Some(now)) = (self.last, now)
            && let Some(part) = other_programs(before, now)
        {
            // One busy moment isn't a trend.
            self.others = (self.others + part) / 2.0;
        }
        self.last = now;
        self.threads()
    }
}

/// The part of the processors' time between two readings that went to other
/// programs. `None` if the readings are too close together or don't add up.
fn other_programs(before: ProcessorTime, now: ProcessorTime) -> Option<f64> {
    let total = now
        .total
        .checked_sub(before.total)
        .filter(|&time| time > 0)?;
    let idle = now.idle.checked_sub(before.idle)?;
    let own = now.own.checked_sub(before.own)?;
    let others = total.checked_sub(idle)?.saturating_sub(own);
    Some(others as f64 / total as f64)
}

/// The work of one drive, or of the memory, with its own number of threads.
struct Lane<T> {
    /// The last task added is the next one done, so few are ever waiting.
    tasks: Vec<T>,
    busy: usize,
    tuner: Tuner,
    done: u64,
    idle: bool,
}

struct State<T> {
    lanes: Vec<Lane<T>>,
    /// Threads at work, and the most there may be.
    busy: usize,
    most: usize,
    waiting: usize,
    helpers: usize,
    /// No thread can be added.
    full: bool,
    closed: bool,
    panic: Option<Box<dyn Any + Send>>,
    /// `None` keeps the number of threads as it is.
    budget: Option<Budget>,
    since: Instant,
}

impl<T> State<T> {
    fn open(&self, lane: &Lane<T>) -> bool {
        !lane.tasks.is_empty() && lane.busy < lane.tuner.limit
    }

    fn available(&self) -> bool {
        self.busy < self.most && self.lanes.iter().any(|lane| self.open(lane))
    }

    fn take(&mut self) -> Option<(usize, T)> {
        for lane in &mut self.lanes {
            lane.idle |= lane.tasks.is_empty() && lane.busy < lane.tuner.limit;
        }
        if self.busy >= self.most {
            return None;
        }
        // A drive that no thread is reading comes first, so all of them are
        // kept going.
        let index = self
            .lanes
            .iter()
            .position(|lane| lane.busy == 0 && self.open(lane))
            .or_else(|| self.lanes.iter().position(|lane| self.open(lane)))?;
        let lane = &mut self.lanes[index];
        let task = lane.tasks.pop()?;
        lane.busy += 1;
        self.busy += 1;
        Some((index, task))
    }

    fn adjust(&mut self) {
        let time = self.since.elapsed();
        if time < STEP {
            return;
        }
        let Some(budget) = &mut self.budget else {
            return;
        };
        self.most = budget.measure();
        for lane in &mut self.lanes {
            let done = std::mem::take(&mut lane.done);
            let idle = std::mem::take(&mut lane.idle);
            lane.tuner.follow(done, time, !idle, self.most);
        }
        self.since = Instant::now();
    }
}

struct Shared<T> {
    state: Mutex<State<T>>,
    wake: Condvar,
    /// The account access of the thread that began the work. Windows gives
    /// a new thread the program's own access, so each one asks for this.
    access: ThreadAccess,
    background: bool,
}

impl<T> Shared<T> {
    fn new(plan: Plan) -> Self {
        let fixed = fixed_threads();
        let budget = Budget::new(plan.background);
        let most = fixed.unwrap_or_else(|| budget.threads());
        let lanes = plan
            .lanes
            .into_iter()
            .map(|medium| {
                let mut tuner = Tuner::new(medium, most);
                if fixed.is_some() {
                    tuner.limit = most;
                }
                Lane {
                    tasks: Vec::new(),
                    busy: 0,
                    tuner,
                    done: 0,
                    idle: false,
                }
            })
            .collect();
        Self {
            state: Mutex::new(State {
                lanes,
                busy: 0,
                most,
                waiting: 0,
                helpers: 0,
                full: false,
                closed: false,
                panic: None,
                budget: fixed.is_none().then_some(budget),
                since: Instant::now(),
            }),
            wake: Condvar::new(),
            access: thread_access(),
            background: plan.background,
        }
    }

    // No task runs while the lock is held, so nothing leaves it half changed.
    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn close(&self) {
        self.lock().closed = true;
        self.wake.notify_all();
    }
}

/// What a job reads, and how much of the computer it may use.
pub(crate) struct Plan {
    lanes: Vec<Medium>,
    background: bool,
}

impl Plan {
    pub(crate) fn new(lanes: Vec<Medium>) -> Self {
        Self {
            lanes,
            background: false,
        }
    }

    /// Nobody is waiting for the result. Stay out of the way.
    pub(crate) fn background(mut self, background: bool) -> Self {
        self.background = background;
        self
    }
}

/// Work that can be shared between threads. One piece of it can add more.
pub(crate) trait Job: Sync + Sized {
    type Task: Send;

    /// Do one piece. Returns how much work it was, to compare speeds.
    fn run(&self, task: Self::Task, crew: &Crew<'_, '_, Self>) -> u64;
}

/// The threads doing one job. The thread that began it leads them. Others
/// join when there is more to do than the present ones can take.
pub(crate) struct Crew<'scope, 'env, J: Job> {
    scope: &'scope Scope<'scope, 'env>,
    shared: &'scope Shared<J::Task>,
    job: &'scope J,
}

impl<J: Job> Clone for Crew<'_, '_, J> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<J: Job> Copy for Crew<'_, '_, J> {}

/// Do a job. `lead` adds the first tasks and waits for results. The other
/// threads finish the task in hand and end when `lead` returns.
pub(crate) fn run<J: Job, R>(
    job: &J,
    plan: Plan,
    lead: impl FnOnce(&Crew<'_, '_, J>) -> R,
) -> R {
    struct End<'a, T>(&'a Shared<T>);
    impl<T> Drop for End<'_, T> {
        fn drop(&mut self) {
            self.0.close();
        }
    }
    let _turn = Turn::begin();
    let shared = Shared::new(plan);
    let result = thread::scope(|scope| {
        let _end = End(&shared);
        lead(&Crew {
            scope,
            shared: &shared,
            job,
        })
    });
    let panic = shared.lock().panic.take();
    if let Some(panic) = panic {
        resume_unwind(panic);
    }
    result
}

impl<'scope, J: Job> Crew<'scope, '_, J> {
    /// Add tasks to a lane. The last one is done first.
    pub(crate) fn add(&self, lane: usize, tasks: impl IntoIterator<Item = J::Task>) {
        let mut state = self.shared.lock();
        state.lanes[lane].tasks.extend(tasks);
        self.call(state);
    }

    /// Have another thread take over what is waiting, before the lead does
    /// something else.
    pub(crate) fn hand_over(&self) {
        self.call(self.shared.lock());
    }

    /// Tell the lead that a result is ready.
    pub(crate) fn signal(&self) {
        drop(self.shared.lock());
        self.shared.wake.notify_all();
    }

    /// Work until `ready`, or until nothing is left to do.
    pub(crate) fn help(&self, ready: impl Fn() -> bool) {
        let mut state = self.shared.lock();
        while !state.closed && !ready() {
            if let Some((lane, task)) = state.take() {
                self.call(state);
                self.perform(lane, task);
                state = self.shared.lock();
            } else if state.busy == 0 {
                // Only a task under way could have added more.
                return;
            } else {
                state = self.wait(state);
            }
        }
    }

    fn wait<'a>(
        &self,
        mut state: MutexGuard<'a, State<J::Task>>,
    ) -> MutexGuard<'a, State<J::Task>> {
        state.waiting += 1;
        let mut state = self
            .shared
            .wake
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner);
        state.waiting -= 1;
        state
    }

    /// Wake a thread, or add one, if there is more to do.
    fn call(&self, mut state: MutexGuard<'_, State<J::Task>>) {
        if state.closed || !state.available() {
            return;
        }
        if state.waiting > 0 {
            drop(state);
            self.shared.wake.notify_one();
            return;
        }
        if state.full || state.helpers >= state.most {
            return;
        }
        state.helpers += 1;
        drop(state);
        let crew = *self;
        let started = Builder::new()
            .name("worker".into())
            .spawn_scoped(self.scope, move || crew.assist());
        if started.is_err() {
            // Go on with the threads there are.
            self.shared.lock().full = true;
        }
    }

    fn assist(self) {
        let entered = self.shared.access.enter(|| {
            if self.shared.background {
                platform::work_in_background();
            }
            let mut state = self.shared.lock();
            while !state.closed {
                if let Some((lane, task)) = state.take() {
                    self.call(state);
                    self.perform(lane, task);
                    state = self.shared.lock();
                } else {
                    state = self.wait(state);
                }
            }
        });
        if entered.is_err() {
            // Without the account's own access this thread must not touch
            // anything. The lead has it and does the work.
            self.shared.lock().full = true;
        }
    }

    fn perform(&self, lane: usize, task: J::Task) {
        let result = catch_unwind(AssertUnwindSafe(|| self.job.run(task, self)));
        let mut state = self.shared.lock();
        state.busy -= 1;
        state.lanes[lane].busy -= 1;
        match result {
            Ok(units) => state.lanes[lane].done += units,
            Err(panic) => {
                // Never leave the lead waiting for a result that won't come.
                state.panic.get_or_insert(panic);
                state.closed = true;
            }
        }
        state.adjust();
        let last = state.busy == 0 && state.lanes.iter().all(|lane| lane.tasks.is_empty());
        if last || state.closed {
            drop(state);
            self.shared.wake.notify_all();
        }
    }
}

/// Do `work` for every number below `count` and return the results in order.
pub(crate) fn map<R: Send>(count: usize, work: impl Fn(usize) -> R + Sync) -> Vec<R> {
    map_lanes(vec![Medium::Memory], count, |_| 0, work)
}

/// Do `work` for one batch of `items` after the other, and hand the results
/// over in order. Few enough wait at a time that they never need much memory.
pub(crate) fn batches<T: Sync, R: Send, E>(
    items: &[T],
    size: usize,
    work: impl Fn(&[T]) -> R + Sync,
    mut take: impl FnMut(R) -> Result<(), E>,
) -> Result<(), E> {
    const AHEAD: usize = 256;
    for items in items.chunks(size.saturating_mul(AHEAD)) {
        let batches: Vec<_> = items.chunks(size).collect();
        for result in map(batches.len(), |batch| work(batches[batch])) {
            take(result)?;
        }
    }
    Ok(())
}

/// Like `map`, for work that reads from drives. `lane` gives the position in
/// `lanes` of the drive that each number belongs to.
pub(crate) fn map_lanes<R: Send>(
    lanes: Vec<Medium>,
    count: usize,
    lane: impl Fn(usize) -> usize,
    work: impl Fn(usize) -> R + Sync,
) -> Vec<R> {
    struct Each<'a, R, F> {
        work: F,
        results: &'a [Mutex<Option<R>>],
    }
    impl<R: Send, F: Fn(usize) -> R + Sync> Job for Each<'_, R, F> {
        type Task = usize;
        fn run(&self, index: usize, _: &Crew<'_, '_, Self>) -> u64 {
            let result = (self.work)(index);
            *self.results[index]
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(result);
            1
        }
    }
    if count < 2 {
        return (0..count).map(work).collect();
    }
    let results: Vec<_> = (0..count).map(|_| Mutex::new(None)).collect();
    let each = Each {
        work,
        results: &results,
    };
    let mut tasks = vec![Vec::new(); lanes.len()];
    for index in (0..count).rev() {
        tasks[lane(index)].push(index);
    }
    run(&each, Plan::new(lanes), |crew| {
        for (lane, tasks) in tasks.into_iter().enumerate() {
            crew.add(lane, tasks);
        }
        crew.help(|| false);
    });
    results
        .into_iter()
        .map(|slot| {
            slot.into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .expect("every number was done")
        })
        .collect()
}

/// Do `work` on every part of `rows`, in place. It gets the position of the
/// part's first row and the part.
pub(crate) fn parts<T: Send>(
    rows: &mut [T],
    size: usize,
    work: impl Fn(usize, &mut [T]) + Sync,
) {
    struct Each<'a, T, F> {
        work: F,
        rows: PhantomData<fn(&'a mut [T])>,
    }
    impl<'a, T: Send, F: Fn(usize, &mut [T]) + Sync> Job for Each<'a, T, F> {
        type Task = (usize, &'a mut [T]);
        fn run(&self, (first, rows): Self::Task, _: &Crew<'_, '_, Self>) -> u64 {
            (self.work)(first, rows);
            1
        }
    }
    if rows.len() <= size {
        return work(0, rows);
    }
    let each = Each {
        work,
        rows: PhantomData,
    };
    let parts = rows.chunks_mut(size).enumerate();
    let tasks: Vec<_> = parts.map(|(i, part)| (i * size, part)).collect();
    run(&each, Plan::new(vec![Medium::Memory]), |crew| {
        crew.add(0, tasks);
        crew.help(|| false);
    });
}

/// Sort in place. Rows that compare as equal must be alike, as their order
/// isn't kept.
pub(crate) fn sort<T: Send>(rows: &mut [T], compare: impl Fn(&T, &T) -> Order + Sync) {
    struct Halves<'a, T, F> {
        compare: F,
        small: usize,
        rows: PhantomData<fn(&'a mut [T])>,
    }
    impl<'a, T: Send, F: Fn(&T, &T) -> Order + Sync> Job for Halves<'a, T, F> {
        type Task = &'a mut [T];
        fn run(&self, rows: &'a mut [T], crew: &Crew<'_, '_, Self>) -> u64 {
            let count = rows.len();
            if count <= self.small {
                rows.sort_unstable_by(&self.compare);
            } else {
                // Everything on the left comes before everything on the
                // right, so two threads can go on without meeting.
                let (left, _, right) = rows.select_nth_unstable_by(count / 2, &self.compare);
                crew.add(0, [right, left]);
            }
            count as u64
        }
    }
    const SMALL: usize = 1 << 14;
    if rows.len() <= SMALL * 2 {
        rows.sort_unstable_by(compare);
        return;
    }
    let halves = Halves {
        compare,
        small: SMALL.max(rows.len() / (MOST * 4)),
        rows: PhantomData,
    };
    run(&halves, Plan::new(vec![Medium::Memory]), |crew| {
        crew.add(0, [rows]);
        crew.help(|| false);
    });
}

/// The drives a job reads. Each gets its own lane, so a slow one never holds
/// up the others.
#[derive(Default)]
pub(crate) struct Lanes {
    drives: Vec<Option<String>>,
    pub(crate) media: Vec<Medium>,
}

impl Lanes {
    /// The lane for a path's drive.
    pub(crate) fn drive(&mut self, path: &Path) -> usize {
        let drive = path.components().next().map(|part| match part {
            Component::Prefix(prefix) => match prefix.kind() {
                // Two ways to write the same local drive.
                Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
                    char::from(letter.to_ascii_uppercase()).into()
                }
                _ => prefix.as_os_str().to_string_lossy().to_uppercase(),
            },
            _ => String::new(),
        });
        if let Some(lane) = self.drives.iter().position(|known| *known == drive) {
            return lane;
        }
        self.media.push(Medium::of(path));
        self.drives.push(drive);
        self.media.len() - 1
    }

    /// A lane of its own for work that isn't on one drive.
    pub(crate) fn separate(&mut self) -> usize {
        // No path has this name.
        self.drives.push(Some("\0".into()));
        self.media.push(Medium::Other);
        self.media.len() - 1
    }
}

#[cfg(not(test))]
fn fixed_threads() -> Option<usize> {
    None
}

#[cfg(test)]
thread_local! {
    static FIXED: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn fixed_threads() -> Option<usize> {
    FIXED.get()
}

/// Run a test with exactly this many threads at work, on any computer.
#[cfg(test)]
pub(crate) fn with_threads<R>(count: usize, run: impl FnOnce() -> R) -> R {
    struct Restore(Option<usize>);
    impl Drop for Restore {
        fn drop(&mut self) {
            FIXED.set(self.0);
        }
    }
    let _restore = Restore(FIXED.replace(Some(count)));
    run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// Repeatable noise around 1, so a slow step isn't always a real change.
    struct Noise(u64, f64);
    impl Noise {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
            let uniform = (self.0 >> 33) as f64 / (1u64 << 31) as f64;
            // Neighbouring folders are alike, so the noise changes slowly.
            self.1 = self.1 * 0.6 + (uniform - 0.5) * 0.4;
            1.0 + self.1
        }
    }

    /// The speed reached over a minute, compared with the best fixed number.
    fn efficiency(medium: Medium, free: usize, speed: impl Fn(usize) -> f64, seed: u64) -> f64 {
        let mut tuner = Tuner::new(medium, free);
        let mut noise = Noise(seed, 0.0);
        let steps = 500;
        let mut done = 0.0;
        for _ in 0..steps {
            let units = speed(tuner.limit) * noise.next() * 1000.0;
            done += units;
            tuner.follow(units as u64, STEP, true, free);
            let (least, _, most) = medium.range(free);
            assert!((least.min(most)..=most).contains(&tuner.limit));
        }
        let best = (1..=medium.range(free).2)
            .map(&speed)
            .fold(0.0, f64::max);
        done / 1000.0 / steps as f64 / best
    }

    #[test]
    fn the_number_of_threads_follows_what_is_fastest() {
        // More threads get more done up to a point, then get in each other's way.
        let scaling = |peak: f64| move |n: usize| {
            let n = n as f64;
            let cost = (1.0 - 0.05) / (peak * peak);
            n / (1.0 + 0.05 * (n - 1.0) + cost * n * (n - 1.0))
        };
        for seed in 1..=20 {
            for (free, peak) in [(4, 3.0), (8, 4.0), (8, 8.0), (16, 6.0), (16, 16.0)] {
                let reached = efficiency(Medium::Solid, free, scaling(peak), seed);
                assert!(reached > 0.85, "{free} {peak} {seed}: {reached}");
            }
            // A hard disk gets slower with every extra thread, or a little faster.
            for (medium, second) in [
                (Medium::Disk, 0.7),
                (Medium::Disk, 1.6),
                (Medium::Other, 0.7),
                (Medium::Other, 1.8),
            ] {
                let speed = |n: usize| 1.0 + (second - 1.0) * (n as f64).log2();
                let reached = efficiency(medium, 8, |n| speed(n).max(0.2), seed);
                assert!(reached > 0.8, "{medium:?} {second} {seed}: {reached}");
            }
        }
    }

    #[test]
    fn other_programs_batteries_and_other_jobs_leave_fewer_threads() {
        let threads = |processors, others, power, jobs, background| {
            allowance(processors, others, power, jobs, background)
        };
        // One processor stays free for the window, if there are enough.
        assert_eq!(threads(1, 0.0, Power::Mains, 1, false), 1);
        assert_eq!(threads(2, 0.0, Power::Mains, 1, false), 2);
        assert_eq!(threads(8, 0.0, Power::Mains, 1, false), 7);
        assert_eq!(threads(64, 0.0, Power::Mains, 1, false), MOST);
        // Half the time goes to other programs, or all of it.
        assert_eq!(threads(8, 0.5, Power::Mains, 1, false), 4);
        assert_eq!(threads(8, 1.0, Power::Mains, 1, false), 2);
        assert_eq!(threads(8, 0.0, Power::Battery, 1, false), 4);
        assert_eq!(threads(8, 0.0, Power::Saver, 1, false), 2);
        assert_eq!(threads(8, 0.0, Power::Mains, 1, true), 2);
        assert_eq!(threads(8, 0.0, Power::Mains, 2, false), 4);
        for processors in 1..=40 {
            for jobs in 0..20 {
                let least = threads(processors, 1.0, Power::Saver, jobs, true);
                assert!((1..=processors).contains(&least));
            }
        }
        // A limit that drops takes effect at once and lifts again later.
        let mut tuner = Tuner::new(Medium::Solid, 8);
        assert_eq!(tuner.limit, 4);
        tuner.follow(100, STEP, true, 2);
        assert_eq!(tuner.limit, 2);
        for _ in 0..200 {
            let units = tuner.limit as u64 * 100;
            tuner.follow(units, STEP, true, 8);
        }
        assert_eq!(tuner.limit, 8);
        // Threads without work say nothing about the best number.
        let before = tuner.limit;
        for _ in 0..50 {
            tuner.follow(1, STEP, false, 8);
        }
        assert_eq!(tuner.limit, before);
    }

    #[test]
    fn only_other_programs_count_as_other_programs() {
        let at = |total, idle, own| ProcessorTime { total, idle, own };
        assert_eq!(other_programs(at(0, 0, 0), at(100, 60, 30)), Some(0.1));
        assert_eq!(other_programs(at(0, 0, 0), at(100, 0, 0)), Some(1.0));
        // The two clocks are read one after the other.
        assert_eq!(other_programs(at(0, 0, 0), at(100, 60, 45)), Some(0.0));
        assert_eq!(other_programs(at(5, 0, 0), at(5, 0, 0)), None);
        assert_eq!(other_programs(at(50, 9, 0), at(60, 4, 0)), None);
        assert_eq!(other_programs(at(50, 0, 0), at(60, 20, 0)), None);
    }

    /// Adds the numbers below its own, each as a task of its own.
    struct Count {
        sum: AtomicUsize,
        now: AtomicUsize,
        peak: AtomicUsize,
    }
    impl Count {
        fn new() -> Self {
            Self {
                sum: AtomicUsize::new(0),
                now: AtomicUsize::new(0),
                peak: AtomicUsize::new(0),
            }
        }
    }
    impl Job for Count {
        type Task = usize;
        fn run(&self, number: usize, crew: &Crew<'_, '_, Self>) -> u64 {
            let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(now, Ordering::SeqCst);
            self.sum.fetch_add(number, Ordering::SeqCst);
            if number > 0 {
                crew.add(0, [number - 1, number - 1]);
            }
            thread::yield_now();
            self.now.fetch_sub(1, Ordering::SeqCst);
            1
        }
    }

    #[test]
    fn tasks_that_add_tasks_are_all_done_within_the_limit() {
        // Sum of n * 2^(12 - n) for n from 0 to 12.
        let expected: usize = (0..=12).map(|n| n << (12 - n)).sum();
        for threads in [1, 2, 3, 8, 32] {
            let count = Count::new();
            with_threads(threads, || {
                run(&count, Plan::new(vec![Medium::Memory]), |crew| {
                    crew.add(0, [12]);
                    crew.help(|| false);
                });
            });
            assert_eq!(count.sum.into_inner(), expected);
            assert!(count.peak.into_inner() <= threads);
        }
        let count = Count::new();
        run(&count, Plan::new(vec![Medium::Solid]), |crew| {
            crew.add(0, [12]);
            crew.help(|| false);
        });
        assert_eq!(count.sum.into_inner(), expected);
    }

    #[test]
    fn a_lead_that_is_busy_elsewhere_has_its_work_done() {
        struct Flag(AtomicUsize);
        impl Job for Flag {
            type Task = ();
            fn run(&self, _: (), _: &Crew<'_, '_, Self>) -> u64 {
                self.0.fetch_add(1, Ordering::SeqCst);
                1
            }
        }
        let flag = Flag(AtomicUsize::new(0));
        with_threads(1, || {
            run(&flag, Plan::new(vec![Medium::Other]), |crew| {
                crew.add(0, vec![(); 100]);
                crew.hand_over();
                let start = Instant::now();
                while flag.0.load(Ordering::SeqCst) < 100 {
                    assert!(start.elapsed() < Duration::from_secs(20));
                    thread::sleep(Duration::from_millis(1));
                }
            });
        });
    }

    #[test]
    fn a_lead_that_stops_early_leaves_the_rest_undone() {
        struct Slow(AtomicUsize);
        impl Job for Slow {
            type Task = ();
            fn run(&self, _: (), crew: &Crew<'_, '_, Self>) -> u64 {
                self.0.fetch_add(1, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(1));
                crew.signal();
                1
            }
        }
        for threads in [1, 6] {
            let slow = Slow(AtomicUsize::new(0));
            with_threads(threads, || {
                run(&slow, Plan::new(vec![Medium::Solid]), |crew| {
                    crew.add(0, vec![(); 100_000]);
                    crew.help(|| slow.0.load(Ordering::SeqCst) >= 5);
                });
            });
            let done = slow.0.into_inner();
            assert!((5..1000).contains(&done), "{done}");
        }
    }

    #[test]
    fn a_panic_reaches_the_lead_and_nobody_keeps_waiting() {
        for threads in [1, 4] {
            let done = AtomicBool::new(false);
            let result = catch_unwind(AssertUnwindSafe(|| {
                with_threads(threads, || {
                    map(500, |number| {
                        assert_ne!(number, 250, "fixture");
                        number
                    });
                });
                done.store(true, Ordering::SeqCst);
            }));
            assert!(result.is_err());
            assert!(!done.into_inner());
        }
        // The threads and the number of jobs are as before.
        assert_eq!(map(3, |n| n * 2), [0, 2, 4]);
    }

    #[test]
    fn results_keep_their_order_and_sorting_matches_the_standard_library() {
        for threads in [1, 2, 7] {
            with_threads(threads, || {
                for count in [0, 1, 2, 3, 1000] {
                    let expected: Vec<_> = (0..count).map(|n| n * n).collect();
                    assert_eq!(map(count, |n| n * n), expected);
                }
                for count in [0, 5, 32_768, 32_769, 200_000] {
                    let mut number = 7u64;
                    let mut rows: Vec<(u64, String)> = (0..count)
                        .map(|_| {
                            number = number.wrapping_mul(6364136223846793005).wrapping_add(11);
                            // Many sizes repeat. The names settle their order.
                            ((number >> 40) % 1000, format!("{:x}", number >> 30))
                        })
                        .collect();
                    let order = |a: &(u64, String), b: &(u64, String)| {
                        b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1))
                    };
                    let mut expected = rows.clone();
                    expected.sort_by(order);
                    sort(&mut rows, order);
                    assert!(rows == expected);
                    // Sorting again changes nothing.
                    sort(&mut rows, order);
                    assert!(rows == expected);
                    let mut places = vec![0; count];
                    parts(&mut places, 999, |first, part| {
                        for (i, place) in part.iter_mut().enumerate() {
                            *place += first + i;
                        }
                    });
                    assert!(places.into_iter().eq(0..count));
                }
            });
        }
    }

    #[test]
    fn every_drive_is_kept_going_within_its_own_limit() {
        let mut state = with_threads(3, || {
            Shared::<usize>::new(Plan::new(vec![Medium::Solid, Medium::Disk]))
        })
        .state
        .into_inner()
        .unwrap();
        state.lanes[1].tuner.limit = 1;
        state.lanes[0].tasks = vec![4, 3, 2, 1];
        state.lanes[1].tasks = vec![12, 11];
        assert_eq!(state.take(), Some((0, 1)));
        // The disk has no thread yet, so it comes first.
        assert_eq!(state.take(), Some((1, 11)));
        // It takes only one. The next one goes to the first drive.
        assert_eq!(state.take(), Some((0, 2)));
        // All three threads are in use.
        assert!(!state.available() && state.take().is_none());
        state.busy -= 1;
        state.lanes[1].busy -= 1;
        assert_eq!(state.take(), Some((1, 12)));
    }

    #[test]
    fn paths_on_one_drive_share_a_lane() {
        let mut lanes = Lanes::default();
        if cfg!(windows) {
            let first = lanes.drive(Path::new(r"C:\Users"));
            assert_eq!(lanes.drive(Path::new(r"c:\Windows")), first);
            assert_eq!(lanes.drive(Path::new(r"\\?\C:\Windows")), first);
            assert_ne!(lanes.drive(Path::new(r"\\server\share\x")), first);
        } else {
            let first = lanes.drive(Path::new("/home"));
            assert_eq!(lanes.drive(Path::new("/var")), first);
            assert_eq!(lanes.media, [Medium::Solid]);
        }
        let own = lanes.separate();
        assert_eq!(own, lanes.media.len() - 1);
        assert_ne!(lanes.separate(), own);
    }
}
