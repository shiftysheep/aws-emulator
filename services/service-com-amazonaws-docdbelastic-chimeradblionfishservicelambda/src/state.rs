// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-docdbelastic-chimeradblionfishservicelambda service.
//!
//! The elastic-cluster lifecycle is stateful: `CreateCluster` mints a record here,
//! every reader renders its response from the record, and `DeleteCluster` removes it.
//! The record types below are the persisted form, and a response body is built either by
//! one of their projections onto the modelled wire shapes —
//! [`ClusterRecord::as_cluster`], [`ClusterRecord::as_cluster_in_list`],
//! [`ClusterRecord::as_resource_pending_maintenance_action`],
//! [`SnapshotRecord::as_snapshot`] and [`SnapshotRecord::as_snapshot_in_list`] — or, where
//! the output shape is a copy of something the record already holds in the modelled form,
//! by the handler itself: `ListTagsForResource` copies the record's tag map into
//! `ListTagsForResourceOutput`, and `TagResource` and `UntagResource` answer an output
//! with no members at all. A value a response must not disclose therefore has to be kept
//! out of EVERY one of those, which is what [`ClusterRecord`] records for the `@sensitive`
//! administrator password.

use crate::ops::types::{
    Cluster, ClusterInList, ClusterSnapshot, ClusterSnapshotInList, ConflictException,
    PendingMaintenanceActionDetails, ResourceNotFoundException, ResourcePendingMaintenanceAction,
    ServiceQuotaExceededException, Shard, ValidationException, SNAPSHOT_TYPE_VALUES,
};
use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

/// The secret a store authenticates its own pagination cursors under, and the width of the
/// authenticator a cursor carries: the one place this workspace keeps that construction,
/// so a listing of this service tells a cursor it ISSUED from one a caller wrote without a
/// scheme of its own ([`encode_page_token`], [`decode_page_token`]).
pub use ::service_common::page_tokens::{PageTokenKey, AUTHENTICATOR_BYTES};

/// The MongoDB-wire DATA PLANE of an elastic cluster: the socket the cluster answers on, the
/// documents behind it, and the address `clusterEndpoint` publishes.
pub mod cluster_data_plane;

/// What this store remembers about the `@idempotencyToken` its cluster writes carry, so a
/// retry of one of them is answered with what the call it repeats produced.
pub mod idempotency;

/// The CUSTOMER MANAGED KMS key a resource of this store is encrypted with: how the
/// identifier a request names it by is resolved to the key, which keys KMS will not encrypt
/// under, and the authorization this service holds on the key while the resource exists.
pub mod customer_key;

/// How long a change to a resource this store ALREADY holds — what `UpdateCluster`,
/// `StopCluster` or `StartCluster` applies to a cluster that was already there — stays
/// in flight for a further call that ACTS on that resource.
///
/// A cluster carries one change at a time: while the change it has taken is still in
/// flight the cluster is not available for the next one, which is the refusal
/// [`ensure_modifiable`], [`ensure_available`], [`ensure_startable`] and
/// [`ensure_deletable`] answer from the record's own transient status — the status the
/// call that started the change reported to its own caller. This span is what makes the
/// outcome of two overlapping changes decided rather than a race: it is wide enough that
/// a second call arriving right after the first still meets the refusal on a machine
/// under load.
///
/// It is NOT how long the transient status is withheld from a call that only REPORTS the
/// resource: the settled status is owed from the moment the call that started the change
/// answers, so a reporting operation materialises it however soon it looks
/// ([`SettlingRecord::settle_reported`]). The emulator never sleeps for either — the
/// instant is stored on the record.
///
/// A resource a call MINTS has no such span at all: see [`mint_in_flight_until`].
const SETTLE_AFTER: Duration = Duration::from_secs(3);

/// Per-service state for com-amazonaws-docdbelastic-chimeradblionfishservicelambda. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsDocdbelasticChimeradblionfishservicelambdaState {
    /// Every live elastic cluster, keyed by its `clusterArn`. `BTreeMap` so
    /// `ListClusters` pages in a stable, total order without sorting on every call.
    ///
    /// This map, [`cluster_names`](Self::cluster_names) and
    /// [`cluster_planes`](Self::cluster_planes) are the three collections one minted
    /// cluster occupies, and are written together by
    /// [`register_minted_cluster`](Self::register_minted_cluster) — the one site that
    /// enumerates them for a mint, as `DeleteCluster` is the one site that undoes it.
    pub clusters: BTreeMap<String, ClusterRecord>,
    /// `clusterName` -> `clusterArn`, so a duplicate name is refused with
    /// `ConflictException` instead of minting a second cluster with the same name.
    pub cluster_names: BTreeMap<String, String>,
    /// Every cluster snapshot, keyed by its `snapshotArn`.
    pub snapshots: BTreeMap<String, SnapshotRecord>,
    /// `snapshotName` -> `snapshotArn`, so a duplicate snapshot name is refused
    /// without a linear scan of `snapshots`.
    ///
    /// Keyed by the name's CASE-FOLDED form ([`snapshot_name_key`]), because a snapshot
    /// name identifies one snapshot whatever its spelling — reach it through
    /// [`snapshot_arn_by_name`](Self::snapshot_arn_by_name),
    /// [`claim_snapshot_name`](Self::claim_snapshot_name) and
    /// [`release_snapshot_name`](Self::release_snapshot_name) rather than keying it by
    /// hand, so one spelling of the key serves every operation that mints, reads or
    /// frees a snapshot name.
    pub snapshot_names: BTreeMap<String, String>,
    /// The socket this emulator answers each cluster's MongoDB wire on, keyed by the
    /// cluster's `clusterArn`, holding that cluster's documents with it
    /// ([`cluster_data_plane`]).
    ///
    /// Kept beside the records rather than on them, because a record is a cloneable value
    /// and a live socket is not. Dropping an entry closes the port, which is what deleting
    /// the cluster does.
    pub cluster_planes: cluster_data_plane::ClusterDataPlanes,
    /// Which client token has already served which cluster write, so a RETRY of an
    /// `@idempotent` cluster write is answered with the cluster that call produced
    /// instead of acting a second time ([`idempotency`]).
    pub client_tokens: idempotency::IdempotencyLedger,
    /// The secret THIS store's pagination cursors are authenticated under: drawn from the
    /// system's randomness when the store is created, held only in memory and never
    /// reported ([`PageTokenKey`], whose own `Debug` renders nothing of it, so the derived
    /// `Debug` above cannot leak it).
    ///
    /// It is what lets a paginated read tell a `nextToken` one of its listings ISSUED from
    /// one a caller wrote: the positions this store offered are the only ones it resumes
    /// from. Reach it through [`page_token_key`](Self::page_token_key).
    page_token_key: PageTokenKey,
}

impl ComAmazonawsDocdbelasticChimeradblionfishservicelambdaState {
    /// The secret this store's cursors are authenticated under.
    ///
    /// Handed out by value — [`PageTokenKey`] is `Copy` — so a listing takes the key off
    /// the store and goes on to borrow the records it is about to report in the same
    /// critical section.
    pub fn page_token_key(&self) -> PageTokenKey {
        self.page_token_key
    }

    /// Resolve the cluster a request ADDRESSES by `clusterArn`, or the refusal it is
    /// answered when this store holds none under that ARN.
    ///
    /// Every operation addressed to one cluster reaches its record through this reader, so
    /// the 404 such a request is answered is worded in ONE place: the resource class, the
    /// sentence and the identifier the refusal reports ([`not_found`]) are stated here and
    /// nowhere else, and a handler that resolves the cluster twice in one critical section
    /// cannot word the two refusals differently.
    ///
    /// The reader itself writes NOTHING — a caller that acts on the record settles it
    /// ([`SettlingRecord::settle_unless_in_flight`]) and a caller that reports it settles
    /// it as a report ([`SettlingRecord::settle_reported`]), because which of the two a call
    /// owes the record is the calling operation's own contract.
    pub fn cluster_mut(
        &mut self,
        cluster_arn: &str,
    ) -> Result<&mut ClusterRecord, ResourceNotFoundException> {
        self.clusters
            .get_mut(cluster_arn)
            .ok_or_else(|| not_found(ResourceKind::Cluster, cluster_arn))
    }

    /// Resolve the snapshot a request ADDRESSES by `snapshotArn`, or the refusal it is
    /// answered when this store holds none under that ARN.
    ///
    /// The snapshot class's half of [`cluster_mut`](Self::cluster_mut), with the same
    /// contract: one site words the refusal, and the reader writes nothing of its own.
    pub fn snapshot_mut(
        &mut self,
        snapshot_arn: &str,
    ) -> Result<&mut SnapshotRecord, ResourceNotFoundException> {
        self.snapshots
            .get_mut(snapshot_arn)
            .ok_or_else(|| not_found(ResourceKind::ClusterSnapshot, snapshot_arn))
    }

    /// Take the snapshot a delete addresses OUT of this store, or answer that same refusal
    /// when it holds none under that ARN.
    ///
    /// A delete resolves and removes the record in one step, so that the refusal a second
    /// delete of one ARN meets is the reader's: the record is gone rather than flagged.
    /// Because the resolution and the removal are one step, the settle a record-reaching
    /// call owes its record is paid HERE rather than by the caller — the record the caller
    /// is handed is no longer in the store for it to settle — and it is the decision a call
    /// that ACTS on the record asks ([`SettlingRecord::settle_unless_in_flight`]), because
    /// taking the snapshot away is an action on it and not a report of it. So the record a
    /// delete goes on to decide from carries the status the clock owes it, exactly as the
    /// record every other call of this store reaches does
    /// ([`tags_of_mut`](Self::tags_of_mut)).
    pub fn remove_snapshot(
        &mut self,
        snapshot_arn: &str,
    ) -> Result<SnapshotRecord, ResourceNotFoundException> {
        let mut record = self
            .snapshots
            .remove(snapshot_arn)
            .ok_or_else(|| not_found(ResourceKind::ClusterSnapshot, snapshot_arn))?;
        record.settle_unless_in_flight();
        Ok(record)
    }

    /// The tags persisted on the resource `arn` names, whichever kind of taggable
    /// resource this service owns it is, or `None` when this store holds no resource
    /// under that ARN.
    ///
    /// A tagging call is addressed by ARN alone, so the lookup spans every taggable
    /// collection rather than one kind's: the ARN is each record's own key, so at most
    /// one collection can hold it.
    ///
    /// Resolving the resource also MATERIALISES the transition the clock already owes
    /// its record ([`tags_of_mut`](Self::tags_of_mut)), exactly as every other call that
    /// reaches a record of this store does.
    pub fn tags_of(&mut self, arn: &str) -> Option<&BTreeMap<String, String>> {
        self.tags_of_mut(arn).map(|tags| &*tags)
    }

    /// The same lookup as [`tags_of`](Self::tags_of), for the tagging operations that
    /// WRITE the map: the tags live on the resource's own record, so adding and
    /// removing them is an edit of that record and never of a map beside it.
    ///
    /// The ONE write this lookup makes by itself is the settle: the record it resolves
    /// completes the status move the clock has owed it since the call that started that
    /// move answered ([`SettlingRecord::settle_reported`]), which is what every other call
    /// reaching a
    /// record of this store does, so which call a client happens to make never decides
    /// what status its next call meets.
    pub fn tags_of_mut(&mut self, arn: &str) -> Option<&mut BTreeMap<String, String>> {
        if let Some(cluster) = self.clusters.get_mut(arn) {
            cluster.settle_reported();
            return Some(&mut cluster.tags);
        }
        let snapshot = self.snapshots.get_mut(arn)?;
        snapshot.settle_reported();
        Some(&mut snapshot.tags)
    }

    /// The ARN of the snapshot already holding the name `name`, or `None` when the name
    /// is free.
    ///
    /// The comparison is case-insensitive ([`snapshot_name_key`]), so a name an existing
    /// snapshot holds is taken in every spelling of it.
    pub fn snapshot_arn_by_name(&self, name: &str) -> Option<&String> {
        self.snapshot_names.get(&snapshot_name_key(name))
    }

    /// Record that the snapshot `arn` holds the name `name`, so a later request asking
    /// for that name in any spelling is refused.
    pub fn claim_snapshot_name(&mut self, name: &str, arn: &str) {
        self.snapshot_names
            .insert(snapshot_name_key(name), arn.to_string());
    }

    /// Free the name `name`, so a snapshot minted after the one holding it is gone may
    /// take it again.
    pub fn release_snapshot_name(&mut self, name: &str) {
        self.snapshot_names.remove(&snapshot_name_key(name));
    }

    /// How many BYTES of captured cluster data every snapshot this store holds adds up to,
    /// which is what [`MAX_SNAPSHOT_DATA_BYTES`] bounds.
    ///
    /// Data two snapshots hold JOINTLY — a copy and the snapshot it was copied from, which
    /// share one immutable capture — is counted once, because that is what it occupies: a
    /// copy of a snapshot stores no second set of documents.
    pub fn snapshot_data_bytes(&self) -> usize {
        let mut counted: ::std::collections::BTreeSet<usize> = ::std::collections::BTreeSet::new();
        self.snapshots
            .values()
            .filter(|record| {
                counted.insert(::std::sync::Arc::as_ptr(&record.data) as usize)
            })
            .map(|record| record.data.documents.bytes())
            .sum()
    }

    /// Register `record` as a cluster this store has just MINTED, and project the cluster
    /// the minting call answers with.
    ///
    /// A minted cluster occupies three of this store's collections AT ONCE, each held for
    /// its own reason: the cluster-name index, which is what makes a second cluster of
    /// that name a conflict; the record map, which every reader renders its response
    /// from; and the socket map, whose entry is the open port the record's `@required`
    /// `clusterEndpoint` publishes — so a cluster missing from any one of them is a
    /// cluster this emulator reports but cannot serve. The set is therefore enumerated
    /// HERE, once, for every call that mints a cluster, as `DeleteCluster` is the single
    /// site that undoes it.
    ///
    /// The transition a mint owes the cluster is started here too
    /// ([`ClusterRecord::begin_mint_transition`]), so what this returns is the projection
    /// that reports the transient status to the minting call's own caller, taken from the
    /// very record that was stored.
    pub fn register_minted_cluster(
        &mut self,
        mut record: ClusterRecord,
        plane: cluster_data_plane::ClusterDataPlane,
    ) -> Cluster {
        // The minting response reports the new cluster CREATING; the clock owes it the
        // settled status from the moment that call answers, so the next caller to look
        // sees it settled.
        record.begin_mint_transition(STATUS_CREATING);

        let cluster = record.as_cluster();
        let cluster_arn = record.cluster_arn.clone();
        self.cluster_names
            .insert(record.cluster_name.clone(), cluster_arn.clone());
        self.clusters.insert(cluster_arn.clone(), record);
        // The socket is held beside the record, because dropping the handle closes the
        // port: it lives exactly as long as the cluster does.
        self.cluster_planes.insert(&cluster_arn, plane);
        cluster
    }
}

/// How this service compares two snapshot names: case-folded, so names differing only
/// in case are ONE name.
///
/// Source: `CopyClusterSnapshotInput$targetSnapshotName` doc — "This parameter is not
/// case sensitive", the only statement this service's model makes about the case of a
/// snapshot name, and a statement about the identifier rather than about one operation:
/// every operation that mints a snapshot takes a name out of the same space. The
/// spelling the request sent is what the record carries and what a reader reports back —
/// unlike `clusterName`, which the model additionally documents as "stored as a lowercase
/// string" — so the folding lives in the index key alone.
pub fn snapshot_name_key(name: &str) -> String {
    name.to_lowercase()
}

