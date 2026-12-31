// SPDX-License-Identifier: CC0-1.0

//! The KMS grant a cluster whose Kubernetes secrets are encrypted holds on the key they
//! are encrypted under — the ONE statement of that rule, so every call that leaves a
//! cluster encrypted (or stops it being) records the same thing in AWS KMS.
//!
//! `EncryptionConfig$provider` names the "Key Management Service (KMS) key" a cluster's
//! secrets are encrypted with. The control plane does not use that key as the CALLER that
//! configured it: its API server asks the key to encrypt a Secret when one is written and
//! to decrypt it whenever it is read, long after the configuring request returned. The
//! service therefore needs its own authorization on the key, and the instrument AWS KMS
//! has for that is a GRANT — "a policy instrument that allows Amazon Web Services
//! principals to use KMS keys in cryptographic operations"
//! (`smithy_query(query="doc",shape="CreateGrant",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
//! That grant is the only observable binding between a cluster and its key: it is what
//! `kms:ListGrants` reports, what a key inventory reads a key's dependants from, and what
//! a key owner revokes to take the key away from the cluster.
//!
//! So the grant follows the configuration:
//!
//! * a cluster whose secrets are encrypted under a key holds exactly ONE grant on that
//!   key, whichever call left it so — the create that asked for it, or the association
//!   that enabled it on a running cluster;
//! * a cluster that encrypts nothing, and a cluster that is gone, hold none.
//!
//! WHO the grant is for is the role Amazon EKS acts as in the account
//! ([`grantee_principal`]): the control plane using the key is this service's, and the
//! identity it authenticates as in the account is its service-linked role, which is also
//! the principal that retires the grant, so the authorization goes back when the cluster
//! stops using the key. WHAT it permits is what the control
//! plane does with the key for that cluster and nothing more ([`GRANT_OPERATIONS`]), and
//! WHICH requests it permits it for is the cluster: the grant carries a `SourceArn`
//! constraint naming it — "the ARN of an Amazon Web Services resource on behalf of which
//! the request is made … ensures that the principal can use the KMS key only when the
//! request is made on behalf of the specified resource"
//! (`smithy_query(query="doc",shape="GrantConstraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
//! which is also the constraint a grantee SERVICE principal requires.
//!
//! The grant is written in the AWS KMS service's own store, reached through the SAME
//! shared engine this service's handlers reach their own store through — the store
//! `kms:CreateGrant` writes and `kms:ListGrants`, `kms:ListRetirableGrants` and
//! `kms:RevokeGrant` report and move. An engine handing out no KMS store records
//! nothing: there is no AWS KMS to hold a grant, and the cluster is created either way,
//! exactly as the key's EXISTENCE is left to KMS rather than checked here
//! ([`super::cluster_validation::encryption_config_key_arn`]).
//!
//! LOCKING: this takes the KMS store's guard and nothing else. No KMS operation reads
//! this service's store, so the two can never be taken in opposite orders, and the work
//! done under it is one lookup and one write. Call it with this service's own guard
//! released.

use std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::ops::types::GrantConstraints;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;

/// The principal the grant is for: the role Amazon EKS itself authenticates as in this
/// account ([`super::eks_service_linked_role_arn`]).
///
/// The key is used by the service rather than by the caller that configured it, and the
/// identity this service acts as in the account is its service-linked role — the one every
/// other thing Amazon EKS does in the account on its own behalf is done as
/// ([`super::eks_service_linked_role`]), so the authorization it holds on a customer's key
/// is held by that same role and not by a second identity invented here. The role belongs
/// to the account, so the grantee of this grant is an identity a key owner reading
/// `kms:ListGrants` can look up.
pub fn grantee_principal() -> String {
    super::eks_service_linked_role_arn()
}

/// What the grant permits, which is what the control plane does with the key for an
/// encrypted cluster: it asks the key to encrypt a Secret's data key as one is written
/// (`Encrypt`), asks it to decrypt that data key whenever the Secret is read (`Decrypt`),
/// and reads the key's own metadata to tell whether it can still be used at all
/// (`DescribeKey`).
///
/// Nothing wider: a grant is an authorization on a customer's key, so it names the
/// operations the control plane needs and leaves every other one to the key's policy.
/// Each is a value of the KMS model's `GrantOperation` enum
/// (`smithy_query(query="shape",shape="GrantOperation",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
/// and an operation the key cannot perform is left out ([`permitted_operations`]) — "the
/// operation must be supported on the KMS key"
/// (`smithy_query(query="doc",shape="CreateGrantRequest",member="Operations",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
pub const GRANT_OPERATIONS: &[&str] = &["Decrypt", "DescribeKey", "Encrypt"];

