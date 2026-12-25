// SPDX-License-Identifier: CC0-1.0

//! The KMS key a farm is created on: the resolution of `kmsKeyArn` against KMS, the
//! permission this service takes on that key, and the refusals a key it cannot use produces.
//!
//! # The rule this module implements
//!
//! `kmsKeyArn` is "the ARN of the KMS key to use on the farm"
//! (`smithy_query(query="doc",shape="CreateFarmRequest",member="kmsKeyArn")`), and the key it
//! names belongs to the ACCOUNT, not to this service: a farm's data is sealed under data keys
//! this service asks that key for long after the create has returned, so the create needs a
//! permission KMS itself holds — a grant, "a policy instrument that allows Amazon Web Services
//! principals to use KMS keys in cryptographic operations"
//! (`smithy_query(query="doc",shape="CreateGrant",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
//!
//! So a create naming a key does two things with KMS BEFORE any farm is written, and a create
//! either of them refuses leaves no farm and no permission behind:
//!
//! 1. it RESOLVES the key and reads what the key IS. A reference this endpoint holds no key
//!    for, a key whose key state admits no cryptographic use right now (disabled, awaiting
//!    deletion, awaiting imported key material) and a key whose material cannot produce the
//!    data keys a farm's data is sealed under are all keys a farm cannot be created on, and
//!    all are refused as `ResourceNotFoundException` (404) naming the key the request sent
//!    ([`key_not_found`]).
//! 2. it takes the GRANT. A key whose authorities — its key policy above all — withhold
//!    `kms:CreateGrant` from this service's path to it refuses the create with
//!    `AccessDeniedException` (403, [`GRANT_NOT_PERMITTED_MESSAGE`]), and no grant is left on
//!    the key. A key that can carry no further grant at all refuses it with
//!    `ServiceQuotaExceededException` (402, [`key_grant_limit_exceeded`]), because a farm whose
//!    key holds no grant is a farm this service could not reach the key for.
//!
//! # The grant a farm holds
//!
//! A farm created on a key of the account's holds exactly ONE grant on that key, for this
//! service's own service principal ([`super::SERVICE_PRINCIPAL`]) as both grantee and retiring
//! principal, permitting what the farm's data needs of the key ([`GRANT_OPERATIONS`]) and
//! nothing else, and constrained by an encryption-context subset naming THAT farm AND the
//! account it belongs to ([`farm_encryption_context`]) — "these encryption context constraints allow the permissions
//! in the grant only when the encryption context in the request matches … or includes … the
//! encryption context specified in the constraint"
//! (`smithy_query(query="doc",shape="CreateGrantRequest",member="Constraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
//! so the permission reaches one farm's data and no other farm's.
//!
//! The grant is the only observable binding of a farm to its key: it is what `kms:ListGrants`
//! reports to a key owner auditing which principals may use the key. Deleting the farm RETIRES
//! it ([`retire_farm_key_grant`]), because an authorization outlives nothing it was taken for,
//! and creating the farm again takes a fresh one.
//!
//! # How KMS is reached
//!
//! Through the key service's OWN store in the shared engine
//! ([`::service_com_amazonaws_kms_trentservice::state`]) and its OWN authorization decision
//! ([`kms_authorization::authorize_use`]), with this service named as the service the request
//! arrives THROUGH — so the decision is the very decision KMS makes for a client's own call on
//! the key (key policy, identity policies and grants together) rather than a second reading of
//! those documents kept here, and the grant a farm holds is a record in the key service's own
//! grant store that `kms:ListGrants` and `kms:RetireGrant` see.
//!
//! LOCKING: takes the key service's lock (and, resolving the caller, the token and IAM stores'),
//! and a handler asks it while holding this service's own guard. No key-service operation reaches
//! into this service's store, so the guards can never be taken in opposite orders, and the work
//! done under them is one lookup, one policy decision and one write.

use std::collections::HashMap;
use std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::ops::types::GrantConstraints;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_com_amazonaws_kms_trentservice::state::authorization as kms_authorization;

/// The encryption-context key that names the FARM whose data keys this service asks a key
/// for, and so the key of the `EncryptionContextSubset` constraint that scopes a farm's grant
/// to that one farm. Its value is the farm's own id, which names one farm of one account in
/// one Region.
pub const FARM_CONTEXT_KEY: &str = "aws:deadline:farmId";

