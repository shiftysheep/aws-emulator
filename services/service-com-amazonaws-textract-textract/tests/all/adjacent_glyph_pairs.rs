// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose ADJACENT GLYPHS stand as close as a legible rendering sets them,
//! end to end through `DetectDocumentText`.
//!
//! The rule under test, over a table of pages rather than one recorded page: `Block$Text` is
//! "the word or line of text that's recognized by Amazon Textract", so for ANY ASCII drawn on
//! a page at a legible size the reading carries ONE character per drawn glyph — the characters
//! drawn, as many of them as were drawn, in reading order. Two distinct glyphs standing side
//! by side are therefore never reported as one character, whichever pair of letterforms they
//! are and however near their ink stands after the page was enlarged.
//!
//! What such a page asks of the SEGMENTATION, which the per-character rules do not: the ink of
//! a word reaches the reader as runs of inked columns, and a run holds as many characters as
//! the page drew into it. Enlarging a page spreads a halo either side of every stroke, so the
//! ink of two glyphs the face set a fraction of a pixel apart arrives touching or overlapping
//! in one run — and a run like that is shaped like some third character as often as not. A
//! reading that takes such a run for one glyph reports a word SHORTER than the word drawn,
//! carrying a character the page never drew, with a confidence as high as any other block's:
//! nothing in the response marks the loss, so a caller reading an identifier, a reference or a
//! code off the page keys on a value that does not exist.
//!
//! The rows differ along what the rule generalises over: WHICH pairs of letterforms stand
//! adjacent (a letter against a figure, two diagonals, the widest capitals, figures only), the
//! family the page is set in (a proportional outline face and an X11 fixed pixel face), the
//! size it was set at, how many times larger it was made, the filter that enlarged it, the
//! polarity of its ink and the format it is submitted in. The text drawn is a label and a
//! TOKEN of capitals and figures — a run no dictionary holds, so every character of it is read
//! from the ink alone, and the token of each row places its own pairs side by side.
//!
//! Every page is rendered here from known text, so each assertion is a round trip through real
//! pixels.

use embedded_graphics::mono_font::{ascii, MonoFont};
use image::imageops::FilterType;
use image::{GrayImage, ImageFormat};
use serde_json::{json, Value};

use crate::document_extraction::{assert_block_graph, blocks_of, call, harness, of_type};
use crate::raster_documents::{raster_document, texts_of, Paper};
use crate::typefaces::{dark_on_light, outline_page, pixel_page};

/// The alphabet the tokens below are drawn from: capitals and figures with the glyph pairs no
/// reader tells apart at a legible size left out (`0`/`O`, `1`/`I`, `Q`), which is the alphabet
/// a caller picks a machine-readable token from.
const ALPHABET: &str = "23456789ABCDEFGHJKLMNPRSTUVWXYZ";

/// The second line every page carries: two plain words, so the page is more than one line and
/// the reading has words either side of its token.
const PLAIN: &str = "TEXTRACT     CHECK";

/// The label the first line opens with, before its token.
const LABEL: &str = "SIM2REAL";

/// A page of light ink on a dark ground, which Textract reads just as well.
const fn light_on_dark() -> Paper {
    Paper {
        background: 16,
        ink: 240,
        ..Paper::plain()
    }
}

