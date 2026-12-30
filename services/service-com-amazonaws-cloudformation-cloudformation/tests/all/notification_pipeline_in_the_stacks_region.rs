// SPDX-License-Identifier: CC0-1.0

//! The event-driven pipeline a client builds over a bucket this service created, driven in the
//! Region the client makes its calls in — the default Region of this emulator and others.
//!
//! RULE: a call this service makes on another for a resource in a Region is addressed at that
//! Region's endpoint and signed for that same Region, so a stack deployed in ANY Region creates
//! its bucket there and the notification pipeline over that bucket — an `s3:ObjectCreated:*`
//! configuration naming a function, the grant Amazon S3 publishes under, and the handler's own
//! SDK calls back into the bucket — runs end to end wherever the client is. A provider that
//! addresses one fixed Region's endpoint while signing for the caller's is refused for its
//! authorization header, which is a refusal no client asked for.
//!
//! The rows differ along the ONE thing the rule generalises over: the Region the whole chain is
//! made in. Each row deploys the same stack, writes a key the configuration's filter admits and
//! one it excludes, and asserts both halves — so a chain that never runs and one the filter
//! excluded are told apart.
//!
//! This is the suite that used to live in `core/router/tests/all/` as
//! `s3_notification_pipeline_in_the_requests_region.rs`: it needs only services this crate's own
//! test router already mounts (CloudFormation, Amazon S3, AWS Lambda and IAM on ONE engine), and
//! that target links every service crate of the workspace into one binary whose compiled code has
//! to stay inside the link budget the merge gate enforces, so a driving that fits here belongs
//! here.
//!
//! Nothing here waits on the wall clock: a stack's terminal status and the asynchronous delivery
//! of an object event are reached by LOOKING AGAIN until they hold, under deadlines that are
//! safety nets rather than measurements.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, router, settled_stack, stack_event_reasons, xml_text, xml_texts,
    AMBIENT_ACCESS_KEY_ID,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value};
use crate::stack_resource_provisioning::s3_in;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The Regions the chain is driven in, one row each: the Region this emulator treats as its
/// default, and two others — a chain that only works in the default Region fails every row but
/// the first.
const ROWS: &[(&str, &str)] = &[
    ("the emulator's default Region", "us-east-1"),
    ("another Region of the same partition", "us-west-2"),
    ("a Region on another continent", "eu-west-1"),
];

/// The prefix the configuration's filter admits, and the one the handler writes under. The two
/// differ so the handler's own write cannot re-trigger the configuration.
const RAW_PREFIX: &str = "raw/";
const DERIVED_PREFIX: &str = "derived/";

/// The content type the handler stamps every derived object with, read back off the object.
const DERIVED_CONTENT_TYPE: &str = "application/vnd.ms-excel";

/// The CSV one row writes under [`RAW_PREFIX`], and the first cell the handler derives from it.
const CSV_BODY: &str = "name,amount\nwidget,7\n";
const DERIVED_FIRST_CELL: &str = "name|amount";

/// How often a row looks again for work the clock owes, and how long it keeps looking before it
/// reports what never arrived. The deadline is a safety net far beyond this emulator's own
/// spans, not a measurement of them.
const LOOK_AGAIN: Duration = Duration::from_millis(100);
const DELIVERY_DEADLINE: Duration = Duration::from_secs(90);

/// How long a row that must see NOTHING keeps looking before concluding nothing came: well past
/// the span the admitted key of the same row took to produce its derived object.
const QUIET_WINDOW: Duration = Duration::from_secs(5);

/// The service principal Amazon S3 publishes notifications under, and the action it performs on
/// a function destination.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The stack size the suite's own thread carries: the chain under test — CloudFormation into
/// Amazon S3, S3's delivery into AWS Lambda, and the handler's own SDK call back into S3 — nests
/// more future than a default test thread's stack holds.
const DEEP_CALL_STACK_BYTES: usize = 16 * 1024 * 1024;

/// The handler every row deploys: for each record it is handed it reads the object the event
/// named through the AWS SDK the runtime supplies, derives a document from that object's text,
/// and writes it back into the same bucket under [`DERIVED_PREFIX`] — the shape of an
/// event-driven conversion pipeline, with the derived object stamped with its own content type.
const CONVERTING_HANDLER: &str = r#"
import os

import boto3


