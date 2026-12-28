// SPDX-License-Identifier: CC0-1.0

//! A job's AGGREGATE view of its rollout and the PER-EXECUTION view of the same records are
//! one tally: they cannot disagree.
//!
//! RULE: each member of `Job$jobProcessDetails` other than `processingTargets` is "the number
//! of things" in one `JobExecutionStatus`
//! (`smithy_query(query="shape",shape="JobProcessDetails,JobExecutionStatus")`), counted over
//! the job's own job-execution records — the very records the per-execution readers report,
//! one per attempt a device was handed. So for every status the enum declares, the counter
//! declared for it equals how many of the job's executions a reader of those executions
//! reports in that status, and the state counters together account for the job's whole
//! execution population once its rollout has reached every target: no counter is a constant,
//! and none is derived from anything but those records.
//!
//! Where the sibling suites assert which bucket a status lands in
//! (`crate::job_rollout_accounting`) and when a target lands in one at all
//! (`crate::job_rollout_counters_follow_the_fanout`), every case here asserts the AGREEMENT
//! itself: the aggregate `DescribeJob` serves is compared with what
//! `ListJobExecutionsForJob` — `GET /jobs/{jobId}/things`, both unfiltered and narrowed to
//! each `JobExecutionStatus` — reports for the same job, so a projection that stopped folding
//! the records onto the counters is caught by the two views drifting apart.
//!
//! Both calls go over the real wire path (`MultiServiceRouter::dispatch`, restJson1, signed
//! for the `iot` signing name) through the harness the accounting suite already drives this
//! service with.
//!
//! The rows span what the rule generalises over — how many devices a job fans out to, which
//! statuses their executions hold, how many attempts one device has made of it, and whether
//! anything reported on the executions at all.

// `automod` declares every suite as a sibling module, so this drives the service through the
// harness the accounting suite already builds rather than a copy of it.
use crate::job_rollout_accounting::{Emulator, Reply, COUNTERS, STATUS_COUNTERS};

/// One row of the table: a job, the status each targeted device's first attempt was driven
/// to, and the further attempts its first device was handed.
struct AgreementCase {
    case: &'static str,
    job_id: &'static str,
    /// One entry per targeted device: the status that device's first attempt was driven to,
    /// or `None` to leave it as the create queued it.
    first_attempts: &'static [Option<&'static str>],
    /// The further attempts the first device was handed, in the order they were queued.
    further_attempts: &'static [&'static str],
}

/// How many execution summaries a `ListJobExecutionsForJob` reply carries.
fn summary_count(case: &str, reply: &Reply) -> i64 {
    assert_eq!(
        reply.status, 200,
        "case {case:?}: ListJobExecutionsForJob answered {} {:?}",
        reply.status, reply.body
    );
    let summaries = reply.body["executionSummaries"].as_array().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected a list of execution summaries, got {:?}",
            reply.body
        )
    });
    // Every entry must be a projection of a record, so a listing that reports an entry
    // without the execution in it is not a per-execution view to compare against.
    for summary in summaries {
        assert!(
            summary["jobExecutionSummary"]["status"].as_str().is_some(),
            "case {case:?}: expected every summary to report its status, got {summary:?}"
        );
    }
    summaries.len() as i64
}

