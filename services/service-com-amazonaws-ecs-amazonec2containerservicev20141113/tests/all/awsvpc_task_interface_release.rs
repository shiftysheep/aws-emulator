// SPDX-License-Identifier: CC0-1.0

//! The elastic network interface an `awsvpc` task RAN ON, once the task is GONE — and the
//! security group that interface held.
//!
//! RULE: **the elastic network interface Amazon ECS creates for an `awsvpc` task belongs to
//! that task and is deleted when the task is gone — however the task went away — so Amazon
//! VPC holds no interface for a task this account no longer has, and the security groups the
//! launch named are free of it: a client that has stopped its tasks can delete the groups they
//! ran in.**
//!
//! The grounds. "If the network mode is `awsvpc`, the task is allocated an elastic network
//! interface" (`RegisterTaskDefinition$networkMode`) and `Attachment$details` reports "the
//! network interface ID" of it, so the interface is an Amazon VPC resource of the account
//! while the task runs; Amazon EC2's own rule for what holds a group is
//! `DeleteSecurityGroup`'s — "if you attempt to delete a security group that is associated
//! with an instance or network interface ... the operation fails with `DependencyViolation`" —
//! so an interface that outlives its task keeps the group it was created with undeletable.
//! A task record goes away by more than one road: the cluster it ran in is deleted
//! (`DeleteCluster`: "deletes the specified cluster"), and a stopped record is reported "for
//! at least one hour" (`DescribeTasks`) and then reclaimed. The interface has to go on all of
//! them.
//!
//! The rows differ along what the rule generalises over: HOW the task's record went away — the
//! cluster deleted while the service's task was still running, the cluster deleted after the
//! task had already stopped, the cluster of a standalone `RunTask` task deleted, and the task
//! stopped with the cluster left standing (where the clock alone releases it) — each over its
//! OWN network, so one row's group cannot be freed by another's teardown.
//!
//! Everything is driven through the real operations: the network is built with Amazon EC2's own
//! API, the task is placed through Amazon ECS's, and what is asserted is what Amazon EC2 answers
//! — `DescribeNetworkInterfaces` for the interface and `DeleteSecurityGroup` for the group.
//! Every wait is a poll for the CONDITION with a generous deadline, never a sleep.

use serde_json::json;

use crate::ecs_wire::{ec2, ec2_element, emulator_with_ec2, list, ok, string, xml_element, xml_elements};

/// The image every task of this suite runs, and the container and port its revision declares.
const IMAGE: &str = "public.ecr.aws/docker/library/nginx:alpine";
const CONTAINER: &str = "app";
const CONTAINER_PORT: i64 = 80;

/// How long a clock-owed move is waited for, and how often it is looked for again. Generous on
/// purpose: a row asserts that the move HAPPENS, not how fast this host runs.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);
const LOOK: std::time::Duration = std::time::Duration::from_millis(100);

/// How the record of the row's task goes away.
#[derive(Clone, Copy)]
enum Teardown {
    /// The service is scaled to zero and deleted and the cluster deleted straight after, with
    /// the task still running — a client taking its own deployment down.
    ClusterWhileRunning,
    /// The task is stopped and waited for, and the cluster deleted after it.
    ClusterAfterStop,
    /// A standalone task's cluster is deleted.
    StandaloneCluster,
    /// The task is stopped and the cluster is left standing.
    StopOnly,
}

/// One row: the case, the network it runs in and how its task's record goes away.
struct Row {
    case: &'static str,
    /// The CIDR blocks the row's own VPC and subnet take, so no two rows share a network.
    vpc_cidr: &'static str,
    subnet_cidr: &'static str,
    /// The names its resources take.
    group_name: &'static str,
    cluster: &'static str,
    teardown: Teardown,
}

const ROWS: &[Row] = &[
    Row {
        case: "the cluster deleted while the service's task was still running",
        vpc_cidr: "10.81.0.0/16",
        subnet_cidr: "10.81.1.0/24",
        group_name: "eni-release-running",
        cluster: "enireleaserunning",
        teardown: Teardown::ClusterWhileRunning,
    },
    Row {
        case: "the cluster deleted after the task had stopped",
        vpc_cidr: "10.82.0.0/16",
        subnet_cidr: "10.82.1.0/24",
        group_name: "eni-release-stopped",
        cluster: "enireleasestopped",
        teardown: Teardown::ClusterAfterStop,
    },
    Row {
        case: "the cluster of a standalone task deleted",
        vpc_cidr: "10.83.0.0/16",
        subnet_cidr: "10.83.1.0/24",
        group_name: "eni-release-standalone",
        cluster: "enireleasestandalone",
        teardown: Teardown::StandaloneCluster,
    },
    Row {
        case: "the task stopped with its cluster left standing",
        vpc_cidr: "10.84.0.0/16",
        subnet_cidr: "10.84.1.0/24",
        group_name: "eni-release-stoponly",
        cluster: "enireleasestoponly",
        teardown: Teardown::StopOnly,
    },
];

