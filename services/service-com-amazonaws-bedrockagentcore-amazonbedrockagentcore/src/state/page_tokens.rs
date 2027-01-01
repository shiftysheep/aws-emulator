// SPDX-License-Identifier: CC0-1.0

//! PAGE TOKENS: what a `nextToken` of this service is bound to, and how each paginated
//! operation refuses one it did not issue.
//!
//! # A token is bound to the listing that issued it
//!
//! A pagination token is only meaningful for an otherwise identical request, so a token this
//! service hands out carries the position AND the listing it was computed over: the resource
//! the page was read from and the criteria that selected it ([`page_scope`]). A token
//! replayed against another selection — a different metadata filter, another session, another
//! container — resumes nothing, because the row it names sits in a list that was never
//! described; it is refused rather than served from a page computed for something else.
//!
//! The binding is done by composing the token's KIND
//! ([`super::encode_next_token`] keys a token by it), so a listing that narrows nothing is
//! bound to its resource alone and nothing else about the coding changes.
//!
//! # Each operation refuses in its OWN words
//!
//! The refusal is not one sentence service-wide: each operation publishes the error class it
//! models for an unusable token and the sentence AWS answers with. RECORDED, by surface:
//!
//! * the memory container's ACTORS and SESSIONS listings — `InvalidInputException` with
//!   [`MEMORY_INDEX_PAGE_TOKEN_MESSAGE`];
//! * a session's EVENTS listing — `ValidationException` with
//!   [`EVENT_PAGE_TOKEN_MESSAGE`];
//! * the memory RECORD listing and the relevance search over records —
//!   `InvalidInputException` with [`MEMORY_RECORD_PAGE_TOKEN_MESSAGE`];
//! * the EVALUATION surface's listings — `ValidationException`, worded by
//!   [`evaluation_page_token_message`]: a token that could not be DECODED is reported with
//!   the decoder's own reason for it, and one that decoded but resumes nothing with
//!   [`EVALUATION_PAGE_TOKEN_MESSAGE`];
//! * the PAYMENTS surface's listings — `ValidationException` with
//!   [`PAYMENT_PAGE_TOKEN_MESSAGE`];
//! * the RECOMMENDATION surface's listing — `ValidationException` with
//!   [`RECOMMENDATION_PAGE_TOKEN_MESSAGE`];
//! * the TOOLS surface's session listings (browsers, code interpreters) —
//!   `ValidationException` with [`TOOLS_SESSION_PAGE_TOKEN_MESSAGE`];
//! * the memory container's EXTRACTION JOB listing — `ValidationException` with
//!   [`EXTRACTION_JOB_PAGE_TOKEN_MESSAGE`].
//!
//! An operation whose model declares no `InvalidInputException` cannot answer one, so the
//! class is the one its own model carries; the sentence is the one its surface publishes.
//! Two surfaces may word a refusal ALIKE and still be two surfaces: the sentence belongs to
//! the surface that publishes it, so none of them is derived from another's.

/// The sentence the memory container's ACTORS and SESSIONS listings refuse an unusable
/// `nextToken` with, carried by the `InvalidInputException` both of them model.
pub const MEMORY_INDEX_PAGE_TOKEN_MESSAGE: &str = "Invalid next token";

/// The sentence a session's EVENTS listing refuses an unusable `nextToken` with, carried by
/// the `ValidationException` it models. It is the one of these sentences that ends in a full
/// stop, which is how a client tells it from the others.
pub const EVENT_PAGE_TOKEN_MESSAGE: &str = "Invalid next token.";

/// The sentence the memory RECORD listing and the relevance search over records refuse an
/// unusable `nextToken` with, carried by the `InvalidInputException` both of them model.
pub const MEMORY_RECORD_PAGE_TOKEN_MESSAGE: &str = "Provided next token is not valid";

/// The sentence the EVALUATION surface's listings refuse a `nextToken` they DID read back
/// but cannot resume with, carried by the `ValidationException` they model — the only class
/// they declare for a refused value. A token that cannot be DECODED at all is reported by the
/// decoder's own reason instead ([`evaluation_page_token_message`]).
pub const EVALUATION_PAGE_TOKEN_MESSAGE: &str =
    "The provided nextToken is invalid. Use the nextToken value returned by a previous request.";

