// SPDX-License-Identifier: CC0-1.0

//! The CEILING on the datapoint budget a `GetMetricData` request may ask one page for.
//!
//! The rule under test: **a `MaxDatapoints` above the datapoints one call answers with is refused
//! against that ceiling** — "The maximum number of data points the request should return before
//! paginating. If you omit this, the default of 100,800 is used."
//! (`smithy_query(query="doc",shape="GetMetricDataInput",member="MaxDatapoints")`) against "a total
//! of as many as 100,800 data points" (`smithy_query(query="doc",shape="GetMetricData")`): the
//! member declares no range of its own, so the bound is one this service states, in the sentence it
//! states a parameter that may be no larger than a bound in — the member, the bound as the service
//! writes it, and nothing of the value submitted — and no result is answered.
//!
//! The rows differ along what the rule generalises over: the budget asked for, from the ceiling
//! itself (served) through one past it to the largest value the member's type carries (refused).

use serde_json::{json, Value};

use crate::harness::{build_router, call, call_in_query_mode, error_code, now_secs, ok};

/// The namespace the series this suite reads is published under.
const NAMESPACE: &str = "Custom/DatapointBudget";

/// The metric it is published as.
const METRIC: &str = "Gauge";

/// The datapoints one call answers with, which this member may name no more than.
const PAGE_DATAPOINTS: i64 = 100_800;

/// The class every refusal about this read's input carries.
const VALIDATION: &str = "ValidationException";

/// The sentence a budget past the ceiling is refused with: the member, the bound written as this
/// service writes a published limit, and the terminator the request-validation layer ends its
/// messages with.
const PAST_THE_CEILING: &str = "The parameter MaxDatapoints must be less than or equal to 100,800.\n";

/// One `GetMetricData` request over the published series, asking for `budget` datapoints when the
/// row names one.
fn request(now: f64, budget: Option<i64>) -> Value {
    let mut body = json!({
        "MetricDataQueries": [{
            "Id": "g",
            "MetricStat": {
                "Metric": {"Namespace": NAMESPACE, "MetricName": METRIC},
                "Period": 60,
                "Stat": "Sum",
            },
        }],
        "StartTime": now - 600.0,
        "EndTime": now + 60.0,
    });
    if let Some(budget) = budget {
        body["MaxDatapoints"] = json!(budget);
    }
    body
}

/// RULE: the ceiling itself is served and anything above it is refused against that bound, with no
/// result answered.
#[tokio::test]
async fn a_datapoint_budget_above_the_page_is_refused_against_that_bound() {
    let router = build_router();
    let now = now_secs().floor();
    ok(
        &router,
        "PutMetricData",
        &json!({
            "Namespace": NAMESPACE,
            "MetricData": [{
                "MetricName": METRIC,
                "Value": 41.5,
                "Unit": "Count",
                "Timestamp": now - 60.0,
            }],
        }),
    )
    .await;

    // (case, the budget the request names, whether it is served)
    let rows: [(&str, Option<i64>, bool); 6] = [
        ("no budget at all, which takes the default", None, true),
        ("one datapoint", Some(1), true),
        ("the ceiling itself", Some(PAGE_DATAPOINTS), true),
        ("one datapoint past the ceiling", Some(PAGE_DATAPOINTS + 1), false),
        ("twice the ceiling", Some(2 * PAGE_DATAPOINTS), false),
        (
            "the largest value the member's type carries",
            Some(i64::from(i32::MAX)),
            false,
        ),
    ];

    for (case, budget, served) in rows {
        let (status, body) = call(&router, "GetMetricData", &request(now, budget)).await;
        if served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the read to be served, got {status} with {body}"
            );
            assert!(
                body.get("MetricDataResults")
                    .and_then(Value::as_array)
                    .is_some_and(|results| !results.is_empty()),
                "case {case:?}: expected the series back, got {body}"
            );
            continue;
        }
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, VALIDATION,
            "case {case:?}: expected {VALIDATION}, got {code:?} in {body}"
        );
        let message = crate::harness::error_message(&body);
        assert_eq!(
            message, PAST_THE_CEILING,
            "case {case:?}: expected the ceiling sentence, got {message:?}"
        );
        assert!(
            body.get("MetricDataResults").is_none(),
            "case {case:?}: a refused read answers no result, got {body}"
        );
    }

    // The legacy code a query-compatible SDK branches on is the same class, so a client reading
    // either wire sees one refusal.
    let (status, headers, body) = call_in_query_mode(
        &router,
        "GetMetricData",
        &request(now, Some(PAGE_DATAPOINTS + 1)),
    )
    .await;
    assert_eq!(status, 400, "expected HTTP 400, got {status} with {body}");
    let reported = headers
        .get("x-amzn-query-error")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    assert!(
        reported.starts_with("ValidationError"),
        "expected the legacy validation code, got {reported:?}"
    );
}
