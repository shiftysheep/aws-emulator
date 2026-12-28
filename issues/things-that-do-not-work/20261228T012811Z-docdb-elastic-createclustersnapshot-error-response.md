Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 30af49abe5ce8f78fe199419fbb2a7e599b7d1f0

# CreateClusterSnapshot deep-copies the whole cluster volume before the snapshot-count cap and the duplicate-name refusal its sibling mint paths raise first

_Filed: 2026-12-28T01:28:11Z_
_Operation: CreateClusterSnapshot | Class: error-response_

> _Note: this issue was identified against the code base at commit `30af49abe5ce8f78fe199419fbb2a7e599b7d1f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate has three paths that MINT a resource, and two of them state and implement one doctrine: decide every refusal that follows from the request and the stored records alone BEFORE acquiring the expensive per-resource artefact the mint needs.

`CreateCluster` names that doctrine explicitly ("These are the EARLY refusals, which spare a socket for a create that is already past the cap or asks for a name in use when it arrives") and `RestoreClusterFromSnapshot` repeats it ("This is the EARLY refusal, which spares a socket for a restore that is already past the cap when it arrives"). Both ask `ensure_cluster_capacity` and the name index before the data-plane socket is opened.

`CreateClusterSnapshot` is the third mint path and inverts that order. Its expensive artefact is not a socket but a DEEP COPY of the source cluster's entire volume — `plane.storage().capture()`, which the crate documents as taking "a copy of the documents it holds at this instant" via `Volume::duplicate()`, and whose size the crate itself considers large enough to need a byte quota of its own (`MAX_SNAPSHOT_DATA_BYTES` is "Sized at four whole cluster volumes, the volume's own ceiling being what bounds ONE capture"). The handler performs that copy at `create_cluster_snapshot.rs:210-214` and only afterwards asks `ensure_snapshot_capacity` (:218) and the duplicate-name `ConflictException` (:227-232).

Two consequences follow from this ordering alone, and both are consequences the two sibling mint paths were deliberately written to avoid:

1. Every `CreateClusterSnapshot` that will be refused 402 `ServiceQuotaExceededException` (snapshot count) or 409 `ConflictException` (name in use) still duplicates the cluster's whole volume and then drops it unused. A caller retrying a snapshot under a name it already took pays a full volume copy per refused attempt.

2. That copy is made while this service's control-plane STORE LOCK is held (the `guard` taken at :164 and not released until :264; the capture borrows from it through `guard.cluster_planes`). Every data-plane command on EVERY cluster of this emulator reads its facts under that same lock on each command (`commands.rs:124` -> `cluster_facts` -> `state.lock()`), as does every other control-plane call. So the lock that stalls the whole service is held across the copy even for a request the store's own refusals will reject.

The fix mirrors the one applied to `CreateCluster`: ask `ensure_snapshot_capacity` and the `snapshot_arn_by_name` conflict before the capture, keeping the data-byte guard where it is (it needs `data.documents.bytes()`). No response and no status changes — the same two refusals, the same sentences, the same order relative to each other.

## Evidence

The doctrine, stated by the sibling mint path — `src/ops/create_cluster.rs:266-275`:
```
        // Everything this create can be decided from the request and the store alone is
        // judged HERE, in one critical section released before the socket below is opened
        // (opening one is asynchronous and this service holds its store across no await):
        // the retry ledger first, then the count the cap bounds, then the cluster-name
        // index. These are the EARLY refusals, which spare a socket for a create that is
        // already past the cap or asks for a name in use when it arrives, and which keep
        // such a request's refusal its own
```

Repeated by the other cluster-mint path — `src/ops/restore_cluster_from_snapshot.rs:241-247`:
```
            // The store lives for the life of the process and is reclaimed only by an
            // explicit delete, so the record count is capped. This is the EARLY refusal,
            // which spares a socket for a restore that is already past the cap when it
            // arrives; the judgement that bounds the store is the one under the guard that
            // inserts, below.
            state::ensure_cluster_capacity(guard.clusters.len())
