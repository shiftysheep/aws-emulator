// SPDX-License-Identifier: CC0-1.0

//! A scheduled Amazon ECS task estate — the deployment bucket and its policy, the task log
//! group, the task security group in its own network, the task role and the role EventBridge
//! assumes with a policy each, the cluster, the Fargate task definition and the cron rule
//! whose target runs that task — deployed in ONE stack, in each of several Regions.
//!
//! RULE: a stack is deployed in the Region its own request names, so every resource provider
//! addresses AND signs its call to the owning service for THAT Region; each resource is really
//! created there, the stack reaches `CREATE_COMPLETE` whichever Region the deployment was
//! requested in, and every value its `Outputs` publish names a resource the owning service
//! itself holds in that Region — never a refusal about the address the call reached.
//!
//! Why it matters: a provider that signed its call for a fixed Region while the stack belonged
//! to another is answered about the request's HEAD instead of about the resource (Amazon S3
//! answers HTTP 400 `AuthorizationHeaderMalformed`, whose sentence names the Region signed for
//! and the Region the endpoint expects), the resource fails, and the whole estate ordered
//! behind it — cluster, task definition, schedule — is rolled back and never created, so
//! nothing that depends on a stack holding a bucket can be deployed outside one Region at all.
//!
//! What the rows span is what the rule generalises over: the REGION the deployment is requested
//! in — the one a bucket's location constraint is implicit in, where a provider addressing a
//! fixed Region happens to be right, another of the same partition, and one south of the
//! equator, where it is wrong.
//!
//! Each row asserts both halves: the stack COMPLETES, and each of the five values it publishes
//! resolves through the OWNING service's own read in the row's Region — Amazon S3 holds the
//! bucket at that Region's endpoint and reports it there, CloudWatch Logs holds the log group,
//! Amazon ECS holds the cluster and the task definition revision, and Amazon EventBridge holds
//! the rule with the ECS target the declaration wired to that cluster and revision.
//!
//! The sibling suites that read the SAME rule over other estates are
//! `stack_region_reaches_every_resource_provider.rs` (a search-indexing pipeline) and
//! `bucket_created_in_the_stacks_own_region.rs` (one bucket, and a distribution over it); what
//! this one adds is the estate behind a CRON-DRIVEN Fargate task, whose providers are Amazon ECS
//! and Amazon EventBridge.
//!
//! Every wait is on the CONDITION the next step needs — this target's own stack waiter, which
//! looks again until the stack rests in a terminal status under a generous deadline — so how
//! fast the host ran decides nothing.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, physical_resource_id_in, router_with_engine, settled_stack,
    stack_event_reasons, xml_blocks, xml_text,
};
use crate::stack_lifecycle::acknowledging_iam;
use crate::stack_region_reaches_every_resource_provider::{json_at, s3_at};

/// The status a deployment of a well-formed template settles on (`DescribeStacks` ->
/// `Stack$StackStatus`, enum value `CREATE_COMPLETE`).
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The media type and `X-Amz-Target` prefix of each awsJson service this estate is read back
/// through, from their models' service shapes: Amazon ECS and Amazon EventBridge and Amazon
/// CloudWatch Logs all speak `awsJson1_1`.
const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";
const EVENTS_TARGET_PREFIX: &str = "AWSEvents";
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The header Amazon S3 reports a bucket's own Region in (`HeadBucketOutput$BucketRegion` is
/// bound to it).
const BUCKET_REGION_HEADER: &str = "x-amz-bucket-region";

/// The schedule the rule is declared with, and the retention the log group is declared with
/// (one of the values `PutRetentionPolicy` publishes for `retentionInDays`).
const SCHEDULE_EXPRESSION: &str = "cron(0 6 1 * ? *)";
const RETENTION_IN_DAYS: i64 = 7;

/// The id the rule's one target is declared under, and the status Amazon ECS reports for a
/// cluster and a task definition revision that are up (`Cluster$status`,
/// `TaskDefinition$status` enum value `ACTIVE`).
const TARGET_ID: &str = "MonthlyRunTarget";
const ACTIVE: &str = "ACTIVE";

/// One row: the Region the estate is deployed in.
struct Row {
    case: &'static str,
    region: &'static str,
}

