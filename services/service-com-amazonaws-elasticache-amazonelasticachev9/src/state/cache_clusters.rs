// SPDX-License-Identifier: CC0-1.0

use super::*;

/// One cache node of a cluster, as this emulator persists it.
#[derive(Debug, Clone)]
pub struct CacheNodeRecord {
    /// A 4-digit numeric identifier (`0001`, `0002`, …), per
    /// `CacheNode$CacheNodeId`.
    pub cache_node_id: String,
    /// One of `CacheNode$CacheNodeStatus`'s values.
    pub status: String,
    pub create_time: SystemTime,
    pub endpoint_address: String,
    pub endpoint_port: i32,
    /// Whether [`CacheClusterRecord::publish_served_node_endpoint`] wrote the endpoint above:
    /// whether this node has a SOCKET of its own, which is what every node of a Memcached
    /// cluster has. `false` for a node of a cluster served by one socket, and for one this
    /// emulator has opened no socket for — whose endpoint is read off the cluster's record
    /// instead ([`CacheClusterRecord::node_endpoint_address`]).
    pub served: bool,
    pub availability_zone: Option<String>,
    /// The private address the interface this service placed for this node holds inside the
    /// VPC its cluster was placed in, as Amazon EC2's own inventory reports it
    /// ([`crate::state::ec2_cache_node_interfaces`]) — and `None` for a node of a cache in no
    /// VPC of the account, which holds no address there.
    ///
    /// The READING that pass takes of Amazon EC2's record, refreshed by it on every operation
    /// that places or gives back an interface, rather than a second home for the address: the
    /// inventory stays the authority, and the VPC's own resolver answers a node's name out of
    /// it ([`crate::state::vpc_cache_node_names`]). It is held here because the two things
    /// this service itself has to say about a node's address are read with this store's guard
    /// alone — the address a client inside the VPC reaches this node at
    /// ([`crate::state::cache_data_plane`] records it as one this emulator answers at) and the
    /// address a Memcached auto-discovery listing names beside the node's host.
    pub private_address: Option<String>,
    /// `CacheNode$ParameterGroupStatus`: [`PARAMETER_APPLY_STATUS`] while this
    /// node runs the current values of its cluster's parameter group,
    /// [`PARAMETER_APPLY_STATUS_PENDING_REBOOT`] once a parameter the engine
    /// applies only at a restart has been changed on that group. Held per NODE
    /// because a reboot of some of a cluster's nodes applies the group to those
    /// nodes alone, and the cluster's own status is read off its nodes (see
    /// [`CacheClusterRecord::parameter_apply_status`]).
    pub parameter_group_status: String,
}

impl CacheNodeRecord {
    /// This record as the modelled `CacheNode`.
    ///
    /// A node still being provisioned reports neither endpoint nor creation
    /// time: `DescribeCacheClusters` documents that "if cache nodes are
    /// currently being added to the cluster, node endpoint information and
    /// creation time for the additional nodes are not displayed until they are
    /// completely provisioned", and that a removed node's endpoint is not
    /// displayed either.
    pub fn to_modeled(&self) -> CacheNode {
        let provisioned = self.status == STATUS_AVAILABLE;
        CacheNode {
            cache_node_id: Some(self.cache_node_id.clone()),
            cache_node_status: Some(self.status.clone()),
            cache_node_create_time: provisioned
                .then(|| ::aws_smithy_types::DateTime::from(self.create_time)),
            endpoint: provisioned.then(|| Endpoint {
                address: Some(self.endpoint_address.clone()),
                port: Some(self.endpoint_port),
            }),
            parameter_group_status: Some(self.parameter_group_status.clone()),
            // The primary a read replica syncs from, as a cache NODE id within
            // the reporting cluster. A standalone cluster has no primary, and a
            // replication group's member cluster holds a single node whose
            // primary is a node of a DIFFERENT cluster, which this member cannot
            // name — the group's `NodeGroupMembers`/`CurrentRole` is where that
            // relationship is reported.
            source_cache_node_id: None,
            customer_availability_zone: self.availability_zone.clone(),
            // Outposts are not modelled by this slice.
            customer_outpost_arn: None,
        }
    }
}

/// What `AutoMinorVersionUpgrade` is resolved to for a cache created without
/// one.
///
/// `CacheCluster$AutoMinorVersionUpgrade` and
/// `ReplicationGroup$AutoMinorVersionUpgrade` are both the non-optional
/// `Boolean`, so a cache always reports one; a request that opts neither in nor
/// out is created opted IN to the next auto minor version upgrade campaign,
/// which is what the member then reports.
pub const DEFAULT_AUTO_MINOR_VERSION_UPGRADE: bool = true;

/// The changes a `ModifyCacheCluster` deferred to the maintenance window: the
/// members `PendingModifiedValues` models, which are exactly the ones
/// `ApplyImmediately` governs. A member that shape does NOT model (the
/// maintenance window, the snapshot settings) has nowhere to be reported as
/// pending, so it is applied at once.
#[derive(Debug, Clone, Default)]
pub struct PendingValues {
    pub num_cache_nodes: Option<i32>,
    pub cache_node_type: Option<String>,
    pub engine_version: Option<String>,
    pub cache_node_ids_to_remove: Vec<String>,
    /// The Memcached scaling configuration. `PendingModifiedValues` is the ONLY
    /// place the model reports a `ScaleConfig`, so a requested one is pending
    /// whatever `ApplyImmediately` says — there is no applied member for it.
    pub scale_config: Option<ScaleConfig>,
}

