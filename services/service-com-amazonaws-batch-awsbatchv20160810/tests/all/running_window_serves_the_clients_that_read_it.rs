// SPDX-License-Identifier: CC0-1.0

//! The RUNNING window of a placed job, and the two clients that read it.
//!
//! Two RULES under test:
//!
//! * **`CancelJob` does not affect a job that has reached `RUNNING`.** The operation's own doc:
//!   "Jobs that progressed to the STARTING or RUNNING state aren't cancelled. However, the API
//!   operation still succeeds, even if no job is cancelled. These jobs must be terminated with the
//!   TerminateJob or TerminateJobs operation"
//!   (`smithy_query(query="doc",shape="CancelJob")`). So a cancel against such a job records
//!   nothing on it: the job goes on running the program its container declared and settles on that
//!   program's own outcome, `isCancelled` false and the caller's `reason` nowhere — and only
//!   `TerminateJob` ends it.
//! * **a job's RUNNING window is long enough for the clients that read it.** The window is the
//!   work the container's program declares, compressed under this emulator's own ceiling (the
//!   Amazon ECS container session's `state::wait_ceiling` for a job whose container runs as a task
//!   of that service, which is every job placed on Fargate capacity). The compression is bounded
//!   from BOTH sides by the clients it serves: a client that WATCHES what a running job holds
//!   reads it half a dozen times a few seconds apart and then ACTS on what it read — it cancels
//!   the job it found running, or asks which claimant holds the unit — so a dwell of a minute has
//!   to outlast that window and the call that follows it; and a client whose work is SERIALISED
//!   behind such jobs — one per unit of a scarce resource — pays the window once per claimant and
//!   still has to reach every verdict inside the minute it allows the workload it submitted.
//!
//! Sources: `smithy_query(query="shape",shape="JobStatus")` for the ladder a job walks and its
//! terminal pair; `smithy_query(query="doc",shape="JobDetail",member="startedAt")` and
//! `member="stoppedAt"` for the instants that bracket the window;
//! `smithy_query(query="doc",shape="JobDetail",member="isCancelled")` for what a cancelled job
//! reports. POSIX states what a program's own `sleep` means for the program ("suspend execution
//! for at least the integral number of seconds specified by the `time` operand"), which is the
//! work it declares.
//!
//! The rows differ along what each rule generalises over: for the first, WHAT the running job's
//! program then comes to (a zero exit and a non-zero one) and the SIZE and alphabet of the
//! `reason` the cancel carries; for the second, HOW MANY seconds the program declares, swept
//! across the band a dwelling batch workload is written in.
//!
//! Nothing here asserts on the wall clock: the arithmetic rule is a pure function of the seconds a
//! program names, and the end-to-end rule polls for the CONDITION (the job observed `RUNNING`,
//! then the job settled) rather than waiting out a stretch.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::wait_ceiling;

use crate::array_jobs_and_placement::managed_compute_environment;
use crate::job_lifecycle::{describe_job, job_definition, job_queue, Batch};

/// `JobStatus` members this suite judges by, spelled out rather than imported so a wrong constant
/// in the implementation cannot make it pass. Source:
/// `smithy_query(query="shape",shape="JobStatus")`.
const RUNNING: &str = "RUNNING";
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// How many times a job is looked at before this suite gives up on it, and how long one look waits
/// before the next: far below one span of the clock, so a status occupied for a single span is
/// still seen, and many times over what the longest row needs.
const POLLS: usize = 6_000;
const POLL_GAP: Duration = Duration::from_millis(20);

/// How a client WATCHING what a running job holds reads it: half a dozen reads a few seconds
/// apart, and then the one call it makes on what it read.
///
/// This is the CLIENT's cadence, not this emulator's: such a client polls `DescribeJobs` for the
/// job it placed, finds it `RUNNING`, and then acts — `CancelJob` against it, or a read of the
/// consumable resource whose unit it holds — and it decides from several reads rather than one,
/// because one read cannot tell a run from a coincidence. The window the first rule below is about
/// is their product plus that call.
const WATCHING_CLIENT_READS: u32 = 6;
const WATCHING_CLIENT_GAP: Duration = Duration::from_secs(3);
const WATCHING_CLIENT_ACTION: Duration = Duration::from_secs(2);

