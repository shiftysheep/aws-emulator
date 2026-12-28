// SPDX-License-Identifier: CC0-1.0

//! A resource-based policy attached to a table's STREAM decides the DynamoDB Streams data
//! plane.
//!
//! The rule pinned here: `PutResourcePolicy` "attaches a resource-based policy document to
//! the resource, which can be a table or stream", and the actions a STREAM's document may
//! name are the Streams data plane's own — so the document this service stores is what that
//! service's reads are authorized against. A role the document admits can read the stream's
//! change records with no identity-based grant at all ("the resource-based policy and the
//! identity-based policy are evaluated together, and access is granted if either allows
//! it"), a role it does not admit is refused `AccessDeniedException`, each action is
//! admitted on its own, and removing the document takes the access away again.
//!
//! This suite is the END TO END half of that rule: the document arrives the way a client
//! attaches it — through this service's own `PutResourcePolicy` — and every read is driven
//! over the wire against the Streams service mounted beside this one on the same engine,
//! exactly as `core/router` assembles them. The DECISION itself is pinned over a table of
//! policy shapes in the Streams crate's own
//! `tests/all/stream_read_authorization` suite.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    describe_when_active, error_code, message, role_session, ACCOUNT, ACTIVE_DEADLINE,
    POLICY_VERSION, POLL_INTERVAL, REGION,
};

/// The session name the reader role is assumed under.
const SESSION: &str = "consumer";

/// The access key id the ACCOUNT's own published credential presents: a key no store holds,
/// which is the position AWS account root credentials are in.
const ACCOUNT_CREDENTIAL: &str = "AKIDTEST";

#[tokio::test]
async fn a_stream_resource_policy_decides_the_streams_data_plane() {
    let (router, table) = (authorizing_streams_emulator(), "ChangeFeed");
    let case = "a stream resource policy";
    let role = "change-feed-reader";
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{role}");

    // A table whose writes are captured, and one write to capture.
    let created = dynamodb(
        &router,
        ACCOUNT_CREDENTIAL,
        "CreateTable",
        json!({
            "TableName": table,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
            "StreamSpecification": {"StreamEnabled": true, "StreamViewType": "NEW_IMAGE"},
        }),
    )
    .await;
    assert_eq!(
        created.0, 200,
        "case {case:?}: CreateTable must answer 200, got {} with {}",
        created.0, created.1
    );
    let described = describe_when_active(&router, case, table).await;
    let stream_arn = described["LatestStreamArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the table must report its stream, got {described}"))
        .to_string();
    let written = dynamodb(
        &router,
        ACCOUNT_CREDENTIAL,
        "PutItem",
        json!({"TableName": table, "Item": {"pk": {"S": "k0"}, "payload": {"N": "42"}}}),
    )
    .await;
    assert_eq!(
        written.0, 200,
        "case {case:?}: PutItem must answer 200, got {} with {}",
        written.0, written.1
    );

    // The shard and the position the record reads address, taken as the account's own
    // credential, which the policies in force never refuse.
    let shard_id = shard_when_served(&router, case, &stream_arn).await;
    let iterator = streams(
        &router,
        ACCOUNT_CREDENTIAL,
        "GetShardIterator",
        json!({
            "StreamArn": stream_arn,
            "ShardId": shard_id,
            "ShardIteratorType": "TRIM_HORIZON",
        }),
    )
    .await
    .1["ShardIterator"]
        .as_str()
        .unwrap_or_default()
        .to_string();

    // A role with no grant of any kind: every read of the stream is refused, and nothing of
    // the stream is reported.
    let session = role_session(&router, case, role, SESSION, None).await;
    let (status, answered) = streams(
        &router,
        &session,
        "DescribeStream",
        json!({"StreamArn": stream_arn}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "AccessDeniedException"),
        "case {case:?} / before the policy: expected the denial of dynamodb:DescribeStream, \
         got {status} with {answered}"
    );
    assert_eq!(
        message(&answered),
        refusal(role, "dynamodb:DescribeStream", &stream_arn),
        "case {case:?} / before the policy: the refusal names the principal, the action and \
         the stream, got {answered}"
    );

    // The document the account attaches to the STREAM, naming that role and the reads it
    // may perform. No identity-based policy is ever attached to the role.
    attach(&router, case, &stream_arn, &role_arn, EVERY_READ).await;
    for (operation, body) in [
        ("DescribeStream", json!({"StreamArn": stream_arn})),
        (
            "GetShardIterator",
            json!({
                "StreamArn": stream_arn,
                "ShardId": shard_id,
                "ShardIteratorType": "TRIM_HORIZON",
            }),
        ),
    ] {
        let (status, answered) = streams(&router, &session, operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?} / {operation}: the stream's own policy admits the role, so the \
             call is served, got {status} with {answered}"
        );
    }
    let (status, answered) = streams(
        &router,
        &session,
        "GetRecords",
        json!({"ShardIterator": iterator}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?} / GetRecords: the stream's own policy admits the role, so the change \
         records are served, got {status} with {answered}"
    );
    assert_eq!(
        answered["Records"][0]["dynamodb"]["NewImage"]["payload"]["N"],
        json!("42"),
        "case {case:?} / GetRecords: the served records are the table's own writes, got \
         {answered}"
    );

    // The same document WITHOUT the record read: each action is admitted on its own, so the
    // sibling reads stay served and the record read is refused.
    attach(&router, case, &stream_arn, &role_arn, WITHOUT_GET_RECORDS).await;
    let (status, answered) = streams(
        &router,
        &session,
        "DescribeStream",
        json!({"StreamArn": stream_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?} / a policy without GetRecords: the reads it still names are served, \
         got {status} with {answered}"
    );
    let (status, answered) = streams(
        &router,
        &session,
        "GetRecords",
        json!({"ShardIterator": iterator}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "AccessDeniedException"),
        "case {case:?} / a policy without GetRecords: expected the denial of \
         dynamodb:GetRecords, got {status} with {answered}"
    );
    assert_eq!(
        message(&answered),
        refusal(role, "dynamodb:GetRecords", &stream_arn),
        "case {case:?} / a policy without GetRecords: the refusal names the action that was \
         not admitted, got {answered}"
    );
    assert!(
        answered.get("Records").is_none(),
        "case {case:?} / a policy without GetRecords: no change record may be reported, got \
         {answered}"
    );

    // ... and removing the document takes the access away again.
    policy_write_served(
        &router,
        case,
        "DeleteResourcePolicy",
        json!({"ResourceArn": stream_arn}),
    )
    .await;
    let (status, answered) = streams(
        &router,
        &session,
        "DescribeStream",
        json!({"StreamArn": stream_arn}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "AccessDeniedException"),
        "case {case:?} / after the removal: the removed policy grants nothing, got {status} \
         with {answered}"
    );
}

