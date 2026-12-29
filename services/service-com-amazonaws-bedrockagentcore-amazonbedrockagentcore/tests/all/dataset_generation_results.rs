// SPDX-License-Identifier: CC0-1.0

//! What a DATASET GENERATION reports about the sessions it processed, and what happens to a
//! generation whose record is deleted.
//!
//! THE RULES under test:
//!
//! 1. THE COUNTS. `GetDatasetGenerationResponse$generationResults` holds "counts of the
//!    sessions, scenarios and examples the generation has processed"
//!    (`smithy_query(query="shape", shape="GenerationResults")`), so each stage is counted over
//!    the sessions the generation's trace source actually HOLDS inside the window the start
//!    settled — a span naming a session of the service the source names, read out of the log
//!    groups it points at — and each later stage is derived from the one before it: at most one
//!    scenario per selected session ("the generation produces at most one scenario for each
//!    selected session") and one example per scenario. The rows differ along what that
//!    generalises over: how many sessions the source holds, which service their spans name,
//!    whether the groups are named or matched by prefix, where the spans fall relative to the
//!    window, how the request selects sessions, and how many scenarios sampling allows.
//!
//! 2. THE RESOLVED WINDOW. `$source` is "the source the generation was started with, including
//!    the resolved time window", and `startTime`/`endTime` default to "7 days before `endTime`"
//!    and "the time the generation starts" (`smithy_query(query="shape",
//!    shape="CloudWatchLogsSourceConfig")`), so a read of a generation started with either side
//!    open reports the instant the service filled in for it.
//!
//! 3. THE DELETED RECORD. `DeleteDatasetGeneration` "deletes the record of a dataset
//!    generation", so the generation stops resolving: a read of it afterwards is the modelled
//!    404. The DELETE reports the resource its path addressed — the generation — however much
//!    of the path failed to resolve, the dataset's own absence included, while a READ addressed
//!    at a dataset the account does not hold is refused about the dataset.
//!
//! Three crates have to agree for a row to hold — CloudWatch Logs holds the agent's traces, the
//! AgentCore control plane owns the dataset, and this data plane owns the generation — and all
//! three are mounted on one engine, exactly as `core/router/src/lib.rs` mounts them.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, with a generous
//! deadline: a row asserts that the transition HAPPENS, not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-west-2";

/// The signing name both AgentCore planes claim their requests by.
const AGENTCORE: &str = "bedrock-agentcore";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The agent whose traces every generation here reads: the `service.name` its spans carry.
const AGENT: &str = "checkout-agent";

/// Another agent's spans, in the same groups, which a generation of [`AGENT`] does not read.
const OTHER_AGENT: &str = "search-agent";

/// The status a dataset reports once it can take generated examples.
const DATASET_ACTIVE: &str = "ACTIVE";

/// How long a clock-owed transition is waited for, and how often it is looked at again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(25);

/// One minute, in the milliseconds a log event's timestamp is carried in.
const MINUTE_MS: i64 = 60_000;

/// Seven days, the width of the window a request that states neither side gets: "the default is
/// 7 days before `endTime`".
const DEFAULT_WINDOW_SECS: i64 = 7 * 24 * 60 * 60;

/// The three services this suite exercises, mounted on ONE engine.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so the
    // router can name the service, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000000000000000000000000000000000000000"
    )
}

/// One call to the AgentCore endpoint. Both planes share a signing name and are told apart by
/// the route each model binds.
async fn agentcore(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{AGENTCORE}.{REGION}.amazonaws.com{path}"))
        .header("host", format!("{AGENTCORE}.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization(AGENTCORE))
        .body(payload)
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Call one CloudWatch Logs operation that must succeed.
async fn logs_ok(router: &MultiServiceRouter, case: &str, operation: &str, request: &Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("logs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("logs"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from logs {operation}, got {status} with {payload}"
    );
}

/// One member of a JSON object as text, or `""`.
fn text<'a>(body: &'a Value, member: &str) -> &'a str {
    body.get(member).and_then(Value::as_str).unwrap_or("")
}

/// The `restJson1` error code (`__type`) of an answer, or `""`.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// Now, in the milliseconds a log event's timestamp carries.
fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry")
}