/// The encryption-context key that names the ACCOUNT the farm belongs to, the second entry of
/// the `EncryptionContextSubset` constraint that scopes a farm's grant. Its value is that
/// account's id — the account every resource of this service is held for, which is the account
/// its ARNs carry (`super::resource_arn`) — so the permission reaches the data of one farm of
/// one account rather than of any farm that happens to carry the same id elsewhere.
pub const ACCOUNT_CONTEXT_KEY: &str = "aws:deadline:accountId";

/// What a farm's grant permits, which is exactly what this service does with the farm's key:
/// it reads the key's details to confirm the farm can be served on it (`DescribeKey`), asks the
/// key for the data keys the farm's data is sealed under (`GenerateDataKey`), seals that data
/// under them and re-seals it as it changes (`Encrypt`), asks the key to open those data keys
/// again when the data is read (`Decrypt`), and takes the derived permissions the resources
/// held under the farm need on the same key (`CreateGrant`).
///
/// Nothing wider: a grant is a permission on somebody else's key, so it names what the farm
/// needs and leaves every other operation to the key's own policy. Each is a value of the key
/// service's `GrantOperation` enum
/// (`smithy_query(query="shape",shape="GrantOperation",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
pub const GRANT_OPERATIONS: &[&str] = &[
    "CreateGrant",
    "Decrypt",
    "DescribeKey",
    "Encrypt",
    "GenerateDataKey",
];

/// `resourceType` this service reports for the KMS key a create names in
/// `ResourceNotFoundException`.
///
/// The model documents the member only as "the type of the resource that couldn't be found"
/// and enumerates no values, so the type is spelled the way the request member that names the
/// resource spells it: `kmsKeyArn` names a `kmsKey`.
pub const RESOURCE_TYPE_KMS_KEY: &str = "kmsKey";

/// How this service words a create whose key withholds the grant the farm needs.
///
/// ENTIRELY fixed text: it names neither the key nor which authority withheld it, so nothing
/// about a key the caller may not use leaks back to that caller. Recorded behavior — the model
/// states only that `AccessDeniedException` is "you don't have permission to perform the
/// action".
pub const GRANT_NOT_PERMITTED_MESSAGE: &str =
    "Request could not be completed: User does not have sufficient access to perform CreateGrant";

/// The `ServiceQuotaExceededExceptionReason` this service reports when the KMS key a farm
/// would be created on cannot carry the grant that farm needs.
///
/// From `smithy_query(query="shape",shape="ServiceQuotaExceededExceptionReason")`:
/// `SERVICE_QUOTA_EXCEEDED_EXCEPTION`, `KMS_KEY_LIMIT_EXCEEDED`, `DEPENDENCY_LIMIT_EXCEEDED` —
/// the second is the value for a limit of the KEY rather than of this service's own resources,
/// which is exactly what a key already carrying as many grants as the key service holds is.
const KMS_KEY_LIMIT_EXCEEDED: &str = "KMS_KEY_LIMIT_EXCEEDED";

/// The key-service operation this service performs to take the permission a farm's key has to
/// give it, spelled as [`kms_authorization::RequestedUse`] takes it (without the `kms:`
/// namespace).
const CREATE_GRANT_OPERATION: &str = "CreateGrant";

/// The path a call this service makes on a caller's behalf reaches the key by: this service's
/// REGIONAL endpoint name, `<service>.<region>.amazonaws.com`, which is the value of
/// `kms:ViaService` — the condition key a policy confining a key to one service's use of it is
/// written against. A key lives in one Region and is reached at that Region's endpoint, so the
/// path carries that Region while the IDENTITY the grant is held by does not
/// ([`super::SERVICE_PRINCIPAL`]).
///
/// The namespace is this service's own, the one its ARNs carry ([`super::ARN_NAMESPACE`]).
#[must_use]
pub fn via_service(region: &str) -> String {
    format!("{}.{region}.amazonaws.com", super::ARN_NAMESPACE)
}

