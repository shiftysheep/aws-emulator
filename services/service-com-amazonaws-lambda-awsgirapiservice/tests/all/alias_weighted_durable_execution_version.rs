// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the VERSION everything an invocation of a WEIGHTED alias answers
//! belongs to — including the durable execution such an invocation starts.
//!
//! The rule under test: "You can also map an alias to split invocation requests between two
//! versions. Use the `RoutingConfig` parameter to specify a second version and the percentage
//! of invocation requests that it receives" (`CreateAlias`), so an invocation of such an alias
//! resolves to a version PER INVOCATION — and every part of that one invocation belongs to the
//! version it resolved to, not to whichever version the alias names: the code that runs is that
//! version's, `X-Amz-Executed-Version` ("The version of the function that executed") names it,
//! and the durable execution the invocation starts is registered under it, so the handle
//! answered in `X-Amz-Durable-Execution-Arn` carries that version and `GetDurableExecution`
//! reports it.
//!
//! The rows differ along what the rule generalises over: the weight the second version carries,
//! taken at each published bound of the member's own range
//! (`smithy_query(query="shape", shape="AdditionalVersionWeights")`, whose `Weight` target is
//! `@range(min: 0.0, max: 1.0)`) — where the version each invocation resolves to is settled, so
//! the version expected of it is absolute — and the split in between, where what the rule fixes
//! is that the three answers of ONE invocation agree on one version.
//!
//! `alias_weighted_routing` pins that a split alias really spreads its invocations over the
//! pair and `invoke_durable_execution_handle` the handle an invocation of a durable function
//! answers at every unweighted qualifier form; this suite is the two rules MEETING.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::durable_execution_completion::{
    created_key, read_execution, router_with_key_service, wait_until_active,
};
use crate::durable_execution_start::{ARN_INFIX, DURABLE_EXECUTION_ARN_HEADER};
use crate::function_lifecycle::{
    create_function, function_arn, json_call, make_update_due, send, zip_file, Answer, ROLE,
};
use crate::invoke_request_id::one_invocation_stream_at_a_time;
use crate::synchronous_invoke_run::package;

/// Where `CreateFunction`, `UpdateFunctionCode`, `CreateAlias` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The runtime the handler below runs on, and the module the package writer puts it in.
const RUNTIME: &str = "python3.12";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The response header `Invoke$ExecutedVersion` is bound to.
const EXECUTED_VERSION_HEADER: &str = "x-amz-executed-version";

/// The versions this suite publishes: the version the alias NAMES, and the second version its
/// routing configuration shifts invocations to.
const PRIMARY: &str = "1";
const SECOND: &str = "2";

/// How many invocations the row whose split is drawn per invocation sends.
///
/// Each one RUNS the handler, so the figure is small: what this row asserts is that the three
/// answers of one invocation agree on one version, which every single invocation shows, while
/// that both versions are really reached over a round of invocations is the dry-run table of
/// `alias_weighted_routing`.
const DRAWN_INVOCATIONS: usize = 4;

/// The handler a version reports itself from: each published version carries its own number, so
/// the value an answer returns says which version's code ran.
fn source_reporting(version: &str) -> String {
    format!("def lambda_handler(event, context):\n    return {{'ran': '{version}'}}\n")
}

/// The body of an answer, for a failing assertion to report.
fn body_of(answer: &Answer) -> String {
    String::from_utf8_lossy(&answer.body).to_string()
}

/// Create the durable function `name` with two published versions, each running its own code,
/// and look until both are serving invocations.
async fn create_two_versions(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    name: &str,
    key_arn: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": 30,
            "Publish": true,
            "DurableConfig": { "KMSKeyArn": key_arn, "ExecutionTimeout": 900 },
            "Code": { "ZipFile": zip_file(&package(&source_reporting(PRIMARY))) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup {case:?}: expected 201 from CreateFunction, got {} {}",
        created.status,
        body_of(&created)
    );
    wait_until_active(engine, router, case, name, PRIMARY).await;
    let updated = json_call(
        router,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/code"),
        &json!({
            "ZipFile": zip_file(&package(&source_reporting(SECOND))),
            "Publish": true,
        }),
    )
    .await;
    assert_eq!(
        updated.status,
        200,
        "setup {case:?}: expected 200 from UpdateFunctionCode, got {} {}",
        updated.status,
        body_of(&updated)
    );
    // The update's own settle is a span the CLOCK owes, so it is brought forward rather than
    // waited out, and then looked for.
    make_update_due(engine);
    wait_until_active(engine, router, case, name, SECOND).await;
}

/// Point the alias `alias` of `name` at [`PRIMARY`], shifting `weight` of its invocations to
/// [`SECOND`].
async fn create_weighted_alias(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    alias: &str,
    weight: f64,
) {
    let created = json_call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/aliases"),
        &json!({
            "Name": alias,
            "FunctionVersion": PRIMARY,
            "RoutingConfig": { "AdditionalVersionWeights": { SECOND: weight } },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup {case:?}: expected 201 from CreateAlias, got {} {}",
        created.status,
        body_of(&created)
    );
}

/// One synchronous `Invoke` of the reference `reference`, naming no execution — "If not
/// specified, Lambda generates a unique identifier automatically" — so each call starts an
/// execution of its own rather than being answered with one already started.
async fn invoke(router: &MultiServiceRouter, reference: &str) -> Answer {
    send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{reference}/invocations"),
        "application/json",
        b"{}".to_vec(),
        &[("x-amz-invocation-type", "RequestResponse".to_string())],
    )
    .await
}

