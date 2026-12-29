// SPDX-License-Identifier: CC0-1.0

//! A RUN of creations on one EventBridge-enabled bucket, split between the two reason-scoped
//! rules that watch it — read off each queue the way a CONSUMER reads one.
//!
//! The rule under test: **a bucket whose notification configuration carries an
//! `EventBridgeConfiguration` ("Enables delivery of events to Amazon EventBridge",
//! `smithy_query(query="shape",shape="NotificationConfiguration")`) publishes ONE `aws.s3` /
//! `Object Created` event per object creation onto the account's default event bus, naming the
//! API THAT CREATED the object in `detail.reason` — `PutObject` for a signed `PUT` and
//! `POST Object` for a browser form upload (Amazon S3 User Guide, *Using EventBridge*; Amazon S3
//! API Reference, *POST Object*). A rule pinning one of those reasons is therefore handed exactly
//! the creations that API made — one envelope per creation, no more — and none of the other
//! API's, however many creations the run holds and in whatever order it makes them.**
//!
//! The rows are what the rule generalises over: the COUNT of creations in one run and the ORDER
//! the two creation paths are interleaved in — a run of `PUT`s ending in a form upload, one
//! opening with a form upload, the two alternating, a run of form uploads alone, and a run that
//! writes the SAME key twice by the same API (two creations of one key owe two envelopes). What
//! is asserted per queue is the SET of keys it was handed, not an order: Amazon SQS standard
//! queues make "a best effort to preserve order" and nothing here depends on the sequence two
//! deliveries arrive in.
//!
//! Each queue is consumed the way a client of a notification queue consumes one and the way the
//! recorded scenario behind this suite does: receive up to the ten a receive may hand over
//! (`ReceiveMessageRequest$MaxNumberOfMessages`), DELETE each message by its receipt handle, and
//! look again — so what the assertions compare is what a consumer really took off the queue, and
//! the look that follows the expected deliveries is what says the rule published nothing more
//! (no duplicate, no envelope leaked to the rule pinning the other reason), beside the depth the
//! drained queue reports.
//!
//! Nothing here reads a clock: every wait is a look-again loop on the CONDITION it waits for,
//! under a deadline generous enough that a loaded host only looks more times.

use std::time::Instant;

use serde_json::{json, Value};

use super::object_event_notifications::{
    queue_arn, Emulator, LOOK_INTERVAL, MAX_MESSAGES_PER_RECEIVE, XMLNS,
};
use super::post_object_form_upload::{
    authentication_fields, form_document, form_media_type, permissive_policy_over,
};

/// The `source` and `detail-type` Amazon S3 publishes an object creation under, and the `reason`
/// each creating API stamps on it — spelled out here rather than imported, so a wrong constant in
/// the implementation cannot make this suite pass.
const S3_SOURCE: &str = "aws.s3";
const OBJECT_CREATED: &str = "Object Created";
const PUT_REASON: &str = "PutObject";
const POST_REASON: &str = "POST Object";

/// The bus an Amazon Web Services service's own events go to.
const DEFAULT_BUS: &str = "default";

/// The bytes every creation below stores, and the name a browser states for the attached file.
const BODY: &[u8] = b"browser,form,upload\n1,2,3\n";
const FILE_NAME: &str = "quarterly.csv";

/// The status every form upload here asks for — "if the value is set to 201, Amazon S3 returns an
/// XML document" (Amazon S3 API Reference, *POST Object*, `success_action_status`).
const SUCCESS_ACTION_STATUS: &str = "201";

/// How long a wait for the deliveries a run owes lasts before the suite gives up. GENEROUS: a
/// delivery is made on a task of its own as soon as the creation is answered, so this is many
/// deliveries' worth of slack and not a span any assertion is about.
const DELIVERY_BUDGET: std::time::Duration = std::time::Duration::from_secs(60);

