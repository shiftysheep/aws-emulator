// SPDX-License-Identifier: CC0-1.0

//! An `UpdateStack` that states nothing but a deployed Firehose stream's Amazon S3 destination
//! prefix differently, on an estate deployed in the REGION its caller addressed.
//!
//! RULE under test: **a deployment reaches the service that OWNS each declared resource at the
//! endpoint of the Region the stack is deployed in, signed for that same Region — for the
//! CHANGES a revised declaration makes as much as for the creates — so an estate declared from
//! any Region's endpoint is created there, and a declaration that states one destination member
//! differently is applied IN PLACE to the stream the stack already has: the stream keeps the name
//! that is the resource's physical id, keeps its ARN and the source it reads, reports the declared
//! configuration under a new `VersionId` ("Each time the destination is updated for a Firehose
//! stream, the version ID is changed" — `DeliveryStreamDescription$VersionId`), and the records
//! that follow land under the prefix now in force, in that same Region's bucket, while the
//! superseded prefix keeps exactly what it already held.**
//!
//! An AWS client resolves its endpoint from the Region of its credential scope, so the endpoint a
//! resource provider addresses and the scope it signs for are one Region and never two. Amazon S3
//! holds a request's scope against the endpoint it reached and answers one naming another Region
//! for its authorization header instead of serving it, so a provider signing for a fixed Region
//! while the stack belongs to another fails its resource and rolls the whole estate back — the
//! reported case deployed exactly this estate outside the default Region and never got as far as
//! the update at all, the sink bucket having failed its create.
//!
//! The rows differ along what the rule generalises over: the Region the caller addresses (the
//! emulator's default, where endpoint and scope agree whether or not the rule holds; the Region of
//! the reported deployment; and a Region of another geography), the member the destination is
//! declared under and the one Firehose reports it back under (the deprecated
//! `S3DestinationConfiguration`/`S3DestinationDescription` and the current extended pair), how many
//! members of the destination the revision moves (the key `Prefix` alone, the prefix and the
//! error-output prefix together) and where the stream's records come from (the Kinesis data stream
//! the template declares, a client's own `PutRecord` on a `DirectPut` stream).
//!
//! It carries the rows the retired cross-service suite
//! `core/router/tests/all/cloudformation_firehose_destination_prefix_update.rs` held, which read
//! the same revision in ONE Region, and adds the Region axis the reported case turns on. The
//! sibling suite `firehose_kinesis_sourced_estate_delivers` reads what a DEPLOYED estate of this
//! shape retrieves and delivers; this one reads what a CHANGED one does.
//!
//! Nothing here sleeps a span out or reads the wall clock: every wait polls for the CONDITION it
//! waits on under a generous deadline.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call_in, firehose, member, reported_failures, settled_stack, xml_text, xml_texts,
    AMBIENT_ACCESS_KEY_ID, REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{acknowledging_iam, kinesis_in, output_value};
use crate::stack_resource_provisioning::s3_in;

/// The `DeliveryStreamStatus` a created stream settles in and delivers data in: "After the
/// Firehose stream is created, its status is ACTIVE and it now accepts data"
/// (`CreateDeliveryStream`).
const ACTIVE: &str = "ACTIVE";

/// The `DeliveryStreamType` whose records come from a Kinesis data stream, and the one whose
/// records a provider application puts on the stream itself: "`DirectPut`: Provider applications
/// access the Firehose stream directly" (`CreateDeliveryStreamInput$DeliveryStreamType`).
const KINESIS_STREAM_AS_SOURCE: &str = "KinesisStreamAsSource";
/// See [`KINESIS_STREAM_AS_SOURCE`].
const DIRECT_PUT: &str = "DirectPut";

/// The template parameter every row's destination reads its prefix from — the ONE value a
/// revision of these stacks states differently.
const PREFIX_PARAMETER: &str = "S3Prefix";

/// The inline policy a row's delivery role carries.
const POLICY_NAME: &str = "FirehoseAccess";

