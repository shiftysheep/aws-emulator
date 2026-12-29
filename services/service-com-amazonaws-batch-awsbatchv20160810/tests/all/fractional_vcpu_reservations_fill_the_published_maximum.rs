// SPDX-License-Identifier: CC0-1.0

//! What `ComputeResource$maxvCpus` bounds when the jobs waiting on it reserve a FRACTION of a
//! vCPU — driven end to end against the services that own the facts.
//!
//! The RULE under test: **`ComputeResource$maxvCpus` bounds the SUM of the vCPUs the jobs placed
//! on a compute environment reserve, and `ResourceRequirement$value` for `VCPU` is that
//! reservation exactly as written — a fraction of a vCPU wherever Fargate admits one — so an
//! environment publishing a maximum holds every job whose reservations still fit it (a published
//! vCPU holds four quarter-vCPU jobs at once), and an array whose children each reserve a
//! fraction drains in waves of that many children rather than of one child per published vCPU.**
//!
//! `ComputeResource$maxvCpus` is "the maximum number of vCPUs that a compute environment can
//! support"; `ResourceRequirement$value` for `type` `VCPU` is "the number of vCPUs reserved for
//! the container", and for a job on Fargate resources "`value` must match one of the supported
//! values … The supported values are 0.25, 0.5, 1, 2, 4, 8, 16, and 32" with the `MEMORY` value
//! paired to it; `JobStatus$RUNNABLE` is where "the job is ready to be scheduled to a host", which
//! is where a job whose reservation does not fit waits. `ArrayProperties$size` is "the size of the
//! array job" and `JobDetail$startedAt`/`$stoppedAt` are the instants the job "transitioned from
//! the `STARTING` state to the `RUNNING` state" and "from the `RUNNING` state to a terminal
//! state", which is the window this suite reads the concurrency off.
//!
//! Sources: `smithy_query(query="doc",shape="ComputeResource",member="maxvCpus")`,
//! `smithy_query(query="doc",shape="ResourceRequirement",member="value")`,
//! `smithy_query(query="shape",shape="ArrayProperties,ArrayPropertiesDetail")` and
//! `smithy_query(query="shape",shape="JobStatus")`.
//!
//! The rows differ along what the rule generalises over: the fraction each child reserves (a
//! quarter of a vCPU and a half), the maximum the environment publishes (one, two and four
//! vCPUs), the number of children competing for it (from a handful up to a sharded array), and —
//! the CONTRAST row — a whole vCPU against a published vCPU, where the maximum really does admit
//! one child at a time, so what the fractional rows show is the fraction being counted as a
//! fraction rather than the cap being ignored. The widest row, the sharded array a fan-out
//! workload is written with, is driven beside these ones by
//! [`crate::wide_array_drains_under_its_capacity_cap`] over the harness below, so the two run at
//! the same time rather than one after the other.
//!
//! What this suite asserts is read off the jobs' OWN recorded windows once they have settled
//! rather than off how often this test polled: the widest set of children whose
//! `startedAt`/`stoppedAt` windows overlap is how many the environment held at once, and the
//! children that started only once another had stopped are the ones the maximum HELD BACK — of
//! which a row carrying more children than fit has at least its width minus that number.
//! Nothing here sleeps outside a poll loop and nothing asserts on elapsed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::fargate_job_execution_role_and_task_tags::{
    batch, ec2, element, execution_role, router, rpc, DEFAULT_ROUTE, FAILED,
    PUBLISHED_EXECUTION_POLICY, REGION, SUCCEEDED, VALID,
};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "vcpufraction";

/// The image every row's container runs: the one the suites of this crate drive a Fargate
/// placement with.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// How long the rows are given to settle, polled for the CONDITION rather than waited out.
///
/// Many times the spans the children really take — each one a job-plane transition, an Amazon ECS
/// task and that task's own container run, in as many waves as the capacity divides them into —
/// so a loaded host delays the rows instead of failing them.
const SETTLES_WITHIN: Duration = Duration::from_secs(240);

