// SPDX-License-Identifier: CC0-1.0

//! The ECS-on-EC2 capacity-provider estate a CloudFormation stack declares, driven against the
//! emulator a customer STARTS: the built binary on its own TLS port, every call signed as an SDK
//! signs one, every service crate mounted on the one engine of that process.
//!
//! RULE under test, from `CapacityProviderStrategyItem` ("capacity providers that are already
//! associated with a cluster"), `AutoScalingGroupProvider$autoScalingGroupArn` (the binding onto
//! the group that runs that capacity) and "the EC2 launch type runs your tasks on Amazon EC2
//! instances registered to your cluster":
//!
//! > **An Auto Scaling group behind a capacity provider associated with a cluster IS that
//! > cluster's capacity, for a client that reads nothing but Amazon ECS.** Once the stack that
//! > declares the estate reaches a terminal `CREATE_COMPLETE`, `ListContainerInstances` and
//! > `DescribeContainerInstances` report the group's machine as an `ACTIVE`, agent-connected
//! > container instance of the cluster, and a `RunTask` on that cluster is answered with no
//! > `failures` and one task that settles `RUNNING` with `launchType` `EC2` on that container
//! > instance — whether the run names the provider in its own `capacityProviderStrategy` or
//! > leaves it to the cluster's `defaultCapacityProviderStrategy` — and the stack then comes down
//! > again to a terminal `DELETE_COMPLETE`.
//!
//! The clause that makes this suite worth its place in this target is "a client that reads
//! nothing but Amazon ECS": between the `CreateStack` and the placement, the only calls made are
//! CloudFormation's own status read and Amazon ECS's, so nothing the capacity depends on is
//! materialised by a read of the service that OWNS the group or the machine. That is how a client
//! drives this estate, and it is the axis no in-process router can see: the ten-row table of how
//! the estate is DECLARED lives in the CloudFormation crate
//! (`ecs_capacity_provider_stack_registers_its_container_instance.rs`) and the registration
//! itself in the Amazon ECS crate (`asg_backed_provider_capacity_runs_a_task.rs`), both in
//! process; what they cannot drive is the booted binary's own front door, its signature
//! verification and its multi-threaded runtime. The husks beside this file
//! (`ecs_capacity_provider_estate_on_a_started_emulator`,
//! `ecs_capacity_provider_stack_is_usable_for_run_task`) are where that driving used to stand,
//! each pointing at the other; this is the one that stands.
//!
//! The rows differ along what the rule generalises over: HOW the run names the capacity it wants
//! — the provider named in the request's own strategy, and the cluster's default strategy
//! standing in for it — and what the cluster's workload is when the teardown is asked for (the
//! task released first, or still running on the group's capacity). Both estates are driven AT
//! ONCE, each on a thread of its own, because a started binary serves its front door from a
//! multi-threaded runtime: two clients driving two estates through it is what a client meets.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::{form_encode, opt_element};
use crate::started_emulator::{Started, LOOK_INTERVAL};

/// The Region the whole estate is signed for.
const REGION: &str = "us-east-1";

/// How long one clock-owed move of this scenario is given: the stack's resources coming up, the
/// agent registration the launched machine owes its cluster, and the placement the task then
/// gets. Generous, and only here so a failure is a failure rather than a hang; what is asserted
/// is the CONDITION, never how long it took.
const SETTLE_DEADLINE: Duration = Duration::from_secs(45);

/// The published parameter that recommends the ECS-optimized AMI, which is where a client reads
/// the image its container hosts boot from.
const IMAGE_PARAMETER: &str = "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id";

/// The statuses a `CreateStack` may settle in, every one of which ends a client's wait, and the
/// one a stack of valid resources reaches.
const TERMINAL_CREATE_STATUSES: [&str; 4] = [
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
];
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The same for a `DeleteStack`, and the one a stack whose resources all come away reaches.
const TERMINAL_DELETE_STATUSES: [&str; 2] = ["DELETE_COMPLETE", "DELETE_FAILED"];
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// `ContainerInstance$status` of a registration whose machine can take placements.
const ACTIVE: &str = "ACTIVE";

/// How one row's `RunTask` names the capacity it wants.
#[derive(Debug, Clone, Copy)]
enum Names {
    /// `RunTask$capacityProviderStrategy` naming the provider.
    OwnStrategy,
    /// Nothing at all: the cluster's `defaultCapacityProviderStrategy` is what the run takes.
    ClusterDefault,
}

/// One row: its own estate, so what it reads can only come from the machine its own group
/// launched.
struct Row {
    case: &'static str,
    stack: &'static str,
    cluster: &'static str,
    provider: &'static str,
    family: &'static str,
    names: Names,
    /// Whether the task the row placed is released before the stack is deleted, or still running
    /// on the capacity the group gave the cluster when the delete is asked for.
    release_the_task: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the run names the provider in its own strategy",
        stack: "startedcp-named",
        cluster: "startedcp-named-cluster",
        provider: "startedcp-named-cp",
        family: "startedcp-named-task",
        names: Names::OwnStrategy,
        release_the_task: true,
    },
    Row {
        case: "the run names no strategy, so the cluster's default places it",
        stack: "startedcp-default",
        cluster: "startedcp-default-cluster",
        provider: "startedcp-default-cp",
        family: "startedcp-default-task",
        names: Names::ClusterDefault,
        release_the_task: false,
    },
];

