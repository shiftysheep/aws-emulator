// SPDX-License-Identifier: CC0-1.0

//! Scheduled actions: the changes a domain has queued rather than taken yet.
//!
//! `ListScheduledActions` reports them and `UpdateScheduledAction` moves one to another
//! time or applies it now, both from the ONE [`ScheduledChange`] record below — so the
//! action a listing reports and the action an update moves are the same record.

use super::*;

/// One configuration change scheduled on a domain, as this emulator persists it.
///
/// A scheduled action has an identity of its own — an action id, a type, a severity and
/// the instant it is to happen: `ListScheduledActions` reports it,
/// `DescribeDomainAutoTunes` reports the Auto-Tune ones among them and
/// `UpdateScheduledAction` reschedules it, so this is the ONE shape all of them reach.
/// A blue/green Auto-Tune enhancement is held as a record of its own on the domain,
/// while the domain's service software update is this shape read off the one
/// [`ServiceSoftware`] record the service-software operations move
/// ([`Domain::service_software_action`]) — so the listing and the
/// `ServiceSoftwareOptions` every descriptor reports cannot disagree about the update a
/// domain has.
///
/// Its members are kept as the values the model's own enums admit (`ActionType`,
/// `ActionSeverity`, `ScheduledBy`, `ActionStatus`) so the report is the stored
/// record rather than a second derivation of it.
#[derive(Debug, Clone)]
pub struct ScheduledChange {
    /// `ScheduledAction$Id`: "the unique identifier of the scheduled action". Unique
    /// per domain, so it is the key the domain holds the record under and the place a
    /// pagination token names.
    pub id: String,
    /// `ScheduledAction$Type`, one of `ActionType`'s values: which change is
    /// scheduled.
    pub action_type: String,
    /// `ScheduledAction$Severity`, one of `ActionSeverity`'s values.
    pub severity: String,
    /// The instant the change is scheduled to happen, reported as
    /// `ScheduledAction$ScheduledTime`.
    pub scheduled_at: SystemTime,
    /// `ScheduledAction$Description`: "a description of the action to be taken",
    /// absent where the type and severity say it all.
    pub description: Option<String>,
    /// `ScheduledAction$ScheduledBy`, one of `ScheduledBy`'s values: whether a caller
    /// scheduled this change or the service did.
    pub scheduled_by: String,
    /// `ScheduledAction$Status`, one of `ActionStatus`'s values: where the change is
    /// in its own lifecycle.
    pub status: String,
    /// `ScheduledAction$Mandatory`: "whether the action is required or optional".
    pub mandatory: bool,
    /// `ScheduledAction$Cancellable`: "whether or not the scheduled action is
    /// cancellable".
    pub cancellable: bool,
}

impl ScheduledChange {
    /// This record as `ScheduledAction` — the ONE projection of it, so every operation
    /// that reports a scheduled action reports the same values.
    pub fn to_action(&self) -> ScheduledAction {
        ScheduledAction {
            id: self.id.clone(),
            r#type: self.action_type.clone(),
            severity: self.severity.clone(),
            scheduled_time: epoch_millis(self.scheduled_at),
            description: self.description.clone(),
            scheduled_by: Some(self.scheduled_by.clone()),
            status: Some(self.status.clone()),
            mandatory: Some(self.mandatory),
            cancellable: Some(self.cancellable),
        }
    }

    /// Whether this scheduled change is an Auto-Tune optimization of the domain.
    ///
    /// `ScheduledAutoTuneDetails$ActionType` is a `ScheduledAutoTuneActionType`, a
    /// SUBSET of the `ActionType` a scheduled change carries: a change of a type
    /// outside that subset (a service software update) has no `AutoTune` form at all,
    /// so it belongs to the scheduled-action listing and not to the Auto-Tune one.
    /// The subset is the model's own enum, as generated into
    /// [`SCHEDULED_AUTO_TUNE_ACTION_TYPE_VALUES`], so no second list of it is kept
    /// here.
    pub fn is_auto_tune(&self) -> bool {
        SCHEDULED_AUTO_TUNE_ACTION_TYPE_VALUES.contains(&self.action_type.as_str())
    }