/// The Kinesis Data Streams calls a retrieval from a source is made of, as the role a row
/// declares states them. The set is the one read-only access to a data stream is stated with (the
/// `KinesisStreamReadPolicy` of
/// `service_com_amazonaws_cloudformation_cloudformation::state::sam::policy_templates`).
const SOURCE_READ_ACTIONS: &[&str] = &[
    "kinesis:DescribeStream",
    "kinesis:DescribeStreamSummary",
    "kinesis:GetShardIterator",
    "kinesis:ListShards",
    "kinesis:GetRecords",
];

/// The Amazon S3 calls a delivery into the declared bucket is made of, as the same role states
/// them.
const DESTINATION_WRITE_ACTIONS: &[&str] = &[
    "s3:AbortMultipartUpload",
    "s3:GetBucketLocation",
    "s3:GetObject",
    "s3:ListBucket",
    "s3:ListBucketMultipartUploads",
    "s3:PutObject",
];

/// Where a row's records come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// The Kinesis data stream the template declares, which the Firehose stream names in its
    /// `KinesisStreamSourceConfiguration`.
    KinesisStream,
    /// The stream itself: a client's own `PutRecord` on a `DirectPut` stream.
    DirectPut,
}

/// One deployed estate whose destination prefix a revision moves.
struct Row {
    case: &'static str,
    /// The Region the caller addresses, which is the Region the stack deploys in.
    region: &'static str,
    /// The stack this row deploys; every other name it uses is derived from it.
    stack: &'static str,
    /// The `CreateDeliveryStream` member the destination is declared under.
    member: &'static str,
    /// The `DeliveryStreamDescription` member Firehose reports that destination under.
    description: &'static str,
    /// Whether the destination also declares an `ErrorOutputPrefix` derived from the same
    /// parameter, so the revision moves TWO members of it.
    error_prefix: bool,
    /// Where the row's records come from.
    source: Source,
    /// The prefix the create declares, and the one the revision declares. Disjoint, so an object
    /// under one is never under the other.
    before: &'static str,
    after: &'static str,
}

/// The estates the rule is read over.
const ROWS: &[Row] = &[
    Row {
        case: "the default Region, a source-fed stream whose plain destination moves",
        region: REGION,
        stack: "fh-prefix-default",
        member: "S3DestinationConfiguration",
        description: "S3DestinationDescription",
        error_prefix: false,
        source: Source::KinesisStream,
        before: "landing/",
        after: "second/",
    },
    Row {
        case: "the Region of the reported deployment, prefix and error prefix both moving",
        region: "us-west-2",
        stack: "fh-prefix-us-west-2",
        member: "ExtendedS3DestinationConfiguration",
        description: "ExtendedS3DestinationDescription",
        error_prefix: true,
        source: Source::KinesisStream,
        before: "raw/",
        after: "curated/nested/",
    },
    Row {
        case: "a Region of another geography, a direct-put stream's destination moving",
        region: "ap-northeast-1",
        stack: "fh-prefix-ap-northeast-1",
        member: "ExtendedS3DestinationConfiguration",
        description: "ExtendedS3DestinationDescription",
        error_prefix: false,
        source: Source::DirectPut,
        before: "direct/",
        after: "moved/",
    },
];

/// The sink bucket a row's template declares.
fn bucket_of(row: &Row) -> String {
    format!("{}-sink", row.stack)
}

/// The Kinesis data stream a row's template declares, which a source-fed row's Firehose stream
/// reads.
fn source_of(row: &Row) -> String {
    format!("{}-source", row.stack)
}

/// The delivery role a row's template declares.
fn role_of(row: &Row) -> String {
    format!("{}-role", row.stack)
}

/// The Firehose stream a row's template declares, which is the resource's physical id.
fn stream_of(row: &Row) -> String {
    format!("{}-stream", row.stack)
}

/// The `ErrorOutputPrefix` a row's destination carries beside `prefix`, where it declares one.
fn error_output_prefix_of(prefix: &str) -> String {
    format!("errors/{prefix}")
}

/// The marker a row puts under `kind`, which the delivered object carries.
fn marker_of(row: &Row, kind: &str) -> String {
    format!("{kind}-{}", row.stack)
}

/// The record one put writes for a row.
fn record_of(row: &Row, kind: &str) -> String {
    format!("{{\"marker\":\"{}\"}}\n", marker_of(row, kind))
}

