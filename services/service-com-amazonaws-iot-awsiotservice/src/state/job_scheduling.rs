// SPDX-License-Identifier: CC0-1.0

//! WHEN a job begins rolling out to its targets: the window a `schedulingConfig.startTime`
//! has to fall in, and the rollout this service owes once that instant passes.
//!
//! `SchedulingConfig$startTime` is "The time a job will begin rollout of the job document to
//! all devices in the target group for a job. The `startTime` can be scheduled up to a year
//! in advance and must be scheduled a minimum of thirty minutes from the current time. The
//! date and time format for the `startTime` is YYYY-MM-DD for the date and HH:MM for the
//! time" (`smithy_query(query="shape",shape="SchedulingConfig")`). Those two sentences are
//! the whole rule this module applies: the window
//! `[now + `[`MIN_START_LEAD_SECONDS`]`, now + `[`MAX_START_LEAD_SECONDS`]`]`, computed from
//! the server's own clock, and a `startTime` outside it refused with the modelled
//! `InvalidRequestException` ([`start_time_window_message`]) before anything is written.
//!
//! A job whose start time is still ahead is SCHEDULED rather than rolling out: `JobStatus`
//! declares that value (`smithy_query(query="shape",shape="JobStatus")`), and a scheduled job
//! has no execution on any device yet — the rollout is what creates them. So the devices the
//! job will reach, and the document they will be handed, are parked here
//! ([`PendingJobRollout`]) and the job itself is registered in the shared store carrying that
//! status. The SCHEDULE the create stated stays for the life of the job
//! ([`ScheduledJobRollout::scheduling_config`]), because `Job$schedulingConfig` is a member
//! every reader of that job reports — a job that has begun its rollout still reports the
//! schedule it was created with — while the work the rollout had to do is taken out of the
//! record once it is done.
//!
//! The rollout is then work the CLOCK owes: it falls due at the start time whether or not
//! anybody asks, so every operation of this plane that materialises due job work
//! materialises this too ([`start_due_scheduled_job_rollouts`], called beside
//! [`super::settle_due_job_timeouts`] by each of them) — the executions are queued, the job
//! moves to `IN_PROGRESS`, and each targeted device is told its next work changed. Nothing
//! waits for the instant: what is stored is the instant itself. The Jobs DATA plane is
//! another crate and calls neither materialiser, so a device polling for its next work sees
//! the rollout from the moment any operation of this plane has run — which is the same
//! boundary the due `TIMED_OUT` transitions beside it already have.
//!
//! The executions are queued BEFORE the job's status moves, so a rollout the execution store
//! refuses queues nothing and leaves the job SCHEDULED with its rollout still owed, rather
//! than reporting a job as rolling out to devices that hold no execution.

use std::collections::BTreeMap;

use crate::ops::types::SchedulingConfig;

/// How far ahead of the request a `startTime` must be, in seconds: "must be scheduled a
/// minimum of thirty minutes from the current time" (`SchedulingConfig$startTime`).
pub const MIN_START_LEAD_SECONDS: i64 = 30 * 60;

/// How far ahead of the request a `startTime` may be, in seconds: "can be scheduled up to a
/// year in advance" (`SchedulingConfig$startTime`), counted as 365 days.
pub const MAX_START_LEAD_SECONDS: i64 = 365 * 24 * 60 * 60;

// How many characters a civil date-time given to MINUTE precision has (`yyyy-MM-ddTHH:mm`),
// which is the precision this plane states a scheduling instant in: "The date and time format
// for the `startTime` is YYYY-MM-DD for the date and HH:MM for the time"
// (`SchedulingConfig$startTime`). The ONE reading of that precision this service has, beside
// the reader it is the inverse of (`super::parse_string_date_time`).
use super::MINUTE_PRECISION_LENGTH;

/// How many job SCHEDULES this emulator keeps at once.
///
/// One entry is kept per scheduled job, and a job is a record the shared store already caps
/// (`service_common::iot_jobs::MAX_JOBS`), so the same ceiling bounds this map: past it
/// nothing is kept and the create that would have scheduled it is refused with the modelled
/// `LimitExceededException`, exactly as a create past the job registry's own ceiling is.
pub const MAX_PARKED_JOB_ROLLOUTS: usize = ::service_common::iot_jobs::MAX_JOBS;

