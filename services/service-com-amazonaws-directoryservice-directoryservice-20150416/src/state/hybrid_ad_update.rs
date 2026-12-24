// SPDX-License-Identifier: CC0-1.0

//! THE UPDATES MADE TO ONE HYBRID DIRECTORY'S CONFIGURATION: what an `UpdateHybridAD`
//! records, what the clock then writes onto the directory, and what `DescribeHybridADUpdate`
//! reports about it.
//!
//! `DescribeHybridADUpdate` "retrieves information about update activities for a hybrid
//! directory", organised "by update type" — a HISTORY of the configuration changes that were
//! asked for, not a property the directory carries. So an activity is a record of its own,
//! held on the directory it was made to ([`super::Directory::hybrid_update_activities`]) and
//! taken with it when the directory is deleted, exactly as the setup updates of every
//! directory type are ([`super::directory_updates`]).
//!
//! Two kinds of change can be asked for, which is what the modelled `HybridUpdateType` enum's
//! two values name ([`HYBRID_UPDATE_SELF_MANAGED_INSTANCES`],
//! [`HYBRID_UPDATE_ADMINISTRATOR_ACCOUNT`]), and one call may ask for both — so one call
//! records one activity PER change it asks for. "Updates are applied asynchronously"
//! (`UpdateHybridAD`), so each activity answers in the transient `Updating` status and the
//! clock is what settles it and writes the change onto the directory
//! ([`super::Directory::settle_due_hybrid_updates`]) — a caller reading the directory
//! straight after the call still sees the configuration it had and the update still being
//! applied.
//!
//! Nothing of the administrator-account recovery's SECRET is held here: the credentials it
//! names are read once by the service that owns secrets ([`super::hybrid_ad::secret_defect`])
//! and kept nowhere, so what that change writes onto the directory is the administrator
//! account itself — "we create a hybrid directory administrator account when we create a
//! hybrid directory. Use HybridAdministratorAccountUpdate to recover [it] if you have
//! deleted it" — and the modelled `HybridUpdateValue` reports nothing for it, because that
//! shape's two members describe the self-managed instance configuration alone.

use super::*;

use crate::ops::types::{HybridUpdateInfoEntry, HybridUpdateValue};

/// The `HybridUpdateType` of an update of the self-managed instances with SSM the hybrid
/// directory runs on: the `SelfManagedInstances` value of the modelled enum
/// (`smithy_query(query="shape",shape="HybridUpdateType")` answers
/// `["SelfManagedInstances", "HybridAdministratorAccount"]`), which
/// `UpdateHybridADRequest$SelfManagedInstancesSettings` asks for.
pub const HYBRID_UPDATE_SELF_MANAGED_INSTANCES: &str = "SelfManagedInstances";

/// The `HybridUpdateType` of a recovery of the hybrid directory administrator account: the
/// `HybridAdministratorAccount` value of the same enum, which
/// `UpdateHybridADRequest$HybridAdministratorAccountUpdate` asks for.
pub const HYBRID_UPDATE_ADMINISTRATOR_ACCOUNT: &str = "HybridAdministratorAccount";

/// Both values of the modelled `HybridUpdateType`, in the order
/// `HybridUpdateActivities` declares its two members in.
///
/// What a read that names NO update type reports the activities of: "the type of update
/// activities to retrieve" is a filter, so a request carrying none asks about every type.
pub const HYBRID_UPDATE_TYPES: [&str; 2] = [
    HYBRID_UPDATE_SELF_MANAGED_INSTANCES,
    HYBRID_UPDATE_ADMINISTRATOR_ACCOUNT,
];

/// The most hybrid-update activities this emulator keeps for one directory.
///
/// NOT an AWS quota, the same way [`MAX_SETUP_UPDATES_PER_DIRECTORY`] is not: AWS publishes
/// no limit on how many configuration changes a hybrid directory may have been through, and
/// `UpdateHybridAD` models no limit-exceeded error for one, so this is what keeps a loop of
/// updates from growing the store without end. Past it the update is refused with the
/// generic `ClientException` the model offers. The history is appended to and never pruned,
/// so the rank a page's `NextToken` resumes after stays the rank of the same activity.
pub const MAX_HYBRID_UPDATES_PER_DIRECTORY: usize = 100;

