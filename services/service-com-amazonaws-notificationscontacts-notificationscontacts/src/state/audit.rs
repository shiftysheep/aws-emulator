// SPDX-License-Identifier: CC0-1.0

//! The attribution trail this service's state-changing calls leave.
//!
//! Every call of this service that CHANGES stored state records exactly one event for
//! attribution, on the dedicated [`AUDIT_TARGET`] a consumer can select without reading
//! the rest of the emulator's traces. The record is metadata about the CALL — which
//! operation ran, which identity the request presented, how the call ended, and how many
//! channel associations it dropped from the sibling store — and never the contact's own
//! data: no contact ARN, no email address, no tag key or value, and no activation code.
//! None of it reaches the answer or the store, so a record cannot change what a later
//! caller sees.
//!
//! The rule is about the CLASS of call rather than about any one operation: a handler
//! that changes stored state records, a handler that only reports does not. So the record
//! is opened by [`AuditedCall`] rather than written at each `return`, which is what makes
//! "exactly one record per state-changing call" hold on every path out of a handler —
//! the early returns and the ones `?` takes included.

use crate::ops::types::InternalServerException;

/// The target every audit record this service emits carries.
pub const AUDIT_TARGET: &str = "emulator::audit";

/// The outcome of a call that ended in a modelled error: the change it was asked for was
/// REFUSED.
///
/// It says how the call ended, not that nothing moved — a refusal may still have spent
/// something the attempt itself consumes (an activation attempt against an outstanding
/// token, say) before the error was answered.
///
/// Also what a record carries for a handler that returned without naming an outcome,
/// because the only paths that do are the refusals: an ATTEMPTED change is recorded like
/// any other, so a refused call is attributable too. What holds that premise up is that a
/// STATE-CHANGING handler of this service — the class of call this module is about, and
/// the only class that opens a record — cannot word a server error without attributing
/// it: every one of theirs is worded by [`AuditedCall::store_unavailable`] or
/// [`AuditedCall::failed_to_serve`], each of which names its own outcome.
///
/// A handler that only REPORTS is outside that scope, and is not an omission from it: it
/// opens no record at all, so the server error it answers is worded by
/// [`crate::state::store_unavailable`] instead, with the same sentence and no outcome —
/// there being no attempted change to attribute.
pub const OUTCOME_REFUSED: &str = "refused";

/// The outcome of a call that could not reach this service's store at all.
pub const OUTCOME_UNAVAILABLE: &str = "unavailable";

/// The outcome of a call this service FAILED to serve for any other reason: the answer
/// is a server error, so the emulator could not do what was asked rather than the change
/// having been refused.
pub const OUTCOME_FAILED: &str = "failed";

/// `CreateEmailContact` minted a contact.
pub const OUTCOME_CREATED: &str = "created";

/// `DeleteEmailContact` removed a contact.
pub const OUTCOME_DELETED: &str = "deleted";

/// `ActivateEmailContact` moved a contact's status to active.
pub const OUTCOME_ACTIVATED: &str = "activated";

/// `ActivateEmailContact` was the no-op repeat of the call that had already activated
/// the contact: a success that changed nothing.
pub const OUTCOME_ALREADY_ACTIVE: &str = "already-active";

/// `SendActivationCode` persisted a new activation code on a contact.
pub const OUTCOME_CODE_ISSUED: &str = "code-issued";

/// `TagResource` wrote a contact's tag set.
pub const OUTCOME_TAGGED: &str = "tagged";

/// `UntagResource` removed keys from a contact's tag set.
pub const OUTCOME_UNTAGGED: &str = "untagged";

/// The one audit record a state-changing call owes, written when the handler returns —
/// WHICHEVER way it returns.
///
/// A handler opens this before it does any work, naming the operation and the request it
/// is serving, says how the call ended ([`AuditedCall::ended`]), and the record is written
/// when the value goes out of scope.
#[derive(Debug)]
pub struct AuditedCall {
    /// The operation that ran, as the framework routed it.
    operation: &'static str,
    /// The access key id the caller presented. See [`AuditedCall::attempt`].
    akid: String,
    /// How the call ended, one of the outcomes above.
    outcome: &'static str,
    /// How many channel associations the call dropped from the sibling User
    /// Notifications store. Only a delete of a contact drops any, so every other
    /// state-changing call of this service records zero.
    associations_removed: usize,
}

impl AuditedCall {
    /// Open the record of an ATTEMPT to change state through `operation`.
    ///
    /// The identity is the access key id in the request's credential scope — a public
    /// identifier that NAMES a caller, never a secret: no signature, no secret key and no
    /// session token is read here, and the emulator's own credentials are not touched.
    /// A request that carries no scope is attributed to the fallback
    /// `::emulator_server::extract_akid` answers.
    pub fn attempt(operation: &'static str, parts: &::http::request::Parts) -> Self {
        Self {
            operation,
            akid: ::emulator_server::extract_akid(&parts.headers),
            outcome: OUTCOME_REFUSED,
            associations_removed: 0,
        }
    }

    /// How the call ended: the change it made, or the no-op it turned out to be.
    pub fn ended(&mut self, outcome: &'static str) {
        self.outcome = outcome;
    }

