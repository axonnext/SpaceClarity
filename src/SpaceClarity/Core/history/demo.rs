use super::{DAY, Journal, Reading, Recovery};

/// Entirely synthetic, including the opening values and post-cleanup baselines.
/// Use the same fictional locations and current drive readings as the scanner.
pub(super) fn sample(now: u64) -> Journal {
    let mut data = Journal {
        days: 365,
        ..Default::default()
    };
    let findings = crate::Core::demo::findings();
    let gib = 1u64 << 30;
    let mib = 1u64 << 20;
    let cleanup = now.saturating_sub(8 * DAY);
    for (item, cleared) in
        findings
            .iter()
            .take(5)
            .zip([4 * gib, 2 * gib, 800 * mib, 3 * gib, 2800 * mib])
    {
        let mut receipt = Recovery::new(item, item.bytes);
        receipt.at = cleanup;
        receipt.cleared = cleared;
        receipt.remaining = 0;
        data.receipts.push(receipt);
    }
    for day in (0..=365u64).rev() {
        let at = now.saturating_sub(day * DAY);
        // Use a quieter historical trend with a recent game update and a
        // visible cleanup. Last values agree with the Home screen.
        let noise = (day * 47 % 11) * 62 * mib;
        let growth = day.min(30) * 880 * mib
            + day.saturating_sub(30) * 260 * mib
            + noise
            + if day >= 4 { 8 * gib } else { 0 }
            - if day > 8 { 9 * gib } else { 0 };
        data.observe_drive(at, "C:", 1, 14 * gib + growth, 256 * gib);
        data.observe_drive(at, "D:", 2, 212 * gib + day * 560 * mib + noise, 960 * gib);
        if day > 90 && day != 365 && day % 7 != 0 {
            continue;
        }
        for (label, path, bytes) in [
            (
                "Users",
                r"C:\Users",
                105_000_000_000u64
                    .saturating_sub(day.min(30) * 600 * mib + day.saturating_sub(30) * 140 * mib),
            ),
            (
                "Windows",
                r"C:\Windows",
                39_000_000_000u64.saturating_sub(day * 36 * mib),
            ),
            (
                "Games",
                r"C:\Games",
                24_000_000_000 - if day >= 4 { 8 * gib } else { 0 },
            ),
            (
                "Program Files",
                r"C:\Program Files",
                52_000_000_000 - day * 75 * mib,
            ),
            (
                "Steam library",
                r"D:\SteamLibrary",
                487_000_000_000 - day * 420 * mib,
            ),
            ("Footage", r"D:\Footage", 231_000_000_000 - day * 140 * mib),
        ] {
            // Fictional names, some of them friendlier than a folder's own.
            data.readings.push(Reading {
                at,
                path: path.into(),
                label: label.into(),
                bytes,
                mapped: true,
                literal: false,
            });
        }
        for (i, item) in findings.iter().take(5).enumerate() {
            let bytes = if day <= 8 {
                item.bytes * (8 - day) / 8
            } else {
                data.receipts[i]
                    .cleared
                    .saturating_sub(((day - 9) % 30) * 6 * mib)
            };
            data.readings.push(Reading {
                at,
                path: item.rule.path.to_string_lossy().into_owned(),
                label: item.rule.label.clone(),
                bytes,
                mapped: false,
                literal: item.rule.literal_label(),
            });
        }
    }
    data.prune(now);
    data
}
