// SPDX-License-Identifier: CC0-1.0

//! The RECORDS this service's store holds, and the projections its reads report.
//!
//! One file for the stored shapes themselves — a vault, the recovery points and
//! jobs it holds, the plans, selections, frameworks and legal holds of the
//! account — kept apart from the store that maps them and from the parameter
//! rules that judge a request before one is written. The store itself is
//! [`super::ComAmazonawsBackupCryocontrollerusermanagerState`]; the two helpers
//! here that build a record from a request body ([`stored_backup_rule`],
//! [`stored_backup_selection`]) live with the shapes they fill in.
//!
//! Moved out of `state.rs` unchanged: nothing about what is stored or reported
//! differs from before the split.

use super::*;

/// A backup vault: the logical container `CreateBackupVault` inserts.
#[derive(Debug, Clone)]
pub struct BackupVault {
    pub name: String,
    /// The region this vault was created in, the other half of the key it is
    /// stored under ([`vault_key`]): a backup vault's name identifies it within
    /// one account AND one region, so the same name in another region is
    /// another vault.
    pub region: String,
    pub arn: String,
    /// The KMS key this vault is encrypted with. ALWAYS set: the model
    /// documents that "if you do not specify a key, Backup creates a KMS key
    /// for you by default", so a vault always has one to report.
    pub encryption_key_arn: String,
    /// Whether [`Self::encryption_key_arn`] is the key the create request
    /// named, rather than the one this service created for the account by
    /// default ([`ComAmazonawsBackupCryocontrollerusermanagerState::default_encryption_key_arn`]).
    pub customer_managed_key: bool,
    /// `EncryptionKeyType`, as this vault's type reports it. `None` for a
    /// standard `BACKUP_VAULT`: AWS leaves the member unset for one, and a read
    /// projects what is stored rather than defaulting an enum nobody set.
    pub encryption_key_type: Option<String>,
    pub creator_request_id: Option<String>,
    pub creation_date: SystemTime,
    /// [`VAULT_TYPE_BACKUP_VAULT`] for a vault made by `CreateBackupVault`,
    /// [`VAULT_TYPE_LOGICALLY_AIR_GAPPED_BACKUP_VAULT`] for one made by
    /// `CreateLogicallyAirGappedBackupVault`,
    /// [`VAULT_TYPE_RESTORE_ACCESS_BACKUP_VAULT`] for one made by
    /// `CreateRestoreAccessBackupVault` and
    /// [`VAULT_TYPE_LOCAL_BACKUP_VAULT`] for one made by
    /// `CreateLocalBackupVault`.
    pub vault_type: String,
    /// `VaultState`, as this vault's type reports it. `None` for a standard
    /// `BACKUP_VAULT`, for the reason given on [`Self::encryption_key_type`];
    /// the vault types whose create models the member do carry one.
    pub vault_state: Option<String>,
    /// When the clock owes this vault its `CREATING` -> `AVAILABLE`
    /// transition, for a vault whose create reports a non-terminal state. See
    /// [`VAULT_SETTLE_AFTER`]. `None` for a vault created ready.
    pub settles_at: Option<SystemTime>,
    pub tags: BTreeMap<String, String>,
    /// The vault-lock configuration, once one has been applied.
    pub lock: Option<VaultLock>,
    /// The ARN of the vault a [`VAULT_TYPE_RESTORE_ACCESS_BACKUP_VAULT`] vault
    /// was created against: the source vault whose recovery points it gives
    /// temporary access to. `None` for every other vault type, which has no
    /// source vault, and the link `ListRestoreAccessBackupVaults` pages over.
    pub source_backup_vault_arn: Option<String>,
    /// The ARN of the MPA approval team `AssociateBackupVaultMpaApprovalTeam`
    /// associated with this vault, once one has been. Multi-party approval is a
    /// facility of a logically air-gapped vault, and the team it names is what
    /// approves access to the recovery points that vault holds, so a source
    /// vault with none can grant no restore access at all.
    pub mpa_approval_team_arn: Option<String>,
    /// When the access a restore access vault asks for was approved, which is
    /// the instant its creation settled: such a vault is created "subject to
    /// MPA approval" (model doc for `CreateRestoreAccessBackupVault`), so it is
    /// usable exactly once that approval is in. `None` while one is still
    /// [`VAULT_STATE_CREATING`], and for every vault type that asks for no
    /// approval at all.
    pub approval_date: Option<SystemTime>,
    /// The resource policy `PutBackupVaultAccessPolicy` attached to this vault,
    /// once one has been, in the one layout an attached policy document is
    /// reported in (`::service_common::iam_policy::canonical_document`). `None`
    /// for a vault carrying none, which is what the policy read reports absent.
    pub access_policy: Option<String>,
    /// The event notifications `PutBackupVaultNotifications` turned on for this
    /// vault, once a call has: the topic its events are published to and which
    /// events are published ([`VaultNotifications`]). `None` for a vault no such
    /// call has named, and for one whose configuration has been deleted — the
    /// state in which the notifications read has nothing to report.
    pub notifications: Option<VaultNotifications>,
    /// The ARN of the backup appliance a [`VAULT_TYPE_LOCAL_BACKUP_VAULT`] vault
    /// represents the backup storage of, as `CreateLocalBackupVault` was given
    /// it. `None` for every other vault type, which is backed by no appliance —
    /// which is why a read reports the member "only for local backup vaults"
    /// (model doc for `DescribeBackupVaultOutput$ApplianceArn`).
    pub appliance_arn: Option<String>,
}

