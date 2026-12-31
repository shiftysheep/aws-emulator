// SPDX-License-Identifier: CC0-1.0

//! The whole S3-event-notification REFERENCE ESTATE one stack declares — a bucket whose
//! `NotificationConfiguration` names an Amazon SQS queue, an Amazon SNS topic and an AWS Lambda
//! function at once, beside the queue policy, the topic policy and the function permission that
//! admit Amazon S3 to each of them — deployed and then driven by one object write.
//!
//! RULE: a bucket's notification configuration is evaluated as ONE set of destination
//! configurations, each judged on its own events, its own key-name filter and the destination's
//! own resource policy — so once a stack that declares such an estate reports `CREATE_COMPLETE`,
//! an object write is published to EVERY destination whose filter admits its key, whatever kind
//! that destination is, and the destinations do not cost each other their delivery.
//!
//! The rows differ along what the rule generalises over: which destination kinds the one container
//! names (the queue alone, the queue and the topic, and all three kinds together) and which
//! destination's prefix the written key falls under (each in turn, and none of them).
//!
//! Each destination carries a prefix of its OWN, which is what the one container admits: "cannot
//! have overlapping suffixes in two rules if the prefixes are overlapping for the same event
//! type" is Amazon S3's own refusal of two rules one object event would reach, and which
//! destination a rule publishes to does not tell two rules apart.
//!
//! Nothing here waits on the wall clock: the stack's terminal status and the asynchronous delivery
//! of an object event are reached by LOOKING AGAIN until they hold, under deadlines that are
//! safety nets rather than measurements.
//!
//! The last test drives the same estate in the configuration the emulator really serves traffic
//! in — request authentication ON, so every call carries the signature this process's published
//! keys produce — and OUTSIDE the default Region, because that is where Amazon S3's judgement of
//! a request's credential scope against the addressed bucket's own Region has something to say.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::callback_signature::sign_with_the_emulators_credentials;
use crate::declared_topic_policy_decides_the_alarm_action::sqs;
use crate::harness::{
    call_in, member, settled_stack, stack_event_reasons, xml_text, AMBIENT_ACCESS_KEY_ID, REGION,
};
use crate::stack_lifecycle::{acknowledging_iam, output_value};
use crate::stack_resource_provisioning::{s3_in, S3Answer};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The service principals Amazon S3 publishes a notification under and Amazon SNS delivers to a
/// subscribed queue under — each the identity the destination's own policy has to admit.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
const SNS_PRINCIPAL: &str = "sns.amazonaws.com";

/// The action Amazon S3 performs on each destination kind, which is what its policy must allow.
const SEND_MESSAGE: &str = "sqs:SendMessage";
const PUBLISH: &str = "sns:Publish";
const INVOKE_FUNCTION: &str = "lambda:InvokeFunction";

/// The event class every declared configuration subscribes to, and the `eventName` prefix the
/// records it publishes carry.
const OBJECT_CREATED_EVENTS: &str = "s3:ObjectCreated:*";
const OBJECT_CREATED: &str = "ObjectCreated:";

/// The prefix each declared destination's key-name filter admits — one per destination, since no
/// two rules of one container may be reached by the same object event — and the prefix the
/// handler writes its marker under, which is outside all of them so the handler's own write
/// cannot re-trigger the configuration.
const QUEUE_PREFIX: &str = "CategoryA/";
const TOPIC_PREFIX: &str = "CategoryB/";
const FUNCTION_PREFIX: &str = "CategoryC/";
const PROCESSED_PREFIX: &str = "processed/";

/// How long a row keeps LOOKING for work the clock owes, and how often it looks again.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long a destination that must be handed NOTHING is looked at before the row concludes
/// nothing came — well past the span the deliveries above it take.
const QUIET_WINDOW: Duration = Duration::from_secs(3);

/// The stack size this suite's own thread carries: the chain under test — CloudFormation into
/// Amazon S3, S3's delivery into SQS, SNS and Lambda, and the handler's own call back into S3 —
/// nests more future than a default test thread's stack holds.
const DEEP_CALL_STACK_BYTES: usize = 32 * 1024 * 1024;

