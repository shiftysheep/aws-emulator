// SPDX-License-Identifier: CC0-1.0

//! What a `aws:waitForAwsResourceProperty` step's verdict reads as in EVERY report of it.
//!
//! RULE under test: **a wait step is decided by the property it reads — the step succeeds the
//! moment the value at its `PropertySelector` is one of its `DesiredValues`, and its
//! `timeoutSeconds` only ends a wait that value never satisfies — and the one verdict it
//! reached is what `GetAutomationExecution`, `DescribeAutomationStepExecutions` and the
//! `ExecutionStatus`-filtered `DescribeAutomationExecutions` all report, a timed-out step
//! reporting a window that spans at least the `timeoutSeconds` it declared.**
//!
//! Why it matters: a runbook that gates on a resource reaching a state is useless unless the
//! satisfied gate is let through, and unless a caller can tell a condition that was never met
//! from a wait that was never evaluated. The three reports are the only way a client sees
//! which of the two happened, so they have to agree.
//!
//! The rows differ along what the rule generalises over: whether the watched property is at a
//! desired value, how many desired values the step declares and which of them is matched, and
//! how long a window the step declares (so what ends an unmet wait is the step's OWN stated
//! window, not one span the service picked). Each run watches a parameter of its own, named
//! through a document parameter, so one runbook per row is pointed at the resource that row
//! is about.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — and the property each step
//! reads is read through the API the step names, over the emulator's own in-process callback.
//! An automation is `Pending` until the service picks it up, so the cases move the clock to
//! that instant through the service's own state (`automation_step_actions::pick_up`) rather
//! than sleeping for it, and then read the execution until it has come to rest.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{at_rest, listed_executions, pick_up, runbook, started, text};
use crate::parameter_store::{call, router_with_engine};

/// The action every step below declares (`StepExecution$Action`, `@pattern
/// ^aws:[a-zA-Z]{3,40}$`).
const WAIT_ACTION: &str = "aws:waitForAwsResourceProperty";

/// The name every runbook below gives its single step.
const STEP_NAME: &str = "awaitReady";

/// Instants are reported as epoch seconds truncated to the millisecond (`state::wire_instant`),
/// so a span computed from two of them can read one millisecond short of the span that really
/// passed.
const INSTANT_RESOLUTION_SECONDS: f64 = 0.001;