/// The one `AWS::IAM::Role` a row declares: named, trusting `firehose.amazonaws.com`, and
/// carrying the retrieval's Kinesis calls on the template's own source and the delivery's Amazon
/// S3 calls on its own bucket.
fn role_resource(row: &Row) -> Value {
    json!({
        "Type": "AWS::IAM::Role",
        "Properties": {
            "RoleName": role_of(row),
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
                "PolicyDocument": {
                    "Version": "2012-10-17",
                    "Statement": [
                        {
                            "Effect": "Allow",
                            "Action": SOURCE_READ_ACTIONS,
                            "Resource": { "Fn::GetAtt": ["Source", "Arn"] },
                        },
                        {
                            "Effect": "Allow",
                            "Action": DESTINATION_WRITE_ACTIONS,
                            "Resource": [
                                { "Fn::GetAtt": ["Sink", "Arn"] },
                                { "Fn::Join": ["", [{ "Fn::GetAtt": ["Sink", "Arn"] }, "/*"]] },
                            ],
                        },
                    ],
                },
            }],
        },
    })
}

/// The template a row deploys: the source stream, the sink bucket, the delivery role and the one
/// Firehose stream delivering into that bucket, whose destination prefix is the parameter a
/// revision states differently.
fn template(row: &Row) -> String {
    let mut destination = json!({
        "BucketARN": { "Fn::GetAtt": ["Sink", "Arn"] },
        "RoleARN": { "Fn::GetAtt": ["Role", "Arn"] },
        "CompressionFormat": "UNCOMPRESSED",
        // The smallest buffer the hints admit, which is what a pipeline wanting its records
        // promptly declares: `BufferingHints$IntervalInSeconds` admits 0 and
        // `BufferingHints$SizeInMBs` admits 1. The rows are about WHERE a record lands, not
        // about a window they would wait out.
        "BufferingHints": { "IntervalInSeconds": 0, "SizeInMBs": 1 },
        "Prefix": { "Ref": PREFIX_PARAMETER },
    });
    if row.error_prefix {
        destination["ErrorOutputPrefix"] =
            json!({ "Fn::Sub": format!("errors/${{{PREFIX_PARAMETER}}}") });
    }
    let mut stream = json!({ "DeliveryStreamName": stream_of(row) });
    stream[row.member] = destination;
    match row.source {
        Source::KinesisStream => {
            stream["DeliveryStreamType"] = json!(KINESIS_STREAM_AS_SOURCE);
            stream["KinesisStreamSourceConfiguration"] = json!({
                "KinesisStreamARN": { "Fn::GetAtt": ["Source", "Arn"] },
                "RoleARN": { "Fn::GetAtt": ["Role", "Arn"] },
            });
        }
        Source::DirectPut => stream["DeliveryStreamType"] = json!(DIRECT_PUT),
    }
    // The parameter's NAME is a constant this suite also sends on the wire, so the declaration
    // is built rather than written as a literal key.
    let mut parameters = serde_json::Map::new();
    parameters.insert(
        PREFIX_PARAMETER.to_string(),
        json!({ "Type": "String", "Default": row.before }),
    );
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": Value::Object(parameters),
        "Resources": {
            "Source": {
                "Type": "AWS::Kinesis::Stream",
                "Properties": { "Name": source_of(row), "ShardCount": 1 },
            },
            "Sink": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": bucket_of(row) },
            },
            "Role": role_resource(row),
            "Stream": {
                "Type": "AWS::KinesisFirehose::DeliveryStream",
                "Properties": stream,
            },
        },
        "Outputs": {
            "SinkName": { "Value": { "Ref": "Sink" } },
            "StreamName": { "Value": { "Ref": "Stream" } },
            "StreamArn": { "Value": { "Fn::GetAtt": ["Stream", "Arn"] } },
        },
    })
    .to_string()
}

/// The `Parameters` member a stack operation states the prefix with.
fn prefix_parameter(value: &str) -> Vec<(String, String)> {
    vec![
        member("Parameters.member.1.ParameterKey", PREFIX_PARAMETER),
        member("Parameters.member.1.ParameterValue", value),
    ]
}

/// CloudFormation and the four services the deployed estate's own flow spans, on ONE engine as
/// `core/router/src/lib.rs` mounts them.
///
/// The shared harness deliberately leaves Firehose out (`unprovisioned_resources.rs` pins what a
/// stack does when an owning service is not reachable), so this suite stands up its own router
/// exactly as `firehose_kinesis_sourced_estate_delivers.rs` does.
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
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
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

