// SPDX-License-Identifier: CC0-1.0

//! The coordinates of an anomaly detection model's identity that NO sibling suite covers: the
//! account a series belongs to, a dimension value's case, and a metric-math model's expression.
//!
//! The rule under test: **a write of an anomaly detection model acts on the model whose identity
//! it names — the account the series belongs to, its namespace, its metric name, its dimension SET
//! and its statistic, or the queries of a metric-math model — so two writes naming one identity are
//! one model reported under one identifier ("The unique identifier of the anomaly detector that you
//! created or updated.", `PutAnomalyDetectorOutput$AnomalyDetectorId`), and two writes naming
//! different identities are two models with two identifiers.** What configures how a model is
//! TRAINED is not part of that identity: "The configuration specifies details about how the anomaly
//! detection model is to be trained" (`PutAnomalyDetectorInput$Configuration`) and "Use this object
//! to include parameters to provide information about your metric to CloudWatch to help it build
//! more accurate anomaly detection models." (`PutAnomalyDetectorInput$MetricCharacteristics`)
//! describe the model, not the series it watches.
//!
//! The spellings that suite `anomaly_detectors.rs`
//! (`one_metric_and_statistic_is_one_model_however_the_request_spells_it`) already owns — the
//! deprecated flat members against the structure, a dimension list reordered, a training
//! configuration added — are NOT restated here, nor are the identity coordinates
//! `anomaly_detector_identity.rs` owns (`two_models_of_one_store_carry_two_identifiers`: another
//! statistic, another dimension, another metric name) or the repeat-write property
//! `anomaly_detector_id_form.rs` owns. What is left to no suite, and is what the rows below are,
//! is the rest of the class: the ACCOUNT as a spelling of one identity ("If you omit this
//! parameter, the current account is used.", `SingleMetricAnomalyDetector$AccountId`) and as a
//! coordinate that tells two models apart, the metric characteristics as a property that is not
//! identity, a dimension VALUE's case ("Dimension names and values are case sensitive",
//! `smithy_query(query="doc", shape="com.amazonaws.cloudwatch#Dimension")`), and a metric-math
//! model's expression as a coordinate of its own.
//!
//! Each row is a PAIR of writes, and both halves of the rule are asserted where a client meets
//! them: through the write's own answer, the listing, the identifier filter and the delete.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::anomaly_detector_id_form::{described_by_ids, described_ids, put_detector};
use crate::harness::{build_router, call};

/// The namespace every metric of this suite lives in.
const NAMESPACE: &str = "MyApp/DetectorSpellings";

/// The account the caller's own requests are signed as, which is the account a series whose write
/// named none belongs to. Local because the sibling suites that read it keep their own copy of the
/// same one-line wrapper and none of them exports it.
fn caller_account() -> String {
    engine::emulator_account_id().to_string()
}

/// A `PutAnomalyDetector` body naming a single metric through the modelled structure.
fn structure(detector: Value) -> Value {
    json!({"SingleMetricAnomalyDetector": detector})
}

/// A metric-math write whose designated query is `expression`.
///
/// Local rather than the sibling suite's builder: that one fixes the expression and varies the
/// metric, and the row below needs the opposite — one metric, two expressions.
fn metric_math(expression: &str) -> Value {
    json!({"MetricMathAnomalyDetector": {"MetricDataQueries": [
        {
            "Id": "m1",
            "MetricStat": {
                "Metric": {"Namespace": NAMESPACE, "MetricName": "MathInput"},
                "Period": 300,
                "Stat": "Average",
            },
            "ReturnData": false,
        },
        {"Id": "ad1", "Expression": expression, "ReturnData": true},
    ]}})
}

/// Two writes, and whether the identity they name is the same one.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The first write's request body.
    first: Value,
    /// The second write's request body.
    second: Value,
    /// Whether the two name ONE model: true for two spellings of one identity, false for two
    /// identities.
    one_model: bool,
}