/// One persisted elastic cluster.
///
/// `admin_user_password` is held because `UpdateCluster` can change it and a restore of a
/// snapshot keeps it, and it reaches NO response body. The record has three projections
/// onto modelled wire shapes — [`as_cluster`](ClusterRecord::as_cluster),
/// [`as_cluster_in_list`](ClusterRecord::as_cluster_in_list) and
/// [`as_resource_pending_maintenance_action`](ClusterRecord::as_resource_pending_maintenance_action)
/// — and none of them reads this field; none of the shapes they build has such a member.
/// Two places DO copy the secret off the record, and neither of them is a response:
/// [`source_config`](ClusterRecord::source_config), which puts it on the
/// [`SourceClusterConfig`] every [`SnapshotRecord`] persists — a struct projected onto no
/// modelled shape — and the cluster's data plane, which turns it into the credential a
/// session on the cluster's endpoint authenticates against
/// ([`cluster_data_plane::refresh_credentials`]). A projection or a consumer added to this
/// record is one more site this list has to name. `Debug` is written by hand rather than
/// derived so the secret cannot reach a log or a panic message either — the model marks it
/// `@sensitive`.
#[derive(Clone)]
pub struct ClusterRecord {
    pub cluster_name: String,
    pub cluster_arn: String,
    pub status: String,
    pub cluster_endpoint: String,
    pub create_time: String,
    pub admin_user_name: String,
    pub admin_user_password: String,
    pub auth_type: String,
    pub shard_capacity: i32,
    pub shard_count: i32,
    pub shard_instance_count: Option<i32>,
    pub vpc_security_group_ids: Vec<String>,
    pub subnet_ids: Vec<String>,
    pub preferred_maintenance_window: String,
    pub preferred_backup_window: Option<String>,
    pub backup_retention_period: Option<i32>,
    pub kms_key_id: String,
    /// The grants KMS holds for this cluster on the CUSTOMER MANAGED key it is encrypted
    /// with ([`customer_key`]). Empty for a cluster encrypted with the account's default
    /// key, which is not the account's key to authorize on, and for one whose key KMS
    /// established nothing about.
    ///
    /// Held because an authorization outlives nothing it was taken for: `DeleteCluster`
    /// retires exactly these, so `kms:ListGrants` on the key reports none for this service
    /// once the cluster is gone.
    pub key_grants: Vec<customer_key::KeyGrant>,
    pub shards: Vec<ShardRecord>,
    pub tags: BTreeMap<String, String>,
    /// The maintenance actions that are pending for this cluster, as
    /// `GetPendingMaintenanceAction` reports them and `ApplyPendingMaintenanceAction`
    /// opts in to them.
    ///
    /// A pending maintenance action exists because the SERVICE scheduled an engine, OS
    /// or security update for the cluster — no request creates one — so a cluster this
    /// emulator mints starts with nothing pending, exactly as a cluster AWS has just
    /// created does. Both maintenance operations read the list from here rather than
    /// assuming what it holds.
    pub pending_maintenance_actions: Vec<PendingMaintenanceActionDetails>,
    /// The change this cluster is carrying, if any: its settled status has been owed
    /// since the call that started it answered, and a call that ACTS on the cluster still
    /// meets it in flight until this instant ([`SETTLE_AFTER`]). `None` once the
    /// transition has been materialised.
    pub change_in_flight_until: Option<Instant>,
}

/// One shard of a persisted cluster.
#[derive(Debug, Clone)]
pub struct ShardRecord {
    pub shard_id: String,
    pub create_time: String,
    pub status: String,
}

/// The source cluster's configuration a snapshot carries so a restore can rebuild the
/// cluster from it.
///
/// These are the members `RestoreClusterFromSnapshot` needs that the modelled
/// `ClusterSnapshot` shape does NOT report on the wire; the ones it does report
/// (`adminUserName`, `kmsKeyId`, `subnetIds`, `vpcSecurityGroupIds`) stay on
/// [`SnapshotRecord`] itself and are not duplicated here. Holding them on the snapshot
/// is what lets a restore rebuild the cluster after the source cluster is gone.
///
/// `admin_user_password` is held for the same reason [`ClusterRecord`] holds it — a
/// restored cluster keeps the source's administrator credentials — and `Debug` is
/// written by hand so the `@sensitive` value cannot reach a log or a panic message.
#[derive(Clone)]
pub struct SourceClusterConfig {
    pub admin_user_password: String,
    pub auth_type: String,
    pub shard_capacity: i32,
    pub shard_count: i32,
    pub shard_instance_count: Option<i32>,
    pub preferred_maintenance_window: String,
    pub preferred_backup_window: Option<String>,
    pub backup_retention_period: Option<i32>,
}

impl ::std::fmt::Debug for SourceClusterConfig {
    /// Everything except the administrator password, which is `@sensitive` and so is
    /// rendered as a fixed placeholder.
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("SourceClusterConfig")
            .field("admin_user_password", &"<redacted>")
            .field("auth_type", &self.auth_type)
            .field("shard_capacity", &self.shard_capacity)
            .field("shard_count", &self.shard_count)
            .field("shard_instance_count", &self.shard_instance_count)
            .field(
                "preferred_maintenance_window",
                &self.preferred_maintenance_window,
            )
            .field("preferred_backup_window", &self.preferred_backup_window)
            .field("backup_retention_period", &self.backup_retention_period)
            .finish()
    }
}

/// One persisted cluster snapshot.
#[derive(Debug, Clone)]
pub struct SnapshotRecord {
    pub snapshot_name: String,
    pub snapshot_arn: String,
    pub cluster_arn: String,
    pub snapshot_creation_time: String,
    pub cluster_creation_time: String,
    pub status: String,
    pub snapshot_type: String,
    pub admin_user_name: String,
    pub kms_key_id: String,
    pub subnet_ids: Vec<String>,
    pub vpc_security_group_ids: Vec<String>,
    pub tags: BTreeMap<String, String>,
    /// The rest of the source cluster's configuration, captured when the snapshot was
    /// taken, so `RestoreClusterFromSnapshot` can rebuild a cluster from it.
    pub source_config: SourceClusterConfig,
    /// The source cluster's DATA, captured when the snapshot was taken: a copy of the
    /// documents it held and of which of its collections were sharded on which key
    /// ([`cluster_data_plane::CapturedData`]).
    ///
    /// This is what a snapshot of an elastic cluster IS — the record of that cluster's
    /// data — so `RestoreClusterFromSnapshot` rebuilds a cluster whose endpoint serves
    /// those documents, and goes on doing so once the cluster they were copied from has
    /// been deleted and its own volume dropped with its socket.
    pub data: cluster_data_plane::SnapshotData,
    /// The change this snapshot is carrying; see
    /// [`ClusterRecord::change_in_flight_until`]. `None` once it has been materialised.
    pub change_in_flight_until: Option<Instant>,
}

impl ::std::fmt::Debug for ClusterRecord {
    /// Everything except the administrator password, which is `@sensitive` and so is
    /// rendered as a fixed placeholder.
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.debug_struct("ClusterRecord")
            .field("cluster_name", &self.cluster_name)
            .field("cluster_arn", &self.cluster_arn)
            .field("status", &self.status)
            .field("cluster_endpoint", &self.cluster_endpoint)
            .field("create_time", &self.create_time)
            .field("admin_user_name", &self.admin_user_name)
            .field("admin_user_password", &"<redacted>")
            .field("auth_type", &self.auth_type)
            .field("shard_capacity", &self.shard_capacity)
            .field("shard_count", &self.shard_count)
            .field("shard_instance_count", &self.shard_instance_count)
            .field("vpc_security_group_ids", &self.vpc_security_group_ids)
            .field("subnet_ids", &self.subnet_ids)
            .field(
                "preferred_maintenance_window",
                &self.preferred_maintenance_window,
            )
            .field("preferred_backup_window", &self.preferred_backup_window)
            .field("backup_retention_period", &self.backup_retention_period)
            .field("kms_key_id", &self.kms_key_id)
            .field("key_grants", &self.key_grants)
            .field("shards", &self.shards)
            .field("tags", &self.tags)
            .field(
                "pending_maintenance_actions",
                &self.pending_maintenance_actions,
            )
            .field("change_in_flight_until", &self.change_in_flight_until)
            .finish()
    }
}

/// A record of this store that carries a pending status transition.
///
/// ONE rule decides whether a stored transition is materialised, for every kind of
/// resource this store holds: the change a record carries stays in flight until the
/// instant the call that started it fixed
/// ([`change_in_flight_until`](Self::change_in_flight_until)), so a call that ACTS on the
/// record completes the move only once that instant has passed
/// ([`settle_unless_in_flight`](Self::settle_unless_in_flight)), while a call that REPORTS
/// the record completes it however soon it looks
/// ([`settle_reported`](Self::settle_reported)). Both decisions are stated here and
/// nowhere else, so what makes a transition due cannot be one thing for a cluster and
/// another for a snapshot.
///
/// Only WHAT completing the move writes is per record
/// ([`apply_settled`](Self::apply_settled)): a cluster's settled status is fanned out over
/// every shard it owns, a snapshot's is [`STATUS_ACTIVE`].
///
/// It is the seam [`page_of`] settles through as well, so a listing pages whichever
/// collection it is walking without each listing remembering to settle the records the
/// walk looks at.
pub trait SettlingRecord {
    /// The instant until which the change this record is carrying stays in flight for a
    /// call that ACTS on it, or `None` when it carries no change at all.
    fn change_in_flight_until(&self) -> Option<Instant>;

    /// Complete the transition this record is carrying: the settled status wherever this
    /// kind of record reports one, and no change left in flight.
    ///
    /// The one per-record part of the rule, reached through the two methods below — they
    /// are what decide WHETHER the move is owed yet.
    fn apply_settled(&mut self);

    /// Materialise the transition for a call that ACTS on this record, once the change it
    /// carries is no longer in flight.
    ///
    /// A resource carries one change at a time, so until then the transient status is what
    /// such a call is answered from — the state refusal [`ensure_modifiable`],
    /// [`ensure_available`], [`ensure_startable`] and [`ensure_deletable`] answer
    /// ([`SETTLE_AFTER`]).
    fn settle_unless_in_flight(&mut self) {
        if self
            .change_in_flight_until()
            .is_some_and(|until| Instant::now() >= until)
        {
            self.apply_settled();
        }
    }

    /// Materialise the transition for a call that REPORTS this record.
    ///
    /// The settled status is owed from the moment the call that started the transition
    /// answered — that response is the one answer which observed the resource mid
    /// transition — so by the time any later call arrives the move is one this record was
    /// owed whether or not anybody looked, and a client that polls for the settled
    /// resource converges on its FIRST poll whatever its poll interval is. Nothing is
    /// brought forward: reporting the resource is the service announcing the change it
    /// already made.
    fn settle_reported(&mut self) {
        if self.change_in_flight_until().is_some() {
            self.apply_settled();
        }
    }
}

impl ClusterRecord {
    /// Start a status transition of a cluster this store already holds: the transient
    /// `status` now, the settled status that transient one leads to ([`settled_status`])
    /// owed from the moment this call answers, and the change in flight for a further
    /// call that ACTS on the cluster until [`in_flight_until`].
    ///
    /// A transient status that settles in itself — [`STATUS_DELETING`], the status of a
    /// cluster that is going away — is started through here too: the status this call
    /// reports is then the last one the cluster carries, whoever looks next.
    pub fn begin_transition(&mut self, status: &str) {
        self.begin_transition_in_flight_until(status, in_flight_until());
    }

    /// Start the transition a MINT owes the cluster it has just built: the transient
    /// `status` for this call's own response, and nothing serialised against it
    /// ([`mint_in_flight_until`]) — a minted cluster carries no change against a previous
    /// state — so the next caller to look, reader or writer, is answered the settled
    /// cluster.
    pub fn begin_mint_transition(&mut self, status: &str) {
        self.begin_transition_in_flight_until(status, mint_in_flight_until());
    }

    /// The one writer of a transition: the transient status on the cluster and every
    /// shard it owns ([`write_status`](Self::write_status)), and how long the change stays
    /// in flight for a call that acts on it.
    fn begin_transition_in_flight_until(&mut self, status: &str, in_flight_until: Instant) {
        self.write_status(status);
        self.change_in_flight_until = Some(in_flight_until);
    }

    /// The one writer of a cluster's status: a status written on the cluster is written on
    /// every shard it owns, so no caller can be answered a cluster whose shards report
    /// something else. Both ends of a transition go through here — the transient status
    /// ([`begin_transition_in_flight_until`](Self::begin_transition_in_flight_until)) and
    /// the settled one ([`SettlingRecord::apply_settled`]) — so a value the fan-out grows
    /// is fanned out by every lifecycle path at once.
    fn write_status(&mut self, status: &str) {
        self.status = status.to_string();
        for shard in &mut self.shards {
            shard.status = status.to_string();
        }
    }

    /// Whether this cluster is in its settled available status, so a call that acts
    /// only from that status may act on it.
    ///
    /// The one predicate both status refusals ask ([`ensure_modifiable`] and
    /// [`ensure_available`]), so the two cannot disagree about which cluster is settled
    /// while answering the refusal each of their operations models. Ask it after
    /// [`SettlingRecord::settle_unless_in_flight`], so the answer is about the status the
    /// cluster is owed rather than the one it was left in.
    pub fn is_settled_available(&self) -> bool {
        self.status == STATUS_ACTIVE
    }

    /// The modelled `Cluster` for this record. Every `@required` member is populated.
    pub fn as_cluster(&self) -> Cluster {
        Cluster {
            cluster_name: self.cluster_name.clone(),
            cluster_arn: self.cluster_arn.clone(),
            status: self.status.clone(),
            cluster_endpoint: self.cluster_endpoint.clone(),
            create_time: self.create_time.clone(),
            admin_user_name: self.admin_user_name.clone(),
            auth_type: self.auth_type.clone(),
            shard_capacity: self.shard_capacity,
            shard_count: self.shard_count,
            vpc_security_group_ids: self.vpc_security_group_ids.clone(),
            subnet_ids: self.subnet_ids.clone(),
            preferred_maintenance_window: self.preferred_maintenance_window.clone(),
            kms_key_id: self.kms_key_id.clone(),
            shards: Some(
                self.shards
                    .iter()
                    .map(|shard| Shard {
                        shard_id: shard.shard_id.clone(),
                        create_time: shard.create_time.clone(),
                        status: shard.status.clone(),
                    })
                    .collect(),
            ),
            backup_retention_period: self.backup_retention_period,
            preferred_backup_window: self.preferred_backup_window.clone(),
            shard_instance_count: self.shard_instance_count,
        }
    }

    /// The summary form `ListClusters` returns.
    pub fn as_cluster_in_list(&self) -> ClusterInList {
        ClusterInList {
            cluster_name: self.cluster_name.clone(),
            cluster_arn: self.cluster_arn.clone(),
            status: self.status.clone(),
        }
    }

    /// The modelled `ResourcePendingMaintenanceAction` for this cluster: the ARN the
    /// actions belong to, and every action currently pending for it.
    ///
    /// The details list is always present, and empty for a cluster with nothing
    /// pending, which is how the service reports "this resource has no pending
    /// maintenance action" — not as a missing member and not as a not-found refusal.
    pub fn as_resource_pending_maintenance_action(&self) -> ResourcePendingMaintenanceAction {
        ResourcePendingMaintenanceAction {
            resource_arn: Some(self.cluster_arn.clone()),
            pending_maintenance_action_details: Some(self.pending_maintenance_actions.clone()),
        }
    }

    /// The configuration a snapshot of this cluster captures, so a restore of that
    /// snapshot rebuilds the cluster even after this record is gone.
    ///
    /// This is the one projection of the record that copies the `@sensitive`
    /// administrator password, and what it copies the password onto is a PERSISTED struct
    /// ([`SourceClusterConfig`]) that no handler renders onto a wire shape — see
    /// [`ClusterRecord`] for the whole set of sites that read the field.
    pub fn source_config(&self) -> SourceClusterConfig {
        SourceClusterConfig {
            admin_user_password: self.admin_user_password.clone(),
            auth_type: self.auth_type.clone(),
            shard_capacity: self.shard_capacity,
            shard_count: self.shard_count,
            shard_instance_count: self.shard_instance_count,
            preferred_maintenance_window: self.preferred_maintenance_window.clone(),
            preferred_backup_window: self.preferred_backup_window.clone(),
            backup_retention_period: self.backup_retention_period,
        }
    }
}

impl SettlingRecord for ClusterRecord {
    fn change_in_flight_until(&self) -> Option<Instant> {
        self.change_in_flight_until
    }

    /// The settled status the transient one leads to ([`settled_status`]), written on the
    /// cluster and on every shard it owns, and no change left in flight. A cluster that is
    /// being stopped settles stopped, and one that is being built, changed or restarted
    /// settles available.
    fn apply_settled(&mut self) {
        let settled = settled_status(&self.status);
        self.change_in_flight_until = None;
        self.write_status(settled);
    }
}

impl SnapshotRecord {
    /// Start the transition a MINT owes the snapshot it has just built: the transient
    /// `status` for this call's own response (`CREATING` for a snapshot taken of a
    /// cluster, `COPYING` for one copied from another snapshot), and nothing serialised
    /// against it ([`mint_in_flight_until`]) — a minted snapshot carries no change
    /// against a previous state — so the next caller to look, reader or writer, is
    /// answered the settled snapshot.
    pub fn begin_mint_transition(&mut self, status: &str) {
        self.write_transition(status, Some(mint_in_flight_until()));
    }

    /// Start the transition of a snapshot that is GOING AWAY: the transient `status`
    /// ([`STATUS_DELETING`]) for the delete's own response, with nothing owed after it,
    /// because the record is gone and so no later call reports it at all.
    pub fn begin_terminal_transition(&mut self, status: &str) {
        self.write_transition(status, None);
    }

    /// The one writer of a snapshot's status: both ends of a transition go through here
    /// — the transient status a minting or deleting call reports
    /// ([`begin_mint_transition`](Self::begin_mint_transition),
    /// [`begin_terminal_transition`](Self::begin_terminal_transition)) and the settled one
    /// ([`SettlingRecord::apply_settled`]) — so the status and how long the change it
    /// starts stays in flight are written together and no site can set one and forget the
    /// other.
    fn write_transition(&mut self, status: &str, in_flight_until: Option<Instant>) {
        self.status = status.to_string();
        self.change_in_flight_until = in_flight_until;
    }

