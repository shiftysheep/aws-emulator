// SPDX-License-Identifier: CC0-1.0

//! Under which CloudWatch series a batch evaluation's scores can be READ back, and that a job
//! narrowed to named sessions and measured against the ground truth stated for them reaches a
//! terminal status with those sessions counted and scored.
//!
//! The rule under test: **every score a batch evaluation measures is published into the metrics
//! namespace its `outputConfig` resolved to under EVERY projection a client addresses that score
//! by — the evaluator's own measure over the whole namespace, the series of the session the score
//! is of, the series of the evaluated agent SERVICE on its own, and the series of that service
//! and the JOB that measured it — because a read that names dimensions selects a series exactly,
//! so a projection that is not published cannot be read from a wider one; and the score each of
//! them carries is the very score the job reports in `evaluationResults.evaluatorSummaries`.**
//!
//! Until the per-service projection holds, a client that knows the agent it evaluated but not the
//! id of the job that evaluated it — the ordinary dashboard and alarm case, and the way a
//! reconciliation of "what did this agent score" is written — reads an empty namespace while the
//! job reports an average score, and cannot tell an unpublished metric from a zero one.
//!
//! The rows differ along what the rule generalises over: how many sessions one job rates (one,
//! two), what each session is measured against (the ground truth a start stated for it, met and
//! not met, and a session's own span data where none was stated), which evaluator rates them, and
//! what narrows the sessions (a `sessionIds` filter and no filter at all). Each row also asserts
//! that a session the job was not to evaluate has no series at all, so a row cannot pass by
//! publishing a datapoint for everything in the group.
//!
//! Three crates have to agree for one row to hold — CloudWatch Logs holds the spans the job reads
//! and the results it writes, CloudWatch holds the series the scores are published into, and the
//! AgentCore data plane owns the job — and all three are mounted on one engine in this crate's own
//! test target, exactly as `batch_evaluation_results_reach_their_log_group.rs` mounts them.
//!
//! Every clock-owed move is POLLED for until it holds, never slept for, with a generous deadline:
//! a row asserts that the run HAPPENS, not how fast this host runs.
//!
//! The emulator, the two wires and the span, source-group and settling helpers below are
//! `pub(crate)`, so a sibling suite of this test target reaches them as
//! `use super::batch_evaluation_score_series_projections::{…};` rather than restating them:
//! `tests/all/main.rs` makes every file of `tests/all` a module of one crate, which is what lets
//! one suite hold the harness the batch-evaluation suites share.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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

/// The dimensions one score's series are named by, spelled as the spans and the result records
/// spell them: the session the score is of, the evaluated service, and the job that measured it.
const SESSION_ID_DIMENSION: &str = "session.id";
const SERVICE_NAME_DIMENSION: &str = "service.name";
const EVALUATION_JOB_DIMENSION: &str = "evaluationJobId";

/// The statuses a batch evaluation job has finished in (source: `smithy_query(query="shape",
/// shape="BatchEvaluationStatus")`).
const TERMINAL_STATUSES: [&str; 4] = ["COMPLETED", "COMPLETED_WITH_ERRORS", "FAILED", "STOPPED"];

