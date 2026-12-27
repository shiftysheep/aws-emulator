// SPDX-License-Identifier: CC0-1.0

//! The change EventBridge applies to what an ARCHIVE holds after the call that
//! asked for it returns, and the single writer it holds while it is in flight.
//!
//! RULE: re-keying an archive is not a change of a setting — the data the archive
//! keeps is re-encrypted under the key the update named, which EventBridge carries
//! out asynchronously — and EventBridge applies one change of an archive at a time,
//! so a write that collides with that work is refused as a concurrent modification
//! and applies nothing at all.
//!
//! The marker is kept on the archive's own record
//! ([`ArchiveRecord::change_in_flight_until`]) and read through the three methods
//! below, so every writer of an archive asks the same question of the same record
//! and no writer carries a rule of its own.

use super::*;

/// How long a change EventBridge applies to what an archive HOLDS stays in
/// flight.
///
/// While that work is outstanding the archive has a writer, and a write that
/// collides with it is refused ([`archive_modified_concurrently`]).
///
/// The change spans ONE such write: EventBridge is carrying the work out while the
/// colliding caller is being answered, so the caller that was refused finds the
/// archive writable when it retries
/// ([`ArchiveRecord::collided_with_the_change`]). This is the OUTER bound on it,
/// after which the change is over whether or not anything collided with it — AWS
/// publishes no duration for it, so it is the emulator's own span, and it is
/// stored as a DUE INSTANT ([`ArchiveRecord::change_in_flight_until`]) rather than
/// waited for, so nothing sleeps.
pub const ARCHIVE_CHANGE_IN_FLIGHT: Duration = Duration::from_millis(400);

impl ArchiveRecord {
    /// Whether a change a previous call started is still being applied to this
    /// archive at `now`
    /// ([`change_in_flight_until`](ArchiveRecord::change_in_flight_until)).
    ///
    /// EventBridge applies one change of an archive at a time, so this is what a
    /// write asks before it applies anything of its own
    /// ([`archive_modified_concurrently`] is what it reports).
    pub fn has_a_change_in_flight(&self, now: SystemTime) -> bool {
        self.change_in_flight_until.is_some_and(|until| now < until)
    }

    /// Hold this archive for the change this call starts: the work EventBridge
    /// carries out after the call returns is in flight until
    /// [`ARCHIVE_CHANGE_IN_FLIGHT`] after `now`.
    pub fn applies_a_change_from(&mut self, now: SystemTime) {
        self.change_in_flight_until = Some(now + ARCHIVE_CHANGE_IN_FLIGHT);
    }

    /// Record that a write COLLIDED with the change in flight.
    ///
    /// The change spans one such write ([`ARCHIVE_CHANGE_IN_FLIGHT`] states the
    /// rule): EventBridge is carrying the work out while the refused caller is
    /// being answered, so the archive has no writer left to wait for by the time
    /// that caller retries. Called by the write that was refused and by nothing
    /// else — a READ of the archive neither collides with the change nor finishes
    /// it.
    pub fn collided_with_the_change(&mut self) {
        self.change_in_flight_until = None;
    }

    /// Finish the change the clock has ALREADY made due at `now`, answering
    /// whether one was finished.
    ///
    /// The change was over at the same instant even if nobody had called, which
    /// is why a reporting operation may materialise it
    /// ([`ComAmazonawsEventbridgeAwseventsState::settle_archives`] is where every
    /// reader does).
    pub fn settle_change(&mut self, now: SystemTime) -> bool {
        if self.change_in_flight_until.is_some_and(|until| now >= until) {
            self.change_in_flight_until = None;
            return true;
        }
        false
    }
}

/// What a write of an archive reports when a change of that archive is still
/// being applied: the archive the request named — named the way this resource's
/// clauses name it, without quotes, as [`no_such_archive`] names it too — and
/// that it was modified concurrently.
///
/// The whole message: an archive call states no clause about which call failed,
/// unlike the connection family ([`connection_refusal`]).
/// [`ArchiveRecord::has_a_change_in_flight`] decides when it is stated.
pub fn archive_modified_concurrently(archive_name: &str) -> String {
    format!("Archive {archive_name} was modified concurrently.")
}

/// What a member documented as an archive's ARN reports for a value that names
/// no archive at all.
///
/// `ArchiveArn`'s modelled pattern admits any ARN of this service whose resource
/// carries a `/` (`smithy_query(query="shape", shape="ArchiveArn")`), so which
/// RESOURCE KIND the ARN addresses is the service's own check: a value naming
/// another kind of this service's resources is refused as the parameter it is,
/// with no value of the request echoed back ([`parameter_violation`] states the
/// member). An ARN that DOES address an archive carries a name — whatever text
/// follows the `archive/` segment — and that name is resolved against the
/// account's archives instead ([`no_such_archive`]), so this sentence is reserved
/// for an `EventSourceArn` whose resource type is not an archive.
pub fn must_be_an_archive_arn(member: &str) -> String {
    parameter_violation(member, "Must contain an archive ARN.")
}
