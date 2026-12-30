// SPDX-License-Identifier: CC0-1.0

//! A task a client DELAYS on the queue a worker-tier environment reads, driven
//! end to end over the service's awsQuery surface with Amazon SQS and object
//! storage mounted beside it.
//!
//! RULE: a message sent to the queue a worker environment reads is WITHHELD while
//! the delay its own send asked for is in force — counted in that queue's delayed
//! series alone and handed to no consumer, the environment's daemon included —
//! and is consumed as soon as that delay elapses: the daemon takes it, POSTS the
//! body to the deployed application and deletes it when the application
//! acknowledges, after which the queue counts nothing in any of its three
//! approximate series and hands nothing over. The delay is the sender's, so the
//! daemon is a consumer like any other: it cannot be given a message Amazon SQS
//! is still holding back, and it takes one the instant Amazon SQS will give it.
//!
//! Nothing here is observed from the inside: the task is SENT through Amazon SQS,
//! what the application was handed is read back off the queue the application
//! itself relays it to, and whether the task is still counted or already gone is
//! read from Amazon SQS. Every wait is for a CONDITION, looked for again until a
//! generous deadline passes.
//!
//! SECOND RULE, over the same environment: a task whose delay elapses FAR past
//! the cadence the daemon looks at its queue on is withheld for the whole of that
//! delay and drained once it has elapsed, and the queue it was drained from STAYS
//! drained — the three approximate series keep
//! reading nothing over consecutive reads, and a LONG-POLLING read of the queue
//! hands nothing over. The daemon polls continuously, so a drained queue is read
//! again and again after the task has gone: a task put back, counted twice or
//! handed over a second time would show in one of those reads, and nothing the
//! application acknowledged may show in any of them.
//!
//! The environment, the application and the readers are the ones the daemon suite
//! beside this file drives its own rules with
//! ([`crate::worker_tier_daemon`]), so neither suite keeps a second copy of them.

use std::collections::BTreeSet;
use std::time::Instant;

use serde_json::json;

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::harness::{wait_for_status, Emulator, TEST_REGION};
use crate::worker_tier_daemon::{
    approximate_counts, created_queue, deployed_worker, launch, relayed, reported_queues, taken,
    DEADLINE, HTTP_PATH, LOOK_AGAIN, MIME_TYPE, PROPERTY_QUEUE, PROPERTY_REGION, SQSD, VERSION,
};
use crate::worker_tier_queues::sqs;

/// How many times the row whose delay does not elapse looks again before it is
/// satisfied the task is being withheld — each look gives the daemon, which polls
/// its queue continuously, another chance to take a message it must not be given.
const WITHHELD_LOOKS: u32 = 10;

/// The counts a queue holding nothing reports, in the order
/// [`approximate_counts`] hands them back: available, delayed, in flight.
fn nothing_counted() -> (String, String, String) {
    (
        "0".to_string(),
        "0".to_string(),
        "0".to_string(),
    )
}

/// One row of the delayed-task table: the case, the `DelaySeconds` the send asks
/// for, and whether that delay elapses while this suite watches.
///
/// "The length of time, in seconds, for which to delay a specific message ...
/// Valid values: 0 to 900" (`SendMessageRequest$DelaySeconds`, read with
/// `smithy_query(query="doc", shape="SendMessageRequest", member="DelaySeconds")`
/// against the Amazon SQS model), so the rows span that range: no delay at all,
/// delays that elapse while this suite watches, and the longest delay the
/// parameter takes, which does not.
struct DelayedTask {
    case: &'static str,
    delay_seconds: i64,
    elapses: bool,
}

