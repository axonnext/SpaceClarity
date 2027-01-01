//! Terminal cleanup always starts with a new inventory. No paths or saved
//! reports are accepted as instructions, even when confirmation is explicit.
use super::{
    catalog::{self, Action},
    demo,
    engine::{self, Finding, progress::Progress},
    format_bytes,
    spacemap::safe_display,
    storage,
};
use std::{
    ffi::OsString,
    io::{self, IsTerminal, Write},
    sync::{Arc, atomic::AtomicBool},
};

pub(crate) const GAPS: &str =
    "Some folders could not be checked. Review Project Folders and Your Rules in Settings.";
const USAGE: &str =
    "Use --clean --preview [--category NAME] [--demo], or --clean --apply --category NAME [--yes].";
#[derive(Clone, Debug, PartialEq)]
struct Options {
    apply: bool,
    demo: bool,
    yes: bool,
    group: String,
}
impl Options {
    fn parse(args: &[OsString]) -> Result<Self, String> {
        let mut args = args.iter().map(|s| s.to_str().unwrap_or(""));
        let (mut mode, mut group, mut demo, mut yes) = (None, None, false, false);
        while let Some(a) = args.next() {
            match a {
                "--apply" | "--preview" | "--dry-run" if mode.is_none() => {
                    mode = Some(a == "--apply")
                }
                "--demo" if !demo => demo = true,
                "--yes" if !yes => yes = true,
                "--category" if group.is_none() => {
                    group = args
                        .next()
                        .filter(|s| {
                            matches!(
                                *s,
                                "safe"
                                    | "temporary"
                                    | "applications"
                                    | "browsers"
                                    | "shaders"
                                    | "crashes"
                                    | "projects"
                                    | "developers"
                                    | "models"
                                    | "rules"
                            )
                        })
                        .ok_or(USAGE)
                        .map(Some)?
                }
                _ => return Err(USAGE.into()),
            }
        }
        let apply = mode.ok_or(USAGE)?;
        if (apply && (demo || group.is_none())) || (yes && !apply) {
            return Err(USAGE.into());
        }
        let group = group.unwrap_or("safe").to_owned();
        if yes
            && matches!(
                group.as_str(),
                "models" | "rules" | "projects" | "developers"
            )
        {
            return Err("This category requires interactive confirmation. Leave out --yes.".into());
        }
        Ok(Self {
            apply,
            demo,
            yes,
            group,
        })
    }
    fn accepts(&self, f: &Finding) -> bool {
        let r = &f.rule;
        if !matches!(r.action, Action::Tree | Action::Cache | Action::OwnFiles)
            || f.readonly_files() > 0
            || r.running
        {
            return false;
        }
        let name = match r.group.as_str() {
            "Temporary" => "temporary",
            "Browsers" => "browsers",
            "Applications" => "applications",
            "Crash reports" => "crashes",
            "Shader caches" => "shaders",
            catalog::PROJECTS => "projects",
            catalog::DEVELOPERS => "developers",
            catalog::CUSTOM => "rules",
            catalog::MODELS => "models",
            _ => return false,
        };
        if r.auto_selectable() {
            self.group == "safe" || name == self.group
        } else {
            name == self.group && matches!(name, "projects" | "developers" | "rules" | "models")
        }
    }
}

/// What to ask before a cleanup, and what has to be typed for it.
fn confirmation(deleted: u64, recycled: u64) -> (&'static str, String) {
    match (deleted, recycled) {
        (0, _) => (
            "Move the listed files to the Recycle Bin?",
            format!("RECYCLE {recycled}"),
        ),
        (_, 0) => (
            "Permanently delete the listed files?",
            format!("DELETE {deleted}"),
        ),
        _ => (
            "Permanently delete the listed files, except those for the Recycle Bin?",
            format!("DELETE {}", deleted.saturating_add(recycled)),
        ),
    }
}

fn file_count(n: u64) -> String {
    format!("{n} {}", if n == 1 { "file" } else { "files" })
}

