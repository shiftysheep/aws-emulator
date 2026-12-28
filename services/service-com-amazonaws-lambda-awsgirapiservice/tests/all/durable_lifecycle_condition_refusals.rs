// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for HOW the durable-execution surface refuses a call it cannot serve, over
//! real HTTP requests through the router.
//!
//! The rule asserted here, over tables spanning each class:
//!
//! 1. **A lifecycle move a durable execution's status does not admit is refused with the fixed
//!    sentence of the CONDITION it was refused for, carrying nothing of the request** — not the
//!    handle the caller sent and not the status the execution is in. There are four such
//!    conditions on this surface, one sentence each: an execution a pause is already in effect or
//!    falling due on, an execution that has ended being asked to pause, an execution nothing has
//!    paused being asked to resume, and an execution that has ended being asked to resume. (The
//!    deletion's own condition — "the execution must be in a terminal state (SUCCEEDED, FAILED,
//!    STOPPED, or TIMED_OUT). Otherwise, this operation returns a ResourceConflictException" —
//!    is worded the same way and is driven here beside them.) A duplicate request is identified
//!    by the same `ClientToken` carrying the same PARAMETERS, so a call that re-uses an accepted
//!    pause's token while asking for another pause is a second request and draws the condition's
//!    sentence.
//! 2. **A handle whose function part names another REGION of AWS's published catalog names a
//!    function this endpoint does not hold**: which Region a handle names is part of the
//!    FUNCTION it carries rather than a fact about the handle's form, so such a handle is
//!    answered with the not-found of the function — while a Region field naming no Region of
//!    that catalog at all is part of no handle this endpoint could have minted, so it does not
//!    read as the identifier and is quoted back as the parameter value it is.
//! 3. **A constraint clause about a member the model marks `@sensitive` states the member and
//!    the requirement with NO value between them**: the value is the one thing the mark says not
//!    to disclose (`smithy_query(query="operation",
//!    operation="PauseDurableExecution,ResumeDurableExecution")` — `Reason` is `@sensitive`,
//!    `@length(min: 0, max: 1024)`).
//! 4. **The executions listing refuses a filter combination it does not express**: the
//!    `DurableExecutionName` filter selects the ONE execution a function holds under that name,
//!    so pairing it with a status filter or with a qualifier is refused as the parameter
//!    violation it is rather than answered with a page — with a sentence that carries nothing of
//!    the request (the recording settles the status and the code of that refusal and discloses
//!    no sentence, so no text is pinned here).
//!
//! The rows differ along what each rule generalises over: the move asked and the status it is
//! asked in (running, a pause still falling due, paused, stopped, succeeded), the client token
//! and parameters carried, the spelling of the Region field (another Region of the catalog, by
//! default and opt-in alike, and three tokens naming none), the length of the oversized `Reason`
//! and which operation carried it, and which filter the name was paired with and how the
//! qualifier was named. Each rule's recorded case is ONE row, and every rule is driven on at
//! least one input the recordings never carried.
//!
//! Nothing here sleeps: every move a pause or a resume owes is made due in the store, exactly as
//! `durable_execution_pause_resume_delete.rs` makes one due.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    durable_run, ComAmazonawsLambdaAwsgirapiserviceState, DurableOutcome,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::start_execution;
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ACCOUNT, REGION, ROLE,
};

/// Where the operations addressed by a `DurableExecutionArn` are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// Where the executions listing hangs off a function
/// (`GET /2025-12-01/functions/{FunctionName}/durable-executions`).
const DURABLE_FUNCTIONS_URI: &str = "/2025-12-01/functions";

/// The modelled errors the refusals here carry.
const RESOURCE_CONFLICT: &str = "ResourceConflictException";
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The `ExecutionStatus` values driven here
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const STATUS_RUNNING: &str = "RUNNING";
const STATUS_PAUSED: &str = "PAUSED";
const STATUS_STOPPED: &str = "STOPPED";
const STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// The four condition sentences the pause and the resume are refused with, and the deletion's
/// own, each carrying nothing of the request
/// (`crate::state::durable_pause`'s own constants).
const ALREADY_PAUSED: &str = "Durable Execution is already paused.";
const TERMINAL_PAUSE: &str = "Durable Execution is in a terminal state and cannot be paused.";
const NOT_PAUSED: &str = "Durable Execution is not paused and cannot be resumed.";
const TERMINAL_RESUME: &str = "Durable Execution is in a terminal state and cannot be resumed.";
const NOT_TERMINAL: &str = "Durable Execution is not in a terminal state and cannot be deleted.";