/// The Regions the rule is read over: the one a bucket's location constraint is implicit in,
/// another of the same partition, and one south of the equator. Each is a Region code of the
/// form AWS publishes; nothing about the rule is keyed to any of them.
const ROWS: [Row; 3] = [
    Row {
        case: "the Region a bucket's location constraint is implicit in",
        region: "us-east-1",
    },
    Row {
        case: "another Region of the same partition",
        region: "us-west-2",
    },
    Row {
        case: "a Region south of the equator",
        region: "ap-southeast-2",
    },
];

/// The names one row's resources are declared under, each carrying the row's Region so no two
/// rows could read each other's records even on one store.
struct Names {
    stack: String,
    bucket: String,
    log_group: String,
    cluster: String,
    family: String,
    rule: String,
}

impl Names {
    fn of(region: &str) -> Self {
        Self {
            stack: format!("scheduled-task-{region}"),
            bucket: format!("scheduled-task-deployments-{region}"),
            log_group: format!("/aws/ecs/scheduled-task-{region}"),
            cluster: format!("scheduled-task-cluster-{region}"),
            family: format!("scheduled-task-{region}"),
            rule: format!("scheduled-task-monthly-{region}"),
        }
    }
}

/// The template one row deploys: the estate a cron-driven Fargate task needs end to end.
fn template(names: &Names) -> String {
    let Names {
        bucket,
        log_group,
        cluster,
        family,
        rule,
        ..
    } = names;
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "TaskNetwork": {
                "Type": "AWS::EC2::VPC",
                "Properties": {"CidrBlock": "10.70.0.0/16"},
            },
            "TaskSubnet": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": {"Ref": "TaskNetwork"},
                    "CidrBlock": "10.70.1.0/24",
                },
            },
            "DeploymentBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": bucket},
            },
            "DeploymentBucketPolicy": {
                "Type": "AWS::S3::BucketPolicy",
                "Properties": {
                    "Bucket": {"Ref": "DeploymentBucket"},
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": "s3:GetObject",
                            "Principal": {"AWS": {"Fn::GetAtt": ["ScheduledTaskRunRole", "Arn"]}},
                            "Resource": {
                                "Fn::Sub": "${DeploymentBucket.Arn}/*",
                            },
                        }],
                    },
                },
            },
            "TaskLogGroup": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {
                    "LogGroupName": log_group,
                    "RetentionInDays": RETENTION_IN_DAYS,
                },
            },
            "TaskSecurityGroup": {
                "Type": "AWS::EC2::SecurityGroup",
                "Properties": {
                    "GroupDescription": "the group the scheduled task runs in",
                    "VpcId": {"Ref": "TaskNetwork"},
                },
            },
            "ScheduledTaskRunRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": "sts:AssumeRole",
                            "Principal": {"Service": "ecs-tasks.amazonaws.com"},
                        }],
                    },
                },
            },
            "ScheduledTaskRunRoleDefaultPolicy": {
                "Type": "AWS::IAM::Policy",
                "Properties": {
                    "PolicyName": "ScheduledTaskRunRoleDefaultPolicy",
                    "Roles": [{"Ref": "ScheduledTaskRunRole"}],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": ["s3:GetObject", "s3:PutObject"],
                            "Resource": {"Fn::Sub": "${DeploymentBucket.Arn}/*"},
                        }],
                    },
                },
            },
            "EventBridgeRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": "sts:AssumeRole",
                            "Principal": {"Service": "events.amazonaws.com"},
                        }],
                    },
                },
            },
            "EventBridgeRoleDefaultPolicy": {
                "Type": "AWS::IAM::Policy",
                "Properties": {
                    "PolicyName": "EventBridgeRoleDefaultPolicy",
                    "Roles": [{"Ref": "EventBridgeRole"}],
                    "PolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": "ecs:RunTask",
                            "Resource": {"Ref": "TaskDefinition"},
                        }],
                    },
                },
            },
            "ScheduledTaskCluster": {
                "Type": "AWS::ECS::Cluster",
                "Properties": {"ClusterName": cluster},
            },
            "TaskDefinition": {
                "Type": "AWS::ECS::TaskDefinition",
                "Properties": {
                    "Family": family,
                    "Cpu": "256",
                    "Memory": "512",
                    "NetworkMode": "awsvpc",
                    "RequiresCompatibilities": ["FARGATE"],
                    "TaskRoleArn": {"Fn::GetAtt": ["ScheduledTaskRunRole", "Arn"]},
                    // Fargate requires an execution role for the `awslogs` driver, which is
                    // the role that writes the task's log streams.
                    "ExecutionRoleArn": {"Fn::GetAtt": ["ScheduledTaskRunRole", "Arn"]},
                    "ContainerDefinitions": [{
                        "Name": "report",
                        "Image": "public.ecr.aws/docker/library/python:3.12-slim",
                        "Essential": true,
                        "LogConfiguration": {
                            "LogDriver": "awslogs",
                            "Options": {
                                "awslogs-group": {"Ref": "TaskLogGroup"},
                                "awslogs-region": {"Ref": "AWS::Region"},
                                "awslogs-stream-prefix": "report",
                            },
                        },
                    }],
                },
            },
            "MonthlyRule": {
                "Type": "AWS::Events::Rule",
                "Properties": {
                    "Name": rule,
                    "ScheduleExpression": SCHEDULE_EXPRESSION,
                    "State": "ENABLED",
                    "Targets": [{
                        "Id": TARGET_ID,
                        "Arn": {"Fn::GetAtt": ["ScheduledTaskCluster", "Arn"]},
                        "RoleArn": {"Fn::GetAtt": ["EventBridgeRole", "Arn"]},
                        "EcsParameters": {
                            "TaskDefinitionArn": {"Ref": "TaskDefinition"},
                            "TaskCount": 1,
                            "LaunchType": "FARGATE",
                            "NetworkConfiguration": {
                                "AwsVpcConfiguration": {
                                    "Subnets": [{"Ref": "TaskSubnet"}],
                                    "SecurityGroups": [
                                        {"Fn::GetAtt": ["TaskSecurityGroup", "GroupId"]},
                                    ],
                                    "AssignPublicIp": "ENABLED",
                                },
                            },
                        },
                    }],
                },
            },
        },
        "Outputs": {
            "DeploymentBucketName": {"Value": {"Ref": "DeploymentBucket"}},
            "TaskLogGroupName": {"Value": {"Ref": "TaskLogGroup"}},
            "EcsClusterName": {"Value": {"Ref": "ScheduledTaskCluster"}},
            "TaskDefinitionArn": {"Value": {"Ref": "TaskDefinition"}},
            "EventBridgeRuleName": {"Value": {"Ref": "MonthlyRule"}},
        },
    })
    .to_string()
}