pub(crate) fn clean(args: &[OsString]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let stop = Arc::new(AtomicBool::new(false));
    let mut scope = catalog::ScanScope::default();
    let mut rows = if options.demo {
        demo::findings()
    } else {
        if !cfg!(windows) {
            return Err("A live cleanup requires Windows.".into());
        }
        scope = storage::report_scope().map_err(|e| e.to_string())?;
        let scan = engine::scan(&stop, &scope);
        if scan.status != engine::ScanStatus::Complete {
            return Err("Scan incomplete. No files were removed.".into());
        }
        if !scan.gaps.is_empty() {
            eprintln!("{GAPS}");
        }
        scan.findings
    };
    rows.retain(|f| options.accepts(f));
    let sum = |bin: bool| {
        rows.iter()
            .filter(|f| f.rule.action.recycles(false) == bin)
            .map(|f| f.files)
            .fold(0u64, u64::saturating_add)
    };
    let (deleted, recycled) = (sum(false), sum(true));
    let count = deleted.saturating_add(recycled);
    let bytes = rows.iter().map(|f| f.bytes).fold(0u64, u64::saturating_add);
    println!(
        "{}Cleanup preview — {}",
        if options.demo { "Demo · " } else { "" },
        options.group
    );
    for f in &rows {
        println!(
            "{}  ·  {}  ·  {}  ·  {}{}",
            format_bytes(f.bytes),
            file_count(f.files),
            f.rule.display_label(),
            safe_display(&f.rule.path.to_string_lossy()),
            if f.rule.action.recycles(false) {
                "  ·  Recycle Bin"
            } else {
                ""
            }
        );
    }
    println!(
        "{} in {} {} · {}",
        file_count(count),
        rows.len(),
        if rows.len() == 1 {
            "location"
        } else {
            "locations"
        },
        format_bytes(bytes)
    );
    if !options.apply || rows.is_empty() {
        println!("No files were removed.");
        return Ok(());
    }
    if !options.yes {
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return Err(
                "Open an interactive terminal to confirm cleanup. No files were removed.".into(),
            );
        }
        let (question, phrase) = confirmation(deleted, recycled);
        print!("{question} Type {phrase} to continue. ");
        io::stdout().flush().map_err(|e| e.to_string())?;
        let mut reply = String::new();
        io::stdin()
            .read_line(&mut reply)
            .map_err(|e| e.to_string())?;
        if reply.trim() != phrase {
            return Err("Cancelled. No files were removed.".into());
        }
    }
    let current = storage::report_scope().map_err(|e| e.to_string())?;
    if current != scope {
        return Err("Settings changed. Run the preview again.".into());
    }
    let result = engine::clean_with_progress(
        &rows,
        false,
        &stop,
        &Progress::default(),
        false,
        |_| false,
        &current,
    );
    println!(
        "Removed {} · {} · Moved to the Recycle Bin {} · Skipped {}",
        file_count(result.permanently_removed_files()),
        format_bytes(result.bytes),
        result.recycled_files,
        result.skipped
    );
    for msg in &result.messages {
        println!("{}", safe_display(msg));
    }
    let logged = storage::receipts::record(&result, true);
    let counted = storage::add_removed(result.bytes);
    if let Err(e) = logged {
        return Err(format!(
            "Cleanup finished but its history could not be saved. {e}"
        ));
    }
    if let Err(e) = counted {
        return Err(format!(
            "Cleanup finished but its total could not be saved. {e}"
        ));
    }
    if result.skipped != 0 {
        return Err("Some files were skipped. Review a new scan.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn parse(s: &str) -> Result<Options, String> {
        Options::parse(&s.split_whitespace().map(OsString::from).collect::<Vec<_>>())
    }
    #[test]
    fn never_infers_permission_from_paths_flags_or_demo() {
        for args in [
            "",
            "--yes",
            "--apply",
            "--apply --demo --category safe",
            "--preview --apply",
            "--dry-run --yes",
            "--preview --category C:/",
            "--preview --category",
            "--apply --category rules --yes",
            "--apply --category models --yes",
            "--apply --category safe report.axn2",
            "--apply --category safe --category safe",
        ] {
            assert!(parse(args).is_err(), "{args}");
        }
        assert!(parse("--apply --category safe --yes").unwrap().apply);
        assert!(!parse("--dry-run").unwrap().apply);
    }
    #[test]
    fn the_question_says_what_happens_to_files_for_the_recycle_bin() {
        assert_eq!(confirmation(3, 0).1, "DELETE 3");
        assert_eq!(confirmation(0, 4).1, "RECYCLE 4");
        let (question, phrase) = confirmation(3, 4);
        assert_eq!(phrase, "DELETE 7");
        assert!(question.starts_with("Permanently") && question.contains("Recycle Bin"));
        assert!(!confirmation(0, 4).0.contains("elete"));
        assert!(!confirmation(3, 0).0.contains("Recycle"));
    }
    #[test]
    fn terminal_filters_skip_managed_locations_and_require_explicit_manual_groups() {
        let rows = demo::findings();
        let opts = parse("--preview").unwrap();
        let safe: Vec<_> = rows.iter().filter(|f| opts.accepts(f)).collect();
        assert!(!safe.is_empty() && safe.iter().all(|f| f.rule.auto_selectable()));
        for group in ["projects", "developers", "rules", "models"] {
            let opts = parse(&format!("--preview --demo --category {group}")).unwrap();
            let selected: Vec<_> = rows.iter().filter(|f| opts.accepts(f)).collect();
            assert_eq!(selected.len(), 1);
            assert!(selected[0].rule.requires_review());
        }
    }
}
