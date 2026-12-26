// SPDX-License-Identifier: CC0-1.0

//! An object creation published to EventBridge reaches a consumer that is ALREADY WAITING on
//! the queue its reason-scoped rule targets.
//!
//! The rule under test: **a bucket whose notification configuration carries an
//! `EventBridgeConfiguration` ("Enables delivery of events to Amazon EventBridge",
//! `smithy_query(query="shape",shape="NotificationConfiguration")`) publishes every object
//! creation as `source` `aws.s3` / `detail-type` `Object Created`, naming the API THAT CREATED
//! THE OBJECT in `detail.reason` — `PutObject` for a `PUT` and `POST Object` for a browser form
//! upload (Amazon S3 User Guide, *Using EventBridge*; Amazon S3 API Reference, *POST Object*) —
//! and that envelope is handed to a consumer whose `ReceiveMessage` long poll is IN FLIGHT when
//! the creation is made: "if a message is available, the call returns sooner than
//! `WaitTimeSeconds`" (`ReceiveMessageRequest$WaitTimeSeconds`) covers a message that becomes
//! available DURING the wait, so the poll ends with the envelope instead of ending empty at the
//! wait it asked for. The queue of the rule pinning the other creation reason is handed
//! nothing.**
//!
//! Why this suite exists beside [`super::object_event_dual_destinations`] and
//! [`super::object_event_reason_routing_across_regions`], which state the reason split itself:
//! both of those RECEIVE AFTER the creation, so the envelope is already on the queue when the
//! poll looks and the poll never has to be woken. A consumer of a notification queue is in the
//! opposite position — it is parked in a long poll and the creation happens while it waits —
//! and that is the only path on which the hand-over has to reach a waiting caller rather than be
//! found by its next look. Here the poll is started FIRST and the creation made while it is
//! parked, so what each row asserts is the wake-up and not the next look.
//!
//! The rows are the two creation paths of one EventBridge-enabled bucket — the `PUT` and the
//! browser form POST, which carry different `reason` literals — driven in that order on one
//! bucket, so the second row also establishes that the first path's rule is still live after
//! another path's creation has been routed. Nothing here asserts how long anything took: every
//! wait is on the MESSAGE, with the longest span `WaitTimeSeconds` publishes, which only a
//! delivery that was never made can spend.

use serde_json::{json, Value};

use super::object_event_notifications::{queue_arn, Emulator, XMLNS};
use super::post_object_form_upload::{
    authentication_fields, form_document, form_media_type, permissive_policy_over,
};

/// The `source` and `detail-type` Amazon S3 publishes an object creation under, and the
/// `reason` each creating API stamps on it — spelled out here rather than imported, so a wrong
/// constant in the implementation cannot make this suite pass.
const S3_SOURCE: &str = "aws.s3";
const OBJECT_CREATED: &str = "Object Created";
const PUT_REASON: &str = "PutObject";
const POST_REASON: &str = "POST Object";

/// How long ONE long poll waits for a delivery, in seconds: the maximum
/// `ReceiveMessageRequest$WaitTimeSeconds` publishes, so a loaded host spends none of it — a
/// delivery that has been made ends the poll at once, and only a delivery never made spends the
/// whole span.
const WAIT_TIME_SECONDS: u64 = 20;

/// The wait a look that is NOT waiting for anything makes: a read of what is on the queue at
/// this instant, which is the short poll `WaitTimeSeconds` 0 asks for.
const NO_WAIT: u64 = 0;

/// How many times the creation hands control back before it is made, so the long poll beside it
/// has reached its own wait first. A yield is not a span of the clock: it hands this task's turn
/// to the poll and takes it back as soon as the poll is parked.
const YIELDS_BEFORE_THE_CREATION: usize = 8;

/// The bytes every creation below stores, and the name a browser states for the attached file.
const BODY: &[u8] = b"browser,form,upload\n1,2,3\n";
const FILE_NAME: &str = "quarterly.csv";