/// One job's SCHEDULE: the instant its rollout begins, the configuration the create stated,
/// and — until that rollout has happened — everything the rollout needs.
///
/// The job record itself lives in the shared store like every other job. What is kept here is
/// the configuration a reader of the job reports (`Job$schedulingConfig`, which a job carries
/// for its whole life) and, in [`Self::pending`], what a rollout that has NOT happened yet
/// would otherwise have written: which devices it reaches, the document each of them is
/// handed and the in-progress timeout each execution carries. Once the rollout is made those
/// are taken out, so a started job's record holds the schedule and nothing else.
#[derive(Debug, Clone)]
pub struct ScheduledJobRollout {
    /// When the rollout falls due, in epoch seconds: the `startTime` the create named.
    pub start_at: i64,
    /// The `schedulingConfig` the create stated, as a reader of the job reports it back.
    pub scheduling_config: SchedulingConfig,
    /// What the rollout will write when the window opens, and `None` once it has written it.
    pub pending: Option<PendingJobRollout>,
}

/// The work one job's rollout owes its devices, held until the clock makes it due.
#[derive(Debug, Clone)]
pub struct PendingJobRollout {
    /// The devices the job targets, as the create resolved them.
    pub targeted_things: Vec<String>,
    /// The document each of those devices is handed, fully resolved, or `None` for a job
    /// whose creator stated none.
    pub document: Option<String>,
    /// `timeoutConfig.inProgressTimeoutInMinutes`, carried onto every execution the rollout
    /// creates, exactly as an immediate rollout carries it.
    pub in_progress_timeout_minutes: Option<i64>,
}

/// How AWS IoT refuses a `startTime` outside the window the member documents.
///
/// The fixed text is the validation report's: it opens by naming the value the request
/// provided and then states the window the service computed, as `after` and `before` bounds.
/// All three instants are stated to MINUTE precision ([`MINUTE_PRECISION_LENGTH`]) and in
/// UTC, which is the zone the member's own format carries no offset for; `provided` is the
/// instant the request asked for and the two bounds come from the server's own clock.
pub fn start_time_window_message(provided: &str, after: &str, before: &str) -> String {
    format!(
        "1 validation error detected: Provided StartTime {provided} UTC must be after {after} \
         UTC and before {before} UTC."
    )
}

/// How this service refuses a `startTime` it cannot read as an instant at all.
///
/// The member documents the form a caller writes one in ("YYYY-MM-DD for the date and HH:MM
/// for the time"), so a value in no form this service reads names no instant to schedule the
/// rollout at, and the sentence names the member and the documented form rather than echoing
/// the value.
pub const UNREADABLE_START_TIME_MESSAGE: &str = "schedulingConfig.startTime must name an \
                                                 instant in the format YYYY-MM-DDTHH:MM";

/// An instant as this plane STATES one in a scheduling sentence: the civil date and time in
/// UTC, to minute precision.
///
/// Read through the one reader of a `StringDateTime` this service has
/// ([`super::parse_string_date_time`] is the inverse), so the form a sentence states and the
/// form a request carries are one form. Seconds are TRUNCATED rather than rounded: the
/// instant named is the minute it falls in.
pub fn scheduling_instant(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .ok()
        .and_then(|rendered| rendered.get(..MINUTE_PRECISION_LENGTH).map(str::to_string))
        .unwrap_or_default()
}

