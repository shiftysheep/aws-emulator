Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 0217f196a6dba6f3594332b4a1b37b24c3d985f0

# DeleteClusterSnapshot is the one call that reaches a record of this store without materialising the transition the clock owes it, against the crate's own "every other call" census

_Filed: 2026-12-27T22:37:42Z_
_Operation: DeleteClusterSnapshot | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0217f196a6dba6f3594332b4a1b37b24c3d985f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate states one settling rule for every record it holds, and states it in exactly two places: `SettlingRecord` declares the two decisions (`settle_unless_in_flight` for a call that ACTS on a record, `settle_reported` for one that REPORTS it) and asserts that "Both decisions are stated here and nowhere else"; `tags_of_mut` repeats the census, asserting that completing the clock-due move is "what every other call reaching a record of this store does".

`DeleteClusterSnapshot` breaks that census. It is the ONLY handler in this crate that resolves a record out of the store and asks neither decision: it does not import `SettlingRecord` at all (`use crate::state;` where every sibling that reaches a record writes `use crate::state::{self, SettlingRecord};`), and it takes the record out through `remove_snapshot` — the one reader of this crate that neither settles nor is documented as leaving the settle to its caller — and then overwrites the status unconditionally.

Every other handler of the SAME record class does ask one of the two: `GetClusterSnapshot` calls `record.settle_reported()`, `CopyClusterSnapshot` calls `source.settle_unless_in_flight()`, `RestoreClusterFromSnapshot`'s `inherited_from_snapshot` calls `snapshot.settle_unless_in_flight()`, and `ListClusterSnapshots` settles through `page_of`. And the sibling DELETE of the other class, `DeleteCluster`, settles *and* gates before removing anything, under a comment that says the gate must be asked "after `SettlingRecord::settle_unless_in_flight`" and "BEFORE anything is removed".

Because `begin_terminal_transition(STATUS_DELETING)` rewrites `status` on the way out and the record is gone, the response bytes are the same either way — so this costs no observable behaviour today. What is wrong is the rule the crate writes down: a reader of `SettlingRecord`/`tags_of_mut` is told the settle is universal over the records of this store, and one handler of one of the two record classes is outside it, with no comment saying why. The fix is to make the census true (either settle the resolved record in `DeleteClusterSnapshot`/`remove_snapshot` as every sibling does, or state the exception where the census is written); no response body, status or existing test changes.

## Evidence

The rule that claims to state both decisions and nothing else — `src/state.rs:460-468`:
```
/// resource this store holds: the change a record carries stays in flight until the
/// instant the call that started it fixed
/// ([`change_in_flight_until`](Self::change_in_flight_until)), so a call that ACTS on the
/// record completes the move only once that instant has passed
/// ([`settle_unless_in_flight`](Self::settle_unless_in_flight)), while a call that REPORTS
/// the record completes it however soon it looks
/// ([`settle_reported`](Self::settle_reported)). Both decisions are stated here and
/// nowhere else, so what makes a transition due cannot be one thing for a cluster and
/// another for a snapshot.
```

The census that says the settle is universal over the records of this store — `src/state.rs:185-190`:
```
    /// The ONE write this lookup makes by itself is the settle: the record it resolves
    /// completes the status move the clock has owed it since the call that started that
    /// move answered ([`SettlingRecord::settle_reported`]), which is what every other call
    /// reaching a
    /// record of this store does, so which call a client happens to make never decides
    /// what status its next call meets.
```

The handler that asks neither decision — `src/ops/delete_cluster_snapshot.rs:146` and `:158-169`:
```
        use crate::state;
```
```
        let mut guard = store.lock();
        // Resolved and taken out of the store in one step, through the store's own reader:
        // a second delete of the same ARN finds nothing, so it meets that reader's refusal.
        let mut record = guard
            .remove_snapshot(&input.snapshot_arn)
            .map_err(DeleteClusterSnapshotErrorModeled::ResourceNotFoundException)?;
        guard.release_snapshot_name(&record.snapshot_name);
        drop(guard);

        // The caller is told the snapshot is going away; nothing settles it to ACTIVE
        // again, because the record no longer exists.
        record.begin_terminal_transition(state::STATUS_DELETING);
```

