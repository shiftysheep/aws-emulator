// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the INVOCATION MODE a durable function's version serves.
//!
//! The rule under test: `DurableConfig$ExecutionTimeout` is "the maximum time (in seconds) that
//! a durable execution can run before timing out. This timeout applies to the entire durable
//! execution, not individual function invocations", so a durable version whose execution may
//! run longer than any single invocation of a function may (Lambda's published per-invocation
//! quota, 900 seconds) cannot deliver its outcome inside one invocation's response: a
//! `RequestResponse` `Invoke` of it is refused with the modelled `ModeNotSupportedException`
//! (HTTP 400, "the Lambda function doesn't support the invocation mode requested"), while the
//! asynchronous start AWS does serve is accepted, and nothing is refused for a version whose
//! execution fits inside one invocation or for a function configured for nothing durable.
//!
//! The rows differ along what the rule generalises over: the `ExecutionTimeout` the version
//! carries (at the member's floor, inside the quota, at it, one second past it, far past it,
//! and none at all) crossed with the `InvocationType` the call asks for (the documented
//! default of naming none, `RequestResponse`, `Event` and `DryRun`), and whether the function
//! is durable at all.
//!
//! The refusal stores nothing and runs nothing: the function's durable executions are read back
//! after a refused invocation and there is none.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, send, zip_file,
    Answer, ROLE,
};

/// Where `Invoke` is bound (`POST /2015-03-31/functions/{FunctionName}/invocations`).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `ListDurableExecutionsByFunction` is bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/functions";

/// The request header `Invoke$InvocationType` is bound to.
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";

/// The longest a SINGLE invocation of a function may run, in seconds: Lambda's published
/// per-invocation quota ("Function timeout: 900 seconds (15 minutes)"), which is the span a
/// durable execution's own is weighed against.
const SINGLE_INVOCATION_SECONDS: i64 = 900;

/// The published bounds of `DurableConfig$ExecutionTimeout` (`@range(min: 1, max: 31622400)`),
/// from `smithy_query(query="shape", shape="DurableConfig")`.
const EXECUTION_TIMEOUT_MIN: i64 = 1;
const EXECUTION_TIMEOUT_MAX: i64 = 31_622_400;

/// The shortest execution timeout a row's own RUN fits inside, in seconds: a row configured
/// with less than this is about the mode its version serves, and what the timeout then does to
/// the run belongs to the timeout rule.
const GENEROUS_EXECUTION_SECONDS: i64 = 60;

/// The modelled error class a refused invocation mode carries, and the status it travels with.
const MODE_NOT_SUPPORTED: &str = "ModeNotSupportedException";

/// The function `Timeout` every function here carries, in seconds: generous against a handler
/// that only answers a document, and well inside the per-invocation quota.
const FUNCTION_TIMEOUT: i64 = 30;

/// The handler every function here runs: it answers a document, so a served invocation is
/// visible as a 200 with no function error.
const HANDLER_SOURCE: &str = "def lambda_handler(event, context):\n    return {\"ok\": True}\n";

/// The module the handler above lives in, and the `Handler` naming it.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// A .zip deployment package holding `source` as the handler's module.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the entry starts");
        std::io::Write::write_all(&mut writer, source.as_bytes()).expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Create one function, durable when `execution_timeout` says so, and bring it to `Active`.
