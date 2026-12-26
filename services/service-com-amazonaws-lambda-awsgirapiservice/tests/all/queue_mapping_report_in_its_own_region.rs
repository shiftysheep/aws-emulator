// SPDX-License-Identifier: CC0-1.0

//! What an Amazon SQS event source mapping DELIVERS when its resources live in a Region of
//! their own and every request's signature is verified.
//!
//! RULE: `CreateEventSourceMapping` "creates a mapping between an event source and an Lambda
//! function. Lambda reads items from the event source and invokes the function", and a Region is
//! where the resources a client created live rather than a parameter of the delivery — so while a
//! mapping on a queue reports `Enabled`, each waiting message reaches its function as a record of
//! a batch of at most `BatchSize`, and the writes that invocation itself makes with the AWS SDK
//! really happen, in WHICHEVER Region the queue, the function and the bucket were created in and
//! with every request this pipeline makes signed and verified.
//!
//! What this adds to the suites beside it: every other suite over this wiring drives one Region
//! (`us-east-1`, the Region whose buckets carry no `CreateBucketConfiguration.LocationConstraint`
//! at all) on a router with request authentication OFF. Two things are reached only here — a
//! pipeline whose bucket was created with a `LocationConstraint` of its own, which is how a
//! bucket outside that one Region is created ("Buckets in Region us-east-1 have a
//! LocationConstraint of null", `GetBucketLocationOutput$LocationConstraint`), and a delivery
//! whose every request, the handler's OWN SDK call included, is signed as a client signs it and
//! verified as this emulator verifies it.
//!
//! The rows differ along what the rule generalises over: the Region the whole pipeline is created
//! in and addressed at, whether that Region needs a location constraint on the bucket, which
//! published policies carry the queue reads, how many records one batch may hold (`BatchSize`) and
//! how many messages are waiting.
//!
//! Every wait is on a CONDITION with a generous deadline, so a loaded host delays a row instead of
//! deciding it. The suite RUNS a handler, so it takes this target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mapping_bucket_failure_destination::elements;
use crate::event_source_mapping_role_access::{
    form_encode, BASIC_EXECUTION_POLICY, QUEUE_EXECUTION_POLICY, QUEUE_FULL_ACCESS_POLICY,
};

/// The base URL this emulator is reached at, the way the suite that verifies signatures beside
/// this one addresses it: one front door for every service, which the credential scope of each
/// request names the service of.
const BASE: &str = "https://127.0.0.1:9297";

/// Where `CreateFunction` and the configuration read are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `CreateEventSourceMapping` and `GetEventSourceMapping` are bound.
const MAPPINGS_URI: &str = "/2015-03-31/event-source-mappings";

/// The Region IAM is addressed at: its endpoint is global, so a client signs for this Region
/// whichever Region the resources it writes roles for live in.
const IAM_REGION: &str = "us-east-1";

/// The Region whose buckets carry NO location constraint — "Buckets in Region us-east-1 have a
/// LocationConstraint of null" (`GetBucketLocationOutput$LocationConstraint`).
const UNCONSTRAINED_REGION: &str = "us-east-1";

/// The policy AWS publishes for object writes, which is the grant the handler's own report needs.
/// Source: the AWS Managed Policy Reference entry for `AmazonS3FullAccess`.
const OBJECT_WRITER_POLICY: &str = "arn:aws:iam::aws:policy/AmazonS3FullAccess";

/// The environment variables the handler reads the bucket and the key prefix it reports into
/// from.
const REPORT_BUCKET: &str = "REPORT_BUCKET";
/// See [`REPORT_BUCKET`].
const REPORT_PREFIX: &str = "REPORT_PREFIX";

/// The prefix every report object is written under, and the prefix the bucket is listed by.
const PREFIX: &str = "reports/";

/// The runtime and the handler the deployment package below exposes.
const RUNTIME: &str = "python3.12";
/// See [`RUNTIME`]: the module the package holds and the attribute of it that is the handler.
const HANDLER: &str = "lambda_function.handler";

/// The function's own `Timeout`, in seconds, inside the queue's default `VisibilityTimeout` of
/// 30: Lambda takes a queue mapping only while the queue hides a message for at least as long as
/// the function may run.
const FUNCTION_TIMEOUT: i64 = 30;

