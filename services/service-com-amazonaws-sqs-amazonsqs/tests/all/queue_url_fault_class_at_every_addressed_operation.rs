// SPDX-License-Identifier: CC0-1.0

//! The class a `QueueUrl` that resolves no queue earns at EVERY operation this API addresses a
//! queue by url with, driven over the wire through the shared harness in [`super::support`].
//!
//! The rule under test: **which of the two modelled refusals an unresolved `QueueUrl` earns is
//! read off the VALUE, not off the operation: one of this endpoint's own addresses — a path
//! naming this account's id with the queue's name as the one segment after it, or no path at
//! all and a value shaped like a `QueueName` — whose queue this region does not hold is
//! refused `QueueDoesNotExist` (HTTP 400, legacy code
//! `AWS.SimpleQueueService.NonExistentQueue`, AWS's fixed sentence), while anything that is no
//! queue address this endpoint serves — another account's address, a value naming no account
//! id at all, a queue ARN, a lone value shaped like no queue name — is refused
//! `InvalidAddress` (HTTP 404, legacy code `InvalidAddress`) reading "The address <where the
//! value points> is not valid for this endpoint." That holds at every operation taking a
//! `QueueUrl`, with ONE form decided by what the call does with the path: a url naming an
//! endpoint with no queue path under it at all handed to a SEND, which delivers to the queue
//! that path names, named no queue to deliver to, where an operation answering about a queue
//! was handed an address this endpoint does not serve. A refused call reaches no queue: it
//! enqueues, deletes, tags and purges nothing.**
//!
//! `InvalidAddress` is a service-common error, so the model binds it to every operation of this
//! API, and `QueueDoesNotExist` is bound to every operation that takes a `QueueUrl`
//! (`smithy_query(query="digest",
//! model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`).
//! A client that keys retries or create-on-absence logic on one class when the service means
//! the other takes the wrong branch, so the classification may not drift from one operation to
//! the next: a caller told its queue is gone goes looking for a deleted queue instead of fixing
//! the string it sent.
//!
//! Where [`super::queue_url_fault_classes`] spans the FORMS of value and
//! [`super::queue_url_refusal_address`] the address a refusal names, these rows span the
//! OPERATION: every one of the seventeen this API addresses a queue by url with — the queue's
//! own lifecycle, its attributes, its tags, its permissions, both message sends, the receive,
//! both deletes, both visibility changes and the dead-letter source listing — against four
//! classes of value plus the one form the two classes disagree on.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::support::{
    account, call_with_headers, create_ok, emulator, error_shape, expected_arn, expected_url,
    header_of, list_tags, message_counts, messages, message_of, ok, HOST, OTHER_ACCOUNT,
    QUERY_ERROR_HEADER,
};

/// AWS's fixed sentence for a queue this endpoint does not hold: the message carries no value
/// of the request, so it has no variable part at all.
const ABSENT_QUEUE_SENTENCE: &str = "The specified queue does not exist.";

/// The modelled shape ids the two classes are named by on the JSON surface, and the status the
/// model's `httpError` binds to each (`smithy_query(query="operation",
/// operation="GetQueueAttributes",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`).
const INVALID_ADDRESS_SHAPE: &str = "com.amazonaws.sqs#InvalidAddress";
const ABSENT_QUEUE_SHAPE: &str = "com.amazonaws.sqs#QueueDoesNotExist";
const INVALID_ADDRESS_STATUS: u16 = 404;
const ABSENT_QUEUE_STATUS: u16 = 400;

/// The legacy query codes the model's `awsQueryError` binds to those two shapes, beside the
/// fault side a refusal the caller caused is reported under.
const INVALID_ADDRESS_REPORT: &str = "InvalidAddress;Sender";
const ABSENT_QUEUE_REPORT: &str = "AWS.SimpleQueueService.NonExistentQueue;Sender";

/// How Amazon SQS words the refusal of a value that is no queue address this endpoint serves,
/// for the `address` that value points at.
fn invalid_address_sentence(address: &str) -> String {
    format!("The address {address} is not valid for this endpoint.")
}