    /// How many channel associations this call dropped from the sibling store.
    pub fn removed_associations(&mut self, count: usize) {
        self.associations_removed = count;
    }

    /// The modelled server error for a call that could not reach this service's store at
    /// all, worded `why` and attributed [`OUTCOME_UNAVAILABLE`].
    ///
    /// Only a state-changing call has a record to attribute it on; a reporting call words
    /// the same error through [`crate::state::store_unavailable`].
    pub fn store_unavailable(&mut self, why: &str) -> InternalServerException {
        self.ended(OUTCOME_UNAVAILABLE);
        InternalServerException {
            message: why.to_string(),
        }
    }

    /// The modelled server error for a call this service could not serve for any other
    /// reason, worded `why` and attributed [`OUTCOME_FAILED`].
    ///
    /// Wording the error and attributing it are ONE step on purpose: a server error is
    /// the emulator failing, not a refusal, so no exit that answers one can leave the
    /// outcome at the [`OUTCOME_REFUSED`] fallback.
    pub fn failed_to_serve(&mut self, why: &str) -> InternalServerException {
        self.ended(OUTCOME_FAILED);
        InternalServerException {
            message: why.to_string(),
        }
    }
}

impl Drop for AuditedCall {
    fn drop(&mut self) {
        // The identity comes from the request, so it is written through `Debug`: a value a
        // caller chose is escaped rather than able to end the line and forge a second
        // record. Everything else is this handler's own.
        ::tracing::info!(
            target: AUDIT_TARGET,
            operation = %self.operation,
            akid = ?self.akid,
            outcome = %self.outcome,
            associations_removed = self.associations_removed,
            "state-changing operation"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The request metadata an opened record is built from. The identity is not what
    /// these cases are about, so the request presents no credential scope.
    fn parts() -> ::http::request::Parts {
        ::http::Request::builder()
            .method("POST")
            .uri("/emailcontacts")
            .body(())
            .expect("a well-formed request")
            .into_parts()
            .0
    }

    /// The outcome a record carries once a call ended the way `end` ends it.
    fn attributed(end: impl FnOnce(&mut AuditedCall)) -> &'static str {
        let parts = parts();
        let mut audited = AuditedCall::attempt("SendActivationCode", &parts);
        end(&mut audited);
        audited.outcome
    }

    /// RULE: the outcome a record carries says how the call ended, and a call that ended
    /// in a SERVER ERROR is attributed as the fault it is — never as the refusal the
    /// fallback stands for.
    ///
    /// The rows span what the rule generalises over: a handler that named nothing, each
    /// way a server error can end a call, and the successes beside them.
    #[test]
    fn a_server_error_is_never_attributed_as_a_refusal() {
        /// How a call ended, applied to the record it is attributed on.
        type Ending = Box<dyn FnOnce(&mut AuditedCall)>;

        // (case, how the call ended, the outcome the record carries)
        let rows: Vec<(&str, Ending, &str)> = vec![
            (
                "a handler that returned without naming an outcome",
                Box::new(|_: &mut AuditedCall| {}),
                OUTCOME_REFUSED,
            ),
            (
                "a store the call could not reach",
                Box::new(|audited: &mut AuditedCall| {
                    let _ = audited.store_unavailable("the email contact store is unavailable");
                }),
                OUTCOME_UNAVAILABLE,
            ),
            (
                "a value the call could not draw",
                Box::new(|audited: &mut AuditedCall| {
                    let _ = audited.failed_to_serve("the activation code could not be generated");
                }),
                OUTCOME_FAILED,
            ),
            (
                "a code this call persisted",
                Box::new(|audited: &mut AuditedCall| audited.ended(OUTCOME_CODE_ISSUED)),
                OUTCOME_CODE_ISSUED,
            ),
            (
                "a contact this call minted",
                Box::new(|audited: &mut AuditedCall| audited.ended(OUTCOME_CREATED)),
                OUTCOME_CREATED,
            ),
        ];

        for (case, end, expected) in rows {
            let outcome = attributed(end);
            assert_eq!(
                outcome, expected,
                "case {case:?}: expected the outcome {expected:?}, got {outcome:?}"
            );
        }
    }

    /// RULE: a server error this service answers is worded by the same call that
    /// attributes it, so the sentence the caller reads is the one the handler stated —
    /// whichever of the two faults it was.
    #[test]
    fn a_server_error_is_worded_with_the_reason_it_was_handed() {
        let parts = parts();
        for (case, why) in [
            (
                "an unreachable store",
                "the email contact store is unavailable",
            ),
            (
                "a code that could not be drawn",
                "the activation code could not be generated",
            ),
        ] {
            let mut audited = AuditedCall::attempt("SendActivationCode", &parts);
            let unavailable = audited.store_unavailable(why);
            assert_eq!(
                unavailable.message, why,
                "case {case:?}: expected the message {why:?}, got {:?}",
                unavailable.message
            );
            let failed = audited.failed_to_serve(why);
            assert_eq!(
                failed.message, why,
                "case {case:?}: expected the message {why:?}, got {:?}",
                failed.message
            );
        }
    }
}
