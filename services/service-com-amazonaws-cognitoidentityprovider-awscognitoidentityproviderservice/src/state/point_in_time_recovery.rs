// SPDX-License-Identifier: CC0-1.0

//! The POINT-IN-TIME RECOVERIES of a user pool: the record one initiation
//! stores, the status the clock moves that record through, the preview it
//! reports and the recovery point a request may name.
//!
//! A recovery is a resource of the pool it recovers, minted by
//! `InitiatePointInTimeRecovery` and addressed by its `RestoreId` afterwards, so
//! the record lives on the stored pool ([`UserPool::restorations`]) and every
//! operation of the family — initiate, describe, list, cancel, start — computes
//! its answer from it. "This operation is the first step of a recovery and
//! doesn't change your user pool data. Amazon Cognito pauses write operations in
//! the user pool and generates a recovery preview, which might not be available
//! immediately ... When the status is `PREVIEW_GENERATED`, apply the recovery
//! with a `StartPointInTimeRecovery` request or discard it with a
//! `CancelPointInTimeRecovery` request" (`InitiatePointInTimeRecovery` in this
//! service's model), so the preview's availability, its expiry and the restore
//! itself are instants the clock makes due rather than anything a caller waits
//! for: each is STORED and every read computes the status from it
//! ([`Restoration::status`]).
//!
//! The preview's numbers are counted off the pool's OWN stored entities and
//! their stored instants ([`UserPool::restore_preview`]): a recovery "reverts
//! changes to user data that occurred after this time"
//! (`InitiatePointInTimeRecoveryRequest.RestoreTimestamp`), so an entity created
//! after the recovery point is one the recovery deletes and one that existed at
//! the recovery point and changed after it is one the recovery updates. No
//! earlier REVISION of an entity is stored, so applying a recovery
//! ([`UserPool::apply_recovery`]) removes the entities created after the
//! recovery point and leaves the values changed since then as they stand; it
//! never reports a change nothing performed.
//!
//! A child module of [`super`] rather than more of `state.rs`: one pool's
//! recoveries are one concern, read and written by the five operations of this
//! family and by nothing else.

use super::*;

/// "Amazon Cognito is generating the recovery preview, which might not be
/// available immediately. Write operations in the user pool are paused"
/// (`RestorationType.RestoreStatus`); one of the modelled
/// [`crate::ops::types::RESTORE_STATUS_TYPE_VALUES`].
pub const RESTORE_STATUS_PREVIEW_GENERATING: &str = "PREVIEW_GENERATING";

/// "The recovery preview is ready for review" — the status in which a recovery
/// is applied or discarded (`RestorationType.RestoreStatus`).
pub const RESTORE_STATUS_PREVIEW_GENERATED: &str = "PREVIEW_GENERATED";

/// "You canceled the recovery. Amazon Cognito resumed write operations and
/// didn't change your user pool data" (`RestorationType.RestoreStatus`).
pub const RESTORE_STATUS_PREVIEW_CANCELLED: &str = "PREVIEW_CANCELLED";

/// "You didn't start or cancel the recovery within 24 hours after you initiated
/// it" (`RestorationType.RestoreStatus`).
pub const RESTORE_STATUS_PREVIEW_EXPIRED: &str = "PREVIEW_EXPIRED";

/// "Amazon Cognito is restoring user data in the user pool to its state at the
/// recovery point" (`RestorationType.RestoreStatus`).
pub const RESTORE_STATUS_RESTORING: &str = "RESTORING";

/// The status a recovery that has been applied reaches
/// (`RestorationType.RestoreStatus`).
pub const RESTORE_STATUS_RESTORE_COMPLETED: &str = "RESTORE_COMPLETED";

/// How long after an initiation the recovery PREVIEW is due.
///
/// "Amazon Cognito pauses write operations in the user pool and generates a
/// recovery preview, which might not be available immediately"
/// (`InitiatePointInTimeRecovery`), so a recovery comes up
/// [`RESTORE_STATUS_PREVIEW_GENERATING`] and the clock makes
/// [`RESTORE_STATUS_PREVIEW_GENERATED`] due this long after the call. AWS takes
/// as long as it takes; this emulator makes the transition due shortly after
/// instead, and never at zero, so a caller acting straight after the initiation
/// still sees the generating status and the refusals that status carries.
pub const RECOVERY_PREVIEW_SPAN: Duration = Duration::from_millis(500);

/// How long after a `StartPointInTimeRecovery` the restore is due: a started
/// recovery is [`RESTORE_STATUS_RESTORING`] until the clock makes
/// [`RESTORE_STATUS_RESTORE_COMPLETED`] due, for the reason
/// [`RECOVERY_PREVIEW_SPAN`] states.
pub const RECOVERY_RESTORE_SPAN: Duration = Duration::from_millis(500);

/// How long a recovery preview stands before it expires: "If you don't start or
/// cancel the recovery within 24 hours after you initiate it, the recovery
/// preview expires ... The 24-hour period includes the time that Amazon Cognito
/// takes to generate the recovery preview" (`InitiatePointInTimeRecovery`), so
/// the window is measured from the initiation itself.
pub const RECOVERY_PREVIEW_EXPIRY_SPAN: Duration = Duration::from_secs(24 * 60 * 60);

/// How far in the past a recovery point has to be at the least: "The recovery
/// point must be at least 15 minutes in the past"
/// (`InitiatePointInTimeRecovery`).
pub const MINIMUM_RECOVERY_POINT_AGE: Duration = Duration::from_secs(15 * 60);

/// How far back a pool on the Essentials feature plan recovers: "With the
/// Essentials feature plan, you can recover your user pool to a point in time up
/// to 1 day in the past" (`InitiatePointInTimeRecovery`).
pub const ESSENTIALS_RECOVERY_PERIOD: Duration = Duration::from_secs(24 * 60 * 60);

