// SPDX-License-Identifier: CC0-1.0

//! A batch evaluation job LEAVES the status it was accepted in, on the clock alone.
//!
//! The rules under test, both read off the plane's own clock with nothing but polling to make
//! them happen — no test reaches into the store here, because what these rules are about is that
//! a CLIENT of the API sees the job move:
//!
//! 1. **A started job does not stay `PENDING`: it advances and settles in a terminal status
//!    (`COMPLETED`, `COMPLETED_WITH_ERRORS`, `FAILED` or `STOPPED`), and by the time it reports
//!    one, `evaluationResults` counts the sessions its CloudWatch Logs source held as completed
//!    and each requested evaluator has summarised what it rated** — for a source holding one
//!    session and for a source holding several, under one evaluator and under two.
//! 2. **A stop accepted on a job that still has work to end carries it through `STOPPING` to the
//!    terminal `STOPPED`, and a further stop of a job with no work left is refused HTTP 409
//!    `ConflictException` with the fixed concurrent-modification sentence** — which holds for a
//!    job that settled on its own and for one a stop settled.
//!
//! Two crates have to agree for rule 1 to hold: CloudWatch Logs holds the agent spans the job
//! reads, and the AgentCore data plane owns the job that reads and rates them. Both are mounted
//! on one engine here, the way `core/router/src/lib.rs` mounts them.
//!
//! Every move is POLLED for until it holds, never slept for, and each deadline is generous: what
//! a row asserts is that the move HAPPENS, not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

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

/// The service whose sessions every job here evaluates.
const SERVICE_NAME: &str = "checkout-agent";

/// The whole `ConflictException` message a stop of a job with no work left is refused with.
/// Spelled out here rather than read from the emulator's own constant, so the assertion states
/// the expectation.
const NOT_STOPPABLE_SENTENCE: &str =
    "Failed to update the resource as a concurrent request modified the resource. \
     Retry the request after the other request has completed.";

/// How long a move is waited for before a case gives up, and how often it looks again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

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