impl PendingValues {
    /// These values as the modelled shape.
    ///
    /// `CacheCluster$PendingModifiedValues` is a member ElastiCache always
    /// serializes, so a cluster with nothing deferred reports the EMPTY
    /// structure rather than no member at all: a client reads "nothing is
    /// pending" off it instead of having to tell an absent member from an empty
    /// one.
    pub fn to_modeled(&self) -> PendingModifiedValues {
        PendingModifiedValues {
            num_cache_nodes: self.num_cache_nodes,
            cache_node_ids_to_remove: (!self.cache_node_ids_to_remove.is_empty())
                .then(|| self.cache_node_ids_to_remove.clone()),
            engine_version: self.engine_version.clone(),
            cache_node_type: self.cache_node_type.clone(),
            scale_config: self.scale_config.clone(),
            // An auth token change and a log-delivery change are applied by the
            // handler rather than deferred, so neither is ever pending on a
            // CLUSTER; a member cluster's in-transit encryption is the group's,
            // and `ModifyReplicationGroup` reports what it defers under the
            // GROUP's own pending values.
            auth_token_status: None,
            log_delivery_configurations: None,
            transit_encryption_enabled: None,
            transit_encryption_mode: None,
        }
    }
}

/// A status change the clock owes a resource: the instant it falls due, and the
/// status the resource carries from then on.
#[derive(Debug, Clone)]
pub struct PendingTransition {
    pub due: SystemTime,
    pub status: String,
}

/// A resource's materialised status change: what the clock did, and the
/// published ElastiCache event its completion raises.
///
/// The event is the one named by the call that BEGAN the transition — only that
/// call knows what the work was — so it travels on the record
/// ([`CacheClusterRecord::pending_event`],
/// [`super::ReplicationGroupRecord::pending_event`]) and comes back out here,
/// where the store records the event and queues the notification the resource's
/// topic is owed.
#[derive(Debug, Clone)]
pub struct SettledResourceTransition {
    /// The change the clock made.
    pub transition: SettledTransition,
    /// The published `ElastiCache:<Event>` name of the completion, or `None`
    /// where the published event list names no event for this work.
    pub event: Option<&'static str>,
}

