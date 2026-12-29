// SPDX-License-Identifier: CC0-1.0

//! The TEARDOWN of a stack-deployed latency estate: every resource the stack created is gone from
//! the service that OWNS it, and the stack itself is answered for by its id and refused by its name.
//!
//! # The rule under test
//!
//! **A stack's deletion is carried out in the services that own its resources, and reaches a
//! terminal reading in each of them.** `DeleteStack` "deletes a specified stack. Once the call
//! completes successfully, stack deletion starts", and "deleted stacks do not show up in the
//! `DescribeStacks` API if the deletion has been completed successfully" — they are answered for by
//! their STACK ID, which is why `DescribeStacks` takes one ("to be able to fully describe a deleted
//! stack you must specify its unique stack ID"), and a request naming a deleted stack by NAME is
//! refused with the sentence that names what it asked about. The resources themselves are deleted
//! by their own services' own calls, so a client asking each owning service afterwards finds
//! nothing of them: the Amazon ECS service is `INACTIVE` and the cluster holds no running task,
//! Systems Manager holds neither flag, CloudWatch holds no alarm under the declared name, and
//! CloudWatch Logs holds no log group under the declared one.
//!
//! The rule holds however the estate is wound down, so the rows below differ along the teardown
//! PATH: one estate is deleted by the stack alone, with its service still running the task it was
//! asked for; the other has the per-service teardown a runbook performs first — the service scaled
//! to zero tasks and then deleted, the flags, the alarm and the log group deleted through their own
//! services — so the stack's own delete finds each resource already gone. Both reach the same
//! terminal reading in every service, which is what makes a teardown a teardown rather than a call
//! that merely answered.
//!
//! Why this suite lives beside the router: no one service owns the decision. The roles are IAM's,
//! the network the task runs in is Amazon EC2's, the flags are Systems Manager's, the log group is
//! CloudWatch Logs', the alarm is CloudWatch's, the cluster and the service are Amazon ECS's, and
//! the stack is CloudFormation's. Every resource below is created through the real operation of the
//! service that owns it on ONE shared engine, and every absence is read back through that service's
//! own read.
//!
//! What this suite covers that its neighbours do not. `cfn_stack_deletions_settle_with_their_
//! resources.rs` pins a stack's delete reaching `DELETE_COMPLETE` with an object store's, a log
//! group's and an alarm's own service no longer holding them;
//! `cfn_deleted_ecs_service_reads_back_inactive.rs` pins the stack-deleted Amazon ECS service read
//! back `INACTIVE`; and `cfn_fargate_alb_estate_teardown_releases_its_resources.rs` pins a Fargate
//! estate behind a load balancer releasing its resources. None of them covers the two legs this one
//! is here for: the RUNBOOK-FIRST path, where the per-service teardown runs before the stack's own
//! delete, so the delete finds each resource already gone and still reaches the same terminal
//! reading; and the Systems Manager flags a flag-driven workload is steered by, which have to be
//! gone from `GetParameter` — the pair the latency-breach diagnosis lifecycle writes, reads and
//! tears down.
//!
//! Every clock-owed move is POLLED for until it holds, with a deadline only so a failure is a
//! failure rather than a hang; nothing here sleeps for an outcome or asserts how long one took.
//!
//! Member and doc source: `smithy_query(query="operation", operation="DeleteStack")` and
//! `"DescribeStacks"` for what a deleted stack is answered by and for, `smithy_query(query="shape",
//! shape="StackStatus")` for the terminal status it reaches, `smithy_query(query="operation",
//! operation="DeleteService")` and `"DescribeServices"` for the status a deleted service reads back
//! in, `smithy_query(query="operation", operation="GetParameter")` for the refusal a parameter the
//! account does not hold earns, and `smithy_query(query="operation", operation="DescribeAlarms")`
//! and `"DescribeLogGroups"` for the listings that report what each service still holds.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for, and so the Region every resource it makes belongs
/// to.
const REGION: &str = "us-west-2";

