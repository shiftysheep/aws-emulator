// SPDX-License-Identifier: CC0-1.0

//! What a SYNCHRONOUS invocation of a DURABLE function is served inside.
//!
//! RULE: `DurableConfig$ExecutionTimeout` bounds "the entire durable execution, not individual
//! function invocations", and the synchronous path serves an execution configured to run no
//! longer than thirty minutes: a version configured at or under that cap is invoked with
//! `InvocationType=RequestResponse` and runs, while one configured ABOVE it is refused `400
//! InvalidParameterValueException` with AWS's own fixed sentence for the class — which names
//! neither the function nor the span — and starts no durable execution at all. The ASYNCHRONOUS
//! start is served whatever the configuration names, because it hands the work on rather than
//! waiting for its outcome.
//!
//! Why it matters: a client relying on the cap gets a long-running execution silently started
//! behind a synchronous call AWS refuses up front, and a client that catches the modelled
//! parameter violation to fall back to an `Event` start never catches a refusal answered under
//! another error class.
//!
//! The rows differ along what the rule generalises over: the span the configuration names —
//! the member's own minimum, spans under the cap, the cap itself, one second past it, the
//! member's own maximum and a configuration naming no span at all — and, for each, both
//! invocation types.

use std::io::Write as _;
use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, router_on, send, zip_file, Answer, ROLE,
};

/// Where `Invoke` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `ListDurableExecutionsByFunction` is bound.
const EXECUTIONS_URI: &str = "/2025-12-01/functions";

/// The request headers `Invoke$DurableExecutionName` and `Invoke$InvocationType` are bound to.
const NAME_HEADER: &str = "x-amz-durable-execution-name";
const INVOCATION_TYPE_HEADER: &str = "x-amz-invocation-type";

/// The module the handler lives in, and the handler itself.
const HANDLER_MODULE: &str = "lambda_function.py";
/// See [`HANDLER_MODULE`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The modelled error a refused invocation carries, and AWS's whole sentence for it: entirely
/// fixed text, naming the cap in minutes and nothing of the request or of the state.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";
/// See [`INVALID_PARAMETER`].
const OVER_THE_CAP: &str =
    "You cannot synchronously invoke a durable function with an executionTimeout greater than \
     30 minutes.";

/// The cap itself, in seconds, and the `@range` bounds the member declares
/// (`smithy_query(query="shape",shape="DurableConfig")`: `ExecutionTimeout` is
/// `@range(min: 1, max: 31622400)`).
const CAP_SECONDS: i64 = 1_800;
/// See [`CAP_SECONDS`].
const MIN_SECONDS: i64 = 1;
/// See [`CAP_SECONDS`].
const MAX_SECONDS: i64 = 31_622_400;

/// A handler that answers the event it was handed, so a served synchronous invocation is read
/// off its own payload.
const ECHO_HANDLER: &str = r#"
from aws_durable_execution_sdk_python import durable_execution


@durable_execution
def lambda_handler(event, context):
    return {"accepted": True, "order": event.get("order")}
"#;