/// The network one row's task runs in: a VPC with one subnet that has a route off it (a task
/// fetches its image before it starts) and the security group the launch names.
struct Network {
    subnet: String,
    group: String,
}

/// Build that network through Amazon EC2's own API, so every id asserted against is one Amazon
/// EC2 minted.
async fn seed_network(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
) -> Network {
    let case = row.case;
    let vpc = ec2_element(
        &ec2(router, "CreateVpc", &[("CidrBlock", row.vpc_cidr)], case).await,
        "vpcId",
        case,
    );
    let subnet = ec2_element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", row.subnet_cidr),
                ("AvailabilityZone", "us-west-2a"),
            ],
            case,
        )
        .await,
        "subnetId",
        case,
    );
    let gateway = ec2_element(
        &ec2(router, "CreateInternetGateway", &[], case).await,
        "internetGatewayId",
        case,
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
        case,
    )
    .await;
    let table = ec2_element(
        &ec2(router, "CreateRouteTable", &[("VpcId", vpc.as_str())], case).await,
        "routeTableId",
        case,
    );
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", table.as_str()),
            // The destination every address outside the VPC falls under, percent-encoded as
            // the form body carries it.
            ("DestinationCidrBlock", "0.0.0.0%2F0"),
            ("GatewayId", gateway.as_str()),
        ],
        case,
    )
    .await;
    ec2(
        router,
        "AssociateRouteTable",
        &[
            ("RouteTableId", table.as_str()),
            ("SubnetId", subnet.as_str()),
        ],
        case,
    )
    .await;
    let group = ec2_element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", row.group_name),
                ("GroupDescription", "the group the task runs in"),
                ("VpcId", vpc.as_str()),
            ],
            case,
        )
        .await,
        "groupId",
        case,
    );
    Network { subnet, group }
}

/// The `awsvpc` network configuration one row's placement names.
fn network_configuration(network: &Network) -> serde_json::Value {
    json!({
        "awsvpcConfiguration": {
            "subnets": [network.subnet],
            "securityGroups": [network.group],
            "assignPublicIp": "ENABLED",
        }
    })
}

/// Register the revision the row's task runs, which is Fargate-compatible and `awsvpc`.
async fn register_revision(
    router: &smithy_server_runtime::MultiServiceRouter,
    family: &str,
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "memory": 128,
                "essential": true,
                "portMappings": [{ "containerPort": CONTAINER_PORT }],
            }],
        }),
        case,
    )
    .await;
}

/// Every interface Amazon EC2 holds that is governed by `group`, as that service reports its
/// own inventory.
async fn interfaces_in_group(
    router: &smithy_server_runtime::MultiServiceRouter,
    group: &str,
    case: &str,
) -> Vec<String> {
    let described = ec2(
        router,
        "DescribeNetworkInterfaces",
        &[
            ("Filter.1.Name", "group-id"),
            ("Filter.1.Value.1", group),
        ],
        case,
    )
    .await;
    xml_elements(&described, "networkInterfaceId")
}

/// Poll `read` until `holds` answers true, answering the last reading; the deadline is only the
/// backstop that turns something nothing will satisfy into a readable failure.
async fn until<Reading, Read, Fut, Holds>(read: Read, holds: Holds) -> Reading
where
    Read: Fn() -> Fut,
    Fut: std::future::Future<Output = Reading>,
    Holds: Fn(&Reading) -> bool,
{
    let deadline = std::time::Instant::now() + DEADLINE;
    loop {
        let reading = read().await;
        if holds(&reading) || std::time::Instant::now() >= deadline {
            return reading;
        }
        ::tokio::time::sleep(LOOK).await;
    }
}

/// One `ec2Query` call answered with its status and body, the refusal included — the delete a
/// client retries is one whose refusal it reads.
///
/// `pub(crate)`: the sibling suite that tears a whole load-balanced estate down reads the same
/// refusals, and a second copy of this caller is how the two would come to drive Amazon EC2
/// differently.
pub(crate) async fn ec2_answered(
    router: &smithy_server_runtime::MultiServiceRouter,
    action: &str,
    params: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2016-11-15");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(value);
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("https://ec2.us-west-2.amazonaws.com/")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/us-west-2/ec2/aws4_request, \
             SignedHeaders=host;x-amz-date, Signature=00",
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed ec2Query request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// The `lastStatus` Amazon ECS reports for one task.
async fn task_status(
    router: &smithy_server_runtime::MultiServiceRouter,
    cluster: &str,
    task_arn: &str,
    case: &str,
) -> String {
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&described, "tasks", case)
        .first()
        .and_then(|task| task["lastStatus"].as_str().map(str::to_string))
        .unwrap_or_default()
}

