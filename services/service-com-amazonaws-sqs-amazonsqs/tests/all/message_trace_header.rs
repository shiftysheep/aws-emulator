// SPDX-License-Identifier: CC0-1.0

//! Where the tracing context a message carries comes from, driven over the wire (`POST /`
//! with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: a send adopts the tracing context its own HTTP REQUEST carries as the
//! message's `AWSTraceHeader` system attribute when the request supplies no such attribute
//! itself — "for X-Ray traces, all Amazon Web Services services use the X-Amzn-Trace-Id header
//! from the HTTP request", so the message a traced client sends is the next hop of that
//! client's chain. A send that names the attribute has said what the message's trace is and
//! that value stands; a send carrying neither enqueues a message with no trace at all; and
//! text the service cannot read as a tracing header carries no context to adopt.
//!
//! The rows span what the rule generalises over: WHICH of the two sources the context comes
//! from (the header, the explicit attribute, both, neither), the FORM of the header (the root
//! alone, a root with the fields a tracer puts beside it, and text that names no trace), and
//! the OPERATION the send arrives on — `SendMessage` and one entry of `SendMessageBatch`,
//! where every entry of the one request belongs to the one chain.

use serde_json::{json, Value};
use service_common::xray_trace::TRACE_HEADER;
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    as_map, authorization_in, create_ok, dispatched, emulator, messages, ok, request_with, HOST,
    REGION,
};

/// The attribute a message carries its tracing context in: the one name
/// `MessageSystemAttributeNameForSends` publishes — source: `smithy_query(query="shape",
/// shape="MessageSystemAttributeNameForSends")` on this crate's model.
const TRACE_ATTRIBUTE: &str = "AWSTraceHeader";

/// A tracing header carrying the root alone, with a trace id of the published form
/// (`1-<8 hex>-<24 hex>`).
const ROOT_ONLY: &str = "Root=1-5759e988-bd862e3fe1be46a994272793";

/// The same chain with the fields a tracer puts beside the root: what an instrumented SDK
/// actually sends.
const ROOT_WITH_FIELDS: &str =
    "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1";

/// Text that names no trace: the root is not a trace id, so there is no context to carry.
const NOT_A_TRACE: &str = "Root=not-a-trace-id";

/// The context a send supplies as the attribute ITSELF, which is a different chain from
/// either header above, so a row can tell which of the two the message kept.
const EXPLICIT: &str = "Root=1-61f12345-abcdefabcdefabcdefabcdef";

/// Send one message to the queue at `url` through `operation`, with `header` on the HTTP
/// request and `explicit` as the message system attribute, and answer the parsed reply.
async fn send(
    router: &MultiServiceRouter,
    url: &str,
    operation: &str,
    header: Option<&str>,
    explicit: Option<&str>,
) -> Value {
    let attributes = explicit.map(|value| {
        json!({TRACE_ATTRIBUTE: {"DataType": "String", "StringValue": value}})
    });
    let body = match operation {
        "SendMessageBatch" => {
            let mut entry = json!({"Id": "only", "MessageBody": "payload"});
            if let Some(attributes) = attributes {
                entry["MessageSystemAttributes"] = attributes;
            }
            json!({"QueueUrl": url, "Entries": [entry]})
        }
        _ => {
            let mut request = json!({"QueueUrl": url, "MessageBody": "payload"});
            if let Some(attributes) = attributes {
                request["MessageSystemAttributes"] = attributes;
            }
            request
        }
    };
    let authorization = authorization_in(REGION);
    let target = format!("AmazonSQS.{operation}");
    let mut headers: Vec<(&str, &str)> = vec![
        ("host", HOST),
        ("content-type", "application/x-amz-json-1.0"),
        ("x-amz-target", &target),
        ("authorization", &authorization),
    ];
    if let Some(header) = header {
        headers.push((TRACE_HEADER, header));
    }
    let request = request_with(
        &headers,
        serde_json::to_vec(&body).expect("the request body serializes"),
    );
    let answer = dispatched(router, request).await;
    assert_eq!(
        answer.status, 200,
        "case {operation} with header {header:?}: expected the send to be served, got {} with \
         {}",
        answer.status, answer.body
    );
    serde_json::from_str::<Value>(&answer.body).unwrap_or(Value::Null)
}

/// The `AWSTraceHeader` the one message the queue at `url` holds reports, or `None` when it
/// carries none.
async fn carried_trace(router: &MultiServiceRouter, url: &str, case: &str) -> Option<String> {
    let reply = ok(
        router,
        "ReceiveMessage",
        json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 1,
            "WaitTimeSeconds": 1,
            "MessageSystemAttributeNames": ["All"],
        }),
    )
    .await;
    let delivered = messages(&reply);
    assert_eq!(
        delivered.len(),
        1,
        "case {case}: the message sent must come back, got {reply}"
    );
    as_map(delivered[0].get("Attributes").unwrap_or(&Value::Null))
        .get(TRACE_ATTRIBUTE)
        .cloned()
}

