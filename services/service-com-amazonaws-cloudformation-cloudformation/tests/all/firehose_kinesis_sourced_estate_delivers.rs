// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation-deployed `KinesisStreamAsSource` estate RETRIEVES its source's records and
//! writes them to the Amazon S3 location the same template declared.
//!
//! RULE under test: **a `KinesisStreamAsSource` Firehose stream a stack provisions is the stream
//! that service's own `CreateDeliveryStream` makes, so it settles into the status that create
//! documents and then pulls from the Kinesis data stream its `KinesisStreamSourceConfiguration`
//! names under the role that configuration names — delivering the retrieved records under the
//! destination's declared prefix where the permissions in force on that role allow the
//! retrieval, and delivering nothing while reporting the refused call through the destination's
//! own `CloudWatchLoggingOptions` where they withhold it, with a grant stated in place on the
//! same role restoring the retrieval on the same stream.** `CreateDeliveryStream` "is an
//! asynchronous operation that immediately returns. The initial status of the Firehose stream is
//! CREATING. After the Firehose stream is created, its status is ACTIVE and it now accepts data",
//! so a stack carrying such a stream settles `CREATE_COMPLETE` once the stream is `ACTIVE`;
//! `KinesisStreamSourceConfiguration` is "the stream and role Amazon Resource Names (ARNs) for a
//! Kinesis data stream used as the source for a Firehose stream", so WHICH stream is read and
//! UNDER WHOSE permissions are both that configuration's; and the permissions a retrieval is
//! judged by are the ones in force when it is made, so a grant added while the stream exists
//! changes what that same stream retrieves with nothing recreated.
//!
//! Only a suite spanning several services can ask this: CloudFormation deploys the estate, Amazon
//! Kinesis Data Streams holds the source and its records, IAM holds the two roles and decides
//! each retrieval, Amazon Data Firehose retrieves and delivers, Amazon S3 holds the destination
//! objects and Amazon CloudWatch Logs holds the report — mounted on ONE engine exactly as
//! `core/router/src/lib.rs` mounts them, the way the sibling suite
//! `firehose_delivery_stream_deployed_by_a_stack` mounts the `DirectPut` half of the same
//! hand-off.
//!
//! The rows differ along what the rule generalises over: the Region the caller addresses (the
//! emulator's default and the Region of the reported deployment) and the member a stream declares
//! its Amazon S3 destination under (the deprecated `S3DestinationConfiguration` and the current
//! `ExtendedS3DestinationConfiguration`). Inside each row the two streams of one estate differ
//! along the grant their source role carries — one allowing every call the retrieval is made of,
//! its sibling identical but for `kinesis:GetRecords` — so both halves of the rule are read over
//! ONE source stream.
//!
//! Nothing here sleeps a span out or reads the wall clock: every wait polls for the CONDITION it
//! waits on under a generous deadline, and the destination that must hold nothing is re-read at
//! every one of those readings rather than judged once.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call_in, firehose, member, reported_failures, settled_stack, xml_text, xml_texts,
    AMBIENT_ACCESS_KEY_ID, REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{acknowledging_iam, iam, kinesis_in, output_value};
use crate::stack_resource_provisioning::s3_in;

/// The `DeliveryStreamStatus` a created stream settles in: "After the Firehose stream is
/// created, its status is ACTIVE and it now accepts data" (`CreateDeliveryStream`).
const ACTIVE: &str = "ACTIVE";

/// The `DeliveryStreamType` whose records come from a Kinesis data stream:
/// "`KinesisStreamAsSource`: The Firehose stream uses a Kinesis data stream as a source"
/// (`CreateDeliveryStreamInput$DeliveryStreamType`).
const KINESIS_STREAM_AS_SOURCE: &str = "KinesisStreamAsSource";

/// The `errorCode` a retrieval the stream's source role may not make is reported under, in the
/// `<source service>.<condition>` form Firehose publishes its delivery-error records in.
const KINESIS_ACCESS_DENIED: &str = "Kinesis.AccessDenied";

/// The inline policy name both roles of an estate carry, and the name the grant stated in place
/// later re-states — the same name, so the restore rewrites the policy in force rather than
/// adding a second one beside it.
const POLICY_NAME: &str = "FirehoseAccess";

