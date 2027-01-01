// SPDX-License-Identifier: CC0-1.0

//! The PAUSE, the RESUME and the DELETION a caller asks of one durable execution: which
//! statuses each of them is admitted from, the instant the clock owes the move at, and what
//! the move leaves on the execution.
//!
//! # The rule this module implements
//!
//! A durable execution carries three statuses besides the ones its own run produces
//! (`smithy_query(query="shape", shape="ExecutionStatus")`: `PAUSING`, `PAUSED` and
//! `DELETING`), and each is reached by a call that is ACCEPTED rather than performed:
//!
//! * `PauseDurableExecution` "pauses a running durable execution. While an execution is
//!   paused, Lambda doesn't invoke your function […] This operation returns a successful
//!   response while the execution status is still `RUNNING`, and the status changes when
//!   Lambda processes the request" — so the call records the pause and the move into
//!   [`EXECUTION_STATUS_PAUSED`] is owed by the CLOCK, [`DURABLE_LIFECYCLE_SPAN`] later.
//! * `ResumeDurableExecution` "resumes a paused durable execution […] This operation returns
//!   a successful response while the execution status is still `PAUSED` or `PAUSING`, and the
//!   status changes to `RUNNING` when Lambda processes the request", and "if the execution
//!   status is `PAUSING`, this operation cancels the pause" — so a resume of an execution
//!   whose pause has not taken effect yet CANCELS it, and one of a paused execution is owed
//!   the move back over the same span.
//! * `DeleteDurableExecution` "deletes a completed durable execution and its data. The
//!   execution must be in a terminal state (`SUCCEEDED`, `FAILED`, `STOPPED`, or
//!   `TIMED_OUT`). Otherwise, this operation returns a `ResourceConflictException`. The
//!   execution has `DELETING` status until the deletion finishes" — so the call moves a
//!   terminal execution into [`EXECUTION_STATUS_DELETING`] and the removal of the record is
//!   owed by the clock over the same span, after which the execution is gone and every read
//!   of it is the not-found it now is.
//!
//! Each of the three is `@idempotent`, and the two that take a `ClientToken` document what a
//! repeat of one answers: "if you repeat a request with the same client token and parameters
//! within 15 minutes, Lambda doesn't pause the execution again and returns a successful
//! response instead of an error". So the token the accepted call carried is remembered with
//! the instant it was accepted at, and a repeat inside
//! [`super::durable_checkpoint::CHECKPOINT_IDEMPOTENCY_WINDOW`] — the one window this service
//! identifies a duplicate request inside — is answered success again, applying nothing a
//! second time. A call that is neither the first nor a repeat finds the execution in a status
//! its own cannot be admitted from, which is the modelled `ResourceConflictException`
//! ("another operation is in progress").
//!
//! # What a pause does to the EXECUTION TIMEOUT
//!
//! `PauseDurableExecution$ExecutionTimeoutPaused` is "whether to pause the execution timeout
//! while the execution is paused. If true, Lambda extends the execution timeout by the time
//! the execution spends paused. An execution with a paused timeout still times out 366 days
//! after it started. The default value is true." So:
//!
//! * a paused execution whose timeout is paused owes no `ExecutionTimeout` while it is
//!   paused, and the resume pushes that timeout out by exactly the time it spent paused;
//! * it is still bounded by [`MAX_DURABLE_EXECUTION_LIFETIME`] from the instant it started,
//!   which ends it as the `TIMED_OUT` any other expiry of that timeout does;
//! * a paused execution whose timeout is NOT paused keeps owing it, so the timeout that falls
//!   due while it is paused ends it where it stands.
//!
//! Nothing here sleeps and nothing is computed from a duration twice: every move has ONE due
//! instant, recorded by the call that started it and applied by [`DurableLifecycle`]'s
//! materialisation ([`DurableExecutionRecord::materialize`] runs it) — so the move would have
//! happened at the same instant even if nobody had called again.

use super::*;

/// The `ExecutionStatus` of an execution whose pause has been accepted and whose in-progress
/// invocation is still running: "if an invocation is in progress, the execution status changes
/// to `PAUSING` until the invocation reaches its next checkpoint, and then changes to
/// `PAUSED`."
pub const EXECUTION_STATUS_PAUSING: &str = "PAUSING";

/// The `ExecutionStatus` of an execution that is paused: "while an execution is paused, Lambda
/// doesn't invoke your function, but pending operations such as waits and callbacks continue
/// to complete."
pub const EXECUTION_STATUS_PAUSED: &str = "PAUSED";

