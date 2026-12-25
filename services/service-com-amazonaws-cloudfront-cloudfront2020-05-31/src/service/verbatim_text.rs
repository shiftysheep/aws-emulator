// SPDX-License-Identifier: CC0-1.0

//! The members of this API whose text is carried VERBATIM, down to the whitespace at its
//! edges.
//!
//! # The rule this module implements
//!
//! `PublicKeyConfig$EncodedKey` is "the public key that you can use with signed URLs and
//! signed cookies, or with field-level encryption": PEM-enveloped key MATERIAL, whose bytes
//! are the value — a PEM document ends with a line terminator after its `-----END …-----`
//! line, and a parser that requires the terminator rejects the text without it. So the value
//! a create submits for it is the value every later read of that key answers with, byte for
//! byte.
//!
//! The XML reader this service is served through strips XML layout whitespace from the edges
//! of a text node, because that is where a formatter's indentation sits
//! (`vendor/smithy-schema-server`'s XML deserializer, read-only from here) — and it keeps
//! whitespace the document STATED as a character reference, which indentation never is. A
//! value whose own first or last character is a space, a tab, a carriage return or a line
//! feed therefore arrives at the handler with that character gone.
//!
//! [`with_verbatim_text_stated`] closes that gap for the members this API carries verbatim,
//! through the workspace's ONE restatement of such a value and its ONE walk of a request
//! document (`service_common::xml_verbatim_text`, which Amazon S3's own verbatim members are
//! kept by as well): the request is rebuilt with the edge whitespace of those elements written
//! as the character references that state the same characters, so the value the handler stores
//! is the value the client sent. Nothing else of the request is touched — another member keeps
//! the reader's layout trim, which is what makes a pretty-printed document readable at all —
//! and a body that states none of those members, carries no edge whitespace in them, or is no
//! document that reader can walk is handed on exactly as it arrived, so this can only ever
//! restore a character the document already carried.

use aws_smithy_runtime_api::http::Request as RtRequest;
use aws_smithy_types::body::SdkBody;
use service_common::xml_verbatim_text::{end_whitespace_as_references, fold_element_text};

/// The elements whose text this API carries verbatim, by the name they travel under on the
/// XML wire.
///
/// `EncodedKey` is the one member of this model whose value is a DOCUMENT in a text format of
/// its own (`PublicKeyConfig$EncodedKey`, the PEM envelope a public key travels in), so it is
/// the one whose edge whitespace is part of the value rather than layout around it. It travels
/// under that name in `CreatePublicKey`'s and `UpdatePublicKey`'s payloads alike, and the fold
/// below reads the DOCUMENT rather than the route, so both are rebuilt the same way.
const VERBATIM_TEXT_ELEMENTS: &[&str] = &["EncodedKey"];

/// `req` with the edge whitespace of every verbatim-text element of its body stated as
/// character references, or `None` when the body carries none to state — in which case the
/// request is read exactly as it arrived.
#[must_use]
pub fn with_verbatim_text_stated(req: &RtRequest) -> Option<RtRequest> {
    let document = req.body().bytes()?;
    // The ordinary request pays for one scan of its own bytes and nothing else: a document that
    // never names the element cannot have such a value to restate.
    if !names_a_verbatim_element(document) {
        return None;
    }
    let rebuilt = fold_element_text(
        document,
        VERBATIM_TEXT_ELEMENTS,
        &end_whitespace_as_references,
    )?;
    let mut served = req.try_clone()?;
    // The declared length belongs to the body it declares, so a request carrying one carries
    // the rebuilt body's length.
    if served.headers().get("content-length").is_some() {
        served
            .headers_mut()
            .insert("content-length", rebuilt.len().to_string());
    }
    *served.body_mut() = SdkBody::from(rebuilt);
    Some(served)
}

