// SPDX-License-Identifier: CC0-1.0

//! What a send answers for an attribute carrying LIST VALUES, driven over the wire (`POST /`
//! with `X-Amz-Target: AmazonSQS.<Operation>`) through the shared harness in
//! [`super::support`].
//!
//! The rule under test: `StringListValues` and `BinaryListValues` are documented "Not
//! implemented. Reserved for future use." on both attribute value shapes
//! (`MessageAttributeValue`, `MessageSystemAttributeValue`), so an attribute carrying one asks
//! a send for something the OPERATION does not do — there is no transport type for it in the
//! digest Amazon SQS specifies and no field a receive could report it in. **That is answered
//! as the operation not supporting list values: the modelled `UnsupportedOperation` class,
//! which a query-era client knows by the legacy code its own model binds
//! (`AWS.SimpleQueueService.UnsupportedOperation`), with one sentence naming the operation
//! called and nothing of the attribute.** Nothing is enqueued for such a request, and — a
//! refusal being a refusal — nothing it would have claimed is claimed: a FIFO send refused for
//! a list value leaves its deduplication id free for the send that repairs it.
//!
//! The rows span what the rule generalises over: which of the two maps carries the attribute,
//! which of the two list members it carries, whether a value of the declared type is carried
//! beside it, whether the list holds anything, and the operation the attribute arrives on.

use serde_json::{json, Value};

use super::support::{
    attribute_count, call, call_with_headers, create_ok, emulator, error_shape, fifo_attributes,
    header_of, message_of, messages, ok, QUERY_ERROR_HEADER,
};

/// The class a request asking for something this operation does not do is refused under, named
/// in the body by the shape id this service's model declares for it, and the status it carries.
const UNSUPPORTED: (u16, &str) = (400, "com.amazonaws.sqs#UnsupportedOperation");

/// The legacy query code the same class is reported beside it under, and the fault side a
/// caller's own request carries. Written out here rather than imported, so a drifting constant
/// in the service cannot make a row pass.
const UNSUPPORTED_QUERY_REPORT: &str = "AWS.SimpleQueueService.UnsupportedOperation;Sender";

/// The one name `MessageSystemAttributeNameForSends` publishes.
const SYSTEM_NAME: &str = "AWSTraceHeader";

/// A valid X-Ray trace header string, the content the system attribute carries.
const TRACE_HEADER: &str =
    "Root=1-5759e988-bd862e3fe1be46a994272793;Parent=53995c3f42cd8ad8;Sampled=1";

/// The sentence the refusal carries, naming the operation the caller called and nothing else.
fn list_values_sentence(operation: &str) -> String {
    format!("Message attribute list values in {operation} operation are not supported.")
}

/// (case, the map member, the attribute's name, the attribute as sent)
fn rows() -> Vec<(&'static str, &'static str, &'static str, Value)> {
    vec![
        (
            "a string list beside a string value",
            "MessageAttributes",
            "colour",
            json!({ "DataType": "String", "StringValue": "red", "StringListValues": ["a"] }),
        ),
        (
            "a string list instead of a value",
            "MessageAttributes",
            "colour",
            json!({ "DataType": "String", "StringListValues": ["a"] }),
        ),
        (
            "an empty string list",
            "MessageAttributes",
            "colour",
            json!({ "DataType": "String", "StringValue": "red", "StringListValues": [] }),
        ),
        (
            "a binary list",
            "MessageAttributes",
            "blob",
            json!({ "DataType": "Binary", "BinaryListValues": ["3q2+7w=="] }),
        ),
        (
            "a string list under a labelled type",
            "MessageAttributes",
            "order.id",
            json!({ "DataType": "String.custom", "StringListValues": ["a", "b"] }),
        ),
        (
            "a string list on the trace header",
            "MessageSystemAttributes",
            SYSTEM_NAME,
            json!({ "DataType": "String", "StringValue": TRACE_HEADER, "StringListValues": ["a"] }),
        ),
        (
            "a string list instead of the trace header's value",
            "MessageSystemAttributes",
            SYSTEM_NAME,
            json!({ "DataType": "String", "StringListValues": [TRACE_HEADER] }),
        ),
        (
            "a binary list on the trace header",
            "MessageSystemAttributes",
            SYSTEM_NAME,
            json!({ "DataType": "String", "StringValue": TRACE_HEADER, "BinaryListValues": ["3q2+7w=="] }),
        ),
    ]
}

