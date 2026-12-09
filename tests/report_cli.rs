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

// Query the runner independently of the program under test. An unavailable
// token must fail this test, never silently select an easier assertion.
#[cfg(windows)]
fn elevated_runner() -> bool {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };

    let mut raw = std::ptr::null_mut();
    let mut info = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let size = std::mem::size_of_val(&info) as u32;
    let mut returned = 0;
    // SAFETY: the query-only handle stays live and the buffer is exactly the
    // size of the requested fixed-width structure.
    unsafe {
        assert_ne!(
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw),
            0
        );
        let token = OwnedHandle::from_raw_handle(raw);
        assert_ne!(
            GetTokenInformation(
                token.as_raw_handle(),
                TokenElevation,
                (&mut info as *mut TOKEN_ELEVATION).cast(),
                size,
                &mut returned,
            ),
            0
        );
    }
    assert_eq!(returned, size);
    info.TokenIsElevated != 0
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
    let mut report = folder.join("review with spaces.axn2");
    let output = Command::new(app)
        .arg("--scan-report")
        .current_dir(&root.0)
        .arg(report.file_name().unwrap())
        .arg("--demo")
        .output()
        .unwrap();
    #[cfg(windows)]
    let elevated = elevated_runner();
    #[cfg(not(windows))]
    let elevated = false;
    if elevated {
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr).trim(),
            "Use a standard session to save app settings and automatic scan reports"
        );
        assert!(output.stdout.is_empty());
        assert!(!report.exists());
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        // Retain the read-only CLI checks even on elevated Windows runners.
        fs::write(&report, include_bytes!("../demo-sample_report.axn2")).unwrap();
    } else {
        assert!(output.status.success(), "{output:?}");
        let data = folder.join("Data");
        if data.is_dir() {
            assert!(!report.exists());
            report = data.join("review with spaces.axn2");
        }
        assert!(report.is_file());
    }
    assert!(!root.0.join("review with spaces.axn2").exists());
    let outside = root.0.join("unauthorised.axn2");
    for path in [&outside, &folder.join("settings.axn2"), &report] {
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
    assert!(!outside.exists() && !folder.join("settings.axn2").exists());
    let raw = fs::read_to_string(&report).unwrap();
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
    if !elevated {
        let dir = report.parent().unwrap();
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
    }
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
