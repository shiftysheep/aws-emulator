// SPDX-License-Identifier: CC0-1.0

//! What the ATTACHMENTS of a Converse-API turn contribute: the text a document
//! holds, the tokens a media payload is billed, and what a turn handed documents
//! states about them.
//!
//! A content block that is not a `text` block still carries content the model
//! reads, and the shape of the block says nothing about where those bytes came
//! from: a document supplied as `text`, as structured `content`, as inline
//! `bytes` or read out of an Amazon S3 location ([`super::s3_content_source`])
//! is the same document to the model. So everything here is decided over the
//! BYTES a block carries once its source is resolved, and never over which
//! member of the source union the request happened to use.
//!
//! Two things follow from that, and this module owns both:
//!
//! * a document of a TEXT format is prompt text — its bytes decode to the text
//!   the model reads, so they are counted as prompt tokens like any other piece
//!   of the prompt ([`document_text`]) and stated by the turn that was handed
//!   them ([`document_clauses`]);
//! * an IMAGE is billed the tokens its own geometry comes to
//!   ([`image_payload`]): an image input's token cost is published as a function
//!   of the image's pixel area, which is a property of the payload this emulator
//!   can read off it, so it is counted rather than passed over. A payload whose
//!   cost is NOT derivable — audio, video, a document of a binary format, bytes
//!   whose geometry cannot be read at all — is still counted as nothing, because
//!   this service counts no tokens it cannot derive rather than inventing a rate.

use crate::ops::types::{ContentBlock, DocumentBlock, DocumentSource, Message, SystemContentBlock};

/// The pixels of an image one image token covers.
///
/// The published estimate for an image input to a Converse-API model: a model
/// reads an image as a grid of visual tokens, and the token count an image comes
/// to is about its pixel area divided by this. It is a property of the payload's
/// own geometry rather than of its encoding, so the same picture costs the same
/// whether it reaches the model as PNG or as JPEG, inline or by reference.
const IMAGE_PIXELS_PER_TOKEN: u64 = 750;

/// One media payload a prompt carries, as the prompt accounting sees it.
///
/// It is a piece of the prompt like a piece of text is: it is billed
/// [`Self::tokens`] input tokens, and it takes part in the prompt-cache prefix
/// by its own [`Self::digest`] — so a cached prefix that carried one picture
/// cannot be matched by a request that carries another.
#[derive(Debug, Clone)]
pub struct MediaPayload {
    /// The input tokens this payload is billed.
    pub tokens: u32,
    /// The digest of the payload's bytes, which is what identifies it inside a
    /// cacheable prompt prefix without holding the bytes themselves.
    pub digest: [u8; 32],
}

/// The prompt accounting of one IMAGE payload, or `None` for bytes whose
/// geometry cannot be read at all — which is a cost this service cannot derive
/// and therefore does not charge.
///
/// The geometry is read out of the payload's own header by the maintained
/// `imagesize` crate (the reader this emulator probes submitted images with
/// elsewhere), so the count is a function of the picture rather than of how many
/// bytes its encoder happened to spend on it. An image with any pixels at all
/// costs at least one token: it is content the model read.
#[must_use]
pub fn image_payload(bytes: &[u8]) -> Option<MediaPayload> {
    let size = ::imagesize::blob_size(bytes).ok()?;
    let pixels = u64::try_from(size.width)
        .ok()?
        .checked_mul(u64::try_from(size.height).ok()?)?;
    if pixels == 0 {
        return None;
    }
    let tokens = pixels.div_ceil(IMAGE_PIXELS_PER_TOKEN).max(1);
    Some(MediaPayload {
        tokens: u32::try_from(tokens).unwrap_or(u32::MAX),
        digest: digest_of(bytes),
    })
}

/// The digest a payload takes part in a cacheable prompt prefix by.
fn digest_of(bytes: &[u8]) -> [u8; 32] {
    use ::sha2::{Digest, Sha256};

    Sha256::digest(bytes).into()
}

/// Every media payload ONE message content block carries, in the order the block
/// carries them.
///
/// The blocks are the ones [`super::media_type`] already reads a submitted
/// payload out of, so the bytes BILLED here are exactly the bytes validated
/// there. Only a payload whose cost is derivable contributes one: an image is
/// read by its geometry, while a document's bytes reach the prompt as the text
/// they hold ([`document_text`]) and are therefore not billed a second time
/// here.
#[must_use]
pub fn media_payloads(block: &ContentBlock) -> Vec<MediaPayload> {
    payloads(super::media_type::conversation_media(block))
}