/// The handler the estate deploys: for each record it is handed it writes one marker object,
/// named for the key the event reported, into the bucket the event came from.
const MARKING_HANDLER: &str = r#"
import json
import urllib.parse

import boto3


def handler(event, context):
    s3 = boto3.client("s3")
    marked = []
    for record in event["Records"]:
        bucket = record["s3"]["bucket"]["name"]
        key = urllib.parse.unquote_plus(record["s3"]["object"]["key"])
        if key.startswith("processed/"):
            continue
        s3.put_object(
            Bucket=bucket,
            Key="processed/" + key,
            Body=json.dumps({"key": key}).encode("utf-8"),
        )
        marked.append(key)
    return {"marked": marked}
"#;

/// The services this estate needs, mounted on ONE engine exactly as `core/router/src/lib.rs`
/// mounts them: this service deploys the estate, Amazon S3 evaluates the bucket's configuration
/// and makes the publications, Amazon SQS and Amazon SNS own two of the destinations, AWS Lambda
/// owns the third and runs the handler, IAM answers for its execution role and CloudWatch Logs
/// holds the run's log group.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        engine,
    ));
    router
}

/// Which destination kinds one row's container names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kinds {
    /// A queue configuration alone.
    Queue,
    /// A queue configuration and a topic configuration.
    QueueAndTopic,
    /// All three destination kinds in the one container.
    All,
}

impl Kinds {
    fn names_a_topic(self) -> bool {
        matches!(self, Self::QueueAndTopic | Self::All)
    }

    fn names_a_function(self) -> bool {
        matches!(self, Self::All)
    }
}

/// WHERE the write of one row's key must land: the destination whose own prefix admits it, or
/// nowhere at all for a key no declared filter admits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lands {
    /// On the queue the container names directly.
    Queue,
    /// On the queue the declared topic's own subscription delivers to.
    Topic,
    /// In the marker the declared function writes.
    Function,
    /// Nowhere: no declared filter admits the key.
    Nowhere,
}

/// One row: the destination kinds the container names, the key the row writes, and where that
/// write must land.
struct Row {
    case: &'static str,
    kinds: Kinds,
    key: &'static str,
    lands: Lands,
}

const ROWS: &[Row] = &[
    Row {
        case: "one queue destination, a key under its own prefix",
        kinds: Kinds::Queue,
        key: "CategoryA/order.txt",
        lands: Lands::Queue,
    },
    Row {
        case: "a queue and a topic destination, a key under the topic's prefix",
        kinds: Kinds::QueueAndTopic,
        key: "CategoryB/invoice.txt",
        lands: Lands::Topic,
    },
    Row {
        case: "every destination kind in one container, a key under the function's prefix",
        kinds: Kinds::All,
        key: "CategoryC/manifest.json",
        lands: Lands::Function,
    },
    Row {
        case: "every destination kind in one container, a key under the queue's prefix",
        kinds: Kinds::All,
        key: "CategoryA/second.txt",
        lands: Lands::Queue,
    },
    Row {
        case: "every destination kind in one container, a key under no declared prefix",
        kinds: Kinds::All,
        key: "CategoryD/ignored.json",
        lands: Lands::Nowhere,
    },
];

