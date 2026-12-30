// SPDX-License-Identifier: CC0-1.0

//! The bounds a memory-plane PAYLOAD is held to that the request boundary does not apply:
//! the constraints declared on a UNION's members, and how much CONTENT one payload may carry.
//!
//! ## The constraints a union member declares
//!
//! The framework's validating walk descends into a union's variant but applies no constraint
//! declared on the MEMBER that names it (`vendor/smithy-macros`'s codegen captures a member's
//! own `@length` / `@range` only outside a union), so a value outside what such a member
//! declares reaches a handler unchecked. Two members of this service's memory plane carry
//! such a declaration:
//!
//! * `Content$text` is `@length(min: 1, max: 100000)` — the bound applies PER conversational
//!   entry of an EVENT's payload and counts CHARACTERS, as every `@length` on a string does
//!   (source: smithy_query query="shape" shape="Content"); what a SUBMITTED item may carry is
//!   the size bound below, which is the only bound the recorded submission applies to one;
//! * `RecordExpirySpecification$recordExpiryDurationDays` is `@range(min: 31)`, "The minimum
//!   is 31 days" (source: smithy_query query="shape" shape="RecordExpirySpecification").
//!
//! ## How much content one payload may carry
//!
//! Both surfaces bound the CONTENT their payload carries at [`MAX_PAYLOAD_BYTES`] — "The
//! maximum size is 100 KB" is what `MemoryJsonData$content` documents (source: smithy_query
//! query="shape" shape="MemoryJsonData") — and each counts that content, and reaches that
//! bound, the way the recorded service does, which is not the same for the two:
//!
//! * an EVENT's payload is counted over its `json` entries alone, each as the JSON text of the
//!   document it carries, and one AT the bound is served while one PAST it is refused
//!   ([`event_payload_refusal`]). A conversational entry is not counted among them — its own
//!   bound is the modelled character length above, and the recorded service serves an event of
//!   the hundred conversational entries the model admits, each of the hundred thousand
//!   characters it admits, which is some ten megabytes of text — and neither is a `blob`
//!   entry, which carries binary content the recorded service serves past this bound;
//! * a SUBMISSION's payload is counted over EVERY item it carries — a json entry as the JSON
//!   text of its document, a conversational entry as the bytes of its own text plus
//!   [`CONVERSATIONAL_ITEM_OVERHEAD_BYTES`] — and one REACHING the bound is already refused,
//!   whether one item reaches it alone or several reach it together
//!   ([`ingest_payload_refusal`]).
//!
//! What is counted is the DOCUMENT a json entry carries, not the bytes a client's serializer
//! wrote around it: the recorded service serves a submission whose document arrived with the
//! spacing a client writes between its members, at a size those spaces would have put past the
//! bound, so the text counted here is the document as the one serializer writes it rather than
//! as one caller sent it. Neither accounting reads the request's own length: what the ENDPOINT
//! reads at all is a bound of its own ([`crate::service::memory_write_size`]), and charging the
//! JSON envelope and the members beside the payload against the payload's bound would shrink
//! the content a caller may send by the length of its `actorId`, `sessionId`, timestamp and
//! client token.
//!
//! Each is applied here, before the container is resolved and before anything is persisted —
//! where the request boundary would have refused the call — and the WORDS of a modelled
//! constraint are not this module's: a refusal it finds is stated by the same builders the
//! boundary states one with ([`crate::service::validation`]), so a constraint enforced in a
//! handler is worded exactly as the same constraint reported one level up.
//!
//! The member paths are the framework's own spelling of a position
//! (`aws_smithy_schema_server::constraints::path`): a list element contributes its 1-based
//! index and the `member` step, so a clause worded here names the path the walk would have
//! named had it reached that leaf.

use ::aws_smithy_types::Document;
use smithy_server_runtime::{Violation, ViolationKind};

use crate::ops::types::{
    Content, Conversational, IngestPayloadType, PayloadType, RecordExpirySpecification,
};

/// `Content$text`'s `@length` bounds, in characters.
const TEXT_LENGTH: (i64, i64) = (1, 100_000);