/// The one stream a row declares, as Amazon Data Firehose describes it, once it reports itself
/// usable — a clock-owed span of its own, so what this waits for is that status appearing.
async fn active_stream(router: &MultiServiceRouter, case: &str, row: &Row) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answered = firehose_ok(
            router,
            case,
            row.region,
            "DescribeDeliveryStream",
            &json!({ "DeliveryStreamName": stream_of(row) }),
        )
        .await;
        let description = answered["DeliveryStreamDescription"].clone();
        if description["DeliveryStreamStatus"] == json!(ACTIVE) {
            return description;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {} to be {ACTIVE}, got {description}",
            stream_of(row)
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Require the one destination Firehose reports for `row`'s stream to be the configuration the
/// template declares, with `prefix` in force.
fn assert_destination(case: &str, row: &Row, description: &Value, prefix: &str) {
    let destination = &description["Destinations"][0];
    let reported = &destination[row.description];
    assert_eq!(
        reported["Prefix"],
        json!(prefix),
        "case {case:?}: expected {} to report the declared Prefix {prefix:?}, got {description}",
        row.description
    );
    if row.error_prefix {
        assert_eq!(
            reported["ErrorOutputPrefix"],
            json!(error_output_prefix_of(prefix)),
            "case {case:?}: expected {} to report the declared ErrorOutputPrefix, got \
             {description}",
            row.description
        );
    }
    assert!(
        destination["DestinationId"].as_str().is_some(),
        "case {case:?}: expected the destination to carry the id Firehose gave it, got \
         {description}"
    );
}

/// The `VersionId` a described stream reports, as the number its modelled pattern (`^[0-9]+$`)
/// makes it.
fn version_of(case: &str, description: &Value) -> u64 {
    let reported = description["VersionId"].as_str().unwrap_or_default();
    reported
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a numeric VersionId, got {reported:?}"))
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

/// Every object key `bucket` holds under `prefix`, read at `region`'s own Amazon S3 endpoint.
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

/// The bodies of every object `bucket` holds under `prefix`.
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

/// Write one record the way `row`'s stream is fed: to the Kinesis data stream it reads — the only
/// place a source-fed stream's data arrives — or to the stream itself.
async fn put_marker(router: &MultiServiceRouter, case: &str, row: &Row, kind: &str) {
    let data = aws_smithy_types::base64::encode(record_of(row, kind).as_bytes());
    let (code, answered) = match row.source {
        Source::KinesisStream => {
            kinesis_in(
                router,
                row.region,
                "PutRecord",
                &json!({
                    "StreamName": source_of(row),
                    "Data": data,
                    "PartitionKey": format!("pk-{kind}"),
                }),
            )
            .await
        }
        Source::DirectPut => {
            firehose(
                router,
                row.region,
                "PutRecord",
                &json!({
                    "DeliveryStreamName": stream_of(row),
                    "Record": { "Data": data },
                }),
            )
            .await
        }
    };
    assert_eq!(
        code, 200,
        "case {case:?}: the {kind} record must be accepted, got {code} {answered}"
    );
}

/// The keys `bucket` holds under `prefix` once one of its objects carries `wanted`, by looking
/// again until one does — the delivery is due at an INSTANT the owning service recorded, so what
/// this waits for is the object appearing.
async fn delivered_keys(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    prefix: &str,
    wanted: &str,
) -> Vec<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let keys = keys_under(router, case, region, bucket, prefix).await;
        let bodies = bodies_under(router, case, region, bucket, prefix).await;
        if bodies.iter().any(|body| body.contains(wanted)) {
            return keys;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a record carrying {wanted:?} to be delivered into {bucket} \
             under {prefix:?}, got {bodies:?}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_prefix_revision_is_applied_in_place_in_the_region_the_stack_deployed_in() {
    let router = emulator();

    // Every stack is submitted before any of them is awaited, so the suite spends ONE
    // provisioning span rather than one per row.
    for row in ROWS {
        let case = row.case;
        let mut members = vec![
            member("StackName", row.stack),
            member("TemplateBody", &template(row)),
        ];
        members.extend(prefix_parameter(row.before));
        let (code, created) =
            call_in(&router, row.region, "CreateStack", &acknowledging_iam(&members)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
    }

    for row in ROWS {
        let case = row.case;
        let bucket = bucket_of(row);
        let stream = stream_of(row);

        // 1. The estate really deployed, in the Region its caller addressed: a provider signing
        //    for another Region than the endpoint it addressed would have failed the bucket and
        //    rolled the whole stack back instead.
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
                output_value(&described, "StreamName")
            ),
            (Some(bucket.clone()), Some(stream.clone())),
            "case {case:?}: expected the estate to publish its sink and its stream, got \
             {described}"
        );
        let stream_arn = output_value(&described, "StreamArn").unwrap_or_default();
        assert!(
            stream_arn.starts_with(&format!("arn:aws:firehose:{}:", row.region)),
            "case {case:?}: expected the stream to be held in {}, got {stream_arn:?}",
            row.region
        );

        // 2. The stream settled into the status `CreateDeliveryStream` documents, reporting the
        //    destination the template declared with the prefix the create was given.
        let description = active_stream(&router, case, row).await;
        assert_destination(case, row, &description, row.before);
        let version_before = version_of(case, &description);

        // 3. A record put the way this stream is fed lands under the prefix in force, beneath the
        //    time segments Firehose expands it with.
        put_marker(&router, case, row, "before").await;
        let marker_before = marker_of(row, "before");
        let delivered = delivered_keys(
            &router,
            case,
            row.region,
            &bucket,
            row.before,
            &marker_before,
        )
        .await;
        for key in &delivered {
            assert!(
                key.starts_with(row.before) && key.len() > row.before.len(),
                "case {case:?}: expected a delivered object BENEATH {:?}, got {key:?}",
                row.before
            );
        }

        // 4. The revision states NOTHING but the prefix parameter, against the template the stack
        //    already carries.
        let mut members = vec![
            member("StackName", row.stack),
            member("UsePreviousTemplate", "true"),
        ];
        members.extend(prefix_parameter(row.after));
        let (code, updated) =
            call_in(&router, row.region, "UpdateStack", &acknowledging_iam(&members)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: UpdateStack must answer 200, got {code} {updated}"
        );
        let described = settled_stack(case, &router, row.region, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: the revision must reach UPDATE_COMPLETE, got {described} because {:?}",
            reported_failures(&router, row.region, row.stack).await
        );

        // 5. It was applied IN PLACE: the same stream, by the name the stack publishes and by the
        //    ARN it reports, carrying the revised destination under a changed version id.
        assert_eq!(
            (
                output_value(&described, "StreamName"),
                output_value(&described, "StreamArn")
            ),
            (Some(stream.clone()), Some(stream_arn.clone())),
            "case {case:?}: an in-place destination change moves no identity, got {described}"
        );
        let description = active_stream(&router, case, row).await;
        assert_destination(case, row, &description, row.after);
        let version_after = version_of(case, &description);
        assert!(
            version_after > version_before,
            "case {case:?}: expected the destination update to move the version id past \
             {version_before}, got {version_after}"
        );

        // 6. And the records that follow land where the revision says, while the superseded
        //    prefix keeps exactly what it already held.
        put_marker(&router, case, row, "after").await;
        let marker_after = marker_of(row, "after");
        let moved = delivered_keys(
            &router,
            case,
            row.region,
            &bucket,
            row.after,
            &marker_after,
        )
        .await;
        for key in &moved {
            assert!(
                key.starts_with(row.after) && key.len() > row.after.len(),
                "case {case:?}: expected a delivered object BENEATH {:?}, got {key:?}",
                row.after
            );
        }
        let left_behind = bodies_under(&router, case, row.region, &bucket, row.before).await;
        assert_eq!(
            left_behind.len(),
            1,
            "case {case:?}: expected the superseded prefix {:?} to keep only the object delivered \
             before the revision, got {left_behind:?}",
            row.before
        );
        assert!(
            left_behind[0].contains(&marker_before) && !left_behind[0].contains(&marker_after),
            "case {case:?}: expected {:?} to keep {marker_before:?} and nothing carrying \
             {marker_after:?}, got {left_behind:?}",
            row.before
        );
    }
}
