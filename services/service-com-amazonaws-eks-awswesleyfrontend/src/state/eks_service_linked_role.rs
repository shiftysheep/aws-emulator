// SPDX-License-Identifier: CC0-1.0

//! The ROLE Amazon EKS itself authenticates as, and the access entry a cluster
//! holds for it.
//!
//! Amazon EKS reaches the Kubernetes API of a cluster it manages as an
//! authenticated principal of its own: the service-linked role it assumes in the
//! account, filed under the IAM path reserved for one
//! (`role/aws-service-role/<service principal>/<role name>`).
//!
//! WHERE that grant lives depends on how the cluster authenticates its Kubernetes
//! callers. A cluster that still keeps the `aws-auth` ConfigMap
//! ([`ClusterRecord::authenticates_through_config_map`]) grants it there, so its
//! access-entry slice holds only what the account's own calls filed — the
//! bootstrap grant `CreateCluster` materialises for the principal that called it
//! ([`super::cluster_creator_access`]) and whatever `CreateAccessEntry` writes
//! later. A cluster that relies ONLY on access entries
//! ([`API_ONLY_AUTHENTICATION_MODE`]) has no ConfigMap for that grant to live in,
//! so the grant is an access entry of the cluster like any other, and every
//! reader of the slice reports it.
//!
//! Nothing here mints an IAM role: the role belongs to the account.

use super::*;

/// The name IAM holds Amazon EKS's service-linked role under.
pub const EKS_SERVICE_LINKED_ROLE_NAME: &str = "AWSServiceRoleForAmazonEKS";

/// The ARN of Amazon EKS's service-linked role in this account:
/// `arn:<partition>:iam::<account>:role/aws-service-role/<service
/// principal>/<role name>`.
///
/// IAM files a service-linked role under the service principal of the service it
/// is linked to, which is this service's own [`EKS_SERVICE_PRINCIPAL`]. IAM is
/// global, which is what the empty region renders, and the account is the one
/// this emulator serves — the same account every ARN it mints carries.
pub fn eks_service_linked_role_arn() -> String {
    ::engine::emulator_arn(
        "iam",
        "",
        &format!("role/aws-service-role/{EKS_SERVICE_PRINCIPAL}/{EKS_SERVICE_LINKED_ROLE_NAME}"),
    )
}

/// The access entry a cluster that relies only on access entries holds for
/// [`eks_service_linked_role_arn`], or `None` when that ARN is not a principal an
/// access entry can be filed under ([`parse_iam_principal_arn`]).
///
/// It is an access entry like any other — the same record `CreateAccessEntry`
/// writes and `DescribeAccessEntry` reads — so everything it reports is computed
/// here and STORED: `type` is `STANDARD` (the type of every principal that is not
/// a node), `username` is what that principal authenticates as
/// ([`default_username`]), it carries no Kubernetes groups, and it is granted the
/// one cluster-scoped `cluster-admin` association the service needs to manage the
/// cluster's Kubernetes objects — the same grant the cluster creator's own
/// bootstrap entry carries ([`CLUSTER_ADMIN_ACCESS_POLICY_NAME`]).
pub fn eks_service_linked_role_access_entry(
    region: &str,
    cluster_name: &str,
    now: SystemTime,
) -> Option<AccessEntryRecord> {
    let principal_arn = eks_service_linked_role_arn();
    let principal = parse_iam_principal_arn(&principal_arn)?;
    Some(AccessEntryRecord {
        cluster_name: cluster_name.to_string(),
        arn: access_entry_arn(region, cluster_name, &principal, &principal_arn),
        created_at: now,
        // Nothing has modified the entry: filing it is its last change.
        modified_at: now,
        kubernetes_groups: Vec::new(),
        username: default_username(ACCESS_ENTRY_TYPE_STANDARD, &principal_arn),
        entry_type: ACCESS_ENTRY_TYPE_STANDARD.to_string(),
        tags: BTreeMap::new(),
        // No call carried an idempotency token for this entry: Amazon EKS filed
        // it, not a `CreateAccessEntry` the caller retried.
        client_request_token: None,
        associated_policies: [(
            access_policy_arn(CLUSTER_ADMIN_ACCESS_POLICY_NAME),
            AssociatedPolicyRecord {
                policy_arn: access_policy_arn(CLUSTER_ADMIN_ACCESS_POLICY_NAME),
                scope_type: ACCESS_SCOPE_TYPE_CLUSTER.to_string(),
                namespaces: Vec::new(),
                associated_at: now,
                modified_at: now,
            },
        )]
        .into_iter()
        .collect(),
        // Amazon EKS files this entry for its own service-linked role, not for a
        // capability of the cluster
        // ([`AccessEntryRecord::capability_owner`]).
        capability_owner: None,
        principal_arn,
    })
}

impl ClusterRecord {
    /// Whether Amazon EKS files an access entry for its own service-linked role on
    /// this cluster.
    ///
    /// It does when the cluster relies only on access entries, because then there
    /// is no `aws-auth` ConfigMap for the service's own grant to live in; a
    /// cluster that still keeps the ConfigMap grants it there instead, so no
    /// access entry of that cluster stands for the role. A cluster
    /// `RegisterCluster` connected has no Amazon EKS-managed Kubernetes access at
    /// all ([`ClusterRecord::is_connected`]), so it files none either.
    pub fn files_service_linked_role_access_entry(&self) -> bool {
        !self.is_connected() && !self.authenticates_through_config_map()
    }

    /// File the service-linked role's access entry on this cluster when it owes
    /// one and does not hold it yet.
    ///
    /// Idempotent, and it never overwrites an entry already filed for that
    /// principal: the grant is one entry, so a cluster that holds it is left
    /// exactly as it is. The region the entry's own ARN carries is the one the
    /// cluster's ARN names, so the entry belongs to the same Region as the cluster
    /// it hangs off.
    pub fn file_service_linked_role_access_entry(&mut self, now: SystemTime) {
        if !self.files_service_linked_role_access_entry() {
            return;
        }
        let region = ::service_common::arn::parse(&self.arn)
            .map(|parsed| parsed.region.to_string())
            .unwrap_or_default();
        let Some(entry) = eks_service_linked_role_access_entry(&region, &self.name, now) else {
            return;
        };
        self.access_entries
            .entry(entry.principal_arn.clone())
            .or_insert(entry);
    }
}