/// How long a clock-owed move is waited for before a row gives up, and how often it looks again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
pub(crate) fn build_router() -> MultiServiceRouter {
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
pub(crate) async fn agentcore(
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
pub(crate) async fn cloudwatch(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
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
pub(crate) fn text<'a>(body: &'a Value, name: &str) -> &'a str {
    body.get(name).and_then(Value::as_str).unwrap_or("")
}

/// Now, in seconds since the epoch, which is how a CloudWatch read states its window.
pub(crate) fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// One agent span as a trace record of a source log group: the service it belongs to on the
/// resource, the session on the span's own attributes, and the tool it called where it called one
/// (`gen_ai.tool.name` of the OpenTelemetry GenAI conventions, which is what an expected
/// trajectory is measured against).
pub(crate) fn span(
    service_name: &str,
    session_id: &str,
    name: &str,
    tool: Option<&str>,
) -> String {
    let mut attributes = json!({"session.id": session_id});
    if let Some(tool) = tool {
        attributes["gen_ai.tool.name"] = json!(tool);
    }
    json!({
        "resource": {"attributes": {"service.name": service_name}},
        "name": name,
        "attributes": attributes,
    })
    .to_string()
}

/// Hold one log group with `spans` in it, as an agent's traces would be.
pub(crate) async fn given_source_group(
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
    let at = i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("an instant after the epoch")
            .as_millis(),
    )
    .expect("an instant a log event can carry");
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

/// Read `GetBatchEvaluation` until the job has finished AND its counters report `evaluated`
/// sessions, or the deadline passes; answer whatever it reported then.
pub(crate) async fn once_settled(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
    evaluated: i64,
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
        let settled = TERMINAL_STATUSES.contains(&text(&read, "status"))
            && read["evaluationResults"]["totalNumberOfSessions"].as_i64() == Some(evaluated);
        if settled || Instant::now() >= giving_up_at {
            return read;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// What ONE series of `namespace` holds, read the way a client reads a published score:
/// `GetMetricStatistics` over a window the whole suite falls in, naming exactly `dimensions` —
/// which is what makes this a read of ONE projection, since a read that names dimensions selects
/// a series exactly.
async fn series_statistics(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    evaluator: &str,
    dimensions: Vec<Value>,
) -> (f64, f64) {
    let now = now_secs();
    let (status, payload) = cloudwatch(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": namespace,
            "MetricName": evaluator,
            "Dimensions": dimensions,
            // An hour back and an hour on, so every datapoint of the run is inside the read
            // whatever minute it was published in.
            "StartTime": now - 3_600.0,
            "EndTime": now + 3_600.0,
            "Period": 3_600,
            "Statistics": ["SampleCount", "Sum"],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch GetMetricStatistics, got {status} with \
         {payload}"
    );
    let datapoints = payload["Datapoints"].as_array().cloned().unwrap_or_default();
    let samples: f64 = datapoints
        .iter()
        .map(|point| point["SampleCount"].as_f64().unwrap_or_default())
        .sum();
    let total: f64 = datapoints
        .iter()
        .map(|point| point["Sum"].as_f64().unwrap_or_default())
        .sum();
    (samples, total)
}

/// Look again until one projection of a namespace holds `expected` samples, or the deadline
/// passes: the datapoints are the RUN's, so a host that takes its time over it must not make a row
/// fail.
async fn series_once_published(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    evaluator: &str,
    dimensions: Vec<Value>,
    expected: f64,
) -> (f64, f64) {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let read = series_statistics(router, case, namespace, evaluator, dimensions.clone()).await;
        if read.0 >= expected || Instant::now() >= giving_up_at {
            return read;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// One row of the table.
struct Row<'a> {
    case: &'a str,
    /// The agent service whose sessions this row's job evaluates — its own, so the series of the
    /// evaluated service carries exactly this row's scores.
    service: &'a str,
    /// The source log group this row holds, and the spans in it.
    log_group: &'a str,
    spans: Vec<String>,
    /// The metrics namespace the job publishes into, which this row's start names.
    namespace: &'a str,
    /// The evaluator the job runs.
    evaluator: &'a str,
    /// The sessions the job's filter names, or none to carry no filter at all.
    filtered_to: &'a [&'a str],
    /// The ground truth the start states, as `(session, the tools it expects in order)`.
    ground_truth: &'a [(&'a str, &'a [&'a str])],
    /// The sessions the job must rate, each with the score its measurement must come to.
    rated: &'a [(&'a str, f64)],
    /// A session in the same group the job was NOT to evaluate, which must have no series at all.
    unevaluated: &'a [&'a str],
}