/// The whole estate's template: the queue and the policy that admits Amazon S3 to it, the topic
/// and the policy that admits Amazon S3 to it beside the queue its own subscription delivers to,
/// the function with its execution role and the permission that admits Amazon S3 to it, and the
/// bucket whose one `NotificationConfiguration` names each declared destination — the bucket
/// ordered after every grant, since Amazon S3 validates each destination as it records the
/// configuration.
fn estate_template(kinds: Kinds) -> String {
    let mut resources = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    let mut depends_on: Vec<Value> = vec![json!("NotifyQueuePolicy")];
    let mut configuration = serde_json::Map::new();

    // One prefix rule per destination, written the way a template spells a key-name filter.
    let filter = |prefix: &str| {
        json!({
            "S3Key": { "Rules": [{ "Name": "prefix", "Value": prefix }] },
        })
    };

    resources.insert("NotifyQueue".to_string(), json!({ "Type": "AWS::SQS::Queue" }));
    resources.insert(
        "NotifyQueuePolicy".to_string(),
        json!({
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
        }),
    );
    outputs.insert(
        "QueueUrl".to_string(),
        json!({ "Value": { "Ref": "NotifyQueue" } }),
    );
    configuration.insert(
        "QueueConfigurations".to_string(),
        json!([{
            "Event": OBJECT_CREATED_EVENTS,
            "Queue": { "Fn::GetAtt": ["NotifyQueue", "Arn"] },
            "Filter": filter(QUEUE_PREFIX),
        }]),
    );

    if kinds.names_a_topic() {
        resources.insert("NotifyTopic".to_string(), json!({ "Type": "AWS::SNS::Topic" }));
        resources.insert(
            "NotifyTopicPolicy".to_string(),
            json!({
                "Type": "AWS::SNS::TopicPolicy",
                "Properties": {
                    "Topics": [{ "Ref": "NotifyTopic" }],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "AllowS3Publish",
                            "Effect": "Allow",
                            "Principal": { "Service": S3_PRINCIPAL },
                            "Action": PUBLISH,
                            "Resource": { "Ref": "NotifyTopic" },
                        }],
                    },
                },
            }),
        );
        resources.insert(
            "TopicQueue".to_string(),
            json!({ "Type": "AWS::SQS::Queue" }),
        );
        resources.insert(
            "TopicQueuePolicy".to_string(),
            json!({
                "Type": "AWS::SQS::QueuePolicy",
                "Properties": {
                    "Queues": [{ "Ref": "TopicQueue" }],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Sid": "AllowTheTopicToSend",
                            "Effect": "Allow",
                            "Principal": { "Service": SNS_PRINCIPAL },
                            "Action": SEND_MESSAGE,
                            "Resource": { "Fn::GetAtt": ["TopicQueue", "Arn"] },
                        }],
                    },
                },
            }),
        );
        resources.insert(
            "TopicSubscription".to_string(),
            json!({
                "Type": "AWS::SNS::Subscription",
                "DependsOn": "TopicQueuePolicy",
                "Properties": {
                    "TopicArn": { "Ref": "NotifyTopic" },
                    "Protocol": "sqs",
                    "Endpoint": { "Fn::GetAtt": ["TopicQueue", "Arn"] },
                },
            }),
        );
        outputs.insert(
            "TopicQueueUrl".to_string(),
            json!({ "Value": { "Ref": "TopicQueue" } }),
        );
        depends_on.push(json!("NotifyTopicPolicy"));
        configuration.insert(
            "TopicConfigurations".to_string(),
            json!([{
                "Event": OBJECT_CREATED_EVENTS,
                "Topic": { "Ref": "NotifyTopic" },
                "Filter": filter(TOPIC_PREFIX),
            }]),
        );
    }

    if kinds.names_a_function() {
        resources.insert(
            "HandlerRole".to_string(),
            json!({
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
                    "Policies": [{
                        "PolicyName": "mark-the-object",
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
            }),
        );
        resources.insert(
            "Handler".to_string(),
            json!({
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Role": { "Fn::GetAtt": ["HandlerRole", "Arn"] },
                    "Timeout": 30,
                    "Code": { "ZipFile": MARKING_HANDLER },
                },
            }),
        );
        resources.insert(
            "InvokePermission".to_string(),
            json!({
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "FunctionName": { "Fn::GetAtt": ["Handler", "Arn"] },
                    "Action": INVOKE_FUNCTION,
                    "Principal": S3_PRINCIPAL,
                },
            }),
        );
        depends_on.push(json!("InvokePermission"));
        configuration.insert(
            "LambdaConfigurations".to_string(),
            json!([{
                "Event": OBJECT_CREATED_EVENTS,
                "Function": { "Fn::GetAtt": ["Handler", "Arn"] },
                "Filter": filter(FUNCTION_PREFIX),
            }]),
        );
    }

    resources.insert(
        "SourceBucket".to_string(),
        json!({
            "Type": "AWS::S3::Bucket",
            "DependsOn": Value::Array(depends_on),
            "Properties": {
                "NotificationConfiguration": Value::Object(configuration),
            },
        }),
    );
    outputs.insert(
        "BucketName".to_string(),
        json!({ "Value": { "Ref": "SourceBucket" } }),
    );

    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// One S3 request of this suite, addressed to the Region every call here is signed for.
