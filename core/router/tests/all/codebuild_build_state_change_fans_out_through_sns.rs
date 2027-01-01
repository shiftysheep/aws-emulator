// SPDX-License-Identifier: CC0-1.0

//! A CodeBuild build's state changes, routed by a default-bus rule to an Amazon SNS topic and
//! fanned out to that topic's Amazon SQS subscriber.
//!
//! The rule pinned here: **every status a build moves into is published onto the account's
//! default event bus as a `CodeBuild Build State Change` of source `aws.codebuild`, carrying
//! the build's ARN in `resources` and, in its `detail`, the project, the build's own ARN, the
//! status it moved into, the phase it is in AND an `additional-information` object DESCRIBING
//! that build — whether it has finished (`build-complete`), who started it, when it started,
//! the environment it ran in and the phases it walked. A rule on that bus whose pattern
//! matches hands the event to its SNS topic target, and the topic fans it out to every
//! subscriber: a subscribed queue receives it as a `Notification` envelope of that topic
//! whose `Message` is the event itself, so a client that gates a notification on build state
//! reads the finished build out of the envelope without calling CodeBuild again.**
//!
//! Why this suite is HERE: four services have to agree for that to hold — CodeBuild runs the
//! build and publishes the change, EventBridge matches the rule and hands over, Amazon SNS
//! fans the notification out, Amazon SQS holds what arrived — so it belongs to the assembled
//! router rather than to any one crate. The CodeBuild crate's own
//! `tests/all/build_state_change_events.rs` pins what reaches a rule's QUEUE target and its
//! `src/state/build_events/additional_information.rs` pins that object's members; what this
//! adds is the SNS hop and the envelope a subscriber reads.
//!
//! The rows differ along what the rule generalises over: how the topic's grant to the
//! delivering service is written (set on the topic afterwards, or carried by its creation),
//! how the subscribed queue's grant is written (the service principal, or the console's
//! wildcard principal scoped by `aws:SourceArn` with the action spelled in the other case),
//! whether the project names its log destination, and which curated image its environment
//! runs — none of which the published event depends on. Nothing here reads the events out of
//! a service's own store, and nothing reads the BUILD: every observation is the one a client
//! makes on the subscribed queue.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, form_encode};

/// Keep this at or above the size `boot_serve.rs` uses: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call below is addressed in, and the account every resource belongs to.
const REGION: &str = "us-east-1";
const ACCOUNT: &str = "000000000000";

/// The `source` and `detail-type` CodeBuild publishes a build's state changes under, spelled
/// out here rather than imported from the service, so a wrong constant cannot pass this.
const EVENT_SOURCE: &str = "aws.codebuild";
const BUILD_STATE_CHANGE: &str = "CodeBuild Build State Change";

/// The status a build carries while it runs and the one every build of this suite ends in
/// (`smithy_query(query="shape", shape="com.amazonaws.codebuild#StatusType")`: SUCCEEDED,
/// FAILED, FAULT, TIMED_OUT, IN_PROGRESS, STOPPED).
const IN_PROGRESS: &str = "IN_PROGRESS";
const SUCCEEDED: &str = "SUCCEEDED";

/// The phase a build that has come to rest reports.
const COMPLETED_PHASE: &str = "COMPLETED";

/// The service principals this chain's two hands-over are made as.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const SNS_PRINCIPAL: &str = "sns.amazonaws.com";

/// How long an observation waits for the delivery it must see, and how often it looks again.
/// Every wait ends on the CONDITION: the deadline is generous because the delivery's SPEED is
/// not what this suite asserts.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(90);
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// One wiring of the chain, and the project the build of that row is started from.
struct Row {
    /// What a failed assertion names this row by.
    case: &'static str,
    /// The topic's grant is carried by `CreateTopic` rather than set afterwards.
    policy_at_creation: bool,
    /// The queue's grant is the console's form: the wildcard principal scoped by
    /// `aws:SourceArn`, with the action spelled in the other case.
    console_queue_policy: bool,
    /// The project names the log group and stream its build's log is delivered to.
    explicit_logs: bool,
    /// The image the build's environment runs.
    image: &'static str,
}

/// Dispatch one request addressed to `signing_name`, the way a signed SDK call is.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    headers: &[(&str, String)],
    body: Bytes,
) -> (u16, Vec<u8>) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        );
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let response = router
        .dispatch(request.body(body).expect("a well-formed request"))
        .await;
    (response.status().as_u16(), response.into_body().to_vec())
}