/// How long a row waits for work the CLOCK owes or a delivery the poller makes, and how often it
/// looks again. Generous, so a loaded host delays a row instead of failing it.
const BUDGET: Duration = Duration::from_secs(90);
/// See [`BUDGET`].
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The `State` a mapping asked for with polling on settles into.
const ENABLED: &str = "Enabled";

/// The handler every row runs: it writes ONE report object per invocation, naming the call it ran
/// in, how many records it was handed and, for each of them, the record's own id, body, message
/// attributes and the receive count the source reports for it — then answers the batch report an
/// Amazon SQS consumer answers.
fn reporting_handler() -> String {
    format!(
        r#"
import json
import os
import uuid

import boto3


def handler(event, context):
    client = boto3.client("s3")
    bucket = os.environ["{REPORT_BUCKET}"]
    prefix = os.environ["{REPORT_PREFIX}"]
    records = event["Records"]
    report = {{
        "request_id": context.aws_request_id,
        "record_count": len(records),
        "records": [
            {{
                "message_id": record["messageId"],
                "body": record["body"],
                "message_attributes": record.get("messageAttributes", {{}}),
                "receive_count": record["attributes"]["ApproximateReceiveCount"],
            }}
            for record in records
        ],
    }}
    client.put_object(
        Bucket=bucket,
        Key=prefix + context.aws_request_id + "-" + uuid.uuid4().hex + ".json",
        Body=json.dumps(report).encode("utf-8"),
    )
    return {{"batchItemFailures": []}}
"#
    )
}

/// What one dispatched request answered.
struct Answered {
    status: u16,
    body: bytes::Bytes,
}

impl Answered {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// AWS Lambda over the SAME engine as Amazon SQS, IAM, the token service and Amazon S3 — the
/// shape `core/router/src/lib.rs` mounts them in — on a router that VERIFIES every request
/// signature, as this emulator serves traffic.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.set_url_base(
        smithy_server_runtime::EndpointUrl::parse(BASE).expect("the test base URL must parse"),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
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
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// The key pair this emulator process publishes: what a client signs with and what this emulator
/// verifies against.
fn published_keys() -> (String, String) {
    let keys = ::emulator_server::request_authentication::SigV4Authenticator::for_this_process();
    (keys.access_key_id.clone(), keys.secret_access_key.clone())
}

/// One request SigV4-signed for `signing_name` in `region` by the workspace's own signer, the way
/// a client signs it, and dispatched to this emulator's one front door.
async fn signed(
    router: &MultiServiceRouter,
    signing_name: &str,
    region: &str,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    payload: Vec<u8>,
) -> Answered {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("{BASE}{uri}"));
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let mut request = builder.body(payload).expect("the test request must build");
    let (key_id, secret) = published_keys();
    ::service_common::in_process_sigv4::sign_in_process_request_as(
        &mut request,
        signing_name,
        region,
        &key_id,
        &secret,
    )
    .await
    .expect("the test request must sign");
    let (parts, body) = request.into_parts();
    let response = router
        .dispatch(http::Request::from_parts(parts, bytes::Bytes::from(body)))
        .await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        body,
    }
}

/// One signed AWS Lambda control-plane call.
async fn lambda(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> Answered {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the request body serializes")
    };
    signed(
        router,
        "lambda",
        region,
        method,
        uri,
        &[("content-type", "application/json")],
        payload,
    )
    .await
}

/// One signed Amazon SQS call, which this service binds as `POST /` with an `X-Amz-Target`.
async fn sqs(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> Answered {
    let target = format!("AmazonSQS.{operation}");
    signed(
        router,
        "sqs",
        region,
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("x-amz-target", &target),
        ],
        serde_json::to_vec(body).expect("the request body serializes"),
    )
    .await
}

/// One signed IAM call: IAM speaks `awsQuery`, so its parameters travel as a form body and its
/// answer comes back as XML.
async fn iam(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> Answered {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    signed(
        router,
        "iam",
        IAM_REGION,
        "POST",
        "/",
        &[("content-type", "application/x-www-form-urlencoded")],
        body.into_bytes(),
    )
    .await
}

/// One signed Amazon S3 call, path-style on this emulator's own front door.
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    uri: &str,
    payload: Vec<u8>,
) -> Answered {
    signed(router, "s3", region, method, uri, &[], payload).await
}

