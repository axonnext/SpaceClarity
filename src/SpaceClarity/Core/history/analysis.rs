use super::{DAY, History, Point, Reading, literal_label, volume};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct Delta {
    pub label: String,
    /// The label is a name found on disk, never interface text.
    pub literal: bool,
    pub path: String,
    pub delta: i128,
    pub recurring: bool,
    pub sudden: bool,
    pub scope: String,
}

#[derive(Debug, Clone)]
pub struct Regrowth {
    pub label: String,
    pub literal: bool,
    pub path: String,
    pub at: u64,
    pub measured: u64,
    pub cleared: u64,
    pub returned: u64,
}

#[derive(Debug, Clone)]
pub struct Forecast {
    pub rate: f64,
    pub days_left: Option<f64>,
    pub confidence: String,
    pub low: f64,
    pub high: f64,
    pub samples: usize,
    pub span_days: f64,
}

impl History {
    /// Look back from the latest actual observation. Never manufacture a reading
    /// for today when the computer has been off or collection was paused.
    pub fn points(&self, days: u32) -> Vec<Point> {
        self.series(&self.selected, days).cloned().collect()
    }

    /// Home must not change the drive selected in Insights.
    pub fn system_free_space(&self, days: u32) -> impl Iterator<Item = u64> + '_ {
        self.series(&self.system, days).map(|point| point.free)
    }

    fn series<'a>(&'a self, drive: &'a str, days: u32) -> impl Iterator<Item = &'a Point> + 'a {
        let latest = self
            .data
            .points
            .iter()
            .rev()
            .find(|p| p.drive == drive)
            .map_or(0, |p| p.at);
        let since = if days == 0 {
            0
        } else {
            latest.saturating_sub(u64::from(days) * DAY)
        };
        self.data
            .points
            .iter()
            .filter(move |p| p.drive == drive && p.at >= since)
    }

    /// The last twenty matching observations for an expanded location. Keep map
    /// totals separate from cleaner eligibility even if both use the same path.
    pub fn trail(&self, path: &str, scope: &str, start: u64, end: u64) -> Vec<(u64, u64)> {
        let mapped = match scope {
            "Map" => true,
            "Scan" => false,
            _ => return Vec::new(),
        };
        if start > end || !volume(path).eq_ignore_ascii_case(&self.selected) {
            return Vec::new();
        }
        let key = path.to_lowercase();
        let mut series = Vec::with_capacity(20);
        for reading in self.data.readings.iter().rev() {
            if reading.at < start {
                break;
            }
            if reading.at <= end
                && reading.mapped == mapped
                && reading.path.to_lowercase() == key
                && series.last().is_none_or(|&(at, _)| at != reading.at)
            {
                series.push((reading.at, reading.bytes));
                if series.len() == 20 {
                    break;
                }
            }
        }
        series.reverse();
        series
    }

    /// Compare only actual matched observations inside the interval. An absent
    /// finding can mean a changed rule, inaccessible folder or missed threshold.
    /// The drive delta comes from capacity samples, never from adding these rows.
    pub fn changes(&self, start: u64, end: u64) -> Vec<Delta> {
        if start >= end {
            return Vec::new();
        }
        let mut groups: BTreeMap<(bool, String), Vec<&Reading>> = BTreeMap::new();
        for r in &self.data.readings {
            if (start..=end).contains(&r.at) && volume(&r.path).eq_ignore_ascii_case(&self.selected)
            {
                let rows = groups.entry((r.mapped, r.path.to_lowercase())).or_default();
                // A scan and a second scan can finish in the same second.
                // The drive chart and the expanded trail use the last sample
                // at that time. Use that same sample for changes and spikes.
                if let Some(last) = rows.last_mut()
                    && last.at == r.at
                {
                    *last = r;
                } else {
                    rows.push(r);
                }
            }
        }
        let mut changes = Vec::new();
        for ((mapped, _), rows) in groups {
            let first = rows[0];
            let last = rows[rows.len() - 1];
            if first.at >= last.at || first.bytes == last.bytes {
                continue;
            }
            let mut growth_days = std::collections::BTreeSet::new();
            let mut sudden = false;
            for pair in rows.windows(2) {
                let growth = pair[1].bytes.saturating_sub(pair[0].bytes);
                if growth > 0 && pair[0].at < pair[1].at {
                    growth_days.insert(pair[1].at / DAY);
                    // A one-off large jump on a short interval. A month of
                    // gradual growth with missing samples is not a sudden spike.
                    sudden |= pair[1].at - pair[0].at <= DAY * 2
                        && growth >= 1 << 30
                        && growth >= pair[0].bytes / 4;
                }
            }
            let delta = i128::from(last.bytes) - i128::from(first.bytes);
            changes.push(Delta {
                label: last.label.clone(),
                literal: literal_label(last.literal, &last.label, &last.path),
                path: last.path.clone(),
                delta,
                recurring: delta > 0 && growth_days.len() >= 3,
                sudden: sudden && delta > 0,
                scope: if mapped { "Map" } else { "Scan" }.to_owned(),
            });
        }
        changes.sort_by_key(|r| std::cmp::Reverse(r.delta.abs()));
        changes
    }

    pub fn drivers(&self, days: u32) -> Vec<Delta> {
        let points = self.points(days);
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return Vec::new();
        };
        self.changes(first.at, last.at)
            .into_iter()
            .filter(|r| r.delta > 0)
            .collect()
    }

    pub fn regrowth(&self) -> Vec<Regrowth> {
        let mut latest = BTreeMap::new();
        for item in &self.data.readings {
            if !item.mapped && volume(&item.path).eq_ignore_ascii_case(&self.selected) {
                latest.insert(item.path.to_lowercase(), item);
            }
        }
        let mut results = Vec::new();
        for r in &self.data.receipts {
            if !volume(&r.path).eq_ignore_ascii_case(&self.selected) {
                continue;
            }
            let observed = latest
                .get(&r.path.to_lowercase())
                .filter(|item| item.at > r.at);
            results.push(Regrowth {
                label: r.label.clone(),
                literal: literal_label(r.literal, &r.label, &r.path),
                path: r.path.clone(),
                at: r.at,
                cleared: r.cleared,
                measured: observed.map_or(0, |item| item.at),
                returned: observed.map_or(0, |item| item.bytes.saturating_sub(r.remaining)),
            });
        }
        results.sort_by_key(|r| std::cmp::Reverse((r.returned, r.at, r.cleared)));
        results
    }

    pub fn forecast(&self, days: u32) -> Option<Forecast> {
        self.forecast_for(&self.selected, days)
    }

    /// Only a recent, reliably increasing system-drive trend can trigger an
    /// early alert. The user's selected chart drive never changes this value.
    pub fn system_warning_rate(&self, at: u64) -> Option<u64> {
        let latest = self
            .data
            .points
            .iter()
            .rev()
            .find(|p| p.drive == self.system)?;
        if at.checked_sub(latest.at)? > DAY {
            return None;
        }
        let f = self.forecast_for(&self.system, 30)?;
        if f.low <= 0.0 || !matches!(f.confidence.as_str(), "High" | "Moderate") {
            return None;
        }
        let bytes = f.rate.round() as u64;
        (bytes > 0).then_some(bytes)
    }

    fn forecast_for(&self, drive: &str, days: u32) -> Option<Forecast> {
        // An explicit scan burst should not outweigh months of normal use.
        // Fit against the final observed value for each UTC day.
        let mut daily = BTreeMap::new();
        for p in self.series(drive, days) {
            daily.insert(p.at / DAY, p);
        }
        let daily: Vec<_> = daily.into_values().collect();
        let last = daily.last()?;
        let start = daily.first()?.at;
        let samples = daily.len();
        let span_days = (last.at - start) as f64 / DAY as f64;
        if samples < 3 || span_days < 1.0 {
            return None;
        }
        let n = samples as f64;
        let x = |p: &Point| (p.at - start) as f64 / DAY as f64;
        let y = |p: &Point| (i128::from(last.free) - i128::from(p.free)) as f64;
        let mx = daily.iter().map(|p| x(p)).sum::<f64>() / n;
        let my = daily.iter().map(|p| y(p)).sum::<f64>() / n;
        let variance = daily.iter().map(|p| (x(p) - mx).powi(2)).sum::<f64>();
        if variance <= 0.0 {
            return None;
        }
        let rate = daily.iter().map(|p| (x(p) - mx) * (y(p) - my)).sum::<f64>() / variance;
        let sse = daily
            .iter()
            .map(|p| (y(p) - my - rate * (x(p) - mx)).powi(2))
            .sum::<f64>();
        let error = (sse / (n - 2.0) / variance).sqrt();
        // Two-sided approximate 95% slope interval with conservative Student t
        // critical values for sparse observations. This is a trend, not a
        // statistical guarantee about future downloads or future cleanups.
        let critical = match samples - 2 {
            1 => 12.707,
            2 => 4.303,
            3 => 3.183,
            4 => 2.777,
            5 => 2.571,
            6 => 2.447,
            7..=9 => 2.365,
            10..=14 => 2.229,
            15..=19 => 2.132,
            20..=29 => 2.087,
            30..=59 => 2.043,
            60..=119 => 2.001,
            _ => 1.981,
        };
        let radius = critical * error;
        let (low, high) = (rate - radius, rate + radius);
        let confidence = if samples >= 14
            && span_days >= 13.0
            && radius < 0.3 * rate.abs()
            && n >= span_days * 0.6
        {
            "High"
        } else if samples >= 5 && radius < rate.abs() && n >= span_days * 0.25 {
            "Moderate"
        } else {
            "Low"
        };
        let days_left = if last.free == 0 {
            Some(0.)
        } else if rate > 0. {
            Some(last.free as f64 / rate)
        } else {
            None
        };
        Some(Forecast {
            rate,
            days_left,
            confidence: confidence.to_owned(),
            low,
            high,
            samples,
            span_days,
        })
    }
}
