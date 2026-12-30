// SPDX-License-Identifier: CC0-1.0

//! The wire the CodeCommit event suites of this directory share: one signed RPC call against
//! the assembled router, the three services those suites address through it (CodeCommit,
//! EventBridge and Amazon SQS), and the two queue reads every one of them makes.
//!
//! It holds no test. Each suite that reads CodeCommit's event chain used to carry its own copy
//! of these functions, which put one body per suite into this target's single test binary and
//! let two suites drift about what "the same call" and "the envelopes that arrived" mean. One
//! definition each, so they cannot.
//!
//! The credential every call is signed with, and the router every call is dispatched against,
//! are [`crate::cloudwatch_alarm_action_reaches_its_subscribed_queue`]'s — the one harness of
//! this target for an assembled, request-authenticating router.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudwatch_alarm_action_reaches_its_subscribed_queue::authorization;

/// The Region these suites sign for and wire their estates in.
pub(crate) const REGION: &str = "us-west-2";

/// CodeCommit's `X-Amz-Target` prefix and its signing name.
pub(crate) const CODECOMMIT_TARGET_PREFIX: &str = "CodeCommit_20150413";
pub(crate) const CODECOMMIT_SIGNING_NAME: &str = "codecommit";

/// The content types the three protocols on this wire take.
const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";
const AWS_JSON_1_0: &str = "application/x-amz-json-1.0";

/// How many times a leg looks at a queue before calling an envelope undelivered, and the long
/// poll each look makes.
///
/// Generous on purpose: together they bound a loop that ends as soon as the envelopes are on
/// the queue, so a fast machine never waits for the whole budget and a machine running the
/// whole workspace's tests at once is not failed by it.
const POLLS: usize = 30;
const WAIT_TIME_SECONDS: u32 = 1;

/// One `X-Amz-Target` RPC call, with whatever status it answered.
pub(crate) async fn rpc_answered(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    content_type: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name, REGION))
        .header("content-type", content_type)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// The same call, which must answer 200.
pub(crate) async fn rpc(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    target_prefix: &str,
    content_type: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = rpc_answered(
        router,
        signing_name,
        target_prefix,
        content_type,
        operation,
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {signing_name} {operation}, got {status} with \
         {parsed}"
    );
    parsed
}

/// One CodeCommit call (`awsJson1_1`, `CodeCommit_20150413.<Operation>`) that must answer 200.
pub(crate) async fn codecommit(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(
        router,
        case,
        CODECOMMIT_SIGNING_NAME,
        CODECOMMIT_TARGET_PREFIX,
        AWS_JSON_1_1,
        operation,
        body,
    )
    .await
}

/// One CodeCommit call with whatever status it answered: what a REFUSED call is read by.
pub(crate) async fn codecommit_answered(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc_answered(
        router,
        CODECOMMIT_SIGNING_NAME,
        CODECOMMIT_TARGET_PREFIX,
        AWS_JSON_1_1,
        operation,
        body,
    )
    .await
}

/// One EventBridge call (`awsJson1_1`, `AWSEvents.<Operation>`) that must answer 200.
pub(crate) async fn events(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(router, case, "events", "AWSEvents", AWS_JSON_1_1, operation, body).await
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`) that must answer 200.
pub(crate) async fn sqs(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(router, case, "sqs", "AmazonSQS", AWS_JSON_1_0, operation, body).await
}

/// Every envelope waiting on the queue at `url`, deleting what it hands over so a later look
/// reads only what arrived since.
pub(crate) async fn drain(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    drain_waiting(router, case, url, WAIT_TIME_SECONDS).await
}

/// The same read with the long poll the caller chooses, for a leg that has to wait longer than
/// the default look.
pub(crate) async fn drain_waiting(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wait_time_seconds: u32,
) -> Vec<Value> {
    let received = sqs(
        router,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": wait_time_seconds,
        }),
    )
    .await;
    let messages = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut envelopes = Vec::with_capacity(messages.len());
    for message in &messages {
        let body = message["Body"].as_str().unwrap_or_default();
        envelopes.push(serde_json::from_str::<Value>(body).unwrap_or_else(|error| {
            panic!("case {case:?}: the message body is not an event envelope ({error}): {body}")
        }));
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                router,
                case,
                "DeleteMessage",
                &json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            )
            .await;
        }
    }
    envelopes
}

/// Poll the queue at `url` until `wanted` envelopes have arrived or the looks run out.
///
/// The leg waits for the ENVELOPES rather than for a span: one not delivered yet is looked for
/// again, and one that is never delivered leaves the collection short, which is what the caller
/// asserts on.
pub(crate) async fn delivered(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
    wanted: usize,
) -> Vec<Value> {
    let mut arrived: Vec<Value> = Vec::new();
    for _ in 0..POLLS {
        if arrived.len() >= wanted {
            break;
        }
        arrived.extend(drain(router, case, url).await);
    }
    arrived
}
