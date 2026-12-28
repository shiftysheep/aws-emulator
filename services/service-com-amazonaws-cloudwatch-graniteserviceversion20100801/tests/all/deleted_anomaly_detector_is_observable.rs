// SPDX-License-Identifier: CC0-1.0

//! What a client sees the moment `DeleteAnomalyDetector` answers, for a model an alarm's band is
//! drawn from.
//!
//! RULE under test: a delete takes effect in the call that makes it — "Deletes the specified
//! anomaly detection model from your account." (`DeleteAnomalyDetector`) — so the read that
//! follows it lists no model for what it named, whoever else references that metric; the model an
//! alarm whose `ThresholdMetricId` names a band needs is created again by that ALARM, separately
//! and a span after the delete
//! (`crate::state::anomaly_detector_deletions::BAND_MODEL_RECREATION_DELAY_SECS`), so the gap is
//! observable and the model that comes back is a new one carrying its own identifier.
//!
//! The reported case deleted the model of a metric an `ANOMALY_DETECTION_BAND` alarm cites and
//! found `DescribeAnomalyDetectors` still listing it, pending training, right after the 200: a
//! client could not tell the successful delete from a no-op.
//!
//! The rows differ along what the rule generalises over: WHICH form the delete names the model in
//! — its identifier, the single-metric structure, the flat metric members — how the alarm's band
//! reaches the metric (over the retrieval query, and through a math expression between the two),
//! the statistic the model folds the metric by, and whether any alarm cites the band at all (the
//! control, which must stay deleted).
//!
//! Nothing here waits out a fixed span, and nothing reads a clock: the read that follows the
//! delete must list nothing whenever it lands, and the re-creation is polled for until a generous
//! deadline. How WIDE the gap is, over both ends of the window, is pinned where the clock can be
//! handed to the store instead of waited for — the suite inside
//! `crate::state::anomaly_detector_deletions`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{build_router, call, ok};

/// How long the test keeps looking for the models the referencing alarms owe before calling them
/// missing. Generous on purpose: nothing asserted here is about how fast the host runs.
const UPKEEP_WAIT: Duration = Duration::from_secs(30);

/// How often it looks while waiting.
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// The namespace every metric of this suite lives in.
const NAMESPACE: &str = "Custom/DeleteIsObservable";

/// How a row's delete NAMES the model it deletes.
#[derive(Debug, Clone, Copy)]
enum DeletedBy {
    /// `AnomalyDetectorId`, which "specifies the unique identifier of the anomaly detector to
    /// delete" (`DeleteAnomalyDetectorInput$AnomalyDetectorId`).
    Identifier,
    /// The `SingleMetricAnomalyDetector` structure.
    Structure,
    /// The deprecated flat `Namespace`/`MetricName`/`Stat` members.
    FlatMembers,
}

/// One row: the metric whose model is deleted, the statistic it folds that metric by, how the
/// delete names it, the `Metrics` array of the alarm whose band is drawn from it (if any), and
/// whether an alarm therefore creates the model again.
struct Row {
    case: &'static str,
    metric: &'static str,
    stat: &'static str,
    deleted_by: DeletedBy,
    queries: Option<Value>,
    recreated: bool,
}

/// The query retrieving `metric` folded by `stat`, as a band's alarm states it.
fn retrieval(id: &str, metric: &str, stat: &str, returns: bool) -> Value {
    json!({
        "Id": id,
        "MetricStat": {
            "Metric": {"Namespace": NAMESPACE, "MetricName": metric},
            "Period": 60,
            "Stat": stat,
        },
        "ReturnData": returns,
    })
}

/// The rows, built here because two of them carry a query array.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a cited model deleted by its identifier",
            metric: "CitedById",
            stat: "Maximum",
            deleted_by: DeletedBy::Identifier,
            queries: Some(json!([
                retrieval("m1", "CitedById", "Maximum", true),
                {"Id": "ad1", "Expression": "ANOMALY_DETECTION_BAND(m1, 2)"},
            ])),
            recreated: true,
        },
        Row {
            case: "a cited model deleted by the single-metric structure, its band over an \
                   expression",
            metric: "CitedByStructure",
            stat: "Average",
            deleted_by: DeletedBy::Structure,
            queries: Some(json!([
                retrieval("m1", "CitedByStructure", "Average", true),
                {"Id": "e1", "Expression": "m1", "ReturnData": false},
                {"Id": "ad1", "Expression": "ANOMALY_DETECTION_BAND(e1, 3)"},
            ])),
            recreated: true,
        },
        Row {
            case: "a cited model deleted by the flat metric members",
            metric: "CitedByFlatMembers",
            stat: "Minimum",
            deleted_by: DeletedBy::FlatMembers,
            queries: Some(json!([
                retrieval("m1", "CitedByFlatMembers", "Minimum", true),
                {"Id": "ad1", "Expression": "ANOMALY_DETECTION_BAND(m1, 1)"},
            ])),
            recreated: true,
        },
        Row {
            case: "a model no alarm's band is drawn from",
            metric: "Uncited",
            stat: "Sum",
            deleted_by: DeletedBy::Identifier,
            queries: None,
            recreated: false,
        },
    ]
}

