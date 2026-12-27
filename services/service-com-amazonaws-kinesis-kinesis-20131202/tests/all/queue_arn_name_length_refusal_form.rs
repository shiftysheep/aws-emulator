// SPDX-License-Identifier: CC0-1.0

//! WHERE the two recorded forms of the `QueueARN` name refusal part, read over the identifier of a
//! queue this service genuinely HOLDS, end to end over the wire.
//!
//! RULE: a queue record operation refuses a `QueueARN` whose resource segment carries a name outside
//! the charset a name of this service is written with
//! (`smithy_query(query="shape",shape="QueueName")` -> `@length` 1..128,
//! `^[a-zA-Z0-9_.-]+$`) with HTTP 400 and the one parameter error every operation of that surface
//! declares, `InvalidArgumentException`
//! (`smithy_query(query="operation",operation="AcknowledgeDeadLetterQueueRecords")`: `QueueARN`
//! required, `@length` 1..2048, `@pattern ^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`; errors
//! `AccessDeniedException`, `InternalFailureException`, `InvalidArgumentException`,
//! `ResourceNotFoundException`, `ThrottlingException`) — and whether that sentence reproduces the
//! submitted identifier between "Value" and "for parameter" is decided by the NAME's own length and
//! by nothing else: a name within the length a name of this service may be is quoted back, a name
//! past it is withheld, because a value that long carries no name this service could hold. The
//! decision is a fact of the VALUE, so it is the same on every operation of the surface, and the
//! withheld sentence is one CONSTANT: it does not grow with the identifier the request carried.
//!
//! The rows span that one dimension — the length of the name the identifier carries, at one
//! character inside the published bound, at the bound, one character past it, far past it, and out
//! at the `QueueARN` member's own 2048-character maximum — with the base identifier being the ARN
//! the service itself minted for a held queue, continued with a further path segment, which is the
//! only way a caller reaches those lengths on a real queue. The row one character past the MEMBER's
//! own maximum is carried too, since that is where the sibling length clause takes over, and every
//! row runs against every operation of the record surface.
//!
//! The queue the rows address badly is read back afterwards: a refused identifier changes nothing
//! about it.

use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_kinesis_kinesis_20131202::state::RegionalName;

use crate::stream_tags::{error_code, error_message, poll_until_active, Emulator, REGION};

/// The parameter error every operation of the queue record surface declares, and the only one of its
/// client errors that is about a VALUE the request carried.
const INVALID_ARGUMENT_EXCEPTION: &str = "InvalidArgumentException";

/// The clause a `QueueARN` whose resource segment carries a name outside the charset and the length
/// a name of this service is written with is refused by.
const QUEUE_NAME_CLAUSE: &str = "queue name contains invalid characters.";

/// The most characters the NAME inside a resource segment carries
/// (`smithy_query(query="shape",shape="QueueName")` -> `@length` 1..128), which is where the two
/// recorded forms of the name refusal part.
const MAX_QUEUE_NAME_LENGTH: usize = 128;

/// The most characters the `QueueARN` member itself carries
/// (`smithy_query(query="shape",shape="QueueARN")` -> `@length` 1..2048): the longest identifier
/// that reaches a clause of the ARN grammar at all, and one character past it the member's own
/// length clause answers instead.
const MAX_QUEUE_ARN_LENGTH: usize = 2048;

/// The status a queue that has settled reports.
const QUEUE_ACTIVE: &str = "ACTIVE";

/// Every operation of the queue record surface, with the rest of a request its own input shape
/// requires: the five batch operations carry one entry of their own entry shape, the two receives
/// carry nothing but the queue.
fn record_operations() -> Vec<(&'static str, Value)> {
    vec![
        ("ReceiveQueueRecords", json!({})),
        ("ReceiveDeadLetterQueueRecords", json!({})),
        (
            "AcknowledgeQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "handle-this-queue-never-issued" }] }),
        ),
        (
            "AcknowledgeDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "handle-this-queue-never-issued" }] }),
        ),
        (
            "UpdateQueueRecordsVisibility",
            json!({
                "Entries": [{
                    "ReceiptHandle": "handle-this-queue-never-issued",
                    "VisibilityTimeoutSeconds": 30,
                }]
            }),
        ),
        (
            "UpdateDeadLetterQueueRecordsVisibility",
            json!({
                "Entries": [{
                    "ReceiptHandle": "handle-this-queue-never-issued",
                    "VisibilityTimeoutSeconds": 30,
                }]
            }),
        ),
        (
            "RestoreDeadLetterQueueRecords",
            json!({ "Entries": [{ "ReceiptHandle": "handle-this-queue-never-issued" }] }),
        ),
    ]
}

