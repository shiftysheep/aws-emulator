// SPDX-License-Identifier: CC0-1.0

//! The ECS-on-EC2 capacity-provider estate a CloudFormation stack declares, driven against the
//! emulator a client STARTS: the built binary on its own TLS front door, with request-signature
//! verification on, reached with the credentials it publishes — the way a client, an SDK or a
//! replayed scenario reaches it, rather than through the in-process router.
//!
//! RULE under test, from the members the placement is judged by: `ContainerInstance$status`
//! documents `ACTIVE` as the status in which "the container instance can accept tasks",
//! `ContainerInstance$agentConnected` that "only instances connected to an agent can accept
//! task placement requests", `ContainerInstance$capacityProviderName` as "the capacity provider
//! that's associated with the container instance", and `CapacityProviderStrategyItem` that
//! "only capacity providers that are already associated with a cluster ... can be used in a
//! capacity provider strategy":
//!
//! > **An Auto Scaling group-backed capacity provider associated with a cluster IS that
//! > cluster's capacity, over the front door a client dials**: the group's machine registers as
//! > an `ACTIVE`, agent-connected container instance reporting that provider, a placement routed
//! > through the provider lands an `EC2` task on that instance and reaches `RUNNING`, and the
//! > stack that declared the estate comes down again afterwards.
//!
//! The rows differ along what the rule generalises over: HOW the placement names the provider —
//! the strategy the run itself carries, and the cluster's own
//! `defaultCapacityProviderStrategy`, which a run that names neither a strategy nor a launch
//! type is placed through.
//!
//! Why this suite drives the STARTED binary rather than the assembled router, which
//! [`crate::ecs_capacity_provider_stack_is_usable_for_run_task`] already does: the capacity a
//! declared provider yields is read by clients over that front door, and nothing else in this
//! target drives this estate through the process a client starts — TLS, signature verification,
//! the published credentials and the binary's own runtime included.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::Started;
use crate::query_wire::{elements, opt_element};

/// How a read waits for the clock-owed moves this estate is made of — the stack's resources, the
/// agent registration the launched machine owes its cluster, the placement the task then gets and
/// the teardown. The deadline is only here so a failure is a failure rather than a hang; what
/// every case asserts is the CONDITION, never how long it took.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(200);
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The statuses a stack operation settles in, every one of which ends a client's wait.
const TERMINAL_STATUSES: [&str; 7] = [
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
    "DELETE_COMPLETE",
    "DELETE_FAILED",
    "UPDATE_ROLLBACK_COMPLETE",
];

/// The published parameter that recommends the ECS-optimized AMI, which is where a client reads
/// the image its container hosts boot from.
const ECS_OPTIMIZED_IMAGE_PARAMETER: &str =
    "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id";

/// One row: the estate it declares, and whether the run names the provider itself.
struct Row {
    case: &'static str,
    stack: &'static str,
    cluster: &'static str,
    provider: &'static str,
    family: &'static str,
    /// Whether `RunTask` carries the provider's own `capacityProviderStrategy`. A row that does
    /// not carries neither a strategy nor a launch type, so the cluster's default strategy is
    /// what routes it.
    strategy_in_the_request: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the provider named in the run's own capacityProviderStrategy",
        stack: "cpstarted-named",
        cluster: "cpstarted-named-cluster",
        provider: "cpstarted-named-provider",
        family: "cpstarted-named-task",
        strategy_in_the_request: true,
    },
    Row {
        case: "the cluster's own default capacity-provider strategy",
        stack: "cpstarted-default",
        cluster: "cpstarted-default-cluster",
        provider: "cpstarted-default-provider",
        family: "cpstarted-default-task",
        strategy_in_the_request: false,
    },
];

