// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FORM a `Task` state's result reports an instant in, driven
//! over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! The rule under test: a timestamp member of the result of an AWS SDK integration
//! (`arn:aws:states:::aws-sdk:<service>:<operation>`) is an ISO 8601 UTC string with
//! millisecond precision — `<YYYY>-<MM>-<DD>T<hh>:<mm>:<ss>.<mmm>Z` — because that family
//! renders the instant itself, while an OPTIMIZED integration's result is the literal SDK
//! response of its call, whose date type is the whole number of MILLISECONDS since the
//! epoch. Neither is the `awsJson` wire form the answer carried the instant in, which is
//! epoch seconds with a fractional part: a definition that compares such a member as a
//! string, formats it or hands it to a downstream API reads what its own family renders.
//!
//! The rows differ along what the rule generalises over: the integration family, the
//! operation the `Resource` names (a start and a read of an execution), and the member
//! itself (the instant a run began at and the one it ended at).
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `string`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs` picks this
//! file up, so each is reached through `crate::<suite>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, describe_execution, start_execution, string, Emulator,
};

/// A child that finishes at once, so a read of it carries both instants.
const CHILD: &str = r#"{"StartAt":"Done","States":{"Done":{"Type":"Pass","End":true}}}"#;

/// How often a run is looked at again, and how long it is waited for at all. The wait is
/// for the CONDITION — the run leaving `RUNNING` — so the deadline is generous and nothing
/// here measures how fast the host is.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`].
const DEADLINE: Duration = Duration::from_secs(120);

/// The record of `execution_arn` once it has left `RUNNING`.
async fn settled(emulator: &Emulator, case: &str, execution_arn: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_execution(emulator, execution_arn).await;
        if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {execution_arn} to reach a terminal status, got {described:?}"
        );
        ::tokio::time::sleep(POLL).await;
    }
}

/// Run one parent whose single `Task` state names `resource` with `parameters`, and answer
/// the document that task reported.
async fn task_result(
    emulator: &Emulator,
    case: &str,
    name: &str,
    resource: &str,
    parameters: Value,
    input: &str,
) -> Value {
    let definition = json!({
        "StartAt": "Call",
        "States": {
            "Call": { "Type": "Task", "Resource": resource, "Parameters": parameters, "End": true }
        }
    })
    .to_string();
    let machine = create_machine(emulator, name, &definition).await;
    let execution = start_execution(emulator, &machine, "only", input).await;
    let described = settled(emulator, case, &execution).await;
    assert_eq!(
        described.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected the task's call to be served, got {described:?}"
    );
    serde_json::from_str(&string(&described, "output"))
        .unwrap_or_else(|why| panic!("case {case:?}: the reported output is JSON: {why}"))
}

/// Whether `text` is the ISO 8601 UTC instant with a three-digit fraction this service
/// writes: `<YYYY>-<MM>-<DD>T<hh>:<mm>:<ss>.<mmm>Z`, read byte by byte so the shape is
/// checked rather than matched loosely.
fn is_iso_8601_with_millis(text: &str) -> bool {
    // (the position, the byte the form writes there); every other position is a digit.
    const SEPARATORS: [(usize, u8); 6] = [
        (4, b'-'),
        (7, b'-'),
        (10, b'T'),
        (13, b':'),
        (16, b':'),
        (19, b'.'),
    ];
    const LENGTH: usize = 24;
    let bytes = text.as_bytes();
    if bytes.len() != LENGTH || bytes.last() != Some(&b'Z') {
        return false;
    }
    bytes.iter().enumerate().all(|(at, byte)| {
        match SEPARATORS.iter().find(|(position, _)| *position == at) {
            Some((_, separator)) => byte == separator,
            None => at == LENGTH - 1 || byte.is_ascii_digit(),
        }
    })
}

/// The member `member` of `reported`, required to be the ISO 8601 instant the AWS SDK
/// family renders.
fn assert_rendered_as_text(case: &str, reported: &Value, member: &str) {
    let held = reported
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: expected the member {member:?} in {reported}"));
    let text = held.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: expected {member:?} to be an ISO 8601 string, got {held} in {reported}"
        )
    });
    assert!(
        is_iso_8601_with_millis(text),
        "case {case:?}: expected {member:?} to be <YYYY>-<MM>-<DD>T<hh>:<mm>:<ss>.<mmm>Z, got \
         {text:?}"
    );
}