/// The budget a client allows the workload it SUBMITTED and then polls, and how many claimants of
/// one scarce unit it serialises behind each other.
///
/// A minute, which is the order of such a client's patience, and two claimants, the fewest that
/// makes the admission a queue at all.
const CLIENT_BUDGET: Duration = Duration::from_secs(60);
const SERIALISED_CLAIMANTS: u32 = 2;

/// What ONE claimant costs beside the window its program declares: the moves the job plane owes it
/// — the release the holder's end allows, the placement, the start of its container and the end
/// that follows it, one [`state::JOB_PHASE_MILLIS`] apiece.
fn claimant_control_plane() -> Duration {
    Duration::from_millis(u64::try_from(state::JOB_PHASE_MILLIS).unwrap_or(500) * 4)
}

/// RULE: the window a placed job is RUNNING for serves both clients that read it — a dwell of a
/// minute outlasts the reads a watching client judges the run by AND the call it then makes, while
/// two claimants of one scarce unit, with the job plane's own spans per claimant, still settle
/// inside the budget that client allows them.
#[test]
fn the_running_window_serves_the_clients_that_read_it() {
    let watching_window = WATCHING_CLIENT_GAP * WATCHING_CLIENT_READS + WATCHING_CLIENT_ACTION;

    // The band a dwelling batch workload states a long-lived step in, from the minute up to the
    // hour: every one of them has to outlast a watching client's window.
    for seconds in [60_u64, 75, 90, 120, 150, 300, 600, 3_600] {
        let declares = Duration::from_secs(seconds);
        let window = wait_ceiling(declares);
        assert!(
            window > watching_window,
            "case a program declaring {seconds}s: the run must outlast the {watching_window:?} a \
             watching client judges it over and then acts in, got {window:?}"
        );
        assert!(
            window <= declares,
            "case a program declaring {seconds}s: a run may never occupy more than the work it \
             declares, got {window:?}"
        );
    }

    // The other side of the same reading: the band such a client serialises claimants in — the
    // tens of seconds — has to leave every claimant's verdict inside its own budget.
    for seconds in [5_u64, 10, 20, 30, 40, 45] {
        let declares = Duration::from_secs(seconds);
        let window = wait_ceiling(declares);
        let whole = (window + claimant_control_plane()) * SERIALISED_CLAIMANTS;
        assert!(
            whole <= CLIENT_BUDGET,
            "case {SERIALISED_CLAIMANTS} claimants each declaring {seconds}s: every claimant must \
             settle inside {CLIENT_BUDGET:?}, got {whole:?} ({window:?} of run plus {:?} of job \
             plane apiece)",
            claimant_control_plane()
        );
    }
}

/// One row of the cancel table: what the running job's program comes to, and the reason the cancel
/// carries.
struct Row {
    case: &'static str,
    /// The `command` the job's container runs: a wait, then its own ending.
    command: &'static [&'static str],
    /// The terminal `JobStatus` that program's own outcome decides.
    ends: &'static str,
    /// The `container.exitCode` it reports.
    exit_code: i64,
    /// The `reason` the cancel carries, which must be recorded nowhere.
    reason: &'static str,
}

/// The rows: a program that ends zero and one that ends non-zero, cancelled with reasons that
/// differ in size and alphabet.
const ROWS: &[Row] = &[
    Row {
        case: "a running job whose program then ends zero",
        command: &["/bin/sh", "-c", "sleep 600; exit 0"],
        ends: SUCCEEDED,
        exit_code: 0,
        reason: "stop it",
    },
    Row {
        case: "a running job whose program then ends non-zero",
        command: &["/bin/sh", "-c", "sleep 600; exit 9"],
        ends: FAILED,
        exit_code: 9,
        reason: "arrêt immédiat ✋ 停止",
    },
];

/// `containerProperties` running `command`.
fn container_running(command: &[&str]) -> Value {
    json!({
        "image": "busybox",
        "command": command,
        "resourceRequirements": [
            {"type": "VCPU", "value": "1"},
            {"type": "MEMORY", "value": "512"},
        ],
    })
}

