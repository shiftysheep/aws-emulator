// SPDX-License-Identifier: CC0-1.0

//! What one stored add-on DOES: the clock-owed status move it materialises, the
//! change an update writes onto it, the status it has settled in, and the modelled
//! `Addon` a read answers with.
//!
//! The record itself — [`AddonRecord`] and the change an in-flight update parks on
//! one — stays in the module root beside the other resources of this service; this
//! is its behaviour.

use super::*;

impl AddonRecord {
    /// Materialise the status move the clock already owes at `now`, and hand back
    /// the change an add-on update owes this record, at the instant it was owed.
    ///
    /// As on [`ClusterRecord::materialize_due_transitions`], the move was due at
    /// `active_at` whether or not anybody called, so applying it on read does
    /// not change what a later caller sees.
    ///
    /// Whether that change can be MADE depends on the EKS Pod Identity
    /// associations the add-on owns, which are records of their own, so the change
    /// is returned rather than written here: the one caller that can reach them
    /// ([`ComAmazonawsEksAwswesleyfrontendState::complete_addon_update`]) applies
    /// it, or fails the update, in the same call.
    #[must_use = "the change an add-on update carries is applied by the caller; dropping it \
                  would leave the add-on reporting UPDATING for an update nothing completes"]
    pub fn materialize_due_transitions(
        &mut self,
        now: SystemTime,
    ) -> Option<(SystemTime, PendingAddonUpdate)> {
        let due = self.active_at.filter(|due| now >= *due)?;
        self.active_at = None;
        match self.pending_update.take() {
            // No update is in flight, so the instant was stored for the move out
            // of `CREATING`: once the clock reaches it the add-on reports the
            // terminal state its install was owed, with the health issues that
            // state carries.
            None => {
                self.status = self.install_outcome.status.clone();
                self.health_issues = self.install_outcome.issues.clone();
                None
            }
            Some(pending) => Some((due, pending)),
        }
    }

    /// Write the change an add-on update carried, which is what completing that
    /// update does: the add-on reports the values the request asked for, carries no
    /// open issue and is running again.
    ///
    /// `at` is the instant the update was owed its completion, so `modifiedAt` is
    /// the same value whenever the read that materialises it comes. A member the
    /// change leaves `None` is one the request did not ask to change.
    ///
    /// The status written here is the one the CHANGE earns; whether the add-on's
    /// replicas are running is decided for every settled add-on alike, by
    /// [`ComAmazonawsEksAwswesleyfrontendState::resettle_addon_replicas`].
    pub fn apply_update(&mut self, at: SystemTime, pending: &PendingAddonUpdate) {
        if let Some(addon_version) = pending.addon_version.clone() {
            self.addon_version = addon_version;
        }
        if let Some(role_arn) = pending.service_account_role_arn.clone() {
            self.service_account_role_arn = Some(role_arn);
        }
        if let Some(configuration_values) = pending.configuration_values.clone() {
            self.configuration_values = Some(configuration_values);
        }
        // How a field a client changed in the cluster is resolved is decided by the
        // LAST install or update that named it, so an update carrying one replaces
        // what the add-on was installed with and one carrying none leaves it.
        if let Some(resolve_conflicts) = pending.resolve_conflicts.clone() {
            self.resolve_conflicts = Some(resolve_conflicts);
        }
        self.status = ADDON_STATUS_ACTIVE.to_string();
        self.health_issues.clear();
        self.modified_at = at;
    }

    /// The `AddonStatus` this add-on has settled in, or the one its install is
    /// owed when the clock has not reached the due instant yet.
    ///
    /// Whatever asks what an add-on IS — rather than what it reports at this
    /// instant — asks this: an install whose outcome is already decided answers
    /// with that outcome, so the answer does not depend on whether a read has
    /// run since it came due.
    pub fn settled_status(&self) -> &str {
        match (&self.pending_update, self.active_at) {
            (None, Some(_)) => self.install_outcome.status.as_str(),
            _ => self.status.as_str(),
        }
    }

    /// Whether this add-on is running on its cluster: its install came up and
    /// nothing has taken it out of service since.
    ///
    /// An add-on that is not running serves nothing the rest of the cluster can
    /// depend on, which is what an add-on installed against its resources is
    /// judged by.
    pub fn is_running(&self) -> bool {
        !matches!(
            self.settled_status(),
            ADDON_STATUS_CREATE_FAILED | ADDON_STATUS_DEGRADED | ADDON_STATUS_DELETING
        )
    }

    /// Record that the change an add-on update carried could not be made: the
    /// add-on keeps every value it had, reports `UPDATE_FAILED` and carries the
    /// issue that says why.
    pub fn fail_update(&mut self, at: SystemTime, issue: AddonIssue) {
        self.status = ADDON_STATUS_UPDATE_FAILED.to_string();
        self.health_issues = vec![issue];
        self.modified_at = at;
    }

    /// This record as the modelled `Addon` shape.
    ///
    /// `live_associations` is the set of association ARNs the store actually holds
    /// for this add-on
    /// ([`ComAmazonawsEksAwswesleyfrontendState::association_arns_owned_by`]):
    /// `podIdentityAssociations` is "an array of EKS Pod Identity associations
    /// OWNED BY the add-on", and an association a caller has since deleted is
    /// owned by nothing, so it is not reported. The add-on's own list decides the
    /// ORDER only.
    pub fn to_addon(&self, live_associations: &::std::collections::BTreeSet<String>) -> Addon {
        Addon {
            addon_name: Some(self.addon_name.clone()),
            cluster_name: Some(self.cluster_name.clone()),
            status: Some(self.status.clone()),
            addon_version: Some(self.addon_version.clone()),
            // The add-on runs nowhere in this emulator, so nothing it does can go
            // wrong: the health object reports the issue list the record holds,
            // which on a healthy add-on is EMPTY rather than absent.
            health: Some(AddonHealth {
                issues: Some(self.health_issues.clone()),
            }),
            addon_arn: Some(self.arn.clone()),
            created_at: Some(reported_instant(self.created_at)),
            modified_at: Some(reported_instant(self.modified_at)),
            service_account_role_arn: self.service_account_role_arn.clone(),
            tags: Some(
                self.tags
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            ),
            // WHO PUBLISHES AND OWNS the add-on, and the AWS Marketplace listing
            // it is sold through, are what the CATALOG states about an add-on
            // name (`AddonInfo$publisher` / `$owner` / `$marketplaceInformation`,
            // which `DescribeAddonVersions` publishes), not what an installed
            // add-on reports: the recorded service answers every read of an
            // installed add-on with all three ABSENT, an Amazon EKS-built add-on
            // and an add-on bought through the Marketplace alike. An `Addon` is
            // the add-on's INSTALLED state, so a client that wants the metadata
            // reads the catalog for the name it installed.
            publisher: None,
            owner: None,
            configuration_values: self.configuration_values.clone(),
            // See `publisher` above: the listing is the catalog's, not the
            // installed add-on's.
            marketplace_information: None,
            pod_identity_associations: {
                let owned: Vec<String> = self
                    .pod_identity_association_arns
                    .iter()
                    .filter(|arn| live_associations.contains(*arn))
                    .cloned()
                    .collect();
                (!owned.is_empty()).then_some(owned)
            },
            namespace_config: Some(AddonNamespaceConfigResponse {
                namespace: Some(self.namespace.clone()),
            }),
        }
    }
}