/// The encryption context the data keys of the farm `farm_id` carry, which is what that farm's
/// grant is constrained by: the farm itself ([`FARM_CONTEXT_KEY`]) and the account it belongs
/// to ([`ACCOUNT_CONTEXT_KEY`]), so the permission is scoped to one farm of one account.
///
/// One builder, read by the write that takes the grant and by the reader that recognises the
/// grant a farm already holds, so the two cannot disagree.
#[must_use]
pub fn farm_encryption_context(farm_id: &str) -> HashMap<String, String> {
    HashMap::from([
        (FARM_CONTEXT_KEY.to_string(), farm_id.to_string()),
        (
            ACCOUNT_CONTEXT_KEY.to_string(),
            ::engine::emulator_account_id().to_string(),
        ),
    ])
}

/// The 404 this service answers for a key a farm cannot be created on.
///
/// Recorded behavior: the sentence is `The key `, the key AS THE REQUEST NAMED IT, and
/// ` could not be found.` — so the value a caller has to correct is the one it sent, whether
/// the key is absent, in a state that admits no use, or of a kind no data key comes from. The
/// resource reported missing is that key ([`RESOURCE_TYPE_KMS_KEY`]).
#[must_use]
pub fn key_not_found(requested: &str) -> crate::ops::types::ResourceNotFoundException {
    crate::ops::types::ResourceNotFoundException {
        message: format!("The key {requested} could not be found."),
        resource_id: requested.to_string(),
        resource_type: RESOURCE_TYPE_KMS_KEY.to_string(),
        context: None,
    }
}

/// The 403 this service answers for a key that withholds the farm's grant
/// ([`GRANT_NOT_PERMITTED_MESSAGE`]).
#[must_use]
pub fn grant_not_permitted() -> crate::ops::types::AccessDeniedException {
    crate::ops::types::AccessDeniedException {
        message: GRANT_NOT_PERMITTED_MESSAGE.to_string(),
        context: None,
    }
}

/// The 402 this service answers when the key cannot carry the grant the farm needs because the
/// key service already holds as many grants as it stores.
///
/// An EMULATOR ceiling rather than an AWS quota — the key service bounds its own grant store
/// and its own `CreateGrant` writes no grant past those bounds — so the sentence says which
/// bound was reached and what releases it, and the resource it names is the key
/// ([`RESOURCE_TYPE_KMS_KEY`]) under the reason the model declares for a limit of the key
/// ([`KMS_KEY_LIMIT_EXCEEDED`]).
#[must_use]
pub fn key_grant_limit_exceeded() -> crate::ops::types::ServiceQuotaExceededException {
    let mut refusal = super::quota_exceeded(
        RESOURCE_TYPE_KMS_KEY,
        "You exceeded the number of grants this emulator holds on a KMS key. Delete a farm \
         created on this key and try again.",
    );
    refusal.reason = KMS_KEY_LIMIT_EXCEEDED.to_string();
    refusal
}

/// Why a create cannot be served on the key it named, as the two refusal classes the handler
/// answers with.
///
/// The handler lifts them into its own error channel, which is per operation; what is decided
/// here is WHICH class a key's refusal falls in and the sentence it carries.
#[derive(Debug)]
pub enum FarmKeyRefusal {
    /// The key the request names is one no farm can be created on: `ResourceNotFoundException`
    /// (404), see [`key_not_found`].
    NotFound(crate::ops::types::ResourceNotFoundException),
    /// The authorities in force on the key withhold the grant: `AccessDeniedException` (403),
    /// see [`grant_not_permitted`].
    AccessDenied(crate::ops::types::AccessDeniedException),
    /// The key can carry no further grant: `ServiceQuotaExceededException` (402), see
    /// [`key_grant_limit_exceeded`].
    KeyGrantLimit(Box<crate::ops::types::ServiceQuotaExceededException>),
    /// The grant could not be minted at all, because the platform refused the entropy a grant
    /// id is drawn from: `InternalServerErrorException` (500), which a caller may retry.
    GrantNotMinted(crate::ops::types::InternalServerErrorException),
}

