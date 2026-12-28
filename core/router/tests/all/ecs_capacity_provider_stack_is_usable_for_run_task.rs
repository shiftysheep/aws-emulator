// SPDX-License-Identifier: CC0-1.0

//! The Amazon ECS on Amazon EC2 capacity-provider estate a CloudFormation stack declares, driven
//! against the emulator a client STARTS — its own TLS front door, the request signature it
//! verifies and the credentials the process published — by a client that reads nothing but the
//! public APIs.
//!
//! # The rule under test
//!
//! `CapacityProviderStrategyItem` is about "capacity providers that are already associated with a
//! cluster", `AutoScalingGroupProvider$autoScalingGroupArn` is the binding onto the group that
//! runs that capacity, "the EC2 launch type runs your tasks on Amazon EC2 instances registered to
//! your cluster", and `DeleteStack` takes a stack down whatever its resources were last used for.
//! So:
//!
//! > **An Auto Scaling group-backed capacity provider a stack declares and associates IS the
//! > cluster's capacity.** The group's machine registers as an `ACTIVE`, agent-connected container
//! > instance of the associated cluster, reporting that provider as its own; a `RunTask` naming
//! > the provider in its `capacityProviderStrategy` is answered with no `failures` and one task
//! > that settles at `RUNNING` with `launchType` `EC2` on exactly that container instance; and the
//! > stack then comes down to `DELETE_COMPLETE` with the task still on that capacity.
//!
//! Every one of those is a terminal outcome reached with no operator action between the calls, so
//! each is waited for as a CONDITION rather than for a span.
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: how the declaration NAMES the cluster and
//! the provider — the names the template states itself, and the names CloudFormation generates for
//! a declaration that states none, which the client then has to read out of the stack's outputs —
//! and the SHAPE of the strategy the client runs its task with, a weight alone and a base beside
//! it. Every row's estate must deploy, hold capacity, carry the task and come down again.
//!
//! The estate's own shape — which optional properties the launch template, the group, the cluster
//! and the provider carry, and which of the two forms `autoScalingGroupArn` admits the binding is
//! spelled in — is spanned in process by the CloudFormation crate's
//! `ecs_capacity_provider_stack_registers_its_container_instance.rs`, and what the group's LAUNCH
//! says about the cluster by the Amazon ECS crate's `asg_backed_provider_capacity_runs_a_task.rs`.
//! What this suite adds is the one thing neither can reach: the same estate driven over a real
//! socket against the built binary, which is what a client that starts this emulator has.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{deployed, output, Started};
use crate::cloudformation_provisions_ecr_public_repository::{xml_text, xml_texts};
use crate::started_emulator::LOOK_INTERVAL;

/// How long one clock-owed move of this estate is waited for: the agent registration the launched
/// machine owes its cluster, the placement the task then gets, and the teardown. Generous on
/// purpose — a wait stops the instant its condition holds, so the deadline only turns a failure
/// into a failure rather than a hang, and nothing here asserts on how long the host took. How long
/// the DEPLOYMENT itself is waited for is the shared helper's
/// ([`crate::cfn_deployed_pipeline_on_a_started_emulator::deployed`]).
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The published parameter that recommends the ECS-optimized AMI, which is where a client reads
/// the image its container hosts boot from.
const ECS_OPTIMIZED_IMAGE_PARAMETER: &str =
    "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id";

/// `ContainerInstance$status` of a host that "can accept tasks".
const ACTIVE: &str = "ACTIVE";

/// One row: the stack it deploys, whether the declaration names its own resources, and the
/// strategy the client then places a task with.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The names the template states for the cluster and the provider, or `None` where it states
    /// none and CloudFormation generates them.
    names: Option<(&'static str, &'static str)>,
    /// `CapacityProviderStrategyItem$base`, where the row states one.
    base: Option<i64>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the declaration names its cluster and provider, and the strategy a weight alone",
        stack: "started-cp-named",
        names: Some(("started-cp-cluster", "started-cp-provider")),
        base: None,
    },
    Row {
        case: "the declaration names neither, so the client reads the generated names, and the \
               strategy carries a base",
        stack: "started-cp-generated",
        names: None,
        base: Some(1),
    },
];

