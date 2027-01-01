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
//! WHO the grant is for is the SERVICE: the key is used by Amazon EKS's own control plane
//! rather than by the caller that configured it, so the grantee is this service's regional
//! service principal ([`grantee_principal`]) — "if the grantee principal is an Amazon Web
//! Services service, the `GranteePrincipal` field contains an Amazon Web Services service
//! principal"
//! (`smithy_query(query="doc",shape="GrantListEntry",member="GranteePrincipal",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`)
//! — which is also the principal that retires it, so the authorization goes back when the
//! cluster stops using the key. WHAT it permits is what the control
//! plane does with the key for that cluster and nothing more ([`GRANT_OPERATIONS`]), and
//! WHICH requests it permits it for is the cluster: the grant carries a `SourceArn`
//! constraint naming it — "the ARN of an Amazon Web Services resource on behalf of which
//! the request is made … ensures that the principal can use the KMS key only when the
//! request is made on behalf of the specified resource"
//! (`smithy_query(query="doc",shape="GrantConstraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
//! which is also the constraint a grant for a service principal requires ("when you specify
//! a `GranteeServicePrincipal`, you must also specify a `SourceArn` grant constraint. In
//! addition, you must specify either a `RetiringPrincipal` or a
//! `RetiringServicePrincipal`"). It is confined further by the encryption CONTEXT those
//! operations carry ([`ENCRYPTION_CONTEXT_KEY`]), so the grant permits the control plane's
//! use of the key and not every use a holder of it could make.
//!
//! WHICH CLUSTER a key's grant belongs to is readable from the grant itself: it carries the
//! `Name` Amazon EKS gives it, this service's fixed prefix followed by the cluster's own
//! name ([`grant_name`]). `Name` is "a friendly name for the grant" a key owner reading
//! `kms:ListGrants` identifies it by, so a key carrying grants for several clusters says
//! which grant is whose without resolving any `SourceArn`.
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

use std::collections::HashMap;
use std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::ops::types::GrantConstraints;
use ::service_com_amazonaws_kms_trentservice::state as kms_store;

/// The principal the grant is for: the regional service principal Amazon EKS's control
/// plane reaches AWS KMS as, `eks.<region>.amazonaws.com`.
///
/// The key is used by the SERVICE rather than by the caller that configured it — its API
/// server asks the key to encrypt and decrypt a Secret's data key long after the
/// configuring request returned — and the identity AWS KMS reports such a holder by is a
/// service principal: "if the grantee principal is an Amazon Web Services service, the
/// `GranteePrincipal` field contains an Amazon Web Services service principal"
/// (`GrantListEntry$GranteePrincipal`). `region` is the Region the cluster and its key live
/// in, because the endpoint the control plane reaches that key through is the regional one.
#[must_use]
pub fn grantee_principal(region: &str) -> String {
    format!("{}.{region}.amazonaws.com", super::ARN_NAMESPACE)
}

/// The fixed prefix of the `Name` Amazon EKS gives the grant it takes for a cluster.
pub const GRANT_NAME_PREFIX: &str = "eks-grant-";

