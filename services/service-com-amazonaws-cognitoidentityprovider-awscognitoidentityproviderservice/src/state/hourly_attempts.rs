// SPDX-License-Identifier: CC0-1.0

//! The PER-USER HOURLY request caps a user pool holds its self-service
//! operations to, read and written by every handler of a capped operation.
//!
//! Amazon Cognito does not serve one user's self-service calls without limit:
//! each of the capped operations admits a published number of requests per user
//! per hour, and the request past that number is refused with
//! [`ATTEMPT_LIMIT_EXCEEDED_MESSAGE`] rather than served. The cap is a property
//! of the USER the call is made for, so:
//!
//! * another user of the same pool is served while one user is capped;
//! * the capped user's own state is untouched — the refusal replaces no
//!   password, confirms no account and sends no message;
//! * a call counts whatever it was ANSWERED, since what the cap bounds is the
//!   requests this API served for that user, exactly as the password-attempt
//!   counter beside it counts the attempts a user spent
//!   ([`super::password_attempts`]).
//!
//! The window is read against the CLOCK rather than swept, so the attempts an
//! hour has taken back are given back by the next call that looks
//! ([`HourlyAttempts::record`]), and the counter holds at most one cap's worth
//! of instants per operation.

use super::*;

/// How long one request counts against a user's cap for the operation it was
/// made on: the caps are published per user per HOUR, so a request stops
/// counting an hour after it was served.
pub const HOURLY_ATTEMPT_WINDOW: Duration = Duration::from_secs(60 * 60);

/// The sentence every capped request is refused with, under
/// `LimitExceededException`, which "is thrown when a user exceeds the limit for
/// a requested Amazon Web Services resource" (this service's model).
///
/// Entirely fixed text: it names neither the user, the operation, the cap nor
/// when the window lifts, so a client reads the class of the refusal off it and
/// learns nothing else about the account.
pub const ATTEMPT_LIMIT_EXCEEDED_MESSAGE: &str =
    "Attempt limit exceeded, please try after some time.";

/// One operation whose requests a user pool caps per user per hour.
///
/// The caps are Amazon Cognito's published per-user hourly quotas for the
/// self-service operations that act on ONE user's registration or credential,
/// which is the set of operations this emulator holds to a cap at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CappedOperation {
    /// `ChangePassword`, the signed-in user's own password change.
    ChangePassword,
    /// `ConfirmSignUp`, the confirmation of one registration.
    ConfirmSignUp,
    /// `ResendConfirmationCode`, a fresh code for one registration.
    ResendConfirmationCode,
}

impl CappedOperation {
    /// How many requests of this operation one user is served in
    /// [`HOURLY_ATTEMPT_WINDOW`].
    ///
    /// The confirmation of a registration is served three times as often as the
    /// two operations that act on a credential or send a message, as Amazon
    /// Cognito's published per-user hourly quotas state them.
    #[must_use]
    pub fn hourly_cap(self) -> u32 {
        match self {
            Self::ChangePassword | Self::ResendConfirmationCode => 5,
            Self::ConfirmSignUp => 15,
        }
    }
}

/// What one request of a capped operation for one user DID
/// ([`ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState::record_hourly_attempt`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HourlyAttempt {
    /// The user is under the cap for this operation, and this request counts
    /// against it: the call goes on and is answered on its own merits.
    Served,
    /// The user has already been served the cap for this operation inside the
    /// window, so this request is refused with
    /// [`ATTEMPT_LIMIT_EXCEEDED_MESSAGE`] and nothing of the user is read or
    /// written.
    Capped,
}

/// One user's capped requests: when each request this user was served of each
/// capped operation was made.
///
/// Held per operation, since each one carries its own cap
/// ([`CappedOperation::hourly_cap`]), and bounded by that cap: a request past
/// it is refused rather than recorded, so the instants of one operation never
/// outnumber its cap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HourlyAttempts {
    /// The instants of the requests still counting, oldest first, keyed by the
    /// operation they were made on and ordered so a read is stable.
    made: BTreeMap<CappedOperation, Vec<SystemTime>>,
}