impl BackupVault {
    /// The `EncryptionKeyArn` the create request NAMED, as opposed to the key
    /// this service created for a request that named none — what a repeat
    /// create is compared against to decide whether it replays the original.
    pub fn named_encryption_key_arn(&self) -> Option<&str> {
        self.customer_managed_key
            .then_some(self.encryption_key_arn.as_str())
    }
}

/// The members a vault read projects, computed ONCE from the stored vault so
/// `DescribeBackupVault` and `ListBackupVaults` can never disagree about the
/// same vault. A member the stored vault does not carry stays `None` here, and
/// so is absent from both responses.
#[derive(Debug, Clone)]
pub struct VaultView {
    pub name: String,
    pub arn: String,
    pub vault_type: String,
    pub vault_state: Option<String>,
    pub encryption_key_arn: String,
    pub encryption_key_type: Option<String>,
    pub creation_date: SystemTime,
    pub creator_request_id: Option<String>,
    pub number_of_recovery_points: i64,
    pub locked: bool,
    pub min_retention_days: Option<i64>,
    pub max_retention_days: Option<i64>,
    pub lock_date: Option<SystemTime>,
    pub source_backup_vault_arn: Option<String>,
    pub approval_date: Option<SystemTime>,
    pub mpa_approval_team_arn: Option<String>,
    /// The appliance behind a local backup vault, from
    /// [`BackupVault::appliance_arn`]; `None` for every other vault type.
    pub appliance_arn: Option<String>,
}

