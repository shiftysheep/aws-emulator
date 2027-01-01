// SPDX-License-Identifier: CC0-1.0

//! A batch evaluation's own RESULTS are not agent sessions, and the spans it read stay as they
//! were written.
//!
//! The rule under test: **a batch evaluation job accepted with HTTP 202 in `PENDING` leaves that
//! status on its own clock and settles in a terminal `BatchEvaluationStatus`, having discovered
//! the agent sessions the log groups its `dataSourceConfig.cloudWatchLogs` names hold — narrowed
//! to the service and the sessions its `filterConfig` admits — counted them into
//! `evaluationResults`, rated each of them against the ground truth its start stated and written
//! one `gen_ai.evaluation.result` record per session into the destination its `outputConfig`
//! resolved to; and because that destination may be the very group those spans were read from
//! (`SOURCE_LOG_GROUP` "writes results back to the log group that the agent traces were read
//! from", source: smithy_query query="shape" shape="CloudWatchOutputConfig", member
//! `resultDestination`), a result record is never itself an agent session: the spans stay exactly
//! as the agent wrote them and a LATER job over the same group discovers the same sessions
//! again, never one read out of a result.** A job that counted its own results would grow its
//! session count on every run over the group, and one that rewrote the group would lose the
//! traces a client reads beside the results.
//!
//! The rows differ along what the rule generalises over: how many sessions the source group holds
//! (one, two), how many of them the `sessionIds` filter admits (all of them, one of two, and a
//! session the group holds none of — the degenerate selection, which still settles), and where
//! the results go (back into the source group beside the spans, and into a dedicated results
//! group the request names, where the source group must gain no record at all).
//!
//! Two crates have to agree for one row to hold: CloudWatch Logs holds the spans the job reads
//! and the results it writes, and the AgentCore data plane owns the job that reads, rates and
//! writes. Both are mounted on one engine in THIS crate's test target, the way
//! `core/router/src/lib.rs` mounts them, so no row needs the one test binary that links every
//! service crate of the workspace.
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

/// The status a job that has been accepted and has not started running yet reports, and the
/// statuses one that has finished reports (source: smithy_query query="shape"
/// shape="BatchEvaluationStatus", values PENDING | IN_PROGRESS | COMPLETED |
/// COMPLETED_WITH_ERRORS | FAILED | STOPPING | STOPPED | DELETING).
const PENDING: &str = "PENDING";
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// The event one evaluated session leaves behind, as the GenAI convention names it.
const RESULT_RECORD: &str = "gen_ai.evaluation.result";

/// How long a run is waited for before a row gives up, and how often it looks again. Generous on
/// purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The service whose traces every row writes and whose sessions every job evaluates.
const SERVICE_NAME: &str = "beside-agent";

/// The evaluator every job of this suite runs, and the tools the ground truth of every session
/// expects, in the order it expects them: a session that called exactly these, in this order,
/// took the expected trajectory.
const EVALUATOR: &str = "Builtin.TrajectoryExactOrderMatch";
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
/// answered and one `execute_tool` child per tool it called, in the order `tools` states.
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
        .enumerate()
        .map(|(index, message)| {
            json!({"timestamp": at + i64::try_from(index).unwrap_or(0), "message": message})
        })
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

/// Every record `log_group` holds, as a client reading the group gets them back: each event's
/// message parsed as the JSON document it is.
async fn records_in(router: &MultiServiceRouter, log_group: &str) -> Vec<Value> {
    let (status, payload) = logs(
        router,
        "FilterLogEvents",
        &json!({"logGroupName": log_group, "limit": 1000}),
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
                .collect()
        })
        .unwrap_or_default()
}

/// The evaluation RESULTS among those records, and the AGENT SPANS among them — told apart by
/// the name a trace record carries, which is what a reader of a group holding both tells them
/// apart by.
fn split_records(records: &[Value]) -> (Vec<Value>, Vec<Value>) {
    records
        .iter()
        .cloned()
        .partition(|record| text(record, "name") == RESULT_RECORD)
}

/// Look again until `log_group` carries at least `expected` result records, or the deadline
/// passes; answer every record it holds then.
async fn once_results_written(
    router: &MultiServiceRouter,
    log_group: &str,
    expected: usize,
) -> Vec<Value> {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let records = records_in(router, log_group).await;
        let (results, _) = split_records(&records);
        if results.len() >= expected || Instant::now() >= giving_up_at {
            return records;
        }
        ::tokio::time::sleep(POLL).await;
    }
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

