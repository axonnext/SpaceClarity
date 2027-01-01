//! Drive analysis, cleanup, storage and OS services. The caller supplies any UI decisions.
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) mod activity;
pub(crate) mod catalog;
pub(crate) mod cli;
pub(crate) mod costs;
pub(crate) mod demo;
pub(crate) mod document;
pub(crate) mod engine;
pub(crate) mod footprint;
pub(crate) mod health;
pub(crate) mod history;
pub(crate) mod localise;
pub(crate) mod planner;
pub(crate) mod platform;
pub(crate) mod spacemap;
pub(crate) mod storage;
pub(crate) mod system;
pub(crate) mod threads;

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// A whole number for display, with a comma before every three digits.
pub(crate) fn number(value: u128) -> String {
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

pub(crate) fn format_bytes(bytes: u64) -> String {
    let units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    // A value that rounds to 1024.0 is shown in the next unit, so a size
    // just under 1 MiB reads 1.0 MiB rather than 1024.0 KiB.
    while (size * 10.0).round() >= 10240.0 && unit + 1 < units.len() {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", units[unit])
    }
}
