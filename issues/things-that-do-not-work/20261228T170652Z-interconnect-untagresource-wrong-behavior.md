Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 52c15b92ccaa9636a45a8b31f29775b430d8a46c

# The "every operation that writes a connection through the one Region-scoped mutable lookup" census names three operations, while the two ARN-addressed tag writers reach that very lookup

_Filed: 2026-12-28T17:06:52Z_
_Operation: UntagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `52c15b92ccaa9636a45a8b31f29775b430d8a46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate funnels every write to a stored connection through ONE Region-scoped mutable resolution, `ComAmazonawsInterconnectInterconnectState::connection_in_mut`, and then states the no-drift guarantee over an enumeration of the operations that reach it. That enumeration is stale in two places: it names `UpdateConnection`, `DeleteConnection` and `AcceptConnectionProposal`, and omits `UntagResource` and `TagResource`, which also mutate the connection they name (its tag set) and also resolve it through `connection_in_mut` — by way of `connection_for_arn_mut` -> `connection_in_for_arn_mut`, whose body calls `self.connection_in_mut(region, id)`.

1. `src/ops/update_connection.rs` calls `connection_in_mut` "the store's ONE resolution for the operations that mutate the record they resolve" and parenthesises the set as "which `DeleteConnection` and `AcceptConnectionProposal` resolve through too", concluding that "a later change to that resolution reaches every writer at once". Five operations depend on it, not three.

2. The suite written specifically to drive that resolution, `tests/all/mutable_connection_lookup_is_shared.rs`, states in its header that it drives the one resolution "through EVERY operation that writes a connection through it — `UpdateConnection` (in both of the members it changes), `DeleteConnection` and `AcceptConnectionProposal`", its `Mutation` enum is documented as "every operation of this service that resolves the record it mutates through the one Region-scoped mutable lookup", and its anti-vacuity guard asserts `rows.len() == REGIONS.len() * MUTATIONS.len()` — a guard that cannot notice an operation missing from `MUTATIONS` in the first place. Neither tag writer appears in any row.

No response changes today: the Region scoping does hold for both tag writers (they go through the same lookup, with the additional `exists_as_resource` filter), and their cross-Region refusals are covered by a different suite, `tests/all/arn_scope_is_relative_to_the_request.rs`. The defect is that the crate's own census of which writers the shared resolution covers disagrees with the crate's own code, so a change to `connection_in_mut` or to `visible_in` can be reasoned about and reviewed against "UpdateConnection, DeleteConnection and AcceptConnectionProposal" while two further writers ride on it — and the suite that exists to catch a writer dropping out of the set is the one that never had them.

## Evidence

The handler census — `services/service-com-amazonaws-interconnect-interconnect/src/ops/update_connection.rs:185-191`:
```rust
        // Scoped to the Region this request was signed for by the store's ONE
        // resolution for the operations that mutate the record they resolve
        // (`connection_in_mut`, which `DeleteConnection` and
        // `AcceptConnectionProposal` resolve through too): a connection created
        // through another Region's endpoint is not one this endpoint can update, and
        // a later change to that resolution reaches every writer at once.
        let Some(stored) = store.connection_in_mut(&region, &input.identifier) else {
```

The suite census — `tests/all/mutable_connection_lookup_is_shared.rs:20-22`:
```rust
//! through EVERY operation that writes a connection through it — `UpdateConnection` (in
//! both of the members it changes), `DeleteConnection` and `AcceptConnectionProposal`.
```
...and the table it builds — `tests/all/mutable_connection_lookup_is_shared.rs:140-160`:
```rust
/// The write a row makes on its connection: every operation of this service that
/// resolves the record it mutates through the one Region-scoped mutable lookup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutation {
    /// `UpdateConnection` changing the description.
    Rename,
    /// `UpdateConnection` changing the bandwidth.
    Rebandwidth,
    /// `DeleteConnection`: the teardown.
    Teardown,
    /// `AcceptConnectionProposal`, which addresses the record by `activationKey`.
    Acceptance,
}

/// Every mutation, so a row is built for each one in each Region.
const MUTATIONS: [Mutation; 4] = [
    Mutation::Rename,
    Mutation::Rebandwidth,
    Mutation::Teardown,
    Mutation::Acceptance,
];
```
...whose guard cannot catch the omission — `tests/all/mutable_connection_lookup_is_shared.rs:638-645`:
```rust
    // The table spans every mutating operation in every Region, so one quietly dropping
    // out of it fails here rather than passing vacuously.
    assert_eq!(
        rows.len(),
        REGIONS.len() * MUTATIONS.len(),
        "case \"the mutation table\": expected every mutation in every Region, got {} rows",
        rows.len()
    );