/// The family and container the publisher runs as, and the image it starts from: the official AWS
/// CLI image, which is what a workload whose program is a sequence of `aws` commands is built on.
const FAMILY: &str = "teardownpublisher";
const CONTAINER: &str = "publisher";
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// The prefix the container's `awslogs` configuration is declared with.
const STREAM_PREFIX: &str = "teardown/frames";

/// The series the workload publishes and the alarm watches, and the reading each pass carries.
const NAMESPACE: &str = "Teardown/Flint";
const METRIC: &str = "Time";
const OPERATION_DIMENSION: &str = "Operation";
const ALARMED_COMPONENT: &str = "FrameQuartzLag";
const HEALTHY_LATENCY: i64 = 1_200;
const UNIT: &str = "Milliseconds";

/// The alarm's declared cadence and span, and the threshold it grades against.
const ALARM_PERIOD: i64 = 30;
const ALARM_EVALUATION_PERIODS: i64 = 3;
const THRESHOLD: f64 = 15_000.0;

/// How long the workload waits between passes, in seconds.
const PASS_INTERVAL_SECS: i64 = 1;

/// The managed policy AWS publishes for a task execution role ("AmazonECSTaskExecutionRolePolicy",
/// the task execution role policy of the Amazon ECS Developer Guide), which is what grants the
/// container's `awslogs` delivery — the estate attaches it rather than writing the statements out.
const TASK_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// How long a poll keeps looking before it calls a clock-owed move stalled, and how long it leaves
/// between looks. The deadline is generous: it is there so a failure is a failure rather than a
/// hang, and nothing here grades how long a move took.
const DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// One row of the rule: how the estate is wound down before its stack is deleted.
struct Teardown {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// The suffix every name of this row's estate carries, so two rows share nothing.
    suffix: &'static str,
    /// Whether the per-service teardown a runbook performs runs FIRST — the service scaled to zero
    /// and deleted, and the flags, the alarm and the log group deleted through their own services —
    /// so the stack's own delete finds each resource already gone.
    by_hand_first: bool,
}

/// The two paths an estate is wound down by, which is what the rule generalises over.
const TEARDOWNS: [Teardown; 2] = [
    Teardown {
        case: "the estate deleted by its stack alone, with its task still running",
        suffix: "stack",
        by_hand_first: false,
    },
    Teardown {
        case: "the estate whose services were torn down by hand before its stack was deleted",
        suffix: "runbook",
        by_hand_first: true,
    },
];

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what routes
/// the request; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// The services this decision spans over ONE shared engine, as `core/router/src/lib.rs` mounts
/// them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// One RPC call to the service `signing_name` under `target_prefix`, in the JSON protocol
/// `content_type` names, answered with the HTTP status and the parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    content_type: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", content_type)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the test body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One Amazon ECS call, answered with its status and body.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(
        router,
        "ecs",
        "application/x-amz-json-1.1",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
    )
    .await
}

/// One Systems Manager call, answered with its status and body.
async fn ssm(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(
        router,
        "ssm",
        "application/x-amz-json-1.1",
        "AmazonSSM",
        operation,
        body,
    )
    .await
}

/// One CloudWatch call, over that service's `x-amz-json-1.0` wire.
async fn cloudwatch(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(
        router,
        "monitoring",
        "application/x-amz-json-1.0",
        "GraniteServiceVersion20100801",
        operation,
        body,
    )
    .await
}

/// One CloudWatch Logs call, answered with its status and body.
async fn logs(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    rpc(
        router,
        "logs",
        "application/x-amz-json-1.1",
        "Logs_20140328",
        operation,
        body,
    )
    .await
}

