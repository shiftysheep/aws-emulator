// SPDX-License-Identifier: CC0-1.0

//! How this service states a request the framework refused before any handler ran — the
//! whole `Service::override_refusal` body, plus the two halves of that answer the seam
//! itself cannot carry.
//!
//! The framework hands a service the refusal STRUCTURALLY — one [`Violation`] per
//! constraint the request broke, each carrying the member path it sits at, what it failed
//! and what the request held there — and lets the service choose the words, because no
//! model records them. Amazon Keyspaces states three things about that answer which the
//! framework's own rendering does not:
//!
//! * a member the request ADDRESSES ITS TARGET BY — the stream's ARN and the shard
//!   iterator, the two opaque handles a call of this service is resolved from — is decoded
//!   before any modelled bound is reported, so a value outside that member's `@length` is
//!   answered with the SAME verdict an undecodable value of it earns from the handler:
//!   `ValidationException` with `errorCode` `InvalidFormat` and that handle's fixed
//!   sentence ([`crate::service::refusals`]), not with a clause about a length. Every other
//!   member — a pagination token, a keyspace or table name, a sequence number, a page size,
//!   an iterator type — is reported by the generic constraint reporter, which is the one
//!   thing that tells a caller which bound it missed;
//! * an enumerated type's value SET is listed in the order this front door walks its own
//!   table of the admissible values — a table keyed on each value's own text, read bucket
//!   by bucket ([`in_hashed_enum_order`]) — and not in the order the model declares them.
//!   The order is derived from the values themselves, so it belongs to the enumerated TYPE:
//!   one type is listed alike wherever it is carried, and a type the model gains needs
//!   nothing added here;
//! * the clauses one MEMBER earns are stated with the EXPRESSION its value had to match
//!   ahead of the bounds on that value ([`in_pattern_first_order`]): the expression is the
//!   shape of the value and every other requirement is a measure of it.
//!
//! The envelope, the clause, the member paths, the `@pattern` rendering and every
//! constraint class's requirement belong to [`service_common::validation_message`] — the
//! shared home for this wording — and to the framework behind it. None of them is spelled
//! here, so this service cannot word a constraint differently from the services that state
//! the same sentence.
//!
//! ## The two halves the seam cannot carry
//!
//! `Service::override_refusal` is handed the violations ALONE and answers an error code and
//! one message, which leaves two facts of this service's answer out of reach:
//!
//! * the VALUE a clause quotes. An AWS constraint clause states the value that broke the
//!   constraint as the request carried it, however long it was, while the framework's own
//!   walk renders it through an elision ceiling of its own — wire text AWS never emits. The
//!   value is restored where the request still is, around the operation
//!   ([`restoring_the_submitted_value`], the shared wrapper
//!   `service_common::quoted_refusals`), which re-reads the request through the framework's
//!   own machinery and then words the refusal through THIS seam, so a clause cannot differ
//!   from the walk's in anything but that half;
//! * the `errorCode` member. `ValidationException` declares it (target
//!   `ValidationExceptionType` — `smithy_query(query="shape",shape="ValidationException")`)
//!   and it is the member a client branches on to tell a malformed handle from an iterator
//!   or a token whose lifetime ran out; the framework's pre-handler renderer builds its body
//!   from a synthetic shape carrying a sentence and nothing else. So the class this seam
//!   chose is noted as it runs (`service_common::restated_refusal`) and written onto the
//!   rendered body ([`stated_body`]) — only where this service really states one, because a
//!   generic constraint refusal of this service carries no `errorCode` at all.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::quoted_refusals::QuotedRefusals;
use service_common::restated_refusal::note_refusal;
use service_common::validation_message::{
    aws_validation_refusal, in_hashed_enum_order, in_pattern_first_order,
};
use smithy_server_runtime::{ErasedOperation, Operation, Refusal, Refused, Violation, ViolationKind};

/// The error code every refusal below travels under: this service's modelled
/// `ValidationException`, which is what a client branches on, so the code is never chosen
/// apart from the message.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The body member `ValidationException` carries its refusal CLASS in, as this model
/// declares it (`smithy_query(query="shape",shape="ValidationException")`); awsJson1_0
/// carries a member under its Smithy name, and this one declares no `@jsonName`.
const ERROR_CODE_MEMBER: &str = "errorCode";