/// The three depth attributes a client reads a drained queue's emptiness off.
const DEPTH_ATTRIBUTES: [&str; 3] = [
    "ApproximateNumberOfMessages",
    "ApproximateNumberOfMessagesNotVisible",
    "ApproximateNumberOfMessagesDelayed",
];

/// Which API a creation of the run is made by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// A signed `PUT /<bucket>/<key>`, whose creation reason is [`PUT_REASON`].
    Put,
    /// A browser `POST /<bucket>/` form upload, whose creation reason is [`POST_REASON`].
    Form,
}

impl By {
    /// The `detail.reason` a creation this API made carries.
    fn reason(self) -> &'static str {
        match self {
            Self::Put => PUT_REASON,
            Self::Form => POST_REASON,
        }
    }
}

/// One row: a run of creations, each naming the API that makes it and the key it writes.
struct Row {
    case: &'static str,
    /// What this row names its bucket, queues and rules by.
    slug: &'static str,
    /// The creations of the run, in the order they are made.
    creations: &'static [(By, &'static str)],
}

/// `PUT /<bucket>?notification` carrying the `EventBridgeConfiguration` ALONE, read back through
/// the `GET`: the container's presence IS the state, so the read-back has to report it.
async fn enable_event_bridge(emulator: &Emulator, case: &str, bucket: &str) {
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
        "case {case:?}: enabling EventBridge delivery on {bucket} must succeed, got {} with {}",
        configured.status,
        configured.text()
    );
    let read = emulator
        .s3_xml("GET", &format!("/{bucket}?notification"), "")
        .await;
    let reported = read.text();
    assert_eq!(
        read.status, 200,
        "case {case:?}: reading the configuration back must succeed, got {} with {reported}",
        read.status
    );
    assert!(
        reported.contains("<EventBridgeConfiguration"),
        "case {case:?}: the read-back must report EventBridgeConfiguration, got {reported}"
    );
}

/// An ENABLED rule on the default bus matching `bucket`'s `Object Created` events whose
/// `detail.reason` is `reason`, delivering to the queue `queue_arn`.
async fn reason_scoped_rule(
    emulator: &Emulator,
    case: &str,
    name: &str,
    bucket: &str,
    reason: &str,
    queue_arn: &str,
) {
    emulator
        .events(
            "PutRule",
            &json!({
                "Name": name,
                "EventBusName": DEFAULT_BUS,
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
                "EventBusName": DEFAULT_BUS,
                "Targets": [{ "Id": "the-queue", "Arn": queue_arn }],
            }),
        )
        .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: every target of {name:?} must be accepted, got {targeted}"
    );
}

/// Everything the queue at `url` hands over right now, each parsed as the JSON it carries and
/// DELETED by its receipt handle — the way a consumer takes messages off a queue, so a later look
/// finds only later deliveries and a drained queue really reports no depth.
async fn drain(emulator: &Emulator, url: &str) -> Vec<Value> {
    let received = emulator
        .sqs(
            "ReceiveMessage",
            &json!({ "QueueUrl": url, "MaxNumberOfMessages": MAX_MESSAGES_PER_RECEIVE }),
        )
        .await;
    let mut taken = Vec::new();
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
        taken.push(
            serde_json::from_str(message["Body"].as_str().unwrap_or_default())
                .unwrap_or(Value::Null),
        );
    }
    taken
}

