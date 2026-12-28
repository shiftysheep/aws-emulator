// SPDX-License-Identifier: CC0-1.0

//! WHAT A CLIENT POLLING A SUBMITTED JOB READS: the statuses between the submit and the
//! verdict.
//!
//! The RULE under test, one level above the instance it was reported from (a job observed as
//! `SUBMITTED` and then as `SUCCEEDED`, with nothing of its run in between):
//!
//! > Every status a submitted job walks through before a terminal one is OBSERVABLE to a client
//! > that polls `DescribeJobs` at a cadence of its own: each move the clock owes a job falls due
//! > a whole span of this service's clock ([`state::JOB_PHASE_MILLIS`]) after the move before
//! > it, so the LADDER is several of those spans long and a client whose reads are a span — or
//! > several spans — apart still reads the job in flight, and the statuses it reads never go
//! > backwards.
//!
//! `JobStatus` declares the ladder a job walks — `SUBMITTED`, `PENDING`, `RUNNABLE`,
//! `STARTING`, `RUNNING` and the terminal pair — and `DescribeJobs` is what a client learns its
//! own submission's progress from, so a job whose whole ladder fell due between two of that
//! client's reads reports a run NOTHING of which was visible: queued, placed and running are
//! what tell a job that is making progress from one that is stuck (`JobDetail$status` points at
//! "Jobs stuck in RUNNABLE status"), and a client that can never read them cannot tell them
//! apart.
//!
//! The rows differ along what the rule generalises over: the CADENCE the client polls at (half
//! a span, a whole span, and SEVERAL spans — the gap between two reads of a client that waits
//! on a job of its own, which is the cadence the ladder has to outlast) crossed with the PROGRAM
//! the job's container runs (one that exits as soon as it is started, and one that
//! declares a wait of its own, which is what makes the `RUNNING` leg the program's rather than
//! the clock's). No row depends on the one program or the one cadence a recording happened to
//! use, and none of them asserts on elapsed time: every wait looks again for the CONDITION, and
//! what is asserted is the SET of statuses the reads found.
//!
//! Sources: `smithy_query(query="shape",shape="JobStatus")` for the statuses a job takes and
//! `smithy_query(query="doc",shape="JobDetail",member="status")` for what they tell a client.
//!
//! WHAT ONLY THIS SUITE ASSERTS. [`crate::job_phase_is_per_job`] pins WHEN one job leaves the
//! status its submit stored — the due instant of its FIRST move, on capacity that places
//! nothing — and [`crate::clock_owed_spans_are_per_resource`] pins the span each KIND of record
//! holds its transient status for. Neither reads a job that runs to a verdict the way a client
//! polling its own submission does, which is what decides whether the statuses between the two
//! ends are visible at all: that is what the rows below assert.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::array_jobs_and_placement::managed_compute_environment;
use crate::job_lifecycle::{describe_job, job_definition, job_queue, status_rank, Batch};

/// The statuses a job is in while its run is still going: at least one of them is what a
/// polling client must read, whichever cadence it polls at.
///
/// The non-terminal statuses of `JobStatus` that come after the submit: where the job waits to
/// be placed, where its container is being started, and where that container's program is
/// running.
const IN_FLIGHT: [&str; 3] = [state::JOB_RUNNABLE, state::JOB_STARTING, state::JOB_RUNNING];

/// The terminal `JobStatus` pair, which is where a client's polling stops.
const TERMINAL: [&str; 2] = [state::JOB_SUCCEEDED, state::JOB_FAILED];

/// How long one row's job may take to reach a terminal status before the row gives up.
///
/// Generous: a job makes a handful of clock-owed moves and then runs its program, and this is
/// many times that whole walk on a loaded machine. It bounds the LOOP, and nothing is asserted
/// about how much of it was spent.
const SETTLES_WITHIN: Duration = Duration::from_secs(180);

/// One span of this service's clock, as a `Duration` — the span every move the clock owes a
/// job falls due after the one before it.
fn span() -> Duration {
    Duration::from_millis(u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500))
}

/// One row: the cadence a client polls at, and the program the job's container runs.
struct Row {
    case: &'static str,
    /// The gap the client leaves between two reads of `DescribeJobs`, as a part of one span.
    reads_every: fn() -> Duration,
    /// The `command` the job's container runs.
    program: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a client reading once a span, for a container that exits at once",
        reads_every: span,
        program: &["echo", "hi"],
    },
    Row {
        case: "a client reading twice a span, for a container that exits at once",
        reads_every: half_a_span,
        program: &["echo", "hi"],
    },
    Row {
        case: "a client reading once a span, for a container that declares a wait",
        reads_every: span,
        program: &["/bin/sh", "-c", "sleep 5; exit 0"],
    },
    Row {
        case: "a client reading twice a span, for a container that declares a wait",
        reads_every: half_a_span,
        program: &["/bin/sh", "-c", "sleep 5; exit 0"],
    },
    Row {
        // The cadence the reported instance polled at: SEVERAL spans between two reads, which a
        // ladder no longer than one of those gaps falls entirely inside.
        case: "a client reading once every few spans, for a container that exits at once",
        reads_every: several_spans,
        program: &["echo", "hi"],
    },
    Row {
        case: "a client reading once every few spans, for a container that declares a wait",
        reads_every: several_spans,
        program: &["/bin/sh", "-c", "sleep 5; exit 0"],
    },
];

