// SPDX-License-Identifier: CC0-1.0

//! The AWS KMS key an EMR Studio encrypts its Workspaces and notebook files with, which is
//! not this service's resource.
//!
//! `EncryptionKeyArn` is "the KMS key identifier (ARN) used to encrypt Amazon EMR Studio
//! workspace and notebook files when backed up to Amazon S3"
//! (`CreateStudio$EncryptionKeyArn` doc), so a Studio carrying one has to be able to encrypt
//! under it: the member's `@length` and `@pattern` can only say that a value is a run of
//! characters, never that AWS KMS holds a key it resolves to, that the key is in a state KMS
//! would perform a cryptographic operation in, or that the role the Studio assumes may use
//! it. Each of those is answered where the resource lives — AWS KMS over the in-process
//! callback ([`smithy_server_runtime::OperationContext::callback`]), and IAM for what the
//! role may do — before anything is written, exactly as the network and storage a Studio
//! names are resolved ([`super::studio_network`]).
//!
//! The reading of the identifier itself is the tree's one reading of a caller-supplied key
//! ([`::service_common::kms_key`]); what a Studio DOES about each answer is this service's,
//! so the sentences live here.
//!
//! Every refusal built here is grounded in what the other service ANSWERED: an emulator with
//! no AWS KMS or no IAM mounted knows nothing about the key or the role, and nothing is what
//! it refuses on — a Studio GATES on the key and keeps no copy of it, so silence costs the
//! write nothing to skip.

use ::service_common::iam_authorization::{self, Decision};
use ::service_common::kms_key::{self, KeyAnswer};

/// The input member a Studio names its encryption key under.
pub const ENCRYPTION_KEY_ARN_MEMBER: &str = "EncryptionKeyArn";

/// The key identifier a Studio request NAMES, or `None` where it names none.
///
/// `XmlString` admits the empty string, and a blank value names no key rather than a missing
/// one: it asks for no key at all, which is what the member being ABSENT asks for, so both
/// are read the same way here and neither is resolved against AWS KMS.
#[must_use]
pub fn named_encryption_key(encryption_key_arn: Option<&str>) -> Option<&str> {
    encryption_key_arn.filter(|identifier| !identifier.trim().is_empty())
}

/// What a Studio request naming a key this account and Region hold none of is refused with.
///
/// RECORDED behavior for the text: the Studio backend states that the key does not exist and
/// NAMES the identifier the request carried, quoted, inside the service detail every refusal
/// it raises carries ([`super::editors_refusal_message`]). The one value taken from the
/// request is the identifier, which is what a caller has to fix; its one per-run part is the
/// request id of the response carrying it ([`super::REQUEST_ID_PLACEHOLDER`]).
#[must_use]
pub fn unknown_encryption_key_message(identifier: &str) -> String {
    super::editors_refusal_message(&format!("Key '{identifier}' does not exist"))
}

/// What a Studio request that would REPLACE the key a Studio already holds is refused with.
///
/// RECORDED behavior for the text: the backend names the member and states that it is an
/// immutable property, as a sentence FIXED for the class — neither the key the Studio holds
/// nor the one the request named is echoed — inside that same service detail.
#[must_use]
pub fn immutable_encryption_key_message() -> String {
    super::editors_refusal_message(&format!(
        "'{ENCRYPTION_KEY_ARN_MEMBER}' is an immutable property."
    ))
}

/// What a Studio whose `ServiceRole` may not use the key it names is refused with.
///
/// The one sentence the Studio backend states when the role cannot reach what the Studio
/// backs its Workspaces up to — "the 'S3 Location' or associated KMS key(s)"
/// ([`super::studio_s3_location_unreadable_message`]) — so the storage and the key that
/// storage is encrypted under are refused alike and neither can come to be worded its own
/// way.
#[must_use]
pub fn encryption_key_unusable_message() -> String {
    super::studio_s3_location_unreadable_message()
}

/// The AWS KMS operations an EMR Studio performs under its `EncryptionKeyArn`.
///
/// The Studio backs up Workspace and notebook files ENCRYPTED under the key, which is
/// envelope encryption: the key is asked for a data key to write with and for the decryption
/// of that data key to read back. SOURCE for the action names: the Service Authorization
/// Reference for AWS KMS, where `GenerateDataKey` and `Decrypt` are the actions for those two
/// calls — the pair the Amazon EMR Management Guide's Studio service-role policy grants on
/// the Studio's key.
pub const STUDIO_ENCRYPTION_KEY_ACTIONS: &[&str] = &["kms:GenerateDataKey", "kms:Decrypt"];

/// The refusal the `EncryptionKeyArn` of a Studio earns from what AWS KMS ANSWERED about the
/// key — and `None` when KMS reported a key it would perform an operation with, and also when
/// nothing was learned, for the reason this module's docs give.
///
/// Two answers refuse the write, and both are about the KEY: KMS holds none the identifier
/// resolves to ([`unknown_encryption_key_message`]), and the key is in a state that admits no
/// cryptographic use ([`::service_common::kms_key::STATES_THAT_ADMIT_NO_USE`]), which is
/// reported as KMS words it ([`::service_common::kms_key::key_state_sentence`]) inside this
/// backend's own wrapper — so a caller reads the key's ARN and the state it is in, whichever
/// state that is.
///
/// A READ: it asks and judges, and changes nothing.
pub async fn unresolved_encryption_key(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    identifier: &str,
) -> Option<String> {
    match kms_key::described_key(ctx, region, identifier).await {
        KeyAnswer::Absent => Some(unknown_encryption_key_message(identifier)),
        KeyAnswer::Described(key) => {
            let state = key.state_that_admits_no_use()?;
            Some(super::editors_refusal_message(&kms_key::key_state_sentence(
                &key.key_arn,
                state,
            )))
        }
        KeyAnswer::Unknown => None,
    }
}