    /// The modelled `ClusterSnapshot` for this record.
    pub fn as_snapshot(&self) -> ClusterSnapshot {
        ClusterSnapshot {
            subnet_ids: self.subnet_ids.clone(),
            snapshot_name: self.snapshot_name.clone(),
            snapshot_arn: self.snapshot_arn.clone(),
            snapshot_creation_time: self.snapshot_creation_time.clone(),
            cluster_arn: self.cluster_arn.clone(),
            cluster_creation_time: self.cluster_creation_time.clone(),
            status: self.status.clone(),
            vpc_security_group_ids: self.vpc_security_group_ids.clone(),
            admin_user_name: self.admin_user_name.clone(),
            kms_key_id: self.kms_key_id.clone(),
            snapshot_type: Some(self.snapshot_type.clone()),
        }
    }

    /// The summary form `ListClusterSnapshots` returns. Every member of
    /// `ClusterSnapshotInList` is `@required`, so all five are populated from the
    /// record.
    pub fn as_snapshot_in_list(&self) -> ClusterSnapshotInList {
        ClusterSnapshotInList {
            snapshot_name: self.snapshot_name.clone(),
            snapshot_arn: self.snapshot_arn.clone(),
            cluster_arn: self.cluster_arn.clone(),
            status: self.status.clone(),
            snapshot_creation_time: self.snapshot_creation_time.clone(),
        }
    }
}

impl SettlingRecord for SnapshotRecord {
    fn change_in_flight_until(&self) -> Option<Instant> {
        self.change_in_flight_until
    }

    /// The settled status, and no change left in flight. Every transition a snapshot takes
    /// is started by the call that MINTS it, and the one that takes it away leaves no
    /// record behind, so [`STATUS_ACTIVE`] is the only status a snapshot settles into.
    fn apply_settled(&mut self) {
        self.write_transition(STATUS_ACTIVE, None);
    }
}

/// `Status` values this crate names. The full value set is `AUTH_VALUES`' sibling
/// `STATUS_VALUES` in `ops::types`; these are the ones the cluster and snapshot
/// lifecycles use.
pub const STATUS_CREATING: &str = "CREATING";
pub const STATUS_ACTIVE: &str = "ACTIVE";
pub const STATUS_UPDATING: &str = "UPDATING";
pub const STATUS_DELETING: &str = "DELETING";
pub const STATUS_STOPPING: &str = "STOPPING";
pub const STATUS_STOPPED: &str = "STOPPED";
pub const STATUS_STARTING: &str = "STARTING";

/// The status a snapshot being copied from another snapshot carries until the clock
/// owes it `ACTIVE`; `CopyClusterSnapshot` is the only operation that starts it.
pub const STATUS_COPYING: &str = "COPYING";

/// The settled status the clock owes a cluster that is now in the transient status
/// `transient`.
///
/// A transient status names work the service is carrying out, and the work decides
/// where it ends: stopping a cluster ends with it stopped, a cluster being deleted is
/// going away and so is owed no other status, and every other transient status this
/// emulator starts — building, changing or restarting a cluster — ends with it
/// available. All of them are modelled `Status` values (`ops::types::STATUS_VALUES`).
pub fn settled_status(transient: &str) -> &'static str {
    match transient {
        STATUS_STOPPING => STATUS_STOPPED,
        STATUS_DELETING => STATUS_DELETING,
        _ => STATUS_ACTIVE,
    }
}

/// The `OptInType` values the maintenance-action opt-in path names.
///
/// Source: `smithy_query(query="shape", shape="OptInType")` reports the wire values as
/// `IMMEDIATE` / `NEXT_MAINTENANCE` / `APPLY_ON` / `UNDO_OPT_IN`, which is also the
/// scaffold's own `ops::types::OPT_IN_TYPE_VALUES`.
pub const OPT_IN_APPLY_ON: &str = "APPLY_ON";
pub const OPT_IN_IMMEDIATE: &str = "IMMEDIATE";
pub const OPT_IN_NEXT_MAINTENANCE: &str = "NEXT_MAINTENANCE";
pub const OPT_IN_UNDO_OPT_IN: &str = "UNDO_OPT_IN";

/// The `SnapshotType` a caller-requested snapshot carries (`CreateClusterSnapshot`);
/// AWS reserves `AUTOMATED` for the ones it takes on the backup window.
///
/// The spelling is the model's: `smithy_query(query="shape", shape="SnapshotType")`
/// reports the wire values as `MANUAL` / `AUTOMATED`, and the scaffold's own
/// `ops::types::SNAPSHOT_TYPE_VALUES` ("the values `SnapshotType` accepts on the
/// wire") agrees. The lowercase `manual` / `automated` in the member's prose is how
/// the documentation writes them in a sentence, not a second wire spelling.
pub const SNAPSHOT_TYPE_MANUAL: &str = "MANUAL";

/// The signing / ARN namespace for this service, as `OPERATIONS.md` records it.
pub const ARN_SERVICE: &str = "docdb-elastic";

/// The region this request is scoped to, read from its SigV4 credential scope.
///
/// A request that carries no parseable scope (an unsigned call to an emulator with
/// authentication off) is treated as `us-east-1`, the emulator-wide default.
pub fn request_region(parts: &::smithy_server_runtime::http::request::Parts) -> String {
    ::emulator_server::sigv4_credential_scope(&parts.headers)
        .map(|scope| scope.region)
        .unwrap_or_else(|| "us-east-1".to_string())
}

/// Until when a change to a resource this store ALREADY holds, started now, stays in
/// flight for a further call that ACTS on that resource ([`SETTLE_AFTER`]).
///
/// The settled status the change leads to is owed from the moment the call that started
/// it answers, so a call that REPORTS the resource materialises the transition however
/// soon it looks ([`SettlingRecord::settle_reported`]); this instant only decides how long
/// the resource is unavailable for the NEXT change.
pub fn in_flight_until() -> Instant {
    Instant::now() + SETTLE_AFTER
}

/// Until when the transition a MINT starts stays in flight: no longer than the minting
/// call itself.
///
/// A resource a call mints — a cluster, a cluster restored from a snapshot, a snapshot, a
/// copy of one — reports its transient status (`CREATING`, `COPYING`) in the response of
/// the call that minted it, which is the one answer that observed the resource mid
/// transition. It carries no change against a previous state, so nothing is serialised
/// against it: the FIRST caller to look at the record afterwards — reader or writer — is
/// answered the settled resource rather than being made to look again, and a client that
/// creates a resource and then polls for it converges on its first poll, whatever its
/// poll interval is.
///
/// Nothing is withheld by this: whoever looks next materialises a move that was already
/// owed at that instant whether or not anybody called.
pub fn mint_in_flight_until() -> Instant {
    Instant::now()
}

/// Now, as the UTC instant string every `*Time` member of this service carries.
///
/// The modelled members are `String`, not `timestamp`, and documented as "in
/// Universal Coordinated Time (UTC)", so this renders RFC 3339 / ISO 8601 with a `Z`
/// offset through `aws_smithy_types`' own formatter rather than inventing a format.
pub fn now_utc() -> String {
    ::aws_smithy_types::DateTime::from(SystemTime::now())
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

/// Monotonic counter mixed into every minted id, so two ids minted inside the same
/// clock tick still differ. Only [`new_resource_id`] reads it.
static MINT_COUNTER: ::std::sync::atomic::AtomicU64 = ::std::sync::atomic::AtomicU64::new(0);

/// A fresh server-generated resource id, in the 8-4-4-4-12 lowercase-hex shape an
/// elastic cluster or snapshot id has.
///
/// Uniqueness comes from the monotonic counter, not from the clock, so two ids minted
/// within one tick (or after the clock steps back) are still distinct; the counter is
/// hashed only so a caller cannot read a sequence number out of an id and predict the
/// next one. This mirrors `mint_id` in the pinpoint service's `state.rs`.
pub fn new_resource_id() -> String {
    use ::sha2::{Digest, Sha256};
    use ::std::sync::atomic::Ordering;

    let counter = MINT_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or_default();
    let digest = Sha256::digest(format!("{counter}:{nanos}").as_bytes());
    // 16 bytes is exactly the 32 hex characters the five groups below consume.
    let rendered = ::hex::encode(&digest[..16]);
    format!(
        "{}-{}-{}-{}-{}",
        &rendered[0..8],
        &rendered[8..12],
        &rendered[12..16],
        &rendered[16..20],
        &rendered[20..32]
    )
}

/// `arn:aws:docdb-elastic:<region>:<account>:<resource>` for this emulator's account.
pub fn docdb_elastic_arn(region: &str, resource: &str) -> String {
    ::emulator_server::emulator_arn(ARN_SERVICE, region, resource)
}

/// What a cluster-minting operation answers when this emulator could open no socket for the
/// cluster's data plane at all (an emulator driven on a runtime that binds none).
///
/// `clusterEndpoint` is "The URL used to connect to the elastic cluster", so a cluster this
/// emulator cannot serve has no endpoint to publish: the create answers the modelled server
/// failure rather than storing a cluster whose required endpoint names an address nothing
/// answers the cluster's wire at — least of all a host under Amazon DocumentDB's own DNS zone,
/// which resolves to nothing on the machine this emulator runs on or, worse, at genuine
/// infrastructure.
pub const DATA_PLANE_UNAVAILABLE: &str =
    "The elastic cluster's connection endpoint could not be opened.";

/// The tag `ListClusters` stamps on the cursors it issues.
///
/// A cursor is a position in ONE listing's walk, so every listing has its own tag and
/// no two tags are a prefix of one another: a token carries the tag of the listing
/// that issued it, and that listing alone reads it as a start key.
pub const CLUSTERS_PAGE_TOKEN_TAG: &str = "docdb-elastic/clusters#";

/// The tag `ListClusterSnapshots` stamps on the cursors it issues.
pub const CLUSTER_SNAPSHOTS_PAGE_TOKEN_TAG: &str = "docdb-elastic/cluster-snapshots#";

/// The tag `ListPendingMaintenanceActions` stamps on the cursors it issues.
pub const PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG: &str =
    "docdb-elastic/pending-maintenance-actions#";

/// Encode a pagination cursor for the listing tagged `tag`: the key the NEXT page of
/// THAT listing starts at, authenticated under the issuing store's own key.
///
/// Authenticated, then hex-encoded, so the token a caller gets back is opaque,
/// round-trips through a URI query parameter unchanged whatever the key contains, and is
/// distinguishable both from any other string a caller might send and from the cursors
/// this service's other listings issue. The authenticator is what makes the token's
/// ORIGIN decidable: the tag and the key are both values a caller can write for itself,
/// so a cursor carrying nothing else would be a position any caller can name, where the
/// cursors a listing hands out are the only positions in its walk. It is computed over
/// the tag AS WELL as the key ([`PageTokenKey::mint`] over the tagged cursor), so a
/// cursor one listing issued authenticates no position in a sibling's walk.
pub fn encode_page_token(token_key: &PageTokenKey, tag: &str, next_key: &str) -> String {
    ::hex::encode(token_key.mint(&format!("{tag}{next_key}")))
}

/// Decode a cursor produced by [`encode_page_token`] under `tag`; `None` when the token
/// is not one of this store's cursors, carries another listing's tag and so names no
/// position in this one's walk, or carries a key this listing never issued a cursor at.
///
/// A token is one of this service's cursors only when it is spelled exactly as
/// [`encode_page_token`] spells it, so the decode re-encodes the bytes it read and
/// accepts the token only when that reproduces it character for character. A different
/// spelling of an issued cursor's bytes — upper- or mixed-case hex digits, which a mint
/// emitting lowercase hex can never emit — is a token this service never issued and
/// names no position in any listing's walk.
///
/// Spelling, tag and key are all values a caller holding a token can rewrite, so what
/// decides that this STORE minted this exact token is the authenticator it carries
/// ([`PageTokenKey::cursor_of`], the constant-time check over the whole of it): a token
/// whose cursor or authenticator anyone but the issuing store wrote — a caller, another
/// store, a previous run of this process — carries no cursor at all.
pub fn decode_page_token(token_key: &PageTokenKey, tag: &str, token: &str) -> Option<String> {
    let bytes = ::hex::decode(token).ok()?;
    if ::hex::encode(&bytes) != token {
        return None;
    }
    let cursor = token_key.cursor_of(&bytes)?;
    cursor.strip_prefix(tag).map(str::to_string)
}

/// The key range a list operation's page starts at, from the `nextToken` the request
/// carried and the tag of the listing reading it.
///
/// Every list operation reads its cursor the same way, so the rule lives here once: a
/// `nextToken` THIS listing issued ([`encode_page_token`] under the same `tag`, from the
/// store the read is answered out of) names the key the page starts at, INCLUSIVE, and
/// any other token — one a caller made up, or one a sibling listing of this service
/// handed out, which names no position in this listing's collection — is a refused
/// request, a `ValidationException` (HTTP 400), rather than an arbitrary start key or a
/// silently empty page. A request naming no token starts at the first key the store holds.
pub fn page_start_bound(
    token_key: &PageTokenKey,
    tag: &str,
    next_token: Option<&str>,
) -> Result<std::ops::Bound<String>, ValidationException> {
    match next_token {
        None => Ok(std::ops::Bound::Unbounded),
        Some(token) => decode_page_token(token_key, tag, token)
            .map(std::ops::Bound::Included)
            .ok_or_else(|| {
                invalid_input(
                    token,
                    "NextToken must be a pagination token this service issued.",
                )
            }),
    }
}

/// One page of a listing: the entries the request is answered with, and the cursor the
/// NEXT page of THAT listing resumes at — `None` once no further record the request's
/// filters select is left.
#[derive(Debug)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_token: Option<String>,
}

/// The page a listing answers with: the walk from `first` over `records`, narrowed to
/// the records `selects` keeps, projected by `project`, at most `page_size` entries
/// long, cursored under `tag`.
///
/// Every list operation produces its page the same way, so the rule lives here once,
/// beside the way they all read the cursor back in ([`page_start_bound`]):
///
/// * every record the walk LOOKS AT has the move the clock owed it completed
///   ([`SettlingRecord::settle_reported`]) before anything about the entry is decided, so
///   neither which listing a client happens to call, nor which filter it happens to
///   send, nor where its page happens to end decides what status its next call meets;
/// * a record the request's filters exclude contributes no entry and the walk carries
///   on past it, because such a record is not data this request is answered with at all;
/// * only then is the page asked whether it is full, so a cursor names a record this
///   request would really have reported — a response carries one only while matching
///   data is left, which is what the output member documents;
/// * the cursor is [`encode_page_token`] under this listing's own `tag` at the key of
///   that record, INCLUSIVE, and the walk stops there: the next page resumes at it and
///   re-applies the filters, so the record the cursor names is neither lost nor listed
///   twice.
///
/// What the walk REACHES is therefore the records from `first` up to and INCLUDING the
/// first selected record the page has no room for, and nothing past that one: the page's
/// own entries, every record the filters excluded along the way, and the record the
/// cursor names. That reach is bounded by the collection rather than by `page_size`, and
/// it is the cursor rule above that makes it so — a response carries a cursor only while
/// matching data is left (`ListClustersOutput$nextToken`: "If there is no more data in
/// the responce, the `nextToken` will not be returned.") — so deciding whether to mint
/// one at all means finding the next record the filters select, and the records they
/// exclude lie between. A request whose filters select nothing therefore reaches the end
/// of the collection, reports an empty page and mints no cursor, however small a
/// `page_size` it named; what bounds that walk is the collection's own ceiling
/// ([`MAX_CLUSTERS`], [`MAX_CLUSTER_SNAPSHOTS`]).
pub fn page_of<R: SettlingRecord, T>(
    records: &mut BTreeMap<String, R>,
    token_key: &PageTokenKey,
    tag: &str,
    first: std::ops::Bound<String>,
    page_size: usize,
    selects: &dyn Fn(&R) -> bool,
    project: &dyn Fn(&R) -> T,
) -> Page<T> {
    let mut items = Vec::new();
    let mut next_token = None;
    for (key, record) in records.range_mut((first, std::ops::Bound::Unbounded)) {
        record.settle_reported();
        if !selects(record) {
            continue;
        }
        if items.len() == page_size {
            next_token = Some(encode_page_token(token_key, tag, key));
            break;
        }
        items.push(project(record));
    }
    Page { items, next_token }
}

