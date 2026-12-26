// SPDX-License-Identifier: CC0-1.0

//! Whether the gateway's own execution role may RUN the guardrail check a policy's guardrails
//! block calls, and what a call whose policies cannot be evaluated without one is answered
//! with.
//!
//! # Why a permission decides this
//!
//! The built-in guardrail provider is not called with a credential provider of its own: "for
//! the built-in `BedrockGuardrails` provider, IAM. The policy engine calls Amazon Bedrock
//! Guardrails with Amazon Web Services credentials instead of a credential provider"
//! (`smithy_query query=doc shape=PolicyInformationProviderConfiguration
//! member=credentialProvider`). The credentials a gateway acts under are its own `roleArn`'s
//! ([`super::role_signed_call`]), so a check a statement of its policy engine calls is a call
//! that role makes — and whether a role may make a call is decided by the permissions in force
//! on it, exactly as every other call it makes is decided.
//!
//! # Fail closed
//!
//! An authorization that could not be taken is not an authorization
//! ([`super::policy_engine`]): where the policies deciding a call call a guardrail check the
//! role may not run, the decision cannot be reached, so the call is refused and the target is
//! never reached rather than served on an evaluation nothing performed.
//!
//! # Who answers it
//!
//! Not this module: the question "which of IAM's rules withholds this action from THIS ROLE"
//! is the one this crate already states once, for every call it makes as one of its resources'
//! roles ([`crate::service::authorization::role_withheld`]) — the role's own identity-based
//! documents and the boundary that caps them, read through the IAM service's own accessors and
//! decided by the tree's one shared evaluation. So a document `iam:PutRolePolicy` wrote
//! withholds the next call and deleting it lifts the refusal again, and this surface cannot
//! drift from the rest of the crate about what a role may do.
//!
//! What this module states is only what is asked of it: the ACTION a guardrail check is
//! performed under, the resource that call names, and the sentence a gateway that may not
//! perform it refuses with. Where nothing can be shown about the role — this emulator holds no
//! IAM record of it, it carries no permissions at all, or it carries an attachment whose
//! document this emulator does not hold — that reading withholds nothing, which is what a
//! gateway execution role provisioned out of band must be given.
//!
//! The decision is taken with no guard of this service's own store held, and it writes
//! nothing to the store it reads.

/// The action a gateway performs when its policy engine calls a check of the built-in
/// guardrail provider, in the namespace that provider's own service publishes its actions
/// under.
const INVOKE_GUARDRAIL_CHECKS: &str = "bedrock:InvokeGuardrailChecks";

/// The resource that call names: every resource, which is how IAM writes a call taken on no
/// particular resource of the account — a check is a call of the provider itself rather than of
/// anything this account holds, so what a grant for it names is the wildcard.
const EVERY_RESOURCE: &str = "*";

/// The message a call whose guardrail-gated policies the gateway may not evaluate is refused
/// with, under the JSON-RPC error code a denied tool call carries
/// ([`super::policy_engine::TOOL_EXECUTION_DENIED`]).
///
/// Fixed text: it carries nothing of the request, because what it reports is the gateway's own
/// standing permission to evaluate rather than anything about the call.
pub(super) const POLICY_EVALUATION_NOT_PERMITTED: &str =
    "Tool Execution Denied: Insufficient Permissions for Policy Evaluation";

/// Whether IAM ANSWERS that the role `role_arn` names may not invoke the checks of the
/// built-in guardrail provider.
///
/// `false` — refuse nothing — for every reading that is not such an answer (see the module
/// docs).
pub(super) fn checks_are_unauthorized<Eng: Send + Sync + 'static>(
    engine: &Eng,
    role_arn: &str,
) -> bool {
    crate::service::authorization::role_withheld(
        engine,
        role_arn,
        INVOKE_GUARDRAIL_CHECKS,
        EVERY_RESOURCE,
    )
    .is_some()
}
