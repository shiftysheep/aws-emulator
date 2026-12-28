Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 5efe5266098f4a72b5a7678e2edb09bc065869b3

# The bandwidth-availability census names "both writers" of a connection's bandwidth while apply_acceptance is a third, and it reaches no availability judgement at all

_Filed: 2026-12-27T16:46:03Z_
_Operation: UpdateConnection | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `5efe5266098f4a72b5a7678e2edb09bc065869b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate factors the "a bandwidth has to be one the Environment currently offers" rule into ONE verdict (`crate::state::bandwidth_availability_violation`) behind ONE refusal mapping (`crate::state::judge_bandwidth_availability` over the `BandwidthRefusal` trait), and then asserts — in the state module, in both calling handlers, and in two test suites — that the rule cannot drift between the operations that write a connection's bandwidth, because there are exactly TWO of them: `CreateConnection` and `UpdateConnection`.

There are three. `crate::state::apply_acceptance` — the state module's own "ONE writer of everything an acceptance decides", reached from `AcceptConnectionProposal` — assigns `stored.connection.bandwidth` directly from the captured proposal, and neither it nor `accept_connection_proposal::judge_against_store` nor the `AcceptConnectionProposal` handler ever calls `judge_bandwidth_availability`. `AcceptConnectionProposal` declares no `BandwidthRefusal` impl at all, unlike its two sibling writers, so the one channel the crate says every bandwidth write travels through has no variant on that operation's error enum.

So the invariant the shared verdict exists to guarantee — "one rule decides which bandwidths a stored connection can hold however it was reached" — is asserted over a writer set the code does not have, and the one writer outside that set writes the member with no judgement whatsoever.

No response changes today: the value `apply_acceptance` assigns is `StoredConnection::proposal.bandwidth`, which `CreateConnection` judged against the same Region's catalog before it was captured, and `environment_catalog` is a pure function of the Region, so the restored size is always still offered. The defect is that the crate's own census of which operations reach the shared bandwidth rule is wrong in the code and baked into two test tables, so a change to the catalog, to `CapturedProposal`, or to which bandwidth an acceptance provisions can be made against "both writers" while a third writes the member unchecked — and the suite written specifically to require the two answers to "agree byte for byte" would pass vacuously for it.

## Evidence

The census in the state module, on the verdict itself — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1295-1304`:
```rust
/// Why `bandwidth` is not one a connection on the Environment `environment_id` names
/// may hold — or `None` when the Environment currently offers it.
///
/// `Environment$bandwidths.available` is "the list of currently available bandwidths",
/// so a bandwidth outside it cannot be allocated on that Environment even when the
/// Environment `supported`s it (which is exactly what `limited` means). Both of this
/// service's bandwidth writers (the create that allocates the first one and the update
/// that allocates a new one on the SAME Environment) judge their input here, so one
/// rule decides which bandwidths a stored connection can hold however it was reached,
```

The same claim, one sentence wider, on the shared refusal mapping — `src/state.rs:1345-1349`:
```rust
/// Judge the `bandwidth` a request would allocate on the Environment `environment_id`,
/// answering `Ok(())` when that Environment currently offers it.
///
/// The ONE judgement every writer of a connection's bandwidth applies, so which
/// bandwidths a stored connection can hold does not depend on which operation reached
/// it: ...
```

The third writer, which reaches neither — `src/state.rs:2216-2232` (`apply_acceptance`, documented as "the ONE writer of everything an acceptance decides"):
```rust
pub fn apply_acceptance(
    stored: &mut StoredConnection,
    input: &AcceptConnectionProposalInput,
    now: Instant,
) {
    stored.connection.attach_point = input.attach_point.clone();
    // The bandwidth the proposal offers, read from the capture the activation key made
    // and not from the record: ...
    stored.connection.bandwidth = stored.proposal.bandwidth.clone();
```

The two writers that DO reach it, each restating the two-writer census:
- `src/ops/create_connection.rs:350-363`: "The bandwidth the connection would be allocated at, judged by the one rule / every writer of a connection's bandwidth uses / (`crate::state::judge_bandwidth_availability`) ... The create that allocates / the first bandwidth is therefore bounded exactly as the update that / re-allocates one is, so neither path can store a value the other would refuse" → `crate::state::judge_bandwidth_availability::<CreateConnectionError>(...)`.
- `src/ops/update_connection.rs:232-247`: "A new bandwidth is allocated on the SAME environment, so it is held to / that environment's currently available set by the one judgement both writers / of a connection's bandwidth apply / (`crate::state::judge_bandwidth_availability`): create and update / cannot drift apart over which bandwidths a connection may hold" → `crate::state::judge_bandwidth_availability::<UpdateConnectionError>(...)`.

