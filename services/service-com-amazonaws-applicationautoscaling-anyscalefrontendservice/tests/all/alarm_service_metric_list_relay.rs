// SPDX-License-Identifier: CC0-1.0

//! A metric list the ALARM SERVICE will not create an alarm over is RELAYED, not served.
//!
//! RULE: a target-tracking policy IS its pair of CloudWatch alarms, so putting one creates them
//! over the very metric the policy's customized specification names; a specification that
//! service refuses is one no policy can be created from, which Application Auto Scaling answers
//! with `FailedResourceAccessException` (HTTP 400) carrying that service's own reason inside the
//! envelope its answer came back in — and stores no policy and mints no alarm.
//!
//! The reasons are the alarm write's own rules
//! (`service-com-amazonaws-cloudwatch-graniteserviceversion20100801`'s `PutMetricAlarm`), and
//! the rows span them rather than the one request an issue cited: a namespace outside the
//! character set a namespace may hold, in both forms a customized specification names a series
//! in; three different ways a query id fails to identify one query of the list; and an
//! expression naming an id the list does not define. Each is read back against the control row,
//! whose list the alarm service accepts and whose policy mints both alarms.

use serde_json::{json, Value};

use super::emulator::{alarm_kinds, error_code, error_message, Emulator};

/// A customized metric is a signal a service scales from only where its capacity can be driven
/// by an arbitrary series; an ECS service is such a resource.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The customer's own series the queries read.
const NAMESPACE: &str = "sim2real/behavioral";

/// The clause a relayed answer closes with, up to the request id that answer carried: the
/// service that answered, the status it answered with and the class it answered under.
///
/// The id itself belongs to the ANSWER and is minted per call, so a row asserts the text around
/// it rather than a value of one run.
fn relayed_clause(code: &str) -> String {
    format!(" (Service: AmazonCloudWatch; Status Code: 400; Error Code: {code}; Request ID: ")
}

/// How every relayed refusal of this family ends, there being no proxy in front of an
/// in-process call.
const CLAUSE_TAIL: &str = "; Proxy: null)";

/// The code the alarm WRITE answers a configuration it will not create an alarm from under.
const ALARM_WRITE_CODE: &str = "ValidationError";

/// The code the metrics query service behind an EXPRESSION answers one it cannot resolve under,
/// which that write relays inside its own answer.
const EXPRESSION_CODE: &str = "ValidationException";

/// One customized metric specification, and the reason the alarm service gives for it.
struct Row {
    case: &'static str,
    /// The policy name the row puts, which the relayed sentence names.
    policy_name: &'static str,
    /// The specification, as the request carries it.
    specification: fn() -> Value,
    /// The reason the alarm service answers with, up to the clause naming its own answer, or
    /// `None` for a specification it accepts.
    reason: Option<&'static str>,
    /// Whether that reason itself carries the clause of the metrics query service's answer,
    /// which the alarm write relays inside its own.
    relays_an_expression_answer: bool,
}

/// One query of a set that names a series.
fn metric_query(id: &str, namespace: &str, return_data: Option<bool>) -> Value {
    let mut query = json!({
        "Id": id,
        "MetricStat": {
            "Metric": {"Namespace": namespace, "MetricName": "Backlog"},
            "Stat": "Sum",
        },
    });
    if let Some(returns) = return_data {
        query["ReturnData"] = json!(returns);
    }
    query
}

/// A specification carrying the query set `queries`.
fn with_queries(queries: Vec<Value>) -> Value {
    json!({"Metrics": queries})
}

