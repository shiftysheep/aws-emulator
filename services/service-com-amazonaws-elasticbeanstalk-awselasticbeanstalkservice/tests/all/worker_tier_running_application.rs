// SPDX-License-Identifier: CC0-1.0

//! WHICH application a worker-tier environment's daemon hands its tasks to, driven
//! end to end over the service's awsQuery surface with Amazon SQS and object
//! storage mounted beside it.
//!
//! RULE: the daemon of a worker environment hands each task to the application
//! that environment's INSTANCES RUN — the release the environment reports
//! deployed, and the sample application where it reports none ("Default: If not
//! specified, Elastic Beanstalk attempts to deploy the sample application",
//! `CreateEnvironmentMessage$VersionLabel`, read with
//! `smithy_query(query="doc", shape="CreateEnvironmentMessage", member="VersionLabel")`)
//! — which is the same application the address that environment publishes is
//! answered by. So a worker environment that named no version is not one whose
//! queue nothing consumes: its tasks reach the application its instances run, and
//! each one is deleted when that application acknowledges it.
//!
//! The second half of the rule is what the queue then READS: once the daemon has
//! taken the task, posted it and deleted it on the acknowledgement, every one of
//! the queue's three approximate series reads zero and GOES ON reading zero over
//! consecutive reads, and a read of the queue hands nothing over — the queue
//! settles empty rather than passing through empty.
//!
//! What this adds to the suites beside it: `worker_tier_daemon` drives the POST
//! and the fate the application's answer decides it (the acknowledged task
//! deleted, the refused one offered again until the redrive policy carries it
//! away), and `worker_tier_delayed_task` drives the delay a sender asks for. Both
//! launch an environment that deploys a RELEASE of its own. The dimension here is
//! the one neither varies — which application the environment runs — beside the
//! settling of the counts a client watches the queue depth through.
//!
//! Nothing is observed from the inside: the task is SENT through Amazon SQS, what
//! the release-running environment's application was handed is read back off the
//! queue that application relays it to, and whether the task is still counted is
//! read from Amazon SQS. The sample application answers every request it is given,
//! and a task is deleted only when the application ANSWERED a 2xx, so a task that
//! leaves the queue of the sample-running environment is one that application was
//! really run for. Every wait is for a CONDITION, looked for again until a
//! generous deadline passes; no call is made to Elastic Beanstalk from a send
//! onwards, so the drain is the daemon's and the clock's doing alone.

use std::time::Instant;

use serde_json::json;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status, Emulator, TEST_REGION};
use crate::worker_tier_daemon::{
    approximate_counts, created_queue, deployed_worker, launch, relayed, reported_queues, taken,
    DEADLINE, HTTP_PATH, LOOK_AGAIN, MIME_TYPE, PROPERTY_QUEUE, PROPERTY_REGION, SQSD, VERSION,
};
use crate::worker_tier_queues::{sqs, worker_solution_stack};

/// How many reads in a row must read nothing before the queue counts as settled:
/// more than one, because a queue that only passes through empty — a task put
/// back, or counted again by the next read — answers a single read exactly as a
/// settled one does.
const CONSECUTIVE_READS: u32 = 3;

/// The counts a queue holding nothing reports, in the order
/// [`approximate_counts`] hands them back: available, delayed, in flight.
fn nothing_counted() -> (String, String, String) {
    ("0".to_string(), "0".to_string(), "0".to_string())
}

/// One row: the environment the task is sent to, whether that environment deploys
/// a release of its own, the delay its send asks for, and the body it carries.
struct Row {
    case: &'static str,
    /// The environment, launched by [`launched_environments`].
    environment: &'static str,
    /// Whether this row's environment reports a release of its own, which decides
    /// which application the daemon must hand the task to — and so whether the
    /// POST can be read off the relay queue.
    deploys_a_release: bool,
    /// `SendMessage$DelaySeconds`, within the 0..900 that member publishes.
    delay_seconds: i64,
    /// The body, which the release-running environment's application
    /// acknowledges (it answers 2xx for a body starting "carry out") and the
    /// sample application answers whatever it carries.
    body: &'static str,
}

/// The environment that deploys a release of its own, and the one that names no
/// version at all.
const RELEASE_ENVIRONMENT: &str = "runs-release-env";
const SAMPLE_ENVIRONMENT: &str = "runs-sample-env";

/// The rows, spanning what the rule generalises over: which application the
/// environment runs, and whether the task was held back by a delay when it was
/// sent.
const ROWS: &[Row] = &[
    Row {
        case: "a release-running environment, sent with no delay",
        environment: RELEASE_ENVIRONMENT,
        deploys_a_release: true,
        delay_seconds: 0,
        body: "carry out: the undelayed task of the deployed release",
    },
    Row {
        case: "a release-running environment, sent with a delay",
        environment: RELEASE_ENVIRONMENT,
        deploys_a_release: true,
        delay_seconds: 2,
        body: "carry out: the delayed task of the deployed release",
    },
    Row {
        case: "an environment that named no version, sent with no delay",
        environment: SAMPLE_ENVIRONMENT,
        deploys_a_release: false,
        delay_seconds: 0,
        body: "carry out: the undelayed task of the sample application",
    },
    Row {
        case: "an environment that named no version, sent with a delay",
        environment: SAMPLE_ENVIRONMENT,
        deploys_a_release: false,
        delay_seconds: 2,
        body: "carry out: the delayed task of the sample application",
    },
];

