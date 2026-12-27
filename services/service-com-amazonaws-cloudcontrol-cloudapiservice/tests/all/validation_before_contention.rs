// SPDX-License-Identifier: CC0-1.0

//! WHEN an update request is judged against the resource type's schema, and when the
//! per-identifier contention guard is consulted.
//!
//! The rule every case here holds the service to: **an update request is judged on its own merits
//! first — the patch document against the resource type's schema, and the resource model the patch
//! leaves behind against that schema too — and the per-identifier in-flight bookkeeping is
//! consulted only for a request there is nothing else to refuse. A document the schema refuses is
//! therefore answered with that refusal, word for word, whether or not another operation is
//! running against the resource, and the conflict error is stated only for an operation that
//! genuinely is in flight.**
//!
//! A conflict error reads to a client as "another operation is in flight, ask again later", so a
//! client that retries on it retries forever on a document that can never be applied — and never
//! learns which property its document broke, because the per-property complaint list is not in the
//! answer.
//!
//! The rows differ along what the rule generalises over: which part of the request the schema
//! refuses (an operation that leaves a typed property holding no value, a value outside the set
//! the schema publishes for a property, a value of a type it does not declare, a value past a
//! declared length, a property it does not declare at all, a property it declares read-only, one
//! it declares create-only, a pointer the document could not be applied through at all) and the
//! error class each carries. The control is a document the schema admits, which the same in-flight
//! operation does refuse — and which applies once that operation has run.

use serde_json::{json, Value};

use super::emulator::{code, message, progress, text, Emulator, STATUS_IN_PROGRESS};

/// The type whose resources live in the CloudWatch Logs service's own store and whose registry
/// schema types every property the rows below patch.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The wire error code of the front door's own input-validation refusal.
const VALIDATION: &str = "ValidationException";

/// The wire error code of the refusal for a document that would change a property the type's
/// schema declares create-only.
const NOT_UPDATABLE: &str = "NotUpdatableException";

/// The error code a resource under contention is refused with.
const CONCURRENT: &str = "ConcurrentOperationException";

/// How the type's own model validation refuses a model holding no value at a property the schema
/// states as a declared type AND a published value set, which a null matches neither subschema of.
///
/// Catalog source: the `RetentionInDays` property of the `AWS::Logs::LogGroup` resource provider
/// schema, an integer out of a published set of retentions.
fn enumerated_null_refusal(property: &str, declared: &str) -> String {
    format!(
        "Model validation failed (#/{property}: #: only 0 subschema matches out of 2\n\
         #/{property}: expected type: {declared}, found: Null\n\
         #/{property}: failed validation constraint for keyword [enum])"
    )
}

/// The refusal for a resource another operation is already acting on, naming the resource under
/// contention and the request that holds it.
fn contention_refusal(identifier: &str, holding: &str) -> String {
    format!("Concurrent operation found for resource {identifier} with RequestToken {holding}")
}

/// Retentions the type's schema admits, one per row, so the document that PARKS an operation on
/// the resource is one the schema admits and the owning service's handler applies.
///
/// Catalog source: the retentions `AWS::Logs::LogGroup`'s schema publishes for
/// `RetentionInDays`, the set CloudWatch Logs states for a retention policy.
const PARKED_RETENTIONS: [i64; 8] = [1, 3, 5, 30, 60, 90, 120, 150];

/// A document the type's schema admits, used to PARK an operation on the resource: nothing a row
/// is refused for comes from the parked document.
fn parking_patch(nth: usize) -> Value {
    json!([{ "op": "replace", "path": "/RetentionInDays", "value": PARKED_RETENTIONS[nth] }])
}

