// SPDX-License-Identifier: CC0-1.0

//! The cluster access Amazon EKS grants the IAM role a managed capability RUNS AS.
//!
//! A capability's `roleArn` is "the IAM role that the capability uses to interact
//! with Amazon Web Services services" (`CreateCapabilityRequest$roleArn`), and the
//! capability's software runs against the cluster's own Kubernetes API as that role
//! — so Amazon EKS files a cluster access entry for it as part of creating the
//! capability, and the cluster's access-entry readers (`ListAccessEntries`,
//! `DescribeAccessEntry`, `ListAssociatedAccessPolicies`) report it beside the one
//! the cluster's creator holds ([`cluster_creator_access_entry`]).
//!
//! The grant FOLLOWS the capability: a capability whose `roleArn` is swapped moves
//! the grant to the new role, and a capability that is deleted takes its grant with
//! it. That is reconciled from the capability records the control plane holds
//! ([`ComAmazonawsEksAwswesleyfrontendState::reconcile_capability_access_entries`])
//! rather than written in three places, so what a cluster grants cannot disagree
//! with the capabilities it holds.
//!
//! Nothing here is keyed to the authentication mode, for the same reason the
//! creator's entry is not: what Amazon EKS materialises is an access entry like any
//! other, and the access-entry API is what refuses a cluster that does not serve it.

use super::*;

/// The access policy Amazon EKS associates to a capability role's access entry, per
/// `CapabilityType`.
///
/// Each is a policy this service PUBLISHES for that capability
/// ([`ACCESS_POLICY_NAMES`], the catalogue `ListAccessPolicies` reports), so the
/// association a caller reads back names a policy it could have associated itself:
/// the AWS Controllers for Kubernetes policy for an `ACK` capability, the
/// cluster-scoped Argo CD policy for an `ARGOCD` one — cluster-scoped because the
/// grant is the capability's access to the whole cluster rather than to namespaces a
/// caller named — and the Kube Resource Orchestrator policy for a `KRO` one.
///
/// One entry per member of the modelled value set
/// (`crate::ops::types::CAPABILITY_TYPE_VALUES`), so no capability type is left
/// without a policy.
pub const CAPABILITY_ACCESS_POLICIES: &[(&str, &str)] = &[
    (CAPABILITY_TYPE_ACK, "AmazonEKSACKPolicy"),
    (CAPABILITY_TYPE_ARGOCD, "AmazonEKSArgoCDClusterPolicy"),
    (CAPABILITY_TYPE_KRO, "AmazonEKSKROPolicy"),
];

/// The access policy [`CAPABILITY_ACCESS_POLICIES`] publishes for `capability_type`,
/// and `None` for a type this API defines no capability of — which no stored
/// capability carries, because the value set is refused before a create handler runs.
#[must_use]
pub fn capability_access_policy(capability_type: &str) -> Option<&'static str> {
    CAPABILITY_ACCESS_POLICIES
        .iter()
        .find(|(published_type, _)| *published_type == capability_type)
        .map(|(_, policy)| *policy)
}

/// The access entry Amazon EKS files for the role the capability `capability_name`
/// of `cluster_name` runs as, with the one association its capability type is
/// granted.
///
/// `None` when the role is not an IAM user or role ARN — an access entry is keyed by
/// such a principal and nothing else ([`parse_iam_principal_arn`]) — so there is
/// nothing to file for a value naming anything else.
///
/// Everything the entry reports is computed here and stored, exactly as
/// `CreateAccessEntry` stores what it wrote: `type` is `STANDARD` (the type every IAM
/// principal that is not a node gets), `username` is the one Amazon EKS fills in for
/// that type ([`default_username`]), and the entry is given no Kubernetes groups —
/// the capability is granted the access policy its type publishes instead of a group
/// binding.
#[must_use]
pub fn capability_access_entry(
    region: &str,
    cluster_name: &str,
    capability_name: &str,
    capability_type: &str,
    role_arn: &str,
    now: SystemTime,
) -> Option<AccessEntryRecord> {
    let principal = parse_iam_principal_arn(role_arn)?;
    let associated_policies = capability_access_policy(capability_type)
        .map(|policy| {
            (
                access_policy_arn(policy),
                AssociatedPolicyRecord {
                    policy_arn: access_policy_arn(policy),
                    // The capability runs against the whole cluster, so the
                    // association is cluster-scoped and names no namespace.
                    scope_type: ACCESS_SCOPE_TYPE_CLUSTER.to_string(),
                    namespaces: Vec::new(),
                    associated_at: now,
                    modified_at: now,
                },
            )
        })
        .into_iter()
        .collect();
    Some(AccessEntryRecord {
        cluster_name: cluster_name.to_string(),
        principal_arn: role_arn.to_string(),
        arn: access_entry_arn(region, cluster_name, &principal, role_arn),
        created_at: now,
        // Nothing has modified the entry: the grant that filed it is its last change.
        modified_at: now,
        kubernetes_groups: Vec::new(),
        username: default_username(ACCESS_ENTRY_TYPE_STANDARD, role_arn),
        entry_type: ACCESS_ENTRY_TYPE_STANDARD.to_string(),
        tags: BTreeMap::new(),
        // No call carried an idempotency token for this entry: Amazon EKS filed it,
        // not a `CreateAccessEntry` the caller retried.
        client_request_token: None,
        associated_policies,
        capability_owner: Some(capability_name.to_string()),
    })
}

