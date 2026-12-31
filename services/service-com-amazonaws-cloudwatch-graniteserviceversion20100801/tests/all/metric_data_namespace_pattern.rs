// SPDX-License-Identifier: CC0-1.0

//! WHICH operations hold a metric NAMESPACE to the expression its shape declares.
//!
//! The rule under test: **the retrieving read holds the namespace of every query it is given to
//! the member's own `@pattern`, where the write, the catalogue listing and the aggregating read
//! serve it.** `Namespace` is modelled `@pattern "^[^:]"`
//! (`smithy_query(query="shape",shape="Namespace")`), applied to the `Metric` a `MetricStat`
//! names, and the refusal states the expression the WHOLE value had to satisfy at the member path
//! the offending query sat at — the 1-based position of that query in the request — with no value
//! half, which is how this read states every clause about its input.
//!
//! The same namespace stays usable everywhere else: a publish into it is accepted, the catalogue
//! lists the series it created, and the aggregating read answers its datapoints — so the asymmetry
//! AWS has between the write and aggregating path and the retrieving one is what a client sees.
//!
//! The rows differ along what the rule generalises over: WHERE the character the pattern excludes
//! sits in the namespace (at its first character, which the pattern refuses, and anywhere after it,
//! which it admits) and WHICH query of the array carries it, so the member path the refusal names
//! is the position of that query rather than one fixed index.

use serde_json::{json, Value};

use crate::harness::{build_router, call, error_code, error_message, now_secs, ok};

/// The metric every series of this suite is published as.
const METRIC: &str = "Gauge";

/// The class this read states every refusal about its input in.
const VALIDATION: &str = "ValidationException";

/// The expression a refusal quotes for the namespace's declared `^[^:]`: the one the whole value
/// must satisfy, open at its close and so quoted with the run that end admits.
const QUOTED_PATTERN: &str = "[^:].*";

/// Publish one datum of `METRIC` into `namespace`.
async fn publish(
    router: &smithy_server_runtime::MultiServiceRouter,
    namespace: &str,
    at: f64,
) -> (u16, Value) {
    call(
        router,
        "PutMetricData",
        &json!({
            "Namespace": namespace,
            "MetricData": [{
                "MetricName": METRIC,
                "Value": 7.0,
                "Unit": "Count",
                "Timestamp": at,
            }],
        }),
    )
    .await
}

/// One `MetricStat` query over `namespace`, as the `position`th query of a request.
fn query(position: usize, namespace: &str) -> Value {
    json!({
        "Id": format!("q{position}"),
        "MetricStat": {
            "Metric": {"Namespace": namespace, "MetricName": METRIC},
            "Period": 60,
            "Stat": "Sum",
        },
    })
}

/// RULE: a namespace the member's pattern does not admit is refused by the retrieving read, naming
/// the query it arrived on — and served by the write, the listing and the aggregating read.
#[tokio::test]
async fn the_retrieving_read_holds_a_querys_namespace_to_the_members_pattern() {
    let router = build_router();
    let now = now_secs().floor();

    // (case, the namespace, whether the retrieving read admits it). The character the pattern
    // excludes is positional — it bars only the FIRST character — so a namespace carrying it
    // anywhere else is read like any other.
    let rows: [(&str, &str, bool); 5] = [
        ("a namespace beginning with the excluded character", ":Probe/Colon", false),
        ("one that is nothing but that character", ":", false),
        ("one carrying it after its first character", "Probe:Colon", true),
        ("one ending with it", "Probe/Colon:", true),
        ("one carrying it nowhere at all", "Probe/Plain", true),
    ];

    for (case, namespace, admitted) in rows {
        let (status, published) = publish(&router, namespace, now - 60.0).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the publish to be served, got {status} with {published}"
        );

        // The catalogue lists the series the publish created, whatever the namespace begins with.
        let listed = ok(&router, "ListMetrics", &json!({"Namespace": namespace})).await;
        assert!(
            listed
                .get("Metrics")
                .and_then(Value::as_array)
                .is_some_and(|metrics| !metrics.is_empty()),
            "case {case:?}: expected the catalogue to list the published metric, got {listed}"
        );

        // So does the aggregating read: its own datapoint comes back.
        let aggregated = ok(
            &router,
            "GetMetricStatistics",
            &json!({
                "Namespace": namespace,
                "MetricName": METRIC,
                "StartTime": now - 600.0,
                "EndTime": now + 60.0,
                "Period": 60,
                "Statistics": ["Sum"],
            }),
        )
        .await;
        assert_eq!(
            aggregated
                .get("Datapoints")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(1),
            "case {case:?}: expected the aggregating read to answer the datapoint, got \
             {aggregated}"
        );

        // The retrieving read is the one that judges the namespace — at whichever position of the
        // array the query carrying it sits, which is the position the refusal names.
        for position in 1..=2_usize {
            let queries: Vec<Value> = (1..=2)
                .map(|at| {
                    if at == position {
                        query(at, namespace)
                    } else {
                        query(at, "Probe/Other")
                    }
                })
                .collect();
            let (status, body) = call(
                &router,
                "GetMetricData",
                &json!({
                    "MetricDataQueries": queries,
                    "StartTime": now - 600.0,
                    "EndTime": now + 60.0,
                }),
            )
            .await;
            if admitted {
                assert_eq!(
                    status, 200,
                    "case {case:?} at position {position}: expected the read to be served, got \
                     {status} with {body}"
                );
                continue;
            }
            assert_eq!(
                status, 400,
                "case {case:?} at position {position}: expected HTTP 400, got {status} with {body}"
            );
            let code = error_code(&body);
            assert_eq!(
                code, VALIDATION,
                "case {case:?} at position {position}: expected {VALIDATION}, got {code:?} in \
                 {body}"
            );
            let expected = format!(
                "1 validation error detected: Value at \
                 'metricDataQueries.{position}.member.metricStat.metric.namespace' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 {QUOTED_PATTERN}"
            );
            let message = error_message(&body);
            assert_eq!(
                message, expected,
                "case {case:?} at position {position}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
