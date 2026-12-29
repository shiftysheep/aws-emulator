// SPDX-License-Identifier: CC0-1.0

//! What a client WATCHING a capacity-capped queue sees of the two jobs it serialises, and what
//! that costs the client's own budget.
//!
//! The RULE under test: **a compute environment whose `computeResources.maxvCpus` leaves room for
//! one of two equally sized jobs runs exactly one of them at a time — the holder is read `RUNNING`
//! on every read of a client watching it, the other is read only in `SUBMITTED`, `PENDING` or
//! `RUNNABLE` and at least once in `RUNNABLE`, where `ListJobs(jobQueue, jobStatus="RUNNABLE")`
//! lists it; and when the holder's container exits the held job is placed in its turn and runs its
//! own container, each job reporting a `logStreamName` of its own under the definition's
//! `awslogs-stream-prefix` whose stream holds exactly that container's own lines, the held job's
//! first line no earlier than the holder's last. The wall clock the holder spends holding the
//! capacity is this emulator's bounded reading of the seconds its program named, sized so that the
//! hold outlasts the window such a client samples it over AND the whole pair still reaches both
//! verdicts inside the budget that client allows a workload it submitted and polls.**
//!
//! `ComputeResource$maxvCpus` is "the maximum number of vCPUs that a compute environment can
//! support" and `ResourceRequirement$value` for `VCPU` is "the number of vCPUs reserved for the
//! container", so the maximum is a concurrency bound; `JobStatus$RUNNABLE` is where "the job is
//! ready to be scheduled to a host"; `AttemptContainerDetail$logStreamName` is "the name of the
//! CloudWatch Logs log stream that's associated with the container". The seconds a program's own
//! `sleep` names are the caller's words, so the span one of them spends here is the Amazon ECS
//! crate's reading of them (`state::wait_ceiling`) — the container of a Batch job placed on
//! Fargate capacity is a container of that service's task.
//!
//! The rows differ along what the rule generalises over: the published maximum and the vCPUs each
//! job reserves against it, and the seconds each program names — one pair far past the span one
//! wait may spend, where the bound decides, and one in the tens of seconds, where the ordered
//! reading of those seconds does.
//!
//! Nothing here waits a fixed stretch or asserts on elapsed time: every wait looks again for the
//! CONDITION it is about under one generous deadline, and what is asserted about order is the
//! instants the SERVICE reports.
//!
//! Sources: `smithy_query(query="shape",shape="ComputeResource,ResourceRequirement,JobStatus")`,
//! `smithy_query(query="doc",shape="JobStatus")` for `RUNNABLE`,
//! `smithy_query(query="operation",operation="ListJobs")` for the `jobQueue`/`jobStatus`
//! projection and `smithy_query(query="shape",shape="AttemptContainerDetail")` for the stream.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::wait_ceiling;

use crate::compute_environment_state_and_job_dependencies::{network, Network};
use crate::fargate_job_execution_role_and_task_tags::{
    batch, execution_role, router, rpc, DEADLINE, POLL_INTERVAL, PUBLISHED_EXECUTION_POLICY,
    SUCCEEDED, VALID,
};

/// The `JobStatus` members read below, spelled out rather than imported so a wrong constant in
/// the implementation cannot make this suite pass. Source:
/// `smithy_query(query="shape",shape="JobStatus")`.
const SUBMITTED: &str = "SUBMITTED";
const PENDING: &str = "PENDING";
const RUNNABLE: &str = "RUNNABLE";
const RUNNING: &str = "RUNNING";
const FAILED: &str = "FAILED";

/// The statuses a job that is WAITING for capacity may be read in: the ones before a placement.
const BEFORE_A_PLACEMENT: [&str; 3] = [SUBMITTED, PENDING, RUNNABLE];

/// The log group this suite's job definitions deliver their containers' output to, created
/// through CloudWatch Logs' own API the way the caller of a Batch job creates one.
const LOG_GROUP: &str = "/capacity-cap/jobs";

