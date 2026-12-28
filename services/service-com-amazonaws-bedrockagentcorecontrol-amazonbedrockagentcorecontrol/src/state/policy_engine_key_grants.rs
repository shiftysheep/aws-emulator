// SPDX-License-Identifier: CC0-1.0

//! The KMS grant a POLICY ENGINE encrypted under a customer managed key holds on that key,
//! and its retirement when the engine goes.
//!
//! A policy engine whose `encryptionKeyArn` names a key of the caller's has its policies
//! wrapped under a key THIS SERVICE does not own, and it cannot use that key on the strength
//! of its own say-so: the authorization has to be one AWS KMS itself holds. So a create that
//! names such a key TAKES a grant on it before the engine is written — for the service
//! principal a key policy written for Bedrock AgentCore names
//! ([`super::customer_managed_key::AGENTCORE_SERVICE_PRINCIPAL`]), limited to the data-key
//! operations wrapping the engine's policies needs and confined to the ONE engine it was taken
//! for (`GrantConstraints$SourceArn`, beside the encryption context that use carries) — and a
//! key KMS will not let it take that grant on is a key the engine cannot be encrypted under,
//! so the create is REFUSED and no engine is written. `kms:ListGrants` on the key is then the
//! record of what authorization this service holds on it, which is what a key's owner audits,
//! and DELETING the engine RETIRES the grant again, because an authorization outlives nothing
//! it was taken for.
//!
//! The grant itself is taken and retired by the ONE grant lifecycle of this crate
//! ([`super::memory_encryption_key::take`] and [`super::memory_encryption_key::retire`]),
//! which a memory's own grant goes through as well: the call, the constraints, the forward
//! access session it is made in and the reading of what KMS answered are the same for both, so
//! what lives here is only what a POLICY ENGINE's grant differs by — the resource it is
//! confined to, the encryption-context entry it carries and the principal it is issued to —
//! and the class this operation refuses in.

use super::customer_managed_key::{
    key_use_denied_message, key_validation, AGENTCORE_SERVICE_PRINCIPAL,
    POLICY_ENGINE_ARN_CONTEXT_KEY,
};
use super::memory_encryption_key::{GrantFor, KeyGrantRefusal};
use super::KeyRefusal;

use crate::ops::types::AccessDeniedException;

/// The member a policy engine names its customer managed key in, as a refusal of the value it
/// carried names it: the same member a memory names its own key in, so the one spelling of it
/// serves both ([`super::memory_encryption_key::ENCRYPTION_KEY_ARN_MEMBER`]).
pub use super::memory_encryption_key::ENCRYPTION_KEY_ARN_MEMBER;

/// The KMS operations one of these grants permits, as the key's own grant list reports them:
/// the two the memory gate of this crate takes for the same reason
/// ([`super::memory_encryption_key::GRANT_OPERATIONS`]) — exactly what wrapping a resource's
/// material under the key needs and no more, which is envelope encryption and is the whole of
/// a grant "that allows Amazon Web Services principals to use KMS keys in cryptographic
/// operations". No management operation is in it: a grant taken to encrypt one resource has no
/// reason to carry one.
pub use super::memory_encryption_key::GRANT_OPERATIONS as POLICY_ENGINE_GRANT_OPERATIONS;

/// One grant a policy engine holds on the customer managed key its policies are wrapped under:
/// the key's own ARN and the `GrantId` KMS minted, which is what retiring it names — the same
/// record a memory keeps of its own grant ([`super::memory_encryption_key::MemoryKeyGrant`]).
pub use super::memory_encryption_key::MemoryKeyGrant as PolicyEngineKeyGrant;

/// Take the grant the policy engine `policy_engine_arn` needs on the key `encryption_key_arn`
/// names, for the caller of `ctx`.
///
/// An empty list for an engine that names no key (the member is optional, and an engine created
/// without one is encrypted under a key AWS manages, which is no key of this account to take a
/// grant on) and for every answer that establishes nothing about the key. `Err` is KMS refusing
/// this service the authorization the engine needs, as the class this operation answers it in:
/// an authorization answer is the access denial carrying this service's head and KMS's own
/// sentence, and everything else KMS said about the key fails the member that named it.
///
/// `policy_engine_id` is the identity the grant is NAMED after, so a retried create of the same
/// engine asks for the grant it already holds rather than a second one.
///
/// Call it with NO store of this service held: it awaits.
pub async fn take_policy_engine_key_grant<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    encryption_key_arn: Option<&str>,
    policy_engine_id: &str,
    policy_engine_arn: &str,
) -> Result<Vec<PolicyEngineKeyGrant>, KeyRefusal> {
    super::memory_encryption_key::take(
        engine,
        ctx,
        request_region,
        encryption_key_arn,
        GrantFor {
            name: policy_engine_id,
            resource_arn: policy_engine_arn,
            context_key: POLICY_ENGINE_ARN_CONTEXT_KEY,
            // The service principal a key policy written for this service names, which is the
            // grantee a client auditing the key's grants reads.
            grantee_service_principal: Some(AGENTCORE_SERVICE_PRINCIPAL),
        },
    )
    .await
    .map_err(|refusal| engine_refusal(encryption_key_arn.unwrap_or_default(), &refusal))
}

/// Retire every grant `grants` holds, through the same lifecycle that took them.
///
/// Best effort and reported nowhere: the engine they were taken for no longer uses the key
/// either way, and a grant KMS no longer holds — one a key's owner revoked, one on a key whose
/// deletion is scheduled — is already retired as far as this service is concerned.
///
/// Call it with NO store of this service held: it awaits.
pub async fn retire_policy_engine_key_grants(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    grants: &[PolicyEngineKeyGrant],
) {
    super::memory_encryption_key::retire(ctx, request_region, grants).await;
}

/// What a create refused on `refusal` answers: the access denial for an authorization answer —
/// this service's own head naming the key, with KMS's sentence after it, exactly as the gate
/// words a use no authority reaches ([`key_use_denied_message`]) — and the validation refusal
/// of the member that named the key for everything else KMS said about it, there being no class
/// of this service's to word that in.
fn engine_refusal(key_arn: &str, refusal: &KeyGrantRefusal) -> KeyRefusal {
    if refusal.unauthorized() {
        return KeyRefusal::AccessDenied(AccessDeniedException {
            message: Some(key_use_denied_message(key_arn, Some(&refusal.stated))),
        });
    }
    KeyRefusal::Validation(key_validation(
        ENCRYPTION_KEY_ARN_MEMBER,
        refusal.stated_message(),
    ))
}