/// Take the one grant the farm `farm_id` holds on the key `requested` names, at `region`.
///
/// `Ok(())` when there is a grant on the key for that farm, and when the create needs none at
/// all: a create that names NO key is served on the Amazon Web Services managed key this
/// service owns, which is Amazon Web Services' own to manage and holds nothing of the
/// account's to take. `Err` is the create refused — see [`FarmKeyRefusal`] and the module docs
/// for the two things a create does with the key, each of which can refuse it. Nothing is
/// written on any refusal, so a refused create leaves no grant behind either.
///
/// No key service in this process (an engine that is not the shared in-memory one): there is
/// nothing to resolve the key against and nothing to hold a grant, so the create is served and
/// no permission is taken.
pub fn take_farm_key_grant<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    farm_id: &str,
    requested: Option<&str>,
) -> Result<(), FarmKeyRefusal> {
    let Some(reference) = requested.filter(|key| !key.is_empty()) else {
        return Ok(());
    };
    let Some(state) = kms_store::service_state(engine) else {
        return Ok(());
    };
    // Resolved BEFORE the key store is locked: it reads the token and IAM stores.
    let caller = kms_authorization::caller(engine, ctx);
    let key_region = key_endpoint_region(region, reference);
    let mut keys = state.lock();
    let granted = grantable_key(&caller, &keys, key_region, reference)?;
    take_grant(&mut keys, key_region, farm_id, granted)
}

/// The Region of the key-service endpoint holding the key `identifier` names: the Region its
/// own ARN names, because that is the endpoint holding it — a KMS key is regional — and the
/// Region the request was signed for for an identifier that carries none or whose own Region
/// segment is no Region label.
fn key_endpoint_region<'value>(request_region: &'value str, identifier: &'value str) -> &'value str {
    ::service_common::arn::parse(identifier)
        .and_then(|arn| ::service_common::arn::region_label(arn.region))
        .unwrap_or(request_region)
}

/// Retire the grant the farm `farm_id` held on the key `held` names, because the farm is gone:
/// the permission it gave this service goes back with it.
///
/// The grant is recognised by what it SAYS — this service's own service principal, constrained
/// to this farm ([`holds_farm`]) — rather than by an id this service would have to remember, so
/// the grant a farm holds is retired whichever call took it, and a grant a client already
/// revoked stays revoked. A farm created on no key of the account's holds no such grant and
/// nothing is retired.
pub fn retire_farm_key_grant<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    farm_id: &str,
    held: Option<&str>,
) {
    let Some(reference) = held.filter(|key| !key.is_empty()) else {
        return;
    };
    let Some(state) = kms_store::service_state(engine) else {
        return;
    };
    let key_region = key_endpoint_region(region, reference);
    let mut keys = state.lock();
    let retired: Vec<String> = keys
        .grants_in(key_region)
        .into_iter()
        .filter(|grant| holds_farm(grant, farm_id))
        .map(|grant| grant.grant_id.clone())
        .collect();
    for grant_id in retired {
        keys.remove_grant(key_region, &grant_id);
    }
}

/// The key a farm may be created on, as the key service holds it — or why it may not be.
struct GrantableKey {
    /// The key id of the KMS key, which is what a grant records: a grant names the key it
    /// RESOLVED to, so repointing an alias moves no grant.
    key_id: String,
    /// That key's own ARN, which is what a grant reader reports the grant's key as.
    key_arn: String,
}