/// The sentence the PAYMENTS surface's listings refuse an unusable `nextToken` with, carried
/// by the `ValidationException` they model. That surface reports a token it cannot resume as
/// a precondition of its data layer rather than naming the member.
pub const PAYMENT_PAGE_TOKEN_MESSAGE: &str =
    "The request failed a data-layer precondition. Please check your input parameters.";

/// The sentence the TOOLS surface's session listings — `ListBrowserSessions` and
/// `ListCodeInterpreterSessions` — refuse an unusable `nextToken` with, carried by the
/// `ValidationException` both of them model (the only class either declares for a refused
/// value).
///
/// Fixed text about pagination and nothing else: no part of the request is echoed, so a
/// token this listing never issued and one it issued for another selection are the same
/// answer to the caller.
pub const TOOLS_SESSION_PAGE_TOKEN_MESSAGE: &str = "Next token for pagination is invalid";

/// The sentence the memory container's EXTRACTION JOB listing refuses an unusable
/// `nextToken` with, carried by the `ValidationException` it models.
///
/// It reads like the sentence the container's ACTORS and SESSIONS listings publish
/// ([`MEMORY_INDEX_PAGE_TOKEN_MESSAGE`]) and is not the same thing: that one travels on the
/// `InvalidInputException` those listings model, which this listing does not declare at all,
/// and neither sentence is composed from the other.
pub const EXTRACTION_JOB_PAGE_TOKEN_MESSAGE: &str = "Invalid next token";

/// The sentence the RECOMMENDATION surface's listing refuses an unusable `nextToken` with,
/// carried by the `ValidationException` it models — the only class it declares for a refused
/// value.
///
/// Fixed text naming the member and nothing else: a token's PROVENANCE is not disclosed, so a
/// token this listing never issued and one it issued for another selection are the same
/// answer to the caller.
pub const RECOMMENDATION_PAGE_TOKEN_MESSAGE: &str = "Invalid nextToken";

/// The sentence a session's EVENTS listing refuses a `nextToken` it DID issue, but for
/// another metadata filter, with: a page token carries the criteria it was computed over, so
/// resuming it under a different filter is reported as that disagreement rather than as a
/// token the operation does not know.
pub const EVENT_PAGE_TOKEN_FILTER_MISMATCH_MESSAGE: &str =
    "Initial metadata filter in the token does not match provided metadata filter";

/// The fixed text the EVALUATION surface's listings report a `nextToken` they could not
/// DECODE with, in front of the reason the decode failed.
///
/// What follows it is the decoder's own reason for THAT token, not a sentence about page
/// tokens: a caller that hand-edited an opaque token is told why the value could not be read
/// back at all.
pub const INVALID_NEXT_TOKEN_PREFIX: &str = "Invalid nextToken: ";

/// The reason the base64 decoder gives for data it cannot close into whole four-character
/// groups: the token carries two or three characters past a group, so the padding that would
/// have closed it is missing.
const INCORRECT_PADDING: &str = "Incorrect padding";

/// The padding character a base64 value closes its last group with.
const PADDING: char = '=';

/// Whether `ch` is one of the 64 characters the base64 alphabet holds. A decoder passes over
/// every other character of the value it is handed, so a token's hyphens, spaces and
/// punctuation are not data — which is what the reason below is counted over, and why it can
/// name a reason for a value a STRICTER decoder would refuse for the stray character instead.
fn is_base64_character(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '+' || ch == '/'
}

