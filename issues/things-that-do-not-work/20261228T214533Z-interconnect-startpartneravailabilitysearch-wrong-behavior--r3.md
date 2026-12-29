Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 8b6126ba3415d1164ff04c11c66e6579fc1f60b3

# The shared replay judgement is documented at three sites as the one judgement "every @idempotencyToken of this service/crate is decided by", while three of this service's five @idempotencyToken operations never reach it and each says so in its own comment

_Filed: 2026-12-28T21:45:33Z_
_Operation: StartPartnerAvailabilitySearch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `8b6126ba3415d1164ff04c11c66e6579fc1f60b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate factors the `clientToken` branch into ONE judgement, `crate::state::judge_idempotent_replay` over the `IdempotentReplayRefusal` trait, and then asserts the no-drift guarantee around it. The guarantee is stated in two incompatible scopings inside the same doc block and the same handlers:

1. The NARROW, correct scoping — the one the trait doc, the function's own summary line and the crate's own cross-operation suite use — is "an ALLOCATING operation": `state.rs:1508` ("an allocating operation supplies only this"), `state.rs:1542` ("Judge the `client_token` an allocating request carried"), and `tests/all/idempotent_replay_is_one_judgement.rs:3-21` ("ONE judgement answers the `@idempotencyToken` of EVERY allocating Interconnect operation … the two allocating operations (`CreateConnection`, `StartPartnerAvailabilitySearch`)"). That is exactly the set of callers: `src/ops/create_connection.rs:322` and `src/ops/start_partner_availability_search.rs:214` are the only two call sites in the crate.

2. The UNIVERSAL scoping, asserted at three sites, is "every `@idempotencyToken` of this service / of this crate": `src/state.rs:1548-1550`, `src/ops/create_connection.rs:316-318` and `src/ops/start_partner_availability_search.rs:208-211`. This service binds FIVE operations carrying a `clientToken` marked `@idempotencyToken` — AcceptConnectionProposal, CreateConnection, UpdateConnection, DeleteConnection, StartPartnerAvailabilitySearch (OPERATIONS.md:29, 56, 75, 89, 96) — and three of them never reach the judgement at all. Each of those three carries its OWN comment stating the opposite of the universal claim: `delete_connection.rs:190-192`, `update_connection.rs:252-253` and `accept_connection_proposal.rs:437-438` each begin "`clientToken` needs no replay index …", and none of the three handler bodies so much as reads `input.client_token` (a grep for `client_token` in `src/ops` matches those three operations only in their generated input structs).

No response changes today: the three non-allocating operations are idempotent by construction (a repeated delete is a no-op on the terminal/transient state, a repeated update assigns what the record already holds, a repeated acceptance is judged against `StoredConnection::accepted_proposal`), so nothing a caller sends is answered wrongly. The defect is that the invariant the shared judgement exists to buy — "neither the direction the branch over a resolved token takes nor the class a resolved-but-different token is refused in depends on which operation the repeat was made on" — is asserted over a member set (five operations) that is nearly 2.5x the set that actually reaches it (two), while the neighbouring sentences in the same doc block, and the suite written to pin the rule, state the correct, narrower set. A maintainer reading `state.rs:1548` is told that a `clientToken` sent to DeleteConnection, UpdateConnection or AcceptConnectionProposal is decided by this judgement; reading nine lines up, or the suite, they are told it is only for allocating operations.

## Evidence

The universal claim, in the state module — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1542-1556`:
```rust
/// Judge the `client_token` an allocating request carried, answering what the call is to
/// do with it: `Ok(Some(..))` to replay the resource the token already allocated,
/// `Ok(None)` when the token names nothing — no token at all included — so the call goes
/// on and allocates, and `Err` when it names a resource allocated for a different
/// request.
///
/// The ONE judgement every `@idempotencyToken` of this service is decided by, so neither
/// the direction the branch over a resolved token takes nor the class a resolved-but-
/// different token is refused in depends on which operation the repeat was made on.
```
(note the same block's own narrower scoping on its first line, "an allocating request", and on the trait at `src/state.rs:1506-1510`: "…lives once — in [`judge_idempotent_replay`] — and an allocating operation supplies only this".)

The same universal claim restated by the two callers — `src/ops/start_partner_availability_search.rs:208-213`:
```rust
        // The BRANCH over what the token resolved to — replay, refuse, or nothing
        // resolved so go on and allocate — is the one judgement every
        // `@idempotencyToken` of this crate is decided by
        // (`crate::state::judge_idempotent_replay`), so this handler supplies only its
        // own resolution, the members it compares a repeat on, the sentence a mismatch
        // is worded with and which variant of its own channel that refusal travels in.
```
and `src/ops/create_connection.rs:316-321`:
```rust
    // The BRANCH over what the token resolved to — replay, refuse, or nothing resolved
    // so go on and allocate — is the one judgement every `@idempotencyToken` of this
    // crate is decided by (`crate::state::judge_idempotent_replay`), so this handler
    // supplies only its own resolution, the members it compares a repeat on, the
    // sentence a mismatch is worded with and which variant of its own channel that
    // refusal travels in.
```

The three operations that carry the trait and refuse the claim in their own words:
- `src/ops/delete_connection.rs:190-192`:
```rust
        // `clientToken` needs no replay index: the branch above makes a repeated
        // delete a no-op that returns the same record, which is what the
        // @idempotent/@idempotencyToken pair asks for here.
```
- `src/ops/update_connection.rs:252-254`:
```rust
        // `clientToken` needs no replay index of its own: this update is idempotent by
        // construction, because it allocates no resource — each supplied member is
        // assigned its requested value, ...
```
- `src/ops/accept_connection_proposal.rs:437-440`:
```rust
    /// `clientToken` needs no replay index of its own: this acceptance makes no new
    /// resource — it accepts the one proposal the key names — so the proposal itself is
    /// what a repeat is keyed by, and what the ACCEPTANCE asked for is recorded beside
    /// the record it wrote (`crate::state::IdempotentAcceptance`).
```

The model's member set the universal claim quantifies over — `services/service-com-amazonaws-interconnect-interconnect/OPERATIONS.md:29,56,75,89,96`:
```
## AcceptConnectionProposal
- **Input:** `attachPoint` …, `clientToken` (string, @idempotencyToken)
## StartPartnerAvailabilitySearch
- **Input:** `address` …, `clientToken` (string, @idempotencyToken)
## CreateConnection
- **Input:** … `clientToken` (string, @idempotencyToken)
## UpdateConnection
- **Input:** `identifier` …, `clientToken` (string, @idempotencyToken)
## DeleteConnection
- **Input:** `identifier` …, `clientToken` (string, @idempotencyToken)
```
(`smithy_query(query="operation", operation="DeleteConnection,UpdateConnection,StartPartnerAvailabilitySearch")` confirms `"clientToken": {"target": "String", "idempotencyToken": true}` on each.)

The crate's own honest census of the same rule, which must stay as it is — `tests/all/idempotent_replay_is_one_judgement.rs:3-4` and `:16-21`:
```rust
//! ONE judgement answers the `@idempotencyToken` of EVERY allocating Interconnect
//! operation.
...
//! That is what the shared judgement in this crate's `state` module buys: the two
//! allocating operations (`CreateConnection`, `StartPartnerAvailabilitySearch`) each
//! supply only their own resolution, ...
```

Test coverage of the behaviour as implemented, which must stay unchanged: `tests/all/idempotent_replay_is_one_judgement.rs` (the two allocating operations through the one judgement), `tests/all/create_connection_client_token_replay.rs`, `tests/all/partner_availability_search.rs:776` (`a_repeated_start_under_one_client_token_starts_one_search`), `tests/all/update_connection_idempotent_retry.rs` and `tests/all/acceptance_replay_is_judged_on_the_request.rs` (the structural idempotence of the three operations that reach no replay index).

## Steps to Reproduce

1. Read `services/service-com-amazonaws-interconnect-interconnect/OPERATIONS.md` (or run `smithy_query(query="operation", operation="AcceptConnectionProposal,CreateConnection,UpdateConnection,DeleteConnection,StartPartnerAvailabilitySearch")`) and count the operations whose `clientToken` carries `@idempotencyToken`: five.
2. Open `src/state.rs` at lines 1542-1550 and read the doc on `judge_idempotent_replay`: its summary line scopes it to "an allocating request", and three lines later it is "The ONE judgement every `@idempotencyToken` of this service is decided by".
3. Run `rg -n 'judge_idempotent_replay' services/service-com-amazonaws-interconnect-interconnect/src/ops`: exactly two call sites — `create_connection.rs:322` and `start_partner_availability_search.rs:214` — i.e. two of the five operations.
4. Open `src/ops/create_connection.rs:316-321` and `src/ops/start_partner_availability_search.rs:208-213`: both handlers restate the universal claim ("the one judgement every `@idempotencyToken` of this crate is decided by").
5. Open `src/ops/delete_connection.rs:190-192`, `src/ops/update_connection.rs:252-254` and `src/ops/accept_connection_proposal.rs:437-440`: each of the three remaining `@idempotencyToken` operations states in its own comment that it needs no replay index, and `rg -n 'input.client_token' src/ops` shows none of the three handler bodies reads the member at all.
6. Open `tests/all/idempotent_replay_is_one_judgement.rs:3-21`: the suite written to pin the rule scopes it to "EVERY allocating Interconnect operation … the two allocating operations", the opposite scoping from the three doc sentences above.
7. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every suite passes — the three operations are idempotent by construction — so the defect is only that the crate states the shared judgement's reach over five operations in three places and over two in three others.
