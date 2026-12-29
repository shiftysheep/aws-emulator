// SPDX-License-Identifier: CC0-1.0

//! The CONTAINER-MICROSERVICE estate's stack outputs, end to end over the awsQuery wire.
//!
//! RULE: for a stack that settled on a terminal `*_COMPLETE` status, `DescribeStacks` reports
//! every output its template declares as a COMPLETE pair — the declared `OutputKey` and the
//! `OutputValue` the declared expression resolved to — for every return value the declared
//! resource types publish, and each of those values is the one the service that OWNS the
//! resource holds it under.
//!
//! The rows differ along what the rule generalises over: WHICH return value of a type is read
//! (its `Ref`, and each attribute the type's own "Return values" section names — the catalog
//! this crate keeps in `state::template::return_values::published_attributes`), WHICH service
//! owns the value (Amazon ECR, Amazon ECS, Elastic Load Balancing, CloudWatch Logs, Amazon
//! CloudWatch), and HOW the output reaches it (the bare reference, an attribute, a value an
//! intrinsic composed from one, and a pseudo parameter).
//!
//! The suite beside this one over a PARENT whose children publish these values
//! (`nested_platform_stack_outputs.rs`) spans the nesting; this one spans the return values
//! themselves, on the one stack that declares the whole estate. Where a sibling already holds
//! ONE of these values against its owning service — `elbv2_resource_provisioning.rs` for a load
//! balancer's address, `provisioned_ecr_repository.rs` for a repository, and
//! `cloudwatch_alarm_and_ecs_service_resources.rs` for an alarm and a service — this suite
//! crosses the whole estate's published attributes in one deployment rather than repeating any
//! of them.

use serde_json::{json, Value};

use crate::cloudwatch_alarm_and_ecs_service_resources::{cloudwatch, ecs};
use crate::harness::{create_stack, member, router_with_engine, settled_stack, xml_text, REGION};
use crate::logs_group_children_resources::logs;
use crate::provisioned_ecr_repository::ecr;
use crate::stack_lifecycle::{acknowledging_iam, elbv2, ACCOUNT_ID};
use crate::stack_outputs::{output_for, wire_outputs, WireOutput};
use service_com_amazonaws_cloudformation_cloudformation::state::status;
use smithy_server_runtime::MultiServiceRouter;

/// The stack and the names its declarations state for the estate's resources. Every physical
/// name is stated rather than generated, so a row that asserts the exact text the rule fixes
/// has something to compare against.
const STACK: &str = "microservice-platform";
const REPOSITORY: &str = "platform/api";
const CLUSTER: &str = "platform-api-cluster";
const SERVICE_NAME: &str = "platform-api";
const TASK_FAMILY: &str = "platform-api-task";
const ALB_NAME: &str = "platform-api-alb";
const TARGET_GROUP: &str = "platform-api-tg";
const LOG_GROUP: &str = "/ecs/platform-api";
const ALARM: &str = "platform-api-5xx";
/// The port the listener serves and the containers expose.
const PORT: u16 = 80;

/// What one declared output must report.
#[derive(Debug, Clone)]
enum Expected {
    /// Exactly this text: the whole value is fixed by the request and the account and Region
    /// the stack lives in.
    Exact(String),
    /// Text the value must CARRY, for a value whose remainder is an identifier the owning
    /// service assigns per resource.
    Holds(String),
    /// Text the value must start and end with, for the same reason.
    Between { starts: String, ends: String },
    /// Text the value must START with, where only what follows it is the owning service's
    /// to assign.
    StartsWith(String),
    /// Any non-empty value: the rule fixes that the output HAS one, and the form of this
    /// value is the owning service's to choose.
    Any,
}

/// One row: an output key, the expression the template declares under it, and what the value
/// it resolves to must be.
struct Row {
    case: &'static str,
    key: &'static str,
    value: Value,
    expected: Expected,
}

/// The ARN Amazon ECS holds the declared service under: a service ARN carries the cluster that
/// hosts it (`service/<cluster>/<name>`).
fn service_arn() -> String {
    format!("arn:aws:ecs:{REGION}:{ACCOUNT_ID}:service/{CLUSTER}/{SERVICE_NAME}")
}

