// SPDX-License-Identifier: CC0-1.0

//! WHICH metrics a refusal of a performance constraint's `Metric` lists.
//!
//! RULE: the value set a refusal of a value outside `AIRecommendationMetric` lists is the set
//! of metrics THAT constraint could have named, not every member the model declares. The
//! gating is the model's own
//! (`smithy_query(query="doc",shape="AIRecommendationConstraint",member="Metric")`: "You can
//! use the last three [request-latency-ms, requests-per-second, cost-per-million-tokens] where
//! numeric performance targets are enabled, and you must set a `Target` on them", and
//! `…,member="Target"`: "A `Target` on `throughput` or `cost` is rejected there", "Numeric
//! targets can't be combined with `AdapterSource` (LoRA adapters) yet", "A job with
//! `ComputeSpec.ClusterConfig` (a HyperPod cluster) doesn't support numeric performance
//! targets yet: there a single constraint on `ttft-ms`, `throughput`, or `cost` keeps its
//! `Target` unapplied, as before, and any other numeric performance target is rejected"), so:
//!
//! * a constraint carrying NO `Target` ranks by its metric and admits `ttft-ms`, `throughput`
//!   and `cost`;
//! * a constraint carrying a `Target`, on a job that HAS a numeric performance target, is one
//!   and admits `ttft-ms`, `request-latency-ms`, `requests-per-second` and
//!   `cost-per-million-tokens`;
//! * on a job that has none — one carrying `AdapterSource`, one benchmarked on a HyperPod
//!   cluster — a constraint admits the ranking metrics whether or not it carries a `Target`.
//!
//! The rows span what the rule generalises over: whether the constraint carries a `Target`,
//! which job-level member leaves the job no numeric performance target, and WHERE in the
//! constraint list the refused value sits — because the admissible set is a property of that
//! one constraint and of the job, and of nothing else about the request.
//!
//! The same set is what the create ENFORCES, which is the INVARIANT
//! [`the_listed_metrics_are_exactly_the_metrics_the_create_accepts`] pins: in each context,
//! every member of the published catalog is accepted exactly when the refusal of an
//! out-of-enum value listed it there — so a client that reads the admissible values out of a
//! refusal and retries with one of them is not refused, and a client that never sees the
//! gating is not let through by it either.
//!
//! The source of the catalogue the sets are drawn from:
//! `smithy_query(query="shape",shape="AIRecommendationMetric")` = [ttft-ms, throughput, cost,
//! request-latency-ms, requests-per-second, cost-per-million-tokens].
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`, `awsJson1_1`)
//! through the same `MultiServiceRouter` the production router assembles.

use serde_json::{json, Value};

use crate::inference_deployment_lifecycle::{error_code, message, Emulator, ACCOUNT};

/// The value every row sends at the refused `Metric`: text no member of the enum carries.
const REFUSED_METRIC: &str = "invalid-metric";

/// The metrics a constraint that ranks the recommendations admits.
const RANKING_METRICS: [&str; 3] = ["ttft-ms", "throughput", "cost"];

/// The metrics a numeric performance target admits.
const TARGET_METRICS: [&str; 4] = [
    "ttft-ms",
    "request-latency-ms",
    "requests-per-second",
    "cost-per-million-tokens",
];

/// A `RoleArn` matching the member's modelled pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/SageMakerRecommendationRole";

/// The AI workload configuration the requests below name. A request refused by the
/// validating walk never resolves it, but one the walk ADMITS does, so the suite seeds it
/// ([`seed_workload_config`]) before driving the accepted half of the rule.
const WORKLOAD_CONFIG: &str = "rec-metric-set-config";

/// Create the workload configuration every job here references.
async fn seed_workload_config(emulator: &Emulator) {
    let (status, body) = emulator
        .call(
            "CreateAIWorkloadConfig",
            &json!({ "AIWorkloadConfigName": WORKLOAD_CONFIG }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case setup: expected CreateAIWorkloadConfig to answer 200, got {status} with {body:?}"
    );
}

/// One LoRA adapter, as `AIAdapterSource` carries them.
fn adapter_source() -> Value {
    json!({
        "ModelPackageArns": [{
            "AdapterId": "adapter-0",
            "ModelPackageArn": format!(
                "arn:aws:sagemaker:us-east-1:{ACCOUNT}:model-package/adapters/0"
            ),
        }],
    })
}

/// The HyperPod cluster a job is benchmarked on, with every member
/// `AIRecommendationClusterConfig` marks required and values matching their modelled patterns
/// (`smithy_query(query="shape",shape="AIRecommendationClusterConfig")`).
fn cluster_config() -> Value {
    json!({
        "ClusterArn": format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:cluster/abc123def456"),
        "Namespace": "recommendation-team",
        "ComputeAllowance": {
            "NodeLimits": [{
                "Selector": { "InstanceType": "ml.g5.xlarge" },
                "MaxNodes": 2,
            }],
        },
    })
}

/// A `CreateAIRecommendationJob` body carrying `constraints`, and an `AdapterSource` when the
/// row asks for one. Every required member is present, so the only thing wrong with the
/// request is the metric one constraint names.
fn create_body(name: &str, constraints: Value, with_adapter_source: bool) -> Value {
    let mut body = json!({
        "AIRecommendationJobName": name,
        "AIWorkloadConfigIdentifier": WORKLOAD_CONFIG,
        "RoleArn": ROLE_ARN,
        "ModelSource": { "S3": { "S3Uri": "s3://bucket/models/llama/" } },
        "OutputConfig": { "S3OutputLocation": "s3://bucket/recommendations/" },
        "PerformanceTarget": { "Constraints": constraints },
    });
    if with_adapter_source {
        body["AdapterSource"] = adapter_source();
    }
    body
}

/// One row: the constraints the request carries, the 1-based position of the refused one and
/// the metrics the refusal has to list.
struct Row {
    case: &'static str,
    constraints: Value,
    with_adapter_source: bool,
    /// The position the clause names, as the validating walk numbers a list's elements.
    position: usize,
    admissible: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one constraint that ranks, carrying no Target",
            constraints: json!([{ "Metric": REFUSED_METRIC }]),
            with_adapter_source: false,
            position: 1,
            admissible: &RANKING_METRICS,
        },
        Row {
            case: "a ranking constraint after one the enum admits",
            constraints: json!([{ "Metric": "ttft-ms" }, { "Metric": REFUSED_METRIC }]),
            with_adapter_source: false,
            position: 2,
            admissible: &RANKING_METRICS,
        },
        Row {
            case: "a constraint carrying a numeric Target",
            constraints: json!([{ "Metric": REFUSED_METRIC, "Stat": "p50", "Target": 300.0 }]),
            with_adapter_source: false,
            position: 1,
            admissible: &TARGET_METRICS,
        },
        Row {
            case: "a constraint carrying a Target, after one that ranks",
            constraints: json!([
                { "Metric": "ttft-ms" },
                { "Metric": REFUSED_METRIC, "Stat": "p90", "Target": 250.0 },
            ]),
            with_adapter_source: false,
            position: 2,
            admissible: &TARGET_METRICS,
        },
        Row {
            case: "a constraint carrying a Target on a job with LoRA adapters",
            constraints: json!([{ "Metric": REFUSED_METRIC, "Stat": "p50", "Target": 300.0 }]),
            with_adapter_source: true,
            position: 1,
            admissible: &RANKING_METRICS,
        },
        Row {
            case: "a constraint that ranks on a job with LoRA adapters",
            constraints: json!([{ "Metric": REFUSED_METRIC }]),
            with_adapter_source: true,
            position: 1,
            admissible: &RANKING_METRICS,
        },
    ]
}

/// The opening of the requirement half of the clause, as the framework words that class.
const VALUE_SET_OPENING: &str = "Member must satisfy enum value set: [";

/// The metrics `stated` lists, in the order it listed them.
fn listed_metrics(case: &str, stated: &str) -> Vec<String> {
    let (_, tail) = stated
        .split_once(VALUE_SET_OPENING)
        .unwrap_or_else(|| panic!("case {case:?}: expected a listed value set, got {stated:?}"));
    tail.trim_end_matches(']')
        .split(", ")
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn a_refused_metric_lists_the_metrics_its_constraint_could_have_named() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let body = create_body(
            &format!("metric-set-{index}"),
            row.constraints,
            row.with_adapter_source,
        );
        let (status, answered) = emulator.call("CreateAIRecommendationJob", &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status}: {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {case:?}: expected a ValidationException, got {answered}"
        );

        let stated = message(&answered);
        let position = row.position;
        let opening = format!(
            "1 validation error detected: Value '{REFUSED_METRIC}' at \
             'performanceTarget.constraints.{position}.member.metric' failed to satisfy \
             constraint: {VALUE_SET_OPENING}"
        );
        assert!(
            stated.starts_with(&opening),
            "case {case:?}: expected the clause to open {opening:?}, got {stated:?}"
        );

        let mut listed = listed_metrics(case, &stated);
        let mut expected: Vec<String> = row.admissible.iter().map(|m| (*m).to_owned()).collect();
        listed.sort();
        expected.sort();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the refusal to list {expected:?}, got {listed:?} in \
             {stated:?}"
        );
    }
}

/// RULE, stated as the WORDING the recorded refusal of a ranking constraint carries: the whole
/// sentence, the three metrics such a constraint admits included, in the order this service
/// lists an enum's values.
#[tokio::test]
async fn a_ranking_constraint_states_the_recorded_sentence() {
    let emulator = Emulator::new();

    let body = create_body(
        "metric-set-wording",
        json!([{ "Metric": "ttft-ms" }, { "Metric": REFUSED_METRIC }]),
        false,
    );
    let (status, answered) = emulator.call("CreateAIRecommendationJob", &body).await;
    assert_eq!(
        status, 400,
        "expected HTTP 400 for a metric outside the enum, got {status}: {answered}"
    );
    assert_eq!(
        message(&answered),
        "1 validation error detected: Value 'invalid-metric' at \
         'performanceTarget.constraints.2.member.metric' failed to satisfy constraint: \
         Member must satisfy enum value set: [ttft-ms, throughput, cost]",
        "expected the sentence a ranking constraint's refusal carries, got {answered}"
    );
}

/// Every member of the published `AIRecommendationMetric` catalog, in the order the model
/// declares them (`smithy_query(query="shape",shape="AIRecommendationMetric")`).
const MODELED_METRICS: [&str; 6] = [
    "ttft-ms",
    "throughput",
    "cost",
    "request-latency-ms",
    "requests-per-second",
    "cost-per-million-tokens",
];

/// One CONTEXT a performance constraint can sit in: what the constraint carries beside its
/// `Metric`, which members the JOB carries, and the metrics the model's gating leaves
/// admissible there.
struct Context {
    case: &'static str,
    /// The constraint's members other than `Metric`, as a JSON object.
    carries: Value,
    /// The job-level members the request adds, as a JSON object.
    job: Value,
    admissible: &'static [&'static str],
}

/// The contexts the gating distinguishes: whether the constraint carries a `Target`, crossed
/// with each job-level member the model documents as leaving the job no numeric performance
/// target (`AdapterSource`, `ComputeSpec.ClusterConfig`) and with a job that carries neither.
///
/// `Stat` follows the member's own doc rather than the row: in a numeric performance target
/// it "may be omitted for `ttft-ms` and `request-latency-ms` … and is omitted for every other
/// metric", while "on a job with `ComputeSpec.ClusterConfig` (a HyperPod cluster) and on a job
/// with `AdapterSource`, it is required whenever `Target` is set"
/// (`smithy_query(query="doc",shape="AIRecommendationConstraint",member="Stat")`), so the rows
/// of a job with no numeric performance target state one beside their `Target` and the
/// numeric-target row states none.
fn contexts() -> Vec<Context> {
    vec![
        Context {
            case: "a constraint that ranks, where numeric performance targets are enabled",
            carries: json!({}),
            job: json!({}),
            admissible: &RANKING_METRICS,
        },
        Context {
            case: "a numeric performance target",
            carries: json!({ "Target": 300.0 }),
            job: json!({}),
            admissible: &TARGET_METRICS,
        },
        Context {
            case: "a constraint that ranks, on a job with LoRA adapters",
            carries: json!({}),
            job: json!({ "AdapterSource": adapter_source() }),
            admissible: &RANKING_METRICS,
        },
        Context {
            case: "a constraint carrying a Target, on a job with LoRA adapters",
            carries: json!({ "Stat": "average", "Target": 2.0 }),
            job: json!({ "AdapterSource": adapter_source() }),
            admissible: &RANKING_METRICS,
        },
        Context {
            case: "a constraint that ranks, on a job benchmarked on a HyperPod cluster",
            carries: json!({}),
            job: json!({ "ComputeSpec": { "ClusterConfig": cluster_config() } }),
            admissible: &RANKING_METRICS,
        },
        Context {
            case: "a constraint carrying a Target, on a job benchmarked on a HyperPod cluster",
            carries: json!({ "Stat": "p90", "Target": 500.0 }),
            job: json!({ "ComputeSpec": { "ClusterConfig": cluster_config() } }),
            admissible: &RANKING_METRICS,
        },
    ]
}

/// The constraint `metric` sits in under `context`.
fn constraint(context: &Context, metric: &str) -> Value {
    let mut constraint = json!({ "Metric": metric });
    merged_into(&mut constraint, &context.carries);
    constraint
}

/// A `CreateAIRecommendationJob` body carrying one constraint on `metric` in `context`.
fn body_in(context: &Context, name: &str, metric: &str) -> Value {
    let mut body = create_body(name, json!([constraint(context, metric)]), false);
    merged_into(&mut body, &context.job);
    body
}

/// Add every member of the JSON object `members` to the JSON object `target`.
fn merged_into(target: &mut Value, members: &Value) {
    let object = target.as_object_mut().expect("the target is a JSON object");
    for (member, value) in members.as_object().expect("the members are a JSON object") {
        object.insert(member.clone(), value.clone());
    }
}

/// RULE, as the INVARIANT between the two halves of the gating: in each context the metrics a
/// refusal of an out-of-enum `Metric` LISTS are exactly the metrics the create ACCEPTS there —
/// an admissible one is stored and reads back, and one the context gates out is refused with
/// the operation's 400 `ValidationException` and stored nowhere.
///
/// The cases span every combination of the facts the gating reads (a `Target` on the
/// constraint, and each job-level member that leaves the job no numeric performance target)
/// crossed with every member of the published `AIRecommendationMetric` catalog, so a metric
/// gated out in one context is driven through the context that admits it too.
#[tokio::test]
async fn the_listed_metrics_are_exactly_the_metrics_the_create_accepts() {
    let emulator = Emulator::new();
    seed_workload_config(&emulator).await;

    for (index, context) in contexts().iter().enumerate() {
        let case = context.case;
        // The set the refusal of a value OUTSIDE the enum lists in this context.
        let refused = body_in(context, &format!("metric-gate-{index}"), REFUSED_METRIC);
        let (status, answered) = emulator.call("CreateAIRecommendationJob", &refused).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a metric outside the enum, got {status}: \
             {answered}"
        );
        let listed = listed_metrics(case, &message(&answered));
        let mut sorted = listed.clone();
        sorted.sort();
        let mut documented: Vec<String> =
            context.admissible.iter().map(|m| (*m).to_owned()).collect();
        documented.sort();
        assert_eq!(
            sorted, documented,
            "case {case:?}: expected the refusal to list the documented set {documented:?}, \
             got {sorted:?}"
        );

        // And that set is the set the create ENFORCES, metric for metric.
        for (position, metric) in MODELED_METRICS.iter().enumerate() {
            let name = format!("metric-gate-{index}-{position}");
            let body = body_in(context, &name, metric);
            let (status, created) = emulator.call("CreateAIRecommendationJob", &body).await;
            if listed.iter().any(|value| value == metric) {
                assert_eq!(
                    status, 200,
                    "case {case:?} metric {metric:?}: expected the create to accept a metric \
                     the refusal listed, got {status} with {created:?}"
                );
                let (status, read) = emulator
                    .call(
                        "DescribeAIRecommendationJob",
                        &json!({ "AIRecommendationJobName": name }),
                    )
                    .await;
                assert_eq!(
                    status, 200,
                    "case {case:?} metric {metric:?}: expected the accepted job to read back, \
                     got {status} with {read:?}"
                );
                assert_eq!(
                    read.get("PerformanceTarget"),
                    body.get("PerformanceTarget"),
                    "case {case:?} metric {metric:?}: expected the stored performance target \
                     to replay what the create sent, got {:?}",
                    read.get("PerformanceTarget")
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?} metric {metric:?}: expected the create to refuse a metric the \
                 refusal did not list, got {status} with {created:?}"
            );
            assert_eq!(
                error_code(&created),
                "ValidationException",
                "case {case:?} metric {metric:?}: expected the operation's bad-request \
                 ValidationException, got {created:?}"
            );
            let (status, read) = emulator
                .call(
                    "DescribeAIRecommendationJob",
                    &json!({ "AIRecommendationJobName": name }),
                )
                .await;
            assert_eq!(
                error_code(&read),
                "ResourceNotFound",
                "case {case:?} metric {metric:?}: expected the refused job to be stored \
                 nowhere, got {status} with {read:?}"
            );
        }
    }
}