/// Whether `document` names any verbatim-text element at all, read as the bytes of its name.
///
/// A pre-scan, not the match: WHICH element a name belongs to is the fold's own question,
/// answered by the XML reader the way the codec answers it. This only decides whether that
/// reader is worth starting.
fn names_a_verbatim_element(document: &[u8]) -> bool {
    VERBATIM_TEXT_ELEMENTS.iter().any(|element| {
        document
            .windows(element.len())
            .any(|window| window == element.as_bytes())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One request carrying `body` as its payload, as the front door is handed it.
    fn request(body: &str) -> RtRequest {
        let mut req = RtRequest::new(SdkBody::from(body.to_string()));
        req.headers_mut()
            .insert("content-length", body.len().to_string());
        req
    }

    /// The body of `req` as text.
    fn body_of(req: &RtRequest) -> String {
        String::from_utf8(req.body().bytes().expect("a replayable body").to_vec())
            .expect("a UTF-8 body")
    }

    /// RULE: the edge whitespace of this API's verbatim-text member is restated as the
    /// character references that state the same characters, the text between those edges is
    /// untouched, and every other element of the document is left exactly as it arrived.
    ///
    /// The rows differ along what the rule generalises over: which whitespace character sits
    /// at the edge, whether it leads, trails or both, how many of them there are, whether the
    /// element appears once or twice, whether the value is whitespace throughout, and the forms
    /// that carry no edge whitespace at all. (The restatement itself, and the walk that finds
    /// the element, are `service_common::xml_verbatim_text`'s own rules and are tested there;
    /// these rows hold THIS service's catalog to them.)
    #[test]
    fn edge_whitespace_of_a_verbatim_element_is_restated_as_a_character_reference() {
        // (case, the body as sent, the body the request is read as)
        let rows: [(&str, &str, Option<&str>); 11] = [
            (
                "a PEM ending in the line feed it is terminated by",
                "<PublicKeyConfig><EncodedKey>-----BEGIN-----\nAAA\n-----END-----\n\
                 </EncodedKey></PublicKeyConfig>",
                Some(
                    "<PublicKeyConfig><EncodedKey>-----BEGIN-----\nAAA\n-----END-----&#10;\
                     </EncodedKey></PublicKeyConfig>",
                ),
            ),
            (
                "a value ending in a carriage return and a line feed",
                "<EncodedKey>key\r\n</EncodedKey>",
                Some("<EncodedKey>key&#13;&#10;</EncodedKey>"),
            ),
            (
                "a value opening with a space",
                "<EncodedKey> key</EncodedKey>",
                Some("<EncodedKey>&#32;key</EncodedKey>"),
            ),
            (
                "a value padded at both edges with a tab",
                "<EncodedKey>\tkey\t</EncodedKey>",
                Some("<EncodedKey>&#9;key&#9;</EncodedKey>"),
            ),
            (
                "two of the element in one document",
                "<a><EncodedKey>one\n</EncodedKey></a><b><EncodedKey>two\n</EncodedKey></b>",
                Some(
                    "<a><EncodedKey>one&#10;</EncodedKey></a><b><EncodedKey>two&#10;\
                     </EncodedKey></b>",
                ),
            ),
            (
                "a value that is whitespace throughout",
                "<EncodedKey>\n</EncodedKey>",
                Some("<EncodedKey>&#10;</EncodedKey>"),
            ),
            (
                "interior newlines with no edge whitespace",
                "<EncodedKey>-----BEGIN-----\nAAA\n-----END-----</EncodedKey>",
                None,
            ),
            (
                "another member whose indentation is layout",
                "<PublicKeyConfig>\n  <Name>\n  k\n  </Name>\n</PublicKeyConfig>",
                None,
            ),
            (
                "no such element in the document at all",
                "<PublicKeyConfig><Name>k</Name></PublicKeyConfig>",
                None,
            ),
            ("an empty element", "<EncodedKey></EncodedKey>", None),
            (
                "an element the document never closes, whose value is still restated — the\
                 malformed document is the framework parser's own to refuse",
                "<EncodedKey>key\n",
                Some("<EncodedKey>key&#10;"),
            ),
        ];

        for (case, sent, expected) in rows {
            let rebuilt = with_verbatim_text_stated(&request(sent));
            match expected {
                None => assert!(
                    rebuilt.is_none(),
                    "case {case:?}: expected the request to be read as it arrived, got {:?}",
                    rebuilt.as_ref().map(body_of)
                ),
                Some(expected) => {
                    let rebuilt = rebuilt.unwrap_or_else(|| {
                        panic!("case {case:?}: expected the request to be rebuilt")
                    });
                    let body = body_of(&rebuilt);
                    assert_eq!(
                        body, expected,
                        "case {case:?}: expected {expected:?}, got {body:?}"
                    );
                    assert_eq!(
                        rebuilt.headers().get("content-length"),
                        Some(body.len().to_string().as_str()),
                        "case {case:?}: expected the rebuilt body's own length, got {body:?}"
                    );
                }
            }
        }
    }
}