/// The two questions a create asks the key service about the key `reference` names, in the
/// order the module docs put them.
fn grantable_key(
    caller: &kms_authorization::Caller,
    keys: &kms_store::ComAmazonawsKmsTrentserviceState,
    region: &str,
    reference: &str,
) -> Result<GrantableKey, FarmKeyRefusal> {
    // A reference this endpoint resolves no key for names nothing a farm can be created on: a
    // key id or ARN no key is held under, an identifier that is no key reference of this
    // account and Region at all, and a key of another account, which is not this emulator's to
    // hold, are one answer, because in every one of them there is no key to describe.
    let kms_store::KeyRef::Found(key) = keys.resolve(region, reference) else {
        return Err(FarmKeyRefusal::NotFound(key_not_found(reference)));
    };

    // What the key IS. A key that admits no cryptographic use right now cannot carry a grant
    // at all, and a key whose material cannot perform what the farm's data needs of it —
    // asking for a data key and opening it again, which no HMAC or asymmetric key does — is a
    // key no farm can be served on. The kind is read with the key service's OWN rule for what
    // a grant on a key may permit ([`kms_store::grant_operation_refusal`]) rather than a
    // second account of key material here.
    let carries_the_farms_operations = GRANT_OPERATIONS
        .iter()
        .all(|operation| kms_store::grant_operation_refusal(key, operation).is_none());
    if !key.is_usable() || !carries_the_farms_operations {
        return Err(FarmKeyRefusal::NotFound(key_not_found(reference)));
    }
    // The grant itself, decided by the authorities in force on the key — the key's own policy,
    // the caller's identity-based policies and the grants on the key — with this service named
    // as the one the request arrives through, so a policy that fences this service out of the
    // key is what refuses the create.
    if kms_authorization::authorize_use(
        caller,
        keys,
        region,
        key,
        kms_authorization::RequestedUse::through_service(
            CREATE_GRANT_OPERATION,
            &via_service(region),
        ),
        // Creating a grant carries no encryption context of its own: the context is what the
        // grant CONSTRAINS, which is judged when the grant is later used.
        None,
        // The call presents no grant token of its own.
        None,
    )
    .is_err()
    {
        return Err(FarmKeyRefusal::AccessDenied(grant_not_permitted()));
    }

    Ok(GrantableKey {
        key_id: key.key_id.clone(),
        key_arn: key.arn.clone(),
    })
}

/// Write the one grant the farm `farm_id` holds on `granted`.
///
/// The key service's grant store is bounded, by the same bounds its own `CreateGrant` keeps:
/// past them no grant can be written, exactly as that operation writes none, so the create is
/// REFUSED rather than served — a farm whose key carries no grant is a farm this service could
/// not reach the key for ([`key_grant_limit_exceeded`]). The same for a platform that refuses
/// the entropy a grant id is drawn from: no grant is taken, so no farm is created, and no
/// predictable id is invented.
fn take_grant(
    keys: &mut kms_store::ComAmazonawsKmsTrentserviceState,
    region: &str,
    farm_id: &str,
    granted: GrantableKey,
) -> Result<(), FarmKeyRefusal> {
    if !keys.has_room_for_another_grant()
        || keys.grants_for_key(region, &granted.key_id).len() >= kms_store::MAX_GRANTS_PER_KEY
    {
        return Err(FarmKeyRefusal::KeyGrantLimit(Box::new(
            key_grant_limit_exceeded(),
        )));
    }
    let Some(grant_id) = kms_store::mint_grant_id() else {
        return Err(FarmKeyRefusal::GrantNotMinted(super::state_unavailable()));
    };
    keys.insert_grant(kms_store::Grant {
        grant_id,
        key_id: granted.key_id,
        key_arn: granted.key_arn,
        region: region.to_string(),
        issuing_account: kms_store::issuing_account_arn(),
        // "If a name was provided in the CreateGrant request, that name is returned. Otherwise
        // this value is null"
        // (`smithy_query(query="doc",shape="GrantListEntry",member="Name")`): no request named
        // this grant, so it carries none.
        name: None,
        creation_date: SystemTime::now(),
        grantee_principal: Some(super::SERVICE_PRINCIPAL.to_string()),
        grantee_service_principal: None,
        // The service that took the permission is the one that gives it back when the farm it
        // was taken for goes ([`retire_farm_key_grant`]).
        retiring_principal: Some(super::SERVICE_PRINCIPAL.to_string()),
        retiring_service_principal: None,
        operations: GRANT_OPERATIONS
            .iter()
            .map(|operation| (*operation).to_string())
            .collect(),
        constraints: Some(GrantConstraints {
            encryption_context_subset: Some(farm_encryption_context(farm_id)),
            ..GrantConstraints::default()
        }),
    });
    Ok(())
}

