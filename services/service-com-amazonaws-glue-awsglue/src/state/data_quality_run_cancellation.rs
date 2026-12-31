// SPDX-License-Identifier: CC0-1.0

//! Stopping ONE data quality run of this account, whichever kind of run its `RunId` names.
//!
//! This service starts two kinds of data quality run — a rule recommendation run
//! ([`DataQualityRuleRecommendationRunEntry`]) and a ruleset evaluation run
//! ([`DataQualityRulesetEvaluationRunEntry`]) — and both are addressed by an id drawn from ONE
//! namespace: the same mint writes both ([`super::DATA_QUALITY_RUN_ID_PREFIX`]), so an id
//! identifies a run of this account before it identifies a kind of run. Neither cancel's
//! `RunId` is modelled as narrower than the other's (`HashString`, `@required`, `length
//! 1..255`, with no constraint naming a run type), so a cancel RESOLVES the id against the
//! account's whole registry of data quality runs and stops whatever run carries it; only an id
//! no run of ANY kind carries is the missing entity
//! ([`super::messages::data_quality_run_not_found`]).
//!
//! The stop itself belongs to the run: each kind moves into `STOPPING` and is owed `STOPPED`
//! one span later by its own `cancel`, and a run that has already reached a terminal status is
//! left exactly as it stands.

use super::*;

/// Which kind of data quality run an id resolved to, so a cancel can tell whether the run it
/// stopped is one the endpoint it arrived on reports on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataQualityRunKind {
    /// A run `StartDataQualityRuleRecommendationRun` recorded.
    RuleRecommendation,
    /// A run `StartDataQualityRulesetEvaluationRun` recorded.
    RulesetEvaluation,
}

/// What a cancel found and what it did: the run the `RunId` resolved to, across both kinds.
#[derive(Debug, Clone)]
pub struct CancelledDataQualityRun {
    /// The kind of run the id named.
    pub kind: DataQualityRunKind,
    /// The run's own id, as it is stored.
    pub id: String,
    /// The status the cancel left the run in — the transient `STOPPING` of a run it asked to
    /// stop, or the terminal status an already-finished run keeps — which is the status the
    /// single-run read of that run reports at the same instant.
    pub status: String,
    /// Whether the run was still in flight, i.e. this cancel is what moved it.
    pub stopping: bool,
}

impl ComAmazonawsGlueAwsglueState {
    /// Stop the data quality run this account holds under `run_id`, whichever kind of run that
    /// is, and answer what the cancel found; `None` when no run of either kind carries the id.
    ///
    /// Everything the clock already owed the stored runs of BOTH kinds is materialised first,
    /// so a run the clock has already finished is not moved into `STOPPING` afterwards. The
    /// recommendation registry is consulted before the evaluation one only because the id can
    /// be in at most one of them: one namespace, one run per id.
    pub fn cancel_data_quality_run(
        &mut self,
        run_id: &str,
        now: SystemTime,
    ) -> Option<CancelledDataQualityRun> {
        self.settle_due_data_quality_rule_recommendation_runs(now);
        self.settle_due_data_quality_ruleset_evaluation_runs(now);
        if let Some(run) = self.data_quality_rule_recommendation_run_mut(run_id) {
            let stopping = run.cancel(now);
            return Some(CancelledDataQualityRun {
                kind: DataQualityRunKind::RuleRecommendation,
                id: run.id.clone(),
                status: run.status.clone(),
                stopping,
            });
        }
        let run = self.data_quality_ruleset_evaluation_run_mut(run_id)?;
        let stopping = run.cancel(now);
        Some(CancelledDataQualityRun {
            kind: DataQualityRunKind::RulesetEvaluation,
            id: run.id.clone(),
            status: run.status.clone(),
            stopping,
        })
    }
}
