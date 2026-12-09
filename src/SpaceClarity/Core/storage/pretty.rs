//! Layout for SpaceClarity's own serde_axon output. Never rewrite a document
//! supplied by the user. In particular, path punctuation is part of the value.
use super::*;
use std::fmt::Write as _;

pub(super) const PREFIX: &str = "axondoc{\n  document_type: \"spaceclarity/scan-report\"\n";

// Only format the app's compact serializer output (structs, sequences and
// scalars). Copy complete quoted tokens including escapes without alteration.
// This works on one batch at a time, without a second whole-document tree.
fn indent(out: &mut String, text: &str, mut depth: usize) -> io::Result<()> {
    let bytes = text.as_bytes();
    let mut start = 0;
    let mut i = 0;
    let line = |dst: &mut String, level: usize| {
        dst.push('\n');
        for _ in 0..level {
            dst.push_str("  ");
        }
    };
    out.try_reserve(text.len()).map_err(io::Error::other)?;
    while i < bytes.len() {
        match bytes[i] {
            quote @ (b'"' | b'\'') => {
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                if i >= bytes.len() {
                    return Err(invalid("Unclosed AXON string"));
                }
            }
            b' ' => {
                out.push_str(&text[start..i]);
                line(out, depth);
                start = i + 1;
            }
            b':' => {
                out.push_str(&text[start..=i]);
                out.push(' ');
                start = i + 1;
            }
            b'{' | b'[' => {
                if matches!(bytes.get(i + 1), Some(b'}' | b']')) {
                    i += 1;
                } else {
                    out.push_str(&text[start..=i]);
                    depth += 1;
                    line(out, depth);
                    start = i + 1;
                }
            }
            b'}' | b']' => {
                out.push_str(&text[start..i]);
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| invalid("Invalid AXON layout"))?;
                line(out, depth);
                start = i;
            }
            _ => {}
        }
        i += 1;
    }
    out.push_str(&text[start..]);
    Ok(())
}

pub(super) fn document(compact: &str) -> io::Result<String> {
    let mut out = String::new();
    indent(&mut out, compact, 0)?;
    out.push('\n');
    Ok(out)
}

fn batch<T: Serialize>(out: &mut String, items: &[T], depth: usize) -> io::Result<()> {
    let compact = serde_axon::to_string(items).map_err(invalid)?;
    for _ in 0..depth {
        out.push_str("  ");
    }
    indent(out, &compact[1..compact.len() - 1], depth)?;
    out.push('\n');
    Ok(())
}

fn list<T: Serialize>(out: &mut String, key: &str, items: &[T], depth: usize) -> io::Result<()> {
    let pad = "  ".repeat(depth);
    write!(out, "{pad}{key}: [").unwrap();
    if !items.is_empty() {
        out.push('\n');
        for group in items.chunks(RUN) {
            batch(out, group, depth + 1)?;
        }
        out.push_str(&pad);
    }
    out.push_str("]\n");
    Ok(())
}

// Serde's generic visitor receives native temporal values as strings.
// Check the AXON type before that conversion so a quoted value cannot pass.
pub(super) fn check_created(value: &serde_axon::Value) -> io::Result<()> {
    use serde_axon::{Temporal, Value};
    if let Value::Node(node) = value
        && let Some((_, data)) = node.attributes.iter().find(|(name, _)| name == "data")
        && matches!(
            data.get("created"),
            Some(Value::Temporal(Temporal::DateTime(_)))
        )
    {
        return Ok(());
    }
    Err(invalid("Expected a native AXON date and time for created"))
}

pub(super) fn read_created<'de, D: serde::Deserializer<'de>>(
    de: D,
) -> Result<chrono::DateTime<chrono::FixedOffset>, D::Error> {
    use serde::de::Error;
    let token = String::deserialize(de)?;
    let iso = token
        .strip_prefix('^')
        .ok_or_else(|| D::Error::custom("Expected an AXON date and time"))?;
    chrono::DateTime::parse_from_rfc3339(iso).map_err(D::Error::custom)
}

