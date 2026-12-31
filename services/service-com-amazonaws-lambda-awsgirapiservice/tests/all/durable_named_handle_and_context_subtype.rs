// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how a durable execution is ADDRESSED and how the operations a durable
//! handler takes are CATEGORISED: `Invoke`, `ResumeDurableExecution`, `StopDurableExecution`,
//! `DeleteDurableExecution`, `GetDurableExecution`, `GetDurableExecutionHistory`,
//! `CheckpointDurableExecution` and `InvokeWithResponseStream`, over real HTTP requests
//! through the router.
//!
//! The rules asserted here, each over a table spanning its class:
//!
//! 1. **Every free part of a `DurableExecutionArn` is read on the width the model declares for
//!    the thing that part names, before anything is looked up.** The two trailing segments are
//!    the execution's NAME and its id (`GetDurableExecution` pairs `DurableExecutionArn` with
//!    `DurableExecutionName`), and the member's `@pattern` writes each as an unbounded run of
//!    its alphabet — so the name is read on `DurableExecutionName`'s own `@length`
//!    (`smithy_query(query="shape",shape="DurableExecutionName")` — 1..64): a handle whose name
//!    segment is within it is WELL FORMED and draws the not-found of the execution it addresses
//!    (`404 ResourceNotFoundException`, `Durable Execution does not exist`), while one past it
//!    addresses nothing this endpoint could have minted and is refused as the parameter value it
//!    is (`400 InvalidParameterValueException`, `Invalid durable execution arn: '<the value
//!    sent>'`).
//! 2. **A durable execution's handle is a function of the function version it runs on and the
//!    NAME it was started under**, so the ARN of a named run is stable: starting a name the
//!    function does not hold answers the same `DurableExecutionArn` — trailing id segment
//!    included — as the execution of that name that was deleted before it, while a different
//!    name, a different version or a different function is a different handle.
//! 3. **An operation's SUBTYPE is the operation's own fact, reported back by every event of
//!    it** (`OperationUpdate$SubType` → `Event$SubType`, "the subtype of the operation,
//!    providing additional categorization"), and the durable programming model names a CHILD
//!    CONTEXT with the operation that opened it (`RunInChildContext`): a context that returns
//!    is `[ContextStarted, ContextSucceeded]` under one id and one that raises is
//!    `[ContextStarted, ContextFailed]` carrying the error its work raised, each event naming
//!    the context and that subtype, while an operation checkpointed with no subtype reports
//!    none.
//! 4. **A function configured for durable execution is not invocable through response
//!    streaming**: `InvokeWithResponseStream` of one is refused `400
//!    InvalidParameterValueException` with `You cannot invoke a durable function using response
//!    streaming.`, the whole sentence fixed text.
//! 5. **A refusal of the CHECKPOINT API reaches the durable handler that made the call exactly
//!    as it reaches a client**: an update whose `ParentId` is past the width the model declares
//!    for an operation id is answered the boundary's own clause naming that member under the
//!    index of the update that carried it, the refused update records nothing, and what the
//!    handler made of the answer reaches the caller in the invocation's response payload.
//!
//! Nothing here sleeps on the emulator's behalf: the activation a create owes and the removal a
//! delete owes are both owed by the CLOCK, so each due instant is moved into the past in the
//! store exactly as `function_lifecycle.rs` moves the activation.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the operations addressed by a `DurableExecutionArn` are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// Where `InvokeWithResponseStream` is bound
/// (`POST /2021-11-15/functions/{FunctionName}/response-streaming-invocations`).
const STREAMING_URI: &str = "/2021-11-15/functions";

/// The request header `Invoke$DurableExecutionName` is bound to, and the response header
/// `Invoke$DurableExecutionArn` is bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
/// See [`NAME_HEADER`].
const ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The module every package below holds its handler in, and the handler it declares.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The `DurableConfig$ExecutionTimeout` every function here runs under, in seconds: far longer
/// than anything a row takes, so no row's execution times out, and inside the span one
/// invocation of a function may run — a version whose execution may outlast that span takes
/// asynchronous invocations only, and the rows here invoke synchronously.
const EXECUTION_TIMEOUT: u64 = 900;

/// The function `Timeout`, in seconds: generous against every row's own work, so no run is cut
/// off by it.
const FUNCTION_TIMEOUT: u64 = 60;