/// Bring the grants AWS KMS holds for the cluster `cluster_arn` into line with the key
/// `key_reference` names: one grant on that key, and none anywhere else.
///
/// `region` is the Region the cluster lives in, which is the Region its key answers at and
/// so the Region the grant belongs to. `key_reference` is the `Provider$keyArn` the
/// cluster HOLDS — "Amazon Resource Name (ARN) or alias of the KMS key", resolved in KMS's
/// own store so a grant names the key the reference resolved to rather than the alias that
/// named it — and `None` for a cluster whose secrets are not encrypted and for one that no
/// longer exists.
///
/// Idempotent: a call that leaves the cluster encrypted under the key it was already
/// encrypted under keeps the grant it already holds rather than taking a second one, so no
/// sequence of calls grows the key's grants.
pub fn settle_cluster_grant<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    cluster_arn: &str,
    key_reference: Option<&str>,
) {
    let Some(state) = kms_store::service_state(engine) else {
        return;
    };
    let mut keys = state.lock();

    // The key the cluster's secrets are encrypted under, as AWS KMS answers for it. A
    // reference KMS resolves no key for leaves everything as it is: nothing is known about
    // the cluster's key, so no authorization is taken and none is given back — the same
    // reading that leaves the key's existence to KMS.
    let encrypting = match key_reference {
        Some(reference) => match keys.resolve(region, reference) {
            kms_store::KeyRef::Found(key) => Some(EncryptingKey {
                key_id: key.key_id.clone(),
                key_arn: key.arn.clone(),
                operations: permitted_operations(key),
            }),
            kms_store::KeyRef::NotFound
            | kms_store::KeyRef::MalformedArn
            | kms_store::KeyRef::UnauthorizedAccount => return,
        },
        None => None,
    };

    // What this cluster already holds. A grant is recognised by what it SAYS — the role
    // this service acts as, made on behalf of this cluster — rather than by an id this
    // service would have to remember, so one cluster holds one grant whichever call took
    // it, and a grant a key owner revoked stays revoked.
    let held: Vec<(String, String)> = keys
        .grants_in(region)
        .into_iter()
        .filter(|grant| grants_this_cluster(grant, cluster_arn))
        .map(|grant| (grant.grant_id.clone(), grant.key_id.clone()))
        .collect();
    let mut on_the_live_key = false;
    for (grant_id, key_id) in held {
        if encrypting.as_ref().is_some_and(|key| key.key_id == key_id) {
            on_the_live_key = true;
        } else {
            // The cluster's secrets are no longer encrypted under this key — the cluster
            // is gone, or it encrypts nothing — so the authorization it gave the service
            // goes back.
            keys.remove_grant(region, &grant_id);
        }
    }

    let Some(key) = encrypting else {
        return;
    };
    if on_the_live_key {
        return;
    }
    // The KMS store is bounded, by the same bounds its own `CreateGrant` keeps: past them
    // no grant is written, exactly as that operation writes none.
    if !keys.has_room_for_another_grant()
        || keys.grants_for_key(region, &key.key_id).len() >= kms_store::MAX_GRANTS_PER_KEY
    {
        return;
    }
    // A grant id is drawn from the OS CSPRNG, as every KMS grant id is; a platform that
    // refuses entropy leaves no grant rather than a predictable id.
    let Some(grant_id) = kms_store::mint_grant_id() else {
        return;
    };
    let principal = grantee_principal();
    keys.insert_grant(kms_store::Grant {
        grant_id,
        key_id: key.key_id,
        key_arn: key.key_arn,
        region: region.to_string(),
        issuing_account: kms_store::issuing_account_arn(),
        // "If a name was provided in the CreateGrant request, that name is returned.
        // Otherwise this value is null"
        // (`GrantListEntry$Name`): no request made this grant, so it carries no name.
        name: None,
        creation_date: SystemTime::now(),
        // The grantee is the role this service acts as in the account, and the principal
        // that takes an authorization is the one that gives it back.
        grantee_principal: Some(principal.clone()),
        grantee_service_principal: None,
        retiring_principal: Some(principal),
        retiring_service_principal: None,
        operations: key.operations,
        constraints: Some(GrantConstraints {
            source_arn: Some(cluster_arn.to_string()),
            ..GrantConstraints::default()
        }),
    });
}

/// The key a cluster's secrets are encrypted under, as AWS KMS answered for it.
struct EncryptingKey {
    /// The key id of the KMS key, which is what a grant records: a grant names the key it
    /// RESOLVED to, so repointing an alias moves no grant.
    key_id: String,
    /// That key's ARN, which is what a grant reader reports the grant's key as.
    key_arn: String,
    /// The operations this key can carry of the ones the control plane needs
    /// ([`permitted_operations`]).
    operations: Vec<String>,
}

/// The [`GRANT_OPERATIONS`] the key `key` supports, read with KMS's own rule for what a
/// grant on a key may permit
/// (`service_com_amazonaws_kms_trentservice::state::supports_grant_operation`) rather than
/// a second account of key material here, so an operation the key cannot perform is one no
/// grant on it carries.
fn permitted_operations(key: &kms_store::Cmk) -> Vec<String> {
    GRANT_OPERATIONS
        .iter()
        .filter(|operation| kms_store::supports_grant_operation(key, operation))
        .map(|operation| (*operation).to_string())
        .collect()
}

/// Whether `grant` is the grant the service holds for the cluster `cluster_arn`: one for
/// the role this service acts as, made on behalf of that cluster.
fn grants_this_cluster(grant: &kms_store::Grant, cluster_arn: &str) -> bool {
    grant.grantee_principal.as_deref() == Some(grantee_principal().as_str())
        && grant
            .constraints
            .as_ref()
            .and_then(|constraints| constraints.source_arn.as_deref())
            == Some(cluster_arn)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the grant on a cluster's key is held by the role Amazon EKS acts as in the
    /// account, which is the SAME role every other thing this service does on its own
    /// behalf is done as — read from the one place that role is named rather than spelled
    /// out a second time here.
    #[test]
    fn the_grant_is_held_by_the_role_this_service_acts_as() {
        let stated = grantee_principal();
        assert_eq!(
            stated,
            super::super::eks_service_linked_role_arn(),
            "expected the service-linked role, got {stated:?}"
        );
        assert!(
            stated.contains(super::super::EKS_SERVICE_LINKED_ROLE_NAME),
            "expected the role Amazon EKS is linked to, got {stated:?}"
        );
    }
}
