// SPDX-License-Identifier: CC0-1.0

//! A batch evaluation runs whatever evaluator it NAMES: the engine is not keyed to a
//! catalogue of evaluator ids.
//!
//! The rule under test: **the batch-evaluation engine treats every `evaluatorId` the model
//! admits alike — the sessions its data source holds are discovered, rated once per named
//! evaluator, counted into `evaluationResults`, folded into one `EvaluatorSummary` per
//! evaluator and settled in a terminal status, and one result event per session per evaluator
//! carries the score it was rated with — so no evaluator id is a job that never leaves
//! `PENDING`.** `EvaluatorId` is a pattern over three alternatives
//! (`Builtin.<name>`, `ThirdParty.<vendor>.<name>` and a minted custom-evaluator id) and is
//! documented to "reference built-in evaluators (e.g., `Builtin.Helpfulness`) or custom
//! evaluators" (source: smithy_query query="shape" shape="EvaluatorId,Evaluator"), so the family
//! it admits is open: an id this emulator holds no catalogue entry for is still an evaluator a
//! job runs. A client polling `GetBatchEvaluation` for such a job would otherwise never
//! terminate, and — because `DeleteBatchEvaluation` is gated on a terminal status — could never
//! delete it either.
//!
//! The rows differ along what the rule generalises over: WHICH id the job names (a built-in the
//! on-demand `Evaluate` catalogue knows, two built-ins it does not — a trajectory matcher and a
//! tool-order one —, a `ThirdParty.<vendor>.<name>` id and a minted custom-evaluator id of the
//! third alternative, plus a job naming two evaluators at once), how many sessions the source
//! group holds, whether a `sessionIds` filter narrows them, and where the results go (the group
//! the request named and back into the source group). The scores the rows expect are not one
//! constant either: a session that took the expected trajectory rates 1, one that took it out of
//! order rates 0, and a job over both reports their mean — so a row cannot pass by reporting a
//! fixed score.
//!
//! Two crates have to agree for one row to hold: CloudWatch Logs holds the spans the job reads
//! and the results it writes, and the AgentCore data plane owns the job. Both are mounted on one
//! engine in THIS crate's test target, the way `core/router/src/lib.rs` mounts them, so no row
//! needs the one test binary that links every service crate of the workspace.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, and the deadline is
//! generous: a row asserts that the run HAPPENS, not how fast this host runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request here is signed for.
const REGION: &str = "us-east-1";

/// The signing name the AgentCore data plane shares with its control plane.
const AGENTCORE: &str = "bedrock-agentcore";

/// The `X-Amz-Target` prefix the CloudWatch Logs model names an operation under.
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";

/// The statuses a batch evaluation job has finished in (source: smithy_query query="shape"
/// shape="BatchEvaluationStatus", values PENDING | IN_PROGRESS | COMPLETED |
/// COMPLETED_WITH_ERRORS | FAILED | STOPPING | STOPPED | DELETING).
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// The event one evaluated session leaves behind, as the GenAI convention names it.
const RESULT_RECORD: &str = "gen_ai.evaluation.result";

/// How long a run is waited for before a row gives up, and how often it looks again. Generous
/// on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The service whose traces every row writes and whose sessions every job evaluates.
const SERVICE_NAME: &str = "dispatch-agent";

/// The tools the ground truth of every row expects, in the order it expects them.
const EXPECTED_TOOLS: [&str; 2] = ["search", "checkout"];

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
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