fn created_token(at: &chrono::DateTime<chrono::FixedOffset>) -> io::Result<String> {
    use chrono::{Datelike, Timelike};
    use serde_axon::{Date, DateTime, Temporal, Time, Value, Zone};
    let value = Value::Temporal(Temporal::DateTime(DateTime {
        date: Date {
            year: at.year(),
            month: at.month() as u8,
            day: at.day() as u8,
        },
        time: Time {
            hour: at.hour() as u8,
            minute: at.minute() as u8,
            second: at.second() as u8,
            nanosecond: at.nanosecond(),
            fraction_digits: None,
            zone: Zone::Offset(at.offset().local_minus_utc() / 60),
        },
    }));
    serde_axon::writer::to_string(&value).map_err(invalid)
}

pub(super) fn report(data: &Report) -> io::Result<String> {
    let mut out = format!(
        "{PREFIX}  data: {{\n    schema: {}\n    created: {}\n",
        data.schema,
        created_token(&data.created)?
    );
    list(&mut out, "findings", &data.findings, 2)?;
    if let Some(m) = &data.space_map {
        let root = serde_axon::to_string(&m.root).map_err(invalid)?;
        let used = serde_axon::to_string(&m.used_bytes).map_err(invalid)?;
        write!(out, "    space_map: {{\n      root: {root}\n      bytes: {}\n      files: {}\n      coverage: ",m.bytes,m.files).unwrap();
        indent(
            &mut out,
            &serde_axon::to_string(&m.coverage).map_err(invalid)?,
            3,
        )?;
        writeln!(
            out,
            "\n      skipped: {}\n      truncated: {}\n      used_bytes: {used}",
            m.skipped, m.truncated
        )
        .unwrap();
        list(&mut out, "folders", &m.folders, 3)?;
        list(&mut out, "largest", &m.largest, 3)?;
        list(&mut out, "system_files", &m.system_files, 3)?;
        list(&mut out, "unreadable", &m.unreadable, 3)?;
        out.push_str("    }\n");
    } else {
        out.push_str("    space_map: null\n");
    }
    out.push_str("  }\n}\n");
    Ok(out)
}

// Use only writer-generated row boundaries. Every chunk must be exactly the
// output of the typed serializer. Other valid AXON layouts use the full parser.
fn rows<T: Serialize + DeserializeOwned>(
    mut body: &str,
    dest: &mut Vec<T>,
    depth: usize,
) -> io::Result<()> {
    let ending = format!("\n{}}}\n", "  ".repeat(depth));
    while !body.is_empty() {
        let end = body
            .match_indices(&ending)
            .nth(RUN - 1)
            .map_or(body.len(), |(i, _)| i + ending.len());
        let (chunk, tail) = body.split_at(end);
        let text = format!("[{chunk}]");
        let mut items: Vec<T> =
            serde_axon::from_str_with(&text, report_options(text.len())).map_err(invalid)?;
        let mut check = String::new();
        batch(&mut check, &items, depth)?;
        if items.is_empty() || check != chunk {
            return Err(invalid("Unexpected report rows"));
        }
        dest.try_reserve(items.len()).map_err(io::Error::other)?;
        dest.append(&mut items);
        body = tail;
    }
    Ok(())
}

