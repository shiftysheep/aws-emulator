// SPDX-License-Identifier: CC0-1.0

//! The KMS key a flow's data is encrypted under, as KMS answers for it: whether the key a
//! create NAMED is one this service may encrypt with, and the standing permission that
//! encryption needs on it.
//!
//! # The rules this module implements
//!
//! `kmsArn` is "the ARN (Amazon Resource Name) of the Key Management Service (KMS) key you
//! provide for encryption"
//! (`smithy_query(query="doc", shape="CreateFlowRequest", member="kmsArn")`), so the value
//! names a KMS KEY — one resource of one account and Region, which this service has to be
//! able to encrypt a flow's data under before it stores a flow that says it will. A value
//! that resolves to no such key therefore gets the modelled `ResourceNotFoundException`
//! (HTTP 404) — "[t]he resource specified in the request … is not found"
//! (`smithy_query(query="shape", shape="ResourceNotFoundException")`) — and nothing is
//! stored, which covers both ways a well-formed `KMSArn` can fail to name a key:
//!
//! * a KEY ARN of this account and Region that KMS holds no key for, and
//! * an ALIAS ARN, which names an alias rather than a key however that alias resolves — the
//!   member takes the ARN of the key itself ([`unusable_kms_arn`]).
//!
//! And a flow whose data is encrypted under a KMS key needs STANDING permission on that key:
//! a flow run asks the key for the data key its output is sealed under, and asks it again to
//! open that data key when the output is read, long after the call that defined the flow has
//! returned. The instrument KMS has for that is a GRANT — "a policy instrument that allows
//! Amazon Web Services principals to use KMS keys in cryptographic operations"
//! (`smithy_query(query="doc", shape="CreateGrant")` in the KMS model) — which is what
//! `kms:ListGrants` reports to a client auditing which principals may use its key, and what
//! such a client revokes to cut the flow off from it. So accepting a flow that names a key
//! leaves AppFlow grantable on that key ([`grant_appflow_use_of_key`]), and a key no flow
//! names any more holds none ([`retire_appflow_use_of_key`]).
//!
//! That grant is RECORDED behaviour rather than modelled — the AppFlow model describes none
//! of it — so what the recorded wire leaves on a flow's key is what the grants below say:
//! their grantees, the operations they permit and the encryption-context constraint that
//! scopes them.
//!
//! WHO the grants are for is this service, under BOTH principals it uses a key as: the
//! service principal and its regional form ([`flow_key_grantees`]). WHAT they permit is what
//! a run does with the key and nothing more ([`FLOW_KEY_GRANT_OPERATIONS`]), and WHICH data
//! they permit it for is this account's flows: each grant carries an encryption-context
//! constraint naming them ([`FLOW_ARN_CONTEXT_KEY`]), so the permission reaches the data keys
//! of a flow of this account and nothing else — "these encryption context constraints allow
//! the permissions in the grant only when the encryption context in the request matches … or
//! includes … the encryption context specified in the constraint"
//! (`smithy_query(query="doc", shape="CreateGrantRequest", member="Constraints")`). None of
//! that is a grant any request could have made — a service principal is not the IAM identity
//! ARN `CreateGrant` takes from a caller
//! (`service_com_amazonaws_kms_trentservice::state::names_a_principal_arn`) — so they are
//! written into the KMS store here, rather than through that operation.
//!
//! Both halves read the KMS store on the SAME shared engine this service's handlers reach
//! their own store through, the way [`super::managed_kms_key`] resolves the key a flow
//! naming none is encrypted under. An engine that hands out no KMS store answers for no key
//! at all: nothing can then say whether a named key exists, so a create AWS serves is not
//! refused for want of a KMS to ask, and no grant is recorded because there is no key to
//! record one on.
//!
//! LOCKING: this takes the KMS store's guard, and a handler may hold this service's own
//! while it does. No KMS operation reads this service's store, so the two can never be taken
//! in opposite orders, and the work done under both is one lookup and one write.

use std::collections::HashMap;
use std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::ops::types::GrantConstraints;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;

/// The encryption-context key the data keys of a flow carry, and so the key of the
/// constraint that scopes AppFlow's grants to this account's flows: the flow is named by its
/// ARN ([`flow_arn_context_value`]). Recorded behaviour, like the grants themselves — see
/// this module's header.
pub const FLOW_ARN_CONTEXT_KEY: &str = "FlowArn";