/// The table: one row per return value of the estate's types, plus the composed values a
/// platform template publishes over them.
///
/// The attributes are the ones each type's own "Return values" section names, as this crate's
/// catalog of them records (`published_attributes::published_attributes`) — including the ones
/// no template of this crate's other suites reads (`CanonicalHostedZoneID`,
/// `TargetGroupFullName`, `ListenerArn`, the task definition's own ARN).
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the repository's Ref, which returns its name",
            key: "RepositoryName",
            value: json!({"Ref": "Repository"}),
            expected: Expected::Exact(REPOSITORY.to_string()),
        },
        Row {
            case: "the repository's Arn",
            key: "RepositoryArn",
            value: json!({"Fn::GetAtt": ["Repository", "Arn"]}),
            expected: Expected::Exact(format!(
                "arn:aws:ecr:{REGION}:{ACCOUNT_ID}:repository/{REPOSITORY}"
            )),
        },
        Row {
            // "You can use this URI for container image push and pull operations": the
            // authority is an address this emulator answers that registry at — the socket
            // serving it — followed by one `/` and the repository's own name
            // (`nested_stack_repository_uri_names_its_registry.rs` is the suite over that
            // address itself).
            case: "the registry address the repository publishes",
            key: "RepositoryUri",
            value: json!({"Fn::GetAtt": ["Repository", "RepositoryUri"]}),
            expected: Expected::Holds(format!("/{REPOSITORY}")),
        },
        Row {
            case: "the cluster's Ref, which returns its name",
            key: "ClusterName",
            value: json!({"Ref": "Cluster"}),
            expected: Expected::Exact(CLUSTER.to_string()),
        },
        Row {
            case: "the cluster's Arn",
            key: "ClusterArn",
            value: json!({"Fn::GetAtt": ["Cluster", "Arn"]}),
            expected: Expected::Exact(format!(
                "arn:aws:ecs:{REGION}:{ACCOUNT_ID}:cluster/{CLUSTER}"
            )),
        },
        Row {
            case: "the task definition's Ref, which returns the revision's ARN",
            key: "TaskDefinition",
            value: json!({"Ref": "Task"}),
            expected: Expected::Holds(format!(":task-definition/{TASK_FAMILY}:")),
        },
        Row {
            case: "the task definition's own TaskDefinitionArn attribute",
            key: "TaskDefinitionArn",
            value: json!({"Fn::GetAtt": ["Task", "TaskDefinitionArn"]}),
            expected: Expected::Holds(format!(":task-definition/{TASK_FAMILY}:")),
        },
        Row {
            case: "the service's Ref, which returns the ARN its cluster holds it under",
            key: "ServiceRef",
            value: json!({"Ref": "WebService"}),
            expected: Expected::Exact(service_arn()),
        },
        Row {
            case: "the service's Name",
            key: "ServiceName",
            value: json!({"Fn::GetAtt": ["WebService", "Name"]}),
            expected: Expected::Exact(SERVICE_NAME.to_string()),
        },
        Row {
            case: "the service's ServiceArn, the same handle its Ref returns",
            key: "ServiceArn",
            value: json!({"Fn::GetAtt": ["WebService", "ServiceArn"]}),
            expected: Expected::Exact(service_arn()),
        },
        Row {
            case: "the load balancer's Ref, which returns its ARN",
            key: "LoadBalancerArn",
            value: json!({"Ref": "Alb"}),
            expected: Expected::Holds(format!(":loadbalancer/app/{ALB_NAME}/")),
        },
        Row {
            // The address that service really ANNOUNCES for the load balancer, which a
            // client dials: this emulator serves it in-process, so the host is the one the
            // owning service publishes rather than a name of CloudFormation's making — the
            // second test below holds the two together.
            case: "the address the load balancer publishes for traffic",
            key: "LoadBalancerDnsName",
            value: json!({"Fn::GetAtt": ["Alb", "DNSName"]}),
            expected: Expected::Any,
        },
        Row {
            case: "the load balancer's full name, the dimension an alarm watches it by",
            key: "LoadBalancerFullName",
            value: json!({"Fn::GetAtt": ["Alb", "LoadBalancerFullName"]}),
            expected: Expected::StartsWith(format!("app/{ALB_NAME}/")),
        },
        Row {
            case: "the load balancer's name",
            key: "LoadBalancerName",
            value: json!({"Fn::GetAtt": ["Alb", "LoadBalancerName"]}),
            expected: Expected::Exact(ALB_NAME.to_string()),
        },
        Row {
            case: "the hosted zone the owning service publishes for the load balancer",
            key: "CanonicalHostedZoneId",
            value: json!({"Fn::GetAtt": ["Alb", "CanonicalHostedZoneID"]}),
            expected: Expected::Any,
        },
        Row {
            case: "the target group's Ref, which returns its ARN",
            key: "TargetGroupRef",
            value: json!({"Ref": "Tg"}),
            expected: Expected::Holds(format!(":targetgroup/{TARGET_GROUP}/")),
        },
        Row {
            case: "the target group's own TargetGroupArn attribute",
            key: "TargetGroupArn",
            value: json!({"Fn::GetAtt": ["Tg", "TargetGroupArn"]}),
            expected: Expected::Holds(format!(":targetgroup/{TARGET_GROUP}/")),
        },
        Row {
            case: "the target group's full name, its ARN's own resource path",
            key: "TargetGroupFullName",
            value: json!({"Fn::GetAtt": ["Tg", "TargetGroupFullName"]}),
            expected: Expected::StartsWith(format!("targetgroup/{TARGET_GROUP}/")),
        },
        Row {
            case: "the target group's name",
            key: "TargetGroupName",
            value: json!({"Fn::GetAtt": ["Tg", "TargetGroupName"]}),
            expected: Expected::Exact(TARGET_GROUP.to_string()),
        },
        Row {
            case: "the listener's Ref, which returns its ARN",
            key: "ListenerRef",
            value: json!({"Ref": "Listener"}),
            expected: Expected::Holds(format!(":listener/app/{ALB_NAME}/")),
        },
        Row {
            case: "the listener's own ListenerArn attribute",
            key: "ListenerArn",
            value: json!({"Fn::GetAtt": ["Listener", "ListenerArn"]}),
            expected: Expected::Holds(format!(":listener/app/{ALB_NAME}/")),
        },
        Row {
            case: "the log group's Ref, which returns its name",
            key: "LogGroupName",
            value: json!({"Ref": "LogGroup"}),
            expected: Expected::Exact(LOG_GROUP.to_string()),
        },
        Row {
            // "arn:aws:logs:<region>:<account>:log-group:<name>:*": the ARN this type
            // publishes names the group AND its streams, so the `:*` is part of it.
            case: "the log group's Arn",
            key: "LogGroupArn",
            value: json!({"Fn::GetAtt": ["LogGroup", "Arn"]}),
            expected: Expected::Exact(format!(
                "arn:aws:logs:{REGION}:{ACCOUNT_ID}:log-group:{LOG_GROUP}:*"
            )),
        },
        Row {
            case: "the alarm's Ref, which returns its name",
            key: "AlarmName",
            value: json!({"Ref": "Alarm"}),
            expected: Expected::Exact(ALARM.to_string()),
        },
        Row {
            case: "the alarm's Arn",
            key: "AlarmArn",
            value: json!({"Fn::GetAtt": ["Alarm", "Arn"]}),
            expected: Expected::Holds(format!(":alarm:{ALARM}")),
        },
        Row {
            case: "an endpoint an Fn::Sub composed from the published address",
            key: "ServiceEndpoint",
            value: json!({"Fn::Sub": format!("http://${{Alb.DNSName}}:{PORT}/healthz")}),
            expected: Expected::Between {
                starts: "http://".to_string(),
                ends: format!(":{PORT}/healthz"),
            },
        },
        Row {
            case: "a value an Fn::Join composed from two references",
            key: "WatchedService",
            value: json!({"Fn::Join": ["/", [{"Ref": "Cluster"}, {"Fn::GetAtt": ["WebService", "Name"]}]]}),
            expected: Expected::Exact(format!("{CLUSTER}/{SERVICE_NAME}")),
        },
        Row {
            case: "the registry host an Fn::Select took out of the published address",
            key: "RegistryHost",
            value: json!({
                "Fn::Select": [
                    0,
                    {"Fn::Split": ["/", {"Fn::GetAtt": ["Repository", "RepositoryUri"]}]}
                ]
            }),
            // The authority Amazon ECR published, whatever address that is: it is pinned below
            // by equality with the authority of the published URI itself.
            expected: Expected::Any,
        },
        Row {
            case: "a value composed from the pseudo parameters alone",
            key: "Deployment",
            value: json!({"Fn::Sub": "${AWS::StackName}-${AWS::Region}"}),
            expected: Expected::Exact(format!("{STACK}-{REGION}")),
        },
    ]
}

