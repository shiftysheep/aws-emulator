// SPDX-License-Identifier: CC0-1.0

//! WHEN the Kubernetes resources an Amazon EKS add-on installs are ON its cluster —
//! the ONE reading of an add-on's state that everything the cluster serves BECAUSE
//! of that add-on is decided by.
//!
//! An add-on is a set of Kubernetes resources Amazon EKS applies to the cluster and
//! then keeps reconciled with the add-on record: "Amazon EKS add-ons... install and
//! manage operational software". So the resources exist in the cluster from the
//! instant an install is APPLIED until the instant a removal takes them off, and
//! every later move of the same add-on — a change to its configuration, its version
//! or its service account, and a change whose own completion failed — RECONCILES
//! resources that are already there rather than withdrawing them. A client that
//! reconfigures a running add-on is told its workload moved, never that it went
//! away: the object keeps its identity and the span the change runs in is a span in
//! which the cluster still serves what the applied install put there.
//!
//! That reading is asked by the workloads the add-on owns
//! ([`super::kubernetes_workloads::managed_workloads`]) and by the aggregated API a
//! cluster serves only while the add-on serving it is installed
//! ([`super::kubernetes_metrics::cluster_serves_metrics`]), which is why it lives
//! here once rather than in each of them.

use super::*;

/// The `AddonStatus` members an add-on whose resources ARE applied in its cluster
/// reports.
///
/// The two an add-on SETTLES in with its resources applied — running, and running
/// without the replica it needs ([`ADDON_STATUS_ACTIVE`], [`ADDON_STATUS_DEGRADED`])
/// — plus the two a change to an APPLIED add-on leaves it in: the span that change
/// runs in ([`ADDON_STATUS_UPDATING`]) and the state a change that could not be made
/// leaves behind, in which the add-on "keeps every value it had"
/// ([`AddonRecord::fail_update`]) and therefore everything those values applied.
///
/// The ones it does NOT carry are the ones in which nothing of the add-on is on the
/// cluster: the span an install runs in and the state an install that never came up
/// is terminal in ([`ADDON_STATUS_CREATING`], [`ADDON_STATUS_CREATE_FAILED`]), and
/// the removal, whose software goes as that removal is accepted
/// ([`ComAmazonawsEksAwswesleyfrontendState::start_addon_removal`]).
pub const ADDON_STATUSES_WITH_APPLIED_SOFTWARE: &[&str] = &[
    ADDON_STATUS_ACTIVE,
    ADDON_STATUS_DEGRADED,
    ADDON_STATUS_UPDATING,
    ADDON_STATUS_UPDATE_FAILED,
];

impl AddonRecord {
    /// Whether the resources this add-on's install applied are on its cluster at
    /// `now` — the question every projection of an add-on INTO its cluster asks.
    ///
    /// The status the add-on reports at that instant decides it
    /// ([`ADDON_STATUSES_WITH_APPLIED_SOFTWARE`]), read the way every other owed
    /// move of this store is read: while the clock still owes a move, the add-on
    /// reports the status the call that accepted it left behind — `CREATING` for an
    /// install that has applied nothing yet, `UPDATING` for a change reconciling
    /// what an earlier install already applied — and once that instant has passed it
    /// reports the status it has settled in ([`Self::settled_status`]), whether or
    /// not a read has run since.
    #[must_use]
    pub fn software_applied_at(&self, now: SystemTime) -> bool {
        // A removal takes the add-on's software off the cluster as it is ACCEPTED,
        // so an add-on on its way off owns nothing from that call onwards.
        if self.removed_at.is_some() {
            return false;
        }
        let reported = if self.active_at.is_some_and(|due| now < due) {
            self.status.as_str()
        } else {
            self.settled_status()
        };
        ADDON_STATUSES_WITH_APPLIED_SOFTWARE.contains(&reported)
    }
}