/// A recovery point stored inside a vault by `StartBackupJob`.
#[derive(Debug, Clone)]
pub struct RecoveryPoint {
    pub arn: String,
    pub backup_vault_name: String,
    pub backup_vault_arn: String,
    pub resource_arn: String,
    pub resource_type: Option<String>,
    pub iam_role_arn: String,
    pub status: String,
    pub creation_date: SystemTime,
    /// When the clock owes this recovery point its `CREATING` -> `COMPLETED`
    /// transition. See [`JOB_SETTLE_AFTER`].
    pub settles_at: SystemTime,
    pub completion_date: Option<SystemTime>,
    pub backup_size_in_bytes: i64,
    pub lifecycle: Option<Lifecycle>,
    pub encryption_key_arn: Option<String>,
    pub is_encrypted: bool,
    pub is_parent: bool,
    /// `ParentRecoveryPointArn`: the composite recovery point this one is a NESTED
    /// member of ([`composite_backup`]), or `None` for a point that is nobody's
    /// child — which every point a backup of a non-composite resource writes is.
    pub parent_recovery_point_arn: Option<String>,
    /// `CompositeMemberIdentifier`: which member of that composite this point was
    /// taken of, as the service owning the composite resource identifies it; `None`
    /// for a point that is no member of one.
    pub composite_member_identifier: Option<String>,
    pub tags: BTreeMap<String, String>,
    /// `SourceBackupVaultArn`: the vault the protected resource was ORIGINALLY backed
    /// up into, for a point this vault holds because a copy job wrote it here
    /// (`crate::ops::start_copy_job`). `None` for a point whose own backup was taken
    /// into this vault, which is what a backup writes — a point that was copied
    /// nowhere names no vault it came from.
    ///
    /// A copy OF A COPY keeps the first vault: the member names where the resource was
    /// originally backed up in, not the vault the last hop read.
    pub source_backup_vault_arn: Option<String>,
    /// `IndexStatus`, set only when `StartBackupJob` asked for an index
    /// (`Index: ENABLED`); it settles from `PENDING` to `ACTIVE` alongside the
    /// job that built it.
    pub index_status: Option<String>,
    /// The id of the job that created it: the `StartBackupJob` that backed the
    /// protected resource up, or the `StartCopyJob` that copied it into this
    /// vault.
    pub created_by_job_id: String,
    /// The original configuration of the protected resource, as the service that
    /// owns it reported it WHEN THE BACKUP WAS TAKEN
    /// ([`captured_restore_metadata`]), which is what the restore-metadata read
    /// reports for this point ([`restore_metadata_of`]). Empty for a point whose
    /// resource no arm of that capture could describe, and copied as it stands
    /// onto a COPY of this point: a copy of a backup describes the same original
    /// resource.
    pub captured_restore_metadata: BTreeMap<String, String>,
    /// The CONTENTS of the protected resource, as the service that owns it answered
    /// them WHEN THE BACKUP WAS TAKEN ([`captured_contents`]): the data a restore of
    /// this point writes into the resource it creates ([`perform_restore`]), so a
    /// restored resource answers reads for what was backed up. Empty for a point
    /// whose resource no arm of that capture reads, and copied as it stands onto a
    /// COPY of this point: a copy of a backup holds the same data.
    pub captured_contents: CapturedContents,
}

impl RecoveryPoint {
    /// The instants the stored `Lifecycle` makes due, as
    /// `CalculatedLifecycle` reports them: the day counts the caller gave
    /// counted forward from this recovery point's creation.
    pub fn calculated_lifecycle(&self) -> Option<(Option<SystemTime>, Option<SystemTime>)> {
        let lifecycle = self.lifecycle.as_ref()?;
        let after = |days: Option<i64>| -> Option<SystemTime> {
            // `-1` is the documented sentinel for "keep the recovery point
            // indefinitely" (model doc for `Lifecycle`), so it makes nothing
            // due; and a day count too large to express as an instant has
            // nothing due either. Both answer `None` rather than overflowing.
            let days = u64::try_from(days?).ok()?;
            let seconds = days.checked_mul(SECONDS_PER_DAY)?;
            self.creation_date.checked_add(Duration::from_secs(seconds))
        };
        Some((
            after(lifecycle.move_to_cold_storage_after_days),
            after(lifecycle.delete_after_days),
        ))
    }

    /// Which storage class this recovery point is in at `now`, derived from the
    /// stored lifecycle: "The lifecycle defines when a protected resource is
    /// transitioned to cold storage" (model doc for `Lifecycle`), so a point is
    /// in warm storage until the transition its lifecycle makes due has come and
    /// in cold storage from that instant — the SAME instant
    /// [`Self::calculated_lifecycle`] reports as `MoveToColdStorageAt`, so the
    /// two can never disagree. A point whose lifecycle asks for no transition
    /// stays warm.
    ///
    /// `DELETED` is not reachable from a read: a deleted recovery point is no
    /// longer stored, so nothing can project it.
    pub fn storage_class(&self, now: SystemTime) -> &'static str {
        let moved = self
            .calculated_lifecycle()
            .and_then(|(move_to_cold_storage_at, _)| move_to_cold_storage_at)
            .is_some_and(|due| now >= due);
        if moved {
            STORAGE_CLASS_COLD
        } else {
            STORAGE_CLASS_WARM
        }
    }
}