/// Start one job of `row` over `source_group`, writing where the row says, under `name`; answer
/// the `batchEvaluationId` it minted.
async fn start_job(
    router: &MultiServiceRouter,
    row: &Row,
    name: &str,
    source_group: &str,
    results_group: &str,
) -> String {
    let mut filter = json!({});
    if let Some(named) = row.filtered_to {
        filter["sessionIds"] = json!(named);
    }
    let mut cloud_watch = json!({});
    if row.source_destination {
        cloud_watch["resultDestination"] = json!("SOURCE_LOG_GROUP");
    } else {
        cloud_watch["logGroupName"] = json!(results_group);
    }
    // The ground truth each session is measured against: the trajectory it was expected to take,
    // stated per session as `EvaluationMetadata.sessionMetadata` carries it.
    let metadata: Vec<Value> = row
        .sessions
        .iter()
        .map(|session_id| {
            json!({
                "sessionId": session_id,
                "groundTruth": {"inline": {"expectedTrajectory": {"toolNames": EXPECTED_TOOLS}}},
            })
        })
        .collect();
    let request = json!({
        "batchEvaluationName": name,
        "evaluators": [{"evaluatorId": EVALUATOR}],
        "dataSourceConfig": {"cloudWatchLogs": {
            "serviceNames": [SERVICE_NAME],
            "logGroupNames": [source_group],
            "filterConfig": filter,
        }},
        "evaluationMetadata": {"sessionMetadata": metadata},
        "outputConfig": {"cloudWatchConfig": cloud_watch},
    });
    let (status, answered) = agentcore(
        router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(&request),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {:?}: expected HTTP 202 from StartBatchEvaluation, got {status} with {answered}",
        row.case
    );
    // 202 Accepted: the job is accepted for execution rather than finished, so the status it is
    // answered with is the entry state of the enum.
    assert_eq!(
        text(&answered, "status"),
        PENDING,
        "case {:?}: expected the accepted job to be reported {PENDING}, got {answered}",
        row.case
    );
    text(&answered, "batchEvaluationId").to_string()
}

/// One row of the table: a source group holding `sessions`, a job narrowed by `filtered_to`, and
/// the destination its results go to.
struct Row {
    case: &'static str,
    /// The sessions the source group holds, each of whose spans call [`EXPECTED_TOOLS`] in the
    /// order the ground truth expects them.
    sessions: &'static [&'static str],
    /// The `filterConfig.sessionIds` each job of the row carries, or `None` for a job that
    /// narrows nothing.
    filtered_to: Option<&'static [&'static str]>,
    /// Whether the results go back into the source group (`SOURCE_LOG_GROUP`) rather than into
    /// the dedicated group the request names.
    source_destination: bool,
    /// How many of those sessions each job of the row evaluates: the ones its filter admits.
    evaluated: usize,
}

/// What one job of a row leaves behind, read back after it settled.
struct Ran {
    /// The records the destination group held once the job's results were in it.
    destination: Vec<Value>,
    /// The records the source group held at that point.
    source: Vec<Value>,
}

/// Read `row`'s groups back once the job `id` has settled, asserting the lifecycle, the counters
/// and the results the run left — `already` results of earlier jobs of the row being in the
/// destination already.
async fn ran(
    router: &MultiServiceRouter,
    row: &Row,
    id: &str,
    source_group: &str,
    destination_group: &str,
    already: usize,
) -> Ran {
    let case = row.case;
    let evaluated = i64::try_from(row.evaluated).unwrap_or(0);
    let read = once_settled(router, case, id, evaluated).await;
    assert!(
        TERMINAL_STATUSES.contains(&text(&read, "status")),
        "case {case:?}: expected the job to leave {PENDING} and settle in a terminal status, got \
         {read}"
    );
    let counters = &read["evaluationResults"];
    assert_eq!(
        counters["totalNumberOfSessions"].as_i64(),
        Some(evaluated),
        "case {case:?}: expected {evaluated} session(s) included, got {read}"
    );
    assert_eq!(
        counters["numberOfSessionsCompleted"].as_i64(),
        Some(evaluated),
        "case {case:?}: expected {evaluated} session(s) evaluated, got {read}"
    );
    let expected_results = already + row.evaluated;
    let destination = once_results_written(router, destination_group, expected_results).await;
    let source = if destination_group == source_group {
        destination.clone()
    } else {
        records_in(router, source_group).await
    };
    Ran {
        destination,
        source,
    }
}