/// The `InvalidParameterException` message an `UpdateHybridAD` that asks for NO update at
/// all is refused with.
///
/// The WHOLE sentence is fixed text, exactly as the service emits it for this refusal: the
/// directory placeholder is left unsubstituted in it, so the `%s` is part of the text and
/// not a value read from the request — which is consistent with what is wrong with such a
/// request, namely that it carried neither update member, whatever directory it named.
/// [`refusal`] appends the request id, once, and that id is the only part of the response
/// that varies between calls.
#[must_use]
pub fn no_update_requested() -> String {
    "Unable to update directory %s. Please provide the required Secret ARN or instance \
     updates."
        .to_string()
}

/// The `UnsupportedOperationException` message an operation over a HYBRID directory's
/// configuration is refused for a directory that is not one with.
///
/// `UpdateHybridAD` changes, and `DescribeHybridADUpdate` reports, the configuration that
/// connects a directory to a self-managed AD environment — which a directory that was not
/// created by `CreateHybridAD` does not have at all, so there is nothing of it for either to
/// act on. The sentence names the operation that was asked for, the directory the request
/// named and the rule that refused it. [`refusal`] appends the request id, once.
#[must_use]
pub fn hybrid_operation_unsupported(operation: &str, directory_id: &str) -> String {
    format!("{operation} is not supported for directory {directory_id}: it is not a hybrid directory.")
}

/// The `ClientException` message an update past [`MAX_HYBRID_UPDATES_PER_DIRECTORY`] is
/// refused with: the directory the request named and the number of activities this emulator
/// keeps for one.
#[must_use]
pub fn hybrid_update_history_full(directory_id: &str) -> String {
    format!(
        "Directory {directory_id} holds the maximum number of hybrid directory updates this \
         emulator keeps: {MAX_HYBRID_UPDATES_PER_DIRECTORY}"
    )
}

/// THE configuration change one hybrid update applies, by the `HybridUpdateType` it is an
/// update of.
///
/// A variant carries the WHOLE target state of the part of the configuration it changes — so
/// one value answers both questions an update asks: which type of activity to record it as,
/// and what to write onto the directory once the change falls due
/// ([`super::Directory::apply_hybrid_change`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HybridChange {
    /// Recover the hybrid directory administrator account, from
    /// `HybridAdministratorAccountUpdate`: "use to recover to the hybrid directory
    /// administrator account credentials". The secret the request named is NOT part of the
    /// change — it is read once by the owner of secrets and kept nowhere — so the change
    /// carries nothing.
    AdministratorAccount,
    /// The self-managed side the directory is moved to, from
    /// `HybridCustomerInstancesSettings`: "the IP addresses of the DNS servers or domain
    /// controllers in your self-managed AD environment" and "the identifiers of the
    /// self-managed instances with SSM used in hybrid directory", positionally paired as
    /// that operation's documentation requires.
    SelfManagedInstances {
        /// `HybridCustomerInstancesSettings$CustomerDnsIps`, in the order the request
        /// listed them.
        dns_ips: Vec<String>,
        /// `HybridCustomerInstancesSettings$InstanceIds`, in the order the request listed
        /// them — the order that pairs each node with its DNS server.
        instance_ids: Vec<String>,
    },
}