/// The same for one `system` block, which carries the image a `guardContent`
/// block submits for the guardrail to read.
#[must_use]
pub fn system_media_payloads(block: &SystemContentBlock) -> Vec<MediaPayload> {
    payloads(super::media_type::system_media(block))
}

/// The payloads of the media a block declared, each billed by the kind the block
/// declared it as.
fn payloads(declared: Vec<(String, &[u8])>) -> Vec<MediaPayload> {
    declared
        .into_iter()
        .filter(|(declared, _)| declared.starts_with(super::media_type::IMAGE_TYPE_PREFIX))
        .filter_map(|(_, bytes)| image_payload(bytes))
        .collect()
}

/// The text a document's BYTES hold, or `None` when they hold none this service
/// can read.
///
/// A document of a text format is prompt text: its bytes ARE the text the model
/// reads, so they are decoded and counted like any other piece of the prompt.
/// Bytes of a binary format carry text only a format-specific extractor could
/// recover, and this emulator ships none, so they hold no text here — exactly as
/// bytes whose type disagrees with the block's own declaration are refused
/// before they are read at all ([`super::media_type`]).
#[must_use]
pub fn document_text(bytes: &[u8]) -> Option<String> {
    if !super::media_type::reads_as_text(bytes) {
        return None;
    }
    ::std::str::from_utf8(bytes).ok().map(str::to_string)
}

/// The whole text one document block holds, whichever form its source takes.
#[must_use]
pub fn document_block_text(document: &DocumentBlock) -> Option<String> {
    let text = match &document.source {
        DocumentSource::Text(text) => text.clone(),
        DocumentSource::Content(blocks) => blocks
            .iter()
            .map(|block| match block {
                crate::ops::types::DocumentContentBlock::Text(text) => text.as_str(),
            })
            .collect::<Vec<&str>>()
            .join(" "),
        DocumentSource::Bytes(bytes) => document_text(bytes)?,
        // A location is resolved to the bytes it addresses before a turn is
        // composed ([`super::s3_content_source`]), so an unresolved one
        // addresses bytes this turn never read.
        DocumentSource::s3Location(_) => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The most document clauses one turn states.
///
/// The EMULATOR's bound, so the number of documents a request attaches cannot
/// decide how much text one turn composes — the same bound, for the same reason,
/// as the tool-result clauses beside them
/// ([`super::tool_use_turn::tool_result_clauses`]).
const MAX_DOCUMENT_CLAUSES: usize = 8;

/// The most characters of ONE document a clause quotes, so a large attachment
/// cannot grow the answer without limit. The EMULATOR's bound, for the same
/// reason as above.
const MAX_QUOTED_DOCUMENT_CHARS: usize = 512;

/// What a turn handed documents STATES: one clause per document the latest turn
/// attaches, carrying the text that document holds.
///
/// The point of attaching a document is that the answer is grounded in it — a
/// client attaches material and asks what it says — so a turn that reports
/// nothing of what the documents hold leaves the attachment pointless, and a
/// client cannot tell a turn that read its material from one that ignored it. No
/// model runs here, so the clause is not prose ABOUT the material and not an
/// answer inferred from it: it is the material's own text, reported beside the
/// notice that no model ran, which OPENS every completion this service serves
/// ([`super::generation`]) and is why a client reading one can always tell that
/// nothing was inferred. It is the rule the tool-result clauses beside it already
/// state for the result a tool handed back.
///
/// The text is reported PLAINLY, with no words of the turn's own around it: a
/// generation cap is a ceiling the whole completion has to fit inside, and what
/// the client asked about is the material rather than a sentence about it — so a
/// turn spends the budget the request allowed on the text itself, and every
/// clause of words about the call comes after it ([`super::converse_turn`]).
///
/// Only the LATEST turn counts, for the reason
/// [`super::tool_use_turn::latest_turn_answers_a_tool_request`] gives: an
/// earlier turn's attachments are finished business, while the turn in front of
/// the model is the one this answer is for. Both the number of clauses and the
/// characters each one quotes are bounded, so neither the number of documents a
/// request attaches nor their size decides how much work this does.
#[must_use]
pub fn document_clauses(messages: Option<&Vec<Message>>) -> Vec<String> {
    let Some(latest) = messages.and_then(|messages| messages.last()) else {
        return Vec::new();
    };
    latest
        .content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Document(document) => Some(document),
            _ => None,
        })
        .take(MAX_DOCUMENT_CLAUSES)
        .filter_map(|document| Some(format!(" {}", quoted(&document_block_text(document)?))))
        .collect()
}