/// Create `bucket` in `region`, through Amazon S3's own `CreateBucket`, and tag it as a client
/// that labels the buckets it writes does: a Region outside the one whose buckets carry none
/// states its `LocationConstraint`, which is the only way a bucket is created there.
async fn given_bucket(router: &MultiServiceRouter, case: &str, region: &str, bucket: &str) {
    let body = if region == UNCONSTRAINED_REGION {
        Vec::new()
    } else {
        format!(
            "<CreateBucketConfiguration><LocationConstraint>{region}</LocationConstraint>\
             </CreateBucketConfiguration>"
        )
        .into_bytes()
    };
    let created = s3(router, region, "PUT", &format!("/{bucket}"), body).await;
    assert!(
        (200..300).contains(&created.status),
        "case {case:?}: expected CreateBucket {bucket:?} in {region} to be served, got {} {}",
        created.status,
        created.text()
    );
    let tagged = s3(
        router,
        region,
        "PUT",
        &format!("/{bucket}?tagging"),
        "<Tagging><TagSet><Tag><Key>purpose</Key><Value>reports</Value></Tag></TagSet></Tagging>"
            .as_bytes()
            .to_vec(),
    )
    .await;
    assert!(
        (200..300).contains(&tagged.status),
        "case {case:?}: expected PutBucketTagging on {bucket:?} to be served, got {} {}",
        tagged.status,
        tagged.text()
    );
}

/// The role every row's function runs as: created through IAM's own `CreateRole` with a trust
/// policy that lets this service assume it, and granted entirely by the managed policies AWS
/// publishes for a queue consumer that writes objects — `attached` says which. Answers the ARN IAM
/// persisted.
async fn given_role(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    attached: &[&str],
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "lambda.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name),
            ("Path", "/"),
            ("AssumeRolePolicyDocument", &trust),
        ],
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected CreateRole {name:?} to answer 200, got {} {}",
        created.status,
        created.text()
    );
    let document = created.text();
    let arn = elements(&document, "Arn")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: CreateRole named no ARN: {document}"));
    for policy in attached.iter().copied() {
        let attached = iam(
            router,
            "AttachRolePolicy",
            &[("RoleName", name), ("PolicyArn", policy)],
        )
        .await;
        assert_eq!(
            attached.status,
            200,
            "case {case:?}: AWS publishes {policy}, so attaching it must be served, got {} {}",
            attached.status,
            attached.text()
        );
    }
    arn
}

/// A queue of `name` in `region`: its URL and the ARN it reports for itself.
async fn given_queue(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
) -> (String, String) {
    let created = sqs(router, region, "CreateQueue", &json!({ "QueueName": name })).await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: expected CreateQueue {name:?} to answer 200, got {} {}",
        created.status,
        created.text()
    );
    let url = created.json()["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: CreateQueue named no QueueUrl: {}", created.text()))
        .to_string();
    let read = sqs(
        router,
        region,
        "GetQueueAttributes",
        &json!({ "QueueUrl": url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: expected GetQueueAttributes to answer 200, got {} {}",
        read.status,
        read.text()
    );
    let arn = read.json()["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the queue reports no QueueArn: {}", read.text()))
        .to_string();
    (url, arn)
}

