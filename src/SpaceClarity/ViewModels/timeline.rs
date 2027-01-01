//! The selected reading is an observation. No path from this screen enters cleanup.
use super::{HealthFact, MainWindow, Shared, TimelineData, TimelinePoint, TimelineRow};
use crate::Core::{
    catalog::display_label,
    format_bytes,
    health::{Condition, Device, Kind, Verdict},
    history::{Delta, Forecast, History, Point, Regrowth},
    localise::{count, t},
    number,
    spacemap::safe_display,
    storage::{local_clock, local_date, local_day},
};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use std::time::{Duration, Instant};

const KEEP: [u32; 5] = [0, 7, 30, 90, 365];
const BARS: usize = 32;
const LATEST: usize = usize::MAX;

enum Pending {
    Clear,
    Shorten(u32),
}

pub(super) struct TimelineState {
    history: Shared<History>,
    section: i32,
    days: u32,
    cursor: usize,
    playing: bool,
    next: Instant,
    options: bool,
    pending: Option<Pending>,
    demo: bool,
    folders: Vec<String>,
    device: String,
}

fn bytes(n: u128) -> String {
    format_bytes(n.min(u128::from(u64::MAX)) as u64)
}
pub(super) fn signed(n: i128) -> String {
    let sign = if n < 0 {
        "−"
    } else if n > 0 {
        "+"
    } else {
        ""
    };
    format!("{sign}{}", bytes(n.unsigned_abs()))
}
fn rate(r: f64) -> String {
    format!("{}/{}", signed(r.round() as i128), t("day"))
}
pub(super) fn scale(x: u128, max: u128) -> f32 {
    x.min(max) as f32 / max.max(1) as f32
}
fn day(at: u64) -> String {
    local_day(at)
}

// A 1 GiB change on a mostly empty 4 TiB drive should remain visible.
// Always subtract integer byte counts before converting to screen units.
#[derive(Debug, Default)]
struct ChangeScale {
    baseline: u64,
    low: i128,
    high: i128,
    trough: usize,
    peak: usize,
}

impl ChangeScale {
    fn new(values: impl IntoIterator<Item = u64>) -> Self {
        let mut scale = Self::default();
        for (i, free) in values.into_iter().enumerate() {
            if i == 0 {
                scale.baseline = free;
            }
            let delta = scale.delta(free);
            if delta < scale.low {
                scale.low = delta;
                scale.trough = i;
            }
            if delta > scale.high {
                scale.high = delta;
                scale.peak = i;
            }
        }
        scale
    }

    fn delta(&self, free: u64) -> i128 {
        i128::from(free) - i128::from(self.baseline)
    }

    // Five equal grid intervals cover the largest change in either direction.
    // Compute the scale in integer bytes so tiny changes on big drives survive.
    fn grid(&self) -> ChangeGrid {
        let maximum = self.high.max(-self.low) as u128;
        let mut unit = 1_u128;
        let mut suffix = "B";
        for name in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB"] {
            if maximum < 5 * unit * 1024 {
                break;
            }
            unit *= 1024;
            suffix = name;
        }
        let needed = maximum.div_ceil(5 * unit);
        let mut step = 1;
        while step * 10 < needed {
            step *= 10;
        }
        let interval = step * needed.div_ceil(step);
        ChangeGrid {
            unit,
            suffix,
            interval,
        }
    }
}

struct ChangeGrid {
    unit: u128,
    suffix: &'static str,
    interval: u128,
}

impl ChangeGrid {
    fn level(&self, delta: i128) -> f32 {
        scale(delta.unsigned_abs(), 5 * self.interval * self.unit)
    }

    fn labels(&self) -> Vec<SharedString> {
        (0..=5_u128)
            .map(|i| {
                if i == 0 {
                    "0".into()
                } else if self.interval == 0 {
                    SharedString::default()
                } else {
                    format!("{} {}", i * self.interval, self.suffix).into()
                }
            })
            .collect()
    }
}

fn sampling(n: usize, cursor: usize, trough: usize, peak: usize) -> Vec<usize> {
    if n <= BARS {
        return (0..n).collect();
    }
    let mut indices: Vec<_> = (0..BARS).map(|i| i * (n - 1) / (BARS - 1)).collect();
    // Always show both extremes as well as the selection. Keep the scale stable
    // during playback, even when a spike occurs between regular sample slots.
    let fixed = [0, n - 1, trough, peak, cursor];
    for target in [trough, peak, cursor] {
        if indices.binary_search(&target).is_err() {
            let slot = indices
                .iter()
                .enumerate()
                .filter(|(_, v)| !fixed.contains(v))
                .min_by_key(|(_, v)| v.abs_diff(target))
                .expect("more graph slots than fixed points")
                .0;
            indices[slot] = target;
            indices.sort_unstable();
        }
    }
    indices
}

// Play the actual sample shown on screen. A fixed stride can skip short
// peaks and troughs that sampling deliberately inserted between regular slots.
fn next_bar(current: usize, last: usize, mut shown: impl Iterator<Item = usize>) -> usize {
    shown
        .find(|&index| index > current)
        .unwrap_or(last)
        .min(last)
}

