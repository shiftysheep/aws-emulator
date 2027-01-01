// SPDX-License-Identifier: CC0-1.0

//! The DOCUMENT an execution report is delivered as: a PDF carrying what
//! [`super::execution_reports`] assembled about one finished run.
//!
//! Region switch "automatically generates a report after each plan execution that includes
//! execution events, plan configuration, and CloudWatch alarm states"
//! (`smithy_query(query="shape", shape="ReportConfiguration", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
//! and the report delivered into the configured bucket is a PDF document. Nothing here
//! reads state: the report's CONTENT is assembled by the module that generates it and
//! reaches this one as the structured document it came to, which is rendered to the lines
//! the pages show.
//!
//! The bytes are written by the `pdf-writer` crate, so what the bucket holds is a document a
//! PDF reader opens rather than bytes shaped like one.

use ::serde_json::Value;

/// Point size of the body text, and the baseline-to-baseline distance that goes with it.
const FONT_SIZE: f32 = 11.0;

/// See [`FONT_SIZE`].
const LEADING: f32 = 15.0;

/// The ISO 216 A4 page box in PDF points (1/72 inch).
const PAGE_WIDTH: f32 = 595.28;

/// See [`PAGE_WIDTH`].
const PAGE_HEIGHT: f32 = 841.89;

/// Where the first line of a page sits: the left margin, and the baseline of the top line.
const TEXT_LEFT: f32 = 56.0;

/// See [`TEXT_LEFT`].
const TEXT_TOP: f32 = 785.0;

/// How many lines fit on one page: the body runs from [`TEXT_TOP`] down to the bottom
/// margin, one [`LEADING`] apart.
const LINES_PER_PAGE: usize = 48;

/// The object id of the first page; the fixed objects (the catalog, the page tree and the
/// font) take the ids before it, and each page takes two — itself and its content stream.
const FIRST_PAGE_ID: i32 = 4;

/// The lines a report document is SHOWN as: the assembled report rendered as indented
/// text, one line of the document per line of the rendering.
///
/// The rendering is the document's own structure, so every member the report carries — the
/// execution and its steps, the plan's configuration, the alarm states read for it and the
/// event timeline — is in the pages, under the name the report assembled it under, and the
/// lines a reader sees are the report as it was assembled rather than a summary of it.
pub(crate) fn document_lines(document: &Value) -> Vec<String> {
    let rendered = ::serde_json::to_string_pretty(document).unwrap_or_else(|_| document.to_string());
    rendered.lines().map(str::to_string).collect()
}

/// A PDF document showing `lines`, one per line, in the Base-14 Helvetica face every PDF
/// reader carries (so nothing is embedded and the document stands alone), broken over as
/// many pages as the lines take.
pub(crate) fn pdf_document(lines: &[String]) -> Vec<u8> {
    use ::pdf_writer::{Finish, Name, Pdf, Rect, Ref};

    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let font_id = Ref::new(3);
    let font_name = Name(b"F1");
    let page_box = Rect::new(0.0, 0.0, PAGE_WIDTH, PAGE_HEIGHT);

    // A document has at least one page, so a report with nothing to say is still a document
    // a reader opens.
    let pages: Vec<&[String]> = if lines.is_empty() {
        vec![&[]]
    } else {
        lines.chunks(LINES_PER_PAGE).collect()
    };
    // Every page's own object id, so the page tree can name its kids before the pages
    // themselves are written.
    let page_ids: Vec<Ref> = (0..pages.len())
        .map(|index| Ref::new(FIRST_PAGE_ID + 2 * i32::try_from(index).unwrap_or(0)))
        .collect();

    let mut pdf = Pdf::new();
    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id)
        .kids(page_ids.iter().copied())
        .count(i32::try_from(page_ids.len()).unwrap_or(1));
    for (page_id, shown) in page_ids.iter().zip(&pages) {
        let content_id = Ref::new(page_id.get() + 1);
        let mut page = pdf.page(*page_id);
        page.parent(page_tree_id);
        page.media_box(page_box);
        page.contents(content_id);
        page.resources().fonts().pair(font_name, font_id);
        page.finish();
        pdf.stream(content_id, &page_content(shown, font_name));
    }
    pdf.type1_font(font_id).base_font(Name(b"Helvetica"));
    pdf.finish()
}

