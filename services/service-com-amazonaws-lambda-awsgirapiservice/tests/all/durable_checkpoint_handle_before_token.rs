// SPDX-License-Identifier: CC0-1.0

//! WHICH of a checkpoint's two handles a refusal names, and the ORDER an enumerated member's
//! value set is listed in.
//!
//! Two rules, both about a request the service answers before it looks anything up.
//!
//! 1. **The handle this call is ADDRESSED to is named before the opaque token it carries.**
//!    `DurableExecutionArn` is the `@httpLabel` the operation addresses one execution by and
//!    `CheckpointToken` is a token identifying the state of whatever execution that handle
//!    addresses, so a value that is no handle of this endpoint at all — it does not read as the
//!    composite identifier, or it addresses another partition — identifies no execution for any
//!    token to be the state of, and the refusal names the HANDLE, quoting it back where the
//!    refusal of an unreadable one does. Whether a handle that DOES address something here
//!    resolves to a held execution is a question about the store, and is answered after the
//!    token, so a readable handle naming no execution carried beside an unusable token is still
//!    refused as the token it is not.
//!
//! 2. **An enumerated member's value set is listed in the order the service states it**, which
//!    for `OperationUpdate$Action` is `[SUCCEED, START, RETRY, CANCEL, FAIL]` — the one
//!    machine-readable statement of which actions a checkpoint may take, and not the order the
//!    model declares them in.
//!
//! Why it matters: a client keys its repair logic on which input the service named — mint a
//! fresh token, or stop retrying a handle that can never resolve — so naming the wrong one
//! sends it round a loop it can never leave; and a client reading the legal actions off the
//! refusal of an illegal one reads a different list.
//!
//! The rows differ along what each rule generalises over: which part of the composite handle is
//! wrong (the infix, the widths of the name and the id, the version, the Region, the partition),
//! the width of the token carried beside it, the operation driven (both of the two that carry a
//! `CheckpointToken`), and, for the value set, which value outside the enum was sent.

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_checkpoints::{current_token, start_execution};
use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// Where the operations addressed by a `DurableExecutionArn` are bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// The modelled errors the refusals in this suite carry: `CheckpointDurableExecution` and
/// `GetDurableExecutionState` model no 404, so every unresolvable handle is the parameter
/// violation it is, while a value outside a member's declared form is the framework's own
/// constraint envelope.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
/// See [`INVALID_PARAMETER`].
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The whole sentence a `CheckpointToken` that identifies no checkpoint state is refused with.
const INVALID_CHECKPOINT_TOKEN: &str = "Invalid checkpoint token";

/// The fixed text the refusal of a value that does not READ as a durable-execution handle opens
/// with; the value the request sent follows it, single-quoted.
const UNREADABLE_ARN_PREFIX: &str = "Invalid durable execution arn: ";

/// The whole sentence a handle that reads as one but names a PARTITION this endpoint does not
/// serve is refused with: fixed text carrying nothing of the request.
const FOREIGN_ARN: &str = "Invalid Durable Execution ARN";

/// The whole sentence the surface answers for an execution this account does not hold.
const EXECUTION_DOES_NOT_EXIST: &str = "Durable Execution does not exist";

/// The whole sentence it answers for a FUNCTION it cannot resolve at the version the handle
/// names, which is the resource that is missing before the execution derived from it.
const FUNCTION_NOT_FOUND: &str = "Function not found";

/// The value set the service states for `OperationUpdate$Action`, in the order it states it. The
/// VALUES are the model's own
/// (`smithy_query(query="shape",shape="OperationAction")`: `START | SUCCEED | FAIL | RETRY |
/// CANCEL`); the ORDER is the service's, and is spelled out here rather than derived, so this
/// pins the listing a caller reads.
const STATED_ACTION_SET: &str = "[SUCCEED, START, RETRY, CANCEL, FAIL]";

/// What each refusal is ABOUT, which is what decides the sentence it carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Named {
    /// The handle does not read as one of this endpoint at all, so the value is quoted back.
    UnreadableHandle,
    /// It reads as one and addresses another partition, so the fixed sentence is given.
    ForeignHandle,
    /// The handle addresses something here, so the TOKEN beside it is what is wrong.
    Token,
}

/// One row: a handle, and what a refusal of it names.
struct HandleRow {
    case: &'static str,
    arn: String,
    named: Named,
    /// The sentence the refusal carries once the TOKEN has passed — the resource the handle
    /// fails to address — and the empty string for a handle that addresses a held execution.
    missing: &'static str,
}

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