/// The members a recovery-point read projects, computed ONCE from the stored
/// point and the vault holding it, so `DescribeRecoveryPoint` and
/// `ListRecoveryPointsByBackupVault` can never disagree about the same point. A
/// member the stored point does not carry stays `None` here, and so is absent
/// from both responses.
#[derive(Debug, Clone)]
pub struct RecoveryPointView {
    pub arn: String,
    pub backup_vault_name: String,
    pub backup_vault_arn: String,
    pub resource_arn: String,
    pub resource_type: Option<String>,
    /// The protected resource's non-unique name, read off its ARN
    /// ([`resource_name_of`]).
    pub resource_name: Option<String>,
    pub iam_role_arn: String,
    pub status: String,
    pub creation_date: SystemTime,
    /// When the job that wrote this recovery point was initiated — "the date and
    /// time when the backup job that created this recovery point was initiated"
    /// (the member's model doc), read off that job rather than stored twice;
    /// `None` when the store no longer holds it.
    pub initiation_date: Option<SystemTime>,
    pub completion_date: Option<SystemTime>,
    pub backup_size_in_bytes: i64,
    /// The lifecycle this point is kept under, always reported: the point has one
    /// whether or not its backup named day counts, so the structure is present
    /// and its members state what was asked for — nothing, when nothing was.
    pub lifecycle: Lifecycle,
    /// The instants that lifecycle makes due, always reported for the same
    /// reason; a member stays `None` when the lifecycle makes nothing due.
    pub calculated_lifecycle: CalculatedLifecycle,
    /// The key this point is encrypted with: the key of the vault holding it,
    /// which a vault always has.
    pub encryption_key_arn: Option<String>,
    /// `EncryptionKeyType`, as the vault holding the point reports it — the key
    /// is that vault's, so the classification of it is too, and a vault type
    /// that reports none leaves the member unset.
    pub encryption_key_type: Option<String>,
    pub is_encrypted: bool,
    pub is_parent: bool,
    /// The composite recovery point this one is a nested member of, and which member
    /// of it this point was taken of — both as the point stores them
    /// ([`RecoveryPoint::parent_recovery_point_arn`]).
    pub parent_recovery_point_arn: Option<String>,
    pub composite_member_identifier: Option<String>,
    /// The vault the resource was originally backed up in, as the point stores it
    /// ([`RecoveryPoint::source_backup_vault_arn`]).
    pub source_backup_vault_arn: Option<String>,
    /// The type of the vault holding the point, read off that vault rather than
    /// stored on the point; `None` when the account no longer holds it.
    pub vault_type: Option<String>,
    pub index_status: Option<String>,
    /// Which storage class the point is in, as its lifecycle decides — see
    /// [`RecoveryPoint::storage_class`].
    pub storage_class: String,
}

/// A backup job: what `StartBackupJob` starts and `DescribeBackupJob` reports.
#[derive(Debug, Clone)]
pub struct BackupJob {
    pub job_id: String,
    pub backup_vault_name: String,
    pub backup_vault_arn: String,
    pub recovery_point_arn: String,
    pub resource_arn: String,
    pub resource_type: Option<String>,
    pub iam_role_arn: String,
    pub state: String,
    pub status_message: Option<String>,
    /// The message category the job's terminal state puts it in, recorded by the settle
    /// that decided that state: the class of its `StatusMessage` for a job that settled
    /// `FAILED`, and [`MESSAGE_CATEGORY_SUCCESS`] for one that captured its resource.
    /// `None` for a job still on its way to a terminal state, which is in no category
    /// yet.
    pub message_category: Option<String>,
    /// Why this job can create no recovery point, decided before the job was
    /// stored ([`job_outcome`]).
    ///
    /// Its PRESENCE is what makes the terminal state the clock owes this job
    /// [`BACKUP_JOB_STATE_FAILED`] rather than [`BACKUP_JOB_STATE_COMPLETED`], and
    /// what it carries is the `StatusMessage` and the `MessageCategory` that state
    /// reports — so a job can never report a failure with no reason, nor a reason it
    /// did not fail for. It is also why no recovery point was stored for the job at
    /// all. `None` for a job nothing shows cannot be performed.
    pub failure: Option<BackupFailure>,
    pub percent_done: String,
    /// The emulator copies no bytes, so a job it ran moved nothing: this stays
    /// 0 rather than reporting a size no backup produced.
    pub backup_size_in_bytes: i64,
    pub bytes_transferred: i64,
    pub creation_date: SystemTime,
    /// When the clock owes this job its `CREATED` -> `COMPLETED` transition.
    pub settles_at: SystemTime,
    pub completion_date: Option<SystemTime>,
    /// The deadline `StartWindowMinutes` sets, when the caller gave one.
    pub start_by: Option<SystemTime>,
    pub lifecycle: Option<Lifecycle>,
    pub backup_options: BTreeMap<String, String>,
    pub encryption_key_arn: Option<String>,
    pub is_encrypted: bool,
    pub is_parent: bool,
    pub idempotency_token: Option<String>,
}

