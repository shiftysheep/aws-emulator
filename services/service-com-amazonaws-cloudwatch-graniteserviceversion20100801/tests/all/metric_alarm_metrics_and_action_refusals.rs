// SPDX-License-Identifier: CC0-1.0

//! What `PutMetricAlarm` refuses about the `Metrics` ARRAY and the ACTIONS of one request.
//!
//! Two rules, each asserted over a table whose rows differ along what the rule generalises over
//! rather than along a name:
//!
//! 1. **A `Metrics` array has to be an array an alarm could be evaluated from**: it carries at
//!    least one query; each query states the series it answers in exactly one of its two members
//!    ("Within one MetricDataQuery object, you must specify either Expression or MetricStat but
//!    not both.", `MetricDataQuery$MetricStat`); a retrieval names a statistic CloudWatch computes
//!    and a cadence alarms are scheduled at ("Valid values are 10, 20, 30, and any multiple of
//!    60.", `PutMetricAlarmInput$Period`); the expression the alarm WATCHES returns one series
//!    ("Any expression used in a PutMetricAlarm operation must return a single time series.",
//!    `MetricDataQuery`); and the array carries no more queries of either kind than an alarm
//!    holds.
//! 2. **An action has to be one CloudWatch could carry out**: it is "specified as an Amazon
//!    Resource Name (ARN)" of one of the services the member's own documentation lists
//!    (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmActions")`), an EC2
//!    instance action needs a metric that names an instance — and no alarm whose value is
//!    computed by metric math has one — and a scaling policy needs a threshold VALUE to select
//!    its adjustment by, which an alarm compared against an anomaly detection band has none of
//!    ("Alarms based on anomaly detection models cannot have Auto Scaling actions.",
//!    `PutMetricAlarm`).
//!
//! Every refusal is asserted to store nothing, and every accepted row to leave the alarm
//! readable, so each rule is shown to be about the request rather than about the write.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, call, described_alarm, error_code, error_message, merged, metric_alarm_request,
    AlarmKind, DEFAULT_REGION,
};

/// The error class a refused configuration carries in the body of its answer: the
/// request-validation class, whose legacy query code is `ValidationError`.
const VALIDATION: &str = "ValidationException";

/// The namespace and metric every retrieval below reads.
const NAMESPACE: &str = "Custom/Queries";
const METRIC: &str = "Latency";

/// The account every ARN below names.
const ACCOUNT: &str = "000000000000";

/// One retrieving query: `id`, whether it returns data, its statistic and its period.
fn retrieval(id: &str, returns: bool, stat: &str, period: i64) -> Value {
    json!({
        "Id": id,
        "ReturnData": returns,
        "MetricStat": {
            "Metric": {"Namespace": NAMESPACE, "MetricName": METRIC},
            "Period": period,
            "Stat": stat,
        },
    })
}

/// One expression query.
fn expression(id: &str, text: &str, returns: bool) -> Value {
    json!({"Id": id, "Expression": text, "ReturnData": returns})
}

/// A query-array alarm request for `name`, with `patch` merged over it.
fn math_alarm(name: &str, queries: Value, patch: &Value) -> Value {
    merged(
        json!({
            "AlarmName": name,
            "EvaluationPeriods": 1,
            "Threshold": 10.0,
            "ComparisonOperator": "GreaterThanThreshold",
            "Metrics": queries,
        }),
        patch,
    )
}

/// Drive one row: `request` is expected to be refused with `refusal` and store nothing, or — for
/// `None` — to be accepted and leave the alarm readable.
async fn assert_row(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    request: &Value,
    refusal: Option<&str>,
) {
    let (status, body) = call(router, "PutMetricAlarm", request).await;
    let stored = described_alarm(router, AlarmKind::Metric, name).await;
    let Some(expected) = refusal else {
        assert_eq!(
            status, 200,
            "case {case:?}: expected the alarm to be created, got {status} with {body}"
        );
        assert!(
            stored.is_some(),
            "case {case:?}: an accepted write must leave the alarm readable, got {stored:?}"
        );
        return;
    };
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, VALIDATION),
        "case {case:?}: expected HTTP 400 {VALIDATION}, got {status} with {body}"
    );
    let message = error_message(&body);
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    assert_eq!(
        stored, None,
        "case {case:?}: a refused write must store no alarm, got {stored:?}"
    );
}

