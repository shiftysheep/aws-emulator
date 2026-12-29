// SPDX-License-Identifier: CC0-1.0

//! A template carrying a delivery bucket, a delivery role and an
//! `AWS::KinesisFirehose::DeliveryStream` deploys, end to end, in the Region its caller
//! addressed.
//!
//! RULE under test: **a deployment provisions each declared resource by calling the service that
//! OWNS it at the endpoint of the Region the stack is being deployed in, signed for that same
//! Region — so every resource of such a template is really created, in that Region, and the stack
//! settles `CREATE_COMPLETE` rather than being rolled back by a refusal of the deployment's own
//! call.** An AWS client resolves its endpoint from the Region of its credential scope, so the
//! endpoint a provider addresses and the scope it signs for are one Region and never two; Amazon
//! S3 answers a request whose scope names another Region than the endpoint it reached with HTTP
//! 400 `AuthorizationHeaderMalformed`, which fails the resource and rolls the stack back — on the
//! rollback's own delete as much as on the create.
//!
//! The reported case deployed exactly this template from a non-`us-east-1` endpoint and got
//! `ROLLBACK_COMPLETE`: the `AWS::S3::Bucket` ended `CREATE_FAILED` on that refusal, so no
//! delivery stream was ever provisioned through CloudFormation and nothing downstream of the
//! stack was observable. What this suite pins is that whole chain, which is what a client
//! provisioning Firehose the normal way reads: the stack completes, Amazon Data Firehose itself
//! reports the stream `ACTIVE` with the destination the template declared, reports the template's
//! tags, accepts a put against it, delivers that record under the declared prefix into the
//! template's own bucket, and `DeleteStack` removes the stream again.
//!
//! The rows differ along what the rule generalises over — the Region the caller addresses: the
//! emulator's default one (the control, where endpoint and scope agree whether or not the rule
//! holds), the Region of the reported deployment, and a Region of another geography. Every stack
//! is submitted before any of them is read, so the suite spends one provisioning span rather than
//! one per row.
//!
//! Nothing here sleeps a span out or reads the wall clock: each wait polls for the CONDITION it
//! waits on under a generous deadline, and the one span this suite does not wait for — the
//! buffering interval the declared destination asks for — is driven by winding the arrival of the
//! buffered record back, the test clock the owning service's own delivery suites use.
//!
//! `core/router/tests/all/cloudformation_firehose_stream_direct_put_delivers.rs` reads the same
//! hand-off in the emulator's DEFAULT Region; what is read here is that hand-off under the Region
//! the caller addressed, which is the half the reported deployment never got to.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::harness::{
    call_in, firehose, member, refusal, settled_stack, stack_event_reasons, xml_text, xml_texts,
    AMBIENT_ACCESS_KEY_ID, REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value};
use crate::stack_owned_secret_teardown::error_code;
use crate::stack_resource_provisioning::s3_in;

/// The `DeliveryStreamStatus` a created stream reaches: "After the Firehose stream is created,
/// its status is ACTIVE and it now accepts data" (`CreateDeliveryStream`).
const ACTIVE: &str = "ACTIVE";

/// The server-side encryption the template asks for, and the status such a stream settles in:
/// "The default setting is AWS_OWNED_CMK" (`DeliveryStreamEncryptionConfigurationInput$KeyType`),
/// and "Firehose first sets the encryption status of the stream to ENABLING, and then to ENABLED"
/// (`StartDeliveryStreamEncryption`), so what such a stream settles in is ENABLED.
const KEY_TYPE: &str = "AWS_OWNED_CMK";
/// See [`KEY_TYPE`].
const ENCRYPTION_ENABLED: &str = "ENABLED";

/// The code Amazon Data Firehose answers about a stream it does not hold, which is what a
/// stream the stack's delete really removed answers afterwards.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The prefix the declared destination writes its objects under. Firehose expands a prefix with
/// the `YYYY/MM/DD/HH/` segments of the delivery, so what a client reads back under it is a key
/// BENEATH this, never this key itself.
const PREFIX: &str = "firehose/";

/// The buffering the declared destination asks for — the smallest buffer
/// `BufferingHints$IntervalInSeconds` (60) and `BufferingHints$SizeInMBs` (1) admit, which is what
/// the reported template declared.
const BUFFER_INTERVAL_SECONDS: u64 = 60;
/// See [`BUFFER_INTERVAL_SECONDS`].
const BUFFER_SIZE_MEGABYTES: u64 = 1;