/// Which API makes a row's creation.
#[derive(Clone, Copy, Debug)]
enum Creation {
    /// `PUT /<bucket>/<key>` — `PutObject`.
    Put,
    /// A browser's `multipart/form-data` submission to the bucket — *POST Object*.
    Form,
}

/// One row: a creation path of the bucket, the reason its envelope must carry, and the queue it
/// must reach.
struct Row {
    case: &'static str,
    creation: Creation,
    key: &'static str,
    reason: &'static str,
    /// The reason the OTHER rule pins, which must be handed nothing of this row's creation.
    withheld_reason: &'static str,
}

/// Make the row's creation, after handing control to the long poll beside it so that poll is
/// parked when the creation happens.
async fn create(emulator: &Emulator, row: &Row, bucket: &str) {
    for _ in 0..YIELDS_BEFORE_THE_CREATION {
        ::tokio::task::yield_now().await;
    }
    match row.creation {
        Creation::Put => {
            emulator.put_object(bucket, row.key, BODY).await;
        }
        Creation::Form => {
            // The presentation that AUTHENTICATES a browser's form: the `policy` that
            // authorizes the upload and the fields that sign it, which is what S3 serves an
            // upload on ([`super::post_object_form_upload::authentication_fields`]).
            let media_type = form_media_type();
            let authentication =
                authentication_fields(&permissive_policy_over(&["key", "success_action_status"]));
            let mut fields = vec![("key", row.key), ("success_action_status", "201")];
            fields.extend(
                authentication
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_str())),
            );
            let answer = emulator
                .send(
                    "s3",
                    "POST",
                    &format!("/{bucket}/"),
                    &[("content-type", media_type.as_str())],
                    form_document(&fields, Some((FILE_NAME, BODY, Some("text/csv")))),
                )
                .await;
            assert_eq!(
                answer.status,
                201,
                "case {:?}: the form upload must answer the status the form asked for, got {} \
                 with {}",
                row.case,
                answer.status,
                answer.text()
            );
        }
    }
}

/// One `ReceiveMessage` on the queue at `url`, waiting `wait` seconds for a delivery, answering
/// every envelope it was handed and DELETING each one — so a later look finds only what arrived
/// after it.
async fn poll(emulator: &Emulator, url: &str, wait: u64) -> Vec<Value> {
    let received = emulator
        .sqs(
            "ReceiveMessage",
            &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10, "WaitTimeSeconds": wait }),
        )
        .await;
    let mut arrived = Vec::new();
    for message in received["Messages"].as_array().cloned().unwrap_or_default() {
        emulator
            .sqs(
                "DeleteMessage",
                &json!({
                    "QueueUrl": url,
                    "ReceiptHandle": message["ReceiptHandle"].as_str().unwrap_or_default(),
                }),
            )
            .await;
        arrived.push(
            serde_json::from_str(message["Body"].as_str().unwrap_or_default())
                .unwrap_or(Value::Null),
        );
    }
    arrived
}

/// An ENABLED rule on the default bus matching this bucket's `Object Created` events whose
/// `detail.reason` is `reason`, delivering to the queue `queue`.
async fn reason_scoped_rule(
    emulator: &Emulator,
    case: &str,
    name: &str,
    bucket: &str,
    reason: &str,
    queue: &str,
) {
    emulator
        .events(
            "PutRule",
            &json!({
                "Name": name,
                "State": "ENABLED",
                "EventPattern": json!({
                    "source": [S3_SOURCE],
                    "detail-type": [OBJECT_CREATED],
                    "detail": { "bucket": { "name": [bucket] }, "reason": [reason] },
                })
                .to_string(),
            }),
        )
        .await;
    let targeted = emulator
        .events(
            "PutTargets",
            &json!({
                "Rule": name,
                "Targets": [{ "Id": "the-queue", "Arn": queue }],
            }),
        )
        .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: every target of {name:?} must be accepted, got {targeted}"
    );
}