/// The `ExecutionStatus` of an execution whose deletion has been accepted: "the execution has
/// `DELETING` status until the deletion finishes."
pub const EXECUTION_STATUS_DELETING: &str = "DELETING";

/// The model's `EventType` for the event a paused execution takes
/// (`smithy_query(query="shape", shape="EventType")`), carrying the pause the caller asked
/// for: "details about a durable execution that paused. The event timestamp is when the
/// execution paused."
pub const EVENT_TYPE_EXECUTION_PAUSED: &str = "ExecutionPaused";

/// The model's `EventType` for the event a resumed execution takes; see
/// [`EVENT_TYPE_EXECUTION_PAUSED`].
pub const EVENT_TYPE_EXECUTION_RESUMED: &str = "ExecutionResumed";

/// How long the move a pause, a resume or a deletion asks for takes to fall due.
///
/// EMULATOR-CHOSEN, like every other span this emulator gives a transition the clock owes
/// (compare [`super::function_record::UPDATE_DELAY`]): each of the three operations answers
/// while the execution is still in the status it was called on and "the status changes when
/// Lambda processes the request", so the move is owed at an instant AFTER the call rather than
/// at it — a caller that reads the execution straight afterwards sees the status the answer
/// described, and the clock makes the move due whether or not anybody calls again.
pub const DURABLE_LIFECYCLE_SPAN: Duration = Duration::from_secs(3);

/// The longest a durable execution can live, from the instant it started: "an execution with a
/// paused timeout still times out 366 days after it started"
/// (`PauseDurableExecution$ExecutionTimeoutPaused`), which is also the ceiling the model puts
/// on `DurableConfig$ExecutionTimeout` (`@range(min: 1, max: 31622400)`, 366 days in seconds).
pub const MAX_DURABLE_EXECUTION_LIFETIME: Duration = Duration::from_secs(366 * 24 * 60 * 60);

/// Everything a caller has asked of ONE durable execution's lifecycle, and the instants the
/// clock owes those moves at.
///
/// Held as one field on [`DurableExecutionRecord`] so the record carries the whole of a
/// request's effect in one place: the pause that is pending or in effect, the resume that is
/// pending, and the deletion that is under way.
#[derive(Debug, Clone, Default)]
pub struct DurableLifecycle {
    /// The pause in effect or still falling due, as the call that was accepted stated it.
    pub pause: Option<PauseRequest>,
    /// When the accepted pause falls due, while it has not taken effect yet.
    pub paused_due: Option<SystemTime>,
    /// When the pause TOOK effect, while the execution is paused: the instant the time it
    /// spends paused is measured from.
    pub paused_at: Option<SystemTime>,
    /// The resume still falling due, as the call that was accepted stated it.
    pub resume: Option<ResumeRequest>,
    /// When the accepted resume falls due, while it has not taken effect yet.
    pub running_due: Option<SystemTime>,
    /// When Lambda accepted the deletion, which `DeleteDurableExecution` answers as its
    /// `DeletionRequestTimestamp` and answers again to a repeat of the same request.
    pub deletion_requested: Option<SystemTime>,
    /// When the accepted deletion finishes, after which the execution is no longer held.
    pub deleted_due: Option<SystemTime>,
}

/// One accepted `PauseDurableExecution`.
#[derive(Debug, Clone)]
pub struct PauseRequest {
    /// `PauseRequestTimestamp`: "the date and time when you requested the pause."
    pub requested: SystemTime,
    /// `Reason`: "a description of why you're pausing the execution. Lambda records the reason
    /// in the execution history." Absent for a pause that gave none.
    pub reason: Option<String>,
    /// `ExecutionTimeoutPaused`: "whether to pause the execution timeout while the execution
    /// is paused."
    pub timeout_paused: bool,
    /// The `ClientToken` the accepted call carried, which is what identifies a duplicate of
    /// it; `None` for a call that carried none.
    pub client_token: Option<String>,
}

/// One accepted `ResumeDurableExecution`.
#[derive(Debug, Clone)]
pub struct ResumeRequest {
    /// `ResumeRequestTimestamp`: "the date and time when you requested the resume."
    pub requested: SystemTime,
    /// `Reason`: "a description of why you're resuming the execution", absent for a resume
    /// that gave none.
    pub reason: Option<String>,
    /// The `ClientToken` the accepted call carried; see [`PauseRequest::client_token`].
    pub client_token: Option<String>,
}

