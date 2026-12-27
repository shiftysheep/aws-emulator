// SPDX-License-Identifier: CC0-1.0

//! `SendAutomationSignal` end to end: which STATE of an Automation execution admits a signal.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol") — and reads what the signal did
//! back through `GetAutomationExecution` and `DescribeAutomationStepExecutions`.
//!
//! The rule under test: a signal that carries a parked walk on (`Resume`, `StartStep`) is
//! applied only while the execution is WAITING at the step the payload names; in every other
//! state — before the service has picked the execution up, while another step is running, and
//! once the execution has ended — it is refused as the modelled
//! `InvalidAutomationSignalException` and the execution is left exactly as it was, with no
//! step moved and no status changed. A refusal the automation's own STATUS decides states that
//! status beside the status such a signal can be sent in, and one decided by anything else —
//! a waiting automation parked at a different step — carries the modelled error's own
//! sentence. The step the payload names still has to be one the
//! runbook declares, which is a fact of the document and not of the state
//! (`AutomationStepNotFoundException`); that refusal is covered beside this one in
//! `automation_step_actions`, which also covers the refusal of a signal to an execution that
//! has ENDED — the state axis this suite spans (not yet picked up, an earlier step running,
//! ended) is what it does not.
//!
//! The suites are TABLES: one row per state the execution can be in when the signal arrives,
//! crossed with the signal types that name a step and with the action the runbook parks at
//! (`aws:pause` and `aws:approve`), rather than the single runbook and single state a
//! recorded unit happened to use.
//!
//! An automation is `Pending` until the service picks it up and a waiting step holds it for
//! its own span, so the cases move the clock to those instants through the service's own
//! state ([`pick_up`], [`finish_waits`]) rather than sleeping for them, and then read the
//! execution until it has reached the state the row is about — nothing here depends on how
//! fast the host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::{automation, ComAmazonawsSsmAmazonssmState};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request signs for.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefix from the crate's `OPERATIONS.md` wire-protocol section.
const TARGET_PREFIX: &str = "AmazonSSM";

/// The modelled refusal of a signal the execution's own state does not admit
/// (`smithy_query(query="operation",operation="SendAutomationSignal")`).
const INVALID_SIGNAL: &str = "InvalidAutomationSignalException";

/// The refusal Systems Manager words for a signal an automation admits only while it WAITS
/// for one, sent to an automation in another status: the signal type and the automation are
/// named, and the status the automation IS in is stated beside the status such a signal can
/// be sent in. The id is per-run and the status comes from the service's own state; the rest
/// is fixed text.
fn needs_waiting_message(signal_type: &str, execution_id: &str, status: &str) -> String {
    format!(
        "Failed to process signal {signal_type}, automation {execution_id} is in {status} \
         status. {signal_type} signal can only be sent to automations in Waiting status."
    )
}

/// The refusal it words when the status is NOT what refuses the signal — the automation
/// waits, just not for this signal: the modelled error's own sentence
/// (`InvalidAutomationSignalException`: "The signal isn't valid for the current Automation
/// execution"), with the automation named in front of it.
fn not_valid_message(signal_type: &str, execution_id: &str) -> String {
    format!(
        "Failed to process signal {signal_type}, automation {execution_id}. The signal isn't \
         valid for the current Automation execution."
    )
}

/// A wait no case lets the clock reach on its own, so the execution stands at the step for as
/// long as the row needs ([`finish_waits`] is what moves the clock to the end of it).
const A_LONG_WAIT: &str = "PT5M";

/// A router with just this service mounted, and the engine it was mounted on — the handle a
/// case moves the clock with.
fn service() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what these tests are about; the router still reads the SigV4
    // credential scope below, which is where the Region comes from.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    (router, engine)
}

/// Call `operation` signed for [`REGION`], returning `(status, body)`.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let raw = response.into_body();
    let mut parsed: Value = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
    };
    if let (Some(error_type), Value::Object(map)) = (error_type, &mut parsed) {
        map.entry("__type")
            .or_insert_with(|| Value::String(error_type));
    }
    (status, parsed)
}

/// The wire error code of a failure body (`__type`, without its namespace).
fn error_code(body: &Value) -> String {
    let rendered = body["__type"].as_str().unwrap_or("<no __type>");
    rendered
        .split('#')
        .next_back()
        .unwrap_or(rendered)
        .to_string()
}

