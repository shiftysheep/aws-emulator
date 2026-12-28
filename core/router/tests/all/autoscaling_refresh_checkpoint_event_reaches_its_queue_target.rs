// SPDX-License-Identifier: CC0-1.0

//! The CHECKPOINT an Auto Scaling instance refresh reaches reaches the Amazon SQS target of the
//! EventBridge rule watching for it, on a router that VERIFIES request signatures — the
//! configuration the emulator serves traffic in.
//!
//! The RULE under test: **a rolling instance refresh running under checkpoint thresholds
//! announces, on the account's default EventBridge bus, every threshold its progress REACHES —
//! one envelope per step, for the highest threshold that step crossed — under `source`
//! `aws.autoscaling` and `detail-type` `EC2 Auto Scaling Instance Refresh Checkpoint Reached`,
//! whose `detail` names the refresh (`InstanceRefreshId`), the group
//! (`AutoScalingGroupName`), the threshold reached (`CheckpointPercentage`) and the delay the
//! refresh then holds at it for (`CheckpointDelay`), the last two as TEXT; a rule whose pattern
//! matches delivers that envelope to its targets, and the announcement is owed at the instant
//! the threshold was reached rather than when the hold runs out — so a client that waits for it
//! makes no further Auto Scaling call at all.**
//!
//! Sources: `smithy_query(query="doc", shape="RefreshPreferences", member="CheckpointPercentages")`
//! ("threshold values for each checkpoint in ascending order. Each number must be unique") and
//! `…member="CheckpointDelay"` ("the amount of time, in seconds, to wait after a checkpoint
//! before continuing"); the Amazon EC2 Auto Scaling User Guide's checkpoint-event example for
//! the `detail-type` and the `detail` members; and `PutTargets` for the grant a queue target
//! needs ("for Lambda functions, Amazon SNS topics and Amazon SQS queues, EventBridge relies on
//! resource-based policies").
//!
//! What this suite adds to the Auto Scaling crate's own checkpoint suite, which mounts four
//! services with request authentication OFF:
//!
//! * **The signatures are verified.** Every call below is signed with the keys this process
//!   publishes once authentication is on — and so is the publication Auto Scaling makes THROUGH
//!   THE EMULATOR'S OWN CALLBACK, from the clock that advances the refresh rather than from
//!   inside a request, which a router that authenticates every request has to accept before
//!   EventBridge ever sees the event.
//! * **The placement is a network created through Amazon EC2's own API**, so the group's
//!   launches are placed against the records that service holds.
//! * **The queue's grant is SCOPED to its own rule** (`aws:SourceArn`), which is how a client
//!   that fans one group's events out to its own queue writes that policy.
//! * **The rule's pattern filters on the `detail-type` and on the group name**, so a delivery
//!   proves the envelope carries both rather than merely that something was published.
//!
//! Every wait here is a wait for the CONDITION — one more look at the queue, or at the group —
//! and ends as soon as it holds, so a loaded or a fast host changes only how many looks it
//! takes. The only span a case states is its own checkpoint delay.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, elements, form_encode};

/// The Region every call is signed for and addressed in.
const REGION: &str = "us-west-2";

/// The `source` and the `detail-type` a reached checkpoint is announced under, spelled out here
/// rather than imported from the service crate, so a wrong constant in the implementation cannot
/// make this suite pass.
const EVENT_SOURCE: &str = "aws.autoscaling";
const CHECKPOINT_REACHED: &str = "EC2 Auto Scaling Instance Refresh Checkpoint Reached";

/// The service principal EventBridge delivers to an SQS target as, which the queue's own policy
/// has to allow the send for.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// Amazon EC2's signing name and the API version its form wire carries.
const EC2_SIGNING_NAME: &str = "ec2";
const EC2_API_VERSION: &str = "2016-11-15";

/// Auto Scaling's signing name and the API version its form wire carries.
const ASG_SIGNING_NAME: &str = "autoscaling";
const ASG_API_VERSION: &str = "2011-01-01";

/// The image and the instance type every launch template here names.
const IMAGE_ID: &str = "ami-00000000000000001";
const INSTANCE_TYPE: &str = "t3.micro";