/// An instant as the `date-time` string the model binds a `Timestamp` member to.
fn as_timestamp(at_ms: i64) -> String {
    DateTime::from_millis(at_ms)
        .fmt(Format::DateTime)
        .expect("an instant a timestamp can carry")
}

/// The seconds since the epoch a `date-time` string names.
fn seconds_of(stamp: &str) -> i64 {
    DateTime::from_str(stamp, Format::DateTime)
        .unwrap_or_else(|error| panic!("expected {stamp:?} as a date-time, got {error}"))
        .secs()
}

/// One agent span as a trace record of a source log group: the service on the resource, and the
/// session on the span's own attributes. A span of NO service carries no `service.name` at all.
fn span(session_id: &str, service: Option<&str>, name: &str) -> String {
    let mut record = json!({
        "name": name,
        "attributes": {"session.id": session_id},
    });
    if let Some(service) = service {
        record["resource"] = json!({"attributes": {"service.name": service}});
    }
    record.to_string()
}

/// Hold one log group with `events` in it, as an agent's traces would be.
async fn given_group(router: &MultiServiceRouter, case: &str, group: &str, events: Vec<Value>) {
    logs_ok(router, case, "CreateLogGroup", &json!({"logGroupName": group})).await;
    logs_ok(
        router,
        case,
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": "spans"}),
    )
    .await;
    logs_ok(
        router,
        case,
        "PutLogEvents",
        &json!({"logGroupName": group, "logStreamName": "spans", "logEvents": events}),
    )
    .await;
}

/// Create a dataset through the CONTROL plane and answer its `datasetId`.
async fn given_dataset(router: &MultiServiceRouter, name: &str) -> String {
    let (status, created) = agentcore(
        router,
        "POST",
        "/datasets",
        Some(json!({"datasetName": name, "schemaType": "AGENTCORE_EVALUATION_PREDEFINED_V1"})),
    )
    .await;
    assert!(
        (200..300).contains(&status),
        "setup {name:?}: CreateDataset must be accepted, got {status} with {created}"
    );
    text(&created, "datasetId").to_string()
}

