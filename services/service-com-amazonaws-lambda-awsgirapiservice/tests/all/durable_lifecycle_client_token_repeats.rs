// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `ClientToken` of the lifecycle moves a caller asks of one durable
//! execution: `PauseDurableExecution`, `ResumeDurableExecution`, `GetDurableExecution` and
//! `GetDurableExecutionHistory` over real HTTP requests through the router.
//!
//! The RULE asserted over the table below: both operations carry an `@idempotencyToken`
//! `ClientToken` — "a unique, case-sensitive identifier that you provide so that the request
//! completes no more than one time. If you repeat a request with the same client token and
//! parameters within 15 minutes, Lambda doesn't resume the execution again and returns a
//! successful response instead of an error" (`ResumeDurableExecution$ClientToken`, and
//! `PauseDurableExecution$ClientToken` says the same of a pause) — so the token identifies the
//! request it was accepted for for the whole window, HOWEVER far the move it asked for has got
//! in the meantime: a repeat of it answers success again and applies nothing a second time. A
//! call that carries another token, or that re-uses the token while asking for something else,
//! is a SECOND request, which the execution's own status then decides — the modelled
//! `ResourceConflictException` for an execution the move cannot be admitted from.
//!
//! The rows differ along what the rule generalises over: whether the move the repeat repeats has
//! already taken effect, which token the repeat carries, and whether it asks for the same
//! parameters — and the suite closes on the same rule for a PAUSE repeated after it took effect.
//!
//! Nothing here sleeps: the pause and the resume are each owed by the CLOCK, so their due
//! instants are moved into the past in the store exactly as `function_lifecycle.rs` moves a
//! function's activation.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::start_execution;
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// Where the durable-execution operations are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The `ExecutionStatus` values this suite asserts on
/// (`smithy_query(query="shape", shape="ExecutionStatus")`).
const RUNNING: &str = "RUNNING";
const PAUSED: &str = "PAUSED";

/// The model's `EventType` values this suite counts
/// (`smithy_query(query="shape", shape="EventType")`).
const EVENT_EXECUTION_PAUSED: &str = "ExecutionPaused";
const EVENT_EXECUTION_RESUMED: &str = "ExecutionResumed";

/// The status each accepted lifecycle call answers (`@http(code: 202)` on both).
const ACCEPTED: u16 = 202;
/// The status the modelled `ResourceConflictException` is bound to.
const CONFLICT: u16 = 409;

/// The token the pause that precedes every row carries.
const PAUSE_TOKEN: &str = "paused-once";
/// The reason it states.
const PAUSE_REASON: &str = "the account is under review";

/// The token the resume every row repeats carries, and the reason it states.
const RESUME_TOKEN: &str = "resumed-once";
/// See [`RESUME_TOKEN`].
const RESUME_REASON: &str = "the review finished";

/// A durable function to hold the executions, brought to the state a start needs. Its package
/// never runs here: every row drives the lifecycle calls alone.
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
            "Runtime": "python3.13",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 60,
            "DurableConfig": { "ExecutionTimeout": 3_600 },
            "Code": { "ZipFile": zip_file(&package_bytes(512)) },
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

/// A `DurableExecutionArn` in a path label that is not greedy: its slashes are percent-encoded
/// exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// One lifecycle move, asked of the execution `arn` addresses with the request body `body`.
async fn lifecycle_call(
    router: &MultiServiceRouter,
    arn: &str,
    operation: &str,
    body: &Value,
) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/{operation}", in_path(arn)),
        body,
    )
    .await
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

/// How many events of type `event_type` the history of `arn` reports.
async fn event_count(router: &MultiServiceRouter, arn: &str, event_type: &str) -> usize {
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
                .filter(|event| event["EventType"].as_str() == Some(event_type))
                .count()
        })
        .unwrap_or_default()
}

/// Move the instant every accepted pause falls due into the past, so the move the clock owes is
/// observed without waiting for it.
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

/// Move the instant every accepted resume falls due into the past; see [`make_pause_due`].
fn make_resume_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        for execution in function.durable_executions.values_mut() {
            if execution.lifecycle.running_due.is_some() {
                execution.lifecycle.running_due = Some(past);
            }
        }
    }
}

/// One row: the repeat a client sends after a resume was accepted, and what it must be answered.
struct RepeatRow {
    case: &'static str,
    /// Whether the resume being repeated has already taken effect when the repeat arrives.
    after_the_move: bool,
    /// The `ClientToken` the repeat carries.
    token: &'static str,
    /// The `Reason` it carries.
    reason: &'static str,
    /// The status it must be answered.
    status: u16,
}

/// The rows: the same request repeated on either side of the instant its move took effect, and
/// the two ways a call is a SECOND request rather than a repeat.
fn repeat_rows() -> Vec<RepeatRow> {
    vec![
        RepeatRow {
            case: "the same token and parameters, after the resume took effect",
            after_the_move: true,
            token: RESUME_TOKEN,
            reason: RESUME_REASON,
            status: ACCEPTED,
        },
        RepeatRow {
            case: "the same token and parameters, while the resume is still falling due",
            after_the_move: false,
            token: RESUME_TOKEN,
            reason: RESUME_REASON,
            status: ACCEPTED,
        },
        RepeatRow {
            case: "the accepted token asking for another reason, after the resume took effect",
            after_the_move: true,
            token: RESUME_TOKEN,
            reason: "someone else closed the review",
            status: CONFLICT,
        },
        RepeatRow {
            case: "another token, after the resume took effect",
            after_the_move: true,
            token: "resumed-again",
            reason: RESUME_REASON,
            status: CONFLICT,
        },
    ]
}

