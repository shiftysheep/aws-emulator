// SPDX-License-Identifier: CC0-1.0

//! The `ClusterStatus$StateChangeReason` of a cluster that is UP.
//!
//! One concern of this service's state, split out of [`super`]: "the reason for the cluster
//! status change" (`ClusterStatus$StateChangeReason` doc) is what a cluster records on each
//! transition it makes, so that a client reading it is told why the cluster reports the state
//! it reports. Every shutdown this service brings records its own where it is started — the
//! queue having run ([`super::CLUSTER_STEPS_COMPLETED_REASON`]), a caller's request, an idle
//! window, a bootstrap action, a step's `ActionOnFailure`, a reference the launch named that
//! did not resolve — and the two states BEING UP are the ones that had none.
//!
//! Each of them carries the sentence Amazon EMR words for that state, with nothing of the
//! request or of the cluster interpolated into it, and no reason `Code`:
//! `ClusterStateChangeReasonCode` names the internal, validation, instance-failure,
//! bootstrap-failure, user-request and step-failure classes alone
//! (`smithy_query(query="shape", shape="ClusterStateChangeReasonCode")`), and being up is
//! none of them — the same reading a fleet resize is recorded under
//! ([`super::StateChangeReasonRecord`]).

use super::*;

/// `ClusterStatus$StateChangeReason.Message` of a cluster that is `WAITING`: it has finished
/// coming up and holds no step to run.
///
/// Recorded behavior for the text: `WAITING` is the state of "a cluster [that] transitions to
/// the `WAITING` state rather than shutting down after the steps have completed"
/// (`RunJobFlow` doc) — it is ready, and what it is ready FOR is the steps a caller submits —
/// and Amazon EMR's fixed sentence for it says exactly that.
pub const CLUSTER_READY_TO_RUN_STEPS_REASON: &str = "Cluster ready to run steps.";

/// `ClusterStatus$StateChangeReason.Message` of a cluster that is `RUNNING`: it is up and has
/// a step in hand.
///
/// The counterpart of the sentence above for the other state being up, in the same fixed
/// form: `RUNNING` is what a cluster reports while its queue holds work
/// ([`ClusterRecord::state_while_up`]), so the reason is the work it is running.
pub const CLUSTER_RUNNING_STEP_REASON: &str = "Running step";

impl ClusterRecord {
    /// Record the reason this cluster reports the state being UP means, once the clock has
    /// settled which of the two it is ([`ClusterRecord::settle_state_while_up`]).
    ///
    /// A cluster that is coming up, shutting down or gone is left exactly as it stands: the
    /// reason it carries is that phase's — the shutdown that started, or none at all for one
    /// still being provisioned — and neither is this reading's to overwrite.
    pub(crate) fn record_up_state_reason(&mut self) {
        let message = match self.status.state.as_str() {
            cluster_state::WAITING => CLUSTER_READY_TO_RUN_STEPS_REASON,
            cluster_state::RUNNING => CLUSTER_RUNNING_STEP_REASON,
            _ => return,
        };
        self.status.state_change_reason = Some(StateChangeReasonRecord {
            // No code: `ClusterStateChangeReasonCode` names no class for a cluster that is
            // up, so the message stands alone.
            code: None,
            message: Some(message.to_string()),
        });
    }
}
