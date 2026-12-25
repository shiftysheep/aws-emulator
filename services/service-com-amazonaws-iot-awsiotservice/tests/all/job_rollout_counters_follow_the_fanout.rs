// SPDX-License-Identifier: CC0-1.0

//! WHEN a target lands in a job's `jobProcessDetails`: the counters follow the job's own
//! fan-out to its devices, not the call that scheduled it.
//!
//! RULE: handing each target its execution when a job is created, and withdrawing the
//! still-pending executions when the job itself is cancelled, is work the service carries out
//! per device AFTER the call that asks for it has answered; `Job$jobProcessDetails` counts
//! "the number of things" in each `JobExecutionStatus`
//! (`smithy_query(query="shape",shape="JobProcessDetails")`), and the sibling member
//! `processingTargets` is "the target devices to which the job execution is being rolled out.
//! This value will be null after the job execution has finished rolling out to all the target
//! devices" — so the counters are a projection of that rollout, and a read taken before the
//! rollout has reached a target reports zero for the counter that target will land in. A
//! status a DEVICE reported is a different thing: the service learnt it when the report
//! arrived, so it is counted straight away.
//!
//! The rows span what the rule generalises over — how many devices the job fans out to, the
//! `targetSelection` it rolls out under, and whether the cancel forced the executions a device
//! had already started — and each case reads the job TWICE: once straight after the call,
//! where the counters must still be zero, and again once the rollout has landed, where they
//! must report every target it reached. Which BUCKET a reached target lands in is the sibling
//! suite's rule (`crate::job_rollout_accounting`).
//!
//! Nothing here asserts on elapsed time or sleeps for a fixed wait: the landing is waited for
//! by reading the job again until it reports the target, under a deadline generous enough that
//! a slow or loaded host answers within it.

use std::time::{Duration, Instant};

// `automod` declares every suite as a sibling module, so the control-plane harness the
// accounting suite already drives this service with is used here rather than copied.
use crate::job_rollout_accounting::{assert_counters, Emulator, Reply, COUNTERS};

