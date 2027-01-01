// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SIZE a log group's transformer is applied up to.
//!
//! RULE under test: CloudWatch Logs transforms the events of a group that carries a transformer
//! up to the published size for a transformation (512 KB, the service's "maximum size of a log
//! event that can be transformed"), and stores an event LARGER than that exactly as it arrived —
//! the ingestion neither refuses it nor truncates it, and no processor of the pipeline is run
//! over it, so every reader sees the message the client sent.
//!
//! The rows span what the rule generalises over: the SIZE of the ingested event, at both sides
//! of the bound — well under it, exactly at it, one byte past it, and far past it — against one
//! pipeline, since the rule is about the event rather than about what the pipeline does.
//!
//! The transformation is observed where a transformed event's fields are observable: the log
//! group's own field discovery (`GetLogGroupFields`) reports the fields the stored event
//! carries, and the stream still serves every message as it arrived either way. Each case drives
//! the service the way a client does, through the router that mounts it.

use serde_json::{json, Value};

use crate::harness::{batch, group_with_stream, messages, now_ms, Logs};

/// The operations under test.
const PUT_TRANSFORMER: &str = "PutTransformer";
const PUT_EVENTS: &str = "PutLogEvents";
const GROUP_FIELDS: &str = "GetLogGroupFields";
const GET_EVENTS: &str = "GetLogEvents";

/// The log stream every case ingests into.
const STREAM: &str = "events";

/// The largest log event a transformer is applied to at all. Source: the CloudWatch Logs quota
/// for a transformation — "maximum size of a log event that can be transformed", 512 KB. Stated
/// here independently of the crate under test.
const MAX_TRANSFORMED_EVENT_BYTES: usize = 512 * 1_024;

/// The key the pipeline below adds to every event it transforms, which is what tells a
/// transformed event from one stored as it arrived.
const ADDED_KEY: &str = "through-pipeline";

/// The field the ingested event carries its padding in, so a case can state an event's SIZE.
const PADDING_KEY: &str = "payload";

/// One pipeline: a parser (a transformer "must have at least one parse-type processor") and a
/// step that adds a key of its own, so what the pipeline did is readable off the stored event.
fn pipeline() -> Value {
    json!([
        {"parseJSON": {}},
        {"addKeys": {"entries": [{"key": ADDED_KEY, "value": "yes", "overwriteIfExists": true}]}},
    ])
}

/// One ingested event of exactly `bytes` bytes: a JSON document whose padding field is as long
/// as it takes to reach that size.
fn event_of(bytes: usize) -> String {
    let empty = json!({PADDING_KEY: ""}).to_string();
    let padding = bytes.saturating_sub(empty.len());
    json!({PADDING_KEY: "p".repeat(padding)}).to_string()
}

/// The field names the group's own discovery reports for what it holds.
async fn discovered_fields(logs: &Logs, case: &str, group: &str) -> Vec<String> {
    let answer = logs
        .ok(GROUP_FIELDS, &json!({"logGroupName": group}))
        .await;
    answer["logGroupFields"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a response lists logGroupFields, got {answer}"))
        .iter()
        .map(|field| {
            field["name"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a field carries a name, got {field}"))
                .to_string()
        })
        .collect()
}

/// RULE: an event up to the transformation size is transformed and one past it is stored as it
/// arrived.
#[tokio::test]
async fn a_transformer_is_applied_up_to_the_transformation_size_and_no_further() {
    // (case, the event's size in bytes, whether the pipeline is applied to it)
    let rows: Vec<(&str, usize, bool)> = vec![
        ("an event well under the size", 4_096, true),
        (
            "an event exactly at the size",
            MAX_TRANSFORMED_EVENT_BYTES,
            true,
        ),
        (
            "an event one byte past the size",
            MAX_TRANSFORMED_EVENT_BYTES + 1,
            false,
        ),
        (
            "an event far past the size",
            MAX_TRANSFORMED_EVENT_BYTES + 64 * 1_024,
            false,
        ),
    ];

    for (index, (case, size, transformed)) in rows.iter().enumerate() {
        // One account per row, so what the group's discovery reports is this row's event.
        let logs = Logs::new();
        let group = format!("/transformer-size/row-{index}");
        group_with_stream(&logs, &group, STREAM, None).await;
        logs.ok(
            PUT_TRANSFORMER,
            &json!({"logGroupIdentifier": &group, "transformerConfig": pipeline()}),
        )
        .await;

        let message = event_of(*size);
        assert_eq!(
            message.len(),
            *size,
            "case {case:?}: the row states the event's own size"
        );
        let at = now_ms() - 60 * 1_000;
        logs.ok(
            PUT_EVENTS,
            &json!({
                "logGroupName": &group,
                "logStreamName": STREAM,
                "logEvents": batch(&[(at, message.as_str())]),
            }),
        )
        .await;

        // What the pipeline did, read off the fields the stored event carries.
        let reported = discovered_fields(&logs, case, &group).await;
        assert_eq!(
            reported.contains(&ADDED_KEY.to_string()),
            *transformed,
            "case {case:?}: expected the pipeline to be applied: {transformed}, got the fields \
             {reported:?}"
        );
        assert!(
            reported.contains(&PADDING_KEY.to_string()) || !*transformed,
            "case {case:?}: a transformed event carries the fields its parser read, got \
             {reported:?}"
        );

        // Either way the event is STORED, and the stream serves the message as it arrived.
        let read = logs
            .ok(
                GET_EVENTS,
                &json!({"logGroupName": &group, "logStreamName": STREAM}),
            )
            .await;
        assert_eq!(
            messages(&read),
            vec![message.clone()],
            "case {case:?}: the ingested message is what the stream serves, got {} event(s)",
            messages(&read).len()
        );
    }
}
