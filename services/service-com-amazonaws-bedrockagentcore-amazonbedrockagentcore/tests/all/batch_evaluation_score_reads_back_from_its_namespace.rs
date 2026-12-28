// SPDX-License-Identifier: CC0-1.0

//! WHICH metrics namespace a batch evaluation's scores reach: the one its output configuration
//! resolved to, and no other.
//!
//! The rule under test: **a batch evaluation publishes each score it measures into the metrics
//! namespace its `outputConfig` resolved to — the namespace the request named, or
//! `Bedrock-AgentCore/Evaluations` when it named none — and into NO other namespace, including
//! the namespace a start of the same job was REFUSED for naming under the prefix AWS keeps for
//! its own services.** A namespace is the whole address space a client reads an evaluation score
//! at: a score that also appeared in a namespace the configuration did not resolve to would be
//! counted twice by a reader of that namespace, and one that appeared in the namespace a refused
//! start named would make a refusal indistinguishable from an acceptance.
//!
//! What this suite does NOT re-assert, because sibling suites of this crate already do: that a
//! started job settles and counts its sessions (`batch_evaluation_results_reach_their_log_group`),
//! the projections one score is published under and the summaries it is folded into
//! (`batch_evaluation_score_series_projections`, `batch_evaluation_evaluator_summaries`), and the
//! sentence a start over a reserved namespace is refused with, with no job left behind
//! (`batch_evaluation_start_limits`). What is left to it is the NEGATIVE half of where a score
//! goes, which none of them states: the namespaces that must stay EMPTY. It reads them through
//! `GetMetricData`, the metric-stat read a dashboard or an alarm addresses a score by, which
//! selects a series by namespace, measure and dimensions exactly.
//!
//! The rows differ along which namespace the job's configuration resolves to: one the request
//! named, and the one the service chooses for a request that names none.
//!
//! The emulator, the two CloudWatch wires, the span fixture and the settling poll are the
//! batch-evaluation harness of `batch_evaluation_score_series_projections`, imported rather than
//! restated.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::batch_evaluation_score_series_projections::{
    agentcore, build_router, cloudwatch, given_source_group, now_secs, once_settled, span, text,
};

/// The dimensions a published evaluation score is addressed by, spelled as a client naming the
/// evaluated agent and the job that measured it names them.
const SERVICE_NAME_DIMENSION: &str = "service.name";
const EVALUATION_JOB_DIMENSION: &str = "evaluationJobId";

/// The namespace this service publishes a job's scores into when the request names none: "if you
/// omit this value, the service publishes metrics to `Bedrock-AgentCore/Evaluations`" (source:
/// smithy_query query="shape" shape="CloudWatchOutputConfig", member `metricsNamespace`), stated
/// here as a client derives it rather than read off the service.
const DEFAULT_METRICS_NAMESPACE: &str = "Bedrock-AgentCore/Evaluations";

/// A namespace under the prefix AWS keeps for its own services — "this value can't begin with
/// `AWS/`" (same member) — which a start is refused for naming and which must therefore never
/// carry a score.
const RESERVED_NAMESPACE: &str = "AWS/Bedrock-AgentCore";

/// How long a clock-owed move is waited for before a row gives up, and how often it looks again.
/// Generous on purpose: the deadline is here so a failure is a failure rather than a hang.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);

/// The agent whose session these jobs evaluate, the session itself, and the evaluator that rates
/// it.
const AGENT: &str = "checkout-agent";
const SESSION: &str = "session-namespace";
const EVALUATOR: &str = "Builtin.TrajectoryExactOrderMatch";

/// The log group the agent's spans are read from, and the one the results are written to.
const SOURCE_GROUP: &str = "/acme/agents/namespace-source";
const RESULTS_GROUP: &str = "/acme/agents/namespace-results";

/// The series of ONE job, as a reader of a published score addresses it: the evaluated agent and
/// the job that measured it.
fn of_the_job(job_arn: &str) -> Value {
    json!([
        {"Name": SERVICE_NAME_DIMENSION, "Value": AGENT},
        {"Name": EVALUATION_JOB_DIMENSION, "Value": job_arn},
    ])
}

