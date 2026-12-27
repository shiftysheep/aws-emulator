// SPDX-License-Identifier: CC0-1.0

//! WHO a resource ARN was issued to, for the families whose ARN this service MINTS.
//!
//! A resource ARN of such a family is not a name a caller chooses: this service mints it for
//! the account that created the resource, so the two halves that record the minting are what
//! answer the ownership question — the account field the ARN carries
//! ([`super::arn_names_another_account`], read ahead of every handler in `crate::service`),
//! and whether the resource id inside it is one this account's service ever ISSUED
//! ([`ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::issued_resource_id`]). An ARN
//! failing either names a resource of SOMEBODY ELSE, which is an authorization answer — the
//! modelled `AccessDeniedException` (403) in this service's own sentence for that class
//! ([`super::CROSS_ACCOUNT_RESOURCE_ARN`]) — and not a report about what this account holds.
//! The account field alone cannot say it, this endpoint presenting exactly one account, which
//! is why the id is read too.
//!
//! WHETHER an id was issued is read off the id itself: every id these families carry is
//! written by one minter ([`super::minted_id`]), whose leading half spells the store's mint
//! count at the moment it was issued, so an id carrying an ordinal this store never reached
//! names no resource of this account at any point in its life
//! ([`super::minted_id_ordinal`], the inverse of that half). Nothing is recorded per resource:
//! the mint counters the store already keeps are the whole record, so an id this account DID
//! issue stays readable after the resource itself is gone — which is what keeps the read of a
//! resource this account created and then DELETED on its family's own not-found rather than on
//! this refusal.
//!
//! The BARE spelling a member may admit beside the ARN is a different question and keeps a
//! different answer: a name or a bare id is resolved WITHIN this account, so one that resolves
//! to nothing is the resource being missing (or the identifier not being usable), which is
//! what the corpus records — the bare 12-character job id that names no job answers the
//! advanced prompt optimization job's own not-found sentence
//! ([`super::advanced_prompt_optimization_job_not_found_message`]), while the job's ARN naming
//! no job of this account is refused as another account's.
//!
//! WHICH operations read an ARN this way is recorded per operation, exactly as the other
//! identifier catalogs of this service are ([`super::SELF_READ_IDENTIFIER_SHAPES`]):
//! `simparity-wire-aws-v1` records `GetCustomModelDeployment`,
//! `GetAdvancedPromptOptimizationJob` and `ExportAutomatedReasoningPolicyVersion` each
//! answering 403 `AccessDeniedException` with that one sentence for a well-formed, in-region
//! ARN of their family that names no resource of this account. Every other operation
//! addressing one of these families keeps the answer the corpus records for IT — the filtered
//! listing of a dead policy ARN and the per-identifier report of a batch delete both answer
//! their family's own not-found — so the catalog is the set of call sites rather than a rule
//! over every member.

use super::*;

impl ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState {
    /// Whether `id` is a resource id this account's service could have ISSUED for
    /// `resource_type`: one of the form this store's mint writes, carrying a mint ordinal
    /// within the count of ids this store has minted for that family.
    ///
    /// `false` for a resource type whose ids this service does not read this way — those
    /// families keep the answer their own lookups give an ARN they cannot resolve — and for
    /// any value that is no minted id's form ([`super::minted_id_ordinal`]).
    #[must_use]
    pub fn issued_resource_id(&self, resource_type: &str, id: &str) -> bool {
        let minted = match resource_type {
            AUTOMATED_REASONING_POLICY_RESOURCE_TYPE => self.minted_automated_reasoning_policies,
            CUSTOM_MODEL_DEPLOYMENT_RESOURCE_TYPE => self.minted_custom_model_deployments,
            ADVANCED_PROMPT_OPTIMIZATION_JOB_RESOURCE_TYPE => {
                self.minted_advanced_prompt_optimization_jobs
            }
            _ => return false,
        };
        minted_id_ordinal(id).is_some_and(|ordinal| ordinal <= minted)
    }

