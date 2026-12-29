Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 377767450de5ffb06deb4260097befd835c1e553

# The connections store's own field doc says it holds "at most MAX_CONNECTIONS entries" while the crate bounds it at MAX_STORED_RECORDS (= MAX_CONNECTIONS * 2) — the bound its two sibling index docs and an existing test both rely on

_Filed: 2026-12-28T13:25:28Z_
_Operation: CreateConnection | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `377767450de5ffb06deb4260097befd835c1e553`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate bounds the connection store by TWO different counts, deliberately: `MAX_CONNECTIONS` is the account's live-connection quota (`held_connection_count`, which excludes only the terminal `deleted` state), and `MAX_STORED_RECORDS = MAX_CONNECTIONS * 2` is how many RECORDS the map holds "live and terminal together". `CreateConnection` is the only writer that grows the map, and the eviction it runs before every insert (`make_room_for_one`) enforces the second number, not the first.

The doc on the `connections` field itself states the first number as the map's bound: "At most [`MAX_CONNECTIONS`] entries." That contradicts, inside the very same struct definition:

* the doc on `idempotency_tokens`, 8 lines below, which says "Every entry names a connection in `connections` … so this map is bounded by [`MAX_STORED_RECORDS`] however many tokens a caller invents";
* the doc on `activation_keys`, 16 lines below, which says "One entry per stored connection, dropped with it, so it is bounded by [`MAX_STORED_RECORDS`] too";
* the doc on `drop_dangling_index_entries`, which spells out the derivation the two above depend on — "every entry … names a connection in `connections`, and **that map holds at most [`MAX_STORED_RECORDS`] records**";
* `make_room_for_one`'s own body and doc, which evict only "while the store is at [`MAX_STORED_RECORDS`]".

So three of the four statements about the same map say MAX_STORED_RECORDS and one says MAX_CONNECTIONS, and the number the code enforces is twice the number the field's own doc gives. A caller that creates 200 connections, deletes them, waits out `PROVISIONING_SPAN` so the clock settles each into `deleted`, and then creates 200 more leaves `connections` holding 400 records — twice what the field doc asserts and exactly what `MAX_STORED_RECORDS` permits. An existing integration test asserts that excess directly (`records >= MAX_CONNECTIONS` for a store at the quota with a terminal record still in it), so the implemented behaviour is the MAX_STORED_RECORDS one and the field doc is the outlier.

No response changes today — nothing a caller observes depends on the sentence. The defect is that the one doc a reviewer reads first when asking "how large can this map get?" gives half the real bound, and the bound it gives is the one the two index docs beside it explicitly derive their own bound from; a change made against "at most MAX_CONNECTIONS entries" would silently invalidate the index-boundedness argument that rests on the other number.

## Evidence

The field doc that states the wrong bound — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:373-381`:
```rust
    /// The live connections, keyed by `id`, each record carrying the Region it
    /// belongs to: an operation reaches them through [`Self::connection_in`] /
    /// [`Self::connections_in`], so one Region's endpoint never answers for
    /// another's connections. A deleted connection is kept in the
    /// `deleted` state rather than dropped straight away, so a later
    /// `GetConnection` reports the terminal state instead of refusing the read — and is
    /// evicted once [`DELETED_RECORD_RETENTION`] has elapsed. At most
    /// [`MAX_CONNECTIONS`] entries.
    pub connections: BTreeMap<String, StoredConnection>,
```

The next field in the SAME struct, whose own bound is derived from that map holding `MAX_STORED_RECORDS` — `src/state.rs:382-393`:
```rust
    /// `(Region, clientToken)` -> what that token created, so a retried
    /// `CreateConnection` replays the first outcome instead of allocating a second
    /// connection, ... Every
    /// entry names a connection in `connections`, and a dangling one is dropped on
    /// the next operation, so this map is bounded by [`MAX_STORED_RECORDS`] however
    /// many tokens a caller invents.
    pub idempotency_tokens: BTreeMap<(String, String), IdempotentCreate>,
```
and the one after it — `src/state.rs:394-400`:
```rust
    /// `activationKey` -> connection id: the reverse index
    /// ... One entry per stored connection, dropped with it,
    /// so it is bounded by [`MAX_STORED_RECORDS`] too. ...
    pub activation_keys: BTreeMap<String, String>,
