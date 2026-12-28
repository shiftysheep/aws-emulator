// SPDX-License-Identifier: CC0-1.0

//! Every part of the queue ARN grammar a `QueueARN` can break, and the clause the queue record
//! surface states it with.
//!
//! RULE: an operation that acts on a queue's records declares no `ValidationException`
//! (`smithy_query(query="operation",operation="ReceiveQueueRecords,UpdateQueueRecordsVisibility")`:
//! `ReceiveQueueRecords` lists `AccessDeniedException`, `InternalFailureException`,
//! `InvalidArgumentException`, the KMS family, `ResourceNotFoundException` and
//! `ThrottlingException`, and `UpdateQueueRecordsVisibility` the same set without the KMS family),
//! so a `QueueARN` this service cannot read as an identifier of a queue of the request's Region is
//! refused HTTP 400 with the one parameter error those operations DO declare,
//! `InvalidArgumentException`, naming the parameter as the API spells it and the part of the queue
//! ARN grammar the value broke — and never with the shared constraint envelope's
//! `ValidationException`, an error class no client of these operations can deserialize into a typed
//! exception it holds.
//!
//! The rows below are the CATALOG of those parts, one row per clause, read off the grammar this
//! service resolves a queue ARN against (`src/state/arn_format.rs`, whose segments are the ones the
//! model's own members declare: `arn`, a partition of the AWS partitions, this service, a Region
//! token, a 12-digit account, and `queue/<queue id>` with the identifier inside the
//! `^[a-zA-Z0-9_.-]+$` charset and the 1..128 length every name member of this service declares,
//! `smithy_query(query="shape",shape="QueueName")`). Each row therefore covers a clause the
//! existing suites do not reach, including the two the recorded reports cite — the resource that is
//! no queue's and the queue name that is not there at all.
//!
//! Which of this service's two refusal layers reads a value is no fact of the API: the member's
//! published expression (`@pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`,
//! `smithy_query(query="shape",shape="com.amazonaws.kinesis#QueueARN")`) only GENERALISES that
//! grammar, so some of these values are refused at the request boundary and others reach the
//! handler. Both answer alike, which is what the `layer` column of each row records.
//!
//! The last two rows are the counter-examples that keep the rule from swallowing everything: an
//! identifier that breaks NO part of the grammar is not refused as a parameter at all — it is
//! resolved, and a queue this account and Region do not hold earns the modelled lookup miss — and
//! the queue CONTROL plane, which declares `ValidationException` itself, keeps the constraint
//! envelope for the very same identifier.
//!
//! Every case drives the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>`), so the status, code and message asserted here are the ones a
//! client sees. None of them needs a queue to exist.

use serde_json::{json, Value};

use crate::stream_tags::{error_code, error_message, Emulator, REGION};

/// The parameter error every operation of the record surface declares, and the only one of its
/// client errors that is about a VALUE the request carried.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// The error class the queue CONTROL plane's own model declares and this surface's does not
/// (`smithy_query(query="operation",operation="DescribeQueue")`).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The error class a queue this account and Region do not hold earns, which every operation of the
/// surface declares.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "ResourceNotFoundException";

/// The sentence the record surface states a queue it holds no record of under the ARN a request
/// named: entirely fixed text, naming nothing of the request.
const QUEUE_NOT_FOUND_MESSAGE: &str = "The specified queue does not exist.";

/// The longest a name of a resource of this service may be
/// (`smithy_query(query="shape",shape="QueueName")` -> `@length` 1..128), which the identifier
/// inside a queue's resource segment is one of.
const MAX_NAME_LENGTH: usize = 128;

/// AWS's sentence for a parameter carrying a value the operation cannot use, in the form a clause
/// faulting a segment of the ARN's STRUCTURE takes: the parameter as the API spells it and the
/// requirement that failed, with no part of the submitted value echoed.
fn parameter_refusal(reason: &str) -> String {
    format!("Value for parameter QueueARN is invalid. Reason: {reason}")
}

