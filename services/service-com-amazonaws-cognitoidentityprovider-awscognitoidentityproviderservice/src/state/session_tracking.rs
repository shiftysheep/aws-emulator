// SPDX-License-Identifier: CC0-1.0

//! The POOL-WIDE session configuration a user pool holds: whether the pool
//! tracks its users' token sessions, and how many of them one user may hold at
//! once.
//!
//! A pool holds ONE such configuration, replaced whole by the operation that
//! sets it and rendered by the operation that reports it, so both read the
//! values here rather than assembling them twice. A pool that nothing has
//! configured holds NO configuration and reports the documented defaults:
//! "If you have never called SetUserPoolSessionConfiguration for the user pool,
//! this operation returns the default values: UserSessionTracking as DISABLED
//! and a MaxPerUser value of 20" (`GetUserPoolSessionConfiguration` in this
//! service's model).

use super::*;

/// `UserSessionTrackingType`'s value for a pool that does NOT track its users'
/// sessions server-side: "Set this value to ENABLED to turn on server-side
/// session tracking, or DISABLED to turn it off"
/// (`SetUserPoolSessionConfiguration.UserSessionTracking` in this service's
/// model); one of the modelled
/// [`crate::ops::types::USER_SESSION_TRACKING_TYPE_VALUES`], and the one a pool
/// nothing has configured reports ([`DEFAULT_USER_SESSION_TRACKING`]).
pub const USER_SESSION_TRACKING_DISABLED: &str = "DISABLED";

/// The same type's value for a pool that DOES track them server-side: "Set this
/// value to ENABLED to turn on server-side session tracking"
/// (`SetUserPoolSessionConfiguration.UserSessionTracking` in this service's
/// model). The other modelled
/// [`crate::ops::types::USER_SESSION_TRACKING_TYPE_VALUES`] entry, the one a
/// pool has to hold for the session listings to serve a caller at all
/// ([`UserPool::tracks_user_sessions`]), and the one a request can only ask for
/// behind managed login
/// ([`UserPool::session_tracking_branding_refusal`]).
pub const USER_SESSION_TRACKING_ENABLED: &str = "ENABLED";

/// The `UserSessionTracking` a pool no `SetUserPoolSessionConfiguration` has
/// reached reports: that operation "returns the default values:
/// UserSessionTracking as DISABLED and a MaxPerUser value of 20"
/// (`GetUserPoolSessionConfiguration` in this service's model).
pub const DEFAULT_USER_SESSION_TRACKING: &str = USER_SESSION_TRACKING_DISABLED;

/// The `TokenSession.MaxPerUser` such a pool reports, from that same sentence —
/// also the documented default of the member itself ("The minimum value is 1 and
/// the maximum value is 100. The default is 20",
/// `UserPoolTokenSessionConfigType.MaxPerUser`).
pub const DEFAULT_MAX_SESSIONS_PER_USER: i32 = 20;

/// The feature a tier refusal names for the pool-wide and client-level session
/// surface: `SetUserPoolSessionConfiguration` is "The user pool must be in the
/// Essentials or Plus tier. Otherwise, this operation returns a
/// FeatureUnavailableInTierException" (this service's model), reported through
/// [`feature_unavailable_in_tier_message`] the way every other tier refusal of
/// this service is. The name is the one Amazon Cognito gives the capability a
/// plan has to include for it — the session-management feature, not the member
/// that switches it on — so a caller reading the refusal can map it onto the
/// feature it must upgrade for.
pub const SESSION_MANAGEMENT_FEATURE: &str = "Session Management";

