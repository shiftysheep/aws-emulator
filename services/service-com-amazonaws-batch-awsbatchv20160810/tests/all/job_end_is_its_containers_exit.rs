// SPDX-License-Identifier: CC0-1.0

//! What ENDS a placed job, and what that costs the client of an array a capacity cap divides
//! into waves — driven end to end over the wire against the services that own the facts: Batch,
//! Amazon ECS, Amazon EC2, CloudWatch Logs and IAM on one engine.
//!
//! The RULE under test: **a placed job's end is its CONTAINER's EXIT. `ContainerDetail$exitCode`
//! is "the exit code returned upon completion" and the job's terminal `JobStatus` is the one that
//! code decides, so the job settles on the status its container exited with as soon as the task
//! running it reports one — it never waits out what the compute plane then does with that task.
//! Its reported run window (`JobDetail$startedAt` to `$stoppedAt`) is therefore one span of the
//! job plane's own clock for a program that exits as soon as it is started, and the span its own
//! declared work takes for a program that waits. Because the vCPUs a job reserves are given back
//! where the job ENDS (`ComputeResource$maxvCpus` bounds the sum of those reservations), that is
//! also what one WAVE of a capacity-capped array costs: a client that submits a wide array and
//! polls the parent pays one such window, plus the task's own start, per wave.**
//!
//! Sources: `smithy_query(query="doc",shape="ContainerDetail",member="exitCode")`,
//! `smithy_query(query="doc",shape="JobDetail",member="startedAt")` and `member="stoppedAt"`
//! ("when the job transitioned from the `STARTING` state to the `RUNNING` state" / "from the
//! `RUNNING` state to a terminal state"), `smithy_query(query="shape",shape="JobStatus")`,
//! `smithy_query(query="doc",shape="ComputeResource",member="maxvCpus")` and
//! `smithy_query(query="doc",shape="ResourceRequirement",member="value")` for the Fargate
//! `VCPU`/`MEMORY` pairs the rows reserve.
//!
//! The rows differ along what the rule generalises over: how many children the array carries, what
//! each of them reserves against the maximum its environment publishes (so one row's children all
//! fit at once, one divides into two waves and one into three), and — the CONTRAST row — a program
//! that declares a WAIT of its own, where the window follows that work rather than the job plane's
//! own span, which is what shows the rows above settle on the container's exit rather than on a
//! fixed span.
//!
//! Everything asserted is read off the instants the JOBS recorded once they had settled, never off
//! how long this test took or how often it polled: nothing here asserts on elapsed time, nothing
//! sleeps outside a poll loop and nothing is written to disk.
//!
//! What a child RUNS and what it leaves behind is other suites'
//! ([`crate::array_child_index_drives_its_own_run`],
//! [`crate::wide_array_fans_out_to_what_its_children_reserve`]); how many children a maximum holds
//! at once is [`crate::fractional_vcpu_reservations_fill_the_published_maximum`]'s. What this suite
//! adds is what the END of a child costs the wave behind it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_batch_awsbatchv20160810::state;
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    wait_ceiling, CONTAINER_WORK_SPAN,
};

use crate::fargate_job_execution_role_and_task_tags::{
    batch, ec2, element, execution_role, router, rpc, DEFAULT_ROUTE, FAILED,
    PUBLISHED_EXECUTION_POLICY, REGION, SUCCEEDED, VALID,
};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "containerexit";

/// The image every row's container runs: a repository of the Amazon ECR Public gallery, so the
/// fetch is answered by the registry that holds it.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// How long the rows are given to settle, polled for the CONDITION rather than waited out: many
/// times the spans the job plane and the Amazon ECS tasks behind it really take, so a loaded host
/// delays a row instead of breaking it.
const SETTLES_WITHIN: Duration = Duration::from_secs(240);

/// How long one look waits before the next.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The seconds the CONTRAST row's program names in the wait it declares.
const DECLARED_WAIT_SECONDS: u64 = 5;