/// How many entries a listing answers a request with, from the `maxResults` that request
/// carried.
///
/// Every list operation reads its page size the same way, so the rule lives here once,
/// beside the way they all read their cursor ([`page_start_bound`]) and walk their page
/// ([`page_of`]): a request naming `maxResults` is answered at most that many entries, and
/// a request naming NONE is answered the largest page the member can ask for. The bounds
/// a named value must lie within are the model's, and the boundary validator has already
/// refused anything outside them by the time this runs, so nothing is clamped here that
/// would hide a change to them.
///
/// That largest page is one value for every listing this serves, because the CEILING of
/// the member's modelled range is one value for all of them, even though their floors are
/// not: `ListClustersInput$maxResults` and `ListPendingMaintenanceActionsInput$maxResults`
/// are modelled `range(min: 1, max: 100)` and `ListClusterSnapshotsInput$maxResults`
/// `range(min: 20, max: 100)` — so a request naming no `maxResults` is answered
/// [`DEFAULT_PAGE_SIZE`], the ceiling all three share.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results.unwrap_or(DEFAULT_PAGE_SIZE) as usize
}

/// The page size every listing of this service answers a request that names no
/// `maxResults` with: the largest page the member can ask for, as [`page_size`] documents.
pub const DEFAULT_PAGE_SIZE: i32 = 100;

/// The wording every handler uses when the shared engine does not carry this
/// service's store. It is a server-side fault, so it is answered as the modelled
/// `InternalServerException` (HTTP 500) — never with a freshly built engine.
pub const STORE_UNREACHABLE: &str =
    "the DocDB Elastic store is not reachable from this engine instance";

/// The default `kmsKeyId` a cluster created without one reports.
///
/// `CreateClusterInput$kmsKeyId` documents that "If an encryption key is not
/// specified, Amazon DocumentDB uses the default encryption key that KMS creates for
/// your account"; DocumentDB reports that case as this sentinel rather than as an
/// account-specific key ARN.
pub const AWS_OWNED_KMS_KEY: &str = "AWS_OWNED_KMS_KEY";

/// The days `preferredMaintenanceWindow` may name.
///
/// Source: `CreateClusterInput$preferredMaintenanceWindow` doc — "Valid days: Mon,
/// Tue, Wed, Thu, Fri, Sat, Sun".
pub const MAINTENANCE_DAYS: &[&str] = &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The fewest minutes a `preferredMaintenanceWindow` may cover.
///
/// Source: `CreateClusterInput$preferredMaintenanceWindow` doc, identical on
/// `UpdateClusterInput$preferredMaintenanceWindow` — "Constraints: Minimum 30-minute
/// window."
pub const MAINTENANCE_WINDOW_MIN_MINUTES: u32 = 30;

/// How many minutes the weekly cycle a `ddd:hh24:mi-ddd:hh24:mi` window names covers:
/// the window carries a day of the week and no date, so its two ends lie inside one
/// week and an end earlier in the week than the start belongs to the week after.
const MINUTES_PER_WEEK: u32 = MAINTENANCE_DAYS.len() as u32 * 24 * 60;

/// The inclusive bounds `shardCapacity` lies within; inside them it must be a power
/// of two.
///
/// Source: `CreateClusterInput$shardCapacity` doc — "Maximum is 64. Allowed values
/// are 2, 4, 8, 16, 32, 64", which is exactly the powers of two from 2 to 64, and the
/// form the service's own refusal of the member states the rule in.
pub const SHARD_CAPACITY_RANGE: (i32, i32) = (2, 64);

/// The largest `shardCount` a cluster may have.
///
/// Source: `CreateClusterInput$shardCount` doc — "Maximum is 32".
pub const SHARD_COUNT_MAX: i32 = 32;

/// The inclusive length bounds of `adminUserPassword`, and the characters it may not
/// contain.
///
/// Source: `CreateClusterInput$adminUserPassword` doc — "Must contain from 8 to 100
/// characters. Cannot contain a forward slash (/), double quote ("), or the "at"
/// symbol (@)".
pub const PASSWORD_LEN: (usize, usize) = (8, 100);
pub const PASSWORD_FORBIDDEN: &[char] = &['/', '"', '@'];

/// The inclusive bounds of the character DOMAIN `adminUserPassword` is drawn from: the
/// printable ASCII characters, space through tilde.
///
/// Source: the other half of the same doc sentence [`PASSWORD_FORBIDDEN`] quotes —
/// `UpdateClusterInput$adminUserPassword` states it as one sentence, "This password can
/// contain any printable ASCII character except forward slash (/), double quote ("), or
/// the "at" symbol (@)", and `CreateClusterInput$adminUserPassword` as "The password can
/// contain any printable ASCII characters" plus the excepted three. A character outside
/// these bounds prints nothing (a C0 control such as NUL, TAB, LF or BEL, or DEL) or is
/// not an ASCII character at all, so the domain admits neither.
pub const PASSWORD_PRINTABLE_ASCII: (char, char) = (' ', '~');

/// Whether `value` is one of the printable ASCII characters [`PASSWORD_PRINTABLE_ASCII`]
/// bounds.
pub fn is_printable_ascii(value: char) -> bool {
    let (first, last) = PASSWORD_PRINTABLE_ASCII;
    (first..=last).contains(&value)
}

/// The inclusive length bound shared by `clusterName` and `adminUserName`.
///
/// Source: their `CreateClusterInput` docs — "from 1 to 63".
pub const NAME_LEN: (usize, usize) = (1, 63);

// ---------------------------------------------------------------------------
// Resource guards
//
// Every record below is created by a caller and reclaimed only by an explicit
// delete, so each growth site carries a cap: the store lives for the life of the
// process and a caller must not be able to grow it without limit. The record
// COUNTS are emulator resource guards (AWS publishes soft, account-level limits for
// elastic clusters that an emulator cannot meaningfully mirror); the per-request
// value bounds are the service's own documented or modelled limits where it has
// them.
// ---------------------------------------------------------------------------

/// The most elastic clusters this emulator holds at once. Emulator resource guard:
/// `CreateCluster` answers `ServiceQuotaExceededException` past it, which is the
/// error the operation models for a quota, and `DeleteCluster` frees a slot.
pub const MAX_CLUSTERS: usize = 100;

/// The most cluster snapshots this emulator holds at once. Emulator resource guard;
/// `DeleteClusterSnapshot` frees a slot.
pub const MAX_CLUSTER_SNAPSHOTS: usize = 500;

/// The most BYTES of captured cluster data this emulator holds across every snapshot at
/// once.
///
/// Emulator resource guard. A snapshot carries a COPY of the documents its cluster held
/// ([`cluster_data_plane::CapturedData`]), so the snapshot count alone no longer bounds what
/// this store holds: `CreateClusterSnapshot` answers `ServiceQuotaExceededException` past
/// this — the error the operation models for a quota — and `DeleteClusterSnapshot` frees the
/// bytes with the record. Sized at four whole cluster volumes, the volume's own ceiling being
/// what bounds ONE capture, so no snapshot of a cluster a caller could plausibly fill is ever
/// refused for it.
pub const MAX_SNAPSHOT_DATA_BYTES: usize = 4
    * ::service_com_amazonaws_docdb_amazonrdsv19::state::cluster_data_plane::documents::MAX_VOLUME_BYTES;

/// The most tags one resource carries.
///
/// Source: `UntagResourceInput$tagKeys` is modelled `length(min: 0, max: 50)`, so no
/// resource can hold more than 50 distinct tag keys.
pub const MAX_TAGS: usize = 50;

/// The inclusive length bounds of a tag key and a tag value (the AWS-wide tag limits).
pub const MAX_TAG_KEY_LEN: usize = 128;
pub const MAX_TAG_VALUE_LEN: usize = 256;

/// The most entries `subnetIds` or `vpcSecurityGroupIds` may carry, and the longest
/// one entry may be. Emulator resource guards: the model bounds neither, and both are
/// stored verbatim on the record.
pub const MAX_NETWORK_IDS: usize = 64;
pub const MAX_NETWORK_ID_LEN: usize = 255;

/// The inclusive length bounds of `snapshotName`.
///
/// Source: `CreateClusterSnapshotInput$snapshotName` carries a member-level
/// `length(min: 1, max: 63)` (`smithy_query(query="operation",
/// operation="CreateClusterSnapshot")`). The name is stored verbatim on the record
/// AND as the key of the name index, so it is bounded here too rather than relying on
/// the boundary validator alone.
pub const SNAPSHOT_NAME_LEN: (usize, usize) = (1, 63);

/// The longest `kmsKeyId` this service stores: an ARN, an alias or a key id, all of
/// which fit inside the AWS maximum ARN length.
pub const MAX_KMS_KEY_ID_LEN: usize = 2048;

/// A `ValidationException` (HTTP 400) for a request value this service refuses.
///
/// The service states such a refusal as one sentence: the subject it is about, then
/// the rule that subject broke — `Invalid Input - '<subject>'. <rule>` — and it
/// carries that sentence in `message` and nothing else, which is why
/// `ValidationException` declares `reason` and `fieldList` unsupported (see
/// `ops::types::shared_types`).
///
/// `subject` is the rejected value as the request spelled it, which is what a caller
/// recognises. Where the value cannot be stated back — it is `@sensitive`, it is a
/// list or a map rather than a scalar, or the rule it broke is its own length, so
/// restating it would repeat the oversized input — the subject is the name of the
/// member it arrived on instead. `rule` is a full sentence, ending in a period, that
/// names the member and states what it must be.
pub fn invalid_input(subject: &str, rule: &str) -> ValidationException {
    ValidationException {
        message: format!("Invalid Input - '{subject}'. {rule}"),
    }
}

/// A `ValidationException` (HTTP 400) for a `clusterName` outside the form this
/// service documents for that member.
///
/// The service does NOT state this one in the `Invalid Input - '<subject>'. <rule>`
/// form [`invalid_input`] builds: it words a rejected cluster name as its own
/// sentence, the fixed text `Invalid cluster name - ` followed by the name exactly as
/// the request spelled it and a period, and carries that in `message` and nothing
/// else. The name is the only variable part.
pub fn invalid_cluster_name(value: &str) -> ValidationException {
    ValidationException {
        message: format!("Invalid cluster name - {value}."),
    }
}

/// The `ValidationException` (HTTP 400) for a restore asked to mint a cluster under a
/// name an existing cluster already holds.
///
/// A restore does not word this as the `Invalid Input - '<subject>'. <rule>` sentence
/// [`invalid_input`] builds, nor as the duplicate-name conflict a create answers
/// ([`ResourceKind::duplicate_name_message`]): it states the rule that was broken —
/// cluster names are compared case-insensitively, so a name is free only when NO
/// cluster holds it in any spelling — and then names BOTH names it compared, the one
/// the request spelled and the one the cluster already in state carries. Those two are
/// the only variable parts; the rest of the sentence is fixed text.
///
/// `requested` is therefore the name exactly as the request spelled it (which is what a
/// caller recognises, and may differ in case from the stored one) and `existing` is the
/// stored name of the cluster holding it.
pub fn cluster_name_taken(requested: &str, existing: &str) -> ValidationException {
    ValidationException {
        message: format!(
            "Invalid cluster name: Cluster names are case-insensitive and cannot be the same as \
             name as an existing cluster. Cluster name {requested} is not valid because cluster \
             {existing} exists."
        ),
    }
}

/// The member name as this service spells it inside a refusal sentence: the modelled
/// member name with an initial capital (`shardCapacity` -> `ShardCapacity`, the
/// spelling the recorded refusal of that member uses).
fn member_label(member: &str) -> String {
    let mut chars = member.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

/// Refuse a `shardCapacity` outside the documented value domain.
pub fn validate_shard_capacity(member: &str, value: i32) -> Result<(), ValidationException> {
    let (min, max) = SHARD_CAPACITY_RANGE;
    if (min..=max).contains(&value) && (value as u32).is_power_of_two() {
        return Ok(());
    }
    Err(invalid_input(
        &value.to_string(),
        &format!(
            "{} must be a power of 2 within [{min}, {max}].",
            member_label(member)
        ),
    ))
}

/// Refuse a `shardCount` outside 1..=[`SHARD_COUNT_MAX`].
pub fn validate_shard_count(member: &str, value: i32) -> Result<(), ValidationException> {
    if (1..=SHARD_COUNT_MAX).contains(&value) {
        return Ok(());
    }
    Err(invalid_input(
        &value.to_string(),
        &format!(
            "{} should be between 1 and {SHARD_COUNT_MAX}.",
            member_label(member)
        ),
    ))
}

/// Refuse a `shardInstanceCount` below 1. The docs name no upper bound, so none is
/// imposed here.
pub fn validate_shard_instance_count(member: &str, value: i32) -> Result<(), ValidationException> {
    if value >= 1 {
        return Ok(());
    }
    Err(invalid_input(
        &value.to_string(),
        &format!("{} must be at least 1.", member_label(member)),
    ))
}

/// Refuse an `adminUserPassword` outside the documented length or character rules.
///
/// The documented domain is a length bound and a character set: from
/// [`PASSWORD_LEN`] characters, each one a printable ASCII character
/// ([`PASSWORD_PRINTABLE_ASCII`]) other than the three [`PASSWORD_FORBIDDEN`] names.
///
/// The value is `@sensitive`, so the refusal names the member and never states the
/// password back.
pub fn validate_admin_user_password(
    member: &str,
    value: &str,
) -> Result<(), ValidationException> {
    let (min, max) = PASSWORD_LEN;
    let label = member_label(member);
    if !(min..=max).contains(&value.chars().count()) {
        return Err(invalid_input(
            member,
            &format!("{label} must contain from {min} to {max} characters."),
        ));
    }
    if value.chars().any(|c| PASSWORD_FORBIDDEN.contains(&c)) {
        return Err(invalid_input(
            member,
            &format!(
                "{label} must not contain a forward slash (/), double quote (\") or the at symbol (@)."
            ),
        ));
    }
    if !value.chars().all(is_printable_ascii) {
        return Err(invalid_input(
            member,
            &format!("{label} must contain only printable ASCII characters."),
        ));
    }
    Ok(())
}

/// Whether `value` matches the name FORM this service documents for the name members
/// that state one, with `min..=max` as that member's own length bound.
///
/// Source: the sentence `CreateClusterInput$clusterName` and
/// `CopyClusterSnapshotInput$targetSnapshotName` both carry — "Must contain from 1 to 63
/// letters, numbers, or hyphens. The first character must be a letter. Cannot end with a
/// hyphen or contain two consecutive hyphens." One predicate, so the two members cannot
/// drift apart on what the same documented sentence admits; they differ only in how the
/// service WORDS the refusal.
fn is_well_formed_name(value: &str, (min, max): (usize, usize)) -> bool {
    (min..=max).contains(&value.chars().count())
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && value.starts_with(|c: char| c.is_ascii_alphabetic())
        && !value.ends_with('-')
        && !value.contains("--")
}

/// Refuse a `clusterName` outside the documented form.
///
/// Source: `CreateClusterInput$clusterName` doc — "Must contain from 1 to 63 letters,
/// numbers, or hyphens. The first character must be a letter. Cannot end with a
/// hyphen or contain two consecutive hyphens".
///
/// That is ONE form, so every way of breaking it — the length bound, the character
/// set, the first character, a trailing or a doubled hyphen — is the same refusal,
/// and the service states it in the sentence [`invalid_cluster_name`] builds rather
/// than in the per-member rule sentence the other members' refusals carry.
pub fn validate_cluster_name(value: &str) -> Result<(), ValidationException> {
    if is_well_formed_name(value, NAME_LEN) {
        Ok(())
    } else {
        Err(invalid_cluster_name(value))
    }
}

/// The administrator names the database engine keeps for itself, which no cluster's
/// `adminUserName` may take over.
///
/// Source: the third constraint `CreateClusterInput$adminUserName` states —
/// "Cannot be a reserved word" — beside the length bound and the character form the
/// other two state. The member documents the constraint without enumerating the words,
/// so what is reserved is what the engine running the cluster already administers
/// itself under: an Amazon DocumentDB elastic cluster is operated by the same
/// Amazon RDS-managed engine family the instance-based clusters are, which creates its
/// own accounts on every database it provisions — the `rdsadmin` superuser it keeps on
/// each of them, beside the replication and monitoring accounts that family's role
/// lists name next to it — so a request asking for an administrator under one of those
/// names is asking for the engine's own account. It is the catalogue the RDS front door
/// of this emulator refuses a `MasterUsername` against for the same reason
/// (`service-com-amazonaws-rds-amazonrdsv19`'s `RESERVED_MASTER_USERNAMES`, whose doc
/// states the source), so the two surfaces of one engine family cannot disagree on what
/// the engine holds. Only names a well-formed `adminUserName` could carry at all are
/// listed: the MongoDB-compatible engine's internal `__system` identity, and any account
/// an engine names with a dot, carry characters the member's own character form already
/// excludes, so neither needs an entry and nothing is refused twice.
///
/// An entry is matched without regard to case ([`is_reserved_admin_user_name`]): the
/// engine holds the account whatever case a request spells it in, so every spelling of
/// a reserved word is that reserved word.
pub const RESERVED_ADMIN_USER_NAMES: &[&str] = &["rdsadmin", "rdsrepladmin", "rdstopmgr"];

/// Whether `value` names one of [`RESERVED_ADMIN_USER_NAMES`], in any case.
pub fn is_reserved_admin_user_name(value: &str) -> bool {
    RESERVED_ADMIN_USER_NAMES
        .iter()
        .any(|reserved| value.eq_ignore_ascii_case(reserved))
}

/// Refuse an `adminUserName` outside the documented form.
///
/// `CreateClusterInput$adminUserName` documents THREE constraints — "Must be from 1 to
/// 63 letters or numbers", "The first character must be a letter" and "Cannot be a
/// reserved word" — and each is refused in its own sentence: the length bound names the
/// member (restating an oversized value would repeat the input), the character form
/// names the rejected value, and so does the reserved word, which a caller recognises
/// and can replace.
pub fn validate_admin_user_name(member: &str, value: &str) -> Result<(), ValidationException> {
    let (min, max) = NAME_LEN;
    let label = member_label(member);
    if !(min..=max).contains(&value.chars().count()) {
        return Err(invalid_input(
            member,
            &format!("{label} must contain from {min} to {max} letters or numbers."),
        ));
    }
    let well_formed = value.chars().all(|c| c.is_ascii_alphanumeric())
        && value.starts_with(|c: char| c.is_ascii_alphabetic());
    if !well_formed {
        return Err(invalid_input(
            value,
            &format!("{label} must begin with a letter and contain only letters or numbers."),
        ));
    }
    // A name of the documented form is still not an administrator the service will
    // mint when the engine reserves it ([`RESERVED_ADMIN_USER_NAMES`]).
    if is_reserved_admin_user_name(value) {
        return Err(invalid_input(
            value,
            &format!("{label} cannot be a reserved word."),
        ));
    }
    Ok(())
}

/// A kind of resource this service owns, named the way AWS names it.
///
/// Each kind has TWO spellings, and they are not interchangeable:
///
/// * the RESOURCE TYPE NAME, which is the capitalised name this service's API gives the
///   resource class itself — the class each operation reads and writes one of, as its
///   own input and output members name it: a `Cluster` (`GetCluster` answers `cluster`,
///   addressed by `clusterArn`) and a `Snapshot` (`GetClusterSnapshot` answers
///   `snapshot`, addressed by `snapshotArn`; `smithy_query(query="operation",
///   operation="GetCluster,GetClusterSnapshot")`). It is what the error shapes'
///   `resourceType` member carries: "The type of the resource that could not be found"
///   (`ResourceNotFoundException$resourceType`) and "The type of the resource where
///   there was an access conflict" (`ConflictException$resourceType`), both
///   `@required`. It is NOT the operation's own name, nor the name of the Smithy
///   structure the class is projected onto on the wire;
/// * the ARN RESOURCE SEGMENT, which is lowercase and hyphenated — `cluster/<id>`,
///   `cluster-snapshot/<id>`.
///
/// Holding both on one value is what keeps an error body from reporting the ARN
/// segment (or this store's own key) where a client reads a resource type, and keeps
/// the ARN segment spelled in exactly one place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    /// An elastic cluster, projected onto the modelled `Cluster` shape.
    Cluster,
    /// An elastic cluster snapshot, projected onto the modelled `ClusterSnapshot` shape.
    ClusterSnapshot,
}