/// `text` as a clause carries it: its runs of whitespace collapsed to one space,
/// so the quote is one line of the completion however the document laid it out,
/// and at most [`MAX_QUOTED_DOCUMENT_CHARS`] characters of it, cut on a character
/// boundary, so what a clause carries is bounded whatever size the attachment is.
fn quoted(text: &str) -> String {
    let flattened = text.split_whitespace().collect::<Vec<&str>>().join(" ");
    flattened.chars().take(MAX_QUOTED_DOCUMENT_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real 2x3 PNG: the smallest payload whose own header states a geometry.
    /// Written here as the bytes of the format rather than rendered, so the test
    /// depends on no encoder.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0]);
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        bytes
    }

    /// RULE: an image is billed its pixel area at the published rate, so a bigger
    /// picture costs more tokens and any picture at all costs at least one; bytes
    /// whose geometry cannot be read are billed nothing.
    #[test]
    fn an_image_is_billed_the_tokens_of_its_pixel_area() {
        // The rows differ along the geometry, from one pixel to past the rate
        // itself, so the rule is asserted on both sides of the one-token floor.
        for (case, width, height) in [
            ("one pixel", 1u32, 1u32),
            ("a row shorter than the rate", 10, 10),
            ("exactly the rate", 25, 30),
            ("one pixel past the rate", 25, 31),
            ("a picture of many tokens", 640, 480),
        ] {
            let payload = image_payload(&png(width, height));
            let expected = u64::from(width) * u64::from(height);
            let expected = u32::try_from(expected.div_ceil(IMAGE_PIXELS_PER_TOKEN).max(1))
                .expect("a count inside the counter");
            assert_eq!(
                payload.as_ref().map(|payload| payload.tokens),
                Some(expected),
                "case {case:?}: expected {expected} token(s) for {width}x{height}, got \
                 {payload:?}"
            );
        }
        for (case, bytes) in [
            ("the signature alone, with no geometry after it", png(1, 1)[..8].to_vec()),
            ("bytes of no image format at all", b"not a picture".to_vec()),
            ("no bytes", Vec::new()),
        ] {
            let payload = image_payload(&bytes);
            assert!(
                payload.is_none(),
                "case {case:?}: expected no derivable cost, got {payload:?}"
            );
        }
    }

    /// RULE: two pictures are the same piece of prompt only when they are the same
    /// bytes, which is what keeps one cached prefix from matching another.
    #[test]
    fn a_payload_is_identified_by_its_own_bytes() {
        let one = image_payload(&png(8, 8)).expect("a readable geometry");
        let same = image_payload(&png(8, 8)).expect("a readable geometry");
        let other = image_payload(&png(16, 4)).expect("a readable geometry");
        assert_eq!(
            one.digest, same.digest,
            "case \"the same picture twice\": expected one digest, got {one:?} and {same:?}"
        );
        assert_eq!(
            (one.tokens, other.tokens),
            (1, 1),
            "case \"two pictures of one area\": expected the same cost, got {one:?} and \
             {other:?}"
        );
        assert_ne!(
            one.digest, other.digest,
            "case \"two pictures of one area\": expected different digests, got {one:?} and \
             {other:?}"
        );
    }

    /// RULE: a document's bytes are the text they hold when they read as text, and
    /// hold none when they do not.
    #[test]
    fn a_text_documents_bytes_are_the_text_they_hold() {
        for (case, bytes, expected) in [
            ("plain text", b"The ledger balances.".to_vec(), Some("The ledger balances.")),
            ("text with newlines", b"one\ntwo\n".to_vec(), Some("one\ntwo\n")),
            ("bytes of a binary format", vec![0x89, b'P', b'N', b'G', 0x00], None),
            ("no bytes", Vec::new(), None),
        ] {
            let held = document_text(&bytes);
            assert_eq!(
                held.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {held:?}"
            );
        }
    }
}
