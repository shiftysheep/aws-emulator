// SPDX-License-Identifier: CC0-1.0

//! The dimension list a described scaling policy reports for its customized metric.
//!
//! RULE: a described target-tracking policy reports its customized metric specification's
//! `Dimensions` as the list it IS — the empty list for a policy that names no dimension, the
//! dimensions themselves for one that does — rather than leaving the member out.
//! `CustomizedMetricSpecification$Dimensions` is a plain list of `MetricDimension` with no
//! sparseness and no default
//! (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#CustomizedMetricSpecification")`),
//! so a client that reads it unconditionally, or round-trips a described configuration straight
//! back into a put, is handed a collection either way.
//!
//! The rows differ along what the rule generalises over: how many dimensions the specification
//! names (none, one, several), the FORM the specification takes (one named series, or a
//! metric-math query set, which names its series inside the queries), and a policy whose metric
//! is a predefined one, which carries no customized specification to report at all.

use serde_json::{json, Value};

use super::emulator::Emulator;

/// A customized metric is a signal a service scales from only where its capacity can be driven
/// by an arbitrary series; an ECS service is such a resource.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The customer's own namespace the rows' series live in.
const NAMESPACE: &str = "sim2real/behavioral";

/// One policy configuration, and the dimension list describing it reports.
struct Row {
    case: &'static str,
    policy_name: &'static str,
    /// The `TargetTrackingScalingPolicyConfiguration` the row puts.
    configuration: fn() -> Value,
    /// The `Dimensions` the described customized specification carries, or `None` for a policy
    /// that reports no customized specification at all.
    reported: fn() -> Option<Value>,
}

/// A customized specification naming one series, with `dimensions` where the row names them.
fn named_series(dimensions: Option<Value>) -> Value {
    let mut customized = json!({
        "Namespace": NAMESPACE,
        "MetricName": "Backlog",
        "Statistic": "Average",
    });
    if let Some(dimensions) = dimensions {
        customized["Dimensions"] = dimensions;
    }
    json!({"TargetValue": 100.0, "CustomizedMetricSpecification": customized})
}

const ROWS: &[Row] = &[
    Row {
        case: "a named series with no dimensions at all",
        policy_name: "no-dimensions",
        configuration: || named_series(None),
        reported: || Some(json!([])),
    },
    Row {
        case: "a named series whose dimension list is explicitly empty",
        policy_name: "empty-dimensions",
        configuration: || named_series(Some(json!([]))),
        reported: || Some(json!([])),
    },
    Row {
        case: "a named series dimensioned by one dimension",
        policy_name: "one-dimension",
        configuration: || named_series(Some(json!([{"Name": "Queue", "Value": "orders"}]))),
        reported: || Some(json!([{"Name": "Queue", "Value": "orders"}])),
    },
    Row {
        case: "a named series dimensioned by several",
        policy_name: "two-dimensions",
        configuration: || {
            named_series(Some(json!([
                {"Name": "Queue", "Value": "orders"},
                {"Name": "Stage", "Value": "prod"},
            ])))
        },
        reported: || {
            Some(json!([
                {"Name": "Queue", "Value": "orders"},
                {"Name": "Stage", "Value": "prod"},
            ]))
        },
    },
    Row {
        case: "a specification given as a metric-math query set",
        policy_name: "query-set",
        configuration: || {
            json!({
                "TargetValue": 100.0,
                "CustomizedMetricSpecification": {
                    "Metrics": [{
                        "Id": "m1",
                        "MetricStat": {
                            "Metric": {
                                "Namespace": NAMESPACE,
                                "MetricName": "Backlog",
                                "Dimensions": [{"Name": "Queue", "Value": "orders"}],
                            },
                            "Stat": "Sum",
                        },
                    }],
                },
            })
        },
        reported: || Some(json!([])),
    },
    Row {
        case: "a predefined metric, which carries no customized specification",
        policy_name: "predefined",
        configuration: || {
            json!({
                "TargetValue": 60.0,
                "PredefinedMetricSpecification": {
                    "PredefinedMetricType": "ECSServiceAverageCPUUtilization",
                },
            })
        },
        reported: || None,
    },
];

#[tokio::test]
async fn a_described_customized_metric_reports_the_dimension_list_it_has() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::empty();
        let target = emulator.given_target(DIMENSION, 1, 20).await;

        let mut request = target.clone();
        request["PolicyName"] = json!(row.policy_name);
        request["PolicyType"] = json!("TargetTrackingScaling");
        request["TargetTrackingScalingPolicyConfiguration"] = (row.configuration)();
        let (status, body) = emulator.call("PutScalingPolicy", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {body:?}"
        );

        let (status, listed) = emulator
            .call("DescribeScalingPolicies", target.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeScalingPolicies to answer 200, got {listed:?}"
        );
        let policies = listed["ScalingPolicies"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let stored = policies
            .iter()
            .find(|policy| policy["PolicyName"] == json!(row.policy_name))
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected the policy to be reported: {listed:?}")
            });
        let customized = &stored["TargetTrackingScalingPolicyConfiguration"]
            ["CustomizedMetricSpecification"];

        let Some(expected) = (row.reported)() else {
            assert!(
                customized.is_null(),
                "case {case:?}: expected no customized specification to be reported, got \
                 {customized:?}"
            );
            continue;
        };
        let actual = &customized["Dimensions"];
        assert_eq!(
            *actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}