/// How far back the arrival of the buffered record is wound so its buffer is already DUE: past
/// the longest interval `BufferingHints$IntervalInSeconds` admits (900 seconds), so the wind-back
/// covers the declared interval whatever a row asks for.
const FLUSH_WIND_BACK: Duration = Duration::from_secs(1_800);

/// The tag the template puts on the stream, which `ListTagsForDeliveryStream` has to report.
const TAG_KEY: &str = "Workload";
/// See [`TAG_KEY`].
const TAG_VALUE: &str = "stack-deployed-deliveries";

/// One row: the Region the caller addresses, and the stack it deploys there.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
}

/// The Regions the rule is read over. `REGION` is the emulator's default, so a deployment there
/// reaches the same endpoint whether or not the rule holds — the control.
const ROWS: &[Row] = &[
    Row {
        case: "the default Region, where the endpoint and the scope agree either way",
        region: REGION,
        stack: "fh-stack-default",
    },
    Row {
        case: "the Region of the reported deployment",
        region: "us-west-2",
        stack: "fh-stack-us-west-2",
    },
    Row {
        case: "a Region of another geography",
        region: "ap-southeast-2",
        stack: "fh-stack-ap-southeast-2",
    },
];

/// The bucket a row's template declares: one name per row, because a bucket name names one
/// bucket.
fn bucket_of(row: &Row) -> String {
    format!("{}-deliveries", row.stack)
}

/// The stream a row's template declares.
fn stream_of(row: &Row) -> String {
    format!("{}-stream", row.stack)
}

/// The record a row puts through its stream, which the delivered object has to carry.
fn record_of(row: &Row) -> String {
    format!("{{\"stack\":\"{}\",\"region\":\"{}\"}}\n", row.stack, row.region)
}

/// The template a row deploys: the delivery bucket, the role Firehose assumes to write into it
/// (trusting `firehose.amazonaws.com`, with an inline policy over that bucket's objects) and the
/// stream whose `S3DestinationConfiguration` resolves both by `Fn::GetAtt`.
fn template(row: &Row) -> String {
    let bucket = bucket_of(row);
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "DeliveryBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": { "BucketName": bucket },
            },
            "FirehoseRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "firehose.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    "Policies": [{
                        "PolicyName": "deliver-to-the-bucket",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["s3:AbortMultipartUpload", "s3:GetBucketLocation",
                                           "s3:GetObject", "s3:ListBucket",
                                           "s3:ListBucketMultipartUploads", "s3:PutObject"],
                                "Resource": [
                                    { "Fn::GetAtt": ["DeliveryBucket", "Arn"] },
                                    { "Fn::Join": ["", [
                                        { "Fn::GetAtt": ["DeliveryBucket", "Arn"] }, "/*",
                                    ]] },
                                ],
                            }],
                        },
                    }],
                },
            },
            "Stream": {
                "Type": "AWS::KinesisFirehose::DeliveryStream",
                "Properties": {
                    "DeliveryStreamName": stream_of(row),
                    "DeliveryStreamType": "DirectPut",
                    "S3DestinationConfiguration": {
                        "BucketARN": { "Fn::GetAtt": ["DeliveryBucket", "Arn"] },
                        "RoleARN": { "Fn::GetAtt": ["FirehoseRole", "Arn"] },
                        "Prefix": PREFIX,
                        "CompressionFormat": "UNCOMPRESSED",
                        "BufferingHints": {
                            "IntervalInSeconds": BUFFER_INTERVAL_SECONDS,
                            "SizeInMBs": BUFFER_SIZE_MEGABYTES,
                        },
                    },
                    "Tags": [{ "Key": TAG_KEY, "Value": TAG_VALUE }],
                    // Server-side encryption of the stream, the other half of the contract the
                    // reported deployment's checks read back beside the tags.
                    "DeliveryStreamEncryptionConfigurationInput": { "KeyType": KEY_TYPE },
                },
            },
        },
        "Outputs": {
            "BucketArn": { "Value": { "Fn::GetAtt": ["DeliveryBucket", "Arn"] } },
            "RoleArn": { "Value": { "Fn::GetAtt": ["FirehoseRole", "Arn"] } },
            "StreamArn": { "Value": { "Fn::GetAtt": ["Stream", "Arn"] } },
        },
    })
    .to_string()
}