/// The `@length` maximum the model gives the execution's own NAME
/// (`smithy_query(query="shape",shape="DurableExecutionName")` — 1..64).
const EXECUTION_NAME_MAX: usize = 64;

/// The `@length` maximum the model gives the id of one OPERATION of an execution, which is the
/// member a checkpoint names a parent operation under
/// (`smithy_query(query="shape",shape="OperationUpdate")`, `OperationUpdate$ParentId` — 1..64).
const OPERATION_ID_MAX: usize = 64;

/// The WHOLE sentence every operation of this surface answers for an execution this account
/// does not hold (`crate::state::DURABLE_EXECUTION_DOES_NOT_EXIST_MESSAGE`).
const EXECUTION_DOES_NOT_EXIST: &str = "Durable Execution does not exist";

/// The FIXED text the refusal of a value that does not read as a durable-execution ARN opens
/// with; the value the request carried follows it, single-quoted.
const UNREADABLE_ARN_PREFIX: &str = "Invalid durable execution arn: ";

/// The WHOLE sentence a response-streaming invocation of a durable function is refused with.
const DURABLE_STREAMING_REFUSAL: &str =
    "You cannot invoke a durable function using response streaming.";

/// The modelled errors this suite asserts on.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
/// See [`INVALID_PARAMETER`].
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The `ExecutionStatus` a run that returned leaves the execution in, and the one it is in
/// while the deletion it was asked for is still due
/// (`smithy_query(query="shape",shape="ExecutionStatus")`).
const SUCCEEDED: &str = "SUCCEEDED";
/// See [`SUCCEEDED`].
const DELETING: &str = "DELETING";

/// The `OperationSubType` the programming model names a child context with.
const RUN_IN_CHILD_CONTEXT: &str = "RunInChildContext";

/// A .zip deployment package holding `source` as the handler's module.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// A function running `source`, durable when `durable` says so, brought to the state an
/// invocation needs.
async fn create_runnable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    source: &str,
    durable: bool,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": HANDLER,
        "Timeout": FUNCTION_TIMEOUT,
        "Code": { "ZipFile": zip_file(&package(source)) },
    });
    if durable {
        body["DurableConfig"] = json!({ "ExecutionTimeout": EXECUTION_TIMEOUT });
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `Invoke` `reference` as the start of the durable execution named `execution`.
async fn invoke_named(
    router: &MultiServiceRouter,
    reference: &str,
    execution: &str,
    event: &Value,
) -> Answer {
    send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{reference}/invocations"),
        "application/json",
        serde_json::to_vec(event).expect("the event serializes"),
        &[(NAME_HEADER, execution.to_string())],
    )
    .await
}

/// A `DurableExecutionArn` in a path label that is not greedy: its slashes are percent-encoded
/// exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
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

