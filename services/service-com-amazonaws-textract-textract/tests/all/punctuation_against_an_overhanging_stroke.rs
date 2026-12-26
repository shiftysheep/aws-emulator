// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose LETTER REACHES A STROKE OVER the character beside it, end to end.
//!
//! The rule under test, over a table of pages rather than one recorded page: `Block$Text` is
//! "the word or line of text that's recognized by Amazon Textract", so every `LINE` and `WORD`
//! block spells the characters the page draws, character for character. Two classes of ink make
//! that hard, and both are about a stroke a face reaches past the stem it belongs to:
//!
//! * a mark of PUNCTUATION a page sets tight against a letter whose own arm, bar or crossbar
//!   reaches over it — the colon after a label, the point inside an amount, the semicolon
//!   between two fields — so the letter's stroke and the mark's ink run together into one run of
//!   inked columns. Divided nowhere, the run is reported as the single character its joined ink
//!   is shaped like, and the printed mark disappears from the reading;
//! * a letter a face cuts as a STEM AND ONE STROKE ACROSS IT — the `t`, the `f` — whose crossbar
//!   reaches past the stem by a stroke of its own and no more. Over the frame the recogniser
//!   compares its grids on, that ink is a hair, so such a mark is as near the bare stem it is
//!   nearly all of as the character the page drew, and reading it as the bare stem puts a letter
//!   on the page that was never printed.
//!
//! Both are silent on a 200 response: a key-value consumer keys on the printed label, so a label
//! read without its colon no longer matches, and a letter read as another spells a word the
//! document does not state.
//!
//! The rows differ along what the rule generalises over: the face the page is set in (the serif
//! family, the proportional sans the recogniser holds cuts of, another sans it holds none of, and
//! a bold cut), the size it is set at, which mark of punctuation the line sets and which letter
//! it stands against, where the crossbarred stem stands in its word, and the operation the page
//! is read through — `DetectDocumentText` and `AnalyzeDocument` derive their blocks from the one
//! reading. Every page is rendered here from known text, so each assertion is a round trip
//! through real pixels.

use image::imageops::FilterType;
use image::{GrayImage, ImageFormat};
use serde_json::json;

use crate::document_extraction::{blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};
use crate::typefaces::{dark_on_light, outline_page};

/// The characters of `text` with the spaces left out: WHERE a line is broken into words is
/// `crate::word_breaks`' rule, not this one's, so what is asserted here is the characters.
fn characters(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// One row of the table: the lines the page is set from, the face and size it is set at, and
/// how many times the page is ENLARGED before it is submitted.
///
/// A page enlarged is the page a caller submits when a document's own text is set a dozen
/// pixels to the line: the enlargement spreads every stroke into a ramp pixels wide, which
/// widens a stem while the stroke a face reaches past it keeps its own proportion — so a
/// crossbar that reaches a stroke past its stem on the page it was drawn on reaches a fraction
/// of the widened stem past it on the page that is submitted.
struct Page {
    case: &'static str,
    lines: &'static [&'static str],
    face: &'static [u8],
    size: f32,
    enlarged: u32,
}

