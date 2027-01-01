// SPDX-License-Identifier: GPL-3.0-only
//! Exercise the public CLI with synthetic fixtures. No workstation scan or cleanup.
#[cfg(not(windows))]
use serde::Deserialize;
#[cfg(not(windows))]
use std::fs;
use std::{path::PathBuf, process::Command};

#[cfg(not(windows))]
struct TempDir(PathBuf);
#[cfg(not(windows))]
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(not(windows))]
#[derive(Deserialize)]
enum Envelope {
    #[serde(rename = "axondoc")]
    AxonDoc { document_type: String, data: Report },
}
#[cfg(not(windows))]
#[derive(Deserialize)]
struct Report {
    findings: Vec<Observation>,
}
#[cfg(not(windows))]
#[derive(Deserialize)]
struct Observation {
    bytes: u64,
}

#[test]
fn installed_cli_identifies_itself_and_reads_the_bundled_report() {
    let app = env!("CARGO_BIN_EXE_spaceclarity");
    let version = Command::new(app).arg("--version").output().unwrap();
    assert!(version.status.success(), "{version:?}");
    assert_eq!(
        String::from_utf8(version.stdout).unwrap().trim(),
        concat!("SpaceClarity ", env!("CARGO_PKG_VERSION"))
    );
    let sample = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("demo-sample_report.axn2");
    let opened = Command::new(app)
        .arg("--compare")
        .arg(&sample)
        .arg(&sample)
        .output()
        .unwrap();
    assert!(opened.status.success(), "{opened:?}");
}

