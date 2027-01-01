// SPDX-License-Identifier: CC0-1.0

//! Reading a page whose bowl carries a TAIL AT ITS FOOT, end to end through the operation a
//! document-reading client calls.
//!
//! The rule under test, over a table of pages rather than one recorded page: `Block$Text` is "the
//! word or line of text that's recognized by Amazon Textract", so for a legible raster page
//! drawing ASCII words every `WORD` block's Text carries exactly the characters drawn — and a
//! letter a face draws as a BOWL AND A TAIL is that letter wherever the face sets the tail, below
//! the baseline under the bowl or across the foot of it inside the capital height, while a letter
//! drawn as that bowl ALONE is the bowl's.
//!
//! Why such a page is where that goes wrong: a tail is a stroke a twentieth of the letter's own ink,
//! and every measure taken over the two grids compares a mark with a character's cut WHERE THAT CUT
//! LAYS ITS INK. A page set in a face that sets its tail at the foot of the bowl, matched against
//! cuts that set theirs below the baseline, therefore carries the tail where those cuts draw ground
//! and ground where they draw the tail: the one stroke that tells the two letters apart counts
//! AGAINST the letter that has it, twice over, while the letter drawn around the bare bowl is met
//! by the whole of the mark's own ring — the greater part of either grid. The page then comes back
//! with the letter it never drew, and nothing downstream recovers it, since the word a mark stands
//! in is read off the characters the ink named.
//!
//! The rows differ along what the rule generalises over: where the face sets the tail (at the foot
//! inside the capital height, below the baseline, and no tail at all), the face the page is set in
//! (the proportional face the recogniser holds cuts of, and a sans-serif it holds none of), the
//! size it is set at, and where in the word the letter stands. Every page is rendered here from
//! known text, so each assertion is a round trip through real pixels: the bowl is drawn by the face
//! itself and the tail is drawn against it, which is how a face that cuts one draws the letter.

use image::{GrayImage, ImageFormat, Luma};
use serde_json::json;

use crate::document_extraction::{blocks_of, call, harness};
use crate::raster_documents::{raster_document, texts_of};

/// The level of the page's ground, and of its ink: a light page carrying dark text.
const GROUND: f32 = 245.0;

/// How thick the tail is drawn, as a share of the bowl's own height: a face cuts a tail about as
/// thick as the ring it stands against, and a grotesque sets that ring about an eighth of the
/// letter's height.
const TAIL_THICK: f32 = 0.125;

/// Where a face sets the tail of the letterform it draws as a bowl AND A TAIL.
#[derive(Clone, Copy, Debug)]
enum Tail {
    /// Nowhere: the bowl drawn alone, which is the other letter of the pair.
    None,
    /// Across the FOOT of the bowl, inside the capital height — the cut no face of the bank sets
    /// its tail the way of.
    AtTheFoot,
    /// Clear BELOW the baseline under the bowl, which is how the faces the bank holds cut it.
    BelowTheBaseline,
}

/// One row of the table.
struct Row {
    /// The face the page is set in.
    name: &'static str,
    face: &'static [u8],
    /// The size it is set at, in pixels.
    size: f32,
    /// The word as the page draws its bowls, and where in it the tailed bowl stands.
    drawn: &'static str,
    at: usize,
    /// The same word with that bowl read as the letter the tail makes of it.
    tailed: &'static str,
}

/// The rows: both proportional faces, at the sizes a document's own words are set at, with the
/// bowl standing first in its word and inside it — the second of those words setting another bowl
/// beside the tailed one, which the same reading must report as the bare letter it is.
fn rows() -> Vec<Row> {
    let words: &[(&'static str, usize, &'static str)] =
        &[("OUILT", 0, "QUILT"), ("TOROUE", 3, "TORQUE")];
    let faces: &[(&'static str, &'static [u8])] = &[
        ("the reference face", ttf_noto_sans::REGULAR),
        ("another sans-serif", dejavu::sans::regular()),
    ];
    let mut rows = Vec::new();
    for (name, face) in faces {
        for size in [26.0f32, 38.0] {
            for (drawn, at, tailed) in words {
                rows.push(Row {
                    name,
                    face,
                    size,
                    drawn,
                    at: *at,
                    tailed,
                });
            }
        }
    }
    rows
}