/// What became of a [`DurableExecutionRecord::pause`] or
/// [`DurableExecutionRecord::resume`] call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleOutcome {
    /// The move was recorded and is owed by the clock.
    Accepted,
    /// The same request had already been accepted inside the idempotency window, so nothing
    /// was applied a second time and the call answers success again.
    Repeat,
    /// The execution is in a status this move cannot be admitted from, which is the modelled
    /// `ResourceConflictException`.
    Conflict,
    /// A move of the same kind is already being applied to this execution, under another
    /// client token: the other reading of the same modelled conflict, "another operation is
    /// in progress".
    InProgress,
}

/// What became of a [`DurableExecutionRecord::begin_delete`] call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteOutcome {
    /// The deletion was accepted at this instant, which is its `DeletionRequestTimestamp`;
    /// the execution is `DELETING` until the clock makes its removal due. A deletion already
    /// under way answers the instant the FIRST request was accepted at, so a repeat answers
    /// what it answered.
    Accepted(SystemTime),
    /// The execution is not in a terminal state, so "this operation returns a
    /// `ResourceConflictException`".
    Conflict,
}

impl DurableExecutionRecord {
    /// Whether this execution is in one of the statuses a run can still move out of.
    ///
    /// A `RUNNING`, `PAUSING` or `PAUSED` execution has not ended; every other status is one
    /// it ended in ([`EXECUTION_STATUS_DELETING`] is only ever reached from one of those).
    #[must_use]
    pub fn is_live(&self) -> bool {
        self.status == EXECUTION_STATUS_RUNNING
            || self.status == EXECUTION_STATUS_PAUSING
            || self.status == EXECUTION_STATUS_PAUSED
    }

