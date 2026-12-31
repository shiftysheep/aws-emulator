// SPDX-License-Identifier: CC0-1.0

//! What the worker daemon hands the application for ONE task, and WHICH queue it
//! takes that task from — driven end to end over the service's awsQuery surface
//! with Amazon SQS and object storage mounted beside it.
//!
//! RULE: a worker-tier environment's daemon consumes the queue the environment's
//! own `aws:elasticbeanstalk:sqsd` configuration NAMES (`WorkerQueueURL`) exactly
//! as it consumes the one generated for a configuration that names none: it takes
//! each visible message, POSTS the body to the deployed application at the
//! configured path — under a `User-Agent` that identifies the daemon, with the
//! message's own id and the NAME of the queue it came from, and with each STRING
//! message attribute as `X-Aws-Sqsd-Attr-<Name>` (an attribute carrying binary
//! data is handed over in no header) — and DELETES the message once the
//! application has acknowledged it, so the queue counts nothing in any of its
//! three approximate series. Which queue the configuration names and what
//! attributes a message carries decide WHERE the task is read and WHAT describes
//! it, never WHETHER it is handed over.
//!
//! ## What this suite adds
//!
//! `crate::worker_tier_daemon` pins the delivery and the fate the application's
//! answer decides over a GENERATED queue, and holds that the queue a configuration
//! names is the one the inventory reports; `crate::worker_tier_configured_drain`
//! pins the drain across how much of the environment the launch configured. What
//! is driven HERE is the dimension none of them varies: a task taken off the queue
//! the configuration NAMED, and the message ATTRIBUTES the posted request carries.
//! A daemon that read only the queue it generated itself, or that dropped a
//! message carrying attributes, would answer those suites exactly as they do now
//! and still leave a client whose environment points at its own queue with a
//! consumer that processes nothing.
//!
//! Nothing is observed from the inside: the task is SENT through Amazon SQS, what
//! the application was handed is read off the queue the application itself relays
//! it to with the SDK its own runtime supplies, and whether the task is still
//! counted is read from Amazon SQS. Every wait is for a CONDITION, looked for
//! again until a generous deadline passes.

use std::collections::BTreeMap;
use std::time::Instant;

use serde_json::{json, Value};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status, Emulator, TEST_REGION};
use crate::worker_tier_daemon::{
    approximate_counts, created_queue, launch, relayed, reported_queues, APPLICATION, DEADLINE,
    HTTP_PATH, LOOK_AGAIN, MIME_TYPE, PROPERTY_QUEUE, PROPERTY_REGION, SQSD, VERSION,
};
use crate::worker_tier_queues::{sqs, worker_solution_stack};

/// The bucket the source bundle below is uploaded into, and the key under it.
const BUNDLE_BUCKET: &str = "eb-worker-task-bundles";
const BUNDLE_KEY: &str = "bundles/task-relay.zip";

/// The application the environments below deploy: a WSGI application that relays
/// what the daemon posted — the body, the path, the daemon's `User-Agent` and
/// EVERY `X-Aws-Sqsd-*` header describing the message — to the queue its own
/// configuration names, and acknowledges the task.
///
/// It relays with the AWS SDK its own runtime supplies, so the relay is a call the
/// application really made, and it reports the headers it was handed rather than a
/// chosen few, so a header the daemon does not send is visible as an absent key.
const RELAYING_APPLICATION: &[u8] = br#"
import json
import os

import boto3

RELAY_TO = os.environ.get("RESULT_QUEUE_URL", "")
RELAY_IN = os.environ.get("RESULT_QUEUE_REGION", "us-west-2")


def application(environ, start_response):
    length = int(environ.get("CONTENT_LENGTH") or 0)
    body = environ["wsgi.input"].read(length).decode("utf-8")
    sqsd = {}
    for name, value in environ.items():
        if name.startswith("HTTP_X_AWS_SQSD_"):
            sqsd[name] = value
    relayed = {
        "body": body,
        "path": environ.get("PATH_INFO", ""),
        "userAgent": environ.get("HTTP_USER_AGENT", ""),
        "sqsd": sqsd,
    }
    if RELAY_TO:
        boto3.client("sqs", region_name=RELAY_IN).send_message(
            QueueUrl=RELAY_TO, MessageBody=json.dumps(relayed)
        )
    start_response("200 OK", [("Content-Type", "text/plain")])
    return [b"carried out"]
"#;

/// One row: where the environment's work queue comes from, and what the task sent
/// to it carries.
struct Row {
    case: &'static str,
    /// Inside `EnvironmentName`'s modelled length (4..40).
    environment: &'static str,
    /// Whether the launch NAMES the queue to read (`WorkerQueueURL`) — the
    /// caller's own — rather than being given one of its own.
    configured_queue: bool,
    /// The body the task carries, which is what the application must be handed.
    body: &'static str,
    /// The STRING attributes the message carries: `(name, value)`, each of which
    /// must reach the application as `X-Aws-Sqsd-Attr-<name>`.
    string_attributes: &'static [(&'static str, &'static str)],
    /// The name of a BINARY attribute the message carries, which must reach the
    /// application in no header at all; `None` for a message carrying none.
    binary_attribute: Option<&'static str>,
}

