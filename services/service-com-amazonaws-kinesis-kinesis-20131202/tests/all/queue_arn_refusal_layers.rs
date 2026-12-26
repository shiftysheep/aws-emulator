// SPDX-License-Identifier: CC0-1.0

//! One defect of a `QueueARN`, one answer — whichever of this service's two refusal layers sees it.
//!
//! RULE: an operation that acts on a queue's records declares no `ValidationException`
//! (`smithy_query(query="operation",operation="ReceiveQueueRecords,UpdateQueueRecordsVisibility,AcknowledgeQueueRecords,ReceiveDeadLetterQueueRecords,AcknowledgeDeadLetterQueueRecords,UpdateDeadLetterQueueRecordsVisibility,RestoreDeadLetterQueueRecords")`:
//! each declares `AccessDeniedException`, `InternalFailureException`, `InvalidArgumentException`,
//! `ResourceNotFoundException` and `ThrottlingException`, the receives adding the KMS family), so a
//! `QueueARN` it cannot address a queue by is refused HTTP 400 with the one parameter error it does
//! declare, `InvalidArgumentException`, naming the parameter and the part of the queue ARN grammar
//! the value broke — and never the constraint envelope's `ValidationException`, an error class no
//! client of these operations can deserialize into a typed exception it holds.
//!
//! The sentence takes one of the two forms this parameter's refusals are recorded in, and which one
//! is a fact of the CLAUSE rather than of the layer: the clause faulting the queue NAME the ARN
//! carries reproduces the submitted ARN between "Value" and "for parameter", and every clause
//! faulting a segment of the ARN's structure names the parameter and the requirement alone.
//!
//! Which of the two layers reads a value is no fact of the API: the member's published expression
//! (`@pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`,
//! `smithy_query(query="shape",shape="com.amazonaws.kinesis#QueueARN")`) merely GENERALISES the
//! grammar — `\S+` admits a resource segment carrying further separators and `.*` admits anything at
//! all ahead of the resource — so one and the same defect falls to the request-constraint boundary
//! for one value and to the handler for another. Each row below therefore carries a PAIR of ARNs
//! breaking the SAME part of the grammar: one the expression excludes, which the boundary layer
//! reads, and one it admits, which reaches the handler. Both must earn the same code and the same
//! sentence.
//!
//! The rows differ along which part of the grammar the pair breaks — the resource the ARN addresses,
//! the account token, and the charset of the queue's name — and every row is driven against every
//! operation of the surface, over the real awsJson1_1 request path (`POST /` with `X-Amz-Target:
//! Kinesis_20131202.<Operation>`). None of them needs a queue to exist: every one is refused on the
//! identifier itself.

use serde_json::{json, Value};

use crate::stream_tags::{error_code, error_message, Emulator, REGION};

/// The parameter error every operation of this surface declares, and the only one of its client
/// errors that is about a VALUE the request carried.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// AWS's sentence for a parameter whose value is one the operation cannot use, in the form a clause
/// faulting a segment of the ARN's STRUCTURE takes: the parameter as the API spells it and the
/// reason it could not be used, with no value echoed.
fn parameter_refusal(reason: &str) -> String {
    format!("Value for parameter QueueARN is invalid. Reason: {reason}")
}

/// The same sentence in the form a clause faulting the queue NAME takes: the submitted ARN between
/// "Value" and "for parameter", reproduced as the request carried it.
fn parameter_value_refusal(arn: &str, reason: &str) -> String {
    format!("Value {arn} for parameter QueueARN is invalid. Reason: {reason}")
}

/// Every operation of the queue record surface, with the rest of a request its own input shape
/// requires: the five batch operations carry one entry of their own entry shape, the two receives
/// carry nothing but the queue.
fn record_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("ReceiveQueueRecords", json!({})),
        ("ReceiveDeadLetterQueueRecords", json!({})),
        (
            "AcknowledgeQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
        (
            "AcknowledgeDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
        (
            "UpdateQueueRecordsVisibility",
            json!({
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }]
            }),
        ),
        (
            "UpdateDeadLetterQueueRecordsVisibility",
            json!({
                "Entries": [{ "ReceiptHandle": "receipt-handle-1", "VisibilityTimeoutSeconds": 30 }]
            }),
        ),
        (
            "RestoreDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "receipt-handle-1" }] }),
        ),
    ]
}

/// The rule above, over every operation of the surface and both layers of every row.
#[tokio::test]
async fn one_queue_arn_defect_earns_one_answer_from_either_refusal_layer() {
    let emulator = Emulator::new();
    let account = engine::EMULATOR_ACCOUNT_ID;

    // Each row: the part of the grammar the pair breaks, whether the sentence stating it reproduces
    // the submitted ARN, the ARN the member's expression EXCLUDES (read by the request-constraint
    // boundary), and the ARN it ADMITS (read by the handler).
    let rows: Vec<(&str, bool, String, String)> = vec![
        (
            // A resource segment addressing a resource of another kind. The admitted twin keeps a
            // `queue/` further along, which is all the published expression asks for.
            "resource must start with 'queue/'.",
            false,
            format!("arn:aws:kinesis:{REGION}:{account}:stream/a-stream"),
            format!("arn:aws:kinesis:{REGION}:{account}:stream/a-stream:{account}:queue/q"),
        ),
        (
            // An account segment that is not the 12 digits every ARN of this service carries there.
            // The admitted twin carries 12 digits further along, where the expression looks.
            "account ID must be 12 digits.",
            false,
            format!("arn:aws:kinesis:{REGION}:12345:queue/q"),
            format!("arn:aws:kinesis:{REGION}:12345:x:{account}:queue/q"),
        ),
        (
            // A name outside the charset a name of this service is written with
            // (`smithy_query(query="shape",shape="QueueName")` -> `^[a-zA-Z0-9_.-]+$`). The
            // expression excludes only a name carrying WHITESPACE, so its admitted twin carries
            // another character no name may.
            "queue name contains invalid characters.",
            true,
            format!("arn:aws:kinesis:{REGION}:{account}:queue/a queue"),
            format!("arn:aws:kinesis:{REGION}:{account}:queue/a+queue"),
        ),
    ];

    for (reason, quotes_value, excluded, admitted) in rows {
        for layer in [
            ("the request-constraint boundary", &excluded),
            ("the handler", &admitted),
        ] {
            let (layer, arn) = layer;
            for (operation, template) in record_operations() {
                let case = format!("{operation}/{reason}/{layer}");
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
                let expected = if quotes_value {
                    parameter_value_refusal(arn, reason)
                } else {
                    parameter_refusal(reason)
                };
                let message = error_message(&response);
                assert_eq!(
                    message, expected,
                    "case {case}: expected {expected:?}, got {message:?}"
                );
                // The same requirement read the other way: the clause decides the form, so a
                // structural clause reflects no slice of the identifier back whichever layer
                // answered, and the name clause reproduces the whole of it.
                assert_eq!(
                    message.contains(arn.as_str()),
                    quotes_value,
                    "case {case}: expected the submitted value {}, got {message:?}",
                    if quotes_value { "reproduced" } else { "withheld" }
                );
            }
        }
    }
}