    /// Whether this execution is paused or on its way there, which is the state
    /// `GetDurableExecution$PauseDetails` is reported for: "this field is only present when
    /// the execution status is `PAUSING` or `PAUSED`."
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.status == EXECUTION_STATUS_PAUSING || self.status == EXECUTION_STATUS_PAUSED
    }

    /// Whether the clock still owes this execution a move.
    ///
    /// True while it is RUNNING (its terminal status is still to come) and while any of the
    /// three lifecycle moves is pending, which is what keeps the status-change clock awake for
    /// a transition nobody will ask for ([`super::durable_events`]).
    #[must_use]
    pub fn clock_owes(&self) -> bool {
        self.status == EXECUTION_STATUS_RUNNING
            || self.lifecycle.paused_due.is_some()
            || self.lifecycle.running_due.is_some()
            || self.lifecycle.deleted_due.is_some()
            || (self.is_paused() && !self.timeout_is_paused())
    }

    /// Whether the pause in effect on this execution paused its `ExecutionTimeout` too.
    #[must_use]
    fn timeout_is_paused(&self) -> bool {
        self.lifecycle
            .pause
            .as_ref()
            .is_some_and(|pause| pause.timeout_paused)
    }

    /// Whether this execution's history may still be grown by one more event.
    ///
    /// The history is append-only, and a caller may pause and resume one execution as often as
    /// it likes, so the number of events those moves can write is bounded here — by the same
    /// ceiling the run's own checkpoints are bounded by
    /// ([`super::durable_steps::MAX_STEP_EVENTS`]). Past it the move still happens, exactly as a
    /// run's further operations still run, and it is not recorded.
    #[must_use]
    fn records_events(&self) -> bool {
        self.history.len() < super::durable_steps::MAX_STEP_EVENTS
    }

    /// Accept a pause of this execution at `now`, for `reason` under `client_token`, pausing
    /// the execution timeout too when `timeout_paused`.
    ///
    /// Admitted only from the status "pauses a RUNNING durable execution" names, so an
    /// execution that has ended, one being deleted and one already `PAUSING` or `PAUSED` are
    /// [`LifecycleOutcome::Conflict`]; an execution a pause is already falling due for is
    /// [`LifecycleOutcome::InProgress`]. The same request repeated inside the idempotency
    /// window is answered first, whatever the pause it asked for has already done, because it
    /// "doesn't pause the execution again and returns a successful response instead of an
    /// error" — and the same request is the same CLIENT TOKEN carrying the same PARAMETERS
    /// ([`repeat_of`]): a call that re-uses the accepted pause's token while asking for another
    /// pause is a second request, which the execution's status then refuses.
    pub fn pause(
        &mut self,
        reason: Option<String>,
        timeout_paused: bool,
        client_token: Option<&str>,
        now: SystemTime,
    ) -> LifecycleOutcome {
        // The pause this execution ANSWERED, which is what a repeat is identified against for
        // the whole idempotency window — whatever the move it asked for has done since
        // ([`DurableExecutionRecord::answered_pause`]).
        if let Some(held) = self.answered_pause.as_ref() {
            // The PARAMETERS of a pause are the ones its own request states: the reason it
            // records and whether it pauses the execution timeout too.
            let same_parameters = held.reason == reason && held.timeout_paused == timeout_paused;
            if repeat_of(
                held.client_token.as_deref(),
                client_token,
                same_parameters,
                held.requested,
                now,
            ) {
                return LifecycleOutcome::Repeat;
            }
        }
        if self.status != EXECUTION_STATUS_RUNNING {
            return LifecycleOutcome::Conflict;
        }
        if self.lifecycle.pause.is_some() {
            // A pause of this execution is already falling due, and this call is not that
            // request repeated.
            return LifecycleOutcome::InProgress;
        }
        let requested = execution_instant(now);
        let accepted = PauseRequest {
            requested,
            reason,
            timeout_paused,
            client_token: client_token.map(str::to_string),
        };
        self.answered_pause = Some(accepted.clone());
        self.lifecycle.pause = Some(accepted);
        // The status changes "when Lambda processes the request", so the move is owed at an
        // instant after this call rather than at it.
        self.lifecycle.paused_due = requested.checked_add(DURABLE_LIFECYCLE_SPAN);
        // A resume that had been accepted and not yet taken effect is no longer what the
        // caller is asking for.
        self.lifecycle.resume = None;
        self.lifecycle.running_due = None;
        LifecycleOutcome::Accepted
    }

    /// Accept a resume of this execution at `now`, for `reason` under `client_token`.
    ///
    /// Admitted only from a pause: an execution that is `PAUSED`, and one whose pause is still
    /// falling due ("if the execution status is `PAUSING`, this operation cancels the pause").
    /// A `RUNNING` execution nobody paused and one that has ended are
    /// [`LifecycleOutcome::Conflict`], one a resume is already falling due for is
    /// [`LifecycleOutcome::InProgress`], and the same request repeated inside the idempotency
    /// window is a [`LifecycleOutcome::Repeat`] — the same request being the same client token
    /// carrying the same parameters, as a pause reads it ([`Self::pause`]).
    pub fn resume(
        &mut self,
        reason: Option<String>,
        client_token: Option<&str>,
        now: SystemTime,
    ) -> LifecycleOutcome {
        // The resume this execution ANSWERED; see [`Self::pause`].
        if let Some(held) = self.answered_resume.as_ref() {
            // The one parameter a resume states of its own is the reason it records.
            let same_parameters = held.reason == reason;
            if repeat_of(
                held.client_token.as_deref(),
                client_token,
                same_parameters,
                held.requested,
                now,
            ) {
                return LifecycleOutcome::Repeat;
            }
        }
        if !self.is_live() || self.lifecycle.pause.is_none() {
            // A terminal execution cannot be resumed, and neither can one nothing paused.
            return LifecycleOutcome::Conflict;
        }
        if self.lifecycle.resume.is_some() {
            return LifecycleOutcome::InProgress;
        }
        let requested = execution_instant(now);
        let accepted = ResumeRequest {
            requested,
            reason,
            client_token: client_token.map(str::to_string),
        };
        // The request is remembered whatever the move it asks for does below, so a repeat of it
        // inside the idempotency window is answered success again
        // ([`DurableExecutionRecord::answered_resume`]).
        self.answered_resume = Some(accepted.clone());
        if self.lifecycle.paused_due.is_some() {
            // The pause has not taken effect: this call "cancels the pause", so the execution
            // was never paused and takes no event for a pause that did not happen.
            self.lifecycle = DurableLifecycle::default();
            return LifecycleOutcome::Accepted;
        }
        self.lifecycle.resume = Some(accepted);
        self.lifecycle.running_due = requested.checked_add(DURABLE_LIFECYCLE_SPAN);
        LifecycleOutcome::Accepted
    }

    /// Accept a deletion of this execution at `now`.
    ///
    /// "The execution must be in a terminal state (`SUCCEEDED`, `FAILED`, `STOPPED`, or
    /// `TIMED_OUT`). Otherwise, this operation returns a `ResourceConflictException`" — so a
    /// live execution is [`DeleteOutcome::Conflict`], and a terminal one moves to
    /// [`EXECUTION_STATUS_DELETING`] with its removal owed by the clock. The operation is
    /// `@idempotent`: a deletion already under way is not accepted a second time and answers
    /// the instant the request that started it was accepted at.
    pub fn begin_delete(&mut self, now: SystemTime) -> DeleteOutcome {
        if let Some(requested) = self.lifecycle.deletion_requested {
            return DeleteOutcome::Accepted(requested);
        }
        if self.is_live() {
            return DeleteOutcome::Conflict;
        }
        let requested = execution_instant(now);
        self.status = EXECUTION_STATUS_DELETING.to_string();
        self.lifecycle.deletion_requested = Some(requested);
        self.lifecycle.deleted_due = requested.checked_add(DURABLE_LIFECYCLE_SPAN);
        DeleteOutcome::Accepted(requested)
    }

    /// Whether the clock has already made this execution's removal due, i.e. whether the
    /// deletion it accepted has finished.
    ///
    /// The record cannot drop itself, so the collection that holds it asks this and removes it
    /// ([`FunctionRecord::materialize_durable_executions`]).
    #[must_use]
    pub fn is_deleted(&self, now: SystemTime) -> bool {
        self.lifecycle.deleted_due.is_some_and(|due| now >= due)
    }

    /// Apply whatever the clock has already made due of this execution's lifecycle: the pause,
    /// the resume, and the timeout a paused execution still owes.
    ///
    /// Each move would have been owed at the same instant even if nobody had called, and each
    /// is dated at the instant it fell due rather than at the call that noticed it. Called
    /// FIRST by [`DurableExecutionRecord::materialize`], so a read reports the status the
    /// clock owed.
    pub fn materialize_lifecycle(&mut self, now: SystemTime) {
        if self.lifecycle.deleted_due.is_some() {
            // A deletion is under way: the execution is `DELETING` until its removal falls
            // due, and that removal is the collection's to make, because a record cannot drop
            // itself ([`Self::is_deleted`]).
            return;
        }
        if !self.is_live() {
            // The execution ENDED before the pause or the resume a call accepted fell due —
            // its own run settled it, its `ExecutionTimeout` fell due, or a caller stopped it —
            // so there is nothing left to pause or resume and neither move is still owed. A
            // terminal status is final: nothing here re-opens it.
            self.lifecycle = DurableLifecycle::default();
            return;
        }
        if let Some(due) = self
            .lifecycle
            .paused_due
            .filter(|due| now >= *due && self.status == EXECUTION_STATUS_RUNNING)
        {
            self.lifecycle.paused_due = None;
            self.lifecycle.paused_at = Some(due);
            self.status = EXECUTION_STATUS_PAUSED.to_string();
            if let Some(pause) = self.lifecycle.pause.clone().filter(|_| self.records_events()) {
                // The history records what happened, so the pause is appended as the event it
                // is, carrying the request it came from. The whole reason the call sent is
                // kept, so nothing about it is truncated.
                let mut event = self.execution_event(EVENT_TYPE_EXECUTION_PAUSED, due);
                event.execution_paused_details = Some(ExecutionPausedDetails {
                    pause_request_timestamp: ::aws_smithy_types::DateTime::from(pause.requested),
                    reason: pause.reason.clone().map(|reason| EventPauseReason {
                        payload: Some(reason),
                        truncated: Some(false),
                    }),
                    execution_timeout_paused: pause.timeout_paused,
                });
                self.history.push(event);
            }
        }
        if let Some(due) = self
            .lifecycle
            .running_due
            .filter(|due| now >= *due && self.is_paused())
        {
            let resume = self.lifecycle.resume.clone();
            // "If true, Lambda extends the execution timeout by the time the execution spends
            // paused": the timeout is pushed out by exactly that span, measured between the
            // instant the pause took effect and the instant this resume fell due.
            if self.timeout_is_paused() {
                let paused_for = self
                    .lifecycle
                    .paused_at
                    .and_then(|at| due.duration_since(at).ok())
                    .unwrap_or_default();
                self.timeout_due = self
                    .timeout_due
                    .and_then(|timeout| timeout.checked_add(paused_for));
            }
            self.lifecycle = DurableLifecycle::default();
            self.status = EXECUTION_STATUS_RUNNING.to_string();
            if let Some(resume) = resume.filter(|_| self.records_events()) {
                let mut event = self.execution_event(EVENT_TYPE_EXECUTION_RESUMED, due);
                event.execution_resumed_details = Some(ExecutionResumedDetails {
                    resume_request_timestamp: ::aws_smithy_types::DateTime::from(resume.requested),
                    reason: resume.reason.map(|reason| EventResumeReason {
                        payload: Some(reason),
                        truncated: Some(false),
                    }),
                });
                self.history.push(event);
            }
            // …and the execution is settled on whatever its RUN came to while it was paused:
            // the work the run had already done is not lost by the pause, and the execution is
            // running again as of this instant, so the outcome that waited on the record
            // ([`DurableExecutionRecord::paused_outcome`]) ends the execution here — dated at
            // the instant the resume fell due, which is when the execution came back.
            if let Some(outcome) = self.paused_outcome.take() {
                self.settle(&outcome, due);
            }
        }
        if !self.is_paused() {
            return;
        }
        // A paused execution owes the `ExecutionTimeout` the pause did not pause, and in
        // either case the 366 days from its start that no pause extends past.
        let due = match self.timeout_is_paused() {
            true => self.started.checked_add(MAX_DURABLE_EXECUTION_LIFETIME),
            false => self.timeout_due,
        };
        if let Some(due) = due.filter(|due| now >= *due) {
            self.time_out(due);
        }
    }

    /// End this execution on the `ExecutionTimeout` that fell due at `due`.
    ///
    /// The one place a timeout is applied, so the status, the end instant and the history event
    /// an execution that ran past its timeout carries are the same whether the timeout fell due
    /// while it was running or while it was paused
    /// ([`DurableExecutionRecord::materialize`] and [`Self::materialize_lifecycle`]).
    pub(super) fn time_out(&mut self, due: SystemTime) {
        // The operations the run had open when the timeout fell due are cut off by it, exactly
        // as a caller's stop cuts them off — closed while the execution is still running and
        // its history still takes events, because a run blocked on work outside itself can
        // close nothing once the execution has ended
        // (`super::durable_steps::terminate_open_operations`). The timeout is the SERVICE's
        // own, so the reason each cut-off carries is the one the execution ends with.
        let error = execution_timed_out_error(self.execution_timeout_seconds());
        super::durable_steps::terminate_open_operations(self, Some(&error), due);
        self.status = EXECUTION_STATUS_TIMED_OUT.to_string();
        self.ended = Some(due);
        self.timeout_due = None;
        self.lifecycle = DurableLifecycle::default();
        // What the execution ENDED with: the timeout is the service's own, so the error it
        // ends with is the service's own too — the sentence the durable execution's timeout
        // is reported with, naming the span the function's `DurableConfig` bounded the
        // execution to ([`execution_timed_out_error`]). It is what the READ of the execution
        // reports as its `Error`.
        self.error = Some(execution_timed_out_error(self.execution_timeout_seconds()));
        // The history records what happened, so the transition the clock owed is appended as
        // the event it is, timed at the instant it fell due rather than at the call that
        // noticed it. `ExecutionTimedOutDetails$Error` is the ONE member of that details shape
        // and is OPTIONAL — unlike the required `Error` of the stopped and chained-invoke
        // details — and the reason an execution timed out is what the READ of the execution
        // reports (its own `Error`, set above): the event closes the history with the details
        // as the empty object they are, so a consumer does not read a second, distinct error
        // off every timed-out execution.
        let mut event = self.execution_event(EVENT_TYPE_EXECUTION_TIMED_OUT, due);
        event.execution_timed_out_details = Some(ExecutionTimedOutDetails { error: None });
        self.history.push(event);
    }

    /// The `ExecutionTimeout` this execution runs under, in whole seconds, and `0` for one
    /// whose function's `DurableConfig` bounded it by none.
    ///
    /// It is read off the execution's OWN record of its start:
    /// `ExecutionStartedDetails$ExecutionTimeout` is "the execution timeout configured for
    /// this durable execution", written when the execution started
    /// (`FunctionRecord::start_durable_execution_for_tenant`), so the span a timeout reports
    /// is the one the execution really ran under rather than whatever the function's
    /// configuration says now.
    #[must_use]
    pub(super) fn execution_timeout_seconds(&self) -> i32 {
        self.history
            .iter()
            .find_map(|event| event.execution_started_details.as_ref())
            .map_or(0, |details| details.execution_timeout)
    }

    /// The `PauseDetails` a read of this execution reports, `reason` carried only when
    /// `include_execution_data`.
    ///
    /// "This field is only present when the execution status is `PAUSING` or `PAUSED`", and
    /// `PauseDetails$Reason` is "the reason that you provided when you paused the execution.
    /// This field is only present if you set `IncludeExecutionData` to `true` in the request."
    #[must_use]
    pub fn pause_details(&self, include_execution_data: bool) -> Option<PauseDetails> {
        let pause = self.lifecycle.pause.as_ref().filter(|_| self.is_paused())?;
        Some(PauseDetails {
            pause_request_timestamp: ::aws_smithy_types::DateTime::from(pause.requested),
            reason: include_execution_data
                .then(|| pause.reason.clone())
                .flatten(),
            execution_timeout_paused: pause.timeout_paused,
        })
    }

    /// When this execution will time out, as `GetDurableExecution`'s
    /// `ExpectedExecutionTimeoutTimestamp` reports it.
    ///
    /// "The date and time when the durable execution will time out […] This value includes any
    /// extension from time the execution spent paused. While the execution is paused with its
    /// execution timeout paused, this value is 366 days after the start time. This field isn't
    /// present for completed executions." So it is the instant the execution's own
    /// `ExecutionTimeout` is due at — which every resume has already pushed out by the time it
    /// spent paused ([`Self::materialize_lifecycle`]) — the lifetime ceiling while that
    /// timeout is itself paused, and nothing at all for an execution that has ended or whose
    /// function's `DurableConfig` bounds it by no timeout.
    #[must_use]
    pub fn expected_timeout(&self) -> Option<SystemTime> {
        if !self.is_live() {
            return None;
        }
        if self.is_paused() && self.timeout_is_paused() {
            return self
                .timeout_due
                .and(self.started.checked_add(MAX_DURABLE_EXECUTION_LIFETIME));
        }
        self.timeout_due
    }
}

