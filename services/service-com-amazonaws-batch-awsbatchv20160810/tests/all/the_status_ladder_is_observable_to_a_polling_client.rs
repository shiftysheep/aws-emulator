// SPDX-License-Identifier: CC0-1.0

//! What a client POLLING `DescribeJobs` on its own cadence sees of a job's life, driven end to
//! end against the services that own the facts.
//!
//! The RULE under test: **the statuses a submitted job passes through before it is terminal are
//! states the service holds it in for a span of its own — the scheduler's placement of the job
//! onto capacity is work the SERVICE does and not the container program's, and a job that ran
//! holds the capacity it was admitted on until it stops — so a client that polls `DescribeJobs`
//! at an ordinary cadence observes the job queued or running before it reads a terminal status,
//! and observes WHICH of the jobs waiting on a full compute environment is given a slot (the one
//! on the higher-priority queue, whichever of their placements the clock owes first), however
//! briefly the programs those containers run take; and the job that got there reports the run it
//! made: the instants it started and stopped, the task its attempt was placed as, the stream
//! that task's container wrote to and the status that program exited with.**
//!
//! `JobStatus` is SUBMITTED, PENDING, RUNNABLE, STARTING, RUNNING, SUCCEEDED, FAILED;
//! `JobStatus$RUNNABLE` is where "the job is ready to be scheduled to a host", `$STARTING` where
//! "these jobs have been scheduled to a host and the relevant container initiation operations
//! are underway" and `$RUNNING` where the container runs, and `JobDetail$status` points a client
//! whose job "doesn't progress to STARTING" at "Jobs stuck in RUNNABLE status" — a reading only a
//! client that can OBSERVE those statuses can take. `JobDetail$startedAt` is "when the job
//! transitioned from the `STARTING` state to the `RUNNING` state" and `$stoppedAt` "when the job
//! transitioned from the `RUNNING` state to a terminal state"; `ContainerDetail$taskArn` is the
//! task "associated with the container job" and "each container attempt receives a task ARN when
//! they reach the `STARTING` status", `ContainerDetail$logStreamName` is the stream its output
//! goes to ("each container attempt receives a log stream name when they reach the `RUNNING`
//! status"), `$exitCode` is "the exit code returned upon completion" and `JobDetail$attempts` is
//! "a list of job attempts that are associated with this job".
//!
//! The rows differ along what the rule generalises over: HOW OFTEN the client looks again — a
//! second, two seconds and three seconds apart, the band an ordinary waiter polls a job in — the
//! program the container runs (one that exits at once with no work at all, one that writes a
//! line and ends), and, for the slot the queues contend for, WHEN it frees relative to the
//! waiting jobs' own placements, so no row's verdict comes from one cadence, from a program that
//! occupies time of its own, or from the order the clock happens to owe two placements in.
//!
//! Nothing here asserts on elapsed time: each row looks again for the CONDITION (the job being
//! terminal) under a generous deadline, and what is asserted is the sequence of statuses those
//! looks READ and the members the settled job reports.
//!
//! Sources: `smithy_query(query="shape",shape="JobStatus")`,
//! `smithy_query(query="shape",shape="JobDetail")`,
//! `smithy_query(query="shape",shape="ContainerDetail")`,
//! `smithy_query(query="shape",shape="AttemptDetail,AttemptContainerDetail")`,
//! `smithy_query(query="doc",shape="CreateJobQueue",member="priority")` and
//! `smithy_query(query="doc",shape="ComputeResource",member="maxvCpus")` for the second rule
//! below.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::fargate_job_execution_role_and_task_tags::{batch, DEADLINE, FAILED, SUCCEEDED};
use crate::job_lifecycle::{describe_job, until_status, Batch};
use crate::sequential_array_children_run_in_index_order::{container, fixture, logs};

/// Every name this suite creates begins with this, so nothing of it collides with another
/// suite's resources in the one test binary.
const PREFIX: &str = "ladderpoll";

/// The `JobStatus` values a job is in while it is still the service's to move, in the order it
/// takes them. Source: `smithy_query(query="shape",shape="JobStatus")`.
const LADDER: &[&str] = &["SUBMITTED", "PENDING", "RUNNABLE", "STARTING", "RUNNING"];

/// The statuses of a job that has been QUEUED FOR or PLACED ON capacity — the ones a client
/// waiting on a job keys "queued", "placed" and "running" off, and which the rule says such a
/// client gets to read.
const PAST_SUBMITTED: &[&str] = &["RUNNABLE", "STARTING", "RUNNING"];

