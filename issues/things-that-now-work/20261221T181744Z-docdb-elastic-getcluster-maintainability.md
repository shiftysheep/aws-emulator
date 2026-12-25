Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: f43118c40e24e584dfa9bf8abddb74e4f4a38918

# Deduplicate the transition due-ness rule implemented twice on ClusterRecord and SnapshotRecord

_Filed: 2026-12-21T18:17:43Z_
_Operation: GetCluster | Class: maintainability_

> _Note: this issue was identified against the code base at commit `f43118c40e24e584dfa9bf8abddb74e4f4a38918`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The rule that decides WHETHER a stored record's pending status transition is materialised is implemented twice, byte for byte, once on `ClusterRecord` and once on `SnapshotRecord` in this crate's own `src/state.rs`. Both pairs — `settle_unless_in_flight` (settle only once `change_in_flight_until` has fallen due) and `settle_reported` (settle whenever a change is carried at all) — are identical branches over the identical field, differing only in the per-record `apply_settled` they call. The two copies can drift: a change to what makes a transition due (the comparison, the handling of `None`, or the clock read) has to be made in two places, and nothing in the crate makes the second copy follow the first.

The seam to deduplicate already exists in this crate: `PagedRecord` (state.rs:918-934) was added for exactly this reason — to let `page_of` settle whichever collection it is paging without each listing remembering to — and its two impls do nothing but forward to the two duplicated methods. The due-ness branch can be lifted into one place (a shared helper or a default method taking `change_in_flight_until`) while each record keeps its own `apply_settled` (`ClusterRecord::apply_settled` fans the settled status out over every shard; `SnapshotRecord::apply_settled` writes `ACTIVE`). No response body and no existing test changes: the decision computed is the same one, from the same field, at the same call sites.

First operation whose handler reaches the duplicated code: `GetCluster`, whose handler calls `record.settle_reported()`.

## Evidence

Copy 1 — `ClusterRecord`, services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs:483-490:
```rust
    pub fn settle_unless_in_flight(&mut self) {
        if self
            .change_in_flight_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.apply_settled();
        }
    }
```
and state.rs:501-505:
```rust
    pub fn settle_reported(&mut self) {
        if self.change_in_flight_until.is_some() {
            self.apply_settled();
        }
    }
```

Copy 2 — `SnapshotRecord`, same file, state.rs:632-639:
```rust
    pub fn settle_unless_in_flight(&mut self) {
        if self
            .change_in_flight_until
            .is_some_and(|until| Instant::now() >= until)
        {
            self.apply_settled();
        }
    }
```
and state.rs:645-649:
```rust
    pub fn settle_reported(&mut self) {
        if self.change_in_flight_until.is_some() {
            self.apply_settled();
        }
    }
```

The crate already states that this should be ONE rule — state.rs:641-644 (`SnapshotRecord::settle_reported` doc): "Materialise it for a call that REPORTS this snapshot; see [`ClusterRecord::settle_reported`]. ... so one rule paces every resource this store holds." — and already owns the abstraction seam, state.rs:912-934:
```rust
/// The walk completes the transition the clock already owes every record it looks at
/// ([`ClusterRecord::settle_reported`], [`SnapshotRecord::settle_reported`]), so the
/// trait is what lets [`page_of`] do that itself for whichever collection it is paging,
/// rather than leaving each listing to remember to.
pub trait PagedRecord {
    fn settle_reported(&mut self);
}
impl PagedRecord for ClusterRecord {
    fn settle_reported(&mut self) { ClusterRecord::settle_reported(self); }
}
impl PagedRecord for SnapshotRecord {
    fn settle_reported(&mut self) { SnapshotRecord::settle_reported(self); }
}
```

The only per-record difference stays per-record — state.rs:511-515 (`ClusterRecord::apply_settled`, fans out over shards) vs state.rs:652-654 (`SnapshotRecord::apply_settled`, writes `STATUS_ACTIVE`).

Existing coverage that must stay green and unchanged:
- tests/all/reporting_reads_settle_the_cluster.rs (reads settle the cluster)
- tests/all/tagging_calls_settle_the_resource.rs (both record kinds, all three tagging calls, every transition)
- tests/all/snapshot_mint_transition.rs (snapshot CREATING -> ACTIVE)
- tests/all/paged_reads_settle_every_record_visited.rs and tests/all/listing_walks_settle_every_record_they_visit.rs (the `page_of` path through `PagedRecord`)
- tests/all/acting_calls_share_the_cluster_status_gate.rs (the `settle_unless_in_flight` + gate pairing)

## Steps to Reproduce

1. Open services/service-com-amazonaws-docdbelastic-chimeradblionfishservicelambda/src/state.rs
2. Read `ClusterRecord::settle_unless_in_flight` at lines 483-490 and `ClusterRecord::settle_reported` at lines 501-505
3. Read `SnapshotRecord::settle_unless_in_flight` at lines 632-639 and `SnapshotRecord::settle_reported` at lines 645-649
4. Observe the four bodies are two byte-identical pairs: the same branch over the same `change_in_flight_until` field, differing only in which `apply_settled` they dispatch to
5. Note that `PagedRecord` (state.rs:918-934) already abstracts `settle_reported` over both record types, so the duplication persists despite the seam that would remove it
6. Change the due-ness comparison in one copy only and observe nothing in the crate forces the other copy to follow
