// SPDX-License-Identifier: CC0-1.0

//! Deleting an anomaly detection model, and the window that delete opens before an alarm whose
//! threshold is drawn from the model's band may create one again.
//!
//! "Deletes the specified anomaly detection model from your account." (`DeleteAnomalyDetector`)
//! — the model is GONE when the call answers, so the very next read of the models this store
//! holds does not list it. An alarm that cites the band is a standing requirement for a model of
//! that metric ([`super::ComAmazonawsCloudwatchGraniteserviceversion20100801State::create_band_models`]),
//! so such a model does come back; what this module fixes is that it comes back on the ALARM's
//! own schedule, a span after the delete, rather than inside the delete's own round trip. That is
//! what gives a client the observable gap the service has: a delete it can tell from a no-op, and
//! a re-created model it can tell from the one it replaced (the model that comes back is a new
//! one, with its own identifier, pending training).
//!
//! One entry point for both halves ([`ComAmazonawsCloudwatchGraniteserviceversion20100801State::delete_anomaly_detector`]),
//! so a delete cannot drop a model without opening the window, and the window is read wherever an
//! alarm would create a band's model.

use super::ComAmazonawsCloudwatchGraniteserviceversion20100801State;

/// How long after a delete an alarm that cites the band may create the model again.
///
/// A live alarm whose threshold is a band re-creates the model it is drawn from separately and
/// asynchronously, so the delete and that re-creation are two events with an observable gap
/// between them rather than one call. CloudWatch publishes no duration for the gap, so the span
/// is the emulator's own compression of it — the span this project gives a transition the clock
/// owes ([`super::alarm_evaluation::WRITE_EVALUATION_DELAY_SECS`]) — and it is never slept on:
/// the instant is stored and the first evaluation at or after it is what puts the model back.
pub const BAND_MODEL_RECREATION_DELAY_SECS: f64 = super::alarm_evaluation::WRITE_EVALUATION_DELAY_SECS;

impl ComAmazonawsCloudwatchGraniteserviceversion20100801State {
    /// Delete the model held under `detector_key` and open the window before an alarm may create
    /// one for the same metric again — `true` when a model really was held there.
    ///
    /// The one place a model is deleted, so the removal and the window cannot come apart.
    pub fn delete_anomaly_detector(&mut self, detector_key: &str, now_secs: f64) -> bool {
        if self.anomaly_detectors.remove(detector_key).is_none() {
            return false;
        }
        // Every window this store has already left behind is dropped as this one opens, so what
        // the map holds is the windows of the deletes of the last
        // [`BAND_MODEL_RECREATION_DELAY_SECS`] and nothing older.
        self.band_model_recreations_due
            .retain(|_, due_secs| *due_secs > now_secs);
        self.band_model_recreations_due.insert(
            detector_key.to_string(),
            now_secs + BAND_MODEL_RECREATION_DELAY_SECS,
        );
        true
    }