/// One row: how often this row's client looks again, and the program its job's container runs.
struct Row {
    case: &'static str,
    /// How long the client waits between two `DescribeJobs` calls.
    every: Duration,
    /// The program the container runs, as the `sh -c` text of its command.
    program: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        // The shortest cadence of the band, with a program that ends at once and runs nothing:
        // whatever is observable here is the SERVICE's own work and never the program's.
        case: "a client looking again every second at a job whose program exits at once",
        every: Duration::from_secs(1),
        program: "exit 0",
    },
    Row {
        case: "a client looking again every two seconds at a job whose program exits at once",
        every: Duration::from_secs(2),
        program: "exit 0",
    },
    Row {
        // The widest cadence of the band, with a program that writes a line before it ends.
        case: "a client looking again every three seconds at a job whose program writes a line",
        every: Duration::from_secs(3),
        program: "echo done",
    },
];

/// The `JobDetail` `DescribeJobs` reports for `job_id`.
async fn described(router: &MultiServiceRouter, job_id: &str) -> Value {
    let body = batch(router, "/v1/describejobs", json!({"jobs": [job_id]})).await;
    body["jobs"][0].clone()
}

/// Poll `job_id` at `row`'s own cadence until it reports a terminal status, and answer every
/// DISTINCT status those looks read, in the order they were read, beside the settled detail.
///
/// This is what a waiter does: look, record, wait its own interval, look again. The deadline is
/// many times what the job's spans really take, so a loaded host delays a row instead of
/// breaking it, and the loop ends on the CONDITION.
async fn trace_to_terminal(
    router: &MultiServiceRouter,
    row: &Row,
    job_id: &str,
) -> (Vec<String>, Value) {
    let case = row.case;
    let deadline = Instant::now() + DEADLINE;
    let mut trace: Vec<String> = Vec::new();
    loop {
        let detail = described(router, job_id).await;
        let status = detail["status"].as_str().unwrap_or_default().to_string();
        if trace.last() != Some(&status) && !trace.contains(&status) {
            trace.push(status.clone());
        }
        if status == SUCCEEDED || status == FAILED {
            return (trace, detail);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the job to settle inside {DEADLINE:?}, read {trace:?}, last \
             {detail}"
        );
        tokio::time::sleep(row.every).await;
    }
}

/// Where `status` sits on the ladder above, or `None` for a terminal one.
fn rung(status: &str) -> Option<usize> {
    LADDER.iter().position(|rung| *rung == status)
}

/// RULE: a client polling `DescribeJobs` at its own cadence observes a job queued or running
/// before it reads a terminal status, and the settled job reports the run it made.
#[tokio::test]
async fn a_polling_client_observes_a_job_queued_or_running_before_it_settles() {
    let (router, queue, role) = fixture().await;
    let group = format!("/emulator/batch/{PREFIX}");
    // The stream a task's `awslogs` driver opens is opened in a group CloudWatch Logs holds, so
    // the group is created before any container of this suite is initiated.
    logs(&router, "CreateLogGroup", json!({"logGroupName": &group})).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let definition = format!("{PREFIX}-jd-{index}");
        batch(
            &router,
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": &definition,
                "type": "container",
                "platformCapabilities": ["FARGATE"],
                "containerProperties": container(row.program, &role, &group),
            }),
        )
        .await;
        // Submitted and polled one row at a time: a row's trace is what ITS client saw of ITS
        // job, so a job submitted while another row is being polled would be read for the first
        // time long after it was accepted.
        let answered = batch(
            &router,
            "/v1/submitjob",
            json!({
                "jobName": format!("{PREFIX}-job-{index}"),
                "jobQueue": &queue,
                "jobDefinition": &definition,
            }),
        )
        .await;
        let job_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: expected a jobId, got {answered}"))
            .to_string();

        let (trace, detail) = trace_to_terminal(&router, row, &job_id).await;

        // The rule: such a client got to read the job queued for, or placed on, capacity.
        assert!(
            trace.iter().any(|status| PAST_SUBMITTED.contains(&status.as_str())),
            "case {case:?}: a client polling every {:?} must read the job in one of \
             {PAST_SUBMITTED:?} before it settles, got {trace:?}",
            row.every
        );
        // And what it read is a walk UP that ladder: no job goes back to a status it has left.
        let rungs: Vec<Option<usize>> = trace.iter().map(|status| rung(status)).collect();
        for pair in rungs.windows(2) {
            if let (Some(earlier), Some(later)) = (pair[0], pair[1]) {
                assert!(
                    later > earlier,
                    "case {case:?}: the statuses a client reads only move forward through \
                     {LADDER:?}, got {trace:?}"
                );
            }
        }
        assert_eq!(
            trace.first().map(String::as_str),
            Some("SUBMITTED"),
            "case {case:?}: the status a submit stores is the first one its client reads, got \
             {trace:?}"
        );

        // The job that got there RAN: the program exited zero, so the job succeeded, and the
        // members a run fills are on the record.
        assert_eq!(
            detail["status"].as_str(),
            Some(SUCCEEDED),
            "case {case:?}: a program that exits zero settles the job {SUCCEEDED}, got {detail}"
        );
        assert_eq!(
            detail["container"]["exitCode"].as_i64(),
            Some(0),
            "case {case:?}: the container reports the status its program exited with, got {detail}"
        );
        for member in ["taskArn", "logStreamName"] {
            let value = detail["container"][member].as_str().unwrap_or_default();
            assert!(
                !value.is_empty(),
                "case {case:?}: a container placed as a task reports its {member}, got {detail}"
            );
        }
        let attempts = detail["attempts"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            attempts.len(),
            1,
            "case {case:?}: one placement ran the program, so the job reports one attempt, got \
             {detail}"
        );
        assert_eq!(
            attempts[0]["container"]["exitCode"].as_i64(),
            Some(0),
            "case {case:?}: the attempt reports the status its container exited with, got {detail}"
        );
        let created_at = detail["createdAt"].as_i64().unwrap_or_default();
        let started_at = detail["startedAt"].as_i64().unwrap_or_default();
        let stopped_at = detail["stoppedAt"].as_i64().unwrap_or_default();
        assert!(
            created_at > 0 && created_at <= started_at && started_at <= stopped_at,
            "case {case:?}: a job that ran reports createdAt <= startedAt <= stoppedAt, got \
             {created_at} <= {started_at} <= {stopped_at} in {detail}"
        );
    }
}