/// One data stream in the on-demand capacity mode queues are supported on ("Queues are supported
/// only on data streams in on-demand capacity mode", `CreateQueue`), waited for until the service
/// reports it `ACTIVE`; answers its `StreamARN`.
async fn on_demand_stream(emulator: &Emulator, case: &str, name: &str) -> String {
    emulator
        .ok(
            case,
            "CreateStream",
            &json!({
                "StreamName": name,
                "StreamModeDetails": { "StreamMode": "ON_DEMAND" },
            }),
        )
        .await;
    poll_until_active(emulator, case, name).await;
    crate::stream_tags::stream_arn(REGION, name)
}

/// One queue on `stream_arn`, created over the wire and made `ACTIVE` in the STORE rather than
/// waited for: the instant its create armed the transition for is brought forward, which is what the
/// clock does for it on its own, so a case never waits that span out. Answers its `QueueARN` — the
/// identifier the SERVICE minted, which is what every row below is a continuation of.
async fn active_queue(emulator: &Emulator, case: &str, name: &str, stream_arn: &str) -> String {
    let created = emulator
        .ok(
            case,
            "CreateQueue",
            &json!({
                "QueueName": name,
                "StreamConfigurationList": [{
                    "StreamARN": stream_arn,
                    "StartingPosition": { "Type": "TRIM_HORIZON" },
                }],
            }),
        )
        .await;
    let arn = created["QueueDescription"]["QueueARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: a create reports the queue's ARN, got {created}"))
        .to_string();
    {
        let store = emulator.store();
        let mut held = store.lock();
        let queue = held
            .queues
            .get_mut(&RegionalName::new(REGION, name))
            .unwrap_or_else(|| panic!("case {case}: the create stored the queue {name}"));
        queue.active_at = SystemTime::now();
    }
    arn
}

/// How the resource segment of a queue's ARN begins (`^arn:aws.*:kinesis:.*:\d{12}:queue/\S+$`),
/// which is where the NAME the identifier carries starts.
const QUEUE_RESOURCE: &str = ":queue/";

/// The name the resource segment of `arn` carries: everything after the `queue/` that segment begins
/// with, which is the part of the value a caller supplied as the name of a resource.
fn submitted_name(arn: &str) -> &str {
    arn.split_once(QUEUE_RESOURCE)
        .unwrap_or_else(|| panic!("a queue ARN carries a resource segment, got {arn:?}"))
        .1
}

/// The held queue's identifier continued with a further path segment, so that the NAME its resource
/// segment carries is exactly `length` characters long.
///
/// The continuation is the only way a caller reaches a long name on a queue this service holds, and
/// it is what puts the name outside the charset a name is written with whatever its length, so a row
/// varies the length alone.
fn name_of_length(queue_arn: &str, length: usize) -> String {
    let padding = length - submitted_name(queue_arn).len() - 1;
    let identifier = format!("{queue_arn}/{}", "q".repeat(padding));
    assert_eq!(
        submitted_name(&identifier).len(),
        length,
        "the row must carry a name of {length} characters, it carries {}",
        submitted_name(&identifier).len()
    );
    identifier
}

/// The held queue's identifier continued the same way, so that the IDENTIFIER is exactly `length`
/// characters long — the member's own bound, where a caller sending an oversized name ends up.
fn identifier_of_length(queue_arn: &str, length: usize) -> String {
    let padding = length - queue_arn.len() - 1;
    let identifier = format!("{queue_arn}/{}", "p".repeat(padding));
    assert_eq!(
        identifier.len(),
        length,
        "the row must carry an identifier of {length} characters, it carries {}",
        identifier.len()
    );
    identifier
}

