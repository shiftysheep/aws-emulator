// SPDX-License-Identifier: CC0-1.0

//! The ONE wire the EventBridge Pipes suites of this directory drive, and the sources and
//! targets they stand up — written once here and called, rather than copied into each suite.
//!
//! This module carries no test of its own. Every Pipes suite reaches the same four wires: the
//! `awsJson` RPC of a source or target service, the `restJson1` request Pipes' own operations
//! bind, a Kinesis data stream to read from, and an Amazon SQS queue to read from or deliver
//! to. Each suite used to spell all four again, so this crate's one integration-test target —
//! which links every service crate of the workspace and is at the linker's reach limit —
//! compiled one copy of each per suite. Stated once, the set is compiled once, and a suite is
//! left holding only what is its own: the rule it reads, its rows and its assertions.
//!
//! Nothing here asserts a rule. The setup calls below assert only that the SETUP they were
//! asked for succeeded, naming the case that asked, exactly as the copies they replace did.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every Pipes suite signs for, and the one its ARNs carry.
pub(crate) const REGION: &str = "us-east-1";

/// How long a source a suite stands up is given to become readable before the setup is a
/// failure. Generous: the condition is waited FOR, so this bounds only how long a broken
/// emulator is waited for, and nothing here is asserted about how fast the host got there.
const READY_WITHIN: Duration = Duration::from_secs(90);

/// How long one look waits before the next, so a setup that is waiting is not spinning.
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// A SigV4 `Authorization` header whose credential scope names `service` in [`REGION`], which
/// is what routes the request. The signature is never checked: these suites run their router
/// with request authentication off.
pub(crate) fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// One `awsJson` RPC call against the service whose signing name is `signing_name`.
pub(crate) async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Kinesis Data Streams call.
pub(crate) async fn kinesis(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(router, "kinesis", "Kinesis_20131202", operation, body).await
}

/// One Amazon DynamoDB call.
pub(crate) async fn dynamodb(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(router, "dynamodb", "DynamoDB_20120810", operation, body).await
}

/// One Amazon SQS call.
pub(crate) async fn sqs(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(router, "sqs", "AmazonSQS", operation, body).await
}

/// One AWS Step Functions call.
pub(crate) async fn sfn(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    rpc(router, "states", "AWSStepFunctions", operation, body).await
}

/// One EventBridge Pipes call over its `restJson1` wire, on the URI the operation's `@http`
/// binding declares.
pub(crate) async fn pipes(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|body| Bytes::from(body.to_string()))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", format!("pipes.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("pipes"))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// A single-shard Kinesis stream called `name`, waited out until it reports ACTIVE; answers
/// its ARN. One shard, so every record a suite puts is read through one position.
pub(crate) async fn given_stream(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> String {
    let (status, created) = kinesis(
        router,
        "CreateStream",
        &json!({ "StreamName": name, "ShardCount": 1 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStream answered {status} {created}"
    );
    let deadline = Instant::now() + READY_WITHIN;
    loop {
        let (status, described) = kinesis(
            router,
            "DescribeStreamSummary",
            &json!({ "StreamName": name }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStreamSummary answered {status} {described}"
        );
        let summary = &described["StreamDescriptionSummary"];
        let arn = summary["StreamARN"].as_str().unwrap_or_default().to_string();
        if summary["StreamStatus"].as_str() == Some("ACTIVE") && !arn.is_empty() {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stream to reach ACTIVE with an ARN, got {described}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// A queue called `name`; answers its url and the ARN a pipe names it by.
pub(crate) async fn given_queue(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> (String, String) {
    let (status, created) = sqs(router, "CreateQueue", &json!({ "QueueName": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateQueue answered {status} {created}"
    );
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let (status, attributes) = sqs(
        router,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueueAttributes answered {status} {attributes}"
    );
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();
    (url, arn)
}
