Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 3e18d6b694982dff1d8fbff9d04e87ab6e7ed846

# The crate's census of paginated listings says "three" while four operations page through the shared cursor judgement — ListPartnerAvailabilitySearches is in none of the cross-listing tables

_Filed: 2026-12-26T02:42:35Z_
_Operation: ListPartnerAvailabilitySearches | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3e18d6b694982dff1d8fbff9d04e87ab6e7ed846`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate factors the page-cursor rule into ONE judgement (`crate::state::judge_cursor` over the `CursorRefusal` trait) and then asserts, in the state module and in four test suites, that the rule cannot drift between listings. Every one of those assertions is written over a set of THREE listings — `ListConnections`, `ListEnvironments`, `ListAttachPoints` — while this service binds FOUR paginated operations: `ListPartnerAvailabilitySearches` is `@paginated(inputToken=nextToken, outputToken=nextToken, items=items)`, mints cursors under its own tag (`SEARCH_CURSOR_TAG = "pas:"`) and its own scope (`search_cursor_scope`), and refuses an unissued cursor through the very same `judge_cursor`.

Two concrete consequences inside the crate:

1. `state.rs`'s doc on the one wording every paginated operation uses states the no-drift guarantee over "the three listings", so the sentence governs a set that excludes the fourth operation that reaches it. The same undercount is repeated in `client_refusals_carry_the_envelope.rs` as a typed constant — `const LISTINGS: [(&str, &str, &str); 3]`, documented as "The three paginated operations of this service" — so the census is baked into code, not only into prose.

2. The suite that exists specifically so "a listing quietly dropping out of it fails here rather than passing vacuously" (`page_cursor_verdict_is_shared.rs`) builds its table from exactly three `Listing` rows and its `foreign_scopes` matrix names only the connection, environment and attach-point scopes. The search listing's scope appears in no row, in either direction: no row offers `ListConnections`/`ListEnvironments`/`ListAttachPoints` a cursor minted under `search_cursor_scope`, and no row offers the search listing a cursor of the other three. The guarantee the crate states — that no listing can classify or word the unissued-cursor fault differently from its neighbours, and that no listing inherits a neighbour's cursors — is therefore unasserted for the fourth listing, which is exactly the drift the suite was written to catch.

No response changes today: the scope digest already carries a distinct per-operation tag, so the four scopes do not collide, and `partner_availability_search.rs` covers the search listing's cross-REGION cursor refusal on its own. The defect is that the crate's own census of which operations the shared rule covers is stale and now disagrees with the crate's own code, so a future change to `judge_cursor` or to a cursor scope can be made against "three listings" while four depend on it.

## Evidence

The claim, in the state module — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:2658-2668`:
```rust
/// How a list operation words a `nextToken` it did not issue, naming the operation
/// whose cursors it would have had to be one of.
///
/// The ONE wording every paginated operation of this service refuses an unknown cursor
/// with ([`decode_cursor`] answering `None`), so the three listings cannot word the
/// same fault differently. ...
pub fn cursor_not_issued_message(operation: &str) -> String {
```

The fourth listing the census omits — `services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs:592-607`:
```rust
/// The tag `ListPartnerAvailabilitySearches` stamps on the cursors it issues, beside
/// the tags the service's other listings stamp on theirs
/// ([`super::ENVIRONMENT_CURSOR_TAG`]).
pub const SEARCH_CURSOR_TAG: &str = "pas:";
...
pub fn search_cursor_scope(region: &str) -> String {
    format!("{SEARCH_CURSOR_TAG}{}", super::cursor_scope_field(region))
}
```

...which reaches the very judgement the sentence above governs — `services/service-com-amazonaws-interconnect-interconnect/src/ops/list_partner_availability_searches.rs:191-205`:
```rust
        // A cursor this operation did not issue is refused ... That verdict is the one
        // every listing of this service shares (`crate::state::judge_cursor`) ...
        let scope = crate::state::partner_availability::search_cursor_scope(&region);
        let cursor = crate::state::judge_cursor::<ListPartnerAvailabilitySearchesError>(
            &token_key,
            input.next_token.as_deref(),
            Self::NAME,
            &scope,
        )?;
```

The model says it is paginated — `services/service-com-amazonaws-interconnect-interconnect/OPERATIONS.md:128-133`:
```
## ListPartnerAvailabilitySearches

- **Traits:** @paginated(inputToken=nextToken, outputToken=nextToken, items=items), @readonly
- **Input:** `maxResults` (integer, range 1..100), `nextToken` (string, len 1..1024)
- **Output:** `items` (list<PartnerAvailabilitySearchSummary>, len ..100, required), `nextToken` (string, len 1..1024)
```
(`smithy_query(query="digest")` confirms `ListPartnerAvailabilitySearches` is bound to the service alongside `ListConnections`, `ListEnvironments` and `ListAttachPoints`.)

