//! A continuous, read-only document. Each section stores only a heading and
//! a range. Even the full folder list is formatted one visible row at a time.
use super::{Document, Report, ReportRow, Tab, map_info, storage::Change, t, table};
use crate::Core::spacemap::safe_display;
use slint::{Model, ModelExt, ModelRc, SharedString};
#[cfg(test)]
use std::rc::Rc;
use std::sync::Arc;

/// Render a selectable page of already decoded data. Direct indexing keeps
/// the last page of a whole-drive report as cheap to open as the first one.
/// A row can span any number of lines and never splits across pages.
pub(in crate::ViewModels) fn plain_page(
    model: &ModelRc<ReportRow>,
    page: i32,
) -> (SharedString, i32, i32) {
    const PAGE_ROWS: usize = 80;
    let rows = model.row_count();
    let pages = i32::try_from(rows.div_ceil(PAGE_ROWS).max(1)).unwrap_or(i32::MAX);
    let page = page.clamp(0, pages - 1);
    let start = page as usize * PAGE_ROWS;
    let mut text = String::new();
    for index in start..rows.min(start.saturating_add(PAGE_ROWS)) {
        let Some(row) = model.row_data(index) else {
            continue;
        };
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(&row.label);
        if row.section {
            if !row.files.is_empty() && row.files != "0" {
                text.push_str("  (");
                text.push_str(&row.files);
                text.push(')');
            }
        } else {
            for detail in [&row.category, &row.size] {
                if !detail.is_empty() {
                    text.push_str("  ·  ");
                    text.push_str(detail);
                }
            }
            if !row.files.is_empty() {
                text.push_str("  ·  ");
                text.push_str(&t("Files"));
                text.push_str("  ");
                text.push_str(&row.files);
            }
        }
        if !row.path.is_empty() {
            for line in row.path.split('\n') {
                text.push_str("\n    ");
                text.push_str(line);
            }
        }
    }
    (text.into(), page, pages)
}

/// Each label is put together only for the rows on screen.
pub(super) fn other(doc: Arc<Document>) -> ModelRc<ReportRow> {
    ModelRc::new(doc.len().map(move |index| {
        let index = index as usize;
        let value = doc.text(index);
        ReportRow {
            section: value.is_empty(),
            label: doc.label(index).into(),
            path: value.into(),
            ..Default::default()
        }
    }))
}

#[derive(Clone, Copy)]
enum Contents {
    Summary,
    Records(Tab),
    System,
    Issues,
}

struct Section {
    heading: ReportRow,
    contents: Contents,
    len: usize,
}