/// One `X-Amz-Target` RPC call, as its status and parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target: &str,
    json_version: &str,
    body: Value,
) -> (u16, Value) {
    let (status, bytes) = send(
        router,
        signing_name,
        &[
            (
                "content-type",
                format!("application/x-amz-json-{json_version}"),
            ),
            ("x-amz-target", target.to_string()),
        ],
        Bytes::from(serde_json::to_vec(&body).expect("the test body serializes")),
    )
    .await;
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One CodeBuild call that must be served.
async fn codebuild(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "codebuild",
        &format!("CodeBuild_20161006.{operation}"),
        "1.1",
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CodeBuild {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One Amazon SQS call that must be served.
async fn sqs(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(router, "sqs", &format!("AmazonSQS.{operation}"), "1.0", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: SQS {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One EventBridge call that must be served.
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let (status, answer) = rpc(
        router,
        "events",
        &format!("AWSEvents.{operation}"),
        "1.1",
        body,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: EventBridge {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One form-wire call that must be served, answered as its body text.
async fn form(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let (status, bytes) = send(
        router,
        signing_name,
        &[(
            "content-type",
            "application/x-www-form-urlencoded".to_string(),
        )],
        Bytes::from(body),
    )
    .await;
    let text = String::from_utf8_lossy(&bytes).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: {signing_name} {action} must answer 200, got {status} with {text}"
    );
    text
}

/// RULE: a build's state changes reach the SNS topic a default-bus rule targets and are fanned
/// out to that topic's queue subscriber as `Notification` envelopes whose `Message` is the
/// event — the start of the build and then the status it came to rest in, the last of them
/// describing a build that has finished.
#[test]
fn a_builds_state_changes_fan_out_through_an_sns_topic_to_its_queue_subscriber() {
    std::thread::Builder::new()
        .name("codebuild-events-sns".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("build the suite's runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The whole rule, against ONE assembled router.
async fn drive() {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    // Every call below carries a credential scope without a computed signature, as the other
    // suites of this crate drive the emulator.
    router.set_request_authentication(false);

    // The role every project of this suite runs as: a project's `serviceRole` is resolved
    // against the account's IAM, so the role has to exist and trust the service.
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "codebuild.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let role_document = form(
        &router,
        "setup",
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", "build-state-fan-out-role"),
            ("AssumeRolePolicyDocument", &trust),
        ],
    )
    .await;
    let role = element(&role_document, "Arn");

    let rows = [
        Row {
            case: "the grant set on the topic, the service principal on the queue",
            policy_at_creation: false,
            console_queue_policy: false,
            explicit_logs: false,
            image: "aws/codebuild/standard:7.0",
        },
        Row {
            case: "the grant carried by the topic's creation, the console's queue policy",
            policy_at_creation: true,
            console_queue_policy: true,
            explicit_logs: true,
            image: "aws/codebuild/amazonlinux2-x86_64-standard:5.0",
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        drive_row(&router, &role, index, row).await;
    }
}

/// Wire one row's chain, start its build, and assert what the subscriber received.
async fn drive_row(router: &MultiServiceRouter, role: &str, index: usize, row: &Row) {
    let case = row.case;
    let topic_name = format!("build-state-topic-{index}");
    let queue_name = format!("build-state-queue-{index}");
    let rule_name = format!("build-state-rule-{index}");
    let project = format!("build-state-project-{index}");
    let topic_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT}:{topic_name}");
    let queue_arn = format!("arn:aws:sqs:{REGION}:{ACCOUNT}:{queue_name}");

    // The topic the rule hands the event to, whose policy admits the delivering service the
    // `sns:Publish` that hand-over performs.
    let topic_policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": EVENTS_PRINCIPAL},
            "Action": "sns:Publish",
            "Resource": topic_arn,
        }],
    })
    .to_string();
    let created = if row.policy_at_creation {
        form(
            router,
            case,
            "sns",
            "2010-03-31",
            "CreateTopic",
            &[
                ("Name", &topic_name),
                ("Attributes.entry.1.key", "Policy"),
                ("Attributes.entry.1.value", &topic_policy),
            ],
        )
        .await
    } else {
        form(
            router,
            case,
            "sns",
            "2010-03-31",
            "CreateTopic",
            &[("Name", &topic_name)],
        )
        .await
    };
    assert_eq!(
        element(&created, "TopicArn"),
        topic_arn,
        "case {case:?}: the topic reports the ARN this row names it by, got {created}"
    );
    if !row.policy_at_creation {
        form(
            router,
            case,
            "sns",
            "2010-03-31",
            "SetTopicAttributes",
            &[
                ("TopicArn", &topic_arn),
                ("AttributeName", "Policy"),
                ("AttributeValue", &topic_policy),
            ],
        )
        .await;
    }

    // The subscribed queue, whose own policy admits the fan-out's `sqs:SendMessage`.
    let made = sqs(router, case, "CreateQueue", json!({"QueueName": queue_name})).await;
    let queue_url = made["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the queue reports its url, got {made}"))
        .to_string();
    let queue_policy = if row.console_queue_policy {
        json!({
            "Version": "2008-10-17",
            "Statement": [{
                "Sid": "topic-subscription",
                "Effect": "Allow",
                "Principal": {"AWS": "*"},
                "Action": "SQS:SendMessage",
                "Resource": queue_arn,
                "Condition": {"ArnLike": {"aws:SourceArn": topic_arn}},
            }],
        })
    } else {
        json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": SNS_PRINCIPAL},
                "Action": "sqs:SendMessage",
                "Resource": queue_arn,
            }],
        })
    };
    sqs(
        router,
        case,
        "SetQueueAttributes",
        json!({
            "QueueUrl": queue_url,
            "Attributes": {"Policy": queue_policy.to_string()},
        }),
    )
    .await;
    form(
        router,
        case,
        "sns",
        "2010-03-31",
        "Subscribe",
        &[
            ("TopicArn", &topic_arn),
            ("Protocol", "sqs"),
            ("Endpoint", &queue_arn),
            ("ReturnSubscriptionArn", "true"),
        ],
    )
    .await;

    // The default-bus rule that routes this service's build state changes to that topic.
    events(
        router,
        case,
        "PutRule",
        json!({
            "Name": rule_name,
            "State": "ENABLED",
            "EventPattern": json!({
                "source": [EVENT_SOURCE],
                "detail-type": [BUILD_STATE_CHANGE],
            })
            .to_string(),
        }),
    )
    .await;
    let targeted = events(
        router,
        case,
        "PutTargets",
        json!({
            "Rule": rule_name,
            "Targets": [{"Id": "the-topic", "Arn": topic_arn}],
        }),
    )
    .await;
    assert_eq!(
        targeted["FailedEntryCount"].as_i64(),
        Some(0),
        "case {case:?}: the topic target must be accepted, got {targeted}"
    );

    // The project whose build the notification is about, and the build itself.
    let mut project_body = json!({
        "name": project,
        "source": {
            "type": "NO_SOURCE",
            "buildspec": "version: 0.2\nphases:\n  build:\n    commands:\n      - echo done\n",
        },
        "artifacts": {"type": "NO_ARTIFACTS"},
        "environment": {
            "type": "LINUX_CONTAINER",
            "image": row.image,
            "computeType": "BUILD_GENERAL1_SMALL",
        },
        "serviceRole": role,
    });
    if row.explicit_logs {
        project_body["logsConfig"] = json!({
            "cloudWatchLogs": {
                "status": "ENABLED",
                "groupName": format!("/aws/codebuild/{project}"),
                "streamName": "build",
            }
        });
    }
    codebuild(router, case, "CreateProject", project_body).await;
    let begun = codebuild(router, case, "StartBuild", json!({"projectName": project})).await;
    let build_arn = begun["build"]["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: StartBuild mints a build, got {begun}"))
        .to_string();

    // What the subscriber received, read until the status the build came to rest in has
    // arrived.
    let envelopes = notifications_until_settled(router, case, &queue_url).await;
    let statuses: Vec<String> = envelopes
        .iter()
        .map(|envelope| status_of(&event_of(case, envelope)))
        .collect();
    assert_eq!(
        statuses.first().map(String::as_str),
        Some(IN_PROGRESS),
        "case {case:?}: the first change a subscriber sees is the build starting, got \
         {statuses:?} from {envelopes:#?}"
    );
    assert_eq!(
        statuses.last().map(String::as_str),
        Some(SUCCEEDED),
        "case {case:?}: the last is the status the build came to rest in, got {statuses:?} from \
         {envelopes:#?}"
    );
    for envelope in &envelopes {
        assert_envelope(case, envelope, &topic_arn);
        assert_event(case, &event_of(case, envelope), &build_arn, &project);
    }
    // The LAST change describes a build that has FINISHED, in the phase a build that has come
    // to rest reports, with the environment it ran in.
    let settled = event_of(case, envelopes.last().expect("the settled change"));
    let detail = &settled["detail"];
    assert_eq!(
        detail["current-phase"],
        json!(COMPLETED_PHASE),
        "case {case:?}: a build that came to rest reports the phase it ended in, got {settled}"
    );
    let information = &detail["additional-information"];
    assert_eq!(
        information["build-complete"],
        json!(true),
        "case {case:?}: the change of a build that has finished says so, got {settled}"
    );
    assert_eq!(
        information["environment"]["image"],
        json!(row.image),
        "case {case:?}: the change describes the environment the build ran, got {settled}"
    );
    assert!(
        information["build-start-time"].is_string(),
        "case {case:?}: the change states when the build started, got {settled}"
    );
    let phases: Vec<String> = information["phases"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|phase| phase["phase-type"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        phases.contains(&COMPLETED_PHASE.to_string()),
        "case {case:?}: the change lists the phases the build walked, got {phases:?} in \
         {settled}"
    );
}

