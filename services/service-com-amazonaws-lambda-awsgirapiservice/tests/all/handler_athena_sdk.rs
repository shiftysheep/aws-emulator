// SPDX-License-Identifier: CC0-1.0

//! The Amazon Athena calls a RUNNING handler makes with the AWS SDK its runtime supplies, end
//! to end over the wire: Lambda and Athena on ONE engine, a `python3.x` function that ships no
//! dependency of its own, and every query it submitted read back where a client reads it —
//! through Athena's own reads.
//!
//! RULE: a managed runtime ships the AWS SDK for the handler's language on the function's
//! import path with a client for every service the runtime's call seam binds, so a handler's
//! call to such a service is signed, routed to that service's own endpoint and answered by that
//! service's own API — the operation's output members, or that service's own modelled refusal
//! raised as `botocore.exceptions.ClientError` carrying its error code, status and sentence —
//! and a handler that then RETURNS is a successful `RequestResponse` invocation: HTTP 200 with
//! NO `X-Amz-Function-Error`, because that signal is in-band and set only where the handler's
//! own code raised. A token the seam does NOT bind is refused before anything is signed, as a
//! service the SDK does not answer to, which is an unhandled handler failure rather than any
//! answer a service gave; every row below asserts that is not what happened.
//!
//! The rows differ along what the rule generalises over: WHICH operation of the service the
//! handler calls and HOW that operation binds its request out of the service's own model (a
//! submission carrying a JSON body, a read addressed by a path label, a listing addressed by a
//! query parameter), the SHAPE of what comes back (a minted id, a nested structure, a list), how
//! many submissions one invocation makes (two, reported with their ordinals), and whether the
//! call is served or refused. What the submissions produced is then asserted on the ATHENA side
//! too, through that service's own `GetQueryExecution`, so a call that answered an id without
//! minting an execution fails here.
//!
//! A submission naming only `QueryString` and `WorkGroup` is the shape under test: Athena's
//! `ResultConfiguration` is optional and a workgroup that enforces its own configuration
//! supplies the results location, so such a submission is served and the execution it mints
//! reports the workgroup's enforced location as its own.
//!
//! The suite RUNS a handler, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]), and it makes ONE invocation:
//! an invocation of its own costs this target a share of the run budget every other invocation
//! suite draws on.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The function helpers a running handler is created with and awaited by, and the one .zip
// writer of a Python deployment package in this target — owned by the suites that first needed
// them rather than copied here.
use crate::event_source_mappings::{await_function_active, call};
use crate::synchronous_invoke_run::package;

/// The Region every request below is signed for, which is the Region the function runs in.
const REGION: &str = "us-east-1";

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The function whose handler submits the queries.
const FUNCTION: &str = "athena-query-executor";

/// The workgroup the handler submits its queries in, and a workgroup name the account holds
/// none under.
const WORK_GROUP: &str = "analytics-wg";
const ABSENT_WORK_GROUP: &str = "no-such-workgroup";

/// The bucket and prefix the workgroup ENFORCES as the location of its query results, so a
/// submission that names no `ResultConfiguration` of its own runs with this one.
const RESULTS_BUCKET: &str = "query-results-estate";
const RESULTS_PREFIX: &str = "results";

/// The statements the handler submits, which differ in what they compute and in how many
/// columns and rows they produce — the shape of the submission is what this suite drives, and
/// each is a statement Athena classifies as DML, whose results are saved as a `.csv` object.
const STATEMENTS: &[&str] = &[
    "SELECT count(*) AS total FROM (SELECT 1) AS rows_in",
    "SELECT 1 AS one, 2 AS two",
];

/// The class the SDK raises for a token no service of the seam answers to, which this service's
/// token may never be raised as.
const UNKNOWN_SERVICE: &str = "UnknownServiceError";

/// The error shape Athena refuses a submission naming a workgroup the account does not hold
/// with (`StartQueryExecution` models `InvalidRequestException`, HTTP 400), and the sentence it
/// carries for that fault.
const INVALID_REQUEST: &str = "InvalidRequestException";
const WORK_GROUP_NOT_FOUND: &str = "WorkGroup is not found.";

/// How long this suite waits for a state the CLOCK owes before giving up, and how long it
/// leaves between looks. Generous: nothing here is a measurement of the host's speed.
const CLOCK_BUDGET: Duration = Duration::from_secs(30);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// Lambda and Amazon Athena over ONE shared engine, as `core/router/src/lib.rs` mounts them:
/// the handler's SDK call is dispatched back into this same router, so the executions it starts
/// are the executions this suite reads.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_athena_amazonathena::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// The results directory the workgroup enforces, as `ResultConfiguration$OutputLocation` spells
/// one.
fn output_location() -> String {
    format!("s3://{RESULTS_BUCKET}/{RESULTS_PREFIX}/")
}

/// The result object the execution `id` writes: the enforced directory with the object named
/// after the execution inside it, which is where Athena documents a result set is saved.
fn result_object(id: &str) -> String {
    format!("s3://{RESULTS_BUCKET}/{RESULTS_PREFIX}/{id}.csv")
}