The reader it resolves through, which — unlike `cluster_mut`/`snapshot_mut`, whose docs say "The reader itself writes NOTHING — a caller that acts on the record settles it … and a caller that reports it settles it as a report" (`src/state.rs:125-128`) — says nothing about the settle at all, `src/state.rs:152-164`:
```
    /// Take the snapshot a delete addresses OUT of this store, or answer that same refusal
    /// when it holds none under that ARN.
    ///
    /// A delete resolves and removes the record in one step, so that the refusal a second
    /// delete of one ARN meets is the reader's: the record is gone rather than flagged.
    pub fn remove_snapshot(
        &mut self,
        snapshot_arn: &str,
    ) -> Result<SnapshotRecord, ResourceNotFoundException> {
```

The sibling delete of the other class, which does both — `src/ops/delete_cluster.rs:149` and `:161-173`:
```
        use crate::state::{self, SettlingRecord};
```
```
        let record = guard
            .cluster_mut(&input.cluster_arn)
            .map_err(DeleteClusterErrorModeled::ResourceNotFoundException)?;
        // The change that is no longer in flight is completed first, so the gate below
        // judges the cluster by the status it is owed rather than the one it was left in.
        record.settle_unless_in_flight();
        // The status gate comes before any write: a cluster whose stored status does not
        // admit a delete is refused and nothing is removed, so a following read still
        // reports it in that status.
        state::ensure_deletable(record).map_err(DeleteClusterErrorModeled::ValidationException)?;
```

The other handlers of the SAME record class, all of which settle:
- `src/ops/get_cluster_snapshot.rs:160` — `record.settle_reported();`
- `src/ops/copy_cluster_snapshot.rs:207` — `source.settle_unless_in_flight();`
- `src/ops/restore_cluster_from_snapshot.rs:411` — `snapshot.settle_unless_in_flight();`
- `src/state.rs:1017` (`page_of`, which `ListClusterSnapshots` answers from) — `record.settle_reported();`

And `SnapshotRecord` really does implement the trait, so the decision is available to this handler — `src/state.rs:723-733`:
```
impl SettlingRecord for SnapshotRecord {
    fn change_in_flight_until(&self) -> Option<Instant> {
        self.change_in_flight_until
    }
```

Test coverage that pins the behaviour as it stands and must not move: `tests/all/one_settling_rule_paces_every_record.rs` ("the one rule … driven through an operation of every record kind this store holds"), `tests/all/snapshot_mint_transition.rs`, `tests/all/cluster_snapshot_copy.rs`, `tests/all/one_reader_resolves_the_addressed_record.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs` at line 460 and read `SettlingRecord`'s claim that the two settle decisions are "stated here and nowhere else, so what makes a transition due cannot be one thing for a cluster and another for a snapshot".
2. Read `src/state.rs:185-190`: `tags_of_mut` states the census — completing the clock-due move is "what every other call reaching a record of this store does".
3. Open `src/ops/delete_cluster_snapshot.rs`: line 146 imports `use crate::state;` alone (no `SettlingRecord`), and lines 158-169 resolve the record with `guard.remove_snapshot(..)` and go straight to `record.begin_terminal_transition(state::STATUS_DELETING)` — neither `settle_unless_in_flight()` nor `settle_reported()` is called.
4. Compare the other four handlers that reach a `SnapshotRecord`: `src/ops/get_cluster_snapshot.rs:160` (`settle_reported`), `src/ops/copy_cluster_snapshot.rs:207` (`settle_unless_in_flight`), `src/ops/restore_cluster_from_snapshot.rs:411` (`settle_unless_in_flight`) and `src/state.rs:1017` inside `page_of`, which `ListClusterSnapshots` answers from (`settle_reported`). All four ask one of the two decisions.
5. Compare the sibling delete of the other record class, `src/ops/delete_cluster.rs:149` and `:161-173`: it imports `SettlingRecord`, calls `record.settle_unless_in_flight()` and asks `state::ensure_deletable` before anything is removed.
6. Compare `src/state.rs:125-128`, where `cluster_mut`/`snapshot_mut` explicitly hand the settle to their caller ("a caller that acts on the record settles it … and a caller that reports it settles it as a report"), with `remove_snapshot` at `src/state.rs:152-164`, which neither settles nor delegates — so no site in the chain pays the debt the census says every record-reaching call pays.
