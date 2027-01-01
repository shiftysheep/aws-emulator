// SPDX-License-Identifier: CC0-1.0

//! Container associations, as persisted, and every projection from one onto a
//! modelled shape.
//!
//! A container association is a resource of its own: it is created, read,
//! updated, deleted and listed by its own `…ContainerAssociation` operations,
//! and `CreateContainerAssociationResponse$ContainerAssociationArn` names it, so
//! its ARN carries its own resource type
//! ([`ARN_TYPE_CONTAINER_ASSOCIATION`]) and its own name space.
//!
//! What the association HOLDS is the monitoring configuration a caller gave it —
//! "each configuration specifies an Amazon ECS or Amazon EKS cluster to monitor
//! and optional attribute filters to narrow which containers are tracked"
//! (`CreateContainerAssociationRequest$ContainerMonitoringConfigurations`). The
//! clusters themselves are the container services' resources, not this
//! service's: this store holds the reference and reports the association's own
//! status, and how many container addresses have been resolved is read from what
//! this emulator has actually resolved ([`ContainerAssociationRecord::resolved_cidr_count`]).

use std::time::{Duration, SystemTime};

use super::{as_date_time, ComAmazonawsNetworkfirewallNetworkfirewall20201112State};
use crate::ops::types::{
    ContainerAssociationSummary, ContainerMonitoringConfiguration, DescribeContainerAssociationOutput,
    Tag,
};

/// The ARN resource type a container association carries
/// (`container-association/<name>`), the type its own ARN names and the one a
/// reference to it may carry.
pub const ARN_TYPE_CONTAINER_ASSOCIATION: &str = "container-association";

/// `arn:aws:network-firewall:<region>:<account>:container-association/<name>`,
/// the ARN of the container association `name`
/// ([`ARN_TYPE_CONTAINER_ASSOCIATION`]).
pub fn container_association_arn(region: &str, name: &str) -> String {
    emulator_server::emulator_arn(
        super::ARN_NAMESPACE,
        region,
        &format!("{ARN_TYPE_CONTAINER_ASSOCIATION}/{name}"),
    )
}

/// The listing kind
/// [`ListContainerAssociations`](crate::ops::list_container_associations) stamps
/// on its cursors. See [`super::PAGE_KIND_FIREWALLS`].
pub const PAGE_KIND_CONTAINER_ASSOCIATIONS: &str = "container-associations";

/// How many container associations this emulator keeps. See
/// [`super::MAX_STORED_FIREWALLS`].
pub const MAX_STORED_CONTAINER_ASSOCIATIONS: usize = 1_000;

/// `ContainerAssociationStatus` members
/// (`smithy_query(query="shape",shape="ContainerAssociationStatus")`).
pub const CONTAINER_ASSOCIATION_ACTIVE: &str = "ACTIVE";
/// See [`CONTAINER_ASSOCIATION_ACTIVE`].
pub const CONTAINER_ASSOCIATION_CREATING: &str = "CREATING";
/// See [`CONTAINER_ASSOCIATION_ACTIVE`].
pub const CONTAINER_ASSOCIATION_UPDATING: &str = "UPDATING";
/// See [`CONTAINER_ASSOCIATION_ACTIVE`].
pub const CONTAINER_ASSOCIATION_DELETING: &str = "DELETING";

/// `ContainerMonitoringType` members
/// (`smithy_query(query="shape",shape="ContainerMonitoringType")`): "ECS -
/// Amazon Elastic Container Service", "EKS - Amazon Elastic Kubernetes Service"
/// (`CreateContainerAssociationRequest$Type`).
pub const MONITORING_TYPE_ECS: &str = "ECS";
/// See [`MONITORING_TYPE_ECS`].
pub const MONITORING_TYPE_EKS: &str = "EKS";

/// How long after a write that leaves a container association in a non-terminal
/// status it reaches [`CONTAINER_ASSOCIATION_ACTIVE`].
///
/// CHOSEN, not documented: AWS publishes no duration for a container
/// association's propagation, only that a new one starts out of service ("for a
/// new container association, the status is CREATING",
/// `CreateContainerAssociationResponse$Status`). It is deliberately non-zero, so
/// a caller that reads the association immediately still observes the transient
/// status, and short enough that a test can poll it out. Nothing sleeps for it:
/// the instant it falls due is stored on the record
/// ([`ContainerAssociationRecord::active_at`]) and the move is materialised by
/// the next read.
pub const CONTAINER_ASSOCIATION_SPAN: Duration = Duration::from_secs(3);