/// How long one look waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One row: what the environment publishes, what one child reserves, how many children compete
/// for it, and how many of them the maximum therefore holds at once.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    /// `ComputeResource$maxvCpus`, the maximum the environment publishes.
    pub(crate) max_vcpus: i64,
    /// The `VCPU` value each child's container reserves, as the member carries it.
    pub(crate) vcpus: &'static str,
    /// The `MEMORY` value paired with it: one of the values that `VCPU` admits.
    pub(crate) memory: &'static str,
    /// `ArrayProperties$size` — how many children the submit spawns, always more than fit.
    pub(crate) size: i32,
    /// How many children the published maximum holds at once: the maximum divided by the
    /// reservation, which is what the rule under test says.
    pub(crate) concurrent: usize,
}

const ROWS: &[Row] = &[
    Row {
        // A quarter of a vCPU, which the member's own doc lists as a supported Fargate value:
        // four of them fit the one vCPU the environment publishes.
        case: "a quarter of a vCPU each against one published vCPU",
        max_vcpus: 1,
        vcpus: "0.25",
        memory: "512",
        size: 6,
        concurrent: 4,
    },
    Row {
        // A different fraction against a different maximum, so neither the fraction nor the
        // maximum of one row is what the rule is read off.
        case: "half a vCPU each against two published vCPUs",
        max_vcpus: 2,
        vcpus: "0.5",
        memory: "1024",
        size: 6,
        concurrent: 4,
    },
    Row {
        // The CONTRAST: a whole vCPU against one published, where the maximum admits one child
        // at a time — so the rows above pass on the fraction being counted and not on the cap
        // being ignored.
        case: "a whole vCPU each against one published vCPU",
        max_vcpus: 1,
        vcpus: "1",
        memory: "2048",
        size: 3,
        concurrent: 1,
    },
];

/// One CloudWatch Logs call that must succeed.
async fn logs(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    rpc(router, "logs", "Logs_20140328", operation, body).await
}

/// The network and the execution role a row's tasks are placed with, built through Amazon EC2's
/// and IAM's own APIs — with a way off the VPC, because the fetch of the image the containers run
/// has to reach the registry that serves it.
async fn network_and_role(router: &MultiServiceRouter, prefix: &str) -> (String, String, String) {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", "10.94.0.0/16")]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.94.1.0/24"),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
        )
        .await,
        "subnetId",
    );
    let security_group = element(
        &ec2(
            router,
            "CreateSecurityGroup",
            &[
                ("GroupName", &format!("{prefix}-group")),
                ("GroupDescription", "the-group-this-suites-tasks-run-under"),
                ("VpcId", vpc.as_str()),
            ],
        )
        .await,
        "groupId",
    );
    let gateway = element(
        &ec2(router, "CreateInternetGateway", &[]).await,
        "internetGatewayId",
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[
            ("InternetGatewayId", gateway.as_str()),
            ("VpcId", vpc.as_str()),
        ],
    )
    .await;
    let table = element(
        &ec2(router, "CreateRouteTable", &[("VpcId", vpc.as_str())]).await,
        "routeTableId",
    );
    ec2(
        router,
        "AssociateRouteTable",
        &[
            ("RouteTableId", table.as_str()),
            ("SubnetId", subnet.as_str()),
        ],
    )
    .await;
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", table.as_str()),
            ("DestinationCidrBlock", DEFAULT_ROUTE),
            ("GatewayId", gateway.as_str()),
        ],
    )
    .await;
    let role = execution_role(router, &format!("{prefix}Exec"), &[PUBLISHED_EXECUTION_POLICY]).await;
    (subnet, security_group, role)
}