impl HybridChange {
    /// Which modelled `HybridUpdateType` this change is an update of.
    pub fn update_type(&self) -> &'static str {
        match self {
            Self::AdministratorAccount => HYBRID_UPDATE_ADMINISTRATOR_ACCOUNT,
            Self::SelfManagedInstances { .. } => HYBRID_UPDATE_SELF_MANAGED_INSTANCES,
        }
    }

    /// This change as the modelled `HybridUpdateValue`, the shape
    /// `HybridUpdateInfoEntry$NewValue` and `$PreviousValue` report a value in.
    ///
    /// `HybridUpdateValue` declares exactly two members, `InstanceIds` and `DnsIps` — so a
    /// recovery of the administrator account has no modelled value to report and reports
    /// none, rather than one invented into members that do not describe it.
    pub fn to_update_value(&self) -> Option<HybridUpdateValue> {
        match self {
            Self::AdministratorAccount => None,
            Self::SelfManagedInstances {
                dns_ips,
                instance_ids,
            } => Some(HybridUpdateValue {
                instance_ids: optional_list(instance_ids),
                dns_ips: optional_list(dns_ips),
            }),
        }
    }
}

/// One update of a hybrid directory's configuration, as the modelled
/// `HybridUpdateInfoEntry` reports it.
///
/// The entry is the ACTIVITY and not the request: it carries the status the update reached,
/// who asked for it, the assessment that validated it and the value the update moved the
/// configuration from and to — which is why the previous value is kept on the entry rather
/// than recomputed later, because by then the directory carries the new one.
#[derive(Debug, Clone)]
pub struct HybridUpdateActivityRecord {
    /// Which of the modelled `HybridUpdateType` values this activity is an update of.
    /// `DescribeHybridADUpdate` reports the activities of each type under its own member, so
    /// this is what the response is grouped by; the member itself is not part of
    /// `HybridUpdateInfoEntry`.
    pub update_type: String,
    /// The status this update reached: one of the modelled `UpdateStatus` values
    /// ([`crate::ops::types::UPDATE_STATUS_VALUES`]), the same enum a setup update's status
    /// comes from.
    pub status: String,
    /// When the transition this update owes falls due — the instant the transient
    /// [`UPDATE_STATUS_UPDATING`] settles on [`UPDATE_STATUS_UPDATED`] and the change is
    /// written onto the directory; `None` once there is none left to make. See
    /// [`TRANSITION_SPAN`].
    pub status_due_at: Option<SystemTime>,
    /// The configuration change this update is applying: what the directory carries once the
    /// transition above falls due.
    pub change: HybridChange,
    /// Why the update is in that status, when something other than the update itself decided
    /// it; `None` when nothing has to be explained.
    pub status_reason: Option<String>,
    /// Who asked for the update, as `HybridUpdateInfoEntry$InitiatedBy` reports it.
    pub initiated_by: Option<String>,
    /// The configuration value this update moves the directory TO.
    pub new_value: Option<HybridUpdateValue>,
    /// The configuration value the directory carried BEFORE this update.
    pub previous_value: Option<HybridUpdateValue>,
    /// "The identifier of the assessment performed to validate this update configuration" —
    /// the assessment the call that recorded this activity brought into being.
    pub assessment_id: Option<String>,
    /// When the update was asked for.
    pub start_time: SystemTime,
    /// When its status last changed.
    pub last_updated: SystemTime,
}

impl HybridUpdateActivityRecord {
    /// This activity as the modelled `HybridUpdateInfoEntry`.
    pub fn to_hybrid_update_info_entry(&self) -> HybridUpdateInfoEntry {
        HybridUpdateInfoEntry {
            status: Some(self.status.clone()),
            status_reason: self.status_reason.clone(),
            initiated_by: self.initiated_by.clone(),
            new_value: self.new_value.clone(),
            previous_value: self.previous_value.clone(),
            start_time: Some(as_timestamp(self.start_time)),
            last_updated_date_time: Some(as_timestamp(self.last_updated)),
            assessment_id: self.assessment_id.clone(),
        }
    }
}

