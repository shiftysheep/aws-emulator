// SPDX-License-Identifier: CC0-1.0

//! A published datum names each of its dimensions ONCE.
//!
//! The rule asserted here: **a `MetricDatum` whose `Dimensions` repeat a dimension NAME is
//! refused and nothing of the whole publish is stored** — a dimension "is a name/value pair that
//! is part of the identity of a metric. Because dimensions are part of the unique identifier for
//! a metric, whenever you add a unique name/value pair to one of your metrics, you are creating a
//! new variation of that metric." (`smithy_query(query="doc",shape="Dimension")`) — so a
//! dimension name is one coordinate of that identity and carries one value, and a datum stating
//! two values for one coordinate identifies no series CloudWatch could hold. The refusal is the
//! modelled parameter-value fault (`InvalidParameterValueException`, HTTP 400), and neither
//! `ListMetrics` nor a read of the series ever shows it.
//!
//! The rows differ along where in the list the repeat falls, how many dimensions the datum
//! carries, whether the repeated entries share a value, how many times a name repeats, and
//! whether the datum arrived on `MetricData` or inside an `EntityMetricData` entry — not along
//! the name of a metric or a dimension.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, call, error_code, error_message, now_secs, ok};

/// The namespace every datum below is published into.
const NAMESPACE: &str = "Custom/DimensionNames";

/// The error class a refused publish carries in the body of its answer.
const PARAMETER_VALUE: &str = "InvalidParameterValueException";

/// The sentence the refusal is made in: wholly fixed text, naming no dimension.
const REFUSAL: &str = "No metric may specify the same dimension name twice.";

/// One dimension, as the wire carries it.
fn dimension(name: &str, value: &str) -> Value {
    json!({"Name": name, "Value": value})
}

/// A publish of one datum for `metric` carrying `dimensions`.
fn publish(metric: &str, dimensions: Value) -> Value {
    json!({
        "Namespace": NAMESPACE,
        "MetricData": [{
            "MetricName": metric,
            "Timestamp": now_secs() - 60.0,
            "Value": 1.0,
            "Dimensions": dimensions,
        }],
    })
}

/// The metric names `ListMetrics` reports in this namespace.
async fn listed(router: &MultiServiceRouter) -> Vec<String> {
    let body = ok(router, "ListMetrics", &json!({"Namespace": NAMESPACE})).await;
    body.get("Metrics")
        .and_then(Value::as_array)
        .map(|metrics| {
            metrics
                .iter()
                .filter_map(|metric| metric.get("MetricName").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_datum_that_names_one_dimension_twice_is_refused_and_stores_nothing() {
    let router = build_router();

    // (case, the dimension list, whether the publish is accepted)
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "two values for one name",
            json!([
                dimension("Environment", "local"),
                dimension("Environment", "prod"),
            ]),
            false,
        ),
        (
            "the same name with the same value twice",
            json!([
                dimension("Environment", "prod"),
                dimension("Environment", "prod"),
            ]),
            false,
        ),
        (
            "a repeat at the end of a longer list",
            json!([
                dimension("Environment", "prod"),
                dimension("Service", "orders"),
                dimension("Shard", "a"),
                dimension("Service", "payments"),
            ]),
            false,
        ),
        (
            "one name three times",
            json!([
                dimension("Shard", "a"),
                dimension("Shard", "b"),
                dimension("Shard", "c"),
            ]),
            false,
        ),
        (
            "names differing only in case, which are different coordinates",
            json!([
                dimension("Environment", "prod"),
                dimension("environment", "local"),
            ]),
            true,
        ),
        (
            "one dimension",
            json!([dimension("Environment", "prod")]),
            true,
        ),
        (
            "several distinct names, two sharing a value",
            json!([
                dimension("Environment", "prod"),
                dimension("Service", "prod"),
                dimension("Shard", "a"),
            ]),
            true,
        ),
        ("no dimensions at all", json!([]), true),
    ];

    for (index, (case, dimensions, accepted)) in rows.iter().enumerate() {
        let metric = format!("Latency{index}");
        let (status, body) = call(
            &router,
            "PutMetricData",
            &publish(&metric, dimensions.clone()),
        )
        .await;
        let listed = listed(&router).await;
        if *accepted {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the publish to be accepted, got {status} with {body}"
            );
            assert!(
                listed.contains(&metric),
                "case {case:?}: an accepted publish must create the series, got {listed:?}"
            );
            continue;
        }
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, PARAMETER_VALUE),
            "case {case:?}: expected HTTP 400 {PARAMETER_VALUE}, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, REFUSAL,
            "case {case:?}: expected {REFUSAL:?}, got {message:?}"
        );
        assert!(
            !listed.contains(&metric),
            "case {case:?}: a refused publish must store no series, got {listed:?}"
        );
    }
}

#[tokio::test]
async fn a_repeated_dimension_name_fails_the_whole_batch_wherever_the_datum_arrived() {
    let router = build_router();
    let sound = dimension("Environment", "prod");
    let repeated = json!([
        dimension("Environment", "prod"),
        dimension("Environment", "local"),
    ]);

    // (case, the publish, the metric the sound datum of that publish names)
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "the second datum of the batch repeats a name",
            json!({
                "Namespace": NAMESPACE,
                "MetricData": [
                    {
                        "MetricName": "BatchSound",
                        "Timestamp": now_secs() - 60.0,
                        "Value": 1.0,
                        "Dimensions": [sound.clone()],
                    },
                    {
                        "MetricName": "BatchRepeated",
                        "Timestamp": now_secs() - 60.0,
                        "Value": 2.0,
                        "Dimensions": repeated.clone(),
                    },
                ],
            }),
            "BatchSound",
        ),
        (
            "the datum arrived inside an entity entry",
            json!({
                "Namespace": NAMESPACE,
                "StrictEntityValidation": true,
                "MetricData": [{
                    "MetricName": "EntitySound",
                    "Timestamp": now_secs() - 60.0,
                    "Value": 1.0,
                    "Dimensions": [sound.clone()],
                }],
                "EntityMetricData": [{
                    "Entity": {
                        "KeyAttributes": {
                            "Type": "Service",
                            "Name": "orders",
                            "Environment": "prod",
                        },
                    },
                    "MetricData": [{
                        "MetricName": "EntityRepeated",
                        "Timestamp": now_secs() - 60.0,
                        "Value": 2.0,
                        "Dimensions": repeated.clone(),
                    }],
                }],
            }),
            "EntitySound",
        ),
    ];

    for (case, request, sound_metric) in rows {
        let (status, body) = call(&router, "PutMetricData", &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, PARAMETER_VALUE),
            "case {case:?}: expected HTTP 400 {PARAMETER_VALUE}, got {status} with {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, REFUSAL,
            "case {case:?}: expected {REFUSAL:?}, got {message:?}"
        );
        // "Any validation error (for entity or metric data) will fail the entire request, and no
        // data will be ingested." (`PutMetricDataInput$StrictEntityValidation`) — so the sound
        // datum of the same call is not stored either.
        let listed = listed(&router).await;
        assert!(
            !listed.contains(&sound_metric.to_string()),
            "case {case:?}: a refused publish ingests none of its data, got {listed:?}"
        );
    }
}
