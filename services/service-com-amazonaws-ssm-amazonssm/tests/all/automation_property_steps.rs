// SPDX-License-Identifier: CC0-1.0

//! The two Automation step actions that read ONE property of ONE resource, end to end: the
//! `aws:assertAwsResourceProperty` step that asserts it and the
//! `aws:waitForAwsResourceProperty` step that waits for it.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — and the property each
//! step reads is read through the API the step names, over the emulator's own in-process
//! callback, so what a step asserts is state a client really stored.
//!
//! The rules under test:
//!
//! * an `aws:assertAwsResourceProperty` step CALLS the `Service`/`Api` it names with the
//!   step's other inputs as that API's parameters, reads the value at its
//!   `PropertySelector`, and succeeds when that value is among its `DesiredValues` — and
//!   FAILS, with the property mismatch Systems Manager words and the verification details
//!   that go with it, when it is not;
//! * an `aws:waitForAwsResourceProperty` step reads the same way but WAITS: the execution
//!   stays `InProgress` and the steps after it `Pending` until the property is at a desired
//!   value, and it reaches `Success` once a client has put it there;
//! * a step whose call the API REFUSES fails while that call was being invoked: the refusal
//!   the called service worded is what its `FailureMessage` carries and what its
//!   `FailureDetails` report under `VerificationErrorMessage`, classified as a failure of the
//!   action rather than of a condition the step verified.
//!
//! An automation is `Pending` until the service picks it up, so the cases move the clock to
//! that instant through the service's own state (`automation_step_actions::pick_up`) rather
//! than sleeping for it, and then read the execution until it has come to rest.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{
    at_rest, listed_executions, pick_up, runbook, started, step, text,
};
use crate::parameter_store::{call, router_with_engine};

/// The parameter every case below reads the property of.
const GATE_PARAMETER: &str = "/property/gate";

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