/// `GetDurableExecutionHistory` on `arn`.
async fn history(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/history", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// `DeleteDurableExecution` on `arn`.
async fn delete_execution(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "DELETE",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// The events a history answer reports.
fn events(answer: &Answer) -> Vec<Value> {
    answer
        .json()
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The refusal sentence an answer carries, under either spelling the model's error shapes give
/// the member.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// Move the instant every accepted deletion falls due into the past, so the removal the clock
/// owes is observed without waiting for it.
fn make_delete_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        for execution in function.durable_executions.values_mut() {
            if execution.lifecycle.deleted_due.is_some() {
                execution.lifecycle.deleted_due = Some(past);
            }
        }
    }
}

/// A handler that drives `CheckpointDurableExecution` itself, with the execution and the token
/// its own event handed it — the call the durable-execution SDK makes on a handler's behalf —
/// once per width its event names for `OperationUpdate$ParentId`, and reports what the service
/// answered each of them.
const CHECKPOINT_PARENT_ID_HANDLER: &str = r#"
import boto3
from botocore.exceptions import ClientError

from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    client = boto3.client("lambda")
    seen = {}
    token = event["CheckpointToken"]
    for leg in event["legs"]:
        name = leg["name"]
        try:
            answered = client.checkpoint_durable_execution(
                DurableExecutionArn=event["DurableExecutionArn"],
                CheckpointToken=token,
                Updates=[
                    {
                        "Id": "inner-" + name,
                        "ParentId": "o" * leg["width"],
                        "Type": "STEP",
                        "Action": "START",
                        "Name": name,
                    }
                ],
            )
            token = answered["CheckpointToken"]
            seen[name] = ["accepted"]
        except ClientError as error:
            seen[name] = [
                error.response["Error"]["Code"],
                error.response["Error"]["Message"],
            ]
    return {"seen": seen}
"#;

/// A handler that returns at once, so the execution it starts settles without the run taking
/// any operation of its own.
const PLAIN_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    return {"ran": True}
"#;

/// A handler that runs two CHILD CONTEXTS: one that returns a value, and one whose work
/// raises — which the handler catches, so the execution still ends `SUCCEEDED`.
const CHILD_CONTEXT_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution, durable_step


@durable_step
def charge(context, amount):
    return {"charged": amount}


@durable_execution
def lambda_handler(event, context):
    def tally(child):
        return child.step(charge(event["amount"]))

    def settle(child):
        raise ValueError(event["detail"])

    carried = {"tally": context.run_in_child_context(tally, name="tally")}
    try:
        context.run_in_child_context(settle, name="settle")
    except ValueError as error:
        carried["caught"] = str(error)
    return carried
"#;

/// One row of the handle-width table: how the execution-name segment is written, and what the
/// handle carrying it is answered.
struct NameWidthRow {
    case: &'static str,
    /// The name segment the handle carries.
    name: String,
    /// Whether the handle READS as the identifier at all: a name inside its own bound does and
    /// addresses the execution that is missing; one past it does not.
    well_formed: bool,
}

/// The rows: the name segment at the narrowest the member admits, at its maximum, one
/// character past it, and far past it.
fn name_width_rows() -> Vec<NameWidthRow> {
    vec![
        NameWidthRow {
            case: "a name of the fewest characters the member admits",
            name: "e".to_string(),
            well_formed: true,
        },
        NameWidthRow {
            case: "a name at the maximum the member declares",
            name: "e".repeat(EXECUTION_NAME_MAX),
            well_formed: true,
        },
        NameWidthRow {
            case: "a name one character past that maximum",
            name: "e".repeat(EXECUTION_NAME_MAX + 1),
            well_formed: false,
        },
        NameWidthRow {
            case: "a name far past that maximum",
            name: "e".repeat(EXECUTION_NAME_MAX * 3),
            well_formed: false,
        },
    ]
}

/// RULE 1: the execution-NAME segment of a `DurableExecutionArn` is read on the width its own
/// shape declares, before the execution is looked up — so a lifecycle move asked of a handle
/// whose name segment is past that bound is refused as the parameter value it is, while one
/// inside the bound is the not-found of the execution it addresses.
#[tokio::test]
async fn the_name_segment_of_a_handle_is_read_on_the_width_its_own_shape_declares() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-handle-width";
    create_runnable_function(&router, &engine, function, PLAIN_HANDLER, true).await;

    // One live execution, whose own handle is the one every row rewrites the name segment of —
    // so every row addresses a function this account really holds.
    let live = invoke_named(&router, function, "live-run", &json!({})).await;
    let handle = live
        .header(ARN_HEADER)
        .expect("a durable invocation answers its execution's ARN");
    let (leading, trailing) = handle
        .split_once("/durable-execution/")
        .expect("the handle carries the infix its pattern lays out");
    let (_name, id) = trailing
        .split_once('/')
        .expect("the handle ends in the execution's name and its id");

    for row in name_width_rows() {
        let arn = format!("{leading}/durable-execution/{}/{id}", row.name);
        // The answer is the CONDITION's rather than the operation's, so every operation of the
        // surface that addresses an execution by its handle answers the same one.
        for operation in ["resume", "stop"] {
            let answered = json_call(
                &router,
                "POST",
                &format!("{DURABLE_EXECUTIONS_URI}/{}/{operation}", in_path(&arn)),
                &json!({}),
            )
            .await;
            let expected = if row.well_formed {
                (
                    404,
                    RESOURCE_NOT_FOUND.to_string(),
                    EXECUTION_DOES_NOT_EXIST.to_string(),
                )
            } else {
                (
                    400,
                    INVALID_PARAMETER.to_string(),
                    format!("{UNREADABLE_ARN_PREFIX}'{arn}'"),
                )
            };
            let got = (
                answered.status,
                answered.error_code(),
                message(&answered),
            );
            assert_eq!(
                got, expected,
                "case {:?} on {operation}: expected {expected:?}, got {got:?}",
                row.case
            );
        }
    }

    // …and the refusals moved nothing: the execution the rows were derived from is still the
    // one the run left behind.
    let read = get_execution(&router, &handle).await;
    assert_eq!(
        (read.status, read.string("Status")),
        (200, Some(SUCCEEDED.to_string())),
        "the refused moves must leave the live execution where it was, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
}

/// RULE 2: the handle of a NAMED durable execution is derived from the function version it
/// runs on and that name, so a name started again after its execution was deleted comes back
/// under the same `DurableExecutionArn` — trailing id segment included.
#[tokio::test]
async fn a_deleted_name_started_again_comes_back_under_the_same_handle() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-handle-reuse";
    create_runnable_function(&router, &engine, function, PLAIN_HANDLER, true).await;

    let execution = "reused-name";
    let first = invoke_named(&router, function, execution, &json!({ "run": 1 })).await;
    let first_arn = first
        .header(ARN_HEADER)
        .expect("a durable invocation answers its execution's ARN");
    assert_eq!(
        (first.status, first.header("x-amz-function-error")),
        (200, None),
        "the first run must return, got {} {}",
        first.status,
        String::from_utf8_lossy(&first.body)
    );

    // The execution the run left behind is terminal, so its deletion is accepted — and it is
    // gone once the removal the clock owes falls due.
    let accepted = delete_execution(&router, &first_arn).await;
    assert_eq!(
        accepted.status,
        202,
        "the delete of a terminal execution must be accepted, got {} {}",
        accepted.status,
        String::from_utf8_lossy(&accepted.body)
    );
    assert_eq!(
        get_execution(&router, &first_arn).await.string("Status"),
        Some(DELETING.to_string()),
        "the execution must be {DELETING} until its removal is due"
    );
    make_delete_due(&engine);
    for read in [
        get_execution(&router, &first_arn).await,
        history(&router, &first_arn).await,
        delete_execution(&router, &first_arn).await,
    ] {
        let got = (read.status, read.error_code(), message(&read));
        assert_eq!(
            got,
            (
                404,
                RESOURCE_NOT_FOUND.to_string(),
                EXECUTION_DOES_NOT_EXIST.to_string()
            ),
            "every read of a deleted execution is its not-found, got {got:?}"
        );
    }

    // …and the SAME name started again is the same handle, carrying its own run.
    let second = invoke_named(&router, function, execution, &json!({ "run": 2 })).await;
    let second_arn = second
        .header(ARN_HEADER)
        .expect("a durable invocation answers its execution's ARN");
    assert_eq!(
        second_arn, first_arn,
        "a run under a freed name must reuse the execution's handle, got {second_arn:?} for \
         {first_arn:?}"
    );
    let read = get_execution(&router, &second_arn).await;
    assert_eq!(
        (read.status, read.string("Status"), read.string("InputPayload")),
        (
            200,
            Some(SUCCEEDED.to_string()),
            Some(json!({ "run": 2 }).to_string())
        ),
        "the reused handle must address the NEW run, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
}

/// RULE 2, the other half: a handle is a function of the function version and the name, so a
/// different name and a different function are each a different handle — and one name is one
/// handle however often it is read.
#[tokio::test]
async fn a_handle_tells_one_named_execution_from_every_other() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    for function in ["durable-handles-a", "durable-handles-b"] {
        create_runnable_function(&router, &engine, function, PLAIN_HANDLER, true).await;
    }

    // (case, the function invoked, the execution name). A name is unique within the FUNCTION
    // (`Invoke$DurableExecutionName`: "each durable execution name must be unique within the
    // function"), so no two rows of one function share a name: a repeat under a name a function
    // already holds is answered that execution rather than starting a second one.
    let rows: Vec<(&str, &str, &str)> = vec![
        ("a name of one function", "durable-handles-a", "alpha"),
        ("another name of that function", "durable-handles-a", "beta"),
        (
            "a name differing in one character",
            "durable-handles-a",
            "alpha-1",
        ),
        (
            "the first name on another function",
            "durable-handles-b",
            "alpha",
        ),
    ];
    let mut handles: Vec<(&str, String)> = Vec::new();
    for (case, reference, execution) in &rows {
        let invoked = invoke_named(&router, reference, execution, &json!({})).await;
        let arn = invoked.header(ARN_HEADER).unwrap_or_else(|| {
            panic!(
                "case {case:?}: a durable invocation answers its execution's ARN, got {} {}",
                invoked.status,
                String::from_utf8_lossy(&invoked.body)
            )
        });
        handles.push((case, arn));
    }
    for (index, (case, arn)) in handles.iter().enumerate() {
        for (other_case, other) in handles.iter().skip(index + 1) {
            assert_ne!(
                arn, other,
                "case {case:?} and case {other_case:?}: two different named executions must not \
                 share one handle, both answered {arn:?}"
            );
        }
    }

    // …and reading one of them again reports the handle it was started under, so the handle is
    // the execution's own rather than one minted per answer.
    let (_, first) = &handles[0];
    let read = get_execution(&router, first).await;
    assert_eq!(
        (read.status, read.string("DurableExecutionArn")),
        (200, Some(first.clone())),
        "a read of an execution reports the handle it was started under, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
}

/// RULE 3: every event of an operation reports the SUBTYPE that operation was checkpointed
/// with, and the durable programming model names a child context with the operation that opened
/// it — so each context a handler ran is a pair of events under one id, carrying its own name
/// and that subtype, and the operations taken inside it name it as their parent.
#[tokio::test]
async fn the_events_of_a_child_context_name_the_operation_that_opened_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-child-contexts";
    create_runnable_function(&router, &engine, function, CHILD_CONTEXT_HANDLER, true).await;

    let detail = "the card was declined";
    let invoked = invoke_named(
        &router,
        function,
        "contexts",
        &json!({ "amount": 7, "detail": detail }),
    )
    .await;
    assert_eq!(
        (invoked.status, invoked.header("x-amz-function-error")),
        (200, None),
        "the handler must catch its child context's failure and return, got {} {}",
        invoked.status,
        String::from_utf8_lossy(&invoked.body)
    );
    assert_eq!(
        invoked.json(),
        json!({ "tally": { "charged": 7 }, "caught": detail }),
        "expected the handler's own value, got {}",
        String::from_utf8_lossy(&invoked.body)
    );
    let arn = invoked
        .header(ARN_HEADER)
        .expect("a durable invocation answers its execution's ARN");
    let recorded = events(&history(&router, &arn).await);

    // The events the CONTEXTS are: selected the way a reader of a history selects them, by the
    // subtype the operation carries.
    let contexts: Vec<&Value> = recorded
        .iter()
        .filter(|event| event["SubType"].as_str() == Some(RUN_IN_CHILD_CONTEXT))
        .collect();
    // (the context's name, the events it is recorded as)
    let expected: Vec<(&str, Vec<&str>)> = vec![
        ("tally", vec!["ContextStarted", "ContextSucceeded"]),
        ("settle", vec!["ContextStarted", "ContextFailed"]),
    ];
    for (name, types) in &expected {
        let of_name: Vec<&&Value> = contexts
            .iter()
            .filter(|event| event["Name"].as_str() == Some(*name))
            .collect();
        let got: Vec<&str> = of_name
            .iter()
            .filter_map(|event| event["EventType"].as_str())
            .collect();
        assert_eq!(
            &got, types,
            "case {name:?}: expected the events the context is recorded as, got {recorded:?}"
        );
        // Both events of one context are the SAME operation, so they carry one id.
        let ids: Vec<&str> = of_name
            .iter()
            .filter_map(|event| event["Id"].as_str())
            .collect();
        assert!(
            ids.len() == types.len() && ids.windows(2).all(|pair| pair[0] == pair[1]),
            "case {name:?}: the events of one context carry one operation id, got {ids:?}"
        );
    }

    // The context that RAISED carries the error its work raised, as the envelope the model
    // declares for it (`ContextFailedDetails$Error`, an `EventError` of the error payload and
    // whether it was truncated).
    let failed = contexts
        .iter()
        .find(|event| event["EventType"].as_str() == Some("ContextFailed"))
        .cloned()
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        failed["ContextFailedDetails"]["Error"],
        json!({
            "Payload": { "ErrorType": "ValueError", "ErrorMessage": detail },
            "Truncated": false,
        }),
        "expected the error the child context's work raised, got {failed}"
    );

    // The execution the handler caught that failure in still SUCCEEDED, and the step the
    // returning context took names that context as its parent.
    let last = recorded.last().cloned().unwrap_or(Value::Null);
    assert_eq!(
        last["EventType"].as_str(),
        Some("ExecutionSucceeded"),
        "the execution must end succeeded, got {recorded:?}"
    );
    let tally_id = contexts
        .iter()
        .find(|event| event["Name"].as_str() == Some("tally"))
        .and_then(|event| event["Id"].as_str())
        .unwrap_or_default()
        .to_string();
    let steps: Vec<&Value> = recorded
        .iter()
        .filter(|event| {
            event["EventType"]
                .as_str()
                .is_some_and(|kind| kind.starts_with("Step"))
        })
        .collect();
    assert!(
        !steps.is_empty()
            && steps.iter().all(|event| {
                event["ParentId"].as_str() == Some(tally_id.as_str())
                    && event["SubType"].is_null()
            }),
        "the operations of a child context name it as their parent and carry no subtype of \
         their own, got {steps:?} for {tally_id:?}"
    );
}

