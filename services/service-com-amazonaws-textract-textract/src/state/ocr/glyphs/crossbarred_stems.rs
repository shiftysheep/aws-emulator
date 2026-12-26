// SPDX-License-Identifier: CC0-1.0

//! Which character a mark that is a STEM AND ONE STROKE MORE is read as, off the ink itself.
//!
//! The rule under test: a character a face draws as a stem AND ONE STROKE MORE — the crossbar of
//! a `t` or an `f`, the shoulder of an `r` — is that character and not the bare stem its ink is
//! nearly all of, however short the page's own rendering left that one stroke. What makes it hard
//! is that the stroke covers a fraction of the frame the grids are compared on and the blur that
//! lets a stroke landing half a cell off its template's still meet it spreads that fraction over
//! the cells beside it, so every measure taken over the grids puts such a mark as near a bare
//! stem as the character it was drawn as — and a bare stem inside a word is read as the letter its
//! ink is nearest ([`super::super::settle_stems`]), which is the bare stem again. Where the ink
//! WIDENS is what separates them ([`super::profile_of`]).
//!
//! The ink of each row is laid out here rather than taken off a page, as
//! [`super::counted_ink`]'s is, so that what varies between rows is only what the rule
//! generalises over: how tall the letter stands in the pixels of its own raster, HOW WIDE ITS OWN
//! STEM stands there, how far the stroke beside that stem reaches, how far down the stem it
//! stands, and whether it is there at all. The stem's width is an axis of its own because a
//! stroke beside a stem and the stem itself are two strokes of ONE face at one size: what the
//! crossbar reaches past the stem is a share of that stem's own width, so the same crossbar
//! covers a smaller share of the letter's HEIGHT the more heavily the face cut its stems and the
//! larger the raster it was drawn at. A page's own rendering of such a letter is read end to end
//! by `tests/all/crossbarred_stems.rs`.
//!
//! The counter-rows are the bare stems: ink that is a stem and nothing more stays OPEN for the
//! word it stands in to settle ([`super::StemSet`]), since a face draws its capital i, its small
//! l, its figure one and its bar as that same bar but for a serif, a foot or a flag.

use super::*;

/// Where the ink of these rows stands: the column the stem is drawn in, and the row its foot
/// stands on. Any column and row do; the frame a mark is measured in is its line's.
const STEM: isize = 16;
const BASELINE: isize = 50;

/// The ink of one letter drawn as a stem and one stroke more, as a face cuts it: a stem `stem`
/// pixels across standing `cap` rows tall on the baseline, with a stroke `bar` pixels wide and one
/// row tall crossing it `down` rows below its top, and a foot of `foot` pixels on its last row.
///
/// `bar` no wider than `stem` is the bare stem itself: the stroke is then the stem's own columns
/// and nothing stands beside it.
fn stem_and_one_stroke(
    cap: usize,
    stem: usize,
    bar: usize,
    down: usize,
    foot: usize,
) -> impl Fn(isize, isize) -> f32 {
    move |x: isize, y: isize| {
        let top = BASELINE - cap as isize;
        if y < top || y >= BASELINE {
            return 0.0;
        }
        if (STEM..STEM + stem as isize).contains(&x) {
            return 1.0;
        }
        let half = (bar as isize - stem as isize) / 2;
        if y == top + down as isize && (STEM - half..STEM + stem as isize + half).contains(&x) {
            return 1.0;
        }
        if y == BASELINE - 1 && (STEM..STEM + foot as isize).contains(&x) {
            return 1.0;
        }
        0.0
    }
}

/// That ink measured in the frame of the line it stands on, whose capitals are `cap` pixels tall.
fn measured(cap: usize, stem: usize, bar: usize, down: usize, foot: usize) -> Mark {
    let ink = stem_and_one_stroke(cap, stem, bar, down, foot);
    let half = (bar as isize - stem as isize) / 2;
    let left = half.max(0);
    let right = (stem as isize + half - 1).max(foot as isize - 1);
    Mark::measure(
        &ink,
        (
            (STEM - left) as usize,
            (STEM + right) as usize,
            (BASELINE - cap as isize) as usize,
            (BASELINE - 1) as usize,
        ),
        Line {
            baseline: BASELINE as f32,
            cap: cap as f32,
        },
    )
}

/// One row of the table: the letter's own raster, and whether the stroke beside its stem is there.
struct Drawn {
    /// How tall the letter stands, in the pixels of the raster it was drawn at.
    cap: usize,
    /// How wide its own stem stands, in those pixels.
    stem: usize,
    /// How far the stroke beside its stem reaches, in those pixels; the stem's own width is the
    /// bare stem.
    bar: usize,
    /// How far below the letter's top that stroke stands, in those pixels.
    down: usize,
    /// How far the letter's foot reaches on its last row, in those pixels.
    foot: usize,
}