/// How many entries any one list inside a retained monitoring configuration may
/// carry.
///
/// CHOSEN, not an AWS quota: the model puts no length constraint on
/// `ContainerMonitoringConfigurations` itself or on a configuration's
/// `AttributeFilters`, so one request could otherwise make a single retained
/// record arbitrarily large. The lists the model DOES bound — a configuration's
/// `AttributeFilterGroups` (`@length` 0..10) and a group's own `AttributeFilters`
/// (1..10) — are held by the boundary validator already. This ceiling is far
/// above any real association, and a request past it is refused with the limit
/// the writing operation models.
pub const MAX_CONTAINER_MONITORING_ENTRIES: usize = 64;

/// The first list in `configurations` that exceeds
/// [`MAX_CONTAINER_MONITORING_ENTRIES`], named with its length, or `None` when
/// the submitted configurations are within bounds.
pub fn document_breach(configurations: &[ContainerMonitoringConfiguration]) -> Option<String> {
    if configurations.len() > MAX_CONTAINER_MONITORING_ENTRIES {
        return Some(breach_message(
            "ContainerMonitoringConfigurations",
            configurations.len(),
        ));
    }
    configurations
        .iter()
        .map(|configuration| configuration.attribute_filters.as_ref().map_or(0, Vec::len))
        .find(|length| *length > MAX_CONTAINER_MONITORING_ENTRIES)
        .map(|length| breach_message("ContainerMonitoringConfiguration.AttributeFilters", length))
}

/// `member` is over the ceiling at `length` entries — the same shape the firewall
/// policy's and the TLS inspection configuration's document bounds are reported
/// in ([`super::policy_document_breach`]).
fn breach_message(member: &str, length: usize) -> String {
    format!(
        "{member} has {length} entries; at most {MAX_CONTAINER_MONITORING_ENTRIES} are allowed."
    )
}

/// What a request asking to change the container TYPE of an existing container
/// association is refused with.
///
/// The rule is the one the model states on the member ("you can't change the
/// container type after creation", `CreateContainerAssociationRequest$Type`, and
/// the same sentence on `UpdateContainerAssociation`); the whole sentence is
/// fixed, naming the member rather than the association or either type.
pub const IMMUTABLE_TYPE_MESSAGE: &str =
    "Type can't be changed after the container association is created";

/// What a request whose monitoring configuration names a cluster of another kind
/// than the association's `Type` is refused with, naming the member and the type
/// the request stated.
///
/// The defect is a property of the submitted configuration, so the message names
/// the member and the container type and carries nothing else from the request.
pub fn cluster_type_message(monitoring_type: &str) -> String {
    format!(
        "ContainerMonitoringConfiguration.ClusterArn must name an {monitoring_type} cluster for a \
         container association of type {monitoring_type}."
    )
}

/// Why the clusters `configurations` name cannot be monitored as
/// `monitoring_type`, or `None` when every one of them is a cluster of that kind.
///
/// `ClusterArn` is "the ARN of the Amazon ECS or Amazon EKS cluster to monitor"
/// and `Type` is "the type of containers to monitor", so the two state one fact
/// twice: a configuration naming an Amazon EKS cluster monitors no Amazon ECS
/// container, whatever the association's type says. The ARN's own vendor field is
/// what says which service holds the cluster.
pub fn cluster_reference_breach(
    monitoring_type: &str,
    configurations: &[ContainerMonitoringConfiguration],
) -> Option<String> {
    let expected = cluster_vendor(monitoring_type)?;
    configurations
        .iter()
        .any(|configuration| {
            ::service_common::arn::vendor(&configuration.cluster_arn) != Some(expected)
        })
        .then(|| cluster_type_message(monitoring_type))
}

/// The ARN vendor field of the service that holds the clusters a container
/// association of `monitoring_type` monitors, or `None` for a type this service
/// has no cluster vendor for — which the boundary validator has already refused,
/// since `ContainerMonitoringType` admits exactly the two.
fn cluster_vendor(monitoring_type: &str) -> Option<&'static str> {
    match monitoring_type {
        MONITORING_TYPE_ECS => Some("ecs"),
        MONITORING_TYPE_EKS => Some("eks"),
        _ => None,
    }
}

/// Why the `UpdateToken` a write presented is not the one the association is in
/// the state of.
///
/// `UpdateToken` "marks the state of the container association resource at the
/// time of the request ... Network Firewall uses the token to ensure that the
/// container association hasn't changed since you last retrieved it. If it has
/// changed, the operation fails with an InvalidTokenException"
/// (`CreateContainerAssociationResponse$UpdateToken`) — so a token the
/// association ISSUED and has since superseded is exactly that case, while a
/// token it never issued marks no state of this resource at all and is a defect
/// of the request's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateTokenBreach {
    /// A token this association issued for an earlier state of itself: it has
    /// changed since the caller read it.
    Superseded,
    /// A token this association never issued.
    Unknown,
}