/// The sentence a request to turn session tracking ON is refused with while a
/// domain of the pool still serves hosted UI (classic).
///
/// Server-side session tracking is part of the managed login stack, so the pool
/// has to be serving that stack before it can be switched on: a pool whose
/// domain is on [`HOSTED_UI_CLASSIC_BRANDING`] has to move to
/// [`MANAGED_LOGIN_BRANDING`] first. The whole sentence is the fixed text of
/// this refusal and the two version numbers in it are those branding versions
/// ("A value of `1` indicates hosted UI (classic) and a version of `2` indicates
/// managed login", `CreateUserPoolDomain.ManagedLoginVersion` in this service's
/// model), so they are read from the constants rather than written out.
#[must_use]
pub fn session_tracking_needs_managed_login_message() -> String {
    format!(
        "User session tracking cannot be enabled while a user pool domain uses Hosted UI classic \
         (ManagedLoginVersion {HOSTED_UI_CLASSIC_BRANDING}). Update the domain to use Managed \
         Login (ManagedLoginVersion {MANAGED_LOGIN_BRANDING})."
    )
}

/// The sentence `CreateUserPoolDomain` refuses a domain that would NOT serve
/// managed login with, while the pool it is asked for tracks its users' sessions
/// ([`UserPool::domain_branding_breaks_session_tracking`]).
///
/// The whole sentence is the fixed text of this refusal; the version in it is
/// the branding stack such a pool's domains have to serve ("a version of `2`
/// indicates managed login", `CreateUserPoolDomain.ManagedLoginVersion` in this
/// service's model), so it is read from [`MANAGED_LOGIN_BRANDING`] rather than
/// written out.
#[must_use]
pub fn domain_needs_managed_login_message() -> String {
    format!(
        "Domains for a user pool with user session tracking enabled must use managed login \
         (ManagedLoginVersion {MANAGED_LOGIN_BRANDING})."
    )
}

/// The sentence `UpdateUserPoolDomain` refuses a request that would move a domain
/// of a session-tracking pool off managed login with.
///
/// Fixed text in full, with no variable part: the refusal reports the transition
/// the pool's session tracking forbids and names neither the pool nor the domain
/// the request already carries.
pub const DOMAIN_CANNOT_LEAVE_MANAGED_LOGIN_MESSAGE: &str =
    "Cannot change a domain to the hosted UI (classic) while user session tracking is enabled \
     for the user pool.";

/// The pool-wide session configuration one `SetUserPoolSessionConfiguration`
/// stored, or the documented defaults for a pool none has reached.
///
/// It exists because the operation that sets this configuration and the one that
/// reports it model the same three members in two distinct generated output
/// structs, which would otherwise assemble the stored configuration twice —
/// exactly as [`MfaConfig`] does for the pool's MFA configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolSessionConfiguration {
    /// Whether the pool tracks its users' sessions, a
    /// `UserSessionTrackingType` value.
    pub user_session_tracking: String,
    /// "The maximum number of active token sessions that a user can have across
    /// the user pool" (`UserPoolTokenSessionConfigType.MaxPerUser`).
    pub max_sessions_per_user: i32,
}

impl Default for PoolSessionConfiguration {
    /// The configuration a pool nothing has configured reports: the values
    /// `GetUserPoolSessionConfiguration` documents for a pool
    /// `SetUserPoolSessionConfiguration` has never been called for.
    fn default() -> Self {
        Self {
            user_session_tracking: DEFAULT_USER_SESSION_TRACKING.to_string(),
            max_sessions_per_user: DEFAULT_MAX_SESSIONS_PER_USER,
        }
    }
}

impl PoolSessionConfiguration {
    /// The `TokenSession` member this configuration renders as.
    #[must_use]
    pub fn to_token_session(&self) -> UserPoolTokenSessionConfigType {
        UserPoolTokenSessionConfigType {
            max_per_user: self.max_sessions_per_user,
        }
    }
}

impl UserPool {
    /// The pool-wide session configuration this pool REPORTS: the one a call
    /// stored, or the documented defaults while none has.
    ///
    /// A pure read — the defaults are computed rather than written, so the first
    /// report of them does not become a stored configuration and a later
    /// `SetUserPoolSessionConfiguration` is still the first call to configure the
    /// pool.
    #[must_use]
    pub fn session_configuration(&self) -> PoolSessionConfiguration {
        self.session_configuration
            .clone()
            .unwrap_or_default()
    }

