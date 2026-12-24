// SPDX-License-Identifier: CC0-1.0

//! The caller's WELL-ARCHITECTED AGENT PREFERENCES, and what the one preference they
//! publish decides.
//!
//! `PutAgentPreferences` "creates or replaces the caller's Well-Architected Agent
//! preferences. Each supplied update sets the desired state of one preference. Preferences
//! not named in the request are left unchanged. Enabling or disabling is performed
//! synchronously" and `GetAgentPreferences` "returns the caller's complete set of
//! Well-Architected Agent preferences with their current states"
//! (`smithy_query(query="doc", shape="PutAgentPreferences,GetAgentPreferences")`), so one
//! map holds them: a `PreferenceKey` to the `PreferenceStatus` the last successful write
//! reached, and every key no write has named reports [`PREFERENCE_STATUS_DISABLED`].
//!
//! The vocabulary is asymmetric on purpose: a request asks for a `PreferenceState`
//! (`ENABLED` or `DISABLED`) and a read reports a `PreferenceStatus`, whose third member
//! `FAILED` "is never an accepted input; it reflects a stored failure (for example, an
//! onboarding-time auto-creation that failed) surfaced on a read"
//! (`smithy_query(query="shape", shape="PreferenceStatus")`). Nothing in this emulator
//! performs such an auto-creation, so no read reports `FAILED` and no entry carries the
//! `detail` that would accompany it.
//!
//! [`PreferenceKey`][key] publishes exactly one preference, `ORG_INTEGRATION`: the caller's
//! AWS Organizations integration, which is what the whole organizational surface of this
//! service is "for use with" (`smithy_query(query="doc",
//! shape="CreateAgentOrganizationalProfile")`). WHICH organization the caller belongs to is
//! not this service's fact — it belongs to AWS Organizations, which owns the record and is
//! its only writer — so this module keeps no copy of it and asks that service over the
//! in-process callback ([`caller_organization_id`]). A caller that belongs to an organization
//! and has not enabled the integration is not integrated with it, and therefore not entitled
//! to what it holds
//! ([`ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState::entitled_organization`]).
//!
//! [key]: crate::ops::types::PREFERENCE_KEY_VALUES

use super::*;

/// `PreferenceKey$ORG_INTEGRATION`: the caller's AWS Organizations integration — the one
/// preference the enum publishes (`smithy_query(query="shape", shape="PreferenceKey")`).
pub const ORG_INTEGRATION_PREFERENCE: &str = "ORG_INTEGRATION";

/// `PreferenceStatus$ENABLED` / `PreferenceState$ENABLED`: the state a caller asks a
/// preference to be in and the status a read reports it in once that write succeeded.
pub const PREFERENCE_STATUS_ENABLED: &str = "ENABLED";

/// `PreferenceStatus$DISABLED` / `PreferenceState$DISABLED`: the other state a request may
/// ask for, and the status every preference no write has named reports — "ENABLED and
/// DISABLED reflect the result of the most recent successful change"
/// (`smithy_query(query="shape", shape="PreferenceEntry", member="status")`), and a
/// preference nothing has changed is not on.
pub const PREFERENCE_STATUS_DISABLED: &str = "DISABLED";

/// The Region AWS Organizations' single global endpoint is addressed at.
///
/// Organizations is partition-global — it holds one organization per management account
/// whichever Region it is asked in — so this is this service's own constant rather than
/// anything read off a request.
const ORGANIZATIONS_HOME_REGION: &str = "us-east-1";