/// The WHOLE sentence this API date answers for a function it cannot resolve.
const FUNCTION_NOT_FOUND: &str = "Function not found";

/// The widest a `Reason` may be (`PauseDurableExecution$Reason` / `ResumeDurableExecution$Reason`
/// are `@length(min: 0, max: 1024)`).
const MAX_REASON: usize = 1024;

/// The `message` of a wire error, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// The body of an answer, for a failing assertion to report.
fn body_of(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// A `DurableExecutionArn` in a path label that is not greedy: the slashes it carries are
/// percent-encoded exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// Create the durable function `name` and bring it to `Active`.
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
            "Handler": "index.handler",
            "Timeout": 60,
            "DurableConfig": { "ExecutionTimeout": 3_600 },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        body_of(&created)
    );
    make_activation_due(engine);
}

/// One lifecycle move of `arn`, with `body` as the request.
async fn move_execution(
    router: &MultiServiceRouter,
    operation: &str,
    arn: &str,
    body: &Value,
) -> Answer {
    match operation {
        "delete" => json_call(
            router,
            "DELETE",
            &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
            &Value::Null,
        )
        .await,
        other => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{}/{other}", in_path(arn)),
            body,
        )
        .await,
    }
}

/// `GetDurableExecution` on `arn`.
async fn get_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// `ListDurableExecutionsByFunction` on `reference` with `query` appended.
async fn list(router: &MultiServiceRouter, reference: &str, query: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_FUNCTIONS_URI}/{reference}/durable-executions{query}"),
        &Value::Null,
    )
    .await
}

/// The `DurableExecutionName` of every execution a listing reported, in answer order.
fn listed_names(answer: &Answer) -> Vec<String> {
    answer
        .json()
        .get("DurableExecutions")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry["DurableExecutionName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Move the instant every accepted pause falls due into the past, so the `RUNNING` -> `PAUSED`
/// move the clock owes is observed without waiting for it.
fn make_pause_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        for execution in function.durable_executions.values_mut() {
            if execution.lifecycle.paused_due.is_some() {
                execution.lifecycle.paused_due = Some(past);
            }
        }
    }
}

/// Report an outcome of the RUN of the execution `name` of `function`, over the one seam a run
/// reports one on.
fn run_reports(
    engine: &Arc<engine::InMemoryEngine>,
    function: &str,
    name: &str,
    outcome: &DurableOutcome,
) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    durable_run::settle(&state, function, name, outcome);
}

/// How one row brings its execution into the status the move is asked in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Prepared {
    /// Left running, as the start answered it.
    Running,
    /// A pause accepted under the row's token and still falling due.
    PausePending,
    /// A pause accepted under the row's token that the clock has applied.
    Paused,
    /// Paused, and then stopped by a caller.
    PausedThenStopped,
    /// Ended by a caller's stop.
    Stopped,
    /// Ended by what its own run produced.
    Succeeded,
}

/// One row of the condition table: the move asked, the status it is asked in, and the whole
/// sentence it must be refused with.
struct ConditionRow {
    case: &'static str,
    prepared: Prepared,
    /// The `ClientToken` the preparing pause carries, and `None` for one that carries none.
    pause_token: Option<&'static str>,
    /// The `Reason` the preparing pause states, which is one of its parameters.
    pause_reason: Option<&'static str>,
    /// The move asked, as the operation's own path segment names it.
    operation: &'static str,
    /// The `ClientToken` the refused move carries.
    move_token: Option<&'static str>,
    /// The `Reason` the refused move states.
    move_reason: Option<&'static str>,
    sentence: &'static str,
    /// The status the execution must still report after the refusal.
    status: &'static str,
}

