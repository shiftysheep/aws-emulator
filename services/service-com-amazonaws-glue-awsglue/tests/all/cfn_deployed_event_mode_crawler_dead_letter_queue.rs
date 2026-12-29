// SPDX-License-Identifier: CC0-1.0

//! An event-mode Glue crawler whose whole estate is DEPLOYED as one CloudFormation stack: the
//! bucket, the event queue, the dead-letter queue its `RedrivePolicy` names, the policy that admits
//! the object store's publication, the crawl role, the catalog database and the crawler itself.
//!
//! RULE: a crawl of a crawler whose `RecrawlPolicy$RecrawlBehavior` is `CRAWL_EVENT_MODE` receives
//! and DELETES every message waiting on each Amazon S3 target's `EventQueueArn` — including one no
//! object change can be read out of, which its first delivery drains, so it never exhausts the
//! queue's own `RedrivePolicy` whatever `maxReceiveCount` that policy states — publishes nothing to
//! the `DlqEventQueueArn` queue beside it, catalogues the folders the readable notifications named,
//! and comes to rest with the crawler back in `READY` carrying that crawl's `LastCrawlInfo$Status`
//! `SUCCEEDED`. How the crawler was DECLARED makes no difference to any of it: a crawler a stack
//! provisioned crawls exactly as one a client created call by call does.
//!
//! Sources: `S3Target$EventQueueArn` ("a valid Amazon SQS ARN"), `S3Target$DlqEventQueueArn` ("a
//! valid Amazon dead-letter SQS ARN"), `RecrawlPolicy$RecrawlBehavior` `CRAWL_EVENT_MODE`
//! ("crawling only the changes identified by Amazon S3 events"); the per-message behaviour is
//! recorded, which this suite drives rather than quotes.
//!
//! It is this crate's suite because every service the stack reaches is one this crate already
//! mounts beside Glue — CloudFormation, IAM, Amazon S3 and Amazon SQS — and the rule under test is
//! the Glue crawler's. It carries what the router's own
//! `cloudformation_deployed_crawler_dead_letter_queue` suite drove before it, which that crate's
//! one integration-test target no longer has the link budget for.
//!
//! The rows differ along what the rule generalises over: the `maxReceiveCount` the event queue's
//! redrive policy states (one delivery, several, and the ceiling a policy may state) and the FORM of
//! the body the crawl can read no object change out of. Every readable change is published by the
//! BUCKET itself, through the notification configuration the stack declared.
//!
//! Nothing here waits for a span or asserts on elapsed time: each stage polls for the CONDITION the
//! rule states, under a deadline far above what it takes.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_sdk_sqs::types::QueueAttributeName;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{ok, REGION};

/// The logical ids the template declares, which are also what its outputs are published under.
const DEAD_LETTER_QUEUE: &str = "CrawlerEventDeadLetterQueue";
/// See [`DEAD_LETTER_QUEUE`].
const EVENT_QUEUE: &str = "CrawlerEventQueue";
/// See [`DEAD_LETTER_QUEUE`].
const EVENT_QUEUE_POLICY: &str = "CrawlerEventQueuePolicy";
/// See [`DEAD_LETTER_QUEUE`].
const DATA_BUCKET: &str = "DataBucket";
/// See [`DEAD_LETTER_QUEUE`].
const CRAWLER_ROLE: &str = "CrawlerRole";
/// See [`DEAD_LETTER_QUEUE`].
const CATALOG_DATABASE: &str = "CatalogDatabase";
/// See [`DEAD_LETTER_QUEUE`].
const CRAWLER: &str = "EventModeCrawler";

/// The outputs the stack publishes, which are the handles a client that deployed it holds.
const EVENT_QUEUE_URL_OUTPUT: &str = "CrawlerEventQueueUrl";
/// See [`EVENT_QUEUE_URL_OUTPUT`].
const DEAD_LETTER_URL_OUTPUT: &str = "CrawlerEventDeadLetterQueueUrl";
/// See [`EVENT_QUEUE_URL_OUTPUT`].
const CRAWLER_OUTPUT: &str = "EventModeCrawlerName";
/// See [`EVENT_QUEUE_URL_OUTPUT`].
const DATABASE_OUTPUT: &str = "CatalogDatabaseName";

