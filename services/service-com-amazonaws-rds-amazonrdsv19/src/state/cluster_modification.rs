// SPDX-License-Identifier: CC0-1.0

//! A modification of a DB CLUSTER the caller did NOT ask to apply immediately: the settings it
//! staged on the cluster, and the maintenance window they are applied in.
//!
//! `ModifyDBCluster$ApplyImmediately`: "Specifies whether the modifications in this request are
//! asynchronously applied as soon as possible, regardless of the `PreferredMaintenanceWindow`
//! setting for the DB cluster. If this parameter is disabled, changes to the DB cluster are
//! applied during the next maintenance window. … By default, this parameter is disabled." Until
//! that window comes round the cluster keeps the values it is running under, and the staged ones
//! are what `PendingModifiedValues` reports — `ClusterPendingModifiedValues` "contains changes
//! that will be applied during the next maintenance window".
//!
//! WHICH settings those are is that structure itself: a setting it can report is one the service
//! holds for the window, and one it cannot is applied as soon as possible whatever
//! `ApplyImmediately` says. That is the same reading the DB instance side of this store follows
//! ([`super::instance_modification`]), and it is why this record's fields are that structure's
//! members and not every member `ModifyDBCluster` takes.
//!
//! Two of that structure's members are stated exceptions, and they are read from the
//! documentation rather than from the structure:
//!
//! * `MasterUserPassword` — "Some modifications, such as turning on deletion protection and
//!   changing the master password, are applied immediately—regardless of when you choose to
//!   apply them" (`ApplyImmediately`), so a credential this request carries is installed at once
//!   and is never held here.
//! * `PendingCloudwatchLogsExports` — "a change to the `CloudwatchLogsExportConfiguration`
//!   parameter is always applied to the DB cluster immediately" on the instance side's identical
//!   member, so the log-export delta is applied where the request is accepted.

use super::*;

/// The settings one or more modifications staged for a DB cluster's next maintenance window.
///
/// Every field is a member of the modelled `ClusterPendingModifiedValues`, so what this record
/// holds is exactly what the cluster reports as pending. Successive modifications MERGE into one
/// record ([`Self::stage`]): the later value staged for a setting is the one that lands.
#[derive(Debug, Clone, Default)]
pub struct DeferredClusterModification {
    /// `EngineVersion`: "the database engine version" the cluster moves to.
    pub engine_version: Option<String>,
    /// `BackupRetentionPeriod`: "the number of days for which automatic DB snapshots are
    /// retained".
    pub backup_retention_period: Option<i32>,
    /// `StorageType`: "the storage type for the DB cluster".
    pub storage_type: Option<String>,
    /// `AllocatedStorage`: "the allocated storage size in gibibytes (GiB)".
    pub allocated_storage: Option<i32>,
    /// `Iops`: "the Provisioned IOPS (I/O operations per second) value".
    pub iops: Option<i32>,
    /// `IAMDatabaseAuthenticationEnabled`: "indicates whether mapping of Amazon Web Services
    /// Identity and Access Management (IAM) accounts to database accounts is enabled", which
    /// `ModifyDBCluster$EnableIAMDatabaseAuthentication` asks for.
    pub iam_database_authentication_enabled: Option<bool>,
    /// The instant this service OWES these settings, for a modification the caller asked to
    /// apply as soon as possible: `ApplyImmediately` asks for them "as soon as possible,
    /// regardless of the `PreferredMaintenanceWindow` setting" — asynchronously, so the cluster
    /// keeps the settings it is running under until that instant and reports them as pending
    /// until then.
    ///
    /// `None` for a modification that waits for the maintenance window, which is what
    /// `ApplyImmediately` disabled asks for.
    pub apply_at: Option<Instant>,
}

impl DeferredClusterModification {
    /// Whether anything is staged at all. A cluster with nothing staged reports no
    /// `PendingModifiedValues` element: the structure "is returned only when there are pending
    /// changes".
    pub fn is_empty(&self) -> bool {
        self.engine_version.is_none()
            && self.backup_retention_period.is_none()
            && self.storage_type.is_none()
            && self.allocated_storage.is_none()
            && self.iops.is_none()
            && self.iam_database_authentication_enabled.is_none()
    }

    /// Whether `window` has come round, or the instant an immediate modification was owed has
    /// passed, so these settings are owed NOW — the one rule every deferrable write of this
    /// service reads ([`maintenance_window::change_is_due`]), so the cluster side and the
    /// instance side cannot drift apart.
    pub fn is_due(&self, window: Option<&str>, now: Instant) -> bool {
        maintenance_window::change_is_due(self.apply_at, window, now)
    }