/// Create the reporting function and wait until it reports `Active`, which is when a mapping on
/// it polls.
async fn given_function(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    name: &str,
    role_arn: &str,
    bucket: &str,
) {
    let created = lambda(
        router,
        region,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": role_arn,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Environment": { "Variables": { REPORT_BUCKET: bucket, REPORT_PREFIX: PREFIX } },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::synchronous_invoke_run::package(&reporting_handler())),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction {name:?} to answer 201, got {} {}",
        created.status,
        created.text()
    );
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = lambda(
            router,
            region,
            "GET",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &Value::Null,
        )
        .await;
        let settled = read.json()["State"].as_str() == Some("Active")
            && read.json()["LastUpdateStatus"].as_str() != Some("InProgress");
        if settled {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the function {name:?} never became Active: {}",
            read.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Wire the queue to the function with polling ON and wait until the mapping reports `Enabled`.
async fn given_enabled_mapping(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    function: &str,
    queue_arn: &str,
    batch_size: i64,
) -> String {
    let created = lambda(
        router,
        region,
        "POST",
        MAPPINGS_URI,
        &json!({
            "FunctionName": function,
            "EventSourceArn": queue_arn,
            "BatchSize": batch_size,
            "Enabled": true,
        }),
    )
    .await;
    assert_eq!(
        created.status,
        202,
        "case {case:?}: expected CreateEventSourceMapping to answer 202, got {} {}",
        created.status,
        created.text()
    );
    let uuid = created.json()["UUID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the created mapping reports no UUID: {}", created.text()))
        .to_string();
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = lambda(
            router,
            region,
            "GET",
            &format!("{MAPPINGS_URI}/{uuid}"),
            &Value::Null,
        )
        .await;
        if read.json()["State"].as_str() == Some(ENABLED) {
            return uuid;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the mapping must settle into {ENABLED}, got {}",
            read.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One report object the handler left: which call wrote it, how many records that call was handed,
/// and each record's body and receive count.
#[derive(Clone, Debug)]
struct Report {
    request_id: String,
    record_count: usize,
    records: Vec<(String, String)>,
}

/// Every report the bucket holds under [`PREFIX`], read through Amazon S3's own `ListObjectsV2`
/// and `GetObject`, so what is counted is what the handler really wrote.
async fn reports(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
) -> Vec<Report> {
    let listed = s3(
        router,
        region,
        "GET",
        &format!("/{bucket}?list-type=2&prefix={}", form_encode(PREFIX)),
        Vec::new(),
    )
    .await;
    assert_eq!(
        listed.status,
        200,
        "case {case:?}: expected ListObjectsV2 on {bucket:?} to answer 200, got {} {}",
        listed.status,
        listed.text()
    );
    let mut held = Vec::new();
    for key in elements(&listed.text(), "Key") {
        let read = s3(router, region, "GET", &format!("/{bucket}/{key}"), Vec::new()).await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected GetObject {key:?} to answer 200, got {} {}",
            read.status,
            read.text()
        );
        let document = read.json();
        let records = document["records"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: {key:?} lists no records: {document}"))
            .iter()
            .map(|record| {
                (
                    record["body"].as_str().unwrap_or_default().to_string(),
                    record["receive_count"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        held.push(Report {
            request_id: document["request_id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: {key:?} names no call: {document}"))
                .to_string(),
            record_count: usize::try_from(document["record_count"].as_u64().unwrap_or_default())
                .unwrap_or(usize::MAX),
            records,
        });
    }
    held
}

/// Which bodies the reports in `held` account for.
fn reported_bodies(held: &[Report]) -> BTreeSet<String> {
    held.iter()
        .flat_map(|report| report.records.iter().map(|(body, _)| body.clone()))
        .collect()
}

/// Read the bucket until every body in `wanted` is accounted for, answering the reports it then
/// holds. The wait is on that CONDITION.
async fn awaited_reports(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    bucket: &str,
    wanted: &[&str],
) -> Vec<Report> {
    let deadline = Instant::now() + BUDGET;
    loop {
        let held = reports(router, case, region, bucket).await;
        let bodies = reported_bodies(&held);
        if wanted.iter().all(|body| bodies.contains(*body)) {
            return held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the polling mapping to have its function report {wanted:?}, \
             the bucket accounts for {bodies:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Wait until the queue `url` addresses holds no message at all: a message leaves it only once the
/// invocation it was handed to succeeded.
async fn awaited_drain(router: &MultiServiceRouter, case: &str, region: &str, url: &str) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let read = sqs(
            router,
            region,
            "GetQueueAttributes",
            &json!({
                "QueueUrl": url,
                "AttributeNames": [
                    "ApproximateNumberOfMessages",
                    "ApproximateNumberOfMessagesNotVisible",
                ],
            }),
        )
        .await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: expected GetQueueAttributes to answer 200, got {} {}",
            read.status,
            read.text()
        );
        let attributes = &read.json()["Attributes"];
        let waiting = attributes["ApproximateNumberOfMessages"].as_str() == Some("0");
        let in_flight = attributes["ApproximateNumberOfMessagesNotVisible"].as_str() == Some("0");
        if waiting && in_flight {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the mapping must delete what its invocations processed, the queue \
             still reports {}",
            read.text()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row: the Region the whole pipeline lives in, how many records one batch may hold and the
/// bodies sent to the source queue.
struct Row {
    case: &'static str,
    region: &'static str,
    batch_size: i64,
    sent: &'static [&'static str],
    /// The managed policies attached to the execution role, which are its ONLY grants.
    attached: &'static [&'static str],
}

/// RULE: while a queue mapping reports `Enabled`, every waiting message reaches its function
/// inside one invocation of at most `BatchSize` records and that invocation's own SDK write really
/// happens, in whichever Region the pipeline's resources were created in and with every request's
/// signature verified.
#[tokio::test]
async fn an_enabled_queue_mapping_reports_its_records_in_its_own_region() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let rows = [
        // The Region whose buckets carry no location constraint, read one record at a time.
        Row {
            case: "the unconstrained Region, one record per batch",
            region: UNCONSTRAINED_REGION,
            batch_size: 1,
            sent: &["own-region-east-1"],
            attached: &[
                BASIC_EXECUTION_POLICY,
                QUEUE_FULL_ACCESS_POLICY,
                OBJECT_WRITER_POLICY,
            ],
        },
        // A Region the bucket had to be constrained into, with more waiting than one batch holds.
        Row {
            case: "a constrained Region, a ceiling below what is waiting",
            region: "us-west-2",
            batch_size: 1,
            sent: &["own-region-west-1", "own-region-west-2"],
            attached: &[
                BASIC_EXECUTION_POLICY,
                QUEUE_FULL_ACCESS_POLICY,
                OBJECT_WRITER_POLICY,
            ],
        },
        // Another constrained Region, with a ceiling above what is waiting.
        Row {
            case: "another constrained Region, a ceiling above what is waiting",
            region: "eu-central-1",
            batch_size: 10,
            sent: &["own-region-central-1", "own-region-central-2"],
            attached: &[QUEUE_EXECUTION_POLICY, OBJECT_WRITER_POLICY],
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let router = emulator();
        let bucket = format!("own-region-reports-{index}");
        given_bucket(&router, case, region, &bucket).await;
        let (url, queue_arn) =
            given_queue(&router, case, region, &format!("own-region-source-{index}")).await;
        let role = given_role(
            &router,
            case,
            &format!("own-region-role-{index}"),
            row.attached,
        )
        .await;
        let function = format!("own-region-reporter-{index}");
        given_function(&router, case, region, &function, &role, &bucket).await;
        let uuid =
            given_enabled_mapping(&router, case, region, &function, &queue_arn, row.batch_size)
                .await;
        assert!(
            !uuid.is_empty(),
            "case {case:?}: the created mapping must report a UUID"
        );

        for body in row.sent {
            let sent = sqs(
                &router,
                region,
                "SendMessage",
                &json!({ "QueueUrl": &url, "MessageBody": body }),
            )
            .await;
            assert_eq!(
                sent.status,
                200,
                "case {case:?}: expected SendMessage to answer 200, got {} {}",
                sent.status,
                sent.text()
            );
        }

        let held = awaited_reports(&router, case, region, &bucket, row.sent).await;

        // Every message sent reached the handler, and nothing else did.
        let bodies = reported_bodies(&held);
        let expected: BTreeSet<String> = row.sent.iter().map(|body| (*body).to_string()).collect();
        assert_eq!(
            bodies, expected,
            "case {case:?}: expected the reports to account for exactly the messages sent, the \
             bucket accounts for {bodies:?}"
        );
        let batch_size = usize::try_from(row.batch_size).unwrap_or(usize::MAX);
        for report in &held {
            // One call was handed the whole of its batch at once, and no more records than the
            // mapping reads in.
            assert_eq!(
                report.record_count,
                report.records.len(),
                "case {case:?}: the call {:?} must report the records it accounted for, got \
                 {report:?}",
                report.request_id
            );
            assert!(
                report.records.len() <= batch_size,
                "case {case:?}: one batch holds at most the mapping's BatchSize of {batch_size} \
                 record(s), and the call {:?} was handed {}: {report:?}",
                report.request_id,
                report.records.len()
            );
            // A message delivered once carries the source's own first receipt count.
            for (body, receive_count) in &report.records {
                assert_eq!(
                    receive_count, "1",
                    "case {case:?}: the record {body:?} was handed over once, so the source must \
                     report an ApproximateReceiveCount of 1, got {receive_count:?}"
                );
            }
        }

        // And the mapping deleted what its invocations processed, so the queue drains.
        awaited_drain(&router, case, region, &url).await;
    }
}
