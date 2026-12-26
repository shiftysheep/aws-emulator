// SPDX-License-Identifier: CC0-1.0

//! The consumer that only LONG-POLLS: a job's state changes reach the queue an EventBridge
//! rule targets while a `ReceiveMessage` of that queue is already in flight.
//!
//! The RULE under test: a job's move falls due on the CLOCK, and so does the
//! `MediaConvert Job State Change` event that reports it, so the request that READS the
//! target queue is what materialises and delivers whatever the clock had already made due at
//! the instant of that read — including a read that is WAITING for a message rather than
//! looking once. `ReceiveMessage$WaitTimeSeconds` is "the duration (in seconds) for which the
//! call waits for a message to arrive in the queue before returning. If a message is
//! available, the call returns sooner than `WaitTimeSeconds`", so the wait a consumer chose
//! decides only how long one call may block, never whether the move behind the message
//! happens: a consumer that supplies no wait, one that supplies none of it and one that
//! supplies all of it must each observe the job's whole run. A job its `PAUSED` queue is
//! holding has moved nowhere ("If you pause a queue, jobs in that queue won't begin",
//! `QueueStatus`), so no poll of any length observes it.
//!
//! Why this suite exists beside `owed_job_event_deliveries`, which pins the hand-over itself:
//! that one drains the queue with a look, and the documented event-driven consumer WAITS on
//! it — the shape every recorded client of this path has. The rows therefore differ along the
//! wait the consumer chose: absent (so the queue's own `ReceiveMessageWaitTimeSeconds`
//! decides), none of it, a second of it, the ten seconds the documented consumer asks for, and
//! the twenty that is the largest the queue attribute accepts ("Valid values: An integer from
//! 0 to 20 (seconds)").
//!
//! The PUMP is taken away in every row — the submits are driven on a runtime that is then
//! dropped, before anything of either job is due — so a poll that answers an event can only be
//! the call that handed it over. From then on the only requests made are Amazon SQS receives
//! and the deletes a consumer that has handled a message makes: not one MediaConvert call.
//!
//! Nothing here waits on the wall clock: each row waits for the CONDITION (the run announced)
//! under a deadline that is a safety net rather than a measurement.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::job_lifecycle::{settings as job_settings, Emulator, ROLE};
// The bus, the rule, its SQS target and the queue grant are the ones
// `job_state_change_events` already wires for this service's events: one place that builds
// them beats a second copy that could drift from the delivery contract.
use super::job_state_change_events::{
    events_for, given_queue, given_rule, grant_delivery, statuses_of, EVENT_SOURCE,
    JOB_STATE_CHANGE, MATCHING_RULE,
};

/// The span every row pins for a job's whole run.
///
/// Wide enough that NOTHING of either job is due while the runtime the submits are driven on
/// is still alive — the pump it started must have no transition to publish before it is taken
/// away — and short enough that a row is over in a couple of seconds.
const PUMPLESS_SPAN: Duration = Duration::from_secs(2);

/// How long a row waits for the CONDITION — the run announced — before it gives up. Generous:
/// a deadline for a machine under load, not a span anything is expected to take.
const DEADLINE: Duration = Duration::from_secs(90);

/// How long a row pauses before it polls again. Only how often the condition is checked,
/// never what a row asserts; a row whose poll waits by itself spends this on top of it.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The statuses a job that RUNS moves into, and so the events it publishes: it begins
/// processing and then its run ends — in this emulator in `ERROR`, because nothing transcoded.
const RUN: [&str; 2] = ["PROGRESSING", "ERROR"];

/// The MediaConvert queues of a row: the one that lets its job begin, and the one that holds
/// its job for the whole row.
const ACTIVE_QUEUE: &str = "long-poll-active";
const HELD_QUEUE: &str = "long-poll-held";

/// The SQS queue the rule delivers to.
const TARGET_QUEUE: &str = "long-poll-events";

/// One row: the wait the consumer supplies on every `ReceiveMessage` it makes.
struct Row {
    case: &'static str,
    /// `ReceiveMessage$WaitTimeSeconds`, or `None` for a consumer that supplies the member
    /// nowhere and so leaves the queue's own attribute to decide.
    wait_time_seconds: Option<i64>,
}

/// The rows span the wait the consumer chose, which is what the rule generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "a consumer that supplies no wait at all",
        wait_time_seconds: None,
    },
    Row {
        case: "a consumer that waits for none of it",
        wait_time_seconds: Some(0),
    },
    Row {
        case: "a consumer that waits a second",
        wait_time_seconds: Some(1),
    },
    Row {
        case: "the ten-second long poll the documented consumer makes",
        wait_time_seconds: Some(10),
    },
    Row {
        case: "the longest wait the queue attribute accepts",
        wait_time_seconds: Some(20),
    },
];

/// One poll of the queue at `url`, waiting `wait_time_seconds` for something to arrive: every
/// event body it handed over, parsed — and DELETED, the way a consumer that has handled a
/// message does, so a redelivery would show up as a repeat.
async fn poll(
    emulator: &Emulator,
    case: &str,
    url: &str,
    wait_time_seconds: Option<i64>,
) -> Vec<Value> {
    let mut request = json!({ "QueueUrl": url, "MaxNumberOfMessages": 10 });
    if let Some(wait) = wait_time_seconds {
        request["WaitTimeSeconds"] = json!(wait);
    }
    let (status, body) = emulator
        .rpc("sqs", "AmazonSQS", "1.0", "ReceiveMessage", request)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {body}"
    );
    let messages = body["Messages"].as_array().cloned().unwrap_or_default();
    let mut bodies = Vec::new();
    for message in &messages {
        if let Some(handle) = message["ReceiptHandle"].as_str() {
            let (status, answer) = emulator
                .rpc(
                    "sqs",
                    "AmazonSQS",
                    "1.0",
                    "DeleteMessage",
                    json!({ "QueueUrl": url, "ReceiptHandle": handle }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteMessage answered {status} {answer}"
            );
        }
        if let Some(raw) = message["Body"].as_str() {
            bodies.push(serde_json::from_str::<Value>(raw).unwrap_or(Value::Null));
        }
    }
    bodies
}

