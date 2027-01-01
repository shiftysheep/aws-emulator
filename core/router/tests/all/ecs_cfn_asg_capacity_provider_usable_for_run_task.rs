// SPDX-License-Identifier: CC0-1.0

//! The ECS-on-EC2 capacity-provider estate a CloudFormation stack declares, over the WHOLE
//! assembled emulator (`aws_emulator_router::build_router`): the deploy, the capacity, the task
//! the provider's own strategy places — and the TEARDOWN that follows it.
//!
//! # The rules under test
//!
//! The deploy half is the estate a client really provisions: an `AWS::ECS::Cluster`, the
//! instance role and profile the container agent runs under, an `AWS::EC2::LaunchTemplate`
//! whose user data writes the agent's `ECS_CLUSTER` setting, an
//! `AWS::AutoScaling::AutoScalingGroup` at desired capacity one, an `AWS::ECS::CapacityProvider`
//! over that group and an `AWS::ECS::ClusterCapacityProviderAssociations` binding it to the
//! cluster. That estate deploys, the group's machine registers as an `ACTIVE`, agent-connected
//! container instance, and `RunTask` with a `capacityProviderStrategy` naming the provider
//! places a task that reaches `RUNNING` with `launchType` `EC2` on that instance.
//!
//! The teardown half is the two rules this suite exists for, which only the ASSEMBLED emulator
//! can show because they are about one service answering another:
//!
//! > **A delete an owning service refuses only because it is still finishing an operation on
//! > that very resource is asked AGAIN until it settles.** `PutClusterCapacityProviders` is
//! > refused while the cluster's attachments are mid-update ("wait and try again"), which is
//! > exactly the state a client leaves the cluster in by releasing the association itself
//! > moments before the stack comes down — so the resource's delete is re-asked rather than
//! > failed.
//!
//! > **A task wanted running on a container instance is stopped once the machine under that
//! > instance is no longer running**, whatever the registration's own status, so the cluster the
//! > stack declares no longer holds active tasks once its Auto Scaling group has taken its
//! > machines away and can be deleted.
//!
//! Either way the stack reaches `DELETE_COMPLETE` rather than `DELETE_FAILED`, which is what a
//! client waiting on its own teardown reads.
//!
//! # What the rows span
//!
//! What the CLIENT did to the cluster just before the stack came down: released the association
//! and deregistered the capacity itself (the recorded shape, which leaves the cluster mid-update
//! as the stack's own delete reaches it), and nothing at all (which leaves the stack's cluster
//! holding a task running on the capacity its group is about to take away).

use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{element, elements, form_encode, members_of, opt_element};

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The `X-Amz-Target` prefixes the two awsJson services' models fix.
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";
const SSM_TARGET_PREFIX: &str = "AmazonSSM";

/// The published parameter that recommends the ECS-optimized AMI, which is where a client reads
/// the image its container hosts boot from.
const ECS_OPTIMIZED_IMAGE_PARAMETER: &str =
    "/aws/service/ecs/optimized-ami/amazon-linux-2/recommended/image_id";

/// How a read waits for the clock-owed moves this scenario is made of — the stack's resources
/// coming up, the registration the launched machine owes its cluster, the placement the task then
/// gets, and the teardown. The deadline is only here so a failure is a failure rather than a
/// hang; what every case asserts is the CONDITION, never how long it took.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);

/// The terminal statuses a `CreateStack` may settle in, and the one a stack of valid resources
/// reaches.
const TERMINAL_CREATE_STATUSES: [&str; 4] = [
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
];
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The terminal statuses a `DeleteStack` may settle in, and the one this estate reaches.
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";
const DELETE_FAILED: &str = "DELETE_FAILED";

/// One row: the estate's own names, and what the client did to the cluster before the stack came
/// down.
struct Row {
    case: &'static str,
    stack: &'static str,
    cluster: &'static str,
    provider: &'static str,
    family: &'static str,
    /// Whether the client released the capacity-provider association itself
    /// (`PutClusterCapacityProviders` with nothing associated) immediately before `DeleteStack`,
    /// which leaves the cluster's attachments mid-update as the stack's own delete reaches them.
    release_the_association: bool,
    /// Whether the client deregistered the container instance itself before `DeleteStack`.
    deregister_the_capacity: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "the recorded shape: the association released and the capacity deregistered, then \
               the stack deleted",
        stack: "cpestate-released",
        cluster: "cpestate-released-cluster",
        provider: "cpestate-released-provider",
        family: "cpestate-released-task",
        release_the_association: true,
        deregister_the_capacity: true,
    },
    Row {
        case: "the stack deleted with the association in place and the task still running on its \
               capacity",
        stack: "cpestate-held",
        cluster: "cpestate-held-cluster",
        provider: "cpestate-held-provider",
        family: "cpestate-held-task",
        release_the_association: false,
        deregister_the_capacity: false,
    },
];