    /// Take `staged` into this record, each setting the newer request named replacing what an
    /// earlier one staged for it, and WHEN they are owed following the LAST request: a request
    /// that asks for them at once pulls what an earlier one staged forward with it, and one that
    /// does not leaves the whole staged record for the maintenance window.
    pub fn stage(&mut self, staged: DeferredClusterModification) {
        let DeferredClusterModification {
            engine_version,
            backup_retention_period,
            storage_type,
            allocated_storage,
            iops,
            iam_database_authentication_enabled,
            apply_at,
        } = staged;
        replace_staged(&mut self.engine_version, engine_version);
        replace_staged(&mut self.backup_retention_period, backup_retention_period);
        replace_staged(&mut self.storage_type, storage_type);
        replace_staged(&mut self.allocated_storage, allocated_storage);
        replace_staged(&mut self.iops, iops);
        replace_staged(
            &mut self.iam_database_authentication_enabled,
            iam_database_authentication_enabled,
        );
        self.apply_at = apply_at;
    }

    /// Drop every staged value the cluster is ALREADY running under, since such a value
    /// identifies no change: `PendingModifiedValues` reports "changes that will be applied during
    /// the next maintenance window", and applying a setting the cluster already has would change
    /// nothing.
    pub fn withdraw_values_already_live(&mut self, record: &DbClusterRecord) {
        withdraw_staged_optional(&mut self.engine_version, &record.engine_version);
        withdraw_staged(
            &mut self.backup_retention_period,
            &record.backup_retention_period,
        );
        withdraw_staged_optional(&mut self.storage_type, &record.storage_type);
        withdraw_staged_optional(&mut self.allocated_storage, &record.allocated_storage);
        withdraw_staged_optional(&mut self.iops, &record.iops);
        withdraw_staged(
            &mut self.iam_database_authentication_enabled,
            &record.iam_database_authentication_enabled,
        );
    }

    /// Write every staged setting onto `record`, which is what applying the modification MEANS:
    /// from this point the cluster runs under the staged values and reports them as its own
    /// rather than as pending.
    pub fn apply(self, record: &mut DbClusterRecord) {
        if let Some(value) = self.engine_version {
            record.engine_version = Some(value);
        }
        if let Some(value) = self.backup_retention_period {
            record.backup_retention_period = value;
        }
        if let Some(value) = self.storage_type {
            record.storage_type = Some(value);
        }
        if let Some(value) = self.allocated_storage {
            record.allocated_storage = Some(value);
        }
        if let Some(value) = self.iops {
            record.iops = Some(value);
        }
        if let Some(value) = self.iam_database_authentication_enabled {
            record.iam_database_authentication_enabled = value;
        }
    }

    /// Project the staged settings onto the modelled `ClusterPendingModifiedValues`.
    pub fn to_wire(&self) -> ClusterPendingModifiedValues {
        ClusterPendingModifiedValues {
            engine_version: self.engine_version.clone(),
            backup_retention_period: self.backup_retention_period,
            storage_type: self.storage_type.clone(),
            allocated_storage: self.allocated_storage,
            iops: self.iops,
            iam_database_authentication_enabled: self.iam_database_authentication_enabled,
            ..ClusterPendingModifiedValues::default()
        }
    }
}

/// Keep what `staged` names, and leave what it does not: a modification that named nothing for a
/// setting stages nothing for it, so an earlier request's value stands.
fn replace_staged<T>(held: &mut Option<T>, staged: Option<T>) {
    if staged.is_some() {
        *held = staged;
    }
}

/// Drop a staged value that is the one the cluster already carries: there is nothing to apply
/// for it ([`DeferredClusterModification::withdraw_values_already_live`]).
fn withdraw_staged<T: PartialEq>(staged: &mut Option<T>, live: &T) {
    if staged.as_ref() == Some(live) {
        *staged = None;
    }
}

/// The same for a setting the cluster carries OPTIONALLY: a staged value equal to the one it
/// holds is withdrawn, while one staged for a setting the cluster holds none of is a change and
/// stays.
fn withdraw_staged_optional<T: PartialEq>(staged: &mut Option<T>, live: &Option<T>) {
    if staged.is_some() && staged == live {
        *staged = None;
    }
}
