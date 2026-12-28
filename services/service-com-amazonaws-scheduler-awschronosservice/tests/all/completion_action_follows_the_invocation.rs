// SPDX-License-Identifier: CC0-1.0

//! What a schedule states for AFTER its completion never decides whether its occurrence is
//! invoked: end to end over the wire through the real `MultiServiceRouter`, with Amazon SQS
//! and IAM mounted beside EventBridge Scheduler on ONE engine, so each row is judged where a
//! client observes it — in the messages the target queue holds, and through the service's own
//! `GetSchedule`.
//!
//! RULE: `ActionAfterCompletion` is "the action that EventBridge Scheduler applies to the
//! schedule after the schedule completes invoking the target"
//! (`smithy_query(query="operation",operation="CreateSchedule")`), so the occurrence is
//! invoked FIRST and the action applied only once it has been handed to the target: every
//! one-time `at(...)` schedule delivers its one occurrence, whichever of the values the enum
//! admits it carries (`smithy_query(query="shape",
//! shape="com.amazonaws.scheduler#ActionAfterCompletion")`: `NONE | DELETE`), and only
//! afterwards does a `DELETE` schedule stop resolving while a `NONE` one persists unchanged.
//!
//! The rows are the schedules a client writes TOGETHER here: twins due at the very same
//! instant, with the same target queue, the same execution role and the same shape of
//! `Input`, differing only in their marker and in the action they state — the two modelled
//! values and a write stating none. All of them share one queue a consumer drains with long
//! polls throughout, which is how a client watches a schedule's target: that consumer's own
//! reads hand over what the clock has made due beside the store's own clock, so the rows are
//! judged with BOTH drivers of this store live, which is the state a dropped occurrence hides
//! in.
//!
//! Nothing here waits for a fixed span or asserts on elapsed time: every wait watches for the
//! CONDITION it expects until a generous deadline.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_scheduler_awschronosservice::state::invocation;
use smithy_server_runtime::MultiServiceRouter;

use crate::schedule_invocation::{
    at_expression_body, given_execution_role, given_queue, given_schedule, schedule_read, sqs,
    emulator, seconds_from_now, POLL_INTERVAL,
};
use crate::wire_harness::{error_code, error_message};

/// How long the wait for the deliveries and for the removal watches for the condition it
/// expects: generous room for the invocation clock's ticks and the in-process calls on a
/// loaded host, not a latency expectation.
const PATIENCE: Duration = Duration::from_secs(120);

/// How far ahead of the writes the one instant every row shares falls: far enough that all
/// three schedules are written while it is still ahead, so what arrives is the occurrence
/// and not the write.
const OCCURRENCE_IN: u64 = 5;

/// How long each read of the target queue is held open, the way a consumer waiting for a
/// delivery reads one: the drain below keeps a receive in flight across the instant, and a
/// receive hands over what another service's clock has made due while it waits.
const LONG_POLL_SECONDS: u64 = 1;

/// The `ScheduleState` every row is written in, and reads back as.
const ENABLED: &str = "ENABLED";

/// The `ActionAfterCompletion` a schedule stating none is answered with, which is the value
/// that leaves a completed schedule where it is.
const NONE_AFTER_COMPLETION: &str = "NONE";

/// The `ActionAfterCompletion` that removes a completed schedule.
const DELETE_AFTER_COMPLETION: &str = "DELETE";

/// One row: the action its schedule states, the marker its `Input` carries, and whether the
/// schedule still resolves once it has invoked its target.
struct Row {
    case: &'static str,
    /// The schedule's `Name`. The names run in the order the store holds them, so the row
    /// whose record its own action REMOVES is the last of the three to be invoked: its
    /// occurrence is the one left most exposed to the removal.
    name: &'static str,
    /// `ActionAfterCompletion` as the request states it, or `None` for a write omitting the
    /// member.
    action: Option<&'static str>,
    /// The `ActionAfterCompletion` a read of the schedule reports, for a row whose schedule
    /// still resolves afterwards.
    reported_action: &'static str,
    /// Whether `GetSchedule` still resolves the schedule once its occurrence has been
    /// delivered.
    resolves_after: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a one-time schedule that keeps itself",
        name: "twin-a-keeps-itself",
        action: Some(NONE_AFTER_COMPLETION),
        reported_action: NONE_AFTER_COMPLETION,
        resolves_after: true,
    },
    Row {
        case: "a one-time schedule stating no action at all",
        name: "twin-b-states-no-action",
        action: None,
        reported_action: NONE_AFTER_COMPLETION,
        resolves_after: true,
    },
    Row {
        case: "a one-time schedule that deletes itself",
        name: "twin-c-deletes-itself",
        action: Some(DELETE_AFTER_COMPLETION),
        reported_action: DELETE_AFTER_COMPLETION,
        resolves_after: false,
    },
];

/// The marker the row's `Input` carries, which is what tells its delivery from its twins'.
fn marker(row: &Row) -> String {
    format!("marker-{}", row.name)
}

