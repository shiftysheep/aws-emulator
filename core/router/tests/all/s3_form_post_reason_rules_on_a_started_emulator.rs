// SPDX-License-Identifier: CC0-1.0

//! The reason-scoped EventBridge routing of a BROWSER FORM upload, driven against the emulator a
//! client STARTS — the built binary, on its own port, with request authentication on, reached
//! over TLS, with the form carrying no `Authorization` header at all.
//!
//! The rule under test: **a bucket whose notification configuration carries an
//! `EventBridgeConfiguration` publishes every object creation onto the default bus as `source`
//! `aws.s3` / `detail-type` `Object Created`, naming the API THAT CREATED THE OBJECT in
//! `detail.reason` — `PutObject` for a `PUT` and `POST Object` for a browser form POST — so a
//! rule whose pattern pins one of those reasons receives that path's creations alone.**
//!
//! This module carries NO test of its own: it is one LEG of
//! [`crate::cfn_deployed_pipeline_on_a_started_emulator`], which calls it on the emulator that
//! suite has already started — starting the binary costs what starting the emulator costs, so the
//! legs share one start rather than paying it once each.
//!
//! [`crate::s3_form_post_upload_routes_by_event_bridge_reason`] states and SPANS that rule on a
//! router assembled inside the test process, over both creation paths and both ways a client
//! addresses a bucket root. What only the started binary reaches is what this leg is for: the form
//! `POST` carries no `Authorization` header at all, so which service claims it is the started
//! binary's own front door; the credentials of every other call are VERIFIED; each call arrives
//! over its own TLS connection; and the publication, the pattern match and the hand-over to the
//! queue are made on that process's own multi-thread runtime. Beside those it pins the two
//! observables the in-process sibling does not: what the withheld queue REPORTS it holds
//! (`ApproximateNumberOfMessages`) once the form upload's envelope has been delivered, and that
//! the withheld path is still live for a later `PUT`.

use std::time::Instant;

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};

/// The `source` and `detail-type` Amazon S3 publishes an object creation under, and the `reason`
/// each creating API stamps on it.
const S3_SOURCE: &str = "aws.s3";
const OBJECT_CREATED: &str = "Object Created";
const PUT_REASON: &str = "PutObject";
const POST_REASON: &str = "POST Object";

/// The bus an Amazon Web Services service's own events go to.
const DEFAULT_BUS: &str = "default";

/// The service principal EventBridge hands a queue target over as.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// The XML namespace a client puts on an S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The boundary the form below delimits its parts with.
const BOUNDARY: &str = "----------started-emulator-form";

/// The bytes the form uploads and the name the browser states for the attached file.
const FILE_BYTES: &[u8] = b"started,form,upload\n1,2,3\n";
const FILE_NAME: &str = "quarterly.csv";

/// How long a delivery is waited for, and how often this leg looks while waiting. GENEROUS:
/// nothing here asserts on how long anything took.
const DELIVERY_DEADLINE: std::time::Duration = std::time::Duration::from_secs(120);
const LOOK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(100);

/// One Amazon SQS call (`awsJson1_0`) that must answer 200, as the JSON it answered.
fn sqs(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = emulator.rpc(
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "application/x-amz-json-1.0",
        body,
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {operation}, got {status} with {answered}"
    );
    serde_json::from_str(&answered).unwrap_or(Value::Null)
}

/// One EventBridge call (`awsJson1_1`) that must answer 200, as the JSON it answered.
fn events(emulator: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = emulator.rpc(
        "events",
        &format!("AWSEvents.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from {operation}, got {status} with {answered}"
    );
    serde_json::from_str(&answered).unwrap_or(Value::Null)
}

/// A string member of a response, or a panic naming the case and what came back.
fn member(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected {pointer} in {body}"))
        .to_string()
}

/// A queue whose resource policy admits the deliveries of `rule_arn` and of no other; answers its
/// url and the ARN a rule names it by.
fn queue(emulator: &Started, case: &str, name: &str, rule_arn: &str) -> (String, String) {
    let created = sqs(emulator, case, "CreateQueue", &json!({"QueueName": name}));
    let url = member(case, &created, "/QueueUrl");
    let attributes = sqs(
        emulator,
        case,
        "GetQueueAttributes",
        &json!({"QueueUrl": &url, "AttributeNames": ["QueueArn"]}),
    );
    let arn = member(case, &attributes, "/Attributes/QueueArn");
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": EVENTS_PRINCIPAL},
            "Action": "sqs:SendMessage",
            "Resource": &arn,
            "Condition": {"ArnEquals": {"aws:SourceArn": rule_arn}},
        }],
    })
    .to_string();
    sqs(
        emulator,
        case,
        "SetQueueAttributes",
        &json!({"QueueUrl": &url, "Attributes": {"Policy": policy}}),
    );
    (url, arn)
}