/// Whether `grant` is the grant this service holds for the farm `farm_id`: one for this
/// service's own service principal, constrained to that farm's data
/// ([`farm_encryption_context`], which names the farm and its account).
fn holds_farm(grant: &kms_store::Grant, farm_id: &str) -> bool {
    grant.grantee_identity() == Some(super::SERVICE_PRINCIPAL)
        && grant
            .constraints
            .as_ref()
            .and_then(|constraints| constraints.encryption_context_subset.as_ref())
            == Some(&farm_encryption_context(farm_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the grant a farm holds is scoped to THAT farm of THAT account — its
    /// encryption-context constraint carries the farm's own id under [`FARM_CONTEXT_KEY`] and
    /// the account the farm belongs to under [`ACCOUNT_CONTEXT_KEY`], and nothing else — and
    /// the grant a delete retires is recognised by exactly that constraint beside this
    /// service's own service principal.
    ///
    /// The rows differ along the farm the grant is for and the Region it was taken in, which is
    /// what two grants on one key differ by.
    #[test]
    fn a_farms_grant_names_that_farm_and_no_other() {
        let rows = [
            ("a farm of the signing region", "us-east-1", "farm-0123456789abcdef0123456789abcdef"),
            ("a farm of another region", "eu-west-1", "farm-fedcba9876543210fedcba9876543210"),
        ];
        for (case, region, farm_id) in rows {
            let context = farm_encryption_context(farm_id);
            let carried = context.get(FARM_CONTEXT_KEY).map(String::as_str);
            assert_eq!(
                carried,
                Some(farm_id),
                "case {case:?}: expected the context entry {FARM_CONTEXT_KEY:?} to carry \
                 {farm_id:?}, got {carried:?}"
            );
            let account = context.get(ACCOUNT_CONTEXT_KEY).map(String::as_str);
            assert_eq!(
                account,
                Some(::engine::emulator_account_id()),
                "case {case:?}: expected the context entry {ACCOUNT_CONTEXT_KEY:?} to carry the \
                 account the farm belongs to, got {account:?}"
            );
            assert_eq!(
                context.len(),
                2,
                "case {case:?}: expected exactly the farm and account entries, got {context:?}"
            );

            let grant = kms_store::Grant {
                grant_id: "a-grant".to_string(),
                key_id: "1234abcd-12ab-34cd-56ef-1234567890ab".to_string(),
                key_arn: "arn:aws:kms:us-east-1:000000000000:key/a-key".to_string(),
                region: region.to_string(),
                issuing_account: kms_store::issuing_account_arn(),
                name: None,
                creation_date: SystemTime::now(),
                grantee_principal: Some(crate::state::SERVICE_PRINCIPAL.to_string()),
                grantee_service_principal: None,
                retiring_principal: Some(crate::state::SERVICE_PRINCIPAL.to_string()),
                retiring_service_principal: None,
                operations: GRANT_OPERATIONS
                    .iter()
                    .map(|operation| (*operation).to_string())
                    .collect(),
                constraints: Some(GrantConstraints {
                    encryption_context_subset: Some(context),
                    ..GrantConstraints::default()
                }),
            };
            assert!(
                holds_farm(&grant, farm_id),
                "case {case:?}: expected the grant to be read as this farm's, got {grant:?}"
            );
            let another = "farm-00000000000000000000000000000000";
            assert!(
                !holds_farm(&grant, another),
                "case {case:?}: expected the grant not to be read as {another}'s, got {grant:?}"
            );
        }
    }

    /// RULE: a farm's grant permits exactly the operations this service performs on the farm's
    /// key and no others, and every one of them is a value the key service's `GrantOperation`
    /// enum declares — which is all a grant may name at all.
    ///
    /// The rows differ along the operation: each one the farm's data needs, and operations of
    /// the same enum a farm needs nothing of (a signing one, a MAC one, one that gives the
    /// permission back, and one that re-wraps a data key), which the grant must NOT carry.
    #[test]
    fn a_farms_grant_permits_exactly_what_the_farm_does_with_the_key() {
        // (case, the operation, whether a farm's grant permits it)
        let rows = [
            ("the derived permissions the farm's resources need", "CreateGrant", true),
            ("opening the farm's data keys", "Decrypt", true),
            ("reading the key's details", "DescribeKey", true),
            ("sealing the farm's data", "Encrypt", true),
            ("asking for the farm's data keys", "GenerateDataKey", true),
            ("signing, which a farm does not do", "Sign", false),
            ("a MAC, which a farm does not take", "GenerateMac", false),
            ("giving the permission back", "RetireGrant", false),
            ("re-wrapping a data key", "ReEncryptFrom", false),
        ];
        for (case, operation, permitted) in rows {
            let carried = GRANT_OPERATIONS.contains(&operation);
            assert_eq!(
                carried, permitted,
                "case {case:?}: expected {operation:?} to be {} by a farm's grant, got \
                 {GRANT_OPERATIONS:?}",
                if permitted { "permitted" } else { "withheld" }
            );
            // Every value named here is one the key service's own enum declares, so a grant can
            // carry it: the order it reports a grant's operations in is that enum's declaration
            // order (`kms_store::GRANT_OPERATION_ORDER`).
            assert!(
                kms_store::GRANT_OPERATION_ORDER.contains(&operation),
                "case {case:?}: expected {operation:?} to be a declared grant operation, got \
                 {:?}",
                kms_store::GRANT_OPERATION_ORDER
            );
        }
        assert_eq!(
            GRANT_OPERATIONS.len(),
            5,
            "case \"the whole set\": expected the five operations a farm's key serves, got \
             {GRANT_OPERATIONS:?}"
        );
    }

    /// RULE: the PATH a call this service makes on a caller's behalf reaches a key by is this
    /// service's endpoint name in the Region the key lives in, while the IDENTITY the grant is
    /// held by is this service's own service principal, which carries no Region.
    ///
    /// The rows differ along that Region.
    #[test]
    fn the_path_carries_the_region_and_the_identity_does_not() {
        for (case, region, expected) in [
            ("the signing region", "us-east-1", "deadline.us-east-1.amazonaws.com"),
            ("another region", "ap-northeast-1", "deadline.ap-northeast-1.amazonaws.com"),
        ] {
            let stated = via_service(region);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert_eq!(
                crate::state::SERVICE_PRINCIPAL,
                "deadline.amazonaws.com",
                "case {case:?}: expected the grantee identity to name no Region"
            );
        }
    }

    /// RULE: the grant lives at the endpoint HOLDING the key — the Region the key's own ARN
    /// names, because a KMS key is regional — and at the Region the request was signed for for
    /// an identifier that carries none or whose Region segment is no Region label.
    ///
    /// The rows differ along the FORM of the identifier and along the Region it carries.
    #[test]
    fn the_grant_lives_where_the_key_lives() {
        let account = ::engine::emulator_account_id();
        let key_id = "1234abcd-12ab-34cd-56ef-1234567890ab";
        let rows: Vec<(&str, String, &str)> = vec![
            ("a bare key id", key_id.to_string(), "us-east-1"),
            (
                "a key ARN of the signing region",
                format!("arn:aws:kms:us-east-1:{account}:key/{key_id}"),
                "us-east-1",
            ),
            (
                "a key ARN of another region",
                format!("arn:aws:kms:ap-south-1:{account}:key/{key_id}"),
                "ap-south-1",
            ),
            (
                "a key ARN whose region is no region label",
                format!("arn:aws:kms:../../etc:{account}:key/{key_id}"),
                "us-east-1",
            ),
        ];
        for (case, identifier, expected) in rows {
            let endpoint = key_endpoint_region("us-east-1", &identifier);
            assert_eq!(
                endpoint, expected,
                "case {case:?}: expected the endpoint region {expected:?}, got {endpoint:?}"
            );
        }
    }

    /// RULE: a key a farm cannot be created on is refused as the key the REQUEST named, whatever
    /// spelling that was — the sentence's fixed text with that value between its halves, and the
    /// same value as the missing resource's id.
    ///
    /// The rows differ along the spelling of the key reference, which is what a caller sends.
    #[test]
    fn a_refused_key_is_named_as_the_request_sent_it() {
        let rows = [
            (
                "a key ARN",
                "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab",
            ),
            ("a bare key id", "1234abcd-12ab-34cd-56ef-1234567890ab"),
            ("an alias", "alias/finance"),
            ("a value that names no key at all", "not-a-key"),
        ];
        for (case, requested) in rows {
            let refusal = key_not_found(requested);
            let expected = format!("The key {requested} could not be found.");
            assert_eq!(
                refusal.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
            assert_eq!(
                (refusal.resource_id.as_str(), refusal.resource_type.as_str()),
                (requested, RESOURCE_TYPE_KMS_KEY),
                "case {case:?}: expected the refused key as the missing resource, got {refusal:?}"
            );
        }
    }
}