impl HourlyAttempts {
    /// Judge one request of `operation` for this user as of `now`, and record it
    /// where the cap admits it.
    ///
    /// The window is applied FIRST, so the attempts an hour has taken back are
    /// given back here rather than by a sweep; an instant this clock cannot add
    /// the window to keeps counting, which refuses rather than serves.
    pub fn record(&mut self, operation: CappedOperation, now: SystemTime) -> HourlyAttempt {
        let made = self.made.entry(operation).or_default();
        made.retain(|at| {
            at.checked_add(HOURLY_ATTEMPT_WINDOW)
                .is_none_or(|lifts_at| lifts_at > now)
        });
        if u32::try_from(made.len()).unwrap_or(u32::MAX) >= operation.hourly_cap() {
            return HourlyAttempt::Capped;
        }
        made.push(now);
        HourlyAttempt::Served
    }
}

impl ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState {
    /// Judge one request of `operation` made for `username` in `user_pool_id` as
    /// of `now`, and record it where the cap admits it.
    ///
    /// Every capped operation asks this one question, so the window and the cap
    /// cannot differ between them, and each asks it of the user it RESOLVED —
    /// the cap belongs to that user, so a request naming a user this service
    /// does not hold counts against nobody and is answered as the unresolved
    /// user it is.
    pub fn record_hourly_attempt(
        &mut self,
        user_pool_id: &str,
        username: &str,
        operation: CappedOperation,
        now: SystemTime,
    ) -> HourlyAttempt {
        let Some(user) = self
            .pool_mut(user_pool_id)
            .and_then(|pool| pool.user_mut(username))
        else {
            return HourlyAttempt::Served;
        };
        user.hourly_attempts.record(operation, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a user is served its operation's cap of requests inside the window
    /// and refused the next one, each operation counts on its own, and the
    /// window lifting gives the requests back.
    #[test]
    fn the_requests_one_user_is_served_in_an_hour_are_bounded_per_operation() {
        // The rows are every capped operation, so the table spans the caps
        // rather than one of them.
        let rows = [
            ("the password change", CappedOperation::ChangePassword),
            ("the sign-up confirmation", CappedOperation::ConfirmSignUp),
            (
                "the confirmation-code resend",
                CappedOperation::ResendConfirmationCode,
            ),
        ];
        let started = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        for (case, operation) in rows {
            let cap = operation.hourly_cap();
            let mut attempts = HourlyAttempts::default();
            for request in 1..=cap {
                let judged = attempts.record(operation, started);
                assert_eq!(
                    judged,
                    HourlyAttempt::Served,
                    "case {case:?}: request {request} of {cap} is served, got {judged:?}"
                );
            }
            // One past the cap, and every further request inside the window, is
            // the cap.
            for request in [cap + 1, cap + 2] {
                let judged = attempts.record(operation, started);
                assert_eq!(
                    judged,
                    HourlyAttempt::Capped,
                    "case {case:?}: request {request} past the cap is refused, got {judged:?}"
                );
            }
            // Every OTHER operation still has its own cap intact, so the count
            // is per operation rather than per user.
            for (other_case, other) in rows {
                if other == operation {
                    continue;
                }
                let judged = attempts.record(other, started);
                assert_eq!(
                    judged,
                    HourlyAttempt::Served,
                    "case {case:?}: {other_case} is counted on its own, got {judged:?}"
                );
            }
            // The window lifting is what gives the requests back: one second
            // short of it the cap still holds, and at it the user is served
            // again.
            let lifts_at = started + HOURLY_ATTEMPT_WINDOW;
            let held = attempts.record(operation, lifts_at - Duration::from_secs(1));
            assert_eq!(
                held,
                HourlyAttempt::Capped,
                "case {case:?}: the cap holds until the window lifts, got {held:?}"
            );
            let lifted = attempts.record(operation, lifts_at);
            assert_eq!(
                lifted,
                HourlyAttempt::Served,
                "case {case:?}: the window lifting gives the requests back, got {lifted:?}"
            );
        }
    }
}
