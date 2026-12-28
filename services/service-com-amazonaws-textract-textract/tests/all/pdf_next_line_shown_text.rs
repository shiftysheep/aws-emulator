// SPDX-License-Identifier: CC0-1.0

//! Reading a PDF page that shows its lines with the text-showing operators that also MOVE TO
//! THE NEXT LINE, end to end over the wire (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: Textract.DetectDocumentText`).
//!
//! THE RULE UNDER TEST: a PDF states the characters of its text, so what Amazon Textract reads
//! off such a page is the text the page's own content stream shows — whichever of the format's
//! four text-showing operators it shows it with. Two of them show a string where the text
//! position already stands; the other two move to the next line first and then show it, and
//! the format defines each of those as exactly that line advance followed by the plain show.
//! A page that sets its lines with the short forms therefore states the same text as one that
//! sets them with the long forms, and is read as the same document.
//!
//! The rows span what the rule generalises over: WHICH form the page shows its lines with
//! (the plain show, and the next-line show), and how many lines it sets. The documents are
//! written by `pdf-writer`, so what the read path parses is a document a PDF parser opens
//! rather than bytes shaped like one. The next-line show that also sets the two spacings is
//! the same rule over one more pair of operands, and is asserted on the reading of the
//! operators themselves (`state::pdf::shown_lines`), which is where the two forms are written
//! out as the operators they stand for.

use pdf_writer::{Content, Finish, Name, Pdf, Rect, Ref, Str};
use serde_json::{json, Value};

use crate::document_extraction::{blocks_of, call, harness, of_type};

/// Which text-showing operator a page shows its lines with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// `Tj` after an explicit line move: the long form.
    WhereItStands,
    /// `'`: move to the next line and show the string.
    OnTheNextLine,
}

/// Point size of the body text, the baseline-to-baseline distance with it, and the margin the
/// first baseline stands in from the page box.
const FONT_SIZE: f32 = 26.0;
const LEADING: f32 = 30.0;
const MARGIN: f32 = 100.0;

/// The US Letter page box, in PDF points (1/72 inch).
const LETTER: [f32; 4] = [0.0, 0.0, 612.0, 792.0];

/// A one-page PDF showing `lines` with the operator `shown` names, in the Base-14 Helvetica
/// face every PDF reader carries (nothing is embedded, so the document stands alone).
///
/// `pub(crate)`: `crate::document_insights_jobs` stages the same document in Amazon S3 to
/// assert what a document insights job extracts out of one.
pub(crate) fn pdf_showing_lines(lines: &[&str], shown: Shown) -> Vec<u8> {
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let font_id = Ref::new(3);
    let page_id = Ref::new(4);
    let content_id = Ref::new(5);
    let font_name = Name(b"Tm1");

    let mut pdf = Pdf::new();
    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id).kids([page_id]).count(1);

    let mut content = Content::new();
    content.begin_text();
    content.set_font(font_name, FONT_SIZE);
    content.set_leading(LEADING);
    content.next_line(MARGIN, LETTER[3] - MARGIN);
    for line in lines {
        match shown {
            Shown::WhereItStands => {
                content.show(Str(line.as_bytes()));
                content.next_line(0.0, -LEADING);
            }
            Shown::OnTheNextLine => {
                content.next_line_show(Str(line.as_bytes()));
            }
        }
    }
    content.end_text();
    let content = content.finish();

    let mut page = pdf.page(page_id);
    page.parent(page_tree_id);
    page.media_box(Rect::new(LETTER[0], LETTER[1], LETTER[2], LETTER[3]));
    page.contents(content_id);
    page.resources().fonts().pair(font_name, font_id);
    page.finish();
    pdf.stream(content_id, &content);
    pdf.type1_font(font_id).base_font(Name(b"Helvetica"));
    pdf.finish()
}

/// The words the answer reports, in the order they were read.
fn read_words(blocks: &[Value]) -> Vec<String> {
    of_type(blocks, "WORD")
        .iter()
        .filter_map(|block| block.get("Text").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// The words `lines` state, in reading order.
fn stated_words(lines: &[&str]) -> Vec<String> {
    lines
        .iter()
        .flat_map(|line| line.split_whitespace())
        .map(ToString::to_string)
        .collect()
}

/// RULE: a page whose lines are shown with a next-line operator is read as the text it states,
/// exactly as the same page written with the plain show is.
#[tokio::test]
async fn a_page_that_shows_its_lines_on_the_next_line_states_the_text_it_shows() {
    let router = harness();
    // The line sets differ along how many lines the page sets and what they carry: a labelled
    // value, a line of several words, and a single line on its own.
    let line_sets: &[&[&str]] = &[
        &["AISLE 7 SHELF TAG", "Bin code: QX-4471"],
        &["RECEIPT 3307"],
        &["SIMPARITY LEDGER", "Account Number 48213", "Total due 1250.00"],
    ];
    for lines in line_sets {
        for shown in [Shown::WhereItStands, Shown::OnTheNextLine] {
            let case = format!("{shown:?} over {lines:?}");
            let document = pdf_showing_lines(lines, shown);
            let (status, body) = call(
                &router,
                "DetectDocumentText",
                &json!({ "Document": { "Bytes": aws_smithy_types::base64::encode(&document) } }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: a PDF Textract reads must be read, got {status} with {body}"
            );
            let blocks = blocks_of(&body);
            assert_eq!(
                read_words(&blocks),
                stated_words(lines),
                "case {case}: the words read must be the words the page states, got {body}"
            );
        }
    }
}