/// The key prefix each estate's permitted stream delivers under, and the one its denied sibling
/// would. Firehose expands a prefix with the `YYYY/MM/DD/HH/` segments of the delivery, so what
/// a client reads back under one is a key BENEATH it.
const PERMITTED_PREFIX: &str = "good/";
/// See [`PERMITTED_PREFIX`].
const DENIED_PREFIX: &str = "bad/";

/// Amazon CloudWatch Logs' `X-Amz-Target` prefix, from its model's service shape
/// (`Logs_20140328`), and the signing name its credential scope carries (`logs`).
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// How many readings the destination that must hold NOTHING is re-read over once its permitted
/// sibling has delivered — spent re-reading it rather than sleeping once, so what the assertion
/// judges is the latest reading.
const SILENT_READINGS: usize = 10;

/// The Kinesis Data Streams calls a retrieval from a source is made of, as an estate's permitted
/// role states them. The set is the one read-only access to a data stream is stated with (the
/// `KinesisStreamReadPolicy` of
/// `service_com_amazonaws_cloudformation_cloudformation::state::sam::policy_templates`), which is
/// also what a client's own consumer of a stream needs.
const SOURCE_READ_ACTIONS: &[&str] = &[
    "kinesis:DescribeStream",
    "kinesis:DescribeStreamSummary",
    "kinesis:GetShardIterator",
    "kinesis:ListShards",
    "kinesis:GetRecords",
];

/// The ONE call the denied role withholds, which is the only difference between the two roles of
/// an estate.
const WITHHELD_ACTION: &str = "kinesis:GetRecords";

/// One deployed estate.
struct Row {
    case: &'static str,
    /// The Region the caller addresses, which is the Region the stack deploys in.
    region: &'static str,
    /// The stack this row deploys; every other name it uses is derived from it.
    stack: &'static str,
    /// The `CreateDeliveryStream` member each stream declares its Amazon S3 destination under.
    destination_member: &'static str,
}

/// The estates the rule is read over.
const ROWS: &[Row] = &[
    Row {
        case: "the default Region, the deprecated S3DestinationConfiguration member",
        region: REGION,
        stack: "kds-fh-default",
        destination_member: "S3DestinationConfiguration",
    },
    Row {
        case: "another Region, the ExtendedS3DestinationConfiguration member",
        region: "us-west-2",
        stack: "kds-fh-us-west-2",
        destination_member: "ExtendedS3DestinationConfiguration",
    },
];

/// The sink bucket a row's template declares.
fn bucket_of(row: &Row) -> String {
    format!("{}-sink", row.stack)
}

/// The Kinesis data stream a row's template declares, which both of its Firehose streams read.
fn source_of(row: &Row) -> String {
    format!("{}-source", row.stack)
}

/// The log group a row's template declares, which both destinations report through.
fn log_group_of(row: &Row) -> String {
    format!("/aws/kinesisfirehose/{}", row.stack)
}

/// The role a row's template declares for the stream named by `suffix`.
fn role_of(row: &Row, suffix: &str) -> String {
    format!("{}-{suffix}-role", row.stack)
}

/// The Firehose stream a row's template declares under `suffix`.
fn stream_of(row: &Row, suffix: &str) -> String {
    format!("{}-{suffix}", row.stack)
}

/// The record marker a row puts through its source under `kind`, which the delivered object has
/// to carry.
fn marker_of(row: &Row, kind: &str) -> String {
    format!("{kind}-{}", row.stack)
}

/// The record one `PutRecord` writes to a row's source stream.
fn record_of(row: &Row, kind: &str) -> String {
    format!("{{\"marker\":\"{}\"}}\n", marker_of(row, kind))
}

/// [`SOURCE_READ_ACTIONS`] less the one call the denied role withholds.
fn source_read_actions_without_the_withheld_one() -> Vec<&'static str> {
    SOURCE_READ_ACTIONS
        .iter()
        .copied()
        .filter(|action| *action != WITHHELD_ACTION)
        .collect()
}