/// What a row expects the service to answer.
#[derive(Debug, Clone)]
enum Fault {
    /// `QueueDoesNotExist`: an address of this endpoint whose queue is not here.
    AbsentQueue,
    /// `InvalidAddress`, naming this address: no address this endpoint serves.
    NotAnAddress(String),
}

impl Fault {
    /// The status, shape id, sentence and legacy report this class must be answered with.
    fn expected(&self) -> (u16, &'static str, String, &'static str) {
        match self {
            Self::AbsentQueue => (
                ABSENT_QUEUE_STATUS,
                ABSENT_QUEUE_SHAPE,
                ABSENT_QUEUE_SENTENCE.to_string(),
                ABSENT_QUEUE_REPORT,
            ),
            Self::NotAnAddress(address) => (
                INVALID_ADDRESS_STATUS,
                INVALID_ADDRESS_SHAPE,
                invalid_address_sentence(address),
                INVALID_ADDRESS_REPORT,
            ),
        }
    }
}

/// One row: a value supplied where a `QueueUrl` goes, the class every operation that answers
/// ABOUT a queue must refuse it with, and the class the two SENDS must refuse it with.
struct Row {
    /// What the row is about, for the assertion messages.
    case: &'static str,
    /// The value the request carries where its `QueueUrl` goes.
    value: String,
    /// The class an operation answering about a queue earns.
    reading: Fault,
    /// The class a send — a delivery to the queue the value's path names — earns.
    sending: Fault,
}

/// The queue every row is built around: it EXISTS and is left alone by every row, so nothing
/// but the form of the address can make a call fail, and anything the queue loses was lost to a
/// refusal. Its name holds only characters `CreateQueueRequest$QueueName` admits.
const LIVE_QUEUE_NAME: &str = "url-class-live-queue";

/// A queue that is never created, for the row that addresses this account's own url of a name
/// no queue carries.
const ABSENT_QUEUE_NAME: &str = "url-class-never-created";

/// The queue a real receipt handle is minted from, so the rows carrying one carry a handle this
/// service itself issued rather than a string invented here. It is never the queue a row
/// addresses.
const HANDLE_QUEUE_NAME: &str = "url-class-handle-source";

/// The one tag the live queue carries, so a refused `TagQueue` or `UntagQueue` can be shown to
/// have changed neither the tag it would have added nor the one it would have removed.
const LIVE_TAG_KEY: &str = "owner";
const LIVE_TAG_VALUE: &str = "url-class";

/// Every row of the table.
///
/// They span WHOSE account the path names (this one, another one, none at all), whether the
/// value carries an authority of its own, a path alone or neither (a queue ARN, a lone value
/// shaped like no name), and the one form whose class the operation decides (an endpoint root
/// with no queue path under it). The `InvalidAddress` rows carry the address each refusal must
/// name: the endpoint root the value points at, and the value itself where it points at no
/// endpoint at all.
fn rows() -> Vec<Row> {
    let root = format!("https://{HOST}/");
    let live_arn = expected_arn(LIVE_QUEUE_NAME);
    vec![
        Row {
            case: "this account's url of a name no queue carries",
            value: expected_url(ABSENT_QUEUE_NAME),
            reading: Fault::AbsentQueue,
            sending: Fault::AbsentQueue,
        },
        Row {
            case: "another account's url of the live queue's name",
            value: format!("https://{HOST}/{OTHER_ACCOUNT}/{LIVE_QUEUE_NAME}"),
            reading: Fault::NotAnAddress(root.clone()),
            sending: Fault::NotAnAddress(root.clone()),
        },
        Row {
            case: "a url naming no account id at all",
            value: format!("https://{HOST}/{LIVE_QUEUE_NAME}"),
            reading: Fault::NotAnAddress(root.clone()),
            sending: Fault::NotAnAddress(root.clone()),
        },
        Row {
            case: "the live queue's own ARN",
            value: live_arn.clone(),
            reading: Fault::NotAnAddress(live_arn.clone()),
            sending: Fault::NotAnAddress(live_arn),
        },
        Row {
            case: "an endpoint root with no queue path under it",
            value: root.clone(),
            reading: Fault::NotAnAddress(root),
            sending: Fault::AbsentQueue,
        },
    ]
}