/// The pairs this suite is written over: the spellings of one identity first, then the coordinates
/// that make two identities of it.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the caller's own account named where the first write left it out",
            first: structure(json!({
                "Namespace": NAMESPACE,
                "MetricName": "Throughput",
                "Stat": "p99",
            })),
            second: structure(json!({
                "AccountId": caller_account(),
                "Namespace": NAMESPACE,
                "MetricName": "Throughput",
                "Stat": "p99",
            })),
            one_model: true,
        },
        Row {
            case: "metric characteristics added by the second write",
            first: structure(json!({
                "Namespace": NAMESPACE,
                "MetricName": "Spikes",
                "Stat": "Minimum",
            })),
            second: json!({
                "SingleMetricAnomalyDetector": {
                    "Namespace": NAMESPACE,
                    "MetricName": "Spikes",
                    "Stat": "Minimum",
                },
                "MetricCharacteristics": {"PeriodicSpikes": true},
            }),
            one_model: true,
        },
        Row {
            case: "a dimension value differing only in case",
            first: structure(json!({
                "Namespace": NAMESPACE,
                "MetricName": "Retried",
                "Dimensions": [{"Name": "Service", "Value": "checkout"}],
                "Stat": "Average",
            })),
            second: structure(json!({
                "Namespace": NAMESPACE,
                "MetricName": "Retried",
                "Dimensions": [{"Name": "Service", "Value": "Checkout"}],
                "Stat": "Average",
            })),
            one_model: false,
        },
        Row {
            case: "a series of another account",
            first: structure(json!({
                "Namespace": NAMESPACE,
                "MetricName": "Shared",
                "Stat": "Average",
            })),
            second: structure(json!({
                "AccountId": "123456789012",
                "Namespace": NAMESPACE,
                "MetricName": "Shared",
                "Stat": "Average",
            })),
            one_model: false,
        },
        Row {
            case: "a metric-math expression of its own",
            first: metric_math("m1 * 2"),
            second: metric_math("m1 * 3"),
            one_model: false,
        },
    ]
}

/// Delete the model `id` names, requiring the 200 a delete of a model that is there answers.
async fn delete_by_id(router: &MultiServiceRouter, id: &str, case: &str) {
    let (status, body) = call(
        router,
        "DeleteAnomalyDetector",
        &json!({"AnomalyDetectorId": id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a model is deleted by the identifier its write reported, got {body}"
    );
}

#[tokio::test]
async fn two_spellings_of_one_identity_are_one_model_under_one_identifier() {
    for row in rows().into_iter().filter(|row| row.one_model) {
        let router = build_router();
        let (first, _, _) = put_detector(&router, &row.first, row.case).await;
        let (second, _, _) = put_detector(&router, &row.second, row.case).await;

        assert_eq!(
            second, first,
            "case {:?}: both writes name one model, so the second reports the identifier the \
             first did",
            row.case
        );
        let listed = described_ids(&router).await;
        assert_eq!(
            listed,
            vec![first.clone()],
            "case {:?}: expected the one model under {first:?}, got {listed:?}",
            row.case
        );
        let found = described_by_ids(&router, std::slice::from_ref(&first)).await;
        assert_eq!(
            found,
            vec![first.clone()],
            "case {:?}: the identifier both writes reported names that model, got {found:?}",
            row.case
        );

        // And it is the model's whole handle: the delete by it leaves the store empty, so neither
        // write left a second model behind for a later caller to find.
        delete_by_id(&router, &first, row.case).await;
        let remaining = described_ids(&router).await;
        assert!(
            remaining.is_empty(),
            "case {:?}: one model was written, so deleting {first:?} empties the store, got \
             {remaining:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn two_identities_are_two_models_under_two_identifiers() {
    for row in rows().into_iter().filter(|row| !row.one_model) {
        let router = build_router();
        let (first, _, _) = put_detector(&router, &row.first, row.case).await;
        let (second, _, _) = put_detector(&router, &row.second, row.case).await;

        assert_ne!(
            second, first,
            "case {:?}: the two writes name two models, so they report two identifiers",
            row.case
        );
        let mut expected = vec![first.clone(), second.clone()];
        expected.sort();
        let mut listed = described_ids(&router).await;
        listed.sort();
        assert_eq!(
            listed, expected,
            "case {:?}: expected both models listed, got {listed:?}",
            row.case
        );
        for id in [&first, &second] {
            let found = described_by_ids(&router, std::slice::from_ref(id)).await;
            assert_eq!(
                found,
                vec![id.clone()],
                "case {:?}: {id:?} names its own model and no other, got {found:?}",
                row.case
            );
        }

        // Each identifier reaches ONE of them: the delete by the first leaves the second model
        // standing, under the identifier its own write reported.
        delete_by_id(&router, &first, row.case).await;
        let remaining = described_ids(&router).await;
        assert_eq!(
            remaining,
            vec![second.clone()],
            "case {:?}: deleting {first:?} removes that model only, got {remaining:?}",
            row.case
        );
    }
}