/// The image every container below runs, served by the public gallery.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2";

/// The program both jobs of a row run: it writes a line, waits for the seconds its environment
/// hands it, and writes another — so what each container wrote, and when, is readable in its own
/// log stream.
const PROGRAM: &str = "echo BEGIN=$MARKER; sleep $HOLD; echo DONE=$MARKER";

/// One row: the capacity published, what each job reserves against it, and the seconds each
/// program names.
struct Row {
    case: &'static str,
    /// `ComputeResource$maxvCpus`.
    max_vcpus: i32,
    /// `ResourceRequirement$value` for `VCPU` and for `MEMORY`, as the members take them.
    vcpus: &'static str,
    memory: &'static str,
    /// The seconds the HOLDER's program names, and the seconds the held job's names.
    holder_names: &'static str,
    held_names: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // One vCPU published and one reserved by each job: the cap admits exactly one of them, and
        // the holder's program names far more seconds than one wait may spend here, so the bound
        // on one wait is what decides the hold.
        case: "one vCPU published, each job reserving it, a program naming minutes",
        max_vcpus: 1,
        vcpus: "1",
        memory: "2048",
        holder_names: "150",
        held_names: "1",
    },
    Row {
        // A bigger reservation against a bigger maximum, and a wait in the tens of seconds, where
        // the ordered reading of the seconds named decides rather than the bound.
        case: "two vCPUs published, each job reserving both, a program naming forty-five seconds",
        max_vcpus: 2,
        vcpus: "2",
        memory: "4096",
        holder_names: "45",
        held_names: "2",
    },
];

/// What one row's estate holds: the queue its two jobs are submitted to, the job definition they
/// run, and the ids the submits minted.
struct Estate {
    queue: String,
    definition: String,
    holder: String,
    held: String,
}

/// Create the compute environment `<prefix>-ce` capped at `max_vcpus` and the queue over it, and
/// answer the queue's name once both report `VALID`.
async fn capped_estate(
    router: &smithy_server_runtime::MultiServiceRouter,
    prefix: &str,
    network: &Network,
    max_vcpus: i32,
) -> String {
    let environment = format!("{prefix}-ce");
    let queue = format!("{prefix}-queue");
    batch(
        router,
        "/v1/createcomputeenvironment",
        json!({
            "computeEnvironmentName": &environment,
            "type": "MANAGED",
            "state": "ENABLED",
            "computeResources": {
                "type": "FARGATE",
                "maxvCpus": max_vcpus,
                "subnets": [&network.subnet],
                "securityGroupIds": [&network.security_group],
            },
        }),
    )
    .await;
    batch(
        router,
        "/v1/createjobqueue",
        json!({
            "jobQueueName": &queue,
            "state": "ENABLED",
            "priority": 1,
            "computeEnvironmentOrder": [{"order": 1, "computeEnvironment": &environment}],
        }),
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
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
            "setup {prefix}: the estate never reached {VALID}, last {environments} {queues}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Register the job definition `name`: one container reserving `vcpus`/`memory`, running
/// [`PROGRAM`] and delivering its output to [`LOG_GROUP`] under the stream prefix `prefix`.
async fn register(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    role: &str,
    prefix: &str,
    vcpus: &str,
    memory: &str,
) {
    batch(
        router,
        "/v1/registerjobdefinition",
        json!({
            "jobDefinitionName": name,
            "type": "container",
            "platformCapabilities": ["FARGATE"],
            "containerProperties": {
                "image": IMAGE,
                "command": ["sh", "-c", PROGRAM],
                "executionRoleArn": role,
                "networkConfiguration": {"assignPublicIp": "ENABLED"},
                "resourceRequirements": [
                    {"type": "VCPU", "value": vcpus},
                    {"type": "MEMORY", "value": memory},
                ],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-stream-prefix": prefix,
                    },
                },
            },
        }),
    )
    .await;
}

