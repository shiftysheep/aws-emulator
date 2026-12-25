// SPDX-License-Identifier: CC0-1.0

//! Which sessions a batch evaluation over CloudWatch Logs EVALUATES when its filter carries a
//! `timeRange`, and under which CloudWatch series the scores of that run are published.
//!
//! The rule under test: **`dataSourceConfig.cloudWatchLogs.filterConfig.timeRange` selects
//! SESSIONS — "only sessions with activity at or after this timestamp are included"
//! (`startTime`) and "only sessions with activity before this timestamp are included"
//! (`endTime`) (source: `smithy_query(query="shape", shape="SessionFilterConfig")`), so the
//! window is half-open, a bound the request leaves out bounds nothing on that side, and a
//! session with activity inside it is evaluated over everything it recorded while one with none
//! is not evaluated at all — and each score the run measures is published into the job's metrics
//! namespace as a datapoint of the evaluator's own measure under the series of the service whose
//! sessions were evaluated and the job that evaluated them, so a namespace several jobs publish
//! into holds one readable series per run.**
//!
//! Until the selection half holds, a client that narrows an evaluation to a window gets the
//! sessions of the whole group, or none at all, and a session whose conversation crosses the
//! window's edge is rated from a fragment of what it recorded. Until the publication half holds,
//! the scores of one run cannot be read back as that run's: a reader of the namespace can only
//! ask for the evaluator over everything ever published into it, so two jobs sharing a namespace
//! are indistinguishable.
//!
//! The rows differ along what the rule generalises over: which bounds the range carries (both,
//! each on its own, and none at all), where a session's activity falls relative to them (before,
//! inside, after, and exactly ON each bound), how many sessions one window selects (none, one,
//! several), and whether a session's spans straddle the window's edge. Every row also asserts
//! that a session the window did NOT select has no result and no score, so a row cannot pass by
//! evaluating everything in the group.
//!
//! Three crates have to agree for one row to hold — CloudWatch Logs holds the spans and the
//! results, CloudWatch holds the published scores, and the AgentCore data plane owns the job —
//! and all three are mounted on one engine in this crate's own test target, exactly as
//! `batch_evaluation_results_reach_their_log_group.rs` mounts them.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, with a generous
//! deadline: a row asserts that the run HAPPENS, not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The signing name of the AgentCore data plane.
const AGENTCORE: &str = "bedrock-agentcore";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The `X-Amz-Target` prefix the Amazon CloudWatch model names an operation under, and the
/// signing name that service claims its requests by.
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH: &str = "monitoring";

/// The service whose sessions every job here evaluates.
const AGENT: &str = "checkout-agent";

/// The evaluator every job here runs (`EvaluatorId`'s `Builtin.` alternative, source:
/// `smithy_query(query="shape", shape="Evaluator")`).
const EVALUATOR: &str = "Builtin.TrajectoryExactOrderMatch";

/// The dimensions ONE run's series is named by: the evaluated service, spelled as the spans
/// spell it, and the job itself.
const SERVICE_NAME_DIMENSION: &str = "service.name";
const EVALUATION_JOB_DIMENSION: &str = "evaluationJobId";

/// The statuses a batch evaluation job has finished in (source: `smithy_query(query="shape",
/// shape="BatchEvaluationStatus")`).
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// How long a run is waited for before a row gives up, and how often it looks again. Generous on
/// purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// One minute, in the milliseconds a log event's timestamp is carried in.
const MINUTE_MS: i64 = 60_000;

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=00000000000000000000000000000000000000\
         00000000000000000000000000"
    )
}

/// Call one CloudWatch Logs operation, answered with its status and parsed body.
async fn logs(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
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
    (status, payload)
}

/// Call one CloudWatch Logs operation that must succeed.
async fn logs_ok(router: &MultiServiceRouter, case: &str, operation: &str, request: &Value) {
    let (status, payload) = logs(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from logs {operation}, got {status} with {payload}"
    );
}

/// Call one AgentCore data-plane operation over its REST surface.
async fn agentcore(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |body| Bytes::from(body.to_string()));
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
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Call one Amazon CloudWatch operation over its JSON wire.
async fn cloudwatch(router: &MultiServiceRouter, operation: &str, request: &Value) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("monitoring.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}"),
        )
        .header("authorization", authorization(CLOUDWATCH))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// Now, in seconds since the epoch, which is how a CloudWatch read states its window.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// The instant a case counts its minutes from: an hour back, so every span it logs is inside the
/// window a log event's timestamp may carry and none of them is in the future. Taken ONCE per
/// case, so the bounds a request states and the instants the spans carry are read off one clock.
fn base_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry")
        - 60 * MINUTE_MS
}

