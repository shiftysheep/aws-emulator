// SPDX-License-Identifier: CC0-1.0

//! A value outside the `@pattern` its member declares is refused as INVALID INPUT wherever that
//! member sits — including inside the structures a policy's metric specifications nest.
//!
//! RULE: every member of an operation's input is held to the expression the model declares for
//! it, whatever structure of the body carries it, and a value outside it is refused with
//! `ValidationException` and the counted constraint clause naming the position the validating
//! walk reports — never stored, and never carried into the alarms a policy mints.
//!
//! The metric a target-tracking policy tracks is described several levels inside
//! `PutScalingPolicy`'s input: a customized metric specification names a namespace and a metric
//! name, or a metric-math QUERY SET whose queries carry an id, an expression, a label and a
//! series named through a statistic; a predictive policy nests the same query shapes one level
//! deeper again. Every one of those members targets a shape declaring the character class
//! `^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$`
//! (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#TargetTrackingMetric")`),
//! which admits no control character but tab, carriage return and line feed.
//!
//! The table spans the class rather than the one request an issue cited: five member paths at
//! four different nesting depths, a position inside a list and a position inside a list inside a
//! list, both policy types that carry a query set, and two different control characters. Each
//! row also states what the SAME request answers with a legal value, so what it pins is the
//! expression and not a request nothing accepts.

use serde_json::{json, Value};

use super::emulator::{error_code, error_message, Emulator};

/// A customized metric is a signal a service scales from only where its capacity can be driven
/// by an arbitrary series; an ECS service is such a resource.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The expression the model declares on every member below, as the model declares it.
///
/// A raw string: the `\uXXXX` escapes are part of the expression's own text, which is what a
/// clause quotes.
const XML_STRING_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// A value carrying a C0 control character the class admits none of.
const C0_CONTROLLED: &str = "scale\u{1}out";

/// A value carrying a vertical tab, the other C0 character these rows use: the three whitespace
/// characters the class DOES admit do not include it.
const VERTICAL_TABBED: &str = "scale\u{b}out";

/// One request carrying a value outside the expression a member nested in a policy configuration
/// declares.
struct Row {
    case: &'static str,
    /// The member path a constraint clause names, as the validating walk spells one.
    path: &'static str,
    /// The value that breaks the expression.
    value: &'static str,
    /// The policy configuration carrying it, built with that value written in.
    configuration: fn(&str) -> Value,
    /// The same configuration with a value the expression admits.
    admitted: fn() -> Value,
}

/// A target-tracking configuration whose query set names the STATISTIC its series is folded by.
fn stated_statistic(stat: &str) -> Value {
    json!({
        "PolicyType": "TargetTrackingScaling",
        "TargetTrackingScalingPolicyConfiguration": {
            "TargetValue": 100.0,
            "CustomizedMetricSpecification": {
                "Metrics": [{
                    "Id": "m1",
                    "MetricStat": {
                        "Metric": {"Namespace": "sim2real/behavioral", "MetricName": "Backlog"},
                        "Stat": stat,
                    },
                }],
            },
        },
    })
}

/// A target-tracking configuration whose customized specification is a QUERY SET of two queries:
/// one raw metric and one expression over it.
fn query_set(id: &str, namespace: &str, metric_name: &str, expression: &str) -> Value {
    json!({
        "PolicyType": "TargetTrackingScaling",
        "TargetTrackingScalingPolicyConfiguration": {
            "TargetValue": 100.0,
            "CustomizedMetricSpecification": {
                "Metrics": [
                    {
                        "Id": id,
                        "ReturnData": false,
                        "MetricStat": {
                            "Metric": {
                                "Namespace": namespace,
                                "MetricName": metric_name,
                                "Dimensions": [{"Name": "Queue", "Value": "orders"}],
                            },
                            "Stat": "Sum",
                        },
                    },
                    {"Id": "e1", "Expression": expression, "ReturnData": true},
                ],
            },
        },
    })
}

/// A target-tracking configuration whose query set names a DIMENSION of its series.
fn dimensioned_query_set(dimension_name: &str) -> Value {
    json!({
        "PolicyType": "TargetTrackingScaling",
        "TargetTrackingScalingPolicyConfiguration": {
            "TargetValue": 100.0,
            "CustomizedMetricSpecification": {
                "Metrics": [{
                    "Id": "m1",
                    "MetricStat": {
                        "Metric": {
                            "Namespace": "sim2real/behavioral",
                            "MetricName": "Backlog",
                            "Dimensions": [{"Name": dimension_name, "Value": "orders"}],
                        },
                        "Stat": "Sum",
                    },
                }],
            },
        },
    })
}

/// A predictive configuration whose customized SCALING specification is a query set.
fn predictive_query_set(id: &str, namespace: &str) -> Value {
    json!({
        "PolicyType": "PredictiveScaling",
        "PredictiveScalingPolicyConfiguration": {
            "MetricSpecifications": [{
                "TargetValue": 60.0,
                "CustomizedScalingMetricSpecification": {
                    "MetricDataQueries": [{
                        "Id": id,
                        "MetricStat": {
                            "Metric": {"Namespace": namespace, "MetricName": "Utilisation"},
                            "Stat": "Average",
                        },
                    }],
                },
            }],
        },
    })
}

