// SPDX-License-Identifier: CC0-1.0

//! The bowl a letterform leaves OPEN against the counter another letterform closes.
//!
//! THE RULE UNDER TEST: a COUNTER is ground a character's own strokes close around, and a mark
//! that does not enclose one may still be the character that does — a page's own rendering takes
//! detail away from the characters it draws, so the stroke that closes a counter breaks and the
//! counter a pixel across fills in ([`super::STROKE_LOST`]). It may NOT be, where the mark's ink
//! does not even reach across the bowl: ground that runs clear out of the letterform over bands of
//! the mark's own height is no counter a rendering filled and no ring it broke — a ring broken over
//! a notch is counted closed ([`super::regions_of`]) and a counter that filled fills with ink —
//! but a bowl the letterform is drawn OPEN. The character drawn around a closed counter then has
//! to account for the whole of it, which is what tells a `C` from the `O` its ink lies inside: over
//! a bank of a few dozen faces, SOME face's `O` meets the ink of a `C` whose terminals its own face
//! draws long more closely than any face's `C` does, and the words of a page set in such a face
//! come back spelling what the page never drew.
//!
//! The rows differ along what the rule generalises over: HOW the counter came to be missing — drawn
//! open at the side, left open by a dropped row, filled in by the rendering, open across the top —
//! and which side of the mark the opening falls on. The inks are the ones
//! [`super::notched_counters`] lays out for the counting itself, measured here as a mark of a page
//! is.
//!
//! TODO: this file belongs at `src/state/ocr/glyphs/open_bowls.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added it
//! could create a file but not rename one. Rename it and drop the override on the next touch of
//! this module.

use super::notched_counters::{ring, Side};
use super::*;

/// The cells of the square the inks are laid out on that the ring itself stands on, as
/// [`super::notched_counters`] lays them out.
const RING_FROM: usize = 3;
const RING_TO: usize = 12;

/// The ring with its counter FILLED: what a rendering does to a counter a pixel across, which is
/// the one way a mark that is a character drawn around a counter carries none.
fn filled(scale: usize) -> (impl Fn(isize, isize) -> f32, (usize, usize)) {
    let ink = move |x: isize, y: isize| -> f32 {
        if x < 0 || y < 0 {
            return 0.0;
        }
        let (column, row) = (x as usize / scale, y as usize / scale);
        let inside =
            (RING_FROM..=RING_TO).contains(&column) && (RING_FROM..=RING_TO).contains(&row);
        if inside {
            1.0
        } else {
            0.0
        }
    };
    (ink, (RING_FROM * scale, (RING_TO + 1) * scale - 1))
}

/// One ink measured as a mark of a page is: in the frame of the line it stands on, which for
/// these inks is the square they are laid out on.
fn mark_of(ink: &impl Fn(isize, isize) -> f32, (from, to): (usize, usize)) -> Mark {
    let line = Line {
        baseline: (to + 1) as f32,
        cap: (to + 1 - from) as f32,
    };
    Mark::measure(ink, (from, to, from, to), line)
}

/// RULE: a counter the character closes is charged to it in full where the mark's ink stands
/// CLEAR of that bowl, and half — what a page's rendering may have taken — where the mark's own
/// ink reaches across it after all.
#[test]
fn a_bowl_drawn_open_is_not_a_counter_the_rendering_took() {
    // (what the case is, how many cells of the side the rendering left out, which side, whether
    //  the character drawn around a counter must account for the whole of it)
    let cases: [(&str, usize, Side, bool); 6] = [
        ("a closed ring", 0, Side::Right, false),
        ("a ring a dropped row left a gap in", 1, Side::Right, false),
        ("the same gap on its other side", 1, Side::Left, false),
        // A bowl the letterform is drawn with: the mouth of a `C`, which reaches a fifth of the
        // mark's side even where a face draws it at the smallest raster it is cut at.
        ("a ring drawn open a fifth of its side", 2, Side::Right, true),
        ("a ring drawn open a third of its side", 4, Side::Right, true),
        // Open across the TOP — the bowl of a `U` — is ground the mark's own ink still reaches
        // across in every band of its height, so the counter is left to the rendering as before.
        ("a ring drawn open across its top", 6, Side::Top, false),
    ];
    // Laid out at the size a page of ordinary text draws a character at.
    let scale = 3usize;
    let (closed_ink, closed_box) = ring(scale, 0, Side::Right);
    let closed = mark_of(&closed_ink, closed_box);
    for (case, gap, side, in_full) in cases {
        let (ink, extent) = ring(scale, gap, side);
        let mark = mark_of(&ink, extent);
        let left_open = mark.counters_left_open(&closed);
        assert_eq!(
            left_open > 0.0,
            in_full,
            "case {case:?}, {gap} cells left out of its {side:?}: the counter the closed ring \
             encloses must be charged {} the mark's ink stands clear of, got {left_open}",
            if in_full { "as a bowl" } else { "as none" }
        );
        // And what the charge comes to: the whole of a counter where the bowl stands open, and
        // the half a counter the rendering may have taken costs where it does not.
        let charged = mark.shape_apart(&closed);
        let expected = if in_full {
            1.0
        } else if mark.shape.holes < closed.shape.holes {
            STROKE_LOST
        } else {
            0.0
        };
        assert!(
            (charged - expected).abs() < 1e-3,
            "case {case:?}: the closed ring must be charged {expected} for this ink, got {charged}"
        );
    }
    // The counter the rendering FILLED is the case the ink itself answers: there is no ground
    // inside the mark at all, so nothing of the bowl stands open and the character drawn around a
    // counter keeps the allowance its rendering earns it.
    let (filled_ink, filled_box) = filled(scale);
    let filled_mark = mark_of(&filled_ink, filled_box);
    assert_eq!(
        filled_mark.counters_left_open(&closed),
        0.0,
        "a counter the rendering filled in is no bowl the letterform stands open, got {}",
        filled_mark.counters_left_open(&closed)
    );
}
