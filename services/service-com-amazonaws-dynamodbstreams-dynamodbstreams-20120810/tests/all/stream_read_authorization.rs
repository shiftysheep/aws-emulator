// SPDX-License-Identifier: CC0-1.0

//! Every DynamoDB Streams read is AUTHORIZED before it answers.
//!
//! The rule this suite pins: a read of this service is decided, for
//! `dynamodb:<OperationName>` on the resource the request addresses, against the
//! identity-based policies in force on the principal its access key id speaks for AND the
//! resource-based policy the addressed stream carries. An explicit `Deny` in either
//! refuses it whatever any grant says; otherwise it needs an `Allow` about it in one of
//! them — either suffices, because "the resource-based policy and the identity-based
//! policy are evaluated together, and access is granted if either allows it" — and with
//! neither it is refused with IAM's implicit deny and reports nothing about the stream.
//! Each action is granted on its own, so a document admitting the sibling reads of a
//! stream without admitting one of them does not authorize that one. The refusal is
//! `AccessDeniedException` with HTTP 400 — the status the service framework behind this
//! API answers an authorization refusal with — worded from the request: the principal, the
//! action and the resource it addressed.
//!
//! The rule is asserted over a SET of inputs rather than one recorded example: the rows
//! below vary which half grants, which actions each half names, and whether either states
//! an explicit deny, and every row is checked over all four operations of this service —
//! the one that enumerates streams included, which addresses no single stream and so is
//! decided on the identity-based documents alone.
//!
//! The stream's own document arrives the way the real one does: DynamoDB's
//! `PutResourcePolicy`, whose resource "can be a table or stream", publishes it into this
//! service's registry through `publish_stream_resource_policy`. The suite calls that same
//! seam, which is also how the stream itself and its records get in (`register_stream` /
//! `append_record`), so nothing here is asserted about state a client cannot reach.
//!
//! Every call is driven over the wire (`POST /` + `X-Amz-Target:
//! DynamoDBStreams_20120810.<Op>`) through a router carrying this service, IAM and STS on
//! one engine, so the roles the documents name are IAM's own records and the sessions that
//! sign are STS's own mints.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use service_com_amazonaws_dynamodbstreams_dynamodbstreams_20120810 as streams;
use smithy_server_runtime::MultiServiceRouter;
use streams::ops::types::{AttributeValue, KeySchemaElement};
use streams::state::{
    AttributeMap, ComAmazonawsDynamodbstreamsDynamodbstreams20120810State as StreamsState,
    OperationType, RecordAppend, StreamRegistration, StreamViewType,
};

const REGION: &str = "us-east-1";

/// The account every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The session name every role session below is minted under.
const SESSION: &str = "stream-reader";

/// The policy language version the documents below are written in.
const POLICY_VERSION: &str = "2012-10-17";

/// The four reads of this service, each with the IAM action it performs — the actions a
/// stream's resource-based policy may name, and the ones an identity policy grants a
/// consumer (`smithy_query(query="digest")` lists the four operations; the action namespace
/// is this service's `arnNamespace`, `dynamodb`).
const READS: [&str; 4] = [
    "DescribeStream",
    "GetShardIterator",
    "GetRecords",
    "ListStreams",
];

/// What a row expects of one read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The policies in force admit the action, so the call is served.
    Served,
    /// Nothing grants the action: IAM's implicit deny.
    NoGrant,
    /// An identity-based document states an explicit `Deny` about it.
    IdentityDeny,
    /// The stream's own document states an explicit `Deny` about it.
    ResourceDeny,
}

impl Outcome {
    /// The clause the refusal closes with, or `None` for a call that is served.
    fn reason(self, action: &str) -> Option<String> {
        match self {
            Self::Served => None,
            Self::NoGrant => Some(format!(
                "because no identity-based policy allows the {action} action"
            )),
            Self::IdentityDeny => {
                Some("with an explicit deny in an identity-based policy".to_string())
            }
            Self::ResourceDeny => {
                Some("with an explicit deny in a resource-based policy".to_string())
            }
        }
    }
}

/// One row of the table: what the two documents in force say, and what each read then
/// answers.
struct Row {
    case: &'static str,
    /// The statements of the role's inline identity policy, or `None` for a role carrying
    /// none at all.
    identity: Option<serde_json::Value>,
    /// The statements of the stream's own resource policy, or `None` for a stream carrying
    /// none.
    resource: Option<serde_json::Value>,
    /// What each of [`READS`] answers, in that order.
    expected: [Outcome; 4],
}

