// SPDX-License-Identifier: CC0-1.0

//! What a client READING its own workload sees of capacity an Amazon EC2 launch owes a
//! cluster: the task a `DAEMON`-scheduled service keeps on an instance that joined after the
//! service was created, read through the doors that report TASKS and SERVICES rather than
//! through the doors that report container instances.
//!
//! # The rule under test
//!
//! The registration the container agent on a launched machine makes is owed by the CLOCK and
//! by no call (`RegisterContainerInstance` — "this action is only used by the Amazon ECS
//! agent, and it is not intended for use outside of the agent"), and a `DAEMON`-scheduled
//! service "deploys exactly one task on each active container instance that meets all of the
//! task placement constraints" — including "each instance that meets the placement
//! constraints joining the cluster AFTERWARDS". So:
//!
//! > **Every operation of this service that REPORTS the workload placed on a cluster's
//! > capacity reports it against the registrations the clock has already made due** — the
//! > machines of the account whose launch configured the agent with one of its clusters — so
//! > a client that polls its SERVICE or its TASKS sees the consequence of a host joining
//! > without reading the cluster's container instances first, and two reads at one instant
//! > answer alike.
//!
//! # What the rows span
//!
//! One row per DOOR a client polls for that consequence — the cluster's task listing, the
//! service's own read, and the task listing scoped to the service — each over an estate of
//! its own, so the row's door is the ONLY door the capacity could have been materialised by.
//! Every instance is launched through Amazon EC2's own API, so nothing is written into a
//! store by hand.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    count, create_cluster, ec2_form, ec2_element, emulator_with_ec2, list, ok, poll_until,
    register_definition, string, SIGNED_REGION,
};

/// The AMI every launch below boots: well-formed, which is all a launch needs.
const IMAGE_ID: &str = "ami-0123456789abcdef0";

/// The instance type the one machine of each row runs as.
const INSTANCE_TYPE: &str = "t3.micro";

/// The service every row creates.
const SERVICE: &str = "agents";

/// The one VPC and subnet a row's launch is placed in, through Amazon EC2's own API.
async fn subnet(router: &MultiServiceRouter, case: &str) -> String {
    let vpc = ec2_element(
        &ec2_form(router, "CreateVpc", &[("CidrBlock", "10.90.0.0/16")], case).await,
        "vpcId",
        case,
    );
    let created = ec2_form(
        router,
        "CreateSubnet",
        &[
            ("VpcId", vpc.as_str()),
            ("CidrBlock", "10.90.0.0/20"),
            ("AvailabilityZone", format!("{SIGNED_REGION}a").as_str()),
        ],
        case,
    )
    .await;
    ec2_element(&created, "subnetId", case)
}

/// Launch ONE machine whose user data configures the container agent with `cluster`, and
/// answer the instance id Amazon EC2 minted for it.
async fn launch(router: &MultiServiceRouter, cluster: &str, case: &str) -> String {
    let subnet = subnet(router, case).await;
    let user_data = format!("ECS_CLUSTER={cluster}\n");
    let launched = ec2_form(
        router,
        "RunInstances",
        &[
            ("ImageId", IMAGE_ID),
            ("InstanceType", INSTANCE_TYPE),
            ("SubnetId", subnet.as_str()),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("UserData", user_data.as_str()),
        ],
        case,
    )
    .await;
    ec2_element(&launched, "instanceId", case)
}

/// The estate every row reads over: a cluster, a `DAEMON`-scheduled service over a plain
/// revision, and — created after it — one launched machine configured for that cluster.
async fn estate(case: &str, cluster: &str) -> (MultiServiceRouter, String) {
    let router = emulator_with_ec2();
    create_cluster(&router, cluster, case).await;
    let definition = register_definition(&router, cluster, case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": SERVICE,
            "taskDefinition": definition,
            "schedulingStrategy": "DAEMON",
        }),
        case,
    )
    .await;
    let instance = launch(&router, cluster, case).await;
    (router, instance)
}