The acceptance path, with no bandwidth judgement anywhere: `src/ops/accept_connection_proposal.rs:273-408` (`judge_against_store` judges the proposal, `acceptance_possible_in`, the replay, `judge_tag_write` and `judge_attach_point_in_store` — and nothing about bandwidth) and `src/ops/accept_connection_proposal.rs:452-565` (the handler: `judge_request`, the store verdict, `direct_connect::judge_attach_point`, then `crate::state::apply_acceptance(stored, &input, now)` at line 560). `rg -n 'judge_bandwidth_availability|BandwidthRefusal' services/service-com-amazonaws-interconnect-interconnect/src/ops` matches only `create_connection.rs` and `update_connection.rs`; `accept_connection_proposal.rs` declares `AttachPointValueRefusal`, `AttachPointRefusal`, `TagInputRefusal`, `ActivationKeyRefusal` — and no `BandwidthRefusal`.

The census baked into the test tables, which is what makes it unasserted rather than merely misdocumented:
- `tests/all/bandwidth_availability.rs:3-12`: "//! The ONE availability rule both writers of a connection's bandwidth judge their / //! input with ... whether it is allocated / //! by the create that opens a connection or by the update that moves an existing one / //! onto a new size. Both operations reach the same rule, so these suites drive it / //! through BOTH and require the two answers to agree byte for byte".
- `tests/all/shared_verdicts_travel_in_one_refusal.rs:13-15`: "//! * the bandwidth-availability verdict, reached by both writers of a connection's / //!   bandwidth (`CreateConnection` allocating the first one, `UpdateConnection` / //!   allocating a new one on the same Environment);" — while the same file's other bullet (lines 16-17) correctly names `AcceptConnectionProposal` for the activation-key verdict, so the suite does reach that operation and still drives no bandwidth row through it.

What keeps the behaviour correct today, and must stay unchanged: `src/state.rs:197-219` (`CapturedProposal::of`, which stores `input.bandwidth` of the create that was judged) and `src/state.rs:2940-2979` (`environment_catalog` / `environment_in_region`, a pure function of the Region). Test coverage of the behaviour as implemented: `tests/all/proposal_parameters_are_captured.rs` and `tests/all/accept_connection_proposal.rs` (the acceptance provisions at the captured bandwidth), `tests/all/bandwidth_availability.rs` and `tests/all/shared_verdicts_travel_in_one_refusal.rs` (the create/update halves of the rule).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 1295-1304 and 1345-1349 and read the two statements of the bandwidth rule's writer set: "Both of this service's bandwidth writers (the create ... and the update ...)" and "The ONE judgement every writer of a connection's bandwidth applies".
2. Open the same file at lines 2216-2232 and read `apply_acceptance`, the state module's "ONE writer of everything an acceptance decides": line 2232 assigns `stored.connection.bandwidth = stored.proposal.bandwidth.clone();`.
3. Run `rg -n 'judge_bandwidth_availability|BandwidthRefusal' services/service-com-amazonaws-interconnect-interconnect/src` and observe the only handler call sites are `src/ops/create_connection.rs:359` and `src/ops/update_connection.rs:243`, and the only `impl ... BandwidthRefusal` blocks are on `CreateConnectionError` and `UpdateConnectionError` — `accept_connection_proposal.rs` has neither, so the third writer has no variant of the shared channel at all.
4. Read `src/ops/accept_connection_proposal.rs:273-408` (`judge_against_store`) and `452-565` (the handler): the proposal, the acceptable states, the replay, the tag set and both halves of the attach point are judged; the bandwidth the acceptance writes is judged nowhere.
5. Open `tests/all/bandwidth_availability.rs` at lines 3-12 and `tests/all/shared_verdicts_travel_in_one_refusal.rs` at lines 13-15: both tables are written over `CreateConnection` and `UpdateConnection` only, so the no-drift guarantee is unasserted for the third writer — even though the second suite already drives `AcceptConnectionProposal` for its other verdict (lines 16-17).
6. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every suite passes, because `CapturedProposal` holds a size the create already judged against a catalog that is a pure function of the Region (`src/state.rs:2940-2979`) — the defect is that the crate's own census of which operations the shared bandwidth rule covers disagrees with the crate's own code.