/// RULE 3, read through the API the SDK drives: a checkpoint's own `SubType` is reported back
/// on the events of the operation it was carried for, whatever the subtype says — and an update
/// that carries none leaves the event reporting none.
#[tokio::test]
async fn a_checkpoints_subtype_is_reported_back_on_the_events_of_its_operation() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-checkpoint-subtype";
    create_runnable_function(&router, &engine, function, PLAIN_HANDLER, true).await;
    let arn = crate::durable_execution_checkpoints::start_execution(
        &engine,
        function,
        "subtyped",
        b"{}",
    );
    let token = crate::durable_execution_checkpoints::current_token(&engine, function, "subtyped")
        .expect("a running execution holds a token");

    // (case, the update's own `SubType`, what the event must report)
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "the subtype the model names a child context with",
            json!(RUN_IN_CHILD_CONTEXT),
            json!(RUN_IN_CHILD_CONTEXT),
        ),
        (
            "a subtype of one character",
            json!("s"),
            json!("s"),
        ),
        (
            "a subtype at the width its member declares",
            json!("s".repeat(32)),
            json!("s".repeat(32)),
        ),
        ("no subtype at all", Value::Null, Value::Null),
    ];
    let mut carried = token;
    for (index, (case, sent, reported)) in rows.iter().enumerate() {
        let mut update = json!({
            "Id": format!("op-{index}"),
            "Name": format!("named-{index}"),
            "Type": "CONTEXT",
            "Action": "START",
        });
        if !sent.is_null() {
            update["SubType"] = sent.clone();
        }
        let answered = crate::durable_execution_checkpoints::checkpoint(
            &router,
            &arn,
            &json!({ "CheckpointToken": carried, "Updates": [update] }),
        )
        .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: the checkpoint must be applied, got {} {}",
            answered.status,
            String::from_utf8_lossy(&answered.body)
        );
        carried = answered
            .string("CheckpointToken")
            .expect("an applied checkpoint answers the next token");
        let recorded = events(&history(&router, &arn).await);
        let event = recorded
            .iter()
            .find(|event| event["Id"].as_str() == Some(format!("op-{index}").as_str()))
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            event["SubType"], *reported,
            "case {case:?}: expected the event to report the subtype the update carried, got \
             {event}"
        );
    }
}

