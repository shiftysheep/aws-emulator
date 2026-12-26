// SPDX-License-Identifier: CC0-1.0

//! The access control configuration ONE environment of an app carries: what
//! `EnableAccessControl` stores, what `UpdateAccessControl` changes, what
//! `DisableAccessControl` takes away, and what `GetAccessControl` and
//! `ListAccessControls` report.
//!
//! The configuration is addressed by the app AND the environment
//! (`smithy_query query="operation" operation="GetAccessControl"` ->
//! `GET /apps/{AppName}/environments/{EnvironmentName}/access-control`), so it hangs off
//! the environment it governs ([`super::Environment::access_control`]) and an environment
//! holds at most one. An environment holding none is one access control was never enabled
//! on, or one whose disable has completed, and every read of such an environment says so
//! ([`super::access_control_not_enabled_message`]) rather than reporting a configuration
//! that is not there.
//!
//! ## The status a read reports
//!
//! `AccessControlStatus` carries `ENABLING`, `UPDATING` and `DISABLING` beside the settled
//! `ENABLED` (`smithy_query shape=AccessControlStatus`), so each of the three writes is work
//! the service does AFTER the call returns rather than within it: the write reports the
//! transition it started and the configuration reports its settled state from
//! [`ACCESS_CONTROL_SETTLE_SPAN`] onwards. The instant it comes due is STORED and never
//! slept on, so a read performs no transition of its own and two reads at one instant agree.
//!
//! The `*_FAILED` values are the reasons a configuration would carry a `StatusReason`;
//! nothing here fails, so nothing reports one.

use std::time::{Duration, SystemTime};

use crate::service::types_local::AccessControlRule;

use super::identity_provider::{IdentityProvider, StoredIdentityProviderConfig};

/// `AccessControlStatus`'s value while a just-enabled configuration is being applied.
pub const ACCESS_CONTROL_STATUS_ENABLING: &str = "ENABLING";

/// `AccessControlStatus`'s value for a configuration that is in force.
pub const ACCESS_CONTROL_STATUS_ENABLED: &str = "ENABLED";

/// `AccessControlStatus`'s value while a written change is being applied.
pub const ACCESS_CONTROL_STATUS_UPDATING: &str = "UPDATING";

/// `AccessControlStatus`'s value while access control is being taken away, up to the
/// instant the environment stops having a configuration at all.
pub const ACCESS_CONTROL_STATUS_DISABLING: &str = "DISABLING";

/// `AccessControlStatus`'s value for a configuration whose disable has settled. Reported by
/// nothing: the environment then has no configuration at all ([`AccessControl::in_force`]),
/// so every read of it says access control is not enabled rather than reporting a
/// configuration in this state.
pub const ACCESS_CONTROL_STATUS_DISABLED: &str = "DISABLED";

/// `ProviderType`'s value for an app signed in through an OpenID Connect provider
/// (`smithy_query shape=ProviderType`, whose values are `OIDC` and `IAM_IDENTITY_CENTER`).
pub const PROVIDER_TYPE_OIDC: &str = "OIDC";

/// `ProviderType`'s value for an app signed in through an IAM Identity Center instance.
pub const PROVIDER_TYPE_IAM_IDENTITY_CENTER: &str = "IAM_IDENTITY_CENTER";

/// How long after the call that starts it an access-control transition takes to settle.
///
/// A CHOSEN span, not an AWS-documented one: long enough that a
/// caller reading the configuration straight after writing it still sees the transition it
/// started, short enough that a caller polling for the settled status is not kept waiting.
/// Stored as an instant and never slept on.
pub const ACCESS_CONTROL_SETTLE_SPAN: Duration = Duration::from_secs(3);

/// The transition the last write started, which is what decides the status a read reports
/// before the write has settled and what the configuration becomes once it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccessControlTransition {
    /// `EnableAccessControl` put the configuration in place.
    Enabling,
    /// `UpdateAccessControl` changed it.
    Updating,
    /// `DisableAccessControl` is taking it away, after which the environment holds none.
    Disabling,
}

impl AccessControlTransition {
    /// The status a configuration reports while this transition is still under way.
    fn in_progress_status(self) -> &'static str {
        match self {
            Self::Enabling => ACCESS_CONTROL_STATUS_ENABLING,
            Self::Updating => ACCESS_CONTROL_STATUS_UPDATING,
            Self::Disabling => ACCESS_CONTROL_STATUS_DISABLING,
        }
    }

    /// The status a configuration reports once this transition has settled.
    fn settled_status(self) -> &'static str {
        match self {
            Self::Enabling | Self::Updating => ACCESS_CONTROL_STATUS_ENABLED,
            Self::Disabling => ACCESS_CONTROL_STATUS_DISABLED,
        }
    }
}