/// The `Name` the grant taken for the cluster `cluster_name` carries: [`GRANT_NAME_PREFIX`]
/// followed by that cluster's own name.
///
/// A cluster name is alphanumeric with hyphens and underscores and at most 100 characters
/// (`smithy_query(query="doc",shape="CreateClusterRequest",member="name")`), so every name
/// a cluster can carry already sits inside `GrantNameType`'s own grammar
/// (`^[a-zA-Z0-9:/_-]+$`, length 1..256) under this prefix: nothing is replaced or clipped.
#[must_use]
pub fn grant_name(cluster_name: &str) -> String {
    format!("{GRANT_NAME_PREFIX}{cluster_name}")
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

/// The encryption-context key the cryptographic operations a cluster's control plane
/// performs on its secrets carry: AWS's own `aws:eks:` namespace, which no caller can set,
/// so the context says the request was made for an Amazon EKS cluster rather than by
/// anyone who holds the grant.
///
/// The grant is constrained by it (`GrantConstraints$EncryptionContextEquals`, "allow the
/// permissions in the grant only when the encryption context in the request is the same as
/// (`EncryptionContextEquals`) … the encryption context specified in the constraint"): the
/// control plane performs every one of those operations under exactly this context, so
/// the key may be used under this grant only by them and not by a bare
/// `Decrypt` of the cluster's ciphertext.
pub const ENCRYPTION_CONTEXT_KEY: &str = "aws:eks:context";

/// Bring the grants AWS KMS holds for the cluster `cluster_arn` into line with the key
/// `key_reference` names: one grant on that key, and none anywhere else.
///
/// `region` is the Region the cluster lives in, which is the Region its key answers at and
/// so the Region the grant belongs to. `cluster_name` is that cluster's own name, which is
/// what the grant is NAMED for ([`grant_name`]). `key_reference` is the `Provider$keyArn`
/// the cluster HOLDS — "Amazon Resource Name (ARN) or alias of the KMS key", resolved in KMS's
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
    cluster_name: &str,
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

    // What this cluster already holds. A grant is recognised by what it SAYS — this
    // service's own principal, made on behalf of this cluster — rather than by an id this
    // service would have to remember, so one cluster holds one grant whichever call took
    // it, and a grant a key owner revoked stays revoked.
    let held: Vec<(String, String)> = keys
        .grants_in(region)
        .into_iter()
        .filter(|grant| grants_this_cluster(grant, region, cluster_arn))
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
    let principal = grantee_principal(region);
    keys.insert_grant(kms_store::Grant {
        grant_id,
        key_id: key.key_id,
        key_arn: key.key_arn,
        region: region.to_string(),
        issuing_account: kms_store::issuing_account_arn(),
        // The grant is NAMED for the cluster it was taken for ([`grant_name`]), which is
        // what a key owner reading `kms:ListGrants` tells one cluster's grant from
        // another's by.
        name: Some(grant_name(cluster_name)),
        creation_date: SystemTime::now(),
        // The grantee is the service principal the control plane reaches the key as,
        // which is what a grant reader reports as the grant's `GranteePrincipal` ("if the
        // grantee principal is an Amazon Web Services service, the `GranteePrincipal`
        // field contains an Amazon Web Services service principal"), and the principal
        // that takes an authorization is the one that gives it back.
        grantee_principal: Some(principal.clone()),
        grantee_service_principal: None,
        retiring_principal: Some(principal),
        retiring_service_principal: None,
        operations: key.operations,
        constraints: Some(GrantConstraints {
            source_arn: Some(cluster_arn.to_string()),
            // And the context those operations carry, which is the cluster they are
            // performed for ([`ENCRYPTION_CONTEXT_KEY`]).
            encryption_context_equals: Some(HashMap::from([(
                ENCRYPTION_CONTEXT_KEY.to_string(),
                cluster_arn.to_string(),
            )])),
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
/// the principal this service reaches the key as, made on behalf of that cluster.
///
/// The grantee is read as the grant's grantee IDENTITY
/// (`service_com_amazonaws_kms_trentservice::state::Grant::grantee_identity`), the same
/// reading a client filtering `kms:ListGrants` by grantee is answered under, so what this
/// recognises and what a key owner sees cannot disagree.
fn grants_this_cluster(grant: &kms_store::Grant, region: &str, cluster_arn: &str) -> bool {
    grant.grantee_identity() == Some(grantee_principal(region).as_str())
        && grant
            .constraints
            .as_ref()
            .and_then(|constraints| constraints.source_arn.as_deref())
            == Some(cluster_arn)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `name` is a `GrantNameType`: 1 to 256 characters of `^[a-zA-Z0-9:/_-]+$`
    /// (`smithy_query(query="shape",shape="GrantNameType",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
    fn is_grant_name(name: &str) -> bool {
        (1..=256).contains(&name.chars().count())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '/' | '_' | '-'))
    }

    /// RULE: the grant a cluster holds on its key is NAMED for that cluster — this
    /// service's fixed prefix followed by the cluster's own name, and nothing else — and
    /// that name is one AWS KMS accepts.
    ///
    /// The rows span what a cluster name may be
    /// (`smithy_query(query="doc",shape="CreateClusterRequest",member="name")`: alphanumeric,
    /// hyphens and underscores, starting alphanumeric, at most 100 characters): the shortest
    /// name there is, hyphenated and underscored names, one that is all digits, one that
    /// carries the prefix itself, and the longest name a cluster can have.
    #[test]
    fn a_clusters_grant_is_named_for_that_cluster() {
        let longest = "c".repeat(100);
        let rows: &[(&str, &str)] = &[
            ("the shortest name", "a"),
            ("a hyphenated name", "prod-cluster-1"),
            ("an underscored name", "prod_cluster_1"),
            ("digits only", "20261230"),
            ("mixed case", "ProdCluster"),
            ("a name carrying the prefix itself", "eks-grant-eks-grant"),
            ("the longest name a cluster can have", longest.as_str()),
        ];

        for (case, cluster) in rows {
            let named = grant_name(cluster);
            assert_eq!(
                named,
                format!("{GRANT_NAME_PREFIX}{cluster}"),
                "case {case:?}: expected the prefix then the cluster's own name, \
                 got {named:?}"
            );
            assert!(
                named.starts_with(GRANT_NAME_PREFIX)
                    && named[GRANT_NAME_PREFIX.len()..] == **cluster,
                "case {case:?}: the cluster's name must be readable out of the grant's \
                 name, got {named:?}"
            );
            assert!(
                is_grant_name(&named),
                "case {case:?}: the grant's name must be one AWS KMS accepts, got {named:?}"
            );
        }
    }

    /// RULE: the grant is held by the service principal Amazon EKS's control plane reaches
    /// AWS KMS as in the cluster's own Region — this service's own ARN namespace under that
    /// Region's `amazonaws.com` label — so the grantee follows the Region the key answers
    /// at rather than being fixed to one.
    ///
    /// The rows span the Region partitions a cluster can live in: the two the default
    /// endpoints are served from, one on the other side of the world, and a Region label
    /// longer than the usual three segments.
    #[test]
    fn the_grant_is_held_by_this_services_regional_principal() {
        for region in ["us-west-2", "us-east-1", "ap-southeast-4", "us-gov-west-1"] {
            let stated = grantee_principal(region);
            assert_eq!(
                stated,
                format!("{}.{region}.amazonaws.com", super::super::ARN_NAMESPACE),
                "case {region:?}: expected this service's regional principal, \
                 got {stated:?}"
            );
            // It is a SERVICE principal, not a role of the account: nothing of an ARN is
            // in it.
            assert!(
                !stated.contains("arn:") && !stated.contains(':'),
                "case {region:?}: a service principal is a DNS name, got {stated:?}"
            );
        }
    }
}
