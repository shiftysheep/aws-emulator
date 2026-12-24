// SPDX-License-Identifier: CC0-1.0

//! A document that is a PICTURE is a page with no words, end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: Textract.DetectDocumentText`).
//!
//! THE RULE UNDER TEST: a page's text is what the page's OWN INK spells, so ink the recogniser
//! matched to no character contributes nothing and a frame whose ink is not the ink of
//! characters is read as no word and no line at all. Such a frame is still a PAGE — a document
//! Textract reads is answered 200 with its page's own block whatever the page carries — and the
//! answer holds that block and nothing else, exactly as a page carrying no ink does
//! (`crate::raster_documents::a_raster_with_no_ink_is_a_page_with_no_words`).
//!
//! What makes this the other half of that suite: a picture carries plenty of INK. The dark part
//! of what it shows — a garment, a head of hair, the features of a face — falls into marks of
//! its own along rows of its own, and a bank holding every printable character in a few dozen
//! faces holds a shape some of those marks come near. Coming near is not evidence that a
//! character was drawn, and a document whose ink is a picture's carries no text to lay out.
//!
//! The rows span what the rule generalises over: WHAT the frame holds (filled shapes at several
//! proportions, a photographed subject, an evenly lit empty frame), its SIZE, the GRAIN over it
//! and the raster FORMAT it was submitted in.
//!
//! TODO: this file belongs at `tests/all/documents_that_are_pictures.rs`, which is the suite it
//! is; it stands here only because the tooling that added it could create a file but not rename
//! one. Rename it on the next touch of this suite.

use image::{GrayImage, ImageFormat, Luma};
use serde_json::json;

use crate::document_extraction::{block_type, blocks_of, call, harness, of_type};
use crate::raster_documents::raster_document;

/// The grey a drawn frame is lit between, top and bottom: a photograph is never one flat tone.
const SKY: f32 = 96.0;
const FLOOR: f32 = 132.0;

/// The tones a drawn subject is made of, and the ones a frame of filled shapes is drawn in.
const GARMENT: u8 = 60;
const HAIR: u8 = 40;
const SKIN: u8 = 186;
const FEATURE: u8 = 30;
const PAPER: u8 = 235;
const SHAPE: u8 = 30;

/// A frame lit from top to bottom.
fn lit_frame(width: u32, height: u32) -> GrayImage {
    let mut drawn = GrayImage::new(width, height);
    for y in 0..height {
        let tone = SKY + (FLOOR - SKY) * y as f32 / height as f32;
        for x in 0..width {
            drawn.put_pixel(x, y, Luma([tone as u8]));
        }
    }
    drawn
}

/// The grain of the film over a drawn frame: every pixel perturbed by up to `grain` grey levels
/// either way, drawn from a linear congruential sequence of a fixed seed — so every frame here
/// is the same frame on every host and every run, and nothing is random.
fn grained(drawn: &mut GrayImage, grain: u8) {
    if grain == 0 {
        return;
    }
    let (mut seed, swing) = (0x1234_5678u32, i32::from(grain));
    for pixel in drawn.pixels_mut() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let moved = (seed >> 16) as i32 % (2 * swing + 1) - swing;
        pixel.0[0] = (i32::from(pixel.0[0]) + moved).clamp(0, 255) as u8;
    }
}

/// Fill the ellipse of radii `rx`/`ry` around `(cx, cy)` with `tone`.
fn ellipse(drawn: &mut GrayImage, (cx, cy): (f32, f32), (rx, ry): (f32, f32), tone: u8) {
    for y in 0..drawn.height() {
        for x in 0..drawn.width() {
            let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
            if dx * dx + dy * dy <= 1.0 {
                drawn.put_pixel(x, y, Luma([tone]));
            }
        }
    }
}

