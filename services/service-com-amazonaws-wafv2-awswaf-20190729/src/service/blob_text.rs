// SPDX-License-Identifier: CC0-1.0

//! The base64 TEXT a blob member carries in a JSON body, read the way WAF reads it.
//!
//! # The rule this module implements
//!
//! A JSON body carries a blob member as base64 text, and WAF reads that text LENIENTLY: a
//! value whose padding is missing, that carries line breaks or other characters the base64
//! alphabet does not spell, is still read as the bytes its base64 digits carry, and the
//! request is served. The framework's codec reads it strictly instead — one padded,
//! standard-alphabet group run or nothing (`vendor/smithy-schema-server`'s JSON blob
//! reader) — so a request WAF sizes and answers is refused here before any handler runs,
//! with a codec complaint about the encoding rather than an answer about the request.
//!
//! [`with_blob_text_canonical`] closes that gap by REWRITING those values: the text is
//! decoded the forgiving way and written back as the canonical padded standard-alphabet
//! base64 of the same bytes, and the service reads that request. Nothing here judges the
//! member, its length or its content — the rewritten request goes through the same
//! deserializer and the same constraint walk as any other, so every modelled rule about
//! the member is still the framework's to enforce, over the same bytes the caller sent.
//!
//! # Which member, and where
//!
//! `ByteMatchStatement$SearchString` is the one member this service models as a blob
//! (`smithy_query(query="shape",shape="ByteMatchStatement,SearchString")`: the member
//! targets the `SearchString` blob, and no other shape of this model declares one), and a
//! byte match statement sits wherever a rule's statement tree can nest it — a rule's own
//! statement, an operand of a logical statement, the scope-down statement of a rule group
//! reference — so the rewrite follows the body to every depth rather than reading the
//! request's top level.
//!
//! A body that is not a JSON object, one that names no such member, one whose every blob
//! value is already canonical, and a request whose body cannot be replayed are all handed
//! on unchanged, so this module can only ever re-spell a value the codec would refuse.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_types::body::SdkBody;
use serde_json::{Map, Value};

/// The member name a blob of this service travels under. See the module header for why
/// there is exactly one.
const BLOB_MEMBER: &str = "SearchString";

/// `req` with every blob member of its body re-spelled as canonical padded base64 of the
/// bytes WAF reads it as, or `None` when the body carries no such value to re-spell — in
/// which case the request is read exactly as it arrived.
#[must_use]
pub(super) fn with_blob_text_canonical(req: &RtRequest) -> Option<RtRequest> {
    let stated = req.body().bytes()?;
    // The ordinary request — every gated call pays for this — is not read as a document at
    // all: a body that does not name the member carries no blob to re-spell.
    if !stated
        .windows(BLOB_MEMBER.len())
        .any(|at| at == BLOB_MEMBER.as_bytes())
    {
        return None;
    }
    let mut members: Map<String, Value> = serde_json::from_slice(stated).ok()?;
    if !canonical_in_members(&mut members) {
        return None;
    }
    let mut rebuilt = req.try_clone()?;
    let body = Value::Object(members).to_string();
    // The declared length belongs to the body it declares, so a request carrying one carries
    // the rebuilt body's length.
    if rebuilt.headers().get("content-length").is_some() {
        rebuilt
            .headers_mut()
            .insert("content-length", body.len().to_string());
    }
    *rebuilt.body_mut() = SdkBody::from(body);
    Some(rebuilt)
}

/// Re-spell every blob member of `members`, and of every record nested under them; `true`
/// when any was re-spelled.
fn canonical_in_members(members: &mut Map<String, Value>) -> bool {
    let mut rewritten = false;
    for (name, value) in members.iter_mut() {
        if name == BLOB_MEMBER {
            if let Value::String(text) = value {
                if let Some(canonical) = canonical_base64(text) {
                    *text = canonical;
                    rewritten = true;
                    continue;
                }
            }
        }
        rewritten |= canonical_in(value);
    }
    rewritten
}

/// Re-spell every blob member the records `value` holds carry — itself, if it is one, and
/// the elements or entries of a collection of them; `true` when any was re-spelled.
///
/// The recursion follows the DOCUMENT the caller sent, so its depth is the body's own,
/// which the codec that parsed the body already bounded.
fn canonical_in(value: &mut Value) -> bool {
    match value {
        Value::Object(members) => canonical_in_members(members),
        Value::Array(elements) => elements
            .iter_mut()
            .fold(false, |rewritten, element| rewritten | canonical_in(element)),
        _ => false,
    }
}

/// The canonical padded base64 of the bytes `text` carries, or `None` when the codec reads
/// `text` as it stands — a value already spelled that way is handed on untouched.
///
/// The codec the check asks is the one that will read the rebuilt request
/// (`aws_smithy_types::base64`, the decoder this workspace reads every Smithy blob with),
/// so exactly the values it refuses are re-spelled and no others. The forgiving reading is
/// the one a character outside the alphabet does not stop: those characters are skipped,
/// padding is optional, and a trailing group too short to carry a byte is dropped, which is
/// the same forgiving decoding this service's own `BASE64_DECODE_EXT` text transformation
/// applies to an encoded payload (`crate::service::edge::transformations`).
fn canonical_base64(text: &str) -> Option<String> {
    use ::base64::Engine as _;
    if ::aws_smithy_types::base64::decode(text).is_ok() {
        return None;
    }
    let digits: Vec<u8> = text
        .bytes()
        .filter(|byte| byte.is_ascii_alphanumeric() || *byte == b'+' || *byte == b'/')
        .collect();
    // A trailing group of one digit carries no byte at all, so it is noise to drop rather
    // than input to decode.
    let usable = digits.len() - usize::from(digits.len() % 4 == 1);
    let bytes = FORGIVING_BASE64.decode(&digits[..usable]).ok()?;
    Some(::aws_smithy_types::base64::encode(&bytes))
}