/// The include path the crawler's one Amazon S3 target names, relative to the bucket.
const INCLUDE_PATH: &str = "data/";

/// The table the include path's data is catalogued as: the objects sit directly under the partition
/// folders of the include path, so the include path is the dataset.
const TABLE: &str = "data";

/// The partition the first (full listing) crawl finds, and the one the published change adds.
const FIRST_PARTITION: &str = "2024-01-01";
/// See [`FIRST_PARTITION`].
const SECOND_PARTITION: &str = "2024-01-02";
/// The data each partition's object holds.
const PARTITION_DATA: &str = "id,name\n1,ann\n";

/// The event class the stack's notification configuration subscribes to.
const OBJECT_CREATED: &str = "s3:ObjectCreated:*";

/// The principal the event queue's policy admits the publication from, and the call it admits.
const S3_PRINCIPAL: &str = "s3.amazonaws.com";
/// See [`S3_PRINCIPAL`].
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The Amazon SQS calls an event-mode crawl makes on the queues its targets name, which the crawl
/// role has to be granted for the crawler to be created at all. Written out here rather than
/// imported from the implementation, so a wrong constant there cannot make this suite pass.
const SQS_ACTIONS: [&str; 3] = [
    "sqs:ReceiveMessage",
    "sqs:GetQueueAttributes",
    "sqs:DeleteMessage",
];

/// The trust policy the crawl role carries: AWS Glue has to be able to assume it.
const TRUST_POLICY: &str = "{\"Version\":\"2012-10-17\",\"Statement\":[{\"Effect\":\"Allow\",\
     \"Principal\":{\"Service\":\"glue.amazonaws.com\"},\"Action\":\"sts:AssumeRole\"}]}";

/// How long a stage polls for the condition it waits on, and how often it looks. Generous on
/// purpose: every condition polled for is a state a service reports, never an elapsed time, and
/// this suite stands up a whole estate per row — so the deadline leaves room for a host running
/// the rest of the workspace's tests beside it, where a stage takes many times what it does on an
/// idle one. A passing run never waits for it: each stage returns as soon as its condition holds.
const POLL_DEADLINE: Duration = Duration::from_secs(600);
/// See [`POLL_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long the dead-letter probe LONG-POLLS for a message to appear on it, which is the shape a
/// client asserting a queue stays empty uses (`ReceiveMessage$WaitTimeSeconds`).
const DEAD_LETTER_POLL_SECONDS: i32 = 1;

/// How much stack one row's deployment is given: the CloudFormation provisioning walk and the
/// Smithy request walks it drives are deep async state machines, so the suite runs on a thread
/// sized for them rather than on the default test thread (the router's own cross-service suites
/// size their thread the same way).
const SUITE_STACK_BYTES: usize = 64 * 1024 * 1024;

/// One FORM of a body the crawl can read no object change out of.
#[derive(Debug, Clone, Copy)]
enum Unreadable {
    /// A JSON document that is no notification — the shape the recorded flow queues.
    NotANotification,
    /// Text that is no JSON document at all.
    NotJson,
    /// The `Records` envelope with a record whose `s3` names no object.
    RecordWithoutObject,
}

impl Unreadable {
    /// The body this form is queued as.
    fn body(self) -> String {
        match self {
            Self::NotANotification => {
                json!({ "not_an_s3_event": true, "marker": "deployed-probe" }).to_string()
            }
            Self::NotJson => "this is not an object change notification".to_string(),
            Self::RecordWithoutObject => json!({
                "Records": [{ "eventSource": "aws:s3", "s3": { "configurationId": "one" } }],
            })
            .to_string(),
        }
    }
}

