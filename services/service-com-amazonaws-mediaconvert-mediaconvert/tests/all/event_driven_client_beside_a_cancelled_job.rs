// SPDX-License-Identifier: CC0-1.0

//! The event-driven client of the documented workflow, watching the queue an EventBridge rule
//! delivers to while ANOTHER of its jobs is cancelled out of a paused queue.
//!
//! The RULE under test: once a job has BEGUN processing, every status it moves into is
//! published onto the account's default event bus as `source` `aws.mediaconvert` /
//! `detail-type` `MediaConvert Job State Change`, carrying that job's own `jobId` and the
//! `status` it moved into, so a client whose only calls after the submits are long polls of
//! the Amazon SQS queue a matching rule targets observes the whole run — while a job that
//! never began is announced NOWHERE, however long that client keeps polling and whatever it
//! does with that job. Sources: `CreateJob$StatusUpdateInterval`, "how often MediaConvert
//! sends STATUS_UPDATE events to Amazon CloudWatch Events ... from the time the service
//! begins processing your job to the time it completes the transcode or encounters an error",
//! which is the model's own statement that this service publishes a job's progress, and
//! `QueueStatus`, "if you pause a queue, jobs in that queue won't begin", for the half that
//! publishes nothing.
//!
//! Why this suite exists beside the others that pin parts of that rule: the sibling suites
//! vary the DOOR that materialises a transition (`job_state_change_events`), the WAIT the
//! consumer chose with the store's own pump taken away (`long_polling_event_consumer`) and the
//! register a reading service consults (`owed_job_event_deliveries`). This one varies what the
//! client does with a SECOND job while it watches — the shape of the documented event-driven
//! client, which submits more than one job and takes one of them back — so that a cancel of a
//! job that never began can neither silence the run of the job that did nor announce anything
//! of its own. The rows differ along exactly that: the client leaves the held job alone,
//! cancels it and reads it back to `CANCELED` before it starts watching, or cancels it while a
//! poll of the target queue is the only thing in flight.
//!
//! The consumer polls with the ten-second wait the documented consumer uses and DELETES what it
//! received, so a redelivery would show up here as a repeat. Nothing waits on the wall clock:
//! each row waits for the CONDITION — the run announced — under a deadline that is a safety net
//! rather than a measurement.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::job_lifecycle::{arn, settings as job_settings, Emulator, ROLE};
// The bus, the rule, its SQS target, the queue grant and the readers of what was delivered are
// the ones `job_state_change_events` already builds for this service's events: one place that
// wires them beats a second copy that could drift from the delivery contract.
use super::job_state_change_events::{
    events_for, given_queue, given_rule, grant_delivery, statuses_of, EVENT_SOURCE,
    JOB_STATE_CHANGE, MATCHING_RULE,
};

/// The span every row pins for a job's whole run.
///
/// Pinned rather than raced: the span is state, so no row depends on how fast the machine is.
/// Wide enough that the two moves of the running job fall due while the consumer below is
/// already polling, and short enough that a row is over in about a second.
const SPAN: Duration = Duration::from_secs(1);

/// How long a row waits for the CONDITION — the run announced, the cancelled job terminal —
/// before it gives up. Generous: a deadline for a machine under load, not a span anything is
/// expected to take.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a row pauses before it looks again. Only how often the condition is checked, never
/// what a row asserts.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The wait the documented event-driven consumer supplies on every receive
/// (`ReceiveMessage$WaitTimeSeconds`, "the duration (in seconds) for which the call waits for a
/// message to arrive in the queue before returning. If a message is available, the call returns
/// sooner").
const LONG_POLL_SECONDS: i64 = 10;

/// The statuses a job that RUNS moves into, and so the events it publishes: it begins
/// processing and then its run ends — in this emulator in `ERROR`, because nothing transcoded.
const RUN: [&str; 2] = ["PROGRESSING", "ERROR"];

/// The MediaConvert queues of a row: the one that lets its job begin, and the one that holds
/// its job for the whole row.
const ACTIVE_QUEUE: &str = "cancelled-sibling-active";
const HELD_QUEUE: &str = "cancelled-sibling-held";

/// The SQS queue the rule delivers to.
const TARGET_QUEUE: &str = "cancelled-sibling-events";

/// What the client does with the job its `PAUSED` queue is holding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeldJob {
    /// Left where its queue holds it: the client never calls about it again.
    LeftAlone,
    /// Cancelled, and read back until the control plane reports it `CANCELED`, before the
    /// client starts watching the target queue.
    CancelledBeforeWatching,
    /// Cancelled while a poll of the target queue is the only call in flight.
    CancelledWhileWatching,
}

/// One row: what the client does with the held job, and the status the store must end up
/// holding for it.
struct Row {
    case: &'static str,
    held: HeldJob,
    stored_status: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "the held job is left in its paused queue",
        held: HeldJob::LeftAlone,
        stored_status: "SUBMITTED",
    },
    Row {
        case: "the held job is cancelled and read back before the client watches",
        held: HeldJob::CancelledBeforeWatching,
        stored_status: "CANCELED",
    },
    Row {
        case: "the held job is cancelled while a poll is the only call in flight",
        held: HeldJob::CancelledWhileWatching,
        stored_status: "CANCELED",
    },
];

