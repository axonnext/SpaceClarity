// SPDX-License-Identifier: GPL-3.0-only
//! Exercise the public CLI with synthetic fixtures. No workstation scan or cleanup.
use serde::Deserialize;
use std::{fs, path::PathBuf, process::Command};

struct TempDir(PathBuf);
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Deserialize)]
enum Envelope {
    #[serde(rename = "axondoc")]
    AxonDoc { document_type: String, data: Report },
}
#[derive(Deserialize)]
struct Report {
    findings: Vec<Observation>,
}
#[derive(Deserialize)]
struct Observation {
    bytes: u64,
}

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
    let folder = root.0.join("Portable folder");
    fs::create_dir(&folder).unwrap();
    let app = &folder.join(if cfg!(windows) {
        "spaceclarity.exe"
    } else {
        "spaceclarity"
    });
    fs::copy(env!("CARGO_BIN_EXE_spaceclarity"), app).unwrap();
    let name = "review with spaces.axn2";
    let output = Command::new(app)
        .arg("--scan-report")
        .current_dir(&root.0)
        .arg(name)
        .arg("--demo")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    // Both session types may save in this portable copy's writable root or Data folder.
    let direct = folder.join(name);
    let nested = folder.join("Data").join(name);
    let report = match (direct.is_file(), nested.is_file()) {
        (true, false) => direct,
        (false, true) => nested,
        _ => panic!("expected exactly one saved report in the portable folder or Data: {output:?}"),
    };
    assert!(!root.0.join(name).exists());
    let dir = report.parent().unwrap();
    let outside = root.0.join("unauthorised.axn2");
    let reserved = dir.join("settings.axn2");
    let raw = fs::read_to_string(&report).unwrap();
    for path in [&outside, &reserved, &report] {
        assert!(
            !Command::new(app)
                .arg("--scan-report")
                .arg(path)
                .arg("--demo")
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    assert!(!outside.exists() && !reserved.exists());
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
        Command::new(app)
            .arg("--compare")
            .arg(&report)
            .arg(&report)
            .status()
            .unwrap()
            .success()
    );
    let converted = dir.join("readable.txt");
    let export = || {
        Command::new(app)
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
        Command::new(app)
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
            !Command::new(app)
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
        let comparison = Command::new(app)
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
        !Command::new(app)
            .arg("--scan-report")
            .arg(&wrong)
            .arg("--demo")
            .status()
            .unwrap()
            .success()
    );
    assert!(!wrong.exists());
}