/// One CloudFormation operation over its awsQuery wire, answered with the status and the body.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(key));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// The program the container runs: each pass reads the flag the account holds and publishes one
/// reading of the component series under it. Nothing in it ends the loop: it is a service's
/// workload, and what the teardown has to stop.
fn program(latency_mode_flag: &str) -> String {
    format!(
        "while true; do \
           MODE=$(aws ssm get-parameter --name {latency_mode_flag} --query Parameter.Value \
             --output text --no-cli-pager); \
           echo \"MODE=$MODE\"; \
           aws cloudwatch put-metric-data --namespace {NAMESPACE} --metric-name {METRIC} \
             --dimensions {OPERATION_DIMENSION}={ALARMED_COMPONENT} \
             --value {HEALTHY_LATENCY} --unit {UNIT} --storage-resolution 1 --no-cli-pager; \
           sleep {PASS_INTERVAL_SECS}; \
         done",
    )
}

/// The stack one row deploys its estate as.
fn stack_of(row: &Teardown) -> String {
    format!("flint-latency-teardown-{}", row.suffix)
}

/// The hierarchy one row's flags live under, and the leaf of each: the mode the workload reports
/// its latency in, and whether it also reports its dependency's share of it.
fn latency_flag_of(row: &Teardown) -> String {
    format!("/teardown/{}/quartz-latency-mode", row.suffix)
}
fn dependency_flag_of(row: &Teardown) -> String {
    format!("/teardown/{}/publish-dep-metrics", row.suffix)
}

/// The log group one row's container delivers to.
fn log_group_of(row: &Teardown) -> String {
    format!("/emulator/ecs/flint-teardown-{}", row.suffix)
}

