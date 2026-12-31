// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH updates `CheckpointDurableExecution` applies to one operation of a
//! durable execution, over real HTTP requests through the router: the checkpoint itself,
//! `GetDurableExecutionHistory` and `GetDurableExecutionState`.
//!
//! The rules asserted here:
//!
//! 1. **One operation of an execution is STARTED once and CLOSED once.** The model carries one
//!    `EventType` per thing that happens to one operation (`smithy_query(query="shape",
//!    shape="EventType")`) and the history is append-only, so where an operation stands is where
//!    its own events left it: a `START` naming an operation that is already running, and a
//!    `SUCCEED`, `FAIL` or `CANCEL` naming one the execution does not have or has already ended,
//!    are refused with HTTP 400 `InvalidParameterValueException` — and the refused checkpoint
//!    applies NOTHING, because "updates are applied atomically as part of the checkpoint
//!    operation" (`CheckpointDurableExecution$Updates`).
//! 2. **One checkpoint states each update once**: a request that takes the same action on one
//!    operation twice is refused whole, while a request that carries the PROGRESSION of one
//!    operation — its start and the close that ends it — is applied.
//! 3. **A repeat under one `ClientToken` has one effect and one answer**: the operation is
//!    `@idempotent` and its `ClientToken` is "an optional idempotency token to ensure that
//!    duplicate checkpoint requests are handled correctly", so the repeat is answered the token
//!    and the `NewExecutionState$Operations` the first request was answered, applying nothing a
//!    second time.
//! 4. **A cancelled wait is not a failed one**: the history records the `WaitCancelled` event of a
//!    wait a `CANCEL` closed with EMPTY details, while the error a `FAIL` of a step carries IS
//!    recorded as that step's own — the asymmetry a client tells a cancellation from a failure by.
//!
//! The rows differ along what the rules generalise over: the `OperationType` the update names (a
//! step, a wait, a child context and a chained invocation), the `OperationAction` taken on it, and
//! where the operation stands when the update arrives (absent, running, already closed).
//!
//! Nothing here invokes a handler: every execution is started and checkpointed through the same
//! state the `Invoke` and `CheckpointDurableExecution` handlers write.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::{checkpoint, current_token, start_execution};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// The `DurableConfig$ExecutionTimeout` the function here runs under, in seconds: far longer than
/// anything a row needs, so nothing times out while a row runs.
const EXECUTION_TIMEOUT: u64 = 3_600;

/// The wire error code every refusal here carries
/// (`smithy_query(query="operation", operation="CheckpointDurableExecution")`:
/// `InvalidParameterValueException`, HTTP 400).
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// A durable function nothing invokes: its executions are started through the state the `Invoke`
/// handler registers one in, so it needs no runnable handler.
async fn create_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 30,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// The refusal sentence an answer carries, under either spelling the model gives the member.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_default()
}

/// The wire error code an answer carries.
fn code(answer: &Answer) -> String {
    answer
        .header("x-amzn-errortype")
        .or_else(|| answer.string("__type"))
        .unwrap_or_default()
        .split(['#', ':'])
        .next_back()
        .unwrap_or_default()
        .to_string()
}

/// `GetDurableExecutionHistory` on `arn`, with the execution data a read carries included.
async fn history(router: &MultiServiceRouter, arn: &str) -> Vec<Value> {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-12-01/durable-executions/{}/history?IncludeExecutionData=true",
            arn.replace('/', "%2F")
        ),
        &Value::Null,
    )
    .await
    .json()
    .get("Events")
    .and_then(Value::as_array)
    .cloned()
    .unwrap_or_default()
}

/// The `EventType` of every event the history of the operation `id` of `arn` carries, in order.
async fn operation_events(router: &MultiServiceRouter, arn: &str, id: &str) -> Vec<String> {
    history(router, arn)
        .await
        .iter()
        .filter(|event| event["Id"].as_str() == Some(id))
        .filter_map(|event| event["EventType"].as_str().map(str::to_string))
        .collect()
}