/// RULE 4: a function configured for durable execution is not invocable through response
/// streaming, and the refusal is the whole fixed sentence AWS words it with — while a function
/// that is not durable is served by the same entry point.
#[tokio::test]
async fn a_durable_function_is_refused_by_the_response_streaming_entry_point() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_runnable_function(&router, &engine, "streamed-durable", PLAIN_HANDLER, true).await;
    create_runnable_function(&router, &engine, "streamed-plain", PLAIN_HANDLER, false).await;
    // A durable function whose configuration names no member of its own, which is durable all
    // the same.
    let bare = create_function(
        &router,
        &json!({
            "FunctionName": "streamed-durable-bare",
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "DurableConfig": {},
            "Code": { "ZipFile": zip_file(&package(PLAIN_HANDLER)) },
        }),
    )
    .await;
    assert_eq!(
        bare.status,
        201,
        "CreateFunction must answer 201, got {} {}",
        bare.status,
        String::from_utf8_lossy(&bare.body)
    );
    make_activation_due(&engine);

    for case in ["streamed-durable", "streamed-durable-bare"] {
        let answered = send(
            &router,
            "POST",
            &format!("{STREAMING_URI}/{case}/response-streaming-invocations"),
            "application/json",
            b"{}".to_vec(),
            &[],
        )
        .await;
        let got = (
            answered.status,
            answered.error_code(),
            message(&answered),
        );
        assert_eq!(
            got,
            (
                400,
                INVALID_PARAMETER.to_string(),
                DURABLE_STREAMING_REFUSAL.to_string()
            ),
            "case {case:?}: expected the refusal of a durable function, got {got:?}"
        );
    }

    let served = send(
        &router,
        "POST",
        &format!("{STREAMING_URI}/streamed-plain/response-streaming-invocations"),
        "application/json",
        b"{}".to_vec(),
        &[],
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "a function that is not durable must be served by the same entry point, got {} {}",
        served.status,
        String::from_utf8_lossy(&served.body)
    );
}

