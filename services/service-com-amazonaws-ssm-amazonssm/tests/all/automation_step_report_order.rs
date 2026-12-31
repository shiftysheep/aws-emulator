// SPDX-License-Identifier: CC0-1.0

//! The ORDER an automation execution's step executions are reported in.
//!
//! RULE under test: **with `ReverseOrder` absent or false, the step executions of an execution
//! are served oldest first — in the order the walk STARTED them, with the steps nothing has
//! started after those in the order the record holds them — and `ReverseOrder` true reads that
//! same order backwards; `GetAutomationExecution`'s own `StepExecutions` projection serves the
//! one order too.**
//!
//! Why it matters: step order IS the trace of a runbook. A client that reads
//! `StepExecutions[0]` to find the step a run is on, renders a run timeline, or walks pages
//! expecting oldest first gets the run backwards when the order is anything else.
//!
//! The rows span what makes the order the walk takes differ from the order the runbook declares
//! its steps in: a runbook whose `nextStep` members jump over and back, a runbook whose first
//! step is parked for a host run and so is stamped on another clock than the step after it, and
//! a runbook with a step the walk never reaches at all.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>` and
//! an `awsJson1_1` body — and polls for the CONDITION (a terminal status) rather than for a
//! span, so nothing here turns on how fast the host runs.

use serde_json::{json, Value};

use crate::automation_step_actions::{at_rest, runbook, started, text};
use crate::parameter_store::{call, router};

/// The parameter the host-run row reads, and the value a client stored in it.
const SOURCE_PARAMETER: &str = "/step-order/source";

/// See [`SOURCE_PARAMETER`].
const SOURCE_VALUE: &str = "read-by-the-first-step";

/// Where the host-run row's second step writes what the first step computed.
const TARGET_PARAMETER: &str = "/step-order/target";

/// A step of `aws:sleep` that waits out no span at all, with whatever flow members `flow`
/// carries, so a row's order is decided by the flow members and not by any wait.
fn hop(name: &str, flow: Value) -> Value {
    let mut step = json!({
        "name": name,
        "action": "aws:sleep",
        "inputs": {"Duration": "PT0S"},
    });
    for (member, value) in flow.as_object().cloned().unwrap_or_default() {
        step[member] = value;
    }
    step
}

/// A runbook of three steps declared `first`, `second`, `third`, whose flow members the row
/// picks — so which of them the walk enters, and in what order, is the row's own.
fn hopping_runbook(flow: Vec<(&str, Value)>) -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "three steps, entered in the order the flow members name",
        "mainSteps": flow
            .into_iter()
            .map(|(name, members)| hop(name, members))
            .collect::<Vec<Value>>(),
    })
}

/// A runbook whose FIRST step is parked for a host run — an API call this emulator serves —
/// and whose second step writes what the first one computed.
///
/// The recorded shape of the defect: the walk opens the parked step at one instant and the
/// work that carries it on happens at another, so the two steps' stored instants are stamped
/// on two clocks and the order they ran in is not the order those instants sort by.
fn host_run_runbook() -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "a parked step, then a step that writes what it computed",
        "mainSteps": [
            {
                "name": "compute",
                "action": "aws:executeAwsApi",
                "inputs": {"Service": "ssm", "Api": "GetParameter", "Name": SOURCE_PARAMETER},
                "outputs": [
                    {"Name": "Held", "Selector": "$.Parameter.Value", "Type": "String"}
                ],
            },
            {
                "name": "persist",
                "action": "aws:executeAwsApi",
                "inputs": {
                    "Service": "ssm",
                    "Api": "PutParameter",
                    "Name": TARGET_PARAMETER,
                    "Value": "{{ compute.Held }}",
                    "Type": "String",
                    "Overwrite": true,
                },
            },
        ],
    })
}

/// The `(StepName, StepStatus)` pairs `DescribeAutomationStepExecutions` reports, with
/// whatever else `body` carries beside the execution id.
async fn reported(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    execution_id: &str,
    body: &Value,
) -> Vec<(String, String)> {
    let mut request = body.clone();
    request["AutomationExecutionId"] = json!(execution_id);
    let (status, response) = call(router, "DescribeAutomationStepExecutions", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAutomationStepExecutions, got {status} \
         with {response}"
    );
    pairs(&response["StepExecutions"])
}