async fn s3(router: &MultiServiceRouter, method: &str, path: &str, body: &str) -> S3Answer {
    s3_in(
        router,
        REGION,
        AMBIENT_ACCESS_KEY_ID,
        method,
        path,
        body.as_bytes(),
    )
    .await
}

/// Every object-event record waiting on the queue at `url`, as `(eventName, bucket, key)`, each
/// message deleted as it is read so one delivery is counted once. A record delivered through a
/// topic arrives inside that topic's notification envelope, so both spellings are read.
async fn drained_records(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> Vec<(String, String, String)> {
    let mut found = Vec::new();
    loop {
        let (code, answered) = sqs(
            router,
            "ReceiveMessage",
            &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ReceiveMessage({url:?}) must answer 200, got {code} with {answered}"
        );
        let messages = answered["Messages"].as_array().cloned().unwrap_or_default();
        if messages.is_empty() {
            return found;
        }
        for message in messages {
            let text = message["Body"].as_str().unwrap_or_default();
            let body: Value = serde_json::from_str(text).unwrap_or(Value::Null);
            let carried = match body["Message"].as_str() {
                Some(inner) => serde_json::from_str(inner).unwrap_or(Value::Null),
                None => body,
            };
            for record in carried["Records"].as_array().cloned().unwrap_or_default() {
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
                ));
            }
            if let Some(receipt) = message["ReceiptHandle"].as_str() {
                let (code, answered) = sqs(
                    router,
                    "DeleteMessage",
                    &json!({ "QueueUrl": url, "ReceiptHandle": receipt }),
                )
                .await;
                assert_eq!(
                    code, 200,
                    "case {case:?}: DeleteMessage({url:?}) must answer 200, got {code} with \
                     {answered}"
                );
            }
        }
    }
}

/// Look at the queue at `url` until it has handed over an object-event record or the deadline
/// passes, and answer every record it handed over.
async fn awaited_records(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> Vec<(String, String, String)> {
    let giving_up_at = Instant::now() + DEADLINE;
    let mut records = drained_records(router, case, url).await;
    while records.is_empty() && Instant::now() < giving_up_at {
        tokio::time::sleep(LOOK_AGAIN).await;
        records.extend(drained_records(router, case, url).await);
    }
    records
}

/// Look at the queue at `url` over the QUIET window and answer every record it handed over in
/// it: the reading for a destination that must be handed NOTHING, which is looked at again just
/// as often as one that must be handed something.
async fn quiet_records(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> Vec<(String, String, String)> {
    let giving_up_at = Instant::now() + QUIET_WINDOW;
    let mut records = drained_records(router, case, url).await;
    while records.is_empty() && Instant::now() < giving_up_at {
        tokio::time::sleep(LOOK_AGAIN).await;
        records.extend(drained_records(router, case, url).await);
    }
    records
}

/// Look for the marker the handler writes until it is there or the deadline passes. `expected`
/// says only how long to keep looking: a marker that must appear is waited for under
/// [`DEADLINE`], and one that must NOT appear is looked for over the quiet window.
async fn awaited_marker(
    router: &MultiServiceRouter,
    bucket: &str,
    key: &str,
    expected: bool,
) -> u16 {
    let path = format!("/{bucket}/{PROCESSED_PREFIX}{key}");
    let giving_up_at = Instant::now() + if expected { DEADLINE } else { QUIET_WINDOW };
    let mut answer = s3(router, "HEAD", &path, "").await;
    while answer.status != 200 && Instant::now() < giving_up_at {
        tokio::time::sleep(LOOK_AGAIN).await;
        answer = s3(router, "HEAD", &path, "").await;
    }
    answer.status
}

#[test]
fn every_declared_destination_of_one_bucket_is_handed_the_object_event() {
    std::thread::Builder::new()
        .name("cfn-s3-event-notification-reference-estate".to_string())
        .stack_size(DEEP_CALL_STACK_BYTES)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime")
                .block_on(the_reference_estate())
        })
        .expect("the suite's own thread")
        .join()
        .expect("the suite ran to completion");
}