/// The request body that deletes `row`'s model in the form the row names.
fn delete_request(row: &Row, detector_id: &str) -> Value {
    match row.deleted_by {
        DeletedBy::Identifier => json!({"AnomalyDetectorId": detector_id}),
        DeletedBy::Structure => json!({
            "SingleMetricAnomalyDetector": {
                "Namespace": NAMESPACE,
                "MetricName": row.metric,
                "Stat": row.stat,
            },
        }),
        DeletedBy::FlatMembers => json!({
            "Namespace": NAMESPACE,
            "MetricName": row.metric,
            "Stat": row.stat,
        }),
    }
}

/// The models `DescribeAnomalyDetectors` reports for this suite's namespace: each metric against
/// the identifier of the model listed for it.
async fn listed_models(router: &MultiServiceRouter) -> Vec<(String, String)> {
    let listed = ok(
        router,
        "DescribeAnomalyDetectors",
        &json!({"Namespace": NAMESPACE}),
    )
    .await;
    listed["AnomalyDetectors"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|detector| {
            (
                detector["SingleMetricAnomalyDetector"]["MetricName"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                detector["AnomalyDetectorId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// Publish one datapoint for `metric`, which is what drives the alarm evaluations the clock has
/// made due.
async fn publish(router: &MultiServiceRouter, metric: &str) {
    ok(
        router,
        "PutMetricData",
        &json!({
            "Namespace": NAMESPACE,
            "MetricData": [{"MetricName": metric, "Value": 1.0, "Unit": "Count"}],
        }),
    )
    .await;
}

#[tokio::test]
async fn a_deleted_model_is_gone_until_the_alarm_that_cites_its_band_creates_another() {
    let router = build_router();
    let rows = rows();

    // Every row's model, created the way a caller creates one, and the identifier it carries —
    // which is what a delete naming the model by identifier names, and what tells the model that
    // comes back from the one that was deleted.
    let mut created: Vec<(&str, String)> = Vec::new();
    for row in &rows {
        let model = ok(
            &router,
            "PutAnomalyDetector",
            &json!({
                "SingleMetricAnomalyDetector": {
                    "Namespace": NAMESPACE,
                    "MetricName": row.metric,
                    "Stat": row.stat,
                },
            }),
        )
        .await;
        let id = model["AnomalyDetectorId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the model must report an identifier, got {model}",
                    row.case
                )
            })
            .to_string();
        created.push((row.metric, id));
    }

    // The alarms whose bands are drawn from those models.
    for (index, row) in rows.iter().enumerate() {
        let Some(queries) = row.queries.as_ref() else {
            continue;
        };
        ok(
            &router,
            "PutMetricAlarm",
            &json!({
                "AlarmName": format!("delete-is-observable-{index}"),
                "Metrics": queries,
                "ThresholdMetricId": "ad1",
                "ComparisonOperator": "GreaterThanUpperThreshold",
                "EvaluationPeriods": 1,
                "TreatMissingData": "missing",
                "ActionsEnabled": false,
            }),
        )
        .await;
    }

    // Every model deleted, each named in its row's own form.
    for (row, (_, detector_id)) in rows.iter().zip(created.iter()) {
        let (status, body) = call(
            &router,
            "DeleteAnomalyDetector",
            &delete_request(row, detector_id),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the model must be deletable, got {status} with {body}",
            row.case
        );
    }

    // The whole of the reported defect: the read that follows the deletes lists none of them,
    // whether or not an alarm's band is drawn from the metric. The gap an alarm's re-creation
    // waits out is what makes this read answer the same thing however fast the host is; the WIDTH
    // of that gap is pinned where the clock can be handed in, beside the rule itself
    // (`crate::state::anomaly_detector_deletions`'s own suite).
    let listed = listed_models(&router).await;
    assert!(
        listed.is_empty(),
        "every model of the namespace was deleted, so the read that follows must list none, got \
         {listed:?}"
    );

    // Past the window the referencing alarms create their models again, so the test looks until
    // every one it expects is listed or a generous deadline passes.
    let wanted: Vec<&str> = rows
        .iter()
        .filter(|row| row.recreated)
        .map(|row| row.metric)
        .collect();
    let deadline = Instant::now() + UPKEEP_WAIT;
    let listed = loop {
        for row in &rows {
            publish(&router, row.metric).await;
        }
        let listed = listed_models(&router).await;
        let all_back = wanted
            .iter()
            .all(|metric| listed.iter().any(|(named, _)| named == metric));
        if all_back || Instant::now() >= deadline {
            break listed;
        }
        ::tokio::time::sleep(LOOK_INTERVAL).await;
    };

    for (row, (_, deleted_id)) in rows.iter().zip(created.iter()) {
        let case = row.case;
        let back = listed.iter().find(|(metric, _)| metric == row.metric);
        assert_eq!(
            back.is_some(),
            row.recreated,
            "case {case:?}: expected the model to be listed again: {}, got {listed:?}",
            row.recreated
        );
        let Some((_, id)) = back else {
            continue;
        };
        assert_ne!(
            id, deleted_id,
            "case {case:?}: the model an alarm created again is a new model, so it carries an \
             identifier of its own, got {id:?} beside the deleted {deleted_id:?}"
        );
    }
}