/// The template one row deploys: the estate a client really provisions — the ECS-optimized AMI
/// the published Systems Manager parameter recommends, a default subnet and the default security
/// group of the account's own network, the instance role and profile the container agent runs
/// under, and the group at desired capacity one.
fn template(row: &Row, image: &str, subnet: &str, security_group: &str) -> String {
    format!(
        r##"Resources:
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
      ClusterName: {cluster}
  InstanceRole:
    Type: AWS::IAM::Role
    Properties:
      AssumeRolePolicyDocument:
        Version: "2012-10-17"
        Statement:
          - Effect: Allow
            Principal:
              Service: ec2.amazonaws.com
            Action: sts:AssumeRole
      ManagedPolicyArns:
        - arn:aws:iam::aws:policy/service-role/AmazonEC2ContainerServiceforEC2Role
  InstanceProfile:
    Type: AWS::IAM::InstanceProfile
    Properties:
      Roles:
        - !Ref InstanceRole
  LaunchTemplate:
    Type: AWS::EC2::LaunchTemplate
    Properties:
      LaunchTemplateName: {cluster}-lt
      LaunchTemplateData:
        ImageId: {image}
        InstanceType: t3.micro
        IamInstanceProfile:
          Name: !Ref InstanceProfile
        SecurityGroupIds:
          - {security_group}
        UserData:
          Fn::Base64: !Sub "#!/bin/bash\necho ECS_CLUSTER=${{Cluster}} >> /etc/ecs/ecs.config\n"
  Asg:
    Type: AWS::AutoScaling::AutoScalingGroup
    Properties:
      MinSize: "1"
      MaxSize: "1"
      DesiredCapacity: "1"
      VPCZoneIdentifier:
        - {subnet}
      LaunchTemplate:
        LaunchTemplateId: !Ref LaunchTemplate
        Version: !GetAtt LaunchTemplate.LatestVersionNumber
  Provider:
    Type: AWS::ECS::CapacityProvider
    Properties:
      Name: {provider}
      AutoScalingGroupProvider:
        AutoScalingGroupArn: !Ref Asg
        ManagedScaling:
          Status: ENABLED
          TargetCapacity: 100
        ManagedTerminationProtection: DISABLED
  Associations:
    Type: AWS::ECS::ClusterCapacityProviderAssociations
    Properties:
      Cluster: !Ref Cluster
      CapacityProviders:
        - !Ref Provider
      DefaultCapacityProviderStrategy:
        - CapacityProvider: !Ref Provider
          Weight: 1
"##,
        cluster = row.cluster,
        provider = row.provider,
    )
}

/// One awsJson1.1 call over the harness's own RPC leg, answered as the document it carries.
fn json_call(started: &Started, signing_name: &str, target: &str, request: &Value) -> (u16, Value) {
    let (status, body) = started.rpc(signing_name, target, "application/x-amz-json-1.1", request);
    (
        status,
        serde_json::from_str(&body).unwrap_or(Value::String(body)),
    )
}

/// One Amazon ECS operation.
fn ecs(started: &Started, operation: &str, request: &Value) -> (u16, Value) {
    json_call(
        started,
        "ecs",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        request,
    )
}

/// One Amazon EC2 call over the harness's own form-wire leg.
fn ec2(started: &Started, action: &str, params: &[(&str, &str)]) -> (u16, String) {
    started.form_call("ec2", "2016-11-15", action, params)
}

/// Read the stack until it reports a status no operation is still in flight in.
fn settled_stack(started: &Started, case: &str, stack_id: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = started.cloudformation("DescribeStacks", &[("StackName", stack_id)]);
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if status == 200 && TERMINAL_STATUSES.contains(&reported.as_str()) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack_id} to settle, last read {status} {body}"
        );
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }
}

/// The reasons the stack's events carry, for a failure message.
fn event_reasons(started: &Started, stack_id: &str) -> Vec<String> {
    let (_, body) = started.cloudformation("DescribeStackEvents", &[("StackName", stack_id)]);
    elements(&body, "ResourceStatusReason")
}

/// The `ACTIVE`, agent-connected container instance of `cluster`, with the capacity provider it
/// reports — looked for until one appears, `None` once the deadline has passed with none.
fn active_container_instance(
    started: &Started,
    case: &str,
    cluster: &str,
) -> Option<(String, Option<String>)> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, listed) = ecs(
            started,
            "ListContainerInstances",
            &json!({ "cluster": cluster, "status": "ACTIVE" }),
        );
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from ListContainerInstances, got {code} with {listed}"
        );
        let arns: Vec<String> = listed["containerInstanceArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if !arns.is_empty() {
            let (code, described) = ecs(
                started,
                "DescribeContainerInstances",
                &json!({ "cluster": cluster, "containerInstances": arns }),
            );
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from DescribeContainerInstances, got {code} \
                 with {described}"
            );
            let connected = described["containerInstances"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|held| {
                    held["agentConnected"].as_bool() == Some(true)
                        && held["status"].as_str() == Some("ACTIVE")
                })
                .and_then(|held| {
                    Some((
                        held["containerInstanceArn"].as_str()?.to_string(),
                        held["capacityProviderName"].as_str().map(str::to_string),
                    ))
                });
            if connected.is_some() {
                return connected;
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }
}

/// One task of `cluster`, read until its placement has settled.
fn settled_task(started: &Started, case: &str, cluster: &str, task: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, described) = ecs(
            started,
            "DescribeTasks",
            &json!({ "cluster": cluster, "tasks": [task] }),
        );
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from DescribeTasks, got {code} with {described}"
        );
        let reported = described["tasks"][0].clone();
        let status = reported["lastStatus"].as_str().unwrap_or_default();
        if status == "RUNNING" || status == "STOPPED" || Instant::now() >= deadline {
            return reported;
        }
        std::thread::sleep(LOOK_AGAIN_AFTER);
    }
}