/// The error a durable execution that ran past its `ExecutionTimeout` ENDS with: the sentence
/// the service reports that timeout in, naming the span the execution was bounded to.
///
/// The timeout is the SERVICE's own ending of the execution rather than anything the function
/// reported, so the error carries that sentence and no error type: "the maximum time (in
/// seconds) that a durable execution can run before timing out"
/// (`DurableConfig$ExecutionTimeout`) is the span it names, in whole seconds, as that member
/// is written.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.durable-execution-past-its-timeout-ends-timed-out-with-its-timeout-message` and
/// `lambda.durable-sync-invoke-past-execution-timeout-reports-function-error`, where an
/// execution ended by its own timeout reports `{"errorMessage": "Execution timed out after
/// <N> seconds."}` for the `ExecutionTimeout` of `N` seconds it ran under.
#[must_use]
pub fn execution_timed_out_error(seconds: i32) -> ErrorObject {
    ErrorObject {
        error_message: Some(format!("Execution timed out after {seconds} seconds.")),
        ..ErrorObject::default()
    }
}

/// How a PAUSE asked of an execution whose status does not admit one is refused: by the
/// CONDITION the execution is in rather than by the request, so the sentence carries nothing of
/// it — neither the handle the caller sent nor the status the execution is in.
///
/// Two conditions keep a pause out, and each has its own sentence: an execution a pause is
/// already in effect or falling due on is [`DURABLE_EXECUTION_ALREADY_PAUSED_MESSAGE`], and one
/// that has ended — any status a run ends in, the deletion that follows one included — is
/// [`DURABLE_EXECUTION_TERMINAL_PAUSE_MESSAGE`]. An execution that is still live and that
/// nothing has paused admits the pause, so it is never refused one.
#[must_use]
pub fn pause_conflict_message(execution: &DurableExecutionRecord) -> &'static str {
    if execution.is_live() {
        DURABLE_EXECUTION_ALREADY_PAUSED_MESSAGE
    } else {
        DURABLE_EXECUTION_TERMINAL_PAUSE_MESSAGE
    }
}