/// One row of the table.
struct Row {
    case: &'static str,
    /// What distinguishes this row's names in the one emulator each row stands up.
    label: &'static str,
    /// The `maxReceiveCount` the event queue's own `RedrivePolicy` states.
    max_receive_count: u32,
    /// The body the row queues beside the change the bucket publishes.
    queued: Unreadable,
}

/// The rows: the redrive policy's ceiling and the unreadable body's form.
const ROWS: &[Row] = &[
    Row {
        case: "a JSON document that is no notification, under one allowed delivery",
        label: "one",
        max_receive_count: 1,
        queued: Unreadable::NotANotification,
    },
    Row {
        case: "a body that is no JSON at all, under three allowed deliveries",
        label: "three",
        max_receive_count: 3,
        queued: Unreadable::NotJson,
    },
    Row {
        case: "a Records envelope naming no object, at the ceiling a policy may state",
        label: "ceiling",
        max_receive_count: 1_000,
        queued: Unreadable::RecordWithoutObject,
    },
];

/// The names one row's estate is deployed under, each carrying the row's label so no row can see
/// what another wrote.
struct Names {
    stack: String,
    bucket: String,
    event_queue: String,
    dead_letter_queue: String,
    database: String,
    crawler: String,
}

impl Names {
    fn of(label: &str) -> Self {
        Self {
            stack: format!("glue-crawler-dlq-{label}"),
            bucket: format!("glue-crawler-dlq-lake-{label}"),
            event_queue: format!("glue-crawler-dlq-events-{label}"),
            dead_letter_queue: format!("glue-crawler-dlq-dead-{label}"),
            database: format!("glue_crawler_dlq_{label}_db"),
            crawler: format!("glue-crawler-dlq-{label}"),
        }
    }
}

/// An emulator with this service, CloudFormation, IAM, Amazon S3 and Amazon SQS on ONE shared
/// engine: the stack makes every create through the service that owns the resource, the bucket
/// publishes its notifications to the queue that service holds, and the crawl reads and consumes
/// both over the emulator's own in-process callback.
fn emulator_with_a_stack() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::wire::emulator_on(Arc::clone(&engine));
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// The CloudFormation client a row deploys through, over the emulator's own in-process callback.
fn cloudformation_client(router: &MultiServiceRouter) -> aws_sdk_cloudformation::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    let config = aws_sdk_cloudformation::Config::builder()
        .behavior_version(aws_sdk_cloudformation::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(aws_sdk_cloudformation::config::Region::new(REGION))
        .endpoint_url(format!("https://cloudformation.{REGION}.amazonaws.com"))
        .retry_config(aws_sdk_cloudformation::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_cloudformation::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_cloudformation::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            aws_sdk_cloudformation::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    aws_sdk_cloudformation::Client::from_conf(config)
}

/// The `Policies` list the crawl role carries: the Amazon S3 calls a crawl makes over the data, and
/// the queue calls an event-mode crawl makes — granted on BOTH queues the target names, because a
/// crawler whose role the account's records do not admit them on is refused at the create.
fn crawl_policies(names: &Names) -> Value {
    json!([{
        "PolicyName": format!("crawl-{}", names.label_of_stack()),
        "PolicyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Effect": "Allow",
                    "Action": ["s3:ListBucket", "s3:GetObject"],
                    "Resource": ["arn:aws:s3:::*", "arn:aws:s3:::*/*"],
                },
                {
                    "Effect": "Allow",
                    "Action": SQS_ACTIONS,
                    "Resource": [
                        { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] },
                        { "Fn::GetAtt": [DEAD_LETTER_QUEUE, "Arn"] },
                    ],
                },
            ],
        },
    }])
}

impl Names {
    /// The stack's own name, which the role's inline policy is named after so two rows deployed on
    /// one account cannot collide.
    fn label_of_stack(&self) -> &str {
        &self.stack
    }
}