/// The `ValidationExceptionType` a value that cannot be the handle its member carries is
/// refused with: the caller has to change the request to be served, where the other three
/// (`TrimmedDataAccess`, `ExpiredIterator`, `ExpiredNextToken`) each say a lifetime ran out.
const INVALID_FORMAT: &str = "InvalidFormat";

/// The members a request ADDRESSES ITS TARGET by, each with the sentence this service
/// refuses an undecodable value of it with.
///
/// Both are opaque handles this service mints and then decodes to find the stream and the
/// position in it, so they are the members a call cannot be resolved at all without: the
/// decode runs ahead of the modelled constraint walk, and its verdict is the one a value
/// outside the member's declared bounds earns too — a value too short or too long to be a
/// handle is no better formed than one that decodes to nothing. The sentences are the very
/// ones the handlers answer an unrecognised value with
/// ([`crate::ops::get_records`], [`crate::ops::get_shard_iterator`]), so one class of
/// failure reads the same whichever layer found it.
///
/// Keyed by the MEMBER, not by the operation: `streamArn` addresses the stream for both
/// `GetShardIterator` and `GetStream`, and `shardIterator` the position for `GetRecords`
/// (`smithy_query(query="operation",operation="GetRecords,GetShardIterator,GetStream,ListStreams")`).
/// Every other member of those inputs is a NARROWING parameter rather than the address of
/// the call, and keeps the generic clause.
const ADDRESSING_HANDLES: &[(&str, &str)] = &[
    (
        "shardIterator",
        crate::service::refusals::INVALID_SHARD_ITERATOR,
    ),
    ("streamArn", crate::service::refusals::INVALID_STREAM_ARN),
];

/// How this service states `refusal` — the whole `Service::override_refusal` body.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own code and status, and nothing about it is this service's
/// to word.
pub(crate) fn stated_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // A value that cannot be the handle its member carries is answered with that handle's
    // own verdict, ahead of every clause about a bound: the request names no stream and no
    // position, so there is nothing for the rest of the walk to be about.
    if let Some(sentence) = undecodable_handle(violations) {
        debug_assert!(
            crate::ops::types::VALIDATION_EXCEPTION_TYPE_VALUES.contains(&INVALID_FORMAT),
            "{INVALID_FORMAT} is not a ValidationExceptionType the model declares"
        );
        // The class this service states for the refusal, for the member the rendered body
        // carries it in ([`stated_body`]); the seam itself answers a code and a message.
        note_refusal(INVALID_FORMAT);
        return Some(Refused {
            code: VALIDATION_EXCEPTION.to_owned(),
            message: sentence.to_owned(),
        });
    }
    // What moves before the envelope is rendered: the ORDER an enumerated type's value set
    // is listed in, and the order one member's clauses are stated in. Every clause, its
    // member path, its value half and its requirement stay the framework's.
    let listed: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    let stated: Vec<Violation> = in_pattern_first_order(&listed)
        .into_iter()
        .cloned()
        .collect();
    aws_validation_refusal(&Refusal::Invalid(stated))
}

/// The sentence the first violation of a member the request addresses its target by is
/// refused with, and `None` for a refusal about no such member.
///
/// Only a value the request CARRIED: a member absent from the request altogether held no
/// handle to decode, which is a fact about the request's shape and is stated as the `null`
/// it was by the generic reporter.
fn undecodable_handle(violations: &[Violation]) -> Option<&'static str> {
    violations.iter().find_map(|violation| {
        if matches!(violation.kind, ViolationKind::MissingRequiredMember) {
            return None;
        }
        ADDRESSING_HANDLES
            .iter()
            .find(|(member, _)| *member == violation.path)
            .map(|(_, sentence)| *sentence)
    })
}

