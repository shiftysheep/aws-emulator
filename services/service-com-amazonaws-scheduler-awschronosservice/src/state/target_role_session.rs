// SPDX-License-Identifier: CC0-1.0

//! The CREDENTIAL one invocation's call to its target is made with: a SESSION of the
//! schedule's execution role.
//!
//! # The rule this module implements
//!
//! `Target$RoleArn` is "the Amazon Resource Name (ARN) of the IAM role that EventBridge
//! Scheduler will use for this target when the schedule is invoked", and a role is never acted
//! as directly: the service ASSUMES it and makes the target's call with the temporary
//! credentials that assume vends. So the call reaches the target's service as that role's
//! SESSION, which is the identity the service serving it resolves as its caller — what it
//! authorizes the call against, and what it RECORDS as whoever asked for the work
//! (`Build$initiator` on a build a schedule started, for one). A call made with this
//! emulator's own credential would be attributed to nobody the schedule names.
//!
//! The identity is the same one this service already words a refusal of an invocation in the
//! name of ([`super::invocation`]): a session of the execution role.
//!
//! # Where the session comes from
//!
//! From the ONE holder of a session of a role this tree has
//! ([`::service_com_amazonaws_sfn_awsstepfunctions::state::execution_role_session`]), which
//! mints it through the token service's own mint and holds it per ROLE — so nothing here
//! constructs an access key id, a secret or a session token, and a call signed with it is
//! resolved as that session wherever a temporary credential's principal is read.
//!
//! A session is minted while a REQUEST is being served, because minting one records a
//! credential in the store that verifies requests and only a request reaches that store: the
//! operations that write a schedule hold one for the role their target names
//! ([`hold_target_role_session`]), and the invocations that follow — made by this store's own
//! clock, which serves no request — READ the held one ([`TargetRoleSessions::session_of`]).
//!
//! `None` from either side is a session that could not be opened at all: a target naming no
//! role, a role this emulator holds no IAM record of (an execution role is routinely
//! provisioned outside the client that writes the schedule), an emulator with no token service
//! to mint with, or a held session the clock has run past. The invocation is then made with the
//! credential the framework hands this emulator's handlers, which is what every other
//! in-process call between two of its services presents: withholding an invocation because no
//! session could be opened would deny one AWS makes.
//!
//! The credential reaches no caller: it is held by the crate that minted it, put on the calls
//! this service makes to the target, and in no response, event or dead-letter record of the
//! schedule.

use ::std::sync::Arc;
use ::std::time::SystemTime;

use ::emulator_server::CredentialStore;
use ::service_com_amazonaws_sfn_awsstepfunctions::state::execution_role_session::role_session;
/// The credential one invocation's call is made with, as the holder that mints it names it:
/// re-exported, so the invocation path names one type for it.
pub use ::service_com_amazonaws_sfn_awsstepfunctions::state::execution_role_session::RoleSession;

/// WHO the calls of one pass of this store's invocations are made as, asked per target.
///
/// A trait rather than the engine itself, because the invocation path is not generic over the
/// engine: the two drivers of a pass ([`super::invocation::drive_invocation_clock`] and the
/// hand-over a consumer's own read asks for, [`super::owed_invocations`]) each hold the shared
/// engine and hand the pass this reading of it.
pub trait TargetRoleSessions: Send + Sync {
    /// The session of the execution role `role_arn` this emulator holds, or `None` where it
    /// holds none (see the module docs).
    fn session_of(&self, role_arn: &str) -> Option<RoleSession>;
}

/// The sessions the SHARED ENGINE holds, which is where a session minted while a schedule was
/// written is kept.
pub struct HeldTargetRoleSessions<Eng> {
    engine: Arc<Eng>,
}

/// Written by hand rather than derived: a derive would demand `Debug` of the engine type, and
/// what is diagnosable here is only that the reading is of a shared engine.
impl<Eng> ::std::fmt::Debug for HeldTargetRoleSessions<Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("HeldTargetRoleSessions")
            .finish_non_exhaustive()
    }
}

impl<Eng: Send + Sync + 'static> HeldTargetRoleSessions<Eng> {
    /// The sessions `engine` holds.
    #[must_use]
    pub fn of(engine: &Arc<Eng>) -> Self {
        Self {
            engine: Arc::clone(engine),
        }
    }
}

impl<Eng: Send + Sync + 'static> TargetRoleSessions for HeldTargetRoleSessions<Eng> {
    /// Read-only: no credential store is offered, so nothing is minted here — a pass of the
    /// clock serves no request, and a session is minted only where one is being served.
    fn session_of(&self, role_arn: &str) -> Option<RoleSession> {
        // The WALL clock: what makes a credential unusable is the instant the token service
        // minted it to last until, which it dates in real time.
        role_session(&*self.engine, None, role_arn, SystemTime::now())
    }
}

/// Hold a session of the execution role `role_arn`, so the invocations of the schedule this
/// request writes are made as it.
///
/// Called by every operation that writes a schedule, beside the arming of this store's clock
/// ([`super::invocation::drive_invocation_clock`]): the session has to be minted while a
/// request is being served (see the module docs), and a write is the request that puts a
/// schedule on the clock in the first place. One is held per ROLE and re-minted only once the
/// clock has brought it near its expiry, so writing a schedule twice does not mint twice.
///
/// It records nothing of the schedule and answers nothing: a role no session can be opened for
/// leaves the invocation signed with this emulator's own credential, which is what the
/// invocation path reads ([`TargetRoleSessions::session_of`]).
pub fn hold_target_role_session<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &CredentialStore,
    role_arn: &str,
) {
    let _held = role_session(engine, Some(store), role_arn, SystemTime::now());
}