/// One Athena call (`restJson1`, one URI per operation), as the status it answered and the
/// document it carried — the way a client reads this service, which is where the handler's
/// submissions are asserted.
async fn athena_call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> (u16, Value) {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the Athena request body serializes")
    };
    let host = format!("athena.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://{host}{uri}"))
        .header("host", &host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=emulator-test-key/20260101/{REGION}/athena/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    let parsed: Value = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).to_string()))
    };
    (parts.status.as_u16(), parsed)
}

/// The same, for a call that must be served.
async fn athena(router: &MultiServiceRouter, case: &str, method: &str, uri: &str, body: &Value) -> Value {
    let (status, parsed) = athena_call(router, method, uri, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from Athena's {uri}, got {status} with {parsed}"
    );
    parsed
}

/// Read the execution `id` through Athena's own `GetQueryExecution` until its state is terminal,
/// answering the `QueryExecution` document it then reports.
///
/// The completion of a submitted query is owed by the CLOCK, so this looks again until the state
/// holds rather than waiting a fixed time for it.
async fn settled_execution(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
    let deadline = Instant::now() + CLOCK_BUDGET;
    loop {
        let read = athena(
            router,
            case,
            "GET",
            &format!("/query-executions/{id}"),
            &Value::Null,
        )
        .await;
        let execution = read["QueryExecution"].clone();
        let state = execution["Status"]["State"].as_str().unwrap_or_default();
        if matches!(state, "SUCCEEDED" | "FAILED" | "CANCELLED") {
            return execution;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the execution {id:?} never reached a terminal state, last read \
             {execution}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The handler the invocation runs: it submits the statements the event names in the workgroup it
/// names, reports the id of each with its ordinal — the document such a function answers its
/// caller — and then reads each execution, the workgroup and the workgroup's executions back
/// through the SDK, plus the refusal of a submission naming a workgroup the account does not
/// hold.
///
/// The client is built at MODULE scope, which is where a real function builds one: a runtime
/// whose SDK carries no model for the service fails there, before any handler code runs.
const HANDLER_SOURCE: &str = r#"
import json

import boto3
import botocore.exceptions

ATHENA = boto3.client("athena")


def lambda_handler(event, context):
    started = []
    for ordinal, statement in enumerate(event["queries"], 1):
        answered = ATHENA.start_query_execution(
            QueryString=statement, WorkGroup=event["work_group"]
        )
        started.append({"query": ordinal, "query_id": answered["QueryExecutionId"]})

    read = []
    for entry in started:
        execution = ATHENA.get_query_execution(QueryExecutionId=entry["query_id"])[
            "QueryExecution"
        ]
        read.append(
            {
                "query_id": execution["QueryExecutionId"],
                "query": execution["Query"],
                "work_group": execution.get("WorkGroup"),
                "state": execution["Status"]["State"],
            }
        )

    group = ATHENA.get_work_group(WorkGroup=event["work_group"])["WorkGroup"]
    listed = ATHENA.list_query_executions(WorkGroup=event["work_group"])[
        "QueryExecutionIds"
    ]

    refused = None
    try:
        ATHENA.start_query_execution(
            QueryString=event["queries"][0], WorkGroup=event["absent_work_group"]
        )
    except botocore.exceptions.ClientError as error:
        refused = {
            "code": error.response["Error"]["Code"],
            "message": error.response["Error"].get("Message"),
            "status": error.response["ResponseMetadata"]["HTTPStatusCode"],
        }

    return {
        "statusCode": 200,
        "body": json.dumps(started),
        "read": read,
        "work_group": {
            "name": group["Name"],
            "output_location": group["Configuration"]["ResultConfiguration"][
                "OutputLocation"
            ],
            "enforced": group["Configuration"]["EnforceWorkGroupConfiguration"],
        },
        "listed": listed,
        "refused": refused,
    }
"#;

#[tokio::test]
async fn a_handler_submits_and_reads_queries_through_the_runtimes_athena_client() {
    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let case = "a handler submitting two queries in a workgroup that enforces its results \
                location";
    let router = router();

    // The workgroup the submissions run in, written with Athena's own `CreateWorkGroup`: it
    // ENFORCES its configuration, so a submission naming no `ResultConfiguration` of its own
    // runs with the location configured here.
    athena(
        &router,
        case,
        "POST",
        "/workgroups",
        &json!({
            "Name": WORK_GROUP,
            "Configuration": {
                "ResultConfiguration": { "OutputLocation": output_location() },
                "EnforceWorkGroupConfiguration": true,
            },
        }),
    )
    .await;

    let created = call(
        &router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 60,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: expected CreateFunction to answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(&router, case, FUNCTION).await;

    let answered = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/invocations"),
        &json!({
            "queries": STATEMENTS,
            "work_group": WORK_GROUP,
            "absent_work_group": ABSENT_WORK_GROUP,
        }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected HTTP 200 from Invoke, got {} {}",
        answered.status,
        answered.text()
    );
    // A handler that RETURNS is a successful invocation: the signal is set only where the
    // handler's own code raised, so a run that reports its submissions carries none. A runtime
    // whose SDK answers to no Athena client fails exactly here.
    assert_eq!(
        answered.header("x-amz-function-error"),
        None,
        "case {case:?}: expected no X-Amz-Function-Error from a handler that returned, got {}",
        answered.text()
    );

    let payload = answered.json();
    assert_eq!(
        payload["statusCode"].as_u64(),
        Some(200),
        "case {case:?}: expected the handler's own 200 document, got {payload}"
    );

    // The two submissions, as the handler reported them: one entry per statement, carrying the
    // ordinal of the submission and the id Athena minted for it.
    let started: Value = serde_json::from_str(payload["body"].as_str().unwrap_or_default())
        .unwrap_or(Value::Null);
    let entries = started.as_array().cloned().unwrap_or_default();
    assert_eq!(
        entries.len(),
        STATEMENTS.len(),
        "case {case:?}: expected one entry per statement submitted, got {started} from \
         {payload}"
    );
    let mut ids: Vec<String> = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let ordinal = u64::try_from(at + 1).expect("an ordinal fits");
        assert_eq!(
            entry["query"].as_u64(),
            Some(ordinal),
            "case {case:?}: expected the entry at {at} to carry the ordinal {ordinal}, got \
             {entry}"
        );
        let id = entry["query_id"].as_str().unwrap_or_default();
        assert!(
            !id.is_empty(),
            "case {case:?}: expected the entry at {at} to carry the id Athena minted, got \
             {entry}"
        );
        ids.push(id.to_string());
    }
    assert_ne!(
        ids.first(),
        ids.last(),
        "case {case:?}: expected a distinct execution per submission, got {ids:?}"
    );

    // What the handler read back through the SDK: each execution is the submission it was
    // minted for, running in the workgroup the submission named.
    let read = payload["read"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        read.len(),
        STATEMENTS.len(),
        "case {case:?}: expected the handler to read each execution back, got {payload}"
    );
    for (at, reported) in read.iter().enumerate() {
        assert_eq!(
            reported["query_id"].as_str(),
            Some(ids[at].as_str()),
            "case {case:?}: expected the read at {at} to name the id the submission minted, \
             got {reported}"
        );
        assert_eq!(
            reported["query"].as_str(),
            Some(STATEMENTS[at]),
            "case {case:?}: expected the read at {at} to report the statement submitted, got \
             {reported}"
        );
        assert_eq!(
            reported["work_group"].as_str(),
            Some(WORK_GROUP),
            "case {case:?}: expected the read at {at} to report the workgroup the query ran \
             in, got {reported}"
        );
    }

    // The workgroup read, whose own members the handler reports: the enforced configuration is
    // the one the create wrote.
    let group = payload["work_group"].clone();
    assert_eq!(
        (
            group["name"].as_str(),
            group["output_location"].as_str(),
            group["enforced"].as_bool(),
        ),
        (Some(WORK_GROUP), Some(output_location().as_str()), Some(true)),
        "case {case:?}: expected the workgroup's own configuration, got {group}"
    );

    // The listing, addressed by a query parameter: it names every execution the workgroup holds.
    let listed: Vec<String> = payload["listed"]
        .as_array()
        .map(|held| {
            held.iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    for id in &ids {
        assert!(
            listed.contains(id),
            "case {case:?}: expected the workgroup's listing to name {id:?}, got {listed:?}"
        );
    }

    // The refusal: a submission naming a workgroup the account does not hold is Athena's own
    // modelled client error, raised as the SDK's `ClientError` carrying its code, status and
    // sentence — not a refusal of the service token.
    let refused = payload["refused"].clone();
    assert_ne!(
        refused["code"].as_str(),
        Some(UNKNOWN_SERVICE),
        "case {case:?}: the seam binds this service's token, so the SDK answers to it; got \
         {refused}"
    );
    assert_eq!(
        (
            refused["code"].as_str(),
            refused["status"].as_u64(),
            refused["message"].as_str(),
        ),
        (Some(INVALID_REQUEST), Some(400), Some(WORK_GROUP_NOT_FOUND)),
        "case {case:?}: expected Athena's own refusal of a workgroup it does not hold, got \
         {refused}"
    );

    // BACKED: the ids the handler answered resolve to executions ATHENA itself reports, each
    // settling in the workgroup that submitted it and saving its result set at the location
    // that workgroup enforces — which is what makes the answered id usable by its caller.
    for (at, id) in ids.iter().enumerate() {
        let execution = settled_execution(&router, case, id).await;
        assert_eq!(
            (
                execution["QueryExecutionId"].as_str(),
                execution["Query"].as_str(),
                execution["WorkGroup"].as_str(),
                execution["Status"]["State"].as_str(),
            ),
            (
                Some(id.as_str()),
                Some(STATEMENTS[at]),
                Some(WORK_GROUP),
                Some("SUCCEEDED"),
            ),
            "case {case:?}: expected the execution {id:?} to have run the statement submitted \
             to its workgroup, got {execution}"
        );
        assert_eq!(
            execution["ResultConfiguration"]["OutputLocation"].as_str(),
            Some(result_object(id).as_str()),
            "case {case:?}: expected the result object under the location the workgroup \
             enforces, got {execution}"
        );
    }
}