/// CloudFormation, Amazon Data Firehose — which OWNS the declared stream — and the two services
/// holding the bucket and the role every template here declares, on ONE engine, as
/// `core/router/src/lib.rs` mounts them. The shared harness deliberately leaves Firehose out
/// (`unprovisioned_resources.rs` pins what a stack does when an owning service is not reachable),
/// so this suite stands up its own router the way `firehose_refused_resource_sdk_diagnostic.rs`
/// does.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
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
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    (router, engine)
}

/// One Amazon Data Firehose call ([`crate::harness::firehose`], this target's one spelling of
/// that request), required to have been answered.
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

/// One request to Amazon S3, path-style at `region`'s own endpoint and signed for that same
/// Region — this crate's ONE S3 caller
/// ([`crate::stack_resource_provisioning::s3_in`]), in the parameterised form a suite
/// working outside the default Region takes, because Amazon S3 serves a bucket at the endpoint
/// of the Region it was created in.
async fn s3(router: &MultiServiceRouter, region: &str, method: &str, path: &str) -> (u16, String) {
    let answered = s3_in(router, region, AMBIENT_ACCESS_KEY_ID, method, path, &[]).await;
    (answered.status, answered.body)
}

/// `prefix` as a query-string value, which the listing below interpolates as written: a prefix
/// that would have to be encoded first fails loudly here rather than silently listing something
/// else. Every prefix this suite reads is an object-key prefix of unreserved characters and the
/// delimiter.
fn assert_unencoded_prefix(prefix: &str) -> &str {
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
    let (status, listing) = s3(
        router,
        region,
        "GET",
        &format!(
            "/{bucket}?list-type=2&prefix={}",
            assert_unencoded_prefix(prefix)
        ),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: listing {bucket} under {prefix:?} must answer 200, got {status} {listing}"
    );
    xml_texts(&listing, "Key")
}

/// Wind the arrival of every record buffered for `stream` back past the longest buffering
/// interval the model admits, so that buffer is already DUE.
///
/// The declared destination buffers for the minute its hints ask for, and nothing in this suite
/// waits that out: only the arrival instants move — the records, the destination and the stream's
/// own version are untouched — so what the delivery then writes is what the emulator would have
/// written once the window had passed. This is the test clock the owning service's own delivery
/// suites drive that buffer with.
fn bring_buffer_due(case: &str, engine: &Arc<engine::InMemoryEngine>, stream: &str) {
    let state = engine.state::<
        service_com_amazonaws_firehose_firehose_20150804::ComAmazonawsFirehoseFirehose20150804State,
    >();
    let mut store = state.lock();
    let held_names: Vec<String> = store.streams.keys().cloned().collect();
    let held = store.streams.get_mut(stream).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected the owning service to hold {stream} under its name, got \
             {held_names:?}"
        )
    });
    let mut wound = 0_usize;
    for record in &mut held.records {
        if let Some(wound_back) = record.received_at.checked_sub(FLUSH_WIND_BACK) {
            record.received_at = wound_back;
            wound += 1;
        }
    }
    assert!(
        wound > 0,
        "case {case:?}: expected the put record to be buffered for {stream}, got none"
    );
}

