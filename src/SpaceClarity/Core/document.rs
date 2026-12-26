//! Read-only AXON Next presentation. Paths and links in documents are text,
//! never shell targets or authorisation for a cleanup or a settings change.
use crate::Core::{
    format_bytes, number,
    localise::t,
    spacemap::safe_display,
    storage::{self, Report},
    threads,
};
use serde_axon::Value;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    Scan(Report),
    Other(Document),
}

/// One name in a document's tree. Each name is kept once. A row's full
/// label, such as "Data  ›  Notes  ›  Item 2", is put together only when the
/// row is shown or exported, so nested names are never copied into every row.
#[derive(Debug, PartialEq, Eq)]
struct Name {
    parent: Option<usize>,
    text: Box<str>,
    /// The length of the full label that ends with this name.
    full: usize,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Document {
    pub title: String,
    names: Vec<Name>,
    /// The name that labels each row, and its value.
    rows: Vec<(Option<usize>, Box<str>)>,
}

const SEPARATOR: &str = "  ›  ";

impl Document {
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    /// The row's full label.
    pub(crate) fn label(&self, row: usize) -> String {
        let mut parts = Vec::new();
        let mut next = self.rows[row].0;
        while let Some(index) = next {
            parts.push(&*self.names[index].text);
            next = self.names[index].parent;
        }
        parts.reverse();
        parts.join(SEPARATOR)
    }

    pub(crate) fn text(&self, row: usize) -> &str {
        &self.rows[row].1
    }

