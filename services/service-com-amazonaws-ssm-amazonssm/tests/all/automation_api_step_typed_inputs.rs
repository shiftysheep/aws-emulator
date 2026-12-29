// SPDX-License-Identifier: CC0-1.0

//! What an Automation step that carries ANOTHER API's parameters sends that API.
//!
//! RULE under test: **a step whose action calls one Amazon Web Services API —
//! `aws:executeAwsApi` and the two property actions — passes each of its inputs to that API as
//! a value of the TYPE that API's own model declares for the member, so the text a runbook
//! writes for a member declared a boolean is that truth, the text of a number is that number,
//! and ONE value written for a member declared a list is the list naming it.**
//!
//! Why it matters: a runbook is a document of TEXT. Its step inputs are written as strings and
//! every `{{ … }}` reference resolves to the text of what the execution holds, while the called
//! API declares each member of its request as a type — so a runbook that writes
//! `Overwrite: "true"`, or hands one resource id to a list-typed member, is the ordinary way
//! these steps are written. A step whose values travel as the text they were written as is
//! refused by the called service, which fails the step, fails the automation, and leaves the
//! runbook's declared outputs unproduced — so a caller reading the run's `Outputs` learns
//! nothing of what the runbook was written to report.
//!
//! The rows differ along what the rule generalises over: the declared type the value is read as
//! (boolean, number, list), how many values a list-typed member is written with, and the form
//! the runbook wrote it in (text, a value the caller already typed, a list). Every case goes
//! through the front door — `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` — and every
//! value asserted on is read back from Parameter Store's own report of what the call did.

use serde_json::{json, Value};

use crate::automation_step_actions::{at_rest, one_step_runbook, runbook, step, text};
use crate::parameter_store::{call, router};

/// The parameter each case acts on, and the value a client stored in it before the run.
const HELD_PARAMETER: &str = "/typed-inputs/held";
const HELD_VALUE: &str = "held-before-the-run";

/// A parameter name nothing stores, which `GetParameters` answers as an `InvalidParameters`
/// entry — so a list written with several values is observable in the answer itself.
const ABSENT_PARAMETER: &str = "/typed-inputs/absent";

/// One row of the table: the step's inputs as the runbook writes them, the outputs it selects,
/// and what those outputs must come to once the called API has been given the values its own
/// model declares.
struct TypedRow {
    case: &'static str,
    /// The `Api` the step calls.
    api: &'static str,
    /// The parameters the step declares beside `Service` and `Api`, as the runbook writes them.
    parameters: Value,
    /// The outputs the step declares.
    outputs: Value,
    /// The step's `Outputs` as the report must carry them.
    expected: Value,
}

