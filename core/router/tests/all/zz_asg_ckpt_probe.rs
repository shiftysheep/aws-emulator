// SPDX-License-Identifier: CC0-1.0

//! A client DIALLING a started emulator sees the checkpoint its instance refresh reaches.
//!
//! The rule is the one
//! [`crate::autoscaling_refresh_checkpoint_event_reaches_its_queue_target`] states and drives
//! over a router assembled in-process: every threshold a rolling instance refresh REACHES is
//! announced on the account's default EventBridge bus under `source` `aws.autoscaling` and the
//! checkpoint `detail-type`, and a rule whose pattern matches delivers it to that rule's Amazon
//! SQS target — at the instant the threshold was reached, so a client that waits for it makes no
//! Auto Scaling call of its own.
//!
//! What this suite adds: the emulator is the BUILT BINARY, started on a port of its own, and
//! every call is a request a client sends to that port with the credentials it published — the
//! configuration a client actually runs against, in which the announcement is made by a clock
//! that outlives the request that started the refresh. The emulator's log is quoted in every
//! failure, which is where a publication it could not make says so.
//!
//! One case, not a table: the table of refreshes that reach checkpoints lives in the suite above,
//! and the start of a process is paid once.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::{element, elements, form_encode};

/// The Region every call is signed for, and the `detail-type` the announcement carries.
const REGION: &str = "us-east-1";
const CHECKPOINT_REACHED: &str = "EC2 Auto Scaling Instance Refresh Checkpoint Reached";

/// The names this suite creates, and the delay the refresh holds at its threshold for — the hour
/// the model documents as `CheckpointDelay`'s default, far longer than this suite waits, so the
/// announcement is asserted while the refresh is still held.
const GROUP: &str = "asg-checkpoint-dialled";
const TEMPLATE: &str = "lt-checkpoint-dialled";
const RULE: &str = "asg-checkpoint-dialled";
const CHECKPOINT_DELAY: &str = "3600";

/// How often a wait looks again, and how long it keeps looking. Generous against every span the
/// service owes a refresh.
const LOOK: Duration = Duration::from_millis(250);
const PATIENCE: Duration = Duration::from_secs(120);

/// The started emulator, with the call shapes this suite makes against it.
struct Dialled {
    started: crate::started_emulator::Started,
}

impl Dialled {
    fn start() -> Self {
        Self {
            started: crate::started_emulator::Started::start("asg-checkpoint-dialled"),
        }
    }