/// How long a wait keeps looking before giving up, and how often it looks meanwhile. Generous —
/// what is asserted is that the envelope arrives at all, never how fast the host runs.
const DELIVERY_WAIT: Duration = Duration::from_secs(90);
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// The four services this chain travels, over ONE shared engine, mounted the way the production
/// router mounts them — and with request authentication ON, as the emulator serves traffic.
fn emulator() -> (MultiServiceRouter, Signer) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = ::aws_emulator_router::build_router(engine);
    router.set_request_authentication(true);
    let published = ::emulator_server::SigV4Authenticator::minted_credentials()
        .expect("turning authentication on publishes this process's keys");
    let signer = Signer {
        key_id: published.access_key_id.clone(),
        secret: published.secret_access_key.clone(),
    };
    (router, signer)
}

/// The key pair this process publishes once request authentication is on, which every call below
/// is signed with.
struct Signer {
    key_id: String,
    secret: String,
}

impl Signer {
    /// Sign `request` for `signing_name` in [`REGION`], in the `Authorization` header an SDK
    /// request carries.
    fn sign(&self, request: http::Request<Vec<u8>>, signing_name: &str) -> http::Request<Vec<u8>> {
        crate::sigv4_request_signing::signed_request(
            request,
            signing_name,
            REGION,
            &self.key_id,
            &self.secret,
        )
    }
}

/// One SIGNED `POST /` on the regional endpoint of `signing_name`.
async fn call(
    router: &MultiServiceRouter,
    signer: &Signer,
    signing_name: &str,
    content_type: &str,
    target: Option<&str>,
    body: Vec<u8>,
) -> (u16, Vec<u8>) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", content_type);
    if let Some(target) = target {
        builder = builder.header("x-amz-target", target);
    }
    let built = builder.body(body).expect("the test request is well formed");
    let signed = signer.sign(built, signing_name);
    let (parts, payload) = signed.into_parts();
    let request = http::Request::from_parts(parts, bytes::Bytes::from(payload));
    let response = router.dispatch(request).await;
    (response.status().as_u16(), response.body().to_vec())
}

/// One `X-Amz-Target` RPC call, requiring a 200 and answering the parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    signing_name: &str,
    content_type: &str,
    target: &str,
    body: &Value,
) -> Value {
    let (status, payload) = call(
        router,
        signer,
        signing_name,
        content_type,
        Some(target),
        body.to_string().into_bytes(),
    )
    .await;
    let parsed: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {target}, got {status} with {parsed}"
    );
    parsed
}

/// One EventBridge call (`awsJson1_1`).
async fn events(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(
        router,
        signer,
        case,
        "events",
        "application/x-amz-json-1.1",
        &format!("AWSEvents.{operation}"),
        body,
    )
    .await
}

/// One Amazon SQS call (`awsJson1_0`).
async fn sqs(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(
        router,
        signer,
        case,
        "sqs",
        "application/x-amz-json-1.0",
        &format!("AmazonSQS.{operation}"),
        body,
    )
    .await
}

/// One FORM-wire call (`awsQuery`/`ec2Query`), requiring a 200 and answering the XML.
async fn form(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let (status, payload) = call(
        router,
        signer,
        signing_name,
        "application/x-www-form-urlencoded",
        None,
        body.into_bytes(),
    )
    .await;
    let text = String::from_utf8_lossy(&payload).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {signing_name} {action}, got {status} with {text}"
    );
    text
}

/// One Amazon EC2 call over its `ec2Query` form wire.
async fn ec2(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    form(
        router,
        signer,
        case,
        EC2_SIGNING_NAME,
        EC2_API_VERSION,
        action,
        params,
    )
    .await
}

/// One Auto Scaling call over its `awsQuery` form wire.
async fn asg(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    form(
        router,
        signer,
        case,
        ASG_SIGNING_NAME,
        ASG_API_VERSION,
        action,
        params,
    )
    .await
}