    /// This record as `AutoTune` — the ONE projection of an Auto-Tune optimization, so
    /// the Auto-Tune report and the scheduled-action listing cannot describe the same
    /// change differently.
    ///
    /// `AutoTuneType` admits only `SCHEDULED_ACTION`, and the detail container carries
    /// the stored instant as `Date` ("the date and time when the Auto-Tune action is
    /// scheduled for the domain"), the stored type and severity, and the stored
    /// description as `Action` ("a description of the Auto-Tune action") — absent for
    /// a change stored without one.
    pub fn to_auto_tune(&self) -> AutoTune {
        AutoTune {
            auto_tune_type: Some(AUTO_TUNE_TYPE_SCHEDULED_ACTION.to_string()),
            auto_tune_details: Some(AutoTuneDetails {
                scheduled_auto_tune_details: Some(ScheduledAutoTuneDetails {
                    date: Some(datetime(self.scheduled_at)),
                    action_type: Some(self.action_type.clone()),
                    action: self.description.clone(),
                    severity: Some(self.severity.clone()),
                }),
            }),
        }
    }

    /// Whether the service has already begun or finished this change, so there is no
    /// longer an instant of it left to move: `ActionStatus`'s
    /// [`ACTION_STATUS_IN_PROGRESS`] and [`ACTION_STATUS_COMPLETED`].
    pub fn under_way(&self) -> bool {
        self.status == ACTION_STATUS_IN_PROGRESS || self.status == ACTION_STATUS_COMPLETED
    }

    /// Re-time this change to `at`, as a caller's reschedule leaves the record.
    ///
    /// The instant is the whole of what the caller chose; the other two members the
    /// move settles follow from the call itself: the change is now one a caller
    /// scheduled rather than one the service picked the time of, and a change that has
    /// been given an instant to happen at is waiting for it.
    pub fn reschedule(&mut self, at: SystemTime) {
        self.scheduled_at = at;
        self.scheduled_by = SCHEDULED_BY_CUSTOMER.to_string();
        self.status = ACTION_STATUS_PENDING_UPDATE.to_string();
    }
}

/// `ActionStatus`'s `PENDING_UPDATE`: the change has an instant to happen at and is
/// waiting for it.
pub const ACTION_STATUS_PENDING_UPDATE: &str = "PENDING_UPDATE";

/// `ActionType`'s `SERVICE_SOFTWARE_UPDATE`: the scheduled change is a service software
/// update — the one `ActionType` value outside the Auto-Tune subset
/// ([`SCHEDULED_AUTO_TUNE_ACTION_TYPE_VALUES`]).
pub const ACTION_TYPE_SERVICE_SOFTWARE_UPDATE: &str = "SERVICE_SOFTWARE_UPDATE";

/// `ActionSeverity`'s `HIGH`: the most pressing grade a scheduled change carries.
pub const ACTION_SEVERITY_HIGH: &str = "HIGH";

/// `ActionSeverity`'s `MEDIUM`: the middle grade of the three the model admits.
pub const ACTION_SEVERITY_MEDIUM: &str = "MEDIUM";

/// `ScheduledBy`'s `SYSTEM`: the service, rather than a caller, chose when this change
/// happens.
pub const SCHEDULED_BY_SYSTEM: &str = "SYSTEM";