/// WHEN the job this `scheduling_config` configures begins rolling out, as of `now`:
///
/// * `Ok(None)` — the configuration names no `startTime`, so the rollout is not deferred and
///   the job rolls out as any other does;
/// * `Ok(Some(start_at))` — the instant the rollout falls due, inside the documented window;
/// * `Err(message)` — the sentence the create is refused with, for a value naming no instant
///   ([`UNREADABLE_START_TIME_MESSAGE`]) or one outside that window
///   ([`start_time_window_message`]).
///
/// The window bounds are computed from `now` — the server's own clock, as the member's
/// sentences state them — and the instant asked for is compared to the second while the
/// sentence states all three to the minute, so a value one second inside the window is inside
/// it.
pub fn scheduled_start_at(
    scheduling_config: Option<&SchedulingConfig>,
    now: i64,
) -> Result<Option<i64>, String> {
    let Some(start_time) = scheduling_config.and_then(|config| config.start_time.as_deref()) else {
        return Ok(None);
    };
    let Some(start_at) = super::parse_string_date_time(start_time) else {
        return Err(UNREADABLE_START_TIME_MESSAGE.to_string());
    };
    let after = now.saturating_add(MIN_START_LEAD_SECONDS);
    let before = now.saturating_add(MAX_START_LEAD_SECONDS);
    if start_at < after || start_at > before {
        return Err(start_time_window_message(
            &scheduling_instant(start_at),
            &scheduling_instant(after),
            &scheduling_instant(before),
        ));
    }
    Ok(Some(start_at))
}

impl super::ComAmazonawsIotAwsiotserviceState {
    /// Record the SCHEDULE of the job `job_id`, or refuse it with the ceiling this store
    /// holds when the account is already at it.
    ///
    /// The create that scheduled it registers the job itself in the shared store at
    /// [`SCHEDULED_JOB_STATUS`]; what is kept here is the configuration a reader of the job
    /// reports and what the rollout will need when the clock makes it due.
    ///
    /// BOUNDED at the insert: one entry is kept per scheduled job, and a job is a record the
    /// shared store already caps ([`MAX_PARKED_JOB_ROLLOUTS`]), so past that ceiling nothing
    /// is kept and the create is refused rather than this map growing with the requests that
    /// reach it. The WORK an entry holds is taken out when its window opens
    /// ([`Self::take_due_job_rollouts`]), and the entry itself is released when the job it
    /// belongs to leaves the shared registry ([`start_due_scheduled_job_rollouts`] releases
    /// it, and so does every operation that removes or cancels the job) and when the same id
    /// is created again.
    pub fn schedule_job_rollout(
        &mut self,
        job_id: &str,
        rollout: ScheduledJobRollout,
    ) -> Result<(), usize> {
        if self.scheduled_job_rollouts.len() >= MAX_PARKED_JOB_ROLLOUTS
            && !self.scheduled_job_rollouts.contains_key(job_id)
        {
            return Err(MAX_PARKED_JOB_ROLLOUTS);
        }
        self.scheduled_job_rollouts
            .insert(job_id.to_string(), rollout);
        Ok(())
    }

    /// The schedule the job `job_id` was created with, for a reader of the job to report, and
    /// `None` for a job that was created with no `schedulingConfig`.
    pub fn scheduled_job_rollout(&self, job_id: &str) -> Option<&ScheduledJobRollout> {
        self.scheduled_job_rollouts.get(job_id)
    }

    /// Take out the WORK of every rollout the clock has made due as of `now`, in job-id
    /// order, leaving each job's schedule behind.
    ///
    /// Taking the work out is what makes the transition happen once: the caller queues each
    /// rollout's executions and moves its job to `IN_PROGRESS`, and a second caller finds
    /// nothing left to do. A caller that could NOT carry the rollout out hands the work back
    /// ([`Self::restore_job_rollout`]), so the rollout stays owed.
    pub fn take_due_job_rollouts(&mut self, now: i64) -> Vec<(String, PendingJobRollout)> {
        self.scheduled_job_rollouts
            .iter_mut()
            .filter(|(_, rollout)| rollout.start_at <= now && rollout.pending.is_some())
            .filter_map(|(job_id, rollout)| {
                rollout
                    .pending
                    .take()
                    .map(|pending| (job_id.clone(), pending))
            })
            .collect()
    }

    /// Hand the work of a due rollout BACK, for a caller that could not carry it out: the
    /// rollout is owed again from the same instant, so the next caller to materialise due
    /// work attempts it again.
    pub fn restore_job_rollout(&mut self, job_id: &str, pending: PendingJobRollout) {
        if let Some(rollout) = self.scheduled_job_rollouts.get_mut(job_id) {
            rollout.pending = Some(pending);
        }
    }