/// RULE: every input of such a step reaches the called API as the type that API declares, so
/// the step succeeds and reports what the call really answered.
#[tokio::test]
async fn a_step_input_reaches_the_called_api_as_the_type_it_declares() {
    let router = router();
    let (status, stored) = call(
        &router,
        "PutParameter",
        &json!({"Name": HELD_PARAMETER, "Value": HELD_VALUE, "Type": "String"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "the parameter the rows act on must be stored first, got {status} with {stored}"
    );

    let rows = vec![
        TypedRow {
            case: "a boolean member written as text",
            api: "PutParameter",
            // `PutParameter$Overwrite` is declared a boolean, and this runbook writes the text
            // of a truth for it — which is how a runbook writes one.
            parameters: json!({
                "Name": HELD_PARAMETER,
                "Value": "written-over",
                "Type": "String",
                "Overwrite": "true",
            }),
            outputs: json!([{"Name": "Version", "Selector": "$.Version", "Type": "Integer"}]),
            expected: json!({"Version": ["2"]}),
        },
        TypedRow {
            case: "a boolean member the runbook already typed",
            api: "PutParameter",
            parameters: json!({
                "Name": HELD_PARAMETER,
                "Value": "written-over-again",
                "Type": "String",
                "Overwrite": true,
            }),
            outputs: json!([{"Name": "Version", "Selector": "$.Version", "Type": "Integer"}]),
            expected: json!({"Version": ["3"]}),
        },
        TypedRow {
            case: "a list member written as one value",
            api: "GetParameters",
            // `GetParameters$Names` is declared a list, and a reference to a parameter holding
            // one value resolves to that one value: the call is for that one name.
            parameters: json!({"Names": "{{ Held }}"}),
            outputs: json!([
                {"Name": "First", "Selector": "$.Parameters[0].Name", "Type": "String"}
            ]),
            expected: json!({"First": [HELD_PARAMETER]}),
        },
        TypedRow {
            case: "a list member written with several values",
            api: "GetParameters",
            parameters: json!({"Names": format!("{HELD_PARAMETER}, {ABSENT_PARAMETER}")}),
            outputs: json!([
                {"Name": "Missing", "Selector": "$.InvalidParameters", "Type": "StringList"},
                {"Name": "First", "Selector": "$.Parameters[0].Name", "Type": "String"},
            ]),
            expected: json!({"Missing": [ABSENT_PARAMETER], "First": [HELD_PARAMETER]}),
        },
        TypedRow {
            case: "a list member the runbook already wrote as a list",
            api: "GetParameters",
            parameters: json!({"Names": ["{{ Held }}"]}),
            outputs: json!([
                {"Name": "First", "Selector": "$.Parameters[0].Name", "Type": "String"}
            ]),
            expected: json!({"First": [HELD_PARAMETER]}),
        },
        TypedRow {
            case: "a number member written as text",
            api: "GetParameterHistory",
            // `GetParameterHistoryRequest$MaxResults` is declared an integer.
            parameters: json!({"Name": "{{ Held }}", "MaxResults": "1"}),
            outputs: json!([
                {"Name": "Named", "Selector": "$.Parameters[0].Name", "Type": "String"}
            ]),
            expected: json!({"Named": [HELD_PARAMETER]}),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let TypedRow {
            case,
            api,
            parameters,
            outputs,
            expected,
        } = row;
        let name = format!("TypedInputs-{index}");
        let mut inputs = json!({"Service": "ssm", "Api": api});
        for (member, value) in parameters.as_object().cloned().unwrap_or_default() {
            inputs[member] = value;
        }
        runbook(
            &router,
            &name,
            &one_step_runbook(
                json!({
                    "name": "call",
                    "action": "aws:executeAwsApi",
                    "inputs": inputs,
                    "outputs": outputs,
                }),
                Vec::new(),
                json!({"Held": {"type": "String", "default": HELD_PARAMETER}}),
            ),
        )
        .await;
        let (status, started) = call(
            &router,
            "StartAutomationExecution",
            &json!({"DocumentName": name}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: StartAutomationExecution: expected 200, got {status} with {started}"
        );
        let execution_id = text(&started, "AutomationExecutionId");
        let execution = at_rest(&router, case, &execution_id).await;

        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the automation to reach Success, got {execution}"
        );
        let called = step(&execution, "call");
        assert_eq!(
            text(&called, "StepStatus"),
            "Success",
            "case {case:?}: expected the step's own call to succeed, got {called}"
        );
        assert_eq!(
            called["Outputs"], expected,
            "case {case:?}: expected the step to report {expected}, got {called}"
        );
    }

    // The two write rows really wrote: Parameter Store's own read reports the last value a
    // step put and the version those two writes made, so the booleans the steps carried were
    // the truths the API acted on rather than text it refused.
    let (status, held) = call(&router, "GetParameter", &json!({"Name": HELD_PARAMETER})).await;
    assert_eq!(
        status, 200,
        "reading the parameter back: expected 200, got {status} with {held}"
    );
    assert_eq!(
        (
            text(&held["Parameter"], "Value"),
            held["Parameter"]["Version"].clone(),
        ),
        ("written-over-again".to_string(), json!(3)),
        "expected the value the last step wrote at the version those writes made, got {held}"
    );
}