/// The template one row deploys. The bucket is declared `DependsOn` the queue policy because its
/// notification destination is validated against the policy in force, and the crawler `DependsOn`
/// the bucket because its target is data it merely references.
fn template(names: &Names, max_receive_count: u32) -> String {
    let trust: Value = serde_json::from_str(TRUST_POLICY).expect("the trust policy is a document");
    json!({
        "Description": "an event-mode Glue crawler with a dead-letter queue beside its event queue",
        "Resources": {
            DEAD_LETTER_QUEUE: {
                "Type": "AWS::SQS::Queue",
                "Properties": { "QueueName": names.dead_letter_queue },
            },
            EVENT_QUEUE: {
                "Type": "AWS::SQS::Queue",
                "Properties": {
                    "QueueName": names.event_queue,
                    "RedrivePolicy": {
                        "deadLetterTargetArn": { "Fn::GetAtt": [DEAD_LETTER_QUEUE, "Arn"] },
                        "maxReceiveCount": max_receive_count,
                    },
                },
            },
            EVENT_QUEUE_POLICY: {
                "Type": "AWS::SQS::QueuePolicy",
                "Properties": {
                    "Queues": [{ "Ref": EVENT_QUEUE }],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": S3_PRINCIPAL },
                            "Action": SEND_MESSAGE,
                            "Resource": { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] },
                        }],
                    },
                },
            },
            DATA_BUCKET: {
                "Type": "AWS::S3::Bucket",
                "DependsOn": [EVENT_QUEUE_POLICY],
                "Properties": {
                    "BucketName": names.bucket,
                    "NotificationConfiguration": {
                        "QueueConfigurations": [{
                            "Queue": { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] },
                            "Event": OBJECT_CREATED,
                        }],
                    },
                },
            },
            CRAWLER_ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": trust,
                    "Policies": crawl_policies(names),
                },
            },
            CATALOG_DATABASE: {
                "Type": "AWS::Glue::Database",
                "Properties": { "DatabaseInput": { "Name": names.database } },
            },
            CRAWLER: {
                "Type": "AWS::Glue::Crawler",
                "DependsOn": [DATA_BUCKET],
                "Properties": {
                    "Name": names.crawler,
                    "Role": { "Fn::GetAtt": [CRAWLER_ROLE, "Arn"] },
                    "DatabaseName": { "Ref": CATALOG_DATABASE },
                    "Targets": {
                        "S3Targets": [{
                            "Path": format!("s3://{}/{INCLUDE_PATH}", names.bucket),
                            "EventQueueArn": { "Fn::GetAtt": [EVENT_QUEUE, "Arn"] },
                            "DlqEventQueueArn": {
                                "Fn::GetAtt": [DEAD_LETTER_QUEUE, "Arn"]
                            },
                        }],
                    },
                    "RecrawlPolicy": { "RecrawlBehavior": "CRAWL_EVENT_MODE" },
                    "SchemaChangePolicy": {
                        "UpdateBehavior": "UPDATE_IN_DATABASE",
                        "DeleteBehavior": "LOG",
                    },
                },
            },
        },
        "Outputs": {
            EVENT_QUEUE_URL_OUTPUT: { "Value": { "Ref": EVENT_QUEUE } },
            DEAD_LETTER_URL_OUTPUT: { "Value": { "Ref": DEAD_LETTER_QUEUE } },
            CRAWLER_OUTPUT: { "Value": { "Ref": CRAWLER } },
            DATABASE_OUTPUT: { "Value": { "Ref": CATALOG_DATABASE } },
        },
    })
    .to_string()
}