/// A VPC with one subnet and a launch template to launch into it, built through Amazon EC2's own
/// API; answers `(subnet id, launch template name)`.
async fn given_placement(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    template: &str,
) -> String {
    let vpc = element(
        &ec2(
            router,
            signer,
            case,
            "CreateVpc",
            &[("CidrBlock", "10.77.0.0/16")],
        )
        .await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            signer,
            case,
            "CreateSubnet",
            &[
                ("VpcId", &vpc),
                ("CidrBlock", "10.77.1.0/24"),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    );
    ec2(
        router,
        signer,
        case,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", template),
            ("LaunchTemplateData.ImageId", IMAGE_ID),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ],
    )
    .await;
    subnet
}

/// A queue a rule can target, with its own policy allowing EventBridge the send ONLY for the rule
/// `rule_arn` — the scoped grant a client writes per rule. Answers the queue's url and ARN.
async fn given_scoped_queue(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    name: &str,
    rule_arn: &str,
) -> (String, String) {
    let created = sqs(
        router,
        signer,
        case,
        "CreateQueue",
        &json!({ "QueueName": name }),
    )
    .await;
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        router,
        signer,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    )
    .await;
    let arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a QueueArn in {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowEventBridgeDelivery",
            "Effect": "Allow",
            "Principal": { "Service": EVENTS_PRINCIPAL },
            "Action": "sqs:SendMessage",
            "Resource": &arn,
            "Condition": { "ArnEquals": { "aws:SourceArn": rule_arn } },
        }],
    })
    .to_string();
    sqs(
        router,
        signer,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": &url, "Attributes": { "Policy": policy } }),
    )
    .await;
    (url, arn)
}

/// The rule that delivers this group's checkpoint announcements, and the queue it targets: the
/// pattern pins the `source`, the `detail-type` and the group named in the `detail`, so a
/// delivery proves the envelope carries all three. Answers the queue's url.
async fn given_checkpoint_rule(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    rule: &str,
    group: &str,
) -> String {
    let pattern = json!({
        "source": [EVENT_SOURCE],
        "detail-type": [CHECKPOINT_REACHED],
        "detail": { "AutoScalingGroupName": [group] },
    })
    .to_string();
    let ruled = events(
        router,
        signer,
        case,
        "PutRule",
        &json!({ "Name": rule, "EventPattern": pattern, "State": "ENABLED" }),
    )
    .await;
    let rule_arn = ruled["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a RuleArn in {ruled}"))
        .to_string();
    let (url, queue_arn) =
        given_scoped_queue(router, signer, case, &format!("{rule}-queue"), &rule_arn).await;
    let wired = events(
        router,
        signer,
        case,
        "PutTargets",
        &json!({
            "Rule": rule,
            "Targets": [{ "Id": "sqs-target", "Arn": queue_arn }],
        }),
    )
    .await;
    assert_eq!(
        wired["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets must wire the queue target, got {wired}"
    );
    url
}

/// Create one group holding `capacity` instances inside `bounds`, and wait until it reports them
/// all in service; answers the ARN the service minted for it.
async fn given_group(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    group: &str,
    (template, subnet): (&str, &str),
    capacity: i32,
    bounds: (i32, i32),
) -> (String, Vec<String>) {
    let min = bounds.0.to_string();
    let max = bounds.1.to_string();
    let desired = capacity.to_string();
    asg(
        router,
        signer,
        case,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", group),
            ("MinSize", &min),
            ("MaxSize", &max),
            ("DesiredCapacity", &desired),
            ("LaunchTemplate.LaunchTemplateName", template),
            ("LaunchTemplate.Version", "$Latest"),
            ("VPCZoneIdentifier", subnet),
            ("HealthCheckGracePeriod", "0"),
        ],
    )
    .await;
    let wanted = usize::try_from(capacity).expect("a capacity is a count");
    let deadline = Instant::now() + DELIVERY_WAIT;
    loop {
        let described = asg(
            router,
            signer,
            case,
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", group)],
        )
        .await;
        let in_service = elements(&described, "LifecycleState")
            .into_iter()
            .filter(|state| state == "InService")
            .count();
        if in_service == wanted {
            return (
                element(&described, "AutoScalingGroupARN"),
                elements(&described, "InstanceId"),
            );
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} instances in service, got {described}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// What one group's newest refresh reports: its status, how far it has got and how many
/// instances it has left to update.
async fn reported_refresh(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    group: &str,
) -> (String, String, String) {
    let described = asg(
        router,
        signer,
        case,
        "DescribeInstanceRefreshes",
        &[("AutoScalingGroupName", group)],
    )
    .await;
    (
        element(&described, "Status"),
        element(&described, "PercentageComplete"),
        element(&described, "InstancesToUpdate"),
    )
}

/// The instance ids the group now holds.
async fn members_of(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    group: &str,
) -> Vec<String> {
    let described = asg(
        router,
        signer,
        case,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group)],
    )
    .await;
    elements(&described, "InstanceId")
}