impl super::Directory {
    /// Whether this directory is a HYBRID one — the only kind whose configuration
    /// `UpdateHybridAD` changes and whose update activities `DescribeHybridADUpdate`
    /// reports.
    ///
    /// Decided by the edition it runs: a hybrid directory is a Managed Microsoft AD directory
    /// of the `Hybrid` edition ([`hybrid_ad::EDITION_HYBRID`]), the one edition no other
    /// create of this service admits, so the edition is what says a directory came from
    /// `CreateHybridAD` and has a self-managed side at all.
    pub fn is_hybrid(&self) -> bool {
        self.edition.as_deref() == Some(hybrid_ad::EDITION_HYBRID)
    }

    /// This directory's hybrid update activities, oldest first, each with the RANK it holds
    /// among them — the rank a page's `NextToken` resumes after, which is stable because an
    /// activity is appended and never removed.
    ///
    /// `update_type` narrows the reads to the activities of one of the modelled
    /// `HybridUpdateType` values, as `DescribeHybridADUpdate$UpdateType` ("the type of update
    /// activities to retrieve") asks for; a request that names none reads the activities of
    /// every type.
    pub fn hybrid_update_activities_of(
        &self,
        update_type: Option<&str>,
    ) -> Vec<(usize, &HybridUpdateActivityRecord)> {
        hybrid_activities_of(&self.hybrid_update_activities, update_type)
    }

    /// Whether a change to this directory's hybrid configuration is still being applied:
    /// whether any activity it holds rests at the TRANSIENT [`UPDATE_STATUS_UPDATING`] rather
    /// than at the settled [`UPDATE_STATUS_UPDATED`].
    ///
    /// A directory takes one change at a time, so while this holds a second `UpdateHybridAD`
    /// is refused with [`directory_update_in_progress`] — the same rule, and the same
    /// sentence, an update of any directory's setup is serialized by.
    /// [`Self::settle_due_hybrid_updates`] is what ends the update, by making the change the
    /// clock already owed.
    pub fn hybrid_update_in_flight(&self) -> bool {
        self.hybrid_update_activities
            .iter()
            .any(|activity| activity.status == UPDATE_STATUS_UPDATING)
    }

    /// The self-managed configuration this directory CARRIES right now as the modelled
    /// `HybridUpdateValue` — the value an update of it moves the directory away from.
    ///
    /// Read off the directory's own `HybridSettings`, so what an activity reports as its
    /// previous value and what `DescribeDirectories` reported before the update cannot
    /// disagree. `None` for a directory that carries no hybrid settings at all.
    pub fn self_managed_value(&self) -> Option<HybridUpdateValue> {
        let settings = self.hybrid_settings.as_ref()?;
        Some(HybridUpdateValue {
            instance_ids: settings.self_managed_instance_ids.clone(),
            dns_ips: settings.self_managed_dns_ip_addrs.clone(),
        })
    }

    /// Record the update of this directory's hybrid configuration that `change` asks for:
    /// one activity answering in the transient [`UPDATE_STATUS_UPDATING`], with the change
    /// owed one [`TRANSITION_SPAN`] later and the assessment that validated it named on it.
    ///
    /// The history is appended to and nothing already recorded is rewritten, so a directory
    /// updated twice reports both activities. The value the update moves the configuration
    /// FROM is kept on the entry rather than recomputed later, because by then the directory
    /// carries the new one.
    pub fn record_hybrid_update(
        &mut self,
        change: HybridChange,
        assessment_id: &str,
        now: SystemTime,
    ) {
        // Only an update that moves the self-managed configuration has a previous value of
        // that configuration to report: the recovery of an administrator account moves none
        // of it, and `HybridUpdateValue` describes nothing else.
        let previous_value = match change {
            HybridChange::AdministratorAccount => None,
            HybridChange::SelfManagedInstances { .. } => self.self_managed_value(),
        };
        self.hybrid_update_activities.push(HybridUpdateActivityRecord {
            update_type: change.update_type().to_string(),
            status: UPDATE_STATUS_UPDATING.to_string(),
            status_due_at: Some(now + TRANSITION_SPAN),
            // Nothing other than the update itself decided the status it is in, so there is
            // nothing to explain about it.
            status_reason: None,
            initiated_by: Some(UPDATE_INITIATED_BY_CUSTOMER.to_string()),
            new_value: change.to_update_value(),
            previous_value,
            assessment_id: Some(assessment_id.to_string()),
            change,
            start_time: now,
            last_updated: now,
        });
    }

