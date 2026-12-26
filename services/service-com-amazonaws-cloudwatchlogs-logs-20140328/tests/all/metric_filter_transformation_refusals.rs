// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the metric transformations `PutMetricFilter` REFUSES, and the ones it
//! stores.
//!
//! Three rules, each over a member the operation reads at configuration time:
//!
//! * `metricNamespace` is "a custom namespace to contain your metric in CloudWatch", and the
//!   namespaces beginning with the prefix AWS keeps for its own services' metrics are no custom
//!   namespace, so a transformation publishing into one is refused;
//! * `fieldSelectionCriteria` is "a filter expression ... [that] uses selection criteria syntax
//!   with operators like =, !=, AND, OR, IN, NOT IN", so a criteria the service cannot read as
//!   such an expression is refused where the filter is configured rather than stored as a
//!   selection that never selects;
//! * `metricValue` is "the value to publish to the CloudWatch metric when a filter pattern
//!   matches a log event", so it either STATES that number or SELECTS the field of the event
//!   carrying it — in the selector syntax of the `filterPattern` it is put with, which is the
//!   only reading that resolves it. A pattern naming no field of the event (an unstructured
//!   pattern, the empty one, a field list of nothing but the wildcard) supports no selector at
//!   all, and a selector a structured pattern does not resolve selects nothing to publish.
//!
//! Each refusal carries HTTP 400 `InvalidParameterException` and stores NOTHING: the group
//! reports no such filter and its `metricFilterCount` counts only the filters that exist. The
//! rows span what each rule generalises over — the reserved prefix with and without a trailing
//! segment beside custom namespaces that merely carry the letters, every documented criteria
//! operator beside text in no syntax at all, and every pattern form against every selector form,
//! named, positional, pathed and absent.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a refusal a
//! handler does not actually compute cannot pass.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The code CloudWatch Logs answers when a parameter is specified incorrectly. Source:
/// `PutMetricFilter`'s `InvalidParameterException`, errorKind client, httpError 400.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole sentence a transformation publishing into a reserved namespace is refused with:
/// fixed text for the class, carrying nothing of the request. Stated here independently of the
/// crate under test.
const RESERVED_NAMESPACE_MESSAGE: &str = "Metric namespaces starting with AWS/ are reserved for AWS.";

/// The whole sentence an unreadable `fieldSelectionCriteria` is refused with.
const INVALID_CRITERIA_MESSAGE: &str = "The provided field selection criteria is invalid";

/// The whole sentence a metric value that is no static number is refused with where the filter
/// pattern names no field of the log event to select.
const STATIC_METRIC_VALUE_MESSAGE: &str =
    "The specified filter pattern requires metric values to be static numbers";

/// The sentence a metric value a structured pattern does not resolve is refused with: fixed text
/// around the `metricValue` the request stated.
fn invalid_metric_value(metric_value: &str) -> String {
    format!("Invalid metric transformation: metric value {metric_value} must be a valid number")
}

/// A `PutMetricFilter` body over one log group.
fn put_body(group: &str, filter: &str, pattern: &str, transformation: Value) -> Value {
    json!({
        "logGroupName": group,
        "filterName": filter,
        "filterPattern": pattern,
        "metricTransformations": [transformation],
    })
}

/// A transformation publishing into `namespace` with the metric value `metric_value`.
fn transformation(namespace: &str, metric_value: &str) -> Value {
    json!({
        "metricName": "Observed",
        "metricNamespace": namespace,
        "metricValue": metric_value,
    })
}