/// The `(StepName, StepStatus)` pairs of a `StepExecution` list, in the order it carried them.
fn pairs(steps: &Value) -> Vec<(String, String)> {
    steps
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| (text(step, "StepName"), text(step, "StepStatus")))
        .collect()
}

/// One row of the order table: the case, the runbook it starts, and the `(StepName,
/// StepStatus)` pairs in the order the walk starts the steps in.
type OrderRow = (&'static str, Value, Vec<(&'static str, &'static str)>);

/// RULE: both reads serve the steps in the order the walk started them, and `ReverseOrder`
/// reads that order backwards.
#[tokio::test]
async fn the_step_executions_are_served_in_the_order_the_walk_started_them() {
    let router = router();
    // The parameter the host-run row's first step reads, stored through the front door.
    let (status, put) = call(
        &router,
        "PutParameter",
        &json!({"Name": SOURCE_PARAMETER, "Value": SOURCE_VALUE, "Type": "String"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: the parameter the first step reads must be stored first, got {status} with {put}"
    );

    // (case, the runbook, the order the walk starts the steps in)
    let rows: Vec<OrderRow> = vec![
        (
            // Declared first, second, third; entered first, third, second.
            "a runbook whose steps jump over the declared order and back",
            hopping_runbook(vec![
                ("first", json!({"nextStep": "third"})),
                ("second", json!({"isEnd": true})),
                ("third", json!({"nextStep": "second"})),
            ]),
            vec![
                ("first", "Success"),
                ("third", "Success"),
                ("second", "Success"),
            ],
        ),
        (
            // The step the walk never reaches is reported after the ones it started.
            "a runbook with a step the walk never reaches",
            hopping_runbook(vec![
                ("first", json!({"nextStep": "third"})),
                ("second", json!({"isEnd": true})),
                ("third", json!({"isEnd": true})),
            ]),
            vec![
                ("first", "Success"),
                ("third", "Success"),
                ("second", "Pending"),
            ],
        ),
        (
            "a runbook whose first step a host run performs",
            host_run_runbook(),
            vec![("compute", "Success"), ("persist", "Success")],
        ),
    ];

    for (case, content, expected) in rows {
        let name = format!(
            "StepOrder-{}",
            case.chars()
                .map(|letter| if letter.is_ascii_alphanumeric() { letter } else { '-' })
                .collect::<String>()
        );
        runbook(&router, &name, &content).await;
        let id = started(&router, case, &json!({"DocumentName": name})).await;
        // Polls for the condition: a step a host run performs is the service's own clock's.
        let execution = at_rest(&router, case, &id).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            "Success",
            "case {case:?}: expected the walk to succeed first, got {execution}"
        );

        let expected: Vec<(String, String)> = expected
            .into_iter()
            .map(|(name, status)| (name.to_string(), status.to_string()))
            .collect();
        let mut backwards = expected.clone();
        backwards.reverse();

        assert_eq!(
            reported(&router, case, &id, &json!({})).await,
            expected,
            "case {case:?}: expected the report with no ReverseOrder to serve the order the walk \
             started the steps in"
        );
        assert_eq!(
            reported(&router, case, &id, &json!({"ReverseOrder": false})).await,
            expected,
            "case {case:?}: expected ReverseOrder false to serve that same order"
        );
        assert_eq!(
            reported(&router, case, &id, &json!({"ReverseOrder": true})).await,
            backwards,
            "case {case:?}: expected ReverseOrder true to read that order backwards"
        );
        // The projection the read of the execution itself carries is the one order too.
        assert_eq!(
            pairs(&execution["StepExecutions"]),
            expected,
            "case {case:?}: expected GetAutomationExecution to serve the one order, got \
             {execution}"
        );
        // A page of that order is a prefix of it, and the page after it carries on where the
        // first stopped — so a client walking the pages reads the one order.
        let first_page = reported(&router, case, &id, &json!({"MaxResults": 1})).await;
        assert_eq!(
            first_page,
            expected[..1].to_vec(),
            "case {case:?}: expected the first page of one step to be the oldest step"
        );
    }

    // The host-run row's second step really wrote what the first one computed, so the order
    // above is the order of a walk that ran rather than of records nothing filled in.
    let (status, written) = call(
        &router,
        "GetParameter",
        &json!({"Name": TARGET_PARAMETER}),
    )
    .await;
    assert_eq!(
        (status, written["Parameter"]["Value"].as_str()),
        (200, Some(SOURCE_VALUE)),
        "expected the parked step's value to have been written by the step after it, got \
         {written}"
    );
}