/// A MANAGED Fargate compute environment publishing `max_vcpus` and a queue over it, both polled
/// until they report `VALID`; answers the queue's name.
async fn queue_over_capacity(
    router: &MultiServiceRouter,
    name: &str,
    max_vcpus: i64,
    subnet: &str,
    security_group: &str,
) -> String {
    let environment = format!("{name}-ce");
    let queue = format!("{name}-queue");
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": &environment,
            "type": "MANAGED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": max_vcpus,
                "subnets": [subnet],
                "securityGroupIds": [security_group],
            },
        }),
    )
    .await;
    batch(
        router,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": &queue,
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
        }),
    )
    .await;
    let deadline = Instant::now() + SETTLES_WITHIN;
    loop {
        let environments = batch(
            router,
            "/v1/describecomputeenvironments",
            json!({"computeEnvironments": [&environment]}),
        )
        .await;
        let queues = batch(router, "/v1/describejobqueues", json!({"jobQueues": [&queue]})).await;
        if environments["computeEnvironments"][0]["status"].as_str() == Some(VALID)
            && queues["jobQueues"][0]["status"].as_str() == Some(VALID)
        {
            return queue;
        }
        assert!(
            Instant::now() < deadline,
            "setup {name}: the compute environment and the queue never both reached {VALID}, \
             last {environments} {queues}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `JobDetail`s `DescribeJobs` reports for `ids`, in the order they were asked for — ONE
/// call, so every value comes from one instant of the store.
async fn described(router: &MultiServiceRouter, ids: &[String]) -> Vec<Value> {
    let body = batch(router, "/v1/describejobs", json!({"jobs": ids})).await;
    let answered = body["jobs"].as_array().cloned().unwrap_or_default();
    ids.iter()
        .map(|id| {
            answered
                .iter()
                .find(|detail| detail["jobId"].as_str() == Some(id.as_str()))
                .cloned()
                .unwrap_or(Value::Null)
        })
        .collect()
}

/// How many of the windows `[started, stopped)` overlap at the widest point: the most children
/// the environment held AT ONCE, read off the jobs' own recorded instants.
///
/// Computed by sweeping the window boundaries, so it needs no sampling of its own: a child is
/// counted as holding from the instant it started until the instant it stopped.
fn widest_overlap(windows: &[(i64, i64)]) -> usize {
    let mut events: Vec<(i64, i64)> = Vec::with_capacity(windows.len() * 2);
    for (started, stopped) in windows {
        events.push((*started, 1));
        events.push((*stopped, -1));
    }
    // An end at the same instant as a start is counted as the end first: the capacity the ending
    // child held is what the starting one was given.
    events.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
    let mut held = 0_i64;
    let mut widest = 0_i64;
    for (_, delta) in events {
        held += delta;
        widest = widest.max(held);
    }
    usize::try_from(widest).unwrap_or_default()
}

/// Drive `rows` through the rule above on an estate of their own, naming every resource after
/// `prefix` so two drivings of it never collide.
///
/// `pub(crate)` because the widest row — the sharded array this crate's report was filed about —
/// is driven by a suite of its own beside the narrow ones
/// ([`crate::wide_array_drains_under_its_capacity_cap`]), and one reading of the rule is what
/// keeps the two from drifting into two readings of it.
pub(crate) async fn the_maximum_holds_every_reservation_that_fits(rows: &[Row], prefix: &str) {
    let router = router();
    let (subnet, security_group, role) = network_and_role(&router, prefix).await;
    let group = format!("/emulator/batch/{prefix}");
    logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;

    // Every row is submitted BEFORE any is waited on, so the spans the rows' own capacities owe
    // them run together rather than one row after another.
    let mut submitted: Vec<String> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let name = format!("{prefix}-{index}");
        let queue =
            queue_over_capacity(&router, &name, row.max_vcpus, &subnet, &security_group).await;
        let definition = format!("{name}-jd");
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": &definition,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": {
                    "image": IMAGE,
                    "command": ["sh", "-c", "echo SHARD=$AWS_BATCH_JOB_ARRAY_INDEX"],
                    "executionRoleArn": &role,
                    "networkConfiguration": {"assignPublicIp": "ENABLED"},
                    "resourceRequirements": [
                        {"type": "VCPU", "value": row.vcpus},
                        {"type": "MEMORY", "value": row.memory},
                    ],
                    "logConfiguration": {
                        "logDriver": "awslogs",
                        "options": {"awslogs-group": &group},
                    },
                },
            }),
        )
        .await;
        let answered = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("{name}-job"),
                "jobQueue": &queue,
                "jobDefinition": &definition,
                "arrayProperties": {"size": row.size},
            }),
        )
        .await;
        submitted.push(
            answered["jobId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {:?}: expected the array's jobId in {answered}", row.case)
                })
                .to_string(),
        );
    }

    for (row, parent_id) in rows.iter().zip(submitted.iter()) {
        let case = row.case;
        let child_ids: Vec<String> = (0..row.size)
            .map(|index| format!("{parent_id}:{index}"))
            .collect();

        // The array settles on what its children add up to — every child having run its program,
        // however many waves the capacity divided them into.
        let deadline = Instant::now() + SETTLES_WITHIN;
        let parent = loop {
            let detail = described(&router, std::slice::from_ref(parent_id))
                .await
                .remove(0);
            let status = detail["status"].as_str().unwrap_or_default();
            if status == SUCCEEDED || status == FAILED {
                break detail;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the array to settle inside {SETTLES_WITHIN:?}, last \
                 {detail}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            parent["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: every child's program exits zero, so the parent settles {SUCCEEDED}, \
             got {parent}"
        );
        assert_eq!(
            parent["arrayProperties"]["statusSummary"][SUCCEEDED].as_i64(),
            Some(i64::from(row.size)),
            "case {case:?}: expected all {} children counted as {SUCCEEDED}, got {parent}",
            row.size
        );

        // THE CONCURRENCY: read off the children's own recorded run windows, so what is asserted
        // is what the environment held rather than what this test happened to sample.
        let children = described(&router, &child_ids).await;
        let mut windows: Vec<(i64, i64)> = Vec::with_capacity(children.len());
        for (index, detail) in children.iter().enumerate() {
            let started = detail["startedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {case:?}: child {index} ran, so it reports startedAt, got {detail}")
            });
            let stopped = detail["stoppedAt"].as_i64().unwrap_or_else(|| {
                panic!("case {case:?}: child {index} ran, so it reports stoppedAt, got {detail}")
            });
            windows.push((started, stopped));
        }
        let widest = widest_overlap(&windows);
        assert_eq!(
            widest, row.concurrent,
            "case {case:?}: {} published vCPUs hold {} children reserving {} each at once, got \
             {widest} over the windows {windows:?}",
            row.max_vcpus, row.concurrent, row.vcpus
        );
        // More children than fit, so the maximum HELD THE REST BACK: every child past the first
        // maximum's worth of them was given its slot by a child that had already stopped, so it
        // started at or after the earliest stop — a FLOOR on how many of them waited, which holds
        // however the scheduler pipelined those admissions and which a loaded host can only make
        // larger. Together with the width the maximum held at once, asserted just above, this is
        // what says the array really drained in the waves the cap divides it into rather than
        // running as one.
        let earliest_stop = windows
            .iter()
            .map(|(_, stopped)| *stopped)
            .min()
            .unwrap_or_default();
        let held_back = windows
            .iter()
            .filter(|(started, _)| *started >= earliest_stop)
            .count();
        let must_wait = usize::try_from(row.size)
            .unwrap_or_default()
            .saturating_sub(row.concurrent);
        assert!(
            held_back >= must_wait,
            "case {case:?}: {} children of {} vCPU against a maximum of {} fit {} at a time, so \
             at least {must_wait} of them start only once another has stopped, got {held_back} \
             over the windows {windows:?}",
            row.size,
            row.vcpus,
            row.max_vcpus,
            row.concurrent
        );
    }
}

/// RULE: the published maximum bounds the SUM of the reservations as written, so a fraction of a
/// vCPU is held as that fraction — an environment holds every child whose reservations fit it,
/// and an array of fractional children drains in waves of that many.
#[tokio::test]
async fn a_fractional_reservation_fills_the_published_maximum() {
    the_maximum_holds_every_reservation_that_fits(ROWS, PREFIX).await;
}
