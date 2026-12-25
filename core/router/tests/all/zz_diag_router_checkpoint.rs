// SPDX-License-Identifier: CC0-1.0

//! The CALL SHAPES and the FIXTURE an Auto Scaling instance-refresh checkpoint scenario is
//! driven by against the emulator a customer STARTS — the built binary on its own TLS port,
//! with every call signed as an SDK signs it.
//!
//! They live here once, for the reason `started_emulator.rs` holds the start itself: a copy per
//! suite is the same code compiled into this crate's one test binary as many times as there are
//! suites, which is what the binary's size budget is spent on. The suite that reads a checkpoint
//! off the queue is [`crate::zz_diag_started_checkpoint`].
//!
//! Each call here carries the `Host` of the emulator's own address, which is the position a
//! client handed an endpoint url is in, and is signed for the Region the scenario runs in.

use serde_json::{json, Value};

use crate::query_wire::{element, form_encode};
use crate::started_emulator::Started;

/// The Region every call below is signed for, and the zone every group places in.
pub(crate) const REGION: &str = "eu-west-1";
pub(crate) const ZONE: &str = "eu-west-1a";

/// The API versions an ec2Query, an awsQuery for Auto Scaling and one for the Security Token
/// Service carry.
pub(crate) const EC2_API_VERSION: &str = "2016-11-15";
pub(crate) const ASG_API_VERSION: &str = "2011-01-01";
const STS_API_VERSION: &str = "2011-06-15";

/// The public Systems Manager parameter a client resolves the Amazon Linux 2023 image id
/// through, which is the image a group launches from here.
const AL2023_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The instance type the launch template names.
const INSTANCE_TYPE: &str = "t3.micro";