    /// Materialise every hybrid update of this directory the clock has already made due at
    /// `now`: each activity's transient [`UPDATE_STATUS_UPDATING`] settles on
    /// [`UPDATE_STATUS_UPDATED`], as reached at the instant it fell DUE, and the change it
    /// was applying is written onto the directory.
    ///
    /// The change is applied HERE rather than by the call that asked for it, because
    /// "updates are applied asynchronously": a caller reading the directory straight after
    /// the update still sees the configuration it had and the activity still being applied,
    /// and a directory nobody read for the whole of its update reports exactly what it would
    /// have had every step been polled.
    pub fn settle_due_hybrid_updates(&mut self, now: SystemTime) {
        let mut settled: Vec<(HybridChange, SystemTime)> = Vec::new();
        for activity in &mut self.hybrid_update_activities {
            let Some(due) = activity.status_due_at else {
                continue;
            };
            if now < due {
                continue;
            }
            if activity.status == UPDATE_STATUS_UPDATING {
                activity.status = UPDATE_STATUS_UPDATED.to_string();
                activity.last_updated = due;
                settled.push((activity.change.clone(), due));
            }
            activity.status_due_at = None;
        }
        for (change, at) in settled {
            self.apply_hybrid_change(change, at);
        }
    }

    /// Write `change` onto this directory: the one place an update of its hybrid
    /// configuration becomes the configuration it carries, so what `DescribeDirectories`
    /// reports for it and what its update history settled on cannot disagree.
    fn apply_hybrid_change(&mut self, change: HybridChange, at: SystemTime) {
        match change {
            // "Use to recover to the hybrid directory administrator account credentials":
            // what the recovery leaves behind is the ACCOUNT — the one the create made —
            // which is put back when the directory no longer holds it and left exactly as it
            // is when it does, since the credentials the request named are read once by the
            // owner of secrets and kept nowhere.
            HybridChange::AdministratorAccount => {
                if let Some(administrator) = administrator_user_name(&self.directory_type) {
                    self.users
                        .entry(Self::user_key(administrator))
                        .or_insert_with(|| UserRecord {
                            user_name: administrator.to_string(),
                            administrator: true,
                            // Nothing this store holds can authenticate against the recovered
                            // account until `ResetUserPassword` sets a password for it: the
                            // caller's secret is not kept.
                            password: None,
                            password_last_set: at,
                        });
                }
            }
            HybridChange::SelfManagedInstances {
                dns_ips,
                instance_ids,
            } => {
                self.hybrid_settings = Some(HybridSettingsDescription {
                    self_managed_dns_ip_addrs: optional_list(&dns_ips),
                    self_managed_instance_ids: optional_list(&instance_ids),
                });
            }
        }
    }
}