/// One signed `X-Amz-Target` RPC call on the started emulator's HTTPS port.
fn rpc(started: &Started, signing_name: &str, target: &str, body: &Value) -> (u16, Value) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://127.0.0.1:{}/", started.port()))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", target)
        .body(body.to_string().into_bytes())
        .expect("the test request is well formed");
    let request = started.signed(request, signing_name, REGION);
    let request: reqwest::blocking::Request = request.try_into().expect("the request converts");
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
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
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
    let request = started.signed(request, signing_name, REGION);
    let request: reqwest::blocking::Request = request.try_into().expect("the request converts");
    let response = started
        .client()
        .execute(request)
        .expect("the started emulator answers");
    let status = response.status().as_u16();
    (status, response.text().unwrap_or_default())
}

/// One Amazon ECS call that must be served; answers its parsed body.
fn ecs(started: &Started, case: &str, operation: &str, body: &Value) -> Value {
    let (status, answered) = rpc(
        started,
        "ecs",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        body,
    );
    assert_eq!(
        status, 200,
        "case {case:?}: ecs {operation} answered {status}: {answered}"
    );
    answered
}

/// One CloudFormation call that must be served; answers its XML body.
fn cloudformation(started: &Started, case: &str, action: &str, params: &[(&str, String)]) -> String {
    let (status, body) = query(started, "cloudformation", "2010-05-15", action, params);
    assert_eq!(
        status, 200,
        "case {case:?}: cloudformation {action} answered {status}: {body}"
    );
    body
}

/// The first value of an XML element, read out of an awsQuery answer.
fn first(body: &str, name: &str) -> Option<String> {
    opt_element(body, name)
}

/// The template one row deploys: the cluster, the instance role and profile the container agent
/// runs under, the launch template whose user data configures that agent with this row's cluster,
/// the group at capacity one, the capacity provider over that group and the association that
/// binds the provider to the cluster as its default strategy.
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
          Arn: !GetAtt InstanceProfile.Arn
        SecurityGroupIds:
          - {security_group}
        UserData:
          Fn::Base64: !Sub "#!/bin/bash\necho ECS_CLUSTER={cluster} >> /etc/ecs/ecs.config\n"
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