impl Domain {
    /// This domain's service software update as the `SERVICE_SOFTWARE_UPDATE` scheduled
    /// change, or `None` when its service software record has no update to apply.
    ///
    /// `ListScheduledActions` reports "configuration changes that are scheduled for a
    /// domain[; t]hese changes can be service software updates or blue/green Auto-Tune
    /// enhancements", and a service software update is not a record of its own: it is
    /// the domain's ONE [`ServiceSoftware`] record — the record every descriptor reports
    /// as `ServiceSoftwareOptions` — read as a scheduled change. Deriving it HERE is
    /// what makes the two reads of one domain a single answer: the action is listed
    /// exactly while that record has a release to move the domain onto
    /// ([`ServiceSoftware::new_version`]), carries the record's own
    /// [`ServiceSoftware::update_status`] as its `Status` and the record's own
    /// cancellability, and is addressed by the release it deploys — which is why the
    /// service states a reschedule of an id it cannot place in terms of a release
    /// ([`SCHEDULED_ACTION_NOT_FOUND`]).
    pub fn service_software_action(&self, now: SystemTime) -> Option<ScheduledChange> {
        let software = &self.service_software;
        let release = software.new_version()?;
        Some(ScheduledChange {
            id: release,
            action_type: ACTION_TYPE_SERVICE_SOFTWARE_UPDATE.to_string(),
            // `ScheduledAction$Severity` grades how pressing the change is, and
            // `ServiceSoftwareOptions$OptionalDeployment` ("true if a service software
            // is never automatically updated") is what the record says about that: an
            // update the service never applies by itself is one a caller takes at its
            // own pace, the middle of the modelled scale, while one it does apply is at
            // the pressing end of it. The model publishes no mapping between the two
            // members, so the grading is the emulator's own statement, like the dates in
            // [`SERVICE_SOFTWARE_RELEASES`].
            severity: if software.optional_deployment {
                ACTION_SEVERITY_MEDIUM
            } else {
                ACTION_SEVERITY_HIGH
            }
            .to_string(),
            // "The time when the change is scheduled to happen": the instant an accepted
            // update waits for, or the one the deployment in flight began at. A release
            // nobody has asked for yet is one the service would pick up "during an
            // upcoming off-peak window" (`ScheduleAt`'s `OFF_PEAK_WINDOW`), which is the
            // next opening of this domain's own window.
            scheduled_at: software
                .scheduled_at()
                .unwrap_or_else(|| self.next_off_peak_window_start(now)),
            // "A description of the action to be taken": the record's own sentence for
            // where the update has got to, so the listing and
            // `ServiceSoftwareOptions$Description` state it once.
            description: Some(software.description()),
            // Who gave the update the instant it happens at: a caller that scheduled it
            // (`StartServiceSoftwareUpdate` or a reschedule), and the service for a
            // release it is offering of its own accord.
            scheduled_by: if software.cancellable() {
                SCHEDULED_BY_CUSTOMER
            } else {
                SCHEDULED_BY_SYSTEM
            }
            .to_string(),
            status: software.update_status().to_string(),
            // "Whether the action is required or optional": the record's
            // `OptionalDeployment` is the same statement from the other side — an update
            // that is never applied automatically is not required.
            mandatory: !software.optional_deployment,
            cancellable: software.cancellable(),
        })
    }