/// What the grants AppFlow holds on a flow's key permit: the key's DATA operations, which
/// are what a run does with it — it asks the key for the data key the flow's output is
/// sealed under (`GenerateDataKey`), seals data with the key itself (`Encrypt`), and asks
/// the key to open what was sealed under it when the data is read again (`Decrypt`).
///
/// Nothing wider: a grant is a permission on a customer's key, so it names the operations
/// the transfer needs and leaves every other one to the key's policy. Each is a value of
/// the KMS model's `GrantOperation` enum
/// (`smithy_query(query="shape", shape="GrantOperation")` in that model), and an operation
/// the key itself cannot perform is left out ([`permitted_operations`]) — "the operation
/// must be supported on the KMS key"
/// (`smithy_query(query="doc", shape="CreateGrantRequest", member="Operations")`).
pub const FLOW_KEY_GRANT_OPERATIONS: &[&str] = &["Decrypt", "Encrypt", "GenerateDataKey"];

/// The principals AppFlow uses a flow's key as, and so the grantees of the grants it holds
/// on that key: the service principal ([`super::APPFLOW_SERVICE_PRINCIPAL`]) and its
/// REGIONAL form, `<service>.<region>.amazonaws.com`, which names the service in the one
/// Region the flow and its key both answer at.
///
/// The regional form is built from the service principal itself rather than from a second
/// spelling of this service's name, so the two cannot drift.
pub fn flow_key_grantees(region: &str) -> [String; 2] {
    let service = super::APPFLOW_SERVICE_PRINCIPAL
        .split_once('.')
        .map_or(super::APPFLOW_SERVICE_PRINCIPAL, |(service, _)| service);
    [
        super::APPFLOW_SERVICE_PRINCIPAL.to_string(),
        format!("{service}.{region}.amazonaws.com"),
    ]
}

/// Whether `kms_arn` names NO KMS key this service may encrypt a flow's data under at
/// `region`'s endpoint — the question a create that named a key answers before it stores
/// anything (see this module's header).
///
/// `false` when no KMS store on this engine can answer at all: nothing then knows whether
/// the key exists, and a create AWS serves is not refused for want of a KMS to ask.
pub fn unusable_kms_arn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    kms_arn: &str,
) -> bool {
    let Some(state) = kms_store::service_state(engine) else {
        return false;
    };
    // An ALIAS ARN names an alias, which is a pointer to a key rather than the key the
    // member asks for: it is unusable here whatever key it currently resolves to, and
    // repointing it would change which key a stored flow meant.
    if kms_store::names_an_alias(kms_arn) {
        return true;
    }
    let keys = state.lock();
    !matches!(keys.resolve(region, kms_arn), kms_store::KeyRef::Found(_))
}

/// Leave AppFlow grantable on the key `kms_arn` names: one grant per principal this service
/// uses the key as ([`flow_key_grantees`]), permitting what a run does with it
/// ([`FLOW_KEY_GRANT_OPERATIONS`]).
///
/// Idempotent: a key that already carries a grant for one of those principals keeps the
/// grant it has rather than taking a second one, so no number of flows naming one key grows
/// that key's grants — and a grant a client revoked stays revoked for the flows that were
/// already using the key, exactly as revoking it in AWS does.
///
/// Records nothing when the ARN names no key KMS holds, when no KMS store on this engine
/// answers, or when that store is already at the grant bounds its own `CreateGrant` keeps:
/// past them it writes no grant either.
pub fn grant_appflow_use_of_key<Eng: Send + Sync + 'static>(engine: &Eng, kms_arn: &str) {
    let Some(region) = key_region(kms_arn) else {
        return;
    };
    let Some(state) = kms_store::service_state(engine) else {
        return;
    };
    let mut keys = state.lock();
    let Some(key) = granted_key(&keys, &region, kms_arn) else {
        return;
    };
    for principal in flow_key_grantees(&region) {
        if keys
            .grants_for_key(&region, &key.key_id)
            .into_iter()
            .any(|grant| grant.grantee_identity() == Some(principal.as_str()))
        {
            continue;
        }
        // The KMS store is bounded, by the same bounds its own `CreateGrant` keeps: past
        // them no grant is written, exactly as that operation writes none.
        if !keys.has_room_for_another_grant()
            || keys.grants_for_key(&region, &key.key_id).len() >= kms_store::MAX_GRANTS_PER_KEY
        {
            return;
        }
        // A grant id is drawn from the OS CSPRNG, as every KMS grant id is; a platform that
        // refuses entropy leaves no grant rather than a predictable id.
        let Some(grant_id) = kms_store::mint_grant_id() else {
            return;
        };
        keys.insert_grant(kms_store::Grant {
            grant_id,
            key_id: key.key_id.clone(),
            key_arn: key.key_arn.clone(),
            region: region.clone(),
            issuing_account: kms_store::issuing_account_arn(),
            // "If a name was provided in the CreateGrant request, that name is returned.
            // Otherwise this value is null"
            // (`smithy_query(query="doc", shape="GrantListEntry", member="Name")` in the KMS
            // model): no request made this grant, so it carries no name.
            name: None,
            creation_date: SystemTime::now(),
            grantee_principal: Some(principal.clone()),
            grantee_service_principal: None,
            // The service that took the permission is the one that gives it back when no
            // flow uses the key any more ([`retire_appflow_use_of_key`]).
            retiring_principal: Some(principal),
            retiring_service_principal: None,
            operations: key.operations.clone(),
            constraints: Some(GrantConstraints {
                encryption_context_subset: Some(HashMap::from([(
                    FLOW_ARN_CONTEXT_KEY.to_string(),
                    flow_arn_context_value(),
                )])),
                ..GrantConstraints::default()
            }),
        });
    }
}