pub(in crate::ViewModels) fn scan(
    report: Arc<Report>,
    changes: Arc<Vec<Change>>,
    baseline: &str,
    compatible: bool,
) -> ModelRc<ReportRow> {
    let mut sections = Vec::new();
    let mut add = |title: &str, detail: String, contents: Contents, len: usize| {
        sections.push(Section {
            heading: ReportRow {
                section: true,
                label: t(title).into(),
                path: safe_display(&detail).into(),
                files: table::number(len as u128).into(),
                ..Default::default()
            },
            contents,
            len,
        });
    };
    if !baseline.is_empty() {
        let mut note = baseline.to_owned();
        if changes.is_empty() {
            note.push_str("  ·  ");
            note.push_str(&t(if compatible {
                Tab::Changes.empty_message()
            } else {
                "The selected scans cannot be compared."
            }));
        }
        add(
            "Changes",
            note,
            Contents::Records(Tab::Changes),
            changes.len(),
        );
    }
    if crate::Core::document::has_cleanup(&report) {
        add(
            "Cleanup candidates",
            if report.findings.is_empty() {
                t(Tab::Candidates.empty_message())
            } else {
                String::new()
            },
            Contents::Records(Tab::Candidates),
            report.findings.len(),
        );
    }
    let mut notes = Vec::new();
    if let Some(map) = &report.space_map {
        // Keep the small sections above a potentially very long folder index.
        let mut detail = map_info(map);
        if let Some(used) = map.used_bytes {
            detail.push_str(&format!(
                "  ·  {} {}",
                crate::Core::format_bytes(used),
                t("used")
            ));
        }
        if map.truncated {
            detail.push_str("  ·  ");
            detail.push_str(&t(
                "Some folder details were omitted from the original scan.",
            ));
        }
        add("Disk Atlas", detail, Contents::Summary, 0);
        notes = map.saved_notes();
        if !notes.is_empty() {
            add(
                "Unreadable entries",
                String::new(),
                Contents::Issues,
                notes.len(),
            );
        }
        if !map.system_files.is_empty() {
            add(
                "System Files",
                String::new(),
                Contents::System,
                map.system_files.len(),
            );
        }
        for (title, tab, len) in [
            ("Largest files", Tab::Largest, map.largest.len()),
            ("Folders", Tab::Folders, map.folders.len()),
        ] {
            let detail = if len == 0 {
                t(tab.empty_message())
            } else {
                String::new()
            };
            add(title, detail, Contents::Records(tab), len);
        }
    }
    let len: usize = sections.iter().map(|section| 1 + section.len).sum();
    ModelRc::new(len.map(move |index| {
        let mut index = index as usize;
        for section in &sections {
            if index == 0 {
                return section.heading.clone();
            }
            index -= 1;
            if index >= section.len {
                index -= section.len;
                continue;
            }
            let mut row = match section.contents {
                Contents::Summary => unreachable!("a summary has no data rows"),
                Contents::Records(tab) => table::entry(&report, &changes, tab, index),
                Contents::System => {
                    let file = &report.space_map.as_ref().unwrap().system_files[index];
                    ReportRow {
                        label: table::leaf(&file.path).into(),
                        path: file.path.as_str().into(),
                        size: crate::Core::format_bytes(file.bytes).into(),
                        ..Default::default()
                    }
                }
                Contents::Issues => {
                    let note = &notes[index];
                    ReportRow {
                        label: t(note.reason).into(),
                        category: if let Some(code) = note.os_error {
                            format!("{}  ·  {} {code}", t(note.kind), t("Windows error"))
                        } else {
                            t(note.kind)
                        }
                        .into(),
                        path: note.path.as_str().into(),
                        ..Default::default()
                    }
                }
            };
            // Keep untrusted directional and control characters from changing
            // the apparent order of paths, labels or neighbouring columns.
            row.path = safe_display(&row.path).into();
            row.label = safe_display(&row.label).into();
            row.category = safe_display(&row.category).into();
            return row;
        }
        unreachable!("index outside document model")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_pages_keep_complete_rows_and_only_request_the_visible_range() {
        let requested = Rc::new(std::cell::Cell::new(0usize));
        let calls = requested.clone();
        let rows = ModelRc::new(161usize.map(move |index| {
            calls.set(calls.get() + 1);
            ReportRow {
                label: format!("Row {index}").into(),
                path: format!("First line {index}\nLast line {index}").into(),
                ..Default::default()
            }
        }));
        let (end, page, pages) = plain_page(&rows, i32::MAX);
        assert_eq!((page, pages, requested.get()), (2, 3, 1));
        assert_eq!(
            end.as_str(),
            "Row 160\n    First line 160\n    Last line 160"
        );
        let (start, page, pages) = plain_page(&rows, -20);
        assert_eq!((page, pages, requested.get()), (0, 3, 81));
        assert!(start.starts_with("Row 0\n"));
        assert!(start.ends_with("Last line 79"));
        let (middle, page, pages) = plain_page(&rows, 1);
        assert_eq!((page, pages, requested.get()), (1, 3, 161));
        assert!(middle.starts_with("Row 80\n"));
        assert!(middle.ends_with("Last line 159"));
        assert_eq!(
            plain_page(&ModelRc::default(), 8),
            (SharedString::default(), 0, 1)
        );
    }

    #[test]
    fn plain_reader_shows_headings_counts_paths_and_decoded_text() {
        let mut report = crate::Core::storage::sample_report().unwrap();
        let path = format!(r"C:\{}\Archive.zip", "A long folder\\".repeat(200));
        report.findings[0].path.clone_from(&path);
        let candidate = &report.findings[0];
        let expected = [
            t(&candidate.label),
            t(&candidate.group),
            crate::Core::format_bytes(candidate.bytes),
            format!("{}  {}", t("Files"), table::number(candidate.files.into())),
        ];
        let model = scan(Arc::new(report), Arc::default(), "", true);
        let (body, page, pages) = plain_page(&model, 0);
        assert_eq!((page, pages), (0, 1));
        assert!(body.starts_with(&format!("{}  (7)", t("Cleanup candidates"))));
        for field in expected {
            assert!(body.contains(field.as_str()));
        }
        assert!(body.contains(path.as_str()) && body.contains(t("Disk Atlas").as_str()));
        let crate::Core::document::Opened::Other(doc) =
            crate::Core::document::parse(r#"axondoc{data:{notes:"Montréal\nQuébec" rate:1.250D}}"#)
                .unwrap()
        else {
            panic!()
        };
        let (body, _, _) = plain_page(&other(Arc::new(doc)), 0);
        assert_eq!(
            body.as_str(),
            "Notes\n    Montréal\n    Québec\n\nRate\n    1.250"
        );
    }

    #[test]
    fn the_document_contains_every_section_and_keeps_long_paths() {
        let mut report = crate::Core::storage::sample_report().unwrap();
        let path = format!(r"C:\{}\Archive.zip", "Some long folder\\".repeat(100));
        report.findings[0].path.clone_from(&path);
        let model = scan(Arc::new(report), Arc::default(), "", true);
        let titles: Vec<_> = model
            .iter()
            .filter(|r| r.section)
            .map(|r| r.label.to_string())
            .collect();
        assert_eq!(
            titles,
            [
                "Cleanup candidates",
                "Disk Atlas",
                "System Files",
                "Largest files",
                "Folders"
            ]
            .map(t)
        );
        assert_eq!(model.row_data(1).unwrap().path.as_str(), path);
        assert_eq!(model.row_count(), 5 + 7 + 3 + 6 + 7);
        assert_eq!(
            model.row_data(model.row_count() - 1).unwrap().path.as_str(),
            r"C:\Games"
        );
    }

    #[test]
    fn other_documents_display_decoded_fields_without_an_envelope() {
        let crate::Core::document::Opened::Other(doc) = crate::Core::document::parse(
            r#"axondoc{document_type:"example" data:{project_name:"A & B"}}"#,
        )
        .unwrap() else {
            panic!("expected a generic document")
        };
        let model = other(Arc::new(doc));
        assert_eq!(model.row_count(), 1);
        let first = model.row_data(0).unwrap();
        assert_eq!(first.label.as_str(), "Project name");
        assert_eq!(first.path.as_str(), "A & B");
    }

    #[test]
    fn cleanup_only_documents_and_exports_omit_atlas_sections() {
        let mut report = crate::Core::storage::sample_report().unwrap();
        report.space_map = None;
        for report in [report, Report::new(&[], None)] {
            let exported = crate::Core::document::report_text(&report).unwrap();
            let expected_rows = report.findings.len() + 1;
            let model = scan(Arc::new(report), Arc::default(), "", true);
            let (plain, _, _) = plain_page(&model, 0);
            for text in [plain.as_str(), exported.as_str()] {
                assert!(text.contains(&t("Cleanup candidates")));
                assert!(!text.contains(&t("Disk Atlas")));
                assert!(!text.contains(&t("Largest files")));
            }
            assert_eq!(model.row_count(), expected_rows);
        }
    }

    #[test]
    fn map_only_reports_and_comparisons_have_readable_headings() {
        let mut report = crate::Core::storage::sample_report().unwrap();
        report.findings.clear();
        let exported = crate::Core::document::report_text(&report).unwrap();
        let model = scan(Arc::new(report), Arc::default(), "earlier.axn2", false);
        let (plain, _, _) = plain_page(&model, 0);
        for text in [plain.as_str(), exported.as_str()] {
            assert!(text.contains(&t("Disk Atlas")));
            assert!(!text.contains(&t("Cleanup candidates")));
        }
        let first = model.row_data(0).unwrap();
        assert_eq!(first.label.as_str(), t("Changes"));
        assert!(first.path.contains("earlier.axn2"));
        assert!(
            first
                .path
                .contains(&t("The selected scans cannot be compared."))
        );
        assert_eq!(model.row_data(1).unwrap().label.as_str(), t("Disk Atlas"));
    }
}