/// How far back a pool on the Plus feature plan recovers: "With the Plus feature
/// plan, you can recover up to 14 days in the past"
/// (`InitiatePointInTimeRecovery`).
pub const PLUS_RECOVERY_PERIOD: Duration = Duration::from_secs(14 * 24 * 60 * 60);

/// The feature a tier refusal names for point-in-time recovery: "Your user pool
/// must be on the Essentials or Plus feature plan"
/// (`InitiatePointInTimeRecovery`), reported through
/// [`feature_unavailable_in_tier_message`] the way every other tier refusal of
/// this service is.
pub const POINT_IN_TIME_RECOVERY_FEATURE: &str = "Point-In-Time Recovery";

/// How many recovery previews of ONE pool may be created in
/// [`RECOVERY_PREVIEW_EXPIRY_SPAN`]: "You can create up to three recovery
/// previews of a user pool ... in a 24-hour period"
/// (`InitiatePointInTimeRecovery`).
pub const MAX_RECOVERY_PREVIEWS_PER_DAY: usize = 3;

/// How many recovery previews of ONE pool may be created in
/// [`RECOVERY_PREVIEW_MONTH`]: "You can create up to ten recovery previews of a
/// user pool in a 30-day period" (`InitiatePointInTimeRecovery`).
pub const MAX_RECOVERY_PREVIEWS_PER_MONTH: usize = 10;

/// The 30-day period [`MAX_RECOVERY_PREVIEWS_PER_MONTH`] counts over.
pub const RECOVERY_PREVIEW_MONTH: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// How many recoveries one ACCOUNT holds active at a time, across every user
/// pool it holds: "An Amazon Web Services account can have up to five active
/// recoveries at a time across all of its user pools"
/// (`InitiatePointInTimeRecovery`).
///
/// The same requirement publishes a limit for "an organization in Amazon Web
/// Services Organizations", which bounds a membership this emulator holds
/// nothing of — it serves one account — so the account's own limit is the wider
/// scope every initiation is counted against
/// ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::account_active_restorations`]).
pub const MAX_ACTIVE_RECOVERIES_PER_ACCOUNT: usize = 5;

/// How many recovery previews one ACCOUNT may create in
/// [`RECOVERY_PREVIEW_EXPIRY_SPAN`], across every user pool it holds: "You can
/// create up to three recovery previews of a user pool, ten recovery previews
/// in an Amazon Web Services account, and 15 recovery previews in an
/// organization in Amazon Web Services Organizations in a 24-hour period"
/// (`InitiatePointInTimeRecovery`), of which the account's is the wider scope
/// this emulator counts, for the reason
/// [`MAX_ACTIVE_RECOVERIES_PER_ACCOUNT`] states.
pub const MAX_RECOVERY_PREVIEWS_PER_ACCOUNT_DAY: usize = 10;

/// The entity a recovery preview reports a pool's user profiles under: "Users —
/// User profiles, including their attributes"
/// (`RestorePreviewType.Entity`).
const USERS_ENTITY: &str = "Users";

/// The entity a recovery preview reports a pool's groups under: "Groups — User
/// pool groups" (`RestorePreviewType.Entity`).
const GROUPS_ENTITY: &str = "Groups";

/// The entity a recovery preview reports its users' MFA settings under: "User
/// MFAs — The MFA settings of users" (`RestorePreviewType.Entity`).
const USER_MFAS_ENTITY: &str = "User MFAs";

/// The entity a recovery preview reports registered passkeys under: "Passkeys —
/// The passkeys that users registered" (`RestorePreviewType.Entity`).
const PASSKEYS_ENTITY: &str = "Passkeys";

/// The message an `InvalidParameterException` carries for a `RestoreTimestamp`
/// outside the window a recovery point may lie in: the member's own documented
/// requirement, which states both the floor and the per-plan ceiling
/// (`InitiatePointInTimeRecoveryRequest.RestoreTimestamp` in this service's
/// model).
pub const RECOVERY_POINT_OUTSIDE_PERIOD_MESSAGE: &str =
    "The recovery point must be at least 15 minutes in the past and within the recovery period \
     of your user pool feature plan: up to 1 day in the past with the Essentials feature plan, \
     or up to 14 days in the past with the Plus feature plan.";

/// The message an `InvalidParameterException` carries for a recovery point
/// before the pool itself existed: "The recovery point ... can't be earlier than
/// the creation time of the user pool" (`InitiatePointInTimeRecovery`), which
/// Amazon Cognito states by naming the member the point arrived in.
pub const RECOVERY_POINT_BEFORE_POOL_MESSAGE: &str =
    "RestoreTimestamp cannot be earlier than the user pool creation time.";

/// The message a `LimitExceededException` carries for a pool that is already
/// recovering: "A user pool can have only one active recovery at a time"
/// (`InitiatePointInTimeRecovery`).
pub const ONE_ACTIVE_RECOVERY_MESSAGE: &str =
    "A user pool can have only one active recovery at a time.";

/// The message a `ConcurrentModificationException` carries while the pool is
/// importing users: "You can't initiate a recovery while a user import job is in
/// progress in your user pool. Wait for the import job to complete, or stop it
/// with a `StopUserImportJob` request, and then initiate the recovery"
/// (`InitiatePointInTimeRecovery`).
pub const RECOVERY_DURING_IMPORT_MESSAGE: &str =
    "You can't initiate a recovery while a user import job is in progress in your user pool.";

/// The message a `ResourceNotFoundException` carries for a `RestoreId` the
/// addressed pool holds no recovery under.
///
/// A recovery is a RESTORE ORDER of the pool, which is the noun Amazon Cognito
/// states it by: the fixed text is `Restore order ` and ` does not exist.`,
/// wrapping the `RestoreId` the request carried. One function, so the describe,
/// the cancel and the start cannot word one lookup three ways.
#[must_use]
pub fn restoration_not_found_message(restore_id: &str) -> String {
    format!("Restore order {restore_id} does not exist.")
}