/// The same member, required to be the whole number of epoch milliseconds the optimized
/// family's SDK response carries.
fn assert_rendered_as_epoch_millis(case: &str, reported: &Value, member: &str) {
    let held = reported
        .get(member)
        .unwrap_or_else(|| panic!("case {case:?}: expected the member {member:?} in {reported}"));
    let millis = held.as_i64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member:?} to be epoch milliseconds, got {held}")
    });
    // Whole milliseconds, not seconds: an instant of this decade is past this many of them,
    // which is what tells the two units apart whatever the clock reads.
    const AFTER_2001: i64 = 1_000_000_000_000;
    assert!(
        millis > AFTER_2001,
        "case {case:?}: expected {member:?} in whole epoch milliseconds, got {millis}"
    );
}

/// An AWS SDK integration's result carries each timestamp member as the ISO 8601 text the
/// family renders, for the start of an execution and for the read of one alike.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_aws_sdk_integrations_result_carries_its_instants_as_iso_8601() {
    let emulator = Emulator::new();
    let child = create_machine(&emulator, "sdk-instant-child", CHILD).await;

    // The start: `StartExecution` answers the execution's ARN and the instant it started.
    let case = "the start of a child execution through the AWS SDK family";
    let started = task_result(
        &emulator,
        case,
        "sdk-instant-start",
        "arn:aws:states:::aws-sdk:sfn:startExecution",
        json!({ "StateMachineArn": child }),
        "{}",
    )
    .await;
    assert_rendered_as_text(case, &started, "StartDate");
    let child_execution = string(&started, "ExecutionArn");

    // The read of that same child, once it has finished, so the answer carries the instant
    // it stopped at beside the one it started at.
    settled(&emulator, case, &child_execution).await;
    let case = "the read of that execution through the same family";
    let read = task_result(
        &emulator,
        case,
        "sdk-instant-describe",
        "arn:aws:states:::aws-sdk:sfn:describeExecution",
        json!({ "ExecutionArn.$": "$.executionArn" }),
        &json!({ "executionArn": child_execution.clone() }).to_string(),
    )
    .await;
    for member in ["StartDate", "StopDate"] {
        assert_rendered_as_text(case, &read, member);
    }
    assert_eq!(
        read.get("Status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected the child's own status beside its instants, got {read}"
    );
}

/// The OPTIMIZED integration of the same operations reports the same instants as the whole
/// epoch milliseconds its SDK response carries: the form is the FAMILY's, not the
/// operation's.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_optimized_integrations_result_carries_its_instants_in_epoch_millis() {
    let emulator = Emulator::new();
    let child = create_machine(&emulator, "optimized-instant-child", CHILD).await;

    let case = "the optimized start of a child execution";
    let started = task_result(
        &emulator,
        case,
        "optimized-instant-start",
        "arn:aws:states:::states:startExecution",
        json!({ "StateMachineArn": child, "Input": {} }),
        "{}",
    )
    .await;
    assert_rendered_as_epoch_millis(case, &started, "StartDate");

    // And the report the run-a-job pattern answers for a child it ran to completion, whose
    // every instant is the same family's.
    let express = string(
        &emulator
            .ok(
                "CreateStateMachine",
                &json!({
                    "name": "optimized-instant-express",
                    "definition": CHILD,
                    "roleArn": crate::state_machine_lifecycle::ROLE_ARN,
                    "type": "EXPRESS",
                }),
            )
            .await,
        "stateMachineArn",
    );
    let case = "the run-a-job report of an Express child";
    let reported = task_result(
        &emulator,
        case,
        "optimized-instant-sync",
        "arn:aws:states:::states:startExecution.sync:2",
        json!({ "StateMachineArn": express, "Input": {} }),
        "{}",
    )
    .await;
    for member in ["StartDate", "StopDate"] {
        assert_rendered_as_epoch_millis(case, &reported, member);
    }
}