/// The refusal message of a failure body.
fn error_message(body: &Value) -> String {
    body["message"]
        .as_str()
        .or_else(|| body["Message"].as_str())
        .unwrap_or("<no message>")
        .to_string()
}

/// A string member of a response body.
fn text(body: &Value, member: &str) -> String {
    body[member].as_str().unwrap_or("<unset>").to_string()
}

/// Whether `status` is an `AutomationExecutionStatus` an execution never leaves again, as the
/// Automation slice itself decides it (`automation::is_terminal`).
fn terminal(status: &str) -> bool {
    automation::is_terminal(status)
}

/// Create an Automation runbook of `name` with `content`, asserting it succeeded.
async fn runbook(router: &MultiServiceRouter, name: &str, content: &Value) {
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook {name} must be created first, got {status} with {created:?}"
    );
}

/// Start an automation, asserting it succeeded, and answering the id it minted.
async fn started(router: &MultiServiceRouter, case: &str, body: &Value) -> String {
    let (status, response) = call(router, "StartAutomationExecution", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with {response:?}"
    );
    text(&response, "AutomationExecutionId")
}

/// Read one execution back, asserting the read succeeded.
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

/// The step executions `DescribeAutomationStepExecutions` reports, as `(name, status)` pairs
/// in the order the report lists them — the report a client reads a signal's effect from.
async fn reported_steps(
    router: &MultiServiceRouter,
    case: &str,
    execution_id: &str,
) -> Vec<(String, String)> {
    let (status, response) = call(
        router,
        "DescribeAutomationStepExecutions",
        &json!({"AutomationExecutionId": execution_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeAutomationStepExecutions, got {status} \
         with {response:?}"
    );
    response["StepExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| (text(step, "StepName"), text(step, "StepStatus")))
        .collect()
}

/// How many reads an execution is given to reach the state a row is about.
///
/// Each read performs what the clock already owes the execution, so one read is enough for
/// every runbook here; this is generous headroom for a loaded host, and every loop waits for
/// the CONDITION rather than for a span.
const READS_UNTIL_SETTLED: usize = 200;

/// An instant well in the past, which is what the clock is moved to below.
fn long_ago() -> SystemTime {
    SystemTime::now() - Duration::from_secs(3_600)
}

/// Let the clock reach the pickup every execution of [`REGION`] is waiting for
/// (`automation::PICKUP_DELAY`).
fn pick_up(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held == REGION && execution.runnable_at.is_some() {
            execution.runnable_at = Some(long_ago());
        }
    }
}

/// Let the clock reach the end of every wait a step of [`REGION`]'s executions is in.
fn finish_waits(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsSsmAmazonssmState>();
    let mut store = state.lock();
    for ((held, _), execution) in store.automation_executions.iter_mut() {
        if held != REGION {
            continue;
        }
        for step in &mut execution.steps {
            if step.due_at.is_some() {
                step.due_at = Some(long_ago());
            }
        }
    }
}

/// The step a runbook of this suite parks at, and the two steps around it: one that holds the
/// execution `InProgress` before it, and one that only a released park ever reaches.
const RUNNING_STEP: &str = "running";
const PARKED_STEP: &str = "parked";
const LATER_STEP: &str = "later";

/// A runbook that runs a long wait, then parks at `action`, then runs one more step: the three
/// states a signal can arrive in are all reachable on one document.
fn parking_runbook(action: &str) -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "Waits, parks for a signal, then runs one more step.",
        "mainSteps": [
            {"name": RUNNING_STEP, "action": "aws:sleep", "inputs": {"Duration": A_LONG_WAIT}},
            {"name": PARKED_STEP, "action": action, "inputs": {}},
            {"name": LATER_STEP, "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    })
}

/// Create and start a [`parking_runbook`] of `action`, answering the execution id. NOTHING has
/// picked the execution up yet, so it is still `Pending` — and its pickup is held off through
/// the store ([`crate::automation_step_actions::hold_pickup`]) so that it stays so until the
/// case says otherwise, however long the host takes to get to its next call. [`pick_up`] is
/// what lets the clock reach it again.
async fn started_parking_at(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    action: &str,
    suffix: &str,
) -> String {
    // A document `Name` admits `[a-zA-Z0-9_\-.]` only
    // (`smithy_query(query="operation",operation="CreateDocument")`).
    let name = format!("Signal-{}-{suffix}", action.replace(':', "-"));
    runbook(router, &name, &parking_runbook(action)).await;
    let id = started(router, case, &json!({"DocumentName": name})).await;
    crate::automation_step_actions::hold_pickup(engine, REGION, &id);
    id
}

/// Read `execution_id` until it reports `status`, and answer the execution it reported.
async fn until_status(
    router: &MultiServiceRouter,
    case: &str,
    execution_id: &str,
    status: &str,
) -> Value {
    let mut last = Value::Null;
    for _ in 0..READS_UNTIL_SETTLED {
        last = read(router, case, execution_id).await;
        if text(&last, "AutomationExecutionStatus") == status {
            return last;
        }
        ::tokio::task::yield_now().await;
    }
    panic!("case {case:?}: the execution never reported {status}, last read {last}")
}

/// Read `execution_id` until it reports `status`, letting the clock reach the end of every
/// wait a step is in between reads, and answer the execution it reported.
///
/// The wait a step is in only exists once the step has STARTED, which is what the read before
/// each nudge does, so the two alternate until the execution has reached the state the row is
/// about.
async fn until_status_nudged(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    execution_id: &str,
    status: &str,
) -> Value {
    let mut last = Value::Null;
    for _ in 0..READS_UNTIL_SETTLED {
        last = read(router, case, execution_id).await;
        if text(&last, "AutomationExecutionStatus") == status {
            return last;
        }
        finish_waits(engine);
        ::tokio::task::yield_now().await;
    }
    panic!("case {case:?}: the execution never reported {status}, last read {last}")
}

/// Send one signal, answering `(status, body)`.
async fn signal(
    router: &MultiServiceRouter,
    execution_id: &str,
    signal_type: &str,
    payload: Value,
) -> (u16, Value) {
    let mut body = json!({
        "AutomationExecutionId": execution_id,
        "SignalType": signal_type,
    });
    if !payload.is_null() {
        body["Payload"] = payload;
    }
    call(router, "SendAutomationSignal", &body).await
}

/// RULE: a signal that carries a parked walk on is applied only while the execution is WAITING
/// at the step the payload names; every other state refuses it as the modelled invalid signal
/// and leaves the execution exactly as it was.
///
/// One row per state the execution can be in when the signal arrives — not yet picked up,
/// running an earlier step, and ended — crossed with the two signal types that name a step and
/// with both actions a runbook parks at.
#[tokio::test]
async fn a_signal_is_refused_in_every_state_that_does_not_admit_it() {
    let (router, engine) = service();
    for action in ["aws:pause", "aws:approve"] {
        // The state each row puts the execution in before the signal arrives, and the status
        // the execution reports there.
        let rows: Vec<(&str, &str, bool)> = vec![
            ("before the service picked the execution up", "Pending", false),
            ("while an earlier step is running", "InProgress", true),
            ("after the execution has ended", "Cancelled", true),
        ];
        for (state, expected_status, picked_up) in rows {
            for signal_type in ["Resume", "StartStep"] {
                let case = format!("{state}, parked at {action}, signalled {signal_type}");
                let suffix = format!(
                    "{}-{signal_type}",
                    state
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric())
                        .collect::<String>()
                );
                let id = started_parking_at(&router, &engine, &case, action, &suffix).await;
                if picked_up {
                    pick_up(&engine);
                }
                if expected_status == "Cancelled" {
                    let (stopped, body) = call(
                        &router,
                        "StopAutomationExecution",
                        &json!({"AutomationExecutionId": &id}),
                    )
                    .await;
                    assert_eq!(
                        stopped, 200,
                        "case {case:?}: the execution must be stoppable first, got {stopped} \
                         with {body:?}"
                    );
                }
                let before = until_status(&router, &case, &id, expected_status).await;
                let steps_before = reported_steps(&router, &case, &id).await;

                let (status, refused) = signal(
                    &router,
                    &id,
                    signal_type,
                    json!({"StepName": [PARKED_STEP]}),
                )
                .await;
                assert_eq!(
                    (status, error_code(&refused).as_str()),
                    (400, INVALID_SIGNAL),
                    "case {case:?}: expected the modelled invalid-signal refusal, got {status} \
                     with {refused}"
                );
                // The STATUS is what refused the signal here, so the refusal states the
                // status the automation is in and the status such a signal can be sent in.
                assert_eq!(
                    error_message(&refused),
                    needs_waiting_message(signal_type, &id, expected_status),
                    "case {case:?}: expected the refusal to state the status the automation \
                     is in, got {refused}"
                );

                // The refusal applied NOTHING: the execution reports the state it was in and
                // every step reports the status it had — which is also what says no step after
                // the parked one was entered, since each of those was `Pending` before.
                let after = read(&router, &case, &id).await;
                assert_eq!(
                    text(&after, "AutomationExecutionStatus"),
                    text(&before, "AutomationExecutionStatus"),
                    "case {case:?}: the refused signal must leave the status alone, got {after}"
                );
                let steps_after = reported_steps(&router, &case, &id).await;
                assert_eq!(
                    steps_after, steps_before,
                    "case {case:?}: the refused signal must leave every step alone, got \
                     {steps_after:?}"
                );
                assert!(
                    steps_after
                        .iter()
                        .all(|(name, step_status)| name != LATER_STEP
                            || step_status != "Success"),
                    "case {case:?}: no step after the parked one may run for a refused signal, \
                     got {steps_after:?}"
                );
            }
        }
    }
}

/// RULE (the other side of the same rule): the state that DOES admit the signal applies it —
/// the parked step ends, the walk carries on to the step after it, and the execution reaches a
/// terminal status; and once it has, the same signal is refused again.
///
/// One row per action a runbook parks at, with the signal type that releases it.
#[tokio::test]
async fn the_state_that_admits_a_signal_carries_the_walk_on() {
    let (router, engine) = service();
    // (the action the runbook parks at, the signal that releases it, whether that signal
    // NAMES the step it is about through `Payload.StepName` — "for StartStep and Resume
    // signal types, you must send the name of the Automation step", while "for Approve and
    // Reject signal types, the payload is an optional comment"
    // (`SendAutomationSignalRequest$Payload`) — the status the parked step is left in, and
    // the status the execution reaches)
    let rows = [
        ("aws:pause", "Resume", true, "Success", "Success"),
        ("aws:approve", "Approve", false, "Success", "Success"),
        ("aws:approve", "Reject", false, "Failed", "Failed"),
    ];
    for (action, signal_type, names_a_step, parked_status, execution_status) in rows {
        let case = format!("parked at {action}, signalled {signal_type}");
        let payload = if names_a_step {
            json!({"StepName": [PARKED_STEP]})
        } else {
            json!({"Comment": ["the comment this signal may carry"]})
        };
        let id = started_parking_at(&router, &engine, &case, action, signal_type).await;
        pick_up(&engine);
        // The wait before the parked step is what keeps the execution out of the state that
        // admits the signal; letting the clock reach the end of it parks the walk.
        until_status_nudged(&router, &engine, &case, &id, "Waiting").await;

        // While it waits at the parked step, a signal that NAMES a step and names another
        // declared one is still refused: the state admits such a signal only for the step the
        // execution is parked at.
        if names_a_step {
            let (status, refused) =
                signal(&router, &id, signal_type, json!({"StepName": [LATER_STEP]})).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, INVALID_SIGNAL),
                "case {case:?}: a signal naming a step the execution is not parked at must be \
                 refused, got {status} with {refused}"
            );
        }

        let (status, applied) = signal(&router, &id, signal_type, payload.clone()).await;
        assert_eq!(
            (status, applied.clone()),
            (200, json!({})),
            "case {case:?}: expected an empty 200 for the signal the state admits, got \
             {status} with {applied}"
        );

        // Read the effect back: the parked step ended, the walk left it, and the execution
        // came to rest.
        let mut settled = Value::Null;
        for _ in 0..READS_UNTIL_SETTLED {
            settled = read(&router, &case, &id).await;
            if terminal(&text(&settled, "AutomationExecutionStatus")) {
                break;
            }
            finish_waits(&engine);
            ::tokio::task::yield_now().await;
        }
        assert_eq!(
            text(&settled, "AutomationExecutionStatus"),
            execution_status,
            "case {case:?}: expected the signalled execution to reach {execution_status}, got \
             {settled}"
        );
        let reported = reported_steps(&router, &case, &id).await;
        assert!(
            reported
                .iter()
                .any(|(name, step_status)| name == PARKED_STEP && step_status == parked_status),
            "case {case:?}: expected the parked step to end {parked_status}, got {reported:?}"
        );
        // A released `Success` carries the walk on to the step after the parked one; a
        // rejection ends the automation where it stood, so that step is never entered.
        let later = reported
            .iter()
            .find(|(name, _)| name == LATER_STEP)
            .map(|(_, step_status)| step_status.clone());
        let expected_later = if parked_status == "Success" {
            Some("Success".to_string())
        } else {
            Some("Pending".to_string())
        };
        assert_eq!(
            later, expected_later,
            "case {case:?}: expected the step after the parked one to be {expected_later:?}, \
             got {reported:?}"
        );

        // And the state no longer admits the signal, because the execution has ended.
        let (status, refused) = signal(&router, &id, signal_type, payload).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, INVALID_SIGNAL),
            "case {case:?}: the same signal must be refused once the execution has ended, got \
             {status} with {refused}"
        );
    }
}