fn plot(data: &TimelineData, points: &[Point], cursor: usize, rewind: bool) {
    let scale = ChangeScale::new(points.iter().map(|p| p.free));
    let peak = points.get(scale.peak).map_or(1, |p| p.free.max(1));
    let grid = scale.grid();
    data.set_ticks(ModelRc::new(VecModel::from(grid.labels())));
    data.set_baseline(format_bytes(scale.baseline).into());
    let mut marker = -1;
    let bars: Vec<_> = sampling(points.len(), cursor, scale.trough, scale.peak)
        .into_iter()
        .enumerate()
        .map(|(i, index)| {
            let p = &points[index];
            if index == cursor {
                marker = i as i32;
            }
            let mut caption = format!("{}  ·  {}", local_date(p.at), format_bytes(p.free));
            if rewind {
                caption.push_str("  ·  ");
                caption.push_str(&signed(scale.delta(p.free)));
            }
            TimelinePoint {
                level: if rewind {
                    grid.level(scale.delta(p.free))
                } else {
                    p.free as f32 / peak as f32
                },
                loss: p.free < scale.baseline,
                reading: index as i32,
                caption: caption.into(),
            }
        })
        .collect();
    data.set_points(ModelRc::new(VecModel::from(bars)));
    data.set_marker(marker);
    data.set_cursor(cursor as i32);
    data.set_count(points.len() as i32);
    let first = points.first().map(|p| day(p.at)).unwrap_or_default();
    let last = points.last().map(|p| day(p.at)).unwrap_or_default();
    if first == last && points.len() > 1 {
        data.set_first_date(local_clock(points[0].at).into());
        data.set_last_date(local_clock(points[points.len() - 1].at).into());
    } else {
        data.set_first_date(first.into());
        data.set_last_date(if points.len() > 1 {
            last.into()
        } else {
            SharedString::default()
        });
    }
}

fn movers(changes: Vec<Delta>) -> Vec<TimelineRow> {
    let peak = changes
        .iter()
        .map(|d| d.delta.unsigned_abs())
        .max()
        .unwrap_or(1);
    changes
        .into_iter()
        .filter(|d| d.delta != 0)
        .map(|d| {
            let flag = match (d.sudden, d.recurring) {
                (true, true) => t("Spike · recurring"),
                (true, false) => t("Sudden change"),
                (false, true) => t("Recurring"),
                _ => t(&d.scope),
            };
            // A real folder or file name can also happen to be a translation key.
            // Older histories can hold an unmarked name, so the label is made safe too.
            let label = if d.label.is_empty() {
                safe_display(&d.path)
            } else {
                safe_display(&display_label(&d.label, d.literal))
            };
            TimelineRow {
                label: label.into(),
                value: signed(d.delta).into(),
                note: flag.into(),
                detail: if d.path.is_empty() {
                    t(&d.scope)
                } else {
                    safe_display(&d.path)
                }
                .into(),
                path: Default::default(),
                lookup_path: d.path.into(),
                scope: d.scope.into(),
                expandable: false,
                fraction: scale(d.delta.unsigned_abs(), peak),
                warm: d.delta > 0,
            }
        })
        .collect()
}

/// Why the list of changes is empty at this reading.
fn nothing_changed(readings: usize, cursor: usize) -> &'static str {
    if readings < 2 {
        "Run a scan or map a drive to start building your timeline."
    } else if cursor == 0 {
        "Choose a later reading to compare two points in time."
    } else {
        "No matching location changes. Capacity readings alone cannot identify which folders grew."
    }
}

fn rewind(
    h: &History,
    data: &TimelineData,
    points: &[Point],
    cursor: usize,
    parent: Option<&String>,
) -> Vec<TimelineRow> {
    data.set_title(t("Free space by reading").into());
    data.set_summary(t("What changed?").into());
    data.set_footnote(t("Changes since the first reading shown. Scan locations and mapped folders may overlap. Select a row for details.").into());
    let Some(p) = points.get(cursor) else {
        data.set_metric(t("No readings").into());
        data.set_subtitle(t("Scan this drive to start.").into());
        data.set_explanation(t("History stays on this PC.").into());
        data.set_empty(t("Run a scan or map a drive to start building your timeline.").into());
        return vec![];
    };
    let first = &points[0];
    data.set_metric(format_bytes(p.free).into());
    data.set_subtitle(
        format!(
            "{}  ·  {} {}",
            signed(i128::from(p.free) - i128::from(first.free)),
            format_bytes(p.total),
            t("total")
        )
        .into(),
    );
    data.set_explanation(
        format!(
            "{}   ·   {}/{}",
            local_date(p.at),
            number(cursor as u128 + 1),
            number(points.len() as u128)
        )
        .into(),
    );
    data.set_empty(t(nothing_changed(points.len(), cursor)).into());
    if cursor > 0 {
        let tree = h.folder_tree(first.at, p.at);
        let mut rows = if let Some(path) = parent {
            data.set_summary(safe_display(path).into());
            data.set_footnote(t("Only recorded subfolders are compared. Files directly in this folder can also affect the total.").into());
            data.set_empty(t("No comparable changes found.").into());
            movers(tree.children(path))
        } else {
            movers(h.changes(first.at, p.at))
        };
        for row in &mut rows {
            row.expandable = row.scope == "Map" && tree.expandable(row.lookup_path.as_str());
        }
        rows
    } else {
        vec![]
    }
}