/// The catalog: one row per nested member path, at every depth a policy's metric description
/// reaches.
const ROWS: &[Row] = &[
    Row {
        case: "the statistic the query folds its series by",
        path: "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.1.member.metricStat.stat",
        value: C0_CONTROLLED,
        configuration: stated_statistic,
        admitted: || stated_statistic("Sum"),
    },
    Row {
        case: "the namespace a query of a query set names its series in",
        path: "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.1.member.metricStat.metric.namespace",
        value: C0_CONTROLLED,
        configuration: |value| query_set("m1", value, "Backlog", "m1 / 2"),
        admitted: || query_set("m1", "sim2real/behavioral", "Backlog", "m1 / 2"),
    },
    Row {
        case: "the metric name that query names",
        path: "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.1.member.metricStat.metric.metricName",
        value: VERTICAL_TABBED,
        configuration: |value| query_set("m1", "sim2real/behavioral", value, "m1 / 2"),
        admitted: || query_set("m1", "sim2real/behavioral", "Backlog", "m1 / 2"),
    },
    Row {
        case: "the id a query of the set is referred to by",
        path: "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.1.member.id",
        value: C0_CONTROLLED,
        configuration: |value| query_set(value, "sim2real/behavioral", "Backlog", "m1 / 2"),
        admitted: || query_set("m1", "sim2real/behavioral", "Backlog", "m1 / 2"),
    },
    Row {
        case: "the expression the second query of the set computes",
        path: "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.2.member.expression",
        value: VERTICAL_TABBED,
        configuration: |value| query_set("m1", "sim2real/behavioral", "Backlog", value),
        admitted: || query_set("m1", "sim2real/behavioral", "Backlog", "m1 / 2"),
    },
    Row {
        case: "the name of a dimension of that query's series, a list inside a list",
        path: "targetTrackingScalingPolicyConfiguration.customizedMetricSpecification.metrics.1.member.metricStat.metric.dimensions.1.member.name",
        value: C0_CONTROLLED,
        configuration: dimensioned_query_set,
        admitted: || dimensioned_query_set("Queue"),
    },
    Row {
        case: "the id of a query of a PREDICTIVE policy's customized scaling specification",
        path: "predictiveScalingPolicyConfiguration.metricSpecifications.1.member.customizedScalingMetricSpecification.metricDataQueries.1.member.id",
        value: C0_CONTROLLED,
        configuration: |value| predictive_query_set(value, "sim2real/behavioral"),
        admitted: || predictive_query_set("m1", "sim2real/behavioral"),
    },
    Row {
        case: "the namespace that predictive query names its series in",
        path: "predictiveScalingPolicyConfiguration.metricSpecifications.1.member.customizedScalingMetricSpecification.metricDataQueries.1.member.metricStat.metric.namespace",
        value: VERTICAL_TABBED,
        configuration: |value| predictive_query_set("m1", value),
        admitted: || predictive_query_set("m1", "sim2real/behavioral"),
    },
];

/// The whole message a row's refusal carries.
///
/// The clause states NO value: every row's value carries a control character, which the request
/// validator in front of this service has no sentence form for, so the clause names the member
/// and the requirement alone. The requirement quotes the expression as the service publishes
/// it — the body inside the `^`/`$` pair the model wraps it in — computed from the declared text
/// rather than spelled out again.
fn expected_message(path: &str) -> String {
    let published = &XML_STRING_PATTERN[1..XML_STRING_PATTERN.len() - 1];
    format!(
        "1 validation error detected: Value at '{path}' failed to satisfy constraint: Member must \
         satisfy regular expression pattern: {published}"
    )
}

/// The request a row puts: the registered target's identity, the policy's name, and the
/// configuration under test.
fn request(target: &Value, policy_name: &str, configuration: &Value) -> Value {
    let mut request = target.clone();
    request["PolicyName"] = json!(policy_name);
    for (member, value) in configuration.as_object().into_iter().flatten() {
        request[member] = value.clone();
    }
    request
}

#[tokio::test]
async fn a_nested_metric_member_is_held_to_the_expression_its_own_shape_declares() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::empty();
        let target = emulator.given_target(DIMENSION, 1, 20).await;

        let refused = (row.configuration)(row.value);
        let (status, body) = emulator
            .call("PutScalingPolicy", request(&target, "tracker", &refused))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the request to be refused as invalid input, got {body:?}"
        );
        let expected = expected_message(row.path);
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // Nothing of a refused request is stored, and the alarms a target-tracking policy IS
        // are never minted for one.
        let (status, listed) = emulator
            .call("DescribeScalingPolicies", target.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeScalingPolicies to answer 200, got {listed:?}"
        );
        assert_eq!(
            listed["ScalingPolicies"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected a refused policy to be stored nowhere, got {listed:?}"
        );
        assert!(
            emulator.target_tracking_alarms().await.is_empty(),
            "case {case:?}: expected a refused policy to mint no alarm"
        );

        // And the SAME request with a value the expression admits is served, so what the row
        // pins is the expression rather than a request nothing accepts.
        let admitted = (row.admitted)();
        let (status, body) = emulator
            .call("PutScalingPolicy", request(&target, "tracker", &admitted))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the admitted value to be served, got {status} {body:?}"
        );
    }
}