/// The rows, driven against ONE long-lived emulator. They span what the rule
/// generalises over: where the queue came from, how many attributes the message
/// carries, and whether one of them carries binary data rather than text.
const ROWS: &[Row] = &[
    Row {
        case: "the queue the configuration names, with a task carrying no attribute",
        environment: "task-named-plain",
        configured_queue: true,
        body: "carry out: the plain task",
        string_attributes: &[],
        binary_attribute: None,
    },
    Row {
        case: "the queue the configuration names, with a string attribute beside a binary one",
        environment: "task-named-attributes",
        configured_queue: true,
        body: "{\"job\": \"the attributed task\"}",
        string_attributes: &[("color", "teal")],
        binary_attribute: Some("blob"),
    },
    Row {
        case: "the queue generated for a configuration naming none, with two string attributes",
        environment: "task-generated",
        configured_queue: false,
        body: "carry out: the generated queue's task",
        string_attributes: &[("color", "teal"), ("Shape", "round")],
        binary_attribute: Some("blob"),
    },
];

/// Upload [`RELAYING_APPLICATION`] and create the application and the version that
/// carries it.
async fn deployed_relaying_application(emulator: &Emulator, case: &str) {
    emulator
        .put_object(
            BUNDLE_BUCKET,
            BUNDLE_KEY,
            &crate::application_version_processing::zip_of(&[(
                "application.py",
                RELAYING_APPLICATION,
            )]),
        )
        .await;
    for (action, params) in [
        (
            "CreateApplication",
            vec![("ApplicationName", APPLICATION.to_string())],
        ),
        (
            "CreateApplicationVersion",
            vec![
                ("ApplicationName", APPLICATION.to_string()),
                ("VersionLabel", VERSION.to_string()),
                ("SourceBundle.S3Bucket", BUNDLE_BUCKET.to_string()),
                ("SourceBundle.S3Key", BUNDLE_KEY.to_string()),
            ],
        ),
    ] {
        let params: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let answered = emulator.call(action, &params).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: expected 200 from {action}, got {} and body {}",
            answered.status, answered.body
        );
    }
}

/// The relayed document whose body is `body`, looked for again until one appears
/// or [`DEADLINE`] passes.
///
/// A document of some other body belongs to no row of this suite — each row sends
/// one task to a relay of its own — so one is reported as the mismatch it is
/// rather than silently taken for this row's.
async fn relayed_task(emulator: &Emulator, case: &str, relay: &str, body: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        if let Some(document) = relayed(emulator, case, relay).await {
            assert_eq!(
                document["body"].as_str(),
                Some(body),
                "case {case:?}: expected the task's own body in what the daemon posted, got \
                 {document:?}"
            );
            return document;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the daemon must post the task to the application, nothing was relayed"
        );
    }
}

