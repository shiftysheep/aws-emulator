// SPDX-License-Identifier: CC0-1.0

//! How far each update submitted against a proxy has got, as this service reports it.
//!
//! `UpdateProxyConfiguration` records one [`super::ProxyUpdate`] per call and the record
//! holds only what that call is a fact about: its id, its type and the instant it was
//! submitted. Everything a read reports ABOUT its progress is DERIVED from those facts and
//! the clock, for the reason the proxy's own status is ([`super::Proxy::status`]): the
//! update goes on propagating whether or not anybody calls again, so a read materialises
//! only what the clock already owes it and writes nothing.
//!
//! The two statuses the model carries are two stages of one propagation:
//!
//! * `validationStatus` — "an update is valid once it is successfully applied to at least
//!   one proxy node", so it turns `valid` when the FIRST node has it, one
//!   [`super::PROXY_READY_AFTER`] after the update was submitted;
//! * `propagationStatus` — "whether the configuration submitted with the update was applied
//!   to all proxy nodes", so it turns `complete` one span after that again, the remaining
//!   nodes following the first.
//!
//! A newer update overtakes an older one that has not finished: `skipped` is "a newer update
//! replaced this update before it was applied to all proxy nodes", so an update another was
//! submitted on top of before its own propagation fell due stops where it was — it never
//! completes, and `completedAt` stays absent, which is what the model says of an update that
//! is `in-progress` or `skipped`.

use std::time::SystemTime;

use super::{as_timestamp, Proxy, ProxyUpdate, PROXY_READY_AFTER};
use crate::ops::types::ProxyUpdateSummary;

/// `ProxyUpdateValidationStatus`'s `not-validated`: "no proxy node has applied or rejected
/// the configuration"
/// (`smithy_query(query="shape",shape="ProxyUpdateValidationStatus")`).
pub const UPDATE_NOT_VALIDATED: &str = "not-validated";

/// `valid`: "the configuration was successfully applied to at least one proxy node".
pub const UPDATE_VALID: &str = "valid";

/// `ProxyUpdatePropagationStatus`'s `in-progress`: "the configuration is being applied to the
/// proxy nodes" (`smithy_query(query="shape",shape="ProxyUpdatePropagationStatus")`).
pub const UPDATE_IN_PROGRESS: &str = "in-progress";

/// `complete`: "the configuration was applied to all proxy nodes".
pub const UPDATE_COMPLETE: &str = "complete";

/// `skipped`: "a newer update replaced this update before it was applied to all proxy
/// nodes".
pub const UPDATE_SKIPPED: &str = "skipped";

/// How far one update has got, as of the instant it is read at: the two statuses the model
/// reports and the instants each of them became true, absent exactly while it is not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyUpdateProgress {
    /// `ProxyUpdateValidationStatus`.
    pub validation_status: &'static str,
    /// `ProxyUpdatePropagationStatus`.
    pub propagation_status: &'static str,
    /// When the update was first applied to a proxy node, "absent until the update is
    /// valid".
    pub validated_at: Option<SystemTime>,
    /// When propagation finished, "absent while the update is `in-progress` or `skipped`".
    pub completed_at: Option<SystemTime>,
}

impl ProxyUpdate {
    /// The update `update_id` of type `update_type`, as submitted at `now`.
    ///
    /// Only the submission is stored: both instants its progress is read against are derived
    /// from it ([`ProxyUpdate::valid_due`], [`ProxyUpdate::propagated_due`]), so an update
    /// cannot hold a schedule that disagrees with when it was submitted.
    pub fn submitted(update_id: String, update_type: String, now: SystemTime) -> Self {
        Self {
            update_id,
            update_type,
            submitted_at: now,
        }
    }

    /// When the first proxy node has this update's configuration, which is when it becomes
    /// `valid`.
    pub fn valid_due(&self) -> SystemTime {
        self.submitted_at + PROXY_READY_AFTER
    }