#[tokio::test]
async fn a_metrics_array_is_one_an_alarm_could_be_evaluated_from() {
    let router = build_router();

    // (case, the array, the refusal — `None` for a row the service creates the alarm for)
    let mut rows: Vec<(String, Value, Option<String>)> = vec![
        (
            "one query stating both of its series members".to_string(),
            json!([merged(
                retrieval("m1", true, "Average", 60),
                &json!({"Expression": "SUM(METRICS())"}),
            )]),
            Some(
                "The parameters MetricDataQuery Expression and MetricStat are mutually exclusive \
                 and you have specified both."
                    .to_string(),
            ),
        ),
        (
            "a retrieval naming no statistic of the service".to_string(),
            json!([retrieval("m1", true, "Avg", 60)]),
            Some("Invalid metrics list".to_string()),
        ),
        (
            "a retrieval naming a statistic in the wrong case".to_string(),
            json!([retrieval("m1", true, "average", 60)]),
            Some("Invalid metrics list".to_string()),
        ),
        (
            "no query at all".to_string(),
            json!([]),
            Some("Metrics list must contain at least one metric or expression".to_string()),
        ),
        (
            "an expression the alarm watches that returns many series".to_string(),
            json!([
                retrieval("m1", false, "Average", 60),
                expression("e1", "METRICS()", true),
            ]),
            Some(
                "Metrics expression that return multi time series are only allowed for \
                 MetricsInsights expression with an ORDER BY clause"
                    .to_string(),
            ),
        ),
        (
            "an expression the alarm watches that folds those series to one".to_string(),
            json!([
                retrieval("m1", false, "Average", 60),
                expression("e1", "SUM(METRICS())", true),
            ]),
            None,
        ),
    ];

    // The cadence an alarm is scheduled at: each sub-minute value the member publishes, a
    // multiple of a minute, and two values no schedule repeats at.
    for period in [10, 20, 30, 60, 300, 45, 90] {
        let admitted = [10, 20, 30].contains(&period) || period % 60 == 0;
        rows.push((
            format!("a retrieval read at a period of {period} seconds"),
            json!([retrieval("m1", true, "Average", period)]),
            (!admitted).then(|| "Period must be 10, 20, 30 or a multiple of 60".to_string()),
        ));
    }

    // How many queries of each kind one alarm holds: the published ceiling, and one past it, for
    // each kind counted on its own.
    for count in [10, 11] {
        let retrievals: Vec<Value> = (0..count)
            .map(|index| retrieval(&format!("m{index}"), index == 0, "Average", 60))
            .collect();
        rows.push((
            format!("{count} retrieving queries"),
            Value::Array(retrievals),
            (count > 10).then(|| "Too many metrics in alarm, maximum is 10".to_string()),
        ));
        let expressions: Vec<Value> = (0..count)
            .map(|index| expression(&format!("e{index}"), "100", index == 0))
            .collect();
        rows.push((
            format!("{count} expression queries"),
            Value::Array(expressions),
            (count > 10).then(|| "Too many expressions in alarm, maximum is 10".to_string()),
        ));
    }

    // An array whose ids do not identify its queries is no list an alarm can be evaluated from:
    // the rows differ along which two queries share the id.
    rows.push((
        "two retrievals sharing one id".to_string(),
        json!([
            retrieval("m1", true, "Average", 60),
            retrieval("m1", false, "Average", 60),
        ]),
        Some("Invalid metrics list".to_string()),
    ));
    rows.push((
        "a retrieval and an expression sharing one id".to_string(),
        json!([
            retrieval("m1", false, "Average", 60),
            expression("m1", "100", true),
        ]),
        Some("Invalid metrics list".to_string()),
    ));

    for (index, (case, queries, refusal)) in rows.iter().enumerate() {
        let name = format!("queries-{index}");
        let request = math_alarm(&name, queries.clone(), &json!({}));
        assert_row(&router, case, &name, &request, refusal.as_deref()).await;
    }
}

