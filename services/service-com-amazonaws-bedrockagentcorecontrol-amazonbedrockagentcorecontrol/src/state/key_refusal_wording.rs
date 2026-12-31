// SPDX-License-Identifier: CC0-1.0

//! How each resource family of this control plane WORDS a refusal of the customer managed key
//! a request named.
//!
//! One gate answers what the key is and who may use it
//! ([`super::customer_managed_key::key_fault`]), and it answers FACTS: the key is not there, no
//! data key can be drawn from it, it is in a state that admits no cryptographic use, or no
//! authority in force reaches it. The class a caller is answered in and the sentence it reads
//! are not that gate's to decide — they are the OPERATION's, and the families of this control
//! plane do not agree:
//!
//! * the GATEWAY relays the key service's own reason for a key the key service itself would not
//!   perform the operation with, as the access denial, so an operator holding several keys reads
//!   which key was refused and why ([`gateway_key_refusal`]);
//! * the POLICY plane words ONE fixed sentence per class, naming no per-run value, and one
//!   sentence for every key its policies cannot be unwrapped under
//!   ([`policy_engine_key_refusal`], [`policy_engine_key_denial`]), which a listing of policies
//!   wraps in its own ([`listed_policies_key_denied_message`]);
//! * the PAYMENTS plane answers every one of them as the access denial, naming the key spec it
//!   requires beside the one it was given, and words the create-time and the update-time denial
//!   as two distinct sentences ([`payment_manager_key_denial`]);
//! * every other family states this gate's own wording
//!   ([`super::customer_managed_key::default_key_refusal`]).
//!
//! So the wordings live together here, one function per family, rather than in the `ops/` files
//! that answer them: a family's create and its update cannot then word one fact two ways, and a
//! fact no family words itself falls back to one place.

use super::*;

use crate::ops::types::AccessDeniedException;

/// What a GATEWAY answers for a key the key service itself would not perform the operation
/// with: the access denial, carrying the key service's own reason — which names the key and
/// what is wrong with it — rather than one sentence of this service's standing in for every
/// fault.
///
/// A client branches on the class: a key the key service refuses is a permissions-and-key
/// problem for its owner to repair, which is the access denial, not a malformed request. The
/// two faults that are the key service's own refusal carry its reason
/// ([`kms_stated_reason`]); a key it does not hold at all, and an authority that does not
/// reach one, are worded as this gate words them, there being no reason of the key service's
/// to carry for either.
#[must_use]
pub fn gateway_key_refusal(refused: &RefusedKey) -> KeyRefusal {
    match kms_stated_reason(refused) {
        Some(stated) => KeyRefusal::AccessDenied(AccessDeniedException {
            message: Some(stated),
        }),
        None => default_key_refusal(refused),
    }
}

/// How the POLICY plane states a key identifier this account and Region hold no key for: that
/// the key was not found, and which member of the request to check.
///
/// Fixed text naming no value of the caller's: `member` is the member that carried the
/// identifier, which is a name of the API rather than a per-run value, and the identifier
/// itself is one the caller already holds.
#[must_use]
pub fn policy_engine_key_not_found_message(member: &str) -> String {
    format!("The specified KMS key was not found. Verify the {member} is correct.")
}

/// How the POLICY plane states a key no data key can be drawn from: the key spec it requires,
/// named as the key service spells it ([`service_common::kms_key::SYMMETRIC_ENCRYPTION_KEY_SPEC`]).
#[must_use]
pub fn policy_engine_key_not_symmetric_message() -> String {
    format!(
        "KMS key must be symmetric ({})",
        ::service_common::kms_key::SYMMETRIC_ENCRYPTION_KEY_SPEC
    )
}

/// How the POLICY plane states a key in a state that admits no cryptographic use: the state the
/// key service reports it in, and the state it has to be in for the identical request to be
/// served ([`service_common::kms_key::STATE_ENABLED`]).
///
/// `key_state` is the key's own `KeyState`, relayed as the key service spells it, so the caller
/// is told which state the key is in rather than only that it is in a wrong one.
#[must_use]
pub fn policy_engine_key_state_message(key_state: &str) -> String {
    format!(
        "KMS key is in {key_state} state, must be {}",
        ::service_common::kms_key::STATE_ENABLED
    )
}

