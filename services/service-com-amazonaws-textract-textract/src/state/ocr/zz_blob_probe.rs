// SPDX-License-Identifier: CC0-1.0

//! A page that carries BOTH a picture and text: a filled block standing beside the words, as a
//! logo, a rule panel or a photograph set into a document does.
//!
//! THE RULE UNDER TEST: what is reported is what the page's own ink spells. Ink that is a filled
//! AREA is no character of any face and is read as nothing, while the characters drawn on the
//! same page are still read as the characters they are — so suppressing a picture's ink is not
//! suppressing the page's text, and a page is not read as the shapes its picture happens to come
//! nearest to.
//!
//! The rows span what the rule generalises over: WHERE the block stands (above the text, beside
//! it, below it) and HOW LARGE it is against the line's own capitals.
//!
//! The blocks stop at the size where the page is still a PAGE: one carrying more ink than all the
//! characters beside it is a picture with a caption rather than a page with a picture, and what
//! such a frame is read as is the frame-level rule's to say ([`MIN_TEXT_READING`]) rather than
//! this one's.
//!
//! TODO: this file belongs at `src/state/ocr/pictures_beside_text.rs`, which is the module it is
//! declared as; it is reached through a `#[path]` override only because the tooling that added
//! it could create a file but not rename one. Rename it and drop the override on the next touch
//! of this module.

use super::*;

/// The ground these pages are drawn on, and the ink of the filled block.
const GROUND: u8 = 255;
const BLOCK: u8 = 20;

/// Where a filled block stands against the text of the page.
#[derive(Debug, Clone, Copy)]
enum Standing {
    Above,
    Beside,
    Below,
}

/// A page of `lines` set in an outline face, with a filled block `tall` capital heights high and
/// `wide` of them across standing `standing` the text.
fn page_with_a_block(
    lines: &[&str],
    size: f32,
    standing: Standing,
    (wide, tall): (f32, f32),
) -> image::GrayImage {
    let text = test_pages::outline_text_page(lines, ttf_noto_sans::REGULAR, size);
    // The capital height of the face at this size is about four fifths of its em, which is what
    // the block's own size is stated in: a block is a picture of the page, so what makes it one
    // is how large it stands against the characters beside it.
    let cap = 0.8 * size;
    let (block_wide, block_tall) = ((wide * cap) as u32, (tall * cap) as u32);
    let margin = (0.5 * cap) as u32;
    let (width, height) = match standing {
        Standing::Beside => (
            text.width() + block_wide + 2 * margin,
            text.height().max(block_tall + 2 * margin),
        ),
        _ => (
            text.width().max(block_wide + 2 * margin),
            text.height() + block_tall + 2 * margin,
        ),
    };
    let mut page = image::GrayImage::from_pixel(width, height, ::image::Luma([GROUND]));
    let (text_at, block_at) = match standing {
        Standing::Above => ((0i64, (block_tall + 2 * margin) as i64), (margin, margin)),
        Standing::Beside => (
            ((block_wide + 2 * margin) as i64, 0),
            (margin, (height - block_tall) / 2),
        ),
        Standing::Below => ((0, 0), (margin, text.height() + margin)),
    };
    ::image::imageops::overlay(&mut page, &text, text_at.0, text_at.1);
    for y in block_at.1..(block_at.1 + block_tall).min(height) {
        for x in block_at.0..(block_at.0 + block_wide).min(width) {
            page.put_pixel(x, y, ::image::Luma([BLOCK]));
        }
    }
    page
}

/// RULE: the words of such a page are read as the words that were drawn, and the filled block
/// contributes no character of its own.
#[test]
fn a_filled_block_beside_a_line_of_text_contributes_no_character() {
    let lines = ["SIMPARITY LEDGER", "Account Number 48213"];
    let drawn = test_pages::characters(&lines.join(""));
    for standing in [Standing::Above, Standing::Beside, Standing::Below] {
        for block in [(1.0f32, 1.0f32), (1.5, 1.2), (2.0, 1.5)] {
            let case = format!("a block of {block:?} capitals standing {standing:?} the text");
            let page = page_with_a_block(&lines, 26.0, standing, block);
            let read = read_pixels(&page).unwrap_or_else(|error| {
                panic!("case {case:?}: the page must be read, got {error:?}")
            });
            assert_eq!(
                test_pages::characters(&read.text),
                drawn,
                "case {case:?}: the characters drawn must be the characters read, and the block \
                 must spell none of its own, got {:?}",
                read.text
            );
        }
    }
}