/// A `SendMessage` carrying a list-valued attribute is refused as an operation that does not
/// support list values, and enqueues nothing.
#[tokio::test]
async fn a_list_valued_attribute_is_not_supported_by_a_send() {
    let router = emulator();
    let url = create_ok(&router, "list-valued-attributes", &json!({})).await;

    for (case, member, name, value) in rows() {
        let body = json!({
            "QueueUrl": &url,
            "MessageBody": "payload",
            member.to_string(): { name.to_string(): value },
        });
        let (status, headers, answer) = call_with_headers(&router, "SendMessage", &body).await;
        let expected = list_values_sentence("SendMessage");
        assert_eq!(
            (status, error_shape(&answer), message_of(&answer)),
            (UNSUPPORTED.0, UNSUPPORTED.1.to_string(), expected.clone()),
            "case {case}: expected a {} {} reading {expected:?}, got {status} with {answer}",
            UNSUPPORTED.0,
            UNSUPPORTED.1
        );
        // The class is named TWICE, and the legacy code beside the shape id is the one a
        // client keying its retry on this class reads.
        let reported = header_of(&headers, QUERY_ERROR_HEADER);
        assert_eq!(
            reported.as_deref(),
            Some(UNSUPPORTED_QUERY_REPORT),
            "case {case}: expected the legacy report {UNSUPPORTED_QUERY_REPORT:?}, got \
             {reported:?}"
        );
    }

    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 0,
        "case after every refusal: no refused message may be enqueued, got {held}"
    );
}

/// A `SendMessageBatch` whose entry carries one is refused the same class, naming ITS
/// operation, and nothing of the batch is enqueued — the refusal is about the operation rather
/// than about one entry's value, so no sibling is sent either.
#[tokio::test]
async fn a_list_valued_attribute_is_not_supported_by_a_batch_either() {
    let router = emulator();
    let url = create_ok(&router, "list-valued-attributes-batched", &json!({})).await;

    for (case, member, name, value) in rows() {
        let body = json!({
            "QueueUrl": &url,
            "Entries": [
                {
                    "Id": "good",
                    "MessageBody": "payload",
                    "MessageAttributes": { "colour": { "DataType": "String", "StringValue": "green" } },
                },
                {
                    "Id": "listed",
                    "MessageBody": "payload",
                    member.to_string(): { name.to_string(): value },
                },
            ],
        });
        let (status, headers, answer) = call_with_headers(&router, "SendMessageBatch", &body).await;
        let expected = list_values_sentence("SendMessageBatch");
        assert_eq!(
            (status, error_shape(&answer), message_of(&answer)),
            (UNSUPPORTED.0, UNSUPPORTED.1.to_string(), expected.clone()),
            "case {case}: expected a {} {} reading {expected:?}, got {status} with {answer}",
            UNSUPPORTED.0,
            UNSUPPORTED.1
        );
        let reported = header_of(&headers, QUERY_ERROR_HEADER);
        assert_eq!(
            reported.as_deref(),
            Some(UNSUPPORTED_QUERY_REPORT),
            "case {case}: expected the legacy report {UNSUPPORTED_QUERY_REPORT:?}, got \
             {reported:?}"
        );
    }

    let held = attribute_count(&router, &url, "ApproximateNumberOfMessages").await;
    assert_eq!(
        held, 0,
        "case after every refused batch: no entry of it may be enqueued, got {held}"
    );
}

/// A refused send claims nothing: the deduplication id a FIFO send carrying a list-valued
/// attribute named is still free afterwards, so the send that repairs the attribute is
/// admitted under it and its message is delivered.
#[tokio::test]
async fn a_refused_list_valued_send_leaves_its_deduplication_id_unclaimed() {
    let router = emulator();
    let url = create_ok(&router, "list-valued-fifo.fifo", &fifo_attributes(&[])).await;

    let token = "dedup-token-1";
    let refused = json!({
        "QueueUrl": &url,
        "MessageBody": "payload",
        "MessageGroupId": "group",
        "MessageDeduplicationId": token,
        "MessageAttributes": { "colour": { "DataType": "String", "StringListValues": ["a"] } },
    });
    let (status, answer) = call(&router, "SendMessage", &refused).await;
    assert_eq!(
        (status, error_shape(&answer)),
        (UNSUPPORTED.0, UNSUPPORTED.1.to_string()),
        "case the refused send: expected the operation not to support list values, got {status} \
         with {answer}"
    );

    // The same token on a well-formed send: the refused send claimed nothing, so this one is
    // a first send rather than a duplicate, and the message it enqueues is delivered.
    let repaired = ok(
        &router,
        "SendMessage",
        json!({
            "QueueUrl": &url,
            "MessageBody": "payload",
            "MessageGroupId": "group",
            "MessageDeduplicationId": token,
            "MessageAttributes": { "colour": { "DataType": "String", "StringValue": "red" } },
        }),
    )
    .await;
    let message_id = repaired["MessageId"].as_str().unwrap_or_default().to_string();
    assert!(
        !message_id.is_empty(),
        "case the repaired send: expected a message id, got {repaired}"
    );

    let delivered = messages(&ok(&router, "ReceiveMessage", json!({"QueueUrl": &url})).await);
    let ids: Vec<&str> = delivered
        .iter()
        .map(|message| message["MessageId"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        ids,
        vec![message_id.as_str()],
        "case the repaired send: expected its message delivered, got {delivered:?}"
    );
}