/// The filters `DescribeMetricFilters` reports for one log group, by name.
async fn filter_names(logs: &Logs, group: &str) -> Vec<String> {
    let page = logs
        .ok("DescribeMetricFilters", &json!({"logGroupName": group}))
        .await;
    page.get("metricFilters")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("DescribeMetricFilters answers metricFilters, got {page}"))
        .iter()
        .filter_map(|filter| {
            filter
                .get("filterName")
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

/// The `metricFilterCount` `DescribeLogGroups` reports for one log group.
async fn metric_filter_count(logs: &Logs, group: &str) -> i64 {
    let described = logs
        .describe_group(group)
        .await
        .unwrap_or_else(|| panic!("case {group}: the log group must exist"));
    described
        .get("metricFilterCount")
        .and_then(Value::as_i64)
        .unwrap_or_else(|| {
            panic!("case {group}: a log group reports metricFilterCount, got {described}")
        })
}

/// Assert the put is refused with `expected`, and that it stored nothing at all.
async fn assert_refused_and_stored_nothing(
    logs: &Logs,
    case: &str,
    group: &str,
    filter: &str,
    body: &Value,
    expected: &str,
) {
    let (code, message) = logs.refusal("PutMetricFilter", body).await;
    assert_eq!(
        code, INVALID_PARAMETER,
        "case {case:?}: expected {INVALID_PARAMETER}, got {code} ({message})"
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected {expected:?}, got {message:?}"
    );
    let held = filter_names(logs, group).await;
    assert!(
        !held.contains(&filter.to_string()),
        "case {case:?}: a refused put stores nothing, got {held:?}"
    );
    assert_eq!(
        metric_filter_count(logs, group).await,
        0,
        "case {case:?}: a refused put leaves the group counting no filter"
    );
}

/// RULE: a metric transformation may not publish into a namespace beginning with the prefix AWS
/// keeps for its own services' metrics, and a namespace that merely carries those letters is a
/// custom namespace the put stores.
#[tokio::test]
async fn a_reserved_metric_namespace_is_refused() {
    let logs = Logs::new();
    const GROUP: &str = "/mf/reserved-namespace";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    // (case, the namespace) — the reserved prefix on its own and before each form of a
    // namespace's remainder.
    let reserved: &[(&str, &str)] = &[
        ("the prefix with one segment behind it", "AWS/Custom"),
        ("the namespace this service's own metrics use", "AWS/Logs"),
        ("the prefix with a deeper path behind it", "AWS/EC2/Extra"),
        ("the prefix alone", "AWS/"),
    ];
    for (case, namespace) in reserved {
        let filter = format!("reserved-{}", namespace.replace('/', "-"));
        let body = put_body(GROUP, &filter, "ERROR", transformation(namespace, "1"));
        assert_refused_and_stored_nothing(
            &logs,
            case,
            GROUP,
            &filter,
            &body,
            RESERVED_NAMESPACE_MESSAGE,
        )
        .await;
        // Fixed text for the class: nothing the request stated is interpolated — the reserved
        // prefix the sentence names is the rule's own, not the request's namespace.
        let (_code, message) = logs.refusal("PutMetricFilter", &body).await;
        assert!(
            !message.contains(filter.as_str()),
            "case {case:?}: the fixed text names nothing of the request, got {message:?}"
        );
        if let Some(beyond) = namespace.strip_prefix("AWS/").filter(|rest| !rest.is_empty()) {
            assert!(
                !message.contains(beyond),
                "case {case:?}: the fixed text names nothing of the namespace beyond the \
                 reserved prefix, got {beyond:?} in {message:?}"
            );
        }
    }

    // (case, the namespace) — a custom namespace carrying the same letters somewhere else.
    let accepted: &[(&str, &str)] = &[
        ("the letters inside a segment", "MyAWS/Metrics"),
        ("the letters with no separator behind them", "AWSCustom"),
        ("the prefix as the second segment", "Custom/AWS/Metrics"),
        ("a plain custom namespace", "Custom/App"),
    ];
    let mut stored = 0i64;
    for (case, namespace) in accepted {
        let filter = format!("custom-{}", namespace.replace('/', "-"));
        logs.ok(
            "PutMetricFilter",
            &put_body(GROUP, &filter, "ERROR", transformation(namespace, "1")),
        )
        .await;
        stored += 1;
        let held = filter_names(&logs, GROUP).await;
        assert!(
            held.contains(&filter),
            "case {case:?}: the accepted put reads back, got {held:?}"
        );
        assert_eq!(
            metric_filter_count(&logs, GROUP).await,
            stored,
            "case {case:?}: the group counts every filter it holds"
        );
    }
}

/// RULE: a `fieldSelectionCriteria` the service cannot read as a selection criteria expression
/// is refused, and every form the member documents is read and stored.
#[tokio::test]
async fn an_unreadable_field_selection_criteria_is_refused() {
    let logs = Logs::new();
    const GROUP: &str = "/mf/criteria-syntax";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    let with_criteria = |filter: &str, criteria: &str| {
        let mut body = put_body(
            GROUP,
            filter,
            "ERROR",
            transformation("Custom/Criteria", "1"),
        );
        body["fieldSelectionCriteria"] = json!(criteria);
        body
    };

    // (case, the criteria) — text the service cannot read as an expression of the syntax.
    let unreadable: &[(&str, &str)] = &[
        ("two words and no operator at all", "bogus criteria"),
        ("a field with nothing compared to it", "@aws.region ="),
        ("an operator with no field before it", "= \"us-east-1\""),
        (
            "a list where one value is compared",
            "@aws.region = [\"us-east-1\"]",
        ),
        ("one value where a list is compared", "@aws.region IN \"us-east-1\""),
        (
            "a list the criteria never closes",
            "@aws.account IN [\"123456789012\"",
        ),
        ("a join with nothing after it", "@aws.region = \"us-east-1\" AND"),
    ];
    for (index, (case, criteria)) in unreadable.iter().enumerate() {
        let filter = format!("criteria-refused-{index:02}");
        assert_refused_and_stored_nothing(
            &logs,
            case,
            GROUP,
            &filter,
            &with_criteria(&filter, criteria),
            INVALID_CRITERIA_MESSAGE,
        )
        .await;
    }

    // (case, the criteria) — the forms the member documents, one per operator it names.
    let readable: &[(&str, &str)] = &[
        ("the documented equality", "@aws.region = \"us-east-1\""),
        (
            "the documented list membership",
            "@aws.account IN [\"123456789012\", \"987654321098\"]",
        ),
        ("an inequality", "@aws.account != \"123456789012\""),
        ("a negated list", "@aws.region NOT IN [\"cn-north-1\"]"),
        (
            "two comparisons joined by AND",
            "@aws.account = \"123456789012\" AND @aws.region = \"us-east-1\"",
        ),
        (
            "two comparisons joined by OR",
            "@aws.region = \"us-east-1\" OR @aws.region = \"us-west-2\"",
        ),
    ];
    for (index, (case, criteria)) in readable.iter().enumerate() {
        let filter = format!("criteria-stored-{index:02}");
        logs.ok("PutMetricFilter", &with_criteria(&filter, criteria))
            .await;
        let page = logs
            .ok(
                "DescribeMetricFilters",
                &json!({"logGroupName": GROUP, "filterNamePrefix": &filter}),
            )
            .await;
        assert_eq!(
            page["metricFilters"][0]["fieldSelectionCriteria"].as_str(),
            Some(*criteria),
            "case {case:?}: the stored filter reports the criteria it was put with, got {page}"
        );
    }
}

/// RULE: a `metricValue` either states a static number or selects a field the `filterPattern` it
/// is put with resolves — a pattern naming no field of the event supports no selector, and a
/// selector a structured pattern does not resolve publishes nothing.
#[tokio::test]
async fn a_metric_value_is_read_against_the_filter_pattern() {
    let logs = Logs::new();
    const GROUP: &str = "/mf/metric-value-form";
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;

    // (case, the filter pattern, the metric value) — a pattern that names no field of the event,
    // so only a static number can be published.
    let needs_a_static_number: &[(&str, &str, &str)] = &[
        ("a term pattern with a JSON selector", "ERROR", "$.latency"),
        (
            "a term pattern with a named delimited field",
            "ERROR timeout",
            "$size",
        ),
        ("a term pattern with a positional field", "ERROR", "$1"),
        ("the empty pattern with a selector", "", "$.n"),
        ("a term pattern with text that is no number", "ERROR", "many"),
        (
            "a field list of nothing but the wildcard",
            "[...]",
            "$1",
        ),
    ];
    for (index, (case, pattern, metric_value)) in needs_a_static_number.iter().enumerate() {
        let filter = format!("static-{index:02}");
        assert_refused_and_stored_nothing(
            &logs,
            case,
            GROUP,
            &filter,
            &put_body(
                GROUP,
                &filter,
                pattern,
                transformation("Custom/MetricValue", metric_value),
            ),
            STATIC_METRIC_VALUE_MESSAGE,
        )
        .await;
    }

    // (case, the filter pattern, the metric value) — a structured pattern that does not resolve
    // the selector the value states, in the selector form of the OTHER structured form or past
    // what the list declares.
    let unresolved: &[(&str, &str, &str)] = &[
        (
            "a JSON pattern with a delimited field selector",
            "{ $.a = \"x\" }",
            "$a",
        ),
        (
            "a JSON pattern with a positional selector",
            "{ $.a = \"x\" }",
            "$1",
        ),
        (
            "a JSON pattern with text that is no number",
            "{ $.a = \"x\" }",
            "lots",
        ),
        (
            "a space-delimited list with a JSON selector",
            "[ip, size]",
            "$.size",
        ),
        (
            "a space-delimited list with a field it does not name",
            "[ip, size]",
            "$bytes",
        ),
        (
            "a space-delimited list with a position past its slots",
            "[ip, size]",
            "$3",
        ),
    ];
    for (index, (case, pattern, metric_value)) in unresolved.iter().enumerate() {
        let filter = format!("unresolved-{index:02}");
        assert_refused_and_stored_nothing(
            &logs,
            case,
            GROUP,
            &filter,
            &put_body(
                GROUP,
                &filter,
                pattern,
                transformation("Custom/MetricValue", metric_value),
            ),
            &invalid_metric_value(metric_value),
        )
        .await;
    }

    // (case, the filter pattern, the metric value) — what the rule admits: a number under any
    // pattern, and a selector each structured form resolves.
    let accepted: &[(&str, &str, &str)] = &[
        ("a static number under a term pattern", "ERROR", "1"),
        ("a fractional static number", "ERROR", "2.5"),
        ("a negative static number", "ERROR", "-3"),
        ("a static number under the empty pattern", "", "1"),
        (
            "a static number under a field list of only the wildcard",
            "[...]",
            "1",
        ),
        (
            "a JSON path the pattern form resolves",
            "{ $.a = \"x\" }",
            "$.bytes",
        ),
        (
            "a nested JSON path",
            "{ $.a = \"x\" }",
            "$.outer.inner",
        ),
        (
            "a named field of the space-delimited list",
            "[ip, size]",
            "$size",
        ),
        (
            "a position of the space-delimited list",
            "[ip, size]",
            "$1",
        ),
        (
            "a named field after the list's wildcard",
            "[ip, ..., size]",
            "$size",
        ),
    ];
    for (index, (case, pattern, metric_value)) in accepted.iter().enumerate() {
        let filter = format!("accepted-{index:02}");
        logs.ok(
            "PutMetricFilter",
            &put_body(
                GROUP,
                &filter,
                pattern,
                transformation("Custom/MetricValue", metric_value),
            ),
        )
        .await;
        let page = logs
            .ok(
                "DescribeMetricFilters",
                &json!({"logGroupName": GROUP, "filterNamePrefix": &filter}),
            )
            .await;
        assert_eq!(
            page["metricFilters"][0]["metricTransformations"][0]["metricValue"].as_str(),
            Some(*metric_value),
            "case {case:?}: the stored filter reports the metric value it was put with, got {page}"
        );
    }
}
