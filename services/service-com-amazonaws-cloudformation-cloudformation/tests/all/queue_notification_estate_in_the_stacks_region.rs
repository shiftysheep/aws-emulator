// SPDX-License-Identifier: CC0-1.0

//! The S3 → Amazon SQS notification estate a single stack declares, deployed in the Region the
//! client makes its calls in.
//!
//! RULE: a call this service makes on another for a resource in a Region is addressed at that
//! Region's endpoint and signed for that same Region, so a stack declaring a queue, the queue
//! policy that grants Amazon S3 the publish, and a bucket whose `NotificationConfiguration` names
//! that queue reaches `CREATE_COMPLETE` in WHATEVER Region it is deployed into, publishes the
//! addresses it declared as outputs, and the object events of the bucket it created reach the
//! queue it created. A provider that addressed one fixed Region's endpoint while signing for the
//! stack's own would have Amazon S3 refuse its `CreateBucket`, its
//! `PutBucketNotificationConfiguration` and the rollback's `DeleteBucket` for the authorization
//! header, and the stack would settle at `ROLLBACK_COMPLETE` outside that one Region — a refusal
//! no client asked for.
//!
//! The rows differ along the ONE thing the rule generalises over: the Region the whole estate is
//! deployed and driven in.
//!
//! What makes this stack the interesting shape is the ORDER: Amazon S3 "first verifies that any
//! Amazon SNS or Amazon SQS destination exists, and that the bucket owner has permission to
//! publish to it" (`PutBucketNotificationConfiguration`'s own documentation), so the bucket's
//! `DependsOn` is what puts the queue's policy in place before the configuration is applied — the
//! bucket is created, configured and validated against resources another service owns.
//!
//! This is the suite that used to live in `core/router/tests/all/` as
//! `cfn_s3_queue_notification_estate_in_the_stacks_region.rs`: it needs only services this crate
//! already depends on (CloudFormation, Amazon S3 and Amazon SQS on ONE engine, mounted here
//! exactly as `core/router/src/lib.rs` mounts them), and that target links every service crate of
//! the workspace into one binary whose compiled code has to stay inside the link budget the merge
//! gate enforces, so a driving that fits here belongs here.
//!
//! Nothing here waits on the wall clock: a stack's terminal status and a queue's delivery are
//! reached by LOOKING AGAIN until they hold, under deadlines that are safety nets rather than
//! measurements.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::xml_text;
use crate::stack_lifecycle::output_value;

/// The Regions the estate is deployed and driven in, one row each: the Region this emulator
/// treats as its default, and two others — an estate that only works in the default Region fails
/// every row but the first.
const ROWS: &[(&str, &str)] = &[
    ("the emulator's default Region", "us-east-1"),
    ("another Region of the same partition", "us-west-2"),
    ("a Region on another continent", "eu-west-1"),
];

/// The status a deployed stack must reach, and the statuses there is nothing left to wait for
/// once a stack reports one of them.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const TERMINAL_STATUSES: &[&str] = &[
    CREATE_COMPLETE,
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
    "DELETE_COMPLETE",
    "DELETE_FAILED",
];

/// The service principal Amazon S3 publishes a bucket's notifications under, and the action a
/// queue's policy has to allow it for a notification destination to validate.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The event class the declared configuration subscribes to, and the `eventName` prefix the
/// records it publishes carry.
const SUBSCRIBED_EVENT: &str = "s3:ObjectCreated:*";
const OBJECT_CREATED: &str = "ObjectCreated:";

/// The key each row writes into its bucket, and the bytes it writes.
const WRITTEN_KEY: &str = "incoming/order.txt";
const WRITTEN_BODY: &str = "one order\n";

/// How long a row keeps LOOKING for work the clock owes — a stack's resources coming up, and the
/// asynchronous delivery of an object event — and how often it looks while waiting. Generous: the
/// deadline is a safety net, never a measurement.
const DEADLINE: Duration = Duration::from_secs(90);
const LOOK: Duration = Duration::from_millis(50);

/// The three services this estate needs, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them: this service deploys the estate, Amazon S3 creates the
/// bucket and evaluates its configuration, and Amazon SQS owns the destination and hands the
/// delivery back.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` and `region`, which is
/// what routes the request and which Region it is judged against. The signature is never
/// checked: request authentication is off.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0123456789abcdef"
    )
}