/// How long a case that leaves the service to ITS OWN clock looks for the status it waits for
/// before failing.
///
/// Generous on purpose: every loop below waits for the STATUS, looked for again until it is
/// the one the row is about, and this deadline only bounds a run that never gets there — so a
/// loaded or slow host still sees one that does.
const STATUS_DEADLINE: Duration = Duration::from_secs(60);

/// How long one look of such a loop waits before looking again, so it costs nothing while the
/// service gets on with the work.
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// Read `execution_id` until it reports `status` on the service's own clock, and answer the
/// execution it reported — or fail the case at [`STATUS_DEADLINE`]. Nothing in this loop
/// touches the service's state.
async fn awaiting_status(
    router: &MultiServiceRouter,
    case: &str,
    execution_id: &str,
    status: &str,
) -> Value {
    let deadline = ::std::time::Instant::now() + STATUS_DEADLINE;
    loop {
        let execution = read(router, case, execution_id).await;
        let reported = text(&execution, "AutomationExecutionStatus");
        if reported == status {
            return execution;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: expected the service to carry this execution to {status}, and it is \
             still {reported:?}: {execution}"
        );
        ::tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// Store one parameter through the wire, so the gate step below reads state a client really
/// stored.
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

/// The step a gated runbook waits at, and the step it parks at once the gate is open.
const GATE_STEP: &str = "gateOpen";
const HELD_STEP: &str = "hold";

/// A runbook that gates on the value of the parameter its `Gate` parameter names and then
/// parks for a signal: the wait is decided by the property it reads, and only a property that
/// never reaches a desired value lets the step outlive the window `timeoutSeconds` gave it.
fn gated_runbook(timeout_seconds: i64) -> Value {
    json!({
        "schemaVersion": "0.3",
        "parameters": {"Gate": {"type": "String"}},
        "mainSteps": [
            {
                "name": GATE_STEP,
                "action": "aws:waitForAwsResourceProperty",
                "timeoutSeconds": timeout_seconds,
                "inputs": {
                    "Service": "ssm",
                    "Api": "GetParameter",
                    "Name": "{{ Gate }}",
                    "PropertySelector": "$.Parameter.Value",
                    "DesiredValues": ["ready"],
                },
            },
            {"name": HELD_STEP, "action": "aws:pause", "inputs": {}},
        ],
    })
}

/// RULE: a signal an automation admits only while it WAITS for one is refused, when the
/// automation is in any other status, with that status stated beside the status such a signal
/// can be sent in; a WAITING automation that refuses the signal for another reason — it waits
/// at a different step — is refused by the modelled error's own sentence instead.
///
/// The run that gets to WAITING is the other half of the same rule: a wait step whose property
/// already reads a desired value passes the gate, so the step after it is entered and parks the
/// automation for a signal, which is then ACCEPTED.
///
/// The rows differ along what the rule generalises over: the status the automation is in when
/// the signal arrives (the gate open and the automation parked, the gate never satisfied and
/// the automation past its window) and the signal type sent to it.
#[tokio::test]
async fn a_signal_refused_by_the_status_states_the_status_it_needs() {
    let (router, engine) = service();
    // Two parameters one runbook is pointed at per run: one already at the value the gate
    // waits for, one that never reaches it.
    let open = "/signal/gate-open";
    let shut = "/signal/gate-shut";
    put(&router, open, "ready").await;
    put(&router, shut, "stuck").await;

    // The gate the open run passes is given a window it never reaches; the run that never
    // passes its gate is given the shortest one, because the window closing is the only thing
    // that case waits for.
    let open_document = "SignalGate-open";
    let shut_document = "SignalGate-shut";
    runbook(&router, open_document, &gated_runbook(300)).await;
    runbook(&router, shut_document, &gated_runbook(1)).await;

    // The run whose gate is already at a desired value passes it and parks at the step after
    // it, which is the one state that admits a `Resume`.
    let case = "the gate the run found open";
    let parked = started(
        &router,
        case,
        &json!({"DocumentName": open_document, "Parameters": {"Gate": [open]}}),
    )
    .await;
    // The run whose gate never reaches a desired value outlives the window its step declares,
    // which ends the step and the automation with it.
    let timed_out_case = "the gate the run never passed";
    let timed_out = started(
        &router,
        timed_out_case,
        &json!({"DocumentName": shut_document, "Parameters": {"Gate": [shut]}}),
    )
    .await;
    pick_up(&engine);

    let waiting = awaiting_status(&router, case, &parked, "Waiting").await;
    assert_eq!(
        (
            text(&step_named(&waiting, GATE_STEP), "StepStatus"),
            text(&step_named(&waiting, HELD_STEP), "StepStatus"),
        ),
        ("Success".to_string(), "Waiting".to_string()),
        "case {case:?}: expected the satisfied gate to pass and the step after it to park, got \
         {waiting}"
    );
    let ended = awaiting_status(&router, timed_out_case, &timed_out, "TimedOut").await;
    assert_eq!(
        text(&step_named(&ended, GATE_STEP), "StepStatus"),
        "TimedOut",
        "case {timed_out_case:?}: expected the unsatisfied gate to end at its own window, got \
         {ended}"
    );

    // A signal naming a step the WAITING automation is not parked at is refused by something
    // other than the status, so it carries the modelled error's own sentence.
    let (status, refused) = signal(
        &router,
        &parked,
        "Resume",
        json!({"StepName": [GATE_STEP]}),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&refused),
            error_message(&refused),
        ),
        (
            400,
            INVALID_SIGNAL.to_string(),
            not_valid_message("Resume", &parked),
        ),
        "case {case:?}: expected the modelled sentence for a signal naming another step, got \
         {status} with {refused}"
    );

    // Every signal the terminal run does not admit is refused by the status it is in.
    for signal_type in ["Resume", "StartStep", "Approve", "Reject"] {
        let payload = json!({"StepName": [HELD_STEP]});
        let (status, refused) = signal(&router, &timed_out, signal_type, payload).await;
        assert_eq!(
            (
                status,
                error_code(&refused),
                error_message(&refused),
            ),
            (
                400,
                INVALID_SIGNAL.to_string(),
                needs_waiting_message(signal_type, &timed_out, "TimedOut"),
            ),
            "case {timed_out_case:?}: expected {signal_type} to be refused by the status the \
             automation is in, got {status} with {refused}"
        );
        let after = read(&router, timed_out_case, &timed_out).await;
        assert_eq!(
            text(&after, "AutomationExecutionStatus"),
            "TimedOut",
            "case {timed_out_case:?}: the refused {signal_type} must leave the status alone, \
             got {after}"
        );
    }

    // And the state that DOES admit the signal applies it: the parked step is released and
    // the run ends.
    let (status, applied) = signal(
        &router,
        &parked,
        "Resume",
        json!({"StepName": [HELD_STEP]}),
    )
    .await;
    assert_eq!(
        (status, applied.clone()),
        (200, json!({})),
        "case {case:?}: expected an empty 200 for the Resume the parked run admits, got {status} \
         with {applied}"
    );
    let released = awaiting_status(&router, case, &parked, "Success").await;
    assert_eq!(
        text(&step_named(&released, HELD_STEP), "StepStatus"),
        "Success",
        "case {case:?}: expected the released step to end Success, got {released}"
    );
}

/// One step of an execution a read reported, by name.
fn step_named(execution: &Value, name: &str) -> Value {
    execution["StepExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|step| text(step, "StepName") == name)
        .unwrap_or(Value::Null)
}