    /// The refusal a request that puts this pool's session tracking into
    /// `tracking` owes the BRANDING its hosted domains serve, or `None` when the
    /// request asks for a combination the pool can hold.
    ///
    /// Server-side session tracking is served by the managed login stack, so a
    /// pool can only track sessions while every domain it holds is on managed
    /// login ([`MANAGED_LOGIN_BRANDING`]); a domain still on hosted UI (classic)
    /// has to be moved there first
    /// ([`session_tracking_needs_managed_login_message`]). Turning tracking OFF
    /// asks for nothing of the branding, so it is served whatever the pool's
    /// domains serve.
    ///
    /// Asked of BOTH domain slots: `UserPoolType.Domain` and
    /// `UserPoolType.CustomDomain` are the same resource kind (this service's
    /// model), each carrying its own branding version, and sign-in served on
    /// either of them is the sign-in the sessions would be tracked for.
    #[must_use]
    pub fn session_tracking_branding_refusal(&self, tracking: &str) -> Option<String> {
        let classic = [self.domain.as_ref(), self.custom_domain.as_ref()]
            .into_iter()
            .flatten()
            .any(|stored| stored.managed_login_version != MANAGED_LOGIN_BRANDING);
        (tracking == USER_SESSION_TRACKING_ENABLED && classic)
            .then(session_tracking_needs_managed_login_message)
    }

    /// Whether a domain of this pool SERVING `version` is a configuration the
    /// pool cannot hold, because of the session tracking it is configured with.
    ///
    /// The same coupling [`Self::session_tracking_branding_refusal`] asks of the
    /// pool's stored domains when tracking is switched on, asked the other way
    /// round — of a branding version a domain of the pool is about to serve while
    /// tracking is already on. Server-side session tracking is part of the
    /// managed login stack, so a pool that tracks its users' sessions serves
    /// sign-in on managed login alone ([`MANAGED_LOGIN_BRANDING`]) and a domain
    /// left on hosted UI (classic) — by a create asking for that version, for a
    /// version the member names nothing for, or for none at all, or by an update
    /// moving the domain there — is one it cannot hold. A pool that tracks no
    /// sessions asks nothing of the branding, exactly as turning tracking off
    /// asks nothing of it.
    #[must_use]
    pub fn domain_branding_breaks_session_tracking(&self, version: i32) -> bool {
        version != MANAGED_LOGIN_BRANDING && self.tracks_user_sessions()
    }

    /// Replace this pool's session configuration with `configuration`.
    ///
    /// The operation that writes it "performs a full replacement of the
    /// pool-level session configuration; every request parameter is required"
    /// (`SetUserPoolSessionConfiguration` in this service's model), so the whole
    /// configuration is written at once and nothing of an earlier one survives.
    pub fn set_session_configuration(&mut self, configuration: PoolSessionConfiguration) {
        self.session_configuration = Some(configuration);
    }

    /// Whether this pool TRACKS its users' sessions server-side: "Set this value
    /// to ENABLED to turn on server-side session tracking, or DISABLED to turn it
    /// off" (`SetUserPoolSessionConfiguration.UserSessionTracking` in this
    /// service's model).
    ///
    /// The sessions of a pool's users are what that tracking holds, so it is what
    /// decides whether a session listing of this pool serves a caller at all
    /// ([`SESSION_TRACKING_NOT_ENABLED_MESSAGE`]); a pool nothing has configured
    /// tracks none ([`DEFAULT_USER_SESSION_TRACKING`]).
    #[must_use]
    pub fn tracks_user_sessions(&self) -> bool {
        self.session_configuration().user_session_tracking == USER_SESSION_TRACKING_ENABLED
    }
}
