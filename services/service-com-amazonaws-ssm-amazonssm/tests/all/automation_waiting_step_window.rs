// SPDX-License-Identifier: CC0-1.0

//! The WINDOW a step that waits for a caller is held to, end to end.
//!
//! RULE under test: **"The timeout seconds of the step" (`StepExecution$TimeoutSeconds`) is a
//! window on the STEP, so it closes whatever that step is waiting for — including a caller. An
//! `aws:pause` or `aws:approve` step nobody answers inside its own `timeoutSeconds` has
//! outlived its window: the step ends `TimedOut`, the execution ends `TimedOut` with it when
//! that step is critical, and the step after it is never run. A step still inside its window
//! stays `Waiting`, and a step that declares no window waits for its caller indefinitely.**
//!
//! Why it matters beyond the status: an approval or a pause nobody answers would otherwise park
//! an automation for ever — the terminal status a client watches for never arrives, and a
//! signal sent afterwards cannot be told from one sent while the run was parked.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — and reads the execution back
//! through `GetAutomationExecution`.
//!
//! Nothing here waits for a span or asserts how fast the host runs. The window a waiting step is
//! held to closes in HOST time (the execution's own clock carries no instant of a step that is
//! waiting for another party), so a case that asserts what outliving it does moves that stored
//! instant into the past through the service's own state ([`close_open_windows`]) — the same way
//! the sibling suite `automation_step_timeouts.rs` reaches a window it would otherwise have to
//! wait for.
//!
//! The rows differ along what the rule generalises over: WHICH action waits for the caller
//! (`aws:pause` and `aws:approve`), how long the window is, and what the step's flow members say
//! (the default, which is critical and aborts, and a step the runbook continues past).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{pick_up, read, runbook, started, step, text};
use crate::parameter_store::{call, error_code, error_message, router_with_engine, ACCOUNT, REGION};

/// The modelled error class a signal the execution's status does not admit is refused with
/// (`smithy_query(query="operation",operation="SendAutomationSignal")`).
const INVALID_SIGNAL: &str = "InvalidAutomationSignalException";

/// Move the instant every OPEN step's own `timeoutSeconds` window closes at into the past.
///
/// The window is an instant this service holds on the step it opened
/// (`automation::StepExecutionRecord::timeout_at`) and it closes in host time, so a case that
/// asserts what outliving it does reaches that instant through the store rather than sleeping
/// for the span the runbook declared.
fn close_open_windows(engine: &Arc<engine::InMemoryEngine>) {
    let long_ago = SystemTime::now() - Duration::from_secs(3_600);
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held != REGION {
            continue;
        }
        for step in execution.steps.iter_mut() {
            if step.timeout_at.is_some() {
                step.timeout_at = Some(long_ago);
            }
        }
    }
}