/// A `DurableExecutionArn` in a path label that is not greedy.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// A base64 `CheckpointToken` in a query string.
fn in_query(token: &str) -> String {
    token
        .replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D")
}

/// Drive `operation` on `arn`, carrying `token` and `updates`.
async fn drive(
    router: &MultiServiceRouter,
    operation: &str,
    arn: &str,
    token: &str,
    updates: &Value,
) -> Answer {
    let path = in_path(arn);
    match operation {
        "CheckpointDurableExecution" => json_call(
            router,
            "POST",
            &format!("{DURABLE_EXECUTIONS_URI}/{path}/checkpoint"),
            &json!({ "CheckpointToken": token, "Updates": updates }),
        )
        .await,
        "GetDurableExecutionState" => json_call(
            router,
            "GET",
            &format!(
                "{DURABLE_EXECUTIONS_URI}/{path}/state?CheckpointToken={}",
                in_query(token)
            ),
            &Value::Null,
        )
        .await,
        other => panic!("the suite drives no operation named {other}"),
    }
}

/// Create one durable function and bring it to `Active`.
async fn create_active(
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

/// RULE: a checkpoint carrying a handle that addresses nothing on this endpoint is refused by
/// the HANDLE — before the token beside it is examined, and whatever that token is — while one
/// whose handle addresses something here is refused by the TOKEN.
#[tokio::test]
async fn an_unaddressable_handle_is_named_before_the_token_beside_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-handle-order";
    create_active(&router, &engine, function).await;
    let handle = start_execution(&engine, function, "live-execution", b"{}");
    let minted = current_token(&engine, function, "live-execution")
        .expect("a running execution holds a checkpoint token");

    let prefix = handle
        .rsplit_once('/')
        .map_or(String::new(), |(head, _)| head.to_string());
    let under_id = |id: &str| format!("{prefix}/{id}");
    // The same handle padded in its id segment out to the member's own `@length` maximum
    // (1024 characters), which is inside its `@pattern`, so the framework hands it to the
    // handler.
    let padded_to_the_bound = {
        let width = 1_024 - (prefix.len() + 1);
        under_id(&"x".repeat(width))
    };

    let rows = vec![
        HandleRow {
            case: "a handle padded out to the member's own maximum width",
            arn: padded_to_the_bound,
            named: Named::UnreadableHandle,
            missing: "",
        },
        HandleRow {
            case: "an execution name wider than the name a start admits",
            arn: handle.replace("/live-execution/", &format!("/{}/", "e".repeat(65))),
            named: Named::UnreadableHandle,
            missing: "",
        },
        HandleRow {
            case: "an execution id wider than the id an operation admits",
            arn: under_id(&"a".repeat(65)),
            named: Named::UnreadableHandle,
            missing: "",
        },
        HandleRow {
            case: "a version no function of this endpoint could be at",
            arn: handle.replace(":$LATEST/", ":18446744073709551616/"),
            named: Named::UnreadableHandle,
            missing: "",
        },
        HandleRow {
            case: "a Region token naming no Region",
            arn: handle.replace("us-east-1", "xx-fake-9"),
            named: Named::UnreadableHandle,
            missing: "",
        },
        HandleRow {
            case: "a handle of another partition",
            arn: handle.replace("arn:aws:", "arn:aws-us-gov:"),
            named: Named::ForeignHandle,
            missing: "",
        },
        HandleRow {
            case: "a readable handle naming an execution nothing started",
            arn: handle.replace("/live-execution/", "/no-such-execution/"),
            named: Named::Token,
            missing: EXECUTION_DOES_NOT_EXIST,
        },
        HandleRow {
            case: "a readable handle naming a function this account does not hold",
            arn: handle.replace(function, "no-such-function"),
            named: Named::Token,
            missing: FUNCTION_NOT_FOUND,
        },
        HandleRow {
            case: "the live execution itself",
            arn: handle.clone(),
            named: Named::Token,
            missing: "",
        },
    ];

    // Every token below is inside the member's own shape — `@length(1, 2048)` with
    // `^[A-Za-z0-9+/]+={0,2}$` — so the boundary admits it and what refuses it is the rule.
    // (case, the token sent)
    let tokens: Vec<(&str, String)> = vec![
        ("a single base64 character", "A".to_string()),
        (
            "base64 of fewer bytes than a minted token",
            base64::engine::general_purpose::STANDARD.encode(b"short"),
        ),
        (
            "base64 of one byte more than a minted token",
            base64::engine::general_purpose::STANDARD.encode([7u8; 17]),
        ),
        ("the token the execution really holds", minted.clone()),
    ];

    for row in &rows {
        for (token_case, token) in &tokens {
            for operation in ["CheckpointDurableExecution", "GetDurableExecutionState"] {
                let case = format!("{operation} with {token_case} on {}", row.case);
                // A served checkpoint ROTATES the token, so the row that carries the one the
                // execution really holds reads it again each time rather than re-sending a
                // token an earlier row consumed.
                let sent = match token == &minted {
                    true => current_token(&engine, function, "live-execution")
                        .unwrap_or_else(|| minted.clone()),
                    false => token.clone(),
                };
                let answer = drive(&router, operation, &row.arn, &sent, &json!([])).await;
                // The live execution carrying the token it really holds is SERVED, which is the
                // control that makes every other row about a refusal.
                if row.named == Named::Token && row.arn == handle && token == &minted {
                    assert_eq!(
                        answer.status,
                        200,
                        "case {case:?}: the current token on the live handle must be served, got \
                         {} {}",
                        answer.status,
                        body_of(&answer)
                    );
                    continue;
                }
                let expected = match row.named {
                    Named::UnreadableHandle => format!("{UNREADABLE_ARN_PREFIX}'{}'", row.arn),
                    Named::ForeignHandle => FOREIGN_ARN.to_string(),
                    // A handle that addresses something here is judged after the token: an
                    // unusable token is the token's own refusal, and the one the execution
                    // really holds leaves the missing resource to be reported.
                    Named::Token if token == &minted => row.missing.to_string(),
                    Named::Token => INVALID_CHECKPOINT_TOKEN.to_string(),
                };
                let reported = message(&answer);
                assert_eq!(
                    (
                        answer.status,
                        answer.error_code().contains(INVALID_PARAMETER),
                        reported.as_str(),
                    ),
                    (400, true, expected.as_str()),
                    "case {case:?}: expected 400 {INVALID_PARAMETER} / {expected:?}, got {} {}",
                    answer.status,
                    body_of(&answer)
                );
            }
        }
    }
}