/// The whole estate in one template: the network the load balancer and the tasks sit in, the
/// registry the image comes from, the cluster and the revision it runs, the load balancer in
/// front of it, the log group the containers write to and the alarm over the load balancer —
/// with one declared output per row.
fn template() -> String {
    let mut outputs = serde_json::Map::new();
    for row in rows() {
        outputs.insert(
            row.key.to_string(),
            json!({"Value": row.value, "Description": row.case}),
        );
    }
    json!({
        "Resources": {
            "Vpc": {
                "Type": "AWS::EC2::VPC",
                "Properties": {"CidrBlock": "10.40.0.0/16"}
            },
            "Gateway": {"Type": "AWS::EC2::InternetGateway"},
            "GatewayAttachment": {
                "Type": "AWS::EC2::VPCGatewayAttachment",
                "Properties": {
                    "VpcId": {"Ref": "Vpc"},
                    "InternetGatewayId": {"Ref": "Gateway"}
                }
            },
            "SubnetA": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": {"Ref": "Vpc"},
                    "CidrBlock": "10.40.1.0/24",
                    "AvailabilityZone": format!("{REGION}a")
                }
            },
            "SubnetB": {
                "Type": "AWS::EC2::Subnet",
                "Properties": {
                    "VpcId": {"Ref": "Vpc"},
                    "CidrBlock": "10.40.2.0/24",
                    "AvailabilityZone": format!("{REGION}b")
                }
            },
            "AlbSecurityGroup": {
                "Type": "AWS::EC2::SecurityGroup",
                "Properties": {
                    "GroupDescription": "the group the load balancer is associated with",
                    "VpcId": {"Ref": "Vpc"},
                    "SecurityGroupIngress": [{
                        "IpProtocol": "tcp",
                        "FromPort": PORT,
                        "ToPort": PORT,
                        "CidrIp": "0.0.0.0/0"
                    }]
                }
            },
            "Repository": {
                "Type": "AWS::ECR::Repository",
                "Properties": {"RepositoryName": REPOSITORY}
            },
            "Cluster": {
                "Type": "AWS::ECS::Cluster",
                "Properties": {"ClusterName": CLUSTER}
            },
            "LogGroup": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {"LogGroupName": LOG_GROUP, "RetentionInDays": 7}
            },
            "ExecutionRole": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": "sts:AssumeRole",
                            "Principal": {"Service": "ecs-tasks.amazonaws.com"}
                        }]
                    }
                }
            },
            "Task": {
                "Type": "AWS::ECS::TaskDefinition",
                "Properties": {
                    "Family": TASK_FAMILY,
                    "Cpu": "256",
                    "Memory": "512",
                    "NetworkMode": "awsvpc",
                    "RequiresCompatibilities": ["FARGATE"],
                    "ExecutionRoleArn": {"Fn::GetAtt": ["ExecutionRole", "Arn"]},
                    "ContainerDefinitions": [{
                        "Name": "app",
                        "Image": {"Fn::Sub": "${Repository.RepositoryUri}:latest"},
                        "Essential": true,
                        "PortMappings": [{"ContainerPort": PORT, "Protocol": "tcp"}],
                        "LogConfiguration": {
                            "LogDriver": "awslogs",
                            "Options": {
                                "awslogs-group": {"Ref": "LogGroup"},
                                "awslogs-region": {"Ref": "AWS::Region"},
                                "awslogs-stream-prefix": "app"
                            }
                        }
                    }]
                }
            },
            "Alb": {
                "Type": "AWS::ElasticLoadBalancingV2::LoadBalancer",
                "Properties": {
                    "Name": ALB_NAME,
                    "Type": "application",
                    "Scheme": "internet-facing",
                    "Subnets": [{"Ref": "SubnetA"}, {"Ref": "SubnetB"}],
                    "SecurityGroups": [{"Fn::GetAtt": ["AlbSecurityGroup", "GroupId"]}]
                }
            },
            "Tg": {
                "Type": "AWS::ElasticLoadBalancingV2::TargetGroup",
                "Properties": {
                    "Name": TARGET_GROUP,
                    "Port": PORT,
                    "Protocol": "HTTP",
                    "TargetType": "ip",
                    "VpcId": {"Ref": "Vpc"},
                    "HealthCheckPath": "/healthz"
                }
            },
            "Listener": {
                "Type": "AWS::ElasticLoadBalancingV2::Listener",
                "Properties": {
                    "LoadBalancerArn": {"Ref": "Alb"},
                    "Port": PORT,
                    "Protocol": "HTTP",
                    "DefaultActions": [{"Type": "forward", "TargetGroupArn": {"Ref": "Tg"}}]
                }
            },
            "WebService": {
                "Type": "AWS::ECS::Service",
                "DependsOn": "Listener",
                "Properties": {
                    "ServiceName": SERVICE_NAME,
                    "Cluster": {"Ref": "Cluster"},
                    "TaskDefinition": {"Ref": "Task"},
                    "DesiredCount": 1,
                    "LaunchType": "FARGATE",
                    "NetworkConfiguration": {
                        "AwsvpcConfiguration": {
                            "AssignPublicIp": "ENABLED",
                            "Subnets": [{"Ref": "SubnetA"}, {"Ref": "SubnetB"}],
                            "SecurityGroups": [{"Fn::GetAtt": ["AlbSecurityGroup", "GroupId"]}]
                        }
                    },
                    "LoadBalancers": [{
                        "ContainerName": "app",
                        "ContainerPort": PORT,
                        "TargetGroupArn": {"Ref": "Tg"}
                    }]
                }
            },
            "Alarm": {
                "Type": "AWS::CloudWatch::Alarm",
                "Properties": {
                    "AlarmName": ALARM,
                    "Namespace": "AWS/ApplicationELB",
                    "MetricName": "HTTPCode_ELB_5XX_Count",
                    "ComparisonOperator": "GreaterThanThreshold",
                    "EvaluationPeriods": 1,
                    "Period": 300,
                    "Statistic": "Sum",
                    "Threshold": 0,
                    "Dimensions": [{
                        "Name": "LoadBalancer",
                        "Value": {"Fn::GetAtt": ["Alb", "LoadBalancerFullName"]}
                    }]
                }
            }
        },
        "Outputs": outputs
    })
    .to_string()
}

