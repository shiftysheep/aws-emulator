Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 301a78aae877f6df74ffbe85360f648b90bc8c27

# Both not-found suites state a census of "every" addressed lookup and each enumerate a strict subset: 6 and 10 rows against the 12 operations that resolve a record through the one reader

_Filed: 2026-12-26T18:16:48Z_
_Operation: StartCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `301a78aae877f6df74ffbe85360f648b90bc8c27`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate pins its "one reader words the class's 404" rule in two suites, and each writes down a census its own table contradicts.

`one_reader_resolves_the_addressed_record.rs` introduces its row set as "Every operation of this service that resolves the record it is addressed to" and its header says "the first test drives every operation addressed to a record of each class". The table holds SIX rows (GetCluster, UpdateCluster, CreateClusterSnapshot, GetClusterSnapshot, CopyClusterSnapshot, RestoreClusterFromSnapshot), while twelve operations of this service resolve the addressed record through `cluster_mut` / `snapshot_mut` / `remove_snapshot` — the omitted six are DeleteCluster, StartCluster, StopCluster, GetPendingMaintenanceAction, ApplyPendingMaintenanceAction and DeleteClusterSnapshot.

The sibling suite `not_found_wording.rs` states the same universal ("the table below spans every not-found path of the implemented lifecycle", and "Every lookup of the implemented lifecycle that can answer 'no such resource'") and enumerates TEN rows, omitting StartCluster, StopCluster, CopyClusterSnapshot, TagResource and UntagResource — all of which answer "no such resource" for an identifier this store holds nothing under.

Nothing about the responses is wrong; what is wrong is that three written censuses tell a reader the not-found surface is fully covered when the two suites between them leave `StartCluster`, `StopCluster` and the two tag WRITES' not-found paths driven by neither. The fix is to state the real scope (or extend the rows); no response body, status or existing test expectation changes.

## Evidence

The six-row set introduced as the complete one — `tests/all/one_reader_resolves_the_addressed_record.rs:172-178`:
```
/// Every operation of this service that resolves the record it is addressed to: the four that
/// used to word the refusal twice, plus each class's own reporting read as the control.
fn addressed_calls() -> Vec<Addressed> {
    vec![
        Addressed {
            case: "GetCluster, the cluster in the URI",
            method: "GET",
```
…and the same claim in the header — `tests/all/one_reader_resolves_the_addressed_record.rs:16-20`:
```
//! apart in the resource class, the error variant or the constructor they named. One reader
//! cannot: the first test drives every operation addressed to a record of each class and
//! requires their refusals to collapse to exactly one per class, and the second drives the
//! four operations through the reader's other outcome — the record resolves and the call is
//! served — reading each result back through the class's own reporting read.
```
The vec ends at line 218 with exactly six entries: `"GetCluster, the cluster in the URI"` (176), `"UpdateCluster, the cluster in the URI"` (183), `"CreateClusterSnapshot, the cluster in the body"` (190), `"GetClusterSnapshot, the snapshot in the URI"` (197), `"CopyClusterSnapshot, the snapshot in the URI"` (204), `"RestoreClusterFromSnapshot, the snapshot in the URI"` (211).

The twelve operations that actually resolve the addressed record through the one reader (grep for `cluster_mut(|snapshot_mut(|remove_snapshot(` under `src/ops`):
```
src/ops/update_cluster.rs:218                     .cluster_mut(&input.cluster_arn)
src/ops/get_pending_maintenance_action.rs:160     .cluster_mut(&input.resource_arn)
src/ops/get_cluster_snapshot.rs:156               .snapshot_mut(&input.snapshot_arn)
src/ops/get_cluster.rs:154                        .cluster_mut(&input.cluster_arn)
src/ops/delete_cluster_snapshot.rs:162            .remove_snapshot(&input.snapshot_arn)
src/ops/delete_cluster.rs:165                     .cluster_mut(&input.cluster_arn)
src/ops/create_cluster_snapshot.rs:172            .cluster_mut(&input.cluster_arn)
src/ops/copy_cluster_snapshot.rs:188              .snapshot_mut(&input.snapshot_arn)
src/ops/apply_pending_maintenance_action.rs:328   .cluster_mut(&input.resource_arn)
src/ops/stop_cluster.rs:157                       .cluster_mut(&input.cluster_arn)
src/ops/start_cluster.rs:155                      .cluster_mut(&input.cluster_arn)
src/ops/restore_cluster_from_snapshot.rs:188      .snapshot_mut(&input.snapshot_arn)
```
`StartCluster` resolves it exactly that way and is in neither table — `src/ops/start_cluster.rs:153-156`:
```
        let mut guard = store.lock();
        let record = guard
            .cluster_mut(&input.cluster_arn)
            .map_err(StartClusterErrorModeled::ResourceNotFoundException)?;
```

The sibling suite's identical universal — `tests/all/not_found_wording.rs:17-23`:
```
//! The rule generalises over the operation, over the resource class and over the form
//! of the identifier, so the table below spans every not-found path of the implemented
//! lifecycle and, for each, identifiers differing in region, account, which ARN
//! resource segment they spell, their length and whether they are an ARN at all: the
//! sentence must be the same for all of them, which is exactly what an interpolated
//! message is not. The ARN-addressed tagging surface has its own suite
//! (`tagging_not_found_sentence`), which spans all three of its operations.
```
and `tests/all/not_found_wording.rs:222-226`:
```
/// Every lookup of the implemented lifecycle that can answer "no such resource".
fn lookups() -> Vec<Lookup> {
    vec![
        Lookup {
            operation: "GetCluster",
```
whose ten `operation:` entries are GetCluster (226), UpdateCluster (236), DeleteCluster (246), CreateClusterSnapshot (259), GetPendingMaintenanceAction (269), ApplyPendingMaintenanceAction (279), GetClusterSnapshot (295), DeleteClusterSnapshot (305), RestoreClusterFromSnapshot (315), ListTagsForResource (328) — StartCluster, StopCluster and CopyClusterSnapshot absent.

Test coverage of the behaviour as it stands: `tests/all/one_reader_resolves_the_addressed_record.rs`, `tests/all/not_found_wording.rs`, `tests/all/error_resource_identity.rs`, `tests/all/start_cluster_status_gate.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/tests/all/one_reader_resolves_the_addressed_record.rs` at line 172 and read the doc on `addressed_calls()`: "Every operation of this service that resolves the record it is addressed to".
2. Count the `Addressed { case: ... }` entries in the vec that follows (lines 175-218): there are six.
3. Grep `src/ops` for `cluster_mut(|snapshot_mut(|remove_snapshot(`: twelve handlers resolve the addressed record through the one reader, including `start_cluster.rs:155`, `stop_cluster.rs:157`, `delete_cluster.rs:165`, `delete_cluster_snapshot.rs:162`, `get_pending_maintenance_action.rs:160` and `apply_pending_maintenance_action.rs:328`.
4. Open `tests/all/not_found_wording.rs` at line 222 and read "Every lookup of the implemented lifecycle that can answer \"no such resource\"", then list the ten `operation:` fields in the vec (lines 224-337).
5. Note the operations named in neither table: `StartCluster` and `StopCluster` (both resolve a cluster by `clusterArn` and answer `ResourceNotFoundException`), `CopyClusterSnapshot`'s not-found path, and `TagResource`/`UntagResource`'s generic not-found path — so the censuses at `one_reader_resolves_the_addressed_record.rs:172`, `:16-20` and `not_found_wording.rs:18, 222` each overstate what their rows cover.