/// The message an `InvalidParameterException` carries for a recovery whose
/// status does not admit being APPLIED: "When the status is `PREVIEW_GENERATED`,
/// apply the recovery with a `StartPointInTimeRecovery` request"
/// (`InitiatePointInTimeRecovery`), so a recovery in any other status is not one
/// to apply, and the refusal reports the status it is in.
///
/// The fixed text names the status a recovery is applied from and ends in the
/// clause that carries the recovery's CURRENT status, read from the stored
/// record.
#[must_use]
pub fn recovery_not_startable_message(status: &str) -> String {
    format!(
        "Restore order must be in {RESTORE_STATUS_PREVIEW_GENERATED} status to start recovery. \
         Current: {status}"
    )
}

/// The message a request that WRITES a pool is refused with while a recovery of
/// that pool is outstanding: "Amazon Cognito pauses write operations in the user
/// pool" while the preview is being generated or stands and "write operations in
/// the user pool remain paused until the recovery is complete"
/// (`InitiatePointInTimeRecovery`, `StartPointInTimeRecovery`). Entirely fixed
/// text: nothing of the request or of the recovery appears in it.
pub const RECOVERY_PAUSES_WRITES_MESSAGE: &str =
    "Cannot modify user pool resources while point-in-time recovery is in progress.";

/// The message a `FeatureUnavailableInTierException` carries for a recovery
/// point further back than the pool's feature plan recovers, when a DEARER plan
/// recovers that far: the obstacle is the plan rather than the value, so the
/// refusal names the window the pool's own plan serves and the plan the request
/// would need.
///
/// `window` is the recovery period of the plan the pool is on
/// ([`recovery_period`]), stated in hours the way the published windows are
/// quoted, and `tier` the `UserPoolTierType` value of the plan that does recover
/// that far.
#[must_use]
pub fn recovery_point_needs_tier_message(window: Duration, tier: &str) -> String {
    let hours = window.as_secs() / 3600;
    format!(
        "Point-in-time recovery to a restore point older than {hours} hours requires the {tier} \
         pricing tier."
    )
}

/// The cheapest feature plan whose recovery window is WIDER than `period`, or
/// `None` when no plan recovers further back than that.
///
/// What a refusal of a recovery point past the pool's own window names: the plan
/// a caller would have to be on for that point, which is why such a point is a
/// plan limitation rather than a bad value — and on the plan with the widest
/// window there is no such plan, so the point is outside every published window.
#[must_use]
fn plan_recovering_further_back(period: Duration) -> Option<&'static str> {
    RECOVERY_PERIODS
        .iter()
        .find(|(_, window)| *window > period)
        .map(|(tier, _)| *tier)
}

/// Why a recovery point is not one a pool may be recovered to: the refusal it
/// earns, as the error class that refusal belongs to.
///
/// Two classes, because two different things can be wrong: a value outside every
/// published window is a bad parameter, while a value only a DEARER feature plan
/// recovers to is a limitation of the plan the pool is on —
/// `FeatureUnavailableInTierException` is thrown "when a feature that you
/// attempted to use or configure isn't included in your user pool's current
/// feature plan" (this service's model), which is exactly that.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryPointRefusal {
    /// The point is outside every published window, or earlier than the pool
    /// itself: a bad parameter, carrying this sentence.
    InvalidParameter(String),
    /// The point lies inside a dearer plan's window and outside the pool's own:
    /// a plan limitation, carrying this sentence.
    FeatureUnavailableInTier(String),
}

/// The message an `InvalidParameterException` carries for a recovery whose
/// status does not admit being DISCARDED: a cancel "resumed write operations and
/// didn't change your user pool data" (`RestorationType.RestoreStatus`), which
/// is only something a recovery whose preview is still standing can do, so a
/// recovery that has already been cancelled, applied or expired is not one to
/// discard and the refusal reports the status it is in.
#[must_use]
pub fn recovery_not_cancellable_message(status: &str) -> String {
    format!(
        "A recovery is discarded only in the {RESTORE_STATUS_PREVIEW_GENERATING} or \
         {RESTORE_STATUS_PREVIEW_GENERATED} status; this recovery is in the {status} status."
    )
}

/// The feature plans that serve point-in-time recovery, CHEAPEST FIRST, each
/// with the window it recovers over: "your user pool must be on the Essentials or
/// Plus feature plan. With the Essentials feature plan, you can recover your user
/// pool to a point in time up to 1 day in the past. With the Plus feature plan,
/// you can recover up to 14 days in the past" (`InitiatePointInTimeRecovery`).
///
/// One table, so the window a pool recovers over ([`recovery_period`]) and the
/// plan a point past that window would need ([`plan_recovering_further_back`])
/// cannot disagree about which plan serves what.
const RECOVERY_PERIODS: [(&str, Duration); 2] = [
    (ESSENTIALS_USER_POOL_TIER, ESSENTIALS_RECOVERY_PERIOD),
    (PLUS_USER_POOL_TIER, PLUS_RECOVERY_PERIOD),
];

/// How far back a pool on `tier` may recover, or `None` when that feature plan
/// does not serve point-in-time recovery at all: "Your user pool must be on the
/// Essentials or Plus feature plan. With the Essentials feature plan, you can
/// recover your user pool to a point in time up to 1 day in the past. With the
/// Plus feature plan, you can recover up to 14 days in the past"
/// (`InitiatePointInTimeRecovery`).
///
/// An unmodelled plan serves nothing beyond the cheapest one
/// ([`user_pool_tier_includes`]), so it recovers nothing.
#[must_use]
pub fn recovery_period(tier: &str) -> Option<Duration> {
    RECOVERY_PERIODS
        .iter()
        .find(|(plan, _)| *plan == tier)
        .map(|(_, window)| *window)
}