/// One cache cluster, as this emulator persists it.
#[derive(Debug, Clone)]
pub struct CacheClusterRecord {
    pub cache_cluster_id: String,
    pub region: String,
    pub engine: String,
    pub engine_version: String,
    pub cache_node_type: Option<String>,
    pub num_cache_nodes: i32,
    /// One of `CacheCluster$CacheClusterStatus`'s values.
    pub status: String,
    /// The status change the clock owes this cluster, if any.
    pub pending_status: Option<PendingTransition>,
    /// When the teardown a `DeleteCacheCluster` began completes, after which the
    /// cluster stops resolving at all; see
    /// [`ComAmazonawsElasticacheAmazonelasticachev9State::purge_deleted_cache_clusters`].
    /// `None` for a cluster nothing has asked to delete.
    ///
    /// A delete does not take the record at the call: "when you receive a
    /// successful response from this operation, Amazon ElastiCache immediately
    /// BEGINS deleting the cluster", so the cluster answers [`STATUS_DELETING`]
    /// while that teardown runs — the same transient phase a created one is in
    /// while it is provisioned — and the removal is what the clock owes.
    pub pending_removal: Option<SystemTime>,
    /// The published ElastiCache event the completion of that change raises, as
    /// the call that began it named it; see [`SettledResourceTransition`].
    pub pending_event: Option<&'static str>,
    pub created_at: SystemTime,
    /// The base URL this emulator was reached at when the cluster was created
    /// (`OperationContext::endpoint`), which is what the addresses and URLs this
    /// cluster publishes lead back to: the address its endpoints are published at
    /// ([`announced_endpoint_address`]) and the host serving the page
    /// [`CacheClusterRecord::client_download_landing_page`] reports. Read once
    /// and stored, so every later read of this cluster reports the same address.
    pub announced_base: String,
    /// The label ElastiCache GENERATED for this cluster, which sits between the cluster's own
    /// id and the rest of every endpoint name it publishes:
    /// `CacheCluster$ConfigurationEndpoint` documents the form in its example,
    /// `mem-3.9dvc4r.cfg.usw2.cache.amazonaws.com:11211`, where `9dvc4r` is this label.
    ///
    /// Minted once, when the cluster is created
    /// ([`ComAmazonawsElasticacheAmazonelasticachev9State::mint_dns_token`], the same mint a
    /// serverless cache's label comes from), and stored — so every endpoint of this cluster
    /// carries the same label on every read, and no two clusters of the account share one.
    pub dns_label: String,
    pub endpoint_address: String,
    pub endpoint_port: i32,
    /// The version of this cluster's NODE LIST, which the Memcached auto-discovery answer
    /// carries (`config get cluster`) so a client can tell whether the membership has changed
    /// since it last read it.
    ///
    /// Raised by every change to which nodes the cluster holds
    /// ([`CacheClusterRecord::resize_nodes`]) and by nothing else, so a client that reads the
    /// same version twice has the same node list and one that reads a higher one has to read
    /// the list again.
    pub config_version: u64,
    /// The port the cluster's cache ENGINE accepts connections on: the `Port` the
    /// create was given, or the engine's own default port where it named none
    /// (`CreateCacheCluster$Port`, "the port number on which each of the cache
    /// nodes accepts connections").
    ///
    /// The port a VPC security group rule guarding this cluster names, so it is
    /// the port the rules guarding it are read against
    /// ([`crate::state::node_admission`]); the port published beside the name
    /// ElastiCache's own zone would carry for a cluster this emulator serves no
    /// wire for; and the port EVERY endpoint of a cache this emulator serves
    /// publishes, each at an address of its own, because such a cache has to tell
    /// its endpoints apart by address once the port is a property of the cache
    /// rather than of this process's sockets
    /// ([`crate::state::open_cache_data_plane`]).
    pub engine_port: i32,
    /// The endpoint this emulator PUBLISHES for this cluster once it has opened a
    /// socket for it, which the data plane [`crate::state::cache_data_plane`]
    /// serves: this cache's own address at the port its engine was configured to
    /// accept connections on ([`crate::state::open_cache_data_plane`] resolves it).
    ///
    /// Every endpoint of this cluster is that pair: a published endpoint has to be
    /// one a client can reach, and this is the one it reaches. `None` for
    /// a cluster this emulator serves no data plane for (a Memcached cluster,
    /// whose clients speak another protocol, or an engine that vends no
    /// listeners), which keeps the name ElastiCache's own zone would carry.
    pub served_endpoint: Option<ServedEndpoint>,
    /// The digests of the auth tokens that authenticate a client of this cluster;
    /// see [`crate::state::credential_digest`]. Empty for a cluster with no
    /// token, which is what `auth_token_enabled` reports.
    pub auth_token_digests: Vec<String>,
    pub arn: String,
    /// The pool a NEW node's Availability Zone is taken from, in order: one zone
    /// for `single-az`, one per node for `cross-az` or an explicit
    /// `PreferredAvailabilityZones`. A node keeps the zone it was created in —
    /// `AZMode` documents that "existing Memcached nodes remain in their current
    /// Availability Zone. Only newly created nodes are located in different
    /// Availability Zones".
    pub availability_zones: Vec<String>,
    /// The `AZMode` the cluster was created or last modified with, which is what
    /// decides whether the next nodes added to it spread over zones.
    pub az_mode: Option<String>,
    pub preferred_maintenance_window: String,
    pub cache_subnet_group_name: Option<String>,
    /// The replication group this cluster belongs to: set on the member
    /// clusters `CreateReplicationGroup` mints, absent on a standalone cluster.
    /// The field is what
    /// `DescribeCacheClusters$ShowCacheClustersNotInReplicationGroups` filters
    /// on, so that filter reads stored state rather than a constant.
    pub replication_group_id: Option<String>,
    /// Whether this cluster is protected from deletion, which every projection
    /// of a cluster reports as `DeleteProtection`.
    ///
    /// Resolved when the cluster is created, like the other flags ElastiCache
    /// populates for every cluster: a cluster is created UNPROTECTED, and this
    /// checkout's model declares no member on any request that asks for
    /// protection — the member lives in the overlay beside the model snapshot
    /// (`smithy-model/LOCAL-ADDITIONS.md`) because only the RESPONSES carry it.
    /// Held on the record rather than answered as a constant, so the one
    /// projection every operation reports a cluster through reads this cluster's
    /// own flag.
    pub delete_protection: bool,
    /// `CacheCluster$ReplicationGroupLogDeliveryEnabled` — whether log delivery
    /// is enabled for the replication group this cluster belongs to. Resolved
    /// when the cluster is created (`false` for a standalone cluster, which
    /// belongs to no group), because the member is the non-optional `Boolean`
    /// every read of a cluster carries.
    pub replication_group_log_delivery_enabled: Option<bool>,
    pub cache_parameter_group_name: String,
    pub snapshot_retention_limit: Option<i32>,
    pub snapshot_window: Option<String>,
    pub auto_minor_version_upgrade: Option<bool>,
    pub security_group_ids: Vec<String>,
    /// The SNS topic ElastiCache publishes this cluster's events to.
    pub notification_topic_arn: Option<String>,
    /// That topic's `NotificationConfiguration$TopicStatus`:
    /// [`NOTIFICATION_STATUS_ACTIVE`] while ElastiCache publishes this cluster's
    /// events to it, [`NOTIFICATION_STATUS_INACTIVE`] once a modify has paused
    /// them. Held beside the ARN rather than derived from it, because
    /// "notifications are sent only if the status is active" pauses the
    /// publishing without detaching the topic — so a deactivated configuration
    /// still reports its `TopicArn` and a later modify re-activates the same
    /// one.
    pub notification_topic_status: String,
    /// Whether an `AuthToken` was set. The token itself is a SECRET and is NOT
    /// stored: the model reports only `AuthTokenEnabled` and
    /// `AuthTokenLastModifiedDate`, so those are the only two things kept.
    pub auth_token_enabled: bool,
    /// When the auth token was last set, reported as
    /// `AuthTokenLastModifiedDate`.
    pub auth_token_last_modified: Option<SystemTime>,
    pub transit_encryption_enabled: Option<bool>,
    /// The in-transit encryption MODE, which only a replication group sets, so
    /// it is absent on a standalone cluster.
    pub transit_encryption_mode: Option<String>,
    /// Whether data is encrypted at rest. `CreateCacheCluster` has no member for
    /// it, so it is resolved to the service's own default when the cluster is
    /// created and carries the group's setting on a member cluster; it "cannot be
    /// modified after the cluster is created".
    pub at_rest_encryption_enabled: Option<bool>,
    pub network_type: Option<String>,
    pub ip_discovery: Option<String>,
    pub log_delivery_configurations: Vec<LogDeliveryRecord>,
    pub nodes: Vec<CacheNodeRecord>,
    pub pending_modified_values: PendingValues,
    /// The tags `CreateCacheCluster` was given. The ONE copy of this cluster's
    /// tags: `ListTagsForResource` reports it and `AddTagsToResource` /
    /// `RemoveTagsFromResource` change it, through
    /// [`ComAmazonawsElasticacheAmazonelasticachev9State::resource_tags`].
    pub tags: Vec<(String, String)>,
}

