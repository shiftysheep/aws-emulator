// SPDX-License-Identifier: CC0-1.0

//! An end-to-end test of the WHOLE provisioned-concurrency flow a client drives, over real HTTP
//! requests through the router: `CreateFunction`, an `Invoke` of the unpublished version with
//! `LogType=Tail`, `PublishVersion`, `PutProvisionedConcurrencyConfig`, a POLL of
//! `GetProvisionedConcurrencyConfig` until the allocation is ready, an `Invoke` of the
//! provisioned qualifier and a second `Invoke` of the unpublished version.
//!
//! The RULE asserted: an allocation asked for by `PutProvisionedConcurrencyConfig` is owed by
//! the CLOCK and nothing else, so a client that POLLS `GetProvisionedConcurrencyConfig` reaches
//! `Status=READY` with `AvailableProvisionedConcurrentExecutions` equal to what it requested —
//! without any further call — and the invocations around it are each answered: provisioned
//! concurrency "initializes a requested number of execution environments so that they are
//! prepared to respond immediately to your function's invocations"
//! (`PutProvisionedConcurrencyConfig`), so the INIT phase of the environment a READY allocation
//! keeps belongs to that allocation — reported as a record of its own (`INIT_REPORT`, carrying
//! the span the phase spent) with the invocation's own `REPORT` line stating no initialization
//! span at all — while the environment of an unprovisioned invocation is built on that
//! invocation's own path, which is where its span is stated, and a second invocation served by
//! an environment that is already standing states none.
//!
//! This suite is the flow a client really drives — one function, one engine, the calls in the
//! order a client makes them — beside `provisioned_concurrency_init_report.rs`, which pins the
//! same reporting rule per kind of environment on engines of its own. What it adds is that the
//! allocation becomes usable from the API alone: the readiness is reached by POLLING the way a
//! client waits for it, rather than by moving the due instant in the store.
//!
//! Nothing here asserts on the wall clock or sleeps for a fixed span: the readiness poll looks
//! again until the allocation reports itself ready or a generous deadline passes.
//!
//! The suite RUNS handlers, so it takes the target's one invocation stream
//! ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{create_function, json_call, router_on, send, zip_file, Answer, ROLE};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction`, `PublishVersion` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the provisioned-concurrency operations are bound
/// (`PUT|GET /2019-09-30/functions/{FunctionName}/provisioned-concurrency?Qualifier=`).
const PROVISIONED_CONCURRENCY_URI: &str = "/2019-09-30/functions";

/// The handler every call here runs: its module scope does work of its own, so the phase that
/// imports it has a span of its own to report.
const WORKS_AT_IMPORT: &str = "import json\n\
     SQUARES = [n * n for n in range(2000)]\n\
     TOTAL = sum(SQUARES)\n\
     def lambda_handler(event, context):\n\
     \x20   return {'total': TOTAL, 'event': json.dumps(event)}\n";

/// The `ProvisionedConcurrencyStatusEnum` value a completed allocation carries
/// (`smithy_query(query="shape", shape="ProvisionedConcurrencyStatusEnum")`).
const READY: &str = "READY";

/// What the allocation asks to keep initialised.
const REQUESTED: i64 = 1;

/// The field a `REPORT` line states the span of an initialization THE INVOCATION PAID in.
const INIT_DURATION_FIELD: &str = "Init Duration:";

/// The frame that reports an INIT phase of its own.
const INIT_REPORT_PREFIX: &str = "INIT_REPORT Init Duration: ";

/// The frame that states what one invocation spent.
const REPORT_PREFIX: &str = "REPORT RequestId: ";

/// How long the readiness poll may look for the allocation before the test gives up: generous
/// against the span the allocation is owed after, which is a fraction of a second, so a loaded
/// host still reaches it. Nothing is asserted about how long it really took.
const READY_DEADLINE: Duration = Duration::from_secs(120);

/// How long the poll waits between two looks: the allocation is owed by the clock, so the loop
/// looks again rather than waiting for a span it expects to be enough.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long a function's own activation may take to fall due, polled the same way.
const ACTIVE_DEADLINE: Duration = Duration::from_secs(120);