/// What a recorded `IdempotencyToken` replays, and when it was recorded so it
/// can be forgotten after [`IDEMPOTENCY_TOKEN_TTL`].
#[derive(Debug, Clone)]
pub struct IdempotencyRecord {
    pub job_id: String,
    pub recorded_at: SystemTime,
}

/// A copy job: what `StartCopyJob` starts and `DescribeCopyJob` reports.
///
/// A copy job is the job that puts a COPY of one vault's recovery point into
/// another vault, so it records both ends: the recovery point it reads and the
/// one it writes ([`Self::destination_recovery_point_arn`], a
/// [`RecoveryPoint`] stored in the destination vault), which is why a read of
/// the destination vault reports the copy and the copy job agrees with it.
#[derive(Debug, Clone)]
pub struct CopyJobRecord {
    pub copy_job_id: String,
    pub source_backup_vault_name: String,
    pub source_backup_vault_arn: String,
    pub source_recovery_point_arn: String,
    /// The destination vault's `BackupVaultName`, the key its record is stored
    /// under.
    pub destination_backup_vault_name: String,
    /// The destination vault's ARN as the request named it, which carries the
    /// destination region — not this request's — for a copy across regions.
    pub destination_backup_vault_arn: String,
    pub destination_recovery_point_arn: String,
    /// The key the copy in the destination vault is stored under, when that
    /// vault was created with one of its own; see [`BackupVault::named_encryption_key_arn`].
    pub destination_encryption_key_arn: Option<String>,
    /// The lifecycle the request asked the COPY to be kept under; the source
    /// recovery point keeps its own.
    pub destination_recovery_point_lifecycle: Option<Lifecycle>,
    pub resource_arn: String,
    pub resource_type: Option<String>,
    pub iam_role_arn: String,
    pub state: String,
    pub status_message: Option<String>,
    /// The emulator copies no bytes, so a copy job it ran moved nothing: this
    /// stays 0 rather than reporting a size no copy produced.
    pub backup_size_in_bytes: i64,
    pub creation_date: SystemTime,
    /// When the clock owes this copy job its `CREATED` -> `COMPLETED`
    /// transition. See [`JOB_SETTLE_AFTER`].
    pub settles_at: SystemTime,
    pub completion_date: Option<SystemTime>,
    pub is_parent: bool,
    pub idempotency_token: Option<String>,
}