/// Read the queue until the change carrying the status the build came to rest in has arrived,
/// answering every envelope that arrived, in the order it did.
///
/// The wait ends on the CONDITION; the deadline is only there so a delivery that never happens
/// fails the test instead of hanging it.
async fn notifications_until_settled(
    router: &MultiServiceRouter,
    case: &str,
    queue_url: &str,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DELIVERY_DEADLINE;
    let mut arrived: Vec<Value> = Vec::new();
    loop {
        let received = sqs(
            router,
            case,
            "ReceiveMessage",
            json!({"QueueUrl": queue_url, "MaxNumberOfMessages": 10}),
        )
        .await;
        for message in received["Messages"].as_array().cloned().unwrap_or_default() {
            let body = message["Body"].as_str().unwrap_or_default();
            arrived.push(serde_json::from_str(body).unwrap_or(Value::Null));
            if let Some(handle) = message["ReceiptHandle"].as_str() {
                sqs(
                    router,
                    case,
                    "DeleteMessage",
                    json!({"QueueUrl": queue_url, "ReceiptHandle": handle}),
                )
                .await;
            }
        }
        let settled = arrived
            .iter()
            .any(|envelope| status_of(&event_of(case, envelope)) == SUCCEEDED);
        if settled {
            return arrived;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: the build's settled state change must reach the topic's subscriber, \
             it received {arrived:#?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The event one `Notification` envelope carries.
fn event_of(case: &str, envelope: &Value) -> Value {
    let message = envelope["Message"].as_str().unwrap_or_else(|| {
        panic!("case {case:?}: a notification carries a message, got {envelope}")
    });
    serde_json::from_str(message)
        .unwrap_or_else(|_| panic!("case {case:?}: the message is the event, got {message}"))
}

/// The status one event reports the build moved into.
fn status_of(event: &Value) -> String {
    event["detail"]["build-status"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Assert the SNS envelope a subscriber reads: the kind of document it is and the topic it was
/// published to.
fn assert_envelope(case: &str, envelope: &Value, topic_arn: &str) {
    assert_eq!(
        envelope["Type"],
        json!("Notification"),
        "case {case:?}: a fanned-out message is a Notification, got {envelope}"
    );
    assert_eq!(
        envelope["TopicArn"],
        json!(topic_arn),
        "case {case:?}: the envelope names the topic it was published to, got {envelope}"
    );
    assert!(
        envelope["MessageId"].is_string(),
        "case {case:?}: the envelope carries the published message's id, got {envelope}"
    );
}

/// Assert the event inside one envelope: the publishing service, the kind of event, the
/// resource it is about and the members that identify the build that moved.
fn assert_event(case: &str, event: &Value, build_arn: &str, project: &str) {
    assert_eq!(
        event["source"],
        json!(EVENT_SOURCE),
        "case {case:?}: the event names the publishing service, got {event}"
    );
    assert_eq!(
        event["detail-type"],
        json!(BUILD_STATE_CHANGE),
        "case {case:?}: the event names the kind of change, got {event}"
    );
    assert_eq!(
        event["resources"],
        json!([build_arn]),
        "case {case:?}: the event names the build it is about, got {event}"
    );
    assert_eq!(
        event["detail"]["build-id"],
        json!(build_arn),
        "case {case:?}: detail.build-id is the build's ARN, got {event}"
    );
    assert_eq!(
        event["detail"]["project-name"],
        json!(project),
        "case {case:?}: detail.project-name names the build's project, got {event}"
    );
}