/// RULE: a task that is gone leaves Amazon VPC holding no interface of its own, so the security
/// group its launch named can be deleted — whichever road the task's record left by.
#[tokio::test]
async fn an_awsvpc_tasks_interface_goes_with_the_task_and_frees_its_security_group() {
    let router = emulator_with_ec2();
    for row in ROWS {
        let case = row.case;
        let network = seed_network(&router, row).await;
        ok(
            &router,
            "CreateCluster",
            json!({ "clusterName": row.cluster }),
            case,
        )
        .await;
        register_revision(&router, row.cluster, case).await;

        // The task, placed the way this row places it, and the interface Amazon VPC created
        // for it — polled for, since the interface is owed by the placement's own clock.
        let standalone = matches!(row.teardown, Teardown::StandaloneCluster);
        let task_arn = if standalone {
            let placed = ok(
                &router,
                "RunTask",
                json!({
                    "cluster": row.cluster,
                    "taskDefinition": row.cluster,
                    "count": 1,
                    "launchType": "FARGATE",
                    "networkConfiguration": network_configuration(&network),
                }),
                case,
            )
            .await;
            let tasks = list(&placed, "tasks", case);
            assert_eq!(
                tasks.len(),
                1,
                "case {case:?}: expected RunTask to place one task, got {placed}"
            );
            string(&tasks[0], "taskArn", case)
        } else {
            ok(
                &router,
                "CreateService",
                json!({
                    "cluster": row.cluster,
                    "serviceName": row.cluster,
                    "taskDefinition": row.cluster,
                    "desiredCount": 1,
                    "launchType": "FARGATE",
                    "networkConfiguration": network_configuration(&network),
                }),
                case,
            )
            .await;
            let listed = until(
                || async {
                    ok(
                        &router,
                        "ListTasks",
                        json!({ "cluster": row.cluster }),
                        case,
                    )
                    .await
                },
                |listed| !list(listed, "taskArns", case).is_empty(),
            )
            .await;
            let arns = list(&listed, "taskArns", case);
            assert!(
                !arns.is_empty(),
                "case {case:?}: the service placed no task at all: {listed}"
            );
            arns[0].as_str().unwrap_or_default().to_string()
        };
        let held = until(
            || interfaces_in_group(&router, &network.group, case),
            |held| !held.is_empty(),
        )
        .await;
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: expected Amazon VPC to hold the task's own interface in \
             {}, got {held:?}",
            network.group
        );

        // How this row's task record goes away.
        match row.teardown {
            Teardown::ClusterWhileRunning => {
                ok(
                    &router,
                    "UpdateService",
                    json!({
                        "cluster": row.cluster,
                        "service": row.cluster,
                        "desiredCount": 0,
                    }),
                    case,
                )
                .await;
                ok(
                    &router,
                    "DeleteService",
                    json!({ "cluster": row.cluster, "service": row.cluster }),
                    case,
                )
                .await;
                ok(&router, "DeleteCluster", json!({ "cluster": row.cluster }), case).await;
            }
            Teardown::ClusterAfterStop | Teardown::StandaloneCluster | Teardown::StopOnly => {
                if !standalone {
                    ok(
                        &router,
                        "UpdateService",
                        json!({
                            "cluster": row.cluster,
                            "service": row.cluster,
                            "desiredCount": 0,
                        }),
                        case,
                    )
                    .await;
                }
                ok(
                    &router,
                    "StopTask",
                    json!({
                        "cluster": row.cluster,
                        "task": task_arn,
                        "reason": "the suite takes its own task down",
                    }),
                    case,
                )
                .await;
                let stopped = until(
                    || task_status(&router, row.cluster, &task_arn, case),
                    |status| status == "STOPPED",
                )
                .await;
                assert_eq!(
                    stopped, "STOPPED",
                    "case {case:?}: expected the task to reach its terminal status, got \
                     {stopped:?}"
                );
                if !matches!(row.teardown, Teardown::StopOnly) {
                    if !standalone {
                        ok(
                            &router,
                            "DeleteService",
                            json!({ "cluster": row.cluster, "service": row.cluster }),
                            case,
                        )
                        .await;
                    }
                    ok(&router, "DeleteCluster", json!({ "cluster": row.cluster }), case).await;
                }
            }
        }

        // Amazon VPC holds no interface of that task any more ...
        let left = until(
            || interfaces_in_group(&router, &network.group, case),
            |left| left.is_empty(),
        )
        .await;
        assert!(
            left.is_empty(),
            "case {case:?}: expected Amazon VPC to hold no interface for the gone task, got \
             {left:?}"
        );
        // ... so the group the launch named is one the client can delete, which is the answer
        // a cleanup is waiting for.
        let group_id = network.group.clone();
        let (status, body) = until(
            || {
                let group_id = group_id.clone();
                let router = &router;
                async move {
                    ec2_answered(
                        router,
                        "DeleteSecurityGroup",
                        &[("GroupId", group_id.as_str())],
                    )
                    .await
                }
            },
            |(status, _)| *status == 200,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the group {} to be deletable once its task is gone, got \
             {status} with {body}",
            network.group
        );
        assert_eq!(
            xml_element(&body, "return").as_deref(),
            Some("true"),
            "case {case:?}: expected the delete of {} to report it performed, got {body}",
            network.group
        );
    }
}