/// What a metric-stat query over `namespace` answers for the series carrying exactly
/// `dimensions`: the values of `stat` for the evaluator's measure over a window the whole suite
/// falls in.
async fn metric_values(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    dimensions: &Value,
    stat: &str,
) -> Vec<f64> {
    let now = now_secs();
    let (status, payload) = cloudwatch(
        router,
        "GetMetricData",
        &json!({
            // An hour back and a minute on, so a datapoint published by now is inside the read
            // whatever minute it was published in.
            "StartTime": now - 3_600.0,
            "EndTime": now + 60.0,
            "MetricDataQueries": [{
                "Id": "score",
                "MetricStat": {
                    "Metric": {
                        "Namespace": namespace,
                        "MetricName": EVALUATOR,
                        "Dimensions": dimensions,
                    },
                    "Period": 60,
                    "Stat": stat,
                },
            }],
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from CloudWatch GetMetricData, got {status} with {payload}"
    );
    payload["MetricDataResults"]
        .as_array()
        .and_then(|results| results.first())
        .and_then(|result| result["Values"].as_array())
        .map(|values| values.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// The same read, looked at again until the series carries a value or the deadline passes: the
/// run that publishes it is the clock's, so the condition is polled for rather than slept on.
async fn metric_values_once_published(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    dimensions: &Value,
    stat: &str,
) -> Vec<f64> {
    let giving_up_at = Instant::now() + DEADLINE;
    loop {
        let found = metric_values(router, case, namespace, dimensions, stat).await;
        if !found.is_empty() || Instant::now() >= giving_up_at {
            return found;
        }
        ::tokio::time::sleep(POLL).await;
    }
}

/// The start one of these jobs is made with: the one session the source group holds, rated
/// against the trajectory the ground truth states for it, with `metrics_namespace` naming where
/// its scores go — or nothing naming it, so the service chooses.
fn start_request(name: &str, metrics_namespace: Option<&str>) -> Value {
    let mut cloud_watch_config = json!({"logGroupName": RESULTS_GROUP});
    if let Some(namespace) = metrics_namespace {
        cloud_watch_config["metricsNamespace"] = json!(namespace);
    }
    json!({
        "batchEvaluationName": name,
        "evaluators": [{"evaluatorId": EVALUATOR}],
        "dataSourceConfig": {"cloudWatchLogs": {
            "serviceNames": [AGENT],
            "logGroupNames": [SOURCE_GROUP],
            "filterConfig": {"sessionIds": [SESSION]},
        }},
        "evaluationMetadata": {"sessionMetadata": [{
            "sessionId": SESSION,
            "groundTruth": {"inline": {"expectedTrajectory": {"toolNames": ["order_lookup"]}}},
        }]},
        "outputConfig": {"cloudWatchConfig": cloud_watch_config},
    })
}

/// RULE: a job's scores reach the metrics namespace its output configuration RESOLVED to and no
/// other namespace — neither the one the service would have chosen had the request named none,
/// nor the one a start was refused for naming under the reserved prefix.
///
/// The rows differ along which namespace the configuration resolves to: one the request named,
/// and the one this service chooses for a request that names none.
#[tokio::test]
async fn a_jobs_scores_reach_the_namespace_it_resolved_to_and_no_other() {
    let router = build_router();
    let case = "the agent's session";
    given_source_group(
        &router,
        case,
        SOURCE_GROUP,
        &[
            span(AGENT, SESSION, "invoke_agent", None),
            span(AGENT, SESSION, "execute_tool", Some("order_lookup")),
        ],
    )
    .await;

    // The reserved namespace below is one a start of this very job NAMED and was refused for, so
    // the namespace the rows require to stay empty is a namespace a caller really asked for.
    let (status, refused) = agentcore(
        &router,
        "POST",
        "/evaluations/batch-evaluate",
        Some(&start_request("namespace_refused", Some(RESERVED_NAMESPACE))),
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 for a start naming the reserved metrics-namespace prefix, \
         got {status} with {refused}"
    );
    assert_eq!(
        text(&refused, "__type"),
        "ValidationException",
        "case {case:?}: expected a ValidationException, got {refused}"
    );
    let caller_namespace = "acme/evaluation-scores";

    // (case, the namespace the request names, the namespace its scores must reach, and the
    // namespaces that must stay empty of them)
    let rows: [(&str, Option<&str>, &str, [&str; 2]); 2] = [
        (
            "the namespace the request named",
            Some(caller_namespace),
            caller_namespace,
            [DEFAULT_METRICS_NAMESPACE, RESERVED_NAMESPACE],
        ),
        (
            "the namespace the service chose for a request that named none",
            None,
            DEFAULT_METRICS_NAMESPACE,
            [caller_namespace, RESERVED_NAMESPACE],
        ),
    ];
    for (index, (case, requested, published_into, empty)) in rows.iter().enumerate() {
        let (status, started) = agentcore(
            &router,
            "POST",
            "/evaluations/batch-evaluate",
            Some(&start_request(
                &format!("namespace_row_{index}"),
                *requested,
            )),
        )
        .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected 202 from StartBatchEvaluation, got {status} with {started}"
        );
        let id = text(&started, "batchEvaluationId").to_string();
        let arn = text(&started, "batchEvaluationArn").to_string();
        let settled = once_settled(&router, case, &id, 1).await;
        assert_eq!(
            text(&settled, "status"),
            "COMPLETED",
            "case {case:?}: expected the job to settle as COMPLETED, got {settled}"
        );

        // The namespace its configuration resolved to carries the score the job reported.
        let of_this_job = of_the_job(&arn);
        let samples = metric_values_once_published(
            &router,
            case,
            published_into,
            &of_this_job,
            "SampleCount",
        )
        .await;
        assert_eq!(
            samples.iter().sum::<f64>(),
            1.0,
            "case {case:?}: expected {published_into} to carry one observation for the session \
             this job rated, got {samples:?}"
        );
        let total =
            metric_values_once_published(&router, case, published_into, &of_this_job, "Sum").await;
        let reported = total.iter().sum::<f64>();
        let summarised = settled["evaluationResults"]["evaluatorSummaries"][0]["statistics"]
            ["averageScore"]
            .as_f64();
        assert!(
            summarised.is_some_and(|average| (reported - average).abs() < 1e-9),
            "case {case:?}: expected {published_into} to carry the very score the job reported \
             ({summarised:?}), got {total:?}"
        );

        // And no other namespace carries this job's series at all.
        for namespace in empty {
            let leaked = metric_values(&router, case, namespace, &of_this_job, "SampleCount").await;
            assert!(
                leaked.is_empty(),
                "case {case:?}: expected {namespace} to carry no score of this job, got {leaked:?}"
            );
        }
    }
}