/// The ONE sentence the POLICY plane states for a key no authority in force lets it use on the
/// caller's behalf, whichever operation asked and whichever authority withheld it.
///
/// Fixed text: it names neither the key, nor the principal, nor the key-service action, and
/// points the caller at the document that decides the question — the key's own policy.
pub const POLICY_ENGINE_KEY_ACCESS_DENIED: &str =
    "Access denied for the specified KMS key. Verify the key policy grants the required \
     permissions.";

/// That same sentence as the modelled access denial every policy-plane operation answers it
/// with, so the create, the reads and the delete cannot word one denial differently.
#[must_use]
pub fn policy_engine_key_denial() -> AccessDeniedException {
    AccessDeniedException {
        message: Some(POLICY_ENGINE_KEY_ACCESS_DENIED.to_string()),
    }
}

/// How a LISTING of policies states the same denial: the sentence above, wrapped in what a
/// listing can say that a single read cannot — that the rows it would have reported cannot be
/// decrypted, and which operation reports those rows without the members the key wraps.
///
/// `ListPolicySummaries` is the operation named, being the listing of the same family that
/// carries no member the key wraps and is therefore served under a key that denies the caller.
#[must_use]
pub fn listed_policies_key_denied_message() -> String {
    format!(
        "Policies in the list cannot be decrypted, because the encryption key cannot be \
         accessed: {POLICY_ENGINE_KEY_ACCESS_DENIED}\nUse `ListPolicySummaries` instead to omit \
         fields which potentially contain sensitive information."
    )
}

/// What the POLICY plane answers for the key an engine would be, or is, encrypted under: one
/// fixed sentence per class, in the class the plane words that fact in — what the key IS fails
/// the member that carried it, and an authority that does not reach the key is the access
/// denial.
#[must_use]
pub fn policy_engine_key_refusal(refused: &RefusedKey) -> KeyRefusal {
    let sentence = match &refused.fault {
        KeyFault::Absent => policy_engine_key_not_found_message(&refused.member),
        KeyFault::WrongKind(_) => policy_engine_key_not_symmetric_message(),
        KeyFault::UnusableState(_) => policy_engine_key_state_message(
            refused
                .unusable_key_state()
                .unwrap_or(::service_common::kms_key::STATE_ENABLED),
        ),
        KeyFault::UseDenied(_) => return KeyRefusal::AccessDenied(policy_engine_key_denial()),
    };
    KeyRefusal::Validation(key_validation(&refused.member, &sentence))
}

/// Whether the authorities in force on the key a POLICY ENGINE is encrypted under refuse THIS
/// caller the decryption a read of what that key wraps performs, as the modelled access denial
/// those operations answer with.
///
/// `fenced` is what the engine's key fences ([`super::policy_engine_key_fence`]), read off the
/// stored record and carried out of the store, and `None` for an engine that names no key of
/// the caller's. One function for the reads of that plane that report what the key wraps, so
/// `GetPolicyEngine`, `GetPolicy`, `UpdatePolicy`, `DeletePolicy` and `ListPolicies` cannot
/// disagree about which caller the key admits.
///
/// Only an AUTHORITY refuses a read: what the key IS is the write's question, and the engine is
/// already written — a read of an engine whose key was disabled after it was created reports
/// what it holds.
///
/// A READ of the key service: it asks and judges, and changes nothing there.
///
/// Call it with NO store of this service held: it awaits.
pub async fn policy_engine_read_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    fenced: Option<(String, String)>,
) -> Option<AccessDeniedException> {
    let (encryption_key_arn, policy_engine_arn) = fenced?;
    let refused = key_fault(
        engine,
        ctx,
        &super::request_region(ctx.parts()),
        &KeyRequest::new(
            super::policy_engine_key_grants::ENCRYPTION_KEY_ARN_MEMBER,
            &encryption_key_arn,
            &policy_engine_arn,
        )
        .with_context(POLICY_ENGINE_ARN_CONTEXT_KEY)
        .for_operations(&[DECRYPT_OPERATION]),
    )
    .await?;
    match refused.fault {
        KeyFault::UseDenied(_) => Some(policy_engine_key_denial()),
        KeyFault::Absent | KeyFault::WrongKind(_) | KeyFault::UnusableState(_) => None,
    }
}

/// Which call of the PAYMENTS plane a key was named in, the two the plane words distinct
/// sentences for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentManagerKeyUse {
    /// `CreatePaymentManager`: the key is being named for a manager that does not exist yet, so
    /// what failed is the validation of the key itself.
    Create,
    /// `UpdatePaymentManager`: the key is being named for a manager that already exists, so what
    /// failed is the caller's permission on it.
    Update,
}