/// RULE, over the length of the name the identifier carries and over every operation of the record
/// surface: the name clause quotes the submitted identifier back while that name is within the
/// length a name of this service may be and withholds it once the name is past that length, and the
/// member's own length clause answers an identifier past the member's own maximum — each with the
/// one error class these operations declare, at HTTP 400.
#[tokio::test]
async fn the_name_length_decides_whether_the_refusal_quotes_the_identifier() {
    let emulator = Emulator::new();
    let case = "a held queue's identifier continued";
    let stream_arn = on_demand_stream(&emulator, case, "queue-arn-name-length").await;
    let queue_arn = active_queue(&emulator, case, "arn-name-length", &stream_arn).await;

    // (the row, the identifier, the clause it breaks, whether the sentence reproduces it)
    let rows: Vec<(&str, String, String, bool)> = vec![
        (
            "a name one character inside the length a name may be",
            name_of_length(&queue_arn, MAX_QUEUE_NAME_LENGTH - 1),
            QUEUE_NAME_CLAUSE.to_string(),
            true,
        ),
        (
            "a name at the length a name may be",
            name_of_length(&queue_arn, MAX_QUEUE_NAME_LENGTH),
            QUEUE_NAME_CLAUSE.to_string(),
            true,
        ),
        (
            "a name one character past the length a name may be",
            name_of_length(&queue_arn, MAX_QUEUE_NAME_LENGTH + 1),
            QUEUE_NAME_CLAUSE.to_string(),
            false,
        ),
        (
            "a name far past the length a name may be",
            name_of_length(&queue_arn, MAX_QUEUE_NAME_LENGTH * 4),
            QUEUE_NAME_CLAUSE.to_string(),
            false,
        ),
        (
            "an identifier at the member's own maximum",
            identifier_of_length(&queue_arn, MAX_QUEUE_ARN_LENGTH),
            QUEUE_NAME_CLAUSE.to_string(),
            false,
        ),
        (
            "an identifier one character past the member's own maximum",
            identifier_of_length(&queue_arn, MAX_QUEUE_ARN_LENGTH + 1),
            format!("must have length less than or equal to {MAX_QUEUE_ARN_LENGTH}."),
            false,
        ),
    ];

    // Each row's expectation follows the RULE rather than a flag written beside it: a name clause
    // quotes the identifier exactly while the name it carries is within the length a name may be, so
    // a row that drifted to the wrong side of the bound fails here rather than silently passing.
    for (row, identifier, clause, quotes_value) in &rows {
        if clause == QUEUE_NAME_CLAUSE {
            let within = submitted_name(identifier).len() <= MAX_QUEUE_NAME_LENGTH;
            assert_eq!(
                within, *quotes_value,
                "case {row:?}: a {}-character name expects the {} form",
                submitted_name(identifier).len(),
                if within { "quoted" } else { "withheld" }
            );
        }
    }

    // What the withheld rows must share: ONE sentence, whatever identifier earned it.
    let mut withheld_name_clause: Option<String> = None;

    for (row, identifier, clause, quotes_value) in &rows {
        for (operation, template) in record_operations() {
            let case = format!("{case} / {row} / {operation}");
            let mut body = template.clone();
            body["QueueARN"] = json!(identifier);
            let (status, response) = emulator.call(operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the parameter refusal, got {status} with body {response}"
            );
            let code = error_code(&response);
            assert_eq!(
                code, INVALID_ARGUMENT_EXCEPTION,
                "case {case:?}: expected {INVALID_ARGUMENT_EXCEPTION}, got {code:?} in {response}"
            );
            let expected = if *quotes_value {
                format!("Value {identifier} for parameter QueueARN is invalid. Reason: {clause}")
            } else {
                format!("Value for parameter QueueARN is invalid. Reason: {clause}")
            };
            let message = error_message(&response);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            // The same requirement read the other way: a withheld sentence reflects no slice of the
            // identifier back, so a caller cannot size the answer by what it sent.
            assert_eq!(
                message.contains(identifier.as_str()),
                *quotes_value,
                "case {case:?}: expected the submitted identifier {}, got a {}-character message",
                if *quotes_value { "reproduced" } else { "withheld" },
                message.len()
            );
            if !quotes_value && clause == QUEUE_NAME_CLAUSE {
                let held = withheld_name_clause.get_or_insert_with(|| message.clone());
                assert_eq!(
                    *held, message,
                    "case {case:?}: expected the one withheld sentence {held:?}, got {message:?}"
                );
            }
        }
    }

    // The queue every row addressed badly is untouched: its own identifier still reads the name it
    // was created under and the status a settled queue reports.
    let described = emulator
        .ok(case, "DescribeQueue", &json!({ "QueueARN": &queue_arn }))
        .await;
    assert_eq!(
        described["QueueDescription"]["QueueName"].as_str(),
        Some("arn-name-length"),
        "case {case:?}: expected the queue read back under its own name, got {described}"
    );
    assert_eq!(
        described["QueueDescription"]["QueueStatus"].as_str(),
        Some(QUEUE_ACTIVE),
        "case {case:?}: expected the queue still {QUEUE_ACTIVE}, got {described}"
    );
}
