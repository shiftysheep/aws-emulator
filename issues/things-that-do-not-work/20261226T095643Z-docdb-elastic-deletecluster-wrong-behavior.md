Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 97ed8bc424e0fedb494118feff07e51cec0ee795

# The crate's stated rule for picking a status refusal names DeleteCluster on both sides: ensure_modifiable claims to cover it, ensure_deletable claims it models no conflict

_Filed: 2026-12-26T09:56:43Z_
_Operation: DeleteCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `97ed8bc424e0fedb494118feff07e51cec0ee795`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state::ensure_modifiable` documents itself as the status gate "for every call that ACTS on the cluster and models `ConflictException`" and then enumerates THREE operations. `DeleteCluster` also acts on a stored cluster and also models `ConflictException` (HTTP 409), so by the criterion the doc states it belongs to that set — yet it is neither named nor gated by that helper.

The sibling helper it IS gated by states the complementary claim and is equally false: `ensure_deletable`'s doc justifies its HTTP 400 refusal as "the client refusal `DeleteCluster` models for a request it will not act on", citing `smithy_query(query="operation", operation="DeleteCluster")`. That query reports BOTH `ConflictException` (409) and `ValidationException` (400) for the operation, so it does not single out the one the doc names. The pattern the crate uses elsewhere makes the omission visible: `ensure_available`'s doc reaches 400 by explicitly noting that its operations "model no `ConflictException` (`smithy_query(query="operation", operation="StopCluster")`)" — a premise that is true for StopCluster/StartCluster and false for DeleteCluster, which `ensure_deletable` nonetheless treats the same way without saying so.

The crate's test census repeats the same false criterion verbatim, so a reader has three places telling them that "acts on a cluster and models ConflictException" picks out exactly UpdateCluster, CreateClusterSnapshot and ApplyPendingMaintenanceAction, when a fourth operation satisfies it.

The BEHAVIOUR is right and must not move: a FIXED issue for this service ("DocDB Elastic DeleteCluster is not state-gated: a STOPPED cluster is deleted with 200 instead of being refused with ValidationException") established the 400 `ValidationException` and its sentence as the recorded answer. What is wrong is the rule the crate writes down for choosing it: the census in `ensure_modifiable` is untrue of this service's own operation set, and `ensure_deletable`'s justification cites a model query that contradicts it. The fix is to state the real criterion (and to stop claiming DeleteCluster models no conflict shape); no response body, status or existing test changes.

## Evidence

The census that claims to cover every cluster-acting call modelling ConflictException — `src/state.rs:1603-1607`:
```
/// Refuse an operation on a cluster whose status does not admit one, for every call that
/// ACTS on the cluster and models `ConflictException` — a modification of it
/// (`UpdateCluster`), a snapshot taken of it (`CreateClusterSnapshot`) and an opt-in
/// recorded on one of its pending maintenance actions
/// (`ApplyPendingMaintenanceAction`).
```

DeleteCluster acts on a stored cluster and DOES model `ConflictException` — `OPERATIONS.md:63`:
```
- **Errors:** `AccessDeniedException (HTTP 403)`, `ConflictException (HTTP 409)`, `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`, `ThrottlingException (HTTP 429)`, `ValidationException (HTTP 400)`
```
(`smithy_query(query="operation", operation="DeleteCluster")` agrees: `{"shape": "ConflictException", "errorKind": "client", "httpError": 409}` is in its error list.)

…and is gated by the other helper instead — `src/ops/delete_cluster.rs:170-173`:
```
        // The status gate comes before any write: a cluster whose stored status does not
        // admit a delete is refused and nothing is removed, so a following read still
        // reports it in that status.
        state::ensure_deletable(record).map_err(DeleteClusterErrorModeled::ValidationException)?;
```

whose doc asserts 400 is "the" refusal the model gives it — `src/state.rs:1700-1709`:
```
/// Refuse a delete of a cluster whose stored status does not admit one
/// ([`UNDELETABLE_STATUSES`]).
///
/// The refusal is `ValidationException` (HTTP 400) — the client refusal `DeleteCluster`
/// models for a request it will not act on (`smithy_query(query="operation",
/// operation="DeleteCluster")`) — and the service states it as one sentence whose only
/// variable part is the status the cluster is stored in.
```

The crate's own contrasting reasoning, which is sound only because its operations really model no conflict shape — `src/state.rs:1640-1642`:
```
/// refusal is `ValidationException` (HTTP 400) because that is the client refusal those
/// operations model for a request they will not act on — they model no
/// `ConflictException` (`smithy_query(query="operation", operation="StopCluster")`).
```

The same false census in the cross-operation suite — `tests/all/acting_calls_share_the_cluster_status_gate.rs:11-14`:
```
//! class in `resourceType` — and writes nothing.** The operations the rule covers are the
//! three this service models `ConflictException` on that act on a cluster
//! (`smithy_query(query="operation", operation="UpdateCluster,CreateClusterSnapshot,\
//! ApplyPendingMaintenanceAction")`)
```

Test coverage that pins the behaviour as it stands (and must not move): `tests/all/cluster_delete_state_gate.rs`, `tests/all/cluster_in_use_wording.rs`, `tests/all/acting_calls_share_the_cluster_status_gate.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs` at line 1603 and read the criterion `ensure_modifiable` states for itself: "for every call that ACTS on the cluster and models `ConflictException`", followed by three operation names.
2. Run `smithy_query(query="operation", operation="DeleteCluster")` (or read `OPERATIONS.md:63`): DeleteCluster declares `ConflictException (HTTP 409)` and acts on a stored cluster, so it satisfies the stated criterion but is absent from the list.
3. Read `src/ops/delete_cluster.rs:173`: DeleteCluster calls `ensure_deletable`, mapped to `ValidationException`, not `ensure_modifiable`.
4. Read `src/state.rs:1703-1706`: `ensure_deletable` justifies the 400 as "the client refusal `DeleteCluster` models", citing the same model query that also reports `ConflictException` for the operation.
5. Compare `src/state.rs:1640-1642`, where the identical 400 choice for StopCluster/StartCluster is justified by the premise "they model no `ConflictException`" — a premise that is false for DeleteCluster, which is given the same treatment without the discrepancy being stated.
6. Read `tests/all/acting_calls_share_the_cluster_status_gate.rs:11-14`: the suite repeats "the three this service models `ConflictException` on that act on a cluster", so the false census exists in two places.