/// Half of one span, which is a second cadence a client can poll at.
fn half_a_span() -> Duration {
    span() / 2
}

/// SEVERAL spans: the gap a client that waits on a job of its own leaves between two reads,
/// which is the cadence the whole ladder has to outlast.
fn several_spans() -> Duration {
    span() * 2
}

/// RULE: a client polling a submitted job at its own cadence reads the job IN FLIGHT before it
/// reads a verdict, and the statuses it reads never go backwards.
///
/// The rows are polled CONCURRENTLY, each by its own client at its own cadence, so the suite
/// costs one job's walk rather than one per row: the jobs reserve a vCPU apiece out of a
/// maximum that holds all of them, so none of them waits on another.
#[tokio::test]
async fn a_polling_client_reads_every_job_through_a_status_of_its_run() {
    let batch = Batch::new();
    let environment = managed_compute_environment(&batch, "ce-ladder", "ENABLED").await;
    let queue = job_queue(&batch, "q-ladder", &environment).await;

    tokio::join!(
        observe(&batch, &queue, 0, &ROWS[0]),
        observe(&batch, &queue, 1, &ROWS[1]),
        observe(&batch, &queue, 2, &ROWS[2]),
        observe(&batch, &queue, 3, &ROWS[3]),
        observe(&batch, &queue, 4, &ROWS[4]),
        observe(&batch, &queue, 5, &ROWS[5]),
    );
}

/// Submit one row's job and assert what the client polling it at that row's cadence read.
async fn observe(batch: &Batch, queue: &str, index: usize, row: &Row) {
    let case = row.case;
    let (definition, _) = job_definition(
        batch,
        &format!("jd-ladder-{index}"),
        json!({
            "image": "busybox",
            "command": row.program,
            "resourceRequirements": [
                {"type": "VCPU", "value": "1"},
                {"type": "MEMORY", "value": "512"},
            ],
        }),
    )
    .await;
    let submitted = batch
        .ok(
            "/v1/submitjob",
            json!({
                "jobName": format!("ladder-{index}"),
                "jobQueue": queue,
                "jobDefinition": &definition,
            }),
        )
        .await;
    let job_id = submitted["jobId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a jobId, got {submitted}"))
        .to_string();

    let trace = poll_until_terminal(batch, case, &job_id, (row.reads_every)()).await;

    assert!(
        trace.iter().any(|status| IN_FLIGHT.contains(&status.as_str())),
        "case {case:?}: expected the client to read the job in one of {IN_FLIGHT:?} before its \
         verdict, got the trace {trace:?}"
    );
    assert_eq!(
        trace.first().map(String::as_str),
        Some(state::JOB_SUBMITTED),
        "case {case:?}: expected the first read to find the job where the submit left it, got \
         the trace {trace:?}"
    );
    assert!(
        trace.last().is_some_and(|last| TERMINAL.contains(&last.as_str())),
        "case {case:?}: expected the last read to find a verdict, got the trace {trace:?}"
    );
    // And the same reads in the other direction: a status a client has read is never replaced
    // by an earlier one, so the ladder it observes is the ladder the job walked.
    for pair in trace.windows(2) {
        assert!(
            status_rank(&pair[0]) <= status_rank(&pair[1]),
            "case {case:?}: a job's status never goes backwards, got {:?} then {:?} in the trace \
             {trace:?}",
            pair[0],
            pair[1]
        );
    }
}

/// Read `job_id` every `reads_every` until it reports a terminal status, and answer every
/// status those reads found, in order.
///
/// The client this suite is about: it looks again for the CONDITION — a verdict — rather than
/// sleeping a fixed stretch, and the gap between its looks is the row's own cadence.
async fn poll_until_terminal(
    batch: &Batch,
    case: &str,
    job_id: &str,
    reads_every: Duration,
) -> Vec<String> {
    let deadline = Instant::now() + SETTLES_WITHIN;
    let mut trace: Vec<String> = Vec::new();
    loop {
        let detail = describe_job(batch, job_id).await;
        let status = status_of(case, &detail);
        let terminal = TERMINAL.contains(&status.as_str());
        if trace.last() != Some(&status) {
            trace.push(status);
        }
        if terminal {
            return trace;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a verdict inside {SETTLES_WITHIN:?}, got the trace \
             {trace:?} and last {detail}"
        );
        tokio::time::sleep(reads_every).await;
    }
}

/// The `status` of one `JobDetail`.
fn status_of(case: &str, detail: &Value) -> String {
    detail["status"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a status, got {detail}"))
        .to_string()
}
