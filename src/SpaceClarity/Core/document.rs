//! Read-only AXON Next presentation. Paths and links in documents are text,
//! never shell targets or authorisation for a cleanup or a settings change.
use crate::Core::{
    format_bytes,
    localise::t,
    spacemap::safe_display,
    storage::{self, Report},
};
use serde_axon::Value;
use std::{
    fmt::Write,
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    Scan(Report),
    Other(Document),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Document {
    pub title: String,
    pub rows: Vec<(String, String)>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub(crate) fn read(path: &Path) -> io::Result<Opened> {
    let source = storage::read_source(path, storage::REPORT_LIMIT)?;
    parse(&source)
}

pub(crate) fn parse(source: &str) -> io::Result<Opened> {
    // Preserve the validated report model, including original timestamps,
    // and avoid building a second tree of strings for large drive reports.
    if !source.starts_with("axondoc") {
        return Err(invalid(
            "Expected an AXON Next document beginning with axondoc.",
        ));
    }
    if storage::has_report_header(source) {
        return storage::decode_report(source)
            .and_then(storage::validate_report)
            .map(Opened::Scan);
    }
    let mut options = storage::report_options(source.len());
    options.limits.max_depth = 32;
    // The read-only viewer can show a supplied time zone without looking it
    // up or changing the stricter parser used to load application settings.
    options.tz_names = true;
    let Value::Node(node) = serde_axon::from_str_value_with(source, options).map_err(|e| {
        // Do not echo arbitrary field contents into the notification banner.
        let reason = human(e.category.as_str());
        if e.line == 0 {
            invalid(&reason)
        } else {
            invalid(&format!(
                "{reason} at line {}, column {}.",
                e.line, e.column
            ))
        }
    })?
    else {
        return Err(invalid("Expected an AXON Next document."));
    };
    if node.name != "axondoc" || node.style != serde_axon::NodeStyle::Brace {
        return Err(invalid("Expected an axondoc document."));
    }
    let kind = node.attributes.iter().find_map(|(key, v)| match v {
        Value::String(s) if key == "document_type" => Some(s.as_str()),
        _ => None,
    });
    let title = match kind {
        Some(storage::REPORT_TYPE) => {
            // A report from another writer may use different whitespace or
            // attribute order. It must still pass the typed report checks.
            drop(node);
            return storage::decode_report(source)
                .and_then(storage::validate_report)
                .map(Opened::Scan);
        }
        Some("spaceclarity/settings") => t("SpaceClarity settings"),
        Some("spaceclarity/history") => t("Storage history"),
        Some("spaceclarity/installations") => t("Installation history"),
        Some(name) if !name.is_empty() => human(name),
        _ => t("AXON Next document"),
    };
    let mut builder = Builder {
        document: Document {
            title,
            rows: Vec::new(),
        },
    };
    for (key, value) in &node.attributes {
        if key == "document_type" && kind.is_some() {
            continue;
        }
        let label = if key == "data" && value.entries().is_some_and(|pairs| !pairs.is_empty()) {
            String::new()
        } else {
            human(key)
        };
        builder.visit(&label, key, value)?;
    }
    builder.list("", &node.children)?;
    if builder.document.rows.is_empty() {
        builder.push(&t("Document"), t("No entries"))?;
    }
    Ok(Opened::Other(builder.document))
}

fn human(name: &str) -> String {
    let s = safe_display(name).replace(['_', '-'], " ");
    let mut chars = s.chars();
    if let Some(first) = chars.next() {
        first.to_uppercase().collect::<String>() + chars.as_str()
    } else {
        t("Item {}").replace("{}", "1")
    }
}

// Decoded prose can contain paragraphs. Keep line breaks inside the value,
// while field names, file paths and other single-line labels stay sanitised.
fn prose(value: &str) -> String {
    if !value.contains(['\r', '\n', '\t']) {
        return safe_display(value);
    }
    let mut out = String::new();
    let normal = value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\t', "    ");
    for (i, line) in normal.split('\n').enumerate() {
        if i != 0 {
            out.push('\n');
        }
        out.push_str(&safe_display(line));
    }
    out
}

fn nested(parent: &str, child: &str) -> io::Result<String> {
    if parent.len().saturating_add(child.len()) > 128 * 1024 {
        return Err(invalid("AXON field name is too long."));
    }
    Ok(if parent.is_empty() {
        child.to_owned()
    } else {
        format!("{parent}  ›  {child}")
    })
}

struct Builder {
    document: Document,
}
impl Builder {
    fn push(&mut self, name: &str, text: String) -> io::Result<()> {
        self.document
            .rows
            .try_reserve(1)
            .map_err(io::Error::other)?;
        self.document.rows.push((name.to_owned(), text));
        Ok(())
    }
    fn list(&mut self, label: &str, items: &[Value]) -> io::Result<()> {
        for (i, v) in items.iter().enumerate() {
            let number = t("Item {}").replacen("{}", &(i + 1).to_string(), 1);
            self.visit(&nested(label, &number)?, "", v)?;
        }
        Ok(())
    }
    fn visit(&mut self, label: &str, key: &str, value: &Value) -> io::Result<()> {
        use Value::*;
        let display = match value {
            Node(n) => {
                let name = nested(label, &human(&n.name))?;
                if n.attributes.is_empty() && n.children.is_empty() {
                    return self.push(label, human(&n.name));
                }
                for (k, v) in &n.attributes {
                    self.visit(&nested(&name, &human(k))?, k, v)?;
                }
                return self.list(&name, &n.children);
            }
            Map(pairs) | OrderedMap(pairs) => {
                if pairs.is_empty() {
                    return self.push(label, t("Empty section"));
                }
                for (k, v) in pairs {
                    let String(k) = k else {
                        return Err(invalid("Expected a text field name."));
                    };
                    self.visit(&nested(label, &human(k))?, k, v)?;
                }
                return Ok(());
            }
            List(items) | Tuple(items) | Set(items) => {
                if items.is_empty() {
                    return self.push(label, t("Empty list"));
                }
                return self.list(label, items);
            }
            String(s) if s.is_empty() => t("Not set"),
            String(s) => prose(s),
            Null | Undefined => t("Not set"),
            Bool(v) => t(if *v { "Yes" } else { "No" }),
            Int(n) => match n.parse::<u64>() {
                Ok(bytes) if key.ends_with("_bytes") || key == "bytes" => {
                    format!("{}  ({bytes} B)", format_bytes(bytes))
                }
                Ok(when)
                    if matches!(
                        key,
                        "last_alert"
                            | "last_weekly"
                            | "next_weekly_retry"
                            | "snooze_until"
                            | "at"
                            | "started_at"
                            | "finished_at"
                    ) && when >= 1_000_000_000
                        && when < 100_000_000_000 =>
                {
                    storage::local_date(when)
                }
                _ => n.clone(),
            },
            Float(n) => n.to_string(),
            Bytes(b) => format_bytes(b.len() as u64),
            // Keep exact digits without expanding a tiny input such as
            // 1e2147483647D into billions of zeroes.
            Decimal(
                serde_axon::Decimal::Finite { mantissa, exponent }
                | serde_axon::Decimal::ScaledFinite { mantissa, exponent },
            ) if exponent.unsigned_abs() > 32 => format!("{mantissa}e{exponent}"),
            Decimal(serde_axon::Decimal::NaN) => "NaN".into(),
            Temporal(_) | Decimal(_) => {
                let s = serde_axon::writer::to_string(value)
                    .map_err(|_| invalid("Invalid date or number."))?;
                s.trim_start_matches('^')
                    .trim_end_matches(['d', 'D'])
                    .to_owned()
            }
            Link(serde_axon::Link::Cid(s) | serde_axon::Link::Uri(s)) | Ref(s) => safe_display(s),
            Anchor(a) => return self.visit(label, key, &a.value),
        };
        self.push(label, display)
    }
}

pub(crate) fn other_text(doc: &Document) -> String {
    let mut result = format!("{}\n\n", doc.title);
    for (label, body) in &doc.rows {
        let _ = writeln!(result, "{label}");
        for line in body.split('\n') {
            let _ = writeln!(result, "    {line}");
        }
        result.push('\n');
    }
    result
}

// Grow the output only as needed. A large drive may have millions of
// rows. An allocation failure must never publish a partial report.
#[derive(Default)]
struct ExportBuffer {
    text: String,
    failure: Option<io::Error>,
}
impl std::fmt::Write for ExportBuffer {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        if self.failure.is_some() {
            return Err(std::fmt::Error);
        }
        if let Err(e) = self.text.try_reserve(text.len()) {
            self.failure = Some(io::Error::other(e));
            return Err(std::fmt::Error);
        }
        self.text.push_str(text);
        Ok(())
    }
}
impl ExportBuffer {
    fn check(&mut self) -> io::Result<()> {
        if let Some(error) = self.failure.take() {
            return Err(error);
        }
        Ok(())
    }
}

/// An empty scan still has a cleanup section. A map with no findings is
/// a standalone Disk Atlas report.
pub(crate) fn has_cleanup(report: &Report) -> bool {
    !report.findings.is_empty() || report.space_map.is_none()
}

pub(crate) fn report_text(report: &Report) -> io::Result<String> {
    let mut out = ExportBuffer::default();
    let _ = write!(
        out,
        "SpaceClarity  ·  {}\n{}    {}\n",
        t("Scan report"),
        t("Report date"),
        report.display_date()
    );
    if has_cleanup(report) {
        let _ = writeln!(
            out,
            "\n{}  ({})",
            t("Cleanup candidates"),
            report.findings.len()
        );
        let mut rows = report.findings.iter().collect::<Vec<_>>();
        rows.sort_by_key(|row| (&row.group, std::cmp::Reverse(row.bytes)));
        let mut last = None;
        for row in rows {
            if last != Some(&row.group) {
                let _ = writeln!(out, "\n{}", safe_display(&t(&row.group)));
                last = Some(&row.group);
            }
            let _ = writeln!(
                out,
                "    {}    {}  ({} B)    {}  {}\n    {}",
                safe_display(&t(&row.label)),
                format_bytes(row.bytes),
                row.bytes,
                t("Recorded files"),
                row.files,
                safe_display(&row.path)
            );
            out.check()?;
        }
    }
    if let Some(map) = &report.space_map {
        let _ = writeln!(
            out,
            "\n{}    {}\n{}    {}  ({} B)\n{}    {}\n{}    {}",
            t("Disk Atlas"),
            safe_display(&map.root),
            t("Total size"),
            format_bytes(map.bytes),
            map.bytes,
            t("Recorded files"),
            map.files,
            t("Unreadable entries"),
            map.skipped
        );
        if map.partial_index() {
            let _ = writeln!(out, "{}", map.report_summary());
        }
        if map.truncated {
            let _ = writeln!(
                out,
                "{}",
                t("Some folder details were omitted from the original scan.")
            );
        }
        let _ = writeln!(out, "\n{}", t("Folder tree"));
        // Component order keeps descendants together on any host, including
        // when opening a Windows drive snapshot from a different computer.
        let mut folders = map.folders.iter().collect::<Vec<_>>();
        folders.sort_by(|a, b| a.path.split(['\\', '/']).cmp(b.path.split(['\\', '/'])));
        let depth = |path: &str| {
            path.trim_end_matches(['\\', '/'])
                .split(['\\', '/'])
                .count()
        };
        let root_depth = depth(&map.root);
        for f in folders {
            let indent = depth(&f.path).saturating_sub(root_depth).min(32);
            let _ = writeln!(
                out,
                "{}{}    {}    {}  {}",
                "  ".repeat(indent),
                safe_display(&f.path),
                format_bytes(f.bytes),
                t("Recorded files"),
                f.files
            );
            out.check()?;
        }
        for (label, files) in [
            ("Largest files", &map.largest),
            ("System files", &map.system_files),
        ] {
            if files.is_empty() {
                continue;
            }
            let _ = writeln!(out, "\n{}", t(label));
            let mut order = files.iter().collect::<Vec<_>>();
            order.sort_by_key(|row| std::cmp::Reverse(row.bytes));
            for f in order {
                let _ = writeln!(
                    out,
                    "{}    {}  ({} B)",
                    safe_display(&f.path),
                    format_bytes(f.bytes),
                    f.bytes
                );
                out.check()?;
            }
        }
        for note in map.saved_notes() {
            let _ = writeln!(
                out,
                "\n{}    {}\n    {}  {}",
                t("Unreadable entries"),
                note.path,
                t(note.reason),
                note.os_error.map(|n| n.to_string()).unwrap_or_default()
            );
            out.check()?;
        }
    }
    out.check()?;
    Ok(out.text)
}

fn publish(base: &str, text: &str) -> io::Result<PathBuf> {
    for suffix in 0_u64.. {
        let file = if suffix == 0 {
            format!("{base}.txt")
        } else {
            format!("{base}-{suffix}.txt")
        };
        match storage::write_text_copy(Path::new(&file), text) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            other => return other,
        }
    }
    unreachable!()
}
pub(crate) fn export_other(doc: &Document) -> io::Result<PathBuf> {
    let count = doc.rows.len();
    let local = chrono::DateTime::<chrono::Local>::from(SystemTime::now());
    let stem = format!(
        "AXON-Document-{count}-Row{}-{}",
        if count == 1 { "" } else { "s" },
        local.format("%Y-%m-%d_%H-%M-%S%.3f%z")
    );
    publish(&stem, &other_text(doc))
}
pub(crate) fn export_text(report: &Report) -> io::Result<PathBuf> {
    let stem = storage::export_stem(report, SystemTime::now());
    publish(&stem, &report_text(report)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn real_report_becomes_clean_readable_text_with_a_folder_tree() {
        let data = storage::sample_report().unwrap();
        let doc = report_text(&data).unwrap();
        assert!(doc.contains("ExampleSetup.exe") && doc.contains(&t("Edge cache")));
        assert!(doc.contains(r"C:\Users\Demo\Downloads") && doc.contains("Archive.zip"));
        assert!(doc.contains(&t("Folder tree")) && doc.contains(&t("Largest files")));
        assert!(
            !doc.contains("axondoc")
                && !doc.contains("document_type")
                && !doc.contains("findings:[")
        );
        assert!(doc.contains(&data.display_date()));
    }

    #[test]
    fn structured_and_non_report_documents_are_not_settings_imports() {
        let source = r#"axondoc{document_type:"spaceclarity/settings" data:{startup:true language:"fr" notes:[{name:"Montréal"} {name:"Québec"}] duration:1.250D}}"#;
        let Opened::Other(doc) = parse(source).unwrap() else {
            panic!("Settings must be a neutral document")
        };
        assert_eq!(doc.title, t("SpaceClarity settings"));
        let text = other_text(&doc);
        for shown in ["Startup", "Language", "Montréal", "Québec", "1.250"] {
            assert!(text.contains(shown), "{text}")
        }
        assert!(
            !text.contains("axondoc")
                && !text.contains("document_type")
                && !text.contains("1.250D")
        );
        let Opened::Other(doc) =
            parse(r#"axondoc{title:"Observations" record{value:42}}"#).unwrap()
        else {
            panic!()
        };
        assert!(
            doc.rows
                .iter()
                .any(|(k, v)| k.contains("Value") && v == "42")
        );
    }

    #[test]
    fn markup_free_viewer_accepts_a_document_larger_than_64_mib() {
        // Large amounts of valid whitespace exercise the input boundary
        // without keeping a second 64 MiB string in every test process.
        let mut text = String::from("axondoc{");
        text.extend(std::iter::repeat_n(' ', 64 * 1024 * 1024));
        text.push_str("answer:42}");
        let Opened::Other(doc) = parse(&text).unwrap() else {
            panic!()
        };
        assert_eq!(doc.rows, vec![("Answer".into(), "42".into())]);
    }

    #[test]
    fn generic_reader_keeps_paragraphs_and_renders_scalars_without_markup() {
        let source = r#"axondoc{data:[{notes:"First\r\nSecond\n\tIndented" when:^2026-11-01T01:30:00-07:00[America/Edmonton]} 42 1e2147483647D -2e-2147483648D]}"#;
        let Opened::Other(doc) = parse(source).unwrap() else {
            panic!()
        };
        let text = other_text(&doc);
        assert!(text.contains("    First\n    Second\n        Indented"));
        assert!(text.contains("2026-11-01T01:30:00-07:00[America/Edmonton]"));
        for value in ["42", "1e2147483647", "-2e-2147483648"] {
            assert!(doc.rows.iter().any(|(_, v)| v == value), "{text}");
        }
        assert!(!text.contains(['^', '�', '{', '}']));
        assert!(!text.contains("axondoc"));
        assert!(text.len() < 512);
        assert_eq!(prose("a\r\nb\u{202e}c\0"), "a\nb�c�");
    }

    #[test]
    fn generic_reader_labels_an_empty_map_and_locates_bad_input() {
        let Opened::Other(doc) = parse("axondoc{data:{}}").unwrap() else {
            panic!()
        };
        assert_eq!(doc.rows, vec![("Data".into(), t("Empty section"))]);
        let error = parse("axondoc{\nsecret:1 secret:2}")
            .unwrap_err()
            .to_string();
        assert!(error.contains("line 2, column "), "{error}");
        assert!(!error.contains("secret"));
    }

    #[test]
    fn typed_reports_accept_alternate_field_order_and_spacing() {
        let source = r#"axondoc{ data:{schema:1 created:^2026-12-07T13:17:49-06:00 findings:[] space_map:null} document_type:"spaceclarity/scan-report"}"#;
        assert!(matches!(parse(source), Ok(Opened::Scan(_))));
    }

    #[test]
    fn invalid_scan_never_falls_back_to_generic_view() {
        for s in [
            r#"axondoc{document_type:"spaceclarity/scan-report" data:{schema:1}}"#,
            "axondocBad{}",
            "axondoc",
            "axondoc{a:1 a:2}",
            "axondoc{file:",
            "foo{value:1}",
        ] {
            assert!(parse(s).is_err(), "{s}");
        }
    }

    #[test]
    fn exported_paths_cannot_inject_rows_or_fake_headings() {
        let mut r = storage::sample_report().unwrap();
        r.findings[0].path = "name\r\nFAKE SECTION\u{202e}".into();
        let text = report_text(&r).unwrap();
        assert!(!text.contains("\nFAKE SECTION") && !text.contains('\u{202e}'));
    }
}