/// `at` as the instant it names, or `None` when it names none this host can
/// represent.
///
/// A `DateType` member arrives as a wire timestamp and every rule about a
/// recovery point is asked of an instant, so the conversion is this one function
/// rather than per-operation arithmetic. It is the inverse of [`to_date_time`].
#[must_use]
pub fn instant_of(at: &::aws_smithy_types::DateTime) -> Option<SystemTime> {
    let seconds = Duration::from_secs(at.secs().unsigned_abs());
    let nanos = Duration::from_nanos(u64::from(at.subsec_nanos()));
    if at.secs() >= 0 {
        UNIX_EPOCH.checked_add(seconds)?.checked_add(nanos)
    } else {
        UNIX_EPOCH.checked_sub(seconds)?.checked_add(nanos)
    }
}

/// One point-in-time recovery of a user pool: what an initiation stored, which
/// is what every later read of that recovery renders.
#[derive(Debug, Clone)]
pub struct Restoration {
    /// "The ID of the recovery. Use this ID in requests to describe, start, or
    /// cancel the recovery" (`RestorationType.RestoreId`), minted per
    /// initiation; the key this record is stored under.
    pub restore_id: String,
    /// "The point in time that the recovery restores the user pool to"
    /// (`RestorationType.RestoreTimestamp`) — the instant the request named.
    pub restore_timestamp: SystemTime,
    /// "The end of the period of changes that the recovery reverts. This time is
    /// shortly after the time that you initiated the recovery"
    /// (`RestorationType.TriggerTimestamp`): the instant the initiation was
    /// served, which is also where [`RECOVERY_PREVIEW_EXPIRY_SPAN`] is measured
    /// from.
    pub trigger_timestamp: SystemTime,
    /// The instant the clock owes this recovery's preview. Stored, never slept
    /// on: a read computes the status from it ([`Restoration::status`]).
    pub preview_generated_at: SystemTime,
    /// "The recovery preview. For each type of entity, the preview shows the
    /// number of entities that the recovery creates, updates, and deletes"
    /// (`RestorationType.RestorePreview`), counted off the pool's own entities
    /// when the recovery was initiated ([`UserPool::restore_preview`]) and kept,
    /// so every later read reports the preview that was generated rather than
    /// one recounted against a pool that has moved on.
    pub restore_preview: Vec<RestorePreviewType>,
    /// When a `CancelPointInTimeRecovery` discarded this recovery, absent until
    /// one does.
    pub cancelled_at: Option<SystemTime>,
    /// When a `StartPointInTimeRecovery` applied this recovery, absent until one
    /// does.
    pub started_at: Option<SystemTime>,
    /// The instant the clock owes an applied recovery its terminal status,
    /// absent until it is applied. Stored, never slept on.
    pub restore_completed_at: Option<SystemTime>,
}

impl Restoration {
    /// A new recovery of a pool to `restore_timestamp`, initiated at `now`:
    /// [`RESTORE_STATUS_PREVIEW_GENERATING`] until the clock makes its preview
    /// due one [`RECOVERY_PREVIEW_SPAN`] later.
    ///
    /// `restore_preview` is the preview counted off the pool as it stands at the
    /// initiation ([`UserPool::restore_preview`]).
    #[must_use]
    pub fn new(
        restore_id: String,
        restore_timestamp: SystemTime,
        restore_preview: Vec<RestorePreviewType>,
        now: SystemTime,
    ) -> Self {
        Self {
            restore_id,
            restore_timestamp,
            trigger_timestamp: now,
            preview_generated_at: now + RECOVERY_PREVIEW_SPAN,
            restore_preview,
            cancelled_at: None,
            started_at: None,
            restore_completed_at: None,
        }
    }