    #[cfg(test)]
    fn pairs(&self) -> Vec<(String, String)> {
        (0..self.len())
            .map(|row| (self.label(row), self.text(row).to_owned()))
            .collect()
    }
}

/// The most text the viewer keeps for one document: names, values and a
/// little bookkeeping for each. A document that needs more isn't shown.
const RENDER_LIMIT: usize = 256 * 1024 * 1024;
const ENTRY_COST: usize = 32;
/// The largest text copy written, of a scan report or another document.
const EXPORT_LIMIT: u64 = 1024 * 1024 * 1024;
const TOO_LARGE_TO_SHOW: &str = "This document is too large to show.";
const TOO_LARGE_TO_COPY: &str = "The text copy would be too large.";

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub(crate) fn read(path: &Path) -> io::Result<Opened> {
    let source = storage::read_source(path, storage::REPORT_LIMIT)?;
    parse(&source)
}

pub(crate) fn parse(source: &str) -> io::Result<Opened> {
    parse_within(source, RENDER_LIMIT)
}

fn parse_within(source: &str, budget: usize) -> io::Result<Opened> {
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
            ..Default::default()
        },
        left: budget,
    };
    for (key, value) in &node.attributes {
        if key == "document_type" && kind.is_some() {
            continue;
        }
        let label = if key == "data" && value.entries().is_some_and(|pairs| !pairs.is_empty()) {
            None
        } else {
            builder.nested(None, human(key))?
        };
        builder.visit(label, key, value)?;
    }
    builder.list(None, &node.children)?;
    if builder.document.rows.is_empty() {
        let label = builder.nested(None, t("Document"))?;
        builder.push(label, t("No entries"))?;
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

struct Builder {
    document: Document,
    /// Bytes the document may still use.
    left: usize,
}
impl Builder {
    fn spend(&mut self, bytes: usize) -> io::Result<()> {
        self.left = self
            .left
            .checked_sub(bytes.saturating_add(ENTRY_COST))
            .ok_or_else(|| invalid(TOO_LARGE_TO_SHOW))?;
        Ok(())
    }
    /// The label made of `parent` followed by `child`.
    fn nested(&mut self, parent: Option<usize>, child: String) -> io::Result<Option<usize>> {
        let above = parent.map_or(0, |p| self.document.names[p].full + SEPARATOR.len());
        let full = above.saturating_add(child.len());
        if full > 128 * 1024 {
            return Err(invalid("AXON field name is too long."));
        }
        self.spend(child.len())?;
        self.document
            .names
            .try_reserve(1)
            .map_err(io::Error::other)?;
        self.document.names.push(Name {
            parent,
            text: child.into(),
            full,
        });
        Ok(Some(self.document.names.len() - 1))
    }
    fn push(&mut self, label: Option<usize>, text: String) -> io::Result<()> {
        self.spend(text.len())?;
        self.document
            .rows
            .try_reserve(1)
            .map_err(io::Error::other)?;
        self.document.rows.push((label, text.into()));
        Ok(())
    }
    fn list(&mut self, label: Option<usize>, items: &[Value]) -> io::Result<()> {
        for (i, v) in items.iter().enumerate() {
            let number = t("Item {}").replacen("{}", &(i + 1).to_string(), 1);
            let item = self.nested(label, number)?;
            self.visit(item, "", v)?;
        }
        Ok(())
    }
    fn visit(&mut self, label: Option<usize>, key: &str, value: &Value) -> io::Result<()> {
        use Value::*;
        let display = match value {
            Node(n) => {
                if n.attributes.is_empty() && n.children.is_empty() {
                    return self.push(label, human(&n.name));
                }
                let name = self.nested(label, human(&n.name))?;
                for (k, v) in &n.attributes {
                    let field = self.nested(name, human(k))?;
                    self.visit(field, k, v)?;
                }
                return self.list(name, &n.children);
            }
            Map(pairs) | OrderedMap(pairs) => {
                if pairs.is_empty() {
                    return self.push(label, t("Empty section"));
                }
                for (k, v) in pairs {
                    let String(k) = k else {
                        return Err(invalid("Expected a text field name."));
                    };
                    let field = self.nested(label, human(k))?;
                    self.visit(field, k, v)?;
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
                    format!("{}  ({} B)", format_bytes(bytes), number(bytes.into()))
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

/// Write a document as plain text, a part at a time.
pub(crate) fn write_other(doc: &Document, out: &mut dyn Write) -> io::Result<()> {
    write!(out, "{}\n\n", doc.title)?;
    let rows: Vec<_> = (0..doc.len()).collect();
    write_rows(out, &rows, |&row| {
        let mut text = doc.label(row);
        text.push('\n');
        for line in doc.text(row).split('\n') {
            text.push_str("    ");
            text.push_str(line);
            text.push('\n');
        }
        text.push('\n');
        text
    })
}

#[cfg(test)]
pub(crate) fn other_text(doc: &Document) -> String {
    let mut text = Vec::new();
    write_other(doc, &mut text).unwrap();
    String::from_utf8(text).unwrap()
}

/// Stops a text copy that would grow past its limit. A copy stopped part
/// way is never published.
struct Limited<'a> {
    out: &'a mut dyn Write,
    left: u64,
}
impl Write for Limited<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.left {
            return Err(io::Error::new(
                io::ErrorKind::FileTooLarge,
                TOO_LARGE_TO_COPY,
            ));
        }
        let written = self.out.write(buf)?;
        self.left -= written as u64;
        Ok(written)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

/// An empty scan still has a cleanup section. A map with no findings is
/// a standalone Disk Atlas report.
pub(crate) fn has_cleanup(report: &Report) -> bool {
    !report.findings.is_empty() || report.space_map.is_none()
}

/// Put rows into words on several threads and write them in order.
fn write_rows<T: Sync>(
    out: &mut dyn Write,
    rows: &[T],
    text: impl Fn(&T) -> String + Sync,
) -> io::Result<()> {
    threads::batches(
        rows,
        512,
        |rows| rows.iter().map(&text).collect::<String>(),
        |text| out.write_all(text.as_bytes()),
    )
}

/// Write a scan report as plain text, a part at a time. A large drive may
/// have millions of rows, so they are never all in memory at once.
pub(crate) fn write_report(report: &Report, out: &mut dyn Write) -> io::Result<()> {
    write!(
        out,
        "SpaceClarity  ·  {}\n{}    {}\n",
        t("Scan report"),
        t("Report date"),
        report.display_date()
    )?;
    if has_cleanup(report) {
        writeln!(
            out,
            "\n{}  ({})",
            t("Cleanup candidates"),
            number(report.findings.len() as u128)
        )?;
        let mut rows = report.findings.iter().collect::<Vec<_>>();
        rows.sort_by_key(|row| (&row.group, std::cmp::Reverse(row.bytes)));
        let mut last = None;
        for row in rows {
            if last != Some(&row.group) {
                writeln!(out, "\n{}", safe_display(&t(&row.group)))?;
                last = Some(&row.group);
            }
            writeln!(
                out,
                "    {}    {}  ({} B)    {}  {}\n    {}",
                safe_display(&crate::Core::catalog::display_label(
                    &row.label,
                    crate::Core::catalog::literal_group(&row.group)
                )),
                format_bytes(row.bytes),
                number(row.bytes.into()),
                t("Recorded files"),
                number(row.files.into()),
                safe_display(&row.path)
            )?;
        }
    }
    if let Some(map) = &report.space_map {
        writeln!(
            out,
            "\n{}    {}\n{}    {}  ({} B)\n{}    {}\n{}    {}",
            t("Disk Atlas"),
            safe_display(&map.root),
            t("Total size"),
            format_bytes(map.bytes),
            number(map.bytes.into()),
            t("Recorded files"),
            number(map.files.into()),
            t("Unreadable entries"),
            number(map.skipped.into())
        )?;
        if map.partial_index() {
            writeln!(out, "{}", map.report_summary())?;
        }
        if map.truncated {
            writeln!(
                out,
                "{}",
                t("Some folder details were omitted from the original scan.")
            )?;
        }
        writeln!(out, "\n{}", t("Folder tree"))?;
        // Component order keeps descendants together on any host, including
        // when opening a Windows drive snapshot from a different computer.
        let mut folders = map.folders.iter().enumerate().collect::<Vec<_>>();
        threads::sort(&mut folders, |(i, a), (j, b)| {
            let parts = a.path.split(['\\', '/']).cmp(b.path.split(['\\', '/']));
            parts.then(i.cmp(j))
        });
        let depth = |path: &str| {
            path.trim_end_matches(['\\', '/'])
                .split(['\\', '/'])
                .count()
        };
        let root_depth = depth(&map.root);
        let recorded = t("Recorded files");
        write_rows(out, &folders, |(_, f)| {
            let indent = depth(&f.path).saturating_sub(root_depth).min(32);
            format!(
                "{}{}    {}    {recorded}  {}\n",
                "  ".repeat(indent),
                safe_display(&f.path),
                format_bytes(f.bytes),
                number(f.files.into())
            )
        })?;
        for (label, files) in [
            ("Largest files", &map.largest),
            ("System files", &map.system_files),
        ] {
            if files.is_empty() {
                continue;
            }
            writeln!(out, "\n{}", t(label))?;
            let mut order = files.iter().enumerate().collect::<Vec<_>>();
            threads::sort(&mut order, |(i, a), (j, b)| {
                b.bytes.cmp(&a.bytes).then(i.cmp(j))
            });
            write_rows(out, &order, |(_, f)| {
                format!(
                    "{}    {}  ({} B)\n",
                    safe_display(&f.path),
                    format_bytes(f.bytes),
                    number(f.bytes.into())
                )
            })?;
        }
        for note in map.saved_notes() {
            writeln!(
                out,
                "\n{}    {}\n    {}  {}",
                t("Unreadable entries"),
                note.path,
                t(note.reason),
                note.os_error.map(|n| n.to_string()).unwrap_or_default()
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn report_text(report: &Report) -> io::Result<String> {
    let mut text = Vec::new();
    write_report(report, &mut text)?;
    String::from_utf8(text).map_err(io::Error::other)
}

fn publish(base: &str, write: impl Fn(&mut dyn Write) -> io::Result<()>) -> io::Result<PathBuf> {
    for suffix in 0_u64.. {
        let file = if suffix == 0 {
            format!("{base}.txt")
        } else {
            format!("{base}-{suffix}.txt")
        };
        match storage::write_text_with(Path::new(&file), &write) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            other => return other,
        }
    }
    unreachable!()
}
pub(crate) fn export_other(doc: &Document) -> io::Result<PathBuf> {
    let count = doc.len();
    let local = chrono::DateTime::<chrono::Local>::from(SystemTime::now());
    let stem = format!(
        "AXON-Document-{count}-Row{}-{}",
        if count == 1 { "" } else { "s" },
        local.format("%Y-%m-%d_%H-%M-%S%.3f%z")
    );
    publish(&stem, |out| {
        write_other(
            doc,
            &mut Limited {
                out,
                left: EXPORT_LIMIT,
            },
        )
    })
}
pub(crate) fn export_text(report: &Report) -> io::Result<PathBuf> {
    let stem = storage::export_stem(report, SystemTime::now());
    publish(&stem, |out| {
        write_report(
            report,
            &mut Limited {
                out,
                left: EXPORT_LIMIT,
            },
        )
    })
}
/// A readable copy for the command line, written a row at a time.
pub(crate) fn save_text(opened: &Opened, path: &Path) -> io::Result<PathBuf> {
    match opened {
        Opened::Scan(report) => save_report_text(report, path),
        Opened::Other(doc) => storage::write_text_with(path, |out| {
            write_other(
                doc,
                &mut Limited {
                    out,
                    left: EXPORT_LIMIT,
                },
            )
        }),
    }
}

pub(crate) fn save_report_text(report: &Report, path: &Path) -> io::Result<PathBuf> {
    storage::write_text_with(path, |out| {
        write_report(
            report,
            &mut Limited {
                out,
                left: EXPORT_LIMIT,
            },
        )
    })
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
            doc.pairs()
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
        assert_eq!(doc.pairs(), vec![("Answer".into(), "42".into())]);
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
            assert!(doc.pairs().iter().any(|(_, v)| v == value), "{text}");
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
        assert_eq!(doc.pairs(), vec![("Data".into(), t("Empty section"))]);
        let error = parse("axondoc{\nsecret:1 secret:2}")
            .unwrap_err()
            .to_string();
        assert!(error.contains("line 2, column "), "{error}");
        assert!(!error.contains("secret"));
    }

    #[test]
    fn repeated_names_are_kept_once_and_the_viewer_has_a_budget() {
        // A long section name over many entries. Each label still reads in
        // full, but the name is stored once.
        let long = "section".repeat(2_000);
        let entries = (0..500).map(|i| format!("entry_{i}:{i}")).collect::<Vec<_>>();
        let source = format!("axondoc{{data:{{{long}:{{{}}}}}}}", entries.join(" "));
        let Opened::Other(doc) = parse(&source).unwrap() else {
            panic!()
        };
        assert_eq!(doc.len(), 500);
        let shown = human(&long);
        assert_eq!(doc.label(499), format!("{shown}  ›  Entry 499"));
        assert_eq!(doc.text(499), "499");
        let stored: usize = doc.names.iter().map(|n| n.text.len()).sum::<usize>()
            + doc.rows.iter().map(|(_, text)| text.len()).sum::<usize>();
        assert!(stored < source.len(), "{stored} bytes kept for {} bytes", source.len());
        assert_eq!(doc.names.iter().filter(|n| *n.text == *shown).count(), 1);
        // The same document over a smaller budget is refused as a whole.
        let refused = parse_within(&source, 4 * 1024).unwrap_err();
        assert_eq!(refused.to_string(), TOO_LARGE_TO_SHOW);
        assert!(parse_within(&source, 1024 * 1024).is_ok());
    }

    #[test]
    fn a_text_copy_over_its_limit_leaves_no_file() {
        let Opened::Other(doc) = parse(r#"axondoc{data:{notes:"First line" count:3}}"#).unwrap()
        else {
            panic!()
        };
        let folder = std::env::temp_dir().join(format!(
            "spaceclarity-document-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&folder).unwrap();
        let dest = folder.join("copy.txt");
        let full = other_text(&doc);
        let refused = storage::publish_text(&dest, |out| {
            write_other(
                &doc,
                &mut Limited {
                    out,
                    left: full.len() as u64 - 1,
                },
            )
        })
        .unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::FileTooLarge);
        assert_eq!(refused.to_string(), TOO_LARGE_TO_COPY);
        // Nothing is published, and no temporary file is left behind.
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
        storage::publish_text(&dest, |out| {
            write_other(
                &doc,
                &mut Limited {
                    out,
                    left: full.len() as u64,
                },
            )
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), full);
        std::fs::remove_dir_all(&folder).unwrap();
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