    /// Every configuration change scheduled on this domain, in the order
    /// `ListScheduledActions` reports them: the instant each is scheduled to happen,
    /// earliest first, with the action id breaking a tie, so two reads of the same
    /// records report the same order and a pagination token names a place in the set.
    ///
    /// The domain's stored Auto-Tune changes and the service software update derived
    /// from its own record ([`Self::service_software_action`]) in ONE set, because they
    /// are one listing.
    pub fn scheduled_changes(&self, now: SystemTime) -> Vec<ScheduledChange> {
        let mut changes: Vec<ScheduledChange> = self
            .scheduled_actions
            .values()
            .cloned()
            .chain(self.service_software_action(now))
            .collect();
        changes.sort_by(|left, right| {
            left.scheduled_at
                .cmp(&right.scheduled_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        changes
    }
}

/// `ActionStatus`'s `IN_PROGRESS`: the change is being applied to the domain.
pub const ACTION_STATUS_IN_PROGRESS: &str = "IN_PROGRESS";

/// `ActionStatus`'s `COMPLETED`: the change has been applied to the domain.
pub const ACTION_STATUS_COMPLETED: &str = "COMPLETED";

/// `ScheduledBy`'s `CUSTOMER`: a caller chose when this change happens.
pub const SCHEDULED_BY_CUSTOMER: &str = "CUSTOMER";

/// `ScheduleAt`'s `NOW`: "immediately schedules the update to happen in the current
/// hour if there's capacity available".
pub const SCHEDULE_AT_NOW: &str = "NOW";

/// `ScheduleAt`'s `TIMESTAMP`: "lets you specify a custom date and time to apply the
/// update", which is the one value `DesiredStartTime` belongs with.
pub const SCHEDULE_AT_TIMESTAMP: &str = "TIMESTAMP";

/// `ScheduleAt`'s `OFF_PEAK_WINDOW`: "marks the action to be picked up during an
/// upcoming off-peak window".
pub const SCHEDULE_AT_OFF_PEAK_WINDOW: &str = "OFF_PEAK_WINDOW";

/// How long a day is, for the next opening of a domain's daily off-peak window.
pub(super) const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// `at` as a `SystemTime`, from the epoch-millisecond count a `Long` timestamp of
/// this service carries — the inverse of [`epoch_millis`], so a value this service
/// reported and one a caller sent name the same instant.
///
/// The count comes from the CALLER and `Long` bounds nothing, so the arithmetic is
/// checked: a value no instant of this clock can represent answers the far end of the
/// range it ran off rather than unwinding the handler that read it.
pub fn instant_of_epoch_millis(millis: i64) -> SystemTime {
    let offset = Duration::from_millis(millis.unsigned_abs());
    if millis >= 0 {
        SystemTime::UNIX_EPOCH.checked_add(offset).unwrap_or_else(|| {
            SystemTime::UNIX_EPOCH
                .checked_add(MAX_REPRESENTABLE_OFFSET)
                .unwrap_or(SystemTime::UNIX_EPOCH)
        })
    } else {
        SystemTime::UNIX_EPOCH.checked_sub(offset).unwrap_or_else(|| {
            SystemTime::UNIX_EPOCH
                .checked_sub(MAX_REPRESENTABLE_OFFSET)
                .unwrap_or(SystemTime::UNIX_EPOCH)
        })
    }
}

/// How far from the epoch an instant this service reports can be, for the checked
/// arithmetic of [`instant_of_epoch_millis`]: the largest span every platform's
/// `SystemTime` represents on both sides of the epoch, which is more than four
/// centuries.
pub(super) const MAX_REPRESENTABLE_OFFSET: Duration = Duration::from_secs(400 * 365 * 24 * 60 * 60);

/// The `ValidationException` payload for a `ScheduleAt` outside the modelled enum:
/// the value asked for and the values that name a schedule.
pub fn schedule_at_outside_the_enum(value: &str) -> ValidationException {
    ValidationException {
        message: Some(format!(
            "ScheduleAt must be one of [{}]: {value}",
            SCHEDULE_AT_VALUES.join(", ")
        )),
    }
}

/// The message a request that names `TIMESTAMP` without the instant it is to schedule
/// for is refused with.
///
/// The service's own fixed sentence for that condition, and the WHOLE message: it names
/// neither the member it is about nor the `ScheduleAt` value that required it.
pub const DESIRED_START_TIME_REQUIRED: &str =
    "Please provide the desired start time to schedule for a specific time.";

/// Whether the `DesiredStartTime` a request carries belongs with the `ScheduleAt` it
/// names: "only specify this parameter if you set `ScheduleAt` to `TIMESTAMP`", and
/// that value "must also provide a value for `DesiredStartTime`".
///
/// A property of the REQUEST alone, so the operations that schedule a change decide
/// it before resolving anything the request named — and both of them state the one
/// sentence, because it is one rule about the request.
pub fn check_desired_start_time(
    schedule_at: &str,
    desired_start_time: Option<i64>,
) -> Result<(), ValidationException> {
    match (schedule_at, desired_start_time) {
        (SCHEDULE_AT_TIMESTAMP, None) => Err(ValidationException {
            message: Some(DESIRED_START_TIME_REQUIRED.to_string()),
        }),
        (SCHEDULE_AT_TIMESTAMP, Some(_)) => Ok(()),
        (_, None) => Ok(()),
        (_, Some(_)) => Err(ValidationException {
            message: Some(format!(
                "DesiredStartTime must only be specified when ScheduleAt is \
                 {SCHEDULE_AT_TIMESTAMP}: {schedule_at}."
            )),
        }),
    }
}

/// The instant a reschedule puts a change at, for a request whose `ScheduleAt` and
/// `DesiredStartTime` [`check_desired_start_time`] has already admitted.
///
/// Each `ScheduleAt` value names its own instant: `NOW` the moment of the call,
/// `TIMESTAMP` the one the caller gave, and `OFF_PEAK_WINDOW` the next opening of
/// the window `domain` carries ([`Domain::next_off_peak_window_start`]).
pub fn rescheduled_instant(
    domain: &Domain,
    schedule_at: &str,
    desired_start_time: Option<i64>,
    now: SystemTime,
) -> SystemTime {
    match schedule_at {
        // `NOW` schedules "the update to happen in the current hour", which is the
        // instant of the call itself.
        SCHEDULE_AT_NOW => now,
        SCHEDULE_AT_TIMESTAMP => desired_start_time.map_or(now, instant_of_epoch_millis),
        SCHEDULE_AT_OFF_PEAK_WINDOW => domain.next_off_peak_window_start(now),
        // `ScheduleAt` is an enum of exactly those three values and the boundary
        // validator refuses anything else before a handler runs, so this arm stands for
        // nothing a request can carry.
        _ => now,
    }
}

/// The `ValidationException` payload for a request whose `ActionType` is not the type
/// of the change its `ActionID` names: "the type of action to reschedule … to
/// retrieve this value, send a `ListScheduledActions` request", so the two members
/// must name ONE change.
pub fn scheduled_action_type_mismatch(
    action_id: &str,
    requested: &str,
    stored: &str,
) -> ValidationException {
    ValidationException {
        message: Some(format!(
            "Scheduled action {action_id} is of type {stored}, not {requested}."
        )),
    }
}

/// The message a request whose `ActionID` names no scheduled change of the domain is
/// refused with ([`scheduled_action_not_found`]).
///
/// The service's own fixed sentence for that condition — its grammatical quirk included
/// — and the WHOLE message: it has no variable part, so neither the id that resolved to
/// no change nor the domain it was looked for on appears in it. A
/// `SERVICE_SOFTWARE_UPDATE` change is addressed by the release it deploys, which is why
/// the sentence the service states is about a release.
pub const SCHEDULED_ACTION_NOT_FOUND: &str =
    "ReleaseVersion does not applies for this domain or release does not exist";

/// The `ResourceNotFoundException` payload for an `ActionID` that names no scheduled
/// change of a domain the store DOES hold.
///
/// Its wording is the service's fixed sentence for that condition
/// ([`SCHEDULED_ACTION_NOT_FOUND`]), which carries no value of the request.
pub fn scheduled_action_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(SCHEDULED_ACTION_NOT_FOUND.to_string()),
    }
}

/// The `ConflictException` payload for re-timing a change the service has already
/// begun or finished: there is no instant of it left to move, and the refusal names
/// the status that says so.
pub fn scheduled_action_under_way(action_id: &str, status: &str) -> ConflictException {
    ConflictException {
        message: Some(format!(
            "Scheduled action {action_id} is {status} and can no longer be rescheduled."
        )),
    }
}

/// `AutoTuneType`'s only value: every Auto-Tune optimization this service reports is
/// a scheduled action.
pub const AUTO_TUNE_TYPE_SCHEDULED_ACTION: &str = "SCHEDULED_ACTION";