#[tokio::test]
async fn the_task_a_joining_host_earns_is_reported_by_the_door_the_client_polls() {
    // The cluster's own task listing: a client that polls `ListTasks` for the work its
    // cluster is running.
    let case = "the cluster's task listing";
    let cluster = "daemonjoin-listing";
    let (router, instance) = estate(case, cluster).await;
    let listed = poll_until(
        case,
        "the daemon's task on the joined host",
        || {
            ok(
                &router,
                "ListTasks",
                json!({ "cluster": cluster }),
                case,
            )
        },
        |body| !body["taskArns"].as_array().is_none_or(Vec::is_empty),
    )
    .await;
    let arns = list(&listed, "taskArns", case);
    assert_eq!(
        arns.len(),
        1,
        "case {case:?}: expected one task for the one host that joined, got {listed}"
    );
    let described = ok(
        &router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": arns }),
        case,
    )
    .await;
    let task = list(&described, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task back, got {described}"));
    assert_eq!(
        string(&task, "launchType", case),
        "EC2",
        "case {case:?}: expected the task on the launched host to carry launchType EC2, got {task}"
    );
    let host = ok(
        &router,
        "DescribeContainerInstances",
        json!({
            "cluster": cluster,
            "containerInstances": [string(&task, "containerInstanceArn", case)],
        }),
        case,
    )
    .await;
    let host = list(&host, "containerInstances", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the host back, got {host}"));
    assert_eq!(
        (
            string(&host, "ec2InstanceId", case),
            string(&host, "status", case),
            host["agentConnected"].as_bool(),
        ),
        (instance.clone(), "ACTIVE".to_string(), Some(true)),
        "case {case:?}: expected the task's host to be the launched machine, ACTIVE and \
         agent-connected, got {host}"
    );

    // The service's own read: a client that polls `DescribeServices` for the count its
    // daemon keeps.
    let case = "the service's own read";
    let cluster = "daemonjoin-service";
    let (router, _) = estate(case, cluster).await;
    let reported = poll_until(
        case,
        "the daemon's own count of the host that joined",
        || {
            ok(
                &router,
                "DescribeServices",
                json!({ "cluster": cluster, "services": [SERVICE] }),
                case,
            )
        },
        |body| body["services"][0]["runningCount"].as_i64() == Some(1),
    )
    .await;
    let service = list(&reported, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {reported}"));
    assert_eq!(
        (
            count(&service, "desiredCount", case),
            count(&service, "runningCount", case),
        ),
        (1, 1),
        "case {case:?}: expected one task wanted and one running for the one host that joined, \
         got {service}"
    );

    // The task listing scoped to the service, which is how a client that owns one service of
    // a shared cluster polls for the same consequence.
    let case = "the service's task listing";
    let cluster = "daemonjoin-scoped";
    let (router, _) = estate(case, cluster).await;
    let listed = poll_until(
        case,
        "the daemon's task under its own service name",
        || {
            ok(
                &router,
                "ListTasks",
                json!({ "cluster": cluster, "serviceName": SERVICE }),
                case,
            )
        },
        |body| !body["taskArns"].as_array().is_none_or(Vec::is_empty),
    )
    .await;
    assert_eq!(
        list(&listed, "taskArns", case).len(),
        1,
        "case {case:?}: expected one task for the one host that joined, got {listed}"
    );
}

/// A READ changes nothing a later caller sees: polling a door that materialises the
/// registration twice at one instant answers alike, and leaves exactly the one task the
/// daemon keeps.
#[tokio::test]
async fn reading_the_workload_twice_reports_the_same_one_task() {
    let case = "two reads of the same joined host";
    let cluster = "daemonjoin-repeat";
    let (router, _) = estate(case, cluster).await;
    let first = poll_until(
        case,
        "the daemon's task on the joined host",
        || ok(&router, "ListTasks", json!({ "cluster": cluster }), case),
        |body| !body["taskArns"].as_array().is_none_or(Vec::is_empty),
    )
    .await;
    for repeat in 0..3 {
        let again = ok(&router, "ListTasks", json!({ "cluster": cluster }), case).await;
        assert_eq!(
            again, first,
            "case {case:?}: read {repeat} answered a listing the first read did not"
        );
    }
    let instances = ok(
        &router,
        "ListContainerInstances",
        json!({ "cluster": cluster }),
        case,
    )
    .await;
    assert_eq!(
        list(&instances, "containerInstanceArns", case).len(),
        1,
        "case {case:?}: expected the reads to have registered the one machine once, got \
         {instances}"
    );
}

/// A machine whose launch configures the agent with a cluster the account does not hold is
/// nobody's capacity, so no door reports a task for it: the rule materialises the
/// registrations that are DUE, and that is not one of them.
#[tokio::test]
async fn a_host_configured_for_another_cluster_earns_the_daemon_no_task() {
    let case = "a host configured for a cluster the account does not hold";
    let cluster = "daemonjoin-elsewhere";
    let router = emulator_with_ec2();
    create_cluster(&router, cluster, case).await;
    let definition = register_definition(&router, cluster, case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": SERVICE,
            "taskDefinition": definition,
            "schedulingStrategy": "DAEMON",
        }),
        case,
    )
    .await;
    launch(&router, "daemonjoin-absent", case).await;
    let listed = ok(&router, "ListTasks", json!({ "cluster": cluster }), case).await;
    assert_eq!(
        list(&listed, "taskArns", case),
        Vec::<Value>::new(),
        "case {case:?}: expected no task for a machine that is not this cluster's capacity, got \
         {listed}"
    );
}