def handler(event, context):
    s3 = boto3.client("s3")
    written = []
    for record in event["Records"]:
        bucket = record["s3"]["bucket"]["name"]
        key = record["s3"]["object"]["key"]
        body = s3.get_object(Bucket=bucket, Key=key)["Body"].read().decode("utf-8")
        rows = [line for line in body.splitlines() if line]
        derived = "\n".join("|".join(line.split(",")) for line in rows)
        name = key.rsplit("/", 1)[-1].rsplit(".", 1)[0]
        s3.put_object(
            Bucket=bucket,
            Key=os.environ["DERIVED_PREFIX"] + name + ".sheet",
            Body=derived.encode("utf-8"),
            ContentType=os.environ["DERIVED_CONTENT_TYPE"],
        )
        written.append(key)
    return {"written": written}
"#;

/// The stack every row deploys: the bucket, the execution role, the converting function, the
/// grant Amazon S3 publishes under, and the bucket's own notification configuration naming that
/// function for `s3:ObjectCreated:*` under [`RAW_PREFIX`].
fn pipeline_stack(bucket: &str) -> Value {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "HandlerRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole",
                        }],
                    },
                    // The handler reads the object the event named and writes the derived one
                    // with temporary credentials for this role, so the role grants both.
                    "Policies": [{
                        "PolicyName": "convert-the-object",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": ["s3:GetObject", "s3:PutObject", "logs:*"],
                                "Resource": "*",
                            }],
                        },
                    }],
                },
            },
            "Handler": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": ["HandlerRole", "Arn"] },
                    "Timeout": 30,
                    "Environment": { "Variables": {
                        "DERIVED_PREFIX": DERIVED_PREFIX,
                        "DERIVED_CONTENT_TYPE": DERIVED_CONTENT_TYPE,
                    } },
                    "Code": { "ZipFile": CONVERTING_HANDLER },
                },
            },
            "InvokePermission": {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "FunctionName": { "Fn::GetAtt": ["Handler", "Arn"] },
                    "Action": INVOKE_ACTION,
                    "Principal": S3_PRINCIPAL,
                    "SourceArn": format!("arn:aws:s3:::{bucket}"),
                },
            },
            "RawBucket": {
                "Type": "AWS::S3::Bucket",
                // The configuration S3 records is validated against the function's own policy,
                // so the grant has to be in place before the bucket is created with it.
                "DependsOn": "InvokePermission",
                "Properties": {
                    "BucketName": bucket,
                    "NotificationConfiguration": {
                        "LambdaConfigurations": [{
                            "Event": "s3:ObjectCreated:*",
                            "Function": { "Fn::GetAtt": ["Handler", "Arn"] },
                            "Filter": {
                                "S3Key": { "Rules": [
                                    { "Name": "prefix", "Value": RAW_PREFIX },
                                    { "Name": "suffix", "Value": ".csv" },
                                ] },
                            },
                        }],
                    },
                },
            },
        },
        "Outputs": {
            "BucketName": { "Value": { "Ref": "RawBucket" } },
            "FunctionName": { "Value": { "Ref": "Handler" } },
        },
    })
}