/// Every operation of this API that addresses a queue by `QueueUrl`, each with everything
/// BESIDES that url well formed — so the only thing an answer can be about is the address.
///
/// The list is the operations whose input carries a `QueueUrl` member in the model
/// (`smithy_query(query="digest",
/// model_path="services/service-com-amazonaws-sqs-amazonsqs/smithy-model/com-amazonaws-sqs-amazonsqs.json")`);
/// the six that address none — the create, the lookup by name, the account-wide listing and the
/// three message-movement operations named by ARN — have no address to classify.
fn addressed_operations(value: &str, receipt_handle: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "AddPermission",
            json!({
                "QueueUrl": value,
                "Label": "url-class",
                "AWSAccountIds": [account()],
                "Actions": ["SendMessage"],
            }),
        ),
        (
            "ChangeMessageVisibility",
            json!({
                "QueueUrl": value,
                "ReceiptHandle": receipt_handle,
                "VisibilityTimeout": 30,
            }),
        ),
        (
            "ChangeMessageVisibilityBatch",
            json!({
                "QueueUrl": value,
                "Entries": [{"Id": "one", "ReceiptHandle": receipt_handle, "VisibilityTimeout": 30}],
            }),
        ),
        (
            "DeleteMessage",
            json!({"QueueUrl": value, "ReceiptHandle": receipt_handle}),
        ),
        (
            "DeleteMessageBatch",
            json!({
                "QueueUrl": value,
                "Entries": [{"Id": "one", "ReceiptHandle": receipt_handle}],
            }),
        ),
        ("DeleteQueue", json!({"QueueUrl": value})),
        (
            "GetQueueAttributes",
            json!({"QueueUrl": value, "AttributeNames": ["QueueArn"]}),
        ),
        ("ListDeadLetterSourceQueues", json!({"QueueUrl": value})),
        ("ListQueueTags", json!({"QueueUrl": value})),
        ("PurgeQueue", json!({"QueueUrl": value})),
        (
            "ReceiveMessage",
            json!({"QueueUrl": value, "MaxNumberOfMessages": 1}),
        ),
        (
            "RemovePermission",
            json!({"QueueUrl": value, "Label": "url-class"}),
        ),
        (
            "SendMessage",
            json!({"QueueUrl": value, "MessageBody": "classified by its address"}),
        ),
        (
            "SendMessageBatch",
            json!({
                "QueueUrl": value,
                "Entries": [{"Id": "one", "MessageBody": "classified by its address"}],
            }),
        ),
        (
            "SetQueueAttributes",
            json!({"QueueUrl": value, "Attributes": {"VisibilityTimeout": "10"}}),
        ),
        (
            "TagQueue",
            json!({"QueueUrl": value, "Tags": {"added-by-a-refusal": "no"}}),
        ),
        (
            "UntagQueue",
            json!({"QueueUrl": value, "TagKeys": [LIVE_TAG_KEY]}),
        ),
    ]
}

/// Whether `operation` delivers a message to the queue the value's path names, which is the one
/// thing an operation decides about the classification.
fn delivers_a_message(operation: &str) -> bool {
    matches!(operation, "SendMessage" | "SendMessageBatch")
}

/// RULE: every operation that addresses a queue by url refuses an unresolved value with the
/// class the VALUE's own fault has — the send pair differing only on the one form whose class
/// the call's use of the path decides.
#[tokio::test]
async fn every_queue_addressed_operation_classifies_the_value_the_same_way() {
    let (router, receipt_handle) = live_queue_emulator().await;

    for row in rows() {
        for (operation, body) in addressed_operations(&row.value, &receipt_handle) {
            let fault = match delivers_a_message(operation) {
                true => row.sending.clone(),
                false => row.reading.clone(),
            };
            let (status, shape, sentence, report) = fault.expected();
            let (answered, headers, parsed) = call_with_headers(&router, operation, &body).await;
            assert_eq!(
                (
                    answered,
                    error_shape(&parsed),
                    message_of(&parsed),
                    header_of(&headers, QUERY_ERROR_HEADER),
                ),
                (
                    status,
                    shape.to_string(),
                    sentence.clone(),
                    Some(report.to_string()),
                ),
                "case {operation} on {} ({:?}): expected {status} {shape} reading {sentence:?} \
                 reported as {report:?}, got {answered} with {parsed}",
                row.case,
                row.value
            );
        }
    }
}