/// The refusal a Studio's `EncryptionKeyArn` earns when the role the Studio assumes may not
/// use that key, or `None` when it may — and also when nothing was learned.
///
/// The Studio encrypts under the key AS its `ServiceRole`, so whether it may is decided the
/// way IAM decides a call that role would make: an explicit `Deny` from either the role's own
/// identity policies or the key's own key policy refuses, and otherwise an `Allow` from
/// either is what grants ([`::service_common::iam_authorization::is_allowed`]). Both halves
/// are read where they live — the permissions in force on the role from IAM's own simulation
/// ([`::service_common::iam_role::role_action_decision_through`]) and the key policy from AWS
/// KMS — and each is asked of every operation the Studio performs under the key
/// ([`STUDIO_ENCRYPTION_KEY_ACTIONS`]), so a grant covering only one of them is no grant for
/// the Studio.
///
/// Two silences are deliberately NOT read as refusals, the same way the Studio's access to
/// its backup location reads them ([`super::studio_s3_location_unreadable`]): a role carrying
/// no identity policy at all is the routine state of one provisioned out of band, so a policy
/// set that merely says nothing about the key says nothing about what the Studio may do, and
/// a key policy KMS stated none of judges the key not at all. A key policy that IS stated has
/// to admit the use, to the role itself or to the ACCOUNT — which is how every key policy
/// delegates the decision to that account's identity policies
/// ([`::service_common::iam_authorization::account_principals`]) — since an identity grant
/// alone cannot reach a key whose policy admits nobody.
///
/// A READ: it asks and judges, and changes nothing.
pub async fn encryption_key_unusable_by_service_role(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    service_role: &str,
    identifier: &str,
) -> Option<String> {
    // Which role of this account the value names is the one reading of that
    // ([`::service_common::iam_role::role_name`]); a value naming none — a role given by bare
    // name, a role of another account — leaves both halves undecidable, so nothing is asked
    // and nothing is refused.
    ::service_common::iam_role::role_name(service_role)?;
    let policy = kms_key::key_policy(ctx, region, identifier).await;
    let states_permissions =
        ::service_common::iam_role::role_states_permissions(ctx, region, service_role).await;
    if policy.is_none() && !states_permissions {
        return None;
    }
    let role_principals = [service_role.to_string()];
    // Naming the ACCOUNT is not naming the principal, so the two sets are offered separately:
    // a key policy that ALLOWS the account delegates the decision to that account's identity
    // policies, while one that DENIES it refuses each of its principals.
    let account_principals = iam_authorization::account_principals(service_role);
    for action in STUDIO_ENCRYPTION_KEY_ACTIONS {
        let identity = ::service_common::iam_role::role_action_decision_through(
            ctx.callback(),
            region,
            service_role,
            action,
            identifier,
            &[],
        )
        .await
        .unwrap_or_default();
        let (for_the_role, for_the_account) = match policy.as_deref() {
            Some(document) => (
                iam_authorization::resource_decision(
                    document,
                    &iam_authorization::Request::new(action, identifier, &role_principals),
                ),
                iam_authorization::resource_decision(
                    document,
                    &iam_authorization::Request::new(action, identifier, &account_principals),
                ),
            ),
            None => (Decision::NotStated, Decision::NotStated),
        };
        let denied = [identity, for_the_role, for_the_account].contains(&Decision::Denied);
        let key_admits_no_use = policy.is_some()
            && for_the_role != Decision::Allowed
            && for_the_account != Decision::Allowed;
        let role_grants_none =
            states_permissions && identity != Decision::Allowed && for_the_role != Decision::Allowed;
        if denied || key_admits_no_use || role_grants_none {
            return Some(encryption_key_unusable_message());
        }
    }
    None
}

/// The refusal a Studio request that names a DIFFERENT key than the Studio already holds
/// earns, or `None` when it names the same one or the Studio holds none yet.
///
/// RECORDED behavior for the rule: the first key a Studio is given is accepted, and the
/// member is immutable from then on — a later request naming another key is refused
/// ([`immutable_encryption_key_message`]) and the Studio keeps the key it holds. A request
/// naming the key the Studio ALREADY holds asks for no change at all, so there is nothing to
/// refuse.
///
/// What is IMMUTABLE is the MEMBER, so the comparison is of the identifier the Studio holds
/// against the identifier the request names, and it is decided before anything is resolved:
/// the writers store the identifier as the caller sent it and report it back that way, so a
/// request restating that identifier asks for no change, and any other value asks for the
/// member to be re-pointed — which is the request this refusal answers, whatever key the new
/// value would resolve to.
#[must_use]
pub fn replaced_encryption_key(held: Option<&str>, requested: &str) -> Option<String> {
    let held = named_encryption_key(held)?;
    (held != requested).then(immutable_encryption_key_message)
}