/// Read one execution back.
async fn read(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Value {
    let (status, response) = call(
        router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAutomationExecution, got {status} with \
         {response:?}"
    );
    response["AutomationExecution"].clone()
}

/// A runbook of one property step named `action`, followed by a step that runs after it.
fn property_runbook(action: &str, inputs: Value) -> Value {
    json!({
        "schemaVersion": "0.3",
        "mainSteps": [
            {"name": "confirm", "action": action, "inputs": inputs},
            {"name": "after", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    })
}

/// A document name for one row of a table ([`CreateDocument`]'s `Name` pattern).
fn document_name(prefix: &str, case: &str) -> String {
    let case: String = case
        .chars()
        .map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' })
        .collect();
    format!("{prefix}-{case}")
}

/// One row of the assertion table: the step's inputs, the value the gate holds when it runs,
/// and what the execution must come to.
struct AssertRow {
    case: &'static str,
    /// The value stored in [`GATE_PARAMETER`] before the automation starts.
    held: &'static str,
    /// The step's inputs beside `Service` and `Api`.
    inputs: Value,
    /// The status the execution must end at.
    status: &'static str,
    /// The `FailureMessage` the failing step must carry, when it fails.
    failure: Option<String>,
    /// The `FailureDetails$FailureType` that failure must be classified as: a step whose own
    /// condition did not hold is a `Verification` failure, and one whose call the API REFUSED
    /// is a failure of the action that was being invoked.
    failure_type: &'static str,
}

/// An `aws:assertAwsResourceProperty` step succeeds when the property it reads is at one of
/// its `DesiredValues`, and fails with the mismatch when it is not.
#[tokio::test]
async fn an_assert_property_step_decides_on_the_property_it_reads() {
    let (router, engine) = router_with_engine();

    // Systems Manager wraps what the action came to in its own sentence, so the mismatch
    // keeps its own full stop inside that wrapping.
    let mismatch = |held: &str, desired: &str| {
        Some(format!(
            "Step fails when it is Execute/Cancelling action. Property value '{held}' from the \
             API output is not in the desired values. Desired values: [{desired}].. Please refer \
             to Automation Service Troubleshooting Guide for more diagnosis details."
        ))
    };

    // One row per axis the rule generalises over: how many desired values there are, which
    // of them the held value matches, whether it matches at all, which member of the answer
    // the selector names, and a call the API refuses.
    let rows = vec![
        AssertRow {
            case: "the one value the step desires",
            held: "ready",
            inputs: json!({
                "Name": GATE_PARAMETER,
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["ready"],
            }),
            status: "Success",
            failure: None,
            failure_type: "",
        },
        AssertRow {
            case: "the last of several values the step desires",
            held: "ready",
            inputs: json!({
                "Name": GATE_PARAMETER,
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["starting", "waiting", "ready"],
            }),
            status: "Success",
            failure: None,
            failure_type: "",
        },
        AssertRow {
            case: "another member of the same answer",
            held: "ready",
            inputs: json!({
                "Name": GATE_PARAMETER,
                "PropertySelector": "$.Parameter.Type",
                "DesiredValues": ["String"],
            }),
            status: "Success",
            failure: None,
            failure_type: "",
        },
        AssertRow {
            case: "a value outside the one the step desires",
            held: "observed-blue",
            inputs: json!({
                "Name": GATE_PARAMETER,
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["wanted-green"],
            }),
            status: "Failed",
            failure: mismatch("observed-blue", "'wanted-green'"),
            failure_type: "Verification",
        },
        AssertRow {
            case: "a value outside several the step desires",
            held: "observed-blue",
            inputs: json!({
                "Name": GATE_PARAMETER,
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["wanted-green", "wanted-red"],
            }),
            status: "Failed",
            failure: mismatch("observed-blue", "'wanted-green', 'wanted-red'"),
            failure_type: "Verification",
        },
        AssertRow {
            case: "a selector the answer holds no value at",
            held: "ready",
            inputs: json!({
                "Name": GATE_PARAMETER,
                "PropertySelector": "$.Parameter.Absent",
                "DesiredValues": ["ready"],
            }),
            status: "Failed",
            failure: None,
            failure_type: "",
        },
        AssertRow {
            case: "a call the API refuses",
            held: "ready",
            inputs: json!({
                "Name": "/property/absent",
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["ready"],
            }),
            status: "Failed",
            failure: Some(
                "Step fails when it is Execute/Cancelling action. An error occurred \
                 (ParameterNotFound) when calling the GetParameter operation: . Please refer to \
                 Automation Service Troubleshooting Guide for more diagnosis details."
                    .to_string(),
            ),
            failure_type: "Action",
        },
    ];

    for AssertRow {
        case,
        held,
        inputs,
        status: expected,
        failure,
        failure_type,
    } in rows
    {
        put(&router, GATE_PARAMETER, held).await;
        let name = document_name("Assert", case);
        let mut step_inputs = inputs.as_object().cloned().unwrap_or_default();
        step_inputs.insert("Service".to_string(), json!("ssm"));
        step_inputs.insert("Api".to_string(), json!("GetParameter"));
        runbook(
            &router,
            &name,
            &property_runbook("aws:assertAwsResourceProperty", Value::Object(step_inputs)),
        )
        .await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;
        pick_up(&engine);
        let execution = at_rest(&router, case, &id).await;

        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the execution to end {expected}, got {execution}"
        );
        let confirm = step(&execution, "confirm");
        assert_eq!(
            text(&confirm, "StepStatus"),
            expected,
            "case {case:?}: expected the assertion step to end {expected}, got {confirm}"
        );
        if let Some(failure) = failure {
            assert_eq!(
                text(&confirm, "FailureMessage"),
                failure,
                "case {case:?}: expected the step to report the mismatch Systems Manager words, \
                 got {confirm}"
            );
            let reported = failure
                .trim_start_matches("Step fails when it is Execute/Cancelling action. ")
                .trim_end_matches(
                    ". Please refer to Automation Service Troubleshooting Guide for more \
                     diagnosis details.",
                );
            // A step whose own condition did not hold records that mismatch and nothing else;
            // one whose call was REFUSED records the call it made beside the refusal. The
            // refused row's `ExceptionMessage` is EMPTY because that is what the called service
            // worded: Parameter Store's `ParameterNotFound` answer carries a code and no
            // message, and the member reports the message that service sent rather than one
            // composed here.
            let expected_details = if failure_type == "Action" {
                json!({
                    "VerificationErrorMessage": [reported],
                    "ExceptionMessage": [""],
                    "ServiceName": ["ssm"],
                    "APIName": ["GetParameter"],
                    "StatusCode": ["400"],
                })
            } else {
                json!({"VerificationErrorMessage": [reported]})
            };
            assert_eq!(
                confirm["FailureDetails"],
                json!({
                    "FailureStage": "Invocation",
                    "FailureType": failure_type,
                    "Details": expected_details,
                }),
                "case {case:?}: expected the failure classified {failure_type}, got {confirm}"
            );
        }
    }
}

/// An `aws:waitForAwsResourceProperty` step holds the execution `InProgress` until the
/// property it reads is at one of its `DesiredValues`, and the steps after it stay `Pending`
/// meanwhile.
#[tokio::test]
async fn a_wait_for_property_step_holds_the_execution_until_the_property_matches() {
    let (router, engine) = router_with_engine();
    put(&router, GATE_PARAMETER, "closed").await;

    let name = "WaitForProperty";
    runbook(
        &router,
        name,
        &property_runbook(
            "aws:waitForAwsResourceProperty",
            json!({
                "Service": "ssm",
                "Api": "GetParameter",
                "Name": GATE_PARAMETER,
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["open"],
            }),
        ),
    )
    .await;
    let case = "a wait released by a later write";
    let id = started(&router, case, &json!({"DocumentName": name})).await;
    pick_up(&engine);

    // The property is not at a desired value, so the wait holds: the execution is running,
    // the wait step is running, and nothing after it has started.
    let waiting = read(&router, case, &id).await;
    assert_eq!(
        (
            text(&waiting, "AutomationExecutionStatus"),
            text(&step(&waiting, "confirm"), "StepStatus"),
            text(&step(&waiting, "after"), "StepStatus"),
        ),
        (
            "InProgress".to_string(),
            "InProgress".to_string(),
            "Pending".to_string()
        ),
        "case {case:?}: expected the wait to hold the execution, got {waiting}"
    );
    // Reading again changes nothing: the wait is a read of the property, not a count.
    let still_waiting = read(&router, case, &id).await;
    assert_eq!(
        text(&still_waiting, "AutomationExecutionStatus"),
        "InProgress",
        "case {case:?}: expected a second read to leave the wait where it was, got \
         {still_waiting}"
    );

    // A client puts the property at a desired value, and the wait is released.
    put(&router, GATE_PARAMETER, "open").await;
    let released = at_rest(&router, case, &id).await;
    assert_eq!(
        (
            text(&released, "AutomationExecutionStatus"),
            text(&step(&released, "confirm"), "StepStatus"),
            text(&step(&released, "after"), "StepStatus"),
        ),
        (
            "Success".to_string(),
            "Success".to_string(),
            "Success".to_string()
        ),
        "case {case:?}: expected the released wait to reach Success, got {released}"
    );
}

/// RULE: a wait step is decided by the PROPERTY it reads, and its `timeoutSeconds` only ends
/// a wait the property never satisfies — so two runs of ONE runbook over the same action
/// diverge on the value the watched resource holds: the run whose property already reads a
/// desired value reaches `Success` as soon as it is picked up, and only the run whose property
/// never reaches one ends `TimedOut` with that step `TimedOut`.
///
/// The rows differ along what the rule generalises over: whether the watched property is at a
/// desired value, how the step's own API parameter was named (a document PARAMETER resolved
/// per run, so the two runs read different resources through one runbook) and whether the
/// step declares a `timeoutSeconds` at all.
#[tokio::test]
async fn a_wait_step_is_decided_by_the_property_and_only_then_by_its_timeout() {
    let (router, engine) = router_with_engine();

    // The two watched parameters one runbook is pointed at per run.
    let ready = "/property/watched-ready";
    let pending = "/property/watched-pending";
    put(&router, ready, "ready").await;
    put(&router, pending, "pending").await;

    // (case, the parameter the run watches, the step's timeoutSeconds, the status the run
    //  must end at, the status its step must end at)
    let rows: Vec<(&str, &str, Option<i64>, &str, &str)> = vec![
        (
            "a parameter that already reads the desired value",
            ready,
            Some(10),
            "Success",
            "Success",
        ),
        (
            "a parameter that never reaches it",
            pending,
            Some(10),
            "TimedOut",
            "TimedOut",
        ),
        (
            "a satisfied wait with no timeoutSeconds of its own",
            ready,
            None,
            "Success",
            "Success",
        ),
    ];

    for (index, (case, watched, timeout, expected_run, expected_step)) in
        rows.into_iter().enumerate()
    {
        let mut wait_step = serde_json::Map::new();
        wait_step.insert("name".to_string(), json!("awaitReady"));
        wait_step.insert("action".to_string(), json!("aws:waitForAwsResourceProperty"));
        if let Some(timeout) = timeout {
            wait_step.insert("timeoutSeconds".to_string(), json!(timeout));
        }
        wait_step.insert(
            "inputs".to_string(),
            json!({
                "Service": "ssm",
                "Api": "GetParameter",
                // The API parameter is named by a document parameter, as a runbook that
                // watches a resource the caller names does.
                "Name": "{{ Watched }}",
                "PropertySelector": "$.Parameter.Value",
                "DesiredValues": ["ready"],
            }),
        );
        let name = format!("WaitWatched-{index}");
        runbook(
            &router,
            &name,
            &json!({
                "schemaVersion": "0.3",
                "parameters": { "Watched": { "type": "String" } },
                "mainSteps": [Value::Object(wait_step)],
            }),
        )
        .await;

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
            expected_run,
            "case {case:?}: expected the run to end {expected_run}, got {execution}"
        );
        assert_eq!(
            text(&step(&execution, "awaitReady"), "StepStatus"),
            expected_step,
            "case {case:?}: expected the wait step to end {expected_step}, got {execution}"
        );
    }
}

/// RULE (the same rule, over TWO runs of ONE runbook started together): what a wait step
/// comes to is a fact about the run's OWN watched property — so a satisfied run reaches
/// `Success` while its twin, started from the same document against a property that never
/// reaches a desired value, is the only one that ends `TimedOut` and the only one the
/// `ExecutionStatus` filter lists under that status.
#[tokio::test]
async fn two_runs_of_one_wait_runbook_are_decided_separately() {
    let (router, engine) = router_with_engine();

    let ready = "/property/twin-ready";
    let pending = "/property/twin-pending";
    put(&router, ready, "ready").await;
    put(&router, pending, "pending").await;

    let name = "WaitTwins";
    runbook(
        &router,
        name,
        &json!({
            "schemaVersion": "0.3",
            "parameters": { "Watched": { "type": "String" } },
            "mainSteps": [{
                "name": "awaitReady",
                "action": "aws:waitForAwsResourceProperty",
                "timeoutSeconds": 10,
                "inputs": {
                    "Service": "ssm",
                    "Api": "GetParameter",
                    "Name": "{{ Watched }}",
                    "PropertySelector": "$.Parameter.Value",
                    "DesiredValues": ["ready"],
                },
            }],
        }),
    )
    .await;

    // Both runs are started BEFORE either is read, so neither run's outcome can be the
    // other's.
    let satisfied = started(
        &router,
        "the satisfied twin",
        &json!({"DocumentName": name, "Parameters": {"Watched": [ready]}}),
    )
    .await;
    let unmet = started(
        &router,
        "the unmet twin",
        &json!({"DocumentName": name, "Parameters": {"Watched": [pending]}}),
    )
    .await;
    pick_up(&engine);

    let satisfied_run = at_rest(&router, "the satisfied twin", &satisfied).await;
    assert_eq!(
        text(&satisfied_run, "AutomationExecutionStatus"),
        "Success",
        "case \"the satisfied twin\": the run whose parameter already reads the desired value \
         must end Success, got {satisfied_run}"
    );
    let unmet_run = at_rest(&router, "the unmet twin", &unmet).await;
    assert_eq!(
        (
            text(&unmet_run, "AutomationExecutionStatus"),
            text(&step(&unmet_run, "awaitReady"), "StepStatus"),
        ),
        ("TimedOut".to_string(), "TimedOut".to_string()),
        "case \"the unmet twin\": only the unmet wait may time out, got {unmet_run}"
    );

    // ... and the status-filtered listing follows the same two verdicts.
    let timed_out: Vec<String> =
        listed_executions(&router, "the status filter", "ExecutionStatus", "TimedOut")
            .await
            .iter()
            .map(|row| text(row, "AutomationExecutionId"))
            .collect();
    assert_eq!(
        timed_out,
        vec![unmet.clone()],
        "case \"the status filter\": expected only the unmet run listed under TimedOut, got \
         {timed_out:?}"
    );
}

/// A wait whose property is ALREADY at a desired value does not hold at all: the one read it
/// makes decides it.
#[tokio::test]
async fn a_wait_for_property_step_already_satisfied_runs_straight_through() {
    let (router, engine) = router_with_engine();

    // (case, the value the gate holds, the values the step waits for)
    let rows = vec![
        ("the one desired value", "open", json!(["open"])),
        ("one of several desired values", "open", json!(["half", "open"])),
    ];

    for (case, held, desired) in rows {
        put(&router, GATE_PARAMETER, held).await;
        let name = document_name("WaitSatisfied", case);
        runbook(
            &router,
            &name,
            &property_runbook(
                "aws:waitForAwsResourceProperty",
                json!({
                    "Service": "ssm",
                    "Api": "GetParameter",
                    "Name": GATE_PARAMETER,
                    "PropertySelector": "$.Parameter.Value",
                    "DesiredValues": desired,
                }),
            ),
        )
        .await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;
        pick_up(&engine);
        let execution = at_rest(&router, case, &id).await;

        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the satisfied wait to reach Success, got {execution}"
        );
    }
}