    /// Whether `value`, submitted to a member that addresses a `resource_type` resource of the
    /// Region `region`, is an ARN that was issued to ANOTHER account.
    ///
    /// `false` for every value that is not an ARN of this service naming that resource type —
    /// a bare name or id is resolved within this account rather than attributed — and for an
    /// ARN naming another Region, which names no resource this endpoint serves at all and is
    /// answered as that by the family's own Region reading before this one is asked.
    ///
    /// `true` for an ARN of this endpoint's own Region whose account field is another account
    /// ([`super::arn_names_another_account`]) and for one carrying a resource id this
    /// account's service never issued ([`Self::issued_resource_id`]): neither is a name this
    /// account's service minted, so what it names belongs to somebody else.
    #[must_use]
    pub fn arn_was_issued_to_another_account(
        &self,
        value: &str,
        resource_type: &str,
        region: &str,
    ) -> bool {
        let Some(arn) = ::service_common::arn::parse_of(value, ARN_NAMESPACE) else {
            return false;
        };
        if arn.resource_type() != resource_type || arn.region != region {
            return false;
        }
        if arn.account != ::engine::emulator_account_id() {
            return true;
        }
        // The resource field is `<type>/<id>`, with the version suffix an addressable
        // revision carries after the id (`automated-reasoning-policy/<id>:<version>`): the
        // ID is what the mint issued, so the suffix — which selects a revision of that same
        // resource — is not part of it.
        let id = ::service_common::arn::resource_id_of_type(value, resource_type)
            .unwrap_or_default()
            .split(':')
            .next()
            .unwrap_or_default();
        !self.issued_resource_id(resource_type, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Region these rows address, so a value naming another one is placed elsewhere.
    const HOME: &str = "us-west-2";

    /// RULE: an ARN of a family whose ARNs this service mints is a name it issued to the
    /// account that owns the resource, so what decides whether it was issued to SOMEBODY ELSE
    /// is the account field it carries and whether the resource id inside it is one this
    /// endpoint's own mint ever issued — and nothing else about the value.
    #[test]
    fn an_arn_is_this_accounts_when_this_endpoint_issued_the_id_inside_it() {
        let mut store = ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::default();
        let issued = store.mint_automated_reasoning_policy_id(::std::time::SystemTime::now());
        let policy = |account: &str, region: &str, resource: &str| {
            format!("arn:aws:bedrock:{region}:{account}:automated-reasoning-policy/{resource}")
        };
        let own = ::engine::emulator_account_id();
        // (case, the value, whether it was issued to another account)
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "the ARN this endpoint minted",
                policy(own, HOME, &issued),
                false,
            ),
            (
                "that ARN carrying a version suffix",
                policy(own, HOME, &format!("{issued}:3")),
                false,
            ),
            (
                "an id of the minted form whose ordinal nothing reached",
                policy(own, HOME, "zzzzzzzzzzzz"),
                true,
            ),
            (
                "an id of no minted form at all",
                policy(own, HOME, "k3m9p2x7w4q8"),
                true,
            ),
            (
                "the issued id under another account",
                policy("999999999999", HOME, &issued),
                true,
            ),
            (
                "an unissued id under another account",
                policy("123456789012", HOME, "zzzzzzzzzzzz"),
                true,
            ),
            (
                // Another Region names no resource of this endpoint at all, which the
                // family's own Region reading answers before this question is asked.
                "an unissued id of another region",
                policy(own, "eu-west-1", "zzzzzzzzzzzz"),
                false,
            ),
            (
                // A bare id is resolved within this account rather than attributed.
                "the bare id itself",
                issued.clone(),
                false,
            ),
            (
                "an ARN of another resource family",
                format!("arn:aws:bedrock:{HOME}:{own}:evaluation-job/zzzzzzzzzzzz"),
                false,
            ),
            (
                "an ARN of another service",
                format!("arn:aws:iam::{own}:role/not-a-policy"),
                false,
            ),
        ];

        for (case, value, another_accounts) in rows {
            assert_eq!(
                store.arn_was_issued_to_another_account(
                    &value,
                    AUTOMATED_REASONING_POLICY_RESOURCE_TYPE,
                    HOME,
                ),
                another_accounts,
                "case {case:?}: expected another account's ARN to be {another_accounts}, got the \
                 other answer for {value:?}"
            );
        }
    }

    /// RULE, the reading itself: each family's own mint count is what an id of that family is
    /// read against, so an id one family issued is no id of another family that has issued
    /// fewer, and a family whose ids this service does not read this way issues none.
    #[test]
    fn an_id_is_read_against_its_own_familys_mint_count() {
        let mut store = ComAmazonawsBedrockAmazonbedrockcontrolplaneserviceState::default();
        let now = ::std::time::SystemTime::now();
        // Two policies and one deployment, so the two families' counts differ and the SECOND
        // policy's id is one only the policy family reaches.
        let _first = store.mint_automated_reasoning_policy_id(now);
        let second = store.mint_automated_reasoning_policy_id(now);
        let deployment = store.mint_custom_model_deployment_id(now);

        for (case, resource_type, id, issued) in [
            (
                "the policy family's second id",
                AUTOMATED_REASONING_POLICY_RESOURCE_TYPE,
                second.as_str(),
                true,
            ),
            (
                "that id read against the deployment family, which minted one",
                CUSTOM_MODEL_DEPLOYMENT_RESOURCE_TYPE,
                second.as_str(),
                false,
            ),
            (
                "the deployment family's own id",
                CUSTOM_MODEL_DEPLOYMENT_RESOURCE_TYPE,
                deployment.as_str(),
                true,
            ),
            (
                "a job id no job mint issued",
                ADVANCED_PROMPT_OPTIMIZATION_JOB_RESOURCE_TYPE,
                deployment.as_str(),
                false,
            ),
            (
                "a value of no minted id's form",
                AUTOMATED_REASONING_POLICY_RESOURCE_TYPE,
                "NOT-AN-ID",
                false,
            ),
            (
                "an id of a family whose ids this service does not read this way",
                "evaluation-job",
                second.as_str(),
                false,
            ),
        ] {
            assert_eq!(
                store.issued_resource_id(resource_type, id),
                issued,
                "case {case:?}: expected {id:?} under {resource_type:?} to be issued={issued}, \
                 got the other answer"
            );
        }
    }
}