async fn the_reference_estate() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One router — and so one store — per row: a bucket's name is global to the object
        // store, and every row deploys an estate of its own.
        let router = build_router();
        let stack = format!("refarch-s3ev-estate-{index}");
        let (code, created) = call_in(
            &router,
            REGION,
            "CreateStack",
            &acknowledging_iam(&[
                member("StackName", &stack),
                member("TemplateBody", &estate_template(row.kinds)),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack({stack:?}) must be accepted, got {code} with {created}"
        );
        let settled = settled_stack(case, &router, REGION, &stack).await;
        let reached = xml_text(&settled, "StackStatus").unwrap_or_default();
        if reached != status::CREATE_COMPLETE {
            let reasons = stack_event_reasons(&router, REGION, &stack).await;
            panic!(
                "case {case:?}: the estate must reach {}, got {reached:?}; the stack recorded \
                 {reasons:?}",
                status::CREATE_COMPLETE
            );
        }

        let published = |key: &str| {
            output_value(&settled, key).unwrap_or_else(|| {
                panic!("case {case:?}: the stack must publish {key:?}, got {settled}")
            })
        };
        let bucket = published("BucketName");
        let queue_url = published("QueueUrl");

        let written = s3(
            &router,
            "PUT",
            &format!("/{bucket}/{}", row.key),
            "one record\n",
        )
        .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: PutObject({bucket:?}, {:?}) must succeed, got {} with {}",
            row.key, written.status, written.body
        );

        // WHERE the write must land, and where it must not: every destination the container
        // names is read, so a delivery that reached the wrong one is seen as well as one that
        // reached none.
        let queue_records = match row.lands {
            Lands::Queue => awaited_records(&router, case, &queue_url).await,
            _ => quiet_records(&router, case, &queue_url).await,
        };
        let topic_records = match (row.kinds.names_a_topic(), row.lands) {
            (false, _) => Vec::new(),
            (true, Lands::Topic) => {
                awaited_records(&router, case, &published("TopicQueueUrl")).await
            }
            (true, _) => quiet_records(&router, case, &published("TopicQueueUrl")).await,
        };
        let marker = match (row.kinds.names_a_function(), row.lands) {
            (false, _) => 404,
            (true, lands) => {
                awaited_marker(&router, &bucket, row.key, lands == Lands::Function).await
            }
        };

        let landed = |records: &[(String, String, String)]| {
            records.len() == 1
                && records[0].0.starts_with(OBJECT_CREATED)
                && records[0].1 == bucket
                && records[0].2 == row.key
        };
        let reached = (
            landed(&queue_records),
            landed(&topic_records),
            marker == 200,
        );
        let wanted = match row.lands {
            Lands::Queue => (true, false, false),
            Lands::Topic => (false, true, false),
            Lands::Function => (false, false, true),
            Lands::Nowhere => (false, false, false),
        };
        assert_eq!(
            reached, wanted,
            "case {case:?}: the write of {:?} must land on {:?} alone — the queue was handed \
             {queue_records:?}, the topic's subscriber {topic_records:?}, and HeadObject on the \
             handler's marker answered {marker}",
            row.key, row.lands
        );
    }
}

// ---------------------------------------------------------------------------
// The same estate as the emulator really serves it: every signature verified,
// outside the default Region.
// ---------------------------------------------------------------------------

/// The Region the authenticating pass deploys and drives the estate in: NOT the emulator's
/// default one, because Amazon S3 judges the Region a request's credential scope names against
/// the Region of the bucket it addressed, and that judgement only says something where the two
/// could differ.
const SIGNED_REGION: &str = "us-west-2";