/// The coder [`canonical_base64`] reads a value with: the standard alphabet, padding
/// neither required nor refused, and the bits a trailing group carries beyond its last
/// whole byte ignored rather than refused — which is what makes a run of digits that does
/// not divide into whole groups readable at all.
const FORGIVING_BASE64: ::base64::engine::general_purpose::GeneralPurpose =
    ::base64::engine::general_purpose::GeneralPurpose::new(
        &::base64::alphabet::STANDARD,
        ::base64::engine::general_purpose::GeneralPurposeConfig::new()
            .with_encode_padding(false)
            .with_decode_padding_mode(::base64::engine::DecodePaddingMode::Indifferent)
            .with_decode_allow_trailing_bits(true),
    );

#[cfg(test)]
mod tests {
    use super::*;

    /// One request carrying `body` as its JSON payload, as a gate is handed it.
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

    /// RULE: a blob member's text is read as the bytes its base64 digits carry, whatever
    /// its padding and whatever characters outside the alphabet it carries, and is handed
    /// to the codec as the canonical padded base64 of exactly those bytes — while a value
    /// the codec already reads, and a body with no blob member in it, travel untouched.
    ///
    /// The rows differ along what the rule generalises over: the form the value is spelled
    /// in (padded, unpadded, line-broken, interrupted, URL-safe digits, plain text, empty),
    /// the depth the member sits at (the request's own statement, an operand of a nested
    /// logical statement, an element of a list of rules) and the bodies that carry no blob
    /// to re-spell at all.
    #[test]
    fn a_blob_member_is_read_as_the_bytes_its_digits_carry_at_every_depth() {
        // (case, the body as sent, the body the request is read as)
        let rows: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "a padded value the codec already reads",
                r#"{"SearchString":"YmxvY2tlZA=="}"#,
                None,
            ),
            (
                "the same value with its padding left off",
                r#"{"SearchString":"YmxvY2tlZA"}"#,
                Some(r#"{"SearchString":"YmxvY2tlZA=="}"#),
            ),
            (
                "a line break after the padding",
                "{\"SearchString\":\"YmxvY2tlZA==\\n\"}",
                Some(r#"{"SearchString":"YmxvY2tlZA=="}"#),
            ),
            (
                "digits interrupted by a space",
                r#"{"SearchString":"Ymxv Y2tlZA=="}"#,
                Some(r#"{"SearchString":"YmxvY2tlZA=="}"#),
            ),
            (
                // The seven digits of `blocked` spell five bytes (`6e 5a 1c 91 e7`): one
                // whole group of four digits and a trailing group of three, which carries
                // two of them.
                "text that is no base64 at all, but spells digits",
                r#"{"SearchString":"blocked"}"#,
                Some(r#"{"SearchString":"blockec="}"#),
            ),
            (
                "URL-safe digits the standard alphabet does not spell",
                r#"{"SearchString":"YmxvY2tlZA-_"}"#,
                Some(r#"{"SearchString":"YmxvY2tlZA=="}"#),
            ),
            (
                "an empty value, which is the empty blob",
                r#"{"SearchString":""}"#,
                None,
            ),
            (
                "a statement nested under a logical operand",
                r#"{"Statement":{"NotStatement":{"Statement":{"ByteMatchStatement":{"SearchString":"YmxvY2tlZA"}}}}}"#,
                Some(
                    r#"{"Statement":{"NotStatement":{"Statement":{"ByteMatchStatement":{"SearchString":"YmxvY2tlZA=="}}}}}"#,
                ),
            ),
            (
                "the second rule of a list",
                r#"{"Rules":[{"Statement":{"ByteMatchStatement":{"SearchString":"YQ=="}}},{"Statement":{"ByteMatchStatement":{"SearchString":"YQ"}}}]}"#,
                Some(
                    r#"{"Rules":[{"Statement":{"ByteMatchStatement":{"SearchString":"YQ=="}}},{"Statement":{"ByteMatchStatement":{"SearchString":"YQ=="}}}]}"#,
                ),
            ),
            (
                "a body naming no blob member",
                r#"{"Scope":"REGIONAL","Rules":[]}"#,
                None,
            ),
            (
                "a value whose text merely carries the member's name",
                r#"{"Scope":"SearchString"}"#,
                None,
            ),
            ("a body that is not an object", r#"["SearchString"]"#, None),
            ("a body that is not JSON at all", "SearchString", None),
        ];

        for (case, sent, expected) in rows {
            let rebuilt = with_blob_text_canonical(&request(sent));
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
                    assert_eq!(body, expected, "case {case:?}: expected {expected}, got {body}");
                    assert_eq!(
                        rebuilt.headers().get("content-length"),
                        Some(body.len().to_string().as_str()),
                        "case {case:?}: expected the rebuilt body's own length, got {body}"
                    );
                }
            }
        }
    }
}