/// One row of the context table: the case, the trace-id header the request carries, the
/// explicit attribute the send supplies, and the context the enqueued message must carry.
type ContextRow = (
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
);

/// A message carries the tracing context of its own send: the explicit attribute where the
/// request supplied one, otherwise the request's trace-id header, and nothing where neither
/// names a trace.
#[tokio::test]
async fn a_message_carries_the_tracing_context_of_the_send_that_enqueued_it() {
    // (case, the request header, the explicit attribute, the context the message must carry)
    let rows: &[ContextRow] = &[
        (
            "the request header alone, carrying the root",
            Some(ROOT_ONLY),
            None,
            Some(ROOT_ONLY),
        ),
        (
            "the request header alone, carrying the fields a tracer adds",
            Some(ROOT_WITH_FIELDS),
            None,
            Some(ROOT_WITH_FIELDS),
        ),
        (
            "an explicit attribute beside the header, which wins",
            Some(ROOT_ONLY),
            Some(EXPLICIT),
            Some(EXPLICIT),
        ),
        (
            "an explicit attribute and no header",
            None,
            Some(EXPLICIT),
            Some(EXPLICIT),
        ),
        ("neither a header nor an attribute", None, None, None),
        (
            "a header naming no trace at all",
            Some(NOT_A_TRACE),
            None,
            None,
        ),
        (
            "a header naming no trace beside an explicit attribute",
            Some(NOT_A_TRACE),
            Some(EXPLICIT),
            Some(EXPLICIT),
        ),
    ];

    for (index, (case, header, explicit, expected)) in rows.iter().enumerate() {
        for operation in ["SendMessage", "SendMessageBatch"] {
            let router = emulator();
            let url = create_ok(&router, &format!("traced-{index}-{operation}"), &json!({})).await;
            let sent = send(&router, &url, operation, *header, *explicit).await;
            assert!(
                !sent.is_null(),
                "case {case} on {operation}: the send must answer a document, got {sent}"
            );
            let carried = carried_trace(&router, &url, case).await;
            assert_eq!(
                carried.as_deref(),
                *expected,
                "case {case} on {operation}: expected {expected:?} under {TRACE_ATTRIBUTE}, got \
                 {carried:?}"
            );
        }
    }
}

/// Every entry of one batch belongs to the one request, so the context that request carried
/// is the context of each message it enqueues — and an entry that names a trace of its own
/// keeps that one.
#[tokio::test]
async fn every_entry_of_a_traced_batch_carries_the_requests_context_unless_it_names_its_own() {
    let router = emulator();
    let url = create_ok(&router, "traced-batch", &json!({})).await;

    let authorization = authorization_in(REGION);
    let target = "AmazonSQS.SendMessageBatch".to_string();
    let request = request_with(
        &[
            ("host", HOST),
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", &target),
            ("authorization", &authorization),
            (TRACE_HEADER, ROOT_WITH_FIELDS),
        ],
        serde_json::to_vec(&json!({
            "QueueUrl": &url,
            "Entries": [
                {"Id": "adopts", "MessageBody": "adopts the request's chain"},
                {"Id": "also-adopts", "MessageBody": "adopts it too"},
                {
                    "Id": "names-its-own",
                    "MessageBody": "names a chain of its own",
                    "MessageSystemAttributes": {
                        TRACE_ATTRIBUTE: {"DataType": "String", "StringValue": EXPLICIT},
                    },
                },
            ],
        }))
        .expect("the request body serializes"),
    );
    let answer = dispatched(&router, request).await;
    assert_eq!(
        answer.status, 200,
        "case the traced batch: expected the batch to be served, got {} with {}",
        answer.status, answer.body
    );

    // Read every message back and pair its body with the context it carries.
    let mut carried: Vec<(String, Option<String>)> = Vec::new();
    let reply = ok(
        &router,
        "ReceiveMessage",
        json!({
            "QueueUrl": &url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": 1,
            "MessageSystemAttributeNames": ["All"],
        }),
    )
    .await;
    for message in messages(&reply) {
        carried.push((
            message["Body"].as_str().unwrap_or_default().to_string(),
            as_map(message.get("Attributes").unwrap_or(&Value::Null))
                .get(TRACE_ATTRIBUTE)
                .cloned(),
        ));
    }
    carried.sort();
    let mut expected = vec![
        (
            "adopts the request's chain".to_string(),
            Some(ROOT_WITH_FIELDS.to_string()),
        ),
        ("adopts it too".to_string(), Some(ROOT_WITH_FIELDS.to_string())),
        (
            "names a chain of its own".to_string(),
            Some(EXPLICIT.to_string()),
        ),
    ];
    expected.sort();
    assert_eq!(
        carried, expected,
        "case the traced batch: expected each entry to carry its own chain, got {carried:?}"
    );
}