/// Store `value` in `name`, asserting the write succeeded.
async fn put(router: &MultiServiceRouter, name: &str, value: &str) {
    let (status, stored) = call(
        router,
        "PutParameter",
        &json!({"Name": name, "Value": value, "Type": "String", "Overwrite": true}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the parameter {name} must be stored first, got {status} with {stored:?}"
    );
}

/// The `StepExecutions` `DescribeAutomationStepExecutions` reports for one execution, whole —
/// the pairs helper beside it (`automation_step_actions::step_report`) answers names and
/// statuses, and the cases below read the window and the declaration of the step too.
async fn described_steps(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Vec<Value> {
    let (status, response) = call(
        router,
        "DescribeAutomationStepExecutions",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAutomationStepExecutions, got {status} \
         with {response}"
    );
    response["StepExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One row: what the watched parameter holds, what the step accepts, the window the step
/// declares, and the verdict the run must come to.
struct Row {
    case: &'static str,
    /// The value stored in the parameter this run watches.
    held: &'static str,
    /// The step's `DesiredValues`.
    desired: Vec<&'static str>,
    /// The step's `timeoutSeconds`.
    timeout: i64,
    /// The `AutomationExecutionStatus` (and `StepStatus`) the run must end at.
    expected: &'static str,
}

/// A runbook of one wait step over a parameter the caller names, with `desired` as the values
/// it accepts and `timeout` as its window.
fn wait_runbook(desired: &[&str], timeout: i64) -> Value {
    json!({
        "schemaVersion": "0.3",
        "parameters": { "Watched": { "type": "String" } },
        "mainSteps": [{
            "name": STEP_NAME,
            "action": WAIT_ACTION,
            "timeoutSeconds": timeout,
            "inputs": {
                "Service": "ssm",
                "Api": "GetParameter",
                "Name": "{{ Watched }}",
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": desired,
            },
        }],
    })
}

/// A wait step's verdict is the property's, the timeout is only the fallback, and every report
/// of the run states the same verdict.
#[tokio::test]
async fn a_wait_step_reports_one_verdict_through_every_report_of_it() {
    let (router, engine) = router_with_engine();

    let rows = [
        Row {
            case: "a property already at the one value the step waits for",
            held: "ready",
            desired: vec!["ready"],
            timeout: 2,
            expected: "Success",
        },
        Row {
            case: "a property already at the last of several values the step waits for",
            held: "ready",
            desired: vec!["starting", "pending", "ready"],
            timeout: 4,
            expected: "Success",
        },
        Row {
            case: "a property that never reaches the one value the step waits for",
            held: "pending",
            desired: vec!["ready"],
            timeout: 1,
            expected: "TimedOut",
        },
        Row {
            case: "a property that never reaches any of several values the step waits for",
            held: "pending",
            desired: vec!["ready", "done"],
            timeout: 3,
            expected: "TimedOut",
        },
    ];

    // The ids each verdict was reached by, so the status-filtered listing is read against
    // every run of the table at once rather than one of them.
    let mut succeeded: Vec<String> = Vec::new();
    let mut timed_out: Vec<String> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        let Row {
            case,
            held,
            desired,
            timeout,
            expected,
        } = row;
        let watched = format!("/wait-verdict/watched-{index}");
        put(&router, &watched, held).await;
        let name = format!("WaitVerdict-{index}");
        runbook(&router, &name, &wait_runbook(desired, *timeout)).await;

        let id = started(
            &router,
            case,
            &json!({"DocumentName": name, "Parameters": {"Watched": [watched]}}),
        )
        .await;
        pick_up(&engine);
        let execution = at_rest(&router, case, &id).await;

        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            *expected,
            "case {case:?}: expected the run to end {expected}, got {execution}"
        );

        // The step report states the same verdict, for that one step and no other.
        let steps = described_steps(&router, case, &id).await;
        let reported: Vec<(String, String)> = steps
            .iter()
            .map(|step| (text(step, "StepName"), text(step, "StepStatus")))
            .collect();
        assert_eq!(
            reported,
            vec![(STEP_NAME.to_string(), (*expected).to_string())],
            "case {case:?}: expected the step report to be exactly the one wait step at \
             {expected}, got {reported:?}"
        );

        let step = &steps[0];
        assert_eq!(
            (text(step, "Action"), step["TimeoutSeconds"].as_i64()),
            (WAIT_ACTION.to_string(), Some(*timeout)),
            "case {case:?}: expected the step to report the action and the window the runbook \
             declared, got {step}"
        );

        // A step that has ended reports both ends of the window it ran in.
        let started_at = step["ExecutionStartTime"].as_f64();
        let ended_at = step["ExecutionEndTime"].as_f64();
        let (Some(started_at), Some(ended_at)) = (started_at, ended_at) else {
            panic!("case {case:?}: expected the ended step to report both instants, got {step}");
        };
        if *expected == "TimedOut" {
            // What ended the step is the window the runbook gave it, so the window it reports
            // cannot be shorter than the one it declared.
            let spanned = ended_at - started_at;
            let least = *timeout as f64 - INSTANT_RESOLUTION_SECONDS;
            assert!(
                spanned >= least,
                "case {case:?}: expected the timed-out step to span at least its \
                 timeoutSeconds of {timeout}, got {spanned} seconds from {step}"
            );
            timed_out.push(id.clone());
        } else {
            assert!(
                ended_at >= started_at,
                "case {case:?}: expected the step to end no earlier than it started, got \
                 {started_at} to {ended_at} from {step}"
            );
            succeeded.push(id.clone());
        }
    }

    // Neither verdict is empty, or the rows above would not have told the two apart.
    assert!(
        !succeeded.is_empty() && !timed_out.is_empty(),
        "the table must cover both verdicts, got {succeeded:?} succeeded and {timed_out:?} \
         timed out"
    );

    // ... and the status-filtered listing reports exactly the runs that reached each verdict.
    for (status, expected_ids) in [("Success", &succeeded), ("TimedOut", &timed_out)] {
        let case = format!("the {status} filter");
        let mut listed: Vec<String> = listed_executions(&router, &case, "ExecutionStatus", status)
            .await
            .iter()
            .map(|row| text(row, "AutomationExecutionId"))
            .collect();
        listed.sort();
        let mut wanted = expected_ids.clone();
        wanted.sort();
        assert_eq!(
            listed, wanted,
            "case {case:?}: expected the {status} filter to list exactly the runs that reached \
             it, got {listed:?}"
        );
    }
}
