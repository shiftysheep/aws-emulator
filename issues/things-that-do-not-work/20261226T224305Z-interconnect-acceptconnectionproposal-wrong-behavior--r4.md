Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: d8e49e74f00977a49d3e7ec131c102e6150b170a

# The tag-rule censuses in state.rs name two writers and three tagging paths, while AcceptConnectionProposal is a third writer and a fourth path reaching the very same judgements

_Filed: 2026-12-26T22:43:05Z_
_Operation: AcceptConnectionProposal | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d8e49e74f00977a49d3e7ec131c102e6150b170a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate factors every tag rule into one judgement in `state.rs` (`tag_write_violation` over `reserved_tag_key_violation` / `tag_length_violation` / `merged_tag_count`, reached through `judge_tag_write` and `judge_tag_keys`) and then asserts, in each function's own doc, WHICH paths of the service reach it — because that enumeration is what the no-drift guarantee is stated over.

Both censuses are stale: they omit `AcceptConnectionProposal`, which the crate itself treats as a tag writer.

1. `tag_write_violation`'s doc says "Both of this service's tag writers (tag-on-create and the tagging operation) judge their input here, so one rule decides what a stored tag set can be however it was reached" — TWO writers. Three operations actually call `judge_tag_write`: `CreateConnection` (one site), `TagResource` (two sites) and `AcceptConnectionProposal` (two sites). The acceptance is a genuine writer of a connection's tag set, not merely a reader: `apply_acceptance` merges the request's tags onto the record through `merge_tags`.

2. `reserved_tag_key_violation`'s doc enumerates the paths that keep the `aws:` reservation: "Every tagging path judges its keys here — tag-on-create, the tagging operation and the untagging one" — THREE paths. Four reach it: `CreateConnection`, `TagResource` and `AcceptConnectionProposal` through `judge_tag_write`, and `UntagResource` through `judge_tag_keys`.

3. The same undercount appears on the bandwidth rule beside it: `bandwidth_availability_violation`'s doc says "Both of this service's bandwidth writers (the create that allocates the first one and the update that allocates a new one on the SAME Environment) judge their input here, so one rule decides which bandwidths a stored connection can hold however it was reached" — while `apply_acceptance` also assigns `stored.connection.bandwidth` and reaches no such judgement. (No behavioural impact there either: the value it writes is the capture the create's own judgement already passed.)

No response changes today — the acceptance does call `judge_tag_write` on both the request alone and the merged set, so the reservation, the lengths and the entry-count bound all hold for it. The defect is that the crate's own census of which paths the shared rule covers now disagrees with the crate's own code, so a future change to `tag_write_violation`, `reserved_tag_key_violation` or `judge_tag_write` can be reasoned about and reviewed against "both writers" / "three tagging paths" while three writers and four paths depend on it — and the acceptance is exactly the caller a reviewer would not think to re-check.

## Evidence

Census 1, two writers — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1950-1952`:
```rust
/// Both of this service's tag writers (tag-on-create and the tagging operation) judge
/// their input here, so one rule decides what a stored tag set can be however it was
/// reached: every entry inside the lengths the model gives `TagKey` and `TagValue`,
```

Census 2, three tagging paths — `src/state.rs:1871-1873`:
```rust
/// Every tagging path judges its keys here — tag-on-create, the tagging operation and
/// the untagging one — so the reservation holds however a key reached the request, and
/// a refused call writes nothing.
```

The omitted caller, which reaches BOTH of those functions twice — `src/ops/accept_connection_proposal.rs:237` and `:375-378`:
```rust
    crate::state::judge_tag_write::<AcceptConnectionProposalError>(None, input.tags.as_ref())?;
```
```rust
    crate::state::judge_tag_write::<AcceptConnectionProposalError>(
        connection.tags.as_ref(),
        input.tags.as_ref(),
    )?;
```

...and which WRITES the tag set, so it is a writer and not a reader — `src/state.rs:2236-2239` (`apply_acceptance`):
```rust
    // The tags the acceptance carries are written by the one rule every writer of a
    // tag set here follows ([`merge_tags`]): merge, never replace, and "no tags" keeps
    // its single representation in the store when the request carries none.
    merge_tags(&mut stored.connection.tags, input.tags.as_ref());
```

The crate's OWN classification of the acceptance, which names the very two operations state.rs:1950 enumerates as its SIBLING tag writers — `src/ops/accept_connection_proposal.rs:205-209`:
```rust
/// already accepted". The same ordering both
/// sibling tag writers of this crate (`TagResource`, `UntagResource`) and the sibling
/// reader of this union (`ListConnections`) apply, through the same three rules
/// (`crate::state::judge_activation_key`,
/// `crate::state::judge_tag_write`, `crate::state::judge_attach_point_value`).
```

The third call sites the censuses do name, for completeness — `src/ops/create_connection.rs:244` (`crate::state::judge_tag_write::<CreateConnectionError>(None, input.tags.as_ref())?;`), `src/ops/tag_resource.rs:236` and `:265-268`, `src/ops/untag_resource.rs:234-236` (`crate::state::judge_tag_keys::<UntagResourceError>(...)`).

The same shape on the bandwidth rule — `src/state.rs:1300-1303`:
```rust
/// Environment `supported`s it (which is exactly what `limited` means). Both of this
/// service's bandwidth writers (the create that allocates the first one and the update
/// that allocates a new one on the SAME Environment) judge their input here, so one
/// rule decides which bandwidths a stored connection can hold however it was reached,
```
...against the third assignment of that member — `src/state.rs:2232`:
```rust
    stored.connection.bandwidth = stored.proposal.bandwidth.clone();
```

Test coverage that pins the behaviour (and must stay unchanged): `tests/all/tag_input_refusal_is_shared.rs`, `tests/all/tag_merge_is_shared.rs`, `tests/all/reserved_tag_keys.rs`, `tests/all/tag_set_has_one_representation.rs`, `tests/all/resource_tags.rs` and `tests/all/accept_connection_proposal.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 1950-1952 and read `tag_write_violation`'s doc: the no-drift guarantee is stated over "Both of this service's tag writers (tag-on-create and the tagging operation)".
2. Open the same file at lines 1871-1873 and read `reserved_tag_key_violation`'s doc: "Every tagging path judges its keys here — tag-on-create, the tagging operation and the untagging one".
3. Grep the crate for the callers: `rg 'judge_tag_write|judge_tag_keys' services/service-com-amazonaws-interconnect-interconnect/src/ops` — `create_connection.rs:244`, `tag_resource.rs:236` and `:265`, `untag_resource.rs:234`, and `accept_connection_proposal.rs:237` and `:375`. That is three operations through `judge_tag_write` and four through `reserved_tag_key_violation`, not two and three.
4. Confirm the acceptance is a WRITER and not a reader: `src/state.rs:2236-2239`, where `apply_acceptance` calls `merge_tags(&mut stored.connection.tags, input.tags.as_ref())`.
5. Confirm the crate itself classifies it that way: `src/ops/accept_connection_proposal.rs:205-209` calls `TagResource` and `UntagResource` its "sibling tag writers" — exactly the set state.rs:1950 enumerates without it.
6. Repeat for the bandwidth rule: `src/state.rs:1300-1303` names two bandwidth writers, while `src/state.rs:2232` (`apply_acceptance`) is a third assignment of `connection.bandwidth` that reaches no `judge_bandwidth_availability`.
7. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every tag suite passes, because the guarantee does hold for the acceptance — only the census that states it is stale.
