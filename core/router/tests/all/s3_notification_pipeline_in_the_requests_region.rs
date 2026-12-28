// SPDX-License-Identifier: CC0-1.0

//! The event-driven pipeline a client builds over a CloudFormation-created bucket, driven in
//! the Region the client makes its calls in — the DEFAULT Region of this emulator and others.
//!
//! The rule under test: **a call one emulated service makes on another for a resource in a
//! Region is addressed at that Region's endpoint and signed for that same Region**, so a
//! stack deployed in any Region creates its bucket there, and the notification pipeline over
//! that bucket (an `s3:ObjectCreated:*` configuration naming a function, the grant Amazon S3
//! publishes under, and the handler's own SDK calls back into the bucket) runs end to end
//! wherever the client is. A service that addresses another at ONE fixed Region's endpoint
//! while signing for the caller's is refused for its authorization header, which is a refusal
//! no client asked for.
//!
//! The rows differ along the ONE thing the rule generalises over: the Region the whole chain is
//! made in. Each row deploys the same stack, writes a key the configuration's filter admits and
//! one it excludes, and asserts both halves — so a chain that never runs and one the filter
//! excluded are told apart.
//!
//! Four crates have to agree for that to hold (CloudFormation creates the bucket and the
//! function, S3 evaluates the configuration and makes the invocation, Lambda holds the grant
//! and runs the handler, and IAM answers for the execution role the handler's SDK call is signed
//! as), so the suite lives here.
//!
//! Every request below is dispatched through a BOXED future, and the body runs on the sized
//! thread the sibling suite documents ([`crate::s3_notification_invokes_its_lambda_target`]):
//! the assembled router's dispatch future carries the whole emulator's handler state inline.

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{authorization, elements, opt_element, outputs_of, query};
use crate::s3_notification_invokes_its_lambda_target::{build_router, driven};

/// The Regions the chain is driven in, one row each: the Region this emulator treats as its
/// default, and two others — a chain that only works in the default Region fails every row but
/// the first.
const ROWS: &[(&str, &str)] = &[
    ("the emulator's default Region", "us-east-1"),
    ("another Region of the same partition", "us-west-2"),
    ("a Region on another continent", "eu-west-1"),
];

/// The `StackStatus` a deployed stack must reach.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The prefix the configuration's filter admits, and the one the handler writes under.
const RAW_PREFIX: &str = "raw/";
const DERIVED_PREFIX: &str = "derived/";

/// The content type the handler stamps every derived object with, read back off the object.
const DERIVED_CONTENT_TYPE: &str = "application/vnd.ms-excel";

/// The CSV one row writes under [`RAW_PREFIX`], and the first cell the handler derives from it.
const CSV_BODY: &str = "name,amount\nwidget,7\n";
const DERIVED_FIRST_CELL: &str = "name|amount";

/// How long a row waits for work the clock owes — a stack's resources coming up, and the
/// asynchronous delivery of an object event — and how often it looks while waiting.
const WAIT: Duration = Duration::from_secs(90);
const LOOK: Duration = Duration::from_millis(100);

/// How long a row that must see NOTHING keeps looking before concluding nothing came: well past
/// the span the admitted key of the same row took to produce its derived object.
const QUIET_WINDOW: Duration = Duration::from_secs(5);

/// The service principal Amazon S3 publishes notifications under, and the action it performs on
/// a function destination.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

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

/// One response of S3's REST surface: the status, the body as text, and the headers a row reads.
struct Answer {
    status: u16,
    body: String,
    content_type: Option<String>,
}