/// Why `token` could not be DECODED, as the base64 decoder of an opaque page token states
/// it, or `None` for a value the decoder reads back — whatever that value then turns out to
/// name.
///
/// A page token travels base64-encoded ([`super::encode_next_token`]), so being decodable is
/// a property of the value alone and the reason is the decoder's: data characters are counted
/// in four-character groups, a group closed by padding ends there, and a value left part way
/// through a group cannot be read — one character past a group is a count no base64 value can
/// have, and two or three are a group whose padding is missing ([`INCORRECT_PADDING`]).
#[must_use]
pub fn next_token_decode_failure(token: &str) -> Option<String> {
    // The data characters read, the position inside the current four-character group, and
    // the padding seen since the last data character.
    let (mut data, mut quad, mut pads) = (0usize, 0usize, 0usize);
    for ch in token.chars() {
        if ch == PADDING {
            pads += 1;
            // Padding that completes the group closes it, exactly as the trailing `=` of a
            // whole token does.
            if quad >= 2 && quad + pads >= 4 {
                pads = 0;
                quad = 0;
            }
            continue;
        }
        if !is_base64_character(ch) {
            continue;
        }
        pads = 0;
        data += 1;
        quad = (quad + 1) % 4;
    }
    match quad {
        0 => None,
        1 => Some(format!(
            "Invalid base64-encoded string: number of data characters ({data}) cannot be 1 more \
             than a multiple of 4"
        )),
        _ => Some(INCORRECT_PADDING.to_string()),
    }
}

/// How the EVALUATION surface's listings refuse `token`.
///
/// Two conditions, told apart: a token this surface could not DECODE at all is reported as
/// that failure, with the decoder's reason behind [`INVALID_NEXT_TOKEN_PREFIX`], and a token
/// that was read back but resumes no page of the listing is the sentence that surface
/// publishes for one ([`EVALUATION_PAGE_TOKEN_MESSAGE`]).
#[must_use]
pub fn evaluation_page_token_message(token: &str) -> String {
    match next_token_decode_failure(token) {
        Some(reason) => format!("{INVALID_NEXT_TOKEN_PREFIX}{reason}"),
        None => EVALUATION_PAGE_TOKEN_MESSAGE.to_string(),
    }
}

/// The page KIND a listing issues and accepts tokens under: the operation's own `kind`,
/// bound to the listing `scope` the page was computed over.
///
/// `scope` is the parts that SELECT the list — the resource the page is read from and the
/// criteria the request narrowed it by, in a fixed order — mixed into one opaque label by
/// this tree's one stable mixing of parts
/// ([`::service_common::stable_hex_id`]), so the token stays opaque and of bounded length
/// however long the criteria are. A caller that changes any of those parts between pages
/// presents a token of another kind, which the operation refuses.
#[must_use]
pub fn page_scope(kind: &str, scope: &[&str]) -> String {
    format!("{kind}#{}", ::service_common::stable_hex_id(scope))
}

/// What a `nextToken` presented to a listing that binds its CRITERIA separately turns out to
/// be.
///
/// A listing whose refusals tell the two conditions apart — a token it never issued, and one
/// it issued for other criteria — needs the criteria to be a part of the token it can READ
/// back rather than one folded into the kind, which is what [`encode_criteria_next_token`]
/// writes and this reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresentedPageToken {
    /// A token this listing issued for THESE criteria: resume after the row it names.
    Resumes(super::PageCursor),
    /// A token this listing issued, for other criteria than the request now states.
    OtherCriteria,
    /// No token this listing issued at all.
    Unissued,
}

/// The page kind a listing that binds its CRITERIA separately issues tokens under: the
/// operation's own `kind` (which already carries the resource the page was read from) with
/// the criteria as one further part.
///
/// A listing passes this to [`super::paginate_with`] and reads a presented token back
/// against it ([`presented_page_token`]), so the two cannot code a token differently.
#[must_use]
pub fn criteria_page_kind(kind: &str, criteria: &[&str]) -> String {
    page_scope(kind, criteria)
}