/// `RecordExpirySpecification$recordExpiryDurationDays`'s `@range` minimum, in days.
const RECORD_EXPIRY_MINIMUM_DAYS: i32 = 31;

/// The size one payload's content may reach, in bytes: 100 KiB.
pub(crate) const MAX_PAYLOAD_BYTES: usize = 102_400;

/// What one SUBMITTED conversational item costs beside the bytes of the text it carries.
///
/// The recorded submission counts its items alone, each at the bytes of its content and — for
/// a turn — this fixed overhead: the items of a submission it serves total one byte under
/// [`MAX_PAYLOAD_BYTES`] counted this way, and the items of the one it refuses reach it.
const CONVERSATIONAL_ITEM_OVERHEAD_BYTES: usize = 4;

/// How the submission surface states a payload whose content reaches [`MAX_PAYLOAD_BYTES`]:
/// the size it counted for THIS request's items, then the size it allows.
///
/// Both variable parts are sizes rather than members or values: what the caller has to change
/// is how much content it submits, and the size the service counted is what tells it by how
/// much.
fn submitted_payload_too_large(counted: usize, limit: usize) -> String {
    format!("Payload size of {counted} bytes exceeds the maximum allowed size of {limit} bytes")
}

/// How the event surface states a payload whose json entries pass [`MAX_PAYLOAD_BYTES`]: the
/// size it counted for THIS request's json payload, then the size it allows.
fn json_payload_too_large(counted: usize, limit: usize) -> String {
    format!(
        "JSON payload size of {counted} bytes exceeds the maximum allowed size of {limit} bytes"
    )
}

/// The whole message `CreateEvent`'s `payload` is refused with, or `None` when every entry
/// of it is inside what the model and the service accept.
///
/// The MODELLED bound is judged first: a conversational entry past its character length is
/// refused as that constraint, whatever else the payload carries, because that is the
/// constraint the value broke.
///
/// A json payload AT [`MAX_PAYLOAD_BYTES`] is SERVED and one past it is refused: the recorded
/// service stores an event whose json payload is exactly that size and refuses the one byte
/// more.
pub(crate) fn event_payload_refusal(member_path: &str, payload: &[PayloadType]) -> Option<String> {
    let violations = conversational_violations(
        member_path,
        payload.iter().map(|item| match item {
            PayloadType::Conversational(turn) => Some(turn),
            PayloadType::Blob(_) | PayloadType::Json(_) => None,
        }),
    );
    if let Some(message) = refusal(&violations) {
        return Some(message);
    }
    let submitted: usize = payload
        .iter()
        .filter_map(|item| match item {
            // A `blob` entry carries BINARY content rather than a json document, and the
            // recorded service serves one past this bound, so only the json entries are
            // counted.
            PayloadType::Conversational(_) | PayloadType::Blob(_) => None,
            PayloadType::Json(data) => Some(json_text_bytes(&data.content)),
        })
        .sum();
    (submitted > MAX_PAYLOAD_BYTES).then(|| json_payload_too_large(submitted, MAX_PAYLOAD_BYTES))
}

/// The whole message `IngestData`'s inline `payload` is refused with, or `None` for a payload
/// whose content is inside the size this surface accepts.
///
/// TWO sizes bound a submission, each stated in its own words:
///
/// * the json CONTENT bound the event surface holds a payload to as well — the one
///   `MemoryJsonData$content` documents — judged over the json entries alone and stated the
///   same way here as there ([`event_payload_refusal`]), because it is the same bound on the
///   same content;
/// * the submission's OWN bound on everything its payload carries, counted over every item,
///   which a payload REACHING is already refused: the recorded service refuses a payload of
///   exactly that size and serves the one byte less, whether one item reaches it alone or
///   several reach it together.
///
/// The modelled character length `Content$text` declares is applied to neither: the recorded
/// service serves a submission carrying ONE item whose text is longer than that length as long
/// as the items stay inside the size above, so the character length is applied where the
/// recorded service applies it — the event surface — and a submitted item is judged by its
/// bytes.
pub(crate) fn ingest_payload_refusal(payload: &[IngestPayloadType]) -> Option<String> {
    let json_content: usize = payload
        .iter()
        .filter_map(|item| match item {
            IngestPayloadType::Conversational(_) => None,
            IngestPayloadType::Json(data) => Some(json_text_bytes(&data.content)),
        })
        .sum();
    if json_content > MAX_PAYLOAD_BYTES {
        return Some(json_payload_too_large(json_content, MAX_PAYLOAD_BYTES));
    }
    let submitted: usize = payload.iter().map(submitted_item_bytes).sum();
    (submitted >= MAX_PAYLOAD_BYTES)
        .then(|| submitted_payload_too_large(submitted, MAX_PAYLOAD_BYTES))
}