/// How long a case waits for the rollout to land before failing. Generous on purpose: it
/// bounds a wait that should take a fan-out's own span, so a loaded host still answers
/// within it, and no case asserts anything about how much of it was used.
const ROLLOUT_DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits before reading the job again while the rollout is still out.
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// Read the job again until `member` reports `expected`, and answer that read.
///
/// The condition is the counter itself, never the clock: a host that fans out slowly is
/// looked at again rather than failed, and only a job that never reports the count at all
/// fails the case.
async fn poll_until_counted(
    emulator: &Emulator,
    case: &str,
    job_id: &str,
    member: &str,
    expected: i64,
) -> Reply {
    let deadline = Instant::now() + ROLLOUT_DEADLINE;
    loop {
        let described = emulator.describe_job(job_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            described.status, described.body
        );
        if described.counter(member) == Some(expected) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected jobProcessDetails.{member} == {expected} once the rollout \
             reached the targets, got {:?}",
            described.job()["jobProcessDetails"]
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// Assert that every counter of the reported `jobProcessDetails` is a reported zero — the
/// job whose rollout has reached no target yet counts it in no bucket.
fn assert_no_target_counted(case: &str, reply: &Reply) {
    for member in COUNTERS {
        let actual = reply.counter(member);
        assert_eq!(
            actual,
            Some(0),
            "case {case:?}: expected jobProcessDetails.{member} == 0 before the rollout reached \
             a target, got {actual:?} in {:?}",
            reply.job()["jobProcessDetails"]
        );
    }
}

/// RULE: the targets a create queued are counted once the job's fan-out has reached them, so
/// the read that directly follows `CreateJob` reports every counter at zero and a later one
/// reports the targets as awaiting the job.
#[tokio::test]
async fn a_created_jobs_targets_are_counted_once_the_rollout_reaches_them() {
    // (case, jobId, how many devices the job targets, the targetSelection it names)
    let rows: [(&str, &str, usize, Option<&str>); 3] = [
        ("one device, rolling out as a snapshot", "fanout-one", 1, Some("SNAPSHOT")),
        ("two devices, no selection named", "fanout-two", 2, None),
        (
            "three devices, rolling out continuously",
            "fanout-three",
            3,
            Some("CONTINUOUS"),
        ),
    ];
    let emulator = Emulator::new();

    for (case, job_id, device_count, target_selection) in rows {
        let devices = emulator.devices(case, job_id, device_count).await;
        let created = emulator
            .create_job(job_id, &devices, target_selection)
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob answered {} {:?}",
            created.status, created.body
        );

        // The read that directly follows the create: the job exists and reports its
        // targets, and its rollout has been projected onto no counter yet.
        let straight_after = emulator.describe_job(job_id).await;
        assert_eq!(
            straight_after.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            straight_after.status, straight_after.body
        );
        assert_eq!(
            straight_after.job()["targets"].as_array().map(Vec::len),
            Some(device_count),
            "case {case:?}: expected the job to report its {device_count} target(s), got {:?}",
            straight_after.job()["targets"]
        );
        assert_no_target_counted(case, &straight_after);

        // And once the rollout has reached them, every target is awaiting the job.
        let rolled_out = poll_until_counted(
            &emulator,
            case,
            job_id,
            "numberOfQueuedThings",
            device_count as i64,
        )
        .await;
        assert_counters(
            case,
            &rolled_out,
            &[("numberOfQueuedThings", device_count as i64)],
        );
    }
}

/// RULE: cancelling the JOB settles its own status while the call holds the request, and
/// credits each target to `numberOfCanceledThings` only once the cancel has reached that
/// device — so the read that directly follows `CancelJob` counts no cancelled thing.
#[tokio::test]
async fn a_cancelled_jobs_targets_are_credited_once_the_cancel_reaches_them() {
    // (case, jobId, how many devices the job targets, the cancel's force flag)
    let rows: [(&str, &str, usize, bool); 3] = [
        ("one device, cancelled", "cancel-fanout-one", 1, false),
        ("two devices, cancelled", "cancel-fanout-two", 2, false),
        (
            "one device, force-cancelled",
            "cancel-fanout-forced",
            1,
            true,
        ),
    ];
    let emulator = Emulator::new();

    for (case, job_id, device_count, force) in rows {
        let devices = emulator.devices(case, job_id, device_count).await;
        let created = emulator.create_job(job_id, &devices, Some("SNAPSHOT")).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob answered {} {:?}",
            created.status, created.body
        );
        // The create's own fan-out is settled first, so what the cancel's read shows is the
        // cancel's accounting and not the create's.
        emulator.settle_rollout(job_id);
        let queued = emulator.describe_job(job_id).await;
        assert_counters(
            case,
            &queued,
            &[("numberOfQueuedThings", device_count as i64)],
        );

        let cancelled = emulator.cancel_job(job_id, force).await;
        assert_eq!(
            cancelled.status, 200,
            "case {case:?}: CancelJob answered {} {:?}",
            cancelled.status, cancelled.body
        );

        // The read that directly follows the cancel: the JOB is cancelled, and no device has
        // been credited with cancelling it.
        let straight_after = emulator.describe_job(job_id).await;
        assert_eq!(
            straight_after.job()["status"].as_str(),
            Some("CANCELED"),
            "case {case:?}: expected the cancelled job's own status, got {:?}",
            straight_after.job()
        );
        assert_no_target_counted(case, &straight_after);

        // And once the cancel has reached them, every target it took the work from is
        // counted as having cancelled the job.
        let settled = poll_until_counted(
            &emulator,
            case,
            job_id,
            "numberOfCanceledThings",
            device_count as i64,
        )
        .await;
        assert_counters(
            case,
            &settled,
            &[("numberOfCanceledThings", device_count as i64)],
        );
    }
}

/// RULE (the other half): a status a DEVICE reported is counted straight away — the service
/// learnt it when the report arrived, so it waits on no fan-out, even while the create that
/// queued the execution has not been projected onto a counter yet.
///
/// The rows are the statuses a device's own report reaches, each counted into the member
/// `JobProcessDetails` declares for it.
#[tokio::test]
async fn a_status_a_device_reported_is_counted_straight_away() {
    // (the status the device reported, the counter it lands in)
    let rows: [(&str, &str); 4] = [
        ("IN_PROGRESS", "numberOfInProgressThings"),
        ("SUCCEEDED", "numberOfSucceededThings"),
        ("FAILED", "numberOfFailedThings"),
        ("REJECTED", "numberOfRejectedThings"),
    ];
    let emulator = Emulator::new();

    for (status, member) in rows {
        let case = format!("a device reporting {status} inside the rollout span");
        let job_id = format!("reported-{}", status.to_ascii_lowercase());
        let devices = emulator.devices(&case, &job_id, 1).await;
        let created = emulator
            .create_job(&job_id, &devices, Some("SNAPSHOT"))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob answered {} {:?}",
            created.status, created.body
        );

        // Nothing settles the create's fan-out here: the device's report is what makes the
        // execution countable, and it is counted in the status the device gave it.
        emulator.set_execution_status(&devices[0], &job_id, status);
        let described = emulator.describe_job(&job_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            described.status, described.body
        );
        assert_counters(&case, &described, &[(member, 1)]);
    }
}