The census baked into code — `services/service-com-amazonaws-interconnect-interconnect/tests/all/client_refusals_carry_the_envelope.rs:540-547`:
```rust
/// The three paginated operations of this service, each with the output member it pages
/// and the public tag it stamps on the cursors it mints ...
const LISTINGS: [(&str, &str, &str); 3] = [
    ("ListConnections", "connections", CONNECTION_CURSOR_TAG),
    ("ListEnvironments", "environments", ENVIRONMENT_CURSOR_TAG),
    ("ListAttachPoints", "attachPoints", ATTACH_POINT_CURSOR_TAG),
];
```

The shared-verdict suite that excludes it — `tests/all/page_cursor_verdict_is_shared.rs:215-217` (`/// The three paginated listings of this service, each with the scopes its cursors could be / confused with ...` over `fn listings(...)`), whose `vec![...]` at lines 236-307 holds exactly the `ListConnections`, `ListEnvironments` and `ListAttachPoints` rows and whose `foreign_scopes` name only `connection_cursor_scope` / `environment_cursor_scope` / `attach_point_cursor_scope`; and its own anti-vacuity guard at lines 380-386:
```rust
    // The table spans all three listings rather than one, so a listing quietly dropping
    // out of it fails here rather than passing vacuously.
    assert!(
        rows_driven >= 21,
```

The same undercount in the two other cursor suites: `tests/all/page_cursors_are_only_what_the_listing_minted.rs:12` ("The rule driven here, over all three paginated operations of this service") and `tests/all/issued_page_cursor_is_sized_by_the_service.rs:23-24` ("the listing (all three paginated / operations and all three scopes they mint under)") — the latter leaving the issued-token-size rule unasserted for the fourth scope.

Existing coverage of the omitted listing, which is cross-REGION only and not cross-LISTING — `tests/all/partner_availability_search.rs:746-769`:
```rust
    // A cursor names a position in ONE walked sequence, and each regional endpoint
    // walks its own: one endpoint's cursor offered to another is refused ...
    let (status, refused) = list_in(&emulator, OTHER_REGION, Some(&cursor), None).await;
    ...
        cursor_not_issued_message("ListPartnerAvailabilitySearches"),
```

## Steps to Reproduce

1. Run `smithy_query(query="digest")` (or read `services/service-com-amazonaws-interconnect-interconnect/OPERATIONS.md`) and count the operations carrying `@paginated`: ListConnections, ListEnvironments, ListAttachPoints and ListPartnerAvailabilitySearches — four.
2. Open `services/service-com-amazonaws-interconnect-interconnect/src/state.rs` at lines 2658-2668 and read the doc on `cursor_not_issued_message`: the no-drift guarantee is stated over "the three listings".
3. Open `src/ops/list_partner_availability_searches.rs` at lines 191-205 and confirm the fourth listing calls the same `crate::state::judge_cursor`, under `crate::state::partner_availability::search_cursor_scope` (`src/state/partner_availability.rs:592-607`, tag `"pas:"`).
4. Open `tests/all/client_refusals_carry_the_envelope.rs` at lines 540-547 and observe `const LISTINGS: [(&str, &str, &str); 3]`, documented as "The three paginated operations of this service", with no ListPartnerAvailabilitySearches / SEARCH_CURSOR_TAG row.
5. Open `tests/all/page_cursor_verdict_is_shared.rs`: `fn listings` (lines 215-307) builds exactly three `Listing` rows and every `foreign_scopes` entry names only `connection_cursor_scope`, `environment_cursor_scope` or `attach_point_cursor_scope`; the guard at lines 380-386 asserts `rows_driven >= 21`, i.e. three listings x seven token forms.
6. Grep the suite for the omitted listing: `rg 'ListPartnerAvailabilitySearches|search_cursor_scope|SEARCH_CURSOR_TAG' services/service-com-amazonaws-interconnect-interconnect/tests` matches only `tests/all/partner_availability_search.rs`, which covers the cross-REGION cursor refusal (lines 746-769) and no cross-listing scope confusion in either direction.
7. Run `cargo test -p service-com-amazonaws-interconnect-interconnect` and note that every cursor suite passes while the fourth paginated listing is exercised by none of the shared-rule tables.