/// The `X-Aws-Sqsd-*` headers of a relayed document, as the application reported
/// them: the WSGI spelling of each header name (`HTTP_` + the name uppercased with
/// `-` as `_`).
fn sqsd_headers(document: &Value) -> BTreeMap<String, String> {
    document["sqsd"]
        .as_object()
        .map(|headers| {
            headers
                .iter()
                .map(|(name, value)| {
                    (
                        name.clone(),
                        value.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The WSGI environment variable the header `X-Aws-Sqsd-Attr-<name>` arrives in.
fn attribute_variable(name: &str) -> String {
    format!(
        "HTTP_X_AWS_SQSD_ATTR_{}",
        name.to_uppercase().replace('-', "_")
    )
}

/// RULE: the daemon consumes the queue the configuration names as it consumes a
/// generated one, posting the body with the message's id, its queue's name and
/// each string attribute, and deleting it on the application's acknowledgement —
/// see the module documentation.
#[tokio::test]
async fn the_daemon_hands_over_each_task_of_the_queue_its_configuration_names() {
    let case = "the worker daemon over every queue and task shape";
    let emulator = Emulator::with_object_storage_and_queues();
    deployed_relaying_application(&emulator, case).await;
    let solution_stack = worker_solution_stack(&emulator);

    for row in ROWS {
        let case = row.case;
        // The queue the application relays what it was handed to, one per row, so a
        // row reads the delivery of its own task.
        let relay = created_queue(&emulator, case, &format!("{}-relay", row.environment)).await;
        // The queue the environment is pointed at, where the row points it at one.
        let callers_queue = if row.configured_queue {
            Some(created_queue(&emulator, case, &format!("{}-work", row.environment)).await)
        } else {
            None
        };

        let mut options: Vec<(&str, &str, &str)> = vec![
            (SQSD, "HttpPath", HTTP_PATH),
            (SQSD, "MimeType", MIME_TYPE),
            (
                eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                PROPERTY_QUEUE,
                &relay,
            ),
            (
                eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                PROPERTY_REGION,
                TEST_REGION,
            ),
        ];
        if let Some(queue) = callers_queue.as_deref() {
            options.push((SQSD, "WorkerQueueURL", queue));
        }
        let launched = launch(
            &emulator,
            &solution_stack,
            row.environment,
            Some(VERSION),
            &options,
        )
        .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
            launched.status, launched.body
        );
        // The daemon runs on the instances the launch provisioned, so the
        // environment is waited into the status its launch settles in.
        wait_for_status(&emulator, case, row.environment, eb::state::STATUS_READY).await;

        // The queue the daemon must read, as the environment's own inventory
        // reports it: the caller's where the configuration named one.
        let queues = reported_queues(&emulator, row.environment, case).await;
        let work_queue = queues
            .get(eb::state::QUEUE_ROLE_WORKER)
            .unwrap_or_else(|| panic!("case {case:?}: expected a WorkerQueue, got {queues:?}"))
            .clone();
        match callers_queue.as_deref() {
            Some(named) => assert_eq!(
                work_queue, named,
                "case {case:?}: the work queue must be the queue the configuration names, got \
                 {queues:?}"
            ),
            None => assert!(
                work_queue.contains(eb::state::STACK_RESOURCE_WORKER_QUEUE),
                "case {case:?}: a configuration naming none is given a queue of its own, got \
                 {queues:?}"
            ),
        }
        let queue_name = work_queue
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .to_string();

        // From here the client calls Amazon SQS alone: the delivery is the
        // daemon's own doing rather than something a read of this service brought
        // about.
        let mut attributes = serde_json::Map::new();
        for (name, value) in row.string_attributes {
            attributes.insert(
                (*name).to_string(),
                json!({"DataType": "String", "StringValue": value}),
            );
        }
        if let Some(name) = row.binary_attribute {
            // Base64 is how the wire carries a binary attribute's value.
            attributes.insert(
                name.to_string(),
                json!({"DataType": "Binary", "BinaryValue": "AQID"}),
            );
        }
        let sent = sqs(
            &emulator,
            "SendMessage",
            &json!({
                "QueueUrl": work_queue,
                "MessageBody": row.body,
                "MessageAttributes": Value::Object(attributes),
            }),
            case,
        )
        .await;
        let message_id = sent["MessageId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the send answers the id it minted, got {sent:?}"))
            .to_string();
        assert!(
            !message_id.is_empty(),
            "case {case:?}: the send must answer a message id, got {sent:?}"
        );

        // What the application was handed.
        let posted = relayed_task(&emulator, case, &relay, row.body).await;
        assert_eq!(
            posted["path"].as_str(),
            Some(HTTP_PATH),
            "case {case:?}: expected the configured path in what the daemon posted, got {posted:?}"
        );
        let user_agent = posted["userAgent"].as_str().unwrap_or_default().to_string();
        assert!(
            user_agent.starts_with("aws-sqsd"),
            "case {case:?}: expected the daemon's own user agent, got {user_agent:?}"
        );
        let headers = sqsd_headers(&posted);
        assert_eq!(
            headers.get("HTTP_X_AWS_SQSD_MSGID").map(String::as_str),
            Some(message_id.as_str()),
            "case {case:?}: expected the message's own id, got {headers:?}"
        );
        assert_eq!(
            headers.get("HTTP_X_AWS_SQSD_QUEUE").map(String::as_str),
            Some(queue_name.as_str()),
            "case {case:?}: expected the name of the queue the task came from, got {headers:?}"
        );
        for (name, value) in row.string_attributes {
            let variable = attribute_variable(name);
            assert_eq!(
                headers.get(&variable).map(String::as_str),
                Some(*value),
                "case {case:?}: expected {variable} {value:?}, got {headers:?}"
            );
        }
        if let Some(name) = row.binary_attribute {
            let variable = attribute_variable(name);
            assert!(
                !headers.contains_key(&variable),
                "case {case:?}: a binary attribute reaches the application in no header, got \
                 {headers:?}"
            );
        }

        // And the application acknowledged it, so the task is OFF the queue:
        // nothing is counted in any of the three series, looked for as the
        // condition it is.
        let empty = ("0".to_string(), "0".to_string(), "0".to_string());
        let deadline = Instant::now() + DEADLINE;
        let mut counted = approximate_counts(&emulator, case, &work_queue).await;
        while Instant::now() < deadline && counted != empty {
            ::tokio::time::sleep(LOOK_AGAIN).await;
            counted = approximate_counts(&emulator, case, &work_queue).await;
        }
        assert_eq!(
            counted, empty,
            "case {case:?}: expected the queue to count nothing once the acknowledged task was \
             deleted, got (available, delayed, in flight) {counted:?}"
        );
    }
}
