// SPDX-License-Identifier: CC0-1.0

//! What a batch evaluation has to be TRUE of the moment it first reports that it has finished.
//!
//! The rule under test: **a batch evaluation reports a terminal status only once the run it was
//! accepted for is over — so the FIRST read that reports one already counts the sessions its
//! source and its filter selected, and the result records of those sessions are already in the
//! destination the output configuration resolved to — and every one of those records names the
//! job and the RUN of it that wrote it.** A job that settled on a clock alone would hand a
//! client polling for completion a finished job whose counters report no session and whose
//! results group holds nothing, and a result record that named no run would leave a reader of a
//! group several runs write into unable to tell which run left which record.
//!
//! The rows differ along what the rule generalises over: which `ResultDestination` the results
//! go to (a group the caller named, and back into the group the spans were read from), how many
//! sessions the source group holds, what narrows them (no filter, a filter naming some of them,
//! a filter naming a session the group does not hold), and how many evaluators rate each
//! session (one, and two). Each row also asserts that a session the filter did NOT select has
//! no result anywhere, so a row cannot pass by writing a result for everything in the group.
//!
//! Two crates have to agree for one row to hold: CloudWatch Logs holds the groups, the streams
//! and the events on both sides of the job — the agent spans it reads and the results it writes
//! — and the AgentCore data plane owns the job that reads, rates and writes. Both are mounted
//! on one engine here, in THIS crate's test target, the way `core/router/src/lib.rs` mounts
//! them.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, and the deadline is
//! generous: a row asserts that the run HAPPENS, not how fast this host runs. What is NOT
//! polled for is the destination group: once the status says the job finished, its results are
//! read ONCE, because "they are there by then" is the rule under test.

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

/// How long a run is waited for before a row gives up, and how often it looks again. Generous
/// on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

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

/// Call one AgentCore data-plane operation over its REST surface, answered with its status and
/// parsed body.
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

/// One agent span as a trace record of a source log group: the service it belongs to on the
/// resource, the session it belongs to on the span's own attributes — the shape an agent's
/// traces carry those attributes in (`serviceNames` "matches the `service.name` resource
/// attribute in its traces", source: smithy_query query="shape"
/// shape="CloudWatchLogsSourceConfig").
fn span(session_id: &str, name: &str, tool: Option<&str>) -> String {
    let mut attributes = json!({"session.id": session_id});
    if let Some(tool) = tool {
        attributes["gen_ai.tool.name"] = json!(tool);
    }
    json!({
        "resource": {"attributes": {"service.name": SERVICE_NAME}},
        "name": name,
        "traceId": format!("{session_id}-trace"),
        "attributes": attributes,
    })
    .to_string()
}

/// The spans one agent session recorded: the turn that invoked the agent and one tool call of
/// it, which is the shape an OpenTelemetry GenAI session carries.
fn session_spans(session_id: &str) -> Vec<String> {
    vec![
        span(session_id, "invoke_agent", None),
        span(session_id, "execute_tool", Some("search")),
    ]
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
    let at = i64::try_from(
        ::std::time::SystemTime::now()
            .duration_since(::std::time::SystemTime::UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry");
    let events: Vec<Value> = sessions
        .iter()
        .flat_map(|session_id| session_spans(session_id))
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

/// Read `GetBatchEvaluation` until it reports a terminal status, and answer the FIRST report
/// that did. The status is polled for, never slept for; what the row then asserts is what that
/// very answer said.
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
        ::tokio::time::sleep(POLL).await;
    }
}

/// The evaluation-result records `log_group` holds for the job `id`, read the way a client
/// reads a job's results: every event of the destination group, parsed, narrowed to the records
/// this job's run wrote. An absent group answers no record, which is what a destination nothing
/// was written to is.
async fn results_of(router: &MultiServiceRouter, log_group: &str, id: &str) -> Vec<(String, Value)> {
    let (status, payload) = logs(router, "FilterLogEvents", &json!({"logGroupName": log_group})).await;
    if status != 200 {
        return Vec::new();
    }
    payload["events"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|event| {
            let stream = text(event, "logStreamName").to_string();
            let record: Value = serde_json::from_str(text(event, "message")).ok()?;
            (text(&record, "name") == RESULT_RECORD_NAME
                && text(&record, "batchEvaluationId") == id)
                .then_some((stream, record))
        })
        .collect()
}

/// One row of the table.
struct Row<'a> {
    case: &'a str,
    /// The sessions the source log group holds the spans of.
    holds: &'a [&'a str],
    /// The `filterConfig.sessionIds` the start carries, or `None` to carry no filter at all.
    filter: Option<&'a [&'a str]>,
    /// The evaluators the start names.
    evaluators: &'a [&'a str],
    /// Whether the results go back into the group the spans were read from
    /// (`SOURCE_LOG_GROUP`) rather than into a dedicated results group the start names.
    into_source_group: bool,
    /// The sessions the source and the filter select, which is what the job must count and
    /// write up.
    selects: &'a [&'a str],
}

