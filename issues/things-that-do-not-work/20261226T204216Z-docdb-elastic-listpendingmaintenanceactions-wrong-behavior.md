Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: d96480be0b6566f79245198a701d1f732e00fae3

# The state module's census of record->wire projections names two of five, and the one it misses off ClusterRecord is the one that copies the @sensitive adminUserPassword

_Filed: 2026-12-26T20:42:16Z_
_Operation: ListPendingMaintenanceActions | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d96480be0b6566f79245198a701d1f732e00fae3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` states two censuses about how a response body is produced, and the crate contradicts both.

The module header (state.rs:7-9) says `ClusterRecord::as_cluster` and `SnapshotRecord::as_snapshot` "project them onto the modelled wire shapes, which is the only place a response body is built from". `ClusterRecord`'s own doc (state.rs:294-296) sharpens that into a security claim: `admin_user_password` "is NEVER projected onto a response: the modelled `Cluster` shape has no such member, and `as_cluster` is the only projection."

Neither census holds. `ClusterRecord` carries FOUR projections, not one: `as_cluster` (state.rs:577), `as_cluster_in_list` (state.rs:609), `as_resource_pending_maintenance_action` (state.rs:623) and `source_config` (state.rs:632). `SnapshotRecord` carries two (`as_snapshot` state.rs:693, `as_snapshot_in_list` state.rs:712). And one response body is built in a handler through none of them: `ListTagsForResource` clones the stored tag map into `ListTagsForResourceOutput` itself (`src/ops/list_tags_for_resource.rs:169-172`).

The projection the `admin_user_password` census misses is precisely the one that moves the secret: `source_config()` copies `admin_user_password` off the record (state.rs:634) onto `SourceClusterConfig`, which is then persisted on every `SnapshotRecord`. The secret still does not reach the wire — `SourceClusterConfig` is projected onto no modelled shape and has a hand-written `Debug` that redacts it — but the sentence a reader relies on to verify that invariant ("as_cluster is the only projection") is false, and it is false in exactly the direction that matters: a second projection of the record exists and it does carry the password. A maintainer adding a member to `ClusterInList` or `ResourcePendingMaintenanceAction`, or a second consumer of `source_config`, is told by the type's own doc that there is nothing else to audit.

No response body, status or existing test changes: the fix is to state the real set of projections (and to stop claiming `as_cluster` is the only one) so the `@sensitive` invariant is checkable against the code.

## Evidence

The module header's census — `src/state.rs:7-9`:
```
//! The record types below are the persisted form; [`ClusterRecord::as_cluster`] and
//! [`SnapshotRecord::as_snapshot`] project them onto the modelled wire shapes, which is
//! the only place a response body is built from.
```

The sharper claim on the record that holds the secret — `src/state.rs:294-298`:
```
/// `admin_user_password` is held because `UpdateCluster` can change it, and is NEVER
/// projected onto a response: the modelled `Cluster` shape has no such member, and
/// [`as_cluster`](ClusterRecord::as_cluster) is the only projection. `Debug` is written
/// by hand rather than derived so the secret cannot reach a log or a panic message
/// either — the model marks it `@sensitive`.
```

The other projections of the SAME record — `src/state.rs:609`, `src/state.rs:623`, `src/state.rs:632-634`:
```
    pub fn as_cluster_in_list(&self) -> ClusterInList {
```
```
    pub fn as_resource_pending_maintenance_action(&self) -> ResourcePendingMaintenanceAction {
```
```
    pub fn source_config(&self) -> SourceClusterConfig {
        SourceClusterConfig {
            admin_user_password: self.admin_user_password.clone(),
```

This operation's handler builds its body through one of the projections the census denies exists — `src/ops/list_pending_maintenance_actions.rs:187-195`:
```
        } = state::page_of(
            &mut guard.clusters,
            &token_key,
            state::PENDING_MAINTENANCE_ACTIONS_PAGE_TOKEN_TAG,
            first,
            page_size,
            &|record| !record.pending_maintenance_actions.is_empty(),
            &|record| record.as_resource_pending_maintenance_action(),
        );
```

A response body built in a handler through no record projection at all — `src/ops/list_tags_for_resource.rs:169-175`:
```
        let tags = tags
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        drop(guard);

        Ok(ListTagsForResourceOutput { tags: Some(tags) })
```

The crate itself acknowledges the second password copy elsewhere, which is what makes the `ClusterRecord` census demonstrably stale — `src/state.rs:354-356`:
```
/// `admin_user_password` is held for the same reason [`ClusterRecord`] holds it — a
/// restored cluster keeps the source's administrator credentials — and `Debug` is
/// written by hand so the `@sensitive` value cannot reach a log or a panic message.
```

Test coverage that pins the behaviour as it stands (and must not move): `tests/all/pending_maintenance_reads.rs`, `tests/all/maintenance_and_restore.rs:528` (`listing_pending_maintenance_actions_reports_only_the_resources_with_something_pending`), `tests/all/snapshot_carries_the_cluster_data.rs`, `tests/all/resource_tags.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs` at lines 7-9 and read the module header: `as_cluster` and `as_snapshot` are "the only place a response body is built from".
2. Read `src/state.rs:294-296`: `admin_user_password` "is NEVER projected onto a response: … `as_cluster` is the only projection."
3. Grep the same file for the record's other projections: `src/state.rs:609` (`as_cluster_in_list`), `:623` (`as_resource_pending_maintenance_action`), `:632` (`source_config`), `:693` (`as_snapshot`), `:712` (`as_snapshot_in_list`) — five projections, two named.
4. Read `src/state.rs:632-634`: `source_config()` clones `admin_user_password` off the record, so the projection the census omits is the one that copies the `@sensitive` value; it is then stored on every `SnapshotRecord` (`src/state.rs:404-406`).
5. Read `src/ops/list_pending_maintenance_actions.rs:194`: this operation's response body is produced by `as_resource_pending_maintenance_action`, a projection the header says does not exist.
6. Read `src/ops/list_tags_for_resource.rs:169-175`: a response body built in the handler itself, through no record projection, contradicting "the only place a response body is built from".