/// The rows: a labelled field, an amount, a reference and a date, each setting a mark of
/// punctuation against a letter that reaches a stroke over it, and words that END in a
/// crossbarred stem — across the faces and the sizes a document's own text is set in.
fn pages() -> Vec<Page> {
    vec![
        Page {
            case: "a labelled reference, serif, the colon against an arm",
            lines: &["Account Number: 48213"],
            face: dejavu::serif::regular(),
            size: 13.5,
            enlarged: 1,
        },
        Page {
            case: "the same labelled reference, serif, set larger",
            lines: &["Account Number: 48213"],
            face: dejavu::serif::regular(),
            size: 22.0,
            enlarged: 1,
        },
        Page {
            case: "a labelled amount, the reference face, the colon against a bowl",
            lines: &["Total Due: 1250.00"],
            face: ttf_noto_sans::REGULAR,
            size: 18.0,
            enlarged: 1,
        },
        Page {
            case: "a labelled amount in another sans-serif",
            lines: &["Total Due: 1250.00"],
            face: dejavu::sans::regular(),
            size: 20.0,
            enlarged: 1,
        },
        Page {
            case: "a date and a reference in the bold cut",
            lines: &["Date: 01/02/2024"],
            face: ttf_noto_sans::BOLD,
            size: 22.0,
            enlarged: 1,
        },
        Page {
            case: "words ending in a crossbarred stem, the reference face",
            lines: &["Credit Draft", "Shift Left"],
            face: ttf_noto_sans::REGULAR,
            size: 20.0,
            enlarged: 1,
        },
        Page {
            case: "words ending in a crossbarred stem, serif",
            lines: &["Credit Note", "Audit Debit"],
            face: dejavu::serif::regular(),
            size: 22.0,
            enlarged: 1,
        },
        Page {
            case: "a labelled reference set at a document's own raster and enlarged",
            lines: &["Account Number: 48213"],
            face: ttf_noto_sans::REGULAR,
            size: 12.0,
            enlarged: 3,
        },
        Page {
            case: "words ending in a crossbarred stem, set small and enlarged",
            lines: &["Credit Note", "Audit Debit"],
            face: dejavu::sans::regular(),
            size: 12.0,
            enlarged: 3,
        },
    ]
}

/// `page`, enlarged `times` with the Lanczos filter — which is what an image editor, a viewer or
/// a browser enlarges a page with.
fn enlarged(page: &GrayImage, times: u32) -> GrayImage {
    if times <= 1 {
        return page.clone();
    }
    image::imageops::resize(
        page,
        page.width() * times,
        page.height() * times,
        FilterType::Lanczos3,
    )
}

/// The page one row of the table submits.
fn submitted(page: &Page) -> GrayImage {
    enlarged(
        &outline_page(page.lines, page.face, page.size, dark_on_light()),
        page.enlarged,
    )
}

/// RULE, through `DetectDocumentText`: every `LINE` block spells the characters its line of ink
/// was drawn with — the punctuation a letter's own stroke reaches over included, and a
/// crossbarred stem read as the letter the page drew.
#[tokio::test]
async fn a_page_whose_strokes_overhang_is_read_as_the_characters_drawn() {
    let router = harness();
    let mut problems: Vec<String> = Vec::new();
    for page in pages() {
        let drawn = submitted(&page);
        let (status, body) = call(
            &router,
            "DetectDocumentText",
            &json!({ "Document": raster_document(&drawn, ImageFormat::Png) }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: a page in a format Textract reads must be read, got {status} with {body}",
            page.case
        );
        let read = texts_of(&blocks_of(&body), "LINE");
        assert_eq!(
            read.len(),
            page.lines.len(),
            "case {:?}: a page of {} lines of ink is read as that many LINE blocks, got {read:?}",
            page.case,
            page.lines.len()
        );
        for (at, (read, drawn)) in read.iter().zip(page.lines.iter()).enumerate() {
            if characters(read) != characters(drawn) {
                problems.push(format!(
                    "case {:?}: line {at} was drawn {drawn:?}, so it is read as those \
                     characters; got {read:?}",
                    page.case
                ));
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// RULE, through `AnalyzeDocument` with `FeatureTypes=[FORMS]` — the call a form-reading client
/// makes: the `WORD` blocks of the same pages spell the words drawn, so the label a consumer
/// keys on carries its printed colon and the word ending in a crossbarred stem carries that
/// letter. Both synchronous paths derive their blocks from the one reading of the page.
#[tokio::test]
async fn the_words_of_a_page_read_for_forms_spell_what_was_drawn() {
    let router = harness();
    let mut problems: Vec<String> = Vec::new();
    for page in pages() {
        let drawn = submitted(&page);
        let (status, body) = call(
            &router,
            "AnalyzeDocument",
            &json!({
                "Document": raster_document(&drawn, ImageFormat::Png),
                "FeatureTypes": ["FORMS"],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: AnalyzeDocument must read a legible page, got {status} with {body}",
            page.case
        );
        let words = texts_of(&blocks_of(&body), "WORD");
        let expected: Vec<String> = page
            .lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .map(ToString::to_string)
            .collect();
        if words != expected {
            problems.push(format!(
                "case {:?}: the WORD blocks spell the words drawn ({expected:?}), got {words:?}",
                page.case
            ));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