    /// One SIGNED request to the port the emulator published, carrying the `Host` a client
    /// configured with an endpoint url sends — so the call is routed by the signing name in its
    /// credential scope.
    fn call(&self, signing_name: &str, headers: &[(&str, &str)], body: Vec<u8>) -> (u16, String) {
        let uri = format!("https://127.0.0.1:{}/", self.started.port());
        let host = format!("127.0.0.1:{}", self.started.port());
        let mut builder = http::Request::builder()
            .method("POST")
            .uri(&uri)
            .header("host", &host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let digest = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&body));
        builder = builder.header("x-amz-content-sha256", digest);
        let built = builder.body(body).expect("a well formed request");
        let signed = self.started.signed(built, signing_name, REGION);
        let sendable = signed.try_into().expect("a request reqwest can send");
        let answered = self
            .started
            .client()
            .execute(sendable)
            .expect("the emulator answers");
        let status = answered.status().as_u16();
        (status, answered.text().unwrap_or_default())
    }

    /// One form-wire (`awsQuery`/`ec2Query`) call, requiring a 200 and answering the XML.
    fn form(
        &self,
        signing_name: &str,
        version: &str,
        action: &str,
        params: &[(&str, &str)],
    ) -> String {
        let mut body = format!("Action={action}&Version={version}");
        for (key, value) in params {
            body.push('&');
            body.push_str(&form_encode(key));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let (status, text) = self.call(
            signing_name,
            &[("content-type", "application/x-www-form-urlencoded")],
            body.into_bytes(),
        );
        assert_eq!(
            status, 200,
            "{signing_name} {action} answered {status}: {text}; log: {}",
            self.started.log()
        );
        text
    }

    /// One `X-Amz-Target` RPC call, requiring a 200 and answering the parsed body.
    fn rpc(&self, signing_name: &str, target: &str, content_type: &str, body: &Value) -> Value {
        let (status, text) = self.call(
            signing_name,
            &[("content-type", content_type), ("x-amz-target", target)],
            body.to_string().into_bytes(),
        );
        assert_eq!(
            status, 200,
            "{target} answered {status}: {text}; log: {}",
            self.started.log()
        );
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    fn events(&self, operation: &str, body: &Value) -> Value {
        self.rpc(
            "events",
            &format!("AWSEvents.{operation}"),
            "application/x-amz-json-1.1",
            body,
        )
    }

    fn sqs(&self, operation: &str, body: &Value) -> Value {
        self.rpc(
            "sqs",
            &format!("AmazonSQS.{operation}"),
            "application/x-amz-json-1.0",
            body,
        )
    }

    fn ec2(&self, action: &str, params: &[(&str, &str)]) -> String {
        self.form("ec2", "2016-11-15", action, params)
    }

    fn asg(&self, action: &str, params: &[(&str, &str)]) -> String {
        self.form("autoscaling", "2011-01-01", action, params)
    }
}

/// RULE: the threshold the refresh's one permitted replacement reaches is announced, and the
/// announcement reaches the queue of the rule watching for it — for a client that dials the
/// started emulator and, after starting the refresh, calls nothing but Amazon SQS.
#[test]
fn a_reached_checkpoint_reaches_a_client_dialling_the_started_emulator() {
    let dialled = Dialled::start();

    // A network and a launch source, through Amazon EC2's own API, from an image that service's
    // own catalog publishes.
    let vpc = element(
        &dialled.ec2("CreateVpc", &[("CidrBlock", "10.78.0.0/16")]),
        "vpcId",
    );
    let subnet = element(
        &dialled.ec2(
            "CreateSubnet",
            &[
                ("VpcId", &vpc),
                ("CidrBlock", "10.78.1.0/24"),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        ),
        "subnetId",
    );
    let images = elements(
        &dialled.ec2("DescribeImages", &[("Owner.1", "amazon")]),
        "imageId",
    );
    let image = images
        .first()
        .expect("the catalog publishes an image")
        .clone();
    dialled.ec2(
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", TEMPLATE),
            ("LaunchTemplateData.ImageId", &image),
            ("LaunchTemplateData.InstanceType", "t3.micro"),
        ],
    );

    // The group, and its two members in service.
    dialled.asg(
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", GROUP),
            ("MinSize", "2"),
            ("MaxSize", "2"),
            ("DesiredCapacity", "2"),
            ("LaunchTemplate.LaunchTemplateName", TEMPLATE),
            ("LaunchTemplate.Version", "$Latest"),
            ("VPCZoneIdentifier", &subnet),
            ("HealthCheckGracePeriod", "0"),
        ],
    );
    let deadline = Instant::now() + PATIENCE;
    loop {
        let described = dialled.asg(
            "DescribeAutoScalingGroups",
            &[("AutoScalingGroupNames.member.1", GROUP)],
        );
        let in_service = elements(&described, "LifecycleState")
            .into_iter()
            .filter(|state| state == "InService")
            .count();
        if in_service == 2 {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected two members in service, got {described}; log: {}",
            dialled.started.log()
        );
        std::thread::sleep(LOOK);
    }

    // The rule, the queue it targets and the grant scoped to that rule alone.
    let ruled = dialled.events(
        "PutRule",
        &json!({
            "Name": RULE,
            "EventPattern": json!({
                "source": ["aws.autoscaling"],
                "detail-type": [CHECKPOINT_REACHED],
                "detail": { "AutoScalingGroupName": [GROUP] },
            })
            .to_string(),
            "State": "ENABLED",
        }),
    );
    let rule_arn = ruled["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no RuleArn in {ruled}"))
        .to_string();
    let created = dialled.sqs("CreateQueue", &json!({ "QueueName": "checkpoint-dialled" }));
    let url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("no QueueUrl in {created}"))
        .to_string();
    let attributes = dialled.sqs(
        "GetQueueAttributes",
        &json!({ "QueueUrl": &url, "AttributeNames": ["QueueArn"] }),
    );
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no QueueArn in {attributes}"))
        .to_string();
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowThisRulesDeliveries",
            "Effect": "Allow",
            "Principal": { "Service": "events.amazonaws.com" },
            "Action": "sqs:SendMessage",
            "Resource": &queue_arn,
            "Condition": { "ArnEquals": { "aws:SourceArn": &rule_arn } },
        }],
    })
    .to_string();
    dialled.sqs(
        "SetQueueAttributes",
        &json!({ "QueueUrl": &url, "Attributes": { "Policy": policy } }),
    );
    let wired = dialled.events(
        "PutTargets",
        &json!({ "Rule": RULE, "Targets": [{ "Id": "sqs-target", "Arn": &queue_arn }] }),
    );
    assert_eq!(
        wired["FailedEntryCount"],
        json!(0),
        "PutTargets must wire the queue target, got {wired}"
    );

    // The refresh, under a floor that permits one replacement at a time.
    let started = dialled.asg(
        "StartInstanceRefresh",
        &[
            ("AutoScalingGroupName", GROUP),
            ("Preferences.MinHealthyPercentage", "50"),
            ("Preferences.InstanceWarmup", "0"),
            ("Preferences.SkipMatching", "false"),
            ("Preferences.CheckpointPercentages.member.1", "10"),
            ("Preferences.CheckpointPercentages.member.2", "40"),
            ("Preferences.CheckpointPercentages.member.3", "100"),
            ("Preferences.CheckpointDelay", CHECKPOINT_DELAY),
        ],
    );
    let refresh_id = element(&started, "InstanceRefreshId");
    assert!(
        !refresh_id.is_empty(),
        "a started refresh carries its id, got {started}"
    );

    // And the announcement, with no further Auto Scaling call at all.
    let mut seen: Vec<Value> = Vec::new();
    let deadline = Instant::now() + PATIENCE;
    let announced = loop {
        let received = dialled.sqs(
            "ReceiveMessage",
            &json!({ "QueueUrl": &url, "MaxNumberOfMessages": 10 }),
        );
        for message in received["Messages"].as_array().cloned().unwrap_or_default() {
            let raw = message["Body"].as_str().unwrap_or_default();
            seen.push(serde_json::from_str(raw).unwrap_or(Value::Null));
        }
        if let Some(event) = seen.first().cloned() {
            break event;
        }
        assert!(
            Instant::now() < deadline,
            "expected a {CHECKPOINT_REACHED} envelope on the rule's queue, got {seen:?}; log: {}",
            dialled.started.log()
        );
        std::thread::sleep(LOOK);
    };

    assert_eq!(
        announced["detail-type"],
        json!(CHECKPOINT_REACHED),
        "the rule may deliver only the checkpoint envelope, got {announced}"
    );
    assert_eq!(
        announced["detail"]["InstanceRefreshId"],
        json!(refresh_id),
        "the checkpoint must name the refresh that reached it, got {announced}"
    );
    assert_eq!(
        announced["detail"]["AutoScalingGroupName"],
        json!(GROUP),
        "the checkpoint must name the group being refreshed, got {announced}"
    );
    assert_eq!(
        announced["detail"]["CheckpointPercentage"],
        json!("40"),
        "expected the 40 threshold the one replacement reached, got {announced}"
    );
    assert_eq!(
        announced["detail"]["CheckpointDelay"],
        json!(CHECKPOINT_DELAY),
        "the checkpoint must name the delay it then holds for, got {announced}"
    );
}