/// One row of the second rule's table: how often this row's client samples the two waiting
/// jobs, and WHEN the slot they are waiting for frees relative to their own placements.
struct SlotRow {
    case: &'static str,
    /// How long the client waits between two samples of the pair.
    every: Duration,
    /// The program the job holding the slot runs: one that waits holds the slot past the
    /// waiting jobs' own placements, one that ends at once frees it before them.
    holder_program: &'static [&'static str],
}

const SLOT_ROWS: &[SlotRow] = &[
    SlotRow {
        // The slot is STILL HELD when both waiting placements fall due, so both jobs are passed
        // over and compete again at the instant the holder gives the slot back.
        case: "a client sampling every second while the holder still holds the slot",
        every: Duration::from_secs(1),
        holder_program: &["sleep", "30"],
    },
    SlotRow {
        case: "a client sampling every two seconds while the holder still holds the slot",
        every: Duration::from_secs(2),
        holder_program: &["sleep", "30"],
    },
    SlotRow {
        // The CONTRAST: the holder is gone BEFORE either waiting placement falls due, so the two
        // jobs are decided at instants of their own a moment apart — which is exactly where the
        // queue's priority, and not the order the clock owes those placements in, has to decide.
        case: "a client sampling every two seconds after the holder has already gone",
        every: Duration::from_secs(2),
        holder_program: &["echo", "holder"],
    },
];

/// The vCPUs the second rule's environment publishes (`ComputeResource$maxvCpus`), and what each
/// of its jobs reserves (`ResourceRequirement$value` for `VCPU`): sized so the environment holds
/// exactly ONE of them, which is what makes the hand-over of a freed slot observable at all.
const ONE_SLOT_VCPUS: &str = "1";

/// One batch call of the single-service harness that must succeed.
async fn one_slot_estate(index: usize) -> (Batch, String, String) {
    let harness = Batch::new();
    let environment = format!("ladderslot{index}-ce");
    harness
        .ok(
            "/v1/createcomputeenvironment",
            json!({
                "computeEnvironmentName": &environment,
                "type": "MANAGED",
                "state": state::STATE_ENABLED,
                "computeResources": {
                    "type": "FARGATE",
                    "maxvCpus": 1,
                    "subnets": ["subnet-1111"],
                    "securityGroupIds": ["sg-1111"],
                },
            }),
        )
        .await;
    // Two queues over that ONE environment, so `CreateJobQueue$priority` is what decides between
    // them: "job queues with a higher priority ... are evaluated first when associated with the
    // same compute environment".
    let mut queues: Vec<String> = Vec::with_capacity(2);
    for (suffix, priority) in [("low", 1), ("high", 100)] {
        let name = format!("ladderslot{index}-q-{suffix}");
        let body = harness
            .ok(
                "/v1/createjobqueue",
                json!({
                    "jobQueueName": &name,
                    "priority": priority,
                    "computeEnvironmentOrder": [
                        {"order": 1, "computeEnvironment": &environment},
                    ],
                }),
            )
            .await;
        queues.push(
            body["jobQueueArn"]
                .as_str()
                .unwrap_or_else(|| panic!("case slot estate: expected a jobQueueArn, got {body}"))
                .to_string(),
        );
    }
    let low = queues.remove(0);
    let high = queues.remove(0);
    (harness, low, high)
}

