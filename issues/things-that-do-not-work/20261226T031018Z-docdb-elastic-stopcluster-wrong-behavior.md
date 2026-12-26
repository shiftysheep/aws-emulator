Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 65f9840d127f127052b583d54e90442f09c744a6

# ensure_available's doc claims a start is served only from the available status, the opposite of the rule ensure_startable enforces

_Filed: 2026-12-26T03:10:18Z_
_Operation: StopCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `65f9840d127f127052b583d54e90442f09c744a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state::ensure_available` is the status gate `StopCluster` asks. Its doc states the rule it exists for as covering a START as well — "A cluster acts on a stop (and, once it is written, a start) only from its settled available status" — with the parenthetical reading as a forward note from before `StartCluster` was implemented.

`StartCluster` IS implemented in this crate, it does NOT call `ensure_available`, and the gate it does call states the exact opposite rule: `ensure_startable` admits ONLY `STATUS_STOPPED` and explicitly names "a cluster that is already running" among the ones it refuses. So the available status — the one `ensure_available`'s doc says a start is served from — is precisely the status a start is REFUSED from in this crate.

Two sibling helpers fifty lines apart in one file therefore state contradictory rules for the same operation, and the stale one is the first thing a reader of the cluster status machine meets. The fix is to drop the parenthetical (and, if wanted, point at `ensure_startable`); no response and no test moves, because `ensure_available` has exactly one caller and it is `StopCluster`.

This also contradicts the resolution of a FIXED issue for this service (`DocDB Elastic StartCluster is not state-gated: starting an ACTIVE cluster answers NotImplemented instead of ValidationException`), whose fix is the `STATUS_STOPPED`-only gate the code now has — so the code is right and the doc is what must change.

## Evidence

The stale rule, in the doc of the helper `StopCluster` calls — `src/state.rs:1634-1642`:
```
/// Refuse a lifecycle action on a cluster that is not in its available status.
///
/// A cluster acts on a stop (and, once it is written, a start) only from its settled
/// available status: `StopCluster` documents that "the elastic cluster must be in the
/// available state", so a cluster the service is still building or changing, or one
/// that is already stopping or stopped, is refused instead of taking the action.
```

The opposite rule, in the sibling helper that actually gates a start — `src/state.rs:1663-1669`:
```
/// Refuse a start of a cluster whose status does not admit one.
///
/// `StartCluster` "restarts the stopped elastic cluster that is specified by clusterARN",
/// so [`STATUS_STOPPED`] is the only status it acts from: a cluster that is already
/// running, one the service is still building or changing, and one that is still stopping
/// are refused instead of taking the action, and the refused cluster keeps the status it
/// had.
```
and its body — `src/state.rs:1679-1681`:
```
pub fn ensure_startable(record: &ClusterRecord) -> Result<(), ValidationException> {
    if record.status == STATUS_STOPPED {
        return Ok(());
```

`StartCluster` is written and calls `ensure_startable`, never `ensure_available` — `src/ops/start_cluster.rs:161-164`:
```
        // This operation restarts a STOPPED cluster, so that is the only status it acts
        // from: a running cluster, one still being built or changed, and one still
        // stopping are refused and nothing is written.
        state::ensure_startable(record).map_err(StartClusterErrorModeled::ValidationException)?;
```

`ensure_available` has exactly one caller in the crate, and it is the stop — `src/ops/stop_cluster.rs:166-167`:
```
        state::ensure_available(record, "stopped")
            .map_err(StopClusterErrorModeled::ValidationException)?;
```
(grep over `src/` for `ensure_available|ensure_startable` returns only `state.rs` declarations, `stop_cluster.rs:166` and `start_cluster.rs:164`.)

Test coverage that pins the behaviour the code has (and the doc misstates): `tests/all/start_cluster_status_gate.rs`, `tests/all/cluster_stop.rs`, `tests/all/stop_reject_restart_update_flow.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs` and read line 1636: the doc of `ensure_available` says a cluster acts on "a start" only from its settled available status.
2. Read lines 1663-1686 of the same file: `ensure_startable` says `STATUS_STOPPED` is the only status a start acts from and that "a cluster that is already running" is refused.
3. Open `src/ops/start_cluster.rs` line 164: `StartCluster` calls `ensure_startable`, not `ensure_available`, so the parenthetical describes no code path and states the inverse of the implemented gate.
4. Grep `src/` for `ensure_available` — the only caller is `src/ops/stop_cluster.rs:166`, confirming the helper serves the stop alone.
