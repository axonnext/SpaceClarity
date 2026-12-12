//! Automatic saves have their own budget. Reaching it never deletes a baseline
//! or prevents an explicit save. Older releases did not mark automatic files.
use super::*;

const BYTE_LIMIT: u64 = 1024 * 1024 * 1024;
const FULL: &str = "Automatic report limit reached. Remove old automatic reports or save manually.";

pub(super) fn publish(dir: &Path, stem: &str, encoded: &str) -> io::Result<PathBuf> {
    // Do not hold the preferences lock while writing a potentially large file.
    let serial = dir.join("Auto-Reports");
    settings_transaction(&serial, || {
        // An unreadable settings file leaves the session on the default limit.
        // Use the same limit, so a settings error never stops automatic saves.
        let count = settings_from(dir)
            .map_or(Settings::default().automatic_report_limit, |settings| {
                settings.automatic_report_limit
            });
        check_budget(dir, count, encoded.len() as u64)?;
        publish_encoded(dir, stem, encoded)
    })
}

fn check_budget(dir: &Path, mut remaining: u32, mut bytes: u64) -> io::Result<()> {
    let guards = storage_parents(dir)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !name.starts_with("Auto-")
            || !name.ends_with(".axn2")
            || report_sort_key(Path::new(name)).is_none()
        {
            continue;
        }
        let meta = entry.metadata()?;
        if regular_document(&meta) {
            remaining = remaining.saturating_sub(1);
            bytes = bytes.saturating_add(meta.len());
            if remaining == 0 || bytes > BYTE_LIMIT {
                break;
            }
        }
    }
    revalidate_read_directories(&guards)?;
    if remaining == 0 || bytes > BYTE_LIMIT {
        return Err(io::Error::other(FULL));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_limit_pauses_only_automatic_writes_and_keeps_existing_copies() {
        let tmp = super::super::tests::Fixture::new();
        let dir = &tmp.0;
        let mut s = Settings {
            automatic_report_limit: 1,
            ..Default::default()
        };
        write_settings_in(dir, &s).unwrap();
        let stem = "Auto-Cleanup-Scan-0-Findings-2026-12-11_07-00-00-0700";
        let first = publish(dir, stem, "original").unwrap();
        assert_eq!(
            publish(dir, stem, "replacement").unwrap_err().to_string(),
            FULL
        );
        let manual = publish_encoded(dir, stem.strip_prefix("Auto-").unwrap(), "manual").unwrap();
        assert_eq!(fs::read_to_string(&first).unwrap(), "original");
        assert_eq!(fs::read_to_string(manual).unwrap(), "manual");
        s.automatic_report_limit = 2;
        write_settings_in(dir, &s).unwrap();
        assert!(publish(dir, stem, "second").is_ok());
        assert_eq!(fs::read_to_string(first).unwrap(), "original");
    }

    #[test]
    fn unreadable_settings_use_the_default_limit_and_still_save() {
        let tmp = super::super::tests::Fixture::new();
        let dir = &tmp.0;
        fs::write(dir.join("settings.axn2"), "damaged").unwrap();
        assert!(settings_from(dir).is_err());
        let limit = Settings::default().automatic_report_limit;
        for n in 1..limit {
            let name = format!(
                "Auto-Disk-Atlas-C-4-Files-2026-12-11_00-{:02}-{:02}+0000.axn2",
                n / 60,
                n % 60
            );
            fs::write(dir.join(name), "old").unwrap();
        }
        let stem = "Auto-Cleanup-Scan-0-Findings-2026-12-11_08-00-00-0700";
        let saved = publish(dir, stem, "kept").unwrap();
        assert_eq!(fs::read_to_string(saved).unwrap(), "kept");
        assert_eq!(publish(dir, stem, "over").unwrap_err().to_string(), FULL);
    }

    #[test]
    fn byte_limit_counts_pending_save_but_excludes_unrelated_names() {
        let tmp = super::super::tests::Fixture::new();
        let dir = &tmp.0;
        fs::write(dir.join("Auto-notes.axn2"), "unrelated").unwrap();
        fs::write(
            dir.join("Disk-Atlas-C-4-Files-2026-12-11_00-00-00+0000.axn2"),
            "old",
        )
        .unwrap();
        assert!(check_budget(dir, 10, BYTE_LIMIT).is_ok());
        fs::write(
            dir.join("Auto-Disk-Atlas-C-4-Files-2026-12-11_00-00-00+0000.axn2"),
            "1234",
        )
        .unwrap();
        assert!(check_budget(dir, 10, BYTE_LIMIT - 4).is_ok());
        assert_eq!(
            check_budget(dir, 10, BYTE_LIMIT - 3)
                .unwrap_err()
                .to_string(),
            FULL
        );
        assert!(check_budget(dir, 10, u64::MAX).is_err());
    }
}