/// Poll `look` until it answers `true`, or the deadline passes — the CONDITION, never a span.
async fn poll_until<F, Fut>(mut look: F) -> bool
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        if look().await {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Deploy the row's template and answer the outputs the stack published, once it reports a terminal
/// status — polled for, because the stack reaches it on its own clock.
async fn deploy(
    router: &MultiServiceRouter,
    case: &str,
    names: &Names,
    max_receive_count: u32,
) -> Vec<(String, String)> {
    let client = cloudformation_client(router);
    client
        .create_stack()
        .stack_name(&names.stack)
        // "If your stack template contains IAM resources ... you must specify CAPABILITY_IAM."
        .capabilities(aws_sdk_cloudformation::types::Capability::CapabilityIam)
        .template_body(template(names, max_receive_count))
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the stack must be accepted: {error:?}"));

    // References, so each look of the poll borrows them rather than the first one moving them.
    let asked = &client;
    let stack_name = names.stack.as_str();
    let settled = poll_until(|| async move {
        described_stack(asked, case, stack_name)
            .await
            .stack_status()
            .is_some_and(|status| status.as_str().ends_with("_COMPLETE"))
    })
    .await;
    let stack = described_stack(asked, case, stack_name).await;
    assert!(
        settled,
        "case {case:?}: expected the stack to deploy, it reports {:?} ({:?})",
        stack.stack_status(),
        stack.stack_status_reason()
    );
    stack
        .outputs()
        .iter()
        .filter_map(|output| {
            Some((
                output.output_key()?.to_string(),
                output.output_value()?.to_string(),
            ))
        })
        .collect()
}

/// What `DescribeStacks` reports about the one stack a row deployed.
async fn described_stack(
    client: &aws_sdk_cloudformation::Client,
    case: &str,
    stack_name: &str,
) -> aws_sdk_cloudformation::types::Stack {
    client
        .describe_stacks()
        .stack_name(stack_name)
        .send()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the stack must be describable: {error:?}"))
        .stacks()
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeStacks must report the stack"))
}

/// One published output, which is a handle the client that deployed the stack holds.
fn output(case: &str, outputs: &[(String, String)], key: &str) -> String {
    outputs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the stack must publish {key}, got {outputs:?}"))
}

/// The Amazon SQS client a client reads the deployed queues with.
fn sqs_client(router: &MultiServiceRouter) -> aws_sdk_sqs::Client {
    let callback = smithy_server_runtime::EmbeddedEmulator::from_router(router.clone());
    let config = aws_sdk_sqs::Config::builder()
        .behavior_version(aws_sdk_sqs::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(aws_sdk_sqs::config::Region::new(REGION))
        .endpoint_url(format!("https://sqs.{REGION}.amazonaws.com"))
        .retry_config(aws_sdk_sqs::config::retry::RetryConfig::disabled())
        .timeout_config(aws_sdk_sqs::config::timeout::TimeoutConfig::disabled())
        .identity_cache(aws_sdk_sqs::config::IdentityCache::no_cache())
        .stalled_stream_protection(aws_sdk_sqs::config::StalledStreamProtectionConfig::disabled())
        .build();
    aws_sdk_sqs::Client::from_conf(config)
}

/// What the queue at `url` reports waiting and in flight.
async fn depth_of(client: &aws_sdk_sqs::Client, case: &str, url: &str) -> (String, String) {
    let reported = client
        .get_queue_attributes()
        .queue_url(url)
        .attribute_names(QueueAttributeName::ApproximateNumberOfMessages)
        .attribute_names(QueueAttributeName::ApproximateNumberOfMessagesNotVisible)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the queue {url} must report its depth: {error:?}")
        })
        .attributes
        .unwrap_or_default();
    let read = |name: &QueueAttributeName| reported.get(name).cloned().unwrap_or_default();
    (
        read(&QueueAttributeName::ApproximateNumberOfMessages),
        read(&QueueAttributeName::ApproximateNumberOfMessagesNotVisible),
    )
}

/// Assert the queue at `url` holds nothing at all, polled for because what a crawl took off a queue
/// is reported by the queue's own bookkeeping.
async fn assert_holds_nothing(
    client: &aws_sdk_sqs::Client,
    case: &str,
    what: &str,
    url: &str,
) {
    let emptied = poll_until(|| async move {
        depth_of(client, case, url).await == ("0".to_string(), "0".to_string())
    })
    .await;
    let (waiting, in_flight) = depth_of(client, case, url).await;
    assert!(
        emptied,
        "case {case:?}: expected the {what} to hold nothing, it reports {waiting} waiting and \
         {in_flight} in flight"
    );
}