/// The template every row deploys, in the shape a client writes it: the queue, the policy that
/// grants Amazon S3 the publish on it, and the bucket whose `NotificationConfiguration` names
/// that queue — the bucket declared to depend on the policy, so the grant is in place before the
/// configuration is applied. The bucket's name arrives as a stack PARAMETER, as a client that
/// has to know the name up front passes it.
fn estate_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "BucketName": { "Type": "String" },
        },
        "Resources": {
            "NotifyQueue": { "Type": "AWS::SQS::Queue" },
            "NotifyQueuePolicy": {
                "Type": "AWS::SQS::QueuePolicy",
                "Properties": {
                    "Queues": [{ "Ref": "NotifyQueue" }],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "AllowS3Publish",
                            "Effect": "Allow",
                            "Principal": { "Service": S3_PRINCIPAL },
                            "Action": SEND_MESSAGE,
                            "Resource": { "Fn::GetAtt": ["NotifyQueue", "Arn"] },
                        }],
                    },
                },
            },
            "SourceBucket": {
                "Type": "AWS::S3::Bucket",
                "DependsOn": "NotifyQueuePolicy",
                "Properties": {
                    "BucketName": { "Ref": "BucketName" },
                    "NotificationConfiguration": {
                        "QueueConfigurations": [{
                            "Event": SUBSCRIBED_EVENT,
                            "Queue": { "Fn::GetAtt": ["NotifyQueue", "Arn"] },
                        }],
                    },
                },
            },
        },
        "Outputs": {
            "BucketName": { "Value": { "Ref": "SourceBucket" } },
            "QueueUrl": { "Value": { "Ref": "NotifyQueue" } },
            "QueueArn": { "Value": { "Fn::GetAtt": ["NotifyQueue", "Arn"] } },
        },
    })
    .to_string()
}

/// One response of Amazon S3's REST surface: the status and the body as text.
struct Answer {
    status: u16,
    body: String,
}