/// The policy document an estate's role carries: the Kinesis calls `actions` states on the
/// template's own source stream, the Amazon S3 write set on its own bucket and
/// `logs:PutLogEvents` on the group both destinations report through.
fn policy_document(actions: &[&str]) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": actions,
                "Resource": { "Fn::GetAtt": ["Source", "Arn"] },
            },
            {
                "Effect": "Allow",
                "Action": ["s3:AbortMultipartUpload", "s3:GetBucketLocation", "s3:GetObject",
                           "s3:ListBucket", "s3:ListBucketMultipartUploads", "s3:PutObject"],
                "Resource": [
                    { "Fn::GetAtt": ["Sink", "Arn"] },
                    { "Fn::Join": ["", [{ "Fn::GetAtt": ["Sink", "Arn"] }, "/*"]] },
                ],
            },
            {
                "Effect": "Allow",
                "Action": ["logs:PutLogEvents"],
                "Resource": { "Fn::GetAtt": ["LogGroup", "Arn"] },
            },
        ],
    })
}

/// One `AWS::IAM::Role` of an estate: named, trusting `firehose.amazonaws.com` and carrying
/// `actions` as its one inline policy.
fn role_resource(name: &str, actions: &[&str]) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "RoleName": name,
            "AssumeRolePolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "firehose.amazonaws.com" },
                    "Action": "sts:AssumeRole",
                }],
            },
            "Policies": [{
                "PolicyName": POLICY_NAME,
                "PolicyDocument": policy_document(actions),
            }],
        },
    })
}

/// One `AWS::KinesisFirehose::DeliveryStream` of an estate: a `KinesisStreamAsSource` stream
/// reading the template's own source under `role`, delivering under `prefix` into the template's
/// own bucket and reporting through the log stream of the same name in its own log group.
fn delivery_stream_resource(row: &Row, name: &str, role: &str, prefix: &str) -> Value {
    json!({
        "Type": "AWS::KinesisFirehose::DeliveryStream",
        "Properties": {
            "DeliveryStreamName": name,
            "DeliveryStreamType": KINESIS_STREAM_AS_SOURCE,
            "KinesisStreamSourceConfiguration": {
                "KinesisStreamARN": { "Fn::GetAtt": ["Source", "Arn"] },
                "RoleARN": { "Fn::GetAtt": [role, "Arn"] },
            },
            row.destination_member: {
                "BucketARN": { "Fn::GetAtt": ["Sink", "Arn"] },
                "RoleARN": { "Fn::GetAtt": [role, "Arn"] },
                "Prefix": prefix,
                // The smallest buffer the hints admit, which is what a pipeline wanting its
                // records promptly declares: `BufferingHints$IntervalInSeconds` admits 0 and
                // `BufferingHints$SizeInMBs` admits 1.
                "BufferingHints": { "IntervalInSeconds": 0, "SizeInMBs": 1 },
                "CloudWatchLoggingOptions": {
                    "Enabled": true,
                    "LogGroupName": { "Ref": "LogGroup" },
                    "LogStreamName": log_stream_of(prefix),
                },
            },
        },
    })
}

/// The log stream a destination delivering under `prefix` reports through.
fn log_stream_of(prefix: &str) -> &str {
    prefix.trim_end_matches('/')
}

/// The template a row deploys: the source stream, the sink bucket, the log group and its two log
/// streams, the two roles, and the two `KinesisStreamAsSource` streams reading one source under
/// them.
fn template(row: &Row) -> String {
    let log_stream = |name: &str| {
        json!({
            "Type": "AWS::Logs::LogStream",
            "Properties": {
                "LogGroupName": { "Ref": "LogGroup" },
                "LogStreamName": name,
            },
        })
    };
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Source": {
                "Type": "AWS::Kinesis::Stream",
                "Properties": { "Name": source_of(row), "ShardCount": 1 },
            },
            "Sink": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": bucket_of(row) },
            },
            "LogGroup": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": { "LogGroupName": log_group_of(row), "RetentionInDays": 1 },
            },
            "PermittedLogStream": log_stream(log_stream_of(PERMITTED_PREFIX)),
            "DeniedLogStream": log_stream(log_stream_of(DENIED_PREFIX)),
            "PermittedRole": role_resource(&role_of(row, "good"), SOURCE_READ_ACTIONS),
            "DeniedRole": role_resource(
                &role_of(row, "bad"),
                &source_read_actions_without_the_withheld_one(),
            ),
            "PermittedStream": delivery_stream_resource(
                row,
                &stream_of(row, "good"),
                "PermittedRole",
                PERMITTED_PREFIX,
            ),
            "DeniedStream": delivery_stream_resource(
                row,
                &stream_of(row, "bad"),
                "DeniedRole",
                DENIED_PREFIX,
            ),
        },
        "Outputs": {
            "SourceArn": { "Value": { "Fn::GetAtt": ["Source", "Arn"] } },
            "SinkName": { "Value": { "Ref": "Sink" } },
            "LogGroupName": { "Value": { "Ref": "LogGroup" } },
        },
    })
    .to_string()
}

