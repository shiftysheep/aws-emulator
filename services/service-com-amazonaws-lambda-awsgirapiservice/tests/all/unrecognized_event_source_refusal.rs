// SPDX-License-Identifier: CC0-1.0

//! What `CreateEventSourceMapping` tells a caller whose request names NO event source Lambda
//! recognizes.
//!
//! RULE: a create whose request names no event source Lambda recognizes is refused with the
//! modelled `InvalidParameterValueException` (HTTP 400) whose message OPENS with the fixed
//! sentence `Unrecognized event source.` — and carries that sentence ALONE when the request
//! names no event source at all, because there is then no value to state an expected ARN format
//! or an unsupported source ARN about. "Creates a mapping between an event source and an Lambda
//! Event Function", whose source is either the resource an `EventSourceArn` names or the
//! `SelfManagedEventSource` cluster, so a request stating neither has named nothing to poll
//! exactly as a value naming no pollable resource has.
//!
//! The rows differ along what the rule generalises over: HOW the request fails to name a source
//! — neither member stated, a member stated with nothing in it, an ARN whose vendor is no
//! source service at all, and an ARN of a source service whose resource is not the shape that
//! service is polled through — and along which source service the last two name. The controls
//! are a request naming a source that IS recognized, which must be accepted, and a request
//! naming TWO sources, which is a different fault and so is not this sentence.
//!
//! The message half this suite owns is the opening sentence; the two longer refusals are read
//! from the owners the other mapping suites read them from
//! (`tests/all/event_source_mappings.rs`'s `unsupported_source_refusal` and
//! `tests/all/event_source_mapping_source_shape_and_window.rs`'s `expected_format_refusal`), so
//! the tables cannot drift apart about one sentence.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_source_shape_and_window::expected_format_refusal;
use crate::event_source_mappings::{
    call, create_function, create_request, refusal_message, router_on, unsupported_source_refusal,
    MAPPINGS_URI, QUEUE_SOURCE,
};

/// The modelled error class a request that names no event source is refused as.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The sentence EVERY refusal of an event source Lambda does not recognize opens with, which a
/// request naming no event source at all carries on its own. Fixed text with no part taken from
/// the request.
const UNRECOGNIZED_EVENT_SOURCE: &str = "Unrecognized event source.";

/// The function every mapping below would be created for, which exists throughout.
const FUNCTION: &str = "order-consumer";

/// Lambda alone on its own engine: every row here is about what the control plane refuses
/// before any source is read, so no stream, queue or cluster has to exist for it.
fn emulator() -> MultiServiceRouter {
    router_on(&Arc::new(engine::InMemoryEngine::new()))
}

/// One row: the case, the request body beside `FunctionName`, and the whole message the
/// refusal must carry.
struct Row {
    case: &'static str,
    body: Value,
    message: String,
}

/// RULE: see the module header — a create naming no event source Lambda recognizes is refused
/// `400 InvalidParameterValueException`, with the fixed opening sentence alone where the
/// request named no source at all.
#[tokio::test]
async fn a_create_naming_no_recognized_event_source_is_refused_with_the_fixed_sentence() {
    let router = emulator();
    create_function(&router, FUNCTION).await;

    // An ARN of a vendor that is no source service at all, and two of source services whose
    // resource is not the shape that service is polled through — "Amazon DynamoDB Streams –
    // The ARN of the stream", which is the stream OF a table rather than the table, and
    // "Amazon Kinesis – The ARN of the data stream".
    const UNSUPPORTED_VENDOR: &str = "arn:aws:sns:us-east-1:000000000000:order-topic";
    const TABLE_NOT_ITS_STREAM: &str = "arn:aws:dynamodb:us-east-1:000000000000:table/orders";
    const KINESIS_WITHOUT_A_STREAM: &str = "arn:aws:kinesis:us-east-1:000000000000:order-events";

    let rows: Vec<Row> = vec![
        Row {
            case: "neither event source member stated",
            body: json!({}),
            message: UNRECOGNIZED_EVENT_SOURCE.to_string(),
        },
        Row {
            case: "an arn of a vendor that is no source service",
            body: json!({ "EventSourceArn": UNSUPPORTED_VENDOR }),
            message: unsupported_source_refusal(UNSUPPORTED_VENDOR),
        },
        Row {
            case: "an arn of a source service naming the wrong resource",
            body: json!({ "EventSourceArn": TABLE_NOT_ITS_STREAM }),
            message: expected_format_refusal("dynamodb", "table/TableName/stream/StreamId"),
        },
        Row {
            case: "an arn of another source service naming the wrong resource",
            body: json!({ "EventSourceArn": KINESIS_WITHOUT_A_STREAM }),
            message: expected_format_refusal("kinesis", "stream/StreamName"),
        },
    ];

    for Row {
        case,
        body,
        message,
    } in rows
    {
        let request = create_request(FUNCTION, None, &body);
        let answered = call(&router, "POST", MAPPINGS_URI, &request).await;
        let stated = refusal_message(&answered).unwrap_or_default();
        assert_eq!(
            (answered.status, answered.error_code(), stated.clone()),
            (400, INVALID_PARAMETER.to_string(), message.clone()),
            "case {case:?}: expected 400 {INVALID_PARAMETER} stating {message:?}, got {} {:?}",
            answered.status,
            answered.text()
        );
        assert!(
            stated.starts_with(UNRECOGNIZED_EVENT_SOURCE),
            "case {case:?}: every refusal of an unrecognized source opens with \
             {UNRECOGNIZED_EVENT_SOURCE:?}, got {stated:?}"
        );
    }
}

/// RULE's other side: a request naming a source that IS recognized is accepted, and a request
/// naming TWO sources is refused for a different fault — each source it named is recognized, so
/// that refusal is not this sentence.
#[tokio::test]
async fn a_recognized_source_is_accepted_and_naming_two_sources_is_another_fault() {
    let router = emulator();
    create_function(&router, FUNCTION).await;

    let accepted = call(
        &router,
        "POST",
        MAPPINGS_URI,
        &create_request(FUNCTION, Some(QUEUE_SOURCE), &json!({})),
    )
    .await;
    assert_eq!(
        accepted.status,
        202,
        "case {:?}: a mapping onto a queue is a recognized source, got {} {:?}",
        "a queue event source",
        accepted.status,
        accepted.text()
    );

    let cluster = json!({
        "SelfManagedEventSource": {
            "Endpoints": { "KAFKA_BOOTSTRAP_SERVERS": ["broker-1.example.com:9092"] },
        },
        "Topics": ["order-events"],
    });
    let both = call(
        &router,
        "POST",
        MAPPINGS_URI,
        &create_request(FUNCTION, Some(QUEUE_SOURCE), &cluster),
    )
    .await;
    let stated = refusal_message(&both).unwrap_or_default();
    assert_eq!(
        (both.status, both.error_code()),
        (400, INVALID_PARAMETER.to_string()),
        "case {:?}: expected 400 {INVALID_PARAMETER}, got {} {:?}",
        "both event source members stated",
        both.status,
        both.text()
    );
    assert!(
        !stated.starts_with(UNRECOGNIZED_EVENT_SOURCE),
        "case {:?}: both sources it named are recognized, so the refusal is not the \
         unrecognized-source sentence, got {stated:?}",
        "both event source members stated"
    );
}