/// The entries of `activities` an update of `update_type` recorded — every entry when
/// `update_type` names none — each with the rank it holds in `activities`.
///
/// Held apart from [`super::Directory::hybrid_update_activities_of`] so the selection can be
/// exercised on its own, over a history a directory does not have to be built to hold.
fn hybrid_activities_of<'a>(
    activities: &'a [HybridUpdateActivityRecord],
    update_type: Option<&str>,
) -> Vec<(usize, &'a HybridUpdateActivityRecord)> {
    activities
        .iter()
        .enumerate()
        .filter(|(_, activity)| update_type.is_none_or(|wanted| activity.update_type == wanted))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One recorded activity of `update_type`, with only the member the selection reads
    /// carrying anything distinguishing.
    fn activity(update_type: &str) -> HybridUpdateActivityRecord {
        HybridUpdateActivityRecord {
            update_type: update_type.to_string(),
            status: UPDATE_STATUS_UPDATED.to_string(),
            status_due_at: None,
            change: HybridChange::AdministratorAccount,
            status_reason: None,
            initiated_by: None,
            new_value: None,
            previous_value: None,
            assessment_id: None,
            start_time: SystemTime::UNIX_EPOCH,
            last_updated: SystemTime::UNIX_EPOCH,
        }
    }

    /// RULE: a read of a hybrid directory's update activities reports the ones of the update
    /// type it asks about — every type when it asks about none — in the order they were
    /// recorded, each carrying the rank it holds in the whole history, so a page resumes
    /// where the last one ended whatever the filter was.
    #[test]
    fn the_activities_selected_are_the_ones_of_the_type_asked_about() {
        let history = vec![
            activity(HYBRID_UPDATE_SELF_MANAGED_INSTANCES),
            activity(HYBRID_UPDATE_ADMINISTRATOR_ACCOUNT),
            activity(HYBRID_UPDATE_SELF_MANAGED_INSTANCES),
        ];
        // (case, the type asked about, the ranks the selection reports)
        let rows = [
            ("every type", None, vec![0usize, 1, 2]),
            (
                "the self-managed instances",
                Some(HYBRID_UPDATE_SELF_MANAGED_INSTANCES),
                vec![0, 2],
            ),
            (
                "the administrator account",
                Some(HYBRID_UPDATE_ADMINISTRATOR_ACCOUNT),
                vec![1],
            ),
        ];
        for (case, update_type, expected) in rows {
            let selected: Vec<usize> = hybrid_activities_of(&history, update_type)
                .into_iter()
                .map(|(rank, _)| rank)
                .collect();
            assert_eq!(
                selected, expected,
                "case {case:?}: expected the ranks {expected:?}, got {selected:?}"
            );
        }
        // A history holding nothing reports nothing, whatever is asked for.
        let selected = hybrid_activities_of(&[], None);
        assert!(
            selected.is_empty(),
            "case \"an empty history\": expected no activity, got {} of them",
            selected.len()
        );
    }

    /// RULE: a hybrid change names the modelled `HybridUpdateType` it is an update of, and
    /// reports a modelled `HybridUpdateValue` only where that shape's two members describe it
    /// — they describe the self-managed instance configuration, so a recovery of the
    /// administrator account reports no value rather than one invented into members that do
    /// not describe it.
    #[test]
    fn only_a_self_managed_change_has_a_modelled_value_to_report() {
        // (case, the change, the update type it is an update of)
        let rows = [
            (
                "a recovery of the administrator account",
                HybridChange::AdministratorAccount,
                HYBRID_UPDATE_ADMINISTRATOR_ACCOUNT,
            ),
            (
                "a self-managed instance update",
                HybridChange::SelfManagedInstances {
                    dns_ips: vec!["10.24.34.100".to_string(), "10.24.34.200".to_string()],
                    instance_ids: vec!["i-10243410".to_string(), "i-10243420".to_string()],
                },
                HYBRID_UPDATE_SELF_MANAGED_INSTANCES,
            ),
        ];
        for (case, change, update_type) in rows {
            assert_eq!(
                change.update_type(),
                update_type,
                "case {case:?}: expected the change to be an update of {update_type}, got {:?}",
                change.update_type()
            );
            let reported = change.to_update_value();
            match &change {
                HybridChange::AdministratorAccount => assert!(
                    reported.is_none(),
                    "case {case:?}: expected no modelled value, got {reported:?}"
                ),
                HybridChange::SelfManagedInstances {
                    dns_ips,
                    instance_ids,
                } => assert_eq!(
                    (
                        reported.as_ref().and_then(|value| value.dns_ips.clone()),
                        reported.as_ref().and_then(|value| value.instance_ids.clone())
                    ),
                    (Some(dns_ips.clone()), Some(instance_ids.clone())),
                    "case {case:?}: expected the configuration the change moves the directory \
                     to, got {reported:?}"
                ),
            }
        }
    }
}