#[tokio::test]
async fn an_action_is_one_cloudwatch_could_carry_out() {
    let router = build_router();

    // The vendors the member's own documentation lists are accepted; an ARN of any other vendor
    // names a resource there is no alarm action to perform on. The rows span both, in each of the
    // three action-list members.
    let accepted: [(&str, String); 4] = [
        ("an SNS topic", format!("arn:aws:sns:{DEFAULT_REGION}:{ACCOUNT}:ops")),
        (
            "a Lambda function",
            format!("arn:aws:lambda:{DEFAULT_REGION}:{ACCOUNT}:function:page"),
        ),
        (
            "a Systems Manager OpsItem",
            format!("arn:aws:ssm:{DEFAULT_REGION}:{ACCOUNT}:opsitem:3"),
        ),
        (
            "an operational investigation group",
            format!("arn:aws:aiops:{DEFAULT_REGION}:{ACCOUNT}:investigation-group:workloads"),
        ),
    ];
    let refused: [(&str, String, &str); 3] = [
        ("an S3 bucket", format!("arn:aws:s3:::reports-{ACCOUNT}"), "s3"),
        (
            "an SQS queue",
            format!("arn:aws:sqs:{DEFAULT_REGION}:{ACCOUNT}:alerts"),
            "sqs",
        ),
        (
            "an EventBridge rule",
            format!("arn:aws:events:{DEFAULT_REGION}:{ACCOUNT}:rule/on-alarm"),
            "events",
        ),
    ];

    let mut index = 0usize;
    for member in ["AlarmActions", "OKActions", "InsufficientDataActions"] {
        for (case, action) in &accepted {
            let name = format!("action-ok-{index}");
            index += 1;
            let request = merged(
                metric_alarm_request(&name),
                &json!({member: [action]}),
            );
            assert_row(&router, &format!("{case} in {member}"), &name, &request, None).await;
        }
        for (case, action, vendor) in &refused {
            let name = format!("action-refused-{index}");
            index += 1;
            let request = merged(
                metric_alarm_request(&name),
                &json!({member: [action]}),
            );
            assert_row(
                &router,
                &format!("{case} in {member}"),
                &name,
                &request,
                Some(&format!("Unsupported AWS vendor {vendor}")),
            )
            .await;
        }
    }
}