/// Give back what [`grant_appflow_use_of_key`] took on the key `kms_arn` names: the grants
/// whose grantee is one of the principals this service uses a key as
/// ([`flow_key_grantees`]).
///
/// For the call that leaves no flow encrypted under that key — the permission exists for
/// the flows that use the key, so it goes when the last of them does. A grant a client
/// already revoked is simply not there, and a grant some other principal holds is left
/// alone.
pub fn retire_appflow_use_of_key<Eng: Send + Sync + 'static>(engine: &Eng, kms_arn: &str) {
    let Some(region) = key_region(kms_arn) else {
        return;
    };
    let Some(state) = kms_store::service_state(engine) else {
        return;
    };
    let mut keys = state.lock();
    let Some(key) = granted_key(&keys, &region, kms_arn) else {
        return;
    };
    let grantees = flow_key_grantees(&region);
    let held: Vec<String> = keys
        .grants_for_key(&region, &key.key_id)
        .into_iter()
        .filter(|grant| {
            grant
                .grantee_identity()
                .is_some_and(|grantee| grantees.iter().any(|held| held == grantee))
        })
        .map(|grant| grant.grant_id.clone())
        .collect();
    for grant_id in held {
        keys.remove_grant(&region, &grant_id);
    }
}

/// The value of the [`FLOW_ARN_CONTEXT_KEY`] constraint: ANY flow of this account, named the
/// way the encryption context of a flow's data keys names one — the flow ARN without its
/// `arn:` prefix, with no Region segment and the account's whole `flow/` namespace as the
/// resource.
///
/// Built from the one ARN builder every AppFlow resource ARN comes out of
/// (`::emulator_server::emulator_arn`), so the account it names is this account and the
/// service segment cannot drift from the one a flow's own ARN carries.
fn flow_arn_context_value() -> String {
    let arn = ::emulator_server::emulator_arn("appflow", "", "flow/*");
    arn.strip_prefix("arn:").unwrap_or(&arn).to_string()
}

/// What this service records of the key KMS answered for: the key a grant names, the ARN a
/// grant reader reports it as, and the operations a grant on it may permit.
struct GrantedKey {
    /// The key id, which is what a grant records: a grant names the key it RESOLVED to.
    key_id: String,
    /// That key's ARN, which is what a grant reader reports the grant's key as.
    key_arn: String,
    /// The [`FLOW_KEY_GRANT_OPERATIONS`] this key supports.
    operations: Vec<String>,
}

/// The key `kms_arn` names at `region`'s endpoint, or `None` when KMS answers for no such
/// key — a key a `CreateFlow` refuses before it stores a flow, and a key a later
/// `kms:ScheduleKeyDeletion` may have taken away since.
fn granted_key(
    keys: &kms_store::ComAmazonawsKmsTrentserviceState,
    region: &str,
    kms_arn: &str,
) -> Option<GrantedKey> {
    let kms_store::KeyRef::Found(key) = keys.resolve(region, kms_arn) else {
        return None;
    };
    Some(GrantedKey {
        key_id: key.key_id.clone(),
        key_arn: key.arn.clone(),
        operations: permitted_operations(key),
    })
}

/// The [`FLOW_KEY_GRANT_OPERATIONS`] the key `key` supports, read with KMS's own rule for
/// what a grant on a key may permit
/// (`service_com_amazonaws_kms_trentservice::state::supports_grant_operation`) rather than a
/// second account of key material here — "you cannot create a grant … for an asymmetric KMS
/// key that allows the GenerateDataKey operation"
/// (`smithy_query(query="doc", shape="CreateGrantRequest", member="Operations")`), so an
/// operation the key cannot perform is one no grant on it carries.
fn permitted_operations(key: &kms_store::Cmk) -> Vec<String> {
    FLOW_KEY_GRANT_OPERATIONS
        .iter()
        .filter(|operation| kms_store::supports_grant_operation(key, operation))
        .map(|operation| (*operation).to_string())
        .collect()
}

/// The Region the key `kms_arn` names lives in, which is the Region its grants belong to: a
/// KMS key is a regional resource, so the Region is part of the ARN that addresses it.
///
/// `None` for a value that is no ARN at all, which addresses no key and so no grant.
fn key_region(kms_arn: &str) -> Option<String> {
    ::service_common::arn::parse(kms_arn)
        .map(|arn| arn.region.to_string())
        .filter(|region| !region.is_empty())
}