/// Call one CloudWatch Logs operation that must succeed.
async fn logs_ok(router: &MultiServiceRouter, case: &str, operation: &str, request: &Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("logs.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{LOGS_TARGET_PREFIX}.{operation}"))
        .header("authorization", authorization("logs"))
        .body(bytes::Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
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
    let payload = body.map_or_else(bytes::Bytes::new, |body| {
        bytes::Bytes::from(body.to_string())
    });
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

/// The wire error code of a refusal (`__type` on `restJson1`).
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// One agent span of a session, as a trace record of a source log group: the service on the
/// resource, the session on the span's own attributes, and what the span recorded beside it.
fn span(session_id: &str, name: &str, attributes: Value) -> String {
    let mut stated = json!({"session.id": session_id});
    for (key, value) in attributes.as_object().cloned().unwrap_or_default() {
        stated[key] = value;
    }
    json!({
        "resource": {"attributes": {"service.name": SERVICE_NAME}},
        "name": name,
        "traceId": format!("{session_id}-trace"),
        "attributes": stated,
    })
    .to_string()
}

/// Hold one log group with the spans of each of `sessions` in it, as an agent's traces would be.
async fn given_source_group(
    router: &MultiServiceRouter,
    case: &str,
    log_group: &str,
    sessions: &[&str],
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
    let at = i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry");
    let events: Vec<Value> = sessions
        .iter()
        .flat_map(|session_id| {
            [
                span(
                    session_id,
                    "invoke_agent",
                    json!({"gen_ai.completion": "the part ships on tuesday"}),
                ),
                span(session_id, "execute_tool", json!({"gen_ai.tool.name": "search"})),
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

/// Read `GetBatchEvaluation` until the status it reports satisfies `until`, and answer that
/// reading. The move is polled for, never slept for.
async fn read_until(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    what: &str,
    until: impl Fn(&str) -> bool,
) -> Value {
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
        if until(text(&read, "status")) {
            return read;
        }
        assert!(
            Instant::now() < giving_up_at,
            "case {case:?}: expected the job to reach {what}, got {read}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Start one job over `log_group` with `evaluators`, answered with its id.
async fn start(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    log_group: &str,
    evaluators: &[&str],
) -> String {
    let (status, started) = agentcore(
        router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(&json!({
            "batchEvaluationName": name,
            "dataSourceConfig": {"cloudWatchLogs": {
                "serviceNames": [SERVICE_NAME],
                "logGroupNames": [log_group],
            }},
            "evaluators": evaluators
                .iter()
                .map(|evaluator_id| json!({"evaluatorId": evaluator_id}))
                .collect::<Vec<Value>>(),
        })),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
    );
    assert_eq!(
        text(&started, "status"),
        "PENDING",
        "case {case:?}: expected the accepted job to be reported PENDING, got {started}"
    );
    text(&started, "batchEvaluationId").to_string()
}

/// RULE 1: a started job advances out of `PENDING` on the clock alone and settles in a terminal
/// status, and the first report of that status already counts the sessions its source held and
/// summarises what each evaluator rated.
#[tokio::test]
async fn a_started_job_leaves_pending_and_settles_with_its_sessions_counted() {
    // (case, the sessions the source group holds, the evaluators the start asks for)
    let rows: [(&str, &[&str], &[&str]); 3] = [
        ("one session, one evaluator", &["sess-one"], &["Builtin.Helpfulness"]),
        (
            "three sessions, one evaluator",
            &["sess-a", "sess-b", "sess-c"],
            &["Builtin.Helpfulness"],
        ),
        (
            "two sessions, two evaluators",
            &["sess-x", "sess-y"],
            &["Builtin.Helpfulness", "Builtin.Goal.Accuracy"],
        ),
    ];

    for (case, sessions, evaluators) in rows {
        let router = build_router();
        let log_group = format!("/acme/traces/{}", case.replace([' ', ','], "-"));
        given_source_group(&router, case, &log_group, sessions).await;
        let id = start(&router, case, "lifecycle", &log_group, evaluators).await;

        let settled = read_until(&router, case, &id, "a terminal status", |status| {
            TERMINAL_STATUSES.contains(&status)
        })
        .await;

        let counters = &settled["evaluationResults"];
        let held = i64::try_from(sessions.len()).expect("a session count");
        assert_eq!(
            counters["totalNumberOfSessions"].as_i64(),
            Some(held),
            "case {case:?}: expected the sessions the source held to be this job's total, got \
             {settled}"
        );
        assert_eq!(
            counters["numberOfSessionsCompleted"].as_i64(),
            Some(held),
            "case {case:?}: expected every session to be counted as completed, got {settled}"
        );
        assert_eq!(
            counters["numberOfSessionsFailed"].as_i64(),
            Some(0),
            "case {case:?}: expected no session of a finished job to have failed, got {settled}"
        );

        // Each evaluator the start asked for has summarised what it rated, over every session.
        let summaries = counters["evaluatorSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            summaries.len(),
            evaluators.len(),
            "case {case:?}: expected one summary per requested evaluator, got {settled}"
        );
        for evaluator_id in evaluators {
            let summary = summaries
                .iter()
                .find(|summary| text(summary, "evaluatorId") == *evaluator_id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a summary for {evaluator_id}, got {settled}")
                });
            assert_eq!(
                summary["totalEvaluated"].as_i64(),
                Some(held),
                "case {case:?}: expected {evaluator_id} to have rated every session, got \
                 {summary}"
            );
            let average = summary["statistics"]["averageScore"]
                .as_f64()
                .unwrap_or(-1.0);
            assert!(
                (0.0..=1.0).contains(&average),
                "case {case:?}: expected {evaluator_id}'s average score inside 0..=1, got \
                 {summary}"
            );
        }
    }
}

/// RULE 2: a stop carries a job that still has work to end through `STOPPING` to `STOPPED`, and
/// a stop of a job with no work left is refused with the plane's fixed conflict sentence.
#[tokio::test]
async fn a_stopped_job_reaches_stopped_and_a_further_stop_is_refused() {
    // (case, whether the job is stopped while it still has work, the terminal status it settles
    // in either way)
    let rows: [(&str, bool); 2] = [
        ("a job stopped while it still had work to end", true),
        ("a job that settled on its own", false),
    ];

    for (case, stop_first) in rows {
        let router = build_router();
        let log_group = format!("/acme/traces/{}", case.replace([' ', ','], "-"));
        given_source_group(&router, case, &log_group, &["sess-stopped"]).await;
        let id = start(
            &router,
            case,
            "stop_lifecycle",
            &log_group,
            &["Builtin.Helpfulness"],
        )
        .await;

        if stop_first {
            let (status, stopped) = agentcore(
                &router,
                "POST",
                &format!("/evaluations/batch-evaluate/{id}/stop"),
                None,
            )
            .await;
            assert_eq!(
                status, 202,
                "case {case:?}: expected 202 from StopBatchEvaluation, got {status} with \
                 {stopped}"
            );
            assert_eq!(
                text(&stopped, "status"),
                "STOPPING",
                "case {case:?}: expected the accepted stop to report STOPPING, got {stopped}"
            );
            assert_eq!(
                text(&stopped, "batchEvaluationId"),
                id,
                "case {case:?}: expected the stop to report the job it stopped, got {stopped}"
            );
        }

        // Either way the job reaches a terminal status with nothing but the clock, and a
        // stopped job's terminal status is STOPPED.
        let settled = read_until(&router, case, &id, "a terminal status", |status| {
            TERMINAL_STATUSES.contains(&status)
        })
        .await;
        if stop_first {
            assert_eq!(
                text(&settled, "status"),
                "STOPPED",
                "case {case:?}: expected a stopped job to settle in STOPPED, got {settled}"
            );
        }

        // A job with no work left has nothing for a stop to end, whichever way it got there.
        for attempt in 1..=2 {
            let (status, refused) = agentcore(
                &router,
                "POST",
                &format!("/evaluations/batch-evaluate/{id}/stop"),
                None,
            )
            .await;
            assert_eq!(
                (status, error_code(&refused)),
                (409, "ConflictException"),
                "case {case:?}: attempt {attempt}: expected the stop of a settled job to be \
                 refused, got {status} with {refused}"
            );
            assert_eq!(
                text(&refused, "message"),
                NOT_STOPPABLE_SENTENCE,
                "case {case:?}: attempt {attempt}: expected the plane's fixed conflict \
                 sentence, got {refused}"
            );
        }

        // The refused stops changed nothing a later caller sees.
        let (status, after) = agentcore(
            &router,
            "GET",
            &format!("/evaluations/batch-evaluate/{id}"),
            None,
        )
        .await;
        assert_eq!(
            (status, text(&after, "status")),
            (200, text(&settled, "status")),
            "case {case:?}: expected the settled job to be unchanged by the refusals, got {after}"
        );
    }
}
