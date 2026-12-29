Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 52c15b92ccaa9636a45a8b31f29775b430d8a46c

# The two union-member spellings the filter comparisons rest on are written twice, although the helper that owns them says the member lives in ONE place

_Filed: 2026-12-28T17:06:52Z_
_Operation: ListConnections | Class: maintainability_

> _Note: this issue was identified against the code base at commit `52c15b92ccaa9636a45a8b31f29775b430d8a46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate factors "which member of a union a value arrived in, and what it carries" into one private helper per union — `provider_member` for `Provider` and `attach_point_member` for `AttachPoint` — and each helper's doc states, as its reason for existing, that the member is therefore spelled once rather than once per reader, naming the equality function as one of those readers.

The equality functions do not use them. `provider_eq` matches `Provider::cloudServiceProvider` / `Provider::lastMileProvider` itself, and `attach_point_eq` matches `AttachPoint::directConnectGateway` / `AttachPoint::Arn` itself, so each union's variant list — the very fact the helper was introduced to state once — is written twice in `state.rs`: once in the helper that the cursor-scope field and the refusal message read, and once in the comparison that `ListConnections`'s `provider`/`attachPoint` filters and `ListEnvironments`'s `provider` filter read.

The two copies are equivalent today: `provider_eq(l, r)` is exactly `provider_member(l) == provider_member(r)` (same member, same carried value), and likewise for the attach point. That is what makes them drift-prone rather than broken: a union member added to the model is accepted by the generated enum, picked up by whichever copy is updated, and silently mis-handled by the other — a cursor scope that distinguishes a new member while the filter comparison falls through to `_ => false` (or the reverse) is a page the caller cannot tell from "nothing matched".

No response and no existing test changes: rewriting each `*_eq` as a comparison of the two `*_member` tuples is behaviour-identical for every input.

## Evidence

The helper that claims to own the spelling — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:810-820`:
```rust
/// Which member of the `Provider` union a value arrived in, and the name it carries.
///
/// The two things that identify a provider: what [`provider_eq`] compares, what a refusal
/// about the value names, and what a cursor scope narrowed by this filter records — so the
/// member is spelled in ONE place rather than once per reader.
fn provider_member(provider: &Provider) -> (&'static str, &str) {
    match provider {
        Provider::cloudServiceProvider(name) => ("cloudServiceProvider", name),
        Provider::lastMileProvider(name) => ("lastMileProvider", name),
    }
}
```

The reader it names, which spells the variants a second time — `src/state.rs:734-744`:
```rust
/// Two `Provider` values name the same partner on the same side of the union.
///
/// The union has no derived equality (its variants are the two partner kinds), and
/// `ListConnections`/`ListEnvironments` both filter on it.
pub fn provider_eq(left: &Provider, right: &Provider) -> bool {
    match (left, right) {
        (Provider::cloudServiceProvider(a), Provider::cloudServiceProvider(b))
        | (Provider::lastMileProvider(a), Provider::lastMileProvider(b)) => a == b,
        _ => false,
    }
}
```

The same shape on the sibling union — `src/state.rs:822-829` and `:831-839`:
```rust
/// The same for the `AttachPoint` union: the member an identifier arrived in, and the
/// identifier — what [`attach_point_eq`] compares.
fn attach_point_member(attach_point: &AttachPoint) -> (&'static str, &str) {
    match attach_point {
        AttachPoint::directConnectGateway(identifier) => ("directConnectGateway", identifier),
        AttachPoint::Arn(arn) => ("arn", arn),
    }
}
```
```rust
/// Two `AttachPoint` values identify the same attach point, which is what the
/// `ListConnections` `attachPoint` filter compares.
pub fn attach_point_eq(left: &AttachPoint, right: &AttachPoint) -> bool {
    match (left, right) {
        (AttachPoint::directConnectGateway(a), AttachPoint::directConnectGateway(b))
        | (AttachPoint::Arn(a), AttachPoint::Arn(b)) => a == b,
        _ => false,
    }
}
```

The two copies are read side by side for one and the same request — the filter comparison at `src/ops/list_connections.rs:261-266`:
```rust
                        && input.provider.as_ref().is_none_or(|wanted| {
                            crate::state::provider_eq(&connection.provider, wanted)
                        })
                        && input.attach_point.as_ref().is_none_or(|wanted| {
                            crate::state::attach_point_eq(&connection.attach_point, wanted)
                        })
```
...and the cursor scope for the SAME two filters, which goes through the helpers — `src/state.rs:2636` and `:2649`:
```rust
            let (member, name) = provider_member(provider);
```
```rust
            let (member, identifier) = attach_point_member(attach_point);
```
(The third reader `provider_member`'s doc names, the refusal message, is `provider_violation` at `src/state.rs:767`: `let (member, name) = provider_member(provider);`.)

The other caller of the duplicated comparison — `src/ops/list_environments.rs:229-233`:
```rust
                input
                    .provider
                    .as_ref()
                    .is_none_or(|wanted| crate::state::provider_eq(&environment.provider, wanted))
```

Tests that cover both copies and must stay unchanged: `tests/all/filter_value_refusals_are_one_judgement.rs` and `tests/all/provider_member_constraints.rs` (the member spelling in refusals), `tests/all/list_connections_environment_filter.rs` and `tests/all/attach_point_judgement_is_shared.rs` (the filter comparisons), and `tests/all/page_cursors_are_only_what_the_listing_minted.rs` plus `tests/all/page_cursor_verdict_is_shared.rs` (the cursor-scope fields built from the helpers).

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 810-820 and read `provider_member`'s doc: the member is spelled here "in ONE place rather than once per reader", and `provider_eq` is named as one of the readers.
2. Scroll up to lines 734-744 and read `provider_eq`: it matches `Provider::cloudServiceProvider` / `Provider::lastMileProvider` itself and never calls `provider_member`, so the variant list is spelled a second time.
3. Repeat for the sibling union: `attach_point_member` at lines 822-829 ("what [`attach_point_eq`] compares") against `attach_point_eq` at lines 831-839, which matches `AttachPoint::directConnectGateway` / `AttachPoint::Arn` itself.
4. Confirm the two copies serve one request: `src/ops/list_connections.rs:261-266` compares through `provider_eq`/`attach_point_eq`, while the cursor scope for those same two filters is built through `provider_member` (`src/state.rs:2636`) and `attach_point_member` (`src/state.rs:2649`).
5. Check equivalence: for every pair of values, `provider_eq(l, r)` is true exactly when `provider_member(l) == provider_member(r)`, and likewise for the attach point — so collapsing each `*_eq` onto its helper changes no answer.
6. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every filter, refusal-wording and cursor-scope suite passes against either spelling, which is why the two can drift without a test noticing.