impl CacheClusterRecord {
    /// The configuration endpoint address of this cluster, for a cluster this
    /// emulator has opened no socket of its own for yet.
    ///
    /// `ConfigurationEndpoint` is an address an application DIALS — "a Memcached
    /// cluster endpoint which can be used by an application to connect to any
    /// node in the cluster", whose name "will always have `.cfg` in it. Example:
    /// `mem-3.9dvc4r.cfg.usw2.cache.amazonaws.com:11211`". That NAME is composed
    /// by [`super::vpc_cache_node_names::configuration_host`], which is what the
    /// account's VPC resolves for the endpoint; what is PUBLISHED is an ADDRESS,
    /// because a client dials exactly what it was handed and no resolver such a
    /// client has answers a name this service composed:
    ///
    /// * a cluster this emulator SERVES publishes the address its own plane answers
    ///   at ([`Self::published_configuration_address`]); its names inside the VPC
    ///   answer the same plane
    ///   ([`super::vpc_cache_node_names::cluster_authorities`]);
    /// * a cluster it has opened no socket for yet publishes an ADDRESS of the
    ///   emulator's own ([`announced_endpoint_address`]) — one that keeps this
    ///   endpoint's identity, since no other endpoint of the account is published
    ///   at it.
    ///
    /// See [`crate::state::announced_addresses`].
    pub(super) fn configuration_endpoint_address(
        cache_cluster_id: &str,
        region: &str,
        announced_base: &str,
    ) -> String {
        announced_endpoint_address(announced_base, &format!("{cache_cluster_id}.cfg.{region}"))
    }

    /// The CONFIGURATION endpoint address this cluster publishes now: the address the socket
    /// serving that endpoint answers at for a cluster this emulator serves, and the address of
    /// its own [`Self::configuration_endpoint_address`] derives otherwise.
    ///
    /// A published endpoint is an address a connection to it is accepted at, and no resolver a
    /// client of this emulator has answers a name this service composed.
    pub(super) fn published_configuration_address(&self) -> String {
        if let Some(name) = self.in_vpc_configuration_host() {
            return name;
        }
        if let Some(served) = &self.served_endpoint {
            return served.host.clone();
        }
        Self::configuration_endpoint_address(
            &self.cache_cluster_id,
            &self.region,
            &self.announced_base,
        )
    }

    /// The NAME this cluster's CONFIGURATION endpoint is published at inside the VPC it was
    /// placed in, and `None` for a cluster that publishes an address there instead.
    ///
    /// `ConfigurationEndpoint` is "the DNS hostname of the cache node", and its name "will
    /// always have `.cfg` in it. Example: `mem-3.9dvc4r.cfg.usw2.cache.amazonaws.com:11211`" —
    /// so a MEMCACHED cluster placed in a VPC of the account, whose configuration endpoint is
    /// what an auto-discovery client dials to read the cluster's node list off it, publishes the
    /// name that VPC's own resolver answers for it
    /// ([`super::vpc_cache_node_names::configuration_host`], which answers the addresses the
    /// cluster's nodes hold there): a client inside that VPC is the only one such an endpoint is
    /// handed to, and it both resolves the name and reaches the cluster by it.
    ///
    /// `None` — an ADDRESS of this emulator's own — for every other cluster, because no resolver
    /// a client of one has answers a name this service composed:
    ///
    /// * a cluster in no VPC of the account, which is named in none;
    /// * a MEMBER of a replication group, whose names sit under its group's own zone, where the
    ///   group's nodes and its roles are named and no configuration endpoint of a member's is;
    /// * a Valkey or Redis OSS cluster, which is served at ONE socket whose pair is what every
    ///   client of the cache is handed, inside the VPC and out ([`Self::in_vpc_node_host`]).
    fn in_vpc_configuration_host(&self) -> Option<String> {
        (self.placed_in_a_vpc()
            && self.replication_group_id.is_none()
            && self.nodes_are_addressed_individually())
        .then(|| vpc_cache_node_names::configuration_host(self))
    }

    /// Whether each NODE of this cluster is reached at an endpoint of its own: a Memcached
    /// cluster's nodes replicate nothing, so each of them is served at a socket and an endpoint
    /// of its own ([`crate::state::cache_data_plane`]), which is the cache this emulator
    /// publishes per-node names for.
    ///
    /// A Valkey or Redis OSS cluster is ONE node over one socket, and the one pair that socket
    /// answers at is what every client of the cache is handed.
    fn nodes_are_addressed_individually(&self) -> bool {
        crate::state::cache_data_plane::engine_speaks_memcached(&self.engine)
    }

    /// The NAME one node of this cluster is published at inside the VPC it was placed in, and
    /// `None` for a node that publishes an address instead.
    ///
    /// A node AWS gives an endpoint of its own — a MEMBER of a replication group, named under
    /// its group's own zone beside the group's role endpoints, and a node of a Memcached
    /// cluster, named under its Region's — is reached by that name and by nothing else: such an
    /// endpoint is handed only to a client INSIDE the cache's VPC, where this emulator both
    /// answers the name ([`super::vpc_cache_node_names`], the one reading that composes it) and
    /// serves the node at it.
    ///
    /// A Valkey or Redis OSS cache CLUSTER is served at one socket, and the pair that socket
    /// answers at is the one value every client of the cache is handed — a client of this
    /// machine included, which resolves no name this service composed — so it publishes that
    /// pair; its node is NAMED in the VPC all the same, and the name answers the same plane.
    fn in_vpc_node_host(&self, cache_node_id: &str) -> Option<String> {
        if !self.placed_in_a_vpc() {
            return None;
        }
        let Some(replication_group_id) = self.replication_group_id.as_deref() else {
            return self
                .nodes_are_addressed_individually()
                .then(|| vpc_cache_node_names::cluster_node_host(self, cache_node_id));
        };
        let zone = vpc_cache_node_names::group_zone_of(
            replication_group_id,
            &self.region,
            &self.announced_base,
        );
        Some(vpc_cache_node_names::node_host_in(
            &zone,
            &self.cache_cluster_id,
            cache_node_id,
        ))
    }

    /// Whether this cluster was placed in a VPC of the account: it sits in a cache subnet
    /// group, which is what puts its nodes on the account's own network
    /// ([`crate::state::ec2_cache_node_interfaces`]).
    fn placed_in_a_vpc(&self) -> bool {
        self.cache_subnet_group_name.is_some()
    }