/// An ENABLED rule on the default bus matching this bucket's `Object Created` events whose
/// `detail.reason` is `reason`, delivering to `queue_arn`.
fn reason_scoped_rule(
    emulator: &Started,
    case: &str,
    name: &str,
    bucket: &str,
    reason: &str,
    queue_arn: &str,
) {
    events(
        emulator,
        case,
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
    );
    let targeted = events(
        emulator,
        case,
        "PutTargets",
        &json!({
            "Rule": name,
            "EventBusName": DEFAULT_BUS,
            "Targets": [{ "Id": "the-queue", "Arn": queue_arn }],
        }),
    );
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: every target of {name:?} must be accepted, got {targeted}"
    );
}

/// Every envelope waiting on the queue at `url` right now, each parsed as the JSON it carries.
/// Each one is DELETED as it is read, so what the queue reports it holds afterwards counts only
/// what arrived since — which is what a consumer that has processed its messages leaves behind.
fn drain(emulator: &Started, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        emulator,
        case,
        "ReceiveMessage",
        &json!({"QueueUrl": url, "MaxNumberOfMessages": 10}),
    );
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut envelopes = Vec::with_capacity(messages.len());
    for message in &messages {
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                emulator,
                case,
                "DeleteMessage",
                &json!({"QueueUrl": url, "ReceiptHandle": handle}),
            );
        }
        let body = message["Body"].as_str().unwrap_or_default();
        envelopes.push(serde_json::from_str(body).unwrap_or(Value::Null));
    }
    envelopes
}

/// What the queue at `url` reports it holds — `ApproximateNumberOfMessages`, the depth a consumer
/// reads to establish that nothing was delivered to it.
fn depth(emulator: &Started, case: &str, url: &str) -> String {
    let attributes = sqs(
        emulator,
        case,
        "GetQueueAttributes",
        &json!({"QueueUrl": url, "AttributeNames": ["ApproximateNumberOfMessages"]}),
    );
    member(case, &attributes, "/Attributes/ApproximateNumberOfMessages")
}

/// Collect off the queue at `url` until an envelope names `key` or [`DELIVERY_DEADLINE`] passes.
fn collect_until(emulator: &Started, case: &str, url: &str, key: &str) -> Vec<Value> {
    let giving_up_at = Instant::now() + DELIVERY_DEADLINE;
    let mut arrived: Vec<Value> = Vec::new();
    loop {
        arrived.extend(drain(emulator, case, url));
        let found = arrived
            .iter()
            .any(|envelope| envelope.pointer("/detail/object/key") == Some(&json!(key)));
        if found || Instant::now() >= giving_up_at {
            return arrived;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// The one envelope of `arrived` naming `key`, or a panic naming the case.
fn envelope_for<'a>(case: &str, arrived: &'a [Value], key: &str) -> &'a Value {
    arrived
        .iter()
        .find(|envelope| envelope.pointer("/detail/object/key") == Some(&json!(key)))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected an 'Object Created' envelope naming {key:?}, got \
                 {arrived:?}"
            )
        })
}

