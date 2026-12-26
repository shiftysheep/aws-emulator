// SPDX-License-Identifier: CC0-1.0

//! The `iam:PassRole` LAUNCH DIFFERENTIAL of two Amazon ECS task targets of one EventBridge
//! rule, driven against the emulator a customer STARTS: the built binary on its own TLS port,
//! with every call signed as an SDK signs one.
//!
//! RULE: a rule target whose `Arn` names an Amazon ECS cluster is invoked by RUNNING the task
//! its `EcsParameters` describe in that cluster — `Target$EcsParameters` "contains the Amazon
//! ECS task definition and task count to be used, if the event target is an Amazon ECS task",
//! `EcsParameters$TaskCount` is "the number of tasks to create based on `TaskDefinition`. The
//! default is 1" — acting as the role the target names (`Target$RoleArn`, "the IAM role to be
//! used for this target when the rule is triggered"). What the target asked to RECEIVE is that
//! run's `overrides` ("a list of container overrides in JSON format that specify the name of a
//! container in the specified task definition and the overrides it should receive",
//! `RunTask$overrides`), whether it asked with a constant `Input` or with an
//! `InputTransformer` rendered from the event; the run HANDS Amazon ECS the roles the task
//! assumes, so it needs `iam:PassRole` on each of them beside `ecs:RunTask` on the revision
//! ("to pass a role to a service, a user must have permission to pass the role to the
//! service"); and each launched container's `awslogs` driver "sends container logs to Amazon
//! CloudWatch Logs" — one event per line, in that task's OWN stream, so a target asking for
//! two tasks occupies two streams. The authorization is taken at every INVOCATION and not when
//! the target is registered: `PutTargets` stores both targets, each matching event then
//! launches for the target whose role carries both grants and launches NOTHING for the
//! otherwise identical target whose role lacks the hand-over grant, and writing exactly that
//! missing statement makes the same target launch for the NEXT event.
//!
//! Where the rest of this rule is pinned, and why this is the ONLY driving of it in this
//! target: the owning service's own crate drives it in process over a wider table of grant
//! wordings (`services/service-com-amazonaws-eventbridge-awsevents/tests/all/`
//! `ecs_target_pass_role_differential_logs.rs` and its siblings), which is where the wordings
//! belong. What no in-process driving can see is the axis THIS suite is for: the emulator a
//! client actually starts — the built binary, booted, serving its own front door, verifying
//! every request's signature there, with every service crate mounted, where the delivery's own
//! `ecs:RunTask`, `logs:CreateLogStream` and `logs:PutLogEvents` are made by the running
//! process against itself.
//!
//! That axis is what the husks beside this file gave up for the link budget of this one test
//! target (`eventbridge_ecs_target_launch_on_a_started_emulator`,
//! `eventbridge_ecs_target_pass_role_logs_on_a_started_emulator`), and the budget is still
//! spent ONCE: the in-process driving of the same differential that stood in
//! `events_ecs_target_launch_differential_under_verified_signatures` was retired into a husk in
//! the same change that added this file, in exchange for it. This suite is the stricter of the
//! two — the signatures it verifies are verified by the booted binary rather than by a router
//! this process configures — so what the target links is one driving of the rule, not two.
//!
//! The rows differ along what the rule generalises over: the Region the whole estate lives in,
//! how many tasks the target asks for, and whether the overrides arrive as a constant `Input`
//! or as a rendered `InputTransformer`.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::{element, form_encode};
use crate::started_emulator::{Started, LOOK_INTERVAL};

/// How long one delivery is given to reach the group. Generous: what is asserted is that the
/// line arrives at all, never how fast this host runs.
const DELIVERY_WAIT: Duration = Duration::from_secs(120);

/// How long the withheld half keeps looking at the group before concluding that the target
/// whose role may not hand the execution role over launched nothing. A bound on an ABSENCE, so
/// it is the one span a slow host may spend without changing the verdict: the control half of
/// the same delivery proves the wiring delivers in a fraction of it.
const WITHHELD_WINDOW: Duration = Duration::from_secs(5);

