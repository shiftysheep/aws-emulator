// SPDX-License-Identifier: CC0-1.0

//! The KMS grants a POLICY ENGINE encrypted under a customer managed key holds on that key,
//! and their retirement when the engine goes.
//!
//! A policy engine whose `encryptionKeyArn` names a key of the caller's has its policies
//! wrapped under a key THIS SERVICE does not own, and it cannot use that key on the strength
//! of its own say-so: the authorization has to be one AWS KMS itself holds. So a create that
//! names such a key TAKES its grants on it before the engine is written — one per holder of
//! the key for that engine ([`POLICY_ENGINE_GRANT_HOLDERS`]), each for the service
//! principal a key policy written for Bedrock AgentCore names
//! ([`super::customer_managed_key::AGENTCORE_SERVICE_PRINCIPAL`]), limited to the operations
//! wrapping the engine's policies needs ([`POLICY_ENGINE_GRANT_OPERATIONS`]) and confined to
//! the ONE engine it was taken for (`GrantConstraints$SourceArn`, beside the encryption
//! context that use carries) — and a key KMS will not let it take those grants on is a key the
//! engine cannot be encrypted under, so the create is REFUSED and no engine is written.
//! `kms:ListGrants` on the key is then the record of what authorization this service holds on
//! it, which is what a key's owner audits, and DELETING the engine RETIRES them again, because
//! an authorization outlives nothing it was taken for.
//!
//! The grants themselves are taken and retired by the ONE grant lifecycle of this crate
//! ([`super::memory_encryption_key::take`] and [`super::memory_encryption_key::retire`]),
//! which a memory's own grant goes through as well: the call, the constraints, the forward
//! access session it is made in and the reading of what KMS answered are the same for both, so
//! what lives here is only what a POLICY ENGINE's grants differ by — the resource they are
//! confined to, the encryption-context entry they carry, the principal they are issued to, the
//! operations they permit and how many there are — and the class this operation refuses in.

use super::customer_managed_key::{
    key_validation, AGENTCORE_SERVICE_PRINCIPAL, POLICY_ENGINE_ARN_CONTEXT_KEY,
};
use super::memory_encryption_key::{GrantFor, KeyGrantRefusal};
use super::KeyRefusal;

/// The member a policy engine names its customer managed key in, as a refusal of the value it
/// carried names it: the same member a memory names its own key in, so the one spelling of it
/// serves both ([`super::memory_encryption_key::ENCRYPTION_KEY_ARN_MEMBER`]).
pub use super::memory_encryption_key::ENCRYPTION_KEY_ARN_MEMBER;

/// The KMS operations one of a policy engine's grants permits, as the key's own grant list
/// reports them.
///
/// A holder of the key for a policy engine does the whole of envelope encryption over the
/// engine's policies — it draws a data key and wraps a policy under it (`GenerateDataKey`,
/// `Encrypt`), unwraps one to evaluate it (`Decrypt`) and reads the key itself to learn what it
/// may do with it (`DescribeKey`) — and nothing beyond that: no management operation is in it,
/// because a grant taken to encrypt one resource has no reason to carry one.
pub const POLICY_ENGINE_GRANT_OPERATIONS: [&str; 4] =
    ["Encrypt", "Decrypt", "GenerateDataKey", "DescribeKey"];

/// One grant a policy engine holds on the customer managed key its policies are wrapped under:
/// the key's own ARN and the `GrantId` KMS minted, which is what retiring it names — the same
/// record a memory keeps of its own grant ([`super::memory_encryption_key::MemoryKeyGrant`]).
pub use super::memory_encryption_key::MemoryKeyGrant as PolicyEngineKeyGrant;

/// What the two grants a policy engine holds on its key are taken FOR, in the order they are
/// taken: the engine's own policies, and the authorization decisions it evaluates them for.
///
/// AWS takes ONE grant per holder of the key — the engine's policy store, which writes the
/// policies the key wraps, and the evaluation path, which unwraps them for every decision it
/// takes — so `kms:ListGrants` on the key shows one grant per holder and a key's owner can
/// withdraw either without the other. Each is NAMED after the engine and the holder it was
/// taken for, so a retried create of the same engine asks for the two grants it already holds
/// rather than two more ([`super::memory_encryption_key::GrantFor::name`]), and the suffix is
/// inside `GrantName`'s own `^[a-zA-Z0-9:/_-]+$`
/// (`smithy_query(query="shape",shape="CreateGrantRequest",member="Name",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
const POLICY_ENGINE_GRANT_HOLDERS: [&str; 2] = ["policies", "evaluation"];

/// Take the grants the policy engine `policy_engine_arn` needs on the key `encryption_key_arn`
/// names, for the caller of `ctx`.
///
/// An empty list for an engine that names no key (the member is optional, and an engine created
/// without one is encrypted under a key AWS manages, which is no key of this account to take a
/// grant on) and for every answer that establishes nothing about the key. `Err` is KMS refusing
/// this service the authorization the engine needs, as the class this operation answers it in:
/// an authorization answer is the access denial carrying this service's head and KMS's own
/// sentence, and everything else KMS said about the key fails the member that named it.
///
/// `policy_engine_id` is the identity the grants are NAMED after, so a retried create of the
/// same engine asks for the grants it already holds rather than more
/// ([`POLICY_ENGINE_GRANT_HOLDERS`]).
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
    let mut held = Vec::new();
    for holder in POLICY_ENGINE_GRANT_HOLDERS {
        let name = format!("{policy_engine_id}-{holder}");
        let taken = super::memory_encryption_key::take(
            engine,
            ctx,
            request_region,
            encryption_key_arn,
            GrantFor {
                name: &name,
                resource_arn: policy_engine_arn,
                context_key: POLICY_ENGINE_ARN_CONTEXT_KEY,
                // The service principal a key policy written for this service names, which is
                // the grantee a client auditing the key's grants reads.
                grantee_service_principal: Some(AGENTCORE_SERVICE_PRINCIPAL),
                operations: &POLICY_ENGINE_GRANT_OPERATIONS,
            },
        )
        .await
        .map_err(|refusal| engine_refusal(&refusal))?;
        held.extend(taken);
    }
    Ok(held)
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
/// the ONE sentence this plane words a key no authority lets it use with
/// ([`super::key_refusal_wording::policy_engine_key_denial`]), so a key the caller may not let
/// this service take a grant on is refused exactly as a key that withholds the data-key draw is
/// — and the validation refusal of the member that named the key for everything else KMS said
/// about it, there being no class of this service's to word that in.
fn engine_refusal(refusal: &KeyGrantRefusal) -> KeyRefusal {
    if refusal.unauthorized() {
        return KeyRefusal::AccessDenied(super::key_refusal_wording::policy_engine_key_denial());
    }
    KeyRefusal::Validation(key_validation(
        ENCRYPTION_KEY_ARN_MEMBER,
        refusal.stated_message(),
    ))
}
