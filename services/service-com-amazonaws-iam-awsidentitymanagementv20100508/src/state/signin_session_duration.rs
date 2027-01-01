// SPDX-License-Identifier: CC0-1.0

//! The sign-in session duration a role and a login profile each carry.
//!
//! Two records hold the setting — a role (`Role$MaxSigninSessionDuration`) and a user's
//! login profile (`LoginProfile$MaxSigninSessionDuration`) — and the update of either takes
//! it as a value and a flag that clears it, read through the rule every clearable setting of
//! this service shares ([`super::clearable_setting`]). What belongs to THIS setting rather
//! than to that shape is here: the names its two members carry in a refusal, and the
//! sentence a role whose service owns the setting is refused with.

#[allow(unused_imports)]
use super::*;

/// The member a request names a sign-in session duration in, as a refusal about the pair
/// names it: the name the model gives it, which is the name the request spells on the wire.
pub const MAX_SIGNIN_SESSION_DURATION_MEMBER: &str = "MaxSigninSessionDuration";

/// The sign-in session duration, in seconds, that applies to a RECORD no call has set one on.
///
/// "If this setting is not set, the existing session duration behavior applies"
/// (`Role$MaxSigninSessionDuration`, and `LoginProfile$MaxSigninSessionDuration` words the
/// same default "if no value is configured"): the behaviour a record has without a setting of
/// its own is the one-hour session every role is given by default — "if you do not specify a
/// value for this setting, the default value of one hour is applied"
/// (`CreateRole$MaxSessionDuration`) — and one hour is also where
/// `maxSigninSessionDurationType`'s range (3600..7776000) starts, so it is the shortest
/// duration the member can even carry.
pub const DEFAULT_MAX_SIGNIN_SESSION_DURATION_SECONDS: i32 = 3_600;

/// The `MaxSigninSessionDuration` a READ of a record carrying that member reports: the
/// duration a call set on it, and [`DEFAULT_MAX_SIGNIN_SESSION_DURATION_SECONDS`] for a record
/// no call has set one on.
///
/// The member reports the duration that APPLIES to the record — a role
/// (`Role$MaxSigninSessionDuration`) or a user's login profile
/// (`LoginProfile$MaxSigninSessionDuration`) — so a read of either answers it. Leaving it out
/// for a record carrying no setting of its own would make it a three-valued answer a caller
/// cannot read — these seconds, none set, or not served — since a client reading how long a
/// sign-in session may last cannot tell a record with no setting from one whose setting was
/// withheld; what applies to the first is the default, which is what it is told.
///
/// What the account HOLDS is still the setting itself ([`SettingUpdate`] writes it, and a
/// reset clears it), so a record whose setting is cleared reads back at the default rather
/// than keeping the last value a call gave it.
#[must_use]
pub fn reported_max_signin_session_duration(held: Option<i32>) -> Option<i32> {
    Some(held.unwrap_or(DEFAULT_MAX_SIGNIN_SESSION_DURATION_SECONDS))
}

/// The sign-in session duration, in seconds, that applies to a LOGIN PROFILE no call has
/// configured one on: twelve hours.
///
/// "If no value is configured, the existing sign-in session behavior applies"
/// (`LoginProfile$MaxSigninSessionDuration`), and the behaviour an IAM user signing in to the
/// console with its password already has is the twelve-hour console session AWS gives one — the
/// span an Amazon Web Services Sign-In session of a login profile runs for without a setting of
/// its own, as against the one-hour session a ROLE has
/// ([`DEFAULT_MAX_SIGNIN_SESSION_DURATION_SECONDS`]). It is inside
/// `maxSigninSessionDurationType`'s published range (3600..7776000), so it is a duration the
/// member can carry.
pub const DEFAULT_LOGIN_PROFILE_SIGNIN_SESSION_DURATION_SECONDS: i32 = 43_200;

/// The `MaxSigninSessionDuration` a READ of a login profile reports: the duration a call
/// configured on it, and [`DEFAULT_LOGIN_PROFILE_SIGNIN_SESSION_DURATION_SECONDS`] for a
/// profile no call has configured one on.
///
/// The same rule as [`reported_max_signin_session_duration`] — the member reports the duration
/// that APPLIES to the record, so every read of one carries it — over the default that applies
/// to a console password rather than to a role.
#[must_use]
pub fn reported_login_profile_signin_session_duration(held: Option<i32>) -> Option<i32> {
    Some(held.unwrap_or(DEFAULT_LOGIN_PROFILE_SIGNIN_SESSION_DURATION_SECONDS))
}

/// The member a request asks for the reset of that duration in, named the same way.
pub const RESET_MAX_SIGNIN_SESSION_DURATION_MEMBER: &str = "ResetMaxSigninSessionDuration";

/// How a request's `MaxSigninSessionDuration` and `ResetMaxSigninSessionDuration` read
/// together, or the refusal when they contradict each other.
///
/// The shared reading of a clearable setting ([`setting_update`]), bound to this setting's
/// two member names so the two updates that take it cannot name them differently in a
/// refusal.
///
/// Args:
///     max_signin_session_duration: the request's `MaxSigninSessionDuration`.
///     reset: the request's `ResetMaxSigninSessionDuration`.
///
/// Returns:
///     What the update does to the held duration, or the message refusing a request that
///     asks for both.
pub fn signin_session_duration_update(
    max_signin_session_duration: Option<i32>,
    reset: Option<bool>,
) -> Result<SettingUpdate<i32>, String> {
    setting_update(
        max_signin_session_duration,
        reset,
        MAX_SIGNIN_SESSION_DURATION_MEMBER,
        RESET_MAX_SIGNIN_SESSION_DURATION_MEMBER,
    )
}

/// The sentence IAM refuses a change to a SERVICE-LINKED role's sign-in session duration
/// with — "you cannot set this value on a service-linked role"
/// (`UpdateRole$MaxSigninSessionDuration`), and you cannot reset it on one either
/// (`UpdateRole$ResetMaxSigninSessionDuration`), because "only the service that depends on
/// the service-linked role can modify or delete the role on your behalf"
/// (`UnmodifiableEntityException`).
///
/// The same sentence form this service refuses a change to that role's other duration with
/// ([`super::service_linked_role_session_duration_message`]), naming THIS setting: the two
/// durations are independent of each other, so a refusal says which one was asked for. Its
/// only variable part is the role as the request spelled it.
pub fn service_linked_role_signin_session_duration_message(role_name: &str) -> String {
    format!(
        "{role_name} is an AWS service linked role, max signin session duration cannot be changed."
    )
}