/// One environment's access control configuration, as the operations that read it report
/// it.
///
/// `Scope` and `Rule` are stored exactly as the request that last stated them stated them,
/// and are reported only where one was stated: both members are optional in the write and
/// in the read (`smithy_query shape=EnableAccessControlRequest,GetAccessControlResponse`),
/// so an environment enabled without them has none to report and this service invents
/// neither.
#[derive(Debug, Clone)]
pub struct AccessControl {
    /// "The scope that the access control configuration applies to", absent while no
    /// request has stated one.
    pub scope: Option<String>,
    /// "The rule that determines which users are granted access", absent while no request
    /// has stated one.
    pub rule: Option<AccessControlRule>,
    /// The `ClientToken` of the write that last stored this configuration, when that write
    /// carried one: a repeat of the same token is a RETRY of that one request, not a second
    /// request, so it leaves the configuration exactly as it is.
    pub client_token: Option<String>,
    /// When access control was enabled for the environment. An update changes the one
    /// configuration rather than making a new one, so it keeps this instant.
    pub enabled_at: SystemTime,
    /// When the configuration was last written.
    pub updated_at: SystemTime,
    /// The transition the last write started.
    pub transition: AccessControlTransition,
    /// The instant that transition settles at ([`ACCESS_CONTROL_SETTLE_SPAN`]).
    pub settled_at: SystemTime,
}

impl AccessControl {
    /// The configuration `EnableAccessControl` puts in place at `now`.
    pub fn enabled(
        scope: Option<String>,
        rule: Option<AccessControlRule>,
        client_token: Option<String>,
        now: SystemTime,
    ) -> Self {
        Self {
            scope,
            rule,
            client_token,
            enabled_at: now,
            updated_at: now,
            transition: AccessControlTransition::Enabling,
            settled_at: now + ACCESS_CONTROL_SETTLE_SPAN,
        }
    }

    /// The status a read reports at `now`: the transition the CLOCK owes — the one the last
    /// write started until [`Self::settled_at`], and the state it settles into from then on
    /// — never a transition a read performs.
    pub fn reported_status(&self, now: SystemTime) -> String {
        if now < self.settled_at {
            self.transition.in_progress_status()
        } else {
            self.transition.settled_status()
        }
        .to_string()
    }

    /// Whether the environment still has this configuration at `now`: a settled disable has
    /// taken it away, so every read and every write addresses it only while this holds.
    pub fn in_force(&self, now: SystemTime) -> bool {
        self.transition != AccessControlTransition::Disabling || now < self.settled_at
    }

    /// Apply `UpdateAccessControl` at `now`: a member the request states replaces the one
    /// stored, and a member it leaves out keeps the stored value — the configuration is
    /// addressed as one resource and the request states a change to it, so an unstated
    /// member states no change.
    pub fn update(
        &mut self,
        scope: Option<String>,
        rule: Option<AccessControlRule>,
        client_token: Option<String>,
        now: SystemTime,
    ) {
        if scope.is_some() {
            self.scope = scope;
        }
        if rule.is_some() {
            self.rule = rule;
        }
        self.client_token = client_token;
        self.updated_at = now;
        self.transition = AccessControlTransition::Updating;
        self.settled_at = now + ACCESS_CONTROL_SETTLE_SPAN;
    }

    /// Apply `DisableAccessControl` at `now`: the configuration reports `DISABLING` until
    /// the span taking it away has passed, and the environment holds none from then on.
    pub fn disable(&mut self, now: SystemTime) {
        self.updated_at = now;
        self.transition = AccessControlTransition::Disabling;
        self.settled_at = now + ACCESS_CONTROL_SETTLE_SPAN;
    }
}