/// Submit one job to `queue` and answer the id this service minted for it.
async fn submit(emulator: &Emulator, case: &str, queue: &str, index: usize) -> String {
    let created = emulator
        .create_job(json!({
            "role": ROLE,
            "queue": queue,
            "settings": job_settings(
                &format!("s3://example-bucket/in/long-poll-{index}.mp4"),
                "_a",
            ),
        }))
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateJob answered {} with body {}",
        created.status, created.body
    );
    let id = created.string("/job/id");
    assert!(
        !id.is_empty(),
        "case {case:?}: expected a minted job id, got {}",
        created.body
    );
    id
}

/// Create the MediaConvert queue `name` with `status`.
async fn given_job_queue(emulator: &Emulator, case: &str, name: &str, status: &str) {
    let created = emulator
        .create_queue(json!({ "name": name, "status": status }))
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreateQueue answered {} with body {}",
        created.status, created.body
    );
}

/// RULE: a consumer whose only call after the submit is a `ReceiveMessage` of the rule's
/// target queue observes the job's whole run, whatever wait it chose — and observes nothing
/// for a job its `PAUSED` queue is holding.
#[test]
fn a_long_polling_consumer_observes_a_jobs_run_with_no_mediaconvert_call() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::with_settle_span(PUMPLESS_SPAN)
            .mount(service_com_amazonaws_eventbridge_awsevents::EmulatedService::new)
            .mount(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new);

        let submitting =
            tokio::runtime::Runtime::new().expect("a runtime to drive the submits on");
        let (url, running, held) = submitting.block_on(async {
            let (url, queue_arn) = given_queue(&emulator, case, TARGET_QUEUE).await;
            let rule = given_rule(
                &emulator,
                case,
                MATCHING_RULE,
                json!({ "source": [EVENT_SOURCE], "detail-type": [JOB_STATE_CHANGE] }),
                &queue_arn,
            )
            .await;
            grant_delivery(&emulator, case, &url, &queue_arn, &rule).await;
            given_job_queue(&emulator, case, ACTIVE_QUEUE, "ACTIVE").await;
            given_job_queue(&emulator, case, HELD_QUEUE, "PAUSED").await;
            // Both jobs are submitted LAST, so nothing of either is due while this runtime —
            // and the pump the submits started on it — is still alive.
            let running = submit(&emulator, case, ACTIVE_QUEUE, 0).await;
            let held = submit(&emulator, case, HELD_QUEUE, 1).await;
            (url, running, held)
        });
        // And the pump goes with the runtime it was spawned on, before either job is due.
        drop(submitting);

        let consuming = tokio::runtime::Runtime::new().expect("a runtime to poll the queue on");
        consuming.block_on(async {
            let started = Instant::now();
            let mut collected: Vec<Value> = Vec::new();
            loop {
                // SQS only: not one MediaConvert request is made in here, and no pump is
                // running, so a poll that answers an event is the call that handed it over.
                collected.extend(poll(&emulator, case, &url, row.wait_time_seconds).await);
                let own = events_for(&collected, &running);
                if statuses_of(&own) == RUN {
                    break;
                }
                assert!(
                    started.elapsed() < DEADLINE,
                    "case {case:?}: expected the statuses {RUN:?} delivered for the job \
                     {running} by polls of its rule's target queue alone, got {own:?}"
                );
                tokio::time::sleep(POLL_PAUSE).await;
            }
            // One more LOOK once the run is complete, so an event delivered beside the last
            // one is counted here rather than left on the queue: a repeat would show up as an
            // extra status below.
            collected.extend(poll(&emulator, case, &url, Some(0)).await);

            let announced = events_for(&collected, &running);
            assert_eq!(
                statuses_of(&announced),
                RUN,
                "case {case:?}: expected exactly the job's own two moves {RUN:?} for \
                 {running}, got {announced:?}"
            );
            for event in &announced {
                assert_eq!(
                    event["source"],
                    json!(EVENT_SOURCE),
                    "case {case:?}: expected source {EVENT_SOURCE}, got {event}"
                );
                assert_eq!(
                    event["detail-type"],
                    json!(JOB_STATE_CHANGE),
                    "case {case:?}: expected detail-type {JOB_STATE_CHANGE}, got {event}"
                );
                assert_eq!(
                    event["detail"]["jobId"],
                    json!(running),
                    "case {case:?}: expected detail.jobId {running}, got {event}"
                );
            }
            // The negative half, read over the very window that delivered the run above: a job
            // its queue is holding is owed nothing, so the polls that handed the other job's
            // moves over hand none of its own.
            let silent = events_for(&collected, &held);
            assert!(
                silent.is_empty(),
                "case {case:?}: the job {held} never began, so no poll may observe it, got \
                 {silent:?}"
            );
            // ...and that silence is the clock's, not a lost delivery: the store the handlers
            // write to still holds that job where its queue left it, and the job that ran
            // stands where its own event stream ended.
            assert_eq!(
                emulator.stored_job_status(&held),
                "SUBMITTED",
                "case {case:?}: a job its PAUSED queue is holding must not begin, got {:?}",
                emulator.stored_job_status(&held)
            );
            assert_eq!(
                emulator.stored_job_status(&running),
                RUN[1],
                "case {case:?}: expected the job {running} to stand at {}, got {:?}",
                RUN[1],
                emulator.stored_job_status(&running)
            );
        });
    }
}