/// One row of the transition table: what the execution already holds for the operation, the update
/// that is then refused, and the whole sentence it is refused with.
struct TransitionCase {
    case: &'static str,
    /// The updates that bring the operation to where the row needs it, applied one checkpoint at a
    /// time; each must be accepted.
    given: &'static [&'static str],
    /// The update the row then sends, which must be refused.
    refused: &'static str,
    /// The WHOLE sentence that refusal carries.
    message: &'static str,
}

/// The rows: one per operation type and the action its state does not admit.
///
/// Each `given` and `refused` is the JSON of one `OperationUpdate`, so a row reads as the sequence
/// of checkpoints a handler would send.
fn transition_cases() -> Vec<TransitionCase> {
    vec![
        TransitionCase {
            case: "a second START of a WAIT that is already running",
            given: &[r#"{"Id":"wait-a","Type":"WAIT","Action":"START","WaitOptions":{"WaitSeconds":600}}"#],
            refused: r#"{"Id":"wait-a","Type":"WAIT","Action":"START","WaitOptions":{"WaitSeconds":120}}"#,
            message: "Cannot start a WAIT operation that already exists.",
        },
        TransitionCase {
            case: "a second START of a STEP that is already running",
            given: &[r#"{"Id":"step-a","Type":"STEP","Action":"START"}"#],
            refused: r#"{"Id":"step-a","Type":"STEP","Action":"START"}"#,
            message: "Cannot start a STEP operation that already exists.",
        },
        TransitionCase {
            case: "a second START of a CONTEXT that is already running",
            given: &[r#"{"Id":"ctx-a","Type":"CONTEXT","Action":"START"}"#],
            refused: r#"{"Id":"ctx-a","Type":"CONTEXT","Action":"START"}"#,
            message: "Cannot start a CONTEXT operation that already exists.",
        },
        TransitionCase {
            case: "a second CANCEL of a WAIT that is already cancelled",
            given: &[
                r#"{"Id":"wait-b","Type":"WAIT","Action":"START","WaitOptions":{"WaitSeconds":600}}"#,
                r#"{"Id":"wait-b","Type":"WAIT","Action":"CANCEL"}"#,
            ],
            refused: r#"{"Id":"wait-b","Type":"WAIT","Action":"CANCEL"}"#,
            message: "Cannot cancel a WAIT operation that does not exist or has already completed.",
        },
        TransitionCase {
            case: "a CANCEL of a WAIT the execution does not have",
            given: &[],
            refused: r#"{"Id":"wait-c","Type":"WAIT","Action":"CANCEL"}"#,
            message: "Cannot cancel a WAIT operation that does not exist or has already completed.",
        },
        TransitionCase {
            case: "a CANCEL of a CHAINED_INVOKE the execution does not have",
            given: &[],
            refused: r#"{"Id":"chain-a","Type":"CHAINED_INVOKE","Action":"CANCEL"}"#,
            message: "Cannot cancel a CHAINED_INVOKE operation that does not exist or has already \
                      completed.",
        },
        TransitionCase {
            case: "a FAIL of a STEP that has already succeeded",
            given: &[
                r#"{"Id":"step-b","Type":"STEP","Action":"START"}"#,
                r#"{"Id":"step-b","Type":"STEP","Action":"SUCCEED","Payload":"{\"charged\":1}"}"#,
            ],
            refused: r#"{"Id":"step-b","Type":"STEP","Action":"FAIL","Error":{"ErrorType":"Late","ErrorMessage":"too late"}}"#,
            message: "Invalid current STEP state to close.",
        },
        TransitionCase {
            case: "a SUCCEED of a STEP the execution does not have",
            given: &[],
            refused: r#"{"Id":"step-c","Type":"STEP","Action":"SUCCEED","Payload":"{}"}"#,
            message: "Invalid current STEP state to close.",
        },
        TransitionCase {
            case: "a SUCCEED of a CONTEXT that has already failed",
            given: &[
                r#"{"Id":"ctx-b","Type":"CONTEXT","Action":"START"}"#,
                r#"{"Id":"ctx-b","Type":"CONTEXT","Action":"FAIL","Error":{"ErrorType":"ValueError","ErrorMessage":"the context raised"}}"#,
            ],
            refused: r#"{"Id":"ctx-b","Type":"CONTEXT","Action":"SUCCEED","Payload":"{}"}"#,
            message: "Invalid current CONTEXT state to close.",
        },
    ]
}

/// Apply `updates` as one checkpoint of the execution `name` of `function`, and answer what the
/// service answered.
async fn apply(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    function: &str,
    name: &str,
    arn: &str,
    updates: Value,
) -> Answer {
    let token = current_token(engine, function, name)
        .unwrap_or_else(|| panic!("the execution {name} must hold a current checkpoint token"));
    checkpoint(
        router,
        arn,
        &json!({ "CheckpointToken": token, "Updates": updates }),
    )
    .await
}

/// One `OperationUpdate` read from the JSON a row states it as.
fn update(stated: &str) -> Value {
    serde_json::from_str(stated).expect("the row's update is JSON")
}

/// RULE 1: an update an operation's own state does not admit is refused, and the refused
/// checkpoint applies nothing.
#[tokio::test]
async fn an_update_the_operations_state_does_not_admit_is_refused_and_applies_nothing() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-transitions";
    create_durable_function(&router, &engine, function).await;

    for (index, row) in transition_cases().iter().enumerate() {
        let name = format!("transition-{index}");
        let arn = start_execution(&engine, function, &name, b"{}");
        for given in row.given {
            let applied = apply(
                &router,
                &engine,
                function,
                &name,
                &arn,
                json!([update(given)]),
            )
            .await;
            assert_eq!(
                applied.status,
                200,
                "case {:?}: the checkpoint {given} must be applied, got {} {}",
                row.case,
                applied.status,
                String::from_utf8_lossy(&applied.body)
            );
        }
        let id = update(row.refused)["Id"]
            .as_str()
            .expect("the row's update names an operation")
            .to_string();
        let before = operation_events(&router, &arn, &id).await;

        let answered = apply(
            &router,
            &engine,
            function,
            &name,
            &arn,
            json!([update(row.refused)]),
        )
        .await;
        assert_eq!(
            (answered.status, code(&answered), message(&answered)),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                row.message.to_string()
            ),
            "case {:?}: expected the refusal of an update the operation cannot take, got {} {}",
            row.case,
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        // Nothing of a refused checkpoint is applied: the operation's own history is the one the
        // accepted checkpoints left.
        let after = operation_events(&router, &arn, &id).await;
        assert_eq!(
            after, before,
            "case {:?}: a refused checkpoint must record nothing, got {after:?}",
            row.case
        );
        // …and the token the refused checkpoint carried is still the current one, so the next
        // checkpoint of this execution is served.
        let carried_on = apply(
            &router,
            &engine,
            function,
            &name,
            &arn,
            json!([update(
                r#"{"Id":"after-the-refusal","Type":"STEP","Action":"START"}"#
            )]),
        )
        .await;
        assert_eq!(
            carried_on.status,
            200,
            "case {:?}: the checkpoint after a refused one must be applied, got {} {}",
            row.case,
            carried_on.status,
            String::from_utf8_lossy(&carried_on.body)
        );
    }
}

/// RULE 1 (the other side): a step whose ATTEMPT failed with another to come has not ended, so
/// the attempt that follows it is admitted — its start, and the close that ends the step.
#[tokio::test]
async fn a_step_waiting_for_its_next_attempt_takes_the_attempt_that_follows() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-retried-step";
    create_durable_function(&router, &engine, function).await;

    // (case, the checkpoints to apply in order, the events the step's history must hold after
    // them) — the rows differ along the shape a retried attempt is checkpointed in: the attempts
    // of ONE operation under one id with no second start, and the same with the next attempt's
    // own start restated. Each attempt is its own checkpoint, as a handler sends them.
    let rows: Vec<(&str, Vec<Value>, Vec<&str>)> = vec![
        (
            "a failed attempt with another to come, then the success that ends the step",
            vec![
                json!([
                    { "Id": "retried", "Type": "STEP", "Action": "START" },
                    { "Id": "retried", "Type": "STEP", "Action": "FAIL",
                      "Error": { "ErrorType": "ValueError", "ErrorMessage": "the attempt raised" },
                      "StepOptions": { "NextAttemptDelaySeconds": 1 } },
                ]),
                json!([
                    { "Id": "retried", "Type": "STEP", "Action": "SUCCEED",
                      "Payload": "{\"ok\":true}" },
                ]),
            ],
            vec!["StepStarted", "StepFailed", "StepSucceeded"],
        ),
        (
            "a failed attempt whose next attempt states its own START",
            vec![
                json!([
                    { "Id": "restarted", "Type": "STEP", "Action": "START" },
                    { "Id": "restarted", "Type": "STEP", "Action": "FAIL",
                      "Error": { "ErrorType": "ValueError", "ErrorMessage": "the attempt raised" },
                      "StepOptions": { "NextAttemptDelaySeconds": 2 } },
                ]),
                json!([
                    { "Id": "restarted", "Type": "STEP", "Action": "START" },
                    { "Id": "restarted", "Type": "STEP", "Action": "FAIL",
                      "Error": { "ErrorType": "ValueError", "ErrorMessage": "and so did the next" } },
                ]),
            ],
            vec!["StepStarted", "StepFailed", "StepStarted", "StepFailed"],
        ),
    ];

    for (index, (case, checkpoints, expected)) in rows.iter().enumerate() {
        let name = format!("retried-{index}");
        let arn = start_execution(&engine, function, &name, b"{}");
        for updates in checkpoints {
            let applied = apply(&router, &engine, function, &name, &arn, updates.clone()).await;
            assert_eq!(
                applied.status,
                200,
                "case {case:?}: the retried step's checkpoint must be applied, got {} {}",
                applied.status,
                String::from_utf8_lossy(&applied.body)
            );
        }
        let id = checkpoints[0][0]["Id"].as_str().unwrap_or_default();
        let recorded = operation_events(&router, &arn, id).await;
        assert_eq!(
            recorded,
            expected
                .iter()
                .map(|event| (*event).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the attempts the checkpoints carried, got {recorded:?}"
        );
        // …and once the step has ENDED, a further close of it is refused like any other.
        let again = apply(
            &router,
            &engine,
            function,
            &name,
            &arn,
            json!([{ "Id": id, "Type": "STEP", "Action": "SUCCEED", "Payload": "{}" }]),
        )
        .await;
        assert_eq!(
            (again.status, message(&again)),
            (400, "Invalid current STEP state to close.".to_string()),
            "case {case:?}: expected the ended step to take no further close, got {} {}",
            again.status,
            String::from_utf8_lossy(&again.body)
        );
    }
}

/// RULE 2: one checkpoint states each update once — a repeated action on one operation is refused
/// whole, while one operation's whole progression in a single request is applied.
#[tokio::test]
async fn a_checkpoint_stating_one_update_twice_is_refused_whole() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-repeated-update";
    create_durable_function(&router, &engine, function).await;

    // (case, the updates one checkpoint carries)
    let refused: Vec<(&str, Value)> = vec![
        (
            "two STARTs of one STEP",
            json!([
                { "Id": "twice", "Type": "STEP", "Action": "START" },
                { "Id": "twice", "Type": "STEP", "Action": "START" },
            ]),
        ),
        (
            "two CANCELs of one WAIT, around its start",
            json!([
                { "Id": "twice", "Type": "WAIT", "Action": "START", "WaitOptions": { "WaitSeconds": 30 } },
                { "Id": "twice", "Type": "WAIT", "Action": "CANCEL" },
                { "Id": "twice", "Type": "WAIT", "Action": "CANCEL" },
            ]),
        ),
        (
            "two SUCCEEDs of one CONTEXT among other operations",
            json!([
                { "Id": "other", "Type": "STEP", "Action": "START" },
                { "Id": "twice", "Type": "CONTEXT", "Action": "START" },
                { "Id": "twice", "Type": "CONTEXT", "Action": "SUCCEED", "Payload": "{}" },
                { "Id": "twice", "Type": "CONTEXT", "Action": "SUCCEED", "Payload": "{}" },
            ]),
        ),
    ];

    for (case, updates) in &refused {
        let name = format!("repeated-{}", case.len());
        let arn = start_execution(&engine, function, &name, b"{}");
        let answered = apply(&router, &engine, function, &name, &arn, updates.clone()).await;
        assert_eq!(
            (answered.status, code(&answered), message(&answered)),
            (
                400,
                INVALID_PARAMETER_VALUE.to_string(),
                "Cannot update the same operation twice in a single request.".to_string()
            ),
            "case {case:?}: expected the refusal of a repeated update, got {} {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        // The request is refused WHOLE, so no update of it — not even the ones named once —
        // reached the history.
        let recorded = history(&router, &arn).await;
        let events: Vec<&str> = recorded
            .iter()
            .filter_map(|event| event["EventType"].as_str())
            .collect();
        assert_eq!(
            events,
            vec!["ExecutionStarted"],
            "case {case:?}: a refused checkpoint must apply nothing, got {events:?}"
        );
    }

    // The other side of the rule: the PROGRESSION of one operation in a single request is two
    // statements about it rather than one twice, so it is applied.
    let name = "progressed";
    let arn = start_execution(&engine, function, name, b"{}");
    let applied = apply(
        &router,
        &engine,
        function,
        name,
        &arn,
        json!([
            { "Id": "whole", "Type": "STEP", "Action": "START" },
            { "Id": "whole", "Type": "STEP", "Action": "SUCCEED", "Payload": "{\"ok\":true}" },
        ]),
    )
    .await;
    assert_eq!(
        applied.status,
        200,
        "a checkpoint carrying one operation's whole progression must be applied, got {} {}",
        applied.status,
        String::from_utf8_lossy(&applied.body)
    );
    assert_eq!(
        operation_events(&router, &arn, "whole").await,
        vec!["StepStarted".to_string(), "StepSucceeded".to_string()],
        "expected the start and the success the request carried, got {:?}",
        operation_events(&router, &arn, "whole").await
    );
}

/// RULE 3: a repeat under one `ClientToken` is answered what the first request was answered and
/// applies nothing a second time.
#[tokio::test]
async fn a_repeat_under_one_client_token_has_one_effect_and_one_answer() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-client-token";
    create_durable_function(&router, &engine, function).await;

    // The rows differ along what the repeated checkpoint carries, because the answer a repeat is
    // given is the whole answer the first request was given.
    let rows: Vec<(&str, Value)> = vec![
        (
            "one step that started",
            json!([{ "Id": "token-step", "Type": "STEP", "Action": "START" }]),
        ),
        (
            "a wait and a step in one checkpoint",
            json!([
                { "Id": "token-wait", "Type": "WAIT", "Action": "START", "WaitOptions": { "WaitSeconds": 5 } },
                { "Id": "token-step", "Type": "STEP", "Action": "START" },
            ]),
        ),
        (
            "a checkpoint carrying no update at all",
            json!([]),
        ),
    ];

    for (index, (case, updates)) in rows.iter().enumerate() {
        let name = format!("client-token-{index}");
        let arn = start_execution(&engine, function, &name, b"{}");
        let token = current_token(&engine, function, &name).expect("a current checkpoint token");
        let client_token = format!("idem-{index}");
        let request = json!({
            "CheckpointToken": token,
            "ClientToken": client_token,
            "Updates": updates,
        });
        let first = checkpoint(&router, &arn, &request).await;
        assert_eq!(
            first.status,
            200,
            "case {case:?}: the first checkpoint must be applied, got {} {}",
            first.status,
            String::from_utf8_lossy(&first.body)
        );
        let repeat = checkpoint(&router, &arn, &request).await;
        assert_eq!(
            repeat.status,
            200,
            "case {case:?}: the repeat must be answered success, got {} {}",
            repeat.status,
            String::from_utf8_lossy(&repeat.body)
        );
        assert_eq!(
            repeat.json(),
            first.json(),
            "case {case:?}: a repeat must be answered what the first request was answered, got {}",
            String::from_utf8_lossy(&repeat.body)
        );
        // Nothing was applied a second time: the operations the first checkpoint recorded are the
        // ones the history holds.
        for named in updates.as_array().unwrap_or(&Vec::new()) {
            let id = named["Id"].as_str().unwrap_or_default();
            let events = operation_events(&router, &arn, id).await;
            assert_eq!(
                events.len(),
                1,
                "case {case:?}: expected one event for {id}, got {events:?}"
            );
        }
        // …and the token the repeat answered is the current one, so the step that follows the
        // retried checkpoint is served.
        let next = repeat.json()["CheckpointToken"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let closed = checkpoint(
            &router,
            &arn,
            &json!({
                "CheckpointToken": next,
                "Updates": [{ "Id": "after-the-repeat", "Type": "STEP", "Action": "START" }],
            }),
        )
        .await;
        assert_eq!(
            closed.status,
            200,
            "case {case:?}: the token a repeat answered must be the current one, got {} {}",
            closed.status,
            String::from_utf8_lossy(&closed.body)
        );
    }
}

/// RULE 4: a wait a `CANCEL` closed records EMPTY details, while the error a step's `FAIL` carried
/// is recorded as that step's own.
#[tokio::test]
async fn a_cancelled_wait_records_no_error_while_a_failed_step_records_its_own() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-cancelled-wait";
    create_durable_function(&router, &engine, function).await;

    let name = "cancelled-wait";
    let arn = start_execution(&engine, function, name, b"{}");
    // The same error object on both operations, which is what makes the asymmetry the rule.
    let error = json!({ "ErrorType": "OrderWithdrawn", "ErrorMessage": "the order was withdrawn" });
    let applied = apply(
        &router,
        &engine,
        function,
        name,
        &arn,
        json!([
            { "Id": "wait-1", "Type": "WAIT", "Action": "START", "WaitOptions": { "WaitSeconds": 600 } },
            { "Id": "wait-1", "Type": "WAIT", "Action": "CANCEL", "Error": error },
            { "Id": "step-1", "Type": "STEP", "Action": "START" },
            { "Id": "step-1", "Type": "STEP", "Action": "FAIL", "Error": error },
        ]),
    )
    .await;
    assert_eq!(
        applied.status,
        200,
        "the checkpoint must be applied, got {} {}",
        applied.status,
        String::from_utf8_lossy(&applied.body)
    );

    let recorded = history(&router, &arn).await;
    let event_of = |wanted: &str| {
        recorded
            .iter()
            .find(|event| event["EventType"].as_str() == Some(wanted))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let cancelled = event_of("WaitCancelled");
    assert_eq!(
        cancelled["WaitCancelledDetails"],
        json!({}),
        "expected a cancelled wait to record empty details, got {cancelled}"
    );
    let failed = event_of("StepFailed");
    assert_eq!(
        failed["StepFailedDetails"]["Error"]["Payload"],
        json!({ "ErrorType": "OrderWithdrawn", "ErrorMessage": "the order was withdrawn" }),
        "expected the failed step to record the error its update carried, got {failed}"
    );
}