fn rows() -> Vec<Row<'static>> {
    vec![
        Row {
            case: "the one session a filter names, which met the trajectory stated for it",
            service: "checkout-agent",
            log_group: "/acme/projections/checkout",
            spans: vec![
                span("checkout-agent", "session-alpha", "invoke_agent", None),
                span(
                    "checkout-agent",
                    "session-alpha",
                    "execute_tool",
                    Some("search_catalog"),
                ),
                span(
                    "checkout-agent",
                    "session-alpha",
                    "execute_tool",
                    Some("place_order"),
                ),
                span("checkout-agent", "session-beta", "invoke_agent", None),
            ],
            namespace: "Sim2Real/filtered",
            evaluator: "Builtin.TrajectoryExactOrderMatch",
            filtered_to: &["session-alpha"],
            ground_truth: &[("session-alpha", &["search_catalog", "place_order"])],
            rated: &[("session-alpha", 1.0)],
            unevaluated: &["session-beta"],
        },
        Row {
            case: "a session that took another trajectory than the one stated for it",
            service: "refunds-agent",
            log_group: "/acme/projections/refunds",
            spans: vec![
                span("refunds-agent", "session-gamma", "invoke_agent", None),
                span(
                    "refunds-agent",
                    "session-gamma",
                    "execute_tool",
                    Some("refund_order"),
                ),
            ],
            namespace: "Sim2Real/missed",
            evaluator: "Builtin.TrajectoryExactOrderMatch",
            filtered_to: &["session-gamma"],
            ground_truth: &[("session-gamma", &["search_catalog"])],
            // The tool it called is not the one expected at that position, so nothing expected of
            // it held — and the score of a session that failed is published like any other.
            rated: &[("session-gamma", 0.0)],
            unevaluated: &[],
        },
        Row {
            case: "every session of the group, rated by their own span data",
            service: "support-agent",
            log_group: "/acme/projections/support",
            spans: vec![
                span("support-agent", "session-delta", "invoke_agent", None),
                span("support-agent", "session-epsilon", "invoke_agent", None),
            ],
            namespace: "Sim2Real/unfiltered",
            evaluator: "Builtin.Helpfulness",
            filtered_to: &[],
            ground_truth: &[],
            // No ground truth was stated, so each session is measured by what its own spans
            // record; the rule under test is the projections those scores are readable under, so a
            // row states the sessions rated rather than the value of that measurement.
            rated: &[],
            unevaluated: &[],
        },
    ]
}

