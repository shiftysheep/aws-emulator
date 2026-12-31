// SPDX-License-Identifier: CC0-1.0

//! The METRIC MATH a target-tracking policy may track instead of one named series.
//!
//! "The metrics to include in the target tracking scaling policy, as a metric data query.
//! This can include both raw metric and metric math expressions"
//! (`CustomizedMetricSpecification$Metrics`): such a specification names no single
//! namespace/metric-name series at all — it names a QUERY SET, whose final expression is the
//! signal the policy tracks.
//!
//! Three things follow from that, and all three live here so the one reading of a query set
//! serves them all:
//!
//! * the set has to name exactly one result. "If you use any math expressions, specify `true`
//!   for this value for only the final math expression that the metric specification is based
//!   on. You must specify `false` for `ReturnData` for all the other metrics and expressions
//!   used in the metric specification" (`TargetTrackingMetricDataQuery$ReturnData`, whose
//!   default is `true`) — a set with no returned query names no signal, and one with two names
//!   two, so neither can drive a control loop;
//! * the alarms the policy mints watch the QUERIES rather than a series: CloudWatch takes the
//!   same query set on the alarm it evaluates ("use the `Metrics` parameter to create an alarm
//!   based on a metric math expression"), so the pair is minted over those queries;
//! * what the returned query measures is already the quantity the policy's `TargetValue`
//!   names — an expression's value is whatever it computes, not a count of capacity units
//!   consumed over a period — so the capacity its control loop asks for is the inverse-
//!   proportional one (`super::target_tracking_capacity`).

use crate::ops::types::{
    CustomizedMetricSpecification, TargetTrackingMetricDataQuery,
    TargetTrackingScalingPolicyConfiguration,
};

/// The period, in seconds, the queries of a policy's alarms are evaluated on.
///
/// A query set states no period of its own (`TargetTrackingMetricStat` carries `Metric`,
/// `Stat` and `Unit` and no period), so the alarms watch it on CloudWatch's own standard
/// resolution, the same one a customised single-series specification is watched on.
pub const QUERY_PERIOD_SECS: i32 = 60;

/// The query set `config` tracks, or `None` for a configuration that tracks a named series
/// or nothing at all.
///
/// A customised specification carrying a non-empty `Metrics` list IS a metric-math
/// specification: `Metrics` and the `MetricName`/`Namespace` pair are two ways of describing
/// the signal, and the queries are what this service reads when the list is there.
pub fn tracked_queries(
    config: &TargetTrackingScalingPolicyConfiguration,
) -> Option<&[TargetTrackingMetricDataQuery]> {
    config
        .customized_metric_specification
        .as_ref()
        .and_then(queries_of)
}

/// The same reading, for the specification alone.
pub fn queries_of(
    specification: &CustomizedMetricSpecification,
) -> Option<&[TargetTrackingMetricDataQuery]> {
    specification
        .metrics
        .as_deref()
        .filter(|queries| !queries.is_empty())
}

/// Whether one query of a set RETURNS the data the specification is based on.
///
/// "If you are only retrieving metrics and not performing any math expressions, do not
/// specify anything for `ReturnData`. This sets it to its default (`true`)" — so a query that
/// says nothing returns data.
pub fn returns_data(query: &TargetTrackingMetricDataQuery) -> bool {
    query.return_data.unwrap_or(true)
}

/// How many queries of `queries` return data, which has to be exactly one.
pub fn returned_query_count(queries: &[TargetTrackingMetricDataQuery]) -> usize {
    queries.iter().filter(|query| returns_data(query)).count()
}

/// Whether a query set names exactly one signal, which is what a policy can track.
pub fn names_one_returned_query(queries: &[TargetTrackingMetricDataQuery]) -> bool {
    returned_query_count(queries) == 1
}

/// How the service states a query set that does not name exactly one signal.
///
/// The alarms a target-tracking policy IS cannot be created over such a set, so the refusal
/// is the one Application Auto Scaling relays when CloudWatch will not create them: the
/// policy it was creating alarms for, and CloudWatch's own reason.
pub fn alarm_creation_failed_message(policy_name: &str, reason: &str) -> String {
    format!("Unable to create alarms for scaling policy {policy_name} due to reason: {reason}")
}

