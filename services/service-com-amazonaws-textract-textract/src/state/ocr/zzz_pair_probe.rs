// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose ADJACENT GLYPHS stand as close as a legible rendering sets them, off
//! the recogniser itself.
//!
//! The rule under test, over a table of pages rather than one: a reading carries ONE character
//! per drawn glyph — the characters drawn, as many of them as were drawn, in reading order — so
//! two distinct glyphs standing side by side are never reported as one character, whichever
//! pair of letterforms they are and however near their ink stands.
//!
//! What such a page asks of the SEGMENTATION, which the per-character rules do not: a word
//! reaches the reader as runs of inked columns, and a run holds as many characters as the page
//! drew into it. Enlarging a page spreads a halo either side of every stroke, so the ink of two
//! glyphs set a fraction of a pixel apart arrives touching or overlapping in ONE run — and a run
//! like that is shaped like some third character as often as not. A reading that takes such a
//! run for one glyph reports a word SHORTER than the word drawn, carrying a character the page
//! never drew, scored as closely as any other mark of the line: nothing about it says a
//! character was lost.
//!
//! The pages are the ones a caller's own renderer hands over — a label and a TOKEN of capitals
//! and figures set small on a sheet sized for a PAGE, the whole of it resampled several times
//! larger, as [`super::enlarged_wide_sheets`] draws them — and the rows differ along what the
//! rule generalises over: WHICH pairs of letterforms the token sets adjacent (a letter against a
//! figure, two diagonals, the widest capitals, figures alone, one pair repeated), the face the
//! page is set in, the size it was set at, how many times larger it was made, and the filter
//! that enlarged it. The same rule over the service's own wire is
//! `tests/all/adjacent_glyph_pairs.rs`.
//!
//! TODO: this file belongs at `src/state/ocr/adjacent_glyph_pairs.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added
//! it could create a file but not rename one. Rename it and drop the override on the next touch
//! of this module.

use super::test_pages::{characters, enlarged_outline_sheet, ALPHABET};
use super::*;

/// How wide the sheet is and how far apart it sets its lines, in pixels before it is enlarged: a
/// sheet sized for a page rather than for the text it carries, so most of it is ground.
const SHEET: (usize, usize) = (420, 40);

/// The label the first line opens with, before its token, and the second line every page
/// carries: plain words either side of the token, so the reading has words that are not it.
const LABEL: &str = "SIM2REAL";
const PLAIN: &str = "TEXTRACT     CHECK";

/// One page of the table: which pairs the token sets adjacent, the face and size it is drawn at,
/// and how it was enlarged.
struct Row {
    case: &'static str,
    token: &'static str,
    face: &'static [u8],
    size: f32,
    larger: u32,
    filter: image::imageops::FilterType,
}

/// The pages the rule is asserted over.
///
/// Every token is eight characters of [`ALPHABET`] — the alphabet a caller picks a
/// machine-readable token from — so each sets seven ordered pairs of it side by side.
fn rows() -> Vec<Row> {
    use image::imageops::FilterType::{CatmullRom, Lanczos3};
    vec![
        Row {
            // A diagonal letterform set against a round figure, the pair whose ink stands
            // nearest of any this alphabet can set: the foot of the V reaches in under the bowl
            // of the 6.
            case: "a letter against a figure",
            token: "XGV6TNA7",
            face: ttf_noto_sans::REGULAR,
            size: 28.0,
            larger: 6,
            filter: Lanczos3,
        },
        Row {
            case: "diagonals set against figures throughout",
            token: "V2N4K6W4",
            face: ttf_noto_sans::REGULAR,
            size: 28.0,
            larger: 6,
            filter: Lanczos3,
        },
        Row {
            // Nothing but diagonals, in a face the bank holds no cut of: every pair of them
            // leaves facing slopes that meet near the foot of the line or near its top.
            case: "diagonals beside diagonals, in another grotesque",
            token: "AVWXYZ27",
            face: dejavu::sans::regular(),
            size: 28.0,
            larger: 6,
            filter: Lanczos3,
        },
        Row {
            // Letterforms with overhanging arms, a size down and enlarged by another filter,
            // which leaves the strokes a ramp of its own width.
            case: "overhanging arms, enlarged by a Catmull-Rom filter",
            token: "7T4LJ5F2",
            face: ttf_noto_sans::REGULAR,
            size: 24.0,
            larger: 6,
            filter: CatmullRom,
        },
        Row {
            // The widest capitals the alphabet holds, set a size up and enlarged less: a run of
            // them is the widest run of ink a word of this alphabet leaves.
            case: "the widest capitals, five times larger",
            token: "MWNHKXVA",
            face: ttf_noto_sans::REGULAR,
            size: 32.0,
            larger: 5,
            filter: Lanczos3,
        },
        Row {
            // Figures alone: a face sets them on one advance, so two of them stand as close as
            // the widest of them is wide.
            case: "figures alone",
            token: "23456789",
            face: dejavu::sans::regular(),
            size: 30.0,
            larger: 6,
            filter: Lanczos3,
        },
        Row {
            // The nearest pair of all, set four times over and enlarged further than any row
            // above: the loss the rule forbids would take half the word.
            case: "one pair repeated, eight times larger",
            token: "V6V6V6V6",
            face: dejavu::sans::regular(),
            size: 26.0,
            larger: 8,
            filter: Lanczos3,
        },
    ]
}

/// RULE: a reading carries one character per drawn glyph, so two adjacent glyphs are never
/// reported as one character — whichever letterforms they are, and however near their ink stands
/// after the page was enlarged.
#[test]
fn adjacent_glyphs_are_read_as_one_character_each() {
    for row in rows() {
        // Every token is drawn from the alphabet a caller picks a machine-readable token from,
        // so a row that drew a character outside it would assert something else.
        assert!(
            row.token
                .bytes()
                .all(|byte| ALPHABET.contains(&byte)),
            "case {:?}: the token {:?} is set from the token alphabet",
            row.case,
            row.token
        );
        let label = format!("{LABEL}     {}", row.token);
        let lines = [label.as_str(), PLAIN];
        let case = format!(
            "{:?}: {:?} at {} pixels, enlarged {} times with {:?}",
            row.case, row.token, row.size, row.larger, row.filter
        );
        let page =
            enlarged_outline_sheet(&lines, row.face, row.size, SHEET, row.larger, row.filter);
        let read = read_raster(&page, ImageFormat::Png)
            .unwrap_or_else(|error| panic!("case {case}: the page must be read, got {error:?}"));
        // The characters of each line, and the COUNT of them: a run of ink taken for one glyph
        // where the page drew two leaves a line shorter than the line drawn, carrying a character
        // the page never drew, which is what an equal count rules out. WHERE a line divides into
        // its words is the separation rule's ([`super::separated_words`]), not this one's, so
        // the lines are compared with their whitespace left out.
        let found: Vec<String> = read.text.lines().map(characters).collect();
        let drawn: Vec<String> = lines.iter().map(|line| characters(line)).collect();
        assert_eq!(
            found, drawn,
            "case {case}: the characters drawn must be the characters read, got {:?}",
            read.text
        );
        for (found, drawn) in found.iter().zip(drawn.iter()) {
            assert_eq!(
                found.chars().count(),
                drawn.chars().count(),
                "case {case}: the line {drawn:?} was drawn with {} glyphs, so it is read as that \
                 many characters, got {found:?} of {}",
                drawn.chars().count(),
                found.chars().count()
            );
        }
        assert!(
            read.confidence > 0.0 && read.confidence <= 100.0,
            "case {case}: the confidence reported must be the score those characters were read \
             with, got {}",
            read.confidence
        );
    }
}
