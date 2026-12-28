// SPDX-License-Identifier: CC0-1.0

//! A stack deployed OUTSIDE the emulator's default Region, on a router that verifies every
//! signature: the Amazon S3 bucket an AWS Glue crawling pipeline is built on, with the Amazon
//! SQS event queues that feed it.
//!
//! The rule under test: **a call this emulator makes into another of its own services is
//! addressed at that service's endpoint for the REGION the call is signed for** — the host it
//! reaches and the credential scope it carries name one Region — so a stack deployed in any
//! Region creates its resources in that Region's services. Amazon S3 serves a bucket only at
//! the endpoint of the Region it was created in and refuses a request whose scope names another
//! Region than the host does (`AuthorizationHeaderMalformed`), so a provider that addressed one
//! fixed Region's host while signing for the stack's own Region could configure no bucket at
//! all: the create was taken away again and the stack rolled back.
//!
//! That refusal is a judgement on a SIGNATURE, so it is only reachable on a router with request
//! authentication ON — which is how the emulator serves traffic, and how this suite drives it:
//! every call below carries the signature this process's published keys produce, and so does
//! every call CloudFormation makes to Amazon S3, IAM, Amazon SQS and AWS Glue in process while
//! it deploys.
//!
//! Six crates have to agree for the rule to hold (CloudFormation makes the create calls, Amazon
//! SQS answers for the queues and their policies, Amazon S3 for the bucket, its tags and its
//! notification configuration, IAM for the crawl role, AWS Glue for the database and the
//! crawler), so the suite lives here.
//!
//! The rows differ along what the rule generalises over: whether the template names the bucket
//! itself, leaves the deployment to name it, or declares it with no properties at all; which of
//! the stack's queues the bucket notifies and the crawler reads; and whether the crawler
//! declares a dead-letter queue beside its event queue.
//!
//! The stack's clock is never waited for: its due instants are pulled into the past and an
//! ordinary (signed) read materialises each transition.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::ComAmazonawsCloudformationCloudformationState;
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_iam_authorized_invoke::BOOT_STACK_SIZE;
use crate::query_wire::{form_encode, opt_element, outputs_of};

/// The Region every stack here is deployed in: NOT the emulator's default one, because the rule
/// is about the endpoint a call signed for a Region reaches.
const REGION: &str = "us-west-2";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The logical ids the template gives the resources it declares.
const QUEUE_ONE: &str = "EventQueueOne";
const QUEUE_TWO: &str = "EventQueueTwo";
const BUCKET: &str = "DataBucket";
const ROLE: &str = "CrawlerRole";
const DATABASE: &str = "CatalogDatabase";
const CRAWLER: &str = "CatalogCrawler";

/// How many settling rounds a stack is given to reach a terminal status. Generous: each round
/// materialises one level of the declaration's dependency chain, and no round waits for the
/// wall clock.
const SETTLING_ROUNDS: usize = 200;

/// How far into the past a due instant is pulled, so the next read finds it due however coarse
/// the host clock is.
const ALREADY_DUE: Duration = Duration::from_secs(1);

/// The trust policy the crawl role carries: AWS Glue has to be able to assume the role a crawl
/// runs as.
const GLUE_TRUST_POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Principal\":{\"Service\":\"glue.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}";

/// How a row's template declares the bucket the pipeline is built on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BucketForm {
    /// `BucketName` stated by the template.
    Named,
    /// No `BucketName`, so the deployment mints one.
    Generated,
    /// No `Properties` member at all — the smallest legal declaration of the type.
    Bare,
}