/// The clause both payments sentences close with: the kinds of policy that withhold a key, which
/// is where an operator looks to repair one.
///
/// Fixed text naming no value of the request; the key the sentence opens with is the only
/// variable part of either.
const PAYMENTS_POLICY_CLAUSE: &str = "A policy, such as a key policy, a resource control policy \
                                      (RCP) or a service control policy (SCP), explicitly denied \
                                      access.";

/// How the PAYMENTS plane states a key the authorities in force do not let it use when the
/// manager is being CREATED: the key could not be accessed or validated at all.
#[must_use]
pub fn payment_manager_create_denied_message(key_arn: &str) -> String {
    format!("Cannot access or validate KMS key: {key_arn} {PAYMENTS_POLICY_CLAUSE}")
}

/// The same for a manager being UPDATED: the manager is there, and what is missing is the
/// caller's permission on the key it is being pointed at.
#[must_use]
pub fn payment_manager_update_denied_message(key_arn: &str) -> String {
    format!("Caller does not have required KMS permissions on key: {key_arn} {PAYMENTS_POLICY_CLAUSE}")
}

/// How the PAYMENTS plane states a key no data key can be drawn from: the key spec it requires
/// and the spec the named key actually holds, so a caller is told both what it supplied and what
/// to supply instead.
#[must_use]
pub fn payment_manager_key_spec_message(key_spec: &str) -> String {
    format!(
        "KMS key must use {} key spec. Found: {key_spec}",
        ::service_common::kms_key::SYMMETRIC_ENCRYPTION_KEY_SPEC
    )
}

