// SPDX-License-Identifier: CC0-1.0

//! The STROKE a face draws at the FOOT of a letterform's bowl, over the bank's own cuts.
//!
//! The rule under test: a letterform drawn as a bowl ALONE — the ring of an `O`, of a `0`, of an
//! `o` — is drawn alike on both sides of its own centre whatever stress the face cuts it with,
//! while a letterform drawn as that bowl AND A TAIL reaches further across at the foot of the bowl,
//! where that tail stands. So [`super::bowl_of`] measures a stroke at the foot of every cut of
//! every face that draws one — whatever raster or weight the face cuts it at, and WHEREVER below
//! its bowl the face sets it — and measures none at the foot of the cuts drawn as a bare bowl.
//!
//! The characters: the ASCII letterforms the bank's own faces draw as a ring alone, and the ones
//! they draw as that ring carrying a stroke of its own at its foot — the tail of a `Q`, of a `q`,
//! the stem of a `p`. The letterforms whose own stroke stands at the SIDE of the bowl or OVER it —
//! the flat side of a `D`, the ascender of a `b`, the bar of an `e`, the spine of a `6` — are
//! asserted neither way: what those are, is what the grids, the counts of [`super::shape_of`] and
//! the sides of [`super::sides_of`] measure over the whole of the letter.

use super::*;

/// The letterforms a face draws as a bowl drawn ALONE.
const BARE: &[char] = &['O', '0', 'o'];

/// The letterforms a face draws as a bowl carrying a stroke of its own at its FOOT, wherever below
/// the bowl it sets that stroke: across the foot of it inside the capital height, or clear below
/// the baseline under it.
const TAILED: &[char] = &['Q', 'q', 'p'];

/// The cut of `ch` each face of the bank draws, with the face's own number.
fn cuts(ch: char) -> Vec<(usize, &'static Mark)> {
    bank()
        .iter()
        .find(|glyph| glyph.ch == ch)
        .map(|glyph| glyph.faces.iter().map(|cut| (cut.face, &cut.ink)).collect())
        .unwrap_or_default()
}

/// RULE: every cut of the bank that draws a tail at the foot of its bowl is measured as carrying
/// one.
#[test]
fn a_cut_that_draws_a_tail_at_the_foot_of_its_bowl_is_measured_as_carrying_one() {
    for ch in TAILED {
        let mut measured = 0usize;
        for (face, cut) in cuts(*ch) {
            if !cut.is_a_bowl() {
                continue;
            }
            measured += 1;
            assert!(
                cut.carries_a_tail(),
                "case {ch:?} as face {face} cuts it: the face draws a stroke at the foot of this \
                 letterform's bowl, so the ink reaches further across there than in the direction \
                 opposite it, expected more than {TAIL} of the ring's girth and more than \
                 {BOWL_EDGE} cells, got {:.3} and {:.2}",
                cut.bowl.tail, cut.bowl.cells
            );
        }
        assert!(
            measured > 0,
            "case {ch:?}: the bank cuts this character at rasters large enough to measure the ink \
             around its bowl, got none"
        );
    }
}

/// RULE: every cut of the bank that draws its bowl ALONE is measured as carrying no such stroke,
/// however the face modulates that bowl.
#[test]
fn a_cut_that_draws_its_bowl_alone_is_measured_as_carrying_no_tail() {
    for ch in BARE {
        let mut measured = 0usize;
        for (face, cut) in cuts(*ch) {
            if !cut.is_a_bowl() {
                continue;
            }
            measured += 1;
            assert!(
                cut.is_a_bare_bowl(),
                "case {ch:?} as face {face} cuts it: the face draws this letterform as a ring \
                 alone, so the foot of its bowl reaches no further across than the direction \
                 opposite it, expected at most {TAIL} of the ring's girth, got {:.3} over {:.2} \
                 cells",
                cut.bowl.tail, cut.bowl.cells
            );
        }
        assert!(
            measured > 0,
            "case {ch:?}: the bank cuts this character at rasters large enough to measure the ink \
             around its bowl, got none"
        );
    }
}

/// RULE: inside ONE face, which of the two letterforms a bowl and a bowl with a tail are is the
/// tail, at every raster and weight the bank cuts that face at — and the measure does not ask
/// WHERE below the bowl the face sets it, so the cut whose tail descends furthest and the cut
/// whose ink stays nearest its own capital height are both measured as carrying one.
#[test]
fn one_face_draws_its_bowl_and_its_tailed_bowl_apart() {
    let mut faces = 0usize;
    for (face, bowl) in cuts('O') {
        let Some((_, tailed)) = cuts('Q').into_iter().find(|(held, _)| *held == face) else {
            continue;
        };
        if !bowl.is_a_bowl() || !tailed.is_a_bowl() {
            continue;
        }
        faces += 1;
        assert!(
            tailed.carries_a_tail() && bowl.is_a_bare_bowl(),
            "case face {face}, whose tailed bowl stands {:.2} capital heights tall against the \
             bare bowl's {:.2}: one face draws the two letterforms apart by the tail alone, \
             expected the tailed one to measure more than {TAIL} and the bare one at most that, \
             got {:.3} and {:.3}",
            tailed.height,
            bowl.height,
            tailed.bowl.tail,
            bowl.bowl.tail
        );
    }
    assert!(
        faces > 1,
        "the bank holds several faces cutting both letterforms at a raster large enough to \
         measure, got {faces}"
    );
}