    /// This recovery's `RestoreStatusType` as of `now`, computed from the stored
    /// instants: an applied recovery is [`RESTORE_STATUS_RESTORING`] until the
    /// clock has made its restore due and [`RESTORE_STATUS_RESTORE_COMPLETED`]
    /// from then on, a discarded one [`RESTORE_STATUS_PREVIEW_CANCELLED`], one
    /// that was neither applied nor discarded within
    /// [`RECOVERY_PREVIEW_EXPIRY_SPAN`] of its initiation
    /// [`RESTORE_STATUS_PREVIEW_EXPIRED`], and otherwise
    /// [`RESTORE_STATUS_PREVIEW_GENERATING`] until the clock has made its
    /// preview due and [`RESTORE_STATUS_PREVIEW_GENERATED`] from then on.
    ///
    /// A pure read: the status is COMPUTED, so asking for it changes nothing a
    /// later caller sees.
    #[must_use]
    pub fn status(&self, now: SystemTime) -> &'static str {
        if let Some(completed_at) = self.restore_completed_at {
            return if now >= completed_at {
                RESTORE_STATUS_RESTORE_COMPLETED
            } else {
                RESTORE_STATUS_RESTORING
            };
        }
        if self.cancelled_at.is_some() {
            return RESTORE_STATUS_PREVIEW_CANCELLED;
        }
        if now >= self.trigger_timestamp + RECOVERY_PREVIEW_EXPIRY_SPAN {
            return RESTORE_STATUS_PREVIEW_EXPIRED;
        }
        if now >= self.preview_generated_at {
            RESTORE_STATUS_PREVIEW_GENERATED
        } else {
            RESTORE_STATUS_PREVIEW_GENERATING
        }
    }

    /// Whether this recovery is ACTIVE as of `now` — the pool is paused for it,
    /// so it is the one recovery the pool may hold
    /// ([`ONE_ACTIVE_RECOVERY_MESSAGE`]): its preview is being generated or
    /// stands, or its restore is running. A cancelled, expired or completed
    /// recovery is over and holds nothing up.
    #[must_use]
    pub fn is_active(&self, now: SystemTime) -> bool {
        matches!(
            self.status(now),
            RESTORE_STATUS_PREVIEW_GENERATING
                | RESTORE_STATUS_PREVIEW_GENERATED
                | RESTORE_STATUS_RESTORING
        )
    }

    /// Whether this recovery may be APPLIED as of `now`: only from
    /// [`RESTORE_STATUS_PREVIEW_GENERATED`], the status in which "apply the
    /// recovery with a `StartPointInTimeRecovery` request"
    /// (`InitiatePointInTimeRecovery`).
    #[must_use]
    pub fn is_startable(&self, now: SystemTime) -> bool {
        self.status(now) == RESTORE_STATUS_PREVIEW_GENERATED
    }

    /// Whether this recovery may be DISCARDED as of `now`: while its preview is
    /// standing or still being generated, which is the window in which a cancel
    /// "resumed write operations and didn't change your user pool data"
    /// (`RestorationType.RestoreStatus`).
    #[must_use]
    pub fn is_cancellable(&self, now: SystemTime) -> bool {
        matches!(
            self.status(now),
            RESTORE_STATUS_PREVIEW_GENERATING | RESTORE_STATUS_PREVIEW_GENERATED
        )
    }

    /// Record that this recovery was discarded at `now`, which makes it
    /// [`RESTORE_STATUS_PREVIEW_CANCELLED`] from that instant.
    pub fn cancel(&mut self, now: SystemTime) {
        self.cancelled_at = Some(now);
    }

    /// Record that this recovery was applied at `now`, which makes it
    /// [`RESTORE_STATUS_RESTORING`] and its terminal status due one
    /// [`RECOVERY_RESTORE_SPAN`] later.
    pub fn start(&mut self, now: SystemTime) {
        self.started_at = Some(now);
        self.restore_completed_at = Some(now + RECOVERY_RESTORE_SPAN);
    }

    /// The modelled view of this recovery as of `now`, rendered from what is
    /// stored.
    ///
    /// The preview is reported once the clock has made it due: a recovery whose
    /// preview "might not be available immediately"
    /// (`InitiatePointInTimeRecovery`) reports none until it is generated,
    /// rather than reporting counts as a preview that was not ready.
    #[must_use]
    pub fn to_restoration_type(&self, now: SystemTime) -> RestorationType {
        let status = self.status(now);
        RestorationType {
            restore_id: Some(self.restore_id.clone()),
            restore_status: Some(status.to_string()),
            restore_timestamp: Some(to_date_time(self.restore_timestamp)),
            trigger_timestamp: Some(to_date_time(self.trigger_timestamp)),
            restore_preview: (status != RESTORE_STATUS_PREVIEW_GENERATING)
                .then(|| self.restore_preview.clone()),
        }
    }

    /// The SUMMARY view a listing renders of this recovery as of `now`: "A
    /// summary of a point-in-time recovery of a user pool"
    /// (`RestorationDescriptionType`), which carries the recovery's id, its
    /// status, its recovery point and the end of the period of changes the
    /// recovery reverts, and no preview.
    ///
    /// `TriggerTimestamp` is reported on every listed recovery for the reason
    /// the member states: "the recovery reverts changes to user data that
    /// occurred between `RestoreTimestamp` and `TriggerTimestamp`"
    /// (`RestorationType.TriggerTimestamp`), so a summary without it names one
    /// end of that period and not the other. The published model snapshot
    /// declares the summary without the member and AWS answers it, so the shape
    /// is declared from this crate's overlay model
    /// (`smithy-model/LOCAL-ADDITIONS.md`).
    #[must_use]
    pub fn to_restoration_description_type(&self, now: SystemTime) -> RestorationDescriptionType {
        RestorationDescriptionType {
            restore_id: Some(self.restore_id.clone()),
            restore_status: Some(self.status(now).to_string()),
            restore_timestamp: Some(to_date_time(self.restore_timestamp)),
            trigger_timestamp: Some(to_date_time(self.trigger_timestamp)),
        }
    }
}

impl UserPool {
    /// The recovery this pool holds under `restore_id`, or `None` when it holds
    /// none.
    #[must_use]
    pub fn restoration(&self, restore_id: &str) -> Option<&Restoration> {
        self.restorations.get(restore_id)
    }

    /// The recovery this pool holds under `restore_id`, for a call that moves
    /// it.
    pub fn restoration_mut(&mut self, restore_id: &str) -> Option<&mut Restoration> {
        self.restorations.get_mut(restore_id)
    }

    /// The recovery of this pool that is ACTIVE as of `now`, or `None` when none
    /// is: the one a further initiation is refused for
    /// ([`ONE_ACTIVE_RECOVERY_MESSAGE`]). A pure read.
    #[must_use]
    pub fn active_restoration(&self, now: SystemTime) -> Option<&Restoration> {
        self.restorations
            .values()
            .find(|restoration| restoration.is_active(now))
    }

    /// How many recoveries of this pool were initiated in the `window` ending at
    /// `now`, which is what the published preview quotas are counted over
    /// ([`MAX_RECOVERY_PREVIEWS_PER_DAY`],
    /// [`MAX_RECOVERY_PREVIEWS_PER_MONTH`]). A pure read.
    #[must_use]
    pub fn restorations_initiated_within(&self, window: Duration, now: SystemTime) -> usize {
        let since = now.checked_sub(window).unwrap_or(UNIX_EPOCH);
        self.restorations
            .values()
            .filter(|restoration| restoration.trigger_timestamp >= since)
            .count()
    }