/// What the PAYMENTS plane answers for the key a manager would be encrypted under: the access
/// denial — the class its refusals of a key fall in, whatever the fault — carrying the sentence
/// the plane words for what actually failed.
///
/// A key of a kind no data key is drawn from names the required spec beside the key's own, and
/// an authority that does not reach the key names the key and the kinds of policy that withhold
/// one, in the wording of the call it was named in ([`PaymentManagerKeyUse`]). A key the key
/// service does not hold, and one in a state that admits no use, carry this gate's own sentence
/// for those facts: the plane words none of its own, and nothing states a cause that did not
/// occur.
#[must_use]
pub fn payment_manager_key_denial(
    refused: &RefusedKey,
    asked_in: PaymentManagerKeyUse,
) -> AccessDeniedException {
    let message = match (&refused.fault, refused.wrong_key_spec()) {
        (KeyFault::WrongKind(_), Some(key_spec)) => payment_manager_key_spec_message(key_spec),
        (KeyFault::UseDenied(_), _) => match asked_in {
            PaymentManagerKeyUse::Create => {
                payment_manager_create_denied_message(&refused.key_arn)
            }
            PaymentManagerKeyUse::Update => {
                payment_manager_update_denied_message(&refused.key_arn)
            }
        },
        _ => default_key_refusal(refused).message().to_string(),
    };
    AccessDeniedException {
        message: Some(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A described key carrying exactly what a row states about it, so a wording is pinned
    /// against the facts the key service answers with.
    fn described(
        key_arn: &str,
        key_spec: Option<&str>,
        key_usage: Option<&str>,
        key_state: Option<&str>,
    ) -> ::service_common::kms_key::DescribedKey {
        ::service_common::kms_key::DescribedKey {
            key_arn: key_arn.to_string(),
            key_state: key_state.map(str::to_string),
            key_spec: key_spec.map(str::to_string),
            key_usage: key_usage.map(str::to_string),
            key_manager: Some("CUSTOMER".to_string()),
        }
    }

    fn refused(key_arn: &str, member: &str, fault: KeyFault) -> RefusedKey {
        RefusedKey {
            member: member.to_string(),
            key_arn: key_arn.to_string(),
            fault,
        }
    }

    const KEY_ARN: &str = "arn:aws:kms:us-west-2:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";

    /// RULE: a gateway relays the KEY SERVICE's own reason for a key the key service itself
    /// would not draw a data key from, as the access denial — and words this gate's own class
    /// for a fault the key service states no such reason for.
    ///
    /// The rows differ along what the key service answered: a key state that admits no use (two
    /// different states), a key whose usage is another operation's, a key pair under the
    /// encryption usage, a key that is not there and an authority that does not reach one.
    #[test]
    fn a_gateway_relays_the_key_services_own_reason() {
        let rows: Vec<(&str, KeyFault, u16, String)> = vec![
            (
                "a key its owner disabled",
                KeyFault::UnusableState(described(
                    KEY_ARN,
                    Some("SYMMETRIC_DEFAULT"),
                    Some("ENCRYPT_DECRYPT"),
                    Some("Disabled"),
                )),
                403,
                format!("{KEY_ARN} is disabled."),
            ),
            (
                "a key whose deletion is scheduled",
                KeyFault::UnusableState(described(
                    KEY_ARN,
                    Some("SYMMETRIC_DEFAULT"),
                    Some("ENCRYPT_DECRYPT"),
                    Some("PendingDeletion"),
                )),
                403,
                format!("{KEY_ARN} is pending deletion."),
            ),
            (
                "a signing key pair",
                KeyFault::WrongKind(described(
                    KEY_ARN,
                    Some("ECC_NIST_P256"),
                    Some("SIGN_VERIFY"),
                    Some("Enabled"),
                )),
                403,
                format!("{KEY_ARN} key usage is SIGN_VERIFY which is not valid for GenerateDataKey."),
            ),
            (
                "a key pair under the encryption usage",
                KeyFault::WrongKind(described(
                    KEY_ARN,
                    Some("RSA_2048"),
                    Some("ENCRYPT_DECRYPT"),
                    Some("Enabled"),
                )),
                403,
                "You cannot generate a data key with an asymmetric CMK".to_string(),
            ),
            (
                "a key this account holds none of",
                KeyFault::Absent,
                400,
                format!("The KMS key was not found: {KEY_ARN} does not exist"),
            ),
            (
                "an authority that does not reach the key",
                KeyFault::UseDenied("User: someone is not authorized".to_string()),
                403,
                format!(
                    "The caller does not have permission to use the KMS key: {KEY_ARN}. User: \
                     someone is not authorized"
                ),
            ),
        ];
        for (case, fault, status, expected) in rows {
            let answered = gateway_key_refusal(&refused(KEY_ARN, KMS_KEY_ARN_MEMBER, fault));
            let (answered_status, message) = match &answered {
                KeyRefusal::Validation(refusal) => (400_u16, refusal.message.clone()),
                KeyRefusal::AccessDenied(refusal) => {
                    (403_u16, refusal.message.clone().unwrap_or_default())
                }
            };
            assert_eq!(
                (answered_status, message.as_str()),
                (status, expected.as_str()),
                "case {case:?}: expected ({status}, {expected:?}), got ({answered_status}, \
                 {message:?})"
            );
        }
    }

    /// RULE: the policy plane words ONE fixed sentence per class, naming no per-run value, and
    /// the state sentence names the state the key service reported the key in.
    ///
    /// The rows differ along the fault and, for the state class, along which state it is.
    #[test]
    fn the_policy_plane_words_one_fixed_sentence_per_class() {
        let rows: Vec<(&str, KeyFault, u16, String)> = vec![
            (
                "a key this account holds none of",
                KeyFault::Absent,
                400,
                "The specified KMS key was not found. Verify the encryptionKeyArn is correct."
                    .to_string(),
            ),
            (
                "an RSA key pair",
                KeyFault::WrongKind(described(
                    KEY_ARN,
                    Some("RSA_2048"),
                    Some("ENCRYPT_DECRYPT"),
                    Some("Enabled"),
                )),
                400,
                "KMS key must be symmetric (SYMMETRIC_DEFAULT)".to_string(),
            ),
            (
                "a key its owner disabled",
                KeyFault::UnusableState(described(
                    KEY_ARN,
                    Some("SYMMETRIC_DEFAULT"),
                    Some("ENCRYPT_DECRYPT"),
                    Some("Disabled"),
                )),
                400,
                "KMS key is in Disabled state, must be Enabled".to_string(),
            ),
            (
                "a key whose deletion is scheduled",
                KeyFault::UnusableState(described(
                    KEY_ARN,
                    Some("SYMMETRIC_DEFAULT"),
                    Some("ENCRYPT_DECRYPT"),
                    Some("PendingDeletion"),
                )),
                400,
                "KMS key is in PendingDeletion state, must be Enabled".to_string(),
            ),
            (
                "an authority that does not reach the key",
                KeyFault::UseDenied(
                    "User: someone is not authorized to perform: kms:Decrypt".to_string(),
                ),
                403,
                POLICY_ENGINE_KEY_ACCESS_DENIED.to_string(),
            ),
        ];
        for (case, fault, status, expected) in rows {
            let answered =
                policy_engine_key_refusal(&refused(KEY_ARN, "encryptionKeyArn", fault));
            let (answered_status, message) = match &answered {
                KeyRefusal::Validation(refusal) => (400_u16, refusal.message.clone()),
                KeyRefusal::AccessDenied(refusal) => {
                    (403_u16, refusal.message.clone().unwrap_or_default())
                }
            };
            assert_eq!(
                (answered_status, message.as_str()),
                (status, expected.as_str()),
                "case {case:?}: expected ({status}, {expected:?}), got ({answered_status}, \
                 {message:?})"
            );
            assert!(
                !message.contains(KEY_ARN),
                "case {case:?}: the policy plane names no key in its sentence, got {message:?}"
            );
        }
    }

    /// RULE: the payments plane names the key spec it requires beside the one it was given, and
    /// words the create-time denial and the update-time denial as two distinct sentences naming
    /// the key.
    ///
    /// The rows differ along the fault, along which call the key was named in, and — for the
    /// wrong-kind class — along the spec the key service reported.
    #[test]
    fn the_payments_plane_names_the_spec_it_requires_and_the_call_that_asked() {
        let rows: Vec<(&str, KeyFault, PaymentManagerKeyUse, String)> = vec![
            (
                "an RSA key pair named in a create",
                KeyFault::WrongKind(described(
                    KEY_ARN,
                    Some("RSA_2048"),
                    Some("ENCRYPT_DECRYPT"),
                    Some("Enabled"),
                )),
                PaymentManagerKeyUse::Create,
                "KMS key must use SYMMETRIC_DEFAULT key spec. Found: RSA_2048".to_string(),
            ),
            (
                "an elliptic-curve key pair named in an update",
                KeyFault::WrongKind(described(
                    KEY_ARN,
                    Some("ECC_NIST_P384"),
                    Some("SIGN_VERIFY"),
                    Some("Enabled"),
                )),
                PaymentManagerKeyUse::Update,
                "KMS key must use SYMMETRIC_DEFAULT key spec. Found: ECC_NIST_P384".to_string(),
            ),
            (
                "a denied key named in a create",
                KeyFault::UseDenied("User: someone is not authorized".to_string()),
                PaymentManagerKeyUse::Create,
                format!(
                    "Cannot access or validate KMS key: {KEY_ARN} A policy, such as a key \
                     policy, a resource control policy (RCP) or a service control policy (SCP), \
                     explicitly denied access."
                ),
            ),
            (
                "a denied key named in an update",
                KeyFault::UseDenied("User: someone is not authorized".to_string()),
                PaymentManagerKeyUse::Update,
                format!(
                    "Caller does not have required KMS permissions on key: {KEY_ARN} A policy, \
                     such as a key policy, a resource control policy (RCP) or a service control \
                     policy (SCP), explicitly denied access."
                ),
            ),
            (
                "a key this account holds none of",
                KeyFault::Absent,
                PaymentManagerKeyUse::Create,
                format!("The KMS key was not found: {KEY_ARN} does not exist"),
            ),
        ];
        for (case, fault, asked_in, expected) in rows {
            let answered = payment_manager_key_denial(
                &refused(KEY_ARN, KMS_KEY_ARN_MEMBER, fault),
                asked_in,
            );
            let message = answered.message.unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: a listing of policies wraps the plane's one access-denied sentence in what a
    /// listing says a single read cannot — that its rows cannot be decrypted, and which
    /// operation reports them without the members the key wraps.
    #[test]
    fn a_listing_wraps_the_planes_own_sentence() {
        let message = listed_policies_key_denied_message();
        assert!(
            message.contains(POLICY_ENGINE_KEY_ACCESS_DENIED),
            "the listing carries the plane's own sentence, got {message:?}"
        );
        assert_eq!(
            message,
            "Policies in the list cannot be decrypted, because the encryption key cannot be \
             accessed: Access denied for the specified KMS key. Verify the key policy grants \
             the required permissions.\nUse `ListPolicySummaries` instead to omit fields which \
             potentially contain sensitive information.",
            "the listing's own wrapper is fixed text, got {message:?}"
        );
    }
}