/// Lay `coverage` of a stroke's ink over the page at `x`, `y`, as a rasteriser does: the ink the
/// pixel already carries, or the ink this stroke leaves there, whichever is the darker.
fn lay(page: &mut GrayImage, x: isize, y: isize, coverage: f32) {
    if x < 0 || y < 0 || x >= page.width() as isize || y >= page.height() as isize {
        return;
    }
    let (x, y) = (x as u32, y as u32);
    let held = page.get_pixel(x, y).0[0];
    let level = (GROUND * (1.0 - coverage.clamp(0.0, 1.0))).round() as u8;
    page.put_pixel(x, y, Luma([held.min(level)]));
}

/// Draw one stroke of a letterform onto the page: the run of ink `thick` pixels across between
/// `from` and `to`, with the anti-aliased edge a rasteriser leaves on it.
fn stroke(page: &mut GrayImage, from: (f32, f32), to: (f32, f32), thick: f32) {
    let radius = thick / 2.0;
    let (step_x, step_y) = (to.0 - from.0, to.1 - from.1);
    let length = (step_x * step_x + step_y * step_y).max(f32::EPSILON);
    let (left, right) = (from.0.min(to.0) - thick, from.0.max(to.0) + thick);
    let (top, bottom) = (from.1.min(to.1) - thick, from.1.max(to.1) + thick);
    for y in top.floor() as isize..=bottom.ceil() as isize {
        for x in left.floor() as isize..=right.ceil() as isize {
            let (at_x, at_y) = (x as f32 + 0.5, y as f32 + 0.5);
            // How far along the segment this pixel's own centre stands, and how far off it.
            let along =
                (((at_x - from.0) * step_x + (at_y - from.1) * step_y) / length).clamp(0.0, 1.0);
            let (near_x, near_y) = (from.0 + along * step_x, from.1 + along * step_y);
            let apart = ((at_x - near_x).powi(2) + (at_y - near_y).powi(2)).sqrt();
            lay(page, x, y, radius + 0.5 - apart);
        }
    }
}

/// The page `line` drawn in `face` at `size`, with the bowl standing `at` in it given `tail`.
///
/// The letters are the face's own, rasterised by `fontdue` with the metrics that advance the pen by
/// each glyph's own width; the tail is drawn against the bowl the face drew, which is how a face
/// that cuts the tailed letter draws it — a stroke leaving the inside of the bowl at its foot and
/// crossing the ring there.
fn page_of(line: &str, face: &[u8], size: f32, at: usize, tail: Tail) -> GrayImage {
    let font =
        fontdue::Font::from_bytes(face, fontdue::FontSettings::default()).expect("the face parses");
    let metrics = font
        .horizontal_line_metrics(size)
        .expect("the face sets its lines");
    let margin = (size * 1.5).ceil() as usize;
    let width = margin * 2
        + line
            .chars()
            .map(|ch| font.metrics(ch, size).advance_width.ceil() as usize)
            .sum::<usize>();
    let height = margin * 2 + metrics.new_line_size.ceil() as usize;
    let mut page = GrayImage::from_pixel(width as u32, height as u32, Luma([GROUND as u8]));
    let baseline = margin as f32 + metrics.ascent.ceil();
    let mut pen = margin as f32;
    let mut bowl = None;
    for (index, ch) in line.chars().enumerate() {
        let (glyph, bitmap) = font.rasterize(ch, size);
        // `ymin` is how far the foot of the glyph's ink box stands above the baseline, so its top
        // row is that much more than its height above it.
        let left = pen + glyph.xmin as f32;
        let top = baseline - (glyph.height as f32 + glyph.ymin as f32);
        for y in 0..glyph.height {
            for x in 0..glyph.width {
                let coverage = bitmap[y * glyph.width + x];
                if coverage == 0 {
                    continue;
                }
                lay(
                    &mut page,
                    left as isize + x as isize,
                    top as isize + y as isize,
                    f32::from(coverage) / 255.0,
                );
            }
        }
        if index == at {
            bowl = Some((left, top, glyph.width as f32, glyph.height as f32));
        }
        pen += font.metrics(ch, size).advance_width;
    }
    let (left, top, wide, deep) = bowl.expect("the line carries the bowl the row names");
    // The tail: a stroke leaving the ground the bowl encloses at its lower right and crossing the
    // ring there, carried as far as the face sets it.
    let from = (left + 0.68 * wide, top + 0.60 * deep);
    let to = match tail {
        Tail::None => return page,
        Tail::AtTheFoot => (left + 0.92 * wide, top + 0.92 * deep),
        Tail::BelowTheBaseline => (left + 1.05 * wide, top + 1.20 * deep),
    };
    stroke(&mut page, from, to, TAIL_THICK * deep);
    page
}

