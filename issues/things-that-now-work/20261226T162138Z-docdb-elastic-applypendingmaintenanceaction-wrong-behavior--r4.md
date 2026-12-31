Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 8abec549b3ba46a1e6a95bb96d9962f072590f33

# The opt-in handler claims the store lock makes "of two overlapping calls exactly one accepted", but it starts no transition, so every successive opt-in on an ACTIVE cluster is accepted

_Filed: 2026-12-26T16:21:38Z_
_Operation: ApplyPendingMaintenanceAction | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8abec549b3ba46a1e6a95bb96d9962f072590f33`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ApplyPendingMaintenanceAction` states, immediately above its status gate, that the gate plus the store lock give it mutual exclusion: "The store is locked across the check and the write below, so of two overlapping calls exactly one is accepted."

That guarantee is not what the code provides. The gate it asks (`state::ensure_modifiable`) admits a cluster whose stored status is `ACTIVE` and nothing else, and the ONLY write this handler makes to the cluster record is `opt_in.apply_to(detail)` — it never calls `ClusterRecord::begin_transition`, so the cluster's `status` stays `ACTIVE` and its `change_in_flight_until` stays `None` after the call answers. The second of two serialised opt-in calls therefore meets exactly the gate the first one met and is accepted too: the store lock serialises the two writes, it does not make one of them lose.

The crate shows what the sentence requires to be true. `UpdateCluster` — the other write to a stored cluster, gated by the same `ensure_modifiable` — carries the same sentence word for word, and it is true there only because the handler follows the write with `record.begin_transition(state::STATUS_UPDATING)`, which moves the cluster out of the settled available status for the in-flight span, so a second modification arriving behind it meets the 409. `ApplyPendingMaintenanceAction` is the one `ensure_modifiable` caller that makes the claim without doing anything that could make it hold (`CreateClusterSnapshot`, the third caller, makes no such claim).

The behaviour itself is pinned by the crate's suites — successive opt-ins on one cluster are each answered 200 — so what is wrong is the rule the handler writes down next to the gate: a reader is told this operation serialises competing opt-ins into one winner, and no code in the handler does that.

## Evidence

The claim, directly above the gate — `src/ops/apply_pending_maintenance_action.rs:346-354`:
```
        // Then the cluster's own status: recording an opt-in writes to the cluster's
        // record, so this call acts on it and is served only from its settled available
        // status. A cluster the service is still building or changing, one that is
        // stopping, stopped or restarting, cannot take the operation, so the request is
        // refused with the access conflict this operation models (HTTP 409) and nothing is
        // recorded on any of its pending actions. The store is locked across the check and
        // the write below, so of two overlapping calls exactly one is accepted.
        state::ensure_modifiable(record)
            .map_err(ApplyPendingMaintenanceActionErrorModeled::ConflictException)?;
```

The gate admits any cluster whose stored status is ACTIVE — `src/state.rs:1623-1626`:
```
pub fn ensure_modifiable(record: &ClusterRecord) -> Result<(), ConflictException> {
    if record.is_settled_available() {
        return Ok(());
    }
```
and `src/state.rs:1572-1574`:
```
    pub fn is_settled_available(&self) -> bool {
        self.status == STATUS_ACTIVE
    }
```

The handler's only write leaves that status exactly where it was — `src/ops/apply_pending_maintenance_action.rs:372-377`:
```
        // Recorded on the action unless the action's own state makes this request a
        // no-op; either way what this call answers is the action as it stands
        // afterwards, which is what the readers report too.
        opt_in.apply_to(detail);

        let resource_pending_maintenance_action = record.as_resource_pending_maintenance_action();
```
(grep over `src/ops/` for `begin_transition|begin_mint_transition|begin_terminal_transition` returns `update_cluster.rs:330`, `delete_cluster.rs:181`, `delete_cluster_snapshot.rs:169`, `create_cluster_snapshot.rs:259`, `copy_cluster_snapshot.rs:282`, `stop_cluster.rs:174`, `start_cluster.rs:171` — and no line in `apply_pending_maintenance_action.rs`.)

The sibling that makes the identical claim TRUE — `src/ops/update_cluster.rs:267-272`:
```
        // A cluster takes one modification at a time: while the change a previous call
        // started is still in flight the cluster is not in a modifiable status, so this
        // request is refused instead of overwriting it. The store is locked across the
        // check and the write below, so of two overlapping modifications exactly one is
        // accepted.
        state::ensure_modifiable(record).map_err(UpdateClusterErrorModeled::ConflictException)?;
```
backed by `src/ops/update_cluster.rs:329-331`:
```
        if applied {
            record.begin_transition(state::STATUS_UPDATING);
        }
```

And the state module's own account of what makes two overlapping calls decided — `src/state.rs:40-44`:
```
/// in flight the cluster is not available for the next one, which is the refusal
/// [`ensure_modifiable`], [`ensure_available`], [`ensure_startable`] and
/// [`ensure_deletable`] answer from the record's own transient status — the status the
/// call that started the change reported to its own caller. This span is what makes the
/// outcome of two overlapping changes decided rather than a race
```
— the "span" this handler never starts.

Test coverage of the behaviour as it stands (successive opt-ins on one cluster each answered 200): `tests/all/pending_maintenance_opt_in.rs:390-471` (both suites drive repeated `POST /pending-action` against one cluster and assert 200 each time, via `apply()` at lines 195-203), `tests/all/opt_in_cluster_status_gate.rs`, `tests/all/acting_calls_share_the_cluster_status_gate.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/ops/apply_pending_maintenance_action.rs` and read lines 346-354: the comment asserts that the store lock plus the gate mean "of two overlapping calls exactly one is accepted".
2. Read `src/state.rs:1623-1626` and `src/state.rs:1572-1574`: `ensure_modifiable` passes whenever the record's stored `status` is `ACTIVE`.
3. Grep `src/ops/` for `begin_transition` — every other handler that writes a stored cluster appears (update_cluster.rs:330, delete_cluster.rs:181, stop_cluster.rs:174, start_cluster.rs:171); `apply_pending_maintenance_action.rs` does not, so the opt-in leaves `status` = `ACTIVE` and `change_in_flight_until` = `None`.
4. Conclude the second of two serialised opt-ins meets the same ACTIVE status and is accepted: the lock serialises the writes but refuses neither.
5. Compare `src/ops/update_cluster.rs:267-272` with `src/ops/update_cluster.rs:329-331`: the same sentence there is made true by `begin_transition(STATUS_UPDATING)`, which this handler never performs.
6. Read `tests/all/pending_maintenance_opt_in.rs:390-471`: both suites issue repeated `POST /pending-action` calls against one cluster and assert 200 for each, so the accepted behaviour is many opt-ins accepted in a row, not one.