/// What a row of the table is set in: the family, and the size or the face it is drawn at.
enum Face {
    /// The proportional outline face named here, rasterised at this many pixels.
    Outline(&'static [u8], f32),
    /// One of the X11 fixed pixel faces, at its own raster.
    Pixel(&'static MonoFont<'static>),
}

/// One page of the table.
struct Row {
    case: &'static str,
    /// The token the first line sets after its label: the pairs this row places side by side.
    token: &'static str,
    face: Face,
    paper: Paper,
    /// How many times larger the page is made before it is submitted.
    by: u32,
    filter: FilterType,
    format: ImageFormat,
}

/// `page` enlarged `by` times with `filter`, which is what a caller does to a page whose text is
/// too small to read before submitting it.
fn enlarged(page: &GrayImage, by: u32, filter: FilterType) -> GrayImage {
    image::imageops::resize(page, page.width() * by, page.height() * by, filter)
}

/// The characters of `text`, with the whitespace left out: WHERE a line is broken into words is
/// the word-separation rule's (`crate::word_breaks`), and the words are asserted separately
/// below.
fn characters(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

/// The pages the rule is asserted over.
///
/// Every token is eight characters of [`ALPHABET`], so each places seven ordered pairs of it side
/// by side; between them the rows set a letter against a figure, two diagonal letterforms, the
/// widest capitals of the face, and figures alone.
fn rows() -> Vec<Row> {
    vec![
        Row {
            // A diagonal letterform set against a round figure, which is the pair whose ink
            // stands nearest of any this alphabet can set: the foot of the V reaches under the
            // bowl of the 6.
            case: "a letter against a figure, six times larger",
            token: "XGV6TNA7",
            face: Face::Outline(ttf_noto_sans::REGULAR, 28.0),
            paper: dark_on_light(),
            by: 6,
            filter: FilterType::Lanczos3,
            format: ImageFormat::Png,
        },
        Row {
            // More of the same pairs, each a diagonal or an open letterform beside a figure.
            case: "diagonals set against figures throughout",
            token: "V2N4K6W4",
            face: Face::Outline(ttf_noto_sans::REGULAR, 28.0),
            paper: dark_on_light(),
            by: 6,
            filter: FilterType::Lanczos3,
            format: ImageFormat::Png,
        },
        Row {
            // Nothing but diagonals, in another grotesque and on a dark ground: every pair of
            // them leaves facing slopes that meet near the line's foot or its top.
            case: "diagonals beside diagonals, light ink on a dark ground",
            token: "AVWXYZ27",
            face: Face::Outline(dejavu::sans::regular(), 28.0),
            paper: light_on_dark(),
            by: 6,
            filter: FilterType::Lanczos3,
            format: ImageFormat::Png,
        },
        Row {
            // Letterforms with overhanging arms, a size down, enlarged by another filter and
            // submitted in a lossy coding.
            case: "overhanging arms, enlarged by a Catmull-Rom filter",
            token: "7T4LJ5F2",
            face: Face::Outline(ttf_noto_sans::REGULAR, 24.0),
            paper: dark_on_light(),
            by: 6,
            filter: FilterType::CatmullRom,
            format: ImageFormat::Jpeg,
        },
        Row {
            // The widest capitals the alphabet holds, set a size up and enlarged less: a run of
            // them is the widest run of ink a word of this alphabet can leave.
            case: "the widest capitals, five times larger",
            token: "MWNHKXVA",
            face: Face::Outline(ttf_noto_sans::REGULAR, 32.0),
            paper: dark_on_light(),
            by: 5,
            filter: FilterType::Lanczos3,
            format: ImageFormat::Png,
        },
        Row {
            // Figures alone: a face sets them on one advance, so neighbouring figures stand as
            // close as the widest of them is wide.
            case: "figures alone, in another grotesque",
            token: "23456789",
            face: Face::Outline(dejavu::sans::regular(), 30.0),
            paper: dark_on_light(),
            by: 6,
            filter: FilterType::Lanczos3,
            format: ImageFormat::Png,
        },
        Row {
            // A PIXEL face at its own raster: every stroke is one pixel and neighbouring glyphs
            // stand one pixel apart, so the enlargement's halo runs their ink together.
            case: "a pixel face whose glyphs stand a pixel apart",
            token: "XGV6TNA7",
            face: Face::Pixel(&ascii::FONT_6X10),
            paper: dark_on_light(),
            by: 6,
            filter: FilterType::Lanczos3,
            format: ImageFormat::Png,
        },
        Row {
            case: "a larger pixel raster, the same pairs again",
            token: "V2N4K6W4",
            face: Face::Pixel(&ascii::FONT_9X15),
            paper: dark_on_light(),
            by: 6,
            filter: FilterType::Lanczos3,
            format: ImageFormat::Png,
        },
    ]
}

/// RULE: the `LINE` and `WORD` text of a page carries ONE character per drawn glyph — the
/// characters drawn, as many of them as were drawn — so two adjacent glyphs are never reported
/// as one character, whichever letterforms they are and however near their ink stands.
#[tokio::test]
async fn adjacent_glyphs_are_read_as_one_character_each() {
    // Every token is drawn from the alphabet a caller picks a machine-readable token from, so a
    // row that drew a character outside it would be asserting something else.
    for row in rows() {
        assert!(
            row.token.chars().all(|ch| ALPHABET.contains(ch)),
            "case {:?}: the token {:?} is set from {ALPHABET:?}",
            row.case,
            row.token
        );
    }
    let router = harness();
    for row in rows() {
        let label = format!("{LABEL}     {}", row.token);
        let lines = vec![label.as_str(), PLAIN];
        let drawn = match row.face {
            Face::Outline(face, size) => outline_page(&lines, face, size, row.paper),
            Face::Pixel(font) => pixel_page(&lines, font, row.paper),
        };
        let submitted = enlarged(&drawn, row.by, row.filter);
        let (status, body) = call(
            &router,
            "DetectDocumentText",
            &json!({ "Document": raster_document(&submitted, row.format) }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: a page in a format Textract reads must be read, got {status} with {body}",
            row.case
        );
        let blocks = blocks_of(&body);
        assert_block_graph(row.case, &body, &blocks, None);
        // The lines: the characters drawn, character for character.
        let read = texts_of(&blocks, "LINE");
        assert_eq!(
            read.len(),
            lines.len(),
            "case {:?}: a page of {} lines of ink is read as that many LINE blocks, got {read:?}",
            row.case,
            lines.len()
        );
        for (at, (found, drawn)) in read.iter().zip(lines.iter()).enumerate() {
            assert_eq!(
                characters(found),
                characters(drawn),
                "case {:?}: line {at} was drawn {drawn:?}, got {found:?}",
                row.case
            );
        }
        // The words, and the COUNT of characters each one carries: a run of ink taken for one
        // glyph where the page drew two leaves a word shorter than the word drawn, carrying a
        // character the page never drew, which is exactly what an equal count rules out.
        let drawn_words: Vec<String> = lines
            .iter()
            .flat_map(|line| line.split_whitespace())
            .map(str::to_string)
            .collect();
        let words = texts_of(&blocks, "WORD");
        assert_eq!(
            words, drawn_words,
            "case {:?}: the WORD blocks must spell the words drawn, in reading order",
            row.case
        );
        for (found, drawn) in words.iter().zip(drawn_words.iter()) {
            assert_eq!(
                found.chars().count(),
                drawn.chars().count(),
                "case {:?}: the word {drawn:?} was drawn with {} glyphs, so it is read as that \
                 many characters, got {found:?} of {}",
                row.case,
                drawn.chars().count(),
                found.chars().count()
            );
        }
        // And every glyph of the token is accounted for once: the token is the part of the page
        // no dictionary holds, so each of its characters was read from its own ink.
        let token = words.get(1).cloned().unwrap_or_default();
        assert_eq!(
            token, row.token,
            "case {:?}: the token drawn {:?} must be read as it was drawn, got {words:?}",
            row.case, row.token
        );
        // The blocks a read page carries about itself, which a reading that named the right
        // characters still has to fill in.
        for word in of_type(&blocks, "WORD") {
            let text = word.get("Text").and_then(Value::as_str).unwrap_or_default();
            let confidence = word.get("Confidence").and_then(Value::as_f64);
            assert!(
                confidence.is_some_and(|score| score > 0.0 && score <= 100.0),
                "case {:?}: the WORD {text:?} must report a confidence inside [0, 100], got \
                 {confidence:?}",
                row.case
            );
        }
    }
}