fn regrowth(h: &History, data: &TimelineData) -> Vec<TimelineRow> {
    let records: Vec<Regrowth> = h.regrowth();
    let (mut cleared, mut back) = (0u128, 0u128);
    let mut pending = 0;
    let rows = records
        .into_iter()
        .map(|r| {
            let measured = r.measured > 0;
            let returned = r.returned.min(r.cleared);
            let keep = r.cleared - returned;
            let ratio = scale(keep.into(), r.cleared.into());
            if measured {
                cleared += u128::from(r.cleared);
                back += u128::from(returned);
            } else {
                pending += 1;
            }
            TimelineRow {
                label: safe_display(&display_label(&r.label, r.literal)).into(),
                detail: format!(
                    "{} {}  ·  {}",
                    format_bytes(r.cleared),
                    t("cleared"),
                    day(r.at)
                )
                .into(),
                value: if measured {
                    format!("{} {}", format_bytes(r.returned), t("back"))
                } else {
                    t("Pending")
                }
                .into(),
                note: if measured {
                    format!("{:.0}% {}", ratio * 100., t("retained"))
                } else {
                    t("Scan again")
                }
                .into(),
                expandable: false,
                scope: Default::default(),
                lookup_path: Default::default(),
                path: if measured {
                    format!(
                        "{}  →  {}\n{}",
                        local_date(r.at),
                        local_date(r.measured),
                        safe_display(&r.path)
                    )
                } else {
                    safe_display(&r.path)
                }
                .into(),
                fraction: if measured { ratio } else { 0. },
                warm: measured && ratio < 0.5,
            }
        })
        .collect();
    data.set_title(t("Recovery retained").into());
    data.set_summary(t("Latest cleanup by location").into());
    data.set_empty(
        t("After a reviewed cleanup, run another scan to check how much space is still clear.")
            .into(),
    );
    data.set_footnote(t("Bars show the share still clear. We compare eligible data in the same location. We cannot tell whether the original files returned.").into());
    let retained = cleared - back;
    let ratio = scale(retained, cleared);
    data.set_retained(ratio);
    data.set_metric(
        if cleared > 0 {
            format!("{:.0}%", ratio * 100.)
        } else {
            "—".into()
        }
        .into(),
    );
    data.set_subtitle(
        if cleared > 0 {
            format!("{} {}", bytes(cleared), t("cleared"))
        } else {
            t("Awaiting comparable scans")
        }
        .into(),
    );
    data.set_amount(
        if cleared > 0 {
            format!("{} {}", bytes(retained), t("still clear"))
        } else {
            String::new()
        }
        .into(),
    );
    data.set_returned(
        if cleared > 0 {
            format!("{} {}", bytes(back), t("returned up to the original size"))
        } else {
            String::new()
        }
        .into(),
    );
    data.set_explanation(
        if pending > 0 {
            format!(
                "{}  ·  {}",
                pending,
                t("Pending locations are excluded from totals.")
            )
        } else {
            t("Each location contributes up to the amount originally cleared.")
        }
        .into(),
    );
    rows
}

fn forecast(h: &History, data: &TimelineData, days: u32, points: &[Point]) -> Vec<TimelineRow> {
    data.set_title(t("Estimated time until full").into());
    data.set_summary(t("Daily growth and largest changes").into());
    data.set_footnote(t("Positive rates mean less free space. Folder changes below are measured over the selected period and can overlap.").into());
    data.set_empty(t("For a forecast, record space on at least three different UTC days.").into());
    if let Some(f) = h.forecast(days) {
        let eta = match f.days_left {
            Some(0.) => t("Drive full"),
            Some(n) if n < 1. => t("Under a day"),
            Some(n) if n > 3650. => t("Over 10 years"),
            Some(n) => {
                let days = n.ceil();
                format!("≈ {days:.0} {}", t(if days == 1. { "day" } else { "days" }))
            }
            None => t("No growth"),
        };
        data.set_metric(eta.into());
        data.set_subtitle(
            format!(
                "{}  ·  {}",
                rate(f.rate),
                crate::Core::localise::confidence(&f.confidence)
            )
            .into(),
        );
        data.set_explanation(
            format!(
                "{}  ·  {:.1} {}\n{} {} … {}",
                count(f.samples as u128, "{} readings", "{} readings"),
                f.span_days,
                t("days"),
                t("95% rate interval"),
                rate(f.low),
                rate(f.high)
            )
            .into(),
        );
    } else {
        data.set_metric(t("More data needed").into());
        data.set_subtitle(t("Free space by reading").into());
        data.set_explanation(
            t("For a forecast, record space on at least three different UTC days.").into(),
        );
    }
    let mut rows = vec![];
    let trends: [(u32, Option<Forecast>); 3] =
        [7, 30, 90].map(|period| (period, h.forecast(period)));
    let peak = trends
        .iter()
        .filter_map(|(_, f)| f.as_ref().map(|f| f.rate.abs()))
        .fold(1.0_f64, f64::max);
    for (period, trend) in trends {
        let Some(f) = trend else { continue };
        rows.push(TimelineRow {
            label: format!("{} {}  ·  {}", period, t("days"), t("Daily growth")).into(),
            detail: format!(
                "{}  ·  {:.1} {}",
                count(f.samples as u128, "{} readings", "{} readings"),
                f.span_days,
                t("days")
            )
            .into(),
            value: rate(f.rate).into(),
            note: crate::Core::localise::confidence(&f.confidence).into(),
            expandable: false,
            scope: Default::default(),
            lookup_path: Default::default(),
            path: format!(
                "{} {} … {}\n{} {}",
                t("95% rate interval"),
                rate(f.low),
                rate(f.high),
                t("Latest reading"),
                points.last().map(|p| local_date(p.at)).unwrap_or_default()
            )
            .into(),
            fraction: (f.rate.abs() / peak) as f32,
            warm: f.rate > 0.,
        });
    }
    rows.extend(movers(h.drivers(days)));
    rows
}