/// How a RESUME asked of an execution whose status does not admit one is refused, read the way
/// [`pause_conflict_message`] reads a pause: an execution that is still live is one no pause of
/// this emulator's is in effect on ([`DURABLE_EXECUTION_NOT_PAUSED_MESSAGE`]), and one that has
/// ended cannot be moved at all ([`DURABLE_EXECUTION_TERMINAL_RESUME_MESSAGE`]).
#[must_use]
pub fn resume_conflict_message(execution: &DurableExecutionRecord) -> &'static str {
    if execution.is_live() {
        DURABLE_EXECUTION_NOT_PAUSED_MESSAGE
    } else {
        DURABLE_EXECUTION_TERMINAL_RESUME_MESSAGE
    }
}

/// The WHOLE sentence a pause of an execution one is already in effect or falling due on is
/// refused with: fixed text, carrying nothing of the request.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.pause-durable-execution-new-token-on-paused-execution-rejected` and
/// `lambda.durable-execution-pause-repeated-with-same-token-pauses-once`, where a second
/// `PauseDurableExecution` of an execution already being paused — under a client token other
/// than the accepted call's — is answered `409 ResourceConflictException` with `message` exactly
/// this.
pub const DURABLE_EXECUTION_ALREADY_PAUSED_MESSAGE: &str = "Durable Execution is already paused.";

