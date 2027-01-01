// SPDX-License-Identifier: CC0-1.0

//! The managed-capability facts this service reports that are not written per
//! request: which cluster statuses a capability can be created and changed in,
//! the identifier and the ARN a capability carries, the version of the capability
//! software Amazon EKS runs for each capability type, and the refusal a cluster
//! that already holds a capability of a type earns.
//!
//! The records themselves — [`CapabilityRecord`] and the change an in-flight
//! update parks on one — stay in the module root beside the other resources of
//! this service.

use super::*;

/// The remaining `CapabilityType` member, beside [`CAPABILITY_TYPE_ACK`] and
/// [`CAPABILITY_TYPE_ARGOCD`]: the one whose capability takes no `configuration`
/// of its own (`smithy_query query="shape" shape="CapabilityType"` is
/// `ACK | ARGOCD | KRO`).
pub const CAPABILITY_TYPE_KRO: &str = "KRO";

/// The sentence `CreateCapability` refuses a `deletePropagationPolicy` outside the
/// modelled `CapabilityDeletePropagationPolicy` value set with
/// (`crate::ops::types::CAPABILITY_DELETE_PROPAGATION_POLICY_VALUES`).
///
/// FIXED TEXT in its entirety, for the same reason
/// [`INVALID_CAPABILITY_TYPE_MESSAGE`] is: the request named no propagation policy
/// this API defines, so there is nothing of this service to name and nothing of the
/// value to echo. HOW the Kubernetes resources a capability manages are handled when
/// it is deleted is a question about the request alone, so it is answered before the
/// cluster the path names is resolved (see
/// [`crate::service::off_enum_member_contract`]).
pub const INVALID_CAPABILITY_DELETE_PROPAGATION_POLICY_MESSAGE: &str =
    "Invalid delete propagation policy";

/// The `ClusterStatus` members a managed capability is created and changed in.
///
/// "When you create a capability, Amazon EKS provisions and manages the
/// infrastructure required to run the capability OUTSIDE of your cluster. This
/// approach reduces operational overhead and preserves cluster resources"
/// (`CreateCapability`): the capability's own infrastructure is not part of the
/// cluster's control plane, so it does not contend with a change that plane is
/// taking. What a capability needs is a control plane that is RUNNING — the
/// cluster is `ACTIVE`, or `UPDATING` because something else about it is being
/// changed, which it serves throughout.
///
/// What is refused is a cluster whose control plane is not serving: one still
/// being provisioned, one whose provisioning failed, one that is pending and one
/// being deleted — for those, no capability of the cluster could run at all. A
/// cluster `RegisterCluster` connected is refused by the connected-cluster gate
/// instead, which precedes this one, because no wait makes such a cluster take
/// the call.
pub const CLUSTER_STATUSES_A_CAPABILITY_IS_MANAGED_IN: &[&str] =
    &[STATUS_ACTIVE, STATUS_UPDATING];

/// The sentence a capability operation refuses a cluster whose control plane is
/// not serving with ([`CLUSTER_STATUSES_A_CAPABILITY_IS_MANAGED_IN`]).
///
/// `doing` is what the call would have done — the variable part that names the
/// operation's own work — beside the cluster and the status it is in, both read
/// from state. The same shape as the add-on family's own refusal
/// ([`cluster_cannot_manage_an_addon`]), because it reports the same thing about
/// the same resource.
#[must_use]
pub fn cluster_cannot_manage_a_capability(cluster_name: &str, status: &str, doing: &str) -> String {
    format!("Cluster {cluster_name} is in {status} status; it cannot {doing}.")
}

/// The version of the capability software Amazon EKS runs for each
/// `CapabilityType`, which is what a capability reports as its `version`: "the
/// version of the capability software that is currently running"
/// (`Capability$version`).
///
/// It is a fact about the capability TYPE rather than about one capability, the
/// way a published add-on version is a fact about the add-on, so it is declared
/// here once and read by every capability that reaches `ACTIVE`. Amazon EKS
/// publishes no API that lists these versions (the service models no
/// `ListCapabilityVersions`, and `CreateCapability` takes no version member), so
/// the capability's version is the one Amazon EKS installed — this table — and
/// nothing a caller supplies can change it.
///
/// One entry per member of the modelled value set
/// (`crate::ops::types::CAPABILITY_TYPE_VALUES`), so a type cannot be left
/// without a version ([`capability_software_version`]).
pub const CAPABILITY_SOFTWARE_VERSIONS: &[(&str, &str)] = &[
    (CAPABILITY_TYPE_ACK, "1.0.0"),
    (CAPABILITY_TYPE_ARGOCD, "1.0.0"),
    (CAPABILITY_TYPE_KRO, "1.0.0"),
];

/// The version [`CAPABILITY_SOFTWARE_VERSIONS`] publishes for `capability_type`.
///
/// A type outside the modelled value set never reaches a capability record — the
/// value set is refused before the create handler runs — so the fallback is the
/// first published version rather than an absent one.
#[must_use]
pub fn capability_software_version(capability_type: &str) -> &'static str {
    CAPABILITY_SOFTWARE_VERSIONS
        .iter()
        .find(|(published_type, _)| *published_type == capability_type)
        .map_or(CAPABILITY_SOFTWARE_VERSIONS[0].1, |(_, version)| *version)
}

/// The sentence `CreateCapability` refuses a second capability of a type the
/// cluster already holds with.
///
/// "You can only create one Capability of each type on a given Amazon EKS
/// cluster" (`CreateCapability`) is a CEILING on the cluster, which is what
/// `ResourceLimitExceededException` reports ("You have encountered a service
/// limit on the specified resource"), not a conflict with the capability that
/// already holds the slot. The only variable part is the capability type the
/// request asked for; the cluster is not named, neither in the sentence nor in
/// the error's `clusterName` member.
#[must_use]
pub fn capability_type_limit_message(capability_type: &str) -> String {
    format!("Capability of type {capability_type} exceeded limit for cluster")
}