/// The newest events of the stack, for the diagnostic of a deploy that did not come up.
async fn stack_events(router: &MultiServiceRouter, stack: &str) -> String {
    let (_, body) = crate::harness::call(
        router,
        "DescribeStackEvents",
        &[member("StackName", stack)],
    )
    .await;
    let newest: Vec<String> = crate::harness::xml_blocks(&body, "member")
        .iter()
        .take(40)
        .map(|event| {
            format!(
                "{:?} {:?} {:?}",
                xml_text(event, "LogicalResourceId"),
                xml_text(event, "ResourceStatus"),
                xml_text(event, "ResourceStatusReason")
            )
        })
        .collect();
    format!("{newest:?}")
}

/// Deploy the estate and answer the outputs the settled stack reports.
async fn deployed_outputs(router: &MultiServiceRouter) -> Vec<WireOutput> {
    let (code, body) = create_stack(router, STACK, &template(), &acknowledging_iam(&[])).await;
    assert_eq!(
        code, 200,
        "the microservice estate must be created, got {code} {body}"
    );
    let described = settled_stack("the microservice estate", router, REGION, STACK).await;
    let reported = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        reported,
        status::CREATE_COMPLETE,
        "expected the estate complete, its events were {}",
        stack_events(router, STACK).await
    );
    wire_outputs(&described)
}