/// The rows: every condition this surface refuses a move for, each reached without any clock of
/// the host deciding it.
fn condition_rows() -> Vec<ConditionRow> {
    vec![
        ConditionRow {
            case: "a pause of an execution a pause is already falling due on",
            prepared: Prepared::PausePending,
            pause_token: Some("the-first-pause"),
            pause_reason: None,
            operation: "pause",
            move_token: Some("another-token"),
            move_reason: None,
            sentence: ALREADY_PAUSED,
            status: STATUS_RUNNING,
        },
        ConditionRow {
            case: "a pause of an execution the clock has paused",
            prepared: Prepared::Paused,
            pause_token: None,
            pause_reason: None,
            operation: "pause",
            move_token: None,
            move_reason: None,
            sentence: ALREADY_PAUSED,
            status: STATUS_PAUSED,
        },
        ConditionRow {
            case: "a pause re-using the accepted pause's token while asking for another pause",
            prepared: Prepared::Paused,
            pause_token: Some("the-first-pause"),
            pause_reason: Some("the upstream outage"),
            operation: "pause",
            move_token: Some("the-first-pause"),
            move_reason: Some("something else entirely"),
            sentence: ALREADY_PAUSED,
            status: STATUS_PAUSED,
        },
        ConditionRow {
            case: "a pause of an execution whose run succeeded",
            prepared: Prepared::Succeeded,
            pause_token: None,
            pause_reason: None,
            operation: "pause",
            move_token: None,
            move_reason: None,
            sentence: TERMINAL_PAUSE,
            status: STATUS_SUCCEEDED,
        },
        ConditionRow {
            case: "a pause of an execution a caller stopped",
            prepared: Prepared::Stopped,
            pause_token: None,
            pause_reason: None,
            operation: "pause",
            move_token: Some("after-the-stop"),
            move_reason: None,
            sentence: TERMINAL_PAUSE,
            status: STATUS_STOPPED,
        },
        ConditionRow {
            case: "a resume of an execution nothing paused",
            prepared: Prepared::Running,
            pause_token: None,
            pause_reason: None,
            operation: "resume",
            move_token: None,
            move_reason: None,
            sentence: NOT_PAUSED,
            status: STATUS_RUNNING,
        },
        ConditionRow {
            case: "a resume of an execution nothing paused, carrying a client token",
            prepared: Prepared::Running,
            pause_token: None,
            pause_reason: None,
            operation: "resume",
            move_token: Some("a-resume-token"),
            move_reason: Some("the upstream fix shipped"),
            sentence: NOT_PAUSED,
            status: STATUS_RUNNING,
        },
        ConditionRow {
            case: "a resume of an execution whose run succeeded",
            prepared: Prepared::Succeeded,
            pause_token: None,
            pause_reason: None,
            operation: "resume",
            move_token: None,
            move_reason: None,
            sentence: TERMINAL_RESUME,
            status: STATUS_SUCCEEDED,
        },
        ConditionRow {
            case: "a resume of an execution paused and then stopped",
            prepared: Prepared::PausedThenStopped,
            pause_token: None,
            pause_reason: None,
            operation: "resume",
            move_token: None,
            move_reason: None,
            sentence: TERMINAL_RESUME,
            status: STATUS_STOPPED,
        },
        ConditionRow {
            case: "a delete of a running execution",
            prepared: Prepared::Running,
            pause_token: None,
            pause_reason: None,
            operation: "delete",
            move_token: None,
            move_reason: None,
            sentence: NOT_TERMINAL,
            status: STATUS_RUNNING,
        },
        ConditionRow {
            case: "a delete of a paused execution",
            prepared: Prepared::Paused,
            pause_token: None,
            pause_reason: None,
            operation: "delete",
            move_token: None,
            move_reason: None,
            sentence: NOT_TERMINAL,
            status: STATUS_PAUSED,
        },
    ]
}

/// The body a pause or a resume carries for `token` and `reason`.
fn move_body(token: Option<&str>, reason: Option<&str>) -> Value {
    let mut body = ::serde_json::Map::new();
    if let Some(token) = token {
        body.insert("ClientToken".to_string(), json!(token));
    }
    if let Some(reason) = reason {
        body.insert("Reason".to_string(), json!(reason));
    }
    Value::Object(body)
}

