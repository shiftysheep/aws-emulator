// SPDX-License-Identifier: CC0-1.0

//! What tells a `nextToken` this service ISSUED from one a caller assembled.
//!
//! Both paginated reads of this service hand back an opaque token that carries the position
//! it resumes at INSIDE it: a read may not change what a later caller sees, so there is no
//! page kept on the side to look up. A read that only checked a token's SHAPE would
//! therefore honour any string of that shape — and every part of the shape is public
//! knowledge: the version tag is a constant of this crate, the registry a list token names
//! and the parameters a search token is fingerprinted over come from the request, and the
//! record ids are in every response. A caller could then name a resume position the service
//! never offered, and what these APIs document for such a value is a refusal, not a page.
//!
//! So a token carries an AUTHENTICATOR over its own payload, computed under a secret this
//! service's store draws from the system's randomness and never reveals ([`PageTokenKey`],
//! the workspace's one implementation of this distinction, held on
//! [`super::ComAmazonawsAgentregistryAgentregistryState`]): the payload stays readable by
//! the reads that minted it, and no caller can produce a payload the key authenticates. A
//! token minted by another store — another emulator process, a restarted one — is refused
//! for the same reason.
//!
//! How the authenticated bytes are SPELLED on the wire stays this service's own, and both
//! its reads spell an opaque token hexadecimal, so [`mint`] and [`payload`] are that one
//! rendering of them.
//!
//! What the authenticated bytes SAY is framed one way too ([`framed`], [`framed_payload`]):
//! a version tag, then the fields of the position, separated. Both reads frame through it,
//! so the tag and the field layout are stated once — which is what lets either read tell its
//! own position from the other's by the number of fields it un-frames, rather than by a
//! shape the other module declares.
//!
//! The same distinction decides which modelled refusal a `nextToken` that names no page
//! draws, so both reads answer one class of mistake in one shape ([`not_issued`],
//! [`not_resumable`]): a string this service never issued is no position at all and cannot be
//! parsed as one, while a token it DID issue is a well-formed value of the member it arrived
//! in that the request may not resume with — a validation failure of that field, naming the
//! member and the rule the request broke.

use super::owner::{RegistryResolution, STORE_UNAVAILABLE_MESSAGE};
use crate::ops::types::{InternalServerException, ValidationException};

pub use ::service_common::page_tokens::PageTokenKey;

/// The input member every paginated read of this service carries a resumption token in,
/// named by the field-validation refusal below.
pub const NEXT_TOKEN_MEMBER: &str = "nextToken";

/// The whole sentence a paginated read refuses a string it never issued with: such a value
/// is no position of this service at all, whichever read it was sent to, so both reads word
/// that one class one way.
pub const NOT_ISSUED_MESSAGE: &str = "nextToken is not a pagination token this service issued.";

/// The modelled `ValidationException` for a string that is no resumption token this store
/// issued — one in no shape this service mints, or one carrying no authenticator this
/// store's key accepts ([`payload`]).
///
/// Such a value names no position at all, so it cannot be PARSED as one: that is the modelled
/// `CannotParse` reason, and it names no input field that failed validation because the value
/// is not a field's value gone wrong — it is not a token.
pub fn not_issued() -> ValidationException {
    super::cannot_parse(NOT_ISSUED_MESSAGE)
}

/// The modelled `ValidationException` for a resumption token this store DID issue that the
/// request sending it may not resume with: it names the position of another request, or of
/// one whose tokens no longer name a page.
///
/// Such a token is a well-formed value of its member that broke a rule on it, which is the
/// modelled `FieldValidationFailed` reason, so the refusal names the member it arrived in and
/// states `rule` — the rule the request broke — against it. Both paginated reads answer this
/// class alike, each stating its own rule, so a caller telling "not a token at all" from "not
/// a token for this request" reads the same members from either.
pub fn not_resumable(rule: &str) -> ValidationException {
    super::field_validation(NEXT_TOKEN_MEMBER, rule)
}

/// The `nextToken` a paginated read hands back for `payload`: the authenticator this store
/// computes over it and the payload itself, hexadecimal.
pub fn mint(key: &PageTokenKey, payload: &str) -> String {
    ::hex::encode(key.mint(payload))
}

/// The version tag every payload of this service opens with, so a string framed in any
/// other shape names no position of any read of it rather than being misread as one.
///
/// Declared ONCE, here, because it is the framing BOTH reads mint and parse under: a read
/// tells its own position from the sibling read's by the number of fields the framing
/// carries ([`framed_payload`]), which holds only while the two agree on this tag.
const TOKEN_PREFIX: &str = "v1:";