pub(super) fn read(text: &str) -> io::Result<Report> {
    let mut header = String::new();
    let mut rest = text;
    let mut blocks = [""; 5];
    for (i, key) in [
        "findings",
        "folders",
        "largest",
        "system_files",
        "unreadable",
    ]
    .iter()
    .enumerate()
    {
        let pad = if i == 0 { "    " } else { "      " };
        let marker = format!("\n{pad}{key}: [");
        let Some((before, body)) = rest.split_once(&marker) else {
            if i == 1 {
                break;
            }
            return Err(invalid("Missing report list"));
        };
        header.push_str(before);
        header.push_str(&marker);
        header.push(']');
        if let Some(after) = body.strip_prefix(']') {
            rest = after;
        } else {
            let (contents, after) = body
                .split_once(&format!("\n{pad}]"))
                .ok_or_else(|| invalid("Unclosed report list"))?;
            if !contents.starts_with('\n') || contents.len() < 2 {
                return Err(invalid("Unexpected report list"));
            }
            blocks[i] = &body[1..=contents.len()];
            rest = after;
        }
    }
    header.push_str(rest);
    let mut result: Report = decode_doc(&header, REPORT_TYPE, REPORT_LIMIT)?;
    if report(&result)? != header {
        return Err(invalid("Unexpected report header"));
    }
    rows(blocks[0], &mut result.findings, 3)?;
    if let Some(m) = &mut result.space_map {
        rows(blocks[1], &mut m.folders, 4)?;
        rows(blocks[2], &mut m.largest, 4)?;
        rows(blocks[3], &mut m.system_files, 4)?;
        rows(blocks[4], &mut m.unreadable, 4)?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn document_layout_preserves_windows_paths_and_literal_delimiters() {
        let settings = Settings {
            startup_path: "D:\\Users\\Zoë [自分]\\App {x} #1\\file: \"name\"\n\t.exe".into(),
            ..Default::default()
        };
        let out = encode(&settings, SETTINGS_TYPE, SETTINGS_LIMIT).unwrap();
        assert!(out.contains("\n    startup_path: \"D:"));
        assert_eq!(out.matches("startup_path:").count(), 1);
        assert_eq!(
            decode_doc::<Settings>(&out, SETTINGS_TYPE, SETTINGS_LIMIT).unwrap(),
            settings
        );
    }

    #[test]
    fn maps_keep_every_row_across_batches_and_parse_in_other_time_zones() {
        let mut map = SpaceMap {
            root: r"C:\".into(),
            ..Default::default()
        };
        for i in 0..(RUN * 2 + 1) {
            map.folders.push(crate::Core::spacemap::Folder {
                path: format!("C:\\Été [東京] #{{{i}}}"),
                bytes: i as u64,
                ..Default::default()
            });
        }
        let mut data = Report::new(&[], Some(map));
        data.created = chrono::DateTime::parse_from_rfc3339("2026-12-07T05:45:00+05:45").unwrap();
        let text = report(&data).unwrap();
        assert!(text.contains("    created: ^2026-12-07T05:45:00+05:45\n"));
        assert!(text.contains("    findings: []\n    space_map: {\n"));
        assert_eq!(text.matches("\n          path: ").count(), RUN * 2 + 1);
        assert_eq!(read(&text).unwrap(), data);
        assert_eq!(
            decode_doc::<Report>(&text, REPORT_TYPE, REPORT_LIMIT).unwrap(),
            data
        );
        let altered = text.replacen("    findings: []", "    findings: [ ]", 1);
        assert_eq!(decode_report(&altered).unwrap(), data);
    }

    #[test]
    fn creation_is_native_even_across_a_repeated_hour() {
        let mut data = Report::new(&[], None);
        for iso in [
            "2026-11-01T01:30:00-06:00",
            "2026-11-01T01:30:00-07:00",
            "2026-12-07T14:15:16.123456789+05:45",
            "2026-12-07T00:00:00+00:00",
        ] {
            data.created = chrono::DateTime::parse_from_rfc3339(iso).unwrap();
            let text = report(&data).unwrap();
            assert!(text.contains(&format!("    created: ^{iso}\n")));
            check_created(&serde_axon::from_str_value(&text).unwrap()).unwrap();
            let back = read(&text).unwrap();
            assert_eq!(back.created.offset(), data.created.offset());
            assert_eq!(back, data);
            assert_eq!(report(&back).unwrap(), text);
            for bad in [
                "1796671069",
                "1796671069  # 2026-12-07 13:17:49 -06:00",
                "\"^2026-12-07T13:17:49-06:00\"",
                "^2026-12-07",
                "^13:17:49-06:00",
            ] {
                assert!(decode_report(&text.replace(&format!("^{iso}"), bad)).is_err());
            }
        }
    }
}