```

The omitted writer, which mutates the connection it resolves — `src/ops/untag_resource.rs:253-264`:
```rust
        let stored = crate::state::connection_for_arn_mut::<UntagResourceError>(
            &mut guard,
            &region,
            &input.arn,
        )?;
...
        crate::state::untag_tags(&mut stored.connection.tags, &input.tag_keys);
```
(and its sibling `src/ops/tag_resource.rs:253-276`, which ends in `crate::state::merge_tags(&mut stored.connection.tags, Some(&input.tags));`).

...reaching the very lookup the census is stated over — `src/state.rs:1926-1934`:
```rust
pub fn connection_for_arn_mut<'store, E: ArnResourceRefusal>(
    store: &'store mut ComAmazonawsInterconnectInterconnectState,
    region: &str,
    arn: &str,
) -> Result<&'store mut StoredConnection, E> {
    store
        .connection_in_for_arn_mut(region, arn)
        .ok_or_else(|| E::arn_resource_absent(arn_resource_absent_message()))
}
```
...and `src/state.rs:629-637`:
```rust
    pub fn connection_in_for_arn_mut(
        &mut self,
        region: &str,
        arn: &str,
    ) -> Option<&mut StoredConnection> {
        let id = connection_id_from_arn(arn)?;
        self.connection_in_mut(region, id)
            .filter(|stored| exists_as_resource(stored))
    }
```

The state module's own description of that lookup, which is written for "the operations that MUTATE the record they resolve" without naming them — `src/state.rs:575-585`:
```rust
    /// [`Self::connection_in`] for the operations that MUTATE the record they
    /// resolve, scoping the store by the same predicate.
    pub fn connection_in_mut(
```

The coverage that does exist for the two omitted writers, in a different suite and therefore outside the shared-resolution table — `tests/all/arn_scope_is_relative_to_the_request.rs:6-14`:
```rust
//! RULE under test: the Region an ARN-addressed operation resolves its `arn` in is the
//! Region of the REQUEST it arrived on, never the Region segment the ARN spells ...
//! so one and the same connection is reached through its own Region's endpoint however
//! its ARN spells the Region, and through every other Region's endpoint its id
//! resolves to nothing: the two tag WRITES answer this service's own client fault and
//! the `@readonly` LISTING answers the empty tag set ...
```

Tests that pin the behaviour as implemented and must stay unchanged: `tests/all/mutable_connection_lookup_is_shared.rs`, `tests/all/arn_scope_is_relative_to_the_request.rs`, `tests/all/arn_region_segment_is_not_a_scope.rs`, `tests/all/resource_tags.rs` and `tests/all/region_scoped_connections.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/ops/update_connection.rs` at lines 185-191 and read the census: `connection_in_mut` is "the store's ONE resolution for the operations that mutate the record they resolve", named as `DeleteConnection` and `AcceptConnectionProposal` besides this handler, with the guarantee that "a later change to that resolution reaches every writer at once".
2. Open `tests/all/mutable_connection_lookup_is_shared.rs` at lines 20-22 and 140-160: the suite claims to drive the resolution "through EVERY operation that writes a connection through it" and enumerates exactly `UpdateConnection` (twice), `DeleteConnection` and `AcceptConnectionProposal`.
3. Grep the crate for the writers that reach the same lookup: `rg -n 'connection_in_mut|connection_for_arn_mut' services/service-com-amazonaws-interconnect-interconnect/src` — `update_connection.rs:191`, `delete_connection.rs:159`, `accept_connection_proposal.rs:536`, plus `tag_resource.rs:253` and `untag_resource.rs:253` through `crate::state::connection_for_arn_mut`.
4. Follow that call: `src/state.rs:1926-1934` (`connection_for_arn_mut` -> `connection_in_for_arn_mut`) and `src/state.rs:629-637` (`connection_in_for_arn_mut` -> `self.connection_in_mut(region, id)`). Both tag writers resolve the record they mutate through the very lookup the census is stated over — five operations, not three.
5. Confirm they WRITE the record they resolved: `src/ops/untag_resource.rs:264` (`untag_tags(&mut stored.connection.tags, &input.tag_keys)`) and `src/ops/tag_resource.rs:276` (`merge_tags(&mut stored.connection.tags, Some(&input.tags))`).
6. Open the suite's anti-vacuity guard at lines 638-645: it asserts `rows.len() == REGIONS.len() * MUTATIONS.len()`, so an operation that was never in `MUTATIONS` cannot make it fail — the guard protects only the three operations already listed.
7. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: everything passes, because the Region scoping does hold for the two omitted writers (covered separately by `tests/all/arn_scope_is_relative_to_the_request.rs`); only the census that states which writers the shared resolution covers is wrong.
