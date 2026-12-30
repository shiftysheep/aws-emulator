// SPDX-License-Identifier: CC0-1.0

//! WHETHER THE USER POOL A REQUEST WRITES IS PAUSED for a point-in-time
//! recovery — one of the two questions the stored pool decides in front of every
//! call ([`super::region_scope`] asks both under one hold of the state lock).
//!
//! A recovery of a user pool PAUSES that pool's writes for as long as it is
//! outstanding: "this operation is the first step of a recovery and doesn't
//! change your user pool data. Amazon Cognito pauses write operations in the user
//! pool and generates a recovery preview" (`InitiatePointInTimeRecovery`), and
//! "write operations in the user pool remain paused until the recovery is
//! complete. Sign-in and read operations continue to work. When the status of the
//! recovery changes to `RESTORE_COMPLETED`, Amazon Cognito resumes write
//! operations" (`StartPointInTimeRecovery`). The pause is what the recovery is
//! FOR: the preview describes the pool as it stood when the recovery was
//! initiated, so a write served in between would leave the preview describing
//! something the restore no longer does.
//!
//! The question is asked in front of the operation, so a request it refuses
//! reaches no handler and changes nothing of the pool; and it is asked ONCE for
//! every operation rather than in each handler, for the reason the Region
//! question beside it is: it is one question about the request — does the pool
//! this call writes hold an outstanding recovery — and an operation that asked it
//! for itself could ask it differently or forget it.
//!
//! WHICH calls it decides follows the documented sentence rather than a list of
//! operation names: a call that CHANGES the account's resources
//! ([`CallKind::Mutating`], stated per operation where this service's table is
//! built) and names the pool it changes ([`withheld_while_paused`]). A READ is
//! served untouched, and so is each call [`SERVED_WHILE_WRITES_ARE_PAUSED`]
//! names. A call addressed by an access token or an app client id alone names no
//! pool for the gate to resolve, so it is served through to the operation, which
//! reads the pool itself.
//!
//! The refusal is the one AWS answers such a write with — HTTP 400 with the error
//! class `ValidationException` and the one fixed sentence
//! ([`crate::state::RECOVERY_PAUSES_WRITES_MESSAGE`]) — which this service's model
//! declares no shape for, so it is rendered through the refusal channel this
//! endpoint renders every pre-handler refusal through
//! ([`super::refusal_answer`]).

use service_common::audited_operation::CallKind;

/// The error class Amazon Cognito answers a write of a paused user pool with.
/// This service's model declares no such shape, so the class travels as the
/// recorded wire name alone.
pub(super) const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The calls the pause does NOT withhold, though each of them changes something.
///
/// Two groups, both documented: the operations of the RECOVERY itself —
/// "when the status is `PREVIEW_GENERATED`, apply the recovery with a
/// `StartPointInTimeRecovery` request or discard it with a
/// `CancelPointInTimeRecovery` request" (`InitiatePointInTimeRecovery`), which
/// are calls a caller makes precisely while the pause is on, so withholding them
/// would leave the pool paused for good — and SIGN-IN, which "continue[s] to
/// work" (`StartPointInTimeRecovery`) along with the sessions it mints and
/// revokes: those act on a user's sessions and tokens rather than on the pool's
/// own resources, which is what the refusal's sentence is about. Every other
/// sign-in and session call of this API is addressed by a token or an app client
/// id and names no pool, so the gate never decides it at all.
const SERVED_WHILE_WRITES_ARE_PAUSED: [&str; 7] = [
    "AdminInitiateAuth",
    "AdminRespondToAuthChallenge",
    "AdminRevokeUserSession",
    "AdminUserGlobalSignOut",
    "CancelPointInTimeRecovery",
    "InitiatePointInTimeRecovery",
    "StartPointInTimeRecovery",
];

/// Whether a call of `name` and `kind` is one a PAUSED pool withholds: a call
/// that changes the account's resources ([`CallKind::Mutating`]) and is not one
/// of the calls a paused pool still serves ([`SERVED_WHILE_WRITES_ARE_PAUSED`]).
pub(super) fn withheld_while_paused(name: &str, kind: CallKind) -> bool {
    kind == CallKind::Mutating && !SERVED_WHILE_WRITES_ARE_PAUSED.contains(&name)
}

/// The refusal a call of `name` and `kind` earns from `pool` as of `now`, or
/// `None` when that pool serves it: the error class and the whole sentence, as
/// the refusal channel takes them.
///
/// A pure read of the pool's stored recoveries
/// ([`crate::state::UserPool::writes_paused_for_recovery`]): it writes nothing,
/// and the pause lifts with the recovery rather than with anything cleared here.
pub(super) fn refusal_from(
    pool: &crate::state::UserPool,
    name: &str,
    kind: CallKind,
    now: ::std::time::SystemTime,
) -> Option<(&'static str, String)> {
    (withheld_while_paused(name, kind) && pool.writes_paused_for_recovery(now)).then(|| {
        (
            VALIDATION_EXCEPTION,
            crate::state::RECOVERY_PAUSES_WRITES_MESSAGE.to_string(),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{withheld_while_paused, CallKind};

    /// Which calls the pause WITHHOLDS, over the rows the rule generalises along:
    /// the kind this service's table states for the call, and whether the call is
    /// one a paused pool still serves.
    ///
    /// The decision is [`withheld_while_paused`], the one the gate asks of every
    /// request, so a name added to the served set or a kind stated differently
    /// changes this table's answer.
    #[test]
    fn only_a_write_that_a_paused_pool_withholds_is_decided_by_this_gate() {
        // (case, operation, kind, withheld while the pool is paused)
        let rows: &[(&str, &str, CallKind, bool)] = &[
            (
                "an administrative write of the pool's users",
                "AdminCreateUser",
                CallKind::Mutating,
                true,
            ),
            (
                "a write of the pool's groups",
                "CreateGroup",
                CallKind::Mutating,
                true,
            ),
            (
                "a write of the pool's own configuration",
                "UpdateUserPool",
                CallKind::Mutating,
                true,
            ),
            (
                "a read of the pool's users",
                "ListUsers",
                CallKind::Reporting,
                false,
            ),
            (
                "a read of one recovery",
                "DescribePointInTimeRecovery",
                CallKind::Reporting,
                false,
            ),
            (
                "the initiation that imposes the pause",
                "InitiatePointInTimeRecovery",
                CallKind::Mutating,
                false,
            ),
            (
                "the cancel that lifts the pause",
                "CancelPointInTimeRecovery",
                CallKind::Mutating,
                false,
            ),
            (
                "the start that applies the recovery",
                "StartPointInTimeRecovery",
                CallKind::Mutating,
                false,
            ),
            (
                "an administrative sign-in, which continues to work",
                "AdminInitiateAuth",
                CallKind::Mutating,
                false,
            ),
            (
                "an administrative answer to a sign-in challenge",
                "AdminRespondToAuthChallenge",
                CallKind::Mutating,
                false,
            ),
        ];

        for (case, operation, kind, withheld) in rows {
            let actual = withheld_while_paused(operation, *kind);
            assert_eq!(
                actual, *withheld,
                "case {case:?}: expected the pause to withhold {operation}: {withheld}, got \
                 {actual}"
            );
        }
    }
}
