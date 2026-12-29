Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 36f1d11a1e3abba9b5f89899a73fa9ec9ce2f3b7

# The ResourceTags map pair check (key then value, under member "tags") is written twice, in create_stream.rs and tag_stream.rs

_Filed: 2026-12-28T09:54:01Z_
_Operation: CreateStream | Class: maintainability_

> _Note: this issue was identified against the code base at commit `36f1d11a1e3abba9b5f89899a73fa9ec9ce2f3b7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate accepts a `ResourceTags` MAP on exactly two operations — `CreateStream` and `TagStream` — and both handlers judge the map the same way: walk the pairs, ask `crate::state::tag_map_key_violation("tags", key)` first and `crate::state::tag_value_violation("tags", value)` second, and refuse the whole request with `InvalidArgumentException` carrying whichever sentence came back. The two leaf predicates are stated once in `state.rs`, but the COMPOSITION of them — the key-then-value order, the member name the refusal is worded under, and the find-first-violation walk over the map — is written out independently in each handler, so the two copies can drift: a change to the order (which decides WHICH sentence a pair that is bad on both sides gets) or to the member name applied in one handler leaves the other answering differently for the identical map.

This is the one tag rule of the crate that is not stated once. Every neighbouring rule on the same surface is deliberately centralised, with the reason written into its doc comment: `merged_tags_over_ceiling`, `merge_tags`, `remove_tags`, `store_if_changed`, `name_prefix`, `page_bound` and `PageTokenCodec` each say some variant of "Both surfaces this service models … ask THIS function" / "Stated once, so …".

Fix: give `state.rs` one `tag_map_violation(member, pairs)` beside `tag_map_key_violation`, stating the pair walk once, and have both handlers call it. Every response byte and every existing test stays unchanged — the composed answer is identical.

## Evidence

Copy 1 — `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/create_stream.rs:213-216`:

```rust
        if let Some(violation) = input.tags.iter().flatten().find_map(|(key, value)| {
            crate::state::tag_map_key_violation("tags", key)
                .or_else(|| crate::state::tag_value_violation("tags", value))
        }) {
```

Copy 2 — `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/tag_stream.rs:171-174`:

```rust
        if let Some(violation) = input.tags.iter().find_map(|(key, value)| {
            crate::state::tag_map_key_violation("tags", key)
                .or_else(|| crate::state::tag_value_violation("tags", value))
        }) {
```

The only difference is `.flatten()`, because `CreateStream$Tags` is optional and `TagStream$Tags` is `@required` (`OPERATIONS.md:36` and `OPERATIONS.md:187`).

The convention this breaks is stated by the crate itself, for the sibling rule on the very same surface — `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state.rs:743-745`:

```
/// tag member already bounds). Both surfaces this service models — the one keyed on a bare
/// `ResourceARN` and the one keyed on `StreamName`/`StreamARN` — ask THIS function, so the
/// count the two refuse on is the one count, and each keeps its own refusal sentence.
```

and for the two leaf predicates the duplicated code composes — `state.rs:913-915`:

```
/// [`tag_map_key_violation`] is the same rule over the other surface: both ask
/// [`is_tag_key`], so the keys the two tagging halves accept are the same set, and only
/// the WORDING differs, because the position the offending value sat at differs.
```

Test coverage that pins both copies' observable behaviour (so the extraction is verifiable as a no-op):
- `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/stream_tags.rs:1369-1418` — `a_tag_key_outside_the_modeled_character_class_is_refused` drives the SAME offending key through `/tagStream` (line 1375) and `/createStream` (line 1409) and asserts the same `InvalidArgumentException` pattern refusal for both.
- `tests/all/stream_tags.rs:1436-1469` — `a_tag_value_outside_the_modeled_character_class_is_refused` drives the same offending value through `/tagStream` (line 1446) and `/createStream` (line 1464).
- `tests/all/boundary_refusal_wording.rs:333-355` — the `'tags'` length clause on `/createStream` and `/tagStream`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/create_stream.rs` and read lines 213-216.
2. Open `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/ops/tag_stream.rs` and read lines 171-174 — the same find-first walk, the same key-then-value order, the same `"tags"` member name.
3. Note that `grep -n 'tag_map_key_violation|tag_value_violation' services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930` returns these two call sites and nothing else: there is no shared statement of the composed rule, unlike `merged_tags_over_ceiling`/`merge_tags`/`remove_tags`, which both tagging surfaces reach through one function.
4. Compare with `src/state.rs:743-745` and `:913-915`, where the crate states that both tagging surfaces must ask ONE function so the two cannot drift.
5. Change the order (value before key) in one handler only, and observe that `tests/all/stream_tags.rs` would report different refusal sentences for `/tagStream` and `/createStream` on the same pair — the drift the single statement prevents.