///
/// `durable` names whether the create carries a `DurableConfig` at all; `execution_timeout` is
/// the span that configuration allows one execution, absent for a configuration naming none.
async fn create_subject(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    durable: bool,
    execution_timeout: Option<i64>,
    runnable: bool,
) {
    let code = if runnable {
        zip_file(&package(HANDLER_SOURCE))
    } else {
        zip_file(&package_bytes(64))
    };
    let mut body = json!({
        "FunctionName": name,
        "Role": ROLE,
        "Runtime": "python3.12",
        "Handler": HANDLER,
        "Timeout": FUNCTION_TIMEOUT,
        "Code": { "ZipFile": code },
    });
    if durable {
        body["DurableConfig"] = match execution_timeout {
            Some(seconds) => json!({ "ExecutionTimeout": seconds }),
            None => json!({}),
        };
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "case {name:?}: CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// `Invoke` of `function`, asking for `invocation_type` when the row names one.
async fn invoke(
    router: &MultiServiceRouter,
    function: &str,
    invocation_type: Option<&str>,
) -> Answer {
    let headers: Vec<(&str, String)> = invocation_type
        .map(|named| vec![(INVOCATION_TYPE_HEADER, named.to_string())])
        .unwrap_or_default();
    send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        b"{}".to_vec(),
        &headers,
    )
    .await
}

/// The durable executions `function` holds, as its own listing reports them.
async fn executions(router: &MultiServiceRouter, function: &str) -> Vec<Value> {
    let answer = json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{function}/durable-executions"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "the listing of {function:?} must answer 200, got {} {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    answer
        .json()
        .get("DurableExecutions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The refusal sentence an answer carries, under either spelling this model's error shapes
/// give the member.
fn message(answer: &Answer) -> Option<String> {
    let body = answer.json();
    ["message", "Message"]
        .into_iter()
        .find_map(|member| body.get(member).and_then(Value::as_str))
        .map(str::to_string)
}

/// One row: the durable configuration a version carries, and whether a SYNCHRONOUS invocation
/// of it is served.
struct Row {
    case: &'static str,
    durable: bool,
    execution_timeout: Option<i64>,
    refused: bool,
}

/// The table: every published bound of `ExecutionTimeout`, the quota the rule turns on and one
/// second either side of it, a configuration naming no timeout at all, and a function
/// configured for nothing durable.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an execution timeout at the member's floor",
            durable: true,
            execution_timeout: Some(EXECUTION_TIMEOUT_MIN),
            refused: false,
        },
        Row {
            case: "an execution timeout well inside the per-invocation quota",
            durable: true,
            execution_timeout: Some(600),
            refused: false,
        },
        Row {
            case: "an execution timeout one second inside the quota",
            durable: true,
            execution_timeout: Some(SINGLE_INVOCATION_SECONDS - 1),
            refused: false,
        },
        Row {
            case: "an execution timeout at the quota",
            durable: true,
            execution_timeout: Some(SINGLE_INVOCATION_SECONDS),
            refused: false,
        },
        Row {
            case: "an execution timeout one second past the quota",
            durable: true,
            execution_timeout: Some(SINGLE_INVOCATION_SECONDS + 1),
            refused: true,
        },
        Row {
            case: "an execution timeout of an hour",
            durable: true,
            execution_timeout: Some(3_600),
            refused: true,
        },
        Row {
            case: "an execution timeout at the member's ceiling",
            durable: true,
            execution_timeout: Some(EXECUTION_TIMEOUT_MAX),
            refused: true,
        },
        Row {
            case: "a durable configuration naming no execution timeout",
            durable: true,
            execution_timeout: None,
            refused: true,
        },
        Row {
            case: "a function configured for nothing durable",
            durable: false,
            execution_timeout: None,
            refused: false,
        },
    ]
}

#[tokio::test]
async fn a_version_whose_execution_outlasts_one_invocation_is_invoked_asynchronously() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for (index, row) in rows().iter().enumerate() {
        let function = format!("async-only-{index}");
        create_subject(
            &router,
            &engine,
            &function,
            row.durable,
            row.execution_timeout,
            true,
        )
        .await;

        // The documented default — "By default, Lambda invokes your function synchronously
        // (i.e. the InvocationType is RequestResponse)" — and the mode named outright are the
        // same request, so both are held to the same rule.
        for named in [None, Some("RequestResponse")] {
            let answered = invoke(&router, &function, named).await;
            if row.refused {
                let got = (answered.status, answered.error_code());
                assert_eq!(
                    got,
                    (400, MODE_NOT_SUPPORTED.to_string()),
                    "case {:?} / InvocationType {named:?}: expected 400 {MODE_NOT_SUPPORTED}, \
                     got {} {}",
                    row.case,
                    answered.status,
                    String::from_utf8_lossy(&answered.body)
                );
                assert!(
                    message(&answered).is_some_and(|stated| {
                        // The refusal names the VERSION it resolved to and the execution
                        // timeout that version's own configuration holds — both read from
                        // state, neither echoed from the request.
                        stated.contains(&function)
                            && row.execution_timeout.is_none_or(|seconds| {
                                stated.contains(&seconds.to_string())
                            })
                    }),
                    "case {:?} / InvocationType {named:?}: the refusal must name the resolved \
                     version and its execution timeout, got {}",
                    row.case,
                    String::from_utf8_lossy(&answered.body)
                );
                assert!(
                    executions(&router, &function).await.is_empty(),
                    "case {:?} / InvocationType {named:?}: a refused invocation starts no \
                     durable execution",
                    row.case
                );
            } else {
                assert_eq!(
                    answered.status,
                    200,
                    "case {:?} / InvocationType {named:?}: expected the handler's own answer, \
                     got {} {}",
                    row.case,
                    answered.status,
                    String::from_utf8_lossy(&answered.body)
                );
                // A row whose execution timeout is generous enough for the run also reports no
                // function error; the row at the member's own floor is about the mode being
                // SERVED, and what a one-second execution timeout then does to the run is the
                // timeout rule rather than this one.
                if row
                    .execution_timeout
                    .is_none_or(|seconds| seconds >= GENEROUS_EXECUTION_SECONDS)
                {
                    assert_eq!(
                        answered.header("x-amz-function-error"),
                        None,
                        "case {:?} / InvocationType {named:?}: the handler must not fault, got \
                         {}",
                        row.case,
                        String::from_utf8_lossy(&answered.body)
                    );
                }
            }
        }

        // The ASYNCHRONOUS start is what such a version serves, whatever its execution
        // timeout: it hands the work on rather than waiting for a result.
        let queued = invoke(&router, &function, Some("Event")).await;
        assert_eq!(
            queued.status,
            202,
            "case {:?}: an asynchronous start must be accepted, got {} {}",
            row.case,
            queued.status,
            String::from_utf8_lossy(&queued.body)
        );

        // ... and so is the DRY RUN, which runs nothing at all and so asks the version for no
        // result ("DryRun – Validate parameter values and verify that the user or role has
        // permission to invoke the function").
        let validated = invoke(&router, &function, Some("DryRun")).await;
        assert_eq!(
            validated.status,
            204,
            "case {:?}: a dry run must be validated, got {} {}",
            row.case,
            validated.status,
            String::from_utf8_lossy(&validated.body)
        );
    }
}

