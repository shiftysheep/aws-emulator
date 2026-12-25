// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION the alarms of a metric-math target-tracking policy evaluate their queries at.
//!
//! A `TargetTrackingMetricDataQuery` carries `Id`, `Expression`, `MetricStat`, `Label` and
//! `ReturnData`, and the `TargetTrackingMetricStat` inside it carries `Metric`, `Stat` and
//! `Unit` (smithy_query query="shape" shape="TargetTrackingMetricDataQuery,
//! TargetTrackingMetricStat"): no period is client-supplied anywhere in a query set, so
//! Application Auto Scaling supplies its own target-tracking granularity when it renders the
//! query list into the pair of alarms the policy owns.
//!
//! So EVERY element of the rendered list carries that period — on the `MetricStat` of a query
//! that names a series, and on the query itself for a query that is an expression, since
//! CloudWatch's own `MetricDataQuery` carries a period in its own right and a math query has no
//! `MetricStat` to hold one.
//!
//! The rows span the shapes a query set takes: a lone raw metric with no expression at all, an
//! expression over one metric, an expression over two, a chain of two expressions, and a query
//! set whose raw metric names a unit.

use serde_json::{json, Value};

use super::emulator::{alarm_kinds, Emulator};

/// An ECS service is a resource whose capacity an arbitrary customer series can drive.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The customer's own namespace the raw queries read.
const NAMESPACE: &str = "sim2real/behavioral";

/// The period, in seconds, Application Auto Scaling evaluates a target-tracking policy's
/// queries at.
const QUERY_PERIOD: i64 = 60;

/// One raw-metric query of a set, as the request carries it.
fn metric_query(
    id: &str,
    metric_name: &str,
    unit: Option<&str>,
    return_data: Option<bool>,
) -> Value {
    let mut query = json!({
        "Id": id,
        "Label": format!("the {metric_name} series"),
        "MetricStat": {
            "Metric": {
                "Namespace": NAMESPACE,
                "MetricName": metric_name,
                "Dimensions": [{"Name": "Queue", "Value": "orders"}],
            },
            "Stat": "Sum",
        },
    });
    if let Some(unit) = unit {
        query["MetricStat"]["Unit"] = json!(unit);
    }
    if let Some(returns) = return_data {
        query["ReturnData"] = json!(returns);
    }
    query
}

/// One expression query, which computes over the queries named by id.
fn expression_query(id: &str, expression: &str, return_data: Option<bool>) -> Value {
    let mut query = json!({
        "Id": id,
        "Label": format!("the {expression} signal"),
        "Expression": expression,
    });
    if let Some(returns) = return_data {
        query["ReturnData"] = json!(returns);
    }
    query
}

/// One row of the table: a query-set shape, and the policy that puts it.
struct PeriodRow {
    case: &'static str,
    policy_name: &'static str,
    queries: fn() -> Vec<Value>,
}

/// The shapes a query set takes, from one with no expression at all to one with a chain of
/// them.
const PERIOD_TABLE: &[PeriodRow] = &[
    PeriodRow {
        case: "one raw metric and no expression",
        policy_name: "raw-only",
        queries: || vec![metric_query("m1", "Backlog", None, None)],
    },
    PeriodRow {
        case: "an expression over one raw metric",
        policy_name: "expression-over-one",
        queries: || {
            vec![
                metric_query("m1", "Backlog", None, Some(false)),
                expression_query("e1", "m1 / 2", Some(true)),
            ]
        },
    },
    PeriodRow {
        case: "an expression over two raw metrics",
        policy_name: "expression-over-two",
        queries: || {
            vec![
                metric_query("m1", "Backlog", None, Some(false)),
                metric_query("m2", "Workers", None, Some(false)),
                expression_query("e1", "m1 / m2", Some(true)),
            ]
        },
    },
    PeriodRow {
        case: "a chain of two expressions",
        policy_name: "expression-chain",
        queries: || {
            vec![
                metric_query("m1", "Backlog", None, Some(false)),
                expression_query("e1", "m1 * 2", Some(false)),
                expression_query("e2", "e1 / 3", Some(true)),
            ]
        },
    },
    PeriodRow {
        case: "a raw metric naming its unit, with an expression over it",
        policy_name: "unit-and-expression",
        queries: || {
            vec![
                metric_query("m1", "Latency", Some("Milliseconds"), Some(false)),
                expression_query("e1", "m1 + 1", Some(true)),
            ]
        },
    },
];

#[tokio::test]
async fn every_query_of_a_metric_math_policys_alarms_is_evaluated_at_the_policys_period() {
    for row in PERIOD_TABLE {
        let case = row.case;
        let emulator = Emulator::empty();
        let target = emulator.given_target(DIMENSION, 1, 20).await;
        let queries = (row.queries)();

        let mut request = target.clone();
        request["PolicyName"] = json!(row.policy_name);
        request["PolicyType"] = json!("TargetTrackingScaling");
        request["TargetTrackingScalingPolicyConfiguration"] = json!({
            "TargetValue": 100.0,
            "CustomizedMetricSpecification": {"Metrics": queries.clone()},
        });
        let (status, body) = emulator.call("PutScalingPolicy", request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {body:?}"
        );

        let alarms = emulator.target_tracking_alarms().await;
        assert_eq!(
            alarm_kinds(&alarms),
            vec!["AlarmHigh".to_string(), "AlarmLow".to_string()],
            "case {case:?}: expected a high and a low alarm, got {alarms:?}"
        );

        // Both of the policy's alarms are rendered from the same query list, so both carry the
        // period on every element.
        for alarm in &alarms {
            let reported = alarm["Metrics"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                reported.len(),
                queries.len(),
                "case {case:?}: expected the alarm to watch every query, got {alarm:?}"
            );
            for (query, carried) in queries.iter().zip(reported.iter()) {
                assert_eq!(
                    carried["Id"], query["Id"],
                    "case {case:?}: expected the query ids in order, got {reported:?}"
                );
                if query["MetricStat"].is_object() {
                    assert_eq!(
                        carried["MetricStat"]["Period"].as_i64(),
                        Some(QUERY_PERIOD),
                        "case {case:?}: expected the series of query {} to be read at \
                         {QUERY_PERIOD}s, got {carried:?}",
                        query["Id"]
                    );
                    // The series' resolution lives on the `MetricStat` that names it, so the
                    // query itself states none beside it.
                    assert!(
                        carried["Period"].is_null(),
                        "case {case:?}: expected query {} to carry its period on its MetricStat \
                         alone, got {carried:?}",
                        query["Id"]
                    );
                } else {
                    assert_eq!(
                        carried["Period"].as_i64(),
                        Some(QUERY_PERIOD),
                        "case {case:?}: expected expression query {} to be evaluated at \
                         {QUERY_PERIOD}s, got {carried:?}",
                        query["Id"]
                    );
                    assert!(
                        carried["MetricStat"].is_null(),
                        "case {case:?}: expected expression query {} to name no series, got \
                         {carried:?}",
                        query["Id"]
                    );
                }
            }
        }
    }
}
