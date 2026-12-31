// SPDX-License-Identifier: CC0-1.0

//! The lifecycle of one CHILD RECORD of an environment — a connector or a host — stated
//! once, however many record kinds carry it.
//!
//! A connector and a host are both sub-resources of one environment that run on a clock of
//! their own: each is created in a non-terminal state and owes the clock the state it
//! settles at, each is torn down by a delete addressed to it, and each is read against one
//! line that says whether that teardown has started. Those three steps are the SAME three
//! steps for both kinds — only the status enum's own `DELETING` and `DELETED` values and
//! the type of the owed change differ — so each kind supplies exactly those
//! ([`ChildRecord`]) and the steps themselves live here:
//!
//! * [`child_record_is_live`] — the line a reader and a writer of a record resolve it by;
//! * [`materialise_due_child_transition`] — the owed change, applied once the clock has
//!   reached the instant it was owed at;
//! * [`start_child_teardown`] — the one state change that starts a teardown.
//!
//! The same shape [`super::FinishedRecord`] and [`super::purge_finished_records`] give the
//! retention rule: what the rule needs to know about a record is a trait, the rule itself is
//! written once over it, and a record kind that gains the rule supplies its own constants
//! rather than spelling the rule again. A record kind keeps its own named methods
//! ([`super::StoredConnector::start_teardown`] and its host counterpart) so every call site
//! goes on asking the record, and each of them is a call into the one step below.

use std::time::Instant;

use super::{
    applied_change_at_ms, PendingConnectorState, PendingStatus, StoredConnector, StoredHost,
    CONNECTOR_DELETED, CONNECTOR_DELETING, HOST_DELETED, HOST_DELETING,
};

/// The state change the clock owes one child record, whichever member the record kind's own
/// pending type spells the state it moves to as.
///
/// Everything the steps below need of an owed change and nothing else, so a record kind's
/// pending type stays exactly the shape it reports and stores
/// ([`PendingStatus::status`] is a status, [`PendingConnectorState::state`] a
/// `ConnectorState`) while the steps read all of them through one reading.
pub trait OwedChange {
    /// When the change becomes due. Compared against `Instant::now()`; never slept on.
    fn due_at(&self) -> Instant;

    /// The wall-clock instant, in epoch milliseconds, the change is owed at — the stamp a
    /// materialisation dates the record at.
    fn due_at_ms(&self) -> i64;

    /// The value of the record's own status enum the change moves it to.
    fn target_state(&self) -> &'static str;
}

impl OwedChange for PendingStatus {
    fn due_at(&self) -> Instant {
        self.due_at
    }

    fn due_at_ms(&self) -> i64 {
        self.due_at_ms
    }

    fn target_state(&self) -> &'static str {
        self.status
    }
}

impl OwedChange for PendingConnectorState {
    fn due_at(&self) -> Instant {
        self.due_at
    }

    fn due_at_ms(&self) -> i64 {
        self.due_at_ms
    }

    fn target_state(&self) -> &'static str {
        self.state
    }
}

/// One record kind that is a CHILD of an environment and runs on a clock of its own: a
/// connector or a host.
///
/// Everything the three steps of such a record's lifecycle need to know about it, and
/// nothing else — the state it is in, the instant it is dated at, the change the clock owes
/// it, and the two values its own status enum declares for a record whose teardown has
/// started — so that each step lives in one place however many record kinds carry it. A kind
/// that gains the lifecycle implements this and calls those steps rather than spelling any
/// of them again.
pub trait ChildRecord {
    /// The type the record kind stores the change the clock owes it as.
    type Owed: OwedChange;

    /// The value of this kind's status enum for a record whose teardown has STARTED and is
    /// still running.
    const DELETING: &'static str;

    /// The value of this kind's status enum for a record whose teardown has finished: the
    /// terminal state a teardown ends at.
    const DELETED: &'static str;

    /// The state the record is in, as its own status enum spells it.
    fn state(&self) -> &str;

    /// That state, to be moved.
    fn state_mut(&mut self) -> &mut String;

    /// Epoch milliseconds the record is dated at (`modifiedAt`), to be re-dated.
    fn modified_at_ms_mut(&mut self) -> &mut i64;

    /// The change the clock owes this record, if any.
    fn owed(&self) -> Option<&Self::Owed>;

    /// That owed change, to be stored or cleared.
    fn owed_mut(&mut self) -> &mut Option<Self::Owed>;
}

impl ChildRecord for StoredConnector {
    type Owed = PendingConnectorState;

    const DELETING: &'static str = CONNECTOR_DELETING;
    const DELETED: &'static str = CONNECTOR_DELETED;

    fn state(&self) -> &str {
        &self.state
    }

    fn state_mut(&mut self) -> &mut String {
        &mut self.state
    }