/// Start one refresh on `group` under `thresholds` and `delay`, plus `extra` preferences; answers
/// the id the service tracks it by.
async fn start_refresh(
    router: &MultiServiceRouter,
    signer: &Signer,
    case: &str,
    group: &str,
    (thresholds, delay): (&[i32], i32),
    extra: &[(&str, &str)],
) -> String {
    let mut owned: Vec<(String, String)> = vec![("AutoScalingGroupName".to_string(), group.into())];
    for (key, value) in extra {
        owned.push(((*key).to_string(), (*value).to_string()));
    }
    for (index, threshold) in thresholds.iter().enumerate() {
        owned.push((
            format!("Preferences.CheckpointPercentages.member.{}", index + 1),
            threshold.to_string(),
        ));
    }
    owned.push((
        "Preferences.CheckpointDelay".to_string(),
        delay.to_string(),
    ));
    let params: Vec<(&str, &str)> = owned
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    let started = asg(router, signer, case, "StartInstanceRefresh", &params).await;
    let id = element(&started, "InstanceRefreshId");
    assert!(
        !id.is_empty(),
        "case {case:?}: a started refresh carries its id, got {started}"
    );
    id
}

/// Every envelope waiting on the queue right now.
async fn drain(router: &MultiServiceRouter, signer: &Signer, case: &str, url: &str) -> Vec<Value> {
    let received = sqs(
        router,
        signer,
        case,
        "ReceiveMessage",
        &json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 }),
    )
    .await;
    received["Messages"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|message| {
            let raw = message["Body"].as_str().unwrap_or_default();
            serde_json::from_str::<Value>(raw).unwrap_or(Value::Null)
        })
        .collect()
}