/// The error CloudWatch Logs answers a read of a group that holds no stream yet with, which is
/// the poll's own business rather than a failure of the read.
const NOTHING_TO_READ_YET: &str = "ResourceNotFoundException";

/// The image the revisions' container starts from: a release of the public gallery's
/// `busybox`, whose shell runs the overridden command.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The container the revision declares, and the `awslogs-stream-prefix` its configuration
/// names.
const CONTAINER: &str = "work";
const STREAM_PREFIX: &str = "proof";

/// The source and detail type every row's rule matches on.
const SOURCE: &str = "com.demo.started-ecs-target";
const DETAIL_TYPE: &str = "Launch Request";

/// The two actions one delivery to a task target performs, and the condition keys Amazon ECS
/// and IAM publish for them.
const RUN_TASK_ACTION: &str = "ecs:RunTask";
const PASS_ROLE_ACTION: &str = "iam:PassRole";
const CLUSTER_CONDITION_KEY: &str = "ecs:cluster";
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The service principals the roles trust: EventBridge, which assumes a target's role, and the
/// one Amazon ECS assumes a task's roles as.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const TASKS_SERVICE_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";

/// The managed policy AWS publishes for a task execution role, which is how the
/// `logs:CreateLogStream` / `logs:PutLogEvents` the `awslogs` driver is initialised with are
/// granted.
const EXECUTION_ROLE_POLICY_ARN: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// How the target states the overrides its launched containers receive.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Overrides {
    /// `Target$InputTransformer`, rendering a value of the event into the command.
    Rendered,
    /// `Target$Input`, "valid JSON text passed to the target".
    Constant,
}

/// One row: the estate's Region, how many tasks each delivery places, and where the overrides
/// come from.
struct Row {
    case: &'static str,
    region: &'static str,
    cidr: &'static str,
    task_count: i64,
    overrides: Overrides,
}

const ROWS: &[Row] = &[
    Row {
        case: "one task per delivery, overrides rendered from the event",
        region: "us-east-1",
        cidr: "10.71.0.0/16",
        task_count: 1,
        overrides: Overrides::Rendered,
    },
    Row {
        case: "two tasks per delivery in another Region",
        region: "eu-west-1",
        cidr: "10.72.0.0/16",
        task_count: 2,
        overrides: Overrides::Rendered,
    },
    Row {
        case: "overrides stated as a constant Input",
        region: "us-west-2",
        cidr: "10.73.0.0/16",
        task_count: 1,
        overrides: Overrides::Constant,
    },
];

/// One signed `X-Amz-Target` RPC call on the started emulator's HTTPS port.
fn rpc(
    started: &Started,
    region: &str,
    signing_name: &str,
    target: &str,
    body: &Value,
) -> (u16, Value) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://127.0.0.1:{}/", started.port()))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .body(body.to_string().into_bytes())
        .expect("the test request is well formed");
    let request = started.signed(request, signing_name, region);
    let request: reqwest::blocking::Request =
        request.try_into().expect("the request converts");
    let response = started
        .client()
        .execute(request)
        .expect("the started emulator answers");
    let status = response.status().as_u16();
    let text = response.text().unwrap_or_default();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

/// One signed awsQuery call, as an SDK client sends one.
fn query(
    started: &Started,
    region: &str,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let host = format!("{signing_name}.{region}.amazonaws.com");
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://127.0.0.1:{}/", started.port()))
        .header("host", &host)
        .header("content-type", "application/x-www-form-urlencoded")
        .body(body.into_bytes())
        .expect("the test request is well formed");
    let request = started.signed(request, signing_name, region);
    let request: reqwest::blocking::Request =
        request.try_into().expect("the request converts");
    let response = started
        .client()
        .execute(request)
        .expect("the started emulator answers");
    let status = response.status().as_u16();
    (status, response.text().unwrap_or_default())
}