/// Read the queue at `url` the way a consumer watching a schedule's target reads one, taking
/// what it reports OFF the queue, and answer the bodies it handed over.
///
/// Nothing in this read calls EventBridge Scheduler: a client that reacts to a schedule
/// through its target queue calls Amazon SQS and nothing else.
async fn drain_once(router: &MultiServiceRouter, case: &str, url: &str) -> Vec<Value> {
    let (status, received) = sqs(
        router,
        "ReceiveMessage",
        &json!({
            "QueueUrl": url,
            "MaxNumberOfMessages": 10,
            "VisibilityTimeout": 0,
            "WaitTimeSeconds": LONG_POLL_SECONDS,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ReceiveMessage answered {status} {received}"
    );
    let held: Vec<Value> = received["Messages"].as_array().cloned().unwrap_or_default();
    let mut bodies = Vec::new();
    for message in &held {
        if let Some(receipt) = message["ReceiptHandle"].as_str() {
            let (status, deleted) = sqs(
                router,
                "DeleteMessage",
                &json!({ "QueueUrl": url, "ReceiptHandle": receipt }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: DeleteMessage answered {status} {deleted}"
            );
        }
        let body = message["Body"].as_str().unwrap_or_default().to_string();
        bodies.push(serde_json::from_str(&body).unwrap_or(Value::String(body)));
    }
    bodies
}

/// RULE: every one-time schedule due at one instant delivers its own occurrence, whatever it
/// states for after its completion, and the action is applied only afterwards — `DELETE`
/// stops the schedule resolving, `NONE` (and no member at all) leaves it unchanged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_twin_delivers_before_its_action_is_applied() {
    let case = "twins due at one instant, differing only in their action";
    let emulator = emulator();
    let (url, queue_arn) = given_queue(&emulator, case, "completion-twins-target").await;
    let role = given_execution_role(&emulator, case, "completion-twins-role", &queue_arn).await;

    // ONE nominal instant for every row, so nothing but the action and the marker differs
    // between them.
    let nominal = seconds_from_now(OCCURRENCE_IN);
    let expression = format!("at({})", at_expression_body(nominal));
    for row in ROWS {
        let input = json!({
            "marker": marker(row),
            "t": "<aws.scheduler.scheduled-time>",
        })
        .to_string();
        let mut body = json!({
            "ScheduleExpression": expression,
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "State": ENABLED,
            "Target": { "Arn": queue_arn, "RoleArn": role, "Input": input },
        });
        if let Some(action) = row.action {
            body["ActionAfterCompletion"] = json!(action);
        }
        given_schedule(&emulator, row.case, row.name, body).await;
    }

    // Nothing is handed over before the instant the expression names, so what arrives below
    // is the occurrence and not the write. Asked only while that instant is still ahead of
    // the whole read — a long poll re-asks for what is due while it waits — so a host slow
    // enough to reach the instant first is not asserted against.
    if SystemTime::now() + Duration::from_secs(LONG_POLL_SECONDS) < nominal {
        let early = drain_once(&emulator, case, &url).await;
        assert!(
            early.is_empty(),
            "case {case:?}: expected nothing on the queue before the occurrence, got {early:?}"
        );
    }

    // From here the consumer drains the queue with long polls until every marker has
    // arrived, exactly as a client watching the target does — and whatever reaches the
    // queue is collected, so a twin delivering twice would be seen too.
    let mut seen: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let deadline = Instant::now() + PATIENCE;
    loop {
        for delivered in drain_once(&emulator, case, &url).await {
            let marker = delivered["marker"].as_str().unwrap_or_default().to_string();
            seen.entry(marker).or_default().push(delivered);
        }
        if ROWS.iter().all(|row| seen.contains_key(&marker(row))) || Instant::now() >= deadline {
            break;
        }
    }

    let scheduled_time = invocation::scheduled_time_text(nominal);
    for row in ROWS {
        let marker = marker(row);
        let delivered = seen.get(&marker).unwrap_or_else(|| {
            panic!(
                "case {:?}: the schedule {} never delivered its occurrence, while its twins \
                 delivered {:?}",
                row.case,
                row.name,
                seen.keys().collect::<Vec<_>>()
            )
        });
        assert_eq!(
            delivered.len(),
            1,
            "case {:?}: expected the one occurrence the expression names, got {delivered:?}",
            row.case
        );
        assert_eq!(
            delivered[0]["t"].as_str(),
            Some(scheduled_time.as_str()),
            "case {:?}: expected the scheduled time {scheduled_time:?}, got {:?}",
            row.case,
            delivered[0]
        );
    }

    // The action comes AFTER that delivery: a `DELETE` schedule stops resolving, and the
    // others are left exactly as they were written.
    for row in ROWS {
        if row.resolves_after {
            let (status, read) = schedule_read(&emulator, "default", row.name).await;
            assert_eq!(
                status, 200,
                "case {:?}: expected the completed schedule to keep resolving, got {status} \
                 {read}",
                row.case
            );
            assert_eq!(
                (
                    read["State"].as_str(),
                    read["ActionAfterCompletion"].as_str(),
                    read["ScheduleExpression"].as_str(),
                ),
                (
                    Some(ENABLED),
                    Some(row.reported_action),
                    Some(expression.as_str()),
                ),
                "case {:?}: expected the completed schedule to persist unchanged, got {read}",
                row.case
            );
            continue;
        }
        let deadline = Instant::now() + PATIENCE;
        loop {
            let (status, read) = schedule_read(&emulator, "default", row.name).await;
            if status == 404 {
                assert_eq!(
                    (error_code(&read).as_str(), error_message(&read).as_str()),
                    (
                        "ResourceNotFoundException",
                        format!("Schedule {} does not exist.", row.name).as_str()
                    ),
                    "case {:?}: expected the refusal of a schedule that is gone, got {read}",
                    row.case
                );
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {:?}: the schedule that deletes itself still resolved long after its \
                 occurrence was delivered: {status} {read}",
                row.case
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}