/// The template one row's estate is declared as: the network its task runs in, the log group its
/// container delivers to, the two roles, the cluster, the revision whose container runs the
/// publisher's program, the service that keeps one task of it, the two flags the workload is driven
/// by, and the latency alarm over the series it publishes.
fn template(row: &Teardown) -> String {
    let publish_policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["ssm:GetParameter", "cloudwatch:PutMetricData"],
            "Resource": "*",
        }],
    });
    let task_trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    });
    json!({
        "Resources": {
            "Vpc": { "Type": "AWS::EC2::VPC", "Properties": { "CidrBlock": "10.80.0.0/16" } },
            "Subnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "CidrBlock": "10.80.1.0/24",
                    "AvailabilityZone": format!("{REGION}a"),
                },
            },
            "Gateway": { "Type": "AWS::EC2::InternetGateway" },
            "GatewayAttachment": {
                "Type": "AWS::EC2::VPCGatewayAttachment",
                "Properties": {
                    "VpcId": { "Ref": "Vpc" },
                    "InternetGatewayId": { "Ref": "Gateway" },
                },
            },
            "RouteTable": {
                "Type": "AWS::EC2::RouteTable",
                "Properties": { "VpcId": { "Ref": "Vpc" } },
            },
            "DefaultRoute": {
                "Type": "AWS::EC2::Route",
                "DependsOn": "GatewayAttachment",
                "Properties": {
                    "RouteTableId": { "Ref": "RouteTable" },
                    "DestinationCidrBlock": "0.0.0.0/0",
                    "GatewayId": { "Ref": "Gateway" },
                },
            },
            "SubnetRoutes": {
                "Type": "AWS::EC2::SubnetRouteTableAssociation",
                "Properties": {
                    "RouteTableId": { "Ref": "RouteTable" },
                    "SubnetId": { "Ref": "Subnet" },
                },
            },
            "SecurityGroup": {
                "Type": "AWS::EC2::SecurityGroup",
                "Properties": {
                    "GroupDescription": "the group the stack places its task in",
                    "VpcId": { "Ref": "Vpc" },
                },
            },
            "TaskLogGroup": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {
                    "LogGroupName": log_group_of(row),
                    "RetentionInDays": 7,
                },
            },
            "ExecutionRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": task_trust,
                    "ManagedPolicyArns": [TASK_EXECUTION_POLICY],
                },
            },
            "TaskRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": task_trust,
                    "Policies": [{
                        "PolicyName": "read-the-flag-and-publish",
                        "PolicyDocument": publish_policy,
                    }],
                },
            },
            "Cluster": { "Type": "AWS::ECS::Cluster", "Properties": {} },
            "TaskDefinition": {
                "Type": "AWS::ECS::TaskDefinition",
                "Properties": {
                    "Family": format!("{FAMILY}-{}", row.suffix),
                    "Cpu": "256",
                    "Memory": "512",
                    "NetworkMode": "awsvpc",
                    "RequiresCompatibilities": ["FARGATE"],
                    "TaskRoleArn": { "Fn::GetAtt": ["TaskRole", "Arn"] },
                    "ExecutionRoleArn": { "Fn::GetAtt": ["ExecutionRole", "Arn"] },
                    "ContainerDefinitions": [{
                        "Name": CONTAINER,
                        "Image": IMAGE,
                        "Essential": true,
                        "EntryPoint": ["sh", "-c"],
                        "Command": [program(&latency_flag_of(row))],
                        "LogConfiguration": {
                            "LogDriver": "awslogs",
                            "Options": {
                                "awslogs-group": { "Ref": "TaskLogGroup" },
                                "awslogs-region": REGION,
                                "awslogs-stream-prefix": STREAM_PREFIX,
                            },
                        },
                    }],
                },
            },
            "Service": {
                "Type": "AWS::ECS::Service",
                "Properties": {
                    "Cluster": { "Ref": "Cluster" },
                    "TaskDefinition": { "Ref": "TaskDefinition" },
                    "DesiredCount": 1,
                    "LaunchType": "FARGATE",
                    "NetworkConfiguration": {
                        "AwsvpcConfiguration": {
                            "AssignPublicIp": "ENABLED",
                            "SecurityGroups": [{ "Ref": "SecurityGroup" }],
                            "Subnets": [{ "Ref": "Subnet" }],
                        },
                    },
                },
            },
            "LatencyMode": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": latency_flag_of(row),
                    "Type": "String",
                    "Value": "healthy",
                },
            },
            "PublishDepMetrics": {
                "Type": "AWS::SSM::Parameter",
                "Properties": {
                    "Name": dependency_flag_of(row),
                    "Type": "String",
                    "Value": "false",
                },
            },
            "ServiceLatencyAlarm": {
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": {
                    "AlarmName": { "Fn::Sub": "${AWS::StackName}-service-latency" },
                    "AlarmDescription": "p90 frame latency over the declared budget",
                    "Namespace": NAMESPACE,
                    "MetricName": METRIC,
                    "Dimensions": [
                        { "Name": OPERATION_DIMENSION, "Value": ALARMED_COMPONENT },
                    ],
                    "ExtendedStatistic": "p90",
                    "Period": ALARM_PERIOD,
                    "EvaluationPeriods": ALARM_EVALUATION_PERIODS,
                    "Threshold": THRESHOLD,
                    "ComparisonOperator": "GreaterThanThreshold",
                    "TreatMissingData": "notBreaching",
                    "Unit": UNIT,
                    "ActionsEnabled": false,
                },
            },
        },
        "Outputs": {
            "ClusterName": { "Value": { "Ref": "Cluster" } },
            "ServiceName": { "Value": { "Fn::GetAtt": ["Service", "Name"] } },
            "TaskLogGroupName": { "Value": { "Ref": "TaskLogGroup" } },
            "ServiceLatencyAlarmName": { "Value": { "Ref": "ServiceLatencyAlarm" } },
        },
    })
    .to_string()
}

/// The members of the one service `DescribeServices` reports under `services`, or `Value::Null`
/// when it reports none.
async fn described_service(router: &MultiServiceRouter, cluster: &str, service: &str) -> Value {
    let (_status, read) = ecs(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [service] }),
    )
    .await;
    read["services"][0].clone()
}