/// The service principal EventBridge delivers to a queue target as, which is what a queue's
/// own resource policy grants `sqs:SendMessage` to.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// One signed call whose `Host` is the emulator's own address, answered with its status and
/// body text.
pub(crate) fn call(
    started: &Started,
    signing_name: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> (u16, String) {
    let authority = format!("127.0.0.1:{}", started.port());
    let uri = format!("https://{authority}/");
    let mut request = http::Request::builder().method("POST").uri(&uri);
    request = request.header("host", &authority);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request.body(body).expect("a well-formed request");
    let signed = started.signed(request, signing_name, REGION);
    let response = started
        .client()
        .execute(signed.try_into().expect("a request reqwest can send"))
        .unwrap_or_else(|error| panic!("nothing answered at {uri}: {error}"));
    let status = response.status().as_u16();
    (status, response.text().unwrap_or_default())
}

/// One form-wire (`awsQuery` / `ec2Query`) call, answered with its status and body text.
pub(crate) fn form_call(
    started: &Started,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in params {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    call(
        started,
        signing_name,
        &[("content-type", "application/x-www-form-urlencoded")],
        body.into_bytes(),
    )
}

/// One `X-Amz-Target` RPC call that must be served, as its parsed body.
pub(crate) fn rpc(
    started: &Started,
    case: &str,
    signing_name: &str,
    target: &str,
    json_version: &str,
    body: &Value,
) -> Value {
    let (status, text) = call(
        started,
        signing_name,
        &[
            (
                "content-type",
                &format!("application/x-amz-json-{json_version}"),
            ),
            ("x-amz-target", target),
        ],
        body.to_string().into_bytes(),
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {target}, got {status} with {text}"
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// One Amazon EC2 action that must be served.
pub(crate) fn ec2(started: &Started, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = form_call(started, "ec2", EC2_API_VERSION, action, params);
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 {action} must be served, got {status} with {body}"
    );
    body
}

/// One Auto Scaling action that must be served.
pub(crate) fn asg(started: &Started, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    let (status, body) = form_call(started, "autoscaling", ASG_API_VERSION, action, params);
    assert_eq!(
        status, 200,
        "case {case:?}: Auto Scaling {action} must be served, got {status} with {body}"
    );
    body
}

/// One Amazon SQS operation that must be served.
pub(crate) fn sqs(started: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        started,
        case,
        "sqs",
        &format!("AmazonSQS.{operation}"),
        "1.0",
        body,
    )
}

/// One EventBridge operation that must be served.
pub(crate) fn events(started: &Started, case: &str, operation: &str, body: &Value) -> Value {
    rpc(
        started,
        case,
        "events",
        &format!("AWSEvents.{operation}"),
        "1.1",
        body,
    )
}

/// The account id a client reads from the Security Token Service, which is what a client that
/// BUILDS an ARN for a policy condition builds it from.
pub(crate) fn account_id(started: &Started, case: &str) -> String {
    let (status, body) = form_call(started, "sts", STS_API_VERSION, "GetCallerIdentity", &[]);
    assert_eq!(
        status, 200,
        "case {case:?}: GetCallerIdentity must be served, got {status} with {body}"
    );
    element(&body, "Account")
}

/// What one scenario was given: the queue its rule delivers to, and the subnet and launch
/// template its group launches from.
pub(crate) struct Watched {
    /// The url the consumer reads its queue by.
    pub(crate) queue_url: String,
    /// The subnet the group places into.
    pub(crate) subnet: String,
    /// The name of the launch template the group launches from.
    pub(crate) launch_template: String,
}

/// Stand up one consumer's wiring: a queue whose resource policy admits THIS rule's deliveries
/// of this service's events, a rule on the default bus matching `detail_type` for `group`, that
/// queue as its target, and the network and launch template a group of `group` launches from.
///
/// The grant is the form AWS's own guidance writes for a rule's queue target: `sqs:SendMessage`
/// for the EventBridge service principal, scoped by `aws:SourceArn` to the rule's own ARN —
/// which a client builds from its Region, its account and the rule's name, so the ARN the
/// delivery presents and the ARN the policy names have to agree.
pub(crate) fn given_watched_rule(
    started: &Started,
    case: &str,
    (name, group, detail_type): (&str, &str, &str),
    source: &str,
) -> Watched {
    let vpc = element(
        &ec2(started, case, "CreateVpc", &[("CidrBlock", "10.81.0.0/16")]),
        "vpcId",
    );
    let subnet = element(
        &ec2(
            started,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.81.1.0/24"),
                ("AvailabilityZone", ZONE),
            ],
        ),
        "subnetId",
    );
    let resolved = rpc(
        started,
        case,
        "ssm",
        "AmazonSSM.GetParameter",
        "1.1",
        &json!({ "Name": AL2023_PARAMETER }),
    );
    let image_id = resolved["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no image id in {resolved}"))
        .to_string();
    let launch_template = format!("{name}-template");
    ec2(
        started,
        case,
        "CreateLaunchTemplate",
        &[
            ("LaunchTemplateName", launch_template.as_str()),
            ("LaunchTemplateData.ImageId", image_id.as_str()),
            ("LaunchTemplateData.InstanceType", INSTANCE_TYPE),
        ],
    );

    let created = sqs(
        started,
        case,
        "CreateQueue",
        &json!({ "QueueName": format!("{name}-queue") }),
    );
    let queue_url = created["QueueUrl"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueUrl in {created}"))
        .to_string();
    let attributes = sqs(
        started,
        case,
        "GetQueueAttributes",
        &json!({ "QueueUrl": &queue_url, "AttributeNames": ["QueueArn"] }),
    );
    let queue_arn = attributes["Attributes"]["QueueArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no QueueArn in {attributes}"))
        .to_string();

    let rule = format!("{name}-rule");
    let ruled = events(
        started,
        case,
        "PutRule",
        &json!({
            "Name": &rule,
            "EventBusName": "default",
            "EventPattern": json!({
                "source": [source],
                "detail-type": [detail_type],
                "detail": { "AutoScalingGroupName": [group] },
            })
            .to_string(),
            "State": "ENABLED",
        }),
    );
    let reported = ruled["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no RuleArn in {ruled}"))
        .to_string();
    let account = account_id(started, case);
    let built = format!("arn:aws:events:{REGION}:{account}:rule/{rule}");
    assert_eq!(
        reported, built,
        "case {case:?}: the ARN the rule reports and the one a client builds for its policy \
         condition must agree"
    );
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Sid": "AllowRuleDeliveries",
            "Effect": "Allow",
            "Principal": { "Service": EVENTS_PRINCIPAL },
            "Action": "sqs:SendMessage",
            "Resource": &queue_arn,
            "Condition": { "ArnEquals": { "aws:SourceArn": &built } },
        }],
    })
    .to_string();
    sqs(
        started,
        case,
        "SetQueueAttributes",
        &json!({ "QueueUrl": &queue_url, "Attributes": { "Policy": policy } }),
    );
    let targeted = events(
        started,
        case,
        "PutTargets",
        &json!({
            "Rule": &rule,
            "EventBusName": "default",
            "Targets": [{ "Id": "queue-target", "Arn": &queue_arn }],
        }),
    );
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "case {case:?}: PutTargets reported a failed entry: {targeted}"
    );

    Watched {
        queue_url,
        subnet,
        launch_template,
    }
}

/// Every envelope waiting on the queue at `url` right now, each one DELETED as it is taken so
/// nothing is read twice.
pub(crate) fn drain(started: &Started, case: &str, url: &str) -> Vec<Value> {
    let answered = sqs(
        started,
        case,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "MessageAttributeNames": ["All"],
        }),
    );
    let messages = answered["Messages"].as_array().cloned().unwrap_or_default();
    let mut envelopes = Vec::new();
    for message in &messages {
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            sqs(
                started,
                case,
                "DeleteMessage",
                &json!({ "QueueUrl": url, "ReceiptHandle": handle }),
            );
        }
        let raw = message["Body"].as_str().unwrap_or_default();
        envelopes.push(serde_json::from_str::<Value>(raw).unwrap_or(Value::Null));
    }
    envelopes
}
