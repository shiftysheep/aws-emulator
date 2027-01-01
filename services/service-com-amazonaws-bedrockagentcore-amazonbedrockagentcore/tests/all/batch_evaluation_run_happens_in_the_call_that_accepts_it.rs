// SPDX-License-Identifier: CC0-1.0

//! The work a batch evaluation job is accepted for happens IN the call that accepts it.
//!
//! The rule under test: **a job the service answered 202 Accepted for has already read the agent
//! sessions its data source and its filter select, rated them and written their results where its
//! output configuration says they go by the time that answer is given — so the FIRST read of the
//! job, taken before any clock-owed transition, already reports those sessions as its total and
//! already finds the result records in the destination group — while the job's STATUS stays the
//! clock's, reaching a terminal state on its own span.** A job whose work is left to something
//! the serving process may never get back to is a job a client was told was accepted and that
//! never happens: it would report no session, and it would only settle once a run could no
//! longer be going at all, which a caller polling for a terminal status cannot tell from a job
//! that hung.
//!
//! The rows differ along what the rule generalises over: how many sessions the source group
//! holds, how many evaluators rate each of them, whether a `filterConfig.timeRange` selects the
//! sessions or cuts them out, and a source group holding no agent spans at all — so a row cannot
//! pass by counting everything in the group, and the zero-session rows pin that a job with
//! nothing to evaluate still settles.
//!
//! Two crates have to agree for one row to hold: CloudWatch Logs holds the groups, the streams
//! and the events on both sides of the job, and the AgentCore data plane owns the job that reads,
//! rates and writes. Both are mounted on one engine here, the way `core/router/src/lib.rs` mounts
//! them.
//!
//! The terminal status is POLLED for until it holds, never slept for, and its deadline is
//! generous: what a row asserts is that the move HAPPENS, not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The signing name the AgentCore data plane claims its requests by.
const AGENTCORE: &str = "bedrock-agentcore";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The statuses a batch evaluation job has finished in (source: smithy_query query="shape"
/// shape="BatchEvaluationStatus").
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// What a result record IS, under the name a trace record carries: the evaluation-result event
/// of the GenAI convention the agent's own traces are in.
const RESULT_RECORD_NAME: &str = "gen_ai.evaluation.result";

/// The service whose sessions every job here evaluates.
const SERVICE_NAME: &str = "checkout-agent";

/// How long a terminal status is waited for before a row gives up, and how often it looks again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(25);

/// The emulator with the two services this suite exercises, mounted on ONE engine.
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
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

/// One member of a JSON object as a string, or `""`.
fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// `millis` as the RFC 3339 instant a `date-time` member carries on this service's wire, which is
/// the form an SDK built from this model sends `SessionFilterConfig$startTime` in.
fn instant(millis: i64) -> String {
    aws_smithy_types::DateTime::from_millis(millis)
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .expect("an instant the date-time form can carry")
}

/// One agent span of a session, as a trace record of a source log group: the service on the
/// resource, the session on the span's own attributes, and what the span recorded beside it.
fn span(session_id: &str, name: &str) -> String {
    json!({
        "resource": {"attributes": {"service.name": SERVICE_NAME}},
        "name": name,
        "traceId": format!("{session_id}-trace"),
        "attributes": {
            "session.id": session_id,
            "gen_ai.completion": "the part ships on tuesday",
        },
    })
    .to_string()
}

/// Hold one log group with the spans of each of `sessions` in it, recorded at `at`.
async fn given_source_group(
    router: &MultiServiceRouter,
    case: &str,
    log_group: &str,
    sessions: &[&str],
    at: i64,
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
    if sessions.is_empty() {
        return;
    }
    let events: Vec<Value> = sessions
        .iter()
        .flat_map(|session_id| {
            [
                span(session_id, "invoke_agent"),
                span(session_id, "execute_tool"),
            ]
        })
        .map(|message| json!({"timestamp": at, "message": message}))
        .collect();
    logs_ok(
        router,
        case,
        "PutLogEvents",
        &json!({
            "logGroupName": log_group,
            "logStreamName": "spans",
            "logEvents": events,
        }),
    )
    .await;
}

/// The evaluation-result records `log_group` holds for the job `id`, read the way a client reads
/// a job's results. An absent group answers no record.
async fn results_of(router: &MultiServiceRouter, log_group: &str, id: &str) -> Vec<Value> {
    let (status, payload) = logs(
        router,
        "FilterLogEvents",
        &json!({"logGroupName": log_group}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    payload["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| {
            let record: Value = serde_json::from_str(text(event, "message")).ok()?;
            (text(&record, "name") == RESULT_RECORD_NAME
                && text(&record, "batchEvaluationId") == id)
                .then_some(record)
        })
        .collect()
}

/// Read `GetBatchEvaluation` until it reports a terminal status, and answer that reading.
async fn once_settled(router: &MultiServiceRouter, case: &str, id: &str) -> Value {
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
        if TERMINAL_STATUSES.contains(&text(&read, "status")) {
            return read;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the job to reach a terminal status, got {read}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// One row of the table.
struct Row<'a> {
    case: &'a str,
    /// The sessions whose spans the source log group holds.
    holds: &'a [&'a str],
    /// The evaluators the start names.
    evaluators: &'a [&'a str],
    /// How the `filterConfig.timeRange` relates to the instant those spans were recorded at:
    /// `None` for a start carrying no range at all, `Some((before, after))` for a window running
    /// from `at + before` to `at + after` milliseconds.
    window_ms: Option<(i64, i64)>,
    /// How many of the held sessions the source and the window select, which is what the job has
    /// to have counted and written up by the time the start is answered.
    selects: usize,
}

/// RULE: see this module's header — the first read of an accepted job already counts the sessions
/// it evaluated and its results are already in the destination, and the job then settles on the
/// clock.
#[tokio::test]
async fn the_work_of_an_accepted_job_has_happened_by_the_time_the_start_is_answered() {
    let rows: &[Row] = &[
        Row {
            case: "one session, one evaluator, no time range",
            holds: &["sess-one"],
            evaluators: &["Builtin.Helpfulness"],
            window_ms: None,
            selects: 1,
        },
        Row {
            case: "three sessions inside the window, one evaluator",
            holds: &["sess-a", "sess-b", "sess-c"],
            evaluators: &["Builtin.Helpfulness"],
            window_ms: Some((-60_000, 600_000)),
            selects: 3,
        },
        Row {
            case: "two sessions rated by two evaluators",
            holds: &["sess-x", "sess-y"],
            evaluators: &["Builtin.Helpfulness", "Builtin.Goal.Accuracy"],
            window_ms: None,
            selects: 2,
        },
        Row {
            case: "a window whose end precedes the sessions' activity",
            holds: &["sess-later"],
            evaluators: &["Builtin.Helpfulness"],
            window_ms: Some((-600_000, -60_000)),
            selects: 0,
        },
        Row {
            case: "a source group holding no agent spans",
            holds: &[],
            evaluators: &["Builtin.Helpfulness"],
            window_ms: None,
            selects: 0,
        },
    ];

    for row in rows {
        let router = build_router();
        let case = row.case;
        let key = case.replace([' ', ',', '\''], "-");
        let source_group = format!("/acme/traces/{key}");
        let results_group = format!("/acme/results/{key}");
        let at = i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::SystemTime::UNIX_EPOCH)
                .expect("an instant after the epoch")
                .as_millis(),
        )
        .expect("an instant a log event can carry");
        given_source_group(&router, case, &source_group, row.holds, at).await;
        logs_ok(
            &router,
            case,
            "CreateLogGroup",
            &json!({"logGroupName": results_group}),
        )
        .await;

        let mut source = json!({
            "serviceNames": [SERVICE_NAME],
            "logGroupNames": [source_group],
        });
        if let Some((from, to)) = row.window_ms {
            source["filterConfig"] = json!({"timeRange": {
                "startTime": instant(at + from),
                "endTime": instant(at + to),
            }});
        }
        let (status, started) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&json!({
                "batchEvaluationName": "accepted",
                "dataSourceConfig": {"cloudWatchLogs": source},
                "evaluators": row.evaluators
                    .iter()
                    .map(|evaluator_id| json!({"evaluatorId": evaluator_id}))
                    .collect::<Vec<Value>>(),
                "outputConfig": {"cloudWatchConfig": {"logGroupName": results_group}},
            })),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let id = text(&started, "batchEvaluationId").to_string();

        // The FIRST read, taken before any clock-owed transition can have fallen due: the work is
        // already behind it, so the sessions the source and the window selected are already this
        // job's total.
        let (code, first) = agentcore(
            &router,
            "GET",
            &format!("/evaluations/batch-evaluate/{id}"),
            None,
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected 200 from the first GetBatchEvaluation, got {code} with \
             {first}"
        );
        let selected = i64::try_from(row.selects).expect("a session count");
        assert_eq!(
            first["evaluationResults"]["totalNumberOfSessions"].as_i64(),
            Some(selected),
            "case {case:?}: expected the first read of the accepted job to report the {selected} \
             selected session(s) as its total, got {first}"
        );

        // And its results are already where the output configuration said they go: one per
        // selected session per evaluator, each naming the job that wrote it.
        let written = results_of(&router, &results_group, &id).await;
        let expected = row.selects * row.evaluators.len();
        assert_eq!(
            written.len(),
            expected,
            "case {case:?}: expected {expected} result record(s) in the destination group by the \
             time the start was answered, got {written:?}"
        );
        for record in &written {
            let session_id = text(&record["attributes"], "session.id").to_string();
            assert!(
                row.holds.contains(&session_id.as_str()),
                "case {case:?}: expected a result only for a session the source held, got {record}"
            );
            let evaluator = text(&record["attributes"], "gen_ai.evaluation.name").to_string();
            assert!(
                row.evaluators.contains(&evaluator.as_str()),
                "case {case:?}: expected the result to name one of the job's evaluators, got \
                 {record}"
            );
        }

        // The LIFECYCLE is still the clock's: the job reaches a terminal status on its own span,
        // and by then every selected session is counted as completed.
        let settled = once_settled(&router, case, &id).await;
        assert_eq!(
            settled["evaluationResults"]["numberOfSessionsCompleted"].as_i64(),
            Some(selected),
            "case {case:?}: expected every selected session to be counted as completed once the \
             job settled, got {settled}"
        );
        assert_eq!(
            settled["evaluationResults"]["totalNumberOfSessions"].as_i64(),
            Some(selected),
            "case {case:?}: expected the settled job's total to be the sessions it evaluated, got \
             {settled}"
        );
        // Nothing the settling did changed what the job was started with: the window it was
        // started over is still the one it reports.
        if row.window_ms.is_some() {
            assert_eq!(
                settled["dataSourceConfig"]["cloudWatchLogs"]["filterConfig"]["timeRange"],
                json!({
                    "startTime": instant(at + row.window_ms.expect("a window").0),
                    "endTime": instant(at + row.window_ms.expect("a window").1),
                }),
                "case {case:?}: expected the settled job to still report the window it was \
                 started over, got {settled}"
            );
        }
    }
}