/// Dispatch one request against S3's REST surface in `region`, path-style — the form every
/// route of that service is bound in.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: &str,
) -> Answer {
    let host = format!("s3.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization("s3", region))
        .header("content-type", "application/octet-stream")
        .body(Bytes::from(body.to_owned()))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    Answer {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(response.body()).into_owned(),
        content_type: response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .map(ToOwned::to_owned),
    }
}

/// `PUT /<bucket>/<key>` — `PutObject`.
async fn put_object(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    key: &str,
) {
    let answer = s3(router, region, "PUT", &format!("/{bucket}/{key}"), CSV_BODY).await;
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
    let answer = s3(
        router,
        region,
        "GET",
        &format!("/{bucket}?list-type=2&prefix={DERIVED_PREFIX}"),
        "",
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: ListObjectsV2({bucket:?}) must succeed, got {} with {}",
        answer.status, answer.body
    );
    elements(&answer.body, "Key")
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
    let giving_up_at = Instant::now() + if expected { WAIT } else { QUIET_WINDOW };
    let mut keys = Vec::new();
    while Instant::now() < giving_up_at {
        keys = derived_keys(router, case, region, bucket).await;
        if expected && !keys.is_empty() {
            return keys;
        }
        tokio::time::sleep(LOOK).await;
    }
    keys
}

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

/// Create `stack` in `region`, wait for `CREATE_COMPLETE`, and answer its outputs.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
    template: &str,
) -> std::collections::BTreeMap<String, String> {
    let (status, body) = query(
        router,
        "cloudformation",
        region,
        "2010-05-15",
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", template),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack({stack:?}) must be accepted, got {status} with {body}"
    );
    let giving_up_at = Instant::now() + WAIT;
    let mut reported = stack_status(router, region, stack).await;
    while reported.0 != CREATE_COMPLETE && Instant::now() < giving_up_at {
        tokio::time::sleep(LOOK).await;
        reported = stack_status(router, region, stack).await;
    }
    assert_eq!(
        reported.0, CREATE_COMPLETE,
        "case {case:?}: the stack must reach {CREATE_COMPLETE}, got {:?} with {} and the events \
         {}",
        reported.0,
        reported.1,
        stack_events(router, region, stack).await
    );
    outputs_of(&reported.1)
}

/// The `StackStatus` the stack reports right now, with the answer it was read from.
async fn stack_status(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> (String, String) {
    let (status, body) = query(
        router,
        "cloudformation",
        region,
        "2010-05-15",
        "DescribeStacks",
        &[("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStacks({stack:?}) must succeed, got {status} with {body}"
    );
    (opt_element(&body, "StackStatus").unwrap_or_default(), body)
}

/// The reasons the stack's own events carry, which is what names the resource that failed.
async fn stack_events(router: &MultiServiceRouter, region: &str, stack: &str) -> String {
    let (_, body) = query(
        router,
        "cloudformation",
        region,
        "2010-05-15",
        "DescribeStackEvents",
        &[("StackName", stack)],
    )
    .await;
    body
}

/// Every row: the write the configuration admits runs the function, whose handler reads the
/// object the event named and leaves the derived object beside it — in whichever Region the
/// whole chain was made in — and a write the filter excludes leaves nothing at all.
///
/// Driven on a sized thread; see [`driven`].
#[test]
fn the_pipeline_runs_in_the_region_its_calls_are_made_in() {
    driven("s3-notification-pipeline-in-the-requests-region", || {
        Box::pin(the_pipeline_runs_in_the_region_its_calls_are_made_in_body())
    });
}

async fn the_pipeline_runs_in_the_region_its_calls_are_made_in_body() {
    let router = build_router();
    for (index, (case, region)) in ROWS.iter().enumerate() {
        let case = *case;
        let region = *region;
        let stack = format!("convert-pipeline-{index}");
        let bucket = format!("{stack}-raw");
        let outputs = deployed(
            &router,
            case,
            region,
            &stack,
            &pipeline_stack(&bucket).to_string(),
        )
        .await;
        assert_eq!(
            outputs.get("BucketName").map(String::as_str),
            Some(bucket.as_str()),
            "case {case:?}: the stack must report the bucket it created, got {outputs:?}"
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
        let read = s3(&router, region, "GET", &format!("/{bucket}/{}", keys[0]), "").await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetObject({bucket:?}, {:?}) must succeed, got {} with {}",
            keys[0], read.status, read.body
        );
        assert!(
            read.body.starts_with(DERIVED_FIRST_CELL),
            "case {case:?}: the derived object must be computed from the object the event \
             named, expected it to open with {DERIVED_FIRST_CELL:?}, got {:?}",
            read.body
        );
        assert_eq!(
            read.content_type.as_deref(),
            Some(DERIVED_CONTENT_TYPE),
            "case {case:?}: the derived object must carry the content type the handler stamped \
             it with, got {:?}",
            read.content_type
        );
    }
}