/// The log tail an invocation was answered with ("the last 4 KB of the execution log"), decoded,
/// as the records it holds.
fn log_records(answer: &Answer) -> Vec<String> {
    answer
        .header("x-amz-log-result")
        .and_then(|tail| {
            base64::engine::general_purpose::STANDARD
                .decode(tail)
                .ok()
        })
        .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// Poll `GetFunctionConfiguration` until `reference` reports itself `Active` with no update in
/// flight — the state an invocation is admitted against, which the clock owes.
async fn wait_until_active(router: &MultiServiceRouter, reference: &str) {
    let deadline = Instant::now() + ACTIVE_DEADLINE;
    loop {
        let read = json_call(
            router,
            "GET",
            &format!("{FUNCTIONS_URI}/{reference}/configuration"),
            &Value::Null,
        )
        .await;
        let document = read.json();
        if document["State"].as_str() == Some("Active")
            && document["LastUpdateStatus"].as_str() != Some("InProgress")
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "{reference} never reported itself Active: {} {document}",
            read.status
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `Invoke` `reference`, asking for the log tail the way a client does.
async fn invoke_tail(router: &MultiServiceRouter, case: &str, reference: &str) -> Answer {
    let answered = send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{reference}/invocations"),
        "application/json",
        b"{}".to_vec(),
        &[("x-amz-log-type", "Tail".to_string())],
    )
    .await;
    assert_eq!(
        (answered.status, answered.header("x-amz-function-error")),
        (200, None),
        "case {case:?}: Invoke {reference:?} must answer 200 with no function error, got {} {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    answered
}

/// The one `REPORT` record of an invocation's tail, and whether the tail carries a record of an
/// INIT phase of its own.
fn report_and_phase(case: &str, answer: &Answer) -> (String, Option<String>) {
    let records = log_records(answer);
    let reports: Vec<&String> = records
        .iter()
        .filter(|record| record.starts_with(REPORT_PREFIX))
        .collect();
    assert_eq!(
        reports.len(),
        1,
        "case {case:?}: expected exactly one {REPORT_PREFIX:?} record, got {records:?}"
    );
    let phase = records
        .iter()
        .find(|record| record.starts_with("INIT_REPORT"))
        .cloned();
    (reports[0].clone(), phase)
}

/// RULE: the whole flow a client drives to use provisioned concurrency is answered from the API
/// alone — the allocation settles READY with its capacity available, and the invocations around
/// it report the initialization where the phase belongs.
#[tokio::test]
async fn an_allocation_settles_ready_and_serves_an_invocation_that_pays_no_initialization() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "provisioned-flow";
    let created = create_function(
        &router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "MemorySize": 512,
            "Timeout": 60,
            "Code": { "ZipFile": zip_file(&package(WORKS_AT_IMPORT)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    wait_until_active(&router, name).await;

    // The first invocation of the unpublished version finds no environment standing, so it
    // paid the phase itself and its own report is where the span is stated.
    let cold = invoke_tail(&router, "the first invocation of the unpublished version", name).await;
    let (report, phase) = report_and_phase("the first invocation of the unpublished version", &cold);
    assert!(
        report.contains(INIT_DURATION_FIELD) && phase.is_none(),
        "case {:?}: expected the invocation's own report to state the initialization and no \
         record of a phase beside it, got {report:?} and {phase:?}",
        "the first invocation of the unpublished version"
    );

    // A published version, and an allocation of provisioned concurrency on it.
    let published = json_call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/versions"),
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
    let version = published
        .json()
        .get("Version")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    wait_until_active(&router, &format!("{name}:{version}")).await;
    let allocated = json_call(
        &router,
        "PUT",
        &format!(
            "{PROVISIONED_CONCURRENCY_URI}/{name}/provisioned-concurrency?Qualifier={version}"
        ),
        &json!({ "ProvisionedConcurrentExecutions": REQUESTED }),
    )
    .await;
    assert_eq!(
        allocated.status,
        202,
        "PutProvisionedConcurrencyConfig must be accepted, got {} {}",
        allocated.status,
        String::from_utf8_lossy(&allocated.body)
    );

    // …which becomes READY with its capacity available, from the readings alone: the move is
    // the clock's, so this looks again until it has been made.
    let deadline = Instant::now() + READY_DEADLINE;
    let settled = loop {
        let read = json_call(
            &router,
            "GET",
            &format!(
                "{PROVISIONED_CONCURRENCY_URI}/{name}/provisioned-concurrency?Qualifier={version}"
            ),
            &Value::Null,
        )
        .await;
        assert_eq!(
            read.status,
            200,
            "GetProvisionedConcurrencyConfig must answer 200 while the allocation is made, got \
             {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        let document = read.json();
        if document["Status"].as_str() == Some(READY) {
            break document;
        }
        assert!(
            Instant::now() < deadline,
            "the allocation never reported itself {READY}: {document}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        (
            settled["RequestedProvisionedConcurrentExecutions"].as_i64(),
            settled["AllocatedProvisionedConcurrentExecutions"].as_i64(),
            settled["AvailableProvisionedConcurrentExecutions"].as_i64(),
        ),
        (Some(REQUESTED), Some(REQUESTED), Some(REQUESTED)),
        "a ready allocation reports the capacity it was asked for as allocated and available, \
         got {settled}"
    );

    // The invocation of the provisioned qualifier is served in an environment that allocation
    // keeps, so the phase is reported as the ALLOCATION's own record and the invocation's report
    // states no initialization span.
    let provisioned = invoke_tail(
        &router,
        "an invocation of the provisioned qualifier",
        &format!("{name}:{version}"),
    )
    .await;
    let (report, phase) = report_and_phase("an invocation of the provisioned qualifier", &provisioned);
    assert!(
        !report.contains(INIT_DURATION_FIELD),
        "case {:?}: the report of an invocation served in a provisioned environment states no \
         initialization span, got {report:?}",
        "an invocation of the provisioned qualifier"
    );
    let phase = phase.unwrap_or_default();
    assert!(
        phase.starts_with(INIT_REPORT_PREFIX),
        "case {:?}: expected the phase's own record, got {phase:?}",
        "an invocation of the provisioned qualifier"
    );
    let spent = phase
        .strip_prefix(INIT_REPORT_PREFIX)
        .and_then(|rest| rest.split_once(" ms\t"))
        .map(|(spent, _)| spent.to_string())
        .unwrap_or_default();
    assert!(
        spent.parse::<f64>().is_ok_and(|spent| spent > 0.0),
        "case {:?}: expected the phase's record to state the milliseconds it spent, got \
         {phase:?}",
        "an invocation of the provisioned qualifier"
    );

    // …and a second invocation of the unpublished version is served by the environment the
    // first one left standing, so it pays no phase and reports neither.
    let warm = invoke_tail(&router, "a second invocation of the unpublished version", name).await;
    let (report, phase) = report_and_phase("a second invocation of the unpublished version", &warm);
    assert!(
        !report.contains(INIT_DURATION_FIELD) && phase.is_none(),
        "case {:?}: an invocation an already-standing environment serves reports no \
         initialization at all, got {report:?} and {phase:?}",
        "a second invocation of the unpublished version"
    );
}