/// RULE: a job settles having evaluated the sessions its source and filter selected and written
/// one result per session where its output configuration says — and a result record is no agent
/// session, so the spans stay as written and a later job over the same group selects the same
/// sessions again.
#[tokio::test]
async fn a_batch_evaluations_own_results_are_never_read_back_as_sessions() {
    let rows: [Row; 5] = [
        Row {
            case: "one session, results beside the spans",
            sessions: &["beside-one"],
            filtered_to: None,
            source_destination: true,
            evaluated: 1,
        },
        Row {
            case: "two sessions the filter names, results beside the spans",
            sessions: &["beside-a", "beside-b"],
            filtered_to: Some(&["beside-a", "beside-b"]),
            source_destination: true,
            evaluated: 2,
        },
        Row {
            case: "one of two sessions named, results beside the spans",
            sessions: &["named-one", "unnamed-one"],
            filtered_to: Some(&["named-one"]),
            source_destination: true,
            evaluated: 1,
        },
        Row {
            case: "two sessions, results in a dedicated group",
            sessions: &["dedicated-a", "dedicated-b"],
            filtered_to: None,
            source_destination: false,
            evaluated: 2,
        },
        Row {
            case: "a filter naming a session the group holds none of",
            sessions: &["present-one"],
            filtered_to: Some(&["absent-one"]),
            source_destination: true,
            evaluated: 0,
        },
    ];

    let router = build_router();

    // Every row's group is written and its FIRST job started before any of them is read back, so
    // the suite waits out one job's clock rather than one per row.
    let mut groups: Vec<(String, String, Vec<String>)> = Vec::new();
    let mut first: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let source_group = format!("/sim2real/beside/{index}/traces");
        let results_group = format!("/sim2real/beside/{index}/results");
        let spans: Vec<String> = row
            .sessions
            .iter()
            .flat_map(|session_id| session_spans(session_id, &EXPECTED_TOOLS))
            .collect();
        given_source_group(&router, row.case, &source_group, &spans).await;
        if !row.source_destination {
            logs_ok(
                &router,
                row.case,
                "CreateLogGroup",
                &json!({"logGroupName": results_group}),
            )
            .await;
        }
        first.push(
            start_job(
                &router,
                row,
                &format!("beside_{index}_first"),
                &source_group,
                &results_group,
            )
            .await,
        );
        groups.push((source_group, results_group, spans));
    }

    // What the FIRST job of each row left: its results in the destination, and the source group
    // still holding exactly the spans the agent wrote.
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (source_group, results_group, spans) = &groups[index];
        let destination_group = if row.source_destination {
            source_group
        } else {
            results_group
        };
        let ran = ran(
            &router,
            row,
            &first[index],
            source_group,
            destination_group,
            0,
        )
        .await;
        let (results, read_spans) = split_records(&ran.destination);
        assert_eq!(
            results.len(),
            row.evaluated,
            "case {case:?}: expected {} result record(s) in {destination_group}, got {results:?}",
            row.evaluated
        );
        for result in &results {
            let attributes = &result["attributes"];
            assert!(
                row.sessions
                    .contains(&text(attributes, "session.id")),
                "case {case:?}: expected every result to name a session the group holds, got \
                 {result}"
            );
            assert_eq!(
                text(attributes, "gen_ai.evaluation.name"),
                EVALUATOR,
                "case {case:?}: expected the result to belong to the evaluator that rated it, got \
                 {result}"
            );
            // Every session of every row called the expected tools in the expected order, so an
            // exact trajectory match is what each of them was measured at.
            assert_eq!(
                attributes["gen_ai.evaluation.score.value"].as_f64(),
                Some(1.0),
                "case {case:?}: expected the exact trajectory match to be scored 1, got {result}"
            );
        }
        // The spans stay as they were written: the destination holding them is the source group
        // itself for a row writing beside them, and a dedicated destination holds none at all.
        let (_, source_spans) = split_records(&ran.source);
        let mut held: Vec<String> = source_spans.iter().map(Value::to_string).collect();
        let mut written: Vec<String> = spans
            .iter()
            .filter_map(|span| ::serde_json::from_str::<Value>(span).ok())
            .map(|span| span.to_string())
            .collect();
        held.sort();
        written.sort();
        assert_eq!(
            held, written,
            "case {case:?}: expected the source group to still hold exactly the spans the agent \
             wrote, got {source_spans:?}"
        );
        if !row.source_destination {
            assert!(
                read_spans.is_empty(),
                "case {case:?}: expected the dedicated results group to hold results alone, got \
                 {read_spans:?}"
            );
            let (source_results, _) = split_records(&ran.source);
            assert!(
                source_results.is_empty(),
                "case {case:?}: expected no result record in the source group, got \
                 {source_results:?}"
            );
        }
    }

    // A SECOND job over the same source group, which for a row writing beside the spans now holds
    // the first job's results as well.
    let mut second: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let (source_group, results_group, _) = &groups[index];
        second.push(
            start_job(
                &router,
                row,
                &format!("beside_{index}_second"),
                source_group,
                results_group,
            )
            .await,
        );
    }
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let (source_group, results_group, spans) = &groups[index];
        let destination_group = if row.source_destination {
            source_group
        } else {
            results_group
        };
        let ran = ran(
            &router,
            row,
            &second[index],
            source_group,
            destination_group,
            row.evaluated,
        )
        .await;
        let (results, _) = split_records(&ran.destination);
        // One result per evaluated session per job: the second job rated the same sessions again
        // and rated nothing else, so a run that had read the first job's results as sessions
        // would have written more.
        assert_eq!(
            results.len(),
            row.evaluated * 2,
            "case {case:?}: expected the two jobs to leave {} result(s) in {destination_group}, \
             got {results:?}",
            row.evaluated * 2
        );
        for result in &results {
            assert!(
                row.sessions
                    .contains(&text(&result["attributes"], "session.id")),
                "case {case:?}: expected no result of a session read out of a result record, got \
                 {result}"
            );
        }
        let (_, source_spans) = split_records(&ran.source);
        assert_eq!(
            source_spans.len(),
            spans.len(),
            "case {case:?}: expected the source group to still hold exactly the {} span(s) the \
             agent wrote, got {source_spans:?}",
            spans.len()
        );
    }
}
