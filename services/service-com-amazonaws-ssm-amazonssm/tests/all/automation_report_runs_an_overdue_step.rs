// SPDX-License-Identifier: CC0-1.0

//! WHO performs the run an Automation step the walk parked is owed.
//!
//! RULE under test: **the run a parked step is owed is owed from the instant the walk parked
//! it, whoever calls next: the service's own clock performs every one of them, and a call that
//! REPORTS one execution performs that execution's own — the runs that answer inside one API
//! call's own ceiling — rather than reporting a step nothing has carried on. The runs whose
//! span is somebody else's (a script's interpreter, the nodes a command was sent to) stay the
//! clock's alone, and a step one caller has taken is not handed to another beside it.**
//!
//! Why it matters: the runs are performed by an in-process task a call starts
//! (`crate::state::automation_bus_events`), and a client that starts a runbook and polls for a
//! terminal status cannot know whether that task is there. Where it is not — it was never
//! started on this host, or it stopped — every execution whose step is an `aws:executeAwsApi`
//! call would sit at that step for as long as the client waited, reporting `InProgress` for
//! ever, while an execution of waits alone settled: the progress of a runbook must not depend
//! on a background task staying alive. The other half of the rule is why a report does not
//! perform EVERY run: a read held open for an interpreter, or for the nodes a command was sent
//! to, answers in a span no client polling for a status allows for.
//!
//! The reading is exercised where it is made — the store's own claim of a parked step — with
//! the instants and the caller as its arguments, so no case waits for a span to pass or turns
//! on how fast the host runs. The whole case runs under the store's own guard, so the
//! service's clock cannot take a step while the case is asking who may take it.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::automation::actions::REPORT_PERFORMED_ACTIONS;
use service_com_amazonaws_ssm_amazonssm::state::ComAmazonawsSsmAmazonssmState;

use crate::parameter_store::{call, router_with_engine, REGION};

/// A runbook whose one step parks for a host run of `action`, with the inputs that action takes.
fn runbook_content(action: &str) -> Value {
    let inputs = if action == "aws:executeScript" {
        json!({
            "Runtime": "python3.11",
            "Handler": "handler",
            "Script": "def handler(events, context):\n    return {'value': 1}\n",
        })
    } else {
        json!({"Service": "ssm", "Api": "GetParameter", "Name": "/owed/probe"})
    };
    json!({
        "schemaVersion": "0.3",
        "description": "one step parked for a host run",
        "mainSteps": [{"name": "only", "action": action, "inputs": inputs}],
    })
}

/// Start one execution of the runbook `name`, answering the id it minted.
async fn start(router: &smithy_server_runtime::MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, response) = call(
        router,
        "StartAutomationExecution",
        &json!({"DocumentName": name}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the start must be served, got {status} with {response}"
    );
    response["AutomationExecutionId"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// One row of the table: who asks for the step, when, and whether it is handed over.
struct Row {
    /// What the row is about.
    case: &'static str,
    /// The execution whose step is asked for.
    execution_id: String,
    /// The actions the caller performs at all — `None` for the clock, which performs every one.
    performable: Option<&'static [&'static str]>,
    /// The instant it asks at.
    asked_at: SystemTime,
    /// Whether the step is handed to it.
    handed: bool,
}

/// RULE: the clock takes every parked step; a REPORT takes the API call its own execution is
/// parked for and leaves a script run to the clock; and a step one caller took is not handed
/// to another.
#[tokio::test]
async fn the_report_of_an_execution_performs_the_api_call_its_step_is_parked_for() {
    let (router, engine) = router_with_engine();
    let case = "a step parked for a host run";

    // (the runbook's name, the action its step parks for)
    for (name, action) in [
        ("OwedApiCall", "aws:executeAwsApi"),
        ("OwedScript", "aws:executeScript"),
    ] {
        let (created, body) = call(
            &router,
            "CreateDocument",
            &json!({
                "Name": name,
                "DocumentType": "Automation",
                "Content": runbook_content(action).to_string(),
            }),
        )
        .await;
        assert_eq!(
            created, 200,
            "case {case:?}: the runbook {name} must be created first, got {created} with {body}"
        );
    }
    let api_call = start(&router, case, "OwedApiCall").await;
    let second_api_call = start(&router, case, "OwedApiCall").await;
    let script = start(&router, case, "OwedScript").await;

    // Everything below happens under the store's own guard and awaits nothing, so the service's
    // clock cannot claim a step between two of these readings: what each row asks is who may
    // take the step at the instant it names.
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    let parked_at = SystemTime::now();
    store.materialize_due(parked_at);
    for execution_id in [&api_call, &second_api_call, &script] {
        assert!(
            store
                .automation_execution(REGION, execution_id)
                .is_some_and(|execution| execution.host_action_step().is_some()),
            "case {case:?}: the walk must have parked the step of {execution_id} for a host run"
        );
    }

    // (case, which execution, the actions the caller performs, the instant it asks at, whether
    //  the step is handed to it)
    let rows: Vec<Row> = vec![
        Row {
            case: "a report of the execution parked for an API call",
            execution_id: api_call.clone(),
            performable: Some(REPORT_PERFORMED_ACTIONS),
            asked_at: parked_at,
            handed: true,
        },
        Row {
            case: "a second caller for the step that report took",
            execution_id: api_call.clone(),
            performable: None,
            asked_at: parked_at + Duration::from_secs(1),
            handed: false,
        },
        Row {
            case: "a report of the execution parked for a SCRIPT run",
            execution_id: script.clone(),
            performable: Some(REPORT_PERFORMED_ACTIONS),
            asked_at: parked_at,
            handed: false,
        },
        Row {
            case: "the clock's own pass over that same script step",
            execution_id: script.clone(),
            performable: None,
            asked_at: parked_at,
            handed: true,
        },
        Row {
            case: "the clock's own pass over the second API call",
            execution_id: second_api_call.clone(),
            performable: None,
            asked_at: parked_at,
            handed: true,
        },
        Row {
            case: "a report of that execution once the clock has taken its step",
            execution_id: second_api_call.clone(),
            performable: Some(REPORT_PERFORMED_ACTIONS),
            asked_at: parked_at + Duration::from_secs(1),
            handed: false,
        },
    ];

    for Row {
        case: row,
        execution_id,
        performable,
        asked_at,
        handed,
    } in rows
    {
        let claimed =
            store.claim_automation_action(REGION, Some(&execution_id), asked_at, &[], performable);
        assert_eq!(
            claimed.is_some(),
            handed,
            "case {row:?}: expected the step to be handed over: {handed}, got {claimed:?}"
        );
        let Some(claimed) = claimed else {
            continue;
        };
        assert_eq!(
            (claimed.execution_id.as_str(), claimed.step_name.as_str()),
            (execution_id.as_str(), "only"),
            "case {row:?}: expected the parked step of that execution, got {claimed:?}"
        );
    }
}