/// CloudFormation and the five services the deployed estate's own flow spans, on ONE engine as
/// `core/router/src/lib.rs` mounts them.
///
/// The shared harness deliberately leaves Firehose out (`unprovisioned_resources.rs` pins what a
/// stack does when an owning service is not reachable), so this suite stands up its own router
/// exactly as `firehose_delivery_stream_deployed_by_a_stack.rs` does.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_firehose_firehose_20150804::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_kinesis_kinesis_20131202::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// One Amazon CloudWatch Logs request over that service's own wire, at `region`'s endpoint and
/// signed for that same Region.
async fn logs(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri(format!("https://logs.{region}.amazonaws.com/"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/logs/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(request.to_string()))
        .expect("a well-formed CloudWatch Logs request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let document: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    (status, document)
}

/// `prefix` as a query-string value, interpolated as written: a prefix that would have to be
/// encoded first fails loudly here rather than silently listing something else.
fn unencoded(prefix: &str) -> &str {
    assert!(
        prefix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.~/".contains(&byte)),
        "a prefix read through the query string must need no encoding, got {prefix:?}"
    );
    prefix
}

/// Every object key `bucket` holds under `prefix`, read through `ListObjectsV2`.
async fn keys_under(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    prefix: &str,
) -> Vec<String> {
    let answered = s3_in(
        router,
        region,
        AMBIENT_ACCESS_KEY_ID,
        "GET",
        &format!("/{bucket}?list-type=2&prefix={}", unencoded(prefix)),
        &[],
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "case {case:?}: listing {bucket} under {prefix:?} must answer 200, got {} {}",
        answered.status, answered.body
    );
    xml_texts(&answered.body, "Key")
}

/// The bodies of every object `bucket` holds under `prefix`, read through `GetObject`.
async fn bodies_under(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    prefix: &str,
) -> Vec<String> {
    let mut bodies = Vec::new();
    for key in keys_under(router, case, region, bucket, prefix).await {
        let answered = s3_in(
            router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "GET",
            &format!("/{bucket}/{key}"),
            &[],
        )
        .await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: reading {bucket}/{key} must answer 200, got {} {}",
            answered.status, answered.body
        );
        bodies.push(answered.body);
    }
    bodies
}

/// The messages `log_stream` of `log_group` holds, read through `GetLogEvents` from the head.
async fn log_messages(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    log_group: &str,
    log_stream: &str,
) -> Vec<String> {
    let (code, events) = logs(
        router,
        region,
        "GetLogEvents",
        &json!({
            "logGroupName": log_group,
            "logStreamName": log_stream,
            "startFromHead": true,
        }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: reading {log_group}/{log_stream} must answer 200, got {code} {events}"
    );
    events["events"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One Amazon Data Firehose call, required to have been answered.
async fn firehose_ok(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, document) = firehose(router, region, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} {document}"
    );
    document
}

/// Put one record on a row's source stream, which is where a `KinesisStreamAsSource` stream's
/// data arrives — no Firehose call is made for such a stream at all.
async fn put_to_the_source(router: &MultiServiceRouter, case: &str, row: &Row, kind: &str) {
    let (code, answered) = kinesis_in(
        router,
        row.region,
        "PutRecord",
        &json!({
            "StreamName": source_of(row),
            "Data": aws_smithy_types::base64::encode(record_of(row, kind).as_bytes()),
            "PartitionKey": format!("pk-{kind}"),
        }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: PutRecord on {} must answer 200, got {code} {answered}",
        source_of(row)
    );
}

/// The bodies `bucket` holds under `prefix` once one of them carries `wanted`, by looking again
/// until one does — the delivery is due at an INSTANT the owning service recorded, so what this
/// waits for is the object appearing.
async fn delivered_bodies(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    prefix: &str,
    wanted: &str,
) -> Vec<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let bodies = bodies_under(router, case, region, bucket, prefix).await;
        if bodies.iter().any(|body| body.contains(wanted)) {
            return bodies;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a record carrying {wanted:?} to be delivered into {bucket} \
             under {prefix:?}, got {bodies:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The messages the denied destination's log stream holds once one of them carries the refusal,
/// by looking again until one does — the report is written at the cadence the retrieval is
/// attempted at, so what this waits for is the event appearing.
async fn reported_refusal(
    router: &MultiServiceRouter,
    case: &str,
    row: &Row,
    log_group: &str,
) -> Vec<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let messages = log_messages(
            router,
            case,
            row.region,
            log_group,
            log_stream_of(DENIED_PREFIX),
        )
        .await;
        if messages
            .iter()
            .any(|message| message.contains(KINESIS_ACCESS_DENIED))
        {
            return messages;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {} to report {KINESIS_ACCESS_DENIED} in {log_group}, got \
             {messages:?}",
            stream_of(row, "bad")
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The policy the grant stated in place writes: the same statements the denied role carried, with
/// the one withheld call added back. Its resources are the DEPLOYED ones, taken from the stack's
/// own outputs rather than from an intrinsic, because this document is written straight to IAM.
fn restored_policy(source_arn: &str, bucket: &str, log_group: &str) -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": SOURCE_READ_ACTIONS,
                "Resource": source_arn,
            },
            {
                "Effect": "Allow",
                "Action": ["s3:AbortMultipartUpload", "s3:GetBucketLocation", "s3:GetObject",
                           "s3:ListBucket", "s3:ListBucketMultipartUploads", "s3:PutObject"],
                "Resource": [
                    format!("arn:aws:s3:::{bucket}"),
                    format!("arn:aws:s3:::{bucket}/*"),
                ],
            },
            {
                "Effect": "Allow",
                "Action": ["logs:PutLogEvents"],
                "Resource": format!("arn:aws:logs:*:*:log-group:{log_group}:*"),
            },
        ],
    })
}

#[tokio::test]
async fn a_stack_deployed_kinesis_sourced_estate_retrieves_delivers_and_reports() {
    let router = emulator();

    // Every stack is submitted before any of them is awaited, so the suite spends ONE
    // provisioning span rather than one per row.
    for row in ROWS {
        let case = row.case;
        let (code, created) = call_in(
            &router,
            row.region,
            "CreateStack",
            &acknowledging_iam(&[
                member("StackName", row.stack),
                member("TemplateBody", &template(row)),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
    }

    for row in ROWS {
        let case = row.case;
        let bucket = bucket_of(row);
        let log_group = log_group_of(row);
        let permitted = stream_of(row, "good");
        let denied = stream_of(row, "bad");

        // 1. The estate really deployed, in the Region its caller addressed, and published what
        //    its outputs name.
        let described = settled_stack(case, &router, row.region, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: the estate must reach CREATE_COMPLETE, got {described} because {:?}",
            reported_failures(&router, row.region, row.stack).await
        );
        assert_eq!(
            (
                output_value(&described, "SinkName"),
                output_value(&described, "LogGroupName")
            ),
            (Some(bucket.clone()), Some(log_group.clone())),
            "case {case:?}: expected the estate to publish its sink and its log group, got \
             {described}"
        );
        let source_arn = output_value(&described, "SourceArn").unwrap_or_default();

        // 2. Both streams settled into the status `CreateDeliveryStream` documents, each carrying
        //    the source the template declared.
        for stream in [permitted.as_str(), denied.as_str()] {
            let answered = firehose_ok(
                &router,
                case,
                row.region,
                "DescribeDeliveryStream",
                &json!({ "DeliveryStreamName": stream }),
            )
            .await;
            let description = &answered["DeliveryStreamDescription"];
            assert_eq!(
                (
                    description["DeliveryStreamStatus"].as_str(),
                    description["DeliveryStreamType"].as_str(),
                    description["Source"]["KinesisStreamSourceDescription"]["KinesisStreamARN"]
                        .as_str(),
                ),
                (
                    Some(ACTIVE),
                    Some(KINESIS_STREAM_AS_SOURCE),
                    Some(source_arn.as_str())
                ),
                "case {case:?}: expected {stream} to be an {ACTIVE} {KINESIS_STREAM_AS_SOURCE} \
                 stream reading {source_arn:?}, got {answered}"
            );
        }

        // 3. Two records reach the SOURCE — the only place such a stream's data arrives.
        put_to_the_source(&router, case, row, "good").await;
        put_to_the_source(&router, case, row, "bad").await;

        // 4. The permitted stream retrieves them and writes them under its declared prefix,
        //    beneath the time segments Firehose expands it with.
        let delivered = delivered_bodies(
            &router,
            case,
            row.region,
            &bucket,
            PERMITTED_PREFIX,
            &marker_of(row, "good"),
        )
        .await;
        for kind in ["good", "bad"] {
            let marker = marker_of(row, kind);
            assert!(
                delivered.iter().any(|body| body.contains(&marker)),
                "case {case:?}: expected the objects delivered by {permitted} under \
                 {PERMITTED_PREFIX:?} to carry {marker:?}, got {delivered:?}"
            );
        }
        for key in keys_under(&router, case, row.region, &bucket, PERMITTED_PREFIX).await {
            assert!(
                key.starts_with(PERMITTED_PREFIX) && key.len() > PERMITTED_PREFIX.len(),
                "case {case:?}: expected a delivered object BENEATH {PERMITTED_PREFIX:?}, got \
                 {key:?}"
            );
        }

        // 5. Its denied sibling retrieved nothing, and said so: one event under the fixed error
        //    code, naming that stream, in the log stream its destination's own options name.
        let messages = reported_refusal(&router, case, row, &log_group).await;
        let reported = messages
            .iter()
            .find(|message| message.contains(KINESIS_ACCESS_DENIED))
            .cloned()
            .unwrap_or_default();
        let document: Value = serde_json::from_str(&reported).unwrap_or(Value::Null);
        assert_eq!(
            document["errorCode"].as_str(),
            Some(KINESIS_ACCESS_DENIED),
            "case {case:?}: expected the report to carry the error code under errorCode, got \
             {reported:?}"
        );
        assert!(
            document["deliveryStreamARN"]
                .as_str()
                .is_some_and(|arn| arn.ends_with(&format!("/{denied}"))),
            "case {case:?}: expected the report to name {denied}, got {reported:?}"
        );
        assert!(
            document["message"]
                .as_str()
                .is_some_and(|message| message.contains(WITHHELD_ACTION)),
            "case {case:?}: expected the report to name the refused call {WITHHELD_ACTION}, got \
             {reported:?}"
        );
        for reading in 0..SILENT_READINGS {
            let bodies = bodies_under(&router, case, row.region, &bucket, DENIED_PREFIX).await;
            let marker = marker_of(row, "bad");
            assert!(
                bodies.iter().all(|body| !body.contains(&marker)),
                "case {case:?}: reading {reading}: expected {denied} to deliver nothing under \
                 {DENIED_PREFIX:?}, got {bodies:?}"
            );
            tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
        }

        // 6. The grant stated IN PLACE on that same role — same role name, same policy name,
        //    nothing recreated — restores the retrieval on that same stream.
        let (code, body) = iam(
            &router,
            "PutRolePolicy",
            &[
                ("RoleName", &role_of(row, "bad")),
                ("PolicyName", POLICY_NAME),
                (
                    "PolicyDocument",
                    &restored_policy(&source_arn, &bucket, &log_group).to_string(),
                ),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: PutRolePolicy must answer 200, got {code} {body}"
        );
        put_to_the_source(&router, case, row, "restored").await;
        let marker = marker_of(row, "restored");
        let restored = delivered_bodies(
            &router,
            case,
            row.region,
            &bucket,
            DENIED_PREFIX,
            &marker,
        )
        .await;
        assert!(
            restored.iter().any(|body| body.contains(&marker)),
            "case {case:?}: expected the restored grant to deliver {marker:?} under \
             {DENIED_PREFIX:?} on {denied}, got {restored:?}"
        );
    }
}