/// What `token` is to the listing `kind` over `criteria` ([`PresentedPageToken`]).
#[must_use]
pub fn presented_page_token(kind: &str, criteria: &[&str], token: &str) -> PresentedPageToken {
    if let Some(cursor) = super::decode_next_token(&criteria_page_kind(kind, criteria), token) {
        return PresentedPageToken::Resumes(cursor);
    }
    // A token of this listing carries the kind and then ONE criteria segment, whatever the
    // criteria were; a token that decodes under the kind alone was issued by this listing
    // for criteria other than the ones the request states now.
    let Ok(raw) = ::aws_smithy_types::base64::decode(token) else {
        return PresentedPageToken::Unissued;
    };
    let Ok(text) = String::from_utf8(raw) else {
        return PresentedPageToken::Unissued;
    };
    // Past the kind and its criteria segment, a cursor of this listing carries the count it
    // had reported and then the row it ended on.
    let names_a_row = |rest: &str| {
        rest.split_once(':')
            .and_then(|(_criteria, cursor)| cursor.split_once(':'))
            .is_some_and(|(reported, _row)| reported.parse::<usize>().is_ok())
    };
    match text.strip_prefix(kind).and_then(|rest| rest.strip_prefix('#')) {
        Some(rest) if names_a_row(rest) => PresentedPageToken::OtherCriteria,
        _ => PresentedPageToken::Unissued,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{decode_next_token, encode_next_token, PageCursor};
    use super::*;

    /// The cursor a row named `row` at position `reported` resumes after.
    fn cursor(reported: usize, row: &str) -> PageCursor {
        PageCursor {
            reported,
            row: row.to_string(),
        }
    }

    /// RULE: a token is accepted only under the very scope that issued it; every other
    /// scope — one differing in the resource, in one criterion, or in the ORDER two
    /// criteria are stated in — is another kind, and the token does not decode under it.
    #[test]
    fn a_token_decodes_only_under_the_scope_that_issued_it() {
        let issued = page_scope("events", &["mem-1", "actor-1", "session-1", "topic=glaze"]);
        let token = encode_next_token(&issued, 7, "row-7");
        assert_eq!(
            decode_next_token(&issued, &token),
            Some(cursor(7, "row-7")),
            "expected the issuing scope to resume after its seventh row, got {:?}",
            decode_next_token(&issued, &token)
        );

        // (case, the scope the token is replayed under)
        let rows = [
            (
                "another criterion",
                page_scope("events", &["mem-1", "actor-1", "session-1", "topic=clay"]),
            ),
            (
                "no criterion at all",
                page_scope("events", &["mem-1", "actor-1", "session-1"]),
            ),
            (
                "another session",
                page_scope("events", &["mem-1", "actor-1", "session-2", "topic=glaze"]),
            ),
            (
                "the same parts in another order",
                page_scope("events", &["actor-1", "mem-1", "session-1", "topic=glaze"]),
            ),
            (
                "another operation's listing",
                page_scope("sessions", &["mem-1", "actor-1", "session-1", "topic=glaze"]),
            ),
        ];
        for (case, replayed) in rows {
            let resumed = decode_next_token(&replayed, &token);
            assert_eq!(
                resumed, None,
                "case {case:?}: expected the token not to decode, got {resumed:?}"
            );
        }
    }

    /// RULE: a token this listing issued for other criteria is told apart from a token it
    /// never issued, so a listing whose refusals differ can word each one.
    #[test]
    fn a_token_of_other_criteria_is_told_from_one_never_issued() {
        let kind = page_scope("events", &["mem-1", "actor-1", "session-1"]);
        let token = encode_next_token(&criteria_page_kind(&kind, &["topic=glaze"]), 7, "row-7");

        // (case, the criteria the request now states, what the token is to it)
        let rows = [
            (
                "the criteria that issued it",
                vec!["topic=glaze"],
                PresentedPageToken::Resumes(cursor(7, "row-7")),
            ),
            (
                "another criterion",
                vec!["topic=clay"],
                PresentedPageToken::OtherCriteria,
            ),
            ("no criteria at all", vec![], PresentedPageToken::OtherCriteria),
        ];
        for (case, criteria, expected) in rows {
            let presented = presented_page_token(&kind, &criteria, &token);
            assert_eq!(
                presented, expected,
                "case {case:?}: expected {expected:?}, got {presented:?}"
            );
        }

        // (case, a token this listing never issued)
        let foreign = [
            ("a token that is not base64", "not a token".to_string()),
            ("base64 that is no cursor", ::aws_smithy_types::base64::encode("hello")),
            (
                "a token of another listing",
                encode_next_token(
                    &criteria_page_kind(
                        &page_scope("sessions", &["mem-1", "actor-1"]),
                        &["topic=glaze"],
                    ),
                    7,
                    "row-7",
                ),
            ),
            (
                "a token of another session's events",
                encode_next_token(
                    &criteria_page_kind(
                        &page_scope("events", &["mem-1", "actor-1", "session-2"]),
                        &["topic=glaze"],
                    ),
                    7,
                    "row-7",
                ),
            ),
        ];
        for (case, token) in foreign {
            let presented = presented_page_token(&kind, &["topic=glaze"], &token);
            assert_eq!(
                presented,
                PresentedPageToken::Unissued,
                "case {case:?}: expected Unissued, got {presented:?}"
            );
        }
    }

    /// RULE: the evaluation surface reports a token it could not DECODE with the decoder's
    /// own reason for that token, and a token it read back but cannot resume with the
    /// sentence it publishes for one.
    #[test]
    fn an_undecodable_token_is_reported_with_the_decoders_reason() {
        // (case, the token presented, the whole sentence it earns)
        let rows: Vec<(&str, String, String)> = vec![
            (
                "two data characters past a group",
                "aW52YWxpZA".to_string(),
                format!("{INVALID_NEXT_TOKEN_PREFIX}{INCORRECT_PADDING}"),
            ),
            (
                "three data characters past a group",
                "abc".to_string(),
                format!("{INVALID_NEXT_TOKEN_PREFIX}{INCORRECT_PADDING}"),
            ),
            (
                "one data character past a group, which no base64 value can be",
                "notatoken".to_string(),
                format!(
                    "{INVALID_NEXT_TOKEN_PREFIX}Invalid base64-encoded string: number of data \
                     characters (9) cannot be 1 more than a multiple of 4"
                ),
            ),
            (
                "a hyphenated token, whose hyphens are not data",
                "not-a-token".to_string(),
                format!(
                    "{INVALID_NEXT_TOKEN_PREFIX}Invalid base64-encoded string: number of data \
                     characters (9) cannot be 1 more than a multiple of 4"
                ),
            ),
            (
                "base64 that decodes but names no page",
                ::aws_smithy_types::base64::encode("hello"),
                EVALUATION_PAGE_TOKEN_MESSAGE.to_string(),
            ),
            (
                "a token of another listing, which decodes",
                encode_next_token(&page_scope("sessions", &["mem-1"]), 1, "row-1"),
                EVALUATION_PAGE_TOKEN_MESSAGE.to_string(),
            ),
            (
                "an empty token, which decodes to nothing",
                String::new(),
                EVALUATION_PAGE_TOKEN_MESSAGE.to_string(),
            ),
        ];
        for (case, token, expected) in rows {
            let stated = evaluation_page_token_message(&token);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: every token this service ISSUES decodes, so no page of a walk is ever reported
    /// as an undecodable token.
    #[test]
    fn a_token_this_service_issued_always_decodes() {
        for reported in [0usize, 1, 2, 3, 7, 100] {
            for row in ["row-1", "a row with : in it", &"r".repeat(reported + 1)] {
                let token = encode_next_token(&page_scope("abTests", &[]), reported, row);
                let failure = next_token_decode_failure(&token);
                assert!(
                    failure.is_none(),
                    "case {reported} rows ending on {row:?}: expected the issued token to \
                     decode, got {failure:?}"
                );
            }
        }
    }

    /// RULE: the refusal sentences are distinct, so a client can tell which surface refused
    /// its token.
    #[test]
    fn each_surface_publishes_its_own_sentence() {
        let sentences = [
            MEMORY_INDEX_PAGE_TOKEN_MESSAGE,
            EVENT_PAGE_TOKEN_MESSAGE,
            MEMORY_RECORD_PAGE_TOKEN_MESSAGE,
            EVALUATION_PAGE_TOKEN_MESSAGE,
            PAYMENT_PAGE_TOKEN_MESSAGE,
        ];
        for (at, sentence) in sentences.iter().enumerate() {
            assert!(
                !sentence.is_empty(),
                "case the sentence at {at}: expected a sentence, got an empty one"
            );
            let same = sentences
                .iter()
                .filter(|other| *other == sentence)
                .count();
            assert_eq!(
                same, 1,
                "case {sentence:?}: expected it to be published by one surface, got {same}"
            );
        }
    }
}