/// One rule of a plan as it is STORED: the rule the caller configured, plus the
/// `RuleId` this service minted for it ("RuleId: Uniquely identifies a rule that
/// is used to schedule the backup of a selection of resources", a member only
/// the service fills) and the backup windows the service fills in where the
/// request stated none ([`DEFAULT_START_WINDOW_MINUTES`],
/// [`DEFAULT_COMPLETION_WINDOW_MINUTES`],
/// [`schedule::DEFAULT_SCHEDULE_EXPRESSION_TIMEZONE`]) — a stored rule carries
/// the windows and the time zone its jobs are really scheduled with, so every
/// read of the plan reports them.
pub fn stored_backup_rule(rule: BackupRuleInput, rule_id: String) -> BackupRule {
    BackupRule {
        rule_name: rule.rule_name,
        target_backup_vault_name: rule.target_backup_vault_name,
        target_logically_air_gapped_backup_vault_arn: rule
            .target_logically_air_gapped_backup_vault_arn,
        schedule_expression: rule.schedule_expression,
        start_window_minutes: Some(
            rule.start_window_minutes
                .unwrap_or(DEFAULT_START_WINDOW_MINUTES),
        ),
        completion_window_minutes: Some(
            rule.completion_window_minutes
                .unwrap_or(DEFAULT_COMPLETION_WINDOW_MINUTES),
        ),
        lifecycle: rule.lifecycle,
        recovery_point_tags: rule.recovery_point_tags,
        rule_id: Some(rule_id),
        copy_actions: rule.copy_actions,
        enable_continuous_backup: rule.enable_continuous_backup,
        // "The timezone in which the schedule expression is set. By default,
        // ScheduleExpressions are in UTC" (model doc for the member): a rule
        // that names no zone is scheduled in the service's default one, so the
        // zone it really runs in is what is stored and read back.
        schedule_expression_timezone: Some(schedule::stored_schedule_expression_timezone(
            rule.schedule_expression_timezone,
        )),
        index_actions: rule.index_actions,
        scan_actions: rule.scan_actions,
        // The settings that govern backups of resources registered with a
        // backup appliance are part of the rule the caller configured — the
        // service fills in no part of them — so the rule is stored with the
        // block the request stated, and every read of the plan reports it.
        local_backup_configuration: rule.local_backup_configuration,
    }
}

/// One resource selection as it is STORED: the body the caller gave, with every
/// COLLECTION member it left out filled in as empty and every tag condition held
/// under the operator it names.
///
/// A selection names the resources to back up in three published grammars, each
/// a list — `Resources` and `NotResources` (ARNs) and `ListOfTags` (the legacy
/// tag conditions) — plus the `Conditions` structure of FOUR operator lists:
/// `StringEquals`, `StringNotEquals`, `StringLike` and `StringNotLike`
/// (`smithy_query(query="shape",shape="BackupSelection")` and `Conditions`). AWS
/// reports the selection it holds in FULL: a grammar the request did not use
/// reads back as an empty list rather than as a member a client cannot tell from
/// an unknown one, and a condition declared under one operator never reappears
/// under another. So the completion is applied where the body is STORED, and
/// every read of the selection reports the same complete body.
///
/// A `ListOfTags` condition is held under the OPERATOR it names, not under the
/// casing the request spelled that name in ([`admitted_condition_type`]): the
/// name is read without regard to case, so two creates that differ only in it
/// state the same condition, and every read of the stored selection reports the
/// operator the way the model spells it.
pub fn stored_backup_selection(mut selection: BackupSelection) -> BackupSelection {
    selection.resources.get_or_insert_with(Vec::new);
    selection.not_resources.get_or_insert_with(Vec::new);
    for condition in selection.list_of_tags.get_or_insert_with(Vec::new) {
        if let Some(operator) = admitted_condition_type(&condition.condition_type) {
            condition.condition_type = operator.to_string();
        }
    }
    let conditions = selection.conditions.get_or_insert_with(Conditions::default);
    for operator in [
        &mut conditions.string_equals,
        &mut conditions.string_not_equals,
        &mut conditions.string_like,
        &mut conditions.string_not_like,
    ] {
        operator.get_or_insert_with(Vec::new);
    }
    selection
}

/// One resource selection of a backup plan as `CreateBackupSelection` stored it:
/// the selection body the caller gave, plus the `SelectionId` this service minted
/// for it.
///
/// A selection belongs to exactly one plan — every operation on one addresses it
/// by the PAIR (`BackupPlanId`, `SelectionId`), both `@httpLabel`s of
/// `GetBackupSelection` and `DeleteBackupSelection` — so that pair is the key
/// this record is stored under.
#[derive(Debug, Clone)]
pub struct BackupSelectionRecord {
    pub selection_id: String,
    pub plan_id: String,
    /// The body the create was given, as [`stored_backup_selection`] holds it:
    /// every value the caller stated, its collection members completed and its
    /// tag conditions held under the operator they name, so a read reports what
    /// was stored.
    pub selection: BackupSelection,
    pub creator_request_id: Option<String>,
    pub creation_date: SystemTime,
}