/// The WHOLE sentence a pause of an execution that has ENDED is refused with; see
/// [`DURABLE_EXECUTION_ALREADY_PAUSED_MESSAGE`] for the form.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.pause-succeeded-durable-execution-rejected` and
/// `lambda.durable-pause-of-a-finished-execution-rejected`, where a `PauseDurableExecution` of
/// an execution that has finished is answered `409 ResourceConflictException` with `message`
/// exactly this.
pub const DURABLE_EXECUTION_TERMINAL_PAUSE_MESSAGE: &str =
    "Durable Execution is in a terminal state and cannot be paused.";

/// The WHOLE sentence a resume of an execution nothing has paused is refused with; see
/// [`DURABLE_EXECUTION_ALREADY_PAUSED_MESSAGE`] for the form.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, traces
/// `lambda.resume-never-paused-durable-execution-rejected`,
/// `lambda.resume-durable-execution-of-running-execution-rejected` and
/// `lambda.durable-resume-of-an-execution-that-is-not-paused-rejected`, where a
/// `ResumeDurableExecution` of a running execution is answered `409
/// ResourceConflictException` with `message` exactly this.
pub const DURABLE_EXECUTION_NOT_PAUSED_MESSAGE: &str =
    "Durable Execution is not paused and cannot be resumed.";