/// A .zip deployment package holding [`ECHO_HANDLER`] as the handler's module.
fn package() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the entry starts");
        writer
            .write_all(ECHO_HANDLER.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// One row: the `ExecutionTimeout` the function is configured with, and whether a synchronous
/// invocation of it is served.
struct Row {
    case: &'static str,
    /// The span the configuration names, and `None` for a configuration naming none.
    execution_timeout: Option<i64>,
    /// Whether `InvocationType=RequestResponse` is served.
    synchronous_served: bool,
    /// Whether the served invocation answers the HANDLER's own payload: an execution whose span
    /// is shorter than the run it is asked for ends on its own `ExecutionTimeout` instead, which
    /// is the member's own minimum answering what that timeout is.
    answers_the_handler: bool,
}

/// The class the rule covers: the member's own bounds, the cap and its neighbours, and a
/// configuration naming no span.
const ROWS: &[Row] = &[
    Row {
        case: "the shortest span the member admits",
        execution_timeout: Some(MIN_SECONDS),
        synchronous_served: true,
        answers_the_handler: false,
    },
    Row {
        case: "a span inside the per-invocation quota",
        execution_timeout: Some(600),
        synchronous_served: true,
        answers_the_handler: true,
    },
    Row {
        case: "a span past the per-invocation quota and under the cap",
        execution_timeout: Some(1_500),
        synchronous_served: true,
        answers_the_handler: true,
    },
    Row {
        case: "the cap itself, which is inclusive",
        execution_timeout: Some(CAP_SECONDS),
        synchronous_served: true,
        answers_the_handler: true,
    },
    Row {
        case: "one second past the cap",
        execution_timeout: Some(CAP_SECONDS + 1),
        synchronous_served: false,
        answers_the_handler: false,
    },
    Row {
        case: "an hour, well past the cap",
        execution_timeout: Some(3_600),
        synchronous_served: false,
        answers_the_handler: false,
    },
    Row {
        case: "the longest span the member admits",
        execution_timeout: Some(MAX_SECONDS),
        synchronous_served: false,
        answers_the_handler: false,
    },
    Row {
        case: "a durable configuration naming no span, which runs under the longest",
        execution_timeout: None,
        synchronous_served: false,
        answers_the_handler: false,
    },
];

/// Create the durable function `name` under `execution_timeout` and bring it to `Active`.
async fn given_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    execution_timeout: Option<i64>,
) {
    let durable = match execution_timeout {
        Some(seconds) => json!({ "ExecutionTimeout": seconds }),
        None => json!({}),
    };
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.13",
            "Handler": HANDLER,
            "Timeout": 60,
            "DurableConfig": durable,
            "Code": { "ZipFile": zip_file(&package()) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// Invoke `function` under `invocation_type`, naming the durable execution `execution`.
async fn invoke(
    router: &MultiServiceRouter,
    function: &str,
    execution: &str,
    invocation_type: &str,
) -> Answer {
    send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations"),
        "application/json",
        serde_json::to_vec(&json!({ "order": "control-order" })).expect("the event serializes"),
        &[
            (NAME_HEADER, execution.to_string()),
            (INVOCATION_TYPE_HEADER, invocation_type.to_string()),
        ],
    )
    .await
}

/// The names `ListDurableExecutionsByFunction` reports for `function`.
async fn listed(router: &MultiServiceRouter, function: &str) -> Vec<String> {
    let read = json_call(
        router,
        "GET",
        &format!("{EXECUTIONS_URI}/{function}/durable-executions"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "ListDurableExecutionsByFunction must answer 200, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    read.json()["DurableExecutions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|execution| execution["DurableExecutionName"].as_str().map(str::to_string))
        .collect()
}

/// The `message` of a wire error, under either casing this model's error shapes spell it.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| String::from_utf8_lossy(&answer.body).to_string())
}

/// RULE: a synchronous invocation of a durable function configured past the thirty-minute cap
/// is refused with the modelled parameter violation and AWS's fixed sentence, and starts no
/// execution; one configured at or under the cap is served, and the asynchronous start is
/// served whatever the configuration names.
#[tokio::test]
async fn a_synchronous_durable_invoke_is_capped_at_thirty_minutes() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = format!("durable-sync-cap-{index}");
        given_function(&router, &engine, case, &function, row.execution_timeout).await;

        let synchronous = invoke(&router, &function, "sync-run", "RequestResponse").await;
        if row.synchronous_served {
            assert_eq!(
                synchronous.status,
                200,
                "case {case:?}: the synchronous invocation must be served, got {} {}",
                synchronous.status,
                String::from_utf8_lossy(&synchronous.body)
            );
            if row.answers_the_handler {
                assert_eq!(
                    serde_json::from_slice::<Value>(&synchronous.body).unwrap_or(Value::Null),
                    json!({ "accepted": true, "order": "control-order" }),
                    "case {case:?}: expected the handler's own payload, got {}",
                    String::from_utf8_lossy(&synchronous.body)
                );
            }
            assert_eq!(
                listed(&router, &function).await,
                vec!["sync-run".to_string()],
                "case {case:?}: the served invocation starts its execution"
            );
        } else {
            let reported = message(&synchronous);
            assert_eq!(
                (
                    synchronous.status,
                    synchronous.error_code().contains(INVALID_PARAMETER),
                    reported.as_str(),
                ),
                (400, true, OVER_THE_CAP),
                "case {case:?}: expected 400 {INVALID_PARAMETER} / {OVER_THE_CAP:?}, got {} {}",
                synchronous.status,
                String::from_utf8_lossy(&synchronous.body)
            );
            // "the refused call starts no durable execution": the name it asked for is held by
            // nothing.
            assert!(
                listed(&router, &function).await.is_empty(),
                "case {case:?}: a refused invocation must start no execution, got {:?}",
                listed(&router, &function).await
            );
        }

        // The ASYNCHRONOUS start is served whatever the configuration names: it hands the work
        // on rather than waiting for the outcome the cap is about.
        let asynchronous = invoke(&router, &function, "event-run", "Event").await;
        assert_eq!(
            asynchronous.status,
            202,
            "case {case:?}: the asynchronous start must be accepted, got {} {}",
            asynchronous.status,
            String::from_utf8_lossy(&asynchronous.body)
        );
        assert!(
            listed(&router, &function).await.contains(&"event-run".to_string()),
            "case {case:?}: the accepted start registers its execution"
        );
    }
}