/// The stream actions a reader needs end to end.
const EVERY_READ: &[&str] = &[
    "dynamodb:DescribeStream",
    "dynamodb:GetShardIterator",
    "dynamodb:GetRecords",
];

/// The same set without the record read, which is what pins that each action is admitted on
/// its own.
const WITHOUT_GET_RECORDS: &[&str] = &["dynamodb:DescribeStream", "dynamodb:GetShardIterator"];

/// The sentence AWS refuses an unauthorized request with, for a session of `role`.
fn refusal(role: &str, action: &str, resource: &str) -> String {
    format!(
        "User: arn:aws:sts::{ACCOUNT}:assumed-role/{role}/{SESSION} is not authorized to \
         perform: {action} on resource: {resource} because no identity-based policy allows \
         the {action} action"
    )
}

/// Attach a document to the STREAM `stream_arn` admitting `actions` to `role_arn`.
async fn attach(
    router: &MultiServiceRouter,
    case: &str,
    stream_arn: &str,
    role_arn: &str,
    actions: &[&str],
) {
    let document = json!({
        "Version": POLICY_VERSION,
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"AWS": role_arn},
            "Action": actions,
            "Resource": stream_arn,
        }],
    })
    .to_string();
    policy_write_served(
        router,
        case,
        "PutResourcePolicy",
        json!({"ResourceArn": stream_arn, "Policy": document}),
    )
    .await;
}

/// Make the policy write `operation` and insist it is SERVED, resending it while the resource
/// is still applying the write before it.
///
/// A resource whose previous policy write has not come into force yet is refused
/// `ResourceInUseException` ("wait for the ongoing update to complete and attempt the request
/// again" — the `ResourceInUseException` doc), which is the retry AWS asks a client to run
/// around a policy write: this suite is about what the attached document DECIDES, so it runs
/// that retry rather than pinning the hold, which
/// `tests/all/resource_policy_update_hold` pins. Polled for the CONDITION under a generous
/// deadline, never slept out.
async fn policy_write_served(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: Value,
) -> Value {
    let started = std::time::Instant::now();
    loop {
        let (status, answered) = dynamodb(router, ACCOUNT_CREDENTIAL, operation, body.clone()).await;
        if status == 200 {
            return answered;
        }
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ResourceInUseException"),
            "case {case:?}: {operation} on the stream must answer 200, got {status} with \
             {answered}"
        );
        assert!(
            started.elapsed() < ACTIVE_DEADLINE,
            "case {case:?}: expected {operation} to be served once the previous policy write \
             has come into force, last {status} with {answered}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll `DescribeStream` as the account's own credential until the stream SERVES a shard,
/// answering that shard's id — the waiter a consumer runs after enabling a stream, since the
/// enable is asynchronous ("Streams is currently being enabled on the DynamoDB table" is the
/// `ENABLING` status).
async fn shard_when_served(router: &MultiServiceRouter, case: &str, stream_arn: &str) -> String {
    let started = std::time::Instant::now();
    let mut last = Value::Null;
    while started.elapsed() < ACTIVE_DEADLINE {
        let (status, described) = streams(
            router,
            ACCOUNT_CREDENTIAL,
            "DescribeStream",
            json!({"StreamArn": stream_arn}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStream must answer 200 while waiting, got {status} with \
             {described}"
        );
        if let Some(shard_id) = described["StreamDescription"]["Shards"][0]["ShardId"].as_str() {
            return shard_id.to_string();
        }
        last = described;
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case:?}: {stream_arn} never served a shard within {ACTIVE_DEADLINE:?}, last {last}")
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// The emulator this suite drives: this service, DynamoDB Streams, IAM and STS over ONE
/// engine — the four the rule spans.
fn authorizing_streams_emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Unsigned requests: the `Authorization` header still names the Region and the access
    // key id, which is what each service reads the caller's identity from.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_dynamodbstreams_dynamodbstreams_20120810::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// Send one DynamoDB operation as the credential `access_key_id` names.
async fn dynamodb(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    target_as(
        router,
        access_key_id,
        &format!("DynamoDB_20120810.{operation}"),
        body,
    )
    .await
}

/// Send one DynamoDB STREAMS operation as that credential. Both services sign as
/// `dynamodb`, so the `X-Amz-Target` prefix is the whole discriminator.
async fn streams(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    target_as(
        router,
        access_key_id,
        &format!("DynamoDBStreams_20120810.{operation}"),
        body,
    )
    .await
}

/// Send one awsJson request to `target` as the credential `access_key_id` names.
async fn target_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    target: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", target)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/dynamodb/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