/// One row: what the environment publishes, what one child reserves, how many children compete
/// for it, how many of them that maximum holds at once, and what their program does.
struct Row {
    case: &'static str,
    /// `ComputeResource$maxvCpus`, the maximum the environment publishes.
    max_vcpus: i64,
    /// The `VCPU` value each child's container reserves, as the member carries it.
    vcpus: &'static str,
    /// The `MEMORY` value paired with it, one of the values that `VCPU` admits.
    memory: &'static str,
    /// `ArrayProperties$size` — how many children the submit spawns.
    size: i32,
    /// How many of them the published maximum holds at once: the maximum over the reservation.
    concurrent: usize,
    /// Whether the program declares a WAIT of its own rather than exiting as soon as it starts.
    waits: bool,
}

const ROWS: &[Row] = &[
    Row {
        // Every child fits at once, so there is no wave to hand over: the window is the job
        // plane's own span and nothing else.
        case: "four quarter-vCPU children that all fit the published vCPU",
        max_vcpus: 1,
        vcpus: "0.25",
        memory: "512",
        size: 4,
        concurrent: 4,
        waits: false,
    },
    Row {
        // Two at a time, so the array is two waves and one handover.
        case: "four half-vCPU children against one published vCPU",
        max_vcpus: 1,
        vcpus: "0.5",
        memory: "1024",
        size: 4,
        concurrent: 2,
        waits: false,
    },
    Row {
        // Two at a time of a wider array, so three waves and two handovers: the shape a sharded
        // workload takes, where every span charged to a child's end is charged again to each wave
        // behind it.
        case: "six whole-vCPU children against two published vCPUs",
        max_vcpus: 2,
        vcpus: "1",
        memory: "2048",
        size: 6,
        concurrent: 2,
        waits: false,
    },
    Row {
        // The CONTRAST: a program that declares a wait of its own, which is work the container
        // really does — so the window follows that work rather than the span the rows above take.
        case: "two children whose program declares a wait of its own",
        max_vcpus: 2,
        vcpus: "1",
        memory: "2048",
        size: 2,
        concurrent: 2,
        waits: true,
    },
];

/// The program a row's children run: one that exits as soon as it has written its line, or one
/// that declares a wait of [`DECLARED_WAIT_SECONDS`] before it.
fn program(row: &Row) -> String {
    if row.waits {
        format!("sleep {DECLARED_WAIT_SECONDS}; echo SHARD=$AWS_BATCH_JOB_ARRAY_INDEX")
    } else {
        String::from("echo SHARD=$AWS_BATCH_JOB_ARRAY_INDEX")
    }
}

/// One CloudWatch Logs call that must succeed.
async fn logs(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    rpc(router, "logs", "Logs_20140328", operation, body).await
}

/// The network a row's tasks are placed in and the execution role they are launched with, built
/// through Amazon EC2's and IAM's own APIs — with a way off the VPC, because the fetch of the
/// image the containers run has to reach the registry that serves it.
async fn network_and_role(router: &MultiServiceRouter) -> (String, String, String) {
    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", "10.96.0.0/16")]).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", vpc.as_str()),
                ("CidrBlock", "10.96.1.0/24"),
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
                ("GroupName", &format!("{PREFIX}-group")),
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
    let role = execution_role(
        router,
        &format!("{PREFIX}Exec"),
        &[PUBLISHED_EXECUTION_POLICY],
    )
    .await;
    (subnet, security_group, role)
}

/// A MANAGED Fargate compute environment publishing `max_vcpus` and a queue over it, polled until
/// both report `VALID`; answers the queue's name.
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
            "setup {name}: the compute environment and the queue never both reached {VALID}, last \
             {environments} {queues}"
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

/// One instant of `detail`, in the epoch milliseconds the job reports it as.
fn instant(case: &str, detail: &Value, member: &str) -> i64 {
    detail[member].as_i64().unwrap_or_else(|| {
        panic!("case {case:?}: a job whose container ran reports {member}, got {detail}")
    })
}