    /// Whether this pool is importing users as of `now`, which is the state no
    /// recovery may be initiated during ([`RECOVERY_DURING_IMPORT_MESSAGE`]). A
    /// pure read.
    #[must_use]
    pub fn user_import_in_progress(&self, now: SystemTime) -> bool {
        self.user_import_jobs
            .values()
            .any(|job| job.is_running(now))
    }

    /// Why a recovery point of `point` is not one this pool may be recovered to
    /// as of `now`, or `None` when it is one.
    ///
    /// Three published requirements bound it, and this one function asks all
    /// three so the initiation and any later reader cannot disagree: the point
    /// is "at least 15 minutes in the past" ([`MINIMUM_RECOVERY_POINT_AGE`]),
    /// inside the recovery period of the pool's feature plan
    /// ([`recovery_period`]) and not "earlier than the creation time of the user
    /// pool" (`InitiatePointInTimeRecovery`). A pure read.
    ///
    /// A feature plan that serves no recovery at all admits no recovery point,
    /// which the tier gate of the initiating operation answers ahead of this
    /// question with its own modelled refusal.
    ///
    /// A point further back than the pool's OWN plan recovers is refused as the
    /// PLAN limitation it is where a dearer plan recovers further back
    /// ([`plan_recovering_further_back`]), and as a bad parameter where none
    /// does: "with the Essentials feature plan, you can recover your user pool to
    /// a point in time up to 1 day in the past. With the Plus feature plan, you
    /// can recover up to 14 days in the past" (`InitiatePointInTimeRecovery`), so
    /// a point past the window of any plan but the widest is served by a feature
    /// plan this pool is not on rather than by no plan at all.
    #[must_use]
    pub fn recovery_point_refusal(
        &self,
        point: SystemTime,
        now: SystemTime,
    ) -> Option<RecoveryPointRefusal> {
        let outside = Some(RecoveryPointRefusal::InvalidParameter(
            RECOVERY_POINT_OUTSIDE_PERIOD_MESSAGE.to_string(),
        ));
        let latest = now
            .checked_sub(MINIMUM_RECOVERY_POINT_AGE)
            .unwrap_or(UNIX_EPOCH);
        if point > latest {
            return outside;
        }
        let Some(period) = recovery_period(&self.user_pool_tier) else {
            return outside;
        };
        let earliest = now.checked_sub(period).unwrap_or(UNIX_EPOCH);
        if point < earliest {
            return match plan_recovering_further_back(period) {
                Some(tier) => Some(RecoveryPointRefusal::FeatureUnavailableInTier(
                    recovery_point_needs_tier_message(period, tier),
                )),
                None => outside,
            };
        }
        if point < self.creation_date {
            return Some(RecoveryPointRefusal::InvalidParameter(
                RECOVERY_POINT_BEFORE_POOL_MESSAGE.to_string(),
            ));
        }
        None
    }

    /// Whether this pool's WRITES are paused as of `now`, which they are while a
    /// recovery of it is outstanding.
    ///
    /// "Amazon Cognito pauses write operations in the user pool and generates a
    /// recovery preview" (`InitiatePointInTimeRecovery`) and "write operations in
    /// the user pool remain paused until the recovery is complete"
    /// (`StartPointInTimeRecovery`), which is the span a recovery is ACTIVE over
    /// ([`Restoration::is_active`]): the three statuses the model documents the
    /// pause for, and no other. A cancel "resumed write operations"
    /// (`RestorationType.RestoreStatus`), and so does an expiry or a completed
    /// restore, so the pause lifts with the recovery and needs nothing cleared.
    /// A pure read.
    #[must_use]
    pub fn writes_paused_for_recovery(&self, now: SystemTime) -> bool {
        self.active_restoration(now).is_some()
    }

    /// This pool's recoveries MOST RECENT FIRST, which is the order a listing
    /// reports them in: "the response lists the most recent recoveries first"
    /// (`ListPointInTimeRecoveries`).
    ///
    /// A recovery's `TriggerTimestamp` is when it was initiated, so that instant
    /// is what "most recent" orders by; two initiated at the very same instant
    /// are ordered by their `RestoreId`, so the order is total and the page a
    /// pagination token indexes into is stable. A pure read.
    #[must_use]
    pub fn restorations_most_recent_first(&self) -> Vec<&Restoration> {
        let mut ordered: Vec<&Restoration> = self.restorations.values().collect();
        ordered.sort_by(|left, right| {
            right
                .trigger_timestamp
                .cmp(&left.trigger_timestamp)
                .then_with(|| left.restore_id.cmp(&right.restore_id))
        });
        ordered
    }