/// A framework as `CreateFramework` stored it: the controls the caller gave,
/// plus the ARN this service minted, the instant it recorded and the deployment
/// status its own clock moves.
///
/// A framework is addressed by `FrameworkName` (the `@httpLabel` of every
/// framework-scoped operation), so that name is the key this record is stored
/// under, and the control list is kept verbatim: a control has no member the
/// service fills, so a read reports what was stored.
#[derive(Debug, Clone)]
pub struct FrameworkRecord {
    pub name: String,
    pub arn: String,
    pub description: Option<String>,
    /// The framework's controls in the order the caller gave them.
    pub controls: Vec<FrameworkControl>,
    pub creation_time: SystemTime,
    /// The `IdempotencyToken` the create carried, which every later read of the
    /// framework reports and which a repeated create replays.
    pub idempotency_token: Option<String>,
    /// The `IdempotencyToken` of the update that last wrote this framework, so
    /// retrying that update "results in a success message with no action taken"
    /// (model doc for `UpdateFrameworkInput$IdempotencyToken`). `None` until an
    /// update carrying one is applied.
    pub update_idempotency_token: Option<String>,
    /// The tags `FrameworkTags` assigned to the framework.
    pub tags: BTreeMap<String, String>,
    /// Where the framework is in its deployment: one of the statuses the model
    /// lists for `Framework$DeploymentStatus`.
    pub deployment_status: String,
    /// When the deployment this record is in becomes due to settle.
    pub settles_at: SystemTime,
}

impl FrameworkRecord {
    /// Whether a deployment action on this framework is still in flight: its
    /// `DeploymentStatus` is one of the model's non-terminal `*_IN_PROGRESS`
    /// values. AWS Backup deploys a framework's controls one action at a time,
    /// so another action on it is refused while this one runs
    /// ([`framework_action_in_progress`]).
    ///
    /// Read AFTER [`ComAmazonawsBackupCryocontrollerusermanagerState::settle_frameworks`],
    /// so a deployment the clock has already made due is terminal here.
    pub fn deployment_in_flight(&self) -> bool {
        self.deployment_status == FRAMEWORK_DEPLOYMENT_STATUS_CREATE_IN_PROGRESS
            || self.deployment_status == FRAMEWORK_DEPLOYMENT_STATUS_UPDATE_IN_PROGRESS
    }

    /// The `FrameworkStatus` a read reports, which follows the deployment: a
    /// framework whose controls are deployed has its recording status validated
    /// ([`FRAMEWORK_STATUS_ACTIVE`]), and one still deploying has nothing to
    /// validate yet ([`FRAMEWORK_STATUS_UNAVAILABLE`]).
    pub fn framework_status(&self) -> &'static str {
        if self.deployment_status == FRAMEWORK_DEPLOYMENT_STATUS_COMPLETED {
            FRAMEWORK_STATUS_ACTIVE
        } else {
            FRAMEWORK_STATUS_UNAVAILABLE
        }
    }
}

/// A legal hold as `CreateLegalHold` stored it: the title, description and
/// recovery-point selection the caller gave, plus the id and ARN this service
/// minted, the instant it recorded and the status its own clock moves.
///
/// A legal hold is addressed by `LegalHoldId` (the `@httpLabel` of every
/// hold-scoped operation), so that id is the key this record is stored under,
/// and the selection is kept verbatim: it has no member the service fills, so a
/// read reports what was stored.
#[derive(Debug, Clone)]
pub struct LegalHoldRecord {
    pub id: String,
    /// The region the hold was created in, which its ARN carries. A legal hold
    /// restrains the recovery points of its OWN region: the vaults its
    /// selection names are vaults of that region, since a vault name
    /// identifies a vault only within one region ([`vault_key`]).
    pub region: String,
    pub arn: String,
    pub title: String,
    pub description: String,
    pub creation_date: SystemTime,
    /// Where the hold is in its life: one of the statuses the model lists for
    /// `LegalHoldStatus`.
    pub status: String,
    /// When the creation this record is in becomes due to settle.
    pub settles_at: SystemTime,
    /// The `IdempotencyToken` the create carried, which a repeated create
    /// replays.
    pub idempotency_token: Option<String>,
    /// The criteria the hold selects recovery points by, exactly as given. Not
    /// optional on the record: a hold IS the hold it places on the recovery
    /// points its selection names, so a create without one is refused.
    pub recovery_point_selection: RecoveryPointSelection,
    /// The tags the create assigned to the hold.
    pub tags: BTreeMap<String, String>,
    /// When the hold was cancelled, which `CancelLegalHold` records; `None`
    /// while the hold has never been cancelled.
    pub cancellation_date: Option<SystemTime>,
    /// Why the hold was cancelled, which `CancelLegalHold` records with the
    /// cancellation instant above.
    pub cancel_description: Option<String>,
    /// How long the cancelled hold's record is retained, which
    /// `CancelLegalHold` records from the days the caller asked for.
    pub retain_record_until: Option<SystemTime>,
}