/// Read the stack until it reports one of `terminal`, and answer the status it last read.
fn settled_stack(started: &Started, case: &str, stack: &str, terminal: &[&str]) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let body = cloudformation(
            started,
            case,
            "DescribeStacks",
            &[("StackName", stack.to_string())],
        );
        let reported = first(&body, "StackStatus").unwrap_or_default();
        if terminal.contains(&reported.as_str()) || Instant::now() >= deadline {
            return reported;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// The `ACTIVE`, agent-connected container instance of `cluster`, waited for through Amazon ECS's
/// own reads alone — `None` once the deadline has passed with none.
fn active_container_instance(started: &Started, case: &str, cluster: &str) -> Option<String> {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let listed = ecs(
            started,
            case,
            "ListContainerInstances",
            &json!({ "cluster": cluster, "status": ACTIVE }),
        );
        let arns: Vec<String> = listed["containerInstanceArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        if !arns.is_empty() {
            let described = ecs(
                started,
                case,
                "DescribeContainerInstances",
                &json!({ "cluster": cluster, "containerInstances": arns }),
            );
            let connected = described["containerInstances"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|instance| {
                    instance["agentConnected"].as_bool() == Some(true)
                        && instance["status"].as_str() == Some(ACTIVE)
                })
                .and_then(|instance| instance["containerInstanceArn"].as_str())
                .map(str::to_string);
            if connected.is_some() {
                return connected;
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// One task of `cluster`, read until its placement has settled.
fn settled_task(started: &Started, case: &str, cluster: &str, task: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let described = ecs(
            started,
            case,
            "DescribeTasks",
            &json!({ "cluster": cluster, "tasks": [task] }),
        );
        let reported = described["tasks"][0].clone();
        let status = reported["lastStatus"].as_str().unwrap_or_default();
        if status == "RUNNING" || status == "STOPPED" || Instant::now() >= deadline {
            return reported;
        }
        std::thread::sleep(LOOK_INTERVAL);
    }
}

#[test]
fn a_declared_capacity_provider_estate_places_a_task_for_a_client_reading_only_ecs() {
    let started = Started::start("ecs-asg-capacity-provider");
    let setup = "setup";

    // The ECS-optimized AMI id, read the way a client reads it.
    let (status, parameter) = rpc(
        &started,
        "ssm",
        "AmazonSSM.GetParameter",
        &json!({ "Name": IMAGE_PARAMETER }),
    );
    assert_eq!(
        status, 200,
        "case {setup:?}: expected the published AMI parameter, got {status} with {parameter}"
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
    let (status, subnets) = query(
        &started,
        "ec2",
        "2016-11-15",
        "DescribeSubnets",
        &[
            ("Filter.1.Name", "default-for-az".to_string()),
            ("Filter.1.Value.1", "true".to_string()),
        ],
    );
    assert_eq!(
        status, 200,
        "case {setup:?}: expected HTTP 200 from DescribeSubnets, got {status} with {subnets}"
    );
    let subnet = first(&subnets, "subnetId")
        .unwrap_or_else(|| panic!("case {setup:?}: no default subnet in {subnets}"));
    let (status, groups) = query(
        &started,
        "ec2",
        "2016-11-15",
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "group-name".to_string()),
            ("Filter.1.Value.1", "default".to_string()),
        ],
    );
    assert_eq!(
        status, 200,
        "case {setup:?}: expected HTTP 200 from DescribeSecurityGroups, got {status} with {groups}"
    );
    let security_group = first(&groups, "groupId")
        .unwrap_or_else(|| panic!("case {setup:?}: no default security group in {groups}"));

    std::thread::scope(|scope| {
        let threads: Vec<_> = ROWS
            .iter()
            .map(|row| {
                let started = &started;
                let image = image.clone();
                let subnet = subnet.clone();
                let security_group = security_group.clone();
                scope.spawn(move || drive(started, row, &image, &subnet, &security_group))
            })
            .collect();
        for thread in threads {
            thread.join().expect("the row's estate was driven");
        }
    });
}

/// Drive one row's whole estate: declare it, wait for the capacity it owes the cluster through
/// Amazon ECS's own reads alone, place a task on it and take the estate down again.
fn drive(started: &Started, row: &Row, image: &str, subnet: &str, security_group: &str) {
    let case = row.case;
    let body = template(row, image, subnet, security_group);
    let created = cloudformation(
        started,
        case,
        "CreateStack",
        &[
            ("StackName", row.stack.to_string()),
            ("TemplateBody", body),
            ("Capabilities.member.1", "CAPABILITY_IAM".to_string()),
        ],
    );
    let stack_id = first(&created, "StackId").unwrap_or_else(|| {
        panic!("case {case:?}: expected a StackId from CreateStack, got {created}")
    });

    let status = settled_stack(started, case, row.stack, &TERMINAL_CREATE_STATUSES);
    assert_eq!(
        status,
        CREATE_COMPLETE,
        "case {case:?}: expected the stack to settle {CREATE_COMPLETE}, got {status:?}; the stack \
         reported {:?}",
        cloudformation(
            started,
            case,
            "DescribeStackEvents",
            &[("StackName", row.stack.to_string())],
        ),
    );

    // The capacity the provider's group gives the cluster, read through Amazon ECS alone.
    let instance = active_container_instance(started, case, row.cluster).unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected an {ACTIVE}, agent-connected container instance of {:?}; the \
             emulator logged:\n{}",
            row.cluster,
            started.log(),
        )
    });

    ecs(
        started,
        case,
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

    let mut request = json!({
        "cluster": row.cluster,
        "taskDefinition": row.family,
        "count": 1,
    });
    if let Names::OwnStrategy = row.names {
        request["capacityProviderStrategy"] =
            json!([{ "capacityProvider": row.provider, "weight": 1 }]);
    }
    let run = ecs(started, case, "RunTask", &request);
    assert!(
        run["failures"]
            .as_array()
            .is_none_or(|failures| failures.is_empty()),
        "case {case:?}: expected the run to report no failures, got {run}"
    );
    let task = run["tasks"][0]["taskArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no task in {run}"))
        .to_string();

    let placed = settled_task(started, case, row.cluster, &task);
    assert_eq!(
        (
            placed["lastStatus"].as_str(),
            placed["launchType"].as_str(),
            placed["containerInstanceArn"].as_str(),
        ),
        (Some("RUNNING"), Some("EC2"), Some(instance.as_str())),
        "case {case:?}: expected the task RUNNING with launchType EC2 on {instance}, got {placed}"
    );

    // And the estate comes DOWN again: the teardown a client makes once it is done with the
    // capacity, with the task it placed released first or still running on that capacity.
    if row.release_the_task {
        let stopped = ecs(
            started,
            case,
            "StopTask",
            &json!({ "cluster": row.cluster, "task": task, "reason": "the case is over" }),
        );
        assert_eq!(
            stopped["task"]["desiredStatus"].as_str(),
            Some("STOPPED"),
            "case {case:?}: expected the stop to be recorded on the task, got {stopped}"
        );
    }
    cloudformation(
        started,
        case,
        "DeleteStack",
        &[("StackName", row.stack.to_string())],
    );
    let status = settled_stack(started, case, &stack_id, &TERMINAL_DELETE_STATUSES);
    assert_eq!(
        status,
        DELETE_COMPLETE,
        "case {case:?}: expected the stack to settle {DELETE_COMPLETE}, got {status:?}; the stack \
         reported {:?}",
        cloudformation(
            started,
            case,
            "DescribeStackEvents",
            &[("StackName", stack_id.clone())],
        ),
    );
}