#[test]
fn a_declared_capacity_provider_is_usable_capacity_on_the_started_emulator() {
    let started = Started::start();
    let setup = "setup";

    // The ECS-optimized AMI id, read the way a client reads it.
    let (code, parameter) = json_call(
        &started,
        "ssm",
        "AmazonSSM.GetParameter",
        &json!({ "Name": ECS_OPTIMIZED_IMAGE_PARAMETER }),
    );
    assert_eq!(
        code, 200,
        "case {setup:?}: expected the published AMI parameter, got {code} with {parameter}"
    );
    let image = parameter["Parameter"]["Value"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        image.starts_with("ami-"),
        "case {setup:?}: expected an AMI id from the parameter, got {parameter}"
    );

    // A default subnet of the account's own network, and that network's default security group.
    let (code, subnets) = ec2(
        &started,
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "default-for-az"),
            ("Filter.1.Value.1", "true"),
        ],
    );
    assert_eq!(
        code, 200,
        "case {setup:?}: expected HTTP 200 from DescribeSubnets, got {code} with {subnets}"
    );
    let subnet = elements(&subnets, "subnetId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {setup:?}: no default subnet in {subnets}"));
    let (code, groups) = ec2(
        &started,
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "group-name"),
            ("Filter.1.Value.1", "default"),
        ],
    );
    assert_eq!(
        code, 200,
        "case {setup:?}: expected HTTP 200 from DescribeSecurityGroups, got {code} with {groups}"
    );
    let security_group = elements(&groups, "groupId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {setup:?}: no default security group in {groups}"));

    for row in ROWS {
        let case = row.case;
        let body = template(row, &image, &subnet, &security_group);
        let (code, created) = started.cloudformation(
            "CreateStack",
            &[
                ("StackName", row.stack),
                ("TemplateBody", &body),
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        );
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {code} with {created}"
        );
        let stack_id = opt_element(&created, "StackId")
            .unwrap_or_else(|| panic!("case {case:?}: no StackId in {created}"));

        let status = settled_stack(&started, case, &stack_id);
        assert_eq!(
            status,
            "CREATE_COMPLETE",
            "case {case:?}: expected the stack to settle CREATE_COMPLETE, got {status:?}; the \
             stack reported {:?}",
            event_reasons(&started, &stack_id),
        );

        // The capacity the provider's group gives the cluster: an ACTIVE, agent-connected
        // container instance, which is what tells a client the provider can take tasks.
        let (instance, reported_provider) = active_container_instance(&started, case, row.cluster)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected an ACTIVE, agent-connected container instance in {:?}",
                    row.cluster,
                )
            });
        assert_eq!(
            reported_provider.as_deref(),
            Some(row.provider),
            "case {case:?}: expected {instance} to report the provider that launched it, got \
             {reported_provider:?}"
        );

        let (code, registered) = ecs(
            &started,
            "RegisterTaskDefinition",
            &json!({
                "family": row.family,
                "networkMode": "bridge",
                "containerDefinitions": [{
                    "name": "app",
                    "image": "public.ecr.aws/docker/library/busybox:1.36",
                    "command": ["sh", "-c", "sleep 300"],
                    "memory": 128,
                    "essential": true,
                }],
            }),
        );
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from RegisterTaskDefinition, got {code} with \
             {registered}"
        );

        let mut request = json!({
            "cluster": row.cluster,
            "taskDefinition": row.family,
            "count": 1,
        });
        if row.strategy_in_the_request {
            request["capacityProviderStrategy"] =
                json!([{ "capacityProvider": row.provider, "weight": 1 }]);
        }
        let (code, run) = ecs(&started, "RunTask", &request);
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from RunTask, got {code} with {run}"
        );
        assert!(
            run["failures"]
                .as_array()
                .is_none_or(|failures| failures.is_empty()),
            "case {case:?}: expected the run through the provider to report no failures, got {run}"
        );
        let task = run["tasks"][0]["taskArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no task in {run}"))
            .to_string();

        let placed = settled_task(&started, case, row.cluster, &task);
        assert_eq!(
            (
                placed["lastStatus"].as_str(),
                placed["launchType"].as_str(),
                placed["containerInstanceArn"].as_str(),
                placed["capacityProviderName"].as_str(),
            ),
            (
                Some("RUNNING"),
                Some("EC2"),
                Some(instance.as_str()),
                Some(row.provider)
            ),
            "case {case:?}: expected the task RUNNING with launchType EC2 on {instance} through \
             {:?}, got {placed}",
            row.provider,
        );

        // The teardown a client makes once it has released the task it placed.
        let (code, stopped) = ecs(
            &started,
            "StopTask",
            &json!({ "cluster": row.cluster, "task": task, "reason": "the case is over" }),
        );
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from StopTask, got {code} with {stopped}"
        );
        let (code, deleted) = started.cloudformation("DeleteStack", &[("StackName", row.stack)]);
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with {deleted}"
        );
        let status = settled_stack(&started, case, &stack_id);
        assert_eq!(
            status,
            "DELETE_COMPLETE",
            "case {case:?}: expected the stack to settle DELETE_COMPLETE, got {status:?}; the \
             stack reported {:?}",
            event_reasons(&started, &stack_id),
        );
    }
}