/// The rows: a stem carrying a stroke of its own at the rasters a page of small text is set at,
/// and the bare stems beside them.
///
/// The crossbar of a `t` of a bitmap face is ONE row of its raster and reaches a pixel or so
/// either side of the stem, which is the ink this rule is about; the rows vary that reach, the row
/// it stands in and the letter's own height, since the rule holds however short a rendering left
/// it. They start at the raster a letter is legible at: a letter standing six or seven pixels tall
/// sets its crossbar and the flag of a figure one in the same row of the same two columns, and
/// nothing about such ink tells those two apart. The row the crossbar stands in is the upper third
/// of the stem, which is where a face sets the x-height its crossbar crosses at.
const DRAWN: &[Drawn] = &[
    Drawn { cap: 8, stem: 1, bar: 3, down: 2, foot: 2 },
    Drawn { cap: 9, stem: 1, bar: 3, down: 2, foot: 2 },
    Drawn { cap: 10, stem: 1, bar: 3, down: 3, foot: 2 },
    Drawn { cap: 12, stem: 1, bar: 3, down: 3, foot: 2 },
    Drawn { cap: 14, stem: 1, bar: 3, down: 4, foot: 2 },
    Drawn { cap: 14, stem: 1, bar: 5, down: 4, foot: 2 },
    // A stem the page drew SEVERAL pixels across, which is what a letter standing a couple of
    // dozen pixels tall is drawn with — carrying a crossbar that reaches one stroke of the same
    // face past it, which is as far as a face cuts one. What a stroke beside a stem reaches past
    // it is a share of that stem's own width, so these rows reach a smaller share of the letter's
    // HEIGHT than a one-pixel stem's crossbar does, and they are the same crossbar.
    Drawn { cap: 20, stem: 3, bar: 5, down: 6, foot: 4 },
    Drawn { cap: 24, stem: 3, bar: 5, down: 7, foot: 4 },
    Drawn { cap: 30, stem: 5, bar: 11, down: 9, foot: 6 },
];

/// The same rasters with NO stroke beside the stem: the bare stems, which no rule here moves.
const BARE: &[Drawn] = &[
    Drawn { cap: 8, stem: 1, bar: 1, down: 2, foot: 1 },
    Drawn { cap: 9, stem: 1, bar: 1, down: 2, foot: 1 },
    Drawn { cap: 9, stem: 1, bar: 1, down: 2, foot: 2 },
    Drawn { cap: 12, stem: 1, bar: 1, down: 3, foot: 1 },
    Drawn { cap: 14, stem: 1, bar: 1, down: 4, foot: 2 },
    // The same stems the page drew several pixels across: a stem is a stem however heavily the
    // face cut it.
    Drawn { cap: 24, stem: 3, bar: 3, down: 7, foot: 3 },
    Drawn { cap: 26, stem: 4, bar: 4, down: 8, foot: 4 },
];

/// RULE: a mark whose ink is a stem CARRYING A STROKE OF ITS OWN clear of either end is read as a
/// character a face draws with that stroke — never as one of the bare stems, and never left for
/// the word it stands in to settle, which is what reads it as the bare stem again.
#[test]
fn a_stem_carrying_a_stroke_is_not_read_as_a_bare_stem() {
    for row in DRAWN {
        let case = format!(
            "a stem {} pixels tall and {} across carrying a stroke {} wide {} rows down",
            row.cap, row.stem, row.bar, row.down
        );
        let mark = measured(row.cap, row.stem, row.bar, row.down, row.foot);
        assert!(
            mark.carries_a_spur(),
            "case {case}: the ink carries a stroke of its own beside its upright, so the \
             measurement must find one; its upright is {:.2} and its bands are {:?}",
            mark.profile.upright,
            mark.profile.bands,
        );
        let named = name_mark(&mark).unwrap_or_else(|| {
            panic!("case {case}: a legible letter must be named some character")
        });
        assert!(
            !STEMS.contains(&named.ch),
            "case {case}: expected a character drawn with a stroke beside its stem, got the bare \
             stem {:?}",
            named.ch
        );
        assert!(
            !named.open,
            "case {case}: the ink named a character of its own, so the reading is not left for \
             the word to settle; got {:?} left open",
            named.ch
        );
    }
}

/// The counter-rule: a mark that is a BARE STEM carries no such stroke, is read as one of the
/// stems, and is left OPEN — which of the four it is, is the word's to settle and never the
/// width's.
#[test]
fn a_bare_stem_is_read_as_a_stem_and_left_open() {
    for row in BARE {
        let case = format!("a bare stem {} pixels tall and {} across", row.cap, row.stem);
        let mark = measured(row.cap, row.stem, row.bar, row.down, row.foot);
        assert!(
            !mark.carries_a_spur(),
            "case {case}: ink that is a stem and nothing more carries no stroke beside its \
             upright; its upright is {:.2} and its bands are {:?}",
            mark.profile.upright,
            mark.profile.bands,
        );
        let named = name_mark(&mark)
            .unwrap_or_else(|| panic!("case {case}: a stem must be named some character"));
        assert!(
            STEMS.contains(&named.ch),
            "case {case}: expected one of the bare stems {STEMS:?}, got {:?}",
            named.ch
        );
        assert!(
            named.open,
            "case {case}: which of the stems a bare stem is, is the word's to settle, so the \
             reading must be left open; got {:?} settled",
            named.ch
        );
    }
}

/// A stroke standing at the very END of a stem — the serif of a capital i, the foot of a small l,
/// the flag of a figure one — is no crossbar: it is where a rendering flares a terminal and where
/// a face cuts those strokes, so such a mark is left to the face and the word exactly as a bare
/// stem is.
#[test]
fn a_stroke_at_the_end_of_a_stem_is_not_a_crossbar() {
    for cap in [8usize, 10, 14] {
        let case = format!("a stem {cap} pixels tall whose last row flares");
        // The stroke stands in the mark's own last row: a foot reaching two pixels, with no
        // crossbar anywhere along the stem.
        let mark = measured(cap, 1, 1, 1, 3);
        assert!(
            !mark.carries_a_spur(),
            "case {case}: ink beside the stem at the very end of it is the end of the stem; its \
             upright is {:.2} and its bands are {:?}",
            mark.profile.upright,
            mark.profile.bands,
        );
    }
}