/// CloudWatch's reason for refusing an alarm whose query set does not return exactly one
/// series: the alarm grades ONE value, so the set has to compute one.
pub const ONE_RETURNED_QUERY_REASON: &str =
    "Exactly one element of the metrics list should return data.";

/// The whole refusal a policy tracking `specification` is answered with when the ALARM SERVICE
/// will not create its alarms, or `None` when it is a specification that service would create
/// them over.
///
/// The sentence names the policy whose alarms could not be created and carries that service's
/// own reason, inside the clause the SDK layer that relayed the call states around a failed
/// call ([`::service_common::relayed_refusal`]): the service that answered, the status it
/// answered with, the class it answered under and the identifier of that ANSWER.
///
/// ONE answer, so ONE identifier: a reason the alarm write relays from the metrics query service
/// behind an expression carries that same identifier in its own clause, because both clauses are
/// about the one call this refusal came back from. It belongs to the ANSWER, so it is minted
/// here per call and never derived from the request.
#[must_use]
pub fn alarm_creation_refusal(
    policy_name: &str,
    specification: &CustomizedMetricSpecification,
) -> Option<String> {
    let answer_id = ::service_common::query_error_envelope::new_request_id();
    let reason = alarm_rejection_reason(specification, &answer_id)?;
    Some(relaying(
        &format!("Unable to create alarms for scaling policy {policy_name} due to reason"),
        &reason,
        ALARM_WRITE_REFUSAL_CODE,
        &answer_id,
    ))
}

/// The service the alarms of a target-tracking policy are created in, as the SDK layer that
/// relayed the call names it.
const ALARM_SERVICE: &str = "AmazonCloudWatch";

/// The code the alarm WRITE answers a configuration it will not create an alarm from under.
const ALARM_WRITE_REFUSAL_CODE: &str = "ValidationError";

/// The code the metrics query service behind an EXPRESSION answers one it cannot resolve under,
/// which the alarm write relays inside its own answer ([`expression_refused`]).
const EXPRESSION_REFUSAL_CODE: &str = "ValidationException";

/// `reason` inside the clause naming the answer it came back on, after `opening`: the service
/// that answered, the status a refusal of a request's own values carries, the class `code` it
/// answered under, and `request_id`, the identifier of that answer.
fn relaying(opening: &str, reason: &str, code: &str, request_id: &str) -> String {
    /// The status a refusal of the caller's own values is answered with.
    const REFUSED_STATUS: u16 = 400;

    ::service_common::relayed_refusal::caught_exception_message(
        opening,
        // The answer names no exception CLASS of its own: what it carries is the error code the
        // clause states.
        "",
        reason,
        ::service_common::relayed_refusal::CaughtCall {
            service: ALARM_SERVICE,
            status: REFUSED_STATUS,
            code,
            request_id,
        },
    )
}