    /// Release the schedule of the job `job_id`: the job is gone, or its own lifecycle has
    /// overtaken the schedule, so no rollout is owed for it any more.
    pub fn release_job_rollout(&mut self, job_id: &str) -> Option<ScheduledJobRollout> {
        self.scheduled_job_rollouts.remove(job_id)
    }
}

/// The `JobStatus` a job whose rollout has not begun carries: one of the values the enum
/// declares (`smithy_query(query="shape",shape="JobStatus")`), and the one
/// `SchedulingConfig` puts a job in until its window opens.
pub const SCHEDULED_JOB_STATUS: &str = "SCHEDULED";

/// Materialise every job rollout the clock has already made due: queue the executions each
/// one owes its devices, move its job out of [`SCHEDULED_JOB_STATUS`] and announce the work.
///
/// The transition was owed at the job's own `startTime` whether or not anybody called, which
/// is why a reporting operation may carry it out: what a caller sees afterwards is what the
/// clock had already decided. Called BEFORE either shared store is taken, so the stores are
/// taken in the documented order (this service's store, the jobs store, then the execution
/// store) — the same order [`super::settle_due_job_timeouts`] documents, which this runs
/// beside.
///
/// A device whose next pending execution has just changed is told so on its own reserved
/// `jobs/notify-next` topic ([`super::notify_next`]), exactly as an immediate rollout tells
/// it.
pub fn start_due_scheduled_job_rollouts<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    now: i64,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    let (Some(jobs), Some(executions)) = (super::job_store(engine), super::job_execution_store(engine))
    else {
        return;
    };

    // A SCHEDULE is kept only while the job it belongs to EXISTS, so an entry whose job has
    // left the shared registry — deleted, or created again under another schedule — is
    // released before anything else: that is what keeps this map bounded by the jobs the
    // account holds rather than by the requests that reached it. No two stores are held at
    // once here, so the documented lock order is not crossed.
    let parked: Vec<String> = state
        .lock()
        .scheduled_job_rollouts
        .keys()
        .cloned()
        .collect();
    if !parked.is_empty() {
        let orphaned: Vec<String> = {
            let registry = jobs.lock();
            parked
                .into_iter()
                .filter(|job_id| !registry.contains(job_id))
                .collect()
        };
        if !orphaned.is_empty() {
            let mut store = state.lock();
            for job_id in &orphaned {
                store.release_job_rollout(job_id);
            }
        }
    }

    let due = state.lock().take_due_job_rollouts(now);
    if due.is_empty() {
        return;
    }
    let mut notified: BTreeMap<String, ()> = BTreeMap::new();
    for (job_id, pending) in due {
        // A job that is GONE, or whose own lifecycle reached a status it never leaves, rolls
        // out to nothing: the work is dropped rather than queued.
        let rolls_out = {
            let registry = jobs.lock();
            registry.job(&job_id).is_some_and(|job| {
                !::service_common::iot_jobs::is_terminal_job_status(&job.status)
            })
        };
        if !rolls_out {
            continue;
        }
        // The rollout is the SAME write an immediate one makes, so a device targeted by a
        // scheduled job is handed the execution a device targeted by any other job is — and
        // it is made BEFORE the job's status moves: a rollout the execution store refuses
        // queues nothing, so the work is handed back and the job stays SCHEDULED rather than
        // being reported as rolling out to devices that hold no execution.
        let queued = {
            let mut executions = executions.lock();
            super::queue_job_executions(
                &mut executions,
                &job_id,
                pending.document.as_deref(),
                pending.in_progress_timeout_minutes,
                &pending.targeted_things,
                now,
            )
        };
        if queued.is_err() {
            state.lock().restore_job_rollout(&job_id, pending);
            continue;
        }
        {
            let mut registry = jobs.lock();
            if let Some(job) = registry.job_mut(&job_id) {
                job.set_status(::service_common::iot_jobs::JOB_STATUS_IN_PROGRESS, now);
            }
        }
        for thing_name in pending.targeted_things {
            notified.insert(thing_name, ());
        }
    }
    for thing_name in notified.keys() {
        super::notify_next(engine, thing_name);
    }
}
