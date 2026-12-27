// SPDX-License-Identifier: CC0-1.0

//! WHO waits out the span a build this service is still PROVISIONING takes: the emulator,
//! never the client.
//!
//! # The rule this module implements
//!
//! A build is announced in a transient state and reaches its outcome by itself; the only way
//! a client learns what it came to is to READ it back, which is why `BatchGetBuilds` is the
//! operation every waiter polls. This emulator compresses the bring-up every build walks
//! before its first command runs — `SUBMITTED`, `QUEUED`, `PROVISIONING` — into one span
//! ([`super::BUILD_SETTLE_MILLIS`]) and records the instant it falls due on the build itself,
//! so the transition is owed to the clock and to nothing else. But a client has only the CALLS
//! it makes, not the wall-clock time between them: a reader that answered the transient record
//! to every read inside that span would strand a client whose session has no budget left to
//! look again, and whether such a client EVER observes the build's outcome would turn on how
//! fast it polls rather than on how often.
//!
//! So the READER waits instead: a report that would answer a build as still being provisioned
//! first waits out the remainder of THAT build's own recorded instant
//! ([`await_provisioned_builds`]) and then reports, which is the answer the client's own poll
//! loop would have reached one span later. Nothing is written by the wait and no due instant is
//! moved: the run the report then performs ([`super::build_run::settle_due_builds`]) is one the
//! clock has genuinely reached by the time it is performed.
//!
//! Three things are deliberately left alone:
//!
//! * a call that WRITES never waits, so every state gate CodeBuild keys on a build that is
//!   still running — the `StopBuild` that settles a build `STOPPED` rather than keeping an
//!   outcome it had already reached, the concurrency ceiling a project's running builds fill —
//!   is reached by the very next call a client makes;
//! * the answer the operation that MINTED the build gives is its own: AWS answers a started
//!   build `IN_PROGRESS`, and `StartBuild` / `RetryBuild` report the build they just minted
//!   rather than one that has already run;
//! * the time a build's own commands state they take is not a bring-up: the build is readable
//!   throughout, walking the phases it has reached ([`super::ExecutingRun`]), so those reads are
//!   answered at once from the record as it stands — this wait is bounded by the provisioning
//!   span and never by what a buildspec states.
//!
//! What it COSTS, stated plainly: a client that reads a build back the instant it started one
//! is no longer told the build is still queued — AWS reports `QUEUED` to such a read for as
//! long as the real bring-up takes, and this emulator reports the state the build reached
//! instead, having waited the remainder of its own compressed span out. That is a deliberate
//! divergence: a client of a served emulator has the calls it makes to spend and not the
//! wall-clock time between them, and a transient state no client's session is long enough to
//! see past is worth less than a sequence that converges. The in-flight side stays observable
//! in the places above, and the span itself stays assertable through the stored instant a test
//! can move.

use super::{
    build_store_id, now_millis, ComAmazonawsCodebuildCodebuild20161006State, BUILD_SETTLE_MILLIS,
};

impl ComAmazonawsCodebuildCodebuild20161006State {
    /// When the bring-up of the builds `ids` names falls due — the LAST of them, since a
    /// report that names several answers about all of them — and `None` once none of them has
    /// one ahead of `now_millis`.
    ///
    /// Read off the records themselves: a build still waiting for its environment is one that
    /// has not finished and whose run no call has claimed yet, and the instant it is owed is
    /// the one the call that minted it stored ([`super::StoredBuild::settle_due_millis`]). An
    /// id is resolved the way every reader resolves one, so a build addressed by its ARN is
    /// the build it names ([`build_store_id`]).
    ///
    /// A build the clock has already owed its machine — one waiting for CAPACITY its fleet has
    /// none of, or one whose commands are stating the time they take — has nothing ahead of
    /// `now_millis`, so nothing waits for it: those are not a bring-up (see this module's own
    /// documentation).
    #[must_use]
    pub fn build_provisioning_due(&self, ids: &[String], now_millis: i64) -> Option<i64> {
        ids.iter()
            .filter_map(|id| self.builds.get(build_store_id(id)))
            .filter(|stored| !stored.build.build_complete && !stored.run_claimed)
            .map(|stored| stored.settle_due_millis)
            .filter(|due| *due > now_millis)
            .max()
    }
}

/// Wait until the bring-up of the builds `ids` names has fallen due, so the report that
/// follows answers from the state those builds reached.
///
/// The instant waited for is the one the MINTING call recorded, taken from the record under
/// the store's lock and then released — nothing is held while waiting and nothing is written
/// here — and the wait is bounded by the span itself ([`BUILD_SETTLE_MILLIS`]), which is the
/// whole of what the bring-up takes. A request naming no build still coming up returns at
/// once, which is every read of a settled store.
pub async fn await_provisioned_builds(
    state: &::engine::ServiceState<ComAmazonawsCodebuildCodebuild20161006State>,
    ids: &[String],
) {
    let now = now_millis();
    let due = {
        let store = state.lock();
        store.build_provisioning_due(ids, now)
    };
    let Some(due) = due else {
        return;
    };
    let remaining = due.saturating_sub(now).clamp(0, BUILD_SETTLE_MILLIS);
    let Ok(remaining) = u64::try_from(remaining) else {
        return;
    };
    if remaining == 0 {
        return;
    }
    ::tokio::time::sleep(::std::time::Duration::from_millis(remaining)).await;
}