/// The AWS Organization the calling account belongs to, as
/// `CreateAgentOrganizationalProfileResponse$organizationId` reports one ("the identifier of
/// the Amazon Web Services Organization this profile belongs to"), or `None` when it belongs
/// to none — which is also what an emulator serving no Organizations control plane at all
/// answers, because then there is no organization the account could belong to.
///
/// A READ of ANOTHER service: the organization is AWS Organizations' own record ("the account
/// whose user is calling the CreateOrganization operation automatically becomes the
/// management account of the new organization"), so this service keeps no copy of it and asks
/// `DescribeOrganization`, which "retrieves information about the organization that the
/// user's account belongs to" and writes nothing. The hop is the in-process callback the
/// framework hands every handler, built through the one construction of that client this
/// workspace has ([`::service_common::organizations_client`]): no socket is opened, no name is
/// resolved, and no part of the caller's request is a destination. One owner and one read, so
/// an organization a client creates through Organizations is immediately the organization
/// this service answers for.
pub async fn caller_organization_id(
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> Option<String> {
    let organizations = ::service_common::organizations_client::organizations_client(
        ctx.callback(),
        ORGANIZATIONS_HOME_REGION,
    );
    let answer = organizations.describe_organization().send().await.ok()?;
    answer.organization?.id
}

/// `AccessDeniedException`'s own documented sentence (`smithy_query(query="shape",
/// shape="AccessDeniedException")`): what this service states when the caller is entitled to
/// no organization AT ALL, there being none to name — a standalone account, which no
/// organizational record of any kind belongs to.
pub const INSUFFICIENT_ACCESS_SENTENCE: &str =
    "User does not have sufficient access to perform this action.";

/// How this service states that the caller may not act on the organization it belongs to:
/// the modelled `AccessDeniedException` (HTTP 403), whose message names that organization and
/// nothing else — or, for an account that belongs to none, the sentence the shape itself
/// documents ([`INSUFFICIENT_ACCESS_SENTENCE`]).
///
/// The organization sentence carries no failure-class tag, unlike the refusals this service
/// words for a resource it could not resolve or a value it could not accept
/// ([`tagged_message`]): the recorded refusal of an unentitled caller states it bare, and its
/// only variable part is the organization id, which is read from the service that OWNS that
/// record rather than from the request.
pub fn not_authorized_for_organization(
    organization_id: Option<&str>,
) -> crate::ops::types::AccessDeniedException {
    crate::ops::types::AccessDeniedException {
        message: match organization_id {
            Some(organization_id) => {
                format!("Caller is not authorized for organization {organization_id}")
            }
            None => INSUFFICIENT_ACCESS_SENTENCE.to_string(),
        },
    }
}

impl ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState {
    /// The `PreferenceStatus` the preference `key` is in: what the last successful write
    /// asked for, or [`PREFERENCE_STATUS_DISABLED`] for a preference nothing has written.
    pub fn agent_preference_status(&self, key: &str) -> &str {
        self.agent_preferences
            .get(key)
            .map_or(PREFERENCE_STATUS_DISABLED, String::as_str)
    }

    /// Set the preference `key` to `state`, which "is performed synchronously, so a failure
    /// to reach the requested state is returned as a modeled exception rather than a FAILED
    /// status" (`PutAgentPreferences` doc): this emulator reaches every state a request may
    /// ask for, so the write IS the new status.
    pub fn set_agent_preference(&mut self, key: &str, state: &str) {
        self.agent_preferences
            .insert(key.to_string(), state.to_string());
    }

    /// The caller's COMPLETE set of preferences, one entry per `PreferenceKey` the model
    /// publishes and in the order it publishes them — a preference nothing has written
    /// included, because the read reports the caller's whole set rather than only what was
    /// written.
    ///
    /// `detail` is "present only when status is FAILED" (`PreferenceEntry$detail`), and no
    /// status this emulator records is `FAILED`, so no entry carries one.
    pub fn agent_preference_entries(&self) -> Vec<crate::ops::types::PreferenceEntry> {
        crate::ops::types::PREFERENCE_KEY_VALUES
            .iter()
            .map(|key| crate::ops::types::PreferenceEntry {
                key: (*key).to_string(),
                status: self.agent_preference_status(key).to_string(),
                detail: None,
            })
            .collect()
    }

    /// Whether the caller's AWS Organizations integration is on.
    pub fn org_integration_enabled(&self) -> bool {
        self.agent_preference_status(ORG_INTEGRATION_PREFERENCE) == PREFERENCE_STATUS_ENABLED
    }

    /// The organization the caller may act on, or the refusal that says it may not.
    ///
    /// `organization_id` is the organization AWS Organizations reports the calling account
    /// belongs to ([`caller_organization_id`]), which is where that fact lives; what is
    /// decided here is only whether the caller may act on it. The organizational surface of
    /// this service exists "for use with AWS Organizations integration"
    /// (`CreateAgentOrganizationalProfile` doc), and that integration is the one preference
    /// `PreferenceKey` publishes: a caller that has not enabled it is not integrated with its
    /// organization, so it is not entitled to anything that organization holds and the
    /// refusal says so ([`not_authorized_for_organization`]). Enabling it
    /// (`PutAgentPreferences`) is what makes the caller entitled, and disabling it takes the
    /// entitlement away again; an account that belongs to NO organization is entitled to none
    /// whatever its preferences say.
    ///
    /// Answered as a `Result` so the entitlement is decided in ONE place: an operation of
    /// that surface asks for it before it resolves anything, which is what keeps a refusal
    /// from disclosing whether a resource the caller may not see exists.
    pub fn entitled_organization(
        &self,
        organization_id: Option<&str>,
    ) -> Result<String, crate::ops::types::AccessDeniedException> {
        match organization_id {
            Some(organization_id) if self.org_integration_enabled() => {
                Ok(organization_id.to_string())
            }
            unentitled => Err(not_authorized_for_organization(unentitled)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The entitlement follows BOTH halves: the organization the owning service reports the
    /// account belongs to, and the integration this service holds the preference for. An
    /// account that belongs to none is entitled to none, and its refusal names no
    /// organization because there is none to name.
    #[test]
    fn entitlement_needs_an_organization_and_the_integration() {
        let mut store = ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState::default();
        let organization = "o-abcde12345";
        for (case, enabled, belongs_to, entitled) in [
            ("no organization, integration off", false, None, false),
            (
                "no organization, integration on",
                true,
                None::<&str>,
                false,
            ),
            (
                "an organization, integration off",
                false,
                Some(organization),
                false,
            ),
            (
                "an organization, integration on",
                true,
                Some(organization),
                true,
            ),
        ] {
            store.set_agent_preference(
                ORG_INTEGRATION_PREFERENCE,
                if enabled {
                    PREFERENCE_STATUS_ENABLED
                } else {
                    PREFERENCE_STATUS_DISABLED
                },
            );
            let decided = store.entitled_organization(belongs_to);
            assert_eq!(
                decided.is_ok(),
                entitled,
                "case {case:?}: expected entitled={entitled}, got {decided:?}"
            );
            match &decided {
                Ok(named) => assert_eq!(
                    Some(named.as_str()),
                    belongs_to,
                    "case {case:?}: the entitlement names the organization the account \
                     belongs to, got {decided:?}"
                ),
                Err(denied) => {
                    let expected = match belongs_to {
                        Some(organization) => {
                            format!("Caller is not authorized for organization {organization}")
                        }
                        None => INSUFFICIENT_ACCESS_SENTENCE.to_string(),
                    };
                    assert_eq!(
                        denied.message, expected,
                        "case {case:?}: expected the refusal {expected:?}, got {denied:?}"
                    );
                }
            }
        }
    }

    /// A preference nothing has written reports `DISABLED`, a write moves it, and the read
    /// reports the caller's whole published set whatever was written.
    #[test]
    fn a_preference_reports_what_was_last_written() {
        let mut store = ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState::default();
        for (case, written, expected) in [
            ("nothing written", None, PREFERENCE_STATUS_DISABLED),
            (
                "enabled",
                Some(PREFERENCE_STATUS_ENABLED),
                PREFERENCE_STATUS_ENABLED,
            ),
            (
                "disabled again",
                Some(PREFERENCE_STATUS_DISABLED),
                PREFERENCE_STATUS_DISABLED,
            ),
        ] {
            if let Some(written) = written {
                store.set_agent_preference(ORG_INTEGRATION_PREFERENCE, written);
            }
            assert_eq!(
                store.agent_preference_status(ORG_INTEGRATION_PREFERENCE),
                expected,
                "case {case:?}: expected the status {expected:?}, got {:?}",
                store.agent_preference_status(ORG_INTEGRATION_PREFERENCE)
            );
            let entries = store.agent_preference_entries();
            assert_eq!(
                entries.len(),
                crate::ops::types::PREFERENCE_KEY_VALUES.len(),
                "case {case:?}: the read reports one entry per published key, got {entries:?}"
            );
        }
    }
}
