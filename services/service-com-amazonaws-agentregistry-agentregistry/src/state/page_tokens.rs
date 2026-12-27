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
//! a version tag, the READ the position belongs to ([`LIST_POSITION`], [`SEARCH_POSITION`]),
//! then the fields of the position, separated. Both reads frame through it, so the tag and
//! the layout are stated once — which is what lets either read tell its own position from the
//! other's by the read the framing names, rather than by a shape the other module declares or
//! by a field count the two could come to share.
//!
//! What a position SAYS about the request it was issued for is fingerprinted one way too
//! ([`canonical_field`], [`canonical_count`], [`fingerprint_of`]): a paginated read is
//! resumed only by a request that still asks for the RECORD SET the position indexes into, so
//! each read carries a digest of the members that select that set — and a digest rather than
//! the members themselves, so a token hands no part of the request back to whoever holds it.
//!
//! The same distinction decides which modelled refusal a `nextToken` that names no page
//! draws, so both reads answer one class of mistake in one shape ([`not_issued`],
//! [`not_resumable`]): a string this service never issued is no position at all and cannot be
//! parsed as one, while a token it DID issue is a well-formed value of the member it arrived
//! in that the request may not resume with — a validation failure of that field, naming the
//! member and the rule the request broke.

use std::fmt::Write as _;

use sha2::{Digest, Sha256};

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
/// tells its own position from the sibling read's by the read the framing names
/// ([`framed_payload`]), which holds only while the two agree on this tag.
const TOKEN_PREFIX: &str = "v1:";

/// The paginated read a framed position belongs to, as the framing names it: the walk over
/// one registry's records, and the page of one ranked search.
///
/// Both are declared HERE, the one place the framing is written, so neither read can mint
/// under the other's name and a position belongs to exactly one read — whatever fields the
/// two happen to frame, and however many of them.
pub const LIST_POSITION: &str = "list";
/// The ranked search read's positions, the sibling of [`LIST_POSITION`].
pub const SEARCH_POSITION: &str = "search";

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

/// The `nextToken` the read `of` hands back for the position `fields` name: the version tag,
/// the read the position belongs to, then the fields in order, minted as every opaque token
/// of this service is ([`mint`]).
pub fn framed(key: &PageTokenKey, of: &str, fields: &[&str]) -> String {
    mint(
        key,
        &format!(
            "{TOKEN_PREFIX}{of}{FIELD_SEPARATOR}{}",
            fields.join(FIELD_SEPARATOR)
        ),
    )
}

/// The `FIELDS` fields of the position `token` names for the read `of`, or [`NotIssued`] for
/// every value that frames none: one this store did not mint, one under another version tag,
/// one framed for this service's OTHER paginated read — which is what tells the two apart —
/// and one carrying any other number of fields.
///
/// The authenticator is checked first ([`payload`]), so what is un-framed below is a
/// payload this store wrote and never a string a caller assembled.
pub fn framed_payload<const FIELDS: usize>(
    key: &PageTokenKey,
    of: &str,
    token: &str,
) -> Result<[String; FIELDS], NotIssued> {
    // The work is done once, for any read and any field count, so the framing is one body
    // rather than a copy per read.
    let fields = framed_fields(key, of, token, FIELDS).ok_or(NotIssued)?;
    fields.try_into().map_err(|_| NotIssued)
}

/// The fields of the position `token` frames when it frames exactly `fields` of them for the
/// read `of`, or `None`: the whole framing rule, in one place and over one read.
fn framed_fields(
    key: &PageTokenKey,
    of: &str,
    token: &str,
    fields: usize,
) -> Option<Vec<String>> {
    let decoded = payload(key, token)?;
    let position = decoded.strip_prefix(TOKEN_PREFIX)?;
    let (named_read, position) = position.split_once(FIELD_SEPARATOR)?;
    if named_read != of {
        return None;
    }
    let framed: Vec<String> = position
        .split(FIELD_SEPARATOR)
        .map(ToString::to_string)
        .collect();
    (framed.len() == fields).then_some(framed)
}