    fn modified_at_ms_mut(&mut self) -> &mut i64 {
        &mut self.modified_at_ms
    }

    fn owed(&self) -> Option<&Self::Owed> {
        self.pending.as_ref()
    }

    fn owed_mut(&mut self) -> &mut Option<Self::Owed> {
        &mut self.pending
    }
}

impl ChildRecord for StoredHost {
    type Owed = PendingStatus;

    const DELETING: &'static str = HOST_DELETING;
    const DELETED: &'static str = HOST_DELETED;

    fn state(&self) -> &str {
        &self.state
    }

    fn state_mut(&mut self) -> &mut String {
        &mut self.state
    }

    fn modified_at_ms_mut(&mut self) -> &mut i64 {
        &mut self.modified_at_ms
    }

    fn owed(&self) -> Option<&Self::Owed> {
        self.pending.as_ref()
    }

    fn owed_mut(&mut self) -> &mut Option<Self::Owed> {
        &mut self.pending
    }
}

/// THE line a child record's lifecycle is read against: whether the record is still one a
/// request can USE, its teardown having still to be started.
///
/// A `DELETING` record is being torn down and a `DELETED` one is gone, so neither is a
/// record further work can be tracked through ("The resource might not be specified
/// correctly, or it may have a `state` of `DELETED`", `ResourceNotFoundException` doc).
/// Every other value of the kind's status enum is live — the resource is being built
/// (`CREATING`), reconfigured (`UPDATING`), up (`ACTIVE` / `CREATED`) or concluded without
/// ever coming up (`CREATE_FAILED`, `UPDATE_FAILED`).
///
/// Stated once, so a reader and a writer of a record resolve exactly the same records and a
/// status moved to either side of the line moves for all of them. The narrower line — which
/// records this service is FINISHED with, and so no longer OCCUPY their environment — is
/// [`super::FinishedRecord::is_finished`], `DELETED` alone.
pub fn child_record_is_live<R: ChildRecord>(record: &R) -> bool {
    record.state() != R::DELETING && record.state() != R::DELETED
}

/// Apply the change the clock owes a child record, if `now` has reached the instant it was
/// owed at.
///
/// The change was owed at that instant whether or not anybody called, so a reporting
/// operation may materialise it. The stamp it writes is the STORED due instant and never the
/// reading instant, so two reads report one `modifiedAt`.
pub fn materialise_due_child_transition<R: ChildRecord>(record: &mut R, now: Instant) {
    let Some((target_state, due_at_ms)) = record
        .owed()
        .filter(|owed| now >= owed.due_at())
        .map(|owed| (owed.target_state(), owed.due_at_ms()))
    else {
        return;
    };
    *record.state_mut() = target_state.to_string();
    *record.modified_at_ms_mut() = due_at_ms;
    *record.owed_mut() = None;
}

/// Start a child record's teardown: the record moves to its kind's `DELETING`, is dated at
/// the instant the change was applied, and owes `owed` — the terminal state the clock still
/// has to bring it to.
///
/// ONE state change made of three inseparable steps, so it is stated once rather than per
/// record kind or per call site: a delete addressed to one record
/// ([`crate::ops::delete_environment_connector`], [`crate::ops::delete_environment_host`])
/// and the deletion of the environment that holds it
/// ([`super::StoredEnvironment::start_dependent_deletions`]) start the SAME teardown, and
/// differ only in the owed change they hand in — the record's own transition for the first,
/// the environment's shared one for the second, which settles the environment and its
/// records together.
///
/// The stamp goes through the guard every change a handler APPLIES to a record of its own
/// goes through ([`applied_change_at_ms`]): this is that change, so the stamp it leaves
/// STATES it, even when the record's own transition came due inside the millisecond the
/// change was applied in or left its stamp a millisecond ahead of the wall clock.
///
/// A record whose teardown has already started is left exactly as it stands and `None` is
/// returned: the line is the one predicate every reader and writer of such a record resolves
/// records by ([`child_record_is_live`]), asked here so no caller can start a teardown a
/// second time. Otherwise the instant the owed change becomes due is returned, which is what
/// the caller registers the transition with
/// ([`super::ComAmazonawsEvsAmazonelasticvmwareserviceState::note_transition_due`]).
pub fn start_child_teardown<R: ChildRecord>(
    record: &mut R,
    owed: R::Owed,
    applied_at_ms: i64,
) -> Option<Instant> {
    if !child_record_is_live(record) {
        return None;
    }
    let due_at = owed.due_at();
    *record.state_mut() = R::DELETING.to_string();
    let modified_at_ms = record.modified_at_ms_mut();
    *modified_at_ms = applied_change_at_ms(*modified_at_ms, applied_at_ms);
    *record.owed_mut() = Some(owed);
    Some(due_at)
}