    /// When every proxy node has it, which is when propagation is `complete`: the nodes that
    /// follow the first take one more span.
    pub fn propagated_due(&self) -> SystemTime {
        self.valid_due() + PROXY_READY_AFTER
    }

    /// How far this update has got at `now`, given that the next update against the same
    /// proxy was submitted at `superseded_at` (`None` when it is the proxy's newest).
    ///
    /// A newer update replaces this one only while this one is still propagating: one
    /// submitted at or after this update's propagation fell due replaces nothing, because
    /// every node already had this configuration.
    pub fn progress(&self, now: SystemTime, superseded_at: Option<SystemTime>) -> ProxyUpdateProgress {
        // The instant this update stopped progressing, if it ever did: progress it had
        // not made by then it never makes.
        let replaced_at = superseded_at.filter(|at| *at < self.propagated_due());
        let (reached, propagation_status, completed_at) = match replaced_at {
            Some(at) => (at, UPDATE_SKIPPED, None),
            None if self.propagated_due() <= now => (
                now,
                UPDATE_COMPLETE,
                Some(self.propagated_due()),
            ),
            None => (now, UPDATE_IN_PROGRESS, None),
        };
        let validated = self.valid_due() <= reached;
        ProxyUpdateProgress {
            validation_status: match validated {
                true => UPDATE_VALID,
                false => UPDATE_NOT_VALIDATED,
            },
            propagation_status,
            validated_at: validated.then(|| self.valid_due()),
            completed_at,
        }
    }

    /// The stored update as the `ProxyUpdateSummary` `ListProxyUpdates` reports, read at
    /// `now` against the next update's submission.
    pub fn to_summary(
        &self,
        now: SystemTime,
        superseded_at: Option<SystemTime>,
    ) -> ProxyUpdateSummary {
        let progress = self.progress(now, superseded_at);
        ProxyUpdateSummary {
            update_id: self.update_id.clone(),
            r#type: self.update_type.clone(),
            validation_status: progress.validation_status.to_string(),
            propagation_status: progress.propagation_status.to_string(),
            submitted_at: as_timestamp(self.submitted_at),
            validated_at: progress.validated_at.map(as_timestamp),
            completed_at: progress.completed_at.map(as_timestamp),
        }
    }
}

/// How wide the inverted submission instant of a page key is written: a `u128` of
/// nanoseconds never needs more digits than [`u128::MAX`] has, so every key is the same
/// width and they compare digit by digit.
const SUBMITTED_KEY_WIDTH: usize = 39;

/// The key an update is paged — and so ordered, and resumed — by.
///
/// "Lists the updates for the specified proxy, most recently submitted first", and
/// [`super::page`] walks its keys in ascending order, so the key carries the submission
/// instant INVERTED: the later the update was submitted, the smaller its key. The id follows
/// it, so two updates submitted inside the same nanosecond still have distinct keys and a
/// page can resume between them.
pub fn update_page_key(update: &ProxyUpdate) -> String {
    let nanos = update
        .submitted_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let inverted = u128::MAX - nanos;
    let update_id = &update.update_id;
    format!("{inverted:0width$}:{update_id}", width = SUBMITTED_KEY_WIDTH)
}

impl Proxy {
    /// Every update submitted against this proxy as the summaries `ListProxyUpdates` pages,
    /// keyed by [`update_page_key`] — so the map's own key order is "most recently submitted
    /// first" and an opaque `nextToken` resumes a page within it.
    ///
    /// Each summary is derived from the stored submission and the clock; nothing is written.
    pub fn update_summaries(
        &self,
        now: SystemTime,
    ) -> ::std::collections::BTreeMap<String, ProxyUpdateSummary> {
        self.updates
            .values()
            .map(|update| {
                (
                    update_page_key(update),
                    update.to_summary(now, self.superseded_at(update)),
                )
            })
            .collect()
    }