/// `minutes` after the case's own base instant, in log-event milliseconds.
fn at(base: i64, minutes: i64) -> i64 {
    base + minutes * MINUTE_MS
}

/// An instant as a `SessionFilterConfig` bound carries it: the `date-time` form the model binds
/// its `Timestamp` to (source: `smithy_query(query="shape", shape="SessionFilterConfig")`), which
/// is what an AWS SDK puts on the wire.
fn as_timestamp(at_ms: i64) -> Value {
    json!(DateTime::from_millis(at_ms)
        .fmt(Format::DateTime)
        .expect("an instant a timestamp can carry"))
}

/// One agent span as a trace record of a source log group: the service on the resource, the
/// session and the tool it called on the span's own attributes.
fn span(session_id: &str, name: &str, tool: Option<&str>) -> String {
    let mut attributes = json!({"session.id": session_id});
    if let Some(tool) = tool {
        attributes["gen_ai.tool.name"] = json!(tool);
    }
    json!({
        "resource": {"attributes": {"service.name": AGENT}},
        "name": name,
        "attributes": attributes,
    })
    .to_string()
}

/// The two spans one session of this suite recorded, both at the same instant: the turn itself
/// and the one tool it called.
fn session_spans(session_id: &str, at_ms: i64) -> Vec<Value> {
    vec![
        json!({"timestamp": at_ms, "message": span(session_id, "invoke_agent", None)}),
        json!({
            "timestamp": at_ms,
            "message": span(session_id, "execute_tool", Some("search_catalog")),
        }),
    ]
}