/// What `page` reads as through `DetectDocumentText`: the `WORD` blocks it reports.
async fn read_as(page: &GrayImage, case: &str) -> Vec<String> {
    let router = harness();
    let (status, body) = call(
        &router,
        "DetectDocumentText",
        &json!({ "Document": raster_document(page, ImageFormat::Png) }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case}: a legible page in a format Textract reads must be read, got {status} with \
         {body}"
    );
    texts_of(&blocks_of(&body), "WORD")
}

/// RULE: a word whose bowl carries a tail AT ITS FOOT, inside the capital height, is reported with
/// the letter that bowl and tail draw — not with the letter the bare bowl draws.
#[tokio::test]
async fn a_tail_at_the_foot_of_a_bowl_is_read_as_the_tailed_letter() {
    for row in rows() {
        let case = format!(
            "{:?} with a tail at the foot of the bowl standing {} in it, in {} at {} pixels",
            row.drawn, row.at, row.name, row.size
        );
        let page = page_of(row.drawn, row.face, row.size, row.at, Tail::AtTheFoot);
        let read = read_as(&page, &case).await;
        assert_eq!(
            read,
            vec![row.tailed.to_string()],
            "case {case}: the page draws that bowl with a tail at its foot, so the word reported \
             is {:?}",
            row.tailed
        );
    }
}

/// RULE: the same letter with its tail set BELOW THE BASELINE, which is where the faces the
/// recogniser holds cuts of set it, reads as that same letter.
#[tokio::test]
async fn a_tail_below_the_baseline_is_read_as_the_tailed_letter() {
    for row in rows() {
        let case = format!(
            "{:?} with a tail below the baseline under the bowl standing {} in it, in {} at {} \
             pixels",
            row.drawn, row.at, row.name, row.size
        );
        let page = page_of(row.drawn, row.face, row.size, row.at, Tail::BelowTheBaseline);
        let read = read_as(&page, &case).await;
        assert_eq!(
            read,
            vec![row.tailed.to_string()],
            "case {case}: the page draws that bowl with a tail below its baseline, so the word \
             reported is {:?}",
            row.tailed
        );
    }
}

/// RULE, the other way about: the same word with that bowl drawn ALONE is reported with the
/// letter the bare bowl draws, so the tail is read off the ink that carries one and nothing else.
#[tokio::test]
async fn a_bowl_drawn_alone_is_read_as_the_bare_letter() {
    for row in rows() {
        let case = format!(
            "{:?} with the bowl standing {} in it drawn alone, in {} at {} pixels",
            row.drawn, row.at, row.name, row.size
        );
        let page = page_of(row.drawn, row.face, row.size, row.at, Tail::None);
        let read = read_as(&page, &case).await;
        assert_eq!(
            read,
            vec![row.drawn.to_string()],
            "case {case}: the page draws that bowl alone, so the word reported is {:?}",
            row.drawn
        );
    }
}