/// `resp` as this service answers it: a refusal body naming the CLASS this service stated
/// for it in `errorCode`.
///
/// The whole [`service_common::restated_refusal::Restatement`] this service answers through.
/// `noted` is what [`stated_refusal`] recorded for the request being served — `None` for
/// every answer that is not one of the refusals this service states a class for, which is a
/// success, a modelled error a handler serialized (already carrying the member it set), the
/// scaffold's 501, and a generic constraint refusal, whose recorded wire carries no class at
/// all. The write itself is shared
/// (`service_common::error_detail_member`), is per member and non-destructive, and leaves
/// the status, the `__type`, the sentence and every other member with the renderer that
/// wrote them.
pub(crate) fn stated_body(
    _req: &RtRequest,
    resp: RtResponse,
    noted: Option<String>,
) -> RtResponse {
    let Some(error_code) = noted else {
        return resp;
    };
    service_common::error_detail_member::with_error_body_members(
        resp,
        &[VALIDATION_EXCEPTION],
        &[(ERROR_CODE_MEMBER, error_code.as_str())],
    )
}

/// `served` — one operation of this service, behind whatever layers it is already served
/// through — wrapped so that a constraint clause QUOTES the value the request carried
/// wherever the framework's own walk elided it.
///
/// `Op` is the modelled operation whose input the violations are collected against; the
/// wrapper re-reads the request through the framework's own machinery, so it cannot find a
/// different set of violations from the walk behind it, and words whatever it finds through
/// [`stated_refusal`]. Every operation of this service is served through it, because the
/// rule is the clause's and not one operation's.
///
/// Only a value the walk ELIDED is restored, and nothing of this service's state reaches the
/// clause: what a clause quotes is the caller's own value, bounded by the shared ceilings on
/// one echo and on one message (`service_common::validation`), with the clause count bounded
/// by the framework's own walk — so no request sizes a response. This model marks no member
/// `@sensitive` (its shapes carry no such trait), so there is no redacted value for the
/// restoring step to put back.
pub(crate) fn restoring_the_submitted_value<Op: Operation>(
    served: impl ErasedOperation + 'static,
) -> QuotedRefusals {
    QuotedRefusals::over_restoring_elided_values::<Op>(Box::new(served))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_smithy_types::body::SdkBody;
    use serde_json::Value;

    /// One violation of `kind` at `path`, for the value `value` the request sent.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// The envelope AWS's boundary validator opens a single-clause message with.
    const ONE_VALIDATION_ERROR: &str = "1 validation error detected: ";

    /// RULE: a value outside the declared bounds of a member the request addresses its
    /// target by is refused with that handle's own verdict — the fixed sentence and
    /// `errorCode` `InvalidFormat` — whichever bound it missed and whatever it held.
    ///
    /// The rows span both handles, both ends of a `@length`, and the operations each member
    /// is declared on.
    #[test]
    fn an_undecodable_handle_is_refused_as_an_input_format_failure() {
        // (case, the violation, the sentence it is refused with)
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "an iterator shorter than ShardIterator's minimum",
                violation("shardIterator", ViolationKind::MinLength(1), Some("")),
                crate::service::refusals::INVALID_SHARD_ITERATOR,
            ),
            (
                "an iterator longer than ShardIterator's maximum",
                violation(
                    "shardIterator",
                    ViolationKind::MaxLength(4096),
                    Some(&"i".repeat(4097)),
                ),
                crate::service::refusals::INVALID_SHARD_ITERATOR,
            ),
            (
                "an ARN shorter than StreamArn's minimum",
                violation(
                    "streamArn",
                    ViolationKind::MinLength(37),
                    Some("not-a-stream-arn"),
                ),
                crate::service::refusals::INVALID_STREAM_ARN,
            ),
            (
                "an ARN longer than StreamArn's maximum",
                violation(
                    "streamArn",
                    ViolationKind::MaxLength(1024),
                    Some(&"a".repeat(1025)),
                ),
                crate::service::refusals::INVALID_STREAM_ARN,
            ),
        ];

        for (case, broken, sentence) in rows {
            let held = broken.value.clone().unwrap_or_default();
            let stated = stated_refusal(&Refusal::Invalid(vec![broken]))
                .expect("a constraint refusal is this service's to state");
            assert_eq!(
                stated.message, sentence,
                "case {case:?}: expected {sentence:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                stated.code
            );
            // The sentence is fixed text: nothing of the refused value reaches it.
            assert!(
                !stated.message.contains(held.as_str()) || held.is_empty(),
                "case {case:?}: expected no submitted value in the sentence, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a refused request that names one of those handles is answered with the class in
    /// `errorCode`, and a body this service states no class for is answered byte for byte as
    /// its renderer wrote it.
    #[test]
    fn the_refusal_body_names_the_class_this_service_stated() {
        let rendered = format!(
            r#"{{"__type":"{VALIDATION_EXCEPTION}","message":"{}"}}"#,
            crate::service::refusals::INVALID_STREAM_ARN
        );
        let request = RtRequest::new(SdkBody::from("{}"));

        let answered = stated_body(
            &request,
            response(&rendered),
            Some(INVALID_FORMAT.to_owned()),
        );
        let document: Value = serde_json::from_slice(
            answered.body().bytes().expect("an in-memory body"),
        )
        .expect("the body is JSON");
        assert_eq!(
            document.get(ERROR_CODE_MEMBER).and_then(Value::as_str),
            Some(INVALID_FORMAT),
            "expected the class in {ERROR_CODE_MEMBER}, got {document}"
        );
        assert_eq!(
            document.get("message").and_then(Value::as_str),
            Some(crate::service::refusals::INVALID_STREAM_ARN),
            "the sentence must survive the write, got {document}"
        );

        // A generic constraint refusal states no class, so its body carries none.
        let unstated = stated_body(&request, response(&rendered), None);
        assert_eq!(
            unstated.body().bytes().expect("an in-memory body"),
            rendered.as_bytes(),
            "a body this service states no class for is answered unchanged"
        );
    }

    /// A 400 carrying `body`, as the framework's refusal renderer answers one.
    fn response(body: &str) -> RtResponse {
        RtResponse::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(400).expect("a valid status"),
            SdkBody::from(body),
        )
    }

    /// RULE: every other member's value is refused with AWS's boundary-validator envelope,
    /// whose clause names the member, the value the request carried and the requirement it
    /// missed.
    ///
    /// The rows span the constraint classes this model declares away from the two handles —
    /// a `@length` on a pagination token and on a sequence number, a `@range` on a page size
    /// and a `@pattern` on a name — read from
    /// `smithy_query(query="operation",operation="GetRecords,GetShardIterator,GetStream,ListStreams")`.
    #[test]
    fn every_other_member_keeps_the_generic_constraint_clause() {
        // (case, the violation, the clause it is stated with)
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "a pagination token shorter than its minimum",
                violation("nextToken", ViolationKind::MinLength(80), Some("t")),
                "Value 't' at 'nextToken' failed to satisfy constraint: Member must have \
                 length greater than or equal to 80",
            ),
            (
                "a sequence number shorter than its minimum",
                violation("sequenceNumber", ViolationKind::MinLength(21), Some("1")),
                "Value '1' at 'sequenceNumber' failed to satisfy constraint: Member must have \
                 length greater than or equal to 21",
            ),
            (
                "a page size above its range",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("100".to_owned()),
                    Some("101"),
                ),
                "Value '101' at 'maxResults' failed to satisfy constraint: Member must have \
                 value less than or equal to 100",
            ),
            (
                "a keyspace name the expression does not admit",
                violation(
                    "keyspaceName",
                    ViolationKind::Pattern("^[a-zA-Z0-9][a-zA-Z0-9_]{0,47}$".to_owned()),
                    Some("_probe"),
                ),
                "Value '_probe' at 'keyspaceName' failed to satisfy constraint: Member must \
                 satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9_]{0,47}",
            ),
            (
                "a shard id absent from the request",
                violation("shardId", ViolationKind::MissingRequiredMember, None),
                "Value null at 'shardId' failed to satisfy constraint: Member must not be null",
            ),
        ];

        for (case, broken, clause) in rows {
            let stated = stated_refusal(&Refusal::Invalid(vec![broken]))
                .expect("a constraint refusal is this service's to state");
            let expected = format!("{ONE_VALIDATION_ERROR}{clause}");
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: a member the request addresses its target by, left out of the request
    /// altogether, held no handle to decode and is stated as the `null` it was.
    #[test]
    fn an_absent_handle_is_stated_as_the_null_it_was() {
        for member in ADDRESSING_HANDLES.iter().map(|(member, _)| *member) {
            let stated = stated_refusal(&Refusal::Invalid(vec![violation(
                member,
                ViolationKind::MissingRequiredMember,
                None,
            )]))
            .expect("an absent required member is a constraint refusal");
            let expected = format!(
                "{ONE_VALIDATION_ERROR}Value null at '{member}' failed to satisfy constraint: \
                 Member must not be null"
            );
            assert_eq!(
                stated.message, expected,
                "case {member:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// The order the recorded refusals of this service list `ShardIteratorType`'s admissible
    /// values in — the order this front door's own table of them is walked, which is neither
    /// the order the model declares them in nor lexicographic.
    const ITERATOR_TYPES_AS_LISTED: &str =
        "[AFTER_SEQUENCE_NUMBER, LATEST, AT_SEQUENCE_NUMBER, TRIM_HORIZON]";

    /// RULE: an enumerated type's value set is listed in the order this front door's table of
    /// those values is walked, whichever order the set reached the clause in — so the listing
    /// belongs to the TYPE and not to the presentation.
    #[test]
    fn an_enum_value_set_is_listed_in_the_order_the_table_is_walked() {
        // As the model declares them
        // (`smithy_query(query="shape",shape="ShardIteratorType")`).
        let declared = [
            "TRIM_HORIZON",
            "LATEST",
            "AT_SEQUENCE_NUMBER",
            "AFTER_SEQUENCE_NUMBER",
        ];
        let reversed: Vec<&str> = declared.iter().rev().copied().collect();
        let mut sorted = declared.to_vec();
        sorted.sort_unstable();

        for (case, presented) in [
            ("as the model declares them", declared.to_vec()),
            ("reversed", reversed),
            ("sorted", sorted),
        ] {
            let stated = stated_refusal(&Refusal::Invalid(vec![violation(
                "shardIteratorType",
                ViolationKind::EnumValue(presented.iter().map(|value| (*value).to_owned()).collect()),
                Some("OLDEST_AVAILABLE"),
            )]))
            .expect("a value outside an enumerated type is a constraint refusal");
            let expected = format!(
                "{ONE_VALIDATION_ERROR}Value 'OLDEST_AVAILABLE' at 'shardIteratorType' failed \
                 to satisfy constraint: Member must satisfy enum value set: \
                 {ITERATOR_TYPES_AS_LISTED}"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: the clauses ONE member earns are stated with the expression its value had to
    /// match ahead of the bounds on that value, whichever order the walk collected them in.
    #[test]
    fn one_members_clauses_state_the_expression_before_its_bounds() {
        let too_long = "k".repeat(49);
        let pattern = violation(
            "keyspaceName",
            ViolationKind::Pattern("^[a-zA-Z0-9][a-zA-Z0-9_]{0,47}$".to_owned()),
            Some(&too_long),
        );
        let length = violation(
            "keyspaceName",
            ViolationKind::MaxLength(48),
            Some(&too_long),
        );

        for (case, collected) in [
            ("the length collected first", vec![length.clone(), pattern.clone()]),
            ("the expression collected first", vec![pattern, length]),
        ] {
            let stated = stated_refusal(&Refusal::Invalid(collected))
                .expect("a constraint refusal is this service's to state");
            let expected = format!(
                "2 validation errors detected: Value '{too_long}' at 'keyspaceName' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9][a-zA-Z0-9_]{{0,47}}; Value '{too_long}' at 'keyspaceName' failed \
                 to satisfy constraint: Member must have length less than or equal to 48"
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// RULE: an authentication refusal keeps the framework's own code and wording — nothing
    /// about it is this service's to word.
    #[test]
    fn only_an_input_constraint_refusal_is_stated_here() {
        assert_eq!(
            stated_refusal(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
    }
}