    /// The recovery PREVIEW of recovering this pool to `point`: for each type of
    /// entity, how many of them the recovery creates, updates and deletes.
    ///
    /// A recovery "reverts changes to user data that occurred after this time"
    /// (`InitiatePointInTimeRecoveryRequest.RestoreTimestamp`), so each count is
    /// read off the entities' own stored instants: an entity created after the
    /// recovery point is one the recovery DELETES, and one that existed at the
    /// recovery point and was modified after it is one the recovery UPDATES. An
    /// entity the recovery would CREATE is one that existed at the recovery point
    /// and was deleted after it; no tombstone of a deleted entity is stored, so
    /// that count is the zero the model defaults it to rather than a number
    /// nothing was counted for.
    ///
    /// The entity types are the published ones, in the order
    /// `RestorePreviewType.Entity` lists them, and every type is reported — the
    /// counts are what the preview is FOR, so a type the recovery leaves alone
    /// reports zeros rather than being left out. A pure read.
    #[must_use]
    pub fn restore_preview(&self, point: SystemTime) -> Vec<RestorePreviewType> {
        let users_created = self
            .users
            .values()
            .filter(|user| user.user_create_date > point)
            .count();
        let users_updated = self
            .users
            .values()
            .filter(|user| user.user_create_date <= point && user.user_last_modified_date > point)
            .count();
        let groups_created = self
            .groups
            .values()
            .filter(|group| group.creation_date > point)
            .count();
        let groups_updated = self
            .groups
            .values()
            .filter(|group| group.creation_date <= point && group.last_modified_date > point)
            .count();
        // "The MFA settings of users" are an entity of their own, held on the
        // profile they belong to, so a profile that carries settings at all is
        // what one of them is counted off: a profile created after the recovery
        // point takes its settings with it, and one that existed at the recovery
        // point and changed after it has its settings reverted with it.
        let mfa_created = self
            .users
            .values()
            .filter(|user| user.holds_mfa_settings() && user.user_create_date > point)
            .count();
        let mfa_updated = self
            .users
            .values()
            .filter(|user| {
                user.holds_mfa_settings()
                    && user.user_create_date <= point
                    && user.user_last_modified_date > point
            })
            .count();
        // A passkey is registered and deleted but never modified
        // (`WebAuthnCredentialDescription` carries a creation instant and no
        // modification instant), so the recovery deletes the ones registered
        // after the recovery point and updates none.
        let passkeys_created = self
            .users
            .values()
            .flat_map(|user| user.web_authn_credentials.iter())
            .filter(|credential| credential.created_at > point)
            .count();
        vec![
            entity_preview(USERS_ENTITY, users_updated, users_created),
            entity_preview(GROUPS_ENTITY, groups_updated, groups_created),
            entity_preview(USER_MFAS_ENTITY, mfa_updated, mfa_created),
            entity_preview(PASSKEYS_ENTITY, 0, passkeys_created),
        ]
    }

    /// APPLY a recovery of this pool to `point`, and answer the usernames of the
    /// profiles it removed so the caller can drop the sign-in state those
    /// profiles held.
    ///
    /// What is applied is what the preview counted as a DELETE
    /// ([`UserPool::restore_preview`]): the entities created after the recovery
    /// point, which "were created after it" and which the recovery therefore
    /// deletes. No earlier revision of an entity is stored, so nothing is
    /// rewritten to a value this service never held — "Users who changed their
    /// password after the recovery point keep their current password"
    /// (`InitiatePointInTimeRecovery`) is already that shape — and nothing the
    /// recovery did not do is reported.
    ///
    /// A recovery "doesn't restore user pool configuration, for example app
    /// clients, the attribute schema, encryption settings, or multi-Region
    /// replication settings" (`InitiatePointInTimeRecovery`), so the pool's own
    /// configuration and its app clients are left exactly as they stand.
    pub fn apply_recovery(&mut self, point: SystemTime) -> Vec<String> {
        let removed: Vec<String> = self
            .users
            .values()
            .filter(|user| user.user_create_date > point)
            .map(|user| user.username.clone())
            .collect();
        self.users.retain(|_, user| user.user_create_date <= point);
        self.groups.retain(|_, group| group.creation_date <= point);
        for user in self.users.values_mut() {
            user.web_authn_credentials
                .retain(|credential| credential.created_at <= point);
        }
        removed
    }
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// How many recoveries this ACCOUNT holds active as of `now`, counted across
    /// every user pool it holds ([`Restoration::is_active`]) — the scope
    /// [`MAX_ACTIVE_RECOVERIES_PER_ACCOUNT`] is published for. A pure read.
    #[must_use]
    pub fn account_active_restorations(&self, now: SystemTime) -> usize {
        self.user_pools
            .values()
            .flat_map(|pool| pool.restorations.values())
            .filter(|restoration| restoration.is_active(now))
            .count()
    }

    /// How many recoveries this ACCOUNT initiated in the `window` ending at
    /// `now`, counted across every user pool it holds — the scope
    /// [`MAX_RECOVERY_PREVIEWS_PER_ACCOUNT_DAY`] is published for. A pure read.
    ///
    /// The window itself is ONE pool's own reader summed over the pools
    /// ([`UserPool::restorations_initiated_within`]), so "initiated within the
    /// window" has one definition and the pool and account scopes cannot drift
    /// apart.
    #[must_use]
    pub fn account_restorations_initiated_within(
        &self,
        window: Duration,
        now: SystemTime,
    ) -> usize {
        self.user_pools
            .values()
            .map(|pool| pool.restorations_initiated_within(window, now))
            .sum()
    }
}

impl User {
    /// Whether this profile carries MFA SETTINGS at all — the entity a recovery
    /// preview reports under [`USER_MFAS_ENTITY`]: a factor the user prefers, the
    /// factors it has activated, or the delivery addresses an activated factor
    /// uses.
    #[must_use]
    pub fn holds_mfa_settings(&self) -> bool {
        self.preferred_mfa_setting.is_some()
            || !self.mfa_setting_list.is_empty()
            || !self.mfa_options.is_empty()
    }
}