/// Wait until the queue at `url` reports at least `at_least` message(s) waiting.
///
/// The publication a write makes is delivered to the queue by work the bucket carries out AFTER it
/// answers that write, so a stage that has to see a published change waits for the queue to report
/// it rather than racing that delivery: a crawl started before the delivery lands drains a queue
/// the change is not on yet, and the change is then still waiting when the stage after it reads the
/// queue.
async fn assert_waiting_at_least(
    client: &aws_sdk_sqs::Client,
    case: &str,
    url: &str,
    at_least: usize,
) {
    let arrived = poll_until(|| async move {
        depth_of(client, case, url)
            .await
            .0
            .parse::<usize>()
            .unwrap_or_default()
            >= at_least
    })
    .await;
    let (waiting, in_flight) = depth_of(client, case, url).await;
    assert!(
        arrived,
        "case {case:?}: expected at least {at_least} published change(s) to be waiting on the \
         event queue, it reports {waiting} waiting and {in_flight} in flight"
    );
}

/// Assert the dead-letter queue holds nothing AND hands nothing over to a long poll of it.
async fn assert_dead_letter_empty(client: &aws_sdk_sqs::Client, case: &str, url: &str) {
    assert_holds_nothing(client, case, "dead-letter queue", url).await;
    let bodies: Vec<String> = client
        .receive_message()
        .queue_url(url)
        .max_number_of_messages(1)
        .wait_time_seconds(DEAD_LETTER_POLL_SECONDS)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the dead-letter queue must serve a receive: {error:?}")
        })
        .messages
        .unwrap_or_default()
        .into_iter()
        .filter_map(|message| message.body)
        .collect();
    assert!(
        bodies.is_empty(),
        "case {case:?}: expected the dead-letter queue to serve nothing, it served {bodies:?}"
    );
}

/// Put the object one partition's data sits in, through the object store's own `PutObject` — which
/// is what makes the deployed bucket publish the change to the queue the stack pointed it at.
async fn put_object(router: &MultiServiceRouter, case: &str, names: &Names, partition: &str) {
    crate::wire::s3_client(router)
        .put_object()
        .bucket(&names.bucket)
        .key(format!("{INCLUDE_PATH}dt={partition}/data.csv"))
        .body(aws_sdk_s3::primitives::ByteStream::from(
            PARTITION_DATA.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the object of {partition} must be stored: {error:?}")
        });
}