/// A photographed person: a lit ground, a garment, hair, a head and its features, under grain.
fn photograph(width: u32, height: u32, grain: u8) -> GrayImage {
    let mut drawn = lit_frame(width, height);
    let (cx, cy) = (width as f32 / 2.0, height as f32 * 0.4);
    let span = width as f32 * 0.19;
    ellipse(&mut drawn, (cx, cy + 2.6 * span), (2.2 * span, 1.4 * span), GARMENT);
    ellipse(&mut drawn, (cx, cy - 0.2 * span), (1.3 * span, 1.7 * span), HAIR);
    ellipse(&mut drawn, (cx, cy + 0.15 * span), (1.1 * span, 1.5 * span), SKIN);
    for eye in [cx - span / 2.0, cx + span / 2.0] {
        ellipse(&mut drawn, (eye, cy), (0.18 * span, 0.18 * span), FEATURE);
    }
    ellipse(&mut drawn, (cx, cy + span), (0.35 * span, 0.12 * span), FEATURE);
    grained(&mut drawn, grain);
    drawn
}

/// An evenly lit frame with nothing in it at all, under the same grain.
fn empty_frame(width: u32, height: u32, grain: u8) -> GrayImage {
    let mut drawn = lit_frame(width, height);
    grained(&mut drawn, grain);
    drawn
}

/// Two FILLED SHAPES side by side, each `aspect` times as wide as it is tall, standing where the
/// words of a line would: solid ink, and no stroke of any letterform.
fn filled_shapes(width: u32, height: u32, aspect: f32) -> GrayImage {
    let mut drawn = GrayImage::from_pixel(width, height, Luma([PAPER]));
    let tall = 0.1 * height as f32;
    let wide = tall * aspect;
    for centre in [
        0.44 * width as f32 - wide / 2.0,
        0.56 * width as f32 + wide / 2.0,
    ] {
        let (x0, y0) = (centre - wide / 2.0, 0.41 * height as f32 - tall / 2.0);
        for y in y0 as u32..(y0 + tall) as u32 {
            for x in x0 as u32..(x0 + wide) as u32 {
                drawn.put_pixel(x.min(width - 1), y.min(height - 1), Luma([SHAPE]));
            }
        }
    }
    drawn
}

/// RULE: a document whose ink is a picture's is read as one PAGE and no word.
#[tokio::test]
async fn a_document_that_is_a_picture_is_a_page_with_no_words() {
    let router = harness();

    let frames: Vec<(&str, GrayImage, ImageFormat)> = vec![
        (
            "two filled shapes, narrower than tall",
            filled_shapes(640, 480, 0.6),
            ImageFormat::Png,
        ),
        ("two filled shapes, square", filled_shapes(640, 480, 1.0), ImageFormat::Png),
        (
            "two filled shapes, wider than tall",
            filled_shapes(640, 480, 1.6),
            ImageFormat::Jpeg,
        ),
        ("a photographed subject", photograph(320, 320, 7), ImageFormat::Png),
        ("the same without grain", photograph(320, 320, 0), ImageFormat::Png),
        ("the same as a JPEG", photograph(320, 320, 7), ImageFormat::Jpeg),
        (
            "a photographed subject on a larger frame",
            photograph(640, 480, 7),
            ImageFormat::Png,
        ),
        (
            "a photographed subject under heavy grain",
            photograph(640, 480, 16),
            ImageFormat::Jpeg,
        ),
        ("an evenly lit empty frame", empty_frame(640, 480, 7), ImageFormat::Png),
    ];

    for (case, frame, format) in frames {
        let request = json!({ "Document": raster_document(&frame, format) });
        let (status, body) = call(&router, "DetectDocumentText", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a document in a format Textract reads is read, not refused, got \
             {status} with {body}"
        );
        let blocks = blocks_of(&body);
        assert_eq!(
            of_type(&blocks, "LINE"),
            Vec::<&serde_json::Value>::new(),
            "case {case:?}: a frame drawing no character lays out no LINE, got {blocks:?}"
        );
        assert_eq!(
            of_type(&blocks, "WORD"),
            Vec::<&serde_json::Value>::new(),
            "case {case:?}: a frame drawing no character lays out no WORD, got {blocks:?}"
        );
        assert_eq!(
            blocks.len(),
            1,
            "case {case:?}: a page with no text holds exactly one PAGE block, got {blocks:?}"
        );
        assert_eq!(
            block_type(&blocks[0]),
            "PAGE",
            "case {case:?}: the one block must be the PAGE, got {:?}",
            blocks[0]
        );
    }
}