/// RULE: a placed job settles on the status its container EXITED with as soon as the task reports
/// one, so its run window is the job plane's own span for a program that exits at once and its own
/// declared work for one that waits — and an array a capacity cap divides into waves costs one
/// such window per wave rather than the span the compute plane keeps a finished task running for.
#[tokio::test]
async fn a_placed_jobs_end_is_its_containers_exit() {
    let router = router();
    let (subnet, security_group, role) = network_and_role(&router).await;
    let group = format!("/emulator/batch/{PREFIX}");
    logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;

    // Every row is submitted BEFORE any is waited on, so the spans the rows' own capacities owe
    // them run together rather than one row after another.
    let mut submitted: Vec<String> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let name = format!("{PREFIX}-{index}");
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
                    "command": ["sh", "-c", program(row)],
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

    // The span this service's clock gives one of its own transitions, and the span the service
    // that runs the container keeps a standalone task whose container has exited running for —
    // read off the two implementations rather than restated, because what the rule says is how
    // the job's window relates to them.
    let job_span = state::JOB_PHASE_MILLIS;
    let task_work_span = i64::try_from(CONTAINER_WORK_SPAN.as_millis()).unwrap_or(3_000);
    assert!(
        task_work_span > job_span,
        "the rule is only observable while the compute plane keeps a finished task running for \
         longer than one span of the job plane's clock, got {task_work_span} ms against \
         {job_span} ms"
    );

    for (row, parent_id) in ROWS.iter().zip(submitted.iter()) {
        let case = row.case;
        let child_ids: Vec<String> = (0..row.size)
            .map(|index| format!("{parent_id}:{index}"))
            .collect();

        // The array settles on what its children add up to, however many waves its capacity
        // divided them into.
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

        // EACH CHILD's own window, read off the instants it recorded.
        let children = described(&router, &child_ids).await;
        let mut windows: Vec<(i64, i64)> = Vec::with_capacity(children.len());
        for (index, detail) in children.iter().enumerate() {
            let child = format!("{case}: child {index}");
            assert_eq!(
                detail["container"]["exitCode"].as_i64(),
                Some(0),
                "case {child}: expected the status its program exited with, got {detail}"
            );
            let started = instant(&child, detail, "startedAt");
            let stopped = instant(&child, detail, "stoppedAt");
            let window = stopped - started;
            // The transient status is never zero-width: a client polling the job reads it
            // RUNNING for at least one span of the job plane's clock.
            assert!(
                window >= job_span,
                "case {child}: expected a run window of at least the {job_span} ms span this \
                 service gives one transition, got {window} ms between {started} and {stopped}"
            );
            if row.waits {
                // The CONTRAST: the container really did the work its program declared, so the
                // window is at least what this emulator spends on that wait.
                let spends = i64::try_from(
                    wait_ceiling(Duration::from_secs(DECLARED_WAIT_SECONDS)).as_millis(),
                )
                .unwrap_or(i64::MAX);
                assert!(
                    window >= spends,
                    "case {child}: a program that declares a wait is running while that work is \
                     done, which is {spends} ms of this emulator's clock, got {window} ms"
                );
            } else {
                // The RULE: the job ended where its container exited, so it never waited out the
                // span the compute plane keeps that task running for afterwards.
                assert!(
                    window < task_work_span,
                    "case {child}: a container that exits as soon as it is started ends the job \
                     there, so the window must be under the {task_work_span} ms the compute \
                     plane keeps a finished task running for, got {window} ms"
                );
            }
            windows.push((started, stopped));
        }

        // AND WHAT THAT COSTS THE WAVES: an array with more children than its maximum holds really
        // did hand over, and the whole drain cost one window plus one task start per wave rather
        // than the span the compute plane keeps each finished task running for.
        let waves = row.size as usize / row.concurrent;
        let earliest_start = windows.iter().map(|(start, _)| *start).min().unwrap_or(0);
        let earliest_stop = windows.iter().map(|(_, stop)| *stop).min().unwrap_or(0);
        let latest_stop = windows.iter().map(|(_, stop)| *stop).max().unwrap_or(0);
        if waves > 1 {
            assert!(
                windows.iter().any(|(start, _)| *start >= earliest_stop),
                "case {case:?}: more children than the maximum holds, so one of them starts only \
                 once another has stopped, got the windows {windows:?}"
            );
        }
        if !row.waits {
            let drained = latest_stop - earliest_start;
            let budget = task_work_span * i64::try_from(waves).unwrap_or(1);
            assert!(
                drained < budget,
                "case {case:?}: {waves} waves of children whose containers exit at once must drain \
                 in less than the {budget} ms a span of the compute plane's own per wave would \
                 cost, got {drained} ms over the windows {windows:?}"
            );
        }
    }
}