/// What the queue at `url` is handed until it has handed over `expected` messages, or until
/// [`DELIVERY_BUDGET`] has passed — whichever comes first, so a queue that is handed too few
/// reports what it was handed rather than hanging.
async fn awaited(emulator: &Emulator, url: &str, expected: usize) -> Vec<Value> {
    let deadline = Instant::now() + DELIVERY_BUDGET;
    let mut arrived = Vec::new();
    while arrived.len() < expected {
        arrived.extend(drain(emulator, url).await);
        if arrived.len() >= expected || Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
    arrived
}

/// `PUT /<bucket>/<key>` — the creation whose reason is [`PUT_REASON`].
async fn put_object(emulator: &Emulator, bucket: &str, key: &str) {
    emulator.put_object(bucket, key, BODY).await;
}

/// `POST /<bucket>/` — the browser form upload, whose reason is [`POST_REASON`].
///
/// The form carries what a browser's form carries: the `policy` that authorizes the upload, the
/// four fields that sign it, the `key` it writes and the `success_action_status` it asks for,
/// with the file attached last — and the object it stored is read back through `HEAD`, so the
/// envelope asserted afterwards is about an object that is really there.
async fn post_object(emulator: &Emulator, case: &str, bucket: &str, key: &str) {
    let policy = permissive_policy_over(&["key", "success_action_status"]);
    let presented = authentication_fields(&policy);
    let mut fields: Vec<(&str, &str)> = ::std::vec![
        ("key", key),
        ("success_action_status", SUCCESS_ACTION_STATUS),
    ];
    fields.extend(
        presented
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    );
    let media_type = form_media_type();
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
        answer.status.to_string(),
        SUCCESS_ACTION_STATUS,
        "case {case:?}: the form upload of {key:?} must answer the status the form asked for, got \
         {} with {}",
        answer.status,
        answer.text()
    );
    let head = emulator
        .send("s3", "HEAD", &format!("/{bucket}/{key}"), &[], Vec::new())
        .await;
    assert_eq!(
        head.status, 200,
        "case {case:?}: the posted object {key:?} must be readable, got {}",
        head.status
    );
    assert_eq!(
        head.header("content-length"),
        Some(BODY.len().to_string()),
        "case {case:?}: expected the posted length for {key:?}, got {:?}",
        head.header("content-length")
    );
}

/// The keys the envelopes `arrived` name, sorted — what one queue was handed, compared as a set
/// because two deliveries have no guaranteed order.
fn keys_of(arrived: &[Value]) -> Vec<String> {
    let mut keys: Vec<String> = arrived
        .iter()
        .map(|envelope| {
            envelope
                .pointer("/detail/object/key")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    keys.sort();
    keys
}

/// Assert that every envelope of `arrived` is an `Object Created` of `bucket` published by the
/// API whose reason is `reason`.
fn assert_envelopes(case: &str, arrived: &[Value], bucket: &str, reason: &str) {
    for envelope in arrived {
        for (pointer, expected) in [
            ("/source", json!(S3_SOURCE)),
            ("/detail-type", json!(OBJECT_CREATED)),
            ("/detail/reason", json!(reason)),
            ("/detail/bucket/name", json!(bucket)),
        ] {
            let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} of the {reason:?} envelope to be {expected}, \
                 got {actual} in {envelope}"
            );
        }
    }
}

/// Assert that the queue at `url` holds, hides and delays nothing at all.
async fn assert_empty_depth(emulator: &Emulator, case: &str, url: &str) {
    let read = emulator
        .sqs(
            "GetQueueAttributes",
            &json!({ "QueueUrl": url, "AttributeNames": DEPTH_ATTRIBUTES }),
        )
        .await;
    for attribute in DEPTH_ATTRIBUTES {
        let actual = read.pointer(&format!("/Attributes/{attribute}")).cloned();
        assert_eq!(
            actual,
            Some(json!("0")),
            "case {case:?}: a drained queue must report {attribute} as 0 on {url}, got {actual:?} \
             in {read}"
        );
    }
}