/// The catalog.
const ROWS: &[Row] = &[
    Row {
        case: "a query set the alarm service accepts",
        policy_name: "accepted",
        specification: || with_queries(vec![metric_query("m1", NAMESPACE, None)]),
        reason: None,
        relays_an_expression_answer: false,
    },
    Row {
        case: "two queries sharing one id",
        policy_name: "duplicate-ids",
        specification: || {
            with_queries(vec![
                metric_query("m1", NAMESPACE, Some(false)),
                metric_query("m1", NAMESPACE, Some(true)),
            ])
        },
        reason: Some("Invalid metrics list"),
        relays_an_expression_answer: false,
    },
    Row {
        case: "a query id that does not open with a lowercase letter",
        policy_name: "upper-id",
        specification: || with_queries(vec![metric_query("M1", NAMESPACE, None)]),
        reason: Some("Invalid metrics list"),
        relays_an_expression_answer: false,
    },
    Row {
        case: "a query id that opens with a digit",
        policy_name: "numeric-id",
        specification: || with_queries(vec![metric_query("1m", NAMESPACE, None)]),
        reason: Some("Invalid metrics list"),
        relays_an_expression_answer: false,
    },
    Row {
        case: "a query id carrying a character outside the id grammar",
        policy_name: "hyphen-id",
        specification: || with_queries(vec![metric_query("m-1", NAMESPACE, None)]),
        reason: Some("Invalid metrics list"),
        relays_an_expression_answer: false,
    },
    Row {
        case: "an expression naming an id the list does not define",
        policy_name: "undefined-reference",
        specification: || {
            with_queries(vec![
                metric_query("m1", NAMESPACE, Some(false)),
                json!({"Id": "e1", "Expression": "m1 / m2", "ReturnData": true}),
            ])
        },
        reason: Some("Error in expression 'e1': ID 'm2' not found"),
        relays_an_expression_answer: true,
    },
    Row {
        case: "a query whose namespace carries a tab",
        policy_name: "tabbed-namespace",
        specification: || with_queries(vec![metric_query("m1", "sim2real\tbehavioral", None)]),
        reason: Some("Namespace must not contain Non-ASCII characters."),
        relays_an_expression_answer: false,
    },
    Row {
        case: "a query whose namespace carries a character outside ASCII",
        policy_name: "accented-namespace",
        specification: || with_queries(vec![metric_query("m1", "sim2réal/behavioral", None)]),
        reason: Some("Namespace must not contain Non-ASCII characters."),
        relays_an_expression_answer: false,
    },
    Row {
        case: "a NAMED series whose namespace carries a tab, which is the other form",
        policy_name: "tabbed-named-series",
        specification: || {
            json!({
                "Namespace": "sim2real\tbehavioral",
                "MetricName": "Backlog",
                "Statistic": "Sum",
            })
        },
        reason: Some("Namespace must not contain Non-ASCII characters."),
        relays_an_expression_answer: false,
    },
];

#[tokio::test]
async fn a_metric_list_the_alarm_service_refuses_is_relayed_rather_than_served() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::empty();
        let target = emulator.given_target(DIMENSION, 1, 20).await;

        let mut request = target.clone();
        request["PolicyName"] = json!(row.policy_name);
        request["PolicyType"] = json!("TargetTrackingScaling");
        request["TargetTrackingScalingPolicyConfiguration"] = json!({
            "TargetValue": 100.0,
            "CustomizedMetricSpecification": (row.specification)(),
        });
        let (status, body) = emulator.call("PutScalingPolicy", request).await;

        let Some(reason) = row.reason else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {body:?}"
            );
            let alarms = emulator.target_tracking_alarms().await;
            assert_eq!(
                alarm_kinds(&alarms),
                vec!["AlarmHigh".to_string(), "AlarmLow".to_string()],
                "case {case:?}: expected the policy's two alarms, got {alarms:?}"
            );
            continue;
        };

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "FailedResourceAccessException",
            "case {case:?}: expected the alarm creation to be relayed as failed, got {body:?}"
        );
        let message = error_message(&body);
        let opening = format!(
            "Unable to create alarms for scaling policy {} due to reason: {reason}",
            row.policy_name
        );
        assert!(
            message.starts_with(&opening),
            "case {case:?}: expected the refusal to open {opening:?}, got {message:?}"
        );
        // The alarm WRITE's own answer closes the sentence, whatever the reason inside it.
        let write_clause = relayed_clause(ALARM_WRITE_CODE);
        assert!(
            message.contains(&write_clause) && message.ends_with(CLAUSE_TAIL),
            "case {case:?}: expected the sentence to close with {write_clause:?}<id>\
             {CLAUSE_TAIL:?}, got {message:?}"
        );
        // And a reason the metrics query service answered travels with ITS own clause inside
        // that one.
        let expression_clause = relayed_clause(EXPRESSION_CODE);
        assert_eq!(
            message.contains(&expression_clause),
            row.relays_an_expression_answer,
            "case {case:?}: expected the relayed expression answer: {}, got {message:?}",
            row.relays_an_expression_answer
        );
        // Every clause names the identifier of the answer it is about, which is no part of the
        // request — and both clauses of one relayed answer name the SAME identifier, there being
        // one answer behind them.
        let mut identifiers = Vec::new();
        for clause in [&write_clause, &expression_clause] {
            let Some((_, after)) = message.split_once(clause.as_str()) else {
                continue;
            };
            let request_id = after.split(';').next().unwrap_or_default();
            assert!(
                !request_id.is_empty() && !request_id.contains(' '),
                "case {case:?}: expected an identifier after {clause:?}, got {message:?}"
            );
            identifiers.push(request_id);
        }
        assert!(
            identifiers.windows(2).all(|pair| pair[0] == pair[1]),
            "case {case:?}: expected one identifier for the one answer, got {identifiers:?}"
        );

        // A policy the alarm service refused is stored nowhere, and no alarm was minted for it.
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
    }
}