    /// When the next update after `update` was submitted against this proxy — the earliest
    /// submission strictly later than its own — or `None` when it is the newest this proxy
    /// holds.
    fn superseded_at(&self, update: &ProxyUpdate) -> Option<SystemTime> {
        self.updates
            .values()
            .map(|held| held.submitted_at)
            .filter(|submitted_at| *submitted_at > update.submitted_at)
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    use super::super::UPDATE_TYPE_CONFIGURATION;
    use crate::ops::types::{
        PROXY_UPDATE_PROPAGATION_STATUS_VALUES, PROXY_UPDATE_VALIDATION_STATUS_VALUES,
    };

    /// The instant the updates below are submitted around.
    fn epoch() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// An update submitted `after` the base instant.
    fn update(id: &str, after: Duration) -> ProxyUpdate {
        ProxyUpdate::submitted(
            id.to_string(),
            UPDATE_TYPE_CONFIGURATION.to_string(),
            epoch() + after,
        )
    }

    /// RULE: an update's two statuses are read against the clock — the first node has it one
    /// span after it was submitted (`valid`), every node one span after that (`complete`) —
    /// and each instant is reported exactly when the status it belongs to is reached.
    #[test]
    fn an_updates_progress_is_read_against_the_clock() {
        let submitted = update("update-1", Duration::ZERO);
        // The rows span the two spans the stages fall due over: the instant it was
        // submitted, inside the first span, the instant validation falls due, between the
        // two, the instant propagation falls due, and well past it.
        let rows: &[(&str, Duration, &str, &str)] = &[
            (
                "the instant it was submitted",
                Duration::ZERO,
                UPDATE_NOT_VALIDATED,
                UPDATE_IN_PROGRESS,
            ),
            (
                "inside the first span",
                PROXY_READY_AFTER / 2,
                UPDATE_NOT_VALIDATED,
                UPDATE_IN_PROGRESS,
            ),
            (
                "the instant validation falls due",
                PROXY_READY_AFTER,
                UPDATE_VALID,
                UPDATE_IN_PROGRESS,
            ),
            (
                "between the two",
                PROXY_READY_AFTER + PROXY_READY_AFTER / 2,
                UPDATE_VALID,
                UPDATE_IN_PROGRESS,
            ),
            (
                "the instant propagation falls due",
                PROXY_READY_AFTER * 2,
                UPDATE_VALID,
                UPDATE_COMPLETE,
            ),
            (
                "well past it",
                PROXY_READY_AFTER * 2 + Duration::from_secs(3_600),
                UPDATE_VALID,
                UPDATE_COMPLETE,
            ),
        ];
        for (case, read_after, validation, propagation) in rows {
            let progress = submitted.progress(epoch() + *read_after, None);
            assert_eq!(
                (progress.validation_status, progress.propagation_status),
                (*validation, *propagation),
                "case {case:?}: expected {validation}/{propagation}, got {progress:?}"
            );
            assert_eq!(
                progress.validated_at.is_some(),
                *validation == UPDATE_VALID,
                "case {case:?}: validatedAt is reported exactly once the update is valid, got \
                 {progress:?}"
            );
            assert_eq!(
                progress.completed_at.is_some(),
                *propagation == UPDATE_COMPLETE,
                "case {case:?}: completedAt is reported exactly once propagation completed, \
                 got {progress:?}"
            );
            if let Some(validated_at) = progress.validated_at {
                assert_eq!(
                    validated_at,
                    submitted.valid_due(),
                    "case {case:?}: expected validatedAt at the instant the first node had \
                     it, got {progress:?}"
                );
            }
            if let Some(completed_at) = progress.completed_at {
                assert_eq!(
                    completed_at,
                    submitted.propagated_due(),
                    "case {case:?}: expected completedAt at the instant every node had it, \
                     got {progress:?}"
                );
            }
        }
    }

    /// RULE: an update a newer one was submitted on top of before its own propagation fell
    /// due is `skipped` and never reports a `completedAt`, keeping whatever validation it
    /// had reached; one submitted on top of it afterwards replaces nothing.
    #[test]
    fn a_newer_update_skips_one_that_had_not_propagated() {
        let submitted = update("update-1", Duration::ZERO);
        // The rows span when the newer update arrives relative to this one's two stages.
        let rows: &[(&str, Duration, &str, &str)] = &[
            (
                "before validation fell due",
                PROXY_READY_AFTER / 2,
                UPDATE_NOT_VALIDATED,
                UPDATE_SKIPPED,
            ),
            (
                "between the two stages",
                PROXY_READY_AFTER + PROXY_READY_AFTER / 2,
                UPDATE_VALID,
                UPDATE_SKIPPED,
            ),
            (
                "the instant propagation fell due",
                PROXY_READY_AFTER * 2,
                UPDATE_VALID,
                UPDATE_COMPLETE,
            ),
            (
                "well after propagation",
                PROXY_READY_AFTER * 4,
                UPDATE_VALID,
                UPDATE_COMPLETE,
            ),
        ];
        for (case, newer_after, validation, propagation) in rows {
            // Read long after both, so only the newer submission can hold progress back.
            let read_at = epoch() + Duration::from_secs(86_400);
            let progress = submitted.progress(read_at, Some(epoch() + *newer_after));
            assert_eq!(
                (progress.validation_status, progress.propagation_status),
                (*validation, *propagation),
                "case {case:?}: expected {validation}/{propagation}, got {progress:?}"
            );
            assert_eq!(
                progress.completed_at.is_some(),
                *propagation == UPDATE_COMPLETE,
                "case {case:?}: completedAt is absent while the update is skipped, got \
                 {progress:?}"
            );
        }
    }

    /// RULE: every status an update reports is a value its enum accepts on the wire.
    #[test]
    fn every_reported_status_is_a_modelled_value() {
        let submitted = update("update-1", Duration::ZERO);
        for (case, read_after, superseded_after) in [
            ("still propagating", Duration::ZERO, None),
            ("valid, still propagating", PROXY_READY_AFTER, None),
            ("propagated", PROXY_READY_AFTER * 2, None),
            (
                "skipped",
                PROXY_READY_AFTER * 4,
                Some(PROXY_READY_AFTER / 2),
            ),
        ] {
            let progress = submitted.progress(
                epoch() + read_after,
                superseded_after.map(|after| epoch() + after),
            );
            assert!(
                PROXY_UPDATE_VALIDATION_STATUS_VALUES.contains(&progress.validation_status),
                "case {case:?}: expected a modelled validation status, got {:?}",
                progress.validation_status
            );
            assert!(
                PROXY_UPDATE_PROPAGATION_STATUS_VALUES.contains(&progress.propagation_status),
                "case {case:?}: expected a modelled propagation status, got {:?}",
                progress.propagation_status
            );
        }
    }

    /// RULE: the updates are keyed most recently submitted first, so paging them in key
    /// order walks the history newest to oldest however the ids sort.
    #[test]
    fn page_keys_order_the_newest_update_first() {
        // Ids whose own order is the REVERSE of the submission order, so a key that ordered
        // by the id would fail here, followed by a pair submitted inside the same nanosecond,
        // which the id alone separates.
        let newest_first = [
            update("zzz", Duration::from_secs(30)),
            update("mmm", Duration::from_secs(10)),
            update("aaa", Duration::ZERO),
            update("aab", Duration::ZERO),
        ];
        for pair in newest_first.windows(2) {
            let (newer, older) = (&pair[0], &pair[1]);
            assert!(
                update_page_key(newer) < update_page_key(older),
                "case {:?} before {:?}: expected the newer update's key to sort first, got \
                 {:?} and {:?}",
                newer.update_id,
                older.update_id,
                update_page_key(newer),
                update_page_key(older)
            );
        }
    }
}
