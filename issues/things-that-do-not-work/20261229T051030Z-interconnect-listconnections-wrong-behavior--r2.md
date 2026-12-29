Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 418e4d124ab80d3c49711b4f6ee7dabe70117d09

# cursor_scope_field's doc says every scope member "carries no @pattern at all", while two of the five fields ListConnections' scope is built from are patterned and are not in its census

_Filed: 2026-12-29T05:10:30Z_
_Operation: ListConnections | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `418e4d124ab80d3c49711b4f6ee7dabe70117d09`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`cursor_scope_field` length-counts each scope field so a scope string names exactly one selection of inputs, and the crate states the reason for that counting on the function's own doc: the members a scope is built from carry no `@pattern`, so nothing stops one of them carrying the `CURSOR_FIELD_SEPARATOR`. That justification is stated over an enumeration of three members — "an `environmentId`, a partner name, a Region read off the request's own credential scope".

`ListConnections`' cursor scope is built from FIVE fields, and two of them are neither in that enumeration nor pattern-free. `connection_cursor_scope` feeds the `state` filter (a `ConnectionState` enum value) and the `attachPoint` filter through `cursor_scope_field`, and `AttachPoint`'s two members are exactly the members this crate elsewhere states patterns for: `AttachPoint$arn` is `^arn:aws[a-z-]*:interconnect:[^:]+:[0-9]{12}:connection/(mcc|lmcc)-[a-z0-9]{8}$` and `AttachPoint$directConnectGateway` is the hyphenated-UUID pattern — both of which the crate re-checks by hand (`attach_point_violation`) precisely because they exist.

No response changes: counting is still required for the three pattern-free fields, and counting a patterned field is harmless. The defect is that the stated reason for the whole layout is wrong about two of the fields it covers and silently omits them, so a reviewer reasoning about whether a new scope field needs counting is reading a census that lists three of five inputs and asserts a property two of them do not have.

## Evidence

The census and the justification — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:2624-2641`:
```rust
/// One field of a cursor scope whose value comes off the REQUEST: the value's character
/// count, then the value.
///
/// The members a scope is built from (an `environmentId`, a partner name, a Region read
/// off the request's own credential scope) carry no `@pattern` at all, so nothing stops
/// one of them carrying the [`CURSOR_FIELD_SEPARATOR`] that divides the scope's own
/// fields. Counted, a scope string names exactly one selection of inputs whatever those
/// values are, so no listing can spell the scope of another and inherit its cursors.
fn cursor_scope_field(value: &str) -> String {
```

The five fields that actually reach it for this listing — `src/state.rs:2689-2705`:
```rust
pub fn connection_cursor_scope(
    region: &str,
    state: Option<&str>,
    environment_id: Option<&str>,
    provider: Option<&Provider>,
    attach_point: Option<&AttachPoint>,
) -> String {
    let region = cursor_scope_field(region);
    let state = optional_cursor_scope_field(state);
    let environment_id = optional_cursor_scope_field(environment_id);
    let provider = provider_cursor_scope_field(provider);
    let attach_point = attach_point_cursor_scope_field(attach_point);
```

...with the attach-point identifier routed into the very function whose doc says its inputs are pattern-free — `src/state.rs:2668-2676`:
```rust
fn attach_point_cursor_scope_field(attach_point: Option<&AttachPoint>) -> String {
    attach_point.map_or_else(
        || ABSENT_CURSOR_SCOPE_FIELD.to_string(),
        |attach_point| {
            let (member, identifier) = attach_point_member(attach_point);
            format!("{member}{}", cursor_scope_field(identifier))
        },
    )
}
```

The crate's own statement that those two members DO carry patterns — `src/state.rs:944-948` and `:962-965`:
```rust
/// Whether `arn` is spelled the way `AttachPoint$arn`'s pattern
/// (`^arn:aws[a-z-]*:interconnect:[^:]+:[0-9]{12}:connection/(mcc|lmcc)-[a-z0-9]{8}$`)
/// and `@length` spell an Interconnect connection ARN
```
```rust
/// Whether `identifier` is spelled the way `AttachPoint$directConnectGateway`'s pattern
/// (`^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$`)
/// spells a Direct Connect gateway id
```

The handler that supplies all five — `src/ops/list_connections.rs:286-292`:
```rust
        let scope = crate::state::connection_cursor_scope(
            &region,
            input.state.as_deref(),
            input.environment_id.as_deref(),
            input.provider.as_ref(),
            input.attach_point.as_ref(),
        );
```

Test coverage that pins the behaviour (and must stay unchanged): `tests/all/page_cursors_are_only_what_the_listing_minted.rs`, `tests/all/page_cursor_verdict_is_shared.rs`, `tests/all/paginated_listing_census.rs`, `tests/all/filter_value_refusals_are_one_judgement.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:2624` and read `cursor_scope_field`'s doc: the counting is justified by "The members a scope is built from (an `environmentId`, a partner name, a Region read off the request's own credential scope) carry no `@pattern` at all" — three members.
2. Read `connection_cursor_scope` at `src/state.rs:2689-2705`: five fields reach `cursor_scope_field`, including `state` (a `ConnectionState` enum value) and `attach_point`.
3. Follow the attach-point field at `src/state.rs:2668-2676`: `attach_point_cursor_scope_field` calls `cursor_scope_field(identifier)` on the raw union value.
4. Confirm from the model that that value is patterned: `smithy_query(query="shape", shape="AttachPoint")` — `arn` carries `^arn:aws[a-z-]*:interconnect:[^:]+:[0-9]{12}:connection/(mcc|lmcc)-[a-z0-9]{8}$` and `directConnectGateway` the hyphenated-UUID pattern; the crate restates both at `src/state.rs:944-948` and `:962-965`.
5. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every cursor suite passes — the counting is correct, only the stated reason for it is wrong about two of the five fields it is applied to and omits them from its census.