/// The same sentence in the form a clause faulting the queue NAME takes: the submitted ARN
/// reproduced between "Value" and "for parameter".
fn parameter_value_refusal(arn: &str, reason: &str) -> String {
    format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
}

/// The two operations this report cites, with the rest of a request each one's own input shape
/// requires: the receive carries nothing but the queue, the visibility update one entry of its own
/// request-entry shape.
fn cited_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("ReceiveQueueRecords", json!({})),
        (
            "UpdateQueueRecordsVisibility",
            json!({
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }]
            }),
        ),
    ]
}

/// The rule above, over the whole catalog of grammar clauses and both cited operations.
#[tokio::test]
async fn every_part_of_the_queue_arn_grammar_earns_its_own_parameter_clause() {
    let emulator = Emulator::new();
    let account = engine::EMULATOR_ACCOUNT_ID;
    let name_past_the_maximum = "q".repeat(MAX_NAME_LENGTH + 1);

    // Each row: the part of the grammar the value breaks, the layer that reads it, the ARN, and the
    // sentence it earns.
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "fewer colon-separated components than an ARN carries",
            "the request-constraint boundary",
            format!("arn:aws:kinesis:{REGION}:{account}"),
            parameter_refusal("expected at least 6 colon-separated components."),
        ),
        (
            "a scheme that is no ARN's",
            "the request-constraint boundary",
            format!("urn:aws:kinesis:{REGION}:{account}:queue/a-queue"),
            parameter_refusal("invalid ARN."),
        ),
        (
            "a partition outside the AWS partitions",
            "the request-constraint boundary",
            format!("arn:gcp:kinesis:{REGION}:{account}:queue/a-queue"),
            parameter_refusal("invalid ARN."),
        ),
        (
            "another service's ARN",
            "the request-constraint boundary",
            format!("arn:aws:firehose:{REGION}:{account}:queue/a-queue"),
            parameter_refusal("service must be 'kinesis'."),
        ),
        (
            // The published expression's Region segment is `.*`, which the empty segment is among,
            // so this one travels past the boundary.
            "no Region segment at all",
            "the handler",
            format!("arn:aws:kinesis::{account}:queue/a-queue"),
            parameter_refusal("missing region."),
        ),
        (
            "an account that is not 12 digits",
            "the request-constraint boundary",
            format!("arn:aws:kinesis:{REGION}:12345:queue/a-queue"),
            parameter_refusal("account ID must be 12 digits."),
        ),
        (
            "an account that is 12 characters but not digits",
            "the request-constraint boundary",
            format!("arn:aws:kinesis:{REGION}:00000000000x:queue/a-queue"),
            parameter_refusal("account ID must be 12 digits."),
        ),
        (
            // The recorded case of this report: an ARN addressing a resource of another kind.
            "a resource of another kind",
            "the request-constraint boundary",
            format!("arn:aws:kinesis:{REGION}:{account}:stream/a-stream"),
            parameter_refusal("resource must start with 'queue/'."),
        ),
        (
            "a resource segment carrying no type at all",
            "the request-constraint boundary",
            format!("arn:aws:kinesis:{REGION}:{account}:a-queue"),
            parameter_refusal("resource must start with 'queue/'."),
        ),
        (
            // The other recorded case: the resource segment is a queue's and carries no identifier.
            "a queue resource carrying no identifier",
            "the request-constraint boundary",
            format!("arn:aws:kinesis:{REGION}:{account}:queue/"),
            parameter_refusal("missing queue name."),
        ),
        (
            // A clause about the NAME the caller supplied, which is the one form of this sentence
            // that reproduces the submitted value.
            "an identifier carrying a path separator",
            "the handler",
            format!("arn:aws:kinesis:{REGION}:{account}:queue/a/queue"),
            parameter_value_refusal(
                &format!("arn:aws:kinesis:{REGION}:{account}:queue/a/queue"),
                "queue name contains invalid characters.",
            ),
        ),
        (
            // Past the length a name of this service may be there is no name left to quote, so the
            // same clause is stated with the value withheld.
            "an identifier one past the length a name may be",
            "the handler",
            format!("arn:aws:kinesis:{REGION}:{account}:queue/{name_past_the_maximum}"),
            parameter_refusal("queue name contains invalid characters."),
        ),
        (
            // The one requirement that is about the REQUEST rather than the value alone, which only
            // the layer that knows the Region the request reached can state.
            "a well-formed identifier of another Region",
            "the handler",
            format!("arn:aws:kinesis:us-west-1:{account}:queue/a-queue"),
            parameter_refusal(&format!("region must be '{REGION}'.")),
        ),
    ];

    for (broken, layer, arn, expected) in rows {
        for (operation, template) in cited_operations() {
            let case = format!("{operation}/{broken}/{layer}");
            let mut body = template.clone();
            body["QueueARN"] = json!(arn);
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// The counter-example: an identifier that breaks NO part of the grammar is not a parameter
/// refusal at all. It is resolved, and a queue this account and Region do not hold is the modelled
/// lookup miss — so the clauses above answer malformed identifiers and nothing else.
#[tokio::test]
async fn a_well_formed_queue_arn_is_resolved_rather_than_refused() {
    let emulator = Emulator::new();
    let account = engine::EMULATOR_ACCOUNT_ID;
    let name_at_the_maximum = "q".repeat(MAX_NAME_LENGTH);

    // The rows differ along the identifier the resource segment carries: the hex id a create mints,
    // every character the charset admits, one character, and a name at the published maximum.
    let identifiers = [
        "b739880c5e591e9212301a639c3c3629",
        "aZ09_.-",
        "q",
        name_at_the_maximum.as_str(),
    ];
    for identifier in identifiers {
        for (operation, template) in cited_operations() {
            let case = format!("{operation}/an identifier of {} characters", identifier.len());
            let mut body = template.clone();
            body["QueueARN"] = json!(format!(
                "arn:aws:kinesis:{REGION}:{account}:queue/{identifier}"
            ));
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case}: expected the lookup miss, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, RESOURCE_NOT_FOUND_EXCEPTION,
                "case {case}: expected {RESOURCE_NOT_FOUND_EXCEPTION}, got {code:?} in {response}"
            );
            let message = error_message(&response);
            assert_eq!(
                message, QUEUE_NOT_FOUND_MESSAGE,
                "case {case}: expected {QUEUE_NOT_FOUND_MESSAGE:?}, got {message:?}"
            );
        }
    }
}