/// The same services on one engine, with request authentication ON — the configuration the
/// emulator serves traffic in, and the only one in which a request's SIGNATURE is judged at all.
fn authenticating_router() -> MultiServiceRouter {
    let mut router = build_router();
    router.set_request_authentication(true);
    router
}

/// One request to `signing_name`'s endpoint in [`SIGNED_REGION`], REALLY signed with this
/// process's own published credential, answered with the status and the body.
async fn signed(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let host = format!("{signing_name}.{SIGNED_REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let mut request = builder
        .body(body.as_bytes().to_vec())
        .expect("a well-formed request");
    sign_with_the_emulators_credentials(
        "the authenticating estate",
        &mut request,
        signing_name,
        SIGNED_REGION,
    );
    let (parts, payload) = request.into_parts();
    let response = router
        .dispatch(http::Request::from_parts(
            parts,
            bytes::Bytes::from(payload),
        ))
        .await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(&response.into_body()).to_string(),
    )
}

/// One signed CloudFormation action over its awsQuery wire.
async fn signed_cfn(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(String, String)],
) -> (u16, String) {
    let mut form = form_urlencoded::Serializer::new(String::new());
    form.append_pair("Action", action);
    form.append_pair("Version", "2010-05-15");
    for (key, value) in members {
        form.append_pair(key, value);
    }
    signed(
        router,
        "cloudformation",
        "POST",
        "/",
        &[("content-type", "application/x-www-form-urlencoded")],
        &form.finish(),
    )
    .await
}

/// One signed Amazon SQS call (`awsJson1_0`, `AmazonSQS.<Operation>`), as the document it
/// answered.
async fn signed_sqs(router: &MultiServiceRouter, operation: &str, request: &Value) -> Value {
    let target = format!("AmazonSQS.{operation}");
    let (status, body) = signed(
        router,
        "sqs",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", &target),
        ],
        &request.to_string(),
    )
    .await;
    assert_eq!(
        status, 200,
        "the signed Amazon SQS {operation} must answer 200, got {status} with {body}"
    );
    serde_json::from_str(&body).unwrap_or(Value::Null)
}

/// The object-event records waiting on the queue at `url`, read and deleted through SIGNED
/// calls — the signed sibling of [`drained_records`].
async fn signed_records(router: &MultiServiceRouter, url: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    loop {
        let answered = signed_sqs(
            router,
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
            let body: Value = serde_json::from_str(text).unwrap_or(Value::Null);
            let carried = match body["Message"].as_str() {
                Some(inner) => serde_json::from_str(inner).unwrap_or(Value::Null),
                None => body,
            };
            for record in carried["Records"].as_array().cloned().unwrap_or_default() {
                found.push((
                    record["eventName"].as_str().unwrap_or_default().to_string(),
                    record["s3"]["object"]["key"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                ));
            }
            if let Some(receipt) = message["ReceiptHandle"].as_str() {
                signed_sqs(
                    router,
                    "DeleteMessage",
                    &json!({ "QueueUrl": url, "ReceiptHandle": receipt }),
                )
                .await;
            }
        }
    }
}

/// Look at the queue at `url` through signed calls until it has handed over a record or the
/// deadline passes.
async fn awaited_signed_records(router: &MultiServiceRouter, url: &str) -> Vec<(String, String)> {
    let giving_up_at = Instant::now() + DEADLINE;
    let mut records = signed_records(router, url).await;
    while records.is_empty() && Instant::now() < giving_up_at {
        tokio::time::sleep(LOOK_AGAIN).await;
        records.extend(signed_records(router, url).await);
    }
    records
}

#[test]
fn the_signed_estate_delivers_each_object_event_outside_the_default_region() {
    std::thread::Builder::new()
        .name("cfn-s3-event-notification-signed-estate".to_string())
        .stack_size(DEEP_CALL_STACK_BYTES)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime")
                .block_on(the_signed_estate())
        })
        .expect("the suite's own thread")
        .join()
        .expect("the suite ran to completion");
}