/// How many bytes ONE submitted payload item counts for: the bytes of the content it carries —
/// a turn's text as the caller wrote it, a json entry as the JSON text of its document — plus,
/// for a turn, the fixed overhead counted beside it.
fn submitted_item_bytes(item: &IngestPayloadType) -> usize {
    match item {
        IngestPayloadType::Conversational(turn) => {
            let Content::Text(said) = &turn.content;
            said.len() + CONVERSATIONAL_ITEM_OVERHEAD_BYTES
        }
        IngestPayloadType::Json(data) => json_text_bytes(&data.content),
    }
}

/// How many bytes one json document carries: the length of the JSON text it is written in,
/// written by the maintained serializer through this tree's ONE reading of a `Document`
/// ([`crate::state::json_document_text`]) rather than by a spelling stated here.
fn json_text_bytes(document: &Document) -> usize {
    crate::state::json_document_text(document).len()
}

/// The whole message a `recordExpirySpecification` outside what its member declares is
/// refused with, or `None` for one inside it.
///
/// A specification that asks for the expiry to be REMOVED carries no duration, so there is no
/// bound for it to be outside of.
pub(crate) fn record_expiry_refusal(
    member_path: &str,
    specification: &RecordExpirySpecification,
) -> Option<String> {
    let RecordExpirySpecification::recordExpiryDurationDays(days) = specification else {
        return None;
    };
    if *days >= RECORD_EXPIRY_MINIMUM_DAYS {
        return None;
    }
    refusal(&[Violation {
        path: format!("{member_path}.recordExpiryDurationDays"),
        kind: ViolationKind::MinValue(RECORD_EXPIRY_MINIMUM_DAYS.to_string()),
        value: Some(days.to_string()),
        sensitive: false,
    }])
}

/// Every `Content$text` bound the conversational entries of one payload break, at the path
/// the framework spells for each entry's own position.
///
/// `entries` is the payload in order, with `None` for an entry that is not a conversational
/// turn: the POSITION a clause names is the entry's position in the payload the request
/// carried, so the items that are not turns are counted and skipped rather than dropped.
///
/// Collecting stops at the ceiling one message may carry
/// ([`service_common::validation::MAX_VIOLATIONS`]), so a payload the boundary bounded only
/// by its element count cannot size the sentence this produces.
fn conversational_violations<'turn>(
    member_path: &str,
    entries: impl Iterator<Item = Option<&'turn Conversational>>,
) -> Vec<Violation> {
    let mut found: Vec<Violation> = Vec::new();
    for (at, turn) in entries.enumerate() {
        if found.len() >= service_common::validation::MAX_VIOLATIONS {
            break;
        }
        let Some(turn) = turn else {
            continue;
        };
        let Content::Text(said) = &turn.content;
        let (min, max) = TEXT_LENGTH;
        // `@length` on a string counts CHARACTERS, which is the count the framework's own
        // walk checks.
        let length = i64::try_from(said.chars().count()).unwrap_or(i64::MAX);
        let broken = if length < min {
            ViolationKind::MinLength(min)
        } else if length > max {
            ViolationKind::MaxLength(max)
        } else {
            continue;
        };
        found.push(Violation {
            path: format!("{member_path}.{}.member.conversational.content.text", at + 1),
            kind: broken,
            // `SensitiveString` is what the member targets, so what it held is never stated
            // back.
            value: None,
            sensitive: true,
        });
    }
    found
}