/// The `multipart/form-data` document a browser submits.
fn form_document(fields: &[(&str, &str)]) -> Vec<u8> {
    let mut document = Vec::new();
    for (name, value) in fields {
        document.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
        document.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
        );
        document.extend_from_slice(value.as_bytes());
        document.extend_from_slice(b"\r\n");
    }
    document.extend_from_slice(format!("--{BOUNDARY}\r\n").as_bytes());
    document.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{FILE_NAME}\"\r\n")
            .as_bytes(),
    );
    document.extend_from_slice(b"Content-Type: text/csv\r\n\r\n");
    document.extend_from_slice(FILE_BYTES);
    document.extend_from_slice(b"\r\n");
    document.extend_from_slice(format!("--{BOUNDARY}--\r\n").as_bytes());
    document
}

/// RULE: on the emulator a client starts, a `PUT` and a browser form POST into one
/// EventBridge-enabled bucket each publish an `Object Created` envelope whose `detail.reason`
/// names the API that created the object, so the rule pinning one reason receives that path's
/// creations and none of the other's.
pub(crate) fn a_form_post_reaches_only_the_rule_scoped_to_its_reason(emulator: &Started) {
    let case = "a started emulator routing creations by their reason";
    let bucket = "started-emulator-form-post-reason";
    let (status, body) = emulator.s3("PUT", &format!("/{bucket}"), "");
    assert_eq!(
        status, 200,
        "case {case:?}: creating {bucket} must succeed, got {status} with {body}"
    );

    let account = engine::EMULATOR_ACCOUNT_ID;
    let put_rule_arn = format!("arn:aws:events:{REGION}:{account}:rule/started-reason-put");
    let post_rule_arn = format!("arn:aws:events:{REGION}:{account}:rule/started-reason-post");
    let (put_url, put_queue_arn) = queue(emulator, case, "started-reason-put", &put_rule_arn);
    let (post_url, post_queue_arn) = queue(emulator, case, "started-reason-post", &post_rule_arn);
    reason_scoped_rule(
        emulator,
        case,
        "started-reason-put",
        bucket,
        PUT_REASON,
        &put_queue_arn,
    );
    reason_scoped_rule(
        emulator,
        case,
        "started-reason-post",
        bucket,
        POST_REASON,
        &post_queue_arn,
    );

    let document = format!(
        "<NotificationConfiguration xmlns=\"{S3_XMLNS}\">\
         <EventBridgeConfiguration></EventBridgeConfiguration>\
         </NotificationConfiguration>"
    );
    let (status, body) = emulator.s3("PUT", &format!("/{bucket}?notification"), &document);
    assert_eq!(
        status, 200,
        "case {case:?}: enabling EventBridge delivery must succeed, got {status} with {body}"
    );
    let (status, reported) = emulator.s3("GET", &format!("/{bucket}?notification"), "");
    assert!(
        status == 200 && reported.contains("<EventBridgeConfiguration"),
        "case {case:?}: the read-back must report EventBridgeConfiguration, got {status} with \
         {reported}"
    );

    // The PUT leg: the positive control.
    let put_key = "nd-post/via-put.bin";
    let written = "x".repeat(1024);
    let (status, body) = emulator.s3("PUT", &format!("/{bucket}/{put_key}"), &written);
    assert_eq!(
        status, 200,
        "case {case:?}: writing {put_key:?} must succeed, got {status} with {body}"
    );
    let on_put = collect_until(emulator, case, &put_url, put_key);
    let envelope = envelope_for(case, &on_put, put_key);
    for (pointer, expected) in [
        ("/source", json!(S3_SOURCE)),
        ("/detail-type", json!(OBJECT_CREATED)),
        ("/detail/reason", json!(PUT_REASON)),
        ("/detail/bucket/name", json!(bucket)),
    ] {
        let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {pointer} of the PUT's envelope to be {expected}, got \
             {actual} in {envelope}; the log:\n{}",
            emulator.log()
        );
    }
    let withheld = drain(emulator, case, &post_url);
    assert!(
        withheld.is_empty(),
        "case {case:?}: a rule pinning the form POST's reason must receive nothing a PUT \
         produced, got {withheld:?}"
    );

    // The form-POST leg, submitted as a browser submits it: to the BUCKET, with NO
    // `Authorization` header, as `multipart/form-data`, carrying the `policy` that authorizes it
    // and the signature this process's published credential produces over that policy.
    let post_key = "nd-post/via-form.bin";
    let (key_id, secret) = emulator.credentials();
    let signed_at = std::time::SystemTime::now();
    let date = ::aws_smithy_types::DateTime::from(signed_at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .expect("the signing instant renders as an ISO8601 date-time");
    let stamp: String = date.chars().filter(char::is_ascii_alphanumeric).collect();
    let (day, instant) = (&stamp[..8], format!("{}Z", &stamp[..15]));
    let credential = format!("{key_id}/{day}/{REGION}/s3/aws4_request");
    let policy = json!({
        "expiration": "2999-01-01T00:00:00Z",
        "conditions": [
            { "bucket": bucket },
            ["starts-with", "$key", "nd-post/"],
            { "success_action_status": "201" },
            { "x-amz-algorithm": "AWS4-HMAC-SHA256" },
            { "x-amz-credential": &credential },
            { "x-amz-date": &instant },
            ["content-length-range", 0, 1_048_576],
        ],
    });
    let encoded = ::aws_smithy_types::base64::encode(policy.to_string());
    let signing_key = aws_sigv4::sign::v4::generate_signing_key(secret, signed_at, REGION, "s3");
    let signature = aws_sigv4::sign::v4::calculate_signature(signing_key, encoded.as_bytes());
    let content_type = format!("multipart/form-data; boundary={BOUNDARY}");
    let (status, answered) = emulator.unsigned(
        &format!("s3.{REGION}.amazonaws.com"),
        "POST",
        &format!("/{bucket}/"),
        &[("content-type", content_type.as_str())],
        form_document(&[
            ("policy", encoded.as_str()),
            ("x-amz-algorithm", "AWS4-HMAC-SHA256"),
            ("x-amz-credential", credential.as_str()),
            ("x-amz-date", instant.as_str()),
            ("x-amz-signature", signature.as_str()),
            ("success_action_status", "201"),
            ("key", post_key),
        ]),
    );
    assert_eq!(
        status, 201,
        "case {case:?}: the form upload must answer the status the form asked for, got {status} \
         with {answered}; the log:\n{}",
        emulator.log()
    );
    let (status, stored) = emulator.s3("GET", &format!("/{bucket}/{post_key}"), "");
    assert_eq!(
        (status, stored.len()),
        (200, FILE_BYTES.len()),
        "case {case:?}: the posted object must read back as the bytes the form carried, got \
         {status} with {stored:?}"
    );

    let on_post = collect_until(emulator, case, &post_url, post_key);
    let posted_envelope = envelope_for(case, &on_post, post_key);
    for (pointer, expected) in [
        ("/source", json!(S3_SOURCE)),
        ("/detail-type", json!(OBJECT_CREATED)),
        ("/detail/reason", json!(POST_REASON)),
        ("/detail/bucket/name", json!(bucket)),
    ] {
        let actual = posted_envelope
            .pointer(pointer)
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {pointer} of the form POST's envelope to be {expected}, got \
             {actual} in {posted_envelope}; the log:\n{}",
            emulator.log()
        );
    }
    let unmatched = drain(emulator, case, &put_url);
    assert!(
        unmatched.is_empty(),
        "case {case:?}: a rule pinning PutObject must receive nothing a form POST produced, got \
         {unmatched:?}"
    );
    let reported = depth(emulator, case, &put_url);
    assert_eq!(
        reported, "0",
        "case {case:?}: the PutObject-scoped queue must report no messages once the form POST's \
         envelope has been delivered, got {reported:?}"
    );

    // And the withheld path is still live: a second `PUT` reaches the PutObject-scoped rule.
    let again = "nd-post/via-put-again.bin";
    let (status, body) = emulator.s3("PUT", &format!("/{bucket}/{again}"), &written);
    assert_eq!(
        status, 200,
        "case {case:?}: writing {again:?} must succeed, got {status} with {body}"
    );
    let on_put_again = collect_until(emulator, case, &put_url, again);
    let envelope = envelope_for(case, &on_put_again, again);
    assert_eq!(
        envelope.pointer("/detail/reason").cloned(),
        Some(json!(PUT_REASON)),
        "case {case:?}: the second PUT's envelope must carry the PutObject reason, got \
         {envelope}"
    );
}