impl LegalHoldRecord {
    /// The ONE list projection of a stored legal hold, so every operation that
    /// reports holds reports the same members of the same record.
    pub fn listed(&self) -> LegalHold {
        LegalHold {
            title: Some(self.title.clone()),
            status: Some(self.status.clone()),
            description: Some(self.description.clone()),
            legal_hold_id: Some(self.id.clone()),
            legal_hold_arn: Some(self.arn.clone()),
            creation_date: Some(modelled_timestamp(self.creation_date)),
            cancellation_date: self
                .cancellation_date
                .map(modelled_timestamp),
        }
    }

    /// Whether `point` is one of the recovery points this hold is ON — the ONE
    /// place that question is decided, so what a read reports the hold covers
    /// is what its stored selection names.
    ///
    /// A hold is "a restraint on altering or deleting a backup" (model doc for
    /// `CreateLegalHold`), placed when it was created on the recovery points
    /// its `RecoveryPointSelection` named then. Each member the selection
    /// states NARROWS the set, and one it states none of restricts nothing:
    ///
    /// * `VaultNames` are "the names of the vaults in which the selected
    ///   recovery points are contained", so a point in a vault the selection
    ///   does not name is not held — unless the selection names every vault
    ///   ([`VAULT_NAMES_WILDCARD`]), which narrows nothing;
    /// * `ResourceIdentifiers` are "the resources included in the resource
    ///   selection", which a recovery point names by its protected resource;
    /// * `DateRange` is a window of creation instants, its `FromDate` "the
    ///   beginning date, inclusive" and its `ToDate` "the end date, inclusive".
    ///
    /// A point of ANOTHER REGION is held by none of them: a hold is a regional
    /// resource, and a vault name in its selection names a vault of the hold's
    /// own region, so the region a point's vault belongs to is settled before
    /// the selection is applied at all.
    ///
    /// A point created after the hold was placed is held by none of them:
    /// "Future DateTime values are not permitted" for a selection's range (model
    /// doc for `DateRange`), so a selection names recovery points that already
    /// exist.
    pub fn holds(&self, point: &RecoveryPoint) -> bool {
        let point_region = backup_vault_arn_parts(&point.backup_vault_arn).map(|parts| parts.region);
        if point_region.as_deref() != Some(self.region.as_str()) {
            return false;
        }
        if point.creation_date > self.creation_date {
            return false;
        }
        let selection = &self.recovery_point_selection;
        let vault_names = selection.vault_names.as_deref().unwrap_or_default();
        let every_vault = vault_names.iter().any(|name| name == VAULT_NAMES_WILDCARD);
        if !vault_names.is_empty() && !every_vault && !vault_names.contains(&point.backup_vault_name)
        {
            return false;
        }
        let resources = selection.resource_identifiers.as_deref().unwrap_or_default();
        if !resources.is_empty() && !resources.contains(&point.resource_arn) {
            return false;
        }
        match &selection.date_range {
            None => true,
            Some(range) => {
                // Compared as the epoch offsets the model's timestamps carry,
                // so a bound outside the span a `SystemTime` can express still
                // orders against the point's creation instant.
                let created = modelled_timestamp(point.creation_date).as_secs_f64();
                created >= range.from_date.as_secs_f64()
                    && created <= range.to_date.as_secs_f64()
            }
        }
    }
}