/// One Amazon EC2 call that must be served; answers its XML body.
fn ec2(started: &Started, row: &Row, action: &str, params: &[(&str, String)]) -> String {
    let (status, body) = query(started, row.region, "ec2", "2016-11-15", action, params);
    assert_eq!(
        status, 200,
        "case {:?}: ec2 {action} answered {status}: {body}",
        row.case
    );
    body
}

/// One IAM call that must be served; answers its XML body.
fn iam(started: &Started, row: &Row, action: &str, params: &[(&str, String)]) -> String {
    let (status, body) = query(started, row.region, "iam", "2010-05-08", action, params);
    assert_eq!(
        status, 200,
        "case {:?}: iam {action} answered {status}: {body}",
        row.case
    );
    body
}

/// One Amazon ECS call that must be served; answers its parsed body.
fn ecs(started: &Started, row: &Row, operation: &str, body: &Value) -> Value {
    let (status, answered) = rpc(
        started,
        row.region,
        "ecs",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        body,
    );
    assert_eq!(
        status, 200,
        "case {:?}: ecs {operation} answered {status}: {answered}",
        row.case
    );
    answered
}

/// One CloudWatch Logs call.
fn logs(started: &Started, row: &Row, operation: &str, body: &Value) -> (u16, Value) {
    rpc(
        started,
        row.region,
        "logs",
        &format!("Logs_20140328.{operation}"),
        body,
    )
}

/// One EventBridge call.
fn events(started: &Started, row: &Row, operation: &str, body: &Value) -> (u16, Value) {
    rpc(
        started,
        row.region,
        "events",
        &format!("AWSEvents.{operation}"),
        body,
    )
}

/// A trust policy with one statement, written as a client sends it.
fn trust_policy(principal: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The document allowing the RUN itself: `ecs:RunTask` on every revision of the family, scoped
/// to the one cluster the run places into.
fn run_task_grant(family_revisions: &str, cluster_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [RUN_TASK_ACTION],
            "Resource": family_revisions,
            "Condition": { "ArnEquals": { CLUSTER_CONDITION_KEY: cluster_arn } },
        }],
    })
    .to_string()
}

/// The document allowing the HAND-OVER: `iam:PassRole` on the execution role, scoped to the
/// service the run hands it to.
fn pass_role_grant(execution_role_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [PASS_ROLE_ACTION],
            "Resource": execution_role_arn,
            "Condition": {
                "StringLike": { PASSED_TO_SERVICE_KEY: TASKS_SERVICE_PRINCIPAL },
            },
        }],
    })
    .to_string()
}

/// Write one inline document onto a role.
fn put_role_policy(started: &Started, row: &Row, role: &str, name: &str, document: &str) {
    let _ = iam(
        started,
        row,
        "PutRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", name.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    );
}

/// A role trusting `principal` with no document of its own yet; answers the ARN IAM minted.
fn given_role(started: &Started, row: &Row, name: &str, principal: &str) -> String {
    let created = iam(
        started,
        row,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust_policy(principal)),
        ],
    );
    element(&created, "Arn")
}