#[tokio::test]
async fn an_action_the_alarms_own_form_cannot_carry_is_refused_for_that_form() {
    let router = build_router();
    let ec2_action = "arn:aws:automate:us-east-1:ec2:stop";
    let scaling_policy = format!(
        "arn:aws:autoscaling:{DEFAULT_REGION}:{ACCOUNT}:scalingPolicy:\
         d9c8b7a6-1234-4567-89ab-0123456789ab:autoScalingGroupName/web:policyName/scale-out"
    );
    let instance = json!([{"Name": "InstanceId", "Value": "i-0123456789abcdef0"}]);
    let instance_retrieval = json!({
        "Id": "m1",
        "ReturnData": true,
        "MetricStat": {
            "Metric": {
                "Namespace": "AWS/EC2",
                "MetricName": "CPUUtilization",
                "Dimensions": instance,
            },
            "Period": 60,
            "Stat": "Average",
        },
    });

    // (case, the request, the refusal)
    let rows: Vec<(&str, Value, Option<String>)> = vec![
        (
            // A query of another language states one series, so the alarm is judged by whether
            // the metric it watches names an instance.
            "an EC2 action on a single Metrics Insights query",
            math_alarm(
                "ec2-insights",
                json!([expression(
                    "q1",
                    "SELECT AVG(CPUUtilization) FROM SCHEMA(\"AWS/EC2\", InstanceId)",
                    true,
                )]),
                &json!({"AlarmActions": [ec2_action]}),
            ),
            Some(
                "Invalid use of EC2 action. An EC2 action can only be used if the alarm is \
                 monitoring an EC2 instance."
                    .to_string(),
            ),
        ),
        (
            // A value computed ACROSS the array's queries is no metric at all, so the refusal is
            // about the kind of monitor rather than about the dimensions of a metric.
            "an EC2 action on a two-query math alarm",
            math_alarm(
                "ec2-math",
                json!([
                    merged(instance_retrieval.clone(), &json!({"ReturnData": false})),
                    expression("e1", "m1 * 2", true),
                ]),
                &json!({"AlarmActions": [ec2_action]}),
            ),
            Some("EC2 actions are not available for Metric Math monitors.".to_string()),
        ),
        (
            "an EC2 action on the one metric of a query array that names an instance",
            math_alarm(
                "ec2-single-query",
                json!([instance_retrieval.clone()]),
                &json!({"AlarmActions": [ec2_action]}),
            ),
            None,
        ),
        (
            "a scaling policy on an alarm compared against a band",
            math_alarm(
                "scaling-band",
                json!([
                    retrieval("m1", true, "Average", 60),
                    expression("ad1", "ANOMALY_DETECTION_BAND(m1, 2)", true),
                ]),
                &json!({
                    "Threshold": Value::Null,
                    "ThresholdMetricId": "ad1",
                    "ComparisonOperator": "LessThanLowerOrGreaterThanUpperThreshold",
                    "AlarmActions": [scaling_policy],
                }),
            ),
            Some("autoscaling actions not supported when ThresholdMetricId is set".to_string()),
        ),
        (
            "a scaling policy on an alarm compared against a number",
            math_alarm(
                "scaling-static",
                json!([retrieval("m1", true, "Average", 60)]),
                &json!({"AlarmActions": [scaling_policy]}),
            ),
            None,
        ),
    ];

    for (case, request, refusal) in rows {
        let name = request["AlarmName"]
            .as_str()
            .expect("every row names its alarm")
            .to_string();
        assert_row(&router, case, &name, &request, refusal.as_deref()).await;
    }
}

#[tokio::test]
async fn a_static_alarm_states_a_threshold_and_a_namespace_the_service_can_hold() {
    let router = build_router();

    // (case, the patch over the single-metric request, the refusal)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "no threshold at all under a static comparison",
            json!({"Threshold": Value::Null}),
            Some("PutMetricAlarm request should have valid Threshold parameter"),
        ),
        (
            "a threshold of zero, which is a threshold",
            json!({"Threshold": 0.0}),
            None,
        ),
        (
            "a negative threshold",
            json!({"Threshold": -1.5}),
            None,
        ),
        (
            "a namespace carrying a non-ASCII letter",
            json!({"Namespace": "Custom/Ünicode"}),
            Some("Namespace must not contain Non-ASCII characters."),
        ),
        (
            "a namespace that is a non-ASCII word",
            json!({"Namespace": "メトリクス"}),
            Some("Namespace must not contain Non-ASCII characters."),
        ),
        (
            "a namespace of printable ASCII punctuation",
            json!({"Namespace": "Custom/Alarms-2_0.test"}),
            None,
        ),
    ];

    for (index, (case, patch, refusal)) in rows.iter().enumerate() {
        let name = format!("value-{index}");
        let request = merged(metric_alarm_request(&name), patch);
        assert_row(&router, case, &name, &request, *refusal).await;
    }
}