/// A job definition called `name` whose container runs `command` and reserves the whole slot.
async fn slot_definition(harness: &Batch, name: &str, command: &[&str]) -> String {
    let body = harness
        .ok(
            "/v1/registerjobdefinition",
            json!({
                "jobDefinitionName": name,
                "type": "container",
                "containerProperties": {
                    "image": "busybox",
                    "command": command,
                    "resourceRequirements": [
                        {"type": "VCPU", "value": ONE_SLOT_VCPUS},
                        {"type": "MEMORY", "value": "512"},
                    ],
                },
            }),
        )
        .await;
    body["jobDefinitionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case slot definition {name}: expected an ARN, got {body}"))
        .to_string()
}

/// Submit one job of `definition` to `queue` and answer its id.
async fn submit_to(harness: &Batch, queue: &str, definition: &str, name: &str) -> String {
    let body = harness
        .ok(
            "/v1/submitjob",
            json!({"jobName": name, "jobQueue": queue, "jobDefinition": definition}),
        )
        .await;
    body["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case submit {name}: expected a jobId, got {body}"))
        .to_string()
}

/// RULE: a client sampling `DescribeJobs` at its own cadence observes which of two jobs waiting
/// on a full compute environment is given the slot — the one on the higher-priority queue —
/// while the job that was passed over is still reported `RUNNABLE`, whether the slot is still
/// held when their placements fall due or was freed before them.
#[tokio::test]
async fn a_sampling_client_observes_which_queues_job_took_the_freed_slot() {
    for (index, row) in SLOT_ROWS.iter().enumerate() {
        let case = row.case;
        let cadence = row.every;
        let (harness, low, high) = one_slot_estate(index).await;
        // The job HOLDING the slot runs this row's program; the waiting jobs end as soon as they
        // start, so nothing but the SCHEDULER decides what a client sees.
        let filler = slot_definition(
            &harness,
            &format!("ladderslot{index}-jd-fill"),
            row.holder_program,
        )
        .await;
        let probe =
            slot_definition(&harness, &format!("ladderslot{index}-jd-probe"), &["echo", "probe"])
                .await;

        let holding = submit_to(&harness, &low, &filler, &format!("slot{index}-filler")).await;
        // A holder that waits is waited for in `RUNNING`, where it is holding the slot; one that
        // ends at once is waited for until it is terminal, so the slot is already free — and
        // nothing has been placed on it — when the two waiting jobs are submitted.
        if row.holder_program.first() == Some(&"sleep") {
            until_status(&harness, case, &holding, state::JOB_RUNNING).await;
        } else {
            until_status(&harness, case, &holding, state::JOB_SUCCEEDED).await;
        }

        // The LOW-priority queue's job is submitted FIRST, so submission order and queue
        // priority disagree: priority is a queue-evaluation order, not a submission order.
        let waiting_low = submit_to(&harness, &low, &probe, &format!("slot{index}-low")).await;
        let waiting_high = submit_to(&harness, &high, &probe, &format!("slot{index}-high")).await;
        for id in [&waiting_low, &waiting_high] {
            until_status(&harness, case, id, state::JOB_RUNNABLE).await;
        }

        // From here the client does what a waiter does: sample both, every `cadence`, until one
        // of them is no longer waiting. The loop ends on that CONDITION.
        let deadline = Instant::now() + DEADLINE;
        let (low_status, high_status) = loop {
            let low_status = describe_job(&harness, &waiting_low).await["status"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let high_status = describe_job(&harness, &waiting_high).await["status"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            if low_status != state::JOB_RUNNABLE || high_status != state::JOB_RUNNABLE {
                break (low_status, high_status);
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: expected one of the waiting jobs to be admitted inside \
                 {DEADLINE:?}, both still {low_status}/{high_status}"
            );
            tokio::time::sleep(cadence).await;
        };
        assert_ne!(
            high_status, state::JOB_RUNNABLE,
            "case {case}: the slot goes to the higher-priority queue's job, so it is the one \
             that has left {}, got low={low_status} high={high_status}",
            state::JOB_RUNNABLE
        );
        assert_eq!(
            low_status, state::JOB_RUNNABLE,
            "case {case}: one slot admits one job, so the lower-priority queue's job is still \
             waiting where a job waits to be placed when the client sees the other advance, got \
             low={low_status} high={high_status}"
        );
    }
}