/// The fixture both rules are driven over: a `Worker`/`SQS/HTTP` environment whose
/// work queue Elastic Beanstalk GENERATED — the configuration names no
/// `WorkerQueueURL`, so the queue the daemon reads is the one the launch
/// provisioned — settled in the status its launch reaches, with the queue the
/// application relays what it was handed to beside it.
///
/// Answers the URL of the environment's own work queue and the URL of that relay
/// queue, in that order. Stated once because both rules are about the SAME
/// environment: a second statement of the launch could drift from the first and
/// leave the two rules holding over different worker tiers.
async fn a_settled_worker_reading_a_generated_queue(
    emulator: &Emulator,
    case: &str,
    environment: &str,
    relay_queue: &str,
) -> (String, String) {
    deployed_worker(emulator, case).await;
    let solution_stack = crate::worker_tier_queues::worker_solution_stack(emulator);
    // The queue the application relays what it was handed to, which is how this
    // suite sees the POST the daemon made without looking inside the service.
    let relay = created_queue(emulator, case, relay_queue).await;
    let launched = launch(
        emulator,
        &solution_stack,
        environment,
        Some(VERSION),
        &[
            (SQSD, "HttpPath", HTTP_PATH),
            (SQSD, "MimeType", MIME_TYPE),
            (
                eb::state::NAMESPACE_APPLICATION_ENVIRONMENT,
                PROPERTY_QUEUE,
                &relay,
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
        "case {case:?}: expected 200 from CreateEnvironment, got {} and body {}",
        launched.status, launched.body
    );
    // The daemon runs on the instances the launch provisioned, so the environment
    // is waited into the status its launch settles in.
    wait_for_status(emulator, case, environment, eb::state::STATUS_READY).await;
    let queues = reported_queues(emulator, environment, case).await;
    let work_queue = queues
        .get(eb::state::QUEUE_ROLE_WORKER)
        .unwrap_or_else(|| panic!("case {case:?}: expected a WorkerQueue, got {queues:?}"))
        .clone();
    (work_queue, relay)
}

/// RULE: a delayed task is withheld while its delay is in force and consumed as
/// soon as it elapses — see the module documentation.
#[tokio::test]
async fn a_delayed_task_is_withheld_until_its_delay_elapses_and_then_consumed() {
    let case = "a worker environment with an autogenerated queue";
    let emulator = Emulator::with_object_storage_and_queues();
    let (work_queue, relay) = a_settled_worker_reading_a_generated_queue(
        &emulator,
        case,
        "delayed-task-env",
        "worker-delayed-task-relay",
    )
    .await;

    // The row whose delay does NOT elapse comes last: the task it leaves on the
    // queue is still there when this suite ends, so no later row would read the
    // queue's counts past it.
    let rows: &[DelayedTask] = &[
        DelayedTask {
            case: "no delay at all",
            delay_seconds: 0,
            elapses: true,
        },
        DelayedTask {
            case: "a one-second delay",
            delay_seconds: 1,
            elapses: true,
        },
        DelayedTask {
            case: "a three-second delay",
            delay_seconds: 3,
            elapses: true,
        },
        DelayedTask {
            case: "the longest delay the parameter takes",
            delay_seconds: 900,
            elapses: false,
        },
    ];
    for row in rows {
        // The application acknowledges a body that asks it to, so a task whose
        // delay elapses is one the daemon may delete.
        let body = format!("carry out: {}", row.case);
        let sent = sqs(
            &emulator,
            "SendMessage",
            &json!({
                "QueueUrl": work_queue,
                "MessageBody": body,
                "DelaySeconds": row.delay_seconds,
            }),
            row.case,
        )
        .await;
        assert!(
            sent["MessageId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {:?}: the send must answer the id it minted, got {sent:?}",
            row.case
        );

        if row.elapses {
            // The delay elapses, so the task reaches the application: the body
            // the daemon POSTED is read off the queue the application relays what
            // it was handed to, looked for as the CONDITION it is.
            let posted = relayed(&emulator, row.case, &relay).await.unwrap_or_else(|| {
                panic!(
                    "case {:?}: the daemon must post the task once its delay has elapsed",
                    row.case
                )
            });
            assert_eq!(
                posted["body"].as_str(),
                Some(body.as_str()),
                "case {:?}: expected the task's own body in what the daemon posted, got \
                 {posted:?}",
                row.case
            );
            // And the application acknowledged it, so the task is OFF the queue:
            // nothing is counted in any of the three series.
            let deadline = Instant::now() + DEADLINE;
            let mut counted = approximate_counts(&emulator, row.case, &work_queue).await;
            while Instant::now() < deadline && counted != nothing_counted() {
                ::tokio::time::sleep(LOOK_AGAIN).await;
                counted = approximate_counts(&emulator, row.case, &work_queue).await;
            }
            assert_eq!(
                counted,
                nothing_counted(),
                "case {:?}: expected the queue to count nothing once the acknowledged task was \
                 deleted, got (available, delayed, in flight) {counted:?}",
                row.case
            );
            let left = taken(&emulator, row.case, &work_queue).await;
            assert!(
                left.is_empty(),
                "case {:?}: the drained queue must hand nothing over, got {left:?}",
                row.case
            );
            continue;
        }

        // The delay is still in force, so the task is WITHHELD: counted as
        // delayed alone, posted to nobody and handed to no consumer. Asked over
        // several looks, so the daemon — which polls this queue continuously —
        // has had its chances to take a message it must not be given.
        for look in 0..WITHHELD_LOOKS {
            let counted = approximate_counts(&emulator, row.case, &work_queue).await;
            assert_eq!(
                counted,
                ("0".to_string(), "1".to_string(), "0".to_string()),
                "case {:?} (look {look}): expected the task counted as delayed alone, got \
                 (available, delayed, in flight) {counted:?}",
                row.case
            );
            let handed = taken(&emulator, row.case, &work_queue).await;
            assert!(
                handed.is_empty(),
                "case {:?} (look {look}): a delayed task must be handed to no consumer, got \
                 {handed:?}",
                row.case
            );
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
        let relayed_anything = taken(&emulator, row.case, &relay).await;
        assert!(
            relayed_anything.is_empty(),
            "case {:?}: a delayed task must not be posted to the application, got \
             {relayed_anything:?}",
            row.case
        );
    }
}

/// One row of the long-delay table: the case and the `DelaySeconds` the send asks
/// for.
///
/// The rows differ in how far the delay reaches past the cadence the daemon looks
/// at its queue on — tens of times it and then hundreds of times it — because that
/// is what this rule generalises over: a task is consumed when its own delay has
/// elapsed, not when the pass that happens to be nearest the send goes round.
/// Both sit inside the range `SendMessageRequest$DelaySeconds` publishes, which
/// the table above cites.
struct LongDelayedTask {
    case: &'static str,
    delay_seconds: i64,
}

/// How many consecutive reads the drained queue is asked for over before this
/// suite is satisfied it STAYS drained. The daemon reads the queue again and again
/// after the task has gone, so a task put back, counted a second time or handed
/// over again would show in one of these reads.
const SETTLED_READS: u32 = 5;

/// How long the final read LONG-POLLS the drained queue for, in seconds — the way
/// a client that wants to be sure a queue is empty reads it, since a long poll
/// "returns sooner than `WaitTimeSeconds`" the moment anything arrives.
const LONG_POLL_SECONDS: i64 = 5;

/// RULE: a task whose delay elapses far past the daemon's own poll cadence is
/// withheld until it does, drained once it has, and the queue stays drained — see
/// the module documentation.
///
/// The rows are sent TOGETHER, so the delays run side by side and the suite waits
/// about the longest of them rather than their sum, and so the withholding
/// assertion is made while even the shortest delay is still in force with the
/// whole of that delay to spare.
#[tokio::test]
async fn a_task_delayed_far_past_the_daemons_cadence_drains_and_the_queue_stays_drained() {
    let case = "a worker environment with an autogenerated queue";
    let emulator = Emulator::with_object_storage_and_queues();
    let (work_queue, relay) = a_settled_worker_reading_a_generated_queue(
        &emulator,
        case,
        "long-delayed-task-env",
        "worker-long-delayed-task-relay",
    )
    .await;

    let rows: &[LongDelayedTask] = &[
        LongDelayedTask {
            case: "a delay many times the cadence the daemon reads its queue on",
            delay_seconds: 5,
        },
        LongDelayedTask {
            case: "a delay many times longer again",
            delay_seconds: 20,
        },
    ];
    // The application acknowledges a body that asks it to, so each task is one the
    // daemon may delete once it has been carried out — and each body is the row's
    // own, so what the application was handed says WHICH task reached it.
    let bodies: Vec<String> = rows
        .iter()
        .map(|row| format!("carry out: {}", row.case))
        .collect();
    for (row, body) in rows.iter().zip(&bodies) {
        let sent = sqs(
            &emulator,
            "SendMessage",
            &json!({
                "QueueUrl": work_queue,
                "MessageBody": body,
                "DelaySeconds": row.delay_seconds,
            }),
            row.case,
        )
        .await;
        assert!(
            sent["MessageId"].as_str().is_some_and(|id| !id.is_empty()),
            "case {:?}: the send must answer the id it minted, got {sent:?}",
            row.case
        );
    }

    // Every delay is still in force, so every task is WITHHELD: counted in the
    // delayed series alone, and handed to nobody — the daemon included, which has
    // been reading this queue since the launch settled.
    let withheld = approximate_counts(&emulator, case, &work_queue).await;
    assert_eq!(
        withheld,
        (
            "0".to_string(),
            rows.len().to_string(),
            "0".to_string()
        ),
        "case {case:?}: expected every delayed task counted as delayed alone, got (available, \
         delayed, in flight) {withheld:?}"
    );
    let posted_early = taken(&emulator, case, &relay).await;
    assert!(
        posted_early.is_empty(),
        "case {case:?}: a task still inside its delay must not be posted to the application, got \
         {posted_early:?}"
    );

    // Each delay elapses while this suite watches, so each task reaches the
    // application: the body the daemon POSTED is read off the queue the application
    // relays what it was handed to. Waited for as the CONDITION it is, under a
    // deadline generous beyond the longest delay sent.
    let mut relayed_bodies: BTreeSet<String> = BTreeSet::new();
    while relayed_bodies.len() < bodies.len() {
        let posted = relayed(&emulator, case, &relay).await.unwrap_or_else(|| {
            panic!(
                "case {case:?}: the daemon must post each task once its delay has elapsed; it \
                 posted {relayed_bodies:?} of {bodies:?}"
            )
        });
        let body = posted["body"].as_str().unwrap_or_default().to_string();
        assert!(
            bodies.contains(&body),
            "case {case:?}: the daemon must post a task's own body, got {posted:?}"
        );
        relayed_bodies.insert(body);
    }

    // The application acknowledged each of them, so every task is OFF the queue.
    let deadline = Instant::now() + DEADLINE;
    let mut counted = approximate_counts(&emulator, case, &work_queue).await;
    while Instant::now() < deadline && counted != nothing_counted() {
        ::tokio::time::sleep(LOOK_AGAIN).await;
        counted = approximate_counts(&emulator, case, &work_queue).await;
    }
    assert_eq!(
        counted,
        nothing_counted(),
        "case {case:?}: expected the queue to count nothing once the acknowledged tasks were \
         deleted, got (available, delayed, in flight) {counted:?}"
    );

    // And they STAY off it: the counts read nothing over consecutive reads, each of
    // which gives a later pass of the daemon the chance to put a task back or count
    // one again.
    for look in 0..SETTLED_READS {
        let settled = approximate_counts(&emulator, case, &work_queue).await;
        assert_eq!(
            settled,
            nothing_counted(),
            "case {case:?} (look {look}): the drained queue must keep counting nothing, got \
             (available, delayed, in flight) {settled:?}"
        );
        ::tokio::time::sleep(LOOK_AGAIN).await;
    }

    // Read the way a client makes sure of it: a long poll for as many messages as
    // one read takes hands nothing over.
    let polled = sqs(
        &emulator,
        "ReceiveMessage",
        &json!({
            "QueueUrl": work_queue,
            "MaxNumberOfMessages": 10,
            "WaitTimeSeconds": LONG_POLL_SECONDS,
        }),
        case,
    )
    .await;
    let handed = polled["Messages"].as_array().cloned().unwrap_or_default();
    assert!(
        handed.is_empty(),
        "case {case:?}: the long poll on the drained queue must hand nothing over, got {handed:?}"
    );
}