/// One capability of a cluster, as the reconcile below reads it: the capability's
/// name, the `CapabilityType` it was created as, and the role it runs as.
type GrantedCapability = (String, String, String);

impl ComAmazonawsEksAwswesleyfrontendState {
    /// Bring the access entries Amazon EKS grants a cluster's capability roles back
    /// in line with the capabilities the control plane holds: file the entry a
    /// capability's current `roleArn` is owed, and take back the one a capability no
    /// longer runs as.
    ///
    /// Controller work the control plane owes continuously rather than a write one
    /// request makes: what it converges to is decided by the capability records
    /// already stored, so it was owed at this instant whether or not anybody called,
    /// and two callers read the same cluster. The capability operations run it as
    /// they accept a call — the grant a create is owed is not owed a span later — and
    /// [`Self::materialize_due_transitions`] runs it for the role swap an
    /// asynchronous `UpdateCapability` writes when the clock completes it.
    ///
    /// Only the entries Amazon EKS filed for a capability are reconciled
    /// ([`AccessEntryRecord::capability_owner`]): an entry a caller created for the
    /// same principal is the caller's, so it is neither re-filed nor taken away, and
    /// a capability whose role already holds one is granted nothing further.
    pub fn reconcile_capability_access_entries(&mut self, now: SystemTime) {
        let granted: Vec<((String, String), Vec<GrantedCapability>)> = self
            .clusters
            .keys()
            .map(|key| {
                (
                    key.clone(),
                    self.capabilities_of(&key.0, &key.1)
                        .map(|capability| {
                            (
                                capability.capability_name.clone(),
                                capability.r#type.clone(),
                                capability.role_arn.clone(),
                            )
                        })
                        .collect(),
                )
            })
            .collect();
        for (key, capabilities) in granted {
            let Some(cluster) = self.clusters.get_mut(&key) else {
                continue;
            };
            // An entry filed for a capability that no longer holds it — one deleted,
            // or one whose role has been swapped — is a grant the cluster no longer
            // owes.
            cluster.access_entries.retain(|principal, entry| {
                entry.capability_owner.as_deref().is_none_or(|owner| {
                    capabilities
                        .iter()
                        .any(|(name, _, role_arn)| name == owner && role_arn == principal)
                })
            });
            for (capability_name, capability_type, role_arn) in &capabilities {
                if cluster.access_entries.contains_key(role_arn) {
                    continue;
                }
                if cluster.access_entries.len() >= MAX_ACCESS_ENTRIES_PER_CLUSTER {
                    // The store's own ceiling, reached only by a cluster a caller has
                    // filled with entries of its own: the capability then runs with no
                    // cluster access, which is worth saying rather than passing over in
                    // silence.
                    ::tracing::warn!(
                        cluster = %key.1,
                        capability = %capability_name,
                        "the cluster holds as many access entries as it may, so the \
                         capability's role was granted none"
                    );
                    continue;
                }
                let Some(entry) = capability_access_entry(
                    &key.0,
                    &key.1,
                    capability_name,
                    capability_type,
                    role_arn,
                    now,
                ) else {
                    continue;
                };
                cluster.access_entries.insert(role_arn.clone(), entry);
            }
        }
    }
}