impl ResourceKind {
    /// The AWS resource type NAME, as every `resourceType` member reports it.
    pub const fn type_name(self) -> &'static str {
        match self {
            Self::Cluster => "Cluster",
            Self::ClusterSnapshot => "Snapshot",
        }
    }

    /// The resource segment an ARN of this kind carries, ahead of the resource id.
    pub const fn arn_segment(self) -> &'static str {
        match self {
            Self::Cluster => "cluster",
            Self::ClusterSnapshot => "cluster-snapshot",
        }
    }

    /// The sentence the service answers when a resource of this kind cannot be found.
    ///
    /// The WHOLE message is fixed text, one sentence per resource class: the
    /// identifier the request named is reported in `ResourceNotFoundException$resourceId`
    /// and is never spliced into the message, so the refusal a client logs, localizes or
    /// deduplicates on does not vary per request.
    pub const fn not_found_message(self) -> &'static str {
        match self {
            Self::Cluster => "Unable to find the cluster",
            Self::ClusterSnapshot => "Unable to find the snapshot",
        }
    }

    /// The sentence the service answers when the name a create asked for is already
    /// taken by a resource of this kind.
    ///
    /// Like [`not_found_message`](Self::not_found_message) the WHOLE message is fixed
    /// text, one sentence per resource class: neither the name the request asked for nor
    /// the ARN of the resource already holding it is spliced into it — that ARN is
    /// reported in `ConflictException$resourceId` — so the refusal a client matches,
    /// logs or deduplicates on is the same sentence for every colliding request.
    pub const fn duplicate_name_message(self) -> &'static str {
        match self {
            Self::Cluster => "A cluster already exists with given name",
            Self::ClusterSnapshot => "A snapshot already exists with given name",
        }
    }

    /// The ARN of the resource of this kind with id `resource_id`, in `region`.
    pub fn arn(self, region: &str, resource_id: &str) -> String {
        docdb_elastic_arn(region, &format!("{}/{resource_id}", self.arn_segment()))
    }
}

/// The `ResourceNotFoundException` (HTTP 404) for an ARN this store does not hold.
///
/// The two structured members are what a client branches on: `resourceType` is the
/// AWS resource type name of the kind that was looked up (see [`ResourceKind`]) and
/// `resourceId` is the ARN the request named. The message is the fixed sentence for
/// that resource class ([`ResourceKind::not_found_message`]) and carries neither.
pub fn not_found(kind: ResourceKind, arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: kind.not_found_message().to_string(),
        resource_id: arn.to_string(),
        resource_type: kind.type_name().to_string(),
    }
}

/// What an ARN-ADDRESSED call answers for a `resourceArn` this store holds no record
/// under: fixed text that names no resource class and interpolates nothing.
///
/// The tagging surface (`POST`, `DELETE` and `GET /tags/{resourceArn}`) addresses its
/// resource GENERICALLY — by the whole ARN of ANY resource class this service owns,
/// rather than by a typed identifier of one named class — so it words a miss
/// generically, where each resource's own reader
/// ([`ResourceKind::not_found_message`]) was asked for a resource of one named kind and
/// says which. The WHOLE message is fixed: nothing the request sent appears in it.
pub const TAGGED_RESOURCE_NOT_FOUND: &str = "Resource was not found";

/// The wire error CODE the ARN-ADDRESSED tag operations of this service answer for a
/// `resourceArn` that names no resource.
///
/// It is NOT the `ResourceNotFoundException` the rest of this service answers and the model
/// declares for those three operations: a tag call addresses ANY taggable resource through
/// one ARN member and is served by the shared tagging frontend in front of this service, so
/// the refusal a tag call gets for an ARN that resolves to nothing is that frontend's own
/// `NotFoundException`, stating its own generic [`TAGGED_RESOURCE_NOT_FOUND`] and none of the
/// members a modelled refusal of this service carries. That shape is in no operation's
/// modelled error set, so the refusal travels through
/// [`crate::scaffolded::Scaffolded::unmodeled`].
pub const TAGGING_NOT_FOUND_CODE: &str = "NotFoundException";

/// The HTTP status that refusal carries, the same status the modelled not-found of every
/// other surface of this service carries.
pub const TAGGING_NOT_FOUND_STATUS: u16 = 404;

/// The refusal an ARN-addressed tagging call answers for an ARN this store holds no
/// resource under.
///
/// One constructor for the whole tagging surface, so a tag write, a tag removal and a tag
/// read of the same ARN cannot word one miss three ways.
pub fn tagged_resource_not_found<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::unmodeled(
        TAGGING_NOT_FOUND_CODE,
        TAGGING_NOT_FOUND_STATUS,
        TAGGED_RESOURCE_NOT_FOUND,
    )
}

/// The `ConflictException` (HTTP 409) for a request that collides with the already
/// existing resource `arn` of kind `kind`.
///
/// Same contract as [`not_found`] for the two structured members: the type name of the
/// resource kind and the ARN of the resource the request collided with.
pub fn conflict(kind: ResourceKind, arn: &str, message: String) -> ConflictException {
    ConflictException {
        message,
        resource_id: arn.to_string(),
        resource_type: kind.type_name().to_string(),
    }
}

/// The `ConflictException` (HTTP 409) for a create whose requested name is already held
/// by the resource `existing_arn` of kind `kind`.
///
/// Every operation that mints a NAMED resource of a kind this service owns refuses a
/// name already in use through this one constructor, so the duplicate-name conflict is
/// worded identically wherever it is raised: the fixed sentence of the colliding
/// resource's class ([`ResourceKind::duplicate_name_message`]), with the requested name
/// nowhere in it and the ARN of the resource that already holds the name in `resourceId`.
pub fn name_conflict(kind: ResourceKind, existing_arn: &str) -> ConflictException {
    conflict(
        kind,
        existing_arn,
        kind.duplicate_name_message().to_string(),
    )
}

/// What the service answers when a cluster cannot take the operation asked of it
/// because a change is already in flight on it.
///
/// Like every other refusal sentence here the WHOLE message is fixed text: neither the
/// cluster's name nor the transient status it is in is spliced into it — the cluster is
/// identified by `ConflictException$resourceId` and its class by `resourceType` — so
/// the one refusal a caller is expected to RETRY on is the same sentence for every
/// cluster, every in-flight change and every transient status, which is what lets a
/// client, a waiter or a runbook recognise it.
pub const CLUSTER_IN_USE: &str = "Can't perform operation on cluster as it's in use";

/// Refuse an operation on a cluster whose status does not admit one, for the three calls
/// this service ANSWERS that refusal for — a modification of the cluster
/// (`UpdateCluster`), a snapshot taken of it (`CreateClusterSnapshot`) and an opt-in
/// recorded on one of its pending maintenance actions
/// (`ApplyPendingMaintenanceAction`).
///
/// What picks those three out is what each operation is recorded answering — the statuses
/// it is served from, and the refusal it gets outside them — and never its modelled error
/// set, which bounds the refusals an operation may answer without choosing one of them.
/// `DeleteCluster` is the operation that makes the difference visible: it acts on a stored
/// cluster and models `ConflictException` too (`smithy_query(query="operation",
/// operation="DeleteCluster")`), yet it is not held to this gate, because a delete is
/// SERVED from the transient statuses this gate refuses and is refused only from the two
/// stopped ones, with the `ValidationException` (HTTP 400) of [`ensure_deletable`]. So the
/// three named above are a list of the calls this gate serves, not a census of the calls
/// whose model declares `ConflictException`.
///
/// An elastic cluster carries out one change at a time and serves such a call only from
/// its settled available status. A change the service is still applying leaves the cluster
/// in a transient status — [`STATUS_CREATING`], [`STATUS_UPDATING`], [`STATUS_DELETING`]
/// and the rest of the modelled `Status` values that are not [`STATUS_ACTIVE`] — until the
/// clock settles it, and the settled statuses that are not the available one
/// ([`STATUS_STOPPED`]) name a cluster that is not running at all: a call arriving in any
/// of them is the access conflict `ConflictException` (HTTP 409) reports, not a write.
/// That is what decides, rather than races, a call arriving at a cluster that is already
/// carrying a change: the call that started the change was accepted, and this one is
/// refused for as long as that change is in flight.
///
/// Passing this gate is NOT mutual exclusion between the calls that pass it. Only a caller
/// that goes on to move the cluster into a transient status for the in-flight span
/// ([`ClusterRecord::begin_transition`], which `UpdateCluster` is the operation that calls)
/// closes the gate behind itself; the other two leave the cluster in the available status
/// they were served from — an opt-in is recorded on a pending action of the cluster and a
/// snapshot is minted beside it — so a second such call meets the same open gate and is
/// accepted too.
///
/// Call [`SettlingRecord::settle_unless_in_flight`] first, so a cluster whose change is no
/// longer in flight is judged by the status it is owed and not by the one it was left in.
/// The refusal is worded by [`CLUSTER_IN_USE`], so every state-refused call on every
/// cluster states it identically.
pub fn ensure_modifiable(record: &ClusterRecord) -> Result<(), ConflictException> {
    if record.is_settled_available() {
        return Ok(());
    }
    Err(conflict(
        ResourceKind::Cluster,
        &record.cluster_arn,
        CLUSTER_IN_USE.to_string(),
    ))
}

/// Refuse a lifecycle action on a cluster that is not in its available status.
///
/// A cluster acts on a stop only from its settled available status: `StopCluster`
/// documents that "the elastic cluster must be in the available state", so a cluster the
/// service is still building or changing, or one that is already stopping or stopped, is
/// refused instead of taking the action. The refusal is `ValidationException` (HTTP 400),
/// the refusal the service answers a stop it will not act on; the operation's modelled
/// error set only bounds that answer, and here it leaves nothing else to bound it to —
/// `StopCluster` models no `ConflictException` at all (`smithy_query(query="operation",
/// operation="StopCluster")`). Where a gated operation DOES model one, that still does not
/// decide its refusal: see [`ensure_modifiable`], whose three operations model it and
/// answer it, and [`ensure_deletable`], whose operation models it and answers this 400.
///
/// This gate is the stop's alone, and the status it admits is NOT one a start is served
/// from: `StartCluster` "restarts the stopped elastic cluster", so the gate it asks is
/// the complementary [`ensure_startable`], which admits [`STATUS_STOPPED`] and nothing
/// else. The two therefore admit disjoint statuses — a running cluster takes a stop and
/// refuses a start, a stopped one takes a start and refuses a stop — and no status admits
/// both.
///
/// `action` is the past participle of the action being refused, so the sentence names
/// what the caller asked for; the status the cluster is actually in is reported too, so
/// a caller can tell "not settled yet" from "already stopped". Call
/// [`SettlingRecord::settle_unless_in_flight`] first, so the judgement is on the status the
/// cluster is owed rather than the one it was left in.
pub fn ensure_available(record: &ClusterRecord, action: &str) -> Result<(), ValidationException> {
    if record.is_settled_available() {
        return Ok(());
    }
    Err(invalid_input(
        &record.cluster_arn,
        &format!(
            "The elastic cluster must be in {STATUS_ACTIVE} status to be {action}, but {} is in \
             {} status.",
            record.cluster_name, record.status
        ),
    ))
}

/// Refuse a start of a cluster whose status does not admit one.
///
/// `StartCluster` "restarts the stopped elastic cluster that is specified by clusterARN",
/// so [`STATUS_STOPPED`] is the only status it acts from: a cluster that is already
/// running, one the service is still building or changing, and one that is still stopping
/// are refused instead of taking the action, and the refused cluster keeps the status it
/// had. The refusal is `ValidationException` (HTTP 400), the client refusal the operation
/// models for a request it will not act on (`smithy_query(query="operation",
/// operation="StartCluster")`).
///
/// The model does not state the state machine, so the sentence is recorded behaviour: the
/// service states this one as fixed text that interpolates nothing — not the cluster, not
/// the status it is in.
///
/// Call [`SettlingRecord::settle_unless_in_flight`] first, so a cluster whose stop is no
/// longer in flight is judged by the status it is owed rather than the one it was left in.
/// The complementary gate is [`ensure_available`], the one the stop asks.
pub fn ensure_startable(record: &ClusterRecord) -> Result<(), ValidationException> {
    if record.status == STATUS_STOPPED {
        return Ok(());
    }
    Err(ValidationException {
        message: "Can't start the cluster as it's currently in state unavailable for starting."
            .to_string(),
    })
}

/// The cluster statuses a delete is refused from: a cluster that has been stopped, and
/// one that is on its way to stopped.
///
/// A stopped elastic cluster is not running, so the service cannot tear it down: it has
/// to be started again before it can be deleted. Every other modelled `Status` value
/// (`ops::types::STATUS_VALUES`) either names a running cluster or names one the
/// service could not bring up — [`STATUS_CREATING`], [`STATUS_UPDATING`] and the
/// configuration-failure statuses — and a delete is how a caller gets rid of those, so
/// none of them blocks one.
pub const UNDELETABLE_STATUSES: &[&str] = &[STATUS_STOPPING, STATUS_STOPPED];

/// Refuse a delete of a cluster whose stored status does not admit one
/// ([`UNDELETABLE_STATUSES`]).
///
/// The refusal is `ValidationException` (HTTP 400): the refusal the service answers a
/// delete it will not act on. It is not the only client refusal the operation models —
/// `DeleteCluster` models `ConflictException` (HTTP 409) as well
/// (`smithy_query(query="operation", operation="DeleteCluster")`) — so the modelled set
/// bounds this answer without choosing it, and the two are not interchangeable here: the
/// access conflict [`ensure_modifiable`] answers is for a cluster busy with a change, and
/// a delete is SERVED from exactly those statuses. It is refused only from the settled
/// stopped status and the one leading to it, which name a cluster that is not running
/// rather than one with a change in flight. The service states the refusal as one sentence
/// whose only variable part is the status the cluster is stored in. Ask it after
/// [`SettlingRecord::settle_unless_in_flight`] and BEFORE anything is removed, so the
/// judgement is on the status the cluster is owed and a refused delete leaves the record
/// readable in that status.
pub fn ensure_deletable(record: &ClusterRecord) -> Result<(), ValidationException> {
    if !UNDELETABLE_STATUSES.contains(&record.status.as_str()) {
        return Ok(());
    }
    Err(ValidationException {
        message: format!(
            "Can't delete the cluster because it is in {} state.",
            record.status
        ),
    })
}

