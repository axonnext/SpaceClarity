use super::{Report, ReportRow, Tab, t};
use crate::Core::{
    catalog::{display_label, literal_group},
    format_bytes,
    spacemap::safe_display,
    storage::Change,
    threads,
};
use slint::{ModelExt, ModelRc, VecModel};
use std::sync::Arc;

pub(super) fn number(value: u128) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i != 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(super) fn total_bytes(value: u128) -> String {
    match u64::try_from(value) {
        Ok(bytes) => format_bytes(bytes),
        Err(_) => format!("{:.1} EiB", value as f64 / (1u64 << 60) as f64),
    }
}

pub(super) fn leaf(path: &str) -> &str {
    path.trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .filter(|p| !p.is_empty())
        .unwrap_or(path)
}

/// Rows searched by one thread at a time. A shorter list is searched at once.
const BATCH: usize = 4096;

/// The positions of the rows that match, in the order of the list.
fn matching<T: Sync>(rows: &[T], matches: impl Fn(&T) -> bool + Sync) -> Vec<usize> {
    let mut found = Vec::new();
    let mut start = 0;
    let Ok(()) = threads::batches(
        rows,
        BATCH,
        |rows| {
            let kept = rows.iter().enumerate().filter(|(_, row)| matches(row));
            (rows.len(), kept.map(|(i, _)| i).collect::<Vec<_>>())
        },
        |(count, kept)| {
            found.extend(kept.into_iter().map(|i| start + i));
            start += count;
            Ok::<_, std::convert::Infallible>(())
        },
    );
    found
}

pub(super) fn ordered(report: &Report, changes: &[Change], tab: Tab, query: &str) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    let matches = |s: &str| needle.is_empty() || s.to_lowercase().contains(&needle);
    match tab {
        Tab::Candidates => {
            let mut rows = matching(&report.findings, |r| {
                matches(&r.path) || matches(&label(&r.label, &r.group)) || matches(&t(&r.group))
            });
            threads::sort(&mut rows, |a, b| {
                let size = |i: usize| report.findings[i].bytes;
                size(*b).cmp(&size(*a)).then(a.cmp(b))
            });
            rows
        }
        Tab::Folders => {
            let Some(map) = &report.space_map else {
                return Vec::new();
            };
            let mut rows = matching(&map.folders, |r| matches(&r.path));
            threads::sort(&mut rows, |&a, &b| {
                let (first, second) = (&map.folders[a], &map.folders[b]);
                second
                    .bytes
                    .cmp(&first.bytes)
                    .then_with(|| first.path.cmp(&second.path))
                    .then(a.cmp(&b))
            });
            rows
        }
        Tab::Largest => {
            let Some(map) = &report.space_map else {
                return Vec::new();
            };
            let mut rows = matching(&map.largest, |r| matches(&r.path));
            threads::sort(&mut rows, |&a, &b| {
                map.largest[b].bytes.cmp(&map.largest[a].bytes).then(a.cmp(&b))
            });
            rows
        }
        Tab::Changes => matching(changes, |change| matches(&change.path)),
    }
}

// The Slint ListView asks only for visible rows. Keep indices into immutable source data
// so a whole-drive map does not need a second, fully formatted copy of every path.
pub(super) fn rows(
    report: Arc<Report>,
    changes: Arc<Vec<Change>>,
    tab: Tab,
    query: &str,
) -> ModelRc<ReportRow> {
    let indices = ordered(&report, &changes, tab, query);
    model(report, changes, tab, indices)
}

pub(super) fn model(
    report: Arc<Report>,
    changes: Arc<Vec<Change>>,
    tab: Tab,
    indices: Vec<usize>,
) -> ModelRc<ReportRow> {
    ModelRc::new(VecModel::from(indices).map(move |index| entry(&report, &changes, tab, index)))
}

// A saved name is shown as written, never as the interface text it may match.
fn label(label: &str, group: &str) -> String {
    if label.is_empty() {
        t("Unknown location")
    } else {
        display_label(label, literal_group(group))
    }
}

/// A report can come from anywhere. Directional and control characters in its
/// names and paths must not change the apparent order of the text.
pub(super) fn entry(report: &Report, changes: &[Change], tab: Tab, index: usize) -> ReportRow {
    let mut row = record(report, changes, tab, index);
    row.label = safe_display(&row.label).into();
    row.category = safe_display(&row.category).into();
    row.path = safe_display(&row.path).into();
    row
}

fn record(report: &Report, changes: &[Change], tab: Tab, index: usize) -> ReportRow {
    match tab {
        Tab::Candidates => {
            let item = &report.findings[index];
            ReportRow {
                label: label(&item.label, &item.group).into(),
                category: t(&item.group).into(),
                path: item.path.as_str().into(),
                files: number(item.files.into()).into(),
                size: format_bytes(item.bytes).into(),
                ..Default::default()
            }
        }
        Tab::Folders => {
            let folder = &report.space_map.as_ref().unwrap().folders[index];
            ReportRow {
                label: leaf(&folder.path).into(),
                path: folder.path.as_str().into(),
                files: number(folder.files.into()).into(),
                size: format_bytes(folder.bytes).into(),
                ..Default::default()
            }
        }
        Tab::Largest => {
            let file = &report.space_map.as_ref().unwrap().largest[index];
            ReportRow {
                label: leaf(&file.path).into(),
                path: file.path.as_str().into(),
                size: format_bytes(file.bytes).into(),
                ..Default::default()
            }
        }
        Tab::Changes => {
            let change = &changes[index];
            let sign = if change.delta < 0 { "−" } else { "+" };
            ReportRow {
                label: leaf(&change.path).into(),
                path: change.path.as_str().into(),
                size: format!("{sign}{}", total_bytes(change.delta.unsigned_abs())).into(),
                ..Default::default()
            }
        }
    }
}
