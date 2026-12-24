// SPDX-License-Identifier: CC0-1.0

//! Reading a frame that carries NO TEXT: a picture, whose ink is the dark part of what it
//! shows rather than the strokes of any letterform.
//!
//! THE RULE UNDER TEST: a frame's text is what the frame's OWN INK spells. Every character
//! reported was named from ink shaped like that character, so ink the recogniser matched to no
//! character contributes nothing — and a frame whose ink is not the ink of characters at all is
//! read as no word and no line, however near some shape of it happens to come to some glyph of
//! the bank. A bank holding every printable character in a few dozen faces holds a shape for
//! nearly any ink, so nearness on its own is not evidence that a character was drawn: what
//! settles it is whether the frame's ink is ACCOUNTED FOR by the characters read off it
//! ([`MIN_TEXT_READING`]), which it is for a page of text and is not for a picture.
//!
//! Two kinds of ink a picture carries, both read here:
//!
//! * FILLED SHAPES — a solid patch of ink standing where a character would. No face draws a
//!   character as a filled area, so such a mark is named nothing at all
//!   ([`glyphs::solid_of`]), and a frame of them carries no text.
//! * THE SHAPES OF A SUBJECT — the hair, the garment and the features of a photographed
//!   person, over a lit ground and under the grain of the film: ink of every size and shape,
//!   some of which does come near some letterform.
//!
//! The rows span what the rule generalises over: WHAT the frame holds (filled shapes at several
//! proportions, a photographed subject, an evenly lit empty frame), how LARGE it is, and how
//! much GRAIN lies over it. Beside them the other half of the rule, so that suppressing a
//! picture is not suppressing text: pages of real text, set at the sizes a document is set at,
//! are read as the words that were drawn on them.
//!
//! Nothing here depends on the clock or on the host: a frame is read from its own pixels.

use super::*;

/// The grey the frames below are lit between, top and bottom: a photograph is never one flat
/// tone, so its ground runs between two.
const SKY: f32 = 96.0;
const FLOOR: f32 = 132.0;

/// The tones a drawn subject is made of: the garment, the hair, the skin and the features.
const GARMENT: u8 = 60;
const HAIR: u8 = 40;
const SKIN: u8 = 186;
const FEATURE: u8 = 30;

/// The tones a frame of filled shapes is drawn in.
const PAPER: u8 = 235;
const SHAPE: u8 = 30;

/// A frame lit from top to bottom, with `grain` grey levels of film grain over it.
///
/// The grain is drawn from a linear congruential sequence of a fixed seed, so the frame is the
/// same frame on every host and every run; nothing here is random.
fn lit_frame(width: u32, height: u32, grain: u8) -> (GrayImage, u32) {
    let mut drawn = GrayImage::new(width, height);
    for y in 0..height {
        let tone = SKY + (FLOOR - SKY) * y as f32 / height as f32;
        for x in 0..width {
            drawn.put_pixel(x, y, ::image::Luma([tone as u8]));
        }
    }
    (drawn, grain.into())
}

/// Lay the grain of the film over a drawn frame: every pixel perturbed by up to `grain` grey
/// levels either way.
fn grained(drawn: &mut GrayImage, grain: u32) {
    if grain == 0 {
        return;
    }
    let mut seed = 0x1234_5678u32;
    for pixel in drawn.pixels_mut() {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let swing = (seed >> 16) as i32 % (2 * grain as i32 + 1) - grain as i32;
        pixel.0[0] = (i32::from(pixel.0[0]) + swing).clamp(0, 255) as u8;
    }
}

/// Fill the ellipse of radii `rx`/`ry` around `(cx, cy)` with `tone`.
fn ellipse(drawn: &mut GrayImage, (cx, cy): (f32, f32), (rx, ry): (f32, f32), tone: u8) {
    for y in 0..drawn.height() {
        for x in 0..drawn.width() {
            let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
            if dx * dx + dy * dy <= 1.0 {
                drawn.put_pixel(x, y, ::image::Luma([tone]));
            }
        }
    }
}

/// A photographed person: a lit ground, a garment, hair, a head and its features, under the
/// grain of the film.
fn photograph(width: u32, height: u32, grain: u8) -> GrayImage {
    let (mut drawn, grain) = lit_frame(width, height, grain);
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
    let (mut drawn, grain) = lit_frame(width, height, grain);
    grained(&mut drawn, grain);
    drawn
}

