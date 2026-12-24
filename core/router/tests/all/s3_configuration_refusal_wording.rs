// SPDX-License-Identifier: CC0-1.0

//! What Amazon S3 refuses a NOTIFICATION DESTINATION for, in which words, and what the probe it
//! publishes to an accepted one states.
//!
//! An error code, an HTTP status and an error message are part of the API contract: a client
//! branches on the code, SDK retry logic on the status, and an operator searches for the
//! message. What this suite pins is the one refusal class of the configuration planes that needs
//! the DESTINATION's own service mounted beside S3, and the one envelope member a consumer
//! parses:
//!
//! * `PutBucketNotificationConfiguration` naming a FIFO queue as a destination is refused for
//!   that restriction by name, so the fix (use a standard queue) is readable from the error,
//!   while a destination reference that fails the ARN pattern its member publishes is refused by
//!   quoting that pattern;
//! * and the `s3:TestEvent` a validated queue destination receives states its `Time` as an
//!   ISO-8601 UTC instant with exactly three fractional-second digits, which is what a consumer
//!   parsing the envelope with a strict millisecond format reads.
//!
//! Every row is driven as a real HTTP request against the router, so what is pinned is the wire
//! document. The rows need the destination's own service, so Amazon SQS is mounted beside S3:
//! what they assert is the message that queue really received.
//!
//! What this suite no longer holds, and where those rules are read now: the rows that needed S3
//! ALONE, which mounting every service bought nothing. `CreateBucket` for a name whose start or
//! end is in a RESERVED namespace is pinned over the same catalogs — and against the sentences
//! of the published naming rules — by
//! `services/service-com-amazonaws-s3-amazons3/tests/all/general_purpose_bucket_names.rs` and by
//! the suite of `services/common` that owns those catalogs; a lifecycle filter whose
//! object-size range is INVERTED is pinned, under AWS's own sentence naming the two members to
//! reconcile, by that crate's `bucket_lifecycle_configuration.rs`; and the two
//! `PutBucketReplication` DESTINATION rules — a destination that could never receive a replica,
//! and a destination whose members do not pair — moved row for row into that crate's
//! `replication_destination_readiness.rs`, beside the replication suites already there. So
//! nothing this file asserted is unasserted now.
//!
//! Why they moved rather than stayed: the `core/router/tests/all` binary links every service
//! crate and every router suite, and it had reached the size ceiling the x86-64 release links
//! under. A test that needs ONE service costs that binary the most and buys the least there, so
//! it belongs in the crate that owns the behaviour.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call here is signed for, and so the Region every destination lives in.
const REGION: &str = "us-east-1";

/// The XML namespace a client puts on an Amazon S3 request payload.
const XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The code S3 answers a value that is not valid for the parameter carrying it, and the HTTP
/// status its published error list carries for it.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const BAD_REQUEST: u16 = 400;

/// The ARN pattern S3 publishes for a notification destination's `Topic` member, as the refusal
/// of a value that does not satisfy it quotes it. Written out here because this test target does
/// not depend on the Amazon S3 crate that applies it.
const TOPIC_ARN_PATTERN: &str = "^arn:aws[\\p{Alpha}\\-]*:sns:[\\p{Alnum}\\-]+:\
                                 [\\p{Digit}]{12}:[\\p{Alnum}\\-_]{1,256}$";

/// What one call answered.
struct Answer {
    status: u16,
    body: String,
}

impl Answer {
    /// The text of the first `<name>…</name>` of the body, or the empty string.
    ///
    /// XML character references are resolved, so what an assertion compares is the text the
    /// element CARRIES rather than the document's escaping of it — an SDK's XML reader
    /// resolves them too.
    fn element(&self, name: &str) -> String {
        let open = format!("<{name}>");
        let close = format!("</{name}>");
        let Some(start) = self.body.find(&open) else {
            return String::new();
        };
        let rest = &self.body[start + open.len()..];
        match rest.find(&close) {
            Some(end) => unescaped(&rest[..end]),
            None => String::new(),
        }
    }

    /// The `<Code>` of an error document, or the empty string for an answer that is not one.
    fn code(&self) -> String {
        self.element("Code")
    }

    /// The `<Message>` of an error document.
    fn message(&self) -> String {
        self.element("Message")
    }
}