/// Look again until `dataset_id` reports the status a generation needs. Waits for the
/// CONDITION, never for a span of time.
async fn once_active(router: &MultiServiceRouter, dataset_id: &str) {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (status, read) =
            agentcore(router, "GET", &format!("/datasets/{dataset_id}"), None).await;
        if status == 200 && text(&read, "status") == DATASET_ACTIVE {
            return;
        }
        assert!(
            Instant::now() < giving_up_at,
            "setup {dataset_id:?}: the dataset must report {DATASET_ACTIVE}, last read {status} \
             with {read}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Start a generation of `dataset_id` over `source` and answer the `generationId` it minted.
async fn started_generation(
    router: &MultiServiceRouter,
    case: &str,
    dataset_id: &str,
    source: Value,
) -> String {
    let (status, started) = agentcore(
        router,
        "POST",
        &format!("/datasets/{dataset_id}/generations"),
        Some(json!({"name": "nightly_run", "source": source})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected the generation accepted with HTTP 202, got {status} with \
         {started}"
    );
    text(&started, "generationId").to_string()
}

/// The eight counts a read of `generation_id` reports, in the order `GenerationResults`
/// declares them.
async fn reported_counts(
    router: &MultiServiceRouter,
    case: &str,
    dataset_id: &str,
    generation_id: &str,
) -> [i64; 8] {
    let (status, read) = agentcore(
        router,
        "GET",
        &format!("/datasets/{dataset_id}/generations/{generation_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the generation to read back with HTTP 200, got {status} with \
         {read}"
    );
    let counts = &read["generationResults"];
    [
        "sessionsMatched",
        "sessionsSelected",
        "sessionsUnscored",
        "sessionsFailed",
        "scenariosGenerated",
        "scenariosDeduplicated",
        "examplesWritten",
        "examplesWithGroundTruth",
    ]
    .map(|member| {
        counts
            .get(member)
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: expected {member} reported, got {read}"))
    })
}

/// A `cloudWatchLogs` source over `groups`, naming the agent whose spans count.
fn source_over(groups: &[&str]) -> Value {
    json!({"traceGeneration": {"sourceConfig": {"cloudWatchLogs": {
        "serviceNames": [AGENT],
        "logGroupNames": groups,
    }}}})
}

/// The examples the DRAFT of `dataset_id` holds, as the control plane reports them — the whole
/// draft, or only the examples one generation created.
async fn draft_examples(
    router: &MultiServiceRouter,
    case: &str,
    dataset_id: &str,
    generation_id: Option<&str>,
) -> Vec<Value> {
    let body = match generation_id {
        None => json!({}),
        Some(generation_id) => json!({"filter": {"generationIds": [generation_id]}}),
    };
    let (status, listed) = agentcore(
        router,
        "POST",
        &format!("/datasets/{dataset_id}/examples/list"),
        Some(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListDatasetExamples to answer HTTP 200, got {status} with \
         {listed}"
    );
    listed["examples"].as_array().cloned().unwrap_or_default()
}

/// RULE 1: every count is derived from the sessions the generation's source HOLDS inside the
/// settled window, stage by stage — and every example it counts as written is one the DATASET
/// holds.
#[tokio::test]
async fn the_counts_report_the_sessions_the_source_holds() {
    let router = router();
    // A span recorded ten minutes ago is inside the window a request that states neither side
    // gets, and is not in the future.
    let at = now_ms() - 10 * MINUTE_MS;
    let event = |session: &str, service: Option<&str>, name: &str| {
        json!({"timestamp": at, "message": span(session, service, name)})
    };
    // The agent whose traces a generation of this suite reads.
    let agent = Some(AGENT);

    // (case, the groups to hold and what is in each, the source the generation reads, the eight
    // counts the read must report)
    type Row = (
        &'static str,
        Vec<(&'static str, Vec<Value>)>,
        Value,
        [i64; 8],
    );
    let rows: Vec<Row> = vec![
        (
            "one traced session, read as one scenario and one written example",
            vec![(
                "/aws/agentcore/one",
                vec![
                    event("session-01", agent, "invoke_agent"),
                    event("session-01", agent, "execute_tool"),
                ],
            )],
            source_over(&["/aws/agentcore/one"]),
            [1, 1, 0, 0, 1, 0, 1, 0],
        ),
        (
            "two sessions of the agent, beside a session of another agent in the same group",
            vec![(
                "/aws/agentcore/two",
                vec![
                    event("session-01", agent, "invoke_agent"),
                    event("session-02", agent, "invoke_agent"),
                    event("session-03", Some(OTHER_AGENT), "invoke_agent"),
                ],
            )],
            source_over(&["/aws/agentcore/two"]),
            [2, 2, 0, 0, 2, 0, 2, 0],
        ),
        (
            "a session whose spans name no service at all, which the required service name \
             cannot match",
            vec![(
                "/aws/agentcore/unnamed",
                vec![
                    event("session-01", agent, "invoke_agent"),
                    event("session-02", None, "invoke_agent"),
                ],
            )],
            source_over(&["/aws/agentcore/unnamed"]),
            [1, 1, 0, 0, 1, 0, 1, 0],
        ),
        (
            "sessions spread over two named groups",
            vec![
                (
                    "/aws/agentcore/left",
                    vec![event("session-01", agent, "invoke_agent")],
                ),
                (
                    "/aws/agentcore/right",
                    vec![event("session-02", agent, "invoke_agent")],
                ),
            ],
            source_over(&["/aws/agentcore/left", "/aws/agentcore/right"]),
            [2, 2, 0, 0, 2, 0, 2, 0],
        ),
        (
            "the groups matched by prefix rather than named",
            vec![(
                "/aws/agentcore/prefixed/checkout",
                vec![event("session-01", agent, "invoke_agent")],
            )],
            json!({"traceGeneration": {"sourceConfig": {"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNamePrefixes": ["/aws/agentcore/prefixed/"],
            }}}}),
            [1, 1, 0, 0, 1, 0, 1, 0],
        ),
        (
            "three sessions with sampling allowing two scenarios",
            vec![(
                "/aws/agentcore/sampled",
                vec![
                    event("session-01", agent, "invoke_agent"),
                    event("session-02", agent, "invoke_agent"),
                    event("session-03", agent, "invoke_agent"),
                ],
            )],
            json!({"traceGeneration": {
                "sourceConfig": {"cloudWatchLogs": {
                    "serviceNames": [AGENT],
                    "logGroupNames": ["/aws/agentcore/sampled"],
                }},
                "sampling": {"maxScenarios": 2},
            }}),
            [3, 2, 0, 0, 2, 0, 2, 0],
        ),
        (
            "an identifier selection naming one of the two sessions",
            vec![(
                "/aws/agentcore/named",
                vec![
                    event("session-01", agent, "invoke_agent"),
                    event("session-02", agent, "invoke_agent"),
                ],
            )],
            json!({"traceGeneration": {
                "sourceConfig": {"cloudWatchLogs": {
                    "serviceNames": [AGENT],
                    "logGroupNames": ["/aws/agentcore/named"],
                }},
                "selection": {"identifiers": {"sessionIds": ["session-02"]}},
            }}),
            [1, 1, 0, 0, 1, 0, 1, 0],
        ),
        (
            "a window that ended before those traces were recorded",
            vec![(
                "/aws/agentcore/windowed",
                vec![event("session-01", agent, "invoke_agent")],
            )],
            json!({"traceGeneration": {"sourceConfig": {"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": ["/aws/agentcore/windowed"],
                "startTime": "2020-01-01T00:00:00Z",
                "endTime": "2020-01-08T00:00:00Z",
            }}}}),
            [0, 0, 0, 0, 0, 0, 0, 0],
        ),
        (
            "reference fields asked for, which every written example then has",
            vec![(
                "/aws/agentcore/ground-truth",
                vec![event("session-01", agent, "invoke_agent")],
            )],
            json!({"traceGeneration": {
                "sourceConfig": {"cloudWatchLogs": {
                    "serviceNames": [AGENT],
                    "logGroupNames": ["/aws/agentcore/ground-truth"],
                }},
                "groundTruth": {"fields": ["expected_response"]},
            }}),
            [1, 1, 0, 0, 1, 0, 1, 1],
        ),
        (
            "a source naming a log group the account does not hold",
            Vec::new(),
            source_over(&["/aws/agentcore/absent"]),
            [0, 0, 0, 0, 0, 0, 0, 0],
        ),
    ];

    // Every row's dataset is created FIRST, so the settling each one is owed runs down
    // alongside the others rather than one after another.
    let mut datasets: Vec<String> = Vec::new();
    for index in 0..rows.len() {
        datasets.push(given_dataset(&router, &format!("counts_{index}")).await);
    }

    for (index, (case, groups, source, expected)) in rows.into_iter().enumerate() {
        for (group, events) in groups {
            given_group(&router, case, group, events).await;
        }
        let dataset_id = &datasets[index];
        once_active(&router, dataset_id).await;
        let generation_id = started_generation(&router, case, dataset_id, source).await;
        let actual = reported_counts(&router, case, dataset_id, &generation_id).await;
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the counts {expected:?}, got {actual:?}"
        );
        // The examples it counts as WRITTEN are examples the dataset's own component holds, and
        // they are addressable as this generation's.
        let held = draft_examples(&router, case, dataset_id, None).await;
        let written = usize::try_from(expected[6]).expect("a count of examples");
        assert_eq!(
            held.len(),
            written,
            "case {case:?}: expected the dataset's draft to hold the {written} example(s) the \
             generation reports as written, got {held:?}"
        );
        let of_this_generation =
            draft_examples(&router, case, dataset_id, Some(&generation_id)).await;
        assert_eq!(
            of_this_generation.len(),
            written,
            "case {case:?}: expected every written example to be addressable as this \
             generation's, got {of_this_generation:?}"
        );
        for example in &of_this_generation {
            // Every value an example carries comes from the session it was generated from.
            assert!(
                example
                    .get("scenario_id")
                    .and_then(Value::as_str)
                    .is_some_and(|scenario| scenario.starts_with("session-")),
                "case {case:?}: expected the example's scenario to name the session it came \
                 from, got {example}"
            );
            assert!(
                example.get("exampleId").and_then(Value::as_str).is_some(),
                "case {case:?}: expected the dataset to have assigned the example an id, got \
                 {example}"
            );
        }
    }
}

/// RULE 2: a read reports the window the START settled, whichever side the request left open.
#[tokio::test]
async fn a_read_reports_the_window_the_start_settled() {
    let router = router();
    let stated_end = as_timestamp(now_ms() - MINUTE_MS);

    // (case, the window the request stated, whether the echoed start must be the stated one,
    // whether the echoed end must be)
    let rows: [(&str, Option<&str>, Option<&str>); 4] = [
        ("neither side stated", None, None),
        ("only the end stated", None, Some(stated_end.as_str())),
        (
            "only the start stated",
            Some("2026-01-01T00:00:00Z"),
            None,
        ),
        (
            "both sides stated",
            Some("2026-01-01T00:00:00Z"),
            Some("2026-01-08T00:00:00Z"),
        ),
    ];

    let mut datasets: Vec<String> = Vec::new();
    for index in 0..rows.len() {
        datasets.push(given_dataset(&router, &format!("window_{index}")).await);
    }

    for (index, (case, start, end)) in rows.into_iter().enumerate() {
        let dataset_id = &datasets[index];
        once_active(&router, dataset_id).await;
        let mut config = json!({
            "serviceNames": [AGENT],
            "logGroupNames": ["/aws/agentcore/window"],
        });
        if let Some(start) = start {
            config["startTime"] = json!(start);
        }
        if let Some(end) = end {
            config["endTime"] = json!(end);
        }
        let source = json!({"traceGeneration": {"sourceConfig": {"cloudWatchLogs": config}}});
        let generation_id = started_generation(&router, case, dataset_id, source).await;
        let (status, read) = agentcore(
            &router,
            "GET",
            &format!("/datasets/{dataset_id}/generations/{generation_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the generation to read back with HTTP 200, got {status} \
             with {read}"
        );
        let echoed = &read["source"]["traceGeneration"]["sourceConfig"]["cloudWatchLogs"];
        let echoed_start = echoed
            .get("startTime")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a resolved startTime, got {read}"));
        let echoed_end = echoed
            .get("endTime")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a resolved endTime, got {read}"));
        if let Some(start) = start {
            assert_eq!(
                seconds_of(echoed_start),
                seconds_of(start),
                "case {case:?}: expected the stated start echoed, got {echoed_start:?}"
            );
        }
        if let Some(end) = end {
            assert_eq!(
                seconds_of(echoed_end),
                seconds_of(end),
                "case {case:?}: expected the stated end echoed, got {echoed_end:?}"
            );
        }
        if start.is_none() {
            // "The default is 7 days before `endTime`", read against the end the same answer
            // reports, so the rule holds whichever instant the end settled to.
            assert_eq!(
                seconds_of(echoed_end) - seconds_of(echoed_start),
                DEFAULT_WINDOW_SECS,
                "case {case:?}: expected the defaulted start one default window before the end, \
                 got {echoed_start:?} and {echoed_end:?}"
            );
        }
        if end.is_none() {
            // "The default is the time the generation starts", which is the instant the read
            // reports as `createdAt`.
            assert_eq!(
                seconds_of(echoed_end),
                seconds_of(text(&read, "createdAt")),
                "case {case:?}: expected the end defaulted to the instant the generation \
                 started, got {echoed_end:?} against {read}"
            );
        }
    }
}

/// RULE 3: a deleted generation stops resolving, and a call addressed to a dataset the account
/// does not hold is refused about the DATASET.
#[tokio::test]
async fn a_deleted_generation_stops_resolving() {
    let router = router();
    let dataset_id = given_dataset(&router, "deletion").await;
    once_active(&router, &dataset_id).await;
    let generation_id = started_generation(
        &router,
        "the generation to delete",
        &dataset_id,
        source_over(&["/aws/agentcore/deletion"]),
    )
    .await;

    let path = format!("/datasets/{dataset_id}/generations/{generation_id}");
    let (status, read) = agentcore(&router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "expected the generation to read back before it is deleted, got {status} with {read}"
    );

    let (status, deleted) = agentcore(&router, "DELETE", &path, None).await;
    assert_eq!(
        (status, text(&deleted, "generationId"), text(&deleted, "status")),
        (202, generation_id.as_str(), "DELETING"),
        "expected the delete accepted for the record it names, got {status} with {deleted}"
    );

    let (status, gone) = agentcore(&router, "GET", &path, None).await;
    assert_eq!(
        (status, error_code(&gone), text(&gone, "message")),
        (404, "ResourceNotFoundException", "Dataset generation not found"),
        "expected a deleted generation to stop resolving, got {status} with {gone}"
    );

    // (case, the path a call addresses, the method, the sentence it is refused with). A DELETE
    // reports the resource its path addressed, the generation, however much of the path failed
    // to resolve \u2014 the dataset's own absence included.
    let absent_dataset = "no_such_dataset";
    let other_dataset = given_dataset(&router, "deletion_other").await;
    once_active(&router, &other_dataset).await;
    let rows: [(&str, String, &str, &str); 4] = [
        (
            "a read of a generation of a dataset that is not there",
            format!("/datasets/{absent_dataset}/generations/{generation_id}"),
            "GET",
            "Dataset not found",
        ),
        (
            "a delete of a generation of a dataset that is not there",
            format!("/datasets/{absent_dataset}/generations/{generation_id}"),
            "DELETE",
            "Dataset generation not found",
        ),
        (
            "a read of a generation another dataset does not hold",
            format!("/datasets/{other_dataset}/generations/{generation_id}"),
            "GET",
            "Dataset generation not found",
        ),
        (
            "a delete of a generation another dataset does not hold",
            format!("/datasets/{other_dataset}/generations/{generation_id}"),
            "DELETE",
            "Dataset generation not found",
        ),
    ];
    for (case, path, method, expected) in rows {
        let (status, refused) = agentcore(&router, method, &path, None).await;
        assert_eq!(
            (status, error_code(&refused), text(&refused, "message")),
            (404, "ResourceNotFoundException", expected),
            "case {case:?}: expected HTTP 404 stating {expected:?}, got {status} with {refused}"
        );
    }
}

/// The generations `ListDatasetGenerations` reports for `dataset_id`, with `max_results` asked
/// for and `next_token` presented.
async fn listed_generations(
    router: &MultiServiceRouter,
    case: &str,
    dataset_id: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> (Vec<String>, Option<String>) {
    let mut path = format!("/datasets/{dataset_id}/generations");
    let mut query: Vec<String> = Vec::new();
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(next_token) = next_token {
        query.push(format!("nextToken={next_token}"));
    }
    if !query.is_empty() {
        path = format!("{path}?{}", query.join("&"));
    }
    let (status, listed) = agentcore(router, "GET", &path, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the listing to answer HTTP 200, got {status} with {listed}"
    );
    let named = listed["datasetGenerations"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a list of generations, got {listed}"))
        .iter()
        .map(|summary| text(summary, "generationId").to_string())
        .collect();
    (
        named,
        listed
            .get("nextToken")
            .and_then(Value::as_str)
            .map(ToString::to_string),
    )
}

/// RULE 4: the listing reports the generations of the dataset it names — newest first, paged,
/// and nothing of another dataset — and a deleted record leaves it.
#[tokio::test]
async fn the_listing_reports_the_generations_of_that_dataset() {
    let router = router();
    let dataset_id = given_dataset(&router, "listing").await;
    let other_dataset = given_dataset(&router, "listing_other").await;
    once_active(&router, &dataset_id).await;
    once_active(&router, &other_dataset).await;

    let source = source_over(&["/aws/agentcore/listing"]);
    let first =
        started_generation(&router, "the first generation", &dataset_id, source.clone()).await;
    // "A dataset can have only one generation in progress at a time", so the second start waits
    // for the first to have run its course — polled for, never slept on.
    let giving_up_at = Instant::now() + DEADLINE;
    let second = loop {
        let (status, started) = agentcore(
            &router,
            "POST",
            &format!("/datasets/{dataset_id}/generations"),
            Some(json!({"name": "second_run", "source": source})),
        )
        .await;
        if status == 202 {
            break text(&started, "generationId").to_string();
        }
        assert!(
            Instant::now() < giving_up_at,
            "setup: the second generation must be accepted once the first has finished, last \
             answer {status} with {started}"
        );
        tokio::time::sleep(POLL).await;
    };

    // Newest first, which is the order the page is walked in.
    let (named, next_token) = listed_generations(
        &router,
        "both generations of the dataset",
        &dataset_id,
        None,
        None,
    )
    .await;
    assert_eq!(
        (named.as_slice(), next_token.as_deref()),
        ([second.clone(), first.clone()].as_slice(), None),
        "expected both generations newest first and no further page, got {named:?}"
    );

    // One row per page, with the token resuming after the generation it names.
    let (page, token) =
        listed_generations(&router, "the first page of one", &dataset_id, Some(1), None).await;
    assert_eq!(
        page.as_slice(),
        [second.clone()].as_slice(),
        "expected the newest generation alone on a page of one, got {page:?}"
    );
    let token = token.expect("expected a token for the page that follows");
    let (page, token_after) = listed_generations(
        &router,
        "the page that follows",
        &dataset_id,
        Some(1),
        Some(&token),
    )
    .await;
    assert_eq!(
        (page.as_slice(), token_after.as_deref()),
        ([first.clone()].as_slice(), None),
        "expected the older generation on the following page and no further one, got {page:?}"
    );

    // Another dataset's listing holds none of them.
    let (named, _) =
        listed_generations(&router, "another dataset's listing", &other_dataset, None, None).await;
    assert!(
        named.is_empty(),
        "expected a dataset of its own to hold no generation, got {named:?}"
    );

    // A deleted record leaves the listing.
    let (status, deleted) = agentcore(
        &router,
        "DELETE",
        &format!("/datasets/{dataset_id}/generations/{second}"),
        None,
    )
    .await;
    assert_eq!(
        status, 202,
        "expected the delete accepted, got {status} with {deleted}"
    );
    let (named, _) =
        listed_generations(&router, "the listing after the delete", &dataset_id, None, None).await;
    assert_eq!(
        named.as_slice(),
        [first].as_slice(),
        "expected the deleted generation gone from the listing, got {named:?}"
    );

    // A listing addressed to a dataset the account does not hold is refused about the dataset.
    let (status, refused) =
        agentcore(&router, "GET", "/datasets/no_such_dataset/generations", None).await;
    assert_eq!(
        (status, error_code(&refused), text(&refused, "message")),
        (404, "ResourceNotFoundException", "Dataset not found"),
        "expected the listing of an absent dataset refused about the dataset, got {status} with \
         {refused}"
    );
}