    /// Whether a delete still withholds the model an alarm's band would be drawn from at
    /// `now_secs`: `true` for as long as that window stands.
    #[must_use]
    pub fn band_model_recreation_withheld(&self, detector_key: &str, now_secs: f64) -> bool {
        self.band_model_recreations_due
            .get(detector_key)
            .is_some_and(|due_secs| now_secs < *due_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        Metric, MetricAlarm, MetricDataQuery, MetricStat, SingleMetricAnomalyDetector,
    };

    /// The series the models of these cases watch.
    const NAMESPACE: &str = "Custom/AnomalyDetectorDeletions";
    const METRIC: &str = "Watched";
    const OTHER_METRIC: &str = "Unwatched";
    const STAT: &str = "Maximum";

    /// One instant to count the windows from — any instant, since nothing here reads a clock.
    const DELETED_AT: f64 = 1_700_000_000.0;

    /// The identity of the model watching `metric`, which is what the store keys it by.
    fn detector_form(metric: &str) -> super::super::AnomalyDetectorForm {
        super::super::AnomalyDetectorForm::SingleMetric(SingleMetricAnomalyDetector {
            account_id: None,
            namespace: Some(NAMESPACE.to_string()),
            metric_name: Some(metric.to_string()),
            dimensions: None,
            stat: Some(STAT.to_string()),
        })
    }

    /// A store holding one model for `metric`, as a write that creates one leaves it, and the key
    /// it is held under.
    fn store_with_model(
        metric: &str,
    ) -> (
        ComAmazonawsCloudwatchGraniteserviceversion20100801State,
        String,
    ) {
        let mut store = ComAmazonawsCloudwatchGraniteserviceversion20100801State::default();
        let form = detector_form(metric);
        let key = form.detector_key();
        store.anomaly_detectors.insert(
            key.clone(),
            super::super::StoredAnomalyDetector::created(
                &form,
                None,
                None,
                super::super::minted_anomaly_detector_id(),
                DELETED_AT,
            ),
        );
        (store, key)
    }

    /// An alarm whose threshold is the band drawn from `metric`: the retrieval query and the
    /// `ANOMALY_DETECTION_BAND` the threshold designates
    /// (`PutMetricAlarmInput$ThresholdMetricId`).
    fn band_alarm(metric: &str) -> MetricAlarm {
        MetricAlarm {
            metrics: Some(vec![
                MetricDataQuery {
                    id: "m1".to_string(),
                    metric_stat: Some(MetricStat {
                        metric: Metric {
                            namespace: Some(NAMESPACE.to_string()),
                            metric_name: Some(metric.to_string()),
                            dimensions: None,
                        },
                        period: 60,
                        stat: STAT.to_string(),
                        unit: None,
                    }),
                    return_data: Some(true),
                    ..MetricDataQuery::default()
                },
                MetricDataQuery {
                    id: "ad1".to_string(),
                    expression: Some("ANOMALY_DETECTION_BAND(m1, 2)".to_string()),
                    ..MetricDataQuery::default()
                },
            ]),
            threshold_metric_id: Some("ad1".to_string()),
            ..MetricAlarm::default()
        }
    }

    /// RULE: the delete drops the model in the call that makes it, and an alarm that cites the
    /// metric's band creates one again only once the window that delete opened has passed.
    ///
    /// The rows differ along the instant the alarm's evaluation runs at — what the rule
    /// generalises over — including both ends of the window and one step inside each. The clock
    /// is handed to the store, so nothing here waits for one or reads one.
    #[test]
    fn an_alarm_creates_the_model_again_only_once_the_delete_window_has_passed() {
        let rows: [(&str, f64, bool); 5] = [
            ("the instant of the delete", 0.0, false),
            (
                "halfway through the window",
                BAND_MODEL_RECREATION_DELAY_SECS / 2.0,
                false,
            ),
            (
                "one step inside the window",
                BAND_MODEL_RECREATION_DELAY_SECS - 0.001,
                false,
            ),
            (
                "the instant the window closes",
                BAND_MODEL_RECREATION_DELAY_SECS,
                true,
            ),
            (
                "well past the window",
                BAND_MODEL_RECREATION_DELAY_SECS * 10.0,
                true,
            ),
        ];
        for (case, offset, created_again) in rows {
            let (mut store, key) = store_with_model(METRIC);
            assert!(
                store.delete_anomaly_detector(&key, DELETED_AT),
                "case {case:?}: the model the store holds must be deletable"
            );
            assert!(
                !store.anomaly_detectors.contains_key(&key),
                "case {case:?}: the delete must drop the model in the call that makes it, got {:?}",
                store.anomaly_detectors.keys().collect::<Vec<_>>()
            );
            store.create_band_models(&band_alarm(METRIC), DELETED_AT + offset);
            let back = store.anomaly_detectors.contains_key(&key);
            assert_eq!(
                back, created_again,
                "case {case:?}: expected the alarm to have created the model again: \
                 {created_again}, got {back}"
            );
        }
    }

    /// RULE (the other half): nothing but an alarm's OWN band puts a model back, so a model no
    /// alarm's threshold is drawn from stays deleted however long after the window it is.
    ///
    /// The rows differ along what the evaluated alarm's threshold is: the band of ANOTHER metric,
    /// and a numeric threshold, which names no band at all.
    #[test]
    fn a_model_no_alarms_band_is_drawn_from_stays_deleted() {
        let rows: [(&str, MetricAlarm); 2] = [
            ("an alarm whose band is drawn from another metric", band_alarm(OTHER_METRIC)),
            ("an alarm whose threshold is a number", MetricAlarm::default()),
        ];
        for (case, alarm) in rows {
            let (mut store, key) = store_with_model(METRIC);
            assert!(
                store.delete_anomaly_detector(&key, DELETED_AT),
                "case {case:?}: the model the store holds must be deletable"
            );
            store.create_band_models(&alarm, DELETED_AT + BAND_MODEL_RECREATION_DELAY_SECS * 10.0);
            assert!(
                !store.anomaly_detectors.contains_key(&key),
                "case {case:?}: the deleted model must stay deleted, got {:?}",
                store.anomaly_detectors.keys().collect::<Vec<_>>()
            );
        }
    }
}