    /// The URL `CacheCluster$ClientDownloadLandingPage` reports for this
    /// cluster: the client-download page on the endpoint this emulator is
    /// reached at ([`client_download_landing_page`]), which is where a client
    /// following it stays inside the emulated environment.
    pub(super) fn client_download_landing_page(&self) -> String {
        client_download_landing_page(&self.announced_base)
    }

    /// The endpoint address of one node of this cluster: the host the client that
    /// was handed it reaches that node at.
    ///
    /// `Endpoint$Address` is "the DNS hostname of the cache node" — the information a
    /// client program needs in order to connect:
    ///
    /// * a node of a cache placed in a VPC of the account is published at the NAME that VPC's
    ///   own resolver answers for it ([`Self::in_vpc_node_host`]), which answers the one
    ///   address that node's interface holds there — the DNS hostname the member names, and a
    ///   name this emulator both resolves and serves the node at, because that VPC is the one
    ///   vantage point such an endpoint is reachable from;
    /// * a node of a cache in NO VPC of the account is published at an ADDRESS instead, since
    ///   no resolver a client of such a cache has answers a name this service composed:
    ///   * a node served by a socket of its OWN — every node of a Memcached cluster, which
    ///     replicate nothing — publishes the address that socket's plane answers at
    ///     ([`Self::publish_served_node_endpoint`] wrote it);
    ///   * a node of a cluster served by ONE socket is published at the address that plane
    ///     answers at ([`CacheClusterRecord::served_endpoint`], the pair
    ///     [`crate::state::open_cache_data_plane`] resolved), carrying the port its cache's
    ///     engine was configured on;
    ///   * and a node this emulator has opened no socket for yet is published at an
    ///     address of this emulator's own derived from the name ElastiCache gives it;
    ///     see [`Self::configuration_endpoint_address`].
    ///
    /// Whichever of the two it is, the published value is one a connection to this node is
    /// ACCEPTED at: the name, the address the VPC resolves it to and the pair the node's own
    /// socket answers at are all recorded as addresses this node's plane answers at
    /// ([`crate::state::cache_data_plane`]) — with the security groups guarding it deciding
    /// that connection before it is established.
    pub(super) fn node_endpoint_address(&self, cache_node_id: &str) -> String {
        if let Some(name) = self.in_vpc_node_host(cache_node_id) {
            return name;
        }
        if let Some(node) = self
            .nodes
            .iter()
            .find(|node| node.served && node.cache_node_id == cache_node_id)
        {
            return node.endpoint_address.clone();
        }
        if let Some(served) = &self.served_endpoint {
            return served.host.clone();
        }
        announced_endpoint_address(
            &self.announced_base,
            &format!("{}-{cache_node_id}.{}", self.cache_cluster_id, self.region),
        )
    }

    /// Publish `served` as the endpoint this cluster is served at: the socket's
    /// own pair, which this cluster's configuration endpoint and the endpoint of
    /// every node it holds are then re-derived from
    /// ([`Self::node_endpoint_address`] and
    /// [`Self::configuration_endpoint_address`] resolve what each of them
    /// publishes).
    ///
    /// What every endpoint of this cluster leads to is this cache's own engine:
    /// the pair below is one a connection is ACCEPTED at
    /// ([`crate::state::open_cache_data_plane`] resolves it), and so is each name
    /// published inside the VPC, which is recorded as an address the same plane
    /// answers at.
    ///
    /// Called once the socket is open ([`crate::state::serve_cache_cluster`]).
    /// A node added later publishes the same way, because
    /// [`Self::node_endpoint_address`] reads this record.
    pub fn publish_served_endpoint(&mut self, served: &ServedEndpoint) {
        self.served_endpoint = Some(served.clone());
        self.endpoint_port = served.port;
        self.endpoint_address = self.published_configuration_address();
        // Resolved before the nodes are written, so each one takes the address this record
        // publishes for it rather than a second reading of the same question.
        let published: Vec<String> = self
            .nodes
            .iter()
            .map(|node| self.node_endpoint_address(&node.cache_node_id))
            .collect();
        for (node, address) in self.nodes.iter_mut().zip(published) {
            node.endpoint_address = address;
            node.endpoint_port = served.port;
        }
    }

    /// Publish `served` as the endpoint ONE node of this cluster is served at, for a cluster
    /// whose nodes each have a socket of their own: a Memcached cluster, whose nodes
    /// replicate nothing, so each of them is reached at an endpoint of its own and holds its
    /// own items behind it ([`crate::state::serve_cache_cluster`] opens them).
    pub fn publish_served_node_endpoint(&mut self, cache_node_id: &str, served: &ServedEndpoint) {
        // Resolved before the node is taken mutably: a node of a cache placed in a VPC of the
        // account is published at the NAME that VPC resolves for it, and a node of a cache in no
        // VPC of the account at the address its own socket's plane answers at
        // ([`Self::node_endpoint_address`] reads back whichever this wrote).
        let named = self.in_vpc_node_host(cache_node_id);
        let Some(node) = self
            .nodes
            .iter_mut()
            .find(|node| node.cache_node_id == cache_node_id)
        else {
            return;
        };
        node.endpoint_address = named.unwrap_or_else(|| served.host.clone());
        node.endpoint_port = served.port;
        node.served = true;
    }

    /// Publish `served` as the endpoint this cluster's CONFIGURATION endpoint is served at —
    /// the socket that endpoint has of its own, which answers out of one of the cluster's
    /// nodes ([`crate::state::serve_cache_cluster`]).
    pub fn publish_served_configuration_endpoint(&mut self, served: &ServedEndpoint) {
        self.endpoint_port = served.port;
        // The one reading of what this endpoint publishes ([`Self::published_configuration_address`]):
        // the `.cfg` name the cluster's VPC resolves for it where it was placed in one, and the
        // address this socket answers at otherwise.
        self.endpoint_address = match self.in_vpc_configuration_host() {
            Some(name) => name,
            None => served.host.clone(),
        };
    }

