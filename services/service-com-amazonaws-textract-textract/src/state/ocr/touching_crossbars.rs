// SPDX-License-Identifier: CC0-1.0

//! Reading two letters the page set so tight that one's CROSSBAR runs into the other, off the
//! recogniser itself.
//!
//! THE RULE UNDER TEST: a run of ink that holds more than one character is read as the
//! characters the page drew there, and what a division of such a run costs is the stroke it
//! really severs — which is the ink the column it is taken at carries. What bridges two
//! letters set tight is the halo their own rendering leaves between them, a hair of ink
//! nowhere near a stroke's own weight; charging a whole stroke of the face for such a column
//! costs the division more than either letter is worth, and the pair is then reported as the
//! one character their joined ink is shaped like — a character the page never drew.
//!
//! The pair the pages below are drawn with is a letter whose crossbar reaches over the letter
//! after it (`t` before `e`), which is the pair an ordinary document sets tight: at the raster
//! a document's text is set at, the crossbar's tip and the halo around it bridge the two and
//! the pair arrives as ONE run of inked columns, shaped like a wide letter of its own.
//!
//! The rows span what the rule generalises over: the FACE the page is set in — the reference
//! grotesque, a second grotesque of another family, and the serif face a printed document is
//! set in — the SIZE it is set at, from the smallest raster a document's text is set at up to
//! one large enough that the pair does not touch at all, and how many LINES the page carries,
//! since what one mark of a line may measure is read off the line's own marks.

use super::test_pages::outline_text_page;
use super::*;

/// The line the pair stands in: a word whose `t` and `e` every face below sets tight, and a
/// second word of letters that stand apart, so a page whose runs are divided wrongly is told
/// from one that reads nothing at all.
const SET_TIGHT: &str = "Item Price";

/// The line drawn beside it where a row sets two: an amount, whose own letterforms are the
/// figures.
const AMOUNT: &str = "Widget 10.00";

/// One row: the face a page is set in, the size it is set at, and the lines it draws.
struct Row {
    case: &'static str,
    face: &'static [u8],
    size: f32,
    lines: &'static [&'static str],
}

/// Read each of `rows` and assert every page spells the lines it was drawn from.
fn every_page_reads_as_drawn(rows: &[Row]) {
    for row in rows {
        let page = outline_text_page(row.lines, row.face, row.size);
        let read = read_pixels(&page).unwrap_or_else(|error| {
            panic!(
                "case {:?} at {} pixels: the page must be read, got {error:?}",
                row.case, row.size
            )
        });
        let found: Vec<String> = read
            .text
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<&str>>().join(" "))
            .filter(|line| !line.is_empty())
            .collect();
        let drawn: Vec<String> = row.lines.iter().map(|line| (*line).to_string()).collect();
        assert_eq!(
            found, drawn,
            "case {:?} at {} pixels: the characters drawn must be the characters read, got {:?}",
            row.case, row.size, read.text
        );
    }
}

/// RULE: a page set in the REFERENCE grotesque reads the characters it was drawn with, at the
/// rasters a document's own text is set at.
#[test]
fn a_crossbar_running_into_its_neighbour_reads_as_the_two_letters_drawn() {
    every_page_reads_as_drawn(&[
        Row {
            case: "the reference face, two lines",
            face: ttf_noto_sans::REGULAR,
            size: 11.0,
            lines: &[SET_TIGHT, AMOUNT],
        },
        Row {
            case: "the reference face, two lines",
            face: ttf_noto_sans::REGULAR,
            size: 13.0,
            lines: &[SET_TIGHT, AMOUNT],
        },
        Row {
            case: "the reference face, one line",
            face: ttf_noto_sans::REGULAR,
            size: 12.0,
            lines: &[SET_TIGHT],
        },
        Row {
            case: "the reference face, set large enough that the pair stands apart",
            face: ttf_noto_sans::REGULAR,
            size: 20.0,
            lines: &[SET_TIGHT, AMOUNT],
        },
    ]);
}

/// The same of the OTHER two families of the bank: a second grotesque, and the serif face a
/// printed document is set in.
#[test]
fn the_same_pair_reads_as_drawn_in_the_other_faces_of_the_bank() {
    every_page_reads_as_drawn(&[
        Row {
            case: "another sans-serif, one line",
            face: dejavu::sans::regular(),
            size: 12.0,
            lines: &[SET_TIGHT],
        },
        Row {
            case: "another sans-serif, two lines",
            face: dejavu::sans::regular(),
            size: 14.0,
            lines: &[SET_TIGHT, AMOUNT],
        },
        Row {
            case: "another sans-serif, set large",
            face: dejavu::sans::regular(),
            size: 20.0,
            lines: &[SET_TIGHT, AMOUNT],
        },
        Row {
            case: "a serif face, one line",
            face: dejavu::serif::regular(),
            size: 13.0,
            lines: &[SET_TIGHT],
        },
        Row {
            case: "a serif face, two lines",
            face: dejavu::serif::regular(),
            size: 16.0,
            lines: &[SET_TIGHT, AMOUNT],
        },
        Row {
            case: "a serif face, set large",
            face: dejavu::serif::regular(),
            size: 20.0,
            lines: &[SET_TIGHT, AMOUNT],
        },
    ]);
}