// The Unix fixture exercises the installed layout with a private home and
// application directory. The Windows installer test provisions its real ACLs
// and runs the application under a separate standard account.
#[cfg(not(windows))]
#[test]
fn demo_report_enforces_write_policy_and_reopens_through_cli() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = TempDir(
        std::env::temp_dir().join(format!("spaceclarity-cli-{}-{nonce}", std::process::id())),
    );
    fs::create_dir(&root.0).unwrap();
    // Launch an isolated executable with a completely different working directory.
    let folder = root.0.join("Installed application");
    fs::create_dir(&folder).unwrap();
    let data = folder.join("Data");
    let app = folder.join("spaceclarity");
    fs::copy(env!("CARGO_BIN_EXE_spaceclarity"), &app).unwrap();
    let home = root.0.join("Test account");
    let desktop = home.join("Desktop");
    fs::create_dir_all(&desktop).unwrap();
    let launch = || {
        let mut command = Command::new(&app);
        command.env("HOME", &home);
        command
    };
    let name = "review with spaces.axn2";
    let output = launch()
        .arg("--scan-report")
        .current_dir(&root.0)
        .arg(name)
        .arg("--demo")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let dir = data.join("User");
    let report = dir.join(name);
    assert!(report.is_file());
    assert!(!root.0.join(name).exists());
    assert!(!desktop.join("spaceclarity").exists());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
    let outside = root.0.join("unauthorised.axn2");
    let reserved = dir.join("settings.axn2");
    let pending = dir.join("SeTTings.Provisional.axn2");
    let raw = fs::read_to_string(&report).unwrap();
    for path in [&outside, &reserved, &pending, &report] {
        assert!(
            !launch()
                .arg("--scan-report")
                .arg(path)
                .arg("--demo")
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    assert!(!outside.exists() && !reserved.exists() && !pending.exists());
    assert_eq!(raw, fs::read_to_string(&report).unwrap());
    assert!(raw.starts_with("axondoc{\n  document_type: \"spaceclarity/scan-report\"\n"));
    assert!(raw.contains("\n    findings: [\n      {\n        id: "));
    assert!(raw.contains("\n      folders: [\n        {\n          path: "));
    assert!(raw.lines().all(|line| line.len() < 256));
    let serde_axon::Value::Node(node) = serde_axon::from_str_value(&raw).unwrap() else {
        panic!("Expected axondoc");
    };
    let created = node
        .attributes
        .iter()
        .find(|(k, _)| k == "data")
        .unwrap()
        .1
        .get("created");
    assert!(matches!(
        created,
        Some(serde_axon::Value::Temporal(serde_axon::Temporal::DateTime(
            _
        )))
    ));
    let Envelope::AxonDoc {
        document_type,
        data,
    } = serde_axon::from_str(&raw).unwrap();
    assert_eq!(document_type, "spaceclarity/scan-report");
    assert!(
        data.findings
            .iter()
            .any(|item| item.bytes > u32::MAX.into())
    );
    assert!(
        launch()
            .arg("--compare")
            .arg(&report)
            .arg(&report)
            .status()
            .unwrap()
            .success()
    );
    let converted = dir.join("readable.txt");
    let export = || {
        launch()
            .arg("--export-text")
            .arg(&report)
            .arg("readable.txt")
            .current_dir(&root.0)
            .output()
            .unwrap()
    };
    assert!(export().status.success());
    let text = fs::read_to_string(&converted).unwrap();
    assert!(
        !text.contains("axondoc")
            && !text.contains("document_type")
            && text.contains("Archive.zip")
    );
    assert!(!export().status.success());
    assert_eq!(text, fs::read_to_string(&converted).unwrap());
    assert_eq!(raw, fs::read_to_string(&report).unwrap());
    assert!(
        launch()
            .args(["--scan-report", "scan.txt", "--demo"])
            .current_dir(&root.0)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        fs::read_to_string(dir.join("scan.txt"))
            .unwrap()
            .contains("Archive.zip")
    );
    for bad in [
        root.0.join("outside.txt"),
        dir.join("ThirdParty.txt"),
        dir.join("other.axn2"),
    ] {
        assert!(
            !launch()
                .arg("--export-text")
                .arg(&report)
                .arg(&bad)
                .output()
                .unwrap()
                .status
                .success()
        );
        assert!(!bad.exists());
    }
    assert!(!root.0.join("readable.txt").exists());
    let invalid = root.0.join("invalid report.axn2");
    let foreign = raw.replacen("spaceclarity/scan-report", "other/scan-report", 1);
    for text in [foreign.as_str(), raw.strip_prefix("axondoc").unwrap()] {
        fs::write(&invalid, text).unwrap();
        let comparison = launch()
            .arg("--compare")
            .arg(&invalid)
            .arg(&report)
            .output()
            .unwrap();
        assert!(!comparison.status.success(), "{comparison:?}");
        assert!(comparison.stdout.is_empty());
        assert_eq!(fs::read_to_string(&invalid).unwrap(), text);
    }
    let wrong = root.0.join("bad.json");
    assert!(
        !launch()
            .arg("--scan-report")
            .arg(&wrong)
            .arg("--demo")
            .status()
            .unwrap()
            .success()
    );
    assert!(!wrong.exists());
}

#[test]
fn cleanup_previews_are_read_only_and_keep_manual_categories_separate() {
    let app = env!("CARGO_BIN_EXE_spaceclarity");
    for category in ["safe", "projects", "developers", "models", "rules"] {
        let run = Command::new(app)
            .args(["--clean", "--preview", "--category", category, "--demo"])
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
        let text = String::from_utf8(run.stdout).unwrap();
        assert!(text.contains(&format!("Cleanup preview — {category}")));
        assert!(text.trim_end().ends_with("No files were removed."));
        if category != "safe" {
            assert!(text.contains(" in 1 location · "), "{text}");
        }
    }
}

#[test]
fn cleanup_rejects_mixed_modes_and_demo_writes() {
    for options in [
        "--clean --demo --apply --category safe",
        "--clean --demo --preview --apply",
        "--clean --demo --preview --yes",
        "--clean --demo --preview --category rules --category safe",
        "--clean --demo --preview --category C:/",
    ] {
        let run = Command::new(env!("CARGO_BIN_EXE_spaceclarity"))
            .args(options.split_whitespace())
            .output()
            .unwrap();
        assert!(!run.status.success(), "{options}");
        assert!(run.stdout.is_empty(), "{options}");
    }
}