/// The whole emulator over one engine, exactly as the binary assembles it.
fn router() -> MultiServiceRouter {
    let engine = aws_emulator_router::new_engine();
    let mut router = aws_emulator_router::build_router(engine);
    // Signature verification is the front door's concern, not this suite's.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// Call one operation over an awsQuery wire: the form-encoded body an AWS SDK sends, answered
/// with the HTTP status and the XML body.
async fn form_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in params {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One CloudFormation call.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    params: &[(String, String)],
) -> (u16, String) {
    form_call(router, "cloudformation", "2010-05-15", action, params).await
}

/// Call one operation over an awsJson1.1 wire.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// One Amazon ECS call.
async fn ecs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    json_call(router, "ecs", ECS_TARGET_PREFIX, operation, request).await
}

/// A `(name, value)` request parameter of an awsQuery call.
fn member(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// The template one row deploys.
fn template(
    cluster: &str,
    provider: &str,
    image: &str,
    subnet: &str,
    security_group: &str,
) -> String {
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
"##
    )
}

/// The `(logical id, reason)` of each resource the stack reports as failed, for a failure
/// message.
async fn stack_failures(router: &MultiServiceRouter, stack: &str) -> Vec<(String, String)> {
    let (_, events) = cloudformation(router, "DescribeStackEvents", &[member("StackName", stack)])
        .await;
    members_of(&events)
        .into_iter()
        .filter_map(|event| {
            let status = elements(event, "ResourceStatus").into_iter().next()?;
            if !status.ends_with("_FAILED") {
                return None;
            }
            let id = elements(event, "LogicalResourceId").into_iter().next()?;
            let reason = elements(event, "ResourceStatusReason")
                .into_iter()
                .next()
                .unwrap_or_default();
            Some((id, reason))
        })
        .collect()
}