#[tokio::test]
async fn a_move_a_status_does_not_admit_states_the_condition_in_fixed_text() {
    for row in condition_rows() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-condition-refusals";
        create_durable_function(&router, &engine, function).await;
        let name = "conditioned-run";
        let arn = start_execution(&engine, function, name, b"{}");

        // The status the move is asked in, reached through the surface itself wherever a call
        // reaches it and through the one seam a RUN reports its outcome on otherwise.
        match row.prepared {
            Prepared::Running => {}
            Prepared::PausePending | Prepared::Paused | Prepared::PausedThenStopped => {
                let accepted = move_execution(
                    &router,
                    "pause",
                    &arn,
                    &move_body(row.pause_token, row.pause_reason),
                )
                .await;
                assert_eq!(
                    accepted.status,
                    202,
                    "case {:?}: the preparing pause must be accepted, got {} {}",
                    row.case,
                    accepted.status,
                    body_of(&accepted)
                );
                if row.prepared != Prepared::PausePending {
                    make_pause_due(&engine);
                }
                if row.prepared == Prepared::PausedThenStopped {
                    let stopped =
                        move_execution(&router, "stop", &arn, &json!({})).await;
                    assert!(
                        stopped.status < 400,
                        "case {:?}: the stop must be accepted, got {} {}",
                        row.case,
                        stopped.status,
                        body_of(&stopped)
                    );
                }
            }
            Prepared::Stopped => {
                let stopped = move_execution(&router, "stop", &arn, &json!({})).await;
                assert!(
                    stopped.status < 400,
                    "case {:?}: the stop must be accepted, got {} {}",
                    row.case,
                    stopped.status,
                    body_of(&stopped)
                );
            }
            Prepared::Succeeded => run_reports(
                &engine,
                function,
                name,
                &DurableOutcome::Succeeded(Some(json!({ "done": true }).to_string())),
            ),
        }
        let before = get_execution(&router, &arn).await;
        assert_eq!(
            before.string("Status"),
            Some(row.status.to_string()),
            "case {:?}: the row must reach {}, got {}",
            row.case,
            row.status,
            body_of(&before)
        );

        let refused = move_execution(
            &router,
            row.operation,
            &arn,
            &move_body(row.move_token, row.move_reason),
        )
        .await;
        let stated = message(&refused);
        assert_eq!(
            (
                refused.status,
                refused.error_code().contains(RESOURCE_CONFLICT),
                stated.clone(),
            ),
            (409, true, row.sentence.to_string()),
            "case {:?}: expected 409 {RESOURCE_CONFLICT} {:?}, got {} {}",
            row.case,
            row.sentence,
            refused.status,
            body_of(&refused)
        );
        // …and the sentence carries nothing of the request: neither the handle the caller sent
        // nor the status the execution is in.
        assert!(
            !stated.contains(&arn) && !stated.contains(row.status),
            "case {:?}: the refusal must name neither the handle nor the status, got {stated:?}",
            row.case
        );

        // The refused move changed nothing a later caller sees.
        let after = get_execution(&router, &arn).await;
        assert_eq!(
            after.string("Status"),
            Some(row.status.to_string()),
            "case {:?}: a refused move must leave the execution where it was, got {}",
            row.case,
            body_of(&after)
        );
    }
}