/// Why the ALARM SERVICE will not create the alarms of a policy tracking `specification`, or
/// `None` when it is a specification it would.
///
/// A target-tracking policy IS its pair of alarms: putting one creates them in CloudWatch over
/// the very metric the specification names, so a specification that service refuses is one no
/// policy can be created from — which is the modelled `FailedResourceAccessException` ("failed
/// access to resources caused an exception"), with that service's own reason relayed inside it
/// ([`alarm_creation_refusal`]).
///
/// `answer_id` is the identifier of the one answer this reason came back on, which a reason
/// relayed from the metrics query service states in its own clause.
///
/// Every rule here is the ALARM write's, asked of the specification before anything is stored,
/// in the order that write judges them
/// (`service-com-amazonaws-cloudwatch-graniteserviceversion20100801`'s `PutMetricAlarm` is where
/// they are enforced on the alarm itself, and the readings of a query id and of an expression
/// are that crate's own so the two cannot come to disagree):
///
/// * a metric NAMESPACE holds ASCII without control characters ([`is_metric_namespace`]) —
///   whether the specification names one series or a query set, since either way that namespace
///   is what the alarm watches;
/// * every query's `Id` is one a query array may carry, and identifies ONE query of it: "The
///   valid characters are letters, numbers, and underscore. The first character must be a
///   lowercase letter" and "This name must be unique within a single call"
///   (`MetricDataQuery$Id`) — an array breaking either states no set of queries an expression
///   or an alarm can designate, which the alarm write answers as a refusal of the LIST;
/// * every expression RESOLVES: it parses, and the ids it refers to are ids the same array
///   defines, since "a math expression can use the `Id` of the other metrics or queries to refer
///   to those metrics" — a reference to an id the array does not define resolves to nothing, so
///   the alarm could never be evaluated.
fn alarm_rejection_reason(
    specification: &CustomizedMetricSpecification,
    answer_id: &str,
) -> Option<String> {
    use ::service_com_amazonaws_cloudwatch_graniteserviceversion20100801 as cloudwatch;

    for namespace in tracked_namespaces(specification) {
        if !is_metric_namespace(namespace) {
            return Some(NON_ASCII_NAMESPACE_REASON.to_string());
        }
    }
    let queries = queries_of(specification)?;
    let identifies_one_query = queries
        .iter()
        .all(|query| cloudwatch::state::is_metric_query_id(&query.id))
        && repeated_query_id(queries).is_none();
    if !identifies_one_query {
        return Some(INVALID_METRICS_LIST_REASON.to_string());
    }
    let defined: ::std::collections::HashSet<&str> =
        queries.iter().map(|query| query.id.as_str()).collect();
    for query in queries {
        let Some(expression) = query.expression.as_deref() else {
            continue;
        };
        // "This field can contain either a Metrics Insights query, or a metric math expression":
        // an Insights query names metrics by name rather than the ids of other queries, so the
        // reference rule does not speak about it.
        if cloudwatch::state::metric_math::is_metrics_insights_query(expression) {
            continue;
        }
        let parsed = match cloudwatch::state::metric_math::parse(expression) {
            Ok(parsed) => parsed,
            Err(error) => {
                return Some(expression_refused(&query.id, &error.message, answer_id))
            }
        };
        if let Some(unknown) =
            cloudwatch::state::metric_math::undefined_reference(&parsed, &defined)
        {
            return Some(expression_refused(
                &query.id,
                &cloudwatch::state::metric_math::id_not_found(&unknown),
                answer_id,
            ));
        }
    }
    None
}

/// Every metric NAMESPACE `specification` names: the one a specification naming a series carries
/// itself, and the one each query of a query set names through its metric.
fn tracked_namespaces(specification: &CustomizedMetricSpecification) -> Vec<&str> {
    let named = specification.namespace.as_deref();
    let queried = specification
        .metrics
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|query| {
            query
                .metric_stat
                .as_ref()
                .and_then(|stat| stat.metric.namespace.as_deref())
        });
    named.into_iter().chain(queried).collect()
}

/// Whether `namespace` holds only characters a metric namespace may: "You can use ASCII
/// characters for the namespace, except for control characters which are not supported"
/// (`PutMetricData$Namespace`, the same namespace an alarm watches) — so the printable ASCII
/// characters and nothing else.
fn is_metric_namespace(namespace: &str) -> bool {
    namespace
        .chars()
        .all(|character| character.is_ascii() && !character.is_ascii_control())
}

/// The first `Id` `queries` carries twice, or `None` when each id identifies one query.
fn repeated_query_id(queries: &[TargetTrackingMetricDataQuery]) -> Option<&str> {
    let mut seen: ::std::collections::HashSet<&str> =
        ::std::collections::HashSet::with_capacity(queries.len());
    queries
        .iter()
        .find(|query| !seen.insert(query.id.as_str()))
        .map(|query| query.id.as_str())
}

/// How the alarm service states ONE expression it could not resolve: which query's expression
/// was at fault and the detail of what is wrong with it, inside the clause naming the metrics
/// query service's own answer — the clause that answer carried, which the alarm write relays
/// verbatim inside its own, naming the same answer (`answer_id`).
fn expression_refused(query_id: &str, detail: &str, answer_id: &str) -> String {
    relaying(
        "",
        &::service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state::metric_math::expression_error(
            query_id, detail,
        ),
        EXPRESSION_REFUSAL_CODE,
        answer_id,
    )
}

/// The alarm service's reason for a metrics list whose entries are not entries one array may
/// carry: ids that do not identify its queries.
///
/// Fixed text, naming neither the entry nor the value, because what has to change is the LIST.
pub const INVALID_METRICS_LIST_REASON: &str = "Invalid metrics list";

/// Its reason for a metric namespace carrying a character outside the set a namespace may hold.
///
/// Fixed text as well: the characters that broke the rule are the caller's own, and the sentence
/// states the rule rather than the value.
pub const NON_ASCII_NAMESPACE_REASON: &str = "Namespace must not contain Non-ASCII characters.";