/// RULE: a repeat carrying the `ClientToken` and the parameters of the resume already accepted
/// answers success again and resumes nothing a second time, however far that resume has got;
/// every other call is a second request the execution's status decides.
#[tokio::test]
async fn a_repeated_resume_token_resumes_the_execution_once() {
    for (index, row) in repeat_rows().iter().enumerate() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-resume-token";
        create_durable_function(&router, &engine, function).await;
        let name = format!("resumed-{index}");
        let arn = start_execution(&engine, function, &name, b"{}");

        // The execution has to be PAUSED for a resume to be admitted at all, and the pause has
        // to have taken effect so the resume is one the clock owes rather than one that cancels
        // it.
        let paused = lifecycle_call(
            &router,
            &arn,
            "pause",
            &json!({ "ClientToken": PAUSE_TOKEN, "Reason": PAUSE_REASON }),
        )
        .await;
        assert_eq!(
            paused.status,
            ACCEPTED,
            "case {:?}: the pause must be accepted, got {} {}",
            row.case,
            paused.status,
            String::from_utf8_lossy(&paused.body)
        );
        make_pause_due(&engine);
        let read = get_execution(&router, &arn).await;
        assert_eq!(
            read.string("Status"),
            Some(PAUSED.to_string()),
            "case {:?}: the execution must be {PAUSED} before the resume, got {}",
            row.case,
            String::from_utf8_lossy(&read.body)
        );

        let resumed = lifecycle_call(
            &router,
            &arn,
            "resume",
            &json!({ "ClientToken": RESUME_TOKEN, "Reason": RESUME_REASON }),
        )
        .await;
        assert_eq!(
            resumed.status,
            ACCEPTED,
            "case {:?}: the resume must be accepted, got {} {}",
            row.case,
            resumed.status,
            String::from_utf8_lossy(&resumed.body)
        );
        if row.after_the_move {
            make_resume_due(&engine);
            let running = get_execution(&router, &arn).await;
            assert_eq!(
                running.string("Status"),
                Some(RUNNING.to_string()),
                "case {:?}: the resume must have taken effect, got {}",
                row.case,
                String::from_utf8_lossy(&running.body)
            );
        }

        let repeat = lifecycle_call(
            &router,
            &arn,
            "resume",
            &json!({ "ClientToken": row.token, "Reason": row.reason }),
        )
        .await;
        assert_eq!(
            repeat.status,
            row.status,
            "case {:?}: expected the repeat to answer {}, got {} {}",
            row.case,
            row.status,
            repeat.status,
            String::from_utf8_lossy(&repeat.body)
        );
        if row.status == CONFLICT {
            assert!(
                repeat.error_code().contains("ResourceConflictException"),
                "case {:?}: expected the modelled ResourceConflictException, got {:?}",
                row.case,
                repeat.error_code()
            );
        }

        // Whatever the repeat was answered, the execution was resumed ONCE: it is running again
        // and its history carries the one resume the accepted call recorded.
        make_resume_due(&engine);
        let settled = get_execution(&router, &arn).await;
        assert_eq!(
            settled.string("Status"),
            Some(RUNNING.to_string()),
            "case {:?}: the execution must be {RUNNING} after its one resume, got {}",
            row.case,
            String::from_utf8_lossy(&settled.body)
        );
        assert_eq!(
            event_count(&router, &arn, EVENT_EXECUTION_RESUMED).await,
            1,
            "case {:?}: the execution must have been resumed exactly once",
            row.case
        );
    }
}

/// RULE (the same rule, the other operation): a pause repeated with the token and the parameters
/// of the one already accepted answers success again once that pause has taken effect, and pauses
/// the execution once.
#[tokio::test]
async fn a_repeated_pause_token_pauses_the_execution_once() {
    let case = "the same token and parameters, after the pause took effect";
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-pause-token";
    create_durable_function(&router, &engine, function).await;
    let name = "paused-twice";
    let arn = start_execution(&engine, function, name, b"{}");
    let asked = json!({ "ClientToken": PAUSE_TOKEN, "Reason": PAUSE_REASON });

    let paused = lifecycle_call(&router, &arn, "pause", &asked).await;
    assert_eq!(
        paused.status,
        ACCEPTED,
        "case {case:?}: the pause must be accepted, got {} {}",
        paused.status,
        String::from_utf8_lossy(&paused.body)
    );
    make_pause_due(&engine);

    let repeat = lifecycle_call(&router, &arn, "pause", &asked).await;
    assert_eq!(
        repeat.status,
        ACCEPTED,
        "case {case:?}: the repeat must answer success again, got {} {}",
        repeat.status,
        String::from_utf8_lossy(&repeat.body)
    );
    let read = get_execution(&router, &arn).await;
    assert_eq!(
        read.string("Status"),
        Some(PAUSED.to_string()),
        "case {case:?}: the execution must be {PAUSED}, got {}",
        String::from_utf8_lossy(&read.body)
    );
    assert_eq!(
        event_count(&router, &arn, EVENT_EXECUTION_PAUSED).await,
        1,
        "case {case:?}: the execution must have been paused exactly once"
    );

    // …and a pause under ANOTHER token is a second request, which the paused execution refuses.
    let second = lifecycle_call(
        &router,
        &arn,
        "pause",
        &json!({ "ClientToken": "paused-again", "Reason": PAUSE_REASON }),
    )
    .await;
    assert_eq!(
        second.status,
        CONFLICT,
        "case {case:?}: a pause under another token must be refused {CONFLICT}, got {} {}",
        second.status,
        String::from_utf8_lossy(&second.body)
    );
    assert_eq!(
        event_count(&router, &arn, EVENT_EXECUTION_PAUSED).await,
        1,
        "case {case:?}: a refused pause must record nothing"
    );
}