/// The `EventType` of every event the history of `arn` reports, in order.
async fn event_types(router: &MultiServiceRouter, arn: &str) -> Vec<String> {
    let answered = json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/history", in_path(arn)),
        &Value::Null,
    )
    .await;
    answered
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["EventType"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// RULE (the other side of the condition rule): a pause REPEATED inside the idempotency window
/// is the same `ClientToken` carrying the same PARAMETERS — "if you repeat a request with the
/// same client token and parameters within 15 minutes, Lambda doesn't pause the execution again
/// and returns a successful response instead of an error" — so such a repeat is answered success
/// and pauses the execution ONCE, while a call that re-uses that token for another pause is a
/// second request and draws the condition's own sentence.
#[tokio::test]
async fn a_pause_repeated_under_its_own_token_and_parameters_pauses_once() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-pause-idempotency";
    create_durable_function(&router, &engine, function).await;
    let arn = start_execution(&engine, function, "repeated-pause", b"{}");

    let token = Some("one-pause");
    let reason = Some("the upstream outage");
    let accepted = move_execution(&router, "pause", &arn, &move_body(token, reason)).await;
    assert_eq!(
        accepted.status,
        202,
        "the first pause must be accepted, got {} {}",
        accepted.status,
        body_of(&accepted)
    );

    // The repeat is answered success both while the pause is still falling due and once the
    // clock has applied it, and neither pauses the execution a second time.
    for (case, due) in [("while the pause is still falling due", false), ("once the pause has taken effect", true)] {
        if due {
            make_pause_due(&engine);
            let read = get_execution(&router, &arn).await;
            assert_eq!(
                read.string("Status"),
                Some(STATUS_PAUSED.to_string()),
                "case {case:?}: the pause must have taken effect, got {}",
                body_of(&read)
            );
        }
        let repeat = move_execution(&router, "pause", &arn, &move_body(token, reason)).await;
        assert_eq!(
            repeat.status,
            202,
            "case {case:?}: a repeat under the same token and parameters must answer success, \
             got {} {}",
            repeat.status,
            body_of(&repeat)
        );
        let events = event_types(&router, &arn).await;
        assert_eq!(
            events
                .iter()
                .filter(|event| *event == "ExecutionPaused")
                .count(),
            usize::from(due),
            "case {case:?}: the execution must be paused once, got {events:?}"
        );
    }

    // …and a call that re-uses that token while asking for ANOTHER pause is not that request
    // repeated: it is a second one, which the status the execution is now in refuses.
    for (case, body) in [
        (
            "the same token with another reason",
            move_body(token, Some("something else entirely")),
        ),
        ("the same token with no reason at all", move_body(token, None)),
        ("another token with the same reason", move_body(Some("another-pause"), reason)),
    ] {
        let refused = move_execution(&router, "pause", &arn, &body).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code().contains(RESOURCE_CONFLICT),
                message(&refused),
            ),
            (409, true, ALREADY_PAUSED.to_string()),
            "case {case:?}: expected 409 {RESOURCE_CONFLICT} {ALREADY_PAUSED:?}, got {} {}",
            refused.status,
            body_of(&refused)
        );
    }
}

/// The handle of the execution `name` of `function` at the unpublished version, in `region`.
fn handle_in(region: &str, function: &str, name: &str, id: &str) -> String {
    format!(
        "arn:aws:lambda:{region}:{ACCOUNT}:function:{function}:$LATEST/durable-execution/\
         {name}/{id}"
    )
}