    /// A node of this cluster with the 4-digit id `ordinal` names, in the status
    /// a just-created node has, placed in `zone`.
    pub(super) fn new_node(
        &self,
        ordinal: u32,
        now: SystemTime,
        status: &str,
        zone: Option<String>,
    ) -> CacheNodeRecord {
        let cache_node_id = format!("{ordinal:04}");
        CacheNodeRecord {
            endpoint_address: self.node_endpoint_address(&cache_node_id),
            cache_node_id,
            status: status.to_string(),
            create_time: now,
            endpoint_port: self.endpoint_port,
            // A node begins with no socket of its own; one is opened for it where its
            // cluster's nodes each get one ([`crate::state::serve_cache_cluster`]), and that
            // is what writes its endpoint.
            served: false,
            availability_zone: zone,
            // And with no interface yet: the pass that places one writes the address it holds
            // ([`crate::state::ec2_cache_node_interfaces`]).
            private_address: None,
            parameter_group_status: PARAMETER_APPLY_STATUS.to_string(),
        }
    }

    /// The Availability Zone the `index`-th node this cluster ever gained is
    /// placed in: the pool, in order, wrapping when there are more nodes than
    /// zones.
    pub(super) fn zone_for(&self, index: usize) -> Option<String> {
        if self.availability_zones.is_empty() {
            return None;
        }
        Some(self.availability_zones[index % self.availability_zones.len()].clone())
    }

    /// What `CacheCluster$PreferredAvailabilityZone` reports: the zone the
    /// cluster's nodes are in, or [`MULTIPLE_AVAILABILITY_ZONES`] when they are
    /// not all in one.
    pub fn preferred_availability_zone(&self) -> Option<String> {
        let mut zones = self
            .nodes
            .iter()
            .filter_map(|node| node.availability_zone.clone())
            .collect::<Vec<String>>();
        zones.sort();
        zones.dedup();
        match zones.len() {
            0 => self.availability_zones.first().cloned(),
            1 => zones.into_iter().next(),
            _ => Some(MULTIPLE_AVAILABILITY_ZONES.to_string()),
        }
    }