/// The `ProviderType` a read of an access control configuration reports: "The type of
/// identity provider" — the provider the APP signs its users in with, which is the one an
/// admitted user authenticates at, so it is read from the app's identity provider
/// configuration rather than stored a second time beside it.
///
/// `None` for an app that holds no such configuration, which the member being optional is
/// what allows: there is then no provider whose type could be reported.
pub fn reported_provider_type(identity_provider: Option<&IdentityProvider>) -> Option<String> {
    identity_provider.map(|provider| {
        match &provider.config {
            StoredIdentityProviderConfig::Oidc(_) => PROVIDER_TYPE_OIDC,
            StoredIdentityProviderConfig::IamIdentityCenter(_) => PROVIDER_TYPE_IAM_IDENTITY_CENTER,
        }
        .to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instant every case below starts from.
    fn start() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
    }

    /// One write, and the two statuses the configuration reports on either side of the
    /// instant that write settles at.
    struct StatusRow {
        case: &'static str,
        /// The write the row makes, after the configuration has been enabled.
        write: fn(&mut AccessControl, SystemTime),
        /// The status reported while the write is still being applied.
        in_progress: &'static str,
        /// The status reported once it has settled.
        settled: &'static str,
        /// Whether the environment still has the configuration once it has settled.
        still_held: bool,
    }

    /// RULE: the status a read reports is the transition the clock owes — the write's own
    /// transition until the span settling it has passed, and the settled state from then on
    /// — and a settled disable leaves the environment with no configuration to report.
    ///
    /// The rows differ along what the rule generalises over: which write started the
    /// transition, and which side of the settling instant the read is on.
    #[test]
    fn a_reported_status_is_the_transition_the_clock_owes() {
        let now = start();
        let rows = [
            StatusRow {
                case: "a fresh enable",
                write: |_control, _now| {},
                in_progress: ACCESS_CONTROL_STATUS_ENABLING,
                settled: ACCESS_CONTROL_STATUS_ENABLED,
                still_held: true,
            },
            StatusRow {
                case: "an update",
                write: |control, now| control.update(None, None, None, now),
                in_progress: ACCESS_CONTROL_STATUS_UPDATING,
                settled: ACCESS_CONTROL_STATUS_ENABLED,
                still_held: true,
            },
            StatusRow {
                case: "a disable",
                write: |control, now| control.disable(now),
                in_progress: ACCESS_CONTROL_STATUS_DISABLING,
                settled: ACCESS_CONTROL_STATUS_DISABLED,
                still_held: false,
            },
        ];

        for row in rows {
            let case = row.case;
            let in_progress = row.in_progress;
            let settled = row.settled;
            let mut control = AccessControl::enabled(None, None, None, now);
            (row.write)(&mut control, now);

            let reported = control.reported_status(now);
            assert_eq!(
                reported, in_progress,
                "case {case:?}: expected {in_progress} at the instant of the write, got \
                 {reported:?}"
            );
            // Still in progress one instant before the span is up.
            let nearly = now + ACCESS_CONTROL_SETTLE_SPAN - Duration::from_millis(1);
            let reported = control.reported_status(nearly);
            assert_eq!(
                reported, in_progress,
                "case {case:?}: expected {in_progress} until the span is up, got {reported:?}"
            );
            assert!(
                control.in_force(nearly),
                "case {case:?}: the configuration must still be addressable while the \
                 transition is under way"
            );

            let settled_at = now + ACCESS_CONTROL_SETTLE_SPAN;
            let reported = control.reported_status(settled_at);
            assert_eq!(
                reported, settled,
                "case {case:?}: expected {settled} once the span is up, got {reported:?}"
            );
            assert_eq!(
                control.in_force(settled_at),
                row.still_held,
                "case {case:?}: expected in_force={} once the span is up, got {}",
                row.still_held,
                control.in_force(settled_at)
            );
        }
    }

    /// One update, and what the configuration carries afterwards.
    struct UpdateRow {
        case: &'static str,
        /// The `Scope` the update states, if any.
        stated_scope: Option<&'static str>,
        /// Whether the update states a `Rule`.
        states_rule: bool,
        /// The scope the configuration carries afterwards.
        expected_scope: Option<&'static str>,
    }

    /// RULE: an update replaces the members the request states and keeps the ones it leaves
    /// out, and it keeps the instant access control was enabled at.
    #[test]
    fn an_update_replaces_only_the_members_it_states() {
        let enabled_at = start();
        let updated_at = enabled_at + Duration::from_secs(60);
        let rows = [
            UpdateRow {
                case: "neither member stated",
                stated_scope: None,
                states_rule: false,
                expected_scope: Some("ALL_DEPLOYMENTS"),
            },
            UpdateRow {
                case: "only the scope stated",
                stated_scope: Some("NON_ACTIVE_DEPLOYMENTS"),
                states_rule: false,
                expected_scope: Some("NON_ACTIVE_DEPLOYMENTS"),
            },
            UpdateRow {
                case: "only the rule stated",
                stated_scope: None,
                states_rule: true,
                expected_scope: Some("ALL_DEPLOYMENTS"),
            },
            UpdateRow {
                case: "both stated",
                stated_scope: Some("NON_ACTIVE_DEPLOYMENTS"),
                states_rule: true,
                expected_scope: Some("NON_ACTIVE_DEPLOYMENTS"),
            },
        ];

        for row in rows {
            let case = row.case;
            let expected_scope = row.expected_scope;
            let mut control = AccessControl::enabled(
                Some("ALL_DEPLOYMENTS".to_string()),
                Some(AccessControlRule::AnyAuthenticatedUser(
                    crate::service::types_local::UnitStructure,
                )),
                Some("the-enable".to_string()),
                enabled_at,
            );
            let rule = row.states_rule.then(|| {
                AccessControlRule::UserClaims(vec![
                    crate::service::types_local::AccessRuleCondition {
                        key: "email".to_string(),
                        operator: Some("ENDS_WITH".to_string()),
                        value: "@example.test".to_string(),
                    },
                ])
            });
            control.update(
                row.stated_scope.map(str::to_string),
                rule,
                Some("the-update".to_string()),
                updated_at,
            );

            assert_eq!(
                control.scope.as_deref(),
                expected_scope,
                "case {case:?}: expected scope {expected_scope:?}, got {:?}",
                control.scope
            );
            // A rule stated by the update or kept from the enable: either way the
            // configuration carries one, and an update never takes one away.
            assert!(
                control.rule.is_some(),
                "case {case:?}: expected the configuration to still carry a rule, got {:?}",
                control.rule
            );
            assert_eq!(
                control.enabled_at, enabled_at,
                "case {case:?}: an update must keep the instant access control was enabled"
            );
            assert_eq!(
                control.updated_at, updated_at,
                "case {case:?}: an update must record when it was written"
            );
        }
    }
}