/// `text` with the five XML character references resolved: an element's text content carries
/// them, and what every assertion here is about is the text itself.
fn unescaped(text: &str) -> String {
    text.replace("&apos;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// The emulator for this suite: S3 and Amazon SQS mounted on ONE engine exactly as the router
/// mounts them, with request authentication off so each call carries a credential scope (which
/// names the Region and the service) without a computed signature.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// One call of `method` to the endpoint of `signing_name` at `path`, signed for [`REGION`].
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 \
                 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body: String::from_utf8_lossy(&body).to_string(),
    }
}

/// One S3 call carrying an XML (or empty) payload.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &str) -> Answer {
    send(
        router,
        "s3",
        method,
        path,
        &[("content-type", "application/xml")],
        body.as_bytes().to_vec(),
    )
    .await
}

/// One Amazon SQS call (`awsJson1_0`, `POST /` carrying `X-Amz-Target`).
async fn sqs(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let target = format!("AmazonSQS.{operation}");
    let answered = send(
        router,
        "sqs",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", target.as_str()),
        ],
        body.to_string().into_bytes(),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "{operation}: expected HTTP 200, got {} with {:?}",
        answered.status, answered.body
    );
    ::serde_json::from_str(&answered.body).unwrap_or(Value::Null)
}

/// Create the bucket `name` and assert it came into being.
async fn bucket(router: &MultiServiceRouter, name: &str) {
    let created = s3(router, "PUT", &format!("/{name}"), "").await;
    assert_eq!(
        created.status, 200,
        "the bucket {name:?} must be created, got {} with {:?}",
        created.status, created.body
    );
}

/// The queue ARN Amazon SQS keys the queue `name` by: `arn:aws:sqs:<region>:<account>:<name>`.
fn queue_arn(name: &str) -> String {
    format!(
        "arn:aws:sqs:{REGION}:{}:{name}",
        ::engine::emulator_account_id()
    )
}

/// The `NotificationConfiguration` publishing every object creation to the destination `arn`,
/// carried on the member that destination's kind arrives on.
fn destination_notification(element: &str, arn: &str) -> String {
    let container = match element {
        "Topic" => "TopicConfiguration",
        _ => "QueueConfiguration",
    };
    format!(
        "<NotificationConfiguration xmlns=\"{XMLNS}\"><{container}>\
         <{element}>{arn}</{element}><Event>s3:ObjectCreated:*</Event>\
         </{container}></NotificationConfiguration>"
    )
}