/// Two FILLED SHAPES side by side, each `aspect` times as wide as it is tall, standing where
/// the words of a line would: a patch of solid ink and nothing else.
fn filled_shapes(width: u32, height: u32, aspect: f32) -> GrayImage {
    let mut drawn = GrayImage::from_pixel(width, height, ::image::Luma([PAPER]));
    let tall = 0.1 * height as f32;
    let wide = tall * aspect;
    for centre in [
        0.5 * width as f32 - 0.06 * width as f32 - wide / 2.0,
        0.5 * width as f32 + 0.06 * width as f32 + wide / 2.0,
    ] {
        let (x0, y0) = (centre - wide / 2.0, 0.41 * height as f32 - tall / 2.0);
        for y in y0 as u32..(y0 + tall) as u32 {
            for x in x0 as u32..(x0 + wide) as u32 {
                drawn.put_pixel(x.min(width - 1), y.min(height - 1), ::image::Luma([SHAPE]));
            }
        }
    }
    drawn
}

/// RULE: a frame whose ink is not the ink of characters is read as no word and no line.
///
/// Every row is a frame that draws no character anywhere on it, so every row's reading is the
/// empty one, with nothing recognised and no line measured.
#[test]
fn a_frame_that_draws_no_character_is_read_as_no_text() {
    let frames: Vec<(String, GrayImage)> = vec![
        // Filled shapes, at the proportions a character of a line could stand at: narrower
        // than tall, square, and wider than tall.
        ("two filled shapes, narrow".to_string(), filled_shapes(640, 480, 0.6)),
        ("two filled shapes, square".to_string(), filled_shapes(640, 480, 1.0)),
        ("two filled shapes, wide".to_string(), filled_shapes(640, 480, 1.6)),
        ("filled shapes on a small frame".to_string(), filled_shapes(200, 150, 1.0)),
        // A photographed subject, at two frame sizes and three grains of film.
        ("a photographed subject".to_string(), photograph(320, 320, 7)),
        ("the same without grain".to_string(), photograph(320, 320, 0)),
        ("the same under heavy grain".to_string(), photograph(320, 320, 16)),
        ("a photographed subject, larger frame".to_string(), photograph(640, 480, 7)),
        (
            "a photographed subject, larger frame, heavy grain".to_string(),
            photograph(640, 480, 16),
        ),
        // And a frame holding nothing but its own light and grain.
        ("an empty lit frame".to_string(), empty_frame(640, 480, 7)),
        ("an empty lit frame, heavy grain".to_string(), empty_frame(640, 480, 16)),
    ];

    for (case, frame) in frames {
        let read = read_pixels(&frame)
            .unwrap_or_else(|error| panic!("case {case:?}: the frame must be read, got {error:?}"));
        assert_eq!(
            read.text, "",
            "case {case:?}: a frame drawing no character reports no text, got {:?}",
            read.text
        );
        assert!(
            read.lines.is_empty(),
            "case {case:?}: a frame drawing no character reports no line, got {:?}",
            read.lines
        );
        assert_eq!(
            read.confidence, 0.0,
            "case {case:?}: nothing was recognised, so nothing was measured, got {}",
            read.confidence
        );
    }
}

/// RULE, the other half: a frame whose ink IS the ink of characters is read as those
/// characters, whatever size they were set at — suppressing a picture is not suppressing text.
///
/// The same pages the rest of this module's suites read, taken here at the two ends of the
/// range a document's text is set at, so a frame of real text is held against the frames above
/// in one place.
#[test]
fn a_page_of_text_is_still_read_as_the_words_drawn_on_it() {
    let lines = ["SIMPARITY LEDGER", "Account Number 48213"];
    for size in [13.0f32, 30.0] {
        let page = test_pages::outline_text_page(&lines, ttf_noto_sans::REGULAR, size);
        let case = format!("a page set at {size} pixels");
        let read = read_pixels(&page)
            .unwrap_or_else(|error| panic!("case {case:?}: the page must be read, got {error:?}"));
        assert_eq!(
            test_pages::characters(&read.text),
            test_pages::characters(&lines.join("")),
            "case {case:?}: the characters drawn must be the characters read, got {:?}",
            read.text
        );
        assert!(
            read.confidence > 0.0,
            "case {case:?}: the characters read were measured off the page, got {}",
            read.confidence
        );
    }
}