/// What separates the fields of a framed payload. No field either read writes can carry
/// it — a registry id and a record id are modelled alphanumeric, a count and an instant are
/// decimal, and a search digest is hexadecimal — so framing and un-framing are inverses.
const FIELD_SEPARATOR: &str = ":";

/// A string that frames no position of the read it arrived at: it is in no shape this
/// service mints, or it carries no authenticator this store's key accepts.
///
/// Each read carries this one verdict in its own refusal type, because what a read answers
/// beside it — a position of another walk, of another search, of an expired one — is its
/// own; the verdict itself is this module's, so neither read decides it by the shape the
/// other one writes ([`not_issued`] is how it is worded).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotIssued;

/// The `nextToken` a paginated read hands back for the position `fields` name: the version
/// tag, then the fields in order, minted as every opaque token of this service is
/// ([`mint`]).
pub fn framed(key: &PageTokenKey, fields: &[&str]) -> String {
    mint(key, &format!("{TOKEN_PREFIX}{}", fields.join(FIELD_SEPARATOR)))
}

/// The `FIELDS` fields of the position `token` names, or [`NotIssued`] for every value that
/// frames none: one this store did not mint, one under another version tag, and one
/// carrying any other number of fields — the position of this service's OTHER paginated
/// read included, which is what tells the two apart.
///
/// The authenticator is checked first ([`payload`]), so what is un-framed below is a
/// payload this store wrote and never a string a caller assembled.
pub fn framed_payload<const FIELDS: usize>(
    key: &PageTokenKey,
    token: &str,
) -> Result<[String; FIELDS], NotIssued> {
    // The work is done once, for any field count, so the framing is one body rather than a
    // copy per read.
    let fields = framed_fields(key, token, FIELDS).ok_or(NotIssued)?;
    fields.try_into().map_err(|_| NotIssued)
}

/// The fields of the position `token` frames when it frames exactly `fields` of them, or
/// `None`: the whole framing rule, in one place and over one field count.
fn framed_fields(key: &PageTokenKey, token: &str, fields: usize) -> Option<Vec<String>> {
    let decoded = payload(key, token)?;
    let position = decoded.strip_prefix(TOKEN_PREFIX)?;
    let framed: Vec<String> = position
        .split(FIELD_SEPARATOR)
        .map(ToString::to_string)
        .collect();
    (framed.len() == fields).then_some(framed)
}

/// The payload `token` carries, or `None` for any value this store did not mint: one that
/// is not hexadecimal, one too short to carry an authenticator, one whose authenticator
/// does not match the payload it travels with, and one minted under another store's key.
///
/// The caller refuses such a token rather than resuming at some position of its own.
pub fn payload(key: &PageTokenKey, token: &str) -> Option<String> {
    key.cursor_of(&::hex::decode(token).ok()?)
}