/// One field of the canonical text a position's fingerprint is taken over: length-prefixed,
/// so no two different selections can write the same text.
pub fn canonical_field(into: &mut String, tag: &str, value: &str) {
    let _ = write!(into, "{tag}{}:{value};", value.len());
}

/// How many entries of one kind the canonical text goes on to spell: written before them, so
/// a selection naming more of something cannot write the text of one naming fewer.
pub fn canonical_count(into: &mut String, count: usize) {
    let _ = write!(into, "n{count};");
}

/// The fingerprint a position carries of the request members that SELECT its record set: the
/// digest of the canonical text those members were read into.
///
/// One function for both reads, so a position of either names its own request by the same
/// rule, and a resuming request that asks for the same record set fingerprints alike however
/// it spelled the request.
pub fn fingerprint_of(canonical: &str) -> String {
    ::hex::encode(Sha256::digest(canonical.as_bytes()))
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
        // The payload forms this service's two reads carry: a list position (a registry, the
        // filters its records were selected by and a record id), a search position (an
        // expiry, a count and a fingerprint), and the edge forms of either — empty, and the
        // version tag alone.
        for case in [
            "",
            "v1:",
            "v1:list:abc123def456:0123456789abcdef:rec000000001",
            "v1:search:1800000000:5:0123456789abcdef",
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

    /// A framed position un-frames to exactly the fields it was framed over, for exactly the
    /// read it was framed for, and to nothing under any other read or field count: the rule
    /// both paginated reads of this service frame and un-frame their positions by.
    ///
    /// The rows span what the framing generalises over — the read a position belongs to, how
    /// many fields it carries (the two forms the reads mint, and the edge forms either side of
    /// them) and what each field spells (a registry, a digest and a record of it, an expiry, a
    /// count and a digest, and empty fields).
    #[test]
    fn a_position_un_frames_only_under_the_read_and_field_count_it_was_framed_over() {
        let key = PageTokenKey::new();
        // (case, the read the position belongs to, its fields) — the list read's position,
        // the search read's, one field, positions whose fields are empty, and one longer
        // than either read mints.
        let cases: [(&str, &str, &[&str]); 5] = [
            (
                "a list position",
                LIST_POSITION,
                &["abc123def456", "0123456789abcdef", "rec000000001"],
            ),
            (
                "a search position",
                SEARCH_POSITION,
                &["1800000000", "5", "0123456789abcdef"],
            ),
            ("one field", LIST_POSITION, &["abc123def456"]),
            ("two empty fields", SEARCH_POSITION, &["", ""]),
            ("four fields", LIST_POSITION, &["a", "b", "c", "d"]),
        ];
        for (case, of, fields) in cases {
            let token = framed(&key, of, fields);
            assert_eq!(
                framed_fields(&key, of, &token, fields.len()).as_deref(),
                Some(
                    fields
                        .iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .as_slice()
                ),
                "case {case:?}: expected the fields back, got {:?}",
                framed_fields(&key, of, &token, fields.len())
            );
            // The sibling read un-frames it at no field count at all, which is what tells
            // one read's position from the other's — the two frame the same counts.
            let sibling = if of == LIST_POSITION {
                SEARCH_POSITION
            } else {
                LIST_POSITION
            };
            for count in 0..=5 {
                assert_eq!(
                    framed_fields(&key, sibling, &token, count),
                    None,
                    "case {case:?}: the {sibling} read must read no position of the {of} read, \
                     got {:?}",
                    framed_fields(&key, sibling, &token, count)
                );
            }
            // And no other field count un-frames it for the read it does belong to.
            for other in (0..=5).filter(|count| *count != fields.len()) {
                assert_eq!(
                    framed_fields(&key, of, &token, other),
                    None,
                    "case {case:?}: {other} fields must name no position, got {:?}",
                    framed_fields(&key, of, &token, other)
                );
            }
            // And the position is framed, not spelled bare: the payload inside the token
            // opens with this service's version tag and names the read it belongs to.
            let inside = payload(&key, &token)
                .unwrap_or_else(|| panic!("case {case:?}: a framed token carries a payload"));
            assert!(
                inside.starts_with(&format!("{TOKEN_PREFIX}{of}{FIELD_SEPARATOR}")),
                "case {case:?}: expected a payload framed for the {of} read, got {inside:?}"
            );
        }
    }

    /// A payload that is not framed by this service names no position, whatever its field
    /// count: the version tag and the read it names are part of the framing, so a payload
    /// under another tag (or none), and one naming no read of this service, are refused
    /// rather than un-framed.
    #[test]
    fn a_payload_under_another_version_tag_frames_no_position() {
        let key = PageTokenKey::new();
        for case in [
            "abc123def456:rec000000001",
            "v2:list:abc123def456:rec000000001",
            "v1abc123def456:rec000000001",
            "v1:walk:abc123def456:rec000000001",
            "",
        ] {
            let token = mint(&key, case);
            for of in [LIST_POSITION, SEARCH_POSITION] {
                for fields in 0..=5 {
                    assert_eq!(
                        framed_fields(&key, of, &token, fields),
                        None,
                        "case {case:?}: at {fields} fields of the {of} read, expected no \
                         position, got {:?}",
                        framed_fields(&key, of, &token, fields)
                    );
                }
            }
        }
    }

    /// What one selection narrows, as a row below states it: each entry's name and the
    /// values it narrows that name to.
    type Selection<'a> = &'a [(&'a str, &'a [&'a str])];

    /// The canonical text of one selection: how many entries it names, then each entry's name
    /// and its values — the shape a read writes such a text in.
    fn canonical(selection: Selection<'_>) -> String {
        let mut canonical = String::new();
        canonical_count(&mut canonical, selection.len());
        for (name, values) in selection {
            canonical_field(&mut canonical, "d", name);
            canonical_count(&mut canonical, values.len());
            for value in *values {
                canonical_field(&mut canonical, "v", value);
            }
        }
        canonical
    }

    /// The canonical text a position's fingerprint is taken over is length-prefixed and
    /// counted, so two selections that differ fingerprint differently however their fields run
    /// together — and one selection has one fingerprint.
    ///
    /// The rows span what the text generalises over: where a boundary falls between fields,
    /// how many entries one selection names and how many values an entry carries, and an empty
    /// value beside an absent one.
    #[test]
    fn one_selection_has_one_fingerprint_and_two_selections_have_two() {
        // (case, the selection)
        let selections: [(&str, Selection<'_>); 7] = [
            ("no entry at all", &[]),
            ("one entry with one value", &[("recordType", &["MCP"])]),
            (
                "the same entry with the value spelled one character on",
                &[("recordType", &["MCPX"])],
            ),
            (
                "the field boundary moved: one longer name, one shorter value",
                &[("recordTypeM", &["CP"])],
            ),
            ("one entry with an empty value", &[("recordType", &[""])]),
            ("one entry with no value at all", &[("recordType", &[])]),
            (
                "two entries",
                &[("descriptorType", &["http"]), ("recordType", &["MCP"])],
            ),
        ];
        for (case, selection) in selections {
            // One selection has ONE fingerprint: its text is written the same way twice.
            let fingerprint = fingerprint_of(&canonical(selection));
            assert_eq!(
                fingerprint,
                fingerprint_of(&canonical(selection)),
                "case {case:?}: one selection must fingerprint alike twice"
            );
            let others: Vec<&str> = selections
                .iter()
                .filter(|(row, other)| {
                    *row != case && fingerprint_of(&canonical(other)) == fingerprint
                })
                .map(|(row, _)| *row)
                .collect();
            assert!(
                others.is_empty(),
                "case {case:?}: another selection must fingerprint differently, got the same \
                 as {others:?}"
            );
        }
    }
}