/// Submit one job of `estate`'s definition, handing its container `marker` and `hold` through
/// `containerOverrides.environment`; answers the id the service minted.
async fn submit(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    queue: &str,
    definition: &str,
    marker: &str,
    hold: &str,
) -> String {
    let answered = batch(
        router,
        "/v1/submitjob",
        json!({
            "jobName": name,
            "jobQueue": queue,
            "jobDefinition": definition,
            "containerOverrides": {
                "environment": [
                    {"name": "MARKER", "value": marker},
                    {"name": "HOLD", "value": hold},
                ],
            },
        }),
    )
    .await;
    answered["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name}: expected a jobId in {answered}"))
        .to_string()
}

/// The `JobDetail` of one job.
async fn detail_of(router: &smithy_server_runtime::MultiServiceRouter, job_id: &str) -> Value {
    let body = batch(router, "/v1/describejobs", json!({"jobs": [job_id]})).await;
    body["jobs"][0].clone()
}

/// Whether `ListJobs(jobQueue, jobStatus="RUNNABLE")` lists `job_id`.
async fn listed_runnable(
    router: &smithy_server_runtime::MultiServiceRouter,
    queue: &str,
    job_id: &str,
) -> bool {
    let listed = batch(
        router,
        "/v1/listjobs",
        json!({"jobQueue": queue, "jobStatus": RUNNABLE}),
    )
    .await;
    listed["jobSummaryList"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|summary| summary["jobId"].as_str() == Some(job_id))
}

/// Whether a detail reports one of the two terminal `JobStatus` values.
fn is_terminal(detail: &Value) -> bool {
    matches!(detail["status"].as_str(), Some(SUCCEEDED) | Some(FAILED))
}