#[tokio::test]
async fn a_handle_of_another_region_names_the_function_this_endpoint_does_not_hold() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-region-scope";
    create_durable_function(&router, &engine, function).await;
    let name = "regional-run";
    let held = start_execution(&engine, function, name, b"{}");
    let id = held
        .rsplit_once('/')
        .map(|(_, id)| id.to_string())
        .expect("a minted handle ends in the execution's own id");

    // The control: the handle this endpoint minted resolves.
    let read = get_execution(&router, &held).await;
    assert_eq!(
        (read.status, read.string("Status")),
        (200, Some(STATUS_RUNNING.to_string())),
        "the held execution must read as running, got {} {}",
        read.status,
        body_of(&read)
    );

    // The rows: Regions of AWS's own catalog that this endpoint does not serve — one the
    // account holds by default, and one it must opt into — each naming a function of that
    // Region, which this endpoint does not hold.
    let other_regions: &[(&str, &str)] = &[
        (
            "another Region enabled by default",
            if REGION == "us-west-2" {
                "us-east-1"
            } else {
                "us-west-2"
            },
        ),
        ("a Region an account opts into", "eu-south-1"),
    ];
    for (case, region) in other_regions {
        let arn = handle_in(region, function, name, &id);
        assert_ne!(
            arn, held,
            "case {case:?}: the row must name something other than the held execution"
        );
        for operation in ["get", "pause", "resume", "delete"] {
            let answer = match operation {
                "get" => get_execution(&router, &arn).await,
                other => move_execution(&router, other, &arn, &json!({})).await,
            };
            let stated = message(&answer);
            assert_eq!(
                (
                    answer.status,
                    answer.error_code().contains(RESOURCE_NOT_FOUND),
                    stated.clone(),
                ),
                (404, true, FUNCTION_NOT_FOUND.to_string()),
                "case {operation} on {case:?}: expected 404 {RESOURCE_NOT_FOUND} \
                 {FUNCTION_NOT_FOUND:?}, got {} {}",
                answer.status,
                body_of(&answer)
            );
            assert!(
                !body_of(&answer).contains(&arn),
                "case {operation} on {case:?}: the refusal must not echo the handle, got {}",
                body_of(&answer)
            );
        }
    }

    // …and the OTHER half of the same reading: a Region field that names no Region of that
    // catalog at all is part of no handle this endpoint could have minted, so the value does
    // not read as the identifier and is refused as the parameter value it is, quoting the
    // handle back — a token merely SHAPED like a Region, and this Region's own name in another
    // case, among them.
    for (case, region) in [
        ("a token shaped like a Region but naming none", "xx-fake-9"),
        ("this Region's own name in another case", "US-EAST-1"),
        ("a token of no Region shape at all", "not-a-region"),
    ] {
        let arn = handle_in(region, function, name, &id);
        for operation in ["get", "pause", "resume", "delete"] {
            let answer = match operation {
                "get" => get_execution(&router, &arn).await,
                other => move_execution(&router, other, &arn, &json!({})).await,
            };
            let expected = format!("Invalid durable execution arn: '{arn}'");
            assert_eq!(
                (
                    answer.status,
                    answer.error_code().contains(INVALID_PARAMETER),
                    message(&answer),
                ),
                (400, true, expected.clone()),
                "case {operation} on {case:?}: expected 400 {INVALID_PARAMETER} {expected:?}, \
                 got {} {}",
                answer.status,
                body_of(&answer)
            );
        }
    }

    // And none of those refusals touched the execution they named.
    let after = get_execution(&router, &held).await;
    assert_eq!(
        (after.status, after.string("Status")),
        (200, Some(STATUS_RUNNING.to_string())),
        "the held execution must be untouched, got {} {}",
        after.status,
        body_of(&after)
    );
}

/// The clause a `Reason` past its own maximum is refused with: the member path and the bound are
/// stated, and the value the request carried is not.
fn reason_clause() -> String {
    format!(
        "1 validation error detected: Value at 'reason' failed to satisfy constraint: Member \
         must have length less than or equal to {MAX_REASON}"
    )
}

#[tokio::test]
async fn a_sensitive_reason_past_its_bound_is_refused_without_the_value() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-sensitive-reason";
    create_durable_function(&router, &engine, function).await;
    let arn = start_execution(&engine, function, "reasoned-run", b"{}");

    // The rows: one character past the maximum (the recorded case), and values far past it, on
    // each operation whose `Reason` the model marks `@sensitive`. The boundary walk refuses the
    // value ahead of the handler, so the status the execution is in decides nothing here.
    for operation in ["pause", "resume"] {
        for length in [MAX_REASON + 1, MAX_REASON * 2, MAX_REASON * 8] {
            let case = format!("a {length}-character Reason on {operation}");
            // A value whose own text no message may quote back, and which is recognisable in a
            // body that did quote it.
            let reason = "s".repeat(length);
            let refused = move_execution(
                &router,
                operation,
                &arn,
                &json!({ "Reason": reason }),
            )
            .await;
            let expected = reason_clause();
            let stated = message(&refused);
            assert_eq!(
                (
                    refused.status,
                    refused.error_code().contains(VALIDATION_EXCEPTION),
                    stated.clone(),
                ),
                (400, true, expected.clone()),
                "case {case:?}: expected 400 {VALIDATION_EXCEPTION} {expected:?}, got {} {}",
                refused.status,
                body_of(&refused)
            );
            // The clause states no value at all: neither the value itself, nor any prefix of it,
            // nor a measurement of what was sent.
            let body = body_of(&refused);
            assert!(
                !body.contains("ssss") && !body.contains(&length.to_string()),
                "case {case:?}: the clause must disclose nothing of the value, got {body}"
            );
        }
    }

    // The control: a `Reason` AT the maximum is a request this service serves.
    let accepted = move_execution(
        &router,
        "pause",
        &arn,
        &json!({ "Reason": "s".repeat(MAX_REASON) }),
    )
    .await;
    assert_eq!(
        accepted.status,
        202,
        "a Reason at the member's own maximum must be served, got {} {}",
        accepted.status,
        body_of(&accepted)
    );
}