/// The one envelope over `violations`, or `None` for no violation at all — the same words the
/// request boundary states a constraint in.
fn refusal(violations: &[Violation]) -> Option<String> {
    (!violations.is_empty())
        .then(|| crate::service::validation::stated_envelope(violations))
        .filter(|message| !message.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conversational entry carrying `said`.
    fn turn(said: &str) -> PayloadType {
        PayloadType::Conversational(Conversational {
            content: Content::Text(said.to_string()),
            role: "USER".to_string(),
        })
    }

    /// A `json` entry whose content is one string of `characters` characters.
    fn json_entry_of(characters: usize) -> PayloadType {
        PayloadType::Json(crate::ops::types::MemoryJsonData {
            content: Document::String("x".repeat(characters)),
        })
    }

    /// The same `json` entry under the submission surface's own union.
    fn submitted_json_entry_of(characters: usize) -> IngestPayloadType {
        IngestPayloadType::Json(crate::ops::types::MemoryJsonData {
            content: Document::String("x".repeat(characters)),
        })
    }

    /// A conversational entry carrying `said`, under the submission surface's own union.
    fn submitted_turn(said: &str) -> IngestPayloadType {
        IngestPayloadType::Conversational(Conversational {
            content: Content::Text(said.to_string()),
            role: "USER".to_string(),
        })
    }

    /// What a json entry of `characters` characters counts for: the JSON text of its document,
    /// which is the string's own characters inside the quotes that render it.
    fn json_content_size(characters: usize) -> usize {
        json_text_bytes(&Document::String("x".repeat(characters)))
    }

    /// RULE: an EVENT's payload is counted over its json entries, each as the JSON text of the
    /// document it carries; one AT the bound is served and one PAST it is refused, while
    /// conversational text is bounded in characters instead and is not counted among them.
    #[test]
    fn the_event_payload_is_counted_over_its_json_entries() {
        // The characters a single json entry may carry at the bound: the quotes rendering the
        // document are counted among them.
        let at_the_bound = MAX_PAYLOAD_BYTES - json_content_size(0);
        assert_eq!(
            json_content_size(at_the_bound),
            MAX_PAYLOAD_BYTES,
            "the rows below are built around a payload sitting exactly at the bound"
        );
        // (case, the payload, whether it is refused)
        let rows: [(&str, Vec<PayloadType>, bool); 5] = [
            (
                "one entry below the bound",
                vec![json_entry_of(at_the_bound - 1)],
                false,
            ),
            (
                "one entry AT the bound, which is inside it",
                vec![json_entry_of(at_the_bound)],
                false,
            ),
            (
                "one entry one byte past it",
                vec![json_entry_of(at_the_bound + 1)],
                true,
            ),
            (
                "two entries passing it together",
                vec![
                    json_entry_of(at_the_bound / 2),
                    json_entry_of(at_the_bound / 2 + 1),
                ],
                true,
            ),
            (
                "conversational entries whose characters pass it, which it does not count",
                vec![turn(&"a".repeat(100_000)), turn(&"a".repeat(100_000))],
                false,
            ),
        ];
        for (case, payload, refused) in rows {
            let answer = event_payload_refusal("payload", &payload);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }

        // The sentence states the size counted for THIS payload, so a payload one byte past
        // the bound and one far past it are told apart by it.
        for (case, characters) in [
            ("a payload one byte past the bound", at_the_bound + 1),
            ("a payload far past it", 2 * at_the_bound),
        ] {
            let counted = json_content_size(characters);
            let answer = event_payload_refusal("payload", &[json_entry_of(characters)]);
            assert_eq!(
                answer,
                Some(format!(
                    "JSON payload size of {counted} bytes exceeds the maximum allowed size of \
                     {MAX_PAYLOAD_BYTES} bytes"
                )),
                "case {case:?}: expected the counted size and the limit, got {answer:?}"
            );
        }

        // The DOCUMENT is what is counted, not the bytes a client's serializer wrote around
        // it: the same document written with spacing between its members counts the same.
        let said = "y".repeat(MAX_PAYLOAD_BYTES - 11);
        let document = ::serde_json::json!({ "said": said });
        assert_eq!(
            document.to_string().len(),
            MAX_PAYLOAD_BYTES,
            "the row below is built to sit exactly at the bound"
        );
        let carried = PayloadType::Json(crate::ops::types::MemoryJsonData {
            content: Document::Object(
                [("said".to_string(), Document::String(said))]
                    .into_iter()
                    .collect(),
            ),
        });
        assert_eq!(
            event_payload_refusal("payload", &[carried]),
            None,
            "an object document at the bound is inside it however a client spaced it out"
        );
    }

    /// RULE: a SUBMITTED payload is counted over EVERY item it carries — a turn as its text's
    /// bytes plus the per-item overhead, a json entry as the JSON text of its document — and a
    /// payload REACHING the bound is refused, whether one item reaches it alone or several
    /// reach it together, with the refusal stating the size counted.
    #[test]
    fn the_submitted_payload_is_counted_over_every_item() {
        // The text bytes one turn may carry, and half of them for a two-turn payload.
        let alone = MAX_PAYLOAD_BYTES - CONVERSATIONAL_ITEM_OVERHEAD_BYTES;
        let shared = MAX_PAYLOAD_BYTES / 2 - CONVERSATIONAL_ITEM_OVERHEAD_BYTES;
        // The characters a json item carries to be counted at the same two sizes.
        let json_alone = MAX_PAYLOAD_BYTES - json_content_size(0);
        let json_shared = MAX_PAYLOAD_BYTES / 2 - json_content_size(0);
        // (case, the payload, whether it is refused)
        let rows: [(&str, Vec<IngestPayloadType>, bool); 8] = [
            (
                "one conversational item one byte under the bound",
                vec![submitted_turn(&"m".repeat(alone - 1))],
                false,
            ),
            (
                "one conversational item at the bound",
                vec![submitted_turn(&"m".repeat(alone))],
                true,
            ),
            (
                "two conversational items one byte under it together",
                vec![
                    submitted_turn(&"m".repeat(shared)),
                    submitted_turn(&"m".repeat(shared - 1)),
                ],
                false,
            ),
            (
                "two conversational items reaching it together",
                vec![
                    submitted_turn(&"m".repeat(shared)),
                    submitted_turn(&"m".repeat(shared)),
                ],
                true,
            ),
            (
                "one json item one byte under the bound",
                vec![submitted_json_entry_of(json_alone - 1)],
                false,
            ),
            (
                "one json item at the bound",
                vec![submitted_json_entry_of(json_alone)],
                true,
            ),
            (
                "a turn and a json item reaching it together",
                vec![
                    submitted_turn(&"m".repeat(shared)),
                    submitted_json_entry_of(json_shared),
                ],
                true,
            ),
            (
                // The count is of BYTES, so text of multi-byte characters reaches the bound
                // with fewer characters than a one-byte text does.
                "a turn of multi-byte characters reaching the bound",
                vec![submitted_turn(&"\u{20ac}".repeat(alone / 3 + 1))],
                true,
            ),
        ];
        for (case, payload, refused) in rows {
            let answer = ingest_payload_refusal(&payload);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }

        // The sentence states the size counted for THIS submission and the size allowed, and
        // names neither the member nor anything of the content.
        let answer = ingest_payload_refusal(&[
            submitted_turn(&"m".repeat(shared)),
            submitted_turn(&"m".repeat(shared)),
        ]);
        assert_eq!(
            answer,
            Some(format!(
                "Payload size of {} bytes exceeds the maximum allowed size of \
                 {MAX_PAYLOAD_BYTES} bytes",
                2 * (shared + CONVERSATIONAL_ITEM_OVERHEAD_BYTES)
            )),
            "expected the counted size and the limit, got {answer:?}"
        );

        // A json item PAST the json content bound is stated in that bound's own words — the
        // same sentence the event surface states it in — naming the size counted for the json
        // content.
        let past = json_alone + 1;
        assert_eq!(
            ingest_payload_refusal(&[submitted_json_entry_of(past)]),
            Some(format!(
                "JSON payload size of {} bytes exceeds the maximum allowed size of \
                 {MAX_PAYLOAD_BYTES} bytes",
                json_content_size(past)
            )),
            "a submitted json document past the content bound is stated as that bound"
        );

        // A submission INSIDE the bound is served whatever the members beside the payload
        // carry: only the items are counted.
        assert_eq!(
            ingest_payload_refusal(&[submitted_turn("hello")]),
            None,
            "a submission well inside the bound is not refused"
        );
        // A single item carrying more text than `Content$text`'s modelled character length,
        // which the recorded submission serves while its bytes stay inside the bound.
        assert_eq!(
            ingest_payload_refusal(&[submitted_turn(&"m".repeat(100_001))]),
            None,
            "a submitted item is judged by its bytes, not by that character length"
        );
    }

    /// RULE: a conversational entry's text is held to the modelled character bound PER entry,
    /// and the clause names that entry's own position.
    #[test]
    fn a_conversational_entry_is_held_to_the_modelled_character_bound() {
        // (case, the payload, whether it is refused)
        let at_the_bound = "a".repeat(100_000);
        let past_the_bound = "a".repeat(100_001);
        let rows: [(&str, Vec<PayloadType>, bool); 5] = [
            ("one turn inside the bound", vec![turn("hello")], false),
            (
                "a turn AT the modelled maximum",
                vec![turn(&at_the_bound)],
                false,
            ),
            (
                "a turn one character past it",
                vec![turn(&past_the_bound)],
                true,
            ),
            (
                "two turns each inside it, which is not one value past it",
                vec![turn(&at_the_bound), turn("and a short one")],
                false,
            ),
            ("an empty turn, below the minimum", vec![turn("")], true),
        ];
        for (case, payload, refused) in rows {
            let answer = event_payload_refusal("payload", &payload);
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }

        // The clause names the offending ENTRY's position and the requirement, and states no
        // value of the caller's.
        let message = event_payload_refusal("payload", &[turn("ok"), turn(&past_the_bound)])
            .expect("the second entry is past the bound");
        assert_eq!(
            message,
            "1 validation error detected: Value at \
             'payload.2.member.conversational.content.text' failed to satisfy constraint: \
             Member must have length less than or equal to 100000",
            "expected the second entry's own clause, got {message:?}"
        );
    }

    /// RULE: a record expiry below the modelled floor is refused, and the clause states the
    /// member and the bound.
    #[test]
    fn a_record_expiry_below_the_modelled_floor_is_refused() {
        // (case, the duration the request asked for, whether it is refused)
        let rows: [(&str, i32, bool); 4] = [
            ("one day below the floor", 30, true),
            ("the floor itself", 31, false),
            ("well above the floor", 365, false),
            ("a day", 1, true),
        ];
        for (case, days, refused) in rows {
            let answer = record_expiry_refusal(
                "recordExpirySpecification",
                &RecordExpirySpecification::recordExpiryDurationDays(days),
            );
            assert_eq!(
                answer.is_some(),
                refused,
                "case {case:?}: expected refused={refused}, got {answer:?}"
            );
        }
        let message = record_expiry_refusal(
            "recordExpirySpecification",
            &RecordExpirySpecification::recordExpiryDurationDays(30),
        )
        .expect("30 days is below the floor");
        assert_eq!(
            message,
            "1 validation error detected: Value at \
             'recordExpirySpecification.recordExpiryDurationDays' failed to satisfy \
             constraint: Member must have value greater than or equal to 31",
            "expected the member and the modelled floor, got {message:?}"
        );
        assert_eq!(
            record_expiry_refusal(
                "recordExpirySpecification",
                &RecordExpirySpecification::Action("REMOVE".to_string())
            ),
            None,
            "a specification that removes the expiry carries no duration to bound"
        );
    }
}