/// The other counter-example: the two layers are SEPARATED rather than swapped. The same malformed
/// identifiers reaching the queue CONTROL plane — whose own model declares `ValidationException`
/// (`smithy_query(query="operation",operation="DescribeQueue")`) — keep the shared constraint
/// envelope, so the parameter error above follows the operation's own model and not the word
/// "queue".
#[tokio::test]
async fn the_queue_control_plane_still_answers_the_constraint_envelope() {
    let emulator = Emulator::new();
    let account = engine::EMULATOR_ACCOUNT_ID;

    // The rows are the same malformed identifiers the catalog above refuses as parameters, one per
    // kind of segment they break.
    let arns = [
        format!("arn:aws:kinesis:{REGION}:{account}:stream/a-stream"),
        format!("arn:aws:kinesis:{REGION}:12345:queue/a-queue"),
        format!("arn:aws:kinesis:{REGION}:{account}:queue/"),
    ];
    for arn in arns {
        let case = format!("DescribeQueue/{arn}");
        let (status, response) = emulator
            .call("DescribeQueue", &json!({ "QueueARN": arn }))
            .await;
        assert_eq!(
            status, 400,
            "case {case}: expected the constraint refusal, got {status} with body {response}"
        );
        let code = error_code(&response);
        assert_eq!(
            code, VALIDATION_EXCEPTION,
            "case {case}: expected {VALIDATION_EXCEPTION}, got {code:?} in {response}"
        );
        let message = error_message(&response);
        assert!(
            message.contains("validation error detected")
                && message.contains("failed to satisfy constraint"),
            "case {case}: expected the constraint envelope, got {message:?}"
        );
    }
}