/// The network the placement names: a VPC, a subnet, an internet gateway, the route table
/// associated with that subnet carrying the default route to it, and a security group of the
/// same network; answers `(subnet id, security group id)`.
fn given_network(started: &Started, row: &Row, index: usize) -> (String, String) {
    let created = ec2(started, row, "CreateVpc", &[("CidrBlock", row.cidr.to_string())]);
    let vpc = element(&created, "vpcId");
    let subnet_cidr = row.cidr.replace("0.0/16", "1.0/24");
    let created = ec2(
        started,
        row,
        "CreateSubnet",
        &[("VpcId", vpc.clone()), ("CidrBlock", subnet_cidr)],
    );
    let subnet = element(&created, "subnetId");
    let created = ec2(started, row, "CreateInternetGateway", &[]);
    let gateway = element(&created, "internetGatewayId");
    let _ = ec2(
        started,
        row,
        "AttachInternetGateway",
        &[
            ("VpcId", vpc.clone()),
            ("InternetGatewayId", gateway.clone()),
        ],
    );
    let created = ec2(started, row, "CreateRouteTable", &[("VpcId", vpc.clone())]);
    let table = element(&created, "routeTableId");
    let _ = ec2(
        started,
        row,
        "CreateRoute",
        &[
            ("RouteTableId", table.clone()),
            ("DestinationCidrBlock", "0.0.0.0/0".to_string()),
            ("GatewayId", gateway),
        ],
    );
    let _ = ec2(
        started,
        row,
        "AssociateRouteTable",
        &[("RouteTableId", table), ("SubnetId", subnet.clone())],
    );
    let created = ec2(
        started,
        row,
        "CreateSecurityGroup",
        &[
            ("GroupName", format!("started-ecs-target-{index}")),
            (
                "GroupDescription",
                "the group the placements of this suite name".to_string(),
            ),
            ("VpcId", vpc),
        ],
    );
    (subnet, element(&created, "groupId"))
}

/// The marker the target told apart by `leg` echoes for the event carrying `token`.
fn proof_line(index: usize, leg: &str, token: &str) -> String {
    format!("started-{index}-{leg}-{token}")
}

/// The command a target's overrides carry for `token`.
fn command(index: usize, leg: &str, token: &str) -> Vec<String> {
    vec![
        "sh".to_string(),
        "-c".to_string(),
        format!("echo {}", proof_line(index, leg, token)),
    ]
}

/// What both targets of a row's rule share: the cluster they run in, the revision they run and
/// the network their tasks join.
struct Estate {
    cluster: String,
    revision: String,
    placement: Value,
}

/// One target of a row's rule: the shared estate, the role of this leg, and the overrides this
/// row states.
fn target(
    row: &Row,
    index: usize,
    leg: &str,
    estate: &Estate,
    role: &str,
    token: &str,
) -> Value {
    let overrides = |command: Value| {
        json!({ "containerOverrides": [{ "name": CONTAINER, "command": command }] }).to_string()
    };
    let mut built = json!({
        "Id": leg,
        "Arn": &estate.cluster,
        "RoleArn": role,
        "EcsParameters": {
            "TaskDefinitionArn": &estate.revision,
            "TaskCount": row.task_count,
            "LaunchType": "FARGATE",
            "NetworkConfiguration": { "awsvpcConfiguration": &estate.placement },
        },
    });
    match row.overrides {
        Overrides::Rendered => {
            built["InputTransformer"] = json!({
                "InputPathsMap": { "token": "$.detail.token" },
                "InputTemplate": overrides(json!([
                    "sh",
                    "-c",
                    format!("echo {}", proof_line(index, leg, "<token>")),
                ])),
            });
        }
        // A constant input carries no event value, so the row that states one pins the token
        // its command echoes when the target is written.
        Overrides::Constant => {
            built["Input"] = json!(overrides(json!(command(index, leg, token))));
        }
    }
    built
}

/// Publish one matching event carrying `token`, which must be accepted entire.
fn publish(started: &Started, row: &Row, token: &str) {
    let (status, body) = events(
        started,
        row,
        "PutEvents",
        &json!({
            "Entries": [{
                "Source": SOURCE,
                "DetailType": DETAIL_TYPE,
                "Detail": json!({ "token": token }).to_string(),
            }],
        }),
    );
    assert_eq!(
        status, 200,
        "case {:?}: PutEvents answered {status}: {body}",
        row.case
    );
    assert_eq!(
        body["FailedEntryCount"],
        json!(0),
        "case {:?}: PutEvents reported a failed entry: {body}",
        row.case
    );
}