/// One row of a recovery preview: `entity` with the number of entities of that
/// type the recovery updates and deletes, and the zero creates
/// [`UserPool::restore_preview`] explains.
fn entity_preview(entity: &str, updated: usize, deleted: usize) -> RestorePreviewType {
    RestorePreviewType {
        entity: Some(entity.to_string()),
        create_count: 0,
        update_count: i64::try_from(updated).unwrap_or(i64::MAX),
        delete_count: i64::try_from(deleted).unwrap_or(i64::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recovery with no preview rows, initiated at `now` — the record every
    /// status row below moves from.
    fn initiated(now: SystemTime) -> Restoration {
        Restoration::new("r".to_string(), now - PLUS_RECOVERY_PERIOD, Vec::new(), now)
    }

    /// The status a recovery reports is computed from the stored instants, and
    /// each transition is due only once `now` has REACHED the instant that owes
    /// it. One row per (case, the recovery as it stands, the instant the
    /// question is asked at, the status owed).
    #[test]
    fn a_recovery_reports_the_status_its_stored_instants_owe() {
        let start = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let cancelled = |at: SystemTime| {
            let mut restoration = initiated(start);
            restoration.cancel(at);
            restoration
        };
        let started = |at: SystemTime| {
            let mut restoration = initiated(start);
            restoration.start(at);
            restoration
        };
        let rows: Vec<(&str, Restoration, SystemTime, &str)> = vec![
            (
                "the instant it was initiated",
                initiated(start),
                start,
                RESTORE_STATUS_PREVIEW_GENERATING,
            ),
            (
                "one instant before the preview is due",
                initiated(start),
                start + RECOVERY_PREVIEW_SPAN - Duration::from_millis(1),
                RESTORE_STATUS_PREVIEW_GENERATING,
            ),
            (
                "exactly when the preview is due",
                initiated(start),
                start + RECOVERY_PREVIEW_SPAN,
                RESTORE_STATUS_PREVIEW_GENERATED,
            ),
            (
                "one second before the preview expires",
                initiated(start),
                start + RECOVERY_PREVIEW_EXPIRY_SPAN - Duration::from_secs(1),
                RESTORE_STATUS_PREVIEW_GENERATED,
            ),
            (
                "exactly when the preview expires",
                initiated(start),
                start + RECOVERY_PREVIEW_EXPIRY_SPAN,
                RESTORE_STATUS_PREVIEW_EXPIRED,
            ),
            (
                "discarded while the preview was still being generated",
                cancelled(start),
                start,
                RESTORE_STATUS_PREVIEW_CANCELLED,
            ),
            (
                "discarded, asked long after the preview would have expired",
                cancelled(start),
                start + 2 * RECOVERY_PREVIEW_EXPIRY_SPAN,
                RESTORE_STATUS_PREVIEW_CANCELLED,
            ),
            (
                "applied, before the restore is due",
                started(start + RECOVERY_PREVIEW_SPAN),
                start + RECOVERY_PREVIEW_SPAN,
                RESTORE_STATUS_RESTORING,
            ),
            (
                "applied, exactly when the restore is due",
                started(start + RECOVERY_PREVIEW_SPAN),
                start + RECOVERY_PREVIEW_SPAN + RECOVERY_RESTORE_SPAN,
                RESTORE_STATUS_RESTORE_COMPLETED,
            ),
            (
                "applied, long after the preview window would have ended",
                started(start + RECOVERY_PREVIEW_SPAN),
                start + 2 * RECOVERY_PREVIEW_EXPIRY_SPAN,
                RESTORE_STATUS_RESTORE_COMPLETED,
            ),
        ];

        for (case, restoration, now, expected) in rows {
            let actual = restoration.status(now);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected status {expected}, got {actual}"
            );
            // What the status ADMITS follows from the status itself, so the two
            // questions every operation of the family asks agree with it.
            assert_eq!(
                restoration.is_startable(now),
                expected == RESTORE_STATUS_PREVIEW_GENERATED,
                "case {case:?}: a recovery in {expected} is applied only from \
                 {RESTORE_STATUS_PREVIEW_GENERATED}, got {}",
                restoration.is_startable(now)
            );
            assert_eq!(
                restoration.is_cancellable(now),
                expected == RESTORE_STATUS_PREVIEW_GENERATING
                    || expected == RESTORE_STATUS_PREVIEW_GENERATED,
                "case {case:?}: a recovery in {expected} is discarded only while its preview \
                 stands, got {}",
                restoration.is_cancellable(now)
            );
        }
    }

    /// The preview is reported only once the clock has made it due.
    #[test]
    fn a_preview_is_reported_only_once_it_is_generated() {
        let start = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let restoration = Restoration::new(
            "r".to_string(),
            start - PLUS_RECOVERY_PERIOD,
            vec![entity_preview(USERS_ENTITY, 1, 2)],
            start,
        );
        for (case, now, reported) in [
            ("while the preview is being generated", start, false),
            (
                "once the preview is due",
                start + RECOVERY_PREVIEW_SPAN,
                true,
            ),
        ] {
            let rendered = restoration.to_restoration_type(now);
            assert_eq!(
                rendered.restore_preview.is_some(),
                reported,
                "case {case:?}: expected a preview to be reported: {reported}, got {:?}",
                rendered.restore_preview
            );
        }
    }

    /// A wire timestamp names the instant it carries, over the epoch itself, an
    /// instant after it carrying a fraction of a second, and instants before it
    /// — where a timestamp's whole seconds are the floor and its fraction is
    /// still counted forwards.
    #[test]
    fn a_wire_timestamp_names_the_instant_it_carries() {
        for (case, millis, expected) in [
            ("the epoch", 0_i64, UNIX_EPOCH),
            (
                "a second after the epoch",
                1_000,
                UNIX_EPOCH + Duration::from_secs(1),
            ),
            (
                "a recent instant with whole milliseconds",
                1_800_000_000_250,
                UNIX_EPOCH + Duration::from_millis(1_800_000_000_250),
            ),
            (
                "an instant a whole number of seconds before the epoch",
                -1_000_000_000,
                UNIX_EPOCH - Duration::from_secs(1_000_000),
            ),
            (
                "an instant before the epoch carrying a fraction",
                -1_500,
                UNIX_EPOCH - Duration::from_millis(1_500),
            ),
        ] {
            let at = ::aws_smithy_types::DateTime::from_millis(millis);
            let actual = instant_of(&at);
            assert_eq!(
                actual,
                Some(expected),
                "case {case:?}: expected the instant {expected:?}, got {actual:?}"
            );
        }
    }
}