/// The whole emulator, assembled as the production entrypoint assembles it, on one engine, with
/// request authentication ON and the key pair that publishes.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    key_id: String,
    secret: String,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
        router.set_request_authentication(true);
        let published = ::emulator_server::SigV4Authenticator::minted_credentials()
            .expect("turning authentication on publishes this process's keys");
        Self {
            router,
            engine,
            key_id: published.access_key_id.clone(),
            secret: published.secret_access_key.clone(),
        }
    }

    /// One SIGNED call to the service `signing_name`, as an SDK client sends one.
    async fn call(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> (u16, String) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", &host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let built = builder.body(body).expect("a well-formed request");
        let signed = crate::sigv4_request_signing::signed_request(
            built,
            signing_name,
            REGION,
            &self.key_id,
            &self.secret,
        );
        let (parts, payload) = signed.into_parts();
        let response = self
            .router
            .dispatch(http::Request::from_parts(parts, Bytes::from(payload)))
            .await;
        (
            response.status().as_u16(),
            String::from_utf8_lossy(response.body()).to_string(),
        )
    }

    /// One CloudFormation operation over its awsQuery wire.
    async fn cloudformation(&self, action: &str, members: &[(&str, &str)]) -> (u16, String) {
        let mut body = format!("Action={action}&Version=2010-05-15");
        for (key, value) in members {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        self.call(
            "cloudformation",
            "POST",
            "/",
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        )
        .await
    }

    /// One AWS Glue operation over its awsJson1_1 wire.
    async fn glue(&self, operation: &str, body: &Value) -> (u16, Value) {
        let target = format!("AWSGlue.{operation}");
        let (status, answer) = self
            .call(
                "glue",
                "POST",
                "/",
                &[
                    ("content-type", "application/x-amz-json-1.1"),
                    ("x-amz-target", &target),
                ],
                serde_json::to_vec(body).expect("the request body serializes"),
            )
            .await;
        (
            status,
            serde_json::from_str(&answer).unwrap_or(Value::Null),
        )
    }

    /// Make every stack transition this store owes due NOW, so the read that follows
    /// materialises it.
    fn make_every_transition_due(&self) {
        let state = self
            .engine
            .state::<ComAmazonawsCloudformationCloudformationState>();
        let mut held = state.lock();
        let due = SystemTime::now() - ALREADY_DUE;
        for stack in &mut held.stacks {
            if let Some(pending) = stack.pending.as_mut() {
                pending.due_at = due;
            }
        }
    }

    /// Drive `stack_name` to a terminal status and answer it.
    async fn settled_status(&self, case: &str, stack_name: &str) -> String {
        for _ in 0..SETTLING_ROUNDS {
            self.make_every_transition_due();
            let (_, described) = self
                .cloudformation("DescribeStacks", &[("StackName", stack_name)])
                .await;
            let reported = opt_element(&described, "StackStatus").unwrap_or_default();
            if reported.ends_with("_COMPLETE") || reported.ends_with("_FAILED") {
                return reported;
            }
        }
        panic!("case {case:?}: the stack never reached a terminal status");
    }

    /// Every resource failure the stack's event stream carries, which is what a deployment that
    /// did not complete is diagnosed from.
    async fn failure_reasons(&self, stack_name: &str) -> String {
        let (_, events) = self
            .cloudformation("DescribeStackEvents", &[("StackName", stack_name)])
            .await;
        events
            .split("<member>")
            .filter(|event| event.contains("_FAILED"))
            .map(|event| {
                format!(
                    "{} {}: {}",
                    opt_element(event, "LogicalResourceId").unwrap_or_default(),
                    opt_element(event, "ResourceStatus").unwrap_or_default(),
                    opt_element(event, "ResourceStatusReason").unwrap_or_default()
                )
            })
            .collect::<Vec<String>>()
            .join(" | ")
    }
}

/// The queue policy one queue carries: Amazon S3 may send this queue the notifications of the
/// account's own buckets, and nothing else may.
fn queue_policy(queue: &str) -> Value {
    json!({
        "Type": "AWS::SQS::QueuePolicy",
        "Properties": {
            "Queues": [{ "Ref": queue }],
            "PolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Principal": { "Service": "s3.amazonaws.com" },
                    "Action": "sqs:SendMessage",
                    "Resource": { "Fn::GetAtt": [queue, "Arn"] },
                    "Condition": { "ArnLike": { "aws:SourceArn": "arn:aws:s3:::*" } },
                }],
            },
        },
    })
}