/// The keys `bucket` holds under `prefix` once it holds at least one, by looking again until it
/// does — the delivery is due at an INSTANT the owning service recorded, so what this waits for is
/// the object appearing.
async fn delivered_keys(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    prefix: &str,
) -> Vec<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let keys = keys_under(router, case, region, bucket, prefix).await;
        if !keys.is_empty() {
            return keys;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the buffered record to be delivered into {bucket} under \
             {prefix:?}, got nothing"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// Remove every object `bucket` holds, so the bucket is in the state Amazon S3 requires before
/// it can be deleted at all.
async fn empty_bucket(router: &MultiServiceRouter, case: &str, region: &str, bucket: &str) {
    for key in keys_under(router, case, region, bucket, "").await {
        let (code, body) = s3(router, region, "DELETE", &format!("/{bucket}/{key}")).await;
        assert!(
            (200..300).contains(&code),
            "case {case:?}: deleting {bucket}/{key} must be accepted, got {code} {body}"
        );
    }
}

/// The `DeliveryStreamEncryptionConfiguration` the stream settles on, by looking again until its
/// status is no longer one of the transient ones — enabling SSE is asynchronous ("Firehose first
/// sets the encryption status of the stream to ENABLING, and then to ENABLED"), so what this
/// waits for is the settled status appearing rather than a span passing.
async fn settled_encryption(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stream: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = firehose_ok(
            router,
            case,
            region,
            "DescribeDeliveryStream",
            &json!({ "DeliveryStreamName": stream }),
        )
        .await;
        let encryption =
            described["DeliveryStreamDescription"]["DeliveryStreamEncryptionConfiguration"].clone();
        let status = encryption["Status"].as_str().unwrap_or_default();
        if !status.is_empty() && !status.ends_with("ING") {
            return encryption;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stream}'s encryption to settle, last saw {encryption}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The code this service refuses a read whose argument resolves nothing with, and the sentence
/// it words for a stack NAME that resolves nothing — which a deleted stack's name does
/// (`stack_refusal_wording.rs` holds the templates of this service's refusals).
const VALIDATION_ERROR: &str = "ValidationError";
/// See [`VALIDATION_ERROR`].
fn stack_does_not_exist(stack: &str) -> String {
    format!("Stack with id {stack} does not exist")
}

/// The value `tags` — a `ListTagsForDeliveryStream` answer's tag list — reports under `key`.
fn tag_value(tags: &Value, key: &str) -> Option<String> {
    tags.as_array()
        .into_iter()
        .flatten()
        .find(|tag| tag["Key"] == json!(key))
        .and_then(|tag| tag["Value"].as_str().map(str::to_string))
}

#[tokio::test]
async fn a_stack_deploys_a_delivery_stream_that_serves_its_producer() {
    let (router, engine) = emulator();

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
        let stream = stream_of(row);

        // 1. The stack really deployed, in the Region its caller addressed.
        let described = settled_stack(case, &router, row.region, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: a stack deployed at {}'s endpoint must reach CREATE_COMPLETE, got \
             {described} because {:?}",
            row.region,
            stack_event_reasons(&router, row.region, row.stack).await
        );
        let bucket_arn = output_value(&described, "BucketArn").unwrap_or_default();
        let role_arn = output_value(&described, "RoleArn").unwrap_or_default();
        let stream_arn = output_value(&described, "StreamArn").unwrap_or_default();

        // 2. Amazon Data Firehose itself holds the stream, ACTIVE, with the destination the
        //    template declared and the handles `Fn::GetAtt` resolved.
        let described_stream = firehose_ok(
            &router,
            case,
            row.region,
            "DescribeDeliveryStream",
            &json!({ "DeliveryStreamName": stream }),
        )
        .await;
        let description = &described_stream["DeliveryStreamDescription"];
        assert_eq!(
            description["DeliveryStreamStatus"],
            json!(ACTIVE),
            "case {case:?}: expected the deployed stream to be {ACTIVE}, got {described_stream}"
        );
        assert_eq!(
            description["DeliveryStreamARN"].as_str(),
            Some(stream_arn.as_str()),
            "case {case:?}: expected the stream the stack published ({stream_arn:?}), got \
             {described_stream}"
        );
        let destination = &description["Destinations"][0]["ExtendedS3DestinationDescription"];
        assert_eq!(
            destination["BucketARN"].as_str(),
            Some(bucket_arn.as_str()),
            "case {case:?}: expected the destination to be the template's bucket \
             ({bucket_arn:?}), got {description}"
        );
        assert_eq!(
            destination["RoleARN"].as_str(),
            Some(role_arn.as_str()),
            "case {case:?}: expected the destination to name the template's role \
             ({role_arn:?}), got {description}"
        );
        assert_eq!(
            destination["Prefix"],
            json!(PREFIX),
            "case {case:?}: expected the declared prefix, got {description}"
        );
        assert_eq!(
            destination["CompressionFormat"],
            json!("UNCOMPRESSED"),
            "case {case:?}: expected the declared compression format, got {description}"
        );
        assert_eq!(
            destination["BufferingHints"],
            json!({
                "IntervalInSeconds": BUFFER_INTERVAL_SECONDS,
                "SizeInMBs": BUFFER_SIZE_MEGABYTES,
            }),
            "case {case:?}: expected the declared buffering hints, got {description}"
        );

        // 3. ...and the tags the template put on it, and the encryption it asked for, which the
        //    clock owes the stream the moment enabling it is due.
        let encryption = settled_encryption(&router, case, row.region, &stream).await;
        assert_eq!(
            (
                encryption["Status"].as_str(),
                encryption["KeyType"].as_str()
            ),
            (Some(ENCRYPTION_ENABLED), Some(KEY_TYPE)),
            "case {case:?}: expected the declared server-side encryption, got {encryption}"
        );
        let tags = firehose_ok(
            &router,
            case,
            row.region,
            "ListTagsForDeliveryStream",
            &json!({ "DeliveryStreamName": stream }),
        )
        .await;
        assert_eq!(
            tag_value(&tags["Tags"], TAG_KEY).as_deref(),
            Some(TAG_VALUE),
            "case {case:?}: expected the stream to carry the template's tag, got {tags}"
        );

        // 4. A producer's put is accepted against the stack-created stream...
        let record = record_of(row);
        let put = firehose_ok(
            &router,
            case,
            row.region,
            "PutRecord",
            &json!({
                "DeliveryStreamName": stream,
                "Record": { "Data": aws_smithy_types::base64::encode(record.as_bytes()) },
            }),
        )
        .await;
        assert!(
            put["RecordId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: expected the put to be acknowledged with a record id, got {put}"
        );

        // 5. ...and once that buffer is due the record is in the template's own bucket, under the
        //    declared prefix.
        bring_buffer_due(case, &engine, &stream);
        let keys = delivered_keys(&router, case, row.region, &bucket, PREFIX).await;
        let key = keys.first().cloned().unwrap_or_default();
        assert!(
            key.starts_with(PREFIX) && key.len() > PREFIX.len(),
            "case {case:?}: expected the delivered object under {PREFIX:?}, got {keys:?}"
        );
        let (code, delivered) = s3(&router, row.region, "GET", &format!("/{bucket}/{key}")).await;
        assert_eq!(
            code, 200,
            "case {case:?}: reading {bucket}/{key} must answer 200, got {code} {delivered}"
        );
        assert!(
            delivered.contains(&record),
            "case {case:?}: expected the delivered object to carry the put record {record:?}, got \
             {delivered:?}"
        );
    }

    // 6. The deletion of such a stack removes the stream again — the same calls, in the same
    //    Region, on the way down. The delivered objects are removed first, because Amazon S3
    //    refuses to delete a bucket that is not empty whoever asks, so a stack holding one is
    //    emptied by its operator before it comes down.
    for row in ROWS {
        let case = row.case;
        empty_bucket(&router, case, row.region, &bucket_of(row)).await;
        let (code, deleted) = call_in(
            &router,
            row.region,
            "DeleteStack",
            &[member("StackName", row.stack)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DeleteStack must answer 200, got {code} {deleted}"
        );
    }
    for row in ROWS {
        let case = row.case;
        let stream = stream_of(row);
        // The stack is polled to the status it settles on, and then read once more: a completed
        // deletion is reported either as the terminal status or, once the name no longer
        // resolves, as the refusal this service words for a stack a name resolves nothing for
        // (`nested_stack_cascade_delete.rs` reads the same pair) — and never as a deletion that
        // failed.
        let _ = settled_stack(case, &router, row.region, row.stack).await;
        let (code, redescribed) = call_in(
            &router,
            row.region,
            "DescribeStacks",
            &[member("StackName", row.stack)],
        )
        .await;
        if code == 200 {
            assert_eq!(
                xml_text(&redescribed, "StackStatus").as_deref(),
                Some(status::DELETE_COMPLETE),
                "case {case:?}: the stack must be deleted, got {redescribed} because {:?}",
                stack_event_reasons(&router, row.region, row.stack).await
            );
        } else {
            assert_eq!(
                (code, refusal(&redescribed)),
                (
                    400,
                    (
                        VALIDATION_ERROR.to_string(),
                        stack_does_not_exist(row.stack)
                    )
                ),
                "case {case:?}: a deleted stack's name resolves nothing, got {code} \
                 {redescribed}"
            );
        }
        let (code, gone) = firehose(
            &router,
            row.region,
            "DescribeDeliveryStream",
            &json!({ "DeliveryStreamName": stream }),
        )
        .await;
        assert_eq!(
            (code, error_code(case, &gone).as_str()),
            (400, RESOURCE_NOT_FOUND),
            "case {case:?}: expected {stream} to be gone from Amazon Data Firehose, got {code} \
             {gone}"
        );
    }
}