#[tokio::test]
async fn the_listing_refuses_the_name_filter_paired_with_another_filter() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-name-filter";
    create_durable_function(&router, &engine, function).await;
    for name in ["alpha", "bravo"] {
        start_execution(&engine, function, name, b"{}");
    }

    // The rows: the name paired with each status the filter admits, and with the qualifier
    // named in either place a request can name one — the `Qualifier` parameter and the
    // `FunctionName` itself — each with the execution NAME and the other filter's VALUE the
    // refusal must state nothing of.
    let rows: Vec<(String, String, String, &str, &str)> = vec![
        (
            "the name and a status the execution is in".to_string(),
            function.to_string(),
            format!("?DurableExecutionName=alpha&Statuses={STATUS_RUNNING}"),
            "alpha",
            STATUS_RUNNING,
        ),
        (
            "the name and a status no execution is in".to_string(),
            function.to_string(),
            format!("?DurableExecutionName=alpha&Statuses={STATUS_SUCCEEDED}"),
            "alpha",
            STATUS_SUCCEEDED,
        ),
        (
            "the name and the unpublished version's own label".to_string(),
            function.to_string(),
            "?DurableExecutionName=alpha&Qualifier=%24LATEST".to_string(),
            "alpha",
            "$LATEST",
        ),
        (
            "the name and a published version number".to_string(),
            function.to_string(),
            "?DurableExecutionName=bravo&Qualifier=1".to_string(),
            "bravo",
            "1",
        ),
        (
            "the name, with the qualifier carried by the function reference".to_string(),
            format!("{function}:%24LATEST"),
            "?DurableExecutionName=alpha".to_string(),
            "alpha",
            "$LATEST",
        ),
    ];
    for (case, reference, query, name, other) in rows {
        let refused = list(&router, &reference, &query).await;
        let stated = message(&refused);
        // What the recording settles is that the pair is REFUSED, with this status and this
        // code, rather than answered with a page; it discloses no sentence. So what is asserted
        // OF the sentence is the half that belongs to the class — that it carries nothing of
        // the request — rather than a text that would only pin the handler's own wording.
        assert_eq!(
            (
                refused.status,
                refused.error_code().contains(INVALID_PARAMETER),
            ),
            (400, true),
            "case {case:?}: expected 400 {INVALID_PARAMETER}, got {} {}",
            refused.status,
            body_of(&refused)
        );
        assert!(
            !stated.contains(name) && !stated.contains(other) && !stated.contains(&reference),
            "case {case:?}: the refusal must state nothing of the request, got {stated:?}"
        );
        // A refused listing reports no execution at all.
        assert!(
            listed_names(&refused).is_empty(),
            "case {case:?}: a refused listing reports no execution, got {}",
            body_of(&refused)
        );
    }

    // The controls: each of those filters ON ITS OWN is a listing this service serves.
    for (case, query, expected) in [
        (
            "the name alone",
            "?DurableExecutionName=alpha".to_string(),
            vec!["alpha"],
        ),
        (
            "a status alone",
            format!("?Statuses={STATUS_RUNNING}"),
            vec!["bravo", "alpha"],
        ),
        (
            "the unpublished version's label alone",
            "?Qualifier=%24LATEST".to_string(),
            vec!["bravo", "alpha"],
        ),
    ] {
        let served = list(&router, function, &query).await;
        let names = listed_names(&served);
        let expected: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            (served.status, names.clone()),
            (200, expected.clone()),
            "case {case:?}: expected 200 {expected:?}, got {} {}",
            served.status,
            body_of(&served)
        );
    }
}