/// Refuse a create that would take the cluster count past [`MAX_CLUSTERS`].
pub fn ensure_cluster_capacity(current: usize) -> Result<(), ServiceQuotaExceededException> {
    if current < MAX_CLUSTERS {
        return Ok(());
    }
    Err(ServiceQuotaExceededException {
        message: format!(
            "The maximum number of elastic clusters ({MAX_CLUSTERS}) has been reached; delete one before creating another"
        ),
    })
}

/// Refuse a create that would take the snapshot count past [`MAX_CLUSTER_SNAPSHOTS`].
pub fn ensure_snapshot_capacity(current: usize) -> Result<(), ServiceQuotaExceededException> {
    if current < MAX_CLUSTER_SNAPSHOTS {
        return Ok(());
    }
    Err(ServiceQuotaExceededException {
        message: format!(
            "The maximum number of cluster snapshots ({MAX_CLUSTER_SNAPSHOTS}) has been reached; delete one before creating another"
        ),
    })
}

/// Refuse a snapshot whose captured data would take this store past
/// [`MAX_SNAPSHOT_DATA_BYTES`]: `held` is what every snapshot already holds
/// ([`ComAmazonawsDocdbelasticChimeradblionfishservicelambdaState::snapshot_data_bytes`])
/// and `adding` what the one being taken would add.
pub fn ensure_snapshot_data_capacity(
    held: usize,
    adding: usize,
) -> Result<(), ServiceQuotaExceededException> {
    if held.saturating_add(adding) <= MAX_SNAPSHOT_DATA_BYTES {
        return Ok(());
    }
    Err(ServiceQuotaExceededException {
        message: format!(
            "The maximum amount of cluster snapshot data ({MAX_SNAPSHOT_DATA_BYTES} bytes) has been reached; delete a snapshot before creating another"
        ),
    })
}

/// Refuse a tag map larger than [`MAX_TAGS`], or a key or value longer than the
/// AWS-wide tag limits. Checked before the map is stored, so one request's stored
/// footprint is bounded.
pub fn validate_tags(
    member: &str,
    tags: &::std::collections::HashMap<String, String>,
) -> Result<(), ValidationException> {
    let label = member_label(member);
    ensure_tag_capacity(member, tags.len())?;
    for (key, value) in tags {
        if key.is_empty() || key.chars().count() > MAX_TAG_KEY_LEN {
            return Err(invalid_input(
                member,
                &format!("{label} keys must contain from 1 to {MAX_TAG_KEY_LEN} characters."),
            ));
        }
        if value.chars().count() > MAX_TAG_VALUE_LEN {
            return Err(invalid_input(
                member,
                &format!("{label} values must contain at most {MAX_TAG_VALUE_LEN} characters."),
            ));
        }
    }
    Ok(())
}

/// Refuse a tag count past [`MAX_TAGS`].
///
/// `total` is how many DISTINCT keys the resource would carry once the request is
/// applied, so a request that only overwrites keys the resource already has is not
/// refused for a count it does not change.
pub fn ensure_tag_capacity(member: &str, total: usize) -> Result<(), ValidationException> {
    if total <= MAX_TAGS {
        return Ok(());
    }
    Err(invalid_input(
        member,
        &format!(
            "{} must not contain more than {MAX_TAGS} entries.",
            member_label(member)
        ),
    ))
}

/// Refuse a `subnetIds` / `vpcSecurityGroupIds` list longer than
/// [`MAX_NETWORK_IDS`], or an entry longer than [`MAX_NETWORK_ID_LEN`].
pub fn validate_id_list(member: &str, ids: &[String]) -> Result<(), ValidationException> {
    let label = member_label(member);
    if ids.len() > MAX_NETWORK_IDS {
        return Err(invalid_input(
            member,
            &format!("{label} must not contain more than {MAX_NETWORK_IDS} entries."),
        ));
    }
    if ids
        .iter()
        .any(|id| id.is_empty() || id.chars().count() > MAX_NETWORK_ID_LEN)
    {
        return Err(invalid_input(
            member,
            &format!(
                "{label} entries must contain from 1 to {MAX_NETWORK_ID_LEN} characters."
            ),
        ));
    }
    Ok(())
}

/// Refuse a `snapshotName` outside [`SNAPSHOT_NAME_LEN`].
pub fn validate_snapshot_name(member: &str, value: &str) -> Result<(), ValidationException> {
    let (min, max) = SNAPSHOT_NAME_LEN;
    if (min..=max).contains(&value.chars().count()) {
        return Ok(());
    }
    Err(invalid_input(
        member,
        &format!(
            "{} must contain from {min} to {max} characters.",
            member_label(member)
        ),
    ))
}

/// Refuse a snapshot name outside the FORM this service documents for the member it
/// arrived on, for a member that documents one.
///
/// Source: `CopyClusterSnapshotInput$targetSnapshotName` doc — "Must contain from 1 to
/// 63 letters, numbers, or hyphens. The first character must be a letter. Cannot end
/// with a hyphen or contain two consecutive hyphens." (`CreateClusterSnapshotInput$snapshotName`
/// documents no form, so it is bounded by [`validate_snapshot_name`] alone.)
///
/// The length half of the form is answered by the member-named refusal every length rule
/// of this service states, so an oversized name is not repeated back to the caller; the
/// rest of the form is a refusal about the VALUE, which is what the caller recognises.
pub fn validate_snapshot_name_form(member: &str, value: &str) -> Result<(), ValidationException> {
    validate_snapshot_name(member, value)?;
    if is_well_formed_name(value, SNAPSHOT_NAME_LEN) {
        return Ok(());
    }
    Err(invalid_input(
        value,
        &format!(
            "{} must contain only letters, numbers or hyphens, must begin with a letter, and \
             cannot end with a hyphen or contain two consecutive hyphens.",
            member_label(member)
        ),
    ))
}

/// The wire spelling of a `snapshotType` filter value, or a refusal when the value
/// names no snapshot type this service has.
///
/// The member is modelled as a plain `String` while the type a record carries is the
/// `SnapshotType` enum, and the documentation writes the two values in lowercase
/// prose (`ListClusterSnapshotsInput$snapshotType`: "automated" / "manual") while the
/// enum spells them uppercase — so the filter is matched case-insensitively and
/// normalised onto the enum spelling the record holds. A value outside the documented
/// set is a bad request rather than a silently empty page.
pub fn canonical_snapshot_type(member: &str, value: &str) -> Result<String, ValidationException> {
    SNAPSHOT_TYPE_VALUES
        .iter()
        .find(|known| known.eq_ignore_ascii_case(value))
        .map(|known| (*known).to_string())
        .ok_or_else(|| {
            invalid_input(
                value,
                &format!(
                    "{} must be one of {}.",
                    member_label(member),
                    SNAPSHOT_TYPE_VALUES.join(", ")
                ),
            )
        })
}

/// Refuse a `kmsKeyId` longer than [`MAX_KMS_KEY_ID_LEN`].
pub fn validate_kms_key_id(member: &str, value: &str) -> Result<(), ValidationException> {
    if !value.is_empty() && value.chars().count() <= MAX_KMS_KEY_ID_LEN {
        return Ok(());
    }
    Err(invalid_input(
        member,
        &format!(
            "{} must contain from 1 to {MAX_KMS_KEY_ID_LEN} characters.",
            member_label(member)
        ),
    ))
}

/// The maintenance actions a caller may ask to have applied, in the spelling a pending
/// action carries.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyAction` doc — "Valid actions are:
/// ENGINE_UPDATE ENGINE_UPGRADE SECURITY_UPDATE OS_UPDATE MASTER_USER_PASSWORD_UPDATE".
/// The member is modelled as a plain `String`, so the documented list is the whole value
/// domain this service names.
pub const MAINTENANCE_ACTIONS: &[&str] = &[
    "ENGINE_UPDATE",
    "ENGINE_UPGRADE",
    "SECURITY_UPDATE",
    "OS_UPDATE",
    "MASTER_USER_PASSWORD_UPDATE",
];

/// Refuse an `applyAction` outside the documented action set
/// ([`MAINTENANCE_ACTIONS`]), whatever any resource has pending.
///
/// The documentation lists the actions in one spelling and the member carries no
/// `@pattern`, so the value domain is that list exactly: a request naming anything else
/// asks for an action this service has no notion of, which is a bad request rather than
/// a resource with nothing pending.
pub fn validate_apply_action(member: &str, value: &str) -> Result<(), ValidationException> {
    if MAINTENANCE_ACTIONS.contains(&value) {
        return Ok(());
    }
    Err(invalid_input(
        value,
        &format!(
            "{} must be one of {}.",
            member_label(member),
            MAINTENANCE_ACTIONS.join(", ")
        ),
    ))
}

/// Refuse an `applyOn` outside the documented `yyyy/MM/dd HH:mm-yyyy/MM/dd HH:mm` form.
///
/// Source: `ApplyPendingMaintenanceActionInput$applyOn` doc — "A specific date to apply
/// the pending maintenance action. Required if opt-in-type is APPLY_ON. Format:
/// yyyy/MM/dd HH:mm-yyyy/MM/dd HH:mm". The form names two calendar instants, so each
/// half is held to both the documented field widths and the calendar: a month, a day of
/// that month and a wall-clock time that exist.
pub fn validate_apply_on(member: &str, value: &str) -> Result<(), ValidationException> {
    let well_formed = value
        .split_once('-')
        .is_some_and(|(start, end)| is_apply_on_instant(start) && is_apply_on_instant(end));
    if well_formed {
        Ok(())
    } else {
        Err(invalid_input(
            value,
            &format!(
                "{} must be of the form yyyy/MM/dd HH:mm-yyyy/MM/dd HH:mm.",
                member_label(member)
            ),
        ))
    }
}

/// `yyyy/MM/dd HH:mm` — a calendar date followed by a wall-clock time, separated by one
/// space.
fn is_apply_on_instant(value: &str) -> bool {
    value
        .split_once(' ')
        .is_some_and(|(date, time)| is_calendar_date(date) && is_time_of_day(time))
}

/// `yyyy/MM/dd` — four digits of year, two of month and two of day naming a date that
/// exists, which is what the calendar (leap years included) decides.
fn is_calendar_date(value: &str) -> bool {
    let mut fields = value.split('/');
    let (Some(year), Some(month), Some(day), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    if !(is_digits(year, 4) && is_digits(month, 2) && is_digits(day, 2)) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) = (
        year.parse::<i32>(),
        month.parse::<u32>(),
        day.parse::<u32>(),
    ) else {
        return false;
    };
    ::chrono::NaiveDate::from_ymd_opt(year, month, day).is_some()
}