/// Launch both environments and answer the work queue each of them reports, by
/// environment name.
///
/// They are launched TOGETHER and waited for afterwards, so the span the clock
/// owes each launch runs beside the other's rather than after it.
async fn launched_environments(
    emulator: &Emulator,
    case: &str,
    relay: &str,
) -> Vec<(&'static str, String)> {
    let solution_stack = worker_solution_stack(emulator);
    // The release-running environment deploys the worker application, configured
    // to post each task to a path of its own and to relay what it was handed to
    // the queue this suite reads.
    let launched = launch(
        emulator,
        &solution_stack,
        RELEASE_ENVIRONMENT,
        Some(VERSION),
        &[
            (SQSD, "HttpPath", HTTP_PATH),
            (SQSD, "MimeType", MIME_TYPE),
            (
                eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                PROPERTY_QUEUE,
                relay,
            ),
            (
                eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                PROPERTY_REGION,
                TEST_REGION,
            ),
        ],
    )
    .await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment for {RELEASE_ENVIRONMENT}, got {} \
         and body {}",
        launched.status, launched.body
    );
    // And the other names NO version, so what its instances run is the sample
    // application.
    let launched = launch(emulator, &solution_stack, SAMPLE_ENVIRONMENT, None, &[]).await;
    assert_eq!(
        launched.status, 200,
        "case {case:?}: expected 200 from CreateEnvironment for {SAMPLE_ENVIRONMENT}, got {} and \
         body {}",
        launched.status, launched.body
    );
    assert_eq!(
        launched.value("VersionLabel"),
        None,
        "case {case:?}: the launch must report no version of its own, got {}",
        launched.body
    );

    let mut queues = Vec::new();
    for environment in [RELEASE_ENVIRONMENT, SAMPLE_ENVIRONMENT] {
        // The daemon runs on the instances the launch provisioned, so each
        // environment is waited into the status its launch settles in.
        wait_for_status(emulator, case, environment, eb::state::STATUS_READY).await;
        let reported = reported_queues(emulator, environment, case).await;
        let work_queue = reported
            .get(eb::state::QUEUE_ROLE_WORKER)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a WorkerQueue for {environment}, got {reported:?}")
            })
            .clone();
        queues.push((environment, work_queue));
    }
    queues
}

/// Look again until the queue `work_queue` counts nothing in any of its three
/// approximate series, and answer the last counts read.
async fn settled_counts(
    emulator: &Emulator,
    case: &str,
    work_queue: &str,
) -> (String, String, String) {
    let deadline = Instant::now() + DEADLINE;
    let mut counted = approximate_counts(emulator, case, work_queue).await;
    while Instant::now() < deadline && counted != nothing_counted() {
        ::tokio::time::sleep(LOOK_AGAIN).await;
        counted = approximate_counts(emulator, case, work_queue).await;
    }
    counted
}

/// RULE: the daemon hands each task to the application the environment's instances
/// run — the deployed release, or the sample application where the environment
/// named no version — and the queue settles empty once that application has
/// acknowledged it. See the module documentation.
#[tokio::test]
async fn a_task_reaches_the_application_the_environment_runs_and_the_queue_settles_empty() {
    let case = "two worker environments, each with an autogenerated queue";
    let emulator = Emulator::with_object_storage_and_queues();
    deployed_worker(&emulator, case).await;
    // The queue the deployed release relays what it was handed to, which is how
    // this suite reads the POST the daemon made without looking inside the
    // service.
    let relay = created_queue(&emulator, case, "worker-running-application-relay").await;
    let queues = launched_environments(&emulator, case, &relay).await;

    for row in ROWS {
        let Row {
            case,
            environment,
            deploys_a_release,
            delay_seconds,
            body,
        } = row;
        let work_queue = queues
            .iter()
            .find(|(name, _)| name == environment)
            .map(|(_, url)| url.clone())
            .unwrap_or_else(|| panic!("case {case:?}: {environment} must report a work queue"));

        let sent = sqs(
            &emulator,
            "SendMessage",
            &json!({
                "QueueUrl": work_queue,
                "MessageBody": body,
                "DelaySeconds": delay_seconds,
            }),
            case,
        )
        .await;
        assert!(
            sent["MessageId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: the send must answer the id it minted, got {sent:?}"
        );

        if *deploys_a_release {
            // The release the environment deployed relays what it was handed, so
            // the POST itself is read off the relay queue.
            let posted = relayed(&emulator, case, &relay).await.unwrap_or_else(|| {
                panic!("case {case:?}: the daemon must post the task to the deployed release")
            });
            assert_eq!(
                posted["body"].as_str(),
                Some(*body),
                "case {case:?}: expected the task's own body in what the daemon posted, got \
                 {posted:?}"
            );
            assert_eq!(
                posted["path"].as_str(),
                Some(HTTP_PATH),
                "case {case:?}: expected the configured path in what the daemon posted, got \
                 {posted:?}"
            );
        }

        // The application acknowledged the task, so the daemon deleted it: the
        // queue counts nothing...
        let counted = settled_counts(&emulator, case, &work_queue).await;
        assert_eq!(
            counted,
            nothing_counted(),
            "case {case:?}: expected the queue to count nothing once the task was handed to the \
             application it runs and deleted, got (available, delayed, in flight) {counted:?}"
        );
        // ...and GOES ON counting nothing: a queue a consumer put the task back
        // on, or one counting it again, reads the same on one read as a settled
        // one does.
        for read in 0..CONSECUTIVE_READS {
            let counted = approximate_counts(&emulator, case, &work_queue).await;
            assert_eq!(
                counted,
                nothing_counted(),
                "case {case:?} (read {read}): expected the drained queue to go on counting \
                 nothing, got (available, delayed, in flight) {counted:?}"
            );
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
        // And a reader of the queue is handed nothing at all.
        let left = taken(&emulator, case, &work_queue).await;
        assert!(
            left.is_empty(),
            "case {case:?}: the drained queue must hand nothing over, got {left:?}"
        );
    }
}