/// RULE: a checkpoint update whose `Action` is outside the enumerated type is refused by the
/// framework's constraint walk, and the clause lists the value set in the order the service
/// states it.
#[tokio::test]
async fn an_action_outside_the_enum_lists_the_value_set_the_service_states() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "checkpoint-action-set";
    create_active(&router, &engine, function).await;
    let handle = start_execution(&engine, function, "live-execution", b"{}");
    let minted = current_token(&engine, function, "live-execution")
        .expect("a running execution holds a checkpoint token");

    // (case, the value sent, the 1-based position of the update carrying it)
    let rows: &[(&str, &str, usize)] = &[
        ("a value the model does not declare", "PAUSE", 1),
        ("another undeclared value", "RESUME", 1),
        ("a declared value in the wrong case", "succeed", 1),
        ("an undeclared value in a later update", "PAUSE", 2),
    ];
    for (case, action, position) in rows {
        let mut updates = Vec::new();
        for index in 1..=*position {
            updates.push(json!({
                "Id": format!("outside-{index}"),
                "Type": "STEP",
                "Action": if index == *position { *action } else { "START" },
                "Name": "weigh",
            }));
        }
        let answer = drive(
            &router,
            "CheckpointDurableExecution",
            &handle,
            &minted,
            &Value::Array(updates),
        )
        .await;
        let expected = format!(
            "1 validation error detected: Value '{action}' at 'updates.{position}.member.action' \
             failed to satisfy constraint: Member must satisfy enum value set: {STATED_ACTION_SET}"
        );
        let reported = message(&answer);
        assert_eq!(
            (
                answer.status,
                answer.error_code().contains(VALIDATION_EXCEPTION),
                reported.as_str(),
            ),
            (400, true, expected.as_str()),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION} / {expected:?}, got {} {}",
            answer.status,
            body_of(&answer)
        );
    }

    // The CONTROL that makes the rows above about the value set rather than about the update:
    // a value the enum DOES declare is admitted by the walk and judged as the checkpoint it is.
    let admitted = drive(
        &router,
        "CheckpointDurableExecution",
        &handle,
        "QUFBQUFBQUFBQUFBQUFBQQ==",
        &json!([{ "Id": "outside-1", "Type": "STEP", "Action": "START", "Name": "weigh" }]),
    )
    .await;
    assert_eq!(
        (admitted.status, message(&admitted).as_str()),
        (400, INVALID_CHECKPOINT_TOKEN),
        "case \"a declared action with a token nothing minted\": expected the token's own \
         refusal, got {} {}",
        admitted.status,
        body_of(&admitted)
    );
}