/// RULE: see this module's header — the first terminal report of a job already counts its
/// sessions, and its results are already in the destination, each naming the job and the run of
/// it that wrote it.
#[tokio::test]
async fn the_first_settled_report_of_a_job_already_has_its_sessions_counted_and_written() {
    let rows: &[Row] = &[
        Row {
            case: "a trajectory evaluation of the one session a filter names",
            holds: &["sess-one"],
            filter: Some(&["sess-one"]),
            evaluators: &["Builtin.TrajectoryExactOrderMatch"],
            into_source_group: false,
            selects: &["sess-one"],
        },
        Row {
            case: "a filter naming two of the three sessions in the group",
            holds: &["sess-a", "sess-b", "sess-c"],
            filter: Some(&["sess-a", "sess-b"]),
            evaluators: &["Builtin.TrajectoryExactOrderMatch"],
            into_source_group: false,
            selects: &["sess-a", "sess-b"],
        },
        Row {
            case: "results written back beside the spans they were computed from",
            holds: &["sess-beside", "sess-beside-too"],
            filter: None,
            evaluators: &["Builtin.TrajectoryExactOrderMatch"],
            into_source_group: true,
            selects: &["sess-beside", "sess-beside-too"],
        },
        Row {
            case: "two evaluators rating the same session",
            holds: &["sess-rated-twice"],
            filter: None,
            evaluators: &["Builtin.TrajectoryExactOrderMatch", "Builtin.Helpfulness"],
            into_source_group: false,
            selects: &["sess-rated-twice"],
        },
        Row {
            case: "a filter naming a session the group does not hold",
            holds: &["sess-present"],
            filter: Some(&["sess-absent"]),
            evaluators: &["Builtin.TrajectoryExactOrderMatch"],
            into_source_group: false,
            selects: &[],
        },
    ];

    for row in rows {
        let router = build_router();
        let case = row.case;
        let source_group = format!("/acme/traces/{}", case.replace(' ', "-"));
        let results_group = format!("/acme/results/{}", case.replace(' ', "-"));
        given_source_group(&router, case, &source_group, row.holds).await;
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
        if let Some(named) = row.filter {
            source["filterConfig"] = json!({"sessionIds": named});
        }
        let output = if row.into_source_group {
            json!({"cloudWatchConfig": {"resultDestination": "SOURCE_LOG_GROUP"}})
        } else {
            json!({"cloudWatchConfig": {"logGroupName": results_group}})
        };
        let name = "settling";
        let (status, started) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&json!({
                "batchEvaluationName": name,
                "dataSourceConfig": {"cloudWatchLogs": source},
                "evaluators": row.evaluators
                    .iter()
                    .map(|evaluator_id| json!({"evaluatorId": evaluator_id}))
                    .collect::<Vec<Value>>(),
                "outputConfig": output,
            })),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let id = text(&started, "batchEvaluationId").to_string();

        // The FIRST answer that reports the job as finished is the one every assertion below is
        // made against: by then the work is over, so the counters and the destination group are
        // what the job really evaluated and wrote.
        let settled = once_settled(&router, case, &id).await;
        let counters = &settled["evaluationResults"];
        let selected = i64::try_from(row.selects.len()).expect("a session count");
        assert_eq!(
            counters["totalNumberOfSessions"].as_i64(),
            Some(selected),
            "case {case:?}: expected the {selected} selected session(s) to be this job's total, \
             got {settled}"
        );
        assert_eq!(
            counters["numberOfSessionsCompleted"].as_i64(),
            Some(selected),
            "case {case:?}: expected every selected session to be counted as completed, got \
             {settled}"
        );
        assert_eq!(
            counters["numberOfSessionsFailed"].as_i64(),
            Some(0),
            "case {case:?}: expected no session of a finished job to have failed, got {settled}"
        );

        // The destination the start resolved, read ONCE: the records are there by the time the
        // status says the run is over, so nothing is waited for here.
        let destination = if row.into_source_group {
            source_group.clone()
        } else {
            results_group.clone()
        };
        let written = results_of(&router, &destination, &id).await;
        let expected = row.selects.len() * row.evaluators.len();
        assert_eq!(
            written.len(),
            expected,
            "case {case:?}: expected {expected} result record(s) in {destination:?} by the time \
             the job reported {:?}, got {written:?}",
            text(&settled, "status")
        );

        let stream = text(
            &settled["outputConfig"]["cloudWatchConfig"],
            "logStreamName",
        )
        .to_string();
        let job_arn = text(&settled, "batchEvaluationArn").to_string();
        for (held_in, record) in &written {
            assert_eq!(
                held_in, &stream,
                "case {case:?}: expected the results in the job's own run stream, got {record}"
            );
            let attributes = &record["attributes"];
            let session_id = text(attributes, "session.id").to_string();
            assert!(
                row.selects.contains(&session_id.as_str()),
                "case {case:?}: expected a result only for a selected session, got {record}"
            );
            let evaluator = text(attributes, "gen_ai.evaluation.name").to_string();
            assert!(
                row.evaluators.contains(&evaluator.as_str()),
                "case {case:?}: expected the result to name one of the job's evaluators, got \
                 {record}"
            );
            // The job AND the run of it that wrote the record: one job has exactly one run here,
            // named by the job's own id, which is what a reader of a group several jobs write
            // into resolves a record to its run by.
            for (member, wanted) in [
                ("aws.bedrock_agentcore.evaluation_job.id", id.as_str()),
                ("aws.bedrock_agentcore.evaluation_job.run_id", id.as_str()),
                ("aws.bedrock_agentcore.evaluation_job.arn", job_arn.as_str()),
                ("aws.bedrock_agentcore.evaluation_job.name", name),
            ] {
                assert_eq!(
                    text(attributes, member),
                    wanted,
                    "case {case:?}: expected {member} to be {wanted:?}, got {record}"
                );
            }
            let score = attributes["gen_ai.evaluation.score.value"]
                .as_f64()
                .unwrap_or(-1.0);
            assert!(
                (0.0..=1.0).contains(&score),
                "case {case:?}: expected a score inside 0..=1 on the result, got {record}"
            );
            assert!(
                !text(attributes, "gen_ai.evaluation.score.label").is_empty(),
                "case {case:?}: expected the label the score fell under, got {record}"
            );
        }

        // A session the source and the filter did not select has no result anywhere: neither in
        // the destination group nor beside its own spans.
        let unselected: Vec<&&str> = row
            .holds
            .iter()
            .filter(|session_id| !row.selects.contains(session_id))
            .collect();
        for session_id in unselected {
            for group in [&destination, &source_group] {
                let held = results_of(&router, group, &id).await;
                assert!(
                    held.iter().all(|(_, record)| text(
                        &record["attributes"],
                        "session.id"
                    ) != *session_id),
                    "case {case:?}: expected no result for the unselected session \
                     {session_id:?} in {group:?}, got {held:?}"
                );
            }
        }
    }
}