/// RULE: every `jobProcessDetails` counter equals the number of the job's executions the
/// per-execution reader reports in the status that counter counts, and the counters together
/// account for every execution the job holds.
#[tokio::test]
async fn a_jobs_counters_are_the_tally_its_execution_readers_report() {
    let rows: [AgreementCase; 6] = [
        AgreementCase {
            case: "one device, nothing reported on its execution yet",
            job_id: "agreement-untouched",
            first_attempts: &[None],
            further_attempts: &[],
        },
        AgreementCase {
            case: "one device, its only execution succeeded",
            job_id: "agreement-succeeded",
            first_attempts: &[Some("SUCCEEDED")],
            further_attempts: &[],
        },
        AgreementCase {
            case: "two devices, one rejecting and one failing then succeeding on a retry",
            job_id: "agreement-retry",
            first_attempts: &[Some("FAILED"), Some("REJECTED")],
            further_attempts: &["SUCCEEDED"],
        },
        AgreementCase {
            case: "three devices spread over three statuses",
            job_id: "agreement-mixed",
            first_attempts: &[Some("IN_PROGRESS"), Some("TIMED_OUT"), None],
            further_attempts: &[],
        },
        AgreementCase {
            case: "four devices, two of them still awaiting the job",
            job_id: "agreement-four",
            first_attempts: &[Some("CANCELED"), Some("REMOVED"), None, None],
            further_attempts: &[],
        },
        AgreementCase {
            case: "one device retried twice, every attempt of it still counted",
            job_id: "agreement-retried-twice",
            first_attempts: &[Some("FAILED")],
            further_attempts: &["FAILED", "SUCCEEDED"],
        },
    ];
    let emulator = Emulator::new();

    for row in rows {
        let AgreementCase {
            case,
            job_id,
            first_attempts,
            further_attempts,
        } = row;
        let devices = emulator.devices(case, job_id, first_attempts.len()).await;
        let created = emulator
            .create_job(job_id, &devices, Some("SNAPSHOT"))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateJob answered {} {:?}",
            created.status, created.body
        );

        for (device, status) in devices.iter().zip(first_attempts) {
            if let Some(status) = status {
                emulator.set_execution_status(device, job_id, status);
            }
        }
        for status in further_attempts {
            emulator.add_attempt(&devices[0], job_id, status);
        }
        // The targets nothing reported on are counted once the job's own fan-out has reached
        // them, which is the sibling suite's rule; this one is about the two views agreeing
        // over every record, so the fan-out is accounted for rather than waited on.
        emulator.settle_rollout(job_id);

        let described = emulator.describe_job(job_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: DescribeJob answered {} {:?}",
            described.status, described.body
        );

        // The whole population: one record per targeted device, plus one per further attempt
        // its first device was handed.
        let expected_total = (first_attempts.len() + further_attempts.len()) as i64;
        let listing = emulator.list_job_executions_for_job(job_id, None).await;
        let listed_total = summary_count(case, &listing);
        assert_eq!(
            listed_total, expected_total,
            "case {case:?}: expected the job to hold {expected_total} execution(s), the \
             per-execution reader reports {listed_total}"
        );

        // Status by status, the aggregate equals the per-execution view.
        let mut counted_total = 0;
        for (status, member) in STATUS_COUNTERS {
            let in_status = emulator
                .list_job_executions_for_job(job_id, Some(status))
                .await;
            let listed = summary_count(case, &in_status);
            let counter = described.counter(member);
            assert_eq!(
                counter,
                Some(listed),
                "case {case:?}: expected jobProcessDetails.{member} to equal the \
                 {listed} execution(s) reported as {status}, got {counter:?} in {:?}",
                described.job()["jobProcessDetails"]
            );
            counted_total += listed;
        }

        // And together they account for every execution the job holds, so no record is
        // counted twice or left out of the aggregate.
        assert_eq!(
            counted_total, expected_total,
            "case {case:?}: expected the state counters to account for all {expected_total} \
             execution(s), they account for {counted_total} in {:?}",
            described.job()["jobProcessDetails"]
        );
        // Every counter the shape declares is reported, so "none in that status" is a
        // reported zero rather than an absent member.
        for member in COUNTERS {
            let actual = described.counter(member);
            assert!(
                actual.is_some(),
                "case {case:?}: expected jobProcessDetails.{member} to be reported, got \
                 {actual:?} in {:?}",
                described.job()["jobProcessDetails"]
            );
        }
    }
}

/// RULE (the same tally, read again): the aggregate moves with the records as a device
/// reports on its execution, so each read reports the tally AT THAT READ rather than a value
/// frozen when the job was created.
#[tokio::test]
async fn the_tally_follows_each_report_a_device_makes() {
    // The statuses one device's execution is driven through, in order.
    let progression: [&str; 3] = ["QUEUED", "IN_PROGRESS", "SUCCEEDED"];
    let emulator = Emulator::new();
    let job_id = "agreement-progression";
    let case = "one device reporting its way through the job";

    let devices = emulator.devices(case, job_id, 1).await;
    let created = emulator
        .create_job(job_id, &devices, Some("SNAPSHOT"))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateJob answered {} {:?}",
        created.status, created.body
    );

    for status in progression {
        emulator.set_execution_status(&devices[0], job_id, status);
        let described = emulator.describe_job(job_id).await;
        assert_eq!(
            described.status, 200,
            "case {case:?} at {status}: DescribeJob answered {} {:?}",
            described.status, described.body
        );
        for (listed_status, member) in STATUS_COUNTERS {
            let expected = i64::from(listed_status == status);
            let counter = described.counter(member);
            assert_eq!(
                counter,
                Some(expected),
                "case {case:?} at {status}: expected jobProcessDetails.{member} == {expected}, \
                 got {counter:?} in {:?}",
                described.job()["jobProcessDetails"]
            );
        }
        // The per-execution reader reports exactly the one record, in the same status.
        let listed = emulator
            .list_job_executions_for_job(job_id, Some(status))
            .await;
        assert_eq!(
            summary_count(case, &listed),
            1,
            "case {case:?} at {status}: expected the one execution to be reported as {status}, \
             got {:?}",
            listed.body
        );
        assert_eq!(
            described.job()["status"].as_str().map(str::to_string),
            Some(
                if status == "SUCCEEDED" {
                    "COMPLETED"
                } else {
                    "IN_PROGRESS"
                }
                .to_string()
            ),
            "case {case:?} at {status}: the job's own status must agree with its counters, got \
             {:?}",
            described.job()["status"]
        );
    }
}