/// RULE: every score a job measures is published under each projection a client addresses it by —
/// the whole namespace, the session, the evaluated service, and the service and the job — and
/// carries the score the job's own per-evaluator summary reports.
#[tokio::test]
async fn every_score_is_published_under_each_projection_a_client_reads_it_by() {
    let router = build_router();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        given_source_group(&router, case, row.log_group, &row.spans).await;
        let mut source = json!({
            "serviceNames": [row.service],
            "logGroupNames": [row.log_group],
        });
        if !row.filtered_to.is_empty() {
            source["filterConfig"] = json!({"sessionIds": row.filtered_to});
        }
        let mut start = json!({
            // One name per row: a batch evaluation job is a named resource of the account, so
            // each row's job is started under a name of its own.
            "batchEvaluationName": format!("projections_{index}"),
            "evaluators": [{"evaluatorId": row.evaluator}],
            "dataSourceConfig": {"cloudWatchLogs": source},
            "outputConfig": {"cloudWatchConfig": {
                "logGroupName": "/acme/projections/results",
                "metricsNamespace": row.namespace,
            }},
        });
        if !row.ground_truth.is_empty() {
            let stated: Vec<Value> = row
                .ground_truth
                .iter()
                .map(|(session_id, tool_names)| {
                    json!({
                        "sessionId": session_id,
                        "groundTruth": {"inline": {
                            "expectedTrajectory": {"toolNames": tool_names},
                        }},
                    })
                })
                .collect();
            start["evaluationMetadata"] = json!({"sessionMetadata": stated});
        }
        let (status, started) =
            agentcore(&router, "POST", "/evaluations/batch-evaluate", Some(&start)).await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let job_id = text(&started, "batchEvaluationId").to_string();
        let job_arn = text(&started, "batchEvaluationArn").to_string();

        // The sessions this row's job evaluates, which are the ones it must have rated.
        let sessions: Vec<String> = if row.rated.is_empty() {
            // A row that states no score evaluates every session its spans name.
            let mut named: Vec<String> = Vec::new();
            for session in &row.spans {
                let record: Value = serde_json::from_str(session).expect("a span record");
                let session_id = record["attributes"]["session.id"]
                    .as_str()
                    .expect("a span naming its session")
                    .to_string();
                if !named.contains(&session_id) {
                    named.push(session_id);
                }
            }
            named
        } else {
            row.rated
                .iter()
                .map(|(session, _)| (*session).to_string())
                .collect()
        };
        #[allow(clippy::cast_precision_loss)]
        let evaluated = sessions.len() as f64;
        let settled = once_settled(
            &router,
            case,
            &job_id,
            i64::try_from(sessions.len()).unwrap_or(0),
        )
        .await;
        assert_eq!(
            (
                text(&settled, "status"),
                settled["evaluationResults"]["totalNumberOfSessions"].as_i64(),
                settled["evaluationResults"]["numberOfSessionsCompleted"].as_i64(),
            ),
            (
                "COMPLETED",
                Some(i64::try_from(sessions.len()).unwrap_or(0)),
                Some(i64::try_from(sessions.len()).unwrap_or(0)),
            ),
            "case {case:?}: expected the job to settle with its own sessions counted, got {settled}"
        );
        let summaries = settled["evaluationResults"]["evaluatorSummaries"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            summaries.len(),
            1,
            "case {case:?}: expected one summary per evaluator the job ran, got {settled}"
        );
        assert_eq!(
            (
                text(&summaries[0], "evaluatorId"),
                summaries[0]["totalEvaluated"].as_i64(),
                summaries[0]["totalFailed"].as_i64(),
            ),
            (
                row.evaluator,
                Some(i64::try_from(sessions.len()).unwrap_or(0)),
                Some(0),
            ),
            "case {case:?}: expected the summary of {} over its own sessions, got {settled}",
            row.evaluator
        );
        let average = summaries[0]["statistics"]["averageScore"]
            .as_f64()
            .unwrap_or_else(|| panic!("case {case:?}: expected an average score, got {settled}"));
        if !row.rated.is_empty() {
            let stated: f64 =
                row.rated.iter().map(|(_, score)| score).sum::<f64>() / row.rated.len() as f64;
            assert!(
                (average - stated).abs() < 1e-9,
                "case {case:?}: expected the sessions it rated to average {stated}, got {average}"
            );
        }

        // The score of the whole run, as the job's own summary states it: the mean of the scores
        // times the sessions rated, which is what each projection's Sum must come to.
        let total = average * evaluated;
        let by_the_job = vec![
            json!({"Name": SERVICE_NAME_DIMENSION, "Value": row.service}),
            json!({"Name": EVALUATION_JOB_DIMENSION, "Value": job_arn}),
        ];
        let published = series_once_published(
            &router,
            case,
            row.namespace,
            row.evaluator,
            by_the_job.clone(),
            evaluated,
        )
        .await;
        // (the projection, the dimensions naming it, the samples it must carry, the sum it must
        // carry — `NAN` where the row states no sum of its own)
        let mut projections: Vec<(&str, Vec<Value>, f64, f64)> = vec![
            (
                "the job that measured the scores",
                by_the_job,
                evaluated,
                total,
            ),
            ("the whole namespace", Vec::new(), evaluated, total),
            (
                "the evaluated service",
                vec![json!({"Name": SERVICE_NAME_DIMENSION, "Value": row.service})],
                evaluated,
                total,
            ),
        ];
        for session in &sessions {
            projections.push((
                "one session of the run",
                vec![json!({"Name": SESSION_ID_DIMENSION, "Value": session})],
                1.0,
                f64::NAN,
            ));
        }
        for (projection, dimensions, samples, sum) in projections {
            let (read_samples, read_sum) = series_statistics(
                &router,
                case,
                row.namespace,
                row.evaluator,
                dimensions.clone(),
            )
            .await;
            assert!(
                (read_samples - samples).abs() < 1e-9,
                "case {case:?}: expected {projection} ({dimensions:?}) to carry {samples} \
                 observation(s), got {read_samples} (the job's own series read {published:?})"
            );
            if sum.is_finite() {
                assert!(
                    (read_sum - sum).abs() < 1e-9,
                    "case {case:?}: expected {projection} ({dimensions:?}) to sum to {sum}, the \
                     score the job reports, got {read_sum}"
                );
            }
        }

        // A session the job was not to evaluate has no series at all, under any projection.
        for session in row.unevaluated {
            let (samples, _) = series_statistics(
                &router,
                case,
                row.namespace,
                row.evaluator,
                vec![json!({"Name": SESSION_ID_DIMENSION, "Value": session})],
            )
            .await;
            assert!(
                samples.abs() < f64::EPSILON,
                "case {case:?}: expected no score of {session}, which this job was not to \
                 evaluate, got {samples} observation(s)"
            );
        }
    }
}