#[tokio::test]
async fn a_schema_refusal_is_stated_whether_or_not_another_operation_is_in_flight() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": "validation-before-contention",
                // Set here because a group reports this property only once something has set it,
                // and the rows below replace it.
                "RetentionInDays": 7,
            }),
        )
        .await;

    // (case, the document, the error code the request's own fault carries, the wording where this
    // error class's own is the requirement)
    let rows: Vec<(&str, Value, &str, Option<String>)> = vec![
        (
            "an operation reading a path the model does not carry, leaving a typed property \
             holding no value",
            json!([{ "op": "move", "from": "/NoSuchProperty", "path": "/RetentionInDays" }]),
            VALIDATION,
            Some(enumerated_null_refusal("RetentionInDays", "Integer")),
        ),
        (
            "a value outside the set the schema publishes for the property",
            json!([{ "op": "replace", "path": "/RetentionInDays", "value": 11 }]),
            VALIDATION,
            None,
        ),
        (
            "a value of a type the schema does not declare for the property",
            json!([{ "op": "replace", "path": "/KmsKeyId", "value": 7 }]),
            VALIDATION,
            None,
        ),
        (
            "a value past the length the schema declares for the property",
            json!([{ "op": "replace", "path": "/KmsKeyId", "value": "a".repeat(257) }]),
            VALIDATION,
            None,
        ),
        (
            "a property the type's schema does not declare",
            json!([{ "op": "add", "path": "/NotAProperty", "value": "anything" }]),
            VALIDATION,
            None,
        ),
        (
            "a property the schema declares read-only",
            json!([{ "op": "add", "path": "/Arn", "value": "arn:aws:logs:us-east-1:000000000000:log-group:elsewhere" }]),
            VALIDATION,
            None,
        ),
        (
            "a property the schema declares create-only",
            json!([{ "op": "replace", "path": "/LogGroupName", "value": "renamed-group" }]),
            NOT_UPDATABLE,
            None,
        ),
        (
            "an operation writing through a pointer the model does not carry, which the document \
             could not be applied through at all",
            json!([{ "op": "replace", "path": "/NoSuchProperty", "value": "anything" }]),
            VALIDATION,
            None,
        ),
    ];

    for (nth, (case, patch, expected_code, expected_message)) in rows.into_iter().enumerate() {
        // What the request is answered with while NOTHING is running against the resource: the
        // verdict on the request itself, which is what the rule says contention cannot mask.
        let (quiet_status, quiet_body) = emulator.update(LOG_GROUP, &identifier, &patch, None).await;
        assert_eq!(
            quiet_status, 400,
            "case {case:?}: expected HTTP 400 with nothing in flight, got {quiet_status} with \
             body {quiet_body:?}"
        );
        assert!(
            code(&quiet_body).contains(expected_code),
            "case {case:?}: expected {expected_code} with nothing in flight, got {:?}",
            code(&quiet_body)
        );
        if let Some(expected_message) = expected_message.as_ref() {
            assert_eq!(
                message(&quiet_body),
                *expected_message,
                "case {case:?}: expected {expected_message:?}, got {:?}",
                message(&quiet_body)
            );
        }

        // Park an operation on the very same resource: it is accepted and still running, so the
        // contention guard has something to report.
        let (status, body) = emulator
            .update(LOG_GROUP, &identifier, &parking_patch(nth), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: parking an operation must be accepted, got {status} with body {body:?}"
        );
        let parked = progress(&body);
        let holding = text(&parked, "RequestToken");
        assert_eq!(
            text(&parked, "OperationStatus"),
            STATUS_IN_PROGRESS,
            "case {case:?}: the parked operation must still be running, got {parked:?}"
        );

        // The same request, now with that operation in flight, is answered exactly as it was.
        let (status, body) = emulator.update(LOG_GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, quiet_status,
            "case {case:?}: expected HTTP {quiet_status} with an operation in flight, got \
             {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            code(&quiet_body),
            "case {case:?}: expected {:?} with an operation in flight, got {:?}",
            code(&quiet_body),
            code(&body)
        );
        assert_eq!(
            message(&body),
            message(&quiet_body),
            "case {case:?}: expected {:?} with an operation in flight, got {:?}",
            message(&quiet_body),
            message(&body)
        );
        assert!(
            !code(&body).contains(CONCURRENT) && !message(&body).contains("Concurrent operation"),
            "case {case:?}: expected no contention refusal, got {:?} / {:?}",
            code(&body),
            message(&body)
        );

        // Let the parked operation run, so the next row starts with nothing in flight.
        emulator.settled(&holding).await;
    }
}

#[tokio::test]
async fn the_contention_refusal_is_stated_for_a_document_there_is_nothing_else_to_refuse() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &json!({
                "LogGroupName": "contention-after-validation",
                "RetentionInDays": 7,
            }),
        )
        .await;

    let (status, body) = emulator
        .update(LOG_GROUP, &identifier, &parking_patch(0), None)
        .await;
    assert_eq!(
        status, 200,
        "parking an operation must be accepted, got {status} with body {body:?}"
    );
    let holding = text(&progress(&body), "RequestToken");

    // A document the type's schema admits: nothing about the request itself is wrong, so the
    // contention guard is what answers it — naming the resource and the request that holds it.
    let admitted = json!([{ "op": "replace", "path": "/RetentionInDays", "value": 14 }]);
    let (status, body) = emulator
        .update(LOG_GROUP, &identifier, &admitted, None)
        .await;
    assert_eq!(
        status, 409,
        "a well-formed document on a contended resource: expected HTTP 409, got {status} with \
         body {body:?}"
    );
    assert!(
        code(&body).contains(CONCURRENT),
        "a well-formed document on a contended resource: expected {CONCURRENT}, got {:?}",
        code(&body)
    );
    assert_eq!(
        message(&body),
        contention_refusal(&identifier, &holding),
        "a well-formed document on a contended resource: unexpected wording, got {:?}",
        message(&body)
    );

    // ...and once that operation has run, the same document applies: the refusal was about the
    // operation in flight and nothing else.
    emulator.settled(&holding).await;
    emulator
        .update_and_settle(LOG_GROUP, &identifier, &admitted)
        .await;
    let after = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        after["RetentionInDays"],
        json!(14),
        "expected the document to have applied once nothing was in flight, got {after:?}"
    );
}