/// The WHOLE sentence a resume of an execution that has ENDED is refused with; see
/// [`DURABLE_EXECUTION_ALREADY_PAUSED_MESSAGE`] for the form.
///
/// Recorded behaviour: corpus `simparity-behavioral-aws-v1`, trace
/// `lambda.resume-of-paused-then-stopped-durable-execution-rejected`, where a
/// `ResumeDurableExecution` of an execution that was paused and then stopped is answered `409
/// ResourceConflictException` with `message` exactly this.
pub const DURABLE_EXECUTION_TERMINAL_RESUME_MESSAGE: &str =
    "Durable Execution is in a terminal state and cannot be resumed.";

/// How a DELETION of an execution that has not ended is refused.
///
/// "The execution must be in a terminal state (`SUCCEEDED`, `FAILED`, `STOPPED`, or
/// `TIMED_OUT`). Otherwise, this operation returns a `ResourceConflictException`"
/// (`DeleteDurableExecution`), and the sentence that refusal carries states exactly that rule
/// and nothing of the execution asked about: it names neither the handle the caller sent nor
/// the status the execution is in.
///
/// Recorded behaviour: corpus `simparity-wire-aws-v1`, fixture
/// `lambda-durable-execution-pause-resume-delete`, step `task#10`, where a deletion of an
/// execution that is still paused is answered `409 ResourceConflictException` with `message`
/// exactly this.
pub const DURABLE_EXECUTION_NOT_TERMINAL_MESSAGE: &str =
    "Durable Execution is not in a terminal state and cannot be deleted.";

/// Whether a call carrying `client_token` and asking for `same_parameters` is the request
/// accepted at `accepted` under `held_token` REPEATED, as of `now`.
///
/// "If you repeat a request with the same client token and parameters within 15 minutes,
/// Lambda doesn't pause the execution again and returns a successful response instead of an
/// error": a repeat is identified by the client token AND the parameters the call carries, so a
/// call that carries no token — or one of an accepted request that carried none — identifies no
/// duplicate, and so does one that carries the accepted request's token while asking for
/// something else. Such a call is a SECOND request, which the execution's own status then
/// decides. The window is the one this service identifies every duplicate request inside
/// ([`super::durable_checkpoint::CHECKPOINT_IDEMPOTENCY_WINDOW`]).
fn repeat_of(
    held_token: Option<&str>,
    client_token: Option<&str>,
    same_parameters: bool,
    accepted: SystemTime,
    now: SystemTime,
) -> bool {
    let (Some(held), Some(sent)) = (held_token, client_token) else {
        return false;
    };
    held == sent
        && same_parameters
        && now.duration_since(accepted).unwrap_or_default()
            <= super::durable_checkpoint::CHECKPOINT_IDEMPOTENCY_WINDOW
}
