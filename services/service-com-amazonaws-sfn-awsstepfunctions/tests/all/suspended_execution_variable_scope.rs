// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the EXECUTION VARIABLES a walk that CONTINUES a suspended
//! execution reads, driven over this service's own wire protocol (`awsJson1_0`, `POST /`
//! with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`, so what is asserted is what a signed AWS SDK request observes.
//!
//! ONE rule, asserted over a table: **the variables an execution has IN SCOPE at a state
//! are part of what it has in flight there, so the walk that carries the execution on from
//! a suspension reads the same variables the walk that suspended had in scope at that
//! state — whichever field of whichever state reads one.** An `Assign` block "store[s]
//! values in variables" a LATER state reads, and the states after a suspension are run by
//! a walk of their own: a continuation that began with an empty scope would resolve every
//! `$<name>` reference after the suspension against nothing, so a definition that carries a
//! value past a state in a variable could never read it back.
//!
//! The rows differ along what the rule generalises over: WHICH suspension the execution
//! was held at (a `Wait` state's own span, an activity task a worker answers, the INTERVAL
//! before a retried state's next attempt), WHICH field of the continuation reads the
//! variable (a `*Path` member, `OutputPath`, a payload template, a `Choice` comparator) and
//! the JSON TYPE of the value it holds (a number, a boolean, an object, a string).
//!
//! Nothing here asserts on how fast the host runs: every wait is for the CONDITION — the
//! execution leaving `RUNNING`, or a worker being handed a task — under a generous
//! deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the activity helpers are
//! `activity_tasks`'; `tests/all/main.rs` picks this file up, so each is reached through
//! `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::activity_tasks::{claimed, create_activity};
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, start_execution, string, Emulator,
};

/// How long a row waits for an execution to leave `RUNNING`: generous, because what it
/// waits for is a span the DEFINITION asked for and this emulator's own settle delay,
/// never the host's speed.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long a row pauses between two looks at an execution.
const POLL: Duration = Duration::from_millis(25);

/// The span every `Wait` in this suite holds its execution for: long enough that the walk
/// really suspends at it and the continuation is a walk of its own, short enough that a
/// row costs a second.
const HELD_SECONDS: u64 = 1;