/// A runbook whose first step WAITS FOR A CALLER — `aws:pause` or `aws:approve` — with the
/// window and the flow members a row declares, followed by a step that runs after it.
fn waiting_runbook(action: &str, window: Option<i64>, flow: &Value) -> Value {
    let inputs = if action == "aws:approve" {
        json!({
            "Approvers": [format!("arn:aws:iam::{ACCOUNT}:role/release-approver")],
            "MinRequiredApprovals": 1,
        })
    } else {
        json!({})
    };
    let mut gate = json!({ "name": "gate", "action": action, "inputs": inputs });
    if let Some(window) = window {
        gate["timeoutSeconds"] = json!(window);
    }
    for (member, value) in flow.as_object().cloned().unwrap_or_default() {
        gate[member] = value;
    }
    json!({
        "schemaVersion": "0.3",
        "mainSteps": [
            gate,
            {"name": "after", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    })
}

/// A runbook name a row's case can be told apart by.
fn runbook_name(prefix: &str, case: &str) -> String {
    format!(
        "{prefix}-{}",
        case.chars()
            .map(|letter| {
                if letter.is_ascii_alphanumeric() {
                    letter
                } else {
                    '-'
                }
            })
            .collect::<String>()
    )
}

/// Start `content` and carry it to the step that waits, answering the execution id.
async fn parked(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    content: &Value,
) -> String {
    runbook(router, name, content).await;
    let id = started(router, case, &json!({"DocumentName": name})).await;
    // An automation is `Pending` until the service picks it up, which is this emulator's own
    // span: a case reaches that instant through the store rather than sleeping for it.
    pick_up(engine);
    let waiting = read(router, case, &id).await;
    assert_eq!(
        text(&waiting, "AutomationExecutionStatus"),
        "Waiting",
        "case {case:?}: expected the execution to be waiting for the caller, got {waiting}"
    );
    assert_eq!(
        text(&step(&waiting, "gate"), "StepStatus"),
        "Waiting",
        "case {case:?}: expected the gate step itself to be waiting, got {waiting}"
    );
    assert_eq!(
        text(&step(&waiting, "after"), "StepStatus"),
        "Pending",
        "case {case:?}: expected the step after the gate not to have run, got {waiting}"
    );
    id
}

/// RULE: a step waiting for a caller past its own `timeoutSeconds` ends `TimedOut`, and what
/// that does to the automation is what the step's own flow members say.
#[tokio::test]
async fn a_waiting_step_past_its_window_times_the_automation_out() {
    let (router, engine) = router_with_engine();

    // (case, the action that waits, the window it declares, its flow members, the status the
    //  execution ends at, the status the step after the gate reports)
    let rows: Vec<(&str, &str, i64, Value, &str, &str)> = vec![
        (
            "a pause left unanswered, with the default flow members",
            "aws:pause",
            30,
            json!({}),
            "TimedOut",
            "Pending",
        ),
        (
            "a pause with a window of one second",
            "aws:pause",
            1,
            json!({}),
            "TimedOut",
            "Pending",
        ),
        (
            "a pause with a window of an hour",
            "aws:pause",
            3_600,
            json!({}),
            "TimedOut",
            "Pending",
        ),
        (
            "a pause the runbook continues past",
            "aws:pause",
            30,
            json!({"onFailure": "Continue"}),
            "Success",
            "Success",
        ),
        (
            "an approval nobody answers",
            "aws:approve",
            30,
            json!({}),
            "TimedOut",
            "Pending",
        ),
    ];

    for (case, action, window, flow, expected, expected_after) in rows {
        let name = runbook_name("Window", case);
        let content = waiting_runbook(action, Some(window), &flow);
        let id = parked(&router, &engine, case, &name, &content).await;

        // The window closes in host time, which the case reaches through the store.
        close_open_windows(&engine);
        let ended = read(&router, case, &id).await;
        assert_eq!(
            text(&ended, "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the execution to end {expected}, got {ended}"
        );
        assert_eq!(
            text(&step(&ended, "gate"), "StepStatus"),
            "TimedOut",
            "case {case:?}: expected the step that outlived its window to report TimedOut, got \
             {ended}"
        );
        assert_eq!(
            text(&step(&ended, "after"), "StepStatus"),
            expected_after,
            "case {case:?}: expected the step after it to report {expected_after}, got {ended}"
        );
    }
}

/// RULE, the other side: a step still INSIDE its window is waiting, and one that declares no
/// window waits for its caller however long that takes — so the rows above are the window at
/// work rather than every pause ending.
#[tokio::test]
async fn a_waiting_step_inside_its_window_is_still_waiting() {
    let (router, engine) = router_with_engine();

    // (case, the window the gate declares)
    let rows: Vec<(&str, Option<i64>)> = vec![
        ("a pause well inside an hour-long window", Some(3_600)),
        ("a pause that declares no window at all", None),
    ];

    for (case, window) in rows {
        let name = runbook_name("Inside", case);
        let content = waiting_runbook("aws:pause", window, &json!({}));
        let id = parked(&router, &engine, case, &name, &content).await;

        // Read it again: nothing has moved, so nothing has closed.
        let still = read(&router, case, &id).await;
        assert_eq!(
            text(&still, "AutomationExecutionStatus"),
            "Waiting",
            "case {case:?}: expected the execution to be waiting still, got {still}"
        );
        assert_eq!(
            text(&step(&still, "gate"), "StepStatus"),
            "Waiting",
            "case {case:?}: expected the gate step to be waiting still, got {still}"
        );
    }
}

/// RULE, what a caller is told afterwards: a `Resume` sent to the run the window ended is
/// refused for the STATUS it is in — the status this emulator's own state holds — so a signal
/// sent after the window closed can be told from one sent while the run was parked.
#[tokio::test]
async fn a_resume_after_the_window_closed_is_refused_for_the_status() {
    let (router, engine) = router_with_engine();
    let case = "a resume sent after the pause timed out";
    let name = runbook_name("Resume", case);
    let content = waiting_runbook("aws:pause", Some(30), &json!({}));
    let id = parked(&router, &engine, case, &name, &content).await;

    // A `Resume` while the run is parked is the signal the state admits: it releases the gate,
    // which is what makes the refusal below a statement about the STATUS and not about Resume.
    // "One StepName is required when signal type is Resume", so the signal names the step it
    // resumes at.
    let (status, released) = call(
        &router,
        "SendAutomationSignal",
        &json!({
            "AutomationExecutionId": id,
            "SignalType": "Resume",
            "Payload": {"StepName": ["gate"]},
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected a Resume of the parked run to be served, got {status} \
         with {released}"
    );

    // ... and the same signal sent to a run its window ended is refused, naming the status.
    let timed_out = runbook_name("Resume-timed-out", case);
    let other = parked(&router, &engine, case, &timed_out, &content).await;
    close_open_windows(&engine);
    let ended = read(&router, case, &other).await;
    assert_eq!(
        text(&ended, "AutomationExecutionStatus"),
        "TimedOut",
        "case {case:?}: expected the run to have ended TimedOut, got {ended}"
    );
    let (status, refused) = call(
        &router,
        "SendAutomationSignal",
        &json!({
            "AutomationExecutionId": other,
            "SignalType": "Resume",
            "Payload": {"StepName": ["gate"]},
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, INVALID_SIGNAL),
        "case {case:?}: expected the signal to be refused, got {status} with {refused}"
    );
    assert_eq!(
        error_message(&refused),
        format!(
            "Failed to process signal Resume, automation {other} is in TimedOut status. Resume \
             signal can only be sent to automations in Waiting status."
        ),
        "case {case:?}: expected the refusal to name the status and the rule, got {refused}"
    );
}