/// The instant a log event is stamped with.
fn now_ms() -> i64 {
    i64::try_from(
        ::std::time::SystemTime::now()
            .duration_since(::std::time::SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry")
}

/// One agent session's spans, as a source log group holds them: the `invoke_agent` span that
/// answered, and one `execute_tool` child per tool it called, in the order `tools` states.
///
/// The service it belongs to sits on the record's resource and the session it belongs to on the
/// span's own attributes, the shape an agent's traces carry those attributes in (`serviceNames`
/// "matches the `service.name` resource attribute in its traces", source: smithy_query
/// query="shape" shape="CloudWatchLogsSourceConfig").
fn session_spans(session_id: &str, tools: &[&str]) -> Vec<String> {
    let mut spans = vec![json!({
        "resource": {"attributes": {"service.name": SERVICE_NAME}},
        "name": "invoke_agent",
        "traceId": "0123456789abcdef0123456789abcdef",
        "attributes": {"session.id": session_id, "gen_ai.completion": "the order shipped"},
    })
    .to_string()];
    spans.extend(tools.iter().map(|tool| {
        json!({
            "resource": {"attributes": {"service.name": SERVICE_NAME}},
            "name": "execute_tool",
            "traceId": "0123456789abcdef0123456789abcdef",
            "attributes": {"session.id": session_id, "gen_ai.tool.name": tool},
        })
        .to_string()
    }));
    spans
}

/// Hold one log group with `spans` in it, as an agent's traces would be.
async fn given_source_group(
    router: &MultiServiceRouter,
    case: &str,
    log_group: &str,
    spans: &[String],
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
    let at = now_ms();
    let events: Vec<Value> = spans
        .iter()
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

/// Read `GetBatchEvaluation` until the job has finished AND its counters report the sessions its
/// run was to evaluate, or the deadline passes; answer whatever it reported then.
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

/// The evaluation RESULTS `log_group` holds, as a client reading a results group gets them:
/// every event of the group that is a `gen_ai.evaluation.result` record, parsed.
async fn results_in(router: &MultiServiceRouter, log_group: &str) -> Vec<Value> {
    let (status, payload) = logs(
        router,
        "FilterLogEvents",
        &json!({"logGroupName": log_group, "limit": 100}),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    payload["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| {
                    ::serde_json::from_str::<Value>(event["message"].as_str().unwrap_or_default())
                        .ok()
                })
                .filter(|record| text(record, "name") == RESULT_RECORD)
                .collect()
        })
        .unwrap_or_default()
}

/// Look again until `log_group` carries `expected` result records, or the deadline passes.
async fn results_once_written(
    router: &MultiServiceRouter,
    log_group: &str,
    expected: usize,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let records = results_in(router, log_group).await;
        if records.len() >= expected || Instant::now() >= giving_up_at {
            return records;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// One row of the table: a job naming `evaluators`, over the sessions `sessions` holds (each
/// with the tools it called), narrowed by `filtered_to`, writing its results where
/// `source_destination` says.
struct Row {
    case: &'static str,
    /// The `evaluatorId`s the start names, each one a spelling `EvaluatorId`'s pattern admits.
    evaluators: &'static [&'static str],
    /// The sessions the source group holds: the session id, the tools its spans record calling
    /// and the score the expected trajectory comes to for them.
    sessions: &'static [(&'static str, &'static [&'static str], f64)],
    /// The `filterConfig.sessionIds` the start carries, or `None` for a start that narrows
    /// nothing.
    filtered_to: Option<&'static [&'static str]>,
    /// Whether the results go back into the source group (`SOURCE_LOG_GROUP`) rather than into
    /// the group the request names.
    source_destination: bool,
}

/// The sessions of a row its job really evaluates: the ones its filter admits.
fn evaluated_sessions(row: &Row) -> Vec<(&'static str, f64)> {
    row.sessions
        .iter()
        .filter(|(session_id, _, _)| {
            row.filtered_to
                .is_none_or(|named| named.contains(session_id))
        })
        .map(|(session_id, _, score)| (*session_id, *score))
        .collect()
}

