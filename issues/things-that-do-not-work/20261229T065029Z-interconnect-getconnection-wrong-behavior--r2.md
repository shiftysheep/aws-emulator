Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 3d1a8881b9001fe8a0856a72de6f20495ca482c6

# GetConnection's "reporting only" comment names two settles and denies any other change, while the pass it runs also walks the create progression and evicts records with both their index entries

_Filed: 2026-12-29T06:50:29Z_
_Operation: GetConnection | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3d1a8881b9001fe8a0856a72de6f20495ca482c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every store-touching handler of this crate opens with `store.materialise_due_transitions(now)`, and each one carries a comment saying what that pass does on a READ. `GetConnection`'s comment makes two claims that the pass it runs on the very next line contradicts:

1. It enumerates the transitions the pass settles as "(`deleting` -> `deleted`, `updating` -> the state the connection came from)". The pass also walks the create progression `requested` -> `pending` -> `available` (`owed_progression`), and `GetConnection` is the operation through which that progression is observed: the suite `connection_state_progression.rs` polls `GetConnection` until the connection reports `available`, asserting it passes through `pending` on the way. So the two legs the comment omits are exactly the ones this handler materialises most often.

2. It asserts "Nothing else about the record changes on a read." The pass removes the record outright once `DELETED_RECORD_RETENTION` has elapsed — `remove_connection` drops the `StoredConnection` and every entry of `activation_keys` and `idempotency_tokens` that names it — and then drops dangling index entries and expires partner-availability searches. A unit test in the same file pins that removal (the record reads back as `None` once the retention has run out).

The two sibling readers of the same pass in this crate describe it correctly: `DescribeConnectionProposal` says the pass "settles transitions the clock had ALREADY made due **and drops records whose retention had run out**", and `ListTagsForResource` scopes its claim to tags ("No tag is added, removed or rewritten on a read") rather than to the record. `GetConnection` is the outlier, and `ListConnections` inherits its census by reference ("Same clock-owed settle as GetConnection").

No response changes today — the pass is clock-owed either way, so nothing a caller observes depends on the sentence. The defect is that the comment a reviewer reads first when asking "what may a read of this service write?" gives an enumeration the code under it exceeds in both directions (a progression it omits, a removal it denies), in a crate whose whole clock model rests on that one pass being a materialisation of what was already due.

## Evidence

The comment and the pass it sits above — `services/service-com-amazonaws-interconnect-interconnect/src/ops/get_connection.rs:144-159`:
```rust
        // Reporting only: the one write here settles a transition the clock had
        // already made due (`deleting` -> `deleted`, `updating` -> the state the
        // connection came from), which was owed at this instant whether or not
        // anybody called. Nothing else about the record changes on a read.
        ...
        let found = {
            let mut store = state.lock();
            store.materialise_due_transitions(::std::time::Instant::now());
```

The pass's own body, which walks the create progression and then EVICTS — `src/state.rs:456-482`:
```rust
        for (id, stored) in &mut self.connections {
            while stored
                .pending_transition
                .as_ref()
                .is_some_and(|pending| pending.due <= now)
            {
                ...
                stored.connection.state = pending.state;
                // Whatever the connection has just become may itself owe the next
                // leg, timed from the instant this one was due.
                stored.pending_transition = owed_progression(&stored.connection.state, pending.due);
                if stored.connection.state == DELETED_CONNECTION_STATE {
                    stored.evict_due = Some(pending.due + DELETED_RECORD_RETENTION);
                }
            }
            if stored.evict_due.is_some_and(|evict_due| evict_due <= now) {
                evicted.push(id.clone());
            }
        }
        // A record whose retention has run out leaves the store with both of its
        // reverse-index entries, so neither index outlives the connection it names.
        for id in evicted {
            self.remove_connection(&id);
        }
        self.drop_dangling_index_entries();
```

The legs the comment omits — `src/state.rs:179-189`:
```rust
pub fn owed_progression(state: &str, entered: Instant) -> Option<PendingTransition> {
    let next = match state {
        "requested" => "pending",
        "pending" => "available",
        _ => return None,
    };
```
and the state module's own, fuller census of the same function — `src/state.rs:438-445`: "a newly created connection **is accepted and then provisioned**, a `deleting` connection becomes `deleted`, and an `updating` one settles back".

The sibling reader that states the eviction the GetConnection comment denies — `src/ops/describe_connection_proposal.rs:187-190`:
```rust
        // Reporting only (`@readonly`): the one write below settles transitions the
        // clock had ALREADY made due and drops records whose retention had run out —
        // owed at this instant whether or not anybody asked. Describing a proposal
        // changes nothing about it, so a second call answers identically.
```

The sibling that inherits GetConnection's two-transition census — `src/ops/list_connections.rs:246-248`:
```rust
            // Same clock-owed settle as GetConnection: a page must not report
            // `deleting` for a connection whose `deleted` was already due.
```

Test coverage of the behaviour as implemented, which must stay unchanged: `tests/all/connection_state_progression.rs:84-114` polls `GetConnection` (`emulator.get_connection(identifier)`) until the state is `available` and asserts at line 191-192 that at least one row "saw `pending` while it provisioned" — i.e. a `GetConnection` materialises the `requested` -> `pending` -> `available` legs the comment omits; and the unit test `src/state.rs:3291-3368` `a_deletes_quota_place_is_freed_when_the_clock_settles_the_record`, whose last row ("once the terminal record's retention has run out", `PROVISIONING_SPAN + DELETED_RECORD_RETENTION`) expects the record to report `None` after `materialise_due_transitions` — the removal the comment denies.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/ops/get_connection.rs` at lines 144-147 and read the comment above the pass: it names `deleting` -> `deleted` and `updating` -> the state the connection came from, then asserts "Nothing else about the record changes on a read."
2. Open `src/state.rs` at lines 456-482 — the body of `materialise_due_transitions`, the function line 155 of the handler calls: the `while` loop re-arms `owed_progression` for whatever state the record has just become, and the `for id in evicted` loop calls `remove_connection(&id)`, which drops the record and every `activation_keys` / `idempotency_tokens` entry naming it.
3. Open `src/state.rs` at lines 179-189: `owed_progression` maps `requested` -> `pending` -> `available`, the two legs the handler comment does not name.
4. Open `src/state.rs` at lines 438-445: the pass's own doc lists "a newly created connection is accepted and then provisioned" alongside the two transitions the handler comment names — the same function, a different census.
5. Open `src/ops/describe_connection_proposal.rs` at lines 187-190: the sibling reader describes the same pass as settling transitions "and drops records whose retention had run out", contradicting "Nothing else about the record changes on a read" two files over.
6. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: `tests/all/connection_state_progression.rs` passes by polling `GetConnection` through `requested` -> `pending` -> `available`, and `src/state.rs::tests::a_deletes_quota_place_is_freed_when_the_clock_settles_the_record` passes with its final row expecting the record to be gone — both are behaviours the GetConnection comment's enumeration excludes.