/// The text of `member` in an envelope's `detail`.
fn detail_text(case: &str, event: &Value, member: &str) -> String {
    event["detail"][member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no detail.{member} in {event}"))
        .to_string()
}

/// One row of the table of refreshes that reach a checkpoint.
struct Row {
    case: &'static str,
    /// How many instances the group holds when the refresh starts, and the bounds around it.
    capacity: i32,
    bounds: (i32, i32),
    /// The thresholds the request states, and the delay it holds at each of them for.
    thresholds: &'static [i32],
    delay: i32,
    /// Any further preferences the request states beside them.
    extra: &'static [(&'static str, &'static str)],
    /// The threshold the FIRST step that crosses any announces — the highest that step crossed.
    first_announced: i32,
    /// What the refresh reports while it HOLDS at that threshold — its `PercentageComplete` and
    /// the `InstancesToUpdate` it has left — for a row whose threshold is not the last one its
    /// progress reaches.
    held_at: Option<(i32, i32)>,
}

/// The rule, row by row: the first checkpoint a refresh reaches is announced on the bus and
/// delivered to the queue of the rule watching for it, with no further Auto Scaling call from the
/// client — and the envelope names the refresh, the group, the threshold and the delay.
async fn assert_row(row: &Row, index: usize) {
    let case = row.case;
    let (router, signer) = emulator();
    let template = format!("lt-refresh-checkpoints-{index}");
    let subnet = given_placement(&router, &signer, case, &template).await;
    let group = format!("asg-refresh-checkpoints-{index}");
    let (group_arn, originals) = given_group(
        &router,
        &signer,
        case,
        &group,
        (&template, &subnet),
        row.capacity,
        row.bounds,
    )
    .await;
    let url = given_checkpoint_rule(
        &router,
        &signer,
        case,
        &format!("asg-checkpoints-{index}"),
        &group,
    )
    .await;
    let refresh_id = start_refresh(
        &router,
        &signer,
        case,
        &group,
        (row.thresholds, row.delay),
        row.extra,
    )
    .await;

    // Nothing in this wait calls Auto Scaling: a client that waits for a checkpoint watches its
    // queue and nothing else, so the announcement cannot depend on a later read of the group.
    let mut seen: Vec<Value> = Vec::new();
    let deadline = Instant::now() + DELIVERY_WAIT;
    let announced = loop {
        seen.extend(drain(&router, &signer, case, &url).await);
        if let Some(event) = seen.first().cloned() {
            break event;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a {CHECKPOINT_REACHED} envelope on the rule's queue, got \
             {seen:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    };

    assert_eq!(
        announced["source"],
        json!(EVENT_SOURCE),
        "case {case:?}: the checkpoint must be published by Auto Scaling, got {announced}"
    );
    assert_eq!(
        announced["detail-type"],
        json!(CHECKPOINT_REACHED),
        "case {case:?}: expected the checkpoint detail-type, got {announced}"
    );
    assert_eq!(
        detail_text(case, &announced, "InstanceRefreshId"),
        refresh_id,
        "case {case:?}: the checkpoint must name the refresh that reached it, got {announced}"
    );
    assert_eq!(
        detail_text(case, &announced, "AutoScalingGroupName"),
        group,
        "case {case:?}: the checkpoint must name the group being refreshed, got {announced}"
    );
    assert_eq!(
        detail_text(case, &announced, "CheckpointPercentage"),
        row.first_announced.to_string(),
        "case {case:?}: expected the threshold {} to be announced, got {announced}",
        row.first_announced
    );
    assert_eq!(
        detail_text(case, &announced, "CheckpointDelay"),
        row.delay.to_string(),
        "case {case:?}: the checkpoint must name the delay the refresh holds for, got {announced}"
    );
    assert_eq!(
        announced["resources"],
        json!([group_arn]),
        "case {case:?}: the checkpoint must name the group as its resource, got {announced}"
    );

    // The HOLD the announcement starts: a refresh that reached a threshold short of its last is
    // still replacing — it reports the progress it reached and the instances it has left — and
    // the members it has already replaced are gone from the group, so exactly as many of the
    // instances it started from survive as it has left to update.
    let Some((percentage, to_update)) = row.held_at else {
        return;
    };
    let deadline = Instant::now() + DELIVERY_WAIT;
    loop {
        let reported = reported_refresh(&router, &signer, case, &group).await;
        let held = (
            "InProgress".to_string(),
            percentage.to_string(),
            to_update.to_string(),
        );
        if reported == held {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the refresh held at {percentage} percent with {to_update} \
             left to update, got {reported:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
    let deadline = Instant::now() + DELIVERY_WAIT;
    loop {
        let members = members_of(&router, &signer, case, &group).await;
        let surviving = originals
            .iter()
            .filter(|original| members.contains(original))
            .count();
        let wanted = usize::try_from(to_update).expect("a count");
        if surviving == wanted && members.len() == originals.len() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} of the instances {originals:?} the refresh started \
             from to survive in a group of {}, got {members:?}",
            originals.len()
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// The rule over a table whose rows differ along how far ONE replacement carries the progress,
/// how many thresholds the request states, whether that step crosses one threshold or several at
/// once, and how long the refresh then holds at it.
#[tokio::test]
async fn a_reached_checkpoint_reaches_the_queue_of_the_rule_watching_for_it() {
    let rows = [
        Row {
            case: "two instances under a floor that permits one replacement, a threshold below \
                   that replacement's progress and one inside it, held for an hour",
            capacity: 2,
            bounds: (2, 2),
            thresholds: &[10, 40, 100],
            delay: 3_600,
            extra: &[
                ("Preferences.MinHealthyPercentage", "50"),
                ("Preferences.InstanceWarmup", "0"),
                ("Preferences.SkipMatching", "false"),
            ],
            first_announced: 40,
            held_at: Some((50, 1)),
        },
        Row {
            case: "one instance and a single threshold at 100, held for a couple of seconds",
            capacity: 1,
            bounds: (1, 1),
            thresholds: &[100],
            delay: 2,
            extra: &[],
            first_announced: 100,
            held_at: None,
        },
    ];
    for (index, row) in rows.iter().enumerate() {
        assert_row(row, index).await;
    }
}