/// Look again until `job_id` is terminal, and answer that detail.
async fn until_terminal(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    job_id: &str,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let detail = detail_of(router, job_id).await;
        if is_terminal(&detail) {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job never reached a terminal status, last {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The (timestamp, message) pairs CloudWatch Logs holds in `stream`, oldest first.
async fn delivered(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    stream: &str,
) -> Vec<(i64, String)> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answered = rpc(
            router,
            "logs",
            "Logs_20140328",
            "GetLogEvents",
            json!({
                "logGroupName": LOG_GROUP,
                "logStreamName": stream,
                "startFromHead": true,
            }),
        )
        .await;
        let events: Vec<(i64, String)> = answered["events"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|event| {
                Some((
                    event["timestamp"].as_i64()?,
                    event["message"].as_str()?.to_string(),
                ))
            })
            .collect();
        // A container that has exited has written everything it was going to; both of this
        // program's lines are therefore owed, so the read is taken again until they are there.
        if events.len() >= 2 {
            return events;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the stream {stream:?} to hold both of its container's \
             lines, got {events:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the published maximum serialises the two jobs — the holder is `RUNNING` on every read
/// while the held job waits unplaced and listed as `RUNNABLE` — and each of them then reports its
/// own log stream, holding exactly its own container's lines, the held job's first line no
/// earlier than the holder's last.
#[tokio::test]
async fn a_capacity_cap_serialises_two_jobs_a_client_is_watching() {
    let router = router();
    let network = network(&router, "capacity-cap").await;
    let role = execution_role(&router, "CapacityCapExec", &[PUBLISHED_EXECUTION_POLICY]).await;
    // The group the containers deliver to is the CALLER's, created through CloudWatch Logs' own
    // API: the policy AWS publishes for a task execution role does not grant creating one.
    rpc(
        &router,
        "logs",
        "Logs_20140328",
        "CreateLogGroup",
        json!({"logGroupName": LOG_GROUP}),
    )
    .await;

    // Every row's estate is stood up and its HOLDER submitted before any of them is waited on, so
    // the rows are observed as they happen rather than one after another.
    let mut estates: Vec<Estate> = Vec::with_capacity(ROWS.len());
    for (index, row) in ROWS.iter().enumerate() {
        let prefix = format!("capacity-cap-{index}");
        let queue = capped_estate(&router, &prefix, &network, row.max_vcpus).await;
        let definition = format!("{prefix}-jd");
        register(
            &router,
            &definition,
            &role,
            &prefix,
            row.vcpus,
            row.memory,
        )
        .await;
        let holder = submit(
            &router,
            &format!("{prefix}-holder"),
            &queue,
            &definition,
            "FIRST",
            row.holder_names,
        )
        .await;
        estates.push(Estate {
            queue,
            definition,
            holder,
            held: String::new(),
        });
    }

    // Each row's holder has to be on the capacity before the job that is held by it arrives —
    // which is the shape a client that submits, waits and then submits again produces.
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut all_running = true;
        for (row, estate) in ROWS.iter().zip(&estates) {
            let detail = detail_of(&router, &estate.holder).await;
            assert!(
                !is_terminal(&detail),
                "case {:?}: the holder must still be holding the capacity when the held job \
                 arrives, got {detail}",
                row.case
            );
            if detail["status"].as_str() != Some(RUNNING) {
                all_running = false;
            }
        }
        if all_running {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "setup: every holder must be read {RUNNING} before the held jobs are submitted"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    for (index, (row, estate)) in ROWS.iter().zip(estates.iter_mut()).enumerate() {
        estate.held = submit(
            &router,
            &format!("capacity-cap-{index}-held"),
            &estate.queue,
            &estate.definition,
            "SECOND",
            row.held_names,
        )
        .await;
    }

    // The WINDOW: read both jobs of every row again and again for as long as any holder is still
    // running. The window ends on the holders' own progress — nothing here waits a fixed stretch —
    // and every read of a held job while its holder is running is asserted.
    let mut saw_runnable = vec![false; ROWS.len()];
    let mut saw_listed = vec![false; ROWS.len()];
    let mut reads = vec![0_usize; ROWS.len()];
    let deadline = Instant::now() + DEADLINE;
    loop {
        let mut a_holder_is_running = false;
        for (index, (row, estate)) in ROWS.iter().zip(&estates).enumerate() {
            let case = row.case;
            let holder = detail_of(&router, &estate.holder).await;
            if holder["status"].as_str() != Some(RUNNING) {
                continue;
            }
            a_holder_is_running = true;
            let held = detail_of(&router, &estate.held).await;
            let status = held["status"].as_str().unwrap_or_default().to_string();
            assert!(
                BEFORE_A_PLACEMENT.contains(&status.as_str()),
                "case {case:?}: while the holder is {RUNNING} the held job is read only in \
                 {BEFORE_A_PLACEMENT:?}, got {status:?} in {held}"
            );
            assert!(
                held["attempts"].as_array().is_none_or(Vec::is_empty),
                "case {case:?}: nothing has placed the held job while the holder runs, got {held}"
            );
            reads[index] += 1;
            if status == RUNNABLE {
                saw_runnable[index] = true;
                if listed_runnable(&router, &estate.queue, &estate.held).await {
                    saw_listed[index] = true;
                }
            }
        }
        if !a_holder_is_running {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the holders never finished holding their capacity; reads {reads:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        assert!(
            reads[index] > 1,
            "case {case:?}: the held job must be readable more than once while the holder runs, \
             got {} read(s)",
            reads[index]
        );
        assert!(
            saw_runnable[index],
            "case {case:?}: the held job must be read {RUNNABLE} — ready but not placeable for \
             want of capacity — at least once, over {} read(s)",
            reads[index]
        );
        assert!(
            saw_listed[index],
            "case {case:?}: ListJobs(jobQueue, jobStatus={RUNNABLE:?}) must list the held job \
             while it waits there"
        );
    }

    // Both jobs of every row then settle on what their own containers did, each in a stream of
    // its own.
    for (row, estate) in ROWS.iter().zip(&estates) {
        let case = row.case;
        let holder = until_terminal(&router, case, &estate.holder).await;
        assert_eq!(
            holder["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: the holder's container exited zero, so its job is {SUCCEEDED}, got \
             {holder}"
        );
        assert_eq!(
            holder["container"]["exitCode"].as_i64(),
            Some(0),
            "case {case:?}: expected the exit status its container ended with, got {holder}"
        );
        let held = until_terminal(&router, case, &estate.held).await;
        assert_eq!(
            held["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: the held job is placed in its turn and runs its own container, got \
             {held}"
        );
        assert_eq!(
            held["container"]["exitCode"].as_i64(),
            Some(0),
            "case {case:?}: expected the exit status the held job's container ended with, got \
             {held}"
        );

        // The held job ran AFTER the holder, not beside it: one vCPU cannot have run both.
        let holder_stopped = holder["stoppedAt"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: expected the instant the holder stopped, got {holder}")
        });
        let held_started = held["startedAt"].as_i64().unwrap_or_else(|| {
            panic!("case {case:?}: expected the instant the held job started, got {held}")
        });
        assert!(
            held_started >= holder_stopped,
            "case {case:?}: the held job started at or after the holder stopped, got \
             {held_started} against {holder_stopped}"
        );

        // Each job's own stream, under the definition's own prefix.
        let prefix = estate
            .definition
            .strip_suffix("-jd")
            .unwrap_or(&estate.definition)
            .to_string();
        let mut streams: Vec<String> = Vec::with_capacity(2);
        for (which, detail) in [("the holder", &holder), ("the held job", &held)] {
            let stream = detail["container"]["logStreamName"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {which} must report its log stream, got {detail}")
                })
                .to_string();
            assert!(
                stream.starts_with(&format!("{prefix}/")),
                "case {case:?}: {which}'s stream is under the definition's stream prefix \
                 {prefix:?}, got {stream:?}"
            );
            assert_eq!(
                detail["attempts"][0]["container"]["logStreamName"].as_str(),
                Some(stream.as_str()),
                "case {case:?}: {which}'s attempt names the same stream, got {detail}"
            );
            streams.push(stream);
        }
        assert_ne!(
            streams[0], streams[1],
            "case {case:?}: each job's placement has a stream of its own, got {streams:?}"
        );

        let holder_lines = delivered(&router, case, &streams[0]).await;
        let held_lines = delivered(&router, case, &streams[1]).await;
        assert_eq!(
            holder_lines
                .iter()
                .map(|(_, message)| message.as_str())
                .collect::<Vec<_>>(),
            vec!["BEGIN=FIRST", "DONE=FIRST"],
            "case {case:?}: the holder's stream holds exactly its own container's lines, got \
             {holder_lines:?}"
        );
        assert_eq!(
            held_lines
                .iter()
                .map(|(_, message)| message.as_str())
                .collect::<Vec<_>>(),
            vec!["BEGIN=SECOND", "DONE=SECOND"],
            "case {case:?}: the held job's stream holds exactly its own container's lines, got \
             {held_lines:?}"
        );
        let holder_last = holder_lines
            .last()
            .map(|(at, _)| *at)
            .unwrap_or_else(|| panic!("case {case:?}: the holder wrote lines"));
        let held_first = held_lines
            .first()
            .map(|(at, _)| *at)
            .unwrap_or_else(|| panic!("case {case:?}: the held job wrote lines"));
        assert!(
            held_first >= holder_last,
            "case {case:?}: the held container's first line is no earlier than the holder's \
             last, got {held_first} against {holder_last}"
        );
    }
}

/// The budget a client allows the workload it SUBMITTED and then polls, within which it has to
/// reach every verdict of that workload.
///
/// A MINUTE, which is the order of such a client's patience — the same minute the Amazon ECS
/// crate's own chain suite holds a submitted chain to — and what this suite's arithmetic is about:
/// the hold is wall clock paid out of it, so a hold of a whole budget leaves the work serialised
/// behind it ungraded however correct each step of it is.
///
/// It states the CLIENT's patience, so it is never widened to fit a span this emulator chose: the
/// spans are held UNDER it instead. What the widest workload the rows sweep costs is a sum of those
/// spans rather than of anything a client chooses — the hold a long-running program buys, plus the
/// moves the job plane owes each job and the estate either side of them, four and six of
/// `state::JOB_PHASE_MILLIS` apiece ([`job_control_plane`], [`estate_control_plane`]) — and at the
/// second that span carries, three jobs serialised behind a holder cost under this budget between
/// them. The ceiling that leaves on the span is asserted beside those sums
/// ([`crate::capacity_hold_outlasts_a_polling_clients_discovery`]), so a span raised past it fails
/// this crate's own tests rather than a release pipeline's.
pub(crate) const POLLING_CLIENT_BUDGET: Duration = Duration::from_secs(60);

/// The window the client of THIS rule samples the hold over before it judges it: half a dozen
/// reads a few seconds apart and a call of its own after them, because one read cannot tell a hold
/// from a coincidence. The hold has to outlast it, or the capacity reads as free while the client
/// is still watching it held.
///
/// Wider than the FLOOR under the same reading (the Amazon ECS crate's `wait_floor`, one span of a
/// standalone task's work, which is the window of a client reading a hold about once a second):
/// the two are different clients of one reading, and it is this one — the twenty-odd seconds that
/// crate's `WAIT_DIVISOR` is chosen against — that a capacity-capped pair is watched by.
pub(crate) const WATCHED_HOLD_WINDOW: Duration = Duration::from_secs(20);

/// What ONE job costs this emulator's clock beside the wait its program names: the moves the job
/// plane owes it — out of `SUBMITTED`, the placement, the start of its container and the end that
/// follows it — one [`state::JOB_PHASE_MILLIS`] apiece.
pub(crate) fn job_control_plane() -> Duration {
    Duration::from_millis(u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500) * 4)
}

/// What the ESTATE of such a workload costs beside its jobs: the compute environment and the queue
/// coming to rest, and the moves their teardown owes.
pub(crate) fn estate_control_plane() -> Duration {
    Duration::from_millis(u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500) * 6)
}

/// RULE, as the arithmetic the rows above rest on: the span one named wait spends outlasts the
/// window this client samples the hold over, and the whole serialised pair — the estate, the
/// two jobs' moves and both of their runs — still fits inside the budget a polling client allows
/// the workload it submitted.
///
/// A pure function of the seconds a program names, so it is asserted directly rather than waited
/// out; swept across the band such programs are written in and across the number of jobs one cap
/// serialises.
#[test]
fn a_capacity_capped_workload_reaches_every_verdict_inside_a_polling_clients_budget() {
    for seconds in [45_u64, 60, 90, 150, 300, 3_600] {
        let named = Duration::from_secs(seconds);
        let hold = wait_ceiling(named);
        assert!(
            hold <= named,
            "case a program naming {named:?}: a wait may never spend more than it named, got \
             {hold:?}"
        );
        // Two jobs serialised by the cap: the holder's hold, both jobs' moves, both runs and the
        // estate either side of them.
        for behind in [1_u32, 2, 3] {
            let whole = hold
                .saturating_add(job_control_plane().saturating_mul(1 + behind))
                .saturating_add(wait_ceiling(Duration::from_secs(1)).saturating_mul(behind))
                .saturating_add(estate_control_plane());
            assert!(
                whole <= POLLING_CLIENT_BUDGET,
                "case a program naming {named:?} with {behind} job(s) serialised behind it: the \
                 whole workload must reach its last verdict inside {POLLING_CLIENT_BUDGET:?}, got \
                 {whole:?} ({hold:?} of hold)"
            );
        }
    }

    // And the hold a program naming minutes buys still outlasts the window a watching client
    // samples it over, so the serialisation is observable rather than merely true.
    for seconds in [120_u64, 150, 600, 3_600] {
        let named = Duration::from_secs(seconds);
        let hold = wait_ceiling(named);
        assert!(
            hold > WATCHED_HOLD_WINDOW,
            "case a program naming {named:?}: the hold must outlast the {WATCHED_HOLD_WINDOW:?} a \
             watching client samples it over, got {hold:?}"
        );
    }
}