/// RULE: a notification destination reference S3 cannot publish to is refused for WHAT is
/// wrong with it: a FIFO QUEUE is refused for that restriction by name — Amazon S3 publishes to
/// no FIFO queue, which it states in a sentence of its own rather than in the generic
/// destination-validation text — while a reference that fails the ARN PATTERN its member
/// publishes is refused by QUOTING that pattern, which is what a FIFO topic's `.fifo` name earns
/// along with every other ARN shape outside it. A STANDARD queue that grants S3 the publication
/// is accepted and receives the `s3:TestEvent` probe.
///
/// And that probe's `Time` is an ISO-8601 UTC instant with exactly three fractional-second
/// digits: S3 publishes the instant to the millisecond, so a consumer parsing the envelope with
/// a strict millisecond format reads every event this emulator publishes.
#[tokio::test]
async fn a_fifo_queue_destination_is_refused_and_the_test_event_states_milliseconds() {
    let router = emulator();
    let name = "notification-wording-bucket";
    bucket(&router, name).await;

    // The FIFO queue, created as one, and a standard queue beside it — each granting Amazon S3
    // the publication, so what tells the two rows apart is the KIND of queue and nothing else.
    let mut urls = Vec::new();
    for (queue, attributes) in [
        ("ordered-queue.fifo", json!({ "FifoQueue": "true" })),
        ("standard-queue", json!({})),
    ] {
        let created = sqs(
            &router,
            "CreateQueue",
            &json!({ "QueueName": queue, "Attributes": attributes }),
        )
        .await;
        let url = created["QueueUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("creating {queue:?} must answer a QueueUrl, got {created}"))
            .to_string();
        let policy = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Sid": "s3-publish",
                "Effect": "Allow",
                "Principal": {"Service": "s3.amazonaws.com"},
                "Action": "sqs:SendMessage",
                "Resource": queue_arn(queue),
            }],
        })
        .to_string();
        sqs(
            &router,
            "SetQueueAttributes",
            &json!({ "QueueUrl": url, "Attributes": { "Policy": policy } }),
        )
        .await;
        urls.push(url);
    }

    // The FIFO destinations, one per destination kind that spells a FIFO resource: each refusal
    // states what is wrong with the reference — the queue's own restriction for the queue, the
    // pattern the member publishes for the topic, whose `.fifo` name carries a `.` that pattern
    // does not admit — and echoes the ARN beside the member it arrived on, and nothing is
    // recorded.
    //
    // (case, the member the ARN arrives on, the ARN, the sentence S3 states)
    let fifo: [(&str, &str, String, String); 2] = [
        (
            "a FIFO queue destination",
            "Queue",
            queue_arn("ordered-queue.fifo"),
            "FIFO SQS queues are not supported.".to_string(),
        ),
        (
            "a FIFO topic destination",
            "Topic",
            format!(
                "arn:aws:sns:{REGION}:{}:ordered-topic.fifo",
                ::engine::emulator_account_id()
            ),
            format!(
                "The ARN failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: {TOPIC_ARN_PATTERN}"
            ),
        ),
    ];
    for (case, element, arn, sentence) in fifo {
        let refused = s3(
            &router,
            "PUT",
            &format!("/{name}?notification"),
            &destination_notification(element, &arn),
        )
        .await;
        assert_eq!(
            (refused.status, refused.code().as_str()),
            (BAD_REQUEST, INVALID_ARGUMENT),
            "case {case:?}: expected {BAD_REQUEST} {INVALID_ARGUMENT:?}, got {} {:?} with {:?}",
            refused.status,
            refused.code(),
            refused.body
        );
        assert_eq!(
            refused.message(),
            sentence,
            "case {case:?}: the refusal must state what is wrong with the reference, got {:?}",
            refused.message()
        );
        assert_eq!(
            (refused.element("ArgumentName"), refused.element("ArgumentValue")),
            (element.to_string(), arn.clone()),
            "case {case:?}: the refusal must name the member and echo the ARN, got {:?}",
            refused.body
        );
        let read = s3(&router, "GET", &format!("/{name}?notification"), "").await;
        assert!(
            !read.body.contains(&arn),
            "case {case:?}: a refused put records nothing, got {:?}",
            read.body
        );
    }

    // The STANDARD queue: accepted, and the probe S3 publishes to a validated destination is
    // waiting on it.
    let accepted = s3(
        &router,
        "PUT",
        &format!("/{name}?notification"),
        &destination_notification("Queue", &queue_arn("standard-queue")),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case \"a standard queue destination\": expected 200, got {} with {:?}",
        accepted.status, accepted.body
    );

    let received = sqs(
        &router,
        "ReceiveMessage",
        &json!({ "QueueUrl": urls[1].clone(), "MaxNumberOfMessages": 10 }),
    )
    .await;
    let bodies: Vec<Value> = received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|message| message["Body"].as_str())
        .filter_map(|body| ::serde_json::from_str::<Value>(body).ok())
        .collect();
    let probe = bodies
        .iter()
        .find(|body| body["Event"].as_str() == Some("s3:TestEvent"))
        .unwrap_or_else(|| {
            panic!(
                "case \"a standard queue destination\": the validated queue must carry the test \
                 notification, got {bodies:?}"
            )
        });
    let stated = probe["Time"]
        .as_str()
        .unwrap_or_else(|| panic!("the test notification must state a Time, got {probe}"));
    assert!(
        states_milliseconds(stated),
        "case \"the test notification's Time\": expected an ISO-8601 millisecond UTC instant \
         (YYYY-MM-DDTHH:MM:SS.sssZ), got {stated:?}"
    );
}

/// Whether `stated` is an ISO-8601 UTC instant with exactly three fractional-second digits —
/// `YYYY-MM-DDTHH:MM:SS.sssZ`, the form S3's own event records state a time in.
///
/// Read by SHAPE rather than against any one instant: the instant is per-run, the format is the
/// requirement.
fn states_milliseconds(stated: &str) -> bool {
    let bytes = stated.as_bytes();
    if bytes.len() != 24 {
        return false;
    }
    let digits_at = |positions: &[usize]| {
        positions
            .iter()
            .all(|at| bytes[*at].is_ascii_digit())
    };
    digits_at(&[0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18, 20, 21, 22])
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'.'
        && bytes[23] == b'Z'
}