/// Hold one log group with `events` in it, as an agent's traces would be.
async fn given_source_group(
    router: &MultiServiceRouter,
    case: &str,
    log_group: &str,
    events: &[Value],
) {
    logs_ok(
        router,
        case,
        "CreateLogGroup",
        &json!({"logGroupName": log_group}),
    )
    .await;
    logs_ok(
        router,
        case,
        "CreateLogStream",
        &json!({"logGroupName": log_group, "logStreamName": "spans"}),
    )
    .await;
    let (status, payload) = logs(
        router,
        "PutLogEvents",
        &json!({
            "logGroupName": log_group,
            "logStreamName": "spans",
            "logEvents": events,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from logs PutLogEvents, got {status} with {payload}"
    );
    assert_eq!(
        payload.get("rejectedLogEventsInfo"),
        None,
        "case {case:?}: expected every span to be ingested, got {payload}"
    );
}

/// Read `GetBatchEvaluation` until the job has finished AND its counters report `evaluated`
/// sessions, or the deadline passes; answer whatever it reported then.
async fn once_settled(router: &MultiServiceRouter, case: &str, id: &str, evaluated: i64) -> Value {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let (status, read) = agentcore(
            router,
            "GET",
            &format!("/evaluations/batch-evaluate/{id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetBatchEvaluation, got {status} with {read}"
        );
        let settled = TERMINAL_STATUSES.contains(&text(&read, "status"))
            && read["evaluationResults"]["totalNumberOfSessions"].as_i64() == Some(evaluated);
        if settled || Instant::now() >= giving_up_at {
            return read;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// The events of `log_group` carrying `marker`, read the way a client reads a job's results. An
/// absent group answers no event, which is what a destination nothing was written to is.
async fn results_in(router: &MultiServiceRouter, log_group: &str, marker: &str) -> Vec<Value> {
    let (status, payload) = logs(
        router,
        "FilterLogEvents",
        &json!({"logGroupName": log_group, "filterPattern": format!("\"{marker}\"")}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    payload["events"].as_array().cloned().unwrap_or_default()
}

/// Look again until `log_group` carries `expected` events for `marker`, or the deadline passes.
async fn results_once_written(
    router: &MultiServiceRouter,
    log_group: &str,
    marker: &str,
    expected: usize,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let events = results_in(router, log_group, marker).await;
        if events.len() >= expected || Instant::now() >= giving_up_at {
            return events;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// The sessions a job's result events name, in the order they were written.
fn sessions_named_by(results: &[Value]) -> Vec<String> {
    results
        .iter()
        .filter_map(|event| event["message"].as_str())
        .filter_map(|message| serde_json::from_str::<Value>(message).ok())
        .map(|record| text(&record, "sessionId").to_string())
        .collect()
}

/// What ONE run's own series holds in `namespace`, read the way a client reads the scores of the
/// job it started: `GetMetricData` over the evaluator's measure, dimensioned by the service whose
/// sessions it evaluated and the job itself.
async fn run_series_statistic(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    job_arn: &str,
    statistic: &str,
) -> f64 {
    let now = now_secs();
    let (status, payload) = cloudwatch(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": [{
                "Id": "run",
                "MetricStat": {
                    "Metric": {
                        "Namespace": namespace,
                        "MetricName": EVALUATOR,
                        "Dimensions": [
                            {"Name": SERVICE_NAME_DIMENSION, "Value": AGENT},
                            {"Name": EVALUATION_JOB_DIMENSION, "Value": job_arn},
                        ],
                    },
                    // One hour-long period over a window the whole case falls in, so every score
                    // of the run lands in the same bucket however long the run took.
                    "Period": 3_600,
                    "Stat": statistic,
                },
                "ReturnData": true,
            }],
            "StartTime": now - 3_600.0,
            "EndTime": now + 3_600.0,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch GetMetricData, got {status} with {payload}"
    );
    payload["MetricDataResults"][0]["Values"]
        .as_array()
        .map(|values| values.iter().filter_map(Value::as_f64).sum())
        .unwrap_or_default()
}

/// Look again until the run's own series holds `expected` samples, or the deadline passes.
async fn run_samples_once_published(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    job_arn: &str,
    expected: f64,
) -> f64 {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let samples = run_series_statistic(router, case, namespace, job_arn, "SampleCount").await;
        if samples >= expected || Instant::now() >= giving_up_at {
            return samples;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// The bounds one `timeRange` carries, in minutes after a case's base instant: the start and the
/// end, each stated or left out.
type WindowBounds = (Option<i64>, Option<i64>);

/// One row of the window table.
struct Row<'a> {
    case: &'a str,
    /// Which bounds the `timeRange` carries, or `None` for a start carrying no range at all.
    range: Option<WindowBounds>,
    /// The sessions the window selects, which are the ones the job must evaluate.
    selected: &'a [&'a str],
    /// The sessions in the same group it must not.
    unselected: &'a [&'a str],
}

/// The sessions every row of the table logs, each at its own instant in minutes after the base:
/// one before the window every row is stated against, one exactly at its start, one inside it,
/// one exactly at its end and one after it.
const LOGGED_SESSIONS: [(&str, i64); 5] = [
    ("session-before", -10),
    ("session-at-start", 0),
    ("session-inside", 5),
    ("session-at-end", 10),
    ("session-after", 15),
];

/// RULE: the window selects the sessions with activity at or after its start and before its end;
/// a bound left out bounds nothing, a window without either selects every session, and a session
/// it did not select is neither rated, written up nor published.
#[tokio::test]
async fn a_time_range_selects_the_sessions_with_activity_inside_it() {
    let rows = [
        Row {
            case: "both bounds, which select the sessions with activity between them",
            range: Some((Some(0), Some(10))),
            // A session at the window's start has activity "at or after" it; one at its end has
            // activity only at the end, which is not "before" it.
            selected: &["session-at-start", "session-inside"],
            unselected: &["session-before", "session-at-end", "session-after"],
        },
        Row {
            case: "a start bound on its own, which bounds nothing at the other end",
            range: Some((Some(10), None)),
            selected: &["session-at-end", "session-after"],
            unselected: &["session-before", "session-at-start", "session-inside"],
        },
        Row {
            case: "an end bound on its own, which bounds nothing at the other end",
            range: Some((None, Some(0))),
            selected: &["session-before"],
            unselected: &[
                "session-at-start",
                "session-inside",
                "session-at-end",
                "session-after",
            ],
        },
        Row {
            case: "no range at all, which selects every session the group holds",
            range: None,
            selected: &[
                "session-before",
                "session-at-start",
                "session-inside",
                "session-at-end",
                "session-after",
            ],
            unselected: &[],
        },
        Row {
            case: "a window no session recorded activity in",
            range: Some((Some(20), Some(30))),
            selected: &[],
            unselected: &[
                "session-before",
                "session-at-start",
                "session-inside",
                "session-at-end",
                "session-after",
            ],
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let Row {
            case,
            range,
            selected,
            unselected,
        } = row;
        let router = build_router();
        let base = base_ms();
        let log_group = "/acme/agents/windowed";
        let results_group = "/acme/windowed-results";
        let namespace = format!("acme/windows/{index}");
        let mut events: Vec<Value> = Vec::new();
        for (session, minutes) in LOGGED_SESSIONS {
            events.extend(session_spans(session, at(base, minutes)));
        }
        given_source_group(&router, case, log_group, &events).await;

        let mut source = json!({
            "serviceNames": [AGENT],
            "logGroupNames": [log_group],
        });
        if let Some((start, end)) = range {
            let mut window = json!({});
            if let Some(start) = start {
                window["startTime"] = as_timestamp(at(base, start));
            }
            if let Some(end) = end {
                window["endTime"] = as_timestamp(at(base, end));
            }
            source["filterConfig"] = json!({"timeRange": window});
        }
        let request = json!({
            "batchEvaluationName": format!("window_{index}"),
            "dataSourceConfig": {"cloudWatchLogs": source},
            "evaluators": [{"evaluatorId": EVALUATOR}],
            "outputConfig": {"cloudWatchConfig": {
                "logGroupName": results_group,
                "metricsNamespace": namespace,
            }},
        });
        let (status, started) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&request),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let id = text(&started, "batchEvaluationId").to_string();
        let job_arn = text(&started, "batchEvaluationArn").to_string();

        // The job settles, and its counters report exactly the sessions the window selected.
        let expected = i64::try_from(selected.len()).expect("a small count");
        let settled = once_settled(&router, case, &id, expected).await;
        assert_eq!(
            text(&settled, "status"),
            "COMPLETED",
            "case {case:?}: expected the job to settle as COMPLETED, got {settled}"
        );
        let counted = settled["evaluationResults"].clone();
        assert_eq!(
            (
                counted["totalNumberOfSessions"].as_i64(),
                counted["numberOfSessionsCompleted"].as_i64(),
                counted["numberOfSessionsFailed"].as_i64(),
            ),
            (Some(expected), Some(expected), Some(0)),
            "case {case:?}: expected the window to select {expected} session(s), every one of \
             them completed and none failed, got {settled}"
        );

        // One result per selected session in the group the output configuration named, and none
        // for a session the window left out.
        let written = results_once_written(&router, results_group, &id, selected.len()).await;
        let named = sessions_named_by(&written);
        for session in selected {
            assert_eq!(
                named.iter().filter(|wrote| *wrote == session).count(),
                1,
                "case {case:?}: expected exactly one result for the selected session {session}, \
                 got {named:?}"
            );
        }
        for session in unselected {
            assert!(
                !named.iter().any(|wrote| wrote == session),
                "case {case:?}: expected no result for {session}, which the window did not \
                 select, got {named:?}"
            );
            let elsewhere = sessions_named_by(&results_in(&router, results_group, session).await);
            assert!(
                !elsewhere.iter().any(|wrote| wrote == session),
                "case {case:?}: expected nothing at all written for {session}, got {elsewhere:?}"
            );
        }

        // The run's own series carries one observation per score it measured — and nothing at all
        // for a window that selected no session.
        #[allow(clippy::cast_precision_loss)]
        let expected_samples = expected as f64;
        let samples =
            run_samples_once_published(&router, case, &namespace, &job_arn, expected_samples).await;
        assert_eq!(
            samples, expected_samples,
            "case {case:?}: expected the run's series in {namespace} to carry one observation per \
             selected session, got {samples}"
        );
    }
}

/// RULE: a session the window selected is rated from everything it recorded, not only from the
/// spans inside the window — the range selects which sessions are included, not which of a
/// session's spans count.
#[tokio::test]
async fn a_selected_session_is_rated_from_every_span_it_recorded() {
    let case = "a session whose tool call falls after the window it was selected by";
    let router = build_router();
    let base = base_ms();
    let log_group = "/acme/agents/straddling";
    let results_group = "/acme/straddling-results";
    // The turn is inside the window; the tool call it made is not. The ground truth expects that
    // tool, so a job rating the session from the window's spans alone would rate it a failure.
    let events = vec![
        json!({
            "timestamp": at(base, 5),
            "message": span("session-straddling", "invoke_agent", None),
        }),
        json!({
            "timestamp": at(base, 15),
            "message": span("session-straddling", "execute_tool", Some("search_catalog")),
        }),
    ];
    given_source_group(&router, case, log_group, &events).await;

    let request = json!({
        "batchEvaluationName": "straddling",
        "dataSourceConfig": {"cloudWatchLogs": {
            "serviceNames": [AGENT],
            "logGroupNames": [log_group],
            "filterConfig": {"timeRange": {
                "startTime": as_timestamp(at(base, 0)),
                "endTime": as_timestamp(at(base, 10)),
            }},
        }},
        "evaluators": [{"evaluatorId": EVALUATOR}],
        "evaluationMetadata": {"sessionMetadata": [{
            "sessionId": "session-straddling",
            "groundTruth": {"inline": {"expectedTrajectory": {"toolNames": ["search_catalog"]}}},
        }]},
        "outputConfig": {"cloudWatchConfig": {"logGroupName": results_group}},
    });
    let (status, started) = agentcore(
        &router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(&request),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
    );
    let id = text(&started, "batchEvaluationId").to_string();
    let settled = once_settled(&router, case, &id, 1).await;
    assert_eq!(
        settled["evaluationResults"]["totalNumberOfSessions"].as_i64(),
        Some(1),
        "case {case:?}: expected the session with activity inside the window to be selected, got \
         {settled}"
    );

    let written = results_once_written(&router, results_group, &id, 1).await;
    assert_eq!(
        written.len(),
        1,
        "case {case:?}: expected one result for the selected session, got {written:?}"
    );
    let record: Value =
        serde_json::from_str(written[0]["message"].as_str().unwrap_or("")).unwrap_or(Value::Null);
    assert_eq!(
        record["attributes"]["gen_ai.evaluation.score.value"].as_f64(),
        Some(1.0),
        "case {case:?}: expected the trajectory the session really took to be measured in full, \
         got {record}"
    );
    assert_eq!(
        settled["evaluationResults"]["evaluatorSummaries"][0]["statistics"]["averageScore"]
            .as_f64(),
        Some(1.0),
        "case {case:?}: expected the job's own summary to report the same score, got {settled}"
    );
}

/// RULE: each score is published under the series of the service whose sessions were evaluated
/// and the JOB that evaluated them, so two jobs publishing into one namespace are read apart.
#[tokio::test]
async fn one_namespace_holds_a_readable_series_per_run() {
    let case = "two windowed jobs publishing into one namespace";
    let router = build_router();
    let base = base_ms();
    let log_group = "/acme/agents/two-runs";
    let namespace = "acme/two-runs";
    let mut events: Vec<Value> = Vec::new();
    for (session, minutes) in [
        ("session-early", 0_i64),
        ("session-late-one", 10),
        ("session-late-two", 12),
    ] {
        events.extend(session_spans(session, at(base, minutes)));
    }
    given_source_group(&router, case, log_group, &events).await;

    // (the window's bounds in minutes after the base, how many sessions it selects)
    let runs: [(WindowBounds, i64); 2] = [((Some(0), Some(10)), 1), ((Some(10), None), 2)];
    let mut published: Vec<(String, i64)> = Vec::new();
    for (index, ((start, end), selected)) in runs.into_iter().enumerate() {
        let mut window = json!({});
        if let Some(start) = start {
            window["startTime"] = as_timestamp(at(base, start));
        }
        if let Some(end) = end {
            window["endTime"] = as_timestamp(at(base, end));
        }
        let request = json!({
            "batchEvaluationName": format!("run_{index}"),
            "dataSourceConfig": {"cloudWatchLogs": {
                "serviceNames": [AGENT],
                "logGroupNames": [log_group],
                "filterConfig": {"timeRange": window},
            }},
            "evaluators": [{"evaluatorId": EVALUATOR}],
            "outputConfig": {"cloudWatchConfig": {
                "logGroupName": "/acme/two-runs-results",
                "metricsNamespace": namespace,
            }},
        });
        let (status, started) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&request),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let job_arn = text(&started, "batchEvaluationArn").to_string();
        let id = text(&started, "batchEvaluationId").to_string();
        let settled = once_settled(&router, case, &id, selected).await;
        assert_eq!(
            settled["evaluationResults"]["totalNumberOfSessions"].as_i64(),
            Some(selected),
            "case {case:?}: expected run {index} to select {selected} session(s), got {settled}"
        );
        published.push((job_arn, selected));
    }

    for (job_arn, selected) in &published {
        #[allow(clippy::cast_precision_loss)]
        let expected = *selected as f64;
        let samples = run_samples_once_published(&router, case, namespace, job_arn, expected).await;
        assert_eq!(
            samples, expected,
            "case {case:?}: expected the series of {job_arn} to carry one observation per session \
             that job rated, got {samples}"
        );
        let total = run_series_statistic(&router, case, namespace, job_arn, "Sum").await;
        assert!(
            (0.0..=expected).contains(&total),
            "case {case:?}: expected the series of {job_arn} to sum the scores of its own \
             sessions, got {total}"
        );
    }

    // A job this namespace never held a run of has no series in it at all, so the dimension is
    // what tells one run's scores from another's rather than the namespace.
    let never_ran = run_series_statistic(
        &router,
        case,
        namespace,
        "arn:aws:bedrock-agentcore:us-east-1:123456789012:batch-evaluate/never-ran-0a",
        "SampleCount",
    )
    .await;
    assert_eq!(
        never_ran, 0.0,
        "case {case:?}: expected no series for a job this namespace never held, got {never_ran}"
    );
}
