Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 22069bf84d653013bc4b371c8c64b7b9b17f44b3

# The crate gives two incompatible accounts of which tag-map constraints the boundary walk reaches: validation.rs claims the tag KEY, while three other sites say it never sees one and a test says the tag VALUE never reaches a handler at all

_Filed: 2026-12-27T07:18:00Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `22069bf84d653013bc4b371c8c64b7b9b17f44b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states exactly once, in `src/service/validation.rs`, how a request the framework refused before any handler ran is worded, and its module header enumerates which constrained members that one formatter covers — explicitly including "the constraints of a tag key or value alike". Three other sites in the same crate state the opposite for the KEY half: the boundary validator does not reach a MAP's keys, which is the stated reason `crate::state::tag_length_violation` exists and words a tag-key length refusal with a completely different sentence (`Unable to process request: a tag key must be between 1 and 128 characters long, and one of length N is not`) instead of validation.rs's envelope (`1 validation error detected: Value at '<path>' failed to satisfy constraint: Member must have length greater than or equal to 1`). A tag key outside `TagKey`'s `@length(min: 1, max: 128)` therefore cannot reach validation.rs's formatter at all, so that half of its census is false.

The VALUE half is the mirror image. `tag_length_violation` carries a live branch that refuses a tag value outside `TagValue`'s `@length(min: 0, max: 256)` and words it in the handler's own sentence, while the crate's own request-fault suite states that "the boundary validator holds a map's values to their target's constraints, so one past `TagValue`'s length never reaches a handler at all" — and deliberately drives no row for it. Exactly one of these two statements can be true, and either way the crate is wrong about itself: if the suite is right, state.rs:1908-1914 is dead code that no request can reach; if the suite is wrong, a tag value past 256 is refused by the handler in a sentence validation.rs claims to own, so one logical failure is worded two ways depending on which half of the map broke.

No response changes today for the key half (the handler wording is what the suites pin). The defect is that the crate's one statement of which constrained members its refusal formatter governs disagrees with the crate's own tag-map handling in both directions, so a reviewer reading validation.rs is told the formatter already covers a tag key it can never see, and a reviewer reading `tag_length_violation` is told to maintain a value branch the crate's own test says is unreachable.

## Evidence

The census that claims the formatter covers tag keys AND values — `services/service-com-amazonaws-interconnect-interconnect/src/service/validation.rs:26-30`:
```rust
//! Nothing here is keyed to an operation, a member name or a value: the rule is applied
//! to whatever [`Violation`] the walk produces, so it holds for every constrained member
//! of every operation in this service — the `@range` on a `MaxResults`, the
//! `@length`/`@pattern` on a connection id, an ARN, a description or a bandwidth, and
//! the constraints of a tag key or value alike.
```

The same crate saying the walk never reaches a map's KEYS, which is why the handler judges them — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:1956-1959` (doc on `tag_write_violation`):
```rust
/// before anything is written, so a refused write leaves the resource exactly as it
/// was. The length check is needed because the boundary validator holds a LIST's
/// members to their target's constraints but not a MAP's keys.
```
and the handler that calls it — `services/service-com-amazonaws-interconnect-interconnect/src/ops/tag_resource.rs:224-236`:
```rust
        // What the request itself carries is judged before any resource is looked up:
        // a tag key or value outside the modelled lengths, a key inside the namespace
        // AWS reserves for its own system tags, or more tags in one
        // request than a resource can hold, is a fault in the INPUT whatever the
        // `arn` names, and judging it first keeps a resource verdict from masking it.
        // (The
        // boundary validator holds a LIST's members to their target's constraints
        // but not a MAP's keys, so a tag map is checked here.) ...
        crate::state::judge_tag_write::<TagResourceError>(None, Some(&input.tags))?;
```
(the same parenthetical is repeated at `src/ops/create_connection.rs:238-239` and `src/ops/accept_connection_proposal.rs:232-233`).