/// Poll `execution` until it reports a status other than `RUNNING`, and answer that record.
///
/// The sleep is the runtime's, not the thread's: the states after a `Wait` are run by a
/// task the service holds the span in, so a row that blocked its thread would never see
/// the continuation.
async fn settled(emulator: &Emulator, case: &str, execution: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_execution(emulator, execution).await;
        if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the execution to leave RUNNING, got {described:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// The `output` of a terminal execution, parsed, with `case` named in every failure.
fn output_of(case: &str, described: &Value) -> Value {
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected the run to succeed, got {described:?}"
    );
    let text = string(described, "output");
    serde_json::from_str(&text)
        .unwrap_or_else(|why| panic!("case {case:?}: expected JSON output, got {text:?}: {why}"))
}

/// One row of the `Wait` table: what the definition is, what it runs over and what the
/// state after the wait puts out once it has read the variable.
struct Row {
    case: &'static str,
    definition: Value,
    input: Value,
    output: Value,
}

/// RULE: a walk the end of a `Wait` starts reads the variables that were in scope at that
/// `Wait`, in every field of the language that reads a path.
#[tokio::test]
async fn the_states_after_a_wait_read_the_variables_assigned_before_it() {
    let emulator = Emulator::new();

    let rows: Vec<Row> = vec![
        // The `Wait` state's OWN `*Path` members read one: the span it waits is the
        // number a variable holds, and what it puts out is the boolean another holds.
        Row {
            case: "a Wait state's SecondsPath and OutputPath, over a number and a boolean",
            definition: json!({
                "StartAt": "Set",
                "States": {
                    "Set": {
                        "Type": "Pass",
                        "Assign": { "waited.$": "$.waitSecs", "flag.$": "$.flag" },
                        "Next": "Hold",
                    },
                    "Hold": {
                        "Type": "Wait",
                        "SecondsPath": "$waited",
                        "OutputPath": "$flag",
                        "End": true,
                    },
                },
            }),
            input: json!({ "waitSecs": HELD_SECONDS, "flag": true }),
            output: json!(true),
        },
        // A PAYLOAD TEMPLATE after the wait reads one, whole and through a path into it.
        Row {
            case: "a payload template after the wait, over an object",
            definition: json!({
                "StartAt": "Set",
                "States": {
                    "Set": {
                        "Type": "Pass",
                        "Assign": { "holder.$": "$.holder" },
                        "Next": "Hold",
                    },
                    "Hold": { "Type": "Wait", "Seconds": HELD_SECONDS, "Next": "Read" },
                    "Read": {
                        "Type": "Pass",
                        "Parameters": { "inner.$": "$holder.inner", "whole.$": "$holder" },
                        "End": true,
                    },
                },
            }),
            input: json!({ "holder": { "inner": "deep" } }),
            output: json!({ "inner": "deep", "whole": { "inner": "deep" } }),
        },
        // And a `Choice` rule's comparator reads one, which is what decides where the
        // execution goes after the wait.
        Row {
            case: "a Choice comparator after the wait, over a string",
            definition: json!({
                "StartAt": "Set",
                "States": {
                    "Set": { "Type": "Pass", "Assign": { "tag.$": "$.tag" }, "Next": "Hold" },
                    "Hold": { "Type": "Wait", "Seconds": HELD_SECONDS, "Next": "Pick" },
                    "Pick": {
                        "Type": "Choice",
                        "Choices": [
                            { "Variable": "$tag", "StringEquals": "beta", "Next": "Beta" },
                        ],
                        "Default": "Alpha",
                    },
                    "Beta": { "Type": "Pass", "Result": "took-beta", "End": true },
                    "Alpha": { "Type": "Pass", "Result": "took-alpha", "End": true },
                },
            }),
            input: json!({ "tag": "beta" }),
            output: json!("took-beta"),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let machine = create_machine(
            &emulator,
            &format!("scope-across-a-wait-{index}"),
            &row.definition.to_string(),
        )
        .await;
        let execution =
            start_execution(&emulator, &machine, "only", &row.input.to_string()).await;
        let described = settled(&emulator, case, &execution).await;
        let output = output_of(case, &described);
        assert_eq!(
            output, row.output,
            "case {case:?}: expected the states after the wait to read the variables \
             assigned before it ({:?}), got {output:?}",
            row.output
        );
    }
}

/// RULE: the same for the walk a WORKER'S REPLY starts — the variables in scope at the
/// state that scheduled the task are the ones the states after the reply read.
#[tokio::test]
async fn the_states_after_a_workers_reply_read_the_variables_in_scope() {
    let emulator = Emulator::new();
    let case = "an activity task answered by a worker";
    let activity = create_activity(&emulator, "scope-across-a-reply").await;
    let definition = json!({
        "StartAt": "Set",
        "States": {
            "Set": {
                "Type": "Pass",
                "Assign": { "count.$": "$.count", "tag.$": "$.tag" },
                "Next": "Work",
            },
            "Work": {
                "Type": "Task",
                "Resource": activity,
                "Parameters": { "asked.$": "$tag" },
                "ResultPath": "$.answer",
                "Next": "Read",
            },
            "Read": {
                "Type": "Pass",
                "Parameters": { "count.$": "$count", "tag.$": "$tag", "answer.$": "$.answer.ok" },
                "End": true,
            },
        },
    });
    let machine = create_machine(
        &emulator,
        "scope-across-a-reply",
        &definition.to_string(),
    )
    .await;
    let execution = start_execution(
        &emulator,
        &machine,
        "only",
        &json!({ "count": 7, "tag": "alpha" }).to_string(),
    )
    .await;

    // The state that SCHEDULED the task already read the variable, which is the half of
    // the rule the call that suspended the execution answers for.
    let (token, handed) = claimed(&emulator, case, &activity, None).await;
    assert_eq!(
        handed,
        json!({ "asked": "alpha" }),
        "case {case:?}: expected the task input to carry the variable the state read, got \
         {handed:?}"
    );
    emulator
        .ok(
            "SendTaskSuccess",
            &json!({ "taskToken": token, "output": json!({ "ok": "done" }).to_string() }),
        )
        .await;

    let described = settled(&emulator, case, &execution).await;
    let output = output_of(case, &described);
    assert_eq!(
        output,
        json!({ "count": 7, "tag": "alpha", "answer": "done" }),
        "case {case:?}: expected the state after the reply to read the variables in scope \
         at the task, got {output:?}"
    );
}

/// RULE: and for the walk a retried state's own INTERVAL starts — the next attempt reads
/// the variables that were in scope when the attempt before it failed.
#[tokio::test]
async fn the_next_attempt_of_a_retried_state_reads_the_variables_in_scope() {
    let emulator = Emulator::new();
    let case = "the interval before a retried state's next attempt";
    let activity = create_activity(&emulator, "scope-across-an-interval").await;
    let definition = json!({
        "StartAt": "Set",
        "States": {
            "Set": { "Type": "Pass", "Assign": { "tag.$": "$.tag" }, "Next": "Work" },
            "Work": {
                "Type": "Task",
                "Resource": activity,
                // The attempt's own request is built from the variable, so the task a
                // worker is handed says whether the scope reached that attempt.
                "Parameters": { "asked.$": "$tag" },
                "Retry": [{
                    "ErrorEquals": ["Worker.Broke"],
                    "IntervalSeconds": HELD_SECONDS,
                    "MaxAttempts": 1,
                }],
                "End": true,
            },
        },
    });
    let machine = create_machine(
        &emulator,
        "scope-across-an-interval",
        &definition.to_string(),
    )
    .await;
    let execution = start_execution(
        &emulator,
        &machine,
        "only",
        &json!({ "tag": "gamma" }).to_string(),
    )
    .await;

    let (first, handed) = claimed(&emulator, case, &activity, None).await;
    assert_eq!(
        handed,
        json!({ "asked": "gamma" }),
        "case {case:?}: expected the first attempt to read the variable, got {handed:?}"
    );
    emulator
        .ok(
            "SendTaskFailure",
            &json!({ "taskToken": first, "error": "Worker.Broke" }),
        )
        .await;

    // The retrier's interval suspends the execution; the attempt the clock then makes is
    // a walk of its own, and the task it schedules carries the same variable.
    let (second, again) = claimed(&emulator, case, &activity, None).await;
    assert_eq!(
        again,
        json!({ "asked": "gamma" }),
        "case {case:?}: expected the attempt after the interval to read the same variable, \
         got {again:?}"
    );
    emulator
        .ok(
            "SendTaskSuccess",
            &json!({ "taskToken": second, "output": json!({ "ok": true }).to_string() }),
        )
        .await;

    let described = settled(&emulator, case, &execution).await;
    let output = output_of(case, &described);
    assert_eq!(
        output,
        json!({ "ok": true }),
        "case {case:?}: expected the retried attempt to finish the execution, got {output:?}"
    );
}