/// RULE: each creation of a run publishes one `Object Created` envelope naming the API that made
/// it, so the rule pinning that API's reason is handed exactly that API's creations and the rule
/// pinning the other reason is handed none of them.
///
/// The rows differ along the count of creations in the run and the order the two creation paths
/// are interleaved in.
#[tokio::test]
async fn each_reason_scoped_rule_is_handed_exactly_its_own_apis_creations() {
    let rows = [
        Row {
            case: "a run of PUTs ending in a form upload",
            slug: "puts-then-form",
            creations: &[
                (By::Put, "run/first-put.bin"),
                (By::Put, "run/second-put.bin"),
                (By::Form, "run/the-form.bin"),
            ],
        },
        Row {
            case: "a run opening with a form upload",
            slug: "form-then-puts",
            creations: &[
                (By::Form, "run/the-form.bin"),
                (By::Put, "run/first-put.bin"),
                (By::Put, "run/second-put.bin"),
            ],
        },
        Row {
            case: "the two creation paths alternating",
            slug: "alternating",
            creations: &[
                (By::Put, "run/put-one.bin"),
                (By::Form, "run/form-one.bin"),
                (By::Put, "run/put-two.bin"),
                (By::Form, "run/form-two.bin"),
            ],
        },
        Row {
            case: "a run of form uploads alone",
            slug: "forms-only",
            creations: &[
                (By::Form, "run/form-one.bin"),
                (By::Form, "run/form-two.bin"),
                (By::Form, "run/form-three.bin"),
            ],
        },
        Row {
            case: "the same key created twice by the same API",
            slug: "overwritten-key",
            creations: &[
                (By::Put, "run/overwritten.bin"),
                (By::Put, "run/overwritten.bin"),
            ],
        },
    ];

    for Row {
        case,
        slug,
        creations,
    } in &rows
    {
        let emulator = Emulator::new();
        let bucket = format!("reason-run-{slug}");
        emulator.create_bucket(&bucket).await;
        enable_event_bridge(&emulator, case, &bucket).await;

        // One queue and one reason-scoped rule per creation path, on the account's default bus.
        let put_url = emulator.create_queue(&format!("{slug}-put")).await;
        let form_url = emulator.create_queue(&format!("{slug}-form")).await;
        reason_scoped_rule(
            &emulator,
            case,
            &format!("{slug}-put-rule"),
            &bucket,
            PUT_REASON,
            &queue_arn(&format!("{slug}-put")),
        )
        .await;
        reason_scoped_rule(
            &emulator,
            case,
            &format!("{slug}-form-rule"),
            &bucket,
            POST_REASON,
            &queue_arn(&format!("{slug}-form")),
        )
        .await;

        // The run itself, in the order the row states it.
        for (by, key) in *creations {
            match by {
                By::Put => put_object(&emulator, &bucket, key).await,
                By::Form => post_object(&emulator, case, &bucket, key).await,
            }
        }

        // What each rule is owed: its own API's creations, one envelope each. BOTH queues are
        // taken before either is looked at again, so the look that follows is made once every
        // delivery of the run has been made.
        for (by, url) in [(By::Put, &put_url), (By::Form, &form_url)] {
            let mut expected: Vec<String> = creations
                .iter()
                .filter(|(made_by, _)| *made_by == by)
                .map(|(_, key)| (*key).to_string())
                .collect();
            expected.sort();
            let arrived = awaited(&emulator, url, expected.len()).await;
            assert_eq!(
                keys_of(&arrived),
                expected,
                "case {case:?}: the rule pinning {:?} must be handed exactly its own API's \
                 creations, got {arrived:?}",
                by.reason()
            );
            assert_envelopes(case, &arrived, &bucket, by.reason());
        }

        // Every delivery of the run has been made, so a further look is what says nothing was
        // published twice and nothing leaked to the rule pinning the other reason: each queue
        // must hand over nothing more, and report no depth at all.
        for (by, url) in [(By::Put, &put_url), (By::Form, &form_url)] {
            let further = drain(&emulator, url).await;
            assert!(
                further.is_empty(),
                "case {case:?}: the rule pinning {:?} must be handed nothing further, got \
                 {further:?}",
                by.reason()
            );
            assert_empty_depth(&emulator, case, url).await;
        }
    }
}