/// RULE 5: a refusal of the CHECKPOINT API reaches the durable handler that made the call
/// exactly as it reaches a client — so a handler that checkpoints an update whose `ParentId` is
/// past the width the model declares for it (`OperationUpdate$ParentId`, `@length(min: 1, max:
/// 64)`) is answered the boundary's own clause, naming that member under the index of the
/// update that carried it, nothing of the refused update is recorded, and what the handler made
/// of the answer reaches the caller in the invocation's own response payload.
#[tokio::test]
async fn a_checkpoint_refusal_reaches_the_handler_that_made_the_call_and_its_caller() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-checkpoint-parent-id";
    create_runnable_function(
        &router,
        &engine,
        function,
        CHECKPOINT_PARENT_ID_HANDLER,
        true,
    )
    .await;

    // The widths the handler checkpoints under, one leg each: inside the bound, AT it, and one
    // character past it.
    let widths: [usize; 3] = [1, OPERATION_ID_MAX, OPERATION_ID_MAX + 1];
    let legs: Vec<Value> = widths
        .iter()
        .map(|width| json!({ "name": format!("w{width}"), "width": width }))
        .collect();
    let invoked = invoke_named(
        &router,
        function,
        "checkpointed",
        &json!({ "legs": legs.clone() }),
    )
    .await;
    assert_eq!(
        (invoked.status, invoked.header("x-amz-function-error")),
        (200, None),
        "the handler must run and return what it was answered, got {} {}",
        invoked.status,
        String::from_utf8_lossy(&invoked.body)
    );
    let seen = invoked.json();
    for width in widths {
        let name = format!("w{width}");
        let answered = seen["seen"][name.as_str()].clone();
        let expected = if width <= OPERATION_ID_MAX {
            json!(["accepted"])
        } else {
            json!([
                "ValidationException",
                format!(
                    "1 validation error detected: Value '{}' at 'updates.1.member.parentId' \
                     failed to satisfy constraint: Member must have length less than or equal \
                     to {OPERATION_ID_MAX}",
                    "o".repeat(width)
                )
            ])
        };
        assert_eq!(
            answered, expected,
            "case {name:?}: expected the handler to be answered {expected}, got {}",
            String::from_utf8_lossy(&invoked.body)
        );
    }

    // …and the history holds the operations of the ACCEPTED checkpoints and nothing of the
    // refused one.
    let arn = invoked
        .header(ARN_HEADER)
        .expect("a durable invocation answers its execution's ARN");
    let recorded = events(&history(&router, &arn).await);
    let operations: Vec<&str> = recorded
        .iter()
        .filter_map(|event| event["Id"].as_str())
        .collect();
    let expected: Vec<String> = widths
        .iter()
        .filter(|width| **width <= OPERATION_ID_MAX)
        .map(|width| format!("inner-w{width}"))
        .collect();
    assert_eq!(
        operations, expected,
        "expected only the accepted updates to be recorded, got {recorded:?}"
    );
}