/// One Amazon ECS call over the started emulator's front door, answered with its status and the
/// document it answered.
fn ecs(started: &Started, operation: &str, body: &Value) -> (u16, Value) {
    let (status, text) = started.rpc(
        "ecs",
        &format!("AmazonEC2ContainerServiceV20141113.{operation}"),
        "application/x-amz-json-1.1",
        body,
    );
    let answered =
        serde_json::from_str(&text).unwrap_or_else(|_| json!({ "unparsed": text.clone() }));
    (status, answered)
}

/// Look again at what `read` answers until `settled` holds of it, and answer what it settled as:
/// every move of this estate is owed by the CLOCK, so a case waits for the CONDITION.
fn poll_until<Read>(
    case: &str,
    what: &str,
    mut read: Read,
    settled: impl Fn(&Value) -> bool,
) -> Value
where
    Read: FnMut() -> Value,
{
    let giving_up_at = Instant::now() + SETTLE_DEADLINE;
    loop {
        let answered = read();
        if settled(&answered) {
            return answered;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected {what}, got {answered}"
        );
        std::thread::sleep(LOOK_INTERVAL);
    }
}

/// The template one row deploys: the cluster, the instance role and profile the container agent
/// runs under, the launch template whose user data configures the agent with that cluster, the
/// group at desired capacity one, the provider over that group and the association that makes it
/// the cluster's default strategy.
fn template(row: &Row, image: &str, subnet: &str, security_group: &str) -> String {
    let cluster_name = match row.names {
        Some((cluster, _)) => format!("      ClusterName: {cluster}\n"),
        None => String::new(),
    };
    let provider_name = match row.names {
        Some((_, provider)) => format!("      Name: {provider}\n"),
        None => String::new(),
    };
    format!(
        r##"Resources:
  Cluster:
    Type: AWS::ECS::Cluster
    Properties:
{cluster_name}      ClusterSettings:
        - Name: containerInsights
          Value: disabled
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
      LaunchTemplateData:
        ImageId: {image}
        InstanceType: t3.micro
        IamInstanceProfile:
          Arn: !GetAtt InstanceProfile.Arn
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
{provider_name}      AutoScalingGroupProvider:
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
Outputs:
  ClusterName:
    Value: !Ref Cluster
  ProviderName:
    Value: !Ref Provider
  StackId:
    Value: !Ref AWS::StackId
"##
    )
}

/// The `StackStatus` the stack `reference` reports, as a client reads it — the read a teardown is
/// waited out with, addressed by the stack's ID, which is the reference a deletion leaves a client
/// with ("you can use `DescribeStacks` with the stack ID to monitor a deleted stack").
fn stack_status(started: &Started, reference: &str) -> Value {
    let (status, body) = started.cloudformation("DescribeStacks", &[("StackName", reference)]);
    json!({
        "status": status,
        "stackStatus": xml_text(&body, "StackStatus").unwrap_or_default(),
        "reasons": xml_texts(&body, "ResourceStatusReason"),
    })
}

/// Whether the status a read answered is a terminal one, which is what a wait on a stack ends at:
/// a stack that is still working carries an `*_IN_PROGRESS`.
fn settled_stack(read: &Value) -> bool {
    let status = read["stackStatus"].as_str().unwrap_or_default();
    status.ends_with("_COMPLETE") || status.ends_with("_FAILED")
}