/// Every action of this service, as a policy element names them.
fn every_read_action() -> serde_json::Value {
    serde_json::Value::Array(
        READS
            .iter()
            .map(|operation| serde_json::Value::String(format!("dynamodb:{operation}")))
            .collect(),
    )
}

/// The rows: the policy shapes a consumer is deployed with, and the shapes that refuse it.
fn rows(role_arn: &str, stream_arn: &str, namespace: &str) -> Vec<Row> {
    use Outcome::{IdentityDeny, NoGrant, ResourceDeny, Served};
    vec![
        Row {
            case: "a role nothing grants the stream to",
            identity: None,
            resource: None,
            expected: [NoGrant, NoGrant, NoGrant, NoGrant],
        },
        Row {
            case: "an identity policy alone",
            identity: Some(serde_json::json!([{
                "Effect": "Allow",
                "Action": every_read_action(),
                "Resource": [stream_arn, namespace],
            }])),
            resource: None,
            expected: [Served, Served, Served, Served],
        },
        Row {
            case: "a stream resource policy alone",
            identity: None,
            resource: Some(serde_json::json!([{
                "Effect": "Allow",
                "Principal": {"AWS": role_arn},
                "Action": every_read_action(),
                "Resource": stream_arn,
            }])),
            // A resource-based policy grants the actions ON the stream it is attached to;
            // the enumeration of the account's streams addresses no stream, so no such
            // document is in force for it and it still needs an identity-based grant.
            expected: [Served, Served, Served, NoGrant],
        },
        Row {
            case: "a stream resource policy that omits the record read",
            identity: None,
            resource: Some(serde_json::json!([{
                "Effect": "Allow",
                "Principal": {"AWS": role_arn},
                "Action": ["dynamodb:DescribeStream", "dynamodb:GetShardIterator"],
                "Resource": stream_arn,
            }])),
            expected: [Served, Served, NoGrant, NoGrant],
        },
        Row {
            case: "a stream resource policy naming another principal",
            identity: None,
            resource: Some(serde_json::json!([{
                "Effect": "Allow",
                "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:role/somebody-else")},
                "Action": every_read_action(),
                "Resource": stream_arn,
            }])),
            expected: [NoGrant, NoGrant, NoGrant, NoGrant],
        },
        Row {
            case: "a stream resource policy that denies what the identity policy allows",
            identity: Some(serde_json::json!([{
                "Effect": "Allow",
                "Action": every_read_action(),
                "Resource": [stream_arn, namespace],
            }])),
            resource: Some(serde_json::json!([{
                "Effect": "Deny",
                "Principal": {"AWS": role_arn},
                "Action": "dynamodb:GetRecords",
                "Resource": stream_arn,
            }])),
            expected: [Served, Served, ResourceDeny, Served],
        },
        Row {
            case: "an identity policy that denies what the stream policy allows",
            identity: Some(serde_json::json!([{
                "Effect": "Deny",
                "Action": "dynamodb:GetRecords",
                "Resource": stream_arn,
            }])),
            resource: Some(serde_json::json!([{
                "Effect": "Allow",
                "Principal": {"AWS": role_arn},
                "Action": every_read_action(),
                "Resource": stream_arn,
            }])),
            expected: [Served, Served, IdentityDeny, NoGrant],
        },
        Row {
            case: "a grant scoped to another stream",
            identity: Some(serde_json::json!([{
                "Effect": "Allow",
                "Action": every_read_action(),
                "Resource": format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/Elsewhere/stream/*"),
            }])),
            resource: None,
            expected: [NoGrant, NoGrant, NoGrant, NoGrant],
        },
    ]
}

#[tokio::test]
async fn the_policies_in_force_decide_every_stream_read() {
    // The rows are written over the identifiers this emulator mints per row, so the table
    // is built once per row; this is how many rows there are.
    let row_count = rows("", "", "").len();
    for index in 0..row_count {
        // Each row gets its own emulator, so the role it creates and the document its
        // stream carries decide that row and nothing else.
        let (engine, router) = build();
        let table = format!("Reads{index}");
        let stream_arn = registered_stream(&engine, &table);
        let namespace = format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/*/stream/*");
        let role = format!("stream-reader-{index}");
        let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{role}");
        // The row's documents, written over the identifiers this emulator just minted.
        let row = rows(&role_arn, &stream_arn, &namespace)
            .into_iter()
            .nth(index)
            .expect("the table is built with the same rows every time");

        if let Some(statements) = &row.resource {
            publish_resource_policy(&engine, &stream_arn, Some(&document(statements)));
        }
        let session = session_of(&router, row.case, &role, row.identity.as_ref()).await;

        // The positions the record reads address, minted by the ACCOUNT's own credential,
        // which the policies in force never refuse: the row is about what the ROLE may do
        // with them.
        let shard_id = only_shard_id(&router, &stream_arn).await;
        let iterator = trim_horizon_iterator(&router, &stream_arn, &shard_id).await;

        for (operation, outcome) in READS.iter().zip(row.expected) {
            let action = format!("dynamodb:{operation}");
            let resource = if *operation == "ListStreams" {
                namespace.clone()
            } else {
                stream_arn.clone()
            };
            let body = match *operation {
                "DescribeStream" => serde_json::json!({"StreamArn": stream_arn}),
                "GetShardIterator" => serde_json::json!({
                    "StreamArn": stream_arn,
                    "ShardId": shard_id,
                    "ShardIteratorType": "TRIM_HORIZON",
                }),
                "GetRecords" => serde_json::json!({"ShardIterator": iterator}),
                _ => serde_json::json!({}),
            };
            let (status, answered) = call_as(&router, &session, operation, body).await;
            let Some(reason) = outcome.reason(&action) else {
                assert_eq!(
                    status, 200,
                    "case {:?} / {operation}: the policies in force admit {action}, so the \
                     call is served, got {status} with {answered}",
                    row.case
                );
                continue;
            };
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "AccessDeniedException"),
                "case {:?} / {operation}: expected the denial of {action}, got {status} \
                 with {answered}",
                row.case
            );
            assert_eq!(
                message(&answered),
                format!(
                    "User: arn:aws:sts::{ACCOUNT}:assumed-role/{role}/{SESSION} is not \
                     authorized to perform: {action} on resource: {resource} {reason}"
                ),
                "case {:?} / {operation}: the refusal names the principal, the action and \
                 the resource, got {answered}",
                row.case
            );
        }
    }
}

#[tokio::test]
async fn a_refused_read_reports_nothing_about_the_stream() {
    let (engine, router) = build();
    let stream_arn = registered_stream(&engine, "Hidden");
    let shard_id = only_shard_id(&router, &stream_arn).await;
    let iterator = trim_horizon_iterator(&router, &stream_arn, &shard_id).await;
    let session = session_of(&router, "a refused read", "no-grant", None).await;

    // The change records themselves: the content the grant exists to scope.
    let (status, answered) =
        call_as(&router, &session, "GetRecords", serde_json::json!({"ShardIterator": iterator})).await;
    assert_eq!(
        status, 400,
        "case a refused GetRecords: expected the denial, got {status} with {answered}"
    );
    assert!(
        answered.get("Records").is_none() && answered.get("NextShardIterator").is_none(),
        "case a refused GetRecords: no record and no next position may be reported, got \
         {answered}"
    );

    let (status, answered) = call_as(
        &router,
        &session,
        "DescribeStream",
        serde_json::json!({"StreamArn": stream_arn}),
    )
    .await;
    assert_eq!(
        status, 400,
        "case a refused DescribeStream: expected the denial, got {status} with {answered}"
    );
    assert!(
        answered.get("StreamDescription").is_none(),
        "case a refused DescribeStream: no description may be reported, got {answered}"
    );

    // ... and a stream that is not there is refused the same way, because the decision is
    // taken ahead of the lookup: an unauthorized caller learns nothing about which streams
    // exist.
    let absent = format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/Absent/stream/2026-01-01T00:00:00.000");
    let (status, answered) = call_as(
        &router,
        &session,
        "DescribeStream",
        serde_json::json!({"StreamArn": absent}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "AccessDeniedException"),
        "case a refused DescribeStream of an absent stream: expected the denial rather than \
         a not-found, got {status} with {answered}"
    );
}

#[tokio::test]
async fn removing_the_stream_policy_stops_the_reads_it_granted() {
    let (engine, router) = build();
    let stream_arn = registered_stream(&engine, "Revoked");
    let role = "revoked-reader";
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/{role}");
    publish_resource_policy(
        &engine,
        &stream_arn,
        Some(&document(&serde_json::json!([{
            "Effect": "Allow",
            "Principal": {"AWS": role_arn},
            "Action": "dynamodb:DescribeStream",
            "Resource": stream_arn,
        }]))),
    );
    let session = session_of(&router, "a revoked grant", role, None).await;

    let (status, answered) = call_as(
        &router,
        &session,
        "DescribeStream",
        serde_json::json!({"StreamArn": stream_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case a revoked grant: the attached policy serves the read, got {status} with \
         {answered}"
    );

    // The removal DynamoDB's `DeleteResourcePolicy` publishes.
    publish_resource_policy(&engine, &stream_arn, None);

    let (status, answered) = call_as(
        &router,
        &session,
        "DescribeStream",
        serde_json::json!({"StreamArn": stream_arn}),
    )
    .await;
    assert_eq!(
        (status, error_code(&answered).as_str()),
        (400, "AccessDeniedException"),
        "case a revoked grant: the removed policy grants nothing, got {status} with \
         {answered}"
    );
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

/// The emulator these rows drive: this service, IAM and STS over ONE engine.
fn build() -> (Arc<engine::InMemoryEngine>, MultiServiceRouter) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Unsigned requests: the `Authorization` header still names the Region and the access
    // key id, which is what the service reads the caller's identity from.
    router.set_request_authentication(false);
    router.register_service(streams::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (engine, router)
}

/// Send one DynamoDB Streams operation as the credential `access_key_id` names.
async fn call_as(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: serde_json::Value,
) -> (u16, serde_json::Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("http://localhost/")
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("DynamoDBStreams_20120810.{operation}"),
        )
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
    let parsed = serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null);
    (status, parsed)
}

/// The access key id the ACCOUNT's own published credential presents: a key no store holds,
/// which is the position AWS account root credentials are in.
const ACCOUNT_CREDENTIAL: &str = "AKIDTEST";

/// Post one awsQuery form body to `signing_name` as the account's own credential.
async fn query(router: &MultiServiceRouter, signing_name: &str, body: String) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("http://localhost/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_CREDENTIAL}/20260101/{REGION}/\
                 {signing_name}/aws4_request, SignedHeaders=host, Signature=0000"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Percent-encode one `application/x-www-form-urlencoded` component through the maintained
/// encoder rather than by hand.
fn form_encode(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// The text of the first `<name>…</name>` element of an XML body.
fn element(case: &str, body: &str, name: &str) -> String {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let (_, rest) = body
        .split_once(&open)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry <{name}>, got {body}"));
    let (text, _) = rest
        .split_once(&close)
        .unwrap_or_else(|| panic!("case {case:?}: <{name}> must be closed, got {body}"));
    text.to_string()
}

/// A trust policy letting the account assume the role.
fn trust_policy() -> String {
    document(&serde_json::json!([{
        "Effect": "Allow",
        "Principal": {"AWS": format!("arn:aws:iam::{ACCOUNT}:root")},
        "Action": "sts:AssumeRole",
    }]))
}

/// One statement list, as a policy document.
fn document(statements: &serde_json::Value) -> String {
    serde_json::json!({"Version": POLICY_VERSION, "Statement": statements}).to_string()
}

/// Create one IAM role carrying `statements` as its inline policy (when it carries any) and
/// answer the access key id of a session of it — the credential a consumer's calls are
/// signed with, exactly as an execution role is reached.
async fn session_of(
    router: &MultiServiceRouter,
    case: &str,
    role: &str,
    statements: Option<&serde_json::Value>,
) -> String {
    let (status, body) = query(
        router,
        "iam",
        format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={}&AssumeRolePolicyDocument={}",
            form_encode(role),
            form_encode(&trust_policy())
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole({role}) must answer 200, got {status} with {body}"
    );
    let role_arn = element(case, &body, "Arn");
    if let Some(statements) = statements {
        let (status, body) = query(
            router,
            "iam",
            format!(
                "Action=PutRolePolicy&Version=2010-05-08&RoleName={}&PolicyName=reads&\
                 PolicyDocument={}",
                form_encode(role),
                form_encode(&document(statements))
            ),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutRolePolicy({role}) must answer 200, got {status} with {body}"
        );
    }
    let (status, body) = query(
        router,
        "sts",
        format!(
            "Action=AssumeRole&Version=2011-06-15&RoleArn={}&RoleSessionName={SESSION}",
            form_encode(&role_arn)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: AssumeRole({role_arn}) must answer 200, got {status} with {body}"
    );
    element(case, &body, "AccessKeyId")
}

/// The error code of a refusal, as the awsJson envelope carries it.
fn error_code(body: &serde_json::Value) -> String {
    body["__type"]
        .as_str()
        .unwrap_or("<no __type>")
        .rsplit('#')
        .next()
        .unwrap_or("<no __type>")
        .to_string()
}

/// The message of a refusal, whichever casing the envelope carries it under.
fn message(body: &serde_json::Value) -> String {
    body.get("Message")
        .or_else(|| body.get("message"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// Register a stream for `table` with one change already published to it, far enough in the
/// past that its asynchronous enable is already due — so nothing here waits on the clock.
fn registered_stream(engine: &engine::InMemoryEngine, table: &str) -> String {
    let registered_at = seconds_ago(30);
    let stream_arn = engine
        .state::<StreamsState>()
        .lock()
        .register_stream(
            &StreamRegistration {
                table_name: table.to_string(),
                stream_view_type: StreamViewType::NewImage,
                key_schema: vec![KeySchemaElement {
                    attribute_name: "Id".to_string(),
                    key_type: "HASH".to_string(),
                }],
                region: REGION.to_string(),
            },
            registered_at,
        )
        .expect("the registry accepts the registration");
    engine
        .state::<StreamsState>()
        .lock()
        .append_record(
            &stream_arn,
            &RecordAppend {
                event_name: OperationType::Insert,
                keys: keys_of("k0"),
                new_image: Some(keys_of("k0")),
                old_image: None,
            },
            seconds_ago(20),
        )
        .expect("the stream is registered and has an open shard");
    stream_arn
}

/// Publish the document DynamoDB's `PutResourcePolicy` attaches to a stream, or its removal.
fn publish_resource_policy(
    engine: &engine::InMemoryEngine,
    stream_arn: &str,
    document: Option<&str>,
) {
    assert!(
        engine
            .state::<StreamsState>()
            .lock()
            .publish_stream_resource_policy(stream_arn, document),
        "case publishing a stream policy: the stream {stream_arn} must be registered"
    );
}

fn keys_of(id: &str) -> AttributeMap {
    HashMap::from([("Id".to_string(), AttributeValue::S(id.to_string()))])
}

/// A whole-second instant `seconds` before now.
fn seconds_ago(seconds: u64) -> SystemTime {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the Unix epoch")
        .as_secs();
    UNIX_EPOCH + Duration::from_secs(now - seconds)
}

/// The single shard of the stream, read back over the wire as the account's own credential.
async fn only_shard_id(router: &MultiServiceRouter, stream_arn: &str) -> String {
    let (status, body) = call_as(
        router,
        ACCOUNT_CREDENTIAL,
        "DescribeStream",
        serde_json::json!({"StreamArn": stream_arn}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case reading the shard: DescribeStream answered {status}: {body}"
    );
    body["StreamDescription"]["Shards"][0]["ShardId"]
        .as_str()
        .unwrap_or_else(|| panic!("case reading the shard: no ShardId in {body}"))
        .to_string()
}

/// A shard iterator at the trim horizon, minted as the account's own credential.
async fn trim_horizon_iterator(
    router: &MultiServiceRouter,
    stream_arn: &str,
    shard_id: &str,
) -> String {
    let (status, body) = call_as(
        router,
        ACCOUNT_CREDENTIAL,
        "GetShardIterator",
        serde_json::json!({
            "StreamArn": stream_arn,
            "ShardId": shard_id,
            "ShardIteratorType": "TRIM_HORIZON",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case minting an iterator: GetShardIterator answered {status}: {body}"
    );
    body["ShardIterator"]
        .as_str()
        .unwrap_or_else(|| panic!("case minting an iterator: no ShardIterator in {body}"))
        .to_string()
}
