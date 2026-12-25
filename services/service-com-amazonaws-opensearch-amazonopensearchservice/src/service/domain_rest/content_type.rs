// SPDX-License-Identifier: CC0-1.0

//! WHICH media types the cluster's REST layer reads a request body in, and how it refuses one
//! stated in any other.
//!
//! A request body travels in a media type the client STATES, and the engine parses a body only
//! in the structured formats its REST layer knows. A body stated in any other media type is one
//! the cluster cannot read at all, so it is refused by the REST layer in front of every route —
//! `406 Not Acceptable`, naming the media type that was stated — rather than being parsed as
//! though it had been JSON. Without that refusal a client that mislabels its body is answered as
//! if the cluster had read it, and a caller that forwards such a request (an AppSync data source
//! signing a resolver's own request object, say) never learns the cluster rejected its framing.
//!
//! The decision is the REST layer's and belongs in front of the cluster, beside the body-size
//! one: no index, mapping or security record is read to take it, and nothing is written.
//!
//! Only a request that CARRIES a body is judged — a read states a media type for a body it does
//! not send, and the cluster has nothing to parse for it either way.

use ::serde_json::json;

use super::{rendered, RtResponse};

/// How a request body stated in a media type this cluster does not read is refused, and `None`
/// for a body it does read and for a request carrying no body at all.
///
/// `stated` is the `Content-Type` field the request presented, and `body` the bytes it carried.
pub(super) fn refusal(stated: Option<&str>, body: &[u8]) -> Option<RtResponse> {
    if body.is_empty() {
        return None;
    }
    // A request stating NO media type is read as this plane has always read one: its routes
    // answer out of a JSON body, and the framing a caller left off is not what this decision is
    // about.
    let stated = stated?;
    let media_type = stated
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    match MEDIA_TYPES
        .iter()
        .any(|read| media_type.eq_ignore_ascii_case(read))
    {
        true => None,
        false => Some(unsupported(stated)),
    }
}

/// The answer the REST layer gives a body stated in a media type it does not read: `406`, with
/// the media type that was stated named back in the engine's one-sentence error envelope — the
/// shape the engine answers a decision taken before any route ran in, where the `error` member
/// is the sentence itself rather than a typed cause.
fn unsupported(stated: &str) -> RtResponse {
    rendered(
        NOT_ACCEPTABLE,
        &json!({
            "error": format!("Content-Type header [{stated}] is not supported"),
            "status": NOT_ACCEPTABLE,
        }),
    )
}

/// The status a body in a media type the REST layer does not read is refused with.
const NOT_ACCEPTABLE: u16 = 406;

/// The media types the engine's REST layer reads a request body in: the structured content types
/// it parses a document from, and the newline-delimited JSON its streaming routes take. Anything
/// else — plain text, form encoding, an octet stream — is a framing it has no reader for.
const MEDIA_TYPES: &[&str] = &[
    "application/json",
    "application/yaml",
    "application/smile",
    "application/cbor",
    "application/x-ndjson",
];

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: the case, the media type the request stated (`None` for one stating none), the
    /// body it carried, and the sentence its refusal must state (`None` for a body the layer
    /// reads).
    type Row = (
        &'static str,
        Option<&'static str>,
        &'static [u8],
        Option<&'static str>,
    );

    /// RULE: a request body is read only in a media type the REST layer parses, and a body stated
    /// in any other is refused `406` naming that media type; a request carrying no body is not
    /// judged at all.
    ///
    /// The rows differ along the media type stated (each one the layer reads, several it does
    /// not), the parameters carried after it, the case it is written in, whether a body is
    /// carried, and whether a media type was stated at all.
    #[test]
    fn a_body_is_read_only_in_a_media_type_the_rest_layer_parses() {
        let rows: &[Row] = &[
            ("JSON", Some("application/json"), b"{}", None),
            (
                "JSON with a charset parameter",
                Some("application/json; charset=UTF-8"),
                b"{}",
                None,
            ),
            ("JSON in capitals", Some("APPLICATION/JSON"), b"{}", None),
            ("YAML", Some("application/yaml"), b"a: 1", None),
            ("SMILE", Some("application/smile"), b"\x3a\x29\x0a", None),
            ("CBOR", Some("application/cbor"), b"\xa0", None),
            (
                "newline-delimited JSON, which a bulk stream carries",
                Some("application/x-ndjson"),
                b"{}\n",
                None,
            ),
            (
                "plain text",
                Some("text/plain"),
                b"{}",
                Some("Content-Type header [text/plain] is not supported"),
            ),
            (
                "plain text with a charset parameter",
                Some("text/plain; charset=UTF-8"),
                b"{}",
                Some("Content-Type header [text/plain; charset=UTF-8] is not supported"),
            ),
            (
                "form encoding",
                Some("application/x-www-form-urlencoded"),
                b"a=1",
                Some("Content-Type header [application/x-www-form-urlencoded] is not supported"),
            ),
            (
                "an octet stream",
                Some("application/octet-stream"),
                b"{}",
                Some("Content-Type header [application/octet-stream] is not supported"),
            ),
            (
                "XML",
                Some("text/xml"),
                b"<a/>",
                Some("Content-Type header [text/xml] is not supported"),
            ),
            (
                "a media type stated for a request that carries no body",
                Some("text/plain"),
                b"",
                None,
            ),
            ("no media type at all", None, b"{}", None),
        ];
        for (case, stated, body, expected) in rows {
            let refused = refusal(*stated, body);
            match expected {
                None => assert!(
                    refused.is_none(),
                    "case {case:?}: expected the body to be read, got a refusal"
                ),
                Some(sentence) => {
                    let refused = refused
                        .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
                    assert_eq!(
                        refused.status().as_u16(),
                        NOT_ACCEPTABLE,
                        "case {case:?}: expected {NOT_ACCEPTABLE}, got {}",
                        refused.status()
                    );
                    let payload = refused.body().bytes().unwrap_or_default();
                    let document: ::serde_json::Value =
                        ::serde_json::from_slice(payload).unwrap_or_default();
                    assert_eq!(
                        document["error"].as_str(),
                        Some(*sentence),
                        "case {case:?}: expected the sentence {sentence:?}, got {document}"
                    );
                    assert_eq!(
                        document["status"].as_u64(),
                        Some(u64::from(NOT_ACCEPTABLE)),
                        "case {case:?}: the refusal states its status, got {document}"
                    );
                }
            }
        }
    }
}