/// The `ACTIVE`, agent-connected container instances of `cluster`, as a client reads them:
/// the listing, and then the describe of what it named.
fn described_hosts(started: &Started, cluster: &str) -> Value {
    let (_, listing) = ecs(
        started,
        "ListContainerInstances",
        &json!({ "cluster": cluster, "status": ACTIVE }),
    );
    let arns: Vec<String> = listing["containerInstanceArns"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if arns.is_empty() {
        return json!({ "containerInstances": [], "listing": listing });
    }
    let (_, described) = ecs(
        started,
        "DescribeContainerInstances",
        &json!({ "cluster": cluster, "containerInstances": arns }),
    );
    json!({ "containerInstances": described["containerInstances"].clone() })
}

#[test]
fn a_declared_asg_capacity_provider_carries_the_task_its_strategy_places() {
    let started = Started::start();

    // The network and the image a client resolves before it declares the estate, read through the
    // same front door: a subnet of the account's own network, its default security group, and the
    // image the published parameter recommends for a container host.
    let (status, subnets) = started.form_call("ec2", "2016-11-15", "DescribeSubnets", &[]);
    let subnet = xml_text(&subnets, "subnetId").unwrap_or_default();
    let network = xml_text(&subnets, "vpcId").unwrap_or_default();
    assert!(
        status == 200 && !subnet.is_empty() && !network.is_empty(),
        "expected a subnet of the account's network, got {status} with {subnets}"
    );
    // Filtered by that subnet's own network, so the estate is assembled from ONE network however
    // many the account holds.
    let (status, groups) = started.form_call(
        "ec2",
        "2016-11-15",
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "group-name"),
            ("Filter.1.Value.1", "default"),
            ("Filter.2.Name", "vpc-id"),
            ("Filter.2.Value.1", &network),
        ],
    );
    let security_group = xml_text(&groups, "groupId").unwrap_or_default();
    assert!(
        status == 200 && !security_group.is_empty(),
        "expected the network's default security group, got {status} with {groups}"
    );
    let (status, parameter) = started.rpc(
        "ssm",
        "AmazonSSM.GetParameter",
        "application/x-amz-json-1.1",
        &json!({ "Name": ECS_OPTIMIZED_IMAGE_PARAMETER }),
    );
    let read: Value = serde_json::from_str(&parameter).unwrap_or(json!({}));
    let image = read["Parameter"]["Value"].as_str().unwrap_or("").to_string();
    assert!(
        status == 200 && image.starts_with("ami-"),
        "expected the recommended ECS-optimized image, got {status} with {parameter}"
    );

    for row in ROWS {
        let case = row.case;
        // The deployment, through the shared helper every started-binary suite declares a stack
        // with: it waits the create out and answers what the stack published.
        let published = deployed(
            &started,
            case,
            row.stack,
            &template(row, &image, &subnet, &security_group),
        );

        // What the client then calls Amazon ECS with: the names the stack reports for its cluster
        // and its provider, whichever of the two ways the declaration named them, and the stack's
        // own id, which is what a teardown is read by.
        let cluster = output(&published, case, "ClusterName");
        let provider = output(&published, case, "ProviderName");
        let stack_id = output(&published, case, "StackId");
        if let Some((named_cluster, named_provider)) = row.names {
            assert_eq!(
                (cluster.as_str(), provider.as_str()),
                (named_cluster, named_provider),
                "case {case:?}: expected the declared names back, got {published:?}"
            );
        }

        // The capacity the provider's group owes the associated cluster.
        let reported = poll_until(
            case,
            "an ACTIVE, agent-connected container instance of the declared cluster",
            || described_hosts(&started, &cluster),
            |read| {
                read["containerInstances"].as_array().is_some_and(|hosts| {
                    hosts
                        .iter()
                        .any(|host| host["agentConnected"].as_bool() == Some(true))
                })
            },
        );
        let hosts = reported["containerInstances"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            hosts.len(),
            1,
            "case {case:?}: expected the group's one machine to be the cluster's one host, got \
             {reported}"
        );
        let host = hosts[0].clone();
        assert_eq!(
            (
                host["status"].as_str(),
                host["agentConnected"].as_bool(),
                host["capacityProviderName"].as_str(),
                host["ec2InstanceId"].as_str().map(|id| id.starts_with("i-")),
            ),
            (Some(ACTIVE), Some(true), Some(provider.as_str()), Some(true)),
            "case {case:?}: expected an ACTIVE, agent-connected host of the provider, got {host}"
        );
        let host_arn = host["containerInstanceArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        // And that host is a machine Amazon EC2 itself holds: the capacity a cluster reports is
        // the group's own instance, read back through the service that launched it — waited for
        // as a condition, because what a machine's own state is at any instant is the clock's.
        let instance = host["ec2InstanceId"].as_str().unwrap_or_default().to_string();
        let machine = poll_until(
            case,
            "Amazon EC2 to report the host's machine running",
            || {
                let (status, machines) = started.form_call(
                    "ec2",
                    "2016-11-15",
                    "DescribeInstances",
                    &[("InstanceId.1", &instance)],
                );
                json!({
                    "status": status,
                    "ids": xml_texts(&machines, "instanceId"),
                    "states": xml_texts(&machines, "name"),
                })
            },
            |read| read["states"][0].as_str() == Some("running"),
        );
        assert_eq!(
            (
                machine["status"].as_u64(),
                machine["ids"][0].as_str(),
                machine["states"][0].as_str(),
            ),
            (Some(200), Some(instance.as_str()), Some("running")),
            "case {case:?}: expected Amazon EC2 to hold {instance:?} running, got {machine}"
        );

        // And the task a client places on it through that provider's own strategy.
        let family = format!("{}-task", row.stack);
        let (status, registered) = ecs(
            &started,
            "RegisterTaskDefinition",
            &json!({
                "family": family,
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
            status, 200,
            "case {case:?}: expected the definition to register, got {status} with {registered}"
        );
        let mut item = json!({ "capacityProvider": provider, "weight": 1 });
        if let Some(base) = row.base {
            item["base"] = json!(base);
        }
        let (status, run) = ecs(
            &started,
            "RunTask",
            &json!({
                "cluster": cluster,
                "taskDefinition": family,
                "count": 1,
                "capacityProviderStrategy": [item],
            }),
        );
        assert_eq!(
            (
                status,
                run["failures"].as_array().map(Vec::len),
                run["tasks"].as_array().map(Vec::len),
            ),
            (200, Some(0), Some(1)),
            "case {case:?}: expected one task and no failure from the run, got {status} with {run}"
        );
        let task_arn = run["tasks"][0]["taskArn"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let settled = poll_until(
            case,
            "the placed task to settle",
            || {
                let (_, described) = ecs(
                    &started,
                    "DescribeTasks",
                    &json!({ "cluster": cluster, "tasks": [task_arn.clone()] }),
                );
                described
            },
            |read| {
                matches!(
                    read["tasks"][0]["lastStatus"].as_str(),
                    Some("RUNNING") | Some("STOPPED")
                )
            },
        );
        let task = settled["tasks"][0].clone();
        assert_eq!(
            (
                task["lastStatus"].as_str(),
                task["launchType"].as_str(),
                task["containerInstanceArn"].as_str(),
                task["stoppedReason"].as_str(),
            ),
            (
                Some("RUNNING"),
                Some("EC2"),
                Some(host_arn.as_str()),
                None,
            ),
            "case {case:?}: expected the task RUNNING on {host_arn} with launchType EC2, got {task}"
        );

        // And the estate comes down again, with that task still on the provider's capacity. A
        // deleted stack is read by its STACK ID, which is the reference a deletion leaves a client
        // with ("you can use DescribeStacks with the stack ID to monitor a deleted stack").
        let (status, asked) = started.cloudformation("DeleteStack", &[("StackName", row.stack)]);
        assert_eq!(
            status, 200,
            "case {case:?}: expected the teardown to be accepted, got {status} with {asked}"
        );
        let torn_down = poll_until(
            case,
            "the declared estate to come down",
            || stack_status(&started, &stack_id),
            settled_stack,
        );
        assert_eq!(
            torn_down["stackStatus"].as_str(),
            Some("DELETE_COMPLETE"),
            "case {case:?}: expected the stack to come down, got {torn_down}"
        );
    }
}