The handler's own wording for a tag-key length fault, which is NOT validation.rs's envelope — `src/state.rs:1898-1907`:
```rust
    for (key, value) in entries {
        // `@length` on a string counts characters, not bytes, so a non-ASCII key is
        // measured the way the model measures it.
        let key_length = key.chars().count();
        let (key_min, key_max) = TAG_KEY_LENGTH;
        if !(key_min..=key_max).contains(&key_length) {
            return Some(format!(
                "{REFUSAL_ENVELOPE}a tag key must be between {key_min} and {key_max} characters long, and one of length {key_length} is not"
            ));
```
compared with the envelope validation.rs produces — `src/service/validation.rs:115-127`:
```rust
pub(crate) fn envelope(violations: &[Violation]) -> Option<String> {
    ...
        1 => Some(format!("1 validation error detected: {}", clauses[0])),
```

The value branch the crate's own suite says is unreachable — `src/state.rs:1908-1914`:
```rust
        let value_length = value.chars().count();
        let (value_min, value_max) = TAG_VALUE_LENGTH;
        if !(value_min..=value_max).contains(&value_length) {
            return Some(format!(
                "{REFUSAL_ENVELOPE}the tag value for key {key} must be between {value_min} and {value_max} characters long, and one of length {value_length} is not"
            ));
        }
```
versus `tests/all/request_faults_precede_resource_verdicts.rs:115-121`:
```rust
/// The tag writes this service refuses whatever the request names: a key in the reserved
/// namespace, a key outside the length the model gives `TagKey`
/// (`smithy_query(query="shape",shape="TagKey")`), and more entries than one resource
/// holds. A tag VALUE is not among them: the boundary validator holds a map's values to
/// their target's constraints, so one past `TagValue`'s length never reaches a handler at
/// all, while a map's KEYS and the entry count are the handler's to judge.
fn tag_faults() -> Vec<RequestFault> {
```
and the only tag-length row the suite drives — same file, lines 150-157:
```rust
        fault(
            "a tag key one character past its modelled length",
            vec![("tags", one_tag(&long_key, "yes"))],
            format!(
                "{REFUSAL_ENVELOPE}a tag key must be between {key_min} and {key_max} characters long, and one of length {} is not",
                key_max + 1
            ),
        ),
```

The model's own bounds, for the record — `smithy_query(query="shape",shape="TagMap")`: `"key": {"target": "TagKey", "length": {"min": 1, "max": 128}}, "value": {"target": "TagValue", "length": {"min": 0, "max": 256}}`.

Test coverage that must stay unchanged: `tests/all/request_faults_precede_resource_verdicts.rs` (the tag-key and entry-count rows above), `tests/all/tag_input_refusal_is_shared.rs`, `tests/all/client_fault_status_and_validation_wording.rs:613` (which pins the `"1 validation error detected: "` envelope for the members the walk DOES reach).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/service/validation.rs` at lines 26-30 and read the census of what the one refusal formatter covers: it names "the constraints of a tag key or value alike".
2. Open `src/state.rs` at lines 1956-1959 and `src/ops/tag_resource.rs` at lines 229-231: both say the boundary validator does NOT reach a MAP's keys, which is why `tag_length_violation` judges a tag map in the handler.
3. Compare the two sentences a tag-key length fault can carry: `src/state.rs:1903-1907` builds `"Unable to process request: a tag key must be between 1 and 128 characters long, and one of length N is not"`, while `src/service/validation.rs:115-127` builds `"1 validation error detected: Value at '…' failed to satisfy constraint: …"`. A tag key can only ever get the first, so validation.rs's claim to cover it is false.
4. Open `tests/all/request_faults_precede_resource_verdicts.rs` at lines 115-121: the suite states a tag VALUE past `TagValue`'s length "never reaches a handler at all" and drives no row for it.
5. Open `src/state.rs` at lines 1908-1914: `tag_length_violation` nonetheless carries a tag-value length branch that words that fault in the handler's own sentence — dead code if the suite is right, a second wording for one fault if it is not.
6. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every suite passes, because no test drives a tag value past 256 and no test expects validation.rs's envelope for a tag key — the crate's two accounts of who judges a tag map are never confronted.