/// The query set as a comparable key, for telling two policies' tracked signals apart
/// ([`super::metric_signature`]).
///
/// Every part of a query that decides WHICH signal it computes is in the key — its id, the
/// expression or the series and statistic it names, and whether it is the returned one — so
/// two policies tracking the same query set collide and two tracking different ones do not.
/// The queries are keyed in the order the request carried them, since an expression refers to
/// the others by id rather than by position.
pub fn queries_signature(queries: &[TargetTrackingMetricDataQuery]) -> String {
    queries
        .iter()
        .map(|query| {
            let stat = query.metric_stat.as_ref();
            let metric = stat.map(|stat| &stat.metric);
            let dimensions: Vec<String> = metric
                .and_then(|metric| metric.dimensions.as_deref())
                .unwrap_or_default()
                .iter()
                .map(|dimension| format!("{}={}", dimension.name, dimension.value))
                .collect();
            format!(
                "{}={}|{}|{}|{}|{}|{}",
                query.id,
                query.expression.as_deref().unwrap_or_default(),
                metric
                    .and_then(|metric| metric.namespace.as_deref())
                    .unwrap_or_default(),
                metric
                    .and_then(|metric| metric.metric_name.as_deref())
                    .unwrap_or_default(),
                stat.map(|stat| stat.stat.as_str()).unwrap_or_default(),
                dimensions.join(","),
                returns_data(query)
            )
        })
        .collect::<Vec<String>>()
        .join("\u{1e}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{TargetTrackingMetric, TargetTrackingMetricStat};

    /// A query of `id` that returns data when `return_data` says so.
    fn query(id: &str, return_data: Option<bool>) -> TargetTrackingMetricDataQuery {
        TargetTrackingMetricDataQuery {
            id: id.to_string(),
            expression: None,
            label: None,
            metric_stat: Some(TargetTrackingMetricStat {
                metric: TargetTrackingMetric {
                    namespace: Some("my-namespace".to_string()),
                    metric_name: Some("Requests".to_string()),
                    dimensions: None,
                },
                stat: "Average".to_string(),
                unit: None,
            }),
            return_data,
        }
    }

    /// RULE: a query set names one signal exactly when ONE of its queries returns data, and a
    /// query that says nothing about `ReturnData` returns it.
    #[test]
    fn a_query_set_names_one_signal_when_one_query_returns_data() {
        /// (case, the `ReturnData` of each query, how many return data)
        type Row<'a> = (&'a str, &'a [Option<bool>], usize);
        let rows: &[Row<'_>] = &[
            ("one query saying nothing", &[None], 1),
            ("one query returning data", &[Some(true)], 1),
            ("one query returning none", &[Some(false)], 0),
            ("a query and an expression", &[Some(false), Some(true)], 1),
            ("two returned queries", &[Some(true), Some(true)], 2),
            ("two queries saying nothing", &[None, None], 2),
            ("no returned query at all", &[Some(false), Some(false)], 0),
            ("an empty set", &[], 0),
        ];
        for (case, flags, expected) in rows {
            let queries: Vec<TargetTrackingMetricDataQuery> = flags
                .iter()
                .enumerate()
                .map(|(index, flag)| query(&format!("m{index}"), *flag))
                .collect();
            let actual = returned_query_count(&queries);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} returned queries, got {actual}"
            );
            assert_eq!(
                names_one_returned_query(&queries),
                *expected == 1,
                "case {case:?}: expected one-signal {}, got {}",
                *expected == 1,
                names_one_returned_query(&queries)
            );
        }
    }

    /// RULE: two query sets have the same signature exactly when they compute the same signal.
    #[test]
    fn a_query_sets_signature_is_the_signal_it_computes() {
        let one = vec![query("m1", None)];
        let same = vec![query("m1", None)];
        let renamed = vec![query("m2", None)];
        let withheld = vec![query("m1", Some(false))];
        assert_eq!(
            queries_signature(&one),
            queries_signature(&same),
            "case \"the same set twice\": expected one signature"
        );
        for (case, other) in [("a renamed query", renamed), ("a withheld query", withheld)] {
            assert_ne!(
                queries_signature(&one),
                queries_signature(&other),
                "case {case:?}: expected a different signature"
            );
        }
    }
}