/// One poll of the queue at `url`, waiting `wait` seconds for something to arrive: every event
/// body it handed over, parsed — and DELETED, the way a consumer that has handled a message
/// does.
async fn poll(emulator: &Emulator, case: &str, url: &str, wait: i64) -> Vec<Value> {
    let (status, body) = emulator
        .rpc(
            "sqs",
            "AmazonSQS",
            "1.0",
            "ReceiveMessage",
            json!({ "QueueUrl": url, "MaxNumberOfMessages": 10, "WaitTimeSeconds": wait }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {body}"
    );
    let mut bodies = Vec::new();
    for message in body["Messages"].as_array().cloned().unwrap_or_default() {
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
                &format!("s3://example-bucket/in/cancelled-sibling-{index}.mp4"),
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

/// Cancel the job `id`, which a client takes back whether or not its queue ever let it begin.
async fn cancel(emulator: &Emulator, case: &str, id: &str) {
    let canceled = emulator.cancel_job(id).await;
    assert_eq!(
        canceled.status, 202,
        "case {case:?}: CancelJob answered {} with body {}",
        canceled.status, canceled.body
    );
}

/// Read the job `id` through `GetJob` until the control plane reports `CANCELED`.
async fn await_cancelled(emulator: &Emulator, case: &str, id: &str) {
    let started = Instant::now();
    loop {
        let read = emulator.get_job(id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetJob answered {} with body {}",
            read.status, read.body
        );
        let status = read.string("/job/status");
        if status == "CANCELED" {
            return;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {case:?}: expected the cancelled job {id} to report CANCELED, got {status:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE: the run of the job its queue let begin is announced on the rule's target queue to a
/// client that only long-polls that queue, and the job its `PAUSED` queue holds is announced
/// nowhere — whatever the client did with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancelled_held_job_neither_announces_nor_silences_the_run_beside_it() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::with_settle_span(SPAN)
            .mount(service_com_amazonaws_eventbridge_awsevents::EmulatedService::new)
            .mount(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new);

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

        let running = submit(&emulator, case, ACTIVE_QUEUE, 0).await;
        let held = submit(&emulator, case, HELD_QUEUE, 1).await;
        if row.held == HeldJob::CancelledBeforeWatching {
            cancel(&emulator, case, &held).await;
            await_cancelled(&emulator, case, &held).await;
        }

        // From here the client only polls the target queue — except for the one row whose
        // cancel is made while it is polling, which is that row's whole point.
        let mut yet_to_cancel = row.held == HeldJob::CancelledWhileWatching;
        let started = Instant::now();
        let mut collected: Vec<Value> = Vec::new();
        loop {
            collected.extend(poll(&emulator, case, &url, LONG_POLL_SECONDS).await);
            if yet_to_cancel {
                cancel(&emulator, case, &held).await;
                yet_to_cancel = false;
            }
            if statuses_of(&events_for(&collected, &running)) == RUN {
                break;
            }
            assert!(
                started.elapsed() < DEADLINE,
                "case {case:?}: expected the statuses {RUN:?} announced for the job {running} by \
                 polls of its rule's target queue alone, got {:?}",
                events_for(&collected, &running)
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
        // One more LOOK once the run is complete, so an event delivered beside the last one is
        // counted here rather than left on the queue: a repeat would show up as an extra status.
        collected.extend(poll(&emulator, case, &url, 0).await);

        let announced = events_for(&collected, &running);
        assert_eq!(
            statuses_of(&announced),
            RUN,
            "case {case:?}: expected exactly the job's own two moves {RUN:?} for {running}, got \
             {announced:?}"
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
                json!(&running),
                "case {case:?}: expected detail.jobId {running}, got {event}"
            );
            assert_eq!(
                event["resources"],
                json!([arn(&format!("jobs/{running}"))]),
                "case {case:?}: expected the job's own ARN in resources, got {event}"
            );
        }
        // The negative half, read over the very window that delivered the run above: a job its
        // queue held never began, so nothing may be announced for it.
        let silent = events_for(&collected, &held);
        assert!(
            silent.is_empty(),
            "case {case:?}: the job {held} never began, so no poll may observe it, got {silent:?}"
        );
        // ...and that silence is the clock's and the cancel's, not a lost delivery: the store the
        // handlers write to holds each job where this row left it.
        assert_eq!(
            emulator.stored_job_status(&held),
            row.stored_status,
            "case {case:?}: expected the held job {held} at {}, got {:?}",
            row.stored_status,
            emulator.stored_job_status(&held)
        );
        assert_eq!(
            emulator.stored_job_status(&running),
            RUN[1],
            "case {case:?}: expected the job {running} to stand at {}, got {:?}",
            RUN[1],
            emulator.stored_job_status(&running)
        );
    }
}