/// RULE: the refusal is the version's OWN: a function whose unpublished configuration admits
/// only asynchronous execution refuses a synchronous invocation of that version, and an
/// invocation resolving to a published version whose own durable configuration fits inside one
/// invocation is served.
#[tokio::test]
async fn the_mode_a_call_is_held_to_is_the_resolved_versions_own() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "async-only-versions";

    // Published while the function's execution timeout fitted inside one invocation, so
    // version 1 carries that configuration; the unpublished version is then moved past the
    // quota, so the two versions of one function answer differently.
    create_subject(
        &router,
        &engine,
        function,
        true,
        Some(SINGLE_INVOCATION_SECONDS),
        true,
    )
    .await;
    let published = json_call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/versions"),
        &json!({}),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "PublishVersion must answer 201, got {} {}",
        published.status,
        String::from_utf8_lossy(&published.body)
    );
    let updated = json_call(
        &router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{function}/configuration"),
        &json!({ "DurableConfig": { "ExecutionTimeout": SINGLE_INVOCATION_SECONDS + 1 } }),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "UpdateFunctionConfiguration must answer 200, got {} {}",
        updated.status,
        String::from_utf8_lossy(&updated.body)
    );
    crate::function_lifecycle::make_update_due(&engine);

    let unpublished = invoke(&router, function, Some("RequestResponse")).await;
    assert_eq!(
        (unpublished.status, unpublished.error_code()),
        (400, MODE_NOT_SUPPORTED.to_string()),
        "case the unpublished version: expected 400 {MODE_NOT_SUPPORTED}, got {} {}",
        unpublished.status,
        String::from_utf8_lossy(&unpublished.body)
    );

    let frozen = send(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations?Qualifier=1"),
        "application/json",
        b"{}".to_vec(),
        &[(INVOCATION_TYPE_HEADER, "RequestResponse".to_string())],
    )
    .await;
    assert_eq!(
        frozen.status,
        200,
        "case the published version: the configuration it froze is served, got {} {}",
        frozen.status,
        String::from_utf8_lossy(&frozen.body)
    );
}