/// The template one row deploys: both queues with their policies, the bucket the row declares,
/// the crawl role, the catalog database and the event-mode crawler over the bucket's `data/`
/// prefix.
fn template(
    stack: &str,
    database: &str,
    crawler: &str,
    notifying: &str,
    dlq: Option<&str>,
    bucket_form: BucketForm,
) -> String {
    let mut target = json!({
        "Path": { "Fn::Sub": format!("s3://${{{BUCKET}}}/data/") },
        "EventQueueArn": { "Fn::GetAtt": [notifying, "Arn"] },
    });
    if let Some(dlq) = dlq {
        target["DlqEventQueueArn"] = json!({ "Fn::GetAtt": [dlq, "Arn"] });
    }
    let mut bucket = json!({
        "Type": "AWS::S3::Bucket",
        "DependsOn": ["EventQueueOnePolicy", "EventQueueTwoPolicy"],
    });
    if bucket_form != BucketForm::Bare {
        let mut properties = serde_json::Map::new();
        if bucket_form == BucketForm::Named {
            properties.insert("BucketName".to_string(), json!(format!("{stack}-data")));
        }
        properties.insert(
            "NotificationConfiguration".to_string(),
            json!({
                "QueueConfigurations": [{
                    "Event": "s3:ObjectCreated:*",
                    "Queue": { "Fn::GetAtt": [notifying, "Arn"] },
                }],
            }),
        );
        bucket["Properties"] = Value::Object(properties);
    }
    json!({
        "Description": "an Amazon S3 bucket notifying an AWS Glue crawler through Amazon SQS",
        "Resources": {
            QUEUE_ONE: { "Type": "AWS::SQS::Queue", "Properties": {} },
            QUEUE_TWO: { "Type": "AWS::SQS::Queue", "Properties": {} },
            "EventQueueOnePolicy": queue_policy(QUEUE_ONE),
            "EventQueueTwoPolicy": queue_policy(QUEUE_TWO),
            BUCKET: bucket,
            ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument":
                        serde_json::from_str::<Value>(GLUE_TRUST_POLICY)
                            .expect("the trust policy is a document"),
                    "Policies": [{
                        "PolicyName": "crawl-the-event-queue",
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [
                                {
                                    "Effect": "Allow",
                                    "Action": [
                                        "sqs:ReceiveMessage",
                                        "sqs:DeleteMessage",
                                        "sqs:GetQueueAttributes",
                                        "sqs:GetQueueUrl",
                                    ],
                                    "Resource": [
                                        { "Fn::GetAtt": [QUEUE_ONE, "Arn"] },
                                        { "Fn::GetAtt": [QUEUE_TWO, "Arn"] },
                                    ],
                                },
                                {
                                    "Effect": "Allow",
                                    "Action": ["s3:GetObject", "s3:ListBucket"],
                                    "Resource": [
                                        { "Fn::GetAtt": [BUCKET, "Arn"] },
                                        { "Fn::Sub": format!("${{{BUCKET}.Arn}}/*") },
                                    ],
                                },
                            ],
                        },
                    }],
                },
            },
            DATABASE: {
                "Type": "AWS::Glue::Database",
                "Properties": {
                    "CatalogId": ACCOUNT,
                    "DatabaseInput": { "Name": database },
                },
            },
            CRAWLER: {
                "Type": "AWS::Glue::Crawler",
                "DependsOn": [DATABASE],
                "Properties": {
                    "Name": crawler,
                    "Role": { "Fn::GetAtt": [ROLE, "Arn"] },
                    "DatabaseName": { "Ref": DATABASE },
                    "Targets": { "S3Targets": [target] },
                    "RecrawlPolicy": { "RecrawlBehavior": "CRAWL_EVENT_MODE" },
                    "SchemaChangePolicy": {
                        "UpdateBehavior": "UPDATE_IN_DATABASE",
                        "DeleteBehavior": "LOG",
                    },
                },
            },
        },
        "Outputs": {
            "QueueOneUrl": { "Value": { "Ref": QUEUE_ONE } },
            "QueueTwoUrl": { "Value": { "Ref": QUEUE_TWO } },
            "BucketName": { "Value": { "Ref": BUCKET } },
        },
    })
    .to_string()
}

/// RULE: a stack deployed outside the emulator's default Region reaches `CREATE_COMPLETE`, and
/// every resource it declared is afterwards readable from the service that owns it — because
/// each in-process create was addressed at that service's endpoint for the Region the stack was
/// deployed in.
#[test]
fn a_stack_outside_the_default_region_deploys_its_bucket_queue_and_crawler() {
    std::thread::Builder::new()
        .name("cfn-regional-bucket-pipeline".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a current-thread runtime");
            runtime.block_on(drive());
        })
        .expect("the sized thread starts")
        .join()
        .expect("the suite runs to completion");
}