/// The key this store mints and reads its pagination tokens under, or the calling read's
/// own modelled `InternalServerException` when this engine carries no store for this
/// service at all.
///
/// That failure is the same server fault [`super::owner::resolve`] answers for an engine
/// carrying no Agent Registry store, so it is carried in the same channel and worded in the
/// same sentence ([`STORE_UNAVAILABLE_MESSAGE`]); each read supplies only the variant it
/// carries that exception in.
pub fn token_key<Eng: Send + Sync + 'static, Refusal: RegistryResolution>(
    engine: &Eng,
) -> Result<PageTokenKey, Refusal> {
    match super::service_state(engine) {
        Some(state) => Ok(state.lock().page_token_key()),
        None => Err(Refusal::store_unavailable(InternalServerException {
            message: Some(STORE_UNAVAILABLE_MESSAGE.to_string()),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A payload round-trips under the key that minted it, and under no other key — whatever
    /// a caller assembles in the shape this module renders.
    #[test]
    fn a_payload_is_read_back_only_under_the_key_that_minted_it() {
        let key = PageTokenKey::new();
        let another_store = PageTokenKey::new();
        // The payload forms this service's two reads carry: a list position (a registry and
        // a record id), a search position (an expiry, a count and a fingerprint), and the
        // edge forms of either — empty, and one field only.
        for case in [
            "",
            "v1:",
            "v1:abc123def456:rec000000001",
            "v1:1800000000:5:0123456789abcdef",
        ] {
            let token = mint(&key, case);
            assert_eq!(
                payload(&key, &token).as_deref(),
                Some(case),
                "case {case:?}: expected the payload back, got {:?}",
                payload(&key, &token)
            );
            assert_eq!(
                payload(&another_store, &token),
                None,
                "case {case:?}: another store's key must read no payload, got {:?}",
                payload(&another_store, &token)
            );
            // The same payload as a caller can render it: hexadecimal, with no
            // authenticator at all and behind one it made up.
            for (forged_case, forged) in [
                ("no authenticator", ::hex::encode(case)),
                (
                    "an all-zero authenticator",
                    ::hex::encode(
                        [
                            vec![0_u8; ::service_common::page_tokens::AUTHENTICATOR_BYTES]
                                .as_slice(),
                            case.as_bytes(),
                        ]
                        .concat(),
                    ),
                ),
            ] {
                assert_eq!(
                    payload(&key, &forged),
                    None,
                    "case {case:?}: a token with {forged_case} must read no payload, got {:?}",
                    payload(&key, &forged)
                );
            }
        }
    }

    /// Anything that is not hexadecimal names no payload, so a token in another encoding is
    /// refused rather than misread.
    #[test]
    fn a_token_that_is_not_this_services_rendering_names_no_payload() {
        let key = PageTokenKey::new();
        for case in ["not-a-token", "rec000000001", "ffff", "", "0"] {
            assert_eq!(
                payload(&key, case),
                None,
                "case {case:?}: expected no payload, got {:?}",
                payload(&key, case)
            );
        }
    }

    /// A framed position un-frames to exactly the fields it was framed over, and to nothing
    /// under any other field count: the rule both paginated reads of this service frame and
    /// un-frame their positions by.
    ///
    /// The rows span what the framing generalises over — how many fields a position carries
    /// (the two forms the reads mint, and the edge forms either side of them) and what each
    /// field spells (a registry and a record of it, an expiry, a count and a digest, and
    /// empty fields).
    #[test]
    fn a_position_un_frames_only_under_the_field_count_it_was_framed_over() {
        let key = PageTokenKey::new();
        // (case, the fields of the position) — the list read's position, the search read's,
        // one field, positions whose fields are empty, and one longer than either read
        // mints.
        let cases: [(&str, &[&str]); 5] = [
            ("a list position", &["abc123def456", "rec000000001"]),
            (
                "a search position",
                &["1800000000", "5", "0123456789abcdef"],
            ),
            ("one field", &["abc123def456"]),
            ("two empty fields", &["", ""]),
            ("four fields", &["a", "b", "c", "d"]),
        ];
        for (case, fields) in cases {
            let token = framed(&key, fields);
            assert_eq!(
                framed_fields(&key, &token, fields.len()).as_deref(),
                Some(
                    fields
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .as_slice()
                ),
                "case {case:?}: expected the fields back, got {:?}",
                framed_fields(&key, &token, fields.len())
            );
            // No other field count un-frames it, which is what tells one read's position
            // from the other's.
            for other in (0..=5).filter(|count| *count != fields.len()) {
                assert_eq!(
                    framed_fields(&key, &token, other),
                    None,
                    "case {case:?}: {other} fields must name no position, got {:?}",
                    framed_fields(&key, &token, other)
                );
            }
            // And the position is framed, not spelled bare: the payload inside the token
            // opens with this service's version tag.
            let inside = payload(&key, &token)
                .unwrap_or_else(|| panic!("case {case:?}: a framed token carries a payload"));
            assert!(
                inside.starts_with(TOKEN_PREFIX),
                "case {case:?}: expected a framed payload, got {inside:?}"
            );
        }
    }

    /// A payload that is not framed by this service names no position, whatever its field
    /// count: the version tag is part of the framing, so a payload under another tag (or
    /// none) is refused rather than un-framed.
    #[test]
    fn a_payload_under_another_version_tag_frames_no_position() {
        let key = PageTokenKey::new();
        for case in [
            "abc123def456:rec000000001",
            "v2:abc123def456:rec000000001",
            "v1abc123def456:rec000000001",
            "",
        ] {
            let token = mint(&key, case);
            for fields in 0..=5 {
                assert_eq!(
                    framed_fields(&key, &token, fields),
                    None,
                    "case {case:?}: at {fields} fields, expected no position, got {:?}",
                    framed_fields(&key, &token, fields)
                );
            }
        }
    }
}