/// The drives of each type, by their place in the list. The type of the main
/// drive comes first, and that drive is the first of its type. These are the
/// tabs of the page. A drive that wasn't there at the last reading is left
/// out. Its readings are kept for when it comes back.
fn shelves(devices: &[Device], main: char) -> Vec<(Kind, Vec<usize>)> {
    let last = devices.iter().map(Device::latest).max();
    let there = |device: &Device| Some(device.latest()) == last;
    let first = devices
        .iter()
        .position(|device| there(device) && device.holds(main));
    let own = first.map(|index| devices[index].kind);
    let mut kinds = vec![Kind::Solid, Kind::Disk, Kind::Unknown];
    kinds.sort_by_key(|&kind| Some(kind) != own);
    let drives = |kind| {
        let mut drives: Vec<_> = (0..devices.len())
            .filter(|&index| there(&devices[index]) && devices[index].kind == kind)
            .collect();
        drives.sort_by_key(|&index| (Some(index) != first, &devices[index].label));
        drives
    };
    let shelves = kinds.into_iter().map(|kind| (kind, drives(kind)));
    shelves.filter(|(_, drives)| !drives.is_empty()).collect()
}

/// Which tab a drive is on, and its place there. Without a drive, it is the
/// main one.
fn place(shelves: &[(Kind, Vec<usize>)], devices: &[Device], key: &str) -> (usize, usize) {
    let found = shelves.iter().enumerate().find_map(|(tab, (_, drives))| {
        let place = drives.iter().position(|&index| devices[index].id == key)?;
        Some((tab, place))
    });
    found.unwrap_or_default()
}

fn show_condition(data: &TimelineData, kind: Kind, condition: &Condition) {
    let count = |value: Option<u64>| value.map_or("—".into(), |value| number(value.into()));
    let fact = |caption: &str, result: String, warm: bool| HealthFact {
        caption: t(caption).into(),
        result: result.into(),
        warm,
    };
    let counted = |caption: &str, value: Option<u64>| {
        fact(caption, count(value), value.is_some_and(|value| value > 0))
    };
    let or_dash = |value: Option<String>| value.unwrap_or_else(|| "—".into());
    let unit = |text: &str, value: String| t(text).replacen("{}", &value, 1);
    let mut facts = vec![
        fact(
            "Temperature",
            or_dash(condition.temperature.map(|degrees| format!("{degrees} °C"))),
            condition.verdict == Verdict::Hot,
        ),
        counted("Errors", condition.errors),
        fact(
            "Power-on time",
            or_dash(
                condition
                    .hours
                    .map(|hours| unit("{} h", number(hours.into()))),
            ),
            false,
        ),
        fact("Power cycles", count(condition.starts), false),
    ];
    let sectors = [
        counted("Replaced sectors", condition.replaced),
        counted("Sectors waiting to be replaced", condition.waiting),
        counted("Unreadable sectors", condition.unreadable),
    ];
    if let Some(spare) = condition.spare {
        let low = condition.verdict == Verdict::Spare;
        facts.push(fact("Available spare", format!("{spare}%"), low));
    } else if kind == Kind::Solid {
        facts.push(counted("Replaced sectors", condition.replaced));
    }
    data.set_facts(ModelRc::new(VecModel::from(facts)));
    data.set_sectors(ModelRc::new(VecModel::from(sectors.to_vec())));
    data.set_verdict(t(condition.verdict.label()).into());
    data.set_verdict_note(t(condition.verdict.note()).into());
    data.set_verdict_level(condition.verdict.level());
    data.set_lifetime_read(condition.read.map(format_bytes).unwrap_or_default().into());
}