/// Deploy every row of the table and assert what each deployment left behind.
async fn drive() {
    let emulator = Emulator::new();

    // (case, the queue the bucket notifies and the crawler reads, the crawler's dead-letter
    // queue, how the template declares the bucket)
    let rows: &[(&str, &str, Option<&str>, BucketForm)] = &[
        (
            "a bucket the template names",
            QUEUE_ONE,
            None,
            BucketForm::Named,
        ),
        (
            "a bucket whose name the deployment mints",
            QUEUE_TWO,
            None,
            BucketForm::Generated,
        ),
        (
            "a bucket declared with no properties, beside a dead-letter queue",
            QUEUE_ONE,
            Some(QUEUE_TWO),
            BucketForm::Bare,
        ),
    ];
    for (index, (case, notifying, dlq, bucket_form)) in rows.iter().enumerate() {
        let stack_name = format!("event-mode-crawl-{index}");
        let database = format!("catalog_{index}");
        let crawler = format!("event-crawler-{index}");
        let body = template(
            &stack_name,
            &database,
            &crawler,
            notifying,
            *dlq,
            *bucket_form,
        );
        let (status, answer) = emulator
            .cloudformation(
                "CreateStack",
                &[
                    ("StackName", &stack_name),
                    ("TemplateBody", &body),
                    ("Capabilities.member.1", "CAPABILITY_IAM"),
                    ("Capabilities.member.2", "CAPABILITY_NAMED_IAM"),
                    // A stack-level tag, which CloudFormation gives every resource it creates:
                    // the bucket's own tagging call is one more call into Amazon S3 that the
                    // stack's Region has to reach.
                    ("Tags.member.1.Key", "Pipeline"),
                    ("Tags.member.1.Value", "event-mode-crawl"),
                ],
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {answer}"
        );

        let reported = emulator.settled_status(case, &stack_name).await;
        assert_eq!(
            reported,
            "CREATE_COMPLETE",
            "case {case:?}: expected the stack to deploy, got {reported} with the failures {:?}",
            emulator.failure_reasons(&stack_name).await
        );

        // The bucket the stack reports is one Amazon S3 holds AT THE STACK'S OWN REGION: a HEAD
        // of it at that endpoint is served rather than refused or redirected.
        let (_, described) = emulator
            .cloudformation("DescribeStacks", &[("StackName", &stack_name)])
            .await;
        let outputs = outputs_of(&described);
        let bucket = outputs.get("BucketName").cloned().unwrap_or_default();
        assert!(
            !bucket.is_empty(),
            "case {case:?}: expected the stack to publish the bucket it created, got {outputs:?}"
        );
        let (status, answer) = emulator
            .call("s3", "HEAD", &format!("/{bucket}"), &[], Vec::new())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon S3 to serve the bucket {bucket:?} in {REGION}, got \
             {status} with {answer}"
        );

        // ...and the crawler is one AWS Glue holds, reading the queue the template pointed it
        // at.
        let notified_url = outputs
            .get(match *notifying {
                QUEUE_TWO => "QueueTwoUrl",
                _ => "QueueOneUrl",
            })
            .cloned()
            .unwrap_or_default();
        let notified_name = notified_url
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();
        assert!(
            !notified_name.is_empty(),
            "case {case:?}: expected the stack to publish its queue urls, got {outputs:?}"
        );
        let (status, held) = emulator
            .glue("GetCrawler", &json!({ "Name": crawler.clone() }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected AWS Glue to hold the crawler {crawler:?}, got {status} with \
             {held}"
        );
        let target = held
            .pointer("/Crawler/Targets/S3Targets/0")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            target.get("EventQueueArn").and_then(Value::as_str),
            Some(format!("arn:aws:sqs:{REGION}:{ACCOUNT}:{notified_name}").as_str()),
            "case {case:?}: expected the crawler to read the queue the bucket notifies, got \
             {target}"
        );
    }
}