    /// Give this cluster `target` nodes, removing the ids in `ids_to_remove`
    /// first and then, if that is not enough, from the end; a growing cluster
    /// gets new nodes whose ids continue past the highest one in use.
    ///
    /// `new_zones`, when it is not empty, is where the ADDED nodes go, in order
    /// — `ModifyCacheCluster$NewAvailabilityZones` is "the list of Availability
    /// Zones where the new Memcached cache nodes are created". Otherwise the
    /// added nodes take the cluster's own zone pool.
    ///
    /// `target` is clamped to a count one cluster may hold (1 ..=
    /// [`MAX_CACHE_NODES_PER_CLUSTER`]) before anything is allocated. Both callers
    /// already refuse a count outside what their engine permits
    /// ([`validate_num_cache_nodes`]) so the clamp changes no request the service
    /// accepts; it is what keeps ONE request from sizing the allocation this
    /// loop does, and it is the value stored, so the node list and
    /// `num_cache_nodes` cannot disagree.
    pub fn resize_nodes(
        &mut self,
        target: i32,
        ids_to_remove: &[String],
        now: SystemTime,
        status: &str,
        new_zones: &[String],
    ) {
        let held: Vec<String> = self
            .nodes
            .iter()
            .map(|node| node.cache_node_id.clone())
            .collect();
        let target = target.clamp(MIN_CACHE_NODES_PER_CLUSTER, MAX_CACHE_NODES_PER_CLUSTER);
        if !ids_to_remove.is_empty() {
            self.nodes
                .retain(|node| !ids_to_remove.contains(&node.cache_node_id));
        }
        // The growth loop below allocates one record per node, so the node
        // count is bounded at the top of this function — where both the create
        // and the modify path go through it — rather than left to each caller's
        // own validation: no engine permits more than
        // [`MAX_CACHE_NODES_PER_CLUSTER`] nodes and no cluster has fewer than
        // [`MIN_CACHE_NODES_PER_CLUSTER`] (see [`validate_num_cache_nodes`]), so
        // a count outside that range cannot be a cluster this service serves and
        // is clamped instead of allocated.
        let target_len = usize::try_from(target).unwrap_or(1);
        self.nodes
            .reserve(target_len.saturating_sub(self.nodes.len()));
        while self.nodes.len() > target_len {
            self.nodes.pop();
        }
        let mut highest = self
            .nodes
            .iter()
            .filter_map(|node| node.cache_node_id.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        let mut added = 0usize;
        while self.nodes.len() < target_len {
            // `saturating_add`: the ordinal is bounded by the clamp above, so
            // this cannot wrap, and it must not panic in a debug build if a
            // future caller ever brings it close.
            highest = highest.saturating_add(1);
            let zone = if new_zones.is_empty() {
                self.zone_for(usize::try_from(highest).unwrap_or(1).saturating_sub(1))
            } else {
                Some(new_zones[added % new_zones.len()].clone())
            };
            let node = self.new_node(highest, now, status, zone);
            self.nodes.push(node);
            added += 1;
        }
        // The count stored is the clamped target, which is also the number of
        // nodes the loop above left in place, so the two cannot disagree.
        self.num_cache_nodes = target;
        // A change to WHICH nodes the cluster holds is a new version of its node list, which
        // is what an auto-discovery client compares against the version it last read; a resize
        // that left the list as it was is not.
        if held != self.node_ids() {
            self.config_version = self.config_version.saturating_add(1);
        }
    }

    /// The ids of the nodes this cluster holds, in its own node order.
    pub fn node_ids(&self) -> Vec<String> {
        self.nodes
            .iter()
            .map(|node| node.cache_node_id.clone())
            .collect()
    }

    /// Move every node of this cluster to `status`.
    pub fn set_node_status(&mut self, status: &str) {
        for node in &mut self.nodes {
            node.status = status.to_string();
        }
    }

    /// Materialise the status change the clock owes this cluster, if `now` is
    /// past its due instant, and hand back the change it made.
    ///
    /// This is the ONE write a reporting operation may make: the transition was
    /// owed at this instant whether or not anybody called. Nothing else about
    /// the cluster moves. `None` means the clock owed nothing.
    pub fn settle(&mut self, now: SystemTime) -> Option<SettledResourceTransition> {
        let pending = self.pending_status.as_ref()?;
        if now < pending.due {
            return None;
        }
        let settled = SettledTransition {
            due: pending.due,
            from: self.status.clone(),
            to: pending.status.clone(),
        };
        self.status = pending.status.clone();
        self.pending_status = None;
        if self.status == STATUS_AVAILABLE {
            self.set_node_status(STATUS_AVAILABLE);
        }
        Some(SettledResourceTransition {
            transition: settled,
            event: self.pending_event.take(),
        })
    }

    /// Start the span after which the clock owes this cluster `available`,
    /// leaving it in `status` until then.
    ///
    /// `event` is the published ElastiCache event the COMPLETION of this work
    /// raises, which only the caller knows (a reboot's completion and a node
    /// addition's completion are different events of one transition shape), or
    /// `None` where the published event list names no event for it.
    pub fn begin_transition(&mut self, status: &str, now: SystemTime, event: Option<&'static str>) {
        self.status = status.to_string();
        self.pending_event = event;
        self.pending_status = Some(PendingTransition {
            due: now + CLUSTER_TRANSITION,
            status: STATUS_AVAILABLE.to_string(),
        });
    }

    /// Whether a describe reports this cluster's node list at all.
    ///
    /// `DescribeCacheClusters`: "If the cluster is in the creating state, only
    /// cluster-level information is displayed until all of the nodes are
    /// successfully provisioned. If the cluster is in the deleting state, only
    /// cluster-level information is displayed."
    pub fn reports_node_detail(&self) -> bool {
        self.status != STATUS_CREATING && self.status != STATUS_DELETING
    }

    /// Whether this cluster has an ENDPOINT to report yet.
    ///
    /// A cluster still being CREATED has none: `DescribeCacheClusters` documents
    /// that "if cache nodes are currently being added to the cluster, node
    /// endpoint information and creation time for the additional nodes are not
    /// displayed until they are completely provisioned" — nothing is listening
    /// for a client to be pointed at while the cluster is being built, so neither
    /// its nodes ([`CacheNodeRecord::to_modeled`]) nor the cluster-wide spelling
    /// of their address report one. A cluster that HAS been provisioned keeps
    /// reporting the address it is reached at for the rest of its life, including
    /// while it is torn down: the delete acknowledgement is a snapshot of the
    /// cluster as it leaves.
    ///
    /// WHICH address that is, is [`crate::state::cache_data_plane`]'s answer: the
    /// socket this emulator opened for the cache where it serves one, and the
    /// name ElastiCache's own zone would carry for a cache whose clients speak a
    /// protocol this emulator has nothing to answer with.
    pub fn publishes_endpoint(&self) -> bool {
        self.status != STATUS_CREATING
    }

    /// Record that every node of this cluster is owed a reboot before it runs
    /// the values its cache parameter group holds: what
    /// `CacheParameterGroupStatus$ParameterApplyStatus` reports as
    /// `pending-reboot` and `CacheNodeIdsToReboot` names, until
    /// `RebootCacheCluster` restarts them.
    ///
    /// The one write of that deferral, so a parameter CHANGED on the group a
    /// cluster runs
    /// ([`ComAmazonawsElasticacheAmazonelasticachev9State::defer_parameter_change_to_reboot`])
    /// and a cluster MOVED onto another group leave the same state behind.
    pub fn defer_parameters_to_reboot(&mut self) {
        for node in &mut self.nodes {
            node.parameter_group_status = PARAMETER_APPLY_STATUS_PENDING_REBOOT.to_string();
        }
    }

    /// What `CacheParameterGroupStatus$ParameterApplyStatus` reports for this
    /// cluster's association with its parameter group: the group's values are
    /// applied to the cluster only once every node runs them, so a cluster with
    /// any node still owed a reboot is pending one; see
    /// [`CacheNodeRecord::parameter_group_status`].
    pub fn parameter_apply_status(&self) -> &'static str {
        if self.cache_node_ids_to_reboot().is_empty() {
            PARAMETER_APPLY_STATUS
        } else {
            PARAMETER_APPLY_STATUS_PENDING_REBOOT
        }
    }

    /// The nodes `CacheParameterGroupStatus$CacheNodeIdsToReboot` names: "a
    /// list of the cache node IDs which need to be rebooted for parameter
    /// changes to be applied", in the cluster's own node order.
    pub fn cache_node_ids_to_reboot(&self) -> Vec<String> {
        self.nodes
            .iter()
            .filter(|node| node.parameter_group_status == PARAMETER_APPLY_STATUS_PENDING_REBOOT)
            .map(|node| node.cache_node_id.clone())
            .collect()
    }