```

The snapshot-mint path does the opposite — `src/ops/create_cluster_snapshot.rs:209-232`:
```
        // A cluster this emulator opened no socket for has no documents to copy.
        let data = guard
            .cluster_planes
            .get(&input.cluster_arn)
            .map(|plane| plane.storage().capture())
            .unwrap_or_default();

        // The snapshot map is reclaimed only by DeleteClusterSnapshot, so the record
        // count is capped.
        state::ensure_snapshot_capacity(guard.snapshots.len())
            .map_err(CreateClusterSnapshotErrorModeled::ServiceQuotaExceededException)?;
        ...
        // The name is taken when a snapshot holds it in ANY spelling: snapshot names
        // are compared case-insensitively.
        if let Some(existing_arn) = guard.snapshot_arn_by_name(&input.snapshot_name) {
            return Err(CreateClusterSnapshotErrorModeled::ConflictException(
                state::name_conflict(state::ResourceKind::ClusterSnapshot, existing_arn),
            )
            .into());
        }
```

That `capture()` is a full deep copy, not a handle — `src/state/cluster_data_plane.rs:188-208`:
```
    /// What a SNAPSHOT of this cluster carries: a copy of the documents it holds at this
    /// instant and of which of its collections are sharded on which key, taken as one value a
    /// snapshot record holds for as long as it exists.
    ...
    pub fn capture(&self) -> SnapshotData {
        let shard_keys = self.lock_shard_keys();
        let documents = self.lock_documents();
        Arc::new(CapturedData {
            documents: documents.duplicate(),
```

and the crate itself treats one capture as big enough to need a byte quota — `src/state.rs:1138-1146`:
```
/// Emulator resource guard. A snapshot carries a COPY of the documents its cluster held
/// ([`cluster_data_plane::CapturedData`]), so the snapshot count alone no longer bounds what
/// this store holds: ... Sized at four whole cluster volumes, the volume's own ceiling being
/// what bounds ONE capture ...
pub const MAX_SNAPSHOT_DATA_BYTES: usize = 4
    * ::service_com_amazonaws_docdb_amazonrdsv19::state::cluster_data_plane::documents::MAX_VOLUME_BYTES;
```

The lock held across that copy is the one every data-plane command needs — `src/ops/create_cluster_snapshot.rs:164` (`let mut guard = store.lock();`, released only at :264) against `src/state/cluster_data_plane.rs:414-419`:
```
fn cluster_facts(
    state: &::engine::ServiceState<super::ComAmazonawsDocdbelasticChimeradblionfishservicelambdaState>,
    cluster_arn: &str,
    storage: &ClusterStorage,
) -> EndpointFacts {
    let mut store = state.lock();
```
reached on EVERY command — `src/state/cluster_data_plane/commands.rs:124`: `let facts = socket.facts();`.

Test coverage that must stay byte-for-byte unchanged by the reordering: `tests/all/duplicate_name_conflict_wording.rs:344-432` (the 409 sentence, `resourceId`/`resourceType`, and "Nothing was minted by the refusals"), `tests/all/snapshot_carries_the_cluster_data.rs` (the capture itself), `tests/all/snapshot_capture_lock_order.rs` (shard-keys-before-documents inside `capture`), `tests/all/snapshot_mint_transition.rs` and `tests/all/cluster_snapshot_copy.rs`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/create_cluster.rs:266-291: the retry ledger, `ensure_cluster_capacity` and the `cluster_names` duplicate check are asked in an early critical section, and the comment says why — to spare the socket for a request already past the cap or asking for a name in use.
2. Read src/ops/restore_cluster_from_snapshot.rs:241-253: the same two refusals, in the same early position, with the same stated reason.
3. Read src/ops/create_cluster_snapshot.rs:210-214: the cluster's whole volume is duplicated (`plane.storage().capture()`) before any store refusal is asked.
4. Read src/ops/create_cluster_snapshot.rs:218 and :227: `ensure_snapshot_capacity` and the duplicate-name `ConflictException` are asked only after that copy exists.
5. Create a cluster, write documents to it through the endpoint it publishes, then snapshot it as `taken-name`.
6. Issue a second CreateClusterSnapshot for the same cluster with snapshotName `taken-name`: the handler duplicates the entire volume, holding the service store lock across the copy, and then answers 409 ConflictException "A snapshot already exists with given name" and drops the copy unused.
7. Observe that the same request against the two cluster-mint paths (a duplicate-name CreateCluster or RestoreClusterFromSnapshot) is refused before their expensive acquisition, per the comments in step 1 and 2.