/// RULE, the other half: a refused call reaches no queue. After the whole table has been driven
/// through every addressed operation, the live queue still exists, still carries its one tag,
/// still holds nothing, and still serves a message sent and received through its own url — so
/// no refused send enqueued anything, no refused delete or purge took anything, and no refused
/// tag write changed a tag.
#[tokio::test]
async fn a_refused_address_leaves_every_queue_untouched() {
    let (router, receipt_handle) = live_queue_emulator().await;
    let live_url = expected_url(LIVE_QUEUE_NAME);

    for row in rows() {
        for (operation, body) in addressed_operations(&row.value, &receipt_handle) {
            let (answered, _, parsed) = call_with_headers(&router, operation, &body).await;
            assert!(
                (400..500).contains(&answered),
                "case {operation} on {}: expected a client refusal, got {answered} with {parsed}",
                row.case
            );
        }
    }

    let counts = message_counts(&router, &live_url).await;
    assert_eq!(
        counts,
        (0, 0, 0),
        "case the live queue's backlog: expected nothing enqueued by a refused send, got \
         {counts:?}"
    );
    let tags = list_tags(&router, &live_url).await;
    assert_eq!(
        tags.get(LIVE_TAG_KEY).map(String::as_str),
        Some(LIVE_TAG_VALUE),
        "case the live queue's tags: expected {LIVE_TAG_KEY}={LIVE_TAG_VALUE} to have survived \
         the table, got {tags:?}"
    );
    assert_eq!(
        tags.len(),
        1,
        "case the live queue's tags: expected only {LIVE_TAG_KEY}={LIVE_TAG_VALUE}, got {tags:?}"
    );

    let body = "the queue the refusals nearly named";
    let _ = ok(
        &router,
        "SendMessage",
        json!({"QueueUrl": live_url, "MessageBody": body}),
    )
    .await;
    let received = ok(
        &router,
        "ReceiveMessage",
        json!({"QueueUrl": live_url, "MaxNumberOfMessages": 10}),
    )
    .await;
    let bodies: Vec<String> = messages(&received)
        .iter()
        .map(|message| message["Body"].as_str().unwrap_or_default().to_string())
        .collect();
    assert_eq!(
        bodies,
        vec![body.to_string()],
        "case the live queue after the table: expected it to serve only the message sent \
         through its own url, got {bodies:?}"
    );
}

/// The emulator with the live queue every row is built around — tagged, empty — and a receipt
/// handle this service itself issued, minted on a SEPARATE queue so that nothing a row does can
/// be confused with what that mint did.
async fn live_queue_emulator() -> (MultiServiceRouter, String) {
    let router = emulator();
    assert_ne!(
        OTHER_ACCOUNT,
        account(),
        "case the other account: the rows need an account that is not this emulator's"
    );
    let live_url = create_ok(&router, LIVE_QUEUE_NAME, &json!({})).await;
    let _ = ok(
        &router,
        "TagQueue",
        json!({"QueueUrl": live_url, "Tags": {LIVE_TAG_KEY: LIVE_TAG_VALUE}}),
    )
    .await;

    let handle_url = create_ok(&router, HANDLE_QUEUE_NAME, &json!({})).await;
    let _ = ok(
        &router,
        "SendMessage",
        json!({"QueueUrl": handle_url, "MessageBody": "a handle to carry"}),
    )
    .await;
    let received = ok(
        &router,
        "ReceiveMessage",
        json!({"QueueUrl": handle_url, "MaxNumberOfMessages": 1}),
    )
    .await;
    let handle = messages(&received)
        .first()
        .and_then(|message| message["ReceiptHandle"].as_str())
        .unwrap_or_else(|| {
            panic!("case the handle source queue: expected one message, got {received}")
        })
        .to_string();
    (router, handle)
}