    /// This record as the modelled `CacheCluster`.
    ///
    /// `CacheNodes` is populated only when the caller asked for it
    /// (`DescribeCacheClusters$ShowCacheNodeInfo`) AND the cluster is past the
    /// states that report cluster-level information only; see
    /// [`CacheClusterRecord::reports_node_detail`]. `include_nodes` is `true`
    /// for the create / modify / delete responses, which carry the cluster's
    /// own node list.
    pub fn to_modeled(&self, include_nodes: bool) -> CacheCluster {
        CacheCluster {
            cache_cluster_id: Some(self.cache_cluster_id.clone()),
            configuration_endpoint: self.publishes_endpoint().then(|| Endpoint {
                // The value the publishers below wrote ([`Self::publish_served_endpoint`],
                // [`Self::publish_served_configuration_endpoint`]): the `.cfg` name the
                // cluster's own VPC resolves for this endpoint where it was placed in one, and
                // the address the socket serving it answers at otherwise.
                address: Some(self.endpoint_address.clone()),
                port: Some(self.endpoint_port),
            }),
            // "The URL of the web page where you can download the latest
            // ElastiCache client library": the page this emulator serves it at,
            // so a client that follows the URL stays inside the emulator rather
            // than being sent to a host it does not own.
            client_download_landing_page: Some(self.client_download_landing_page()),
            cache_node_type: self.cache_node_type.clone(),
            engine: Some(self.engine.clone()),
            // "The version of the cache engine that is used in this cluster":
            // the RELEASE the cluster runs. ElastiCache names some engine
            // versions by their version LINE alone (`6.2`, `7.1`), which is the
            // spelling a create has to use and the one the catalog publishes,
            // and the cluster runs that line's release ([`patch_release`]).
            engine_version: Some(patch_release(&self.engine, &self.engine_version).to_string()),
            cache_cluster_status: Some(self.status.clone()),
            num_cache_nodes: Some(self.num_cache_nodes),
            preferred_availability_zone: self.preferred_availability_zone(),
            // Outposts: `CreateCacheCluster` refuses every Outpost member,
            // because this emulator provisions no Outpost capacity to place a
            // cluster in.
            preferred_outpost_arn: None,
            cache_cluster_create_time: Some(::aws_smithy_types::DateTime::from(self.created_at)),
            preferred_maintenance_window: Some(self.preferred_maintenance_window.clone()),
            pending_modified_values: Some(self.pending_modified_values.to_modeled()),
            notification_configuration: self.notification_topic_arn.as_ref().map(|arn| {
                NotificationConfiguration {
                    topic_arn: Some(arn.clone()),
                    // The STORED status, not a constant: "notifications are sent
                    // only if the status is active", and a modify that pauses
                    // them leaves the topic configured and reports it
                    // `inactive`.
                    topic_status: Some(self.notification_topic_status.clone()),
                }
            }),
            // Cache security groups (the pre-VPC, EC2-Classic mechanism) cannot
            // exist here: the whole surface is closed for this account, see
            // [`CACHE_SECURITY_GROUPS_UNSUPPORTED`] — so the list ElastiCache
            // always serializes is reported EMPTY rather than withheld, which is
            // how a client reads "this cluster is in none".
            cache_security_groups: Some(Vec::new()),
            cache_parameter_group: Some(CacheParameterGroupStatus {
                cache_parameter_group_name: Some(self.cache_parameter_group_name.clone()),
                parameter_apply_status: Some(self.parameter_apply_status().to_string()),
                // "A list of the cache node IDs which need to be rebooted for
                // parameter changes to be applied": the list is always
                // serialized, and is empty while the nodes already run the
                // group's current values.
                cache_node_ids_to_reboot: Some(self.cache_node_ids_to_reboot()),
            }),
            cache_subnet_group_name: self.cache_subnet_group_name.clone(),
            cache_nodes: (include_nodes && self.reports_node_detail())
                .then(|| self.nodes.iter().map(CacheNodeRecord::to_modeled).collect()),
            auto_minor_version_upgrade: self.auto_minor_version_upgrade,
            security_groups: (!self.security_group_ids.is_empty()).then(|| {
                self.security_group_ids
                    .iter()
                    .map(|id| SecurityGroupMembership {
                        security_group_id: Some(id.clone()),
                        status: Some(SECURITY_GROUP_STATUS.to_string()),
                    })
                    .collect()
            }),
            // The group this cluster is a member of, set when
            // `CreateReplicationGroup` minted it as one of the group's member
            // clusters.
            replication_group_id: self.replication_group_id.clone(),
            snapshot_retention_limit: self.snapshot_retention_limit,
            snapshot_window: self.snapshot_window.clone(),
            auth_token_enabled: Some(self.auth_token_enabled),
            auth_token_last_modified_date: self
                .auth_token_last_modified
                .map(::aws_smithy_types::DateTime::from),
            transit_encryption_enabled: self.transit_encryption_enabled,
            // At-rest and in-transit encryption, and the network members: each
            // is resolved when the cluster is created, so a read reports the
            // posture the cluster has rather than nothing (see
            // [`ComAmazonawsElasticacheAmazonelasticachev9State::insert_cluster`]).
            at_rest_encryption_enabled: self.at_rest_encryption_enabled,
            arn: Some(self.arn.clone()),
            // Log delivery "for the replication group", and the configurations
            // themselves: both are resolved when the cache is created, so the
            // flag carries the posture this cluster was created with and the list
            // is serialized empty for a cluster delivering no logs.
            replication_group_log_delivery_enabled: self.replication_group_log_delivery_enabled,
            log_delivery_configurations: Some(
                self.log_delivery_configurations
                    .iter()
                    .map(LogDeliveryRecord::to_modeled)
                    .collect(),
            ),
            network_type: self.network_type.clone(),
            ip_discovery: self.ip_discovery.clone(),
            // The in-transit encryption MODE is set when a replication group is
            // created; `CreateCacheCluster` has no member for it, so a
            // standalone cluster carries none.
            transit_encryption_mode: self.transit_encryption_mode.clone(),
            // This cluster's own delete-protection flag, which every projection
            // of a cluster carries; see
            // [`CacheClusterRecord::delete_protection`].
            delete_protection: Some(self.delete_protection),
        }
    }
}