/// How many superseded tokens one association remembers.
///
/// CHOSEN: an association updated in a loop would otherwise grow its record
/// without bound. It is far more than the number of reads a caller holds a token
/// from at once, and a token older than this is answered as a token the
/// association never issued — the refusal class a token that marks no state of
/// the resource takes anyway.
pub const MAX_SUPERSEDED_UPDATE_TOKENS: usize = 16;

/// A container association, as persisted. Every member the create, the read, the
/// update, the delete and the listing report is read back from here.
#[derive(Debug, Clone)]
pub struct ContainerAssociationRecord {
    /// `ContainerAssociationName`.
    pub association_name: String,
    /// `ContainerAssociationArn`.
    pub association_arn: String,
    /// `Description`.
    pub description: Option<String>,
    /// `Type`, a `ContainerMonitoringType` member. "You can't change the
    /// container type after creation" (`CreateContainerAssociationRequest$Type`).
    pub monitoring_type: String,
    /// `ContainerMonitoringConfigurations`, as the last write left them.
    pub monitoring_configurations: Vec<ContainerMonitoringConfiguration>,
    /// `Tags`.
    pub tags: Option<Vec<Tag>>,
    /// A `ContainerAssociationStatus` member.
    pub status: String,
    /// The optimistic-locking token; re-minted on every mutation.
    pub update_token: String,
    /// The tokens this association ISSUED and has since superseded, oldest
    /// first, capped at [`MAX_SUPERSEDED_UPDATE_TOKENS`].
    ///
    /// What they separate is the two ways a presented token can be wrong (see
    /// [`UpdateTokenBreach`]): one this association handed out marks a state it
    /// has moved on from, while one it never handed out marks no state of this
    /// resource at all.
    pub superseded_tokens: Vec<String>,
    /// `DescribeContainerAssociationResponse.LastUpdatedTime`.
    pub last_updated_time: SystemTime,
    /// When the status this record is in stops being transient, i.e. when the
    /// clock owes it [`CONTAINER_ASSOCIATION_ACTIVE`]
    /// ([`CONTAINER_ASSOCIATION_SPAN`] after the write that set it).
    pub active_at: SystemTime,
}

impl ContainerAssociationRecord {
    /// The record a write of `monitoring_configurations` leaves behind: the
    /// non-terminal `status` it starts in, with the clock owing it
    /// [`CONTAINER_ASSOCIATION_ACTIVE`] a [`CONTAINER_ASSOCIATION_SPAN`] later.
    pub fn new(
        region: &str,
        association_name: String,
        monitoring_type: String,
        monitoring_configurations: Vec<ContainerMonitoringConfiguration>,
        description: Option<String>,
        tags: Option<Vec<Tag>>,
        now: SystemTime,
    ) -> Self {
        Self {
            association_arn: container_association_arn(region, &association_name),
            association_name,
            description,
            monitoring_type,
            monitoring_configurations,
            tags,
            status: CONTAINER_ASSOCIATION_CREATING.to_string(),
            update_token: super::new_uuid(),
            superseded_tokens: Vec::new(),
            last_updated_time: now,
            active_at: now + CONTAINER_ASSOCIATION_SPAN,
        }
    }

    /// Materialise the move to [`CONTAINER_ASSOCIATION_ACTIVE`] the clock owes
    /// this record at [`Self::active_at`]; answers whether it moved.
    ///
    /// The move is owed at that instant whether or not anybody asks, so a read
    /// after it reports (and records) the terminal status. A record already
    /// ACTIVE, or on its way out, is left alone.
    pub fn settle(&mut self, now: SystemTime) -> bool {
        let transient = self.status == CONTAINER_ASSOCIATION_CREATING
            || self.status == CONTAINER_ASSOCIATION_UPDATING;
        if transient && now >= self.active_at {
            self.status = CONTAINER_ASSOCIATION_ACTIVE.to_string();
            return true;
        }
        false
    }

    /// Why `presented` is not the token this association is in the state of, or
    /// `None` when it is the current one.
    pub fn update_token_breach(&self, presented: &str) -> Option<UpdateTokenBreach> {
        if presented == self.update_token {
            return None;
        }
        if self
            .superseded_tokens
            .iter()
            .any(|superseded| superseded == presented)
        {
            return Some(UpdateTokenBreach::Superseded);
        }
        Some(UpdateTokenBreach::Unknown)
    }