/// Dispatch one request against Amazon S3's REST surface in `region`, path-style — the form every
/// route of that service is bound in.
async fn s3(router: &MultiServiceRouter, region: &str, method: &str, path: &str, body: &str) -> Answer {
    let host = format!("s3.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header("authorization", authorization("s3", region))
        .header("content-type", "text/plain")
        .body(Bytes::from(body.to_owned()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    Answer {
        status: response.status().as_u16(),
        body: String::from_utf8_lossy(response.body()).into_owned(),
    }
}

/// One CloudFormation call over its awsQuery wire, in `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2010-05-15");
    for (key, value) in members {
        form.append_pair(key, value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(form.finish()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// One Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`) in `region`, which must answer 200.
async fn sqs(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("sqs.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header("x-amz-target", format!("AmazonSQS.{operation}"))
        .header("authorization", authorization("sqs", region))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).into_owned();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Amazon SQS {operation}, got {status} with {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// The `StackStatus` the stack reports right now, with the answer it was read from.
async fn stack_status(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
) -> (String, String) {
    let (status, body) = cloudformation(
        router,
        region,
        "DescribeStacks",
        &[("StackName", stack)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeStacks({stack:?}) must succeed, got {status} with {body}"
    );
    (xml_text(&body, "StackStatus").unwrap_or_default(), body)
}

/// The stack's own events, which is what names the resource that failed and why.
async fn stack_events(router: &MultiServiceRouter, region: &str, stack: &str) -> String {
    let (_, body) = cloudformation(
        router,
        region,
        "DescribeStackEvents",
        &[("StackName", stack)],
    )
    .await;
    body
}

/// Create the estate in `region`, look until the stack reports a terminal status, assert it is
/// `CREATE_COMPLETE`, and answer the `DescribeStacks` body it settled with — which is what the
/// outputs it publishes are read out of ([`output_value`]).
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack: &str,
    bucket: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        region,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", &estate_template()),
            ("Parameters.member.1.ParameterKey", "BucketName"),
            ("Parameters.member.1.ParameterValue", bucket),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack({stack:?}) must be accepted, got {status} with {body}"
    );
    let giving_up_at = Instant::now() + DEADLINE;
    let mut reported = stack_status(router, case, region, stack).await;
    while !TERMINAL_STATUSES.contains(&reported.0.as_str()) && Instant::now() < giving_up_at {
        tokio::time::sleep(LOOK).await;
        reported = stack_status(router, case, region, stack).await;
    }
    assert_eq!(
        reported.0, CREATE_COMPLETE,
        "case {case:?}: the stack must reach {CREATE_COMPLETE}, got {:?} with the events {}",
        reported.0,
        stack_events(router, region, stack).await
    );
    reported.1
}

/// The records every message waiting on the queue at `url` carries, as
/// `(eventName, bucket, key, awsRegion)`, each message deleted as it is read so one delivery is
/// counted once. The validation handshake Amazon S3 sends when a configuration is installed
/// carries no `Records` at all and so contributes nothing.
async fn drained_records(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    url: &str,
) -> Vec<(String, String, String, String)> {
    let mut found = Vec::new();
    loop {
        let answered = sqs(
            router,
            case,
            region,
            "ReceiveMessage",
            &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
        )
        .await;
        let messages = answered["Messages"].as_array().cloned().unwrap_or_default();
        if messages.is_empty() {
            return found;
        }
        for message in messages {
            let text = message["Body"].as_str().unwrap_or_default();
            let body: Value = serde_json::from_str(text).unwrap_or_else(|error| {
                panic!("case {case:?}: a delivered body is not JSON ({error}): {text}")
            });
            for record in body["Records"].as_array().cloned().unwrap_or_default() {
                found.push((
                    record["eventName"].as_str().unwrap_or_default().to_string(),
                    record["s3"]["bucket"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    record["s3"]["object"]["key"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    record["awsRegion"].as_str().unwrap_or_default().to_string(),
                ));
            }
            if let Some(receipt) = message["ReceiptHandle"].as_str() {
                sqs(
                    router,
                    case,
                    region,
                    "DeleteMessage",
                    &json!({ "QueueUrl": url, "ReceiptHandle": receipt }),
                )
                .await;
            }
        }
    }
}

/// Look at the queue until it has handed over at least one object-event record, and answer every
/// record it handed over.
async fn awaited_records(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    url: &str,
) -> Vec<(String, String, String, String)> {
    let giving_up_at = Instant::now() + DEADLINE;
    let mut records = Vec::new();
    while records.is_empty() && Instant::now() < giving_up_at {
        records = drained_records(router, case, region, url).await;
        if records.is_empty() {
            tokio::time::sleep(LOOK).await;
        }
    }
    records
}

/// The field of an ARN at `position`, counting from zero over its colon-separated fields.
fn arn_field(case: &str, arn: &str, position: usize) -> String {
    arn.split(':')
        .nth(position)
        .unwrap_or_else(|| panic!("case {case:?}: no field {position} in the ARN {arn:?}"))
        .to_string()
}

/// Every row: the estate deploys in the Region the calls are made in, publishes the addresses it
/// declared, and the object event of a write into the bucket it created reaches the queue it
/// created.
#[tokio::test]
async fn the_declared_estate_deploys_and_notifies_in_the_stacks_own_region() {
    for (index, (case, region)) in ROWS.iter().enumerate() {
        let case = *case;
        let region = *region;
        // One router — and so one store — per row: a bucket's NAME is global to the object
        // store, and every row deploys an estate of its own.
        let router = build_router();
        let stack = format!("notify-estate-{index}");
        let bucket = format!("{stack}-source");

        let settled = deployed(&router, case, region, &stack, &bucket).await;
        let published = output_value(&settled, "BucketName").unwrap_or_default();
        assert_eq!(
            published, bucket,
            "case {case:?}: the stack must report the bucket it created, got {published:?}"
        );
        let queue_url = output_value(&settled, "QueueUrl")
            .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl output, got {settled}"));
        let queue_arn = output_value(&settled, "QueueArn")
            .unwrap_or_else(|| panic!("case {case:?}: no QueueArn output, got {settled}"));
        // The queue the stack created belongs to the Region the stack was deployed in, which is
        // the Region field of its own ARN.
        let queue_region = arn_field(case, &queue_arn, 3);
        assert_eq!(
            queue_region, region,
            "case {case:?}: the declared queue must belong to the stack's Region, got \
             {queue_region:?} in the ARN {queue_arn:?}"
        );

        // The bucket really is there, at the endpoint of the Region the stack was deployed in.
        let head = s3(&router, region, "HEAD", &format!("/{bucket}"), "").await;
        assert_eq!(
            head.status, 200,
            "case {case:?}: HeadBucket({bucket:?}) in {region} must answer 200, got {} with {}",
            head.status, head.body
        );

        // A write into it publishes the object event the declared configuration subscribes to,
        // and the queue the stack declared is what is handed it.
        let written = s3(
            &router,
            region,
            "PUT",
            &format!("/{bucket}/{WRITTEN_KEY}"),
            WRITTEN_BODY,
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: PutObject({bucket:?}, {WRITTEN_KEY:?}) must succeed, got {} with {}",
            written.status, written.body
        );
        let records = awaited_records(&router, case, region, &queue_url).await;
        assert_eq!(
            records.len(),
            1,
            "case {case:?}: the write must reach the declared queue exactly once, got {records:?}"
        );
        let (event_name, notified_bucket, key, record_region) = records[0].clone();
        assert!(
            event_name.starts_with(OBJECT_CREATED),
            "case {case:?}: the record must name an object-created event, got {event_name:?}"
        );
        assert_eq!(
            (notified_bucket.as_str(), key.as_str(), record_region.as_str()),
            (bucket.as_str(), WRITTEN_KEY, region),
            "case {case:?}: the record must name the bucket, the key and the Region of the write, \
             got {records:?}"
        );
    }
}