#[tokio::test]
async fn a_torn_down_latency_estate_is_gone_from_every_service_that_owned_it() {
    let router = emulator();
    for row in &TEARDOWNS {
        let case = row.case;
        let stack = stack_of(row);
        let (status, body) = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", &stack),
                ("TemplateBody", &template(row)),
                ("Capabilities.member.1", "CAPABILITY_IAM"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with {body}"
        );

        // ---- the estate the teardown is performed on: a stack that completed, whose service
        // really holds the task it was asked for.
        let deadline = Instant::now() + DEADLINE;
        let described = loop {
            let (_status, body) =
                cloudformation(&router, "DescribeStacks", &[("StackName", &stack)]).await;
            let reported = crate::query_wire::opt_element(&body, "StackStatus").unwrap_or_default();
            if !reported.ends_with("_IN_PROGRESS") {
                break body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the stack never left an in-progress status, last read {body}"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        };
        assert_eq!(
            crate::query_wire::opt_element(&described, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the estate to deploy, got {described}"
        );
        let stack_id = crate::query_wire::opt_element(&described, "StackId").unwrap_or_default();
        let outputs = crate::query_wire::outputs_of(&described);
        let cluster = outputs.get("ClusterName").cloned().unwrap_or_default();
        let service = outputs.get("ServiceName").cloned().unwrap_or_default();
        let log_group = outputs.get("TaskLogGroupName").cloned().unwrap_or_default();
        let alarm = outputs
            .get("ServiceLatencyAlarmName")
            .cloned()
            .unwrap_or_default();
        for (member, value) in [
            ("ClusterName", &cluster),
            ("ServiceName", &service),
            ("TaskLogGroupName", &log_group),
            ("ServiceLatencyAlarmName", &alarm),
        ] {
            assert!(
                !value.is_empty(),
                "case {case:?}: expected the stack to publish {member}, got {outputs:?}"
            );
        }
        let deadline = Instant::now() + DEADLINE;
        loop {
            let reported = described_service(&router, &cluster, &service).await;
            let running = reported["runningCount"].as_i64().unwrap_or_default();
            let desired = reported["desiredCount"].as_i64().unwrap_or_default();
            if running == desired && desired > 0 {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the deployed service to reach runningCount == \
                 desiredCount, last read running {running} desired {desired} in {reported}"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        }

        // ---- the per-service teardown a runbook performs, for the row that performs it: a
        // service asked for no tasks holds none, and a deleted service reads back INACTIVE.
        if row.by_hand_first {
            let (status, answer) = ecs(
                &router,
                "UpdateService",
                json!({ "cluster": cluster, "service": service, "desiredCount": 0 }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from UpdateService, got {status} with {answer}"
            );
            let deadline = Instant::now() + DEADLINE;
            loop {
                let reported = described_service(&router, &cluster, &service).await;
                let running = reported["runningCount"].as_i64().unwrap_or_default();
                if running == 0 {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "case {case:?}: expected the service asked for no tasks to report \
                     runningCount 0, last read {running} in {reported}"
                );
                tokio::time::sleep(LOOK_AGAIN_AFTER).await;
            }
            let (status, answer) = ecs(
                &router,
                "DeleteService",
                json!({ "cluster": cluster, "service": service }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from DeleteService, got {status} with {answer}"
            );
            for (name, flag) in [
                ("the latency-mode flag", latency_flag_of(row)),
                ("the dependency-metrics flag", dependency_flag_of(row)),
            ] {
                let (status, answer) =
                    ssm(&router, "DeleteParameter", json!({ "Name": flag })).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected HTTP 200 deleting {name}, got {status} with {answer}"
                );
            }
            let (status, answer) =
                cloudwatch(&router, "DeleteAlarms", json!({ "AlarmNames": [alarm] })).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from DeleteAlarms, got {status} with {answer}"
            );
            let (status, answer) = logs(
                &router,
                "DeleteLogGroup",
                json!({ "logGroupName": log_group }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from DeleteLogGroup, got {status} with {answer}"
            );
        }

        // ---- the stack's own delete, which reaches a terminal status whatever it finds.
        let (status, body) = cloudformation(&router, "DeleteStack", &[("StackName", &stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with {body}"
        );
        let deadline = Instant::now() + DEADLINE;
        let deleted = loop {
            let (status, body) =
                cloudformation(&router, "DescribeStacks", &[("StackName", &stack_id)]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the stack's own id to be answered for, got {status} with \
                 {body}"
            );
            let reported = crate::query_wire::opt_element(&body, "StackStatus").unwrap_or_default();
            if !reported.ends_with("_IN_PROGRESS") {
                break body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the stack's deletion never left an in-progress status, last read \
                 {body}"
            );
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;
        };
        assert_eq!(
            crate::query_wire::opt_element(&deleted, "StackStatus").as_deref(),
            Some("DELETE_COMPLETE"),
            "case {case:?}: expected the deleted stack to be answered DELETE_COMPLETE by its id, \
             got {deleted}"
        );

        // ...and the NAME it was deployed under is answered for no longer, with the sentence that
        // names what the request asked about.
        let (status, refused) =
            cloudformation(&router, "DescribeStacks", &[("StackName", &stack)]).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected a deleted stack's NAME to be refused, got {status} with \
             {refused}"
        );
        assert_eq!(
            crate::query_wire::opt_element(&refused, "Code").as_deref(),
            Some("ValidationError"),
            "case {case:?}: expected the modelled refusal code, got {refused}"
        );
        assert_eq!(
            crate::query_wire::opt_element(&refused, "Message").as_deref(),
            Some(format!("Stack with id {stack} does not exist").as_str()),
            "case {case:?}: expected the refusal to name the stack the request asked about, got \
             {refused}"
        );

        // ---- and every resource the stack created is gone from the service that owned it.
        let reported = described_service(&router, &cluster, &service).await;
        let status_of_service = reported["status"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            status_of_service, "INACTIVE",
            "case {case:?}: expected Amazon ECS to report the torn-down service INACTIVE — the \
             status a deleted service reads back in — got {reported}"
        );
        let (_status, listed) = ecs(
            &router,
            "ListTasks",
            json!({ "cluster": cluster, "desiredStatus": "RUNNING" }),
        )
        .await;
        let running: Vec<String> = listed["taskArns"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|arn| arn.as_str().map(str::to_string))
            .collect();
        assert!(
            running.is_empty(),
            "case {case:?}: expected the torn-down cluster to hold no running task, got \
             {running:?} in {listed}"
        );
        for (name, flag) in [
            ("the latency-mode flag", latency_flag_of(row)),
            ("the dependency-metrics flag", dependency_flag_of(row)),
        ] {
            let (status, answer) = ssm(&router, "GetParameter", json!({ "Name": flag })).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected Systems Manager to hold {name} no longer, got {status} \
                 with {answer}"
            );
            let kind = answer["__type"].as_str().unwrap_or_default();
            let modelled = kind.rsplit_once('#').map_or(kind, |(_prefix, last)| last);
            assert_eq!(
                modelled, "ParameterNotFound",
                "case {case:?}: expected the modelled refusal for {name}, got {answer}"
            );
        }
        let (status, held) = cloudwatch(
            &router,
            "DescribeAlarms",
            json!({ "AlarmNames": [alarm], "AlarmTypes": ["MetricAlarm"] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeAlarms, got {status} with {held}"
        );
        assert_eq!(
            held["MetricAlarms"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected CloudWatch to hold no alarm under {alarm:?}, got {held}"
        );
        let (status, groups) = logs(
            &router,
            "DescribeLogGroups",
            json!({ "logGroupNamePrefix": log_group }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeLogGroups, got {status} with {groups}"
        );
        let names: Vec<String> = groups["logGroups"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|group| group["logGroupName"].as_str().map(str::to_string))
            .collect();
        assert!(
            !names.contains(&log_group),
            "case {case:?}: expected CloudWatch Logs to hold no log group {log_group:?}, got \
             {names:?}"
        );
    }
}