fn health_page(h: &History, data: &TimelineData, key: &str, main: char) {
    let now = crate::Core::now();
    let names = |names: Vec<String>| {
        let names: Vec<SharedString> = names.into_iter().map(SharedString::from).collect();
        ModelRc::new(VecModel::from(names))
    };
    let devices = h.devices();
    let shelves = shelves(devices, main);
    let (tab, place) = place(&shelves, devices, key);
    let label = |kind: Kind| match kind {
        Kind::Solid => t("SSD endurance"),
        Kind::Disk => t("HDD endurance"),
        Kind::Unknown => t("Other drives"),
    };
    data.set_kinds(names(
        shelves.iter().map(|&(kind, _)| label(kind)).collect(),
    ));
    data.set_kind(tab as i32);
    let drives = shelves.get(tab).map_or(&[][..], |(_, drives)| drives);
    let labels = drives
        .iter()
        .map(|&index| safe_display(&devices[index].label));
    data.set_devices(names(labels.collect()));
    data.set_physical(place as i32);
    data.set_sampling(h.saving());
    let item = drives.get(place).and_then(|&index| devices.get(index));
    data.set_has_health(item.is_some() && h.retention() > 0);
    data.set_health_message(
        t(if h.retention() == 0 {
            "Enable local history to record drive writes."
        } else if h.saving() {
            "Checking drive counters…"
        } else {
            "No supported physical drive reported write counters."
        })
        .into(),
    );
    let Some(disk) = item else {
        return;
    };
    data.set_disk(disk.kind == Kind::Disk);
    data.set_unknown(disk.kind == Kind::Unknown && !h.saving());
    data.set_endurance_title(
        match disk.kind {
            Kind::Unknown => t("Drive endurance"),
            kind => label(kind),
        }
        .into(),
    );
    let condition = disk.condition.clone().unwrap_or_default();
    show_condition(data, disk.kind, &condition);
    let Some(reading) = disk.summary(now) else {
        return;
    };
    data.set_last_reading(local_date(reading.last).into());
    data.set_write_totals(ModelRc::new(VecModel::from(
        reading
            .windows
            .into_iter()
            .map(|v| SharedString::from(v.map(format_bytes).unwrap_or_else(|| "—".to_owned())))
            .collect::<Vec<_>>(),
    )));
    data.set_lifetime_written(
        reading
            .lifetime
            .map(format_bytes)
            .unwrap_or_else(|| t("Unavailable"))
            .into(),
    );
    data.set_source(if reading.lifetime.is_some() {
        "SMART".into()
    } else {
        t("Windows disk counters").into()
    });
    data.set_counted(reading.lifetime.is_some());
    data.set_tbw(disk.tbw as i32);
    data.set_wear(
        reading
            .used
            .map(|value| format!("{value}%"))
            .unwrap_or_else(|| t("Unavailable"))
            .into(),
    );
    data.set_days_left(
        match reading.days {
            Some(v) if v > 3652.5 => t("Over 10 years"),
            Some(v) => format!("{} {}", number(v.ceil() as u128), t("days")),
            None => t("Unavailable"),
        }
        .into(),
    );
    data.set_coverage(format!("{:.1} {}", reading.coverage as f64 / 86400., t("days")).into());
}

impl TimelineState {
    pub(super) fn new(demo: bool, history: Shared<History>) -> Self {
        Self {
            history,
            section: 0,
            days: 30,
            cursor: LATEST,
            playing: false,
            next: Instant::now(),
            options: false,
            pending: None,
            folders: vec![],
            device: String::new(),
            demo,
        }
    }
    /// The letter of the drive with Windows on it.
    fn main_drive(&self) -> char {
        let root = crate::Core::platform::system_drive();
        let letter = root.to_string_lossy().chars().next();
        let letter = letter.filter(|letter| letter.is_ascii_alphabetic() && !self.demo);
        letter.unwrap_or('C')
    }

    /// The drive in this place on a tab of Drive Health.
    fn drive_at(&self, tab: usize, place: usize) -> Option<String> {
        let history = self.history.borrow();
        let shelves = shelves(history.devices(), self.main_drive());
        let index = *shelves.get(tab)?.1.get(place)?;
        Some(history.devices()[index].id.clone())
    }

    pub(super) fn select_system_history(&mut self) {
        self.history.borrow_mut().select_drive(0);
        self.days = super::HOME_HISTORY_DAYS;
    }

    pub(super) fn refresh(&mut self, w: &MainWindow, section: i32) {
        self.folders.clear();
        if section == super::HEALTH {
            self.history.borrow_mut().sample_health();
        }
        self.section = section;
        self.cursor = LATEST;
        self.playing = false;
        self.options = false;
        self.pending = None;
        if section == 4 && !matches!(self.days, 7 | 30 | 90) {
            self.days = 30;
        }
        self.present(w);
    }
    /// Show the latest history without changing the reader's place.
    pub(super) fn redraw(&self, w: &MainWindow) {
        self.present(w);
    }