/// Every event the group holds, as `(stream, message)` pairs — read the way a consumer of the
/// group reads it.
fn group_lines(started: &Started, row: &Row, group: &str) -> Vec<(String, String)> {
    let (status, body) = logs(started, row, "FilterLogEvents", &json!({ "logGroupName": group }));
    if status != 200 {
        // The group holds no stream until a container's driver opens one, which is the poll's
        // own business; anything else the service answers is this suite's business, so it is
        // not read as an empty group.
        let reported = body["__type"].as_str().unwrap_or_default();
        assert!(
            reported.ends_with(NOTHING_TO_READ_YET),
            "case {:?}: FilterLogEvents on {group} answered {status}: {body}",
            row.case
        );
        return Vec::new();
    }
    body["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|event| {
            Some((
                event["logStreamName"].as_str()?.to_string(),
                event["message"].as_str()?.to_string(),
            ))
        })
        .collect()
}

/// Look again until the group carries `wanted` as many times as the row's delivery placed
/// tasks, and answer the streams those lines arrived in.
///
/// The wait is for the CONDITION — the launch, the container's start and the driver's delivery
/// are all owed by the clock — and the budget is generous.
fn delivered_streams(
    started: &Started,
    row: &Row,
    group: &str,
    wanted: &str,
) -> BTreeSet<String> {
    let deadline = Instant::now() + DELIVERY_WAIT;
    loop {
        let lines = group_lines(started, row, group);
        let streams: BTreeSet<String> = lines
            .iter()
            .filter(|(_, message)| message == wanted)
            .map(|(stream, _)| stream.clone())
            .collect();
        if i64::try_from(streams.len()).unwrap_or_default() >= row.task_count {
            return streams;
        }
        assert!(
            Instant::now() < deadline,
            "case {:?}: expected {} line(s) {wanted:?} in {group} within {DELIVERY_WAIT:?}, got \
             {lines:?}",
            row.case,
            row.task_count
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// Every task the cluster holds, described — across both desired statuses, because a container
/// that echoes one line has ended by the time a reader looks, and a task that RAN is still a
/// task the rule launched.
fn placed_tasks(started: &Started, row: &Row, cluster: &str) -> Vec<Value> {
    let mut arns: Vec<String> = Vec::new();
    for desired in ["RUNNING", "STOPPED"] {
        let listed = ecs(
            started,
            row,
            "ListTasks",
            &json!({ "cluster": cluster, "desiredStatus": desired }),
        );
        arns.extend(
            listed["taskArns"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|arn| arn.as_str().map(str::to_string)),
        );
    }
    if arns.is_empty() {
        return Vec::new();
    }
    let answered = ecs(
        started,
        row,
        "DescribeTasks",
        &json!({ "cluster": cluster, "tasks": arns }),
    );
    answered["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .cloned()
        .collect()
}

/// The commands one task's container overrides carry, one list per overridden container.
fn overridden_commands(task: &Value) -> Vec<Vec<String>> {
    task["overrides"]["containerOverrides"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|entry| {
            entry["command"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|word| word.as_str().map(str::to_string))
                .collect()
        })
        .collect()
}

/// Whether `task` was launched by the target of `leg`, which its own overridden command says.
fn launched_by(task: &Value, marker: &str) -> bool {
    overridden_commands(task)
        .iter()
        .flatten()
        .any(|word| word.contains(marker))
}

/// RULE: on the emulator a client starts, every matching event launches the task each
/// permitted Amazon ECS target describes — one stream per task, carrying the overrides the
/// target asked for — and launches nothing at all for the target whose role may not hand the
/// execution role over, until exactly that statement is written.
#[test]
fn every_matching_event_launches_each_permitted_ecs_target_on_the_started_binary() {
    let started = Started::start("events-ecs-target-launch");

    for (index, row) in ROWS.iter().enumerate() {
        let cluster_name = format!("started-ecs-target-{index}");
        let family = format!("started-ecs-target-{index}");
        let group = format!("/ecs/started-ecs-target-{index}");
        let rule = format!("started-ecs-target-{index}");
        let control_marker = proof_line(index, "good", "");
        let gated_marker = proof_line(index, "bad", "");

        let (subnet, security_group) = given_network(&started, row, index);
        let created = ecs(
            &started,
            row,
            "CreateCluster",
            &json!({ "clusterName": &cluster_name }),
        );
        let cluster = created["cluster"]["clusterArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no clusterArn in {created}", row.case))
            .to_string();
        let (status, created) = logs(
            &started,
            row,
            "CreateLogGroup",
            &json!({ "logGroupName": &group }),
        );
        assert_eq!(
            status, 200,
            "case {:?}: CreateLogGroup answered {status}: {created}",
            row.case
        );

        let execution_name = format!("started-ecs-execution-{index}");
        let execution_role = given_role(&started, row, &execution_name, TASKS_SERVICE_PRINCIPAL);
        let _ = iam(
            &started,
            row,
            "AttachRolePolicy",
            &[
                ("RoleName", execution_name),
                ("PolicyArn", EXECUTION_ROLE_POLICY_ARN.to_string()),
            ],
        );
        let registered = ecs(
            &started,
            row,
            "RegisterTaskDefinition",
            &json!({
                "family": &family,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "256",
                "memory": "512",
                "executionRoleArn": &execution_role,
                "containerDefinitions": [{
                    "name": CONTAINER,
                    "image": IMAGE,
                    "essential": true,
                    "logConfiguration": {
                        "logDriver": "awslogs",
                        "options": {
                            "awslogs-group": &group,
                            "awslogs-region": row.region,
                            "awslogs-stream-prefix": STREAM_PREFIX,
                        },
                    },
                }],
            }),
        );
        let revision = registered["taskDefinition"]["taskDefinitionArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no taskDefinitionArn in {registered}", row.case))
            .to_string();
        let family_revisions = format!(
            "{}:*",
            revision
                .rsplit_once(':')
                .map(|(stem, _)| stem)
                .unwrap_or(&revision)
        );
        let run_grant = run_task_grant(&family_revisions, &cluster);
        let pass_grant = pass_role_grant(&execution_role);

        // The two roles differ in ONE statement, and in nothing else.
        let control_name = format!("started-ecs-good-{index}");
        let gated_name = format!("started-ecs-bad-{index}");
        let control_role = given_role(&started, row, &control_name, EVENTS_PRINCIPAL);
        put_role_policy(&started, row, &control_name, "run", &run_grant);
        put_role_policy(&started, row, &control_name, "pass", &pass_grant);
        let gated_role = given_role(&started, row, &gated_name, EVENTS_PRINCIPAL);
        put_role_policy(&started, row, &gated_name, "run", &run_grant);

        let (status, body) = events(
            &started,
            row,
            "PutRule",
            &json!({
                "Name": &rule,
                "EventPattern": json!({ "source": [SOURCE], "detail-type": [DETAIL_TYPE] })
                    .to_string(),
                "State": "ENABLED",
            }),
        );
        assert_eq!(
            status, 200,
            "case {:?}: PutRule answered {status}: {body}",
            row.case
        );
        let estate = Estate {
            cluster: cluster.clone(),
            revision: revision.clone(),
            placement: json!({
                "Subnets": [&subnet],
                "SecurityGroups": [&security_group],
                // The address the task's own interface holds, which is what lets the placement
                // reach the registry its container's image is held in.
                "AssignPublicIp": "ENABLED",
            }),
        };
        let (status, body) = events(
            &started,
            row,
            "PutTargets",
            &json!({
                "Rule": &rule,
                "Targets": [
                    target(row, index, "good", &estate, &control_role, "t1"),
                    target(row, index, "bad", &estate, &gated_role, "t1"),
                ],
            }),
        );
        assert_eq!(
            status, 200,
            "case {:?}: PutTargets answered {status}: {body}",
            row.case
        );
        assert_eq!(
            body["FailedEntryCount"],
            json!(0),
            "case {:?}: both targets must be stored, the one with no hand-over grant \
             included: {body}",
            row.case
        );

        // The permitted target launched the tasks it asked for, each writing its own line in
        // its OWN stream.
        publish(&started, row, "t1");
        let first = delivered_streams(
            &started,
            row,
            &group,
            &proof_line(index, "good", "t1"),
        );
        assert_eq!(
            i64::try_from(first.len()).unwrap_or_default(),
            row.task_count,
            "case {:?}: each task of one delivery writes its line in its own stream, got \
             {first:?}",
            row.case
        );

        // The control target's line for this event is there, so this delivery pass has run;
        // the group is then watched for a further window, because a gated launch that landed a
        // moment later would still be a launch. The gated target launched NOTHING for this
        // event — no line, and no task.
        let watching = Instant::now();
        loop {
            let lines = group_lines(&started, row, &group);
            assert!(
                !lines
                    .iter()
                    .any(|(_, message)| message.contains(&gated_marker)),
                "case {:?}: no line of {gated_marker:?} may reach {group} before the grant, got \
                 {lines:?}",
                row.case
            );
            if watching.elapsed() >= WITHHELD_WINDOW {
                break;
            }
            std::thread::sleep(LOOK_INTERVAL);
        }
        let tasks = placed_tasks(&started, row, &cluster);
        let gated_tasks: Vec<&Value> = tasks
            .iter()
            .filter(|task| launched_by(task, &gated_marker))
            .collect();
        assert!(
            gated_tasks.is_empty(),
            "case {:?}: no task may be placed for the gated target before the grant, got \
             {gated_tasks:?}",
            row.case
        );
        let control_tasks = tasks
            .iter()
            .filter(|task| launched_by(task, &control_marker))
            .count();
        assert_eq!(
            i64::try_from(control_tasks).unwrap_or_default(),
            row.task_count,
            "case {:?}: the delivery must have placed the tasks the target asked for, got \
             {control_tasks} over {tasks:?}",
            row.case
        );

        // A second matching event launches AGAIN, in streams of its own: a delivery is per
        // event, not per target. The row whose overrides are a constant carries the same
        // command for every event, so its second delivery is read on its task count instead.
        if row.overrides == Overrides::Rendered {
            publish(&started, row, "t2");
            let second = delivered_streams(
                &started,
                row,
                &group,
                &proof_line(index, "good", "t2"),
            );
            assert!(
                first.is_disjoint(&second),
                "case {:?}: each delivery launches its own task, so each line arrives in its \
                 own stream, got {first:?} and {second:?}",
                row.case
            );
            // And nothing of the gated target's for that event either, read once its own
            // delivery pass has run.
            let lines = group_lines(&started, row, &group);
            assert!(
                !lines
                    .iter()
                    .any(|(_, message)| message.contains(&gated_marker)),
                "case {:?}: no line of {gated_marker:?} may reach {group} for a second event \
                 published before the grant, got {lines:?}",
                row.case
            );
        }

        // Granting exactly the missing statement makes the SAME target launch for the next
        // event, and only for it: nothing published before the grant is launched retroactively.
        put_role_policy(&started, row, &gated_name, "pass", &pass_grant);
        let repaired_token = if row.overrides == Overrides::Rendered {
            "t3"
        } else {
            "t1"
        };
        publish(&started, row, repaired_token);
        let repaired = delivered_streams(
            &started,
            row,
            &group,
            &proof_line(index, "bad", repaired_token),
        );
        assert_eq!(
            i64::try_from(repaired.len()).unwrap_or_default(),
            row.task_count,
            "case {:?}: the repaired target launches for the next event, got {repaired:?}",
            row.case
        );
        let commands: Vec<Vec<String>> = placed_tasks(&started, row, &cluster)
            .iter()
            .filter(|task| launched_by(task, &gated_marker))
            .flat_map(overridden_commands)
            .collect();
        let expected_commands =
            vec![command(index, "bad", repaired_token); usize::try_from(row.task_count).unwrap_or_default()];
        assert_eq!(
            commands, expected_commands,
            "case {:?}: exactly the post-grant event must have launched the gated target's \
             tasks, each carrying the command that target asked for",
            row.case
        );
    }
}