    /// Re-mint the association's token, remembering the one it replaces as a
    /// token this association issued ([`MAX_SUPERSEDED_UPDATE_TOKENS`] of them).
    pub fn mint_update_token(&mut self) {
        let superseded = ::std::mem::replace(&mut self.update_token, super::new_uuid());
        self.superseded_tokens.push(superseded);
        if self.superseded_tokens.len() > MAX_SUPERSEDED_UPDATE_TOKENS {
            self.superseded_tokens.remove(0);
        }
    }

    /// How many CIDR blocks this association has resolved from the containers it
    /// monitors, as `DescribeContainerAssociationResponse$ResolvedCidrCount`
    /// reports it.
    ///
    /// The addresses come from container lifecycle events in the monitored
    /// clusters, which are the container services' own resources: nothing has
    /// reported a running container's address to this association, so it has
    /// resolved none. The count is reported rather than left out, because an
    /// association that monitors nothing yet has resolved a countable zero.
    pub fn resolved_cidr_count(&self) -> i32 {
        0
    }

    /// The `ContainerAssociationSummary` entry `ListContainerAssociations`
    /// reports.
    pub fn to_summary(&self) -> ContainerAssociationSummary {
        ContainerAssociationSummary {
            arn: Some(self.association_arn.clone()),
            name: Some(self.association_name.clone()),
        }
    }

    /// The `DescribeContainerAssociation` projection of this record.
    ///
    /// The read answers from the stored record rather than echoing a request, so
    /// the tag collection is projected as a list — empty when the association
    /// carries no tags (see [`super::projected_resource_tags`]).
    pub fn to_description(&self) -> DescribeContainerAssociationOutput {
        DescribeContainerAssociationOutput {
            container_association_name: Some(self.association_name.clone()),
            container_association_arn: Some(self.association_arn.clone()),
            description: self.description.clone(),
            r#type: Some(self.monitoring_type.clone()),
            container_monitoring_configurations: Some(self.monitoring_configurations.clone()),
            status: Some(self.status.clone()),
            resolved_cidr_count: Some(self.resolved_cidr_count()),
            last_updated_time: Some(as_date_time(self.last_updated_time)),
            tags: super::projected_resource_tags(self.tags.clone()),
            update_token: Some(self.update_token.clone()),
        }
    }
}

impl ComAmazonawsNetworkfirewallNetworkfirewall20201112State {
    /// The `ContainerAssociationName` the given name and/or ARN identifies.
    ///
    /// Every operation that identifies a container association takes the same
    /// name/ARN pair, so the read, the update and the delete resolve it the one
    /// way.
    pub fn resolve_container_association(
        &self,
        name: Option<&str>,
        arn: Option<&str>,
    ) -> Result<String, super::ResolveError> {
        super::resolve(
            &self.container_association_arn_index,
            name,
            name,
            arn,
            &[ARN_TYPE_CONTAINER_ASSOCIATION],
            |key| self.container_associations.contains_key(key),
        )
    }

    /// The container association `key` names, with every move the clock already
    /// owed it applied.
    ///
    /// Writes ONLY what the clock made due: the record's own
    /// [`ContainerAssociationRecord::settle`], which was owed at
    /// [`ContainerAssociationRecord::active_at`] whether or not this call
    /// happened.
    pub fn settled_container_association(
        &mut self,
        key: &str,
        now: SystemTime,
    ) -> Option<&ContainerAssociationRecord> {
        let record = self.container_associations.get_mut(key)?;
        record.settle(now);
        Some(&*record)
    }

    /// How many stored rule groups reference the container association
    /// `association_arn` names.
    ///
    /// A rule group references a resource another service manages through an IP
    /// set reference — `IPSetReference$ReferenceArn` is "the Amazon Resource Name
    /// (ARN) of the resource that you are referencing in your rule group" — so
    /// whether anything still uses an association is READ from the rule-group
    /// store rather than kept as a counter beside the record: a rule group
    /// created, updated or deleted changes which resources it names, and a
    /// derived count cannot drift from the documents it is derived from.
    ///
    /// READ ONLY: it reports what the rule-group writes left behind and changes
    /// nothing a later caller sees.
    pub fn container_association_references(&self, association_arn: &str) -> usize {
        self.rule_groups
            .values()
            .filter(|record| {
                record
                    .rule_group
                    .reference_sets
                    .iter()
                    .flat_map(|sets| sets.ip_set_references.iter())
                    .flat_map(|references| references.values())
                    .any(|reference| reference.reference_arn.as_deref() == Some(association_arn))
            })
            .count()
    }
}