/// RULE: a creation on an EventBridge-enabled bucket is handed to the consumer parked in a long
/// poll on the queue its reason-scoped rule targets, and the queue of the rule pinning the other
/// creation reason is handed nothing.
#[tokio::test]
async fn a_creation_wakes_the_long_poll_of_its_own_reason_scoped_queue() {
    let emulator = Emulator::new();
    let bucket = "awaited-creation-reasons";
    emulator.create_bucket(bucket).await;
    // The queues a rule hands its deliveries to, each admitting the EventBridge service
    // principal and naming no condition — the policy a consumer writes when every delivery to
    // the queue is its own rule's.
    let put_url = emulator.create_queue("awaited-reason-put").await;
    let post_url = emulator.create_queue("awaited-reason-post").await;
    let case = "a consumer parked on a reason-scoped queue";
    reason_scoped_rule(
        &emulator,
        case,
        "awaited-reason-put-rule",
        bucket,
        PUT_REASON,
        &queue_arn("awaited-reason-put"),
    )
    .await;
    reason_scoped_rule(
        &emulator,
        case,
        "awaited-reason-post-rule",
        bucket,
        POST_REASON,
        &queue_arn("awaited-reason-post"),
    )
    .await;
    let configured = emulator
        .s3_xml(
            "PUT",
            &format!("/{bucket}?notification"),
            &format!(
                "<NotificationConfiguration xmlns=\"{XMLNS}\">\
                 <EventBridgeConfiguration></EventBridgeConfiguration>\
                 </NotificationConfiguration>"
            ),
        )
        .await;
    assert_eq!(
        configured.status,
        200,
        "enabling EventBridge delivery must succeed, got {} with {}",
        configured.status,
        configured.text()
    );

    let rows = [
        Row {
            case: "a PUT into a bucket whose PutObject-scoped consumer is waiting",
            creation: Creation::Put,
            key: "awaited/via-put.bin",
            reason: PUT_REASON,
            withheld_reason: POST_REASON,
        },
        Row {
            case: "a browser form POST whose POST Object-scoped consumer is waiting",
            creation: Creation::Form,
            key: "awaited/via-form.bin",
            reason: POST_REASON,
            withheld_reason: PUT_REASON,
        },
    ];

    for row in &rows {
        let (waiting, withheld) = match row.creation {
            Creation::Put => (&put_url, &post_url),
            Creation::Form => (&post_url, &put_url),
        };
        // The poll is started FIRST and the creation made while it is parked, so what this row
        // asserts is the hand-over to a waiting caller.
        let (arrived, ()) = ::tokio::join!(
            poll(&emulator, waiting, WAIT_TIME_SECONDS),
            create(&emulator, row, bucket),
        );
        let case = row.case;
        let envelope = arrived
            .iter()
            .find(|envelope| envelope.pointer("/detail/object/key") == Some(&json!(row.key)))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the long poll in flight when the creation was made must be \
                     handed the {OBJECT_CREATED:?} envelope naming {:?}, got {arrived:?}",
                    row.key
                )
            });
        for (pointer, expected) in [
            ("/source", json!(S3_SOURCE)),
            ("/detail-type", json!(OBJECT_CREATED)),
            ("/detail/reason", json!(row.reason)),
            ("/detail/bucket/name", json!(bucket)),
        ] {
            let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} of the envelope to be {expected}, got \
                 {actual} in {envelope}"
            );
        }
        // Read at the instant the matching rule has already been delivered to, so an empty
        // answer is a routing decision and not a race.
        let nothing = poll(&emulator, withheld, NO_WAIT).await;
        assert!(
            nothing.is_empty(),
            "case {case:?}: the rule pinning {:?} must be handed nothing this creation \
             produced, got {nothing:?}",
            row.withheld_reason
        );
    }
}
