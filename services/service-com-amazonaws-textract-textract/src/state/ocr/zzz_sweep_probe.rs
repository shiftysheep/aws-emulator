// SPDX-License-Identifier: CC0-1.0

//! Reading the letterforms a face draws around a BOWL, off the recogniser itself.
//!
//! THE RULE UNDER TEST: `Block$Text` is "the word or line of text that's recognized by Amazon
//! Textract", so the characters reported are the characters the page DREW — and the letterforms a
//! face draws around a bowl are the ones a comparison of two grids tells apart worst. A `C`, a
//! `G`, a `Q`, an `O` and a `D` lay most of their ink in the same cells: what separates them is the
//! ONE stroke each of them is drawn with and the next is not — the stroke that closes a bowl, the
//! bar that crosses it, the tail at its foot, the flat side — so a reading that leans on the share
//! of the ink two grids have in common names one of them for another, and a page of ordinary words
//! comes back spelling what it never drew.
//!
//! The rows differ along what the rule generalises over: the FAMILY the page is set in, the size it
//! is set at, from a form's body text to a heading, and whether its strokes kept their anti-aliased
//! edge or arrived as bare ink. Every page is rendered here from known text, so each assertion is a
//! round trip through real pixels.
//!
//! TODO: this file belongs at `src/state/ocr/round_letterforms.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added it
//! could create a file but not rename one. Rename it and drop the override on the next touch of
//! this module.

use super::serif_pages::reads_as_drawn;

/// The words the rule is asserted over: runs of the capitals a face draws around a bowl, each
/// standing beside the letterform it is nearest — a `C` beside the `O` its ink lies inside, a `G`
/// beside the `C` its bar closes, a `Q` beside the `O` its tail hangs from, a `D` beside both.
const WORDS: &[&str] = &["COCOA DOCK", "GOOD CARGO", "QUOTA BRONZE"];

/// RULE: a page of those words reads as the characters it was drawn with, in the grotesque the
/// bank holds and in the serif beside it, at the sizes a document sets its own text at.
#[test]
fn a_page_of_round_letterforms_reads_as_the_characters_drawn() {
    // (what the case is, the face, the size, whether the page arrived as bare ink)
    let cases: [(&str, &[u8], f32, bool); 6] = [
        ("the grotesque at the size a form's body text is set at", ttf_noto_sans::REGULAR, 18.0, false),
        ("the grotesque at the size a document's text is set at", ttf_noto_sans::REGULAR, 26.0, false),
        ("the grotesque at the size a heading is set at", ttf_noto_sans::REGULAR, 44.0, false),
        ("the serif at the size a document's text is set at", dejavu::serif::regular(), 26.0, false),
        ("the serif at the size a heading is set at", dejavu::serif::regular(), 44.0, false),
        ("the serif as bare ink", dejavu::serif::regular(), 26.0, true),
    ];
    for (case, face, size, bilevel) in cases {
        reads_as_drawn(case, WORDS, face, size, bilevel);
    }
}
