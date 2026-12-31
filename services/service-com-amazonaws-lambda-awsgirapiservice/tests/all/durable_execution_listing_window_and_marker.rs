// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the two rules a REQUEST of `ListDurableExecutionsByFunction` is held
//! to: the start-time window it may name, and the listing a `Marker` of it belongs to.
//!
//! RULE 1 — `StartedAfter` filters "executions that started after this timestamp" and
//! `StartedBefore` "executions that started before this timestamp", so a request naming both
//! describes the span between them. A `StartedBefore` that is not after `StartedAfter`
//! describes no span at all, so the request is refused with the operation's modelled
//! `InvalidParameterValueException` (HTTP 400) naming the two members, rather than answered with
//! the empty page that pair would otherwise select.
//!
//! RULE 2 — `Marker` is a "pagination token from a previous request to continue retrieving
//! results", so what it names is a place in ONE order of ONE selection: the same position means
//! a different remainder under the other `ReverseOrder` and a different remainder again under
//! another filter. A marker is therefore continued only by a request that selects what the
//! request it was issued for selected, and replaying it under anything else is refused with the
//! sentence this API date words for a marker that names no place to continue from
//! (`Invalid Marker`).
//!
//! The rows differ along what the rules generalise over: for the window, which ends the request
//! names, how far apart they are, which way round they are and the boundary where they meet;
//! for the marker, WHICH part of the selection the replay changes (the order, the status
//! filter, the name filter, the version filter, each end of the window) against the control of
//! replaying it unchanged.
//!
//! Nothing here sleeps: the executions are started through the state the `Invoke` handler
//! registers them in, each at an instant of its own.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::{
    ComAmazonawsLambdaAwsgirapiserviceState, DurableExecutionStart,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ROLE,
};

/// Where `ListDurableExecutionsByFunction` is bound.
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/functions";

/// The `ExecutionTimeout` the function under test configures, in seconds: inside the span one
/// invocation may run, and far longer than this suite's own instants are apart.
const EXECUTION_TIMEOUT: i64 = 900;

/// The unpublished version label, as the model's `Version` pattern spells it.
const VERSION_LATEST: &str = "$LATEST";

/// The `ExecutionStatus` every execution started here carries, from
/// `smithy_query(query="shape", shape="ExecutionStatus")`.
const STATUS_RUNNING: &str = "RUNNING";

/// The modelled error class both rules refuse a request with.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The WHOLE sentence a marker this listing never issued is refused with.
const INVALID_MARKER: &str = "Invalid Marker";

/// The WHOLE sentence a window whose end is not after its start is refused with.
const INVERTED_WINDOW: &str = "StartedBefore must be greater than StartedAfter";

/// The function every test here lists the executions of.
const FUNCTION: &str = "durable-window-marker";

/// How many executions the function holds, so a page of one leaves a remainder to continue.
const EXECUTIONS: u64 = 4;

/// Create the durable function under test and bring it to `Active`.
async fn create_durable_function(router: &MultiServiceRouter, engine: &Arc<engine::InMemoryEngine>) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Timeout": 30,
            "DurableConfig": { "ExecutionTimeout": EXECUTION_TIMEOUT },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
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
    make_activation_due(engine);
}

/// The instant the first execution starts at: a whole second in the recent past, so every
/// instant this suite names renders exactly, every execution has already started, and none of
/// their `ExecutionTimeout`s has fallen due while a test runs.
fn base_instant() -> SystemTime {
    let seconds = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock must be past the epoch")
        .as_secs();
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds - 600)
}

/// Start one durable execution of the function under test, through the state the `Invoke`
/// handler registers one in.
fn start_execution(
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    started: SystemTime,
) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let record = store
        .functions
        .get_mut(FUNCTION)
        .expect("the store must hold the function under test");
    match record.start_durable_execution(name, VERSION_LATEST, &[], started) {
        DurableExecutionStart::Started(_) => {}
        other => panic!("the execution {name:?} must start, got {other:?}"),
    }
}

/// The executions the suite starts, oldest first, one second apart.
fn seed(engine: &Arc<engine::InMemoryEngine>) {
    let base = base_instant();
    for index in 0..EXECUTIONS {
        start_execution(
            engine,
            &format!("execution-{index}"),
            base + Duration::from_secs(index),
        );
    }
}