/// A router carrying this service beside the ones that own the estate's types, on ONE engine:
/// this target's shared router plus Amazon EventBridge, which owns the rule an
/// `AWS::Events::Rule` is really created in.
fn estate_router() -> MultiServiceRouter {
    let (mut router, engine) = router_with_engine();
    router.register_service(service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(
        engine,
    ));
    router
}

/// One awsJson read of Amazon ECS / Amazon EventBridge / CloudWatch Logs in the stack's own
/// Region, asserted to have been SERVED (HTTP 200) and answered with the document it reported.
///
/// The signed call itself is this target's own Region-parameterised awsJson caller
/// ([`json_at`]), so this suite does not spell the signing of a request again.
async fn read_in(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let target = format!("{target_prefix}.{operation}");
    let (status, answered) =
        json_at(router, region, signing_name, AWS_JSON_1_1, &target, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200 at the {region} endpoint, got {status} \
         {answered}"
    );
    answered
}

/// The `OutputValue` the stack reports under `key`, read INSIDE the `Outputs` block so a
/// member of another list in the envelope cannot be swept up with it.
fn output(case: &str, described: &str, key: &str) -> String {
    let block = xml_blocks(described, "Outputs")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the stack reported no Outputs: {described}"));
    xml_blocks(&block, "member")
        .into_iter()
        .find(|entry| xml_text(entry, "OutputKey").as_deref() == Some(key))
        .and_then(|entry| xml_text(&entry, "OutputValue"))
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no {key}: {described}"))
}

