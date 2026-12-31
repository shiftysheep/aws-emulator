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
//! ([`ComAmazonawsWellarchitectedWellarchitectedapiservicelambdaState::entitled_organization`]),
//! and the refusal it is given names the organization the call was judged against
//! ([`not_authorized_for_organization`]).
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

/// The characters an organization identifier's suffix is spelled in: AWS Organizations
/// publishes an organization id as `^o-[a-z0-9]{10,32}$` (`smithy_query(query="shape",
/// shape="OrganizationId")` of that service's model).
///
/// An organization id is its own namespace: it is NOT an account number, and a value that
/// spelled one behind the `o-` prefix would read to a client correlating the two as though the
/// organization were the account.
const ORGANIZATION_ID_ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// How many of those characters one carries: the shortest suffix `OrganizationId`'s pattern
/// admits, which is the width AWS Organizations hands an identifier out at.
const ORGANIZATION_ID_SUFFIX_LEN: usize = 10;

/// The organization this surface evaluates a caller against when AWS Organizations reports no
/// organization for the account.
///
/// "Organizational Profiles are scoped to an AWS Organization … The organization is inferred
/// from the caller's identity" (`smithy_query(query="doc",
/// shape="CreateAgentOrganizationalProfile")`), so the organizational surface always has an
/// organization it judges a caller against, and the only identity a request carries here is
/// the account it is served for ([`::engine::emulator_account_id`]).
///
/// That identity is rendered as an organization identifier in the form AWS publishes for one
/// ([`ORGANIZATION_ID_ALPHABET`]): the `o-` prefix and a suffix of
/// [`ORGANIZATION_ID_SUFFIX_LEN`] characters of that class, taken from the digest of the
/// account rather than from its digits, so the value reads as the organization identifier it
/// is and not as the account behind a prefix. It is a FUNCTION of that account, so the same
/// account is the same organization on every call and in every instance of this service.
/// Nothing is minted or stored: this is the identity the refusal names, never a record of AWS
/// Organizations'.
pub fn inferred_organization_id() -> String {
    use ::sha2::{Digest, Sha256};

    let digest = Sha256::digest(::engine::emulator_account_id().as_bytes());
    let suffix: String = digest
        .iter()
        .take(ORGANIZATION_ID_SUFFIX_LEN)
        .map(|byte| {
            let index = usize::from(*byte) % ORGANIZATION_ID_ALPHABET.len();
            char::from(ORGANIZATION_ID_ALPHABET[index])
        })
        .collect();
    format!("o-{suffix}")
}

/// How this service states that the caller may not act on the organization it belongs to:
/// the modelled `AccessDeniedException` (HTTP 403), whose message names that organization and
/// nothing else.
///
/// The organization named is the one AWS Organizations reports for the calling account
/// ([`caller_organization_id`]), and the one this surface infers from the caller's identity
/// ([`inferred_organization_id`]) where that service reports none: a caller refused by the
/// organizational surface is told WHICH organization the call was judged against either way,
/// which is what a refusal naming no organization at all cannot say.
///
/// The sentence carries no failure-class tag, unlike the refusals this service words for a
/// resource it could not resolve or a value it could not accept ([`tagged_message`]): the
/// recorded refusal of an unentitled caller states it bare, and its only variable part is the
/// organization id.
pub fn not_authorized_for_organization(
    organization_id: Option<&str>,
) -> crate::ops::types::AccessDeniedException {
    let organization_id = organization_id.map_or_else(inferred_organization_id, str::to_string);
    crate::ops::types::AccessDeniedException {
        message: format!("Caller is not authorized for organization {organization_id}"),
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
    /// refusal says so, naming the organization the caller was judged against
    /// ([`not_authorized_for_organization`]). Enabling it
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
    /// account that belongs to none is entitled to none, and its refusal names the
    /// organization this surface infers from the caller's identity, there being no record of
    /// one to read.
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
                    // Every refusal of the organizational surface names an organization: the
                    // one the account belongs to, or the one inferred from the caller's
                    // identity where it belongs to none. The inferred id is not spelled out
                    // here — its FORM is what the rule fixes, pinned by
                    // `an_inferred_organization_id_is_in_the_published_form` below — so this
                    // row states the sentence around whichever id the surface named.
                    let named = belongs_to.map_or_else(inferred_organization_id, str::to_string);
                    let expected = format!("Caller is not authorized for organization {named}");
                    assert_eq!(
                        denied.message, expected,
                        "case {case:?}: expected the refusal {expected:?}, got {denied:?}"
                    );
                }
            }
        }
    }

    /// The organization identifier this surface names where AWS Organizations holds no record
    /// to read is one in the form that service publishes for an organization — `o-` followed
    /// by ten characters of `[a-z0-9]`, the shortest suffix `OrganizationId`'s
    /// `^o-[a-z0-9]{10,32}$` admits — and a FUNCTION of the account it is inferred from, so
    /// two calls name one organization.
    ///
    /// The account number itself is not that identifier: an organization id and an account id
    /// are two namespaces, and a value that spelled the account's digits behind the prefix
    /// would read as the account rather than as the organization.
    #[test]
    fn an_inferred_organization_id_is_in_the_published_form() {
        let inferred = inferred_organization_id();
        let suffix = inferred.strip_prefix("o-").unwrap_or_else(|| {
            panic!("case \"the prefix\": an organization id starts with 'o-', got {inferred:?}")
        });
        assert_eq!(
            suffix.len(),
            ORGANIZATION_ID_SUFFIX_LEN,
            "case \"the width\": expected a suffix of {ORGANIZATION_ID_SUFFIX_LEN} characters, \
             got {inferred:?}"
        );
        assert!(
            suffix
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit()),
            "case \"the class\": an organization id's suffix is spelled in [a-z0-9], got \
             {inferred:?}"
        );
        assert_ne!(
            suffix,
            ::engine::emulator_account_id(),
            "case \"not the account\": an organization id is not the account number behind a \
             prefix, got {inferred:?}"
        );
        assert_eq!(
            inferred,
            inferred_organization_id(),
            "case \"stability\": one account is one inferred organization on every call"
        );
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