/// One page's content stream: `lines` set from the top margin down, one [`LEADING`] apart.
fn page_content(lines: &[String], font_name: ::pdf_writer::Name<'_>) -> ::pdf_writer::Buf {
    use ::pdf_writer::{Content, Str};

    let mut content = Content::new();
    content.begin_text();
    content.set_font(font_name, FONT_SIZE);
    // The first move is from the page origin to the top-left text start; every later one
    // steps down one line.
    content.next_line(TEXT_LEFT, TEXT_TOP);
    for line in lines {
        content.show(Str(&shown(line)));
        content.next_line(0.0, -LEADING);
    }
    content.end_text();
    content.finish()
}

/// One line as the page can SHOW it.
///
/// The Base-14 face the document names is encoded one byte per glyph, so a character outside
/// printable US-ASCII has no glyph in it; such a character is shown as `?` rather than
/// written as a byte that would render as an unrelated glyph. Every value a report derives
/// from stored state is readable this way, and a name carrying anything else still produces a
/// document a reader opens.
fn shown(line: &str) -> Vec<u8> {
    line.chars()
        .map(|character| match character {
            ' '..='~' => character as u8,
            _ => b'?',
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// The bytes every PDF document opens with, and the marker it ends on.
    const PDF_HEADER: &[u8] = b"%PDF-";
    const PDF_TRAILER: &str = "%%EOF";

    /// RULE: the delivered document is a PDF — it opens with the PDF header, ends on the
    /// end-of-file marker, and carries the report's own lines.
    ///
    /// The rows span what the rule generalises over: how much there is to show (nothing, one
    /// line, a page's worth, more lines than one page holds) and what a line can carry (text
    /// outside printable US-ASCII, and a line longer than the page's column).
    #[test]
    fn a_report_is_written_as_a_pdf_document() {
        let cases: Vec<(&str, Vec<String>)> = vec![
            ("nothing to show", Vec::new()),
            ("one line", vec!["executionId: us-west-2/0123456789abcdef".to_string()]),
            (
                "exactly one page",
                (0..LINES_PER_PAGE).map(|line| format!("line {line}")).collect(),
            ),
            (
                "more lines than one page holds",
                (0..LINES_PER_PAGE * 3 + 7)
                    .map(|line| format!("line {line}"))
                    .collect(),
            ),
            (
                "a line outside printable US-ASCII",
                vec!["comment: bascule contrôlée".to_string()],
            ),
            (
                "a line longer than any page is wide",
                vec!["z".repeat(4_096)],
            ),
        ];
        for (case, lines) in cases {
            let document = pdf_document(&lines);
            assert!(
                document.starts_with(PDF_HEADER),
                "case {case:?}: expected a document opening with {:?}, got {:?}",
                String::from_utf8_lossy(PDF_HEADER),
                String::from_utf8_lossy(&document[..document.len().min(16)])
            );
            let rendered = String::from_utf8_lossy(&document);
            assert!(
                rendered.contains(PDF_TRAILER),
                "case {case:?}: expected a complete document ending on {PDF_TRAILER:?}, got \
                 {} bytes",
                document.len()
            );
            // The pages the lines take, each named as a kid of the page tree.
            let expected_pages = lines.len().div_ceil(LINES_PER_PAGE).max(1);
            let pages = rendered.matches("/Type /Page\n").count();
            assert_eq!(
                pages, expected_pages,
                "case {case:?}: expected {expected_pages} pages for {} lines, got {pages}",
                lines.len()
            );
        }
    }

    /// RULE: the lines a report is shown as are the report's own content, every member of it
    /// under the name it was assembled under — so the document a reader opens carries the
    /// assembled report itself, which reading the lines back recovers.
    #[test]
    fn the_lines_carry_the_reports_own_content() {
        let document = json!({
            "planArn": "arn:aws:arc-region-switch::000000000000:plan/Switch:abc123",
            "executionId": "us-west-2/0123456789abcdef",
            "execution": {"executionState": "completed", "comment": "z".repeat(400)},
            "events": [{"type": "executionStarted"}],
        });
        let lines = document_lines(&document);
        for expected in [
            "planArn",
            "arn:aws:arc-region-switch::000000000000:plan/Switch:abc123",
            "us-west-2/0123456789abcdef",
            "completed",
            "executionStarted",
        ] {
            assert!(
                lines.iter().any(|line| line.contains(expected)),
                "case {expected:?}: expected the report's lines to carry it, got {lines:?}"
            );
        }
        let recovered: Value = ::serde_json::from_str(&lines.join("\n"))
            .unwrap_or_else(|error| panic!("expected the lines to read back, got {error}"));
        assert_eq!(
            recovered, document,
            "case \"the whole report\": expected the lines to carry the assembled report, got \
             {recovered}"
        );
    }
}