/// `PUT /<bucket>/<key>` with [`CSV_BODY`] — the write a row's notification configuration is
/// judged against.
async fn put_object(router: &MultiServiceRouter, case: &str, region: &str, bucket: &str, key: &str) {
    let answer = s3_in(
        router,
        region,
        AMBIENT_ACCESS_KEY_ID,
        "PUT",
        &format!("/{bucket}/{key}"),
        CSV_BODY.as_bytes(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: PutObject({bucket:?}, {key:?}) must succeed, got {} with {}",
        answer.status, answer.body
    );
}

/// The keys `bucket` holds under [`DERIVED_PREFIX`], read through `ListObjectsV2`.
async fn derived_keys(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
) -> Vec<String> {
    let answer = s3_in(
        router,
        region,
        AMBIENT_ACCESS_KEY_ID,
        "GET",
        &format!("/{bucket}?list-type=2&prefix={DERIVED_PREFIX}"),
        b"",
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ListObjectsV2({bucket:?}) must succeed, got {} with {}",
        answer.status, answer.body
    );
    xml_texts(&answer.body, "Key")
}

/// Wait until `bucket` holds a derived object, and answer the keys it holds. A row that must see
/// nothing keeps looking for [`QUIET_WINDOW`] instead, so an absence is an absence rather than a
/// race.
async fn awaited_derived(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    expected: bool,
) -> Vec<String> {
    let giving_up_at = Instant::now()
        + if expected {
            DELIVERY_DEADLINE
        } else {
            QUIET_WINDOW
        };
    let mut keys = Vec::new();
    while Instant::now() < giving_up_at {
        keys = derived_keys(router, case, region, bucket).await;
        if expected && !keys.is_empty() {
            return keys;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    keys
}

/// Create `stack` in `region`, wait for the status it settles on, and answer the settled
/// `DescribeStacks` body — panicking with the stack's own recorded reasons where it did not come
/// up.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
    template: &str,
) -> String {
    let (code, body) = call_in(
        router,
        region,
        "CreateStack",
        &acknowledging_iam(&[
            member("StackName", stack),
            member("TemplateBody", template),
        ]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack({stack:?}) must be accepted, got {code} with {body}"
    );
    let settled = settled_stack(case, router, region, stack).await;
    let settled_status = xml_text(&settled, "StackStatus").unwrap_or_default();
    if settled_status != status::CREATE_COMPLETE {
        let reasons = stack_event_reasons(router, region, stack).await;
        panic!(
            "case {case:?}: the pipeline must reach {} in {region}, got {settled_status:?}; the \
             stack recorded {reasons:?}",
            status::CREATE_COMPLETE
        );
    }
    settled
}

/// Every row: the write the configuration admits runs the function, whose handler reads the
/// object the event named and leaves the derived object beside it — in whichever Region the whole
/// chain was made in — and a write the filter excludes leaves nothing at all.
///
/// It runs on a thread of its own carrying [`DEEP_CALL_STACK_BYTES`], because the chain under
/// test is the deepest one this emulator makes in process.
#[test]
fn the_pipeline_runs_in_the_region_its_calls_are_made_in() {
    std::thread::Builder::new()
        .name("cfn-notification-pipeline-in-the-stacks-region".to_string())
        .stack_size(DEEP_CALL_STACK_BYTES)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime")
                .block_on(the_pipeline_in_every_region())
        })
        .expect("the suite's own thread")
        .join()
        .expect("the suite ran to completion");
}

async fn the_pipeline_in_every_region() {
    for (index, (case, region)) in ROWS.iter().enumerate() {
        let case = *case;
        let region = *region;
        // One router — and so one store — per row: a bucket's NAME is global to the object
        // store, and every row deploys a pipeline of its own.
        let router = router();
        let stack = format!("convert-pipeline-{index}");
        let bucket = format!("{stack}-raw");
        let settled = deployed(
            &router,
            case,
            region,
            &stack,
            &pipeline_stack(&bucket).to_string(),
        )
        .await;
        let published = output_value(&settled, "BucketName").unwrap_or_default();
        assert_eq!(
            published, bucket,
            "case {case:?}: the stack must report the bucket it created, got {published:?}"
        );

        // A key the filter EXCLUDES reaches no function at all, so nothing is derived from it.
        put_object(&router, case, region, &bucket, "staging/ignored.csv").await;
        let quiet = awaited_derived(&router, case, region, &bucket, false).await;
        assert!(
            quiet.is_empty(),
            "case {case:?}: a key outside {RAW_PREFIX:?} reaches no function, got the derived \
             object(s) {quiet:?}"
        );

        // A key every rule of the filter admits runs the handler, which leaves the derived
        // object beside it.
        put_object(&router, case, region, &bucket, "raw/orders.csv").await;
        let keys = awaited_derived(&router, case, region, &bucket, true).await;
        assert_eq!(
            keys,
            vec![format!("{DERIVED_PREFIX}orders.sheet")],
            "case {case:?}: the handler must leave exactly one derived object, got {keys:?}"
        );
        let read = s3_in(
            &router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "GET",
            &format!("/{bucket}/{}", keys[0]),
            b"",
        )
        .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetObject({bucket:?}, {:?}) must succeed, got {} with {}",
            keys[0], read.status, read.body
        );
        assert!(
            read.body.starts_with(DERIVED_FIRST_CELL),
            "case {case:?}: the derived object must be computed from the object the event named, \
             expected it to open with {DERIVED_FIRST_CELL:?}, got {:?}",
            read.body
        );
        let reported = read.header("content-type");
        assert_eq!(
            reported.as_deref(),
            Some(DERIVED_CONTENT_TYPE),
            "case {case:?}: the derived object must carry the content type the handler stamped it \
             with, got {reported:?}"
        );
    }
}