/// The value the stack published under `key`, which the rule says is always there.
fn published(case: &str, outputs: &[WireOutput], key: &str) -> String {
    let reported = output_for(outputs, key).unwrap_or_else(|| {
        panic!("case {case:?}: expected an output {key:?}, got {outputs:?}")
    });
    let value = reported.value.clone().unwrap_or_default();
    assert!(
        !value.is_empty(),
        "case {case:?}: expected output {key:?} to carry a resolved OutputValue, got {:?}",
        reported.value
    );
    value
}

/// RULE: every output the estate declares is reported with an `OutputValue` of the form the
/// resource type's return value has.
#[tokio::test]
async fn every_return_value_the_estate_publishes_is_reported_as_an_output_value() {
    let (router, _engine) = router_with_engine();
    let outputs = deployed_outputs(&router).await;

    for row in rows() {
        let value = published(row.case, &outputs, row.key);
        match &row.expected {
            Expected::Exact(expected) => assert_eq!(
                &value, expected,
                "case {:?}: expected output {:?} to be {expected:?}, got {value:?}",
                row.case, row.key
            ),
            Expected::Holds(fragment) => assert!(
                value.contains(fragment.as_str()),
                "case {:?}: expected output {:?} to carry {fragment:?}, got {value:?}",
                row.case,
                row.key
            ),
            Expected::Between { starts, ends } => assert!(
                value.starts_with(starts.as_str()) && value.ends_with(ends.as_str()),
                "case {:?}: expected output {:?} to run from {starts:?} to {ends:?}, got \
                 {value:?}",
                row.case,
                row.key
            ),
            Expected::StartsWith(starts) => assert!(
                value.starts_with(starts.as_str()),
                "case {:?}: expected output {:?} to start {starts:?}, got {value:?}",
                row.case,
                row.key
            ),
            Expected::Any => {}
        }
        // Every output the template declares carries its declared description too, so a
        // reported pair is never half a record.
        let reported = output_for(&outputs, row.key).expect("the output just read");
        assert_eq!(
            reported.description.as_deref(),
            Some(row.case),
            "case {:?}: expected output {:?} to carry its declared description, got {reported:?}",
            row.case,
            row.key
        );
    }

    // ...and a value an intrinsic composed is composed from the SAME resolved values the
    // stack published beside it, not from a second reading of its own.
    let address = published("the composed endpoint", &outputs, "LoadBalancerDnsName");
    assert_eq!(
        published("the composed endpoint", &outputs, "ServiceEndpoint"),
        format!("http://{address}:{PORT}/healthz"),
        "expected the composed endpoint to carry the published address {address:?}"
    );
    let uri = published("the registry host", &outputs, "RepositoryUri");
    let authority = uri.split('/').next().unwrap_or_default();
    assert_eq!(
        published("the registry host", &outputs, "RegistryHost"),
        authority,
        "expected the selected registry host to be the authority of {uri:?}"
    );
    // And that authority is an address the emulator answers the registry at — the registry's own
    // host over a zone and port of the interface it binds its listeners on — which is what
    // `Repository$repositoryUri` is for
    // ("You can use this URI for container image push and pull operations").
    assert!(
        service_common::data_plane_addressing::names_the_loopback_interface(
            service_common::data_plane_addressing::host_only(authority)
        ) && service_common::data_plane_addressing::addressed_port(Some(authority)).is_some(),
        "expected the registry address of {uri:?} to be an address this emulator answers on, \
         got {authority:?}"
    );
}