/// Look again until `job_id` reports `RUNNING`, and answer its `JobDetail` there.
async fn until_running(batch: &Batch, case: &str, job_id: &str) -> Value {
    for _ in 0..POLLS {
        let detail = describe_job(batch, job_id).await;
        if detail["status"].as_str() == Some(RUNNING) {
            return detail;
        }
        tokio::time::sleep(POLL_GAP).await;
    }
    panic!("case {case}: the job was never observed {RUNNING}");
}

/// Look again until `job_id` reports a terminal `JobStatus`, and answer its last `JobDetail`.
async fn until_terminal(batch: &Batch, case: &str, job_id: &str) -> Value {
    for _ in 0..POLLS {
        let detail = describe_job(batch, job_id).await;
        match detail["status"].as_str().unwrap_or_default() {
            SUCCEEDED | FAILED => return detail,
            _ => tokio::time::sleep(POLL_GAP).await,
        }
    }
    panic!("case {case}: the job never reached a terminal status");
}

/// RULE: `CancelJob` against a job OBSERVED in `RUNNING` succeeds and changes nothing about it —
/// the job runs the program its container declared and settles on that program's own outcome, with
/// `isCancelled` false and the caller's reason recorded nowhere.
#[tokio::test]
async fn cancelling_a_running_job_leaves_it_to_its_own_program() {
    let batch = Batch::new();
    let environment =
        managed_compute_environment(&batch, "ce-cancel-running", state::STATE_ENABLED).await;
    let queue = job_queue(&batch, "q-cancel-running", &environment).await;

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let (definition, _) = job_definition(
            &batch,
            &format!("jd-cancel-running-{index}"),
            container_running(row.command),
        )
        .await;
        let answered = batch
            .ok(
                "/v1/submitjob",
                json!({
                    "jobName": format!("cancel-running-{index}"),
                    "jobQueue": &queue,
                    "jobDefinition": definition,
                }),
            )
            .await;
        let job_id = answered["jobId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a jobId, got {answered}"))
            .to_string();

        // The job is OBSERVED running its program before the cancel arrives, so what the row
        // asserts is the rule and not a guess about where the clock had got to.
        let running = until_running(&batch, case, &job_id).await;
        assert!(
            running["startedAt"].as_i64().is_some(),
            "case {case}: a job observed {RUNNING} reports the instant it started, got {running}"
        );

        let (status, body) = batch
            .call(
                "/v1/canceljob",
                json!({"jobId": &job_id, "reason": row.reason}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case}: CancelJob succeeds even when no job is cancelled, got {status} {body}"
        );
        assert_eq!(
            body,
            json!({}),
            "case {case}: CancelJob models no output members, got {body}"
        );

        // Nothing of the cancel was recorded on the job: it is not a cancelled job, and the
        // caller's reason is not its status reason.
        let after = describe_job(&batch, &job_id).await;
        assert_eq!(
            after["isCancelled"].as_bool(),
            Some(false),
            "case {case}: a job that progressed to {RUNNING} is not cancelled, got {after}"
        );
        assert_ne!(
            after["statusReason"].as_str(),
            Some(row.reason),
            "case {case}: the cancel's reason must be recorded nowhere on it, got {after}"
        );

        // And the job comes to its OWN program's end, not to the cancel's.
        let settled = until_terminal(&batch, case, &job_id).await;
        assert_eq!(
            settled["status"].as_str(),
            Some(row.ends),
            "case {case}: expected the job to end on its program's own status {}, got {settled}",
            row.ends
        );
        assert_eq!(
            settled["container"]["exitCode"].as_i64(),
            Some(row.exit_code),
            "case {case}: expected the status its program exited with ({}), got {settled}",
            row.exit_code
        );
        assert_eq!(
            settled["isCancelled"].as_bool(),
            Some(false),
            "case {case}: the job it settled as was never a cancelled one, got {settled}"
        );
        assert_ne!(
            settled["statusReason"].as_str(),
            Some(row.reason),
            "case {case}: the cancel's reason is on no part of the settled job, got {settled}"
        );
    }
}