/// What one invocation of a weighted alias answered about the version it ran on: the version it
/// reports, the version its own code names, and the version the durable handle it answered
/// carries.
struct Ran {
    reported: String,
    returned: String,
    handle: String,
    handle_version: String,
}

/// Invoke `reference` once and read the three versions of that one invocation out of its
/// answer, asserting it was served at all.
async fn run_once(router: &MultiServiceRouter, case: &str, name: &str, reference: &str) -> Ran {
    let answered = invoke(router, reference).await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: expected the invocation to be served, got {} {}",
        answered.status,
        body_of(&answered)
    );
    let reported = answered
        .header(EXECUTED_VERSION_HEADER)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must report the version it ran"));
    let returned = answered
        .json()
        .get("ran")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the answer must carry the version's own payload, got {}",
                body_of(&answered)
            )
        });
    let handle = answered
        .header(DURABLE_EXECUTION_ARN_HEADER)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: an invocation of a durable function must answer the handle of \
                 the execution it started, got {}",
                body_of(&answered)
            )
        });
    // The handle's function part is the function's ARN qualified by the version the execution
    // runs under, which is how the modelled `DurableExecutionArn` lays it out.
    let prefix = format!("{}:", function_arn(name));
    let qualified = handle
        .strip_prefix(&prefix)
        .and_then(|tail| tail.split_once(ARN_INFIX))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a handle under {prefix:?}, got {handle:?}")
        })
        .0
        .to_string();
    Ran {
        reported,
        returned,
        handle,
        handle_version: qualified,
    }
}

/// RULE at each published bound of the weight: an invocation of an alias that shifts the WHOLE
/// of its traffic runs the second version, one that shifts NONE of it runs the version the alias
/// names — and the version the invocation reports, the code it ran and the durable execution it
/// started all name that one version.
#[tokio::test]
async fn a_settled_weight_runs_and_registers_that_one_version() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_with_key_service(&engine);
    let key_arn = created_key(&router).await;
    let name = "weighted-durable-bounds";
    create_two_versions(&router, &engine, "the bounds of the weight", name, &key_arn).await;

    // The weight at each end of `Weight`'s own range, and the version every invocation of an
    // alias carrying it must therefore run.
    for (case, weight, expected) in [
        ("the whole of the traffic shifted", 1.0_f64, SECOND),
        ("none of the traffic shifted", 0.0_f64, PRIMARY),
    ] {
        let alias = format!("shift-{}", (weight * 100.0) as u32);
        create_weighted_alias(&router, case, name, &alias, weight).await;
        let ran = run_once(&router, case, name, &format!("{name}:{alias}")).await;
        assert_eq!(
            (
                ran.reported.as_str(),
                ran.returned.as_str(),
                ran.handle_version.as_str()
            ),
            (expected, expected, expected),
            "case {case:?}: the invocation must report, run and register version {expected}, \
             got the report {:?}, the payload {:?} and the handle {:?}",
            ran.reported,
            ran.returned,
            ran.handle
        );

        // …and the execution really is held under that version: the handle resolves, and the
        // read reports the version the invocation ran on.
        let read = read_execution(&router, &ran.handle, "").await;
        assert_eq!(
            read.status,
            200,
            "case {case:?}: the handle the invocation answered must resolve, got {} {}",
            read.status,
            body_of(&read)
        );
        assert_eq!(
            read.string("Version").as_deref(),
            Some(expected),
            "case {case:?}: the stored execution must belong to version {expected}, got {}",
            body_of(&read)
        );
    }
}

/// RULE where the weight splits the traffic: the version one invocation resolves to is drawn for
/// that invocation, so each invocation's own three answers agree on one of the two configured
/// versions — a run of invocations may be spread over the pair, and no single answer may be.
#[tokio::test]
async fn each_drawn_invocation_reports_runs_and_registers_one_version() {
    let _stream = one_invocation_stream_at_a_time().await;
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_with_key_service(&engine);
    let key_arn = created_key(&router).await;
    let name = "weighted-durable-split";
    let case = "half the invocations shifted";
    create_two_versions(&router, &engine, case, name, &key_arn).await;
    create_weighted_alias(&router, case, name, "split", 0.5).await;

    for attempt in 0..DRAWN_INVOCATIONS {
        let ran = run_once(&router, case, name, &format!("{name}:split")).await;
        assert!(
            ran.reported == PRIMARY || ran.reported == SECOND,
            "case {case:?} invocation {attempt}: an invocation may only run one of the two \
             configured versions, got {:?}",
            ran.reported
        );
        assert_eq!(
            (ran.returned.as_str(), ran.handle_version.as_str()),
            (ran.reported.as_str(), ran.reported.as_str()),
            "case {case:?} invocation {attempt}: the answer reports version {:?}, so that \
             version's code must be what ran and its execution what was registered, got the \
             payload {:?} and the handle {:?}",
            ran.reported,
            ran.returned,
            ran.handle
        );
        let read = read_execution(&router, &ran.handle, "").await;
        assert_eq!(
            (read.status, read.string("Version").as_deref()),
            (200, Some(ran.reported.as_str())),
            "case {case:?} invocation {attempt}: the stored execution must belong to the \
             version the invocation ran, got {} {}",
            read.status,
            body_of(&read)
        );
    }
}