/// RULE: every evaluator id the model admits is dispatched alike — the job discovers its
/// sessions, rates each of them with each named evaluator, counts them, folds one summary per
/// evaluator, writes one result carrying the score per session per evaluator, and settles.
#[tokio::test]
async fn a_batch_evaluation_runs_whatever_evaluator_it_names() {
    // Each row names ids of the three alternatives `EvaluatorId`'s pattern publishes, including
    // built-in names no catalogue of this emulator holds (source: smithy_query query="shape"
    // shape="EvaluatorId").
    let rows: [Row; 7] = [
        Row {
            case: "a built-in the on-demand catalogue knows",
            evaluators: &["Builtin.Helpfulness"],
            sessions: &[("session-known", &EXPECTED_TOOLS, 1.0)],
            filtered_to: None,
            source_destination: false,
        },
        Row {
            case: "a built-in trajectory matcher no catalogue holds",
            evaluators: &["Builtin.TrajectoryExactOrderMatch"],
            sessions: &[("session-trajectory", &EXPECTED_TOOLS, 1.0)],
            filtered_to: None,
            source_destination: false,
        },
        Row {
            case: "the same matcher over a session that called the tools out of order",
            evaluators: &["Builtin.TrajectoryExactOrderMatch"],
            sessions: &[("session-disordered", &["checkout", "search"], 0.0)],
            filtered_to: None,
            source_destination: false,
        },
        Row {
            case: "a built-in tool-order evaluator, writing beside the spans it read",
            evaluators: &["Builtin.ToolCallOrder-v2"],
            sessions: &[("session-beside", &EXPECTED_TOOLS, 1.0)],
            filtered_to: None,
            source_destination: true,
        },
        Row {
            case: "a session filter over two sessions the group holds",
            evaluators: &["Builtin.TrajectoryExactOrderMatch"],
            sessions: &[
                ("session-named", &EXPECTED_TOOLS, 1.0),
                ("session-unnamed", &EXPECTED_TOOLS, 1.0),
            ],
            filtered_to: Some(&["session-named"]),
            source_destination: false,
        },
        Row {
            case: "two sessions, one matching the expected trajectory and one not",
            evaluators: &["Builtin.TrajectoryExactOrderMatch"],
            sessions: &[
                ("session-ordered", &EXPECTED_TOOLS, 1.0),
                ("session-shuffled", &["checkout", "search"], 0.0),
            ],
            filtered_to: None,
            source_destination: false,
        },
        Row {
            case: "a partner id beside a minted custom-evaluator id",
            evaluators: &["ThirdParty.acme.Trajectory", "trajectory_judge-0a1b2c3d4e"],
            sessions: &[("session-partner", &EXPECTED_TOOLS, 1.0)],
            filtered_to: None,
            source_destination: false,
        },
    ];

    let router = build_router();

    // Every row's source group is written and its job started BEFORE any of them is read back,
    // so the suite waits out ONE job's clock rather than one per row.
    let mut started: Vec<(usize, String, String)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let source_group = format!("/sim2real/dispatch/{index}/traces");
        let results_group = format!("/sim2real/dispatch/{index}/results");
        let mut spans: Vec<String> = Vec::new();
        for (session_id, tools, _) in row.sessions {
            spans.extend(session_spans(session_id, tools));
        }
        given_source_group(&router, row.case, &source_group, &spans).await;

        let mut filter = json!({});
        if let Some(named) = row.filtered_to {
            filter["sessionIds"] = json!(named);
        }
        let mut cloud_watch = json!({});
        if row.source_destination {
            cloud_watch["resultDestination"] = json!("SOURCE_LOG_GROUP");
        } else {
            logs_ok(
                &router,
                row.case,
                "CreateLogGroup",
                &json!({"logGroupName": results_group}),
            )
            .await;
            cloud_watch["logGroupName"] = json!(results_group);
        }
        // The ground truth every session of the row is measured against: the trajectory it was
        // expected to take, stated per session as `EvaluationMetadata.sessionMetadata` carries
        // it.
        let metadata: Vec<Value> = row
            .sessions
            .iter()
            .map(|(session_id, _, _)| {
                json!({
                    "sessionId": session_id,
                    "groundTruth": {"inline": {"expectedTrajectory": {
                        "toolNames": EXPECTED_TOOLS,
                    }}},
                })
            })
            .collect();
        let request = json!({
            "batchEvaluationName": format!("dispatch_{index}"),
            "evaluators": row.evaluators
                .iter()
                .map(|evaluator_id| json!({"evaluatorId": evaluator_id}))
                .collect::<Vec<Value>>(),
            "dataSourceConfig": {"cloudWatchLogs": {
                "serviceNames": [SERVICE_NAME],
                "logGroupNames": [source_group],
                "filterConfig": filter,
            }},
            "evaluationMetadata": {"sessionMetadata": metadata},
            "outputConfig": {"cloudWatchConfig": cloud_watch},
        });
        let (status, answered) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&request),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {:?}: expected HTTP 202 from StartBatchEvaluation, got {status} with \
             {answered}",
            row.case
        );
        let destination = if row.source_destination {
            source_group
        } else {
            results_group
        };
        started.push((
            index,
            text(&answered, "batchEvaluationId").to_string(),
            destination,
        ));
    }

    for (index, id, destination) in started {
        let row = &rows[index];
        let case = row.case;
        let evaluated = evaluated_sessions(row);
        let read = once_settled(&router, case, &id, evaluated.len() as i64).await;

        // The job FINISHED, whatever it was asked to run.
        assert!(
            TERMINAL_STATUSES.contains(&text(&read, "status")),
            "case {case:?}: expected the job naming {:?} to reach a terminal status, got {read}",
            row.evaluators
        );
        let counters = &read["evaluationResults"];
        assert_eq!(
            counters["totalNumberOfSessions"].as_i64(),
            Some(evaluated.len() as i64),
            "case {case:?}: expected {} session(s) counted, got {read}",
            evaluated.len()
        );
        assert_eq!(
            counters["numberOfSessionsCompleted"].as_i64(),
            Some(evaluated.len() as i64),
            "case {case:?}: expected {} session(s) completed, got {read}",
            evaluated.len()
        );

        // One summary per evaluator, whose average is the mean of the scores that evaluator
        // really recorded.
        let summaries = counters["evaluatorSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            summaries.len(),
            row.evaluators.len(),
            "case {case:?}: expected one summary per named evaluator, got {read}"
        );
        let mean = evaluated.iter().map(|(_, score)| score).sum::<f64>() / evaluated.len() as f64;
        for evaluator_id in row.evaluators {
            let summary = summaries
                .iter()
                .find(|summary| text(summary, "evaluatorId") == *evaluator_id)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a summary of {evaluator_id:?}, got {read}")
                });
            assert_eq!(
                summary["totalEvaluated"].as_i64(),
                Some(evaluated.len() as i64),
                "case {case:?}: expected {evaluator_id:?} to have evaluated {} session(s), got \
                 {summary}",
                evaluated.len()
            );
            assert_eq!(
                summary["totalFailed"].as_i64(),
                Some(0),
                "case {case:?}: expected no failed session for {evaluator_id:?}, got {summary}"
            );
            let average = summary["statistics"]["averageScore"]
                .as_f64()
                .unwrap_or(f64::NAN);
            assert!(
                (average - mean).abs() < 1e-9,
                "case {case:?}: expected {evaluator_id:?} to average {mean}, got {summary}"
            );
        }

        // One result per session per evaluator, each carrying the score its session was rated
        // with — the value, the label it falls under and the sentence saying what was measured.
        let expected_results = evaluated.len() * row.evaluators.len();
        let records = results_once_written(&router, &destination, expected_results).await;
        assert_eq!(
            records.len(),
            expected_results,
            "case {case:?}: expected {expected_results} result record(s) in {destination}, got \
             {records:?}"
        );
        for (session_id, score) in &evaluated {
            for evaluator_id in row.evaluators {
                let record = records
                    .iter()
                    .find(|record| {
                        let attributes = &record["attributes"];
                        text(attributes, "session.id") == *session_id
                            && text(attributes, "gen_ai.evaluation.name") == *evaluator_id
                    })
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case:?}: expected a result of {session_id:?} under \
                             {evaluator_id:?}, got {records:?}"
                        )
                    });
                let attributes = &record["attributes"];
                let value = attributes["gen_ai.evaluation.score.value"]
                    .as_f64()
                    .unwrap_or(f64::NAN);
                assert!(
                    (value - score).abs() < 1e-9,
                    "case {case:?}: expected {session_id:?} to be scored {score} by \
                     {evaluator_id:?}, got {record}"
                );
                assert!(
                    !text(attributes, "gen_ai.evaluation.score.label").is_empty(),
                    "case {case:?}: expected the result of {session_id:?} to carry the label its \
                     score falls under, got {record}"
                );
                assert!(
                    !text(attributes, "gen_ai.evaluation.explanation").is_empty(),
                    "case {case:?}: expected the result of {session_id:?} to say what was \
                     measured, got {record}"
                );
            }
        }

        // A session the filter did not admit was not evaluated at all, so a row cannot pass by
        // writing a result for everything the group holds.
        for (session_id, _, _) in row.sessions {
            if evaluated.iter().any(|(named, _)| named == session_id) {
                continue;
            }
            assert!(
                !records
                    .iter()
                    .any(|record| text(&record["attributes"], "session.id") == *session_id),
                "case {case:?}: expected no result of the unnamed session {session_id:?}, got \
                 {records:?}"
            );
        }
    }
}