/// The stack, read until it reports a status that is no longer in progress.
async fn settled_stack(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    terminal: &[&str],
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, body) = cloudformation(router, "DescribeStacks", &[member("StackName", stack)])
            .await;
        // A stack whose deletion has completed is no longer resolvable by name, which is that
        // read's own refusal rather than a status.
        if code != 200 {
            return body;
        }
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if terminal.contains(&reported.as_str()) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to reach one of {terminal:?}, last read {body}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The ARN of an `ACTIVE`, agent-connected container instance of `cluster`, looked for until one
/// appears.
async fn active_container_instance(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, listed) = ecs(
            router,
            "ListContainerInstances",
            &json!({ "cluster": cluster, "status": "ACTIVE" }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from ListContainerInstances, got {code} with {listed}"
        );
        let arns: Vec<String> = listed["containerInstanceArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect();
        if !arns.is_empty() {
            let (code, described) = ecs(
                router,
                "DescribeContainerInstances",
                &json!({ "cluster": cluster, "containerInstances": arns }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from DescribeContainerInstances, got {code} \
                 with {described}"
            );
            let active = described["containerInstances"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|entry| {
                    entry["status"].as_str() == Some("ACTIVE")
                        && entry["agentConnected"].as_bool() == Some(true)
                })
                .and_then(|entry| entry["containerInstanceArn"].as_str())
                .map(str::to_string);
            if let Some(active) = active {
                return active;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected an ACTIVE, agent-connected container instance in \
             {cluster:?}, last read {listed}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// One task of `cluster`, read until its placement has settled.
async fn settled_task(router: &MultiServiceRouter, case: &str, cluster: &str, task: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, described) = ecs(
            router,
            "DescribeTasks",
            &json!({ "cluster": cluster, "tasks": [task] }),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from DescribeTasks, got {code} with {described}"
        );
        let reported = described["tasks"][0].clone();
        let status = reported["lastStatus"].as_str().unwrap_or_default();
        if status == "RUNNING" || status == "STOPPED" || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

#[tokio::test]
async fn a_declared_capacity_provider_estate_holds_capacity_and_comes_down_again() {
    let router = router();
    let setup = "setup";

    // The ECS-optimized AMI id, read the way a client reads it.
    let (code, parameter) = json_call(
        &router,
        "ssm",
        SSM_TARGET_PREFIX,
        "GetParameter",
        &json!({ "Name": ECS_OPTIMIZED_IMAGE_PARAMETER }),
    )
    .await;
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
    let (code, subnets) = form_call(
        &router,
        "ec2",
        "2016-11-15",
        "DescribeSubnets",
        &[
            member("Filter.1.Name", "default-for-az"),
            member("Filter.1.Value.1", "true"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {setup:?}: expected HTTP 200 from DescribeSubnets, got {code} with {subnets}"
    );
    let subnet = elements(&subnets, "subnetId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {setup:?}: no default subnet in {subnets}"));
    let (code, groups) = form_call(
        &router,
        "ec2",
        "2016-11-15",
        "DescribeSecurityGroups",
        &[
            member("Filter.1.Name", "group-name"),
            member("Filter.1.Value.1", "default"),
        ],
    )
    .await;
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
        let body = template(row.cluster, row.provider, &image, &subnet, &security_group);
        let (code, created) = cloudformation(
            &router,
            "CreateStack",
            &[
                member("StackName", row.stack),
                member("TemplateBody", &body),
                member("Capabilities.member.1", "CAPABILITY_IAM"),
                member("OnFailure", "DELETE"),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {code} with {created}"
        );

        let described = settled_stack(&router, case, row.stack, &TERMINAL_CREATE_STATUSES).await;
        assert_eq!(
            element(&described, "StackStatus"),
            CREATE_COMPLETE,
            "case {case:?}: expected the stack to reach {CREATE_COMPLETE}, got {described}; the \
             resources that failed were {:?}",
            stack_failures(&router, row.stack).await,
        );

        // The capacity the provider's group gives the cluster.
        let instance = active_container_instance(&router, case, row.cluster).await;

        // The task the provider's own strategy places on that capacity.
        let (code, registered) = ecs(
            &router,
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
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from RegisterTaskDefinition, got {code} with \
             {registered}"
        );
        let (code, run) = ecs(
            &router,
            "RunTask",
            &json!({
                "cluster": row.cluster,
                "taskDefinition": row.family,
                "count": 1,
                "capacityProviderStrategy": [
                    { "capacityProvider": row.provider, "weight": 1 },
                ],
            }),
        )
        .await;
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

        let placed = settled_task(&router, case, row.cluster, &task).await;
        assert_eq!(
            (
                placed["lastStatus"].as_str(),
                placed["launchType"].as_str(),
                placed["containerInstanceArn"].as_str(),
            ),
            (Some("RUNNING"), Some("EC2"), Some(instance.as_str())),
            "case {case:?}: expected the task RUNNING with launchType EC2 on {instance}, got \
             {placed}"
        );

        // THE TEARDOWN: what this row's client does to the cluster itself first...
        if row.release_the_association {
            let (code, released) = ecs(
                &router,
                "PutClusterCapacityProviders",
                &json!({
                    "cluster": row.cluster,
                    "capacityProviders": [],
                    "defaultCapacityProviderStrategy": [],
                }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from PutClusterCapacityProviders, got {code} \
                 with {released}"
            );
        }
        if row.deregister_the_capacity {
            let (code, deregistered) = ecs(
                &router,
                "DeregisterContainerInstance",
                &json!({ "cluster": row.cluster, "containerInstance": instance, "force": true }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: expected HTTP 200 from DeregisterContainerInstance, got {code} \
                 with {deregistered}"
            );
        }

        // ...and the stack then comes down, whatever state that left the cluster in.
        let (code, deleted) =
            cloudformation(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with {deleted}"
        );
        let settled = settled_stack(
            &router,
            case,
            row.stack,
            &[DELETE_COMPLETE, DELETE_FAILED],
        )
        .await;
        let reported = opt_element(&settled, "StackStatus").unwrap_or_default();
        assert_ne!(
            reported, DELETE_FAILED,
            "case {case:?}: expected the stack to settle {DELETE_COMPLETE}, got {settled}; the \
             resources that failed to delete were {:?}",
            stack_failures(&router, row.stack).await,
        );
    }
}