```

The derivation spelled out, flatly contradicting the field doc — `src/state.rs:499-507`:
```rust
    /// Drop any index entry whose connection is no longer stored.
    ///
    /// This is what BOUNDS the two side indexes: every entry in `activation_keys`
    /// and `idempotency_tokens` names a connection in `connections`, and that map
    /// holds at most [`MAX_STORED_RECORDS`] records, so neither index can grow past
    /// that however many `clientToken`s a caller invents. ...
    pub fn drop_dangling_index_entries(&mut self) {
```

The code that enforces the bound, which is the one `CreateConnection` calls before every insert — `src/state.rs:654-661`:
```rust
    /// Make room for one more record: while the store is at [`MAX_STORED_RECORDS`],
    /// drop the terminal record whose retention expires first ...
    pub fn make_room_for_one(&mut self) {
        while self.connections.len() >= MAX_STORED_RECORDS {
```
reached from `src/ops/create_connection.rs:622-629`:
```rust
        // Keep the record count bounded as well as the live-connection count: at
        // the store's cap the oldest terminal record leaves to make room ...
        store.make_room_for_one();
        store.connections.insert(
```

The two constants, which are not the same number — `src/state.rs:128` and `src/state.rs:130-137`:
```rust
pub const MAX_CONNECTIONS: usize = 200;
```
```rust
/// The most records the store holds at once, live and terminal together.
///
/// The quota above counts only live connections, so without a second bound a
/// create-and-delete loop could hold arbitrarily many `deleted` records until
/// their retention elapsed. ...
pub const MAX_STORED_RECORDS: usize = MAX_CONNECTIONS * 2;
```

An existing test that asserts the map DOES exceed `MAX_CONNECTIONS` entries — `tests/all/held_resource_predicate_is_shared.rs:599-617`:
```rust
        // What the STORE holds, counted independently of either site: the terminal record
        // is still a record and is no longer a resource ...
        let expected_resources = if row.record.terminal() {
            MAX_CONNECTIONS - 1
        } else {
            MAX_CONNECTIONS
        };
        let (resources, records) = counts(&router).await;
        ...
        assert!(
            records >= MAX_CONNECTIONS,
            "case {case:?}: expected every record to stay listed, got {records} records for \
             {resources} resources"
        );
```

Test coverage of the behaviour as implemented, which must stay unchanged: `tests/all/held_resource_predicate_is_shared.rs` (resources vs records at the quota), `tests/all/connection_lifecycle.rs:826-876` (the quota count at `MAX_CONNECTIONS`), and the unit tests `src/state.rs::tests::every_state_but_the_terminal_one_is_a_resource_the_account_holds` and `::a_deletes_quota_place_is_freed_when_the_clock_settles_the_record`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 373-381 and read the last sentence of the `connections` field doc: "At most [`MAX_CONNECTIONS`] entries."
2. Read the next two fields of the same struct (lines 382-393 and 394-400): both state they are "bounded by [`MAX_STORED_RECORDS`]" precisely because every entry names a connection in `connections`.
3. Open the same file at lines 499-507 and read `drop_dangling_index_entries`' doc: "every entry in `activation_keys` and `idempotency_tokens` names a connection in `connections`, and that map holds at most [`MAX_STORED_RECORDS`] records" — the same map, the other number.
4. Open lines 654-661 and confirm the code: `make_room_for_one` evicts only `while self.connections.len() >= MAX_STORED_RECORDS`, and it is the one eviction `src/ops/create_connection.rs:628` runs before each insert — nothing anywhere caps `connections.len()` at `MAX_CONNECTIONS`.
5. Compare the constants at lines 128 and 137: `MAX_CONNECTIONS = 200`, `MAX_STORED_RECORDS = MAX_CONNECTIONS * 2` — the enforced bound is twice the documented one.
6. Reproduce the excess against a running emulator: call `CreateConnection` 200 times (the account quota), `DeleteConnection` on each, wait out `PROVISIONING_SPAN` so the clock settles every record into `deleted` (and less than `DELETED_RECORD_RETENTION`, so none has been evicted), then create 200 more. `ListConnections` reports the 200 live ones while the store holds 400 `StoredConnection` records — double what the field doc asserts.
7. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: everything passes, and `tests/all/held_resource_predicate_is_shared.rs:613-617` asserts `records >= MAX_CONNECTIONS` for the store — i.e. an existing test pins the opposite of the field doc's sentence.