/// Exactly `len` ASCII digits and nothing else, so a field documented with a fixed width
/// is held to it and no sign or separator sneaks through a numeric parse.
fn is_digits(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Refuse a `preferredMaintenanceWindow` outside the documented
/// `ddd:hh24:mi-ddd:hh24:mi` form or covering less than
/// [`MAINTENANCE_WINDOW_MIN_MINUTES`], and answer the form the service STORES: the
/// day-of-week abbreviation is matched without regard to case and normalised to the
/// one capitalisation the service reports it in.
///
/// Source: `CreateClusterInput$preferredMaintenanceWindow` doc — "Format:
/// ddd:hh24:mi-ddd:hh24:mi … Valid days: Mon, Tue, Wed, Thu, Fri, Sat, Sun …
/// Constraints: Minimum 30-minute window." The doc names the days in one
/// capitalisation but the member carries no `@pattern`, so the day is a
/// case-insensitive abbreviation on the way in and is echoed in the documented
/// spelling on the way out; the span between the two ends is held to the documented
/// minimum, which is the same rule [`default_maintenance_window`] derives a window
/// under.
pub fn validate_maintenance_window(
    member: &str,
    value: &str,
) -> Result<String, ValidationException> {
    let Some(window) = parsed_maintenance_window(value) else {
        return Err(invalid_input(
            value,
            &format!(
                "{} must be of the form ddd:hh24:mi-ddd:hh24:mi, with ddd one of {days}.",
                member_label(member),
                days = MAINTENANCE_DAYS.join(", ")
            ),
        ));
    };
    if window.span_minutes < MAINTENANCE_WINDOW_MIN_MINUTES {
        return Err(invalid_input(
            value,
            &format!(
                "{} must be a minimum {MAINTENANCE_WINDOW_MIN_MINUTES}-minute window.",
                member_label(member)
            ),
        ));
    }
    Ok(window.normalized)
}

/// Refuse a `preferredBackupWindow` outside the documented `hh24:mi-hh24:mi` form.
///
/// Source: `CreateClusterInput$preferredBackupWindow` doc — it is "The daily time
/// range during which automated backups are created", so it names a time of day and
/// no day of the week.
pub fn validate_backup_window(member: &str, value: &str) -> Result<(), ValidationException> {
    let well_formed = value
        .split_once('-')
        .is_some_and(|(start, end)| is_time_of_day(start) && is_time_of_day(end));
    if well_formed {
        Ok(())
    } else {
        Err(invalid_input(
            value,
            &format!(
                "{} must be of the form hh24:mi-hh24:mi.",
                member_label(member)
            ),
        ))
    }
}

/// One well-formed `ddd:hh24:mi-ddd:hh24:mi` window: the form the service stores it
/// in, and how long it lasts.
struct MaintenanceWindow {
    /// The window with each day abbreviation in the spelling [`MAINTENANCE_DAYS`]
    /// holds, which is the form the service echoes.
    normalized: String,
    /// The minutes from its start to its end, measured forward on the weekly cycle,
    /// so an end at or before the start lasts into the following week; two equal ends
    /// name no span at all.
    span_minutes: u32,
}

/// The window `value` names, or `None` when it is not of the documented form.
fn parsed_maintenance_window(value: &str) -> Option<MaintenanceWindow> {
    let (start, end) = value.split_once('-')?;
    let (start_text, start_minute) = parsed_day_time(start)?;
    let (end_text, end_minute) = parsed_day_time(end)?;
    Some(MaintenanceWindow {
        normalized: format!("{start_text}-{end_text}"),
        span_minutes: (end_minute + MINUTES_PER_WEEK - start_minute) % MINUTES_PER_WEEK,
    })
}

/// `ddd:hh24:mi` — a valid day name, whatever case it was written in, followed by a
/// wall-clock time; answered with the day in its documented spelling and with the
/// instant it names as minutes from the start of the week.
fn parsed_day_time(value: &str) -> Option<(String, u32)> {
    let (day, time) = value.split_once(':')?;
    let day_index = MAINTENANCE_DAYS
        .iter()
        .position(|known| known.eq_ignore_ascii_case(day))?;
    let (hour, minute) = parsed_time_of_day(time)?;
    Some((
        format!("{}:{time}", MAINTENANCE_DAYS[day_index]),
        day_index as u32 * 24 * 60 + hour * 60 + minute,
    ))
}

/// `hh24:mi` — two digits of hour below 24 and two of minute below 60.
fn is_time_of_day(value: &str) -> bool {
    parsed_time_of_day(value).is_some()
}

/// The hour and minute a `hh24:mi` time of day names, or `None` when it is not one.
fn parsed_time_of_day(value: &str) -> Option<(u32, u32)> {
    let (hour, minute) = value.split_once(':')?;
    if !(is_digits(hour, 2) && is_digits(minute, 2)) {
        return None;
    }
    let hour = hour.parse::<u32>().ok().filter(|hour| *hour < 24)?;
    let minute = minute.parse::<u32>().ok().filter(|minute| *minute < 60)?;
    Some((hour, minute))
}

/// The `preferredMaintenanceWindow` a cluster created without one reports.
///
/// AWS picks "a 30-minute window selected at random from an 8-hour block of time for
/// each Amazon Web Services Region, occurring on a random day of the week"
/// (`CreateClusterInput$preferredMaintenanceWindow`). The emulator derives it from
/// the cluster's own name instead, so it is stable across reads of one cluster and
/// still differs between clusters; the shape is the documented
/// `ddd:hh24:mi-ddd:hh24:mi` and the span is the documented 30-minute minimum.
pub fn default_maintenance_window(cluster_name: &str) -> String {
    let digest = name_digest(cluster_name);
    let day_index = (digest % MAINTENANCE_DAYS.len() as u64) as usize;
    let start_hour = ((digest / 7) % 24) as u32;
    let start_minute = if (digest / 168).is_multiple_of(2) { 0 } else { 30 };
    let (end_hour, end_minute) = if start_minute == 0 {
        (start_hour, 30)
    } else {
        ((start_hour + 1) % 24, 0)
    };
    // Rolling past midnight rolls the day with it, so the window stays 30 minutes.
    let end_day_index = if end_hour < start_hour {
        (day_index + 1) % MAINTENANCE_DAYS.len()
    } else {
        day_index
    };
    format!(
        "{}:{start_hour:02}:{start_minute:02}-{}:{end_hour:02}:{end_minute:02}",
        MAINTENANCE_DAYS[day_index], MAINTENANCE_DAYS[end_day_index]
    )
}

/// A deterministic digest of a resource name, used only to spread a derived default
/// (the maintenance window) across names.
///
/// `DefaultHasher::new()` starts from fixed keys, so one name always yields one
/// window; the value is stored on the record when the cluster is created, so nothing
/// depends on the digest being the same in a different build of the emulator.
fn name_digest(name: &str) -> u64 {
    use ::std::hash::{DefaultHasher, Hash, Hasher};

    let mut hasher = DefaultHasher::new();
    name.hash(&mut hasher);
    hasher.finish()
}

/// The shard list a cluster of `shard_count` shards has.
///
/// `existing` is kept as far as it goes, so resizing a cluster neither renames the
/// shards it keeps nor loses their creation times; shards beyond the new count are
/// dropped and new ones are minted at `created_at`. Shard STATUS is owned by
/// [`ClusterRecord::begin_transition`], which the caller runs after resizing, so a
/// new shard starts at the same status as the cluster it belongs to.
///
/// The count is clamped to the published ceiling here as well as refused at the
/// boundary by [`validate_shard_count`], so what one request can make this function
/// allocate is bounded by that ceiling rather than by the caller remembering to check
/// ("Maximum is 32", [`SHARD_COUNT_MAX`]).
pub fn shards_for(
    shard_count: i32,
    created_at: &str,
    existing: &[ShardRecord],
) -> Vec<ShardRecord> {
    let wanted = shard_count.clamp(0, SHARD_COUNT_MAX) as usize;
    let mut shards: Vec<ShardRecord> = existing.iter().take(wanted).cloned().collect();
    shards.reserve(wanted - shards.len());
    while shards.len() < wanted {
        shards.push(ShardRecord {
            shard_id: new_resource_id(),
            create_time: created_at.to_string(),
            status: STATUS_CREATING.to_string(),
        });
    }
    shards
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsDocdbelasticChimeradblionfishservicelambdaState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsDocdbelasticChimeradblionfishservicelambdaState>)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cluster record stored in `status` and nothing else of interest: the two lifecycle
    /// status gates read the stored status, the cluster's name and its ARN, so only those
    /// carry a value a refusal could state back.
    fn cluster_in(status: &str) -> ClusterRecord {
        ClusterRecord {
            cluster_name: "gatedcluster".to_string(),
            cluster_arn: "arn:aws:docdb-elastic:us-east-2:000000000000:cluster/gated".to_string(),
            status: status.to_string(),
            cluster_endpoint: String::new(),
            create_time: String::new(),
            admin_user_name: String::new(),
            admin_user_password: String::new(),
            auth_type: String::new(),
            shard_capacity: 2,
            shard_count: 1,
            shard_instance_count: None,
            vpc_security_group_ids: Vec::new(),
            subnet_ids: Vec::new(),
            preferred_maintenance_window: String::new(),
            preferred_backup_window: None,
            backup_retention_period: None,
            kms_key_id: String::new(),
            key_grants: Vec::new(),
            shards: Vec::new(),
            tags: BTreeMap::new(),
            pending_maintenance_actions: Vec::new(),
            change_in_flight_until: None,
        }
    }

    /// RULE: which refusal a status gate on a stored cluster answers is the one that
    /// operation is recorded giving — the statuses it is served from, and the refusal it
    /// gets outside them — and never what its model declares, which bounds the refusals an
    /// operation may answer without choosing one. Over the whole modelled `Status` catalog
    /// the conflict gate [`ensure_modifiable`] admits the available status alone and
    /// answers `ConflictException` (HTTP 409) everywhere else, while the delete gate
    /// [`ensure_deletable`] is SERVED from the statuses the conflict gate refuses and
    /// answers `ValidationException` (HTTP 400) from the two stopped ones — so a delete,
    /// whose model declares `ConflictException` exactly as a modification's does, shares
    /// with it neither the statuses nor the refusal.
    #[test]
    fn each_cluster_status_gate_answers_the_refusal_its_operation_is_recorded_giving() {
        // Every status a cluster of this service can be stored in (source:
        // `ops::types::STATUS_VALUES`), so the two gates are compared on the transient
        // lifecycle statuses, both settled ones and the configuration failures alike.
        let catalog = crate::ops::types::STATUS_VALUES;
        // The statuses a delete is refused from, spelled out here rather than read off
        // [`UNDELETABLE_STATUSES`], so this test keeps an oracle of its own for the list the
        // gate consults: a cluster that has been stopped, and one on its way to stopped.
        let refused_delete: [&str; 2] = ["STOPPING", "STOPPED"];
        // The statuses a delete is served from while a modification of the same cluster is
        // refused: what makes the two gates two gates rather than one.
        let mut delete_only: Vec<&str> = Vec::new();
        for status in catalog.iter().copied() {
            let record = cluster_in(status);
            let modify = ensure_modifiable(&record);
            let delete = ensure_deletable(&record);
            assert_eq!(
                modify.is_ok(),
                status == STATUS_ACTIVE,
                "case {status:?}: a modification is served from {STATUS_ACTIVE} alone, got \
                 {modify:?}"
            );
            assert_eq!(
                delete.is_ok(),
                !refused_delete.contains(&status),
                "case {status:?}: a delete is served from every status but \
                 {refused_delete:?}, got {delete:?}"
            );
            if let Err(refusal) = &modify {
                assert_eq!(
                    refusal.message, CLUSTER_IN_USE,
                    "case {status:?}: the conflict gate states {CLUSTER_IN_USE:?}, got {:?}",
                    refusal.message
                );
                assert_eq!(
                    (refusal.resource_id.as_str(), refusal.resource_type.as_str()),
                    (
                        record.cluster_arn.as_str(),
                        ResourceKind::Cluster.type_name()
                    ),
                    "case {status:?}: the conflict names the cluster and its class, got \
                     {refusal:?}"
                );
            }
            if let Err(refusal) = &delete {
                // The refused delete states the status it was refused from, and states it in
                // its own sentence rather than the access conflict's.
                let expected =
                    format!("Can't delete the cluster because it is in {status} state.");
                assert_eq!(
                    refusal.message, expected,
                    "case {status:?}: expected {expected:?}, got {:?}",
                    refusal.message
                );
            }
            if delete.is_ok() && modify.is_err() {
                delete_only.push(status);
            }
        }
        // A cluster the service is still building, changing or tearing down takes a delete
        // and refuses a modification, so the delete cannot be held to the conflict gate:
        // doing so would refuse the very calls this service serves.
        for status in [STATUS_CREATING, STATUS_UPDATING, STATUS_DELETING, STATUS_STARTING] {
            assert!(
                delete_only.contains(&status),
                "case {status:?}: a delete is served where a modification is refused, got \
                 {delete_only:?}"
            );
        }
    }

    /// RULE: a stop is served only from the available status and a start only from the
    /// stopped one, so the two cluster lifecycle gates admit disjoint statuses and no
    /// status admits both — [`ensure_available`] accepts [`STATUS_ACTIVE`] alone and
    /// [`ensure_startable`] accepts [`STATUS_STOPPED`] alone, each refusing every other
    /// status with the `ValidationException` its operation models.
    #[test]
    fn the_stop_and_start_gates_admit_disjoint_statuses() {
        // Every status a cluster of this service can be stored in: the whole modelled
        // `Status` catalog (source: `ops::types::STATUS_VALUES`), which carries the
        // transient lifecycle statuses, both settled ones and the configuration failures.
        let catalog = crate::ops::types::STATUS_VALUES;
        assert!(
            catalog.contains(&STATUS_ACTIVE) && catalog.contains(&STATUS_STOPPED),
            "the catalog must carry both settled statuses, got {catalog:?}"
        );

        let mut stoppable: Vec<&str> = Vec::new();
        let mut startable: Vec<&str> = Vec::new();
        for status in catalog.iter().copied() {
            let record = cluster_in(status);
            let stop = ensure_available(&record, "stopped");
            let start = ensure_startable(&record);
            assert_eq!(
                stop.is_ok(),
                status == STATUS_ACTIVE,
                "case {status:?}: a stop is served from {STATUS_ACTIVE} alone, got {stop:?}"
            );
            assert_eq!(
                start.is_ok(),
                status == STATUS_STOPPED,
                "case {status:?}: a start is served from {STATUS_STOPPED} alone, got {start:?}"
            );
            assert!(
                !(stop.is_ok() && start.is_ok()),
                "case {status:?}: no status serves both a stop and a start, got {stop:?} and \
                 {start:?}"
            );
            if stop.is_ok() {
                stoppable.push(status);
            }
            if start.is_ok() {
                startable.push(status);
            }
        }
        assert_eq!(
            (stoppable.as_slice(), startable.as_slice()),
            ([STATUS_ACTIVE].as_slice(), [STATUS_STOPPED].as_slice()),
            "the gates partition the catalog: expected the stop to admit {STATUS_ACTIVE:?} and \
             the start {STATUS_STOPPED:?}, got {stoppable:?} and {startable:?}"
        );
    }

    /// RULE: the stop's refusal states the status the cluster must be in to take the
    /// action asked of it, the action and the cluster the caller addressed, while the
    /// start's refusal is fixed text that interpolates none of them.
    #[test]
    fn each_lifecycle_gate_states_its_own_refusal() {
        // The rows differ in the status the cluster is refused from and in the action word
        // the stop's gate is asked with, so the sentence is read as a template rather than
        // as one recorded string.
        let rows: &[(&str, &str)] = &[
            (STATUS_CREATING, "stopped"),
            (STATUS_UPDATING, "stopped"),
            (STATUS_STOPPING, "stopped"),
            (STATUS_STOPPED, "stopped"),
            (STATUS_STARTING, "restarted"),
            ("INACCESSIBLE_SECRET_ARN", "stopped"),
        ];
        for (status, action) in rows.iter().copied() {
            let record = cluster_in(status);
            let refusal = ensure_available(&record, action)
                .expect_err("a cluster that is not available refuses the action");
            let expected = format!(
                "Invalid Input - '{}'. The elastic cluster must be in {STATUS_ACTIVE} status to \
                 be {action}, but {} is in {status} status.",
                record.cluster_arn, record.cluster_name
            );
            assert_eq!(
                refusal.message, expected,
                "case {status:?}/{action:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
        }

        // Every status that is not the stopped one refuses a start with one sentence that
        // names neither the cluster nor the status it is in.
        let mut sentences: Vec<String> = Vec::new();
        for status in crate::ops::types::STATUS_VALUES
            .iter()
            .copied()
            .filter(|status| *status != STATUS_STOPPED)
        {
            let record = cluster_in(status);
            let refusal = ensure_startable(&record)
                .expect_err("a cluster that is not stopped refuses a start");
            for part in [
                status,
                record.cluster_name.as_str(),
                record.cluster_arn.as_str(),
            ] {
                assert!(
                    !refusal.message.contains(part),
                    "case {status:?}: the start refusal interpolates nothing, but {:?} carries \
                     {part:?}",
                    refusal.message
                );
            }
            sentences.push(refusal.message);
        }
        sentences.sort();
        sentences.dedup();
        assert_eq!(
            sentences.len(),
            1,
            "every status that is not {STATUS_STOPPED} is refused with the same sentence, got \
             {sentences:?}"
        );
    }

    /// RULE: the bytes of captured cluster data this store holds are bounded by
    /// [`MAX_SNAPSHOT_DATA_BYTES`], so a snapshot is admitted while what it would add fits
    /// beside what is already held and refused once it would not — judged at the published
    /// bound itself and one byte past it.
    #[test]
    fn a_snapshots_captured_data_is_admitted_up_to_the_published_bound() {
        let bound = MAX_SNAPSHOT_DATA_BYTES;
        // (case, bytes already held, bytes this snapshot would add, admitted)
        let rows: Vec<(&str, usize, usize, bool)> = vec![
            ("an empty store and an empty cluster", 0, 0, true),
            ("an empty store and one whole volume", 0, bound / 4, true),
            ("the store filled exactly to the bound", 0, bound, true),
            ("one byte past the bound", 0, bound + 1, false),
            ("held data leaving room for exactly this one", bound / 2, bound / 2, true),
            ("held data leaving one byte too little", bound / 2, bound / 2 + 1, false),
            ("a store already at the bound, taking nothing", bound, 0, true),
            ("a store already at the bound, taking one byte", bound, 1, false),
            ("an addition that would overflow the count", bound, usize::MAX, false),
        ];
        for (case, held, adding, admitted) in rows {
            let outcome = ensure_snapshot_data_capacity(held, adding);
            assert_eq!(
                outcome.is_ok(),
                admitted,
                "case {case}: expected admitted={admitted} for {held} held and {adding} added, \
                 got {outcome:?}"
            );
            if let Err(refusal) = outcome {
                assert!(
                    refusal.message.contains(&MAX_SNAPSHOT_DATA_BYTES.to_string()),
                    "case {case}: the refusal states the bound it enforces, got {:?}",
                    refusal.message
                );
            }
        }
    }

    /// RULE: the data two snapshots hold jointly — a copy and the snapshot it was copied
    /// from, which share one immutable capture — is counted once, because that is what it
    /// occupies, while a capture of its own is counted beside it.
    #[test]
    fn jointly_held_snapshot_data_is_counted_once() {
        /// A capture holding `documents` in one collection, as a snapshot of a cluster that
        /// held them carries.
        fn capture(documents: Vec<::bson::Document>) -> cluster_data_plane::SnapshotData {
            let mut volume = cluster_data_plane::Volume::default();
            volume
                .insert("shop", "orders", documents, true)
                .expect("the documents are inside the volume's own bounds");
            ::std::sync::Arc::new(cluster_data_plane::CapturedData {
                documents: volume,
                shard_keys: cluster_data_plane::sharding::ShardKeys::default(),
            })
        }
        let shared = capture(vec![
            ::bson::doc! { "tenant": "acme", "total": 1_i32 },
            ::bson::doc! { "tenant": "globex", "total": 2_i32 },
        ]);
        let own = capture(vec![::bson::doc! { "tenant": "initech", "total": 3_i32 }]);
        let shared_bytes = shared.documents.bytes();
        let own_bytes = own.documents.bytes();
        assert!(
            shared_bytes > 0 && own_bytes > 0,
            "the captures hold documents, got {shared_bytes} and {own_bytes} bytes"
        );

        let mut store = ComAmazonawsDocdbelasticChimeradblionfishservicelambdaState::default();
        for (name, data) in [
            ("taken", ::std::sync::Arc::clone(&shared)),
            ("copied", ::std::sync::Arc::clone(&shared)),
            ("another", ::std::sync::Arc::clone(&own)),
        ] {
            store.snapshots.insert(name.to_string(), snapshot_holding(name, data));
        }
        assert_eq!(
            store.snapshot_data_bytes(),
            shared_bytes + own_bytes,
            "two snapshots sharing one capture hold it once, beside the capture of the third: \
             expected {} bytes over the {} records held",
            shared_bytes + own_bytes,
            store.snapshots.len()
        );
    }

    /// A re-spelling of a cursor's hex: how the case names it, and how it rewrites it.
    type Respelling = (&'static str, fn(&str) -> String);

    /// RULE: a cursor names a position in a listing's walk only in the exact spelling the
    /// mint produces, so any other spelling of the same bytes is a token this service never
    /// issued and is refused as an invalid request value.
    #[test]
    fn a_cursor_is_honoured_only_in_the_spelling_its_mint_produces() {
        /// The same token with the hex digit at `index` upper-cased.
        fn upper_at(token: &str, index: usize) -> String {
            let mut digits: Vec<char> = token.chars().collect();
            digits[index] = digits[index].to_ascii_uppercase();
            digits.into_iter().collect()
        }

        /// The position of the first hex letter of `token`, counting from the end when
        /// `from_end`.
        fn letter_position(token: &str, from_end: bool) -> usize {
            let mut letters = token
                .char_indices()
                .filter(|(_, digit)| digit.is_ascii_alphabetic())
                .map(|(index, _)| index);
            if from_end {
                letters.next_back()
            } else {
                letters.next()
            }
            .expect("a tagged cursor's hex carries letters")
        }

        // Every listing of this service reads its cursor under its own tag, so the rule is
        // asserted on each one of them.
        let tags = [
            ("ListClusters", CLUSTERS_PAGE_TOKEN_TAG),
            ("ListClusterSnapshots", CLUSTER_SNAPSHOTS_PAGE_TOKEN_TAG),
            (
                "ListPendingMaintenanceActions",
                PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
            ),
        ];
        // Keys spanning what a cursor carries: a resource ARN, a bare name, a key whose
        // bytes are not ASCII, and the empty key.
        let keys = [
            "arn:aws:docdb-elastic:eu-west-2:000000000000:cluster/abc123",
            "plain-name",
            "ключ",
            "",
        ];
        // One row per re-spelling of an issued cursor's bytes that hex decoding would
        // otherwise read: the mint emits lowercase hex only, so none of these is a token
        // this service ever handed out.
        let respellings: [Respelling; 3] = [
            ("every hex digit upper-cased", |token| {
                token.to_ascii_uppercase()
            }),
            ("the first hex letter upper-cased", |token| {
                upper_at(token, letter_position(token, false))
            }),
            ("the last hex letter upper-cased", |token| {
                upper_at(token, letter_position(token, true))
            }),
        ];

        for (listing, tag) in tags {
            // One store's key: a cursor is a position in a walk this store is answering.
            let token_key = PageTokenKey::new();
            for key in keys {
                let issued = encode_page_token(&token_key, tag, key);
                assert_eq!(
                    decode_page_token(&token_key, tag, &issued).as_deref(),
                    Some(key),
                    "case {listing} / {key:?} as issued: the cursor its own listing issued names \
                     that key, got {:?}",
                    decode_page_token(&token_key, tag, &issued)
                );
                match page_start_bound(&token_key, tag, Some(&issued)) {
                    Ok(std::ops::Bound::Included(start)) => assert_eq!(
                        start, key,
                        "case {listing} / {key:?} as issued: the page starts at that key"
                    ),
                    other => panic!(
                        "case {listing} / {key:?} as issued: expected the page to start at \
                         {key:?}, inclusive, got {other:?}"
                    ),
                }

                for (form, respell) in respellings {
                    let forged = respell(&issued);
                    assert_ne!(
                        forged, issued,
                        "case {listing} / {key:?} / {form}: the re-spelling must differ from the \
                         issued cursor"
                    );
                    assert_eq!(
                        decode_page_token(&token_key, tag, &forged),
                        None,
                        "case {listing} / {key:?} / {form}: a re-spelled cursor names no position, \
                         got {:?}",
                        decode_page_token(&token_key, tag, &forged)
                    );
                    // Spelled out here rather than taken from the refusal builder, so this
                    // test keeps its own oracle for the sentence a caller reads.
                    let expected = format!(
                        "Invalid Input - '{forged}'. NextToken must be a pagination token this \
                         service issued."
                    );
                    match page_start_bound(&token_key, tag, Some(&forged)) {
                        Err(refusal) => assert_eq!(
                            refusal.message, expected,
                            "case {listing} / {key:?} / {form}: expected the refusal \
                             {expected:?}, got {:?}",
                            refusal.message
                        ),
                        Ok(bound) => panic!(
                            "case {listing} / {key:?} / {form}: expected the refusal \
                             {expected:?}, got the start bound {bound:?}"
                        ),
                    }
                }
            }
        }
    }

    /// How a caller WRITES a token for itself: the authenticator bytes it put in front,
    /// the tag it stamped and the key it chose — the layout [`encode_page_token`] spells a
    /// cursor out of, hex-encoded the same way.
    fn written_token(authenticator: &[u8], tag: &str, key: &str) -> String {
        let mut bytes = authenticator.to_vec();
        bytes.extend_from_slice(format!("{tag}{key}").as_bytes());
        ::hex::encode(bytes)
    }

    /// The authenticator the cursor `token` carries, read back off the token itself.
    fn authenticator_of(token: &str) -> Vec<u8> {
        let bytes = ::hex::decode(token).expect("a cursor this mint issued is hex");
        bytes
            .get(..AUTHENTICATOR_BYTES)
            .expect("a cursor this mint issued opens with its authenticator")
            .to_vec()
    }

    /// RULE: a cursor names a position in a listing's walk only when the store answering
    /// the read issued it for that listing at that key, so a value a caller WROTE —
    /// whatever tag it stamped on it and whatever key it chose — names no position and is
    /// refused as an invalid request value.
    #[test]
    fn a_cursor_is_honoured_only_when_this_mint_issued_it_for_that_key() {
        // Every listing of this service reads its cursor under its own tag, and the tag is a
        // public constant of this crate, so the rule is asserted on each one of them.
        let tags = [
            ("ListClusters", CLUSTERS_PAGE_TOKEN_TAG),
            ("ListClusterSnapshots", CLUSTER_SNAPSHOTS_PAGE_TOKEN_TAG),
            (
                "ListPendingMaintenanceActions",
                PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
            ),
        ];
        // Keys spanning what a caller can name: a resource ARN of the shape this service's
        // records are keyed by, a bare name, a key sorting past every stored key, a key whose
        // bytes are not ASCII, and the empty key.
        let keys = [
            "arn:aws:docdb-elastic:eu-west-2:000000000000:cluster/abc123",
            "plain-name",
            "zzzz",
            "ключ",
            "",
        ];

        // The store answering these reads, and another store of the same service — a second
        // emulator process, or this one restarted — whose cursors name no position here.
        let token_key = PageTokenKey::new();
        let another_store = PageTokenKey::new();

        for (listing, tag) in tags {
            // A cursor this store really issued, at a key of this listing's own keyspace:
            // the material a caller holding one page's token has to work from.
            let issued = encode_page_token(
                &token_key,
                tag,
                "arn:aws:docdb-elastic:eu-west-2:000000000000:cluster/issued",
            );
            let borrowed = authenticator_of(&issued);
            // A SIBLING listing of this same store, whose cursors are authenticated under
            // the same secret and so are the nearest thing to this listing's own.
            let sibling = tags
                .iter()
                .map(|(_, other)| *other)
                .find(|other| *other != tag)
                .expect("this service bounds more than one listing");

            for key in keys {
                // One row per way a token can carry this listing's tag and key without this
                // listing having issued it.
                let written: Vec<(&str, String)> = vec![
                    (
                        "the listing's own tag with no authenticator in front of it",
                        ::hex::encode(format!("{tag}{key}").as_bytes()),
                    ),
                    (
                        "the listing's own tag behind an authenticator of zeros",
                        written_token(&[0_u8; AUTHENTICATOR_BYTES], tag, key),
                    ),
                    (
                        "an issued cursor's authenticator spliced onto a key of the caller's own",
                        written_token(&borrowed, tag, key),
                    ),
                    (
                        "the cursor another store of this service minted for that key",
                        ::hex::encode(another_store.mint(&format!("{tag}{key}"))),
                    ),
                    (
                        "the cursor this listing's sibling issued at that key",
                        encode_page_token(&token_key, sibling, key),
                    ),
                ];

                for (form, token) in written {
                    assert_eq!(
                        decode_page_token(&token_key, tag, &token),
                        None,
                        "case {listing} / {key:?} / {form}: a token this listing did not issue \
                         names no position, got {:?}",
                        decode_page_token(&token_key, tag, &token)
                    );
                    // Spelled out here rather than taken from the refusal builder, so this
                    // test keeps its own oracle for the sentence a caller reads.
                    let expected = format!(
                        "Invalid Input - '{token}'. NextToken must be a pagination token this \
                         service issued."
                    );
                    match page_start_bound(&token_key, tag, Some(&token)) {
                        Err(refusal) => assert_eq!(
                            refusal.message, expected,
                            "case {listing} / {key:?} / {form}: expected the refusal \
                             {expected:?}, got {:?}",
                            refusal.message
                        ),
                        Ok(bound) => panic!(
                            "case {listing} / {key:?} / {form}: expected the refusal \
                             {expected:?}, got the start bound {bound:?}"
                        ),
                    }
                }

                // The cursor this store issues for that very key IS honoured, so the rule is
                // about who issued the token and not about this listing refusing every key.
                let issued_here = encode_page_token(&token_key, tag, key);
                match page_start_bound(&token_key, tag, Some(&issued_here)) {
                    Ok(std::ops::Bound::Included(start)) => assert_eq!(
                        start, key,
                        "case {listing} / {key:?} as issued: the page starts at that key"
                    ),
                    other => panic!(
                        "case {listing} / {key:?} as issued: expected the page to start at \
                         {key:?}, inclusive, got {other:?}"
                    ),
                }
            }
        }
    }

    /// A snapshot record carrying `data` and nothing else of interest.
    fn snapshot_holding(name: &str, data: cluster_data_plane::SnapshotData) -> SnapshotRecord {
        SnapshotRecord {
            snapshot_name: name.to_string(),
            snapshot_arn: name.to_string(),
            cluster_arn: String::new(),
            snapshot_creation_time: String::new(),
            cluster_creation_time: String::new(),
            status: STATUS_ACTIVE.to_string(),
            snapshot_type: SNAPSHOT_TYPE_MANUAL.to_string(),
            admin_user_name: String::new(),
            kms_key_id: String::new(),
            subnet_ids: Vec::new(),
            vpc_security_group_ids: Vec::new(),
            tags: BTreeMap::new(),
            source_config: SourceClusterConfig {
                admin_user_password: String::new(),
                auth_type: String::new(),
                shard_capacity: 2,
                shard_count: 1,
                shard_instance_count: None,
                preferred_maintenance_window: String::new(),
                preferred_backup_window: None,
                backup_retention_period: None,
            },
            data,
            change_in_flight_until: None,
        }
    }

    /// A capture holding nothing: the documents a snapshot carries are not what every case
    /// here is about.
    fn empty_capture() -> cluster_data_plane::SnapshotData {
        ::std::sync::Arc::new(cluster_data_plane::CapturedData {
            documents: cluster_data_plane::Volume::default(),
            shard_keys: cluster_data_plane::sharding::ShardKeys::default(),
        })
    }

    /// How far ahead a change this test calls "still in flight" runs: wide enough that it
    /// is still in flight however slowly the host runs the case, and never waited for —
    /// the instant is read off the record, never slept until.
    const WELL_BEYOND_THIS_TEST: Duration = Duration::from_secs(3600);

    /// RULE: taking the addressed snapshot OUT of this store is a call that REACHES that
    /// record, so it materialises the status transition the clock already owes the record
    /// before anything is decided from it — and it asks the decision a call that ACTS on a
    /// record asks ([`SettlingRecord::settle_unless_in_flight`]): a change that has fallen
    /// due is completed, a change still in flight is not brought forward.
    #[test]
    fn removing_the_addressed_snapshot_settles_the_record_it_resolves() {
        // The ARN the cases address, and the name it holds: the reader is addressed by ARN
        // alone, so one ARN serves every row.
        let arn = "arn:aws:docdb-elastic:eu-west-1:000000000000:cluster-snapshot/abc123";

        // The rows span what a record can be carrying when a delete reaches it: no change
        // at all, the transition a mint started and the clock has owed since that call
        // answered — `CREATING` for a snapshot taken of a cluster, `COPYING` for one copied
        // from another snapshot — and a change still in flight for a call that acts, in
        // each of those transient statuses.
        let in_flight = Instant::now() + WELL_BEYOND_THIS_TEST;
        // (case, the status carried, until when the change is in flight, the status the
        // resolved record must carry, whether it must still carry a change)
        let rows: Vec<(&str, &str, Option<Instant>, &str, bool)> = vec![
            (
                "a snapshot carrying no change at all",
                STATUS_ACTIVE,
                None,
                STATUS_ACTIVE,
                false,
            ),
            (
                "the transition a snapshot taken of a cluster was minted with",
                STATUS_CREATING,
                Some(mint_in_flight_until()),
                STATUS_ACTIVE,
                false,
            ),
            (
                "the transition a copy of a snapshot was minted with",
                STATUS_COPYING,
                Some(mint_in_flight_until()),
                STATUS_ACTIVE,
                false,
            ),
            (
                "a snapshot whose creation is still in flight",
                STATUS_CREATING,
                Some(in_flight),
                STATUS_CREATING,
                true,
            ),
            (
                "a snapshot whose copy is still in flight",
                STATUS_COPYING,
                Some(in_flight),
                STATUS_COPYING,
                true,
            ),
        ];

        for (case, carried, until, expected_status, expected_in_flight) in rows {
            let mut store = ComAmazonawsDocdbelasticChimeradblionfishservicelambdaState::default();
            let mut record = snapshot_holding("abc123", empty_capture());
            record.snapshot_arn = arn.to_string();
            record.status = carried.to_string();
            record.change_in_flight_until = until;
            store.snapshots.insert(arn.to_string(), record);

            let resolved = store
                .remove_snapshot(arn)
                .unwrap_or_else(|refusal| panic!("case {case:?}: this store holds the snapshot under {arn}, got {refusal:?}"));
            assert_eq!(
                resolved.status, expected_status,
                "case {case:?}: expected the resolved record in {expected_status}, got {:?}",
                resolved.status
            );
            assert_eq!(
                resolved.change_in_flight_until.is_some(),
                expected_in_flight,
                "case {case:?}: expected change-in-flight {expected_in_flight} on the resolved \
                 record, got {} with the record in {:?}",
                resolved.change_in_flight_until.is_some(),
                resolved.status
            );
            assert!(
                store.snapshots.is_empty(),
                "case {case:?}: the record is resolved and removed in the one step, but {} is \
                 still held",
                store.snapshots.len()
            );
        }
    }

    /// The administrator password the records of the census test below are stored with:
    /// a value distinctive enough that finding it in any rendering is unambiguous.
    const STORED_PASSWORD: &str = "Zq7-stored-secret-71";

    /// RULE: a value the model marks `@sensitive` is readable from the record that holds it
    /// and from nothing the service renders, so EVERY projection a record carries — not
    /// only the one a full read of it goes through — must be free of it, and so must the
    /// rendering a log or a panic message would get.
    ///
    /// This is the census [`ClusterRecord`]'s own doc states, asserted against the code:
    /// each projection of a record is rendered here, so a projection grown a member that
    /// copies the secret, or a hand-written `Debug` replaced by a derived one, fails this
    /// test rather than quietly contradicting the doc.
    #[test]
    fn no_projection_of_a_record_renders_the_sensitive_administrator_password() {
        let mut cluster = cluster_in(STATUS_ACTIVE);
        cluster.admin_user_password = STORED_PASSWORD.to_string();
        cluster.admin_user_name = "censusadmin".to_string();
        cluster.shards = vec![ShardRecord {
            shard_id: "shard-0".to_string(),
            create_time: "2026-01-01T00:00:00Z".to_string(),
            status: STATUS_ACTIVE.to_string(),
        }];
        cluster.pending_maintenance_actions = vec![PendingMaintenanceActionDetails {
            action: "engineUpdate".to_string(),
            ..PendingMaintenanceActionDetails::default()
        }];
        cluster.tags = BTreeMap::from([("team".to_string(), "db".to_string())]);

        // A snapshot of that cluster, so the copy of the secret a snapshot PERSISTS
        // (`SourceClusterConfig`) is in the renderings below too.
        let mut snapshot = snapshot_holding("censussnapshot", empty_capture());
        snapshot.source_config = cluster.source_config();

        // Every projection of either record, and the `Debug` of the records themselves.
        let rendered: Vec<(&str, String)> = vec![
            ("ClusterRecord::as_cluster", format!("{:?}", cluster.as_cluster())),
            (
                "ClusterRecord::as_cluster_in_list",
                format!("{:?}", cluster.as_cluster_in_list()),
            ),
            (
                "ClusterRecord::as_resource_pending_maintenance_action",
                format!("{:?}", cluster.as_resource_pending_maintenance_action()),
            ),
            (
                "ClusterRecord::source_config",
                format!("{:?}", cluster.source_config()),
            ),
            ("SnapshotRecord::as_snapshot", format!("{:?}", snapshot.as_snapshot())),
            (
                "SnapshotRecord::as_snapshot_in_list",
                format!("{:?}", snapshot.as_snapshot_in_list()),
            ),
            ("Debug of ClusterRecord", format!("{cluster:?}")),
            ("Debug of SnapshotRecord", format!("{snapshot:?}")),
        ];

        for (case, rendering) in &rendered {
            assert!(
                !rendering.contains(STORED_PASSWORD),
                "case {case:?}: the @sensitive administrator password must not be rendered, \
                 got {rendering}"
            );
        }

        // The needle is a real one: the field it is looked for is the one the record
        // stores, so the absences above are absences and not a mistyped comparison.
        assert_eq!(
            cluster.admin_user_password, STORED_PASSWORD,
            "the record under test must hold the password being looked for, got {:?}",
            cluster.admin_user_password
        );
        // And the one copy of it the service does make is the one a restore reads: it is
        // carried on the persisted configuration, which is projected onto no wire shape.
        assert_eq!(
            snapshot.source_config.admin_user_password, STORED_PASSWORD,
            "the snapshot must carry the source cluster's password for a restore to rebuild \
             the cluster with, got {:?}",
            snapshot.source_config.admin_user_password
        );
    }
}