/// The id of the crawl a read of the deployed crawler reports — `LastCrawlInfo$MessagePrefix`,
/// which names the crawl its `LastCrawl` belongs to — or `None` before any has finished.
async fn last_crawl_id(router: &MultiServiceRouter, case: &str, crawler: &str) -> Option<String> {
    crawler_of(router, case, crawler)
        .await
        .pointer("/LastCrawl/MessagePrefix")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Start the deployed crawler and wait for it to be back where a crawl leaves it.
async fn crawl_and_settle(router: &MultiServiceRouter, case: &str, crawler: &str) {
    // WHICH crawl the read below has to be about, so a crawler already `READY` carrying the
    // PREVIOUS crawl's report cannot satisfy the wait.
    let before = last_crawl_id(router, case, crawler).await;
    let before = before.as_deref();
    ok(router, "StartCrawler", &json!({ "Name": crawler })).await;
    let settled = poll_until(|| async move {
        crawler_of(router, case, crawler)
            .await
            .get("State")
            .and_then(Value::as_str)
            == Some("READY")
            && last_crawl_id(router, case, crawler).await.as_deref() != before
    })
    .await;
    let crawler = crawler_of(router, case, crawler).await;
    assert!(
        settled,
        "case {case:?}: expected the crawl to come to rest, the crawler reports {crawler}"
    );
    assert_eq!(
        crawler.pointer("/LastCrawl/Status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected the finished crawl to report SUCCEEDED, got {crawler}"
    );
}

/// The `Crawler` structure `GetCrawler` reports for the deployed crawler.
async fn crawler_of(router: &MultiServiceRouter, case: &str, crawler: &str) -> Value {
    ok(router, "GetCrawler", &json!({ "Name": crawler }))
        .await
        .get("Crawler")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: GetCrawler must report a Crawler"))
}

/// The partition values the crawl's table holds, each as its single partition-key value, in value
/// order so the comparison is about membership.
async fn partitions_of(router: &MultiServiceRouter, case: &str, database: &str) -> Vec<String> {
    let body = ok(
        router,
        "GetPartitions",
        &json!({ "DatabaseName": database, "TableName": TABLE }),
    )
    .await;
    let mut values: Vec<String> = body
        .get("Partitions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| {
            panic!("case {case:?}: GetPartitions must report a Partitions list, got {body}")
        })
        .iter()
        .filter_map(|partition| {
            partition
                .get("Values")
                .and_then(Value::as_array)?
                .first()?
                .as_str()
                .map(str::to_string)
        })
        .collect();
    values.sort();
    values
}

/// RULE: see the module docs — the deployed crawler drains its event queue whatever is waiting on
/// it, dead-letters nothing whatever its redrive policy allows, catalogues what the published
/// changes named, and comes to rest `SUCCEEDED`.
#[test]
fn a_deployed_event_mode_crawler_drains_its_queue_and_dead_letters_nothing() {
    std::thread::Builder::new()
        .name("deployed-event-mode-crawler".to_string())
        .stack_size(SUITE_STACK_BYTES)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("a multi-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// Every row, end to end over its own deployed estate.
async fn drive() {
    for row in ROWS {
        let case = row.case;
        let names = Names::of(row.label);
        let router = emulator_with_a_stack();
        let queues = sqs_client(&router);
        let outputs = deploy(&router, case, &names, row.max_receive_count).await;
        let queue_url = output(case, &outputs, EVENT_QUEUE_URL_OUTPUT);
        let dead_letter_url = output(case, &outputs, DEAD_LETTER_URL_OUTPUT);
        let crawler = output(case, &outputs, CRAWLER_OUTPUT);
        let database = output(case, &outputs, DATABASE_OUTPUT);
        assert_eq!(
            (crawler.as_str(), database.as_str()),
            (names.crawler.as_str(), names.database.as_str()),
            "case {case:?}: the stack must publish the crawler and database it declared, got \
             {outputs:?}"
        );

        // The data the FIRST crawl lists in full. The bucket announces it to the event queue, which
        // that crawl drains along with everything else waiting — so the announcement has to be
        // waiting before the crawl starts, or the crawl drains the queue ahead of it and the
        // announcement is still there when the queue is read below.
        put_object(&router, case, &names, FIRST_PARTITION).await;
        assert_waiting_at_least(&queues, case, &queue_url, 1).await;
        crawl_and_settle(&router, case, &crawler).await;
        assert_holds_nothing(&queues, case, "event queue", &queue_url).await;
        assert_dead_letter_empty(&queues, case, &dead_letter_url).await;
        let found = partitions_of(&router, case, &database).await;
        assert_eq!(
            found,
            vec![FIRST_PARTITION.to_string()],
            "case {case:?}: expected the full listing to catalogue the partition its data holds, \
             got {found:?}"
        );

        // A new object the bucket announces itself, with the row's unreadable body beside it.
        put_object(&router, case, &names, SECOND_PARTITION).await;
        queues
            .send_message()
            .queue_url(&queue_url)
            .message_body(row.queued.body())
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the unreadable body must be queued: {error:?}")
            });
        // The published change and the unreadable body both have to be waiting before the crawl
        // starts, for the same reason the first one did.
        assert_waiting_at_least(&queues, case, &queue_url, 2).await;

        crawl_and_settle(&router, case, &crawler).await;
        assert_holds_nothing(&queues, case, "event queue", &queue_url).await;
        assert_dead_letter_empty(&queues, case, &dead_letter_url).await;
        let found = partitions_of(&router, case, &database).await;
        assert_eq!(
            found,
            vec![FIRST_PARTITION.to_string(), SECOND_PARTITION.to_string()],
            "case {case:?}: expected the published change to be catalogued and the unreadable body \
             to add nothing, got {found:?}"
        );
    }
}