    fn present(&self, w: &MainWindow) {
        let h = self.history.borrow();
        let data = w.global::<TimelineData>();
        let drives = h.drives();
        let drive = drives.iter().position(|d| *d == h.drive()).unwrap_or(0);
        data.set_drives(ModelRc::new(VecModel::from(
            drives
                .into_iter()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        )));
        data.set_drive(drive as i32);
        data.set_days(self.days as i32);
        data.set_options(self.options);
        data.set_playing(self.playing);
        data.set_periodic(h.periodic());
        data.set_demo(self.demo);
        data.set_writable(h.writable());
        data.set_error(h.error.as_str().into());
        let retention = match self.pending {
            Some(Pending::Shorten(days)) => days,
            _ => h.retention(),
        };
        data.set_retention(KEEP.iter().position(|n| *n == retention).unwrap_or(3) as i32);
        data.set_warning(
            match self.pending {
                Some(Pending::Clear) => {
                    t("Erase all drive history? Saved scan reports will remain.")
                }
                Some(Pending::Shorten(0)) => {
                    t("Turning history off erases all drive history and stops periodic readings.")
                }
                Some(Pending::Shorten(_)) => {
                    t("Older readings outside the new retention period will be erased.")
                }
                None => String::new(),
            }
            .into(),
        );
        if self.options {
            return;
        }
        data.set_inside_folder(!self.folders.is_empty());
        if self.section == super::HEALTH {
            health_page(&h, &data, &self.device, self.main_drive());
            return;
        }
        let points = h.points(self.days);
        let cursor = self.cursor.min(points.len().saturating_sub(1));
        plot(&data, &points, cursor, self.section == 0);
        let rows = match self.section {
            3 => regrowth(&h, &data),
            4 => forecast(&h, &data, self.days, &points),
            _ => rewind(&h, &data, &points, cursor, self.folders.last()),
        };
        if self.demo && !h.error.is_empty() {
            data.set_error(format!("{}  ·  {}", t("Demo session"), h.error).into());
        }
        data.set_openable(rows.iter().any(|row| row.expandable));
        data.set_rows(ModelRc::new(VecModel::from(rows)));
    }
    fn action(&mut self, w: &MainWindow, action: &str, value: i32) {
        let data = w.global::<TimelineData>();
        let last = data.get_count().saturating_sub(1).max(0) as usize;
        let n = value.max(0) as usize;
        let current = self.cursor.min(last);
        if matches!(
            action,
            "range" | "seek" | "step" | "play" | "drive" | "confirm"
        ) {
            self.folders.clear();
        }
        let was_playing = self.playing;
        self.playing = false;
        match action {
            "children" if self.section == super::REWIND && value >= 0 => {
                let Some(row) = data
                    .get_rows()
                    .row_data(n)
                    .filter(|r| r.expandable && r.scope == "Map")
                else {
                    return;
                };
                self.folders.push(row.lookup_path.to_string());
            }
            "parent" if self.section == super::REWIND => {
                self.folders.pop();
            }
            "sample" if self.section == super::HEALTH => self.history.borrow_mut().sample_health(),
            "kind" | "physical" if self.section == super::HEALTH => {
                let (tab, place) = if action == "kind" {
                    (n, 0)
                } else {
                    (data.get_kind().max(0) as usize, n)
                };
                if let Some(id) = self.drive_at(tab, place) {
                    self.device = id;
                }
            }
            "rating" if self.section == super::HEALTH && value >= 0 => {
                let place = |number: i32| number.max(0) as usize;
                let shown = self.drive_at(place(data.get_kind()), place(data.get_physical()));
                if let Some(id) = shown {
                    self.history.borrow_mut().set_tbw(id, value as u32);
                }
            }
            "inspect" => {
                // A playback tick must not replace the selected record while it is open.
                data.set_playing(false);
                data.set_trail(Default::default());
                if let Some(row) = data.get_rows().row_data(n)
                    && !row.scope.is_empty()
                {
                    let h = self.history.borrow();
                    let points = h.points(self.days);
                    if let (Some(first), Some(selected)) = (points.first(), points.get(current)) {
                        let samples = if !self.folders.is_empty() {
                            h.branch_trail(row.lookup_path.as_str(), first.at, selected.at)
                        } else {
                            h.trail(
                                row.lookup_path.as_str(),
                                row.scope.as_str(),
                                first.at,
                                selected.at,
                            )
                        };
                        let mut trail =
                            format!("{}  ·  {}", t(row.scope.as_str()), t("Latest 20 readings"));
                        for (at, size) in samples {
                            trail.push_str(&format!(
                                "\n{}    {}",
                                local_date(at),
                                format_bytes(size)
                            ));
                        }
                        data.set_trail(trail.into());
                    }
                }
                return;
            }
            "range" if matches!(value, 1 | 7 | 30 | 90 | 365) => {
                self.days = value as u32;
                self.cursor = LATEST;
            }
            "drive" => {
                self.history.borrow_mut().select_drive(n);
                self.cursor = LATEST;
            }
            "step" => self.cursor = current.saturating_add_signed(value as isize).min(last),
            "seek" => self.cursor = n.min(last),
            "play" if last > 0 => {
                if !was_playing {
                    self.playing = true;
                    self.cursor = if current == last { 0 } else { current };
                    self.next = Instant::now() + Duration::from_millis(700);
                }
            }
            "options" => {
                self.options = !self.options;
                self.pending = None;
            }
            _ if !self.options || !self.history.borrow().writable() => return,
            "retain" if n < KEEP.len() => {
                let days = KEEP[n];
                self.pending = None;
                if days < self.history.borrow().retention() {
                    self.pending = Some(Pending::Shorten(days));
                } else {
                    self.history.borrow_mut().set_retention(days);
                }
            }
            "periodic" if self.pending.is_none() && !self.demo => {
                let periodic = self.history.borrow().periodic();
                self.history.borrow_mut().set_periodic(!periodic);
            }
            "clear" => self.pending = Some(Pending::Clear),
            "confirm" => {
                match self.pending.take() {
                    Some(Pending::Clear) => self.history.borrow_mut().clear(),
                    Some(Pending::Shorten(days)) => self.history.borrow_mut().set_retention(days),
                    None => return,
                }
                self.cursor = LATEST;
            }
            _ => return,
        }
        self.present(w);
    }
    pub(super) fn tick(&mut self, w: &MainWindow) {
        if self.section != 0 || !self.playing || Instant::now() < self.next {
            return;
        }
        let last = w
            .global::<TimelineData>()
            .get_count()
            .saturating_sub(1)
            .max(0) as usize;
        let shown = w.global::<TimelineData>().get_points();
        self.cursor = next_bar(
            self.cursor,
            last,
            shown.iter().map(|bar| bar.reading as usize),
        );
        self.playing = self.cursor < last;
        self.next = Instant::now() + Duration::from_millis(700);
        self.present(w);
    }
}