/// RULE, second half: each published value is the one the service that OWNS the resource holds
/// it under — the stack reports what those services answered, never a value of its own making.
#[tokio::test]
async fn the_published_values_are_the_ones_the_owning_services_hold() {
    let (router, _engine) = router_with_engine();
    let outputs = deployed_outputs(&router).await;

    // Amazon ECR: the registry address the repository is pushed and pulled at.
    let (code, registry) = ecr(
        &router,
        "DescribeRepositories",
        &json!({"repositoryNames": [REPOSITORY]}),
    )
    .await;
    assert_eq!(
        code, 200,
        "expected Amazon ECR to hold the declared repository, got {code} with {registry}"
    );
    let repository = registry["repositories"][0].clone();
    assert_eq!(
        repository["repositoryUri"].as_str(),
        Some(published("the repository", &outputs, "RepositoryUri").as_str()),
        "expected the published registry address to be Amazon ECR's own, got {repository}"
    );
    assert_eq!(
        repository["repositoryArn"].as_str(),
        Some(published("the repository", &outputs, "RepositoryArn").as_str()),
        "expected the published repository ARN to be Amazon ECR's own, got {repository}"
    );

    // Amazon ECS: the cluster and the service it runs.
    let (code, clusters) = ecs(
        &router,
        "DescribeClusters",
        &json!({"clusters": [CLUSTER]}),
    )
    .await;
    assert_eq!(
        code, 200,
        "expected Amazon ECS to hold the declared cluster, got {code} with {clusters}"
    );
    assert_eq!(
        clusters["clusters"][0]["clusterArn"].as_str(),
        Some(published("the cluster", &outputs, "ClusterArn").as_str()),
        "expected the published cluster ARN to be Amazon ECS's own, got {clusters}"
    );
    let (code, services) = ecs(
        &router,
        "DescribeServices",
        &json!({"cluster": CLUSTER, "services": [SERVICE_NAME]}),
    )
    .await;
    assert_eq!(
        code, 200,
        "expected Amazon ECS to hold the declared service, got {code} with {services}"
    );
    let service = services["services"][0].clone();
    assert_eq!(
        service["serviceArn"].as_str(),
        Some(published("the service", &outputs, "ServiceArn").as_str()),
        "expected the published service ARN to be Amazon ECS's own, got {service}"
    );
    assert_eq!(
        service["taskDefinition"].as_str(),
        Some(published("the revision", &outputs, "TaskDefinitionArn").as_str()),
        "expected the service to run the published revision, got {service}"
    );

    // Elastic Load Balancing: the load balancer's published address and its target group.
    let (code, balancers) = elbv2(
        &router,
        "DescribeLoadBalancers",
        &[member("Names.member.1", ALB_NAME)],
    )
    .await;
    assert_eq!(
        code, 200,
        "expected Elastic Load Balancing to hold the declared load balancer, got {code} \
         {balancers}"
    );
    assert_eq!(
        xml_text(&balancers, "DNSName"),
        Some(published("the load balancer", &outputs, "LoadBalancerDnsName")),
        "expected the published address to be the one Elastic Load Balancing announces, got \
         {balancers}"
    );
    assert_eq!(
        xml_text(&balancers, "LoadBalancerArn"),
        Some(published("the load balancer", &outputs, "LoadBalancerArn")),
        "expected the published ARN to be Elastic Load Balancing's own, got {balancers}"
    );
    assert_eq!(
        xml_text(&balancers, "CanonicalHostedZoneId"),
        Some(published("the load balancer", &outputs, "CanonicalHostedZoneId")),
        "expected the published hosted zone to be the one Elastic Load Balancing publishes, \
         got {balancers}"
    );
    let (code, groups) = elbv2(
        &router,
        "DescribeTargetGroups",
        &[member("Names.member.1", TARGET_GROUP)],
    )
    .await;
    assert_eq!(
        code, 200,
        "expected Elastic Load Balancing to hold the declared target group, got {code} {groups}"
    );
    assert_eq!(
        xml_text(&groups, "TargetGroupArn"),
        Some(published("the target group", &outputs, "TargetGroupArn")),
        "expected the published target group ARN to be Elastic Load Balancing's own, got \
         {groups}"
    );

    // CloudWatch Logs: the group the containers write to.
    let (code, log_groups) = logs(
        &router,
        "DescribeLogGroups",
        &json!({"logGroupNamePrefix": LOG_GROUP}),
    )
    .await;
    assert_eq!(
        code, 200,
        "expected CloudWatch Logs to hold the declared group, got {code} with {log_groups}"
    );
    let published_arn = published("the log group", &outputs, "LogGroupArn");
    let held = log_groups["logGroups"][0]["arn"].as_str().unwrap_or_default();
    // "arn:aws:logs:us-east-1:123456789012:log-group:/mystack-testgroup-12ABC1AB12A1:*": the
    // ARN the type publishes ends in the `:*` that names the group's streams, which is the
    // `arn` CloudWatch Logs reports for the group itself (its `logGroupArn` is the same ARN
    // without it), so the published value is that one exactly.
    assert_eq!(
        held, published_arn,
        "expected the published log group ARN {published_arn:?} to be the one CloudWatch Logs \
         holds, got {log_groups}"
    );

    // Amazon CloudWatch: the alarm over the load balancer.
    let (code, alarms) = cloudwatch(
        &router,
        "DescribeAlarms",
        &json!({"AlarmNames": [ALARM]}),
    )
    .await;
    assert_eq!(
        code, 200,
        "expected Amazon CloudWatch to hold the declared alarm, got {code} with {alarms}"
    );
    let alarm = alarms["MetricAlarms"][0].clone();
    assert_eq!(
        alarm["AlarmArn"].as_str(),
        Some(published("the alarm", &outputs, "AlarmArn").as_str()),
        "expected the published alarm ARN to be Amazon CloudWatch's own, got {alarm}"
    );
    assert_eq!(
        alarm["Dimensions"][0]["Value"].as_str(),
        Some(published("the alarm", &outputs, "LoadBalancerFullName").as_str()),
        "expected the alarm to watch the published load balancer, got {alarm}"
    );
}