/// `HeadBucket` at `region`'s own endpoint, signed for that Region: the status, the Region the
/// answer reports the bucket in, and the body.
///
/// Addressed through this target's own Region-parameterised Amazon S3 caller ([`s3_at`]).
async fn s3_head_bucket(
    router: &MultiServiceRouter,
    region: &str,
    bucket: &str,
) -> (u16, Option<String>, String) {
    let (status, headers, body) = s3_at(router, region, "HEAD", &format!("/{bucket}"), &[]).await;
    let bucket_region = headers
        .get(BUCKET_REGION_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    (status, bucket_region, body)
}

/// The Region part of an ARN (`arn:<partition>:<service>:<region>:<account>:<resource>`).
fn arn_region(case: &str, arn: &str) -> String {
    arn.split(':')
        .nth(3)
        .unwrap_or_else(|| panic!("case {case:?}: {arn:?} is not an ARN"))
        .to_string()
}

#[tokio::test]
async fn a_scheduled_task_estate_is_created_in_the_region_its_stack_was_created_in() {
    for Row { case, region } in ROWS {
        let names = Names::of(region);
        let router = estate_router();

        let (code, body) = call_in(
            &router,
            region,
            "CreateStack",
            &acknowledging_iam(&[
                member("StackName", &names.stack),
                member("TemplateBody", &template(&names)),
            ]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );

        // Waited for by LOOKING again until the stack rests in a status that is no operation in
        // flight, under this target's own generous deadline.
        let described = settled_stack(case, &router, region, &names.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        if settled != CREATE_COMPLETE {
            let recorded = stack_event_reasons(&router, region, &names.stack).await;
            panic!(
                "case {case:?}: the estate must reach {CREATE_COMPLETE} in {region}, got \
                 {settled:?}; the stack recorded {recorded:?}"
            );
        }

        // Every value the next caller reads is published, and names what was declared.
        let published_bucket = output(case, &described, "DeploymentBucketName");
        let published_log_group = output(case, &described, "TaskLogGroupName");
        let published_cluster = output(case, &described, "EcsClusterName");
        let published_task_definition = output(case, &described, "TaskDefinitionArn");
        let published_rule = output(case, &described, "EventBridgeRuleName");
        for (key, published, declared) in [
            ("DeploymentBucketName", &published_bucket, &names.bucket),
            ("TaskLogGroupName", &published_log_group, &names.log_group),
            ("EcsClusterName", &published_cluster, &names.cluster),
            ("EventBridgeRuleName", &published_rule, &names.rule),
        ] {
            assert_eq!(
                published, declared,
                "case {case:?}: expected {key} to publish {declared:?}, got {published:?}"
            );
        }

        // Amazon S3 really holds the deployment bucket at THAT Region's endpoint, and reports
        // that Region as the bucket's own.
        let (status, bucket_region, s3_body) =
            s3_head_bucket(&router, region, &published_bucket).await;
        assert_eq!(
            status, 200,
            "case {case:?}: Amazon S3 must hold {published_bucket} at the {region} endpoint, got \
             {status} {s3_body}"
        );
        assert_eq!(
            bucket_region.as_deref(),
            Some(region),
            "case {case:?}: the bucket must be reported in {region}, got {bucket_region:?}"
        );

        // CloudWatch Logs really holds the task's log group, in that Region.
        let groups = read_in(
            &router,
            case,
            region,
            "logs",
            LOGS_TARGET_PREFIX,
            "DescribeLogGroups",
            &json!({"logGroupNamePrefix": published_log_group}),
        )
        .await;
        let group = groups["logGroups"]
            .as_array()
            .and_then(|held| held.first().cloned())
            .unwrap_or_else(|| {
                panic!("case {case:?}: CloudWatch Logs holds no {published_log_group}: {groups}")
            });
        assert_eq!(
            group["logGroupName"].as_str(),
            Some(published_log_group.as_str()),
            "case {case:?}: expected the log group {published_log_group:?}, got {group}"
        );
        let group_arn = group["arn"].as_str().unwrap_or_default();
        assert_eq!(
            arn_region(case, group_arn),
            region,
            "case {case:?}: expected the log group in {region}, got {group_arn:?}"
        );
        // ...with the retention the declaration asked for, which the provider applied by a call
        // of its own on the created group.
        assert_eq!(
            group["retentionInDays"].as_i64(),
            Some(RETENTION_IN_DAYS),
            "case {case:?}: expected the declared retention, got {group}"
        );

        // Amazon ECS really holds the cluster and the task definition revision, in that Region.
        let clusters = read_in(
            &router,
            case,
            region,
            "ecs",
            ECS_TARGET_PREFIX,
            "DescribeClusters",
            &json!({"clusters": [published_cluster]}),
        )
        .await;
        let cluster = clusters["clusters"]
            .as_array()
            .and_then(|held| held.first().cloned())
            .unwrap_or_else(|| {
                panic!("case {case:?}: Amazon ECS holds no {published_cluster}: {clusters}")
            });
        assert_eq!(
            cluster["status"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the cluster {ACTIVE}, got {cluster}"
        );
        let cluster_arn = cluster["clusterArn"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            arn_region(case, &cluster_arn),
            region,
            "case {case:?}: expected the cluster in {region}, got {cluster_arn:?}"
        );

        let revision = read_in(
            &router,
            case,
            region,
            "ecs",
            ECS_TARGET_PREFIX,
            "DescribeTaskDefinition",
            &json!({"taskDefinition": published_task_definition}),
        )
        .await;
        let task_definition = &revision["taskDefinition"];
        assert_eq!(
            task_definition["taskDefinitionArn"].as_str(),
            Some(published_task_definition.as_str()),
            "case {case:?}: expected the revision the stack published, got {revision}"
        );
        assert_eq!(
            task_definition["status"].as_str(),
            Some(ACTIVE),
            "case {case:?}: expected the revision {ACTIVE}, got {revision}"
        );
        assert_eq!(
            task_definition["family"].as_str(),
            Some(names.family.as_str()),
            "case {case:?}: expected the declared family, got {revision}"
        );
        assert_eq!(
            arn_region(case, published_task_definition.as_str()),
            region,
            "case {case:?}: expected the revision in {region}, got {published_task_definition:?}"
        );

        // Amazon EventBridge really holds the schedule, with the ECS target the declaration
        // wired to the cluster and the revision this stack created.
        let rule = read_in(
            &router,
            case,
            region,
            "events",
            EVENTS_TARGET_PREFIX,
            "DescribeRule",
            &json!({"Name": published_rule}),
        )
        .await;
        assert_eq!(
            rule["ScheduleExpression"].as_str(),
            Some(SCHEDULE_EXPRESSION),
            "case {case:?}: expected the declared schedule, got {rule}"
        );
        let rule_arn = rule["Arn"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            arn_region(case, &rule_arn),
            region,
            "case {case:?}: expected the rule in {region}, got {rule_arn:?}"
        );

        let targets = read_in(
            &router,
            case,
            region,
            "events",
            EVENTS_TARGET_PREFIX,
            "ListTargetsByRule",
            &json!({"Rule": published_rule}),
        )
        .await;
        let target = targets["Targets"]
            .as_array()
            .and_then(|held| held.first().cloned())
            .unwrap_or_else(|| {
                panic!("case {case:?}: the rule {published_rule} carries no target: {targets}")
            });
        assert_eq!(
            target["Id"].as_str(),
            Some(TARGET_ID),
            "case {case:?}: expected the declared target id, got {target}"
        );
        assert_eq!(
            target["Arn"].as_str(),
            Some(cluster_arn.as_str()),
            "case {case:?}: expected the target to invoke the cluster, got {target}"
        );
        assert_eq!(
            target["EcsParameters"]["TaskDefinitionArn"].as_str(),
            Some(published_task_definition.as_str()),
            "case {case:?}: expected the target to run the revision, got {target}"
        );
        assert_eq!(
            target["EcsParameters"]["LaunchType"].as_str(),
            Some("FARGATE"),
            "case {case:?}: expected the declared launch type, got {target}"
        );
        // ...and the awsvpc configuration the declaration states, whose members the property
        // type and the shape spell differently, names the network resources this same stack
        // created in this same Region.
        let subnet =
            physical_resource_id_in(&router, case, region, &names.stack, "TaskSubnet").await;
        let security_group =
            physical_resource_id_in(&router, case, region, &names.stack, "TaskSecurityGroup")
                .await;
        let awsvpc = &target["EcsParameters"]["NetworkConfiguration"]["awsvpcConfiguration"];
        assert_eq!(
            awsvpc["Subnets"].as_array(),
            Some(&vec![Value::String(subnet.clone())]),
            "case {case:?}: expected the target to run in {subnet:?}, got {target}"
        );
        assert_eq!(
            awsvpc["SecurityGroups"].as_array(),
            Some(&vec![Value::String(security_group.clone())]),
            "case {case:?}: expected the target to run under {security_group:?}, got {target}"
        );
    }
}