pub(super) fn bind(w: &MainWindow, state: Shared<TimelineState>) {
    let weak = w.as_weak();
    w.global::<TimelineData>().on_action(move |action, value| {
        if let Some(w) = weak.upgrade() {
            state.borrow_mut().action(&w, action.as_str(), value);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn found_names_in_history_are_shown_as_written() {
        // Interface text that English already shows differently.
        let key = "Scan my PC";
        assert_ne!(t(key), key);
        let change = |label: &str, literal, path: &str| Delta {
            label: label.into(),
            literal,
            path: path.into(),
            delta: 5,
            recurring: false,
            sudden: false,
            scope: "Scan".into(),
        };
        let rows = movers(vec![
            change(key, true, r"C:\Steam\steamapps\common\Game"),
            change(key, false, r"C:\Users\Demo\AppData\Local\Temp"),
            change(
                "clip\u{202e}4pm.exe",
                true,
                "C:\\Downloads\\clip\u{202e}4pm.exe",
            ),
            change("", false, "C:\\Downloads\\a\u{2066}b"),
            change("", false, "C:\\Downloads\\a\u{fffd}b"),
        ]);
        // These names look the same after display filtering. They must
        // still open their own histories when selected.
        assert_eq!(rows[3].detail, rows[4].detail);
        assert_eq!(rows[3].lookup_path.as_str(), "C:\\Downloads\\a\u{2066}b");
        assert_eq!(rows[4].lookup_path.as_str(), "C:\\Downloads\\a\u{fffd}b");
        let shown: Vec<_> = rows
            .iter()
            .map(|r| (r.label.as_str(), r.detail.as_str()))
            .collect();
        let translated = t(key);
        assert_eq!(
            shown,
            [
                (key, r"C:\Steam\steamapps\common\Game"),
                (translated.as_str(), r"C:\Users\Demo\AppData\Local\Temp"),
                ("clip\u{fffd}4pm.exe", "C:\\Downloads\\clip\u{fffd}4pm.exe"),
                ("C:\\Downloads\\a\u{fffd}b", "C:\\Downloads\\a\u{fffd}b"),
                ("C:\\Downloads\\a\u{fffd}b", "C:\\Downloads\\a\u{fffd}b"),
            ]
        );
    }

    #[test]
    fn the_type_of_the_main_drive_is_the_first_tab() {
        let now = crate::Core::now();
        let drive = |label: &str, kind: Kind, age: u64| {
            let mut device = crate::Core::health::demo(now - age).remove(0);
            device.id = label.into();
            device.label = format!("{label}   ·   Drive");
            device.kind = kind;
            device
        };
        let tabs = |devices: &[Device], main: char| -> Vec<(Kind, Vec<String>)> {
            let shelves = shelves(devices, main).into_iter();
            let names = |drives: Vec<usize>| drives.into_iter().map(|i| devices[i].id.clone());
            shelves
                .map(|(kind, all)| (kind, names(all).collect()))
                .collect()
        };
        let own = |names: &[&str]| {
            names
                .iter()
                .map(|&name| name.to_owned())
                .collect::<Vec<_>>()
        };
        let mut devices = vec![
            drive("D:", Kind::Disk, 0),
            drive("B: E:", Kind::Solid, 0),
            drive("C: F:", Kind::Solid, 0),
            drive("G:", Kind::Disk, 0),
        ];
        // The main drive is an SSD, or a hard disk.
        let solid = (Kind::Solid, own(&["C: F:", "B: E:"]));
        assert_eq!(
            tabs(&devices, 'C'),
            [solid, (Kind::Disk, own(&["D:", "G:"]))]
        );
        let disk = (Kind::Disk, own(&["G:", "D:"]));
        assert_eq!(
            tabs(&devices, 'G'),
            [disk, (Kind::Solid, own(&["B: E:", "C: F:"]))]
        );
        // Nothing chosen yet means the main drive. A choice is kept wherever
        // the drive ends up.
        let shown = |devices: &[Device], key: &str| place(&shelves(devices, 'G'), devices, key);
        assert_eq!(shown(&devices, ""), (0, 0));
        assert_eq!(shown(&devices, "D:"), (0, 1));
        assert_eq!(shown(&devices, "C: F:"), (1, 1));
        // Windows can't always tell.
        devices[0].kind = Kind::Unknown;
        let kinds = |devices: &[Device]| -> Vec<Kind> {
            tabs(devices, 'C')
                .into_iter()
                .map(|(kind, _)| kind)
                .collect()
        };
        assert_eq!(kinds(&devices), [Kind::Solid, Kind::Disk, Kind::Unknown]);
        // Without other drives, there is one kind, and no tab for a drive that
        // was unplugged before the last reading.
        let old = [drive("C:", Kind::Disk, 0), drive("H:", Kind::Solid, 3600)];
        assert_eq!(kinds(&old), [Kind::Disk]);
        assert_eq!(place(&shelves(&old, 'C'), &old, "H:"), (0, 0));
        assert!(shelves(&[], 'C').is_empty());
    }

    #[test]
    fn a_later_reading_is_only_asked_for_if_there_is_one() {
        let later = nothing_changed(2, 0);
        assert!(later.starts_with("Choose a later reading"));
        assert_eq!(nothing_changed(9, 0), later);
        assert!(nothing_changed(1, 0).starts_with("Run a scan"));
        assert!(nothing_changed(9, 4).starts_with("No matching"));
    }

    #[test]
    fn playback_visits_every_visible_bar_including_short_lived_extremes() {
        for n in [2, 32, 33, 100, 3072] {
            let last = n - 1;
            let bars = sampling(n, 0, 1, 2.min(last));
            let mut cursor = 0;
            for &expected in &bars[1..] {
                let shown = sampling(n, cursor, 1, 2.min(last));
                cursor = next_bar(cursor, last, shown.into_iter());
                assert_eq!(cursor, expected);
            }
            assert_eq!(cursor, last);
        }
        assert_eq!(next_bar(9, 4, std::iter::empty()), 4);
    }

    #[test]
    fn sampling_preserves_endpoints_and_selected_reading() {
        for n in [1, 2, 31, 32, 33, 100, 3072] {
            for cursor in 0..n {
                let v = sampling(n, cursor, n / 3, n / 2);
                assert!(v.contains(&(n / 3)) && v.contains(&(n / 2)));
                assert!(v.len() <= BARS && v.contains(&cursor));
                assert_eq!(v[0], 0);
                assert_eq!(v[v.len() - 1], n - 1);
                assert!(v.windows(2).all(|p| p[0] < p[1]));
            }
        }
    }
    #[test]
    fn rewind_scales_changes_instead_of_absolute_capacity() {
        let unit = 1_u64 << 20;
        let first = 350 * 1024 * unit;
        let scale = ChangeScale::new([first, first, first - 2048 * unit, first - 1740 * unit]);
        let grid = scale.grid();
        assert_eq!(grid.level(scale.delta(first)), 0.);
        assert!(grid.level(scale.delta(first - 1740 * unit)) > 0.6);
        assert!(
            grid.level(scale.delta(first - 2048 * unit))
                > grid.level(scale.delta(first - 1740 * unit))
        );
        let scale = ChangeScale::new([u64::MAX - 3, u64::MAX - 4, u64::MAX]);
        assert_eq!(scale.grid().level(scale.delta(u64::MAX - 4)), 0.2);
        assert_eq!(scale.grid().level(scale.delta(u64::MAX)), 0.6);
    }

    #[test]
    fn rewind_has_one_bottom_origin_and_equal_grid_steps_for_both_directions() {
        let gib = 1_u64 << 30;
        let a = 77 * gib / 2;
        let chart = ChangeScale::new([a, 14 * gib, 63 * gib]);
        let grid = chart.grid();
        assert_eq!(
            grid.labels(),
            ["0", "5 GiB", "10 GiB", "15 GiB", "20 GiB", "25 GiB"].map(SharedString::from)
        );
        assert_eq!(grid.level(chart.delta(14 * gib)), 0.98);
        assert_eq!(grid.level(chart.delta(63 * gib)), 0.98);
        assert_eq!(grid.level(chart.delta(a)), 0.);
        for n in [1, 47, 4095, 8388608, u64::MAX] {
            let grid = ChangeScale::new([n, 0]).grid();
            assert!((0.2..=1.).contains(&grid.level(-i128::from(n))));
            assert!(grid.interval * grid.unit * 5 >= u128::from(n));
        }
    }

    #[test]
    fn rewind_shows_no_invented_growth_and_keeps_rare_extremes() {
        for values in [vec![], vec![0], vec![24, 24, 24]] {
            let scale = ChangeScale::new(values);
            let grid = scale.grid();
            assert_eq!(grid.level(scale.delta(scale.baseline)), 0.);
            assert_eq!(grid.labels()[0], "0");
            assert!(grid.labels()[1..].iter().all(|s| s.is_empty()));
        }
        let mut readings = vec![100; 3072];
        readings[1] = 0;
        readings[2] = 300;
        let scale = ChangeScale::new(readings);
        let shown = sampling(3072, 3, scale.trough, scale.peak);
        assert_eq!(&shown[..4], &[0, 1, 2, 3]);
        assert_eq!(shown.last(), Some(&3071));
    }

    #[test]
    fn percentages_never_exceed_whole_and_empty_is_unknown() {
        assert_eq!(scale(9, 4), 1.);
        assert_eq!(scale(0, 0), 0.);
        assert_eq!(scale(1, 2), 0.5);
        assert_eq!(signed(-1024), "−1.0 KiB");
    }
}