async fn the_signed_estate() {
    let case = "the whole estate, every signature verified, outside the default Region";
    let router = authenticating_router();
    let stack = "refarch-s3ev-signed-estate";
    let (code, created) = signed_cfn(
        &router,
        "CreateStack",
        &acknowledging_iam(&[
            member("StackName", stack),
            member("TemplateBody", &estate_template(Kinds::All)),
        ]),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack({stack:?}) must be accepted, got {code} with {created}"
    );

    // The stack's terminal status, read through signed calls.
    let giving_up_at = Instant::now() + DEADLINE;
    let mut settled = String::new();
    let mut reached = String::new();
    while Instant::now() < giving_up_at {
        let (code, body) = signed_cfn(&router, "DescribeStacks", &[member("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer 200, got {code} with {body}"
        );
        reached = xml_text(&body, "StackStatus").unwrap_or_default();
        settled = body;
        if reached.ends_with("_COMPLETE") || reached.ends_with("_FAILED") {
            break;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    if reached != status::CREATE_COMPLETE {
        let (_, events) =
            signed_cfn(&router, "DescribeStackEvents", &[member("StackName", stack)]).await;
        panic!(
            "case {case:?}: the estate must reach {}, got {reached:?}; the stack recorded {events}",
            status::CREATE_COMPLETE
        );
    }

    let published = |key: &str| {
        output_value(&settled, key).unwrap_or_else(|| {
            panic!("case {case:?}: the stack must publish {key:?}, got {settled}")
        })
    };
    let bucket = published("BucketName");

    // One write under each destination's own prefix, each through a signed request addressed at
    // the endpoint of the Region the bucket was created in.
    for (prefix, key) in [
        (QUEUE_PREFIX, "CategoryA/signed-order.txt"),
        (TOPIC_PREFIX, "CategoryB/signed-invoice.txt"),
        (FUNCTION_PREFIX, "CategoryC/signed-manifest.json"),
    ] {
        assert!(
            key.starts_with(prefix),
            "case {case:?}: {key:?} must be a key the {prefix:?} rule admits"
        );
        let (code, body) = signed(
            &router,
            "s3",
            "PUT",
            &format!("/{bucket}/{key}"),
            &[("content-type", "text/plain")],
            "one signed record\n",
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: PutObject({bucket:?}, {key:?}) must succeed, got {code} with {body}"
        );
    }

    let on_the_queue = awaited_signed_records(&router, &published("QueueUrl")).await;
    let through_the_topic = awaited_signed_records(&router, &published("TopicQueueUrl")).await;
    let (marker, marker_body) = {
        let path = format!("/{bucket}/{PROCESSED_PREFIX}CategoryC/signed-manifest.json");
        let giving_up_at = Instant::now() + DEADLINE;
        let mut answered = signed(&router, "s3", "HEAD", &path, &[], "").await;
        while answered.0 != 200 && Instant::now() < giving_up_at {
            tokio::time::sleep(LOOK_AGAIN).await;
            answered = signed(&router, "s3", "HEAD", &path, &[], "").await;
        }
        answered
    };

    let keys = |records: &[(String, String)]| -> Vec<String> {
        records
            .iter()
            .filter(|(event, _)| event.starts_with(OBJECT_CREATED))
            .map(|(_, key)| key.clone())
            .collect()
    };
    assert_eq!(
        keys(&on_the_queue),
        vec!["CategoryA/signed-order.txt".to_string()],
        "case {case:?}: the queue destination must be handed the write under its own prefix and \
         no other, got {on_the_queue:?}"
    );
    assert_eq!(
        keys(&through_the_topic),
        vec!["CategoryB/signed-invoice.txt".to_string()],
        "case {case:?}: the topic's subscriber must be handed the write under the topic's own \
         prefix and no other, got {through_the_topic:?}"
    );
    assert_eq!(
        marker, 200,
        "case {case:?}: the write under the function's own prefix must run the function, which \
         marks it under {PROCESSED_PREFIX} — HeadObject answered {marker} with {marker_body}"
    );
}