/// `ListDurableExecutionsByFunction` with `query` appended (`""` names no filter at all).
async fn list(router: &MultiServiceRouter, query: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{FUNCTION}/durable-executions{query}"),
        &Value::Null,
    )
    .await
}

/// The names of the executions an answer reported, in the order it reported them.
fn names(answer: &Answer) -> Vec<String> {
    answer
        .json()
        .get("DurableExecutions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|execution| {
            execution
                .get("DurableExecutionName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// The `NextMarker` an answer carries, when it carries one.
fn next_marker(answer: &Answer) -> Option<String> {
    answer
        .json()
        .get("NextMarker")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The refusal sentence an answer carries, under either spelling this model's error shapes give
/// the member.
fn message(answer: &Answer) -> Option<String> {
    let body = answer.json();
    ["message", "Message"]
        .into_iter()
        .find_map(|member| body.get(member).and_then(Value::as_str))
        .map(str::to_string)
}

/// `at` as the ISO-8601 instant a timestamp query parameter carries.
fn iso8601(at: SystemTime) -> String {
    DateTime::from(at)
        .fmt(Format::DateTime)
        .expect("a test instant must render as ISO-8601")
}

/// RULE 1: a start-time window has to end after it starts.
///
/// The rows span what the rule generalises over: which ends the request names, how far apart
/// they are, which way round they are, and the boundary where they meet.
#[tokio::test]
async fn a_start_time_window_that_ends_before_it_starts_is_refused() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_durable_function(&router, &engine).await;
    seed(&engine);

    let base = base_instant();
    let later = base + Duration::from_secs(60);
    // (case, StartedAfter, StartedBefore, whether the request is refused)
    let rows: &[(&str, Option<SystemTime>, Option<SystemTime>, bool)] = &[
        ("a window of a minute", Some(base), Some(later), false),
        (
            "a window of one second",
            Some(base),
            Some(base + Duration::from_secs(1)),
            false,
        ),
        ("the two ends at one instant", Some(base), Some(base), true),
        ("the ends transposed", Some(later), Some(base), true),
        (
            "the ends transposed by one second",
            Some(base + Duration::from_secs(1)),
            Some(base),
            true,
        ),
        ("one end only, the start", Some(base), None, false),
        ("one end only, the end", None, Some(later), false),
        ("no window at all", None, None, false),
    ];

    for (case, after, before, refused) in rows {
        let mut query = String::new();
        if let Some(after) = after {
            query.push_str(&format!("StartedAfter={}&", iso8601(*after)));
        }
        if let Some(before) = before {
            query.push_str(&format!("StartedBefore={}&", iso8601(*before)));
        }
        let answer = list(&router, &format!("?{query}")).await;
        if *refused {
            assert_eq!(
                (answer.status, answer.error_code(), message(&answer)),
                (
                    400,
                    INVALID_PARAMETER.to_string(),
                    Some(INVERTED_WINDOW.to_string())
                ),
                "case {case:?}: expected 400 {INVALID_PARAMETER} {INVERTED_WINDOW:?}, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert!(
                names(&answer).is_empty(),
                "case {case:?}: a refused listing reports no execution, got {:?}",
                names(&answer)
            );
        } else {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: expected the listing to be served, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        }
    }
}

/// RULE 2: a `Marker` is continued only by a request selecting what the request it was issued
/// for selected.
///
/// The control is the unchanged replay, which continues the walk; every other row changes ONE
/// part of the selection — the order, each filter, each end of the window — and is refused.
#[tokio::test]
async fn a_marker_is_continued_only_under_the_selection_that_issued_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_durable_function(&router, &engine).await;
    seed(&engine);

    let base = base_instant();
    let window_open = base - Duration::from_secs(1);
    let window_close = base + Duration::from_secs(600);

    // (case, the query the marker is issued under, the query it is replayed under)
    let rows: &[(&str, String, String)] = &[
        (
            "the same selection, which is what the marker continues",
            "?MaxItems=1".to_string(),
            "?MaxItems=1".to_string(),
        ),
        (
            "the other order",
            "?MaxItems=1&ReverseOrder=false".to_string(),
            "?MaxItems=1&ReverseOrder=true".to_string(),
        ),
        (
            "the default order, replayed as the reverse one",
            "?MaxItems=1".to_string(),
            "?MaxItems=1&ReverseOrder=true".to_string(),
        ),
        (
            "a status filter the first request did not name",
            "?MaxItems=1".to_string(),
            format!("?MaxItems=1&Statuses={STATUS_RUNNING}"),
        ),
        (
            "a status filter dropped on the replay",
            format!("?MaxItems=1&Statuses={STATUS_RUNNING}"),
            "?MaxItems=1".to_string(),
        ),
        (
            "a version filter the first request did not name",
            "?MaxItems=1".to_string(),
            format!("?MaxItems=1&Qualifier={VERSION_LATEST}"),
        ),
        (
            "a window start the first request did not name",
            "?MaxItems=1".to_string(),
            format!("?MaxItems=1&StartedAfter={}", iso8601(window_open)),
        ),
        (
            "a window end the first request did not name",
            "?MaxItems=1".to_string(),
            format!("?MaxItems=1&StartedBefore={}", iso8601(window_close)),
        ),
        (
            "a window start moved on the replay",
            format!("?MaxItems=1&StartedAfter={}", iso8601(window_open)),
            format!("?MaxItems=1&StartedAfter={}", iso8601(base)),
        ),
    ];

    for (case, issued_under, replayed_under) in rows {
        let first = list(&router, issued_under).await;
        assert_eq!(
            first.status,
            200,
            "case {case:?}: the first page must be served, got {} {}",
            first.status,
            String::from_utf8_lossy(&first.body)
        );
        let marker = next_marker(&first).unwrap_or_else(|| {
            panic!(
                "case {case:?}: a truncated page must carry a NextMarker, got {}",
                String::from_utf8_lossy(&first.body)
            )
        });
        // The token is this store's own, never a position a caller could have assembled: no
        // execution of the function is addressed by it.
        assert!(
            !marker.contains("durable-execution"),
            "case {case:?}: a marker is a token of this store's own, got {marker:?}"
        );
        let answer = list(&router, &format!("{replayed_under}&Marker={marker}")).await;
        if issued_under == replayed_under {
            assert_eq!(
                answer.status,
                200,
                "case {case:?}: the marker must continue the listing that issued it, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            let continued = names(&answer);
            assert_eq!(
                continued.len(),
                1,
                "case {case:?}: the next page reports the entry after the first, got \
                 {continued:?}"
            );
            assert!(
                !continued
                    .iter()
                    .any(|name| names(&first).contains(name)),
                "case {case:?}: a continued page repeats no entry, got {continued:?} after {:?}",
                names(&first)
            );
        } else {
            assert_eq!(
                (answer.status, answer.error_code(), message(&answer)),
                (
                    400,
                    INVALID_PARAMETER.to_string(),
                    Some(INVALID_MARKER.to_string())
                ),
                "case {case:?}: expected 400 {INVALID_PARAMETER} {INVALID_MARKER:?}, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert!(
                names(&answer).is_empty(),
                "case {case:?}: a refused page reports no execution, got {:?}",
                names(&answer)
            );
        }
    }
}

/// A marker walks the WHOLE order under the selection that issued it, in either direction, and
/// reports every execution exactly once: the invariant the token exists for.
#[tokio::test]
async fn a_marker_walks_the_whole_order_in_the_direction_it_was_issued_for() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_durable_function(&router, &engine).await;
    seed(&engine);

    let oldest_first: Vec<String> = (0..EXECUTIONS)
        .map(|index| format!("execution-{index}"))
        .collect();
    let newest_first: Vec<String> = oldest_first.iter().rev().cloned().collect();

    for (case, reverse_order, expected) in [
        ("the default order", "false", &newest_first),
        ("the reverse order", "true", &oldest_first),
    ] {
        let mut collected: Vec<String> = Vec::new();
        let mut marker: Option<String> = None;
        for _ in 0..=EXECUTIONS {
            let query = match &marker {
                Some(marker) => {
                    format!("?MaxItems=1&ReverseOrder={reverse_order}&Marker={marker}")
                }
                None => format!("?MaxItems=1&ReverseOrder={reverse_order}"),
            };
            let page = list(&router, &query).await;
            assert_eq!(
                page.status,
                200,
                "case {case:?}: every page of the walk must be served, got {} {}",
                page.status,
                String::from_utf8_lossy(&page.body)
            );
            collected.extend(names(&page));
            match next_marker(&page) {
                Some(next) => marker = Some(next),
                None => break,
            }
        }
        assert_eq!(
            &collected, expected,
            "case {case:?}: the walk must report the whole order exactly once, got {collected:?}"
        );
    }
}