/// The sentence `CreateCapability` refuses a create whose `clientRequestToken` the
/// cluster already recorded with.
///
/// `clientRequestToken` is `@idempotencyToken`, and the model says only that much
/// about it ("A unique, case-sensitive identifier that you provide to ensure the
/// idempotency of the request", `CreateCapability$clientRequestToken`). What the
/// capability API does with the token is bind it to the BODY of the create it
/// accepted and compare a later create carrying that token against it, so a second
/// create under a token this cluster already holds is reported as a mismatch of the
/// body rather than answered with the capability the first call produced — including
/// a byte-identical resend, which this API does not absorb.
///
/// FIXED TEXT in its entirety: the sentence states what the service compared and
/// found unequal, and echoes neither the token, nor the capability, nor the cluster
/// (the comparison is of bodies, so no member of either body is named).
pub const CAPABILITY_CLIENT_TOKEN_MISMATCH_MESSAGE: &str =
    "request body mismatch for client token";

/// The sentence a listing of the CAPABILITY API refuses a `nextToken` it did not
/// issue with.
///
/// The wording of a page-token refusal belongs to the API plane that serves the
/// listing, not to the service: the cluster-management plane words its own
/// ([`INVALID_NEXT_TOKEN_MESSAGE`]) and the Kubernetes access-entry plane a third
/// ([`ACCESS_ENTRY_INVALID_NEXT_TOKEN_MESSAGE`]). The capability API states the
/// fault alone, lower-cased and unpunctuated — entirely fixed text, naming neither
/// the listing nor the token the request carried.
pub const CAPABILITY_INVALID_NEXT_TOKEN_MESSAGE: &str = "invalid nextToken";

/// The identifier Amazon EKS puts in the last segment of a capability's ARN, in
/// the `8-4-4-4-12` hex form it publishes there ([`derive_uuid_from_seed`], the
/// one derivation for this service's UUID-shaped identifiers).
///
/// Derived from the capability's own key and its creation instant — so it is
/// distinct per creation, and a capability created again under the same name
/// after a delete carries a different one. It is computed once, when the
/// capability is created, and stored on the record inside its ARN; no read
/// recomputes it.
#[must_use]
pub fn derive_capability_id(
    region: &str,
    cluster_name: &str,
    capability_name: &str,
    created_at: SystemTime,
) -> String {
    let created_nanos = created_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_nanos());
    derive_uuid_from_seed(&format!(
        "{region}/{cluster_name}/{capability_name}/{created_nanos}"
    ))
}

/// The ARN of one managed capability, in the form Amazon EKS publishes:
/// `arn:aws:eks:<region>:<account>:capability/<cluster>/<type>/<name>/<id>`,
/// with the capability type lowercased.
///
/// A capability is a child of its cluster and of the TYPE it was created as, so
/// the resource part names both before the capability's own name and the
/// identifier minted for it ([`derive_capability_id`]) — the same five-part
/// layout every nested Amazon EKS resource ARN takes
/// ([`derive_addon_arn`]). It is computed once, when the capability is created,
/// and stored on the record; no read recomputes it.
#[must_use]
pub fn capability_resource_arn(
    region: &str,
    cluster_name: &str,
    capability_type: &str,
    capability_name: &str,
    resource_id: &str,
) -> String {
    ::engine::emulator_arn(
        "eks",
        region,
        &format!(
            "capability/{cluster_name}/{}/{capability_name}/{resource_id}",
            capability_type.to_ascii_lowercase()
        ),
    )
}

/// The `CapabilityStatus` members a capability whose software is RUNNING in its
/// cluster reports.
///
/// The two it settles in with its software running — `ACTIVE`, "the capability is
/// running and available", and `DEGRADED`, which is running with something wrong —
/// plus the span a change to a running capability takes: "when you update a
/// capability, Amazon EKS applies the changes and may restart capability components
/// as needed" (`UpdateCapability`), so what the capability already put in the cluster
/// is reconciled rather than withdrawn while that change runs.
///
/// The ones it does NOT carry are the ones in which nothing of the capability is
/// running: the span the provisioning runs in, the state a provisioning that never
/// came up is terminal in, and a capability on its way off the cluster.
pub const CAPABILITY_STATUSES_WITH_RUNNING_SOFTWARE: &[&str] = &[
    CAPABILITY_STATUS_ACTIVE,
    // The remaining settled status of the modelled value set, beside `ACTIVE`
    // ([`CAPABILITY_STATUSES_AN_UPDATE_STARTS_FROM`]).
    "DEGRADED",
    CAPABILITY_STATUS_UPDATING,
];

impl CapabilityRecord {
    /// Whether the software this capability runs is on its cluster at `now` — the
    /// question every projection of a capability INTO its cluster asks.
    ///
    /// The status the capability reports at that instant decides it
    /// ([`CAPABILITY_STATUSES_WITH_RUNNING_SOFTWARE`]), read the way every other owed
    /// move of this store is read: once the instant the clock owes this capability its
    /// `ACTIVE` has passed it reports that status whether or not a read has
    /// materialised it ([`CapabilityRecord::materialize_due_transitions`]), and until
    /// then it reports what the call that accepted it left behind.
    #[must_use]
    pub fn software_applied_at(&self, now: SystemTime) -> bool {
        let reported = match self.active_at {
            Some(due) if now >= due => CAPABILITY_STATUS_ACTIVE,
            _ => self.status.as_str(),
        };
        CAPABILITY_STATUSES_WITH_RUNNING_SOFTWARE.contains(&reported)
    }
}
