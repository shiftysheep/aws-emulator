Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.interconnect#Interconnect
Issue-Commit: 22069bf84d653013bc4b371c8c64b7b9b17f44b3

# search_for_token's doc says the search is resolved through search_in, but the body re-implements the lookup and the region predicate inline — the one resolution of this crate it does not go through

_Filed: 2026-12-27T07:18:00Z_
_Operation: StartPartnerAvailabilitySearch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `22069bf84d653013bc4b371c8c64b7b9b17f44b3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsInterconnectInterconnectState::search_for_token` is the resolution `StartPartnerAvailabilitySearch` judges a repeated `clientToken` with. Its doc states the rule it follows: "the entry is held under the Region the request addressed (`super::idempotency_key`) and the search it names is resolved through `Self::search_in`, so a token first carried by another Region's endpoint resolves to nothing". The body does not call `search_in`. It reaches into `self.searches` directly with `get_key_value` and then re-states the region predicate itself (`stored.region == region`), so the region scoping of a token replay is a third hand-written copy of that comparison rather than the shared resolution the doc names.

The connection half of the same store does it the way this doc describes: `idempotent_create_in` resolves what its token names through `Self::connection_in`, which is the one place `visible_in` — the predicate whose own doc insists "ONE predicate, so every resolution path below scopes the store the same way" — is applied. And `StoredSearch`'s own doc claims the search records are scoped "exactly as a connection is (`super::visible_in`)", while no search path reaches a shared predicate at all: `search_in`, `searches_in` and `search_for_token` each spell `stored.region == region` out again.

No response changes today — `searches.get_key_value(id)` plus the inline comparison is behaviourally identical to `search_in(region, id)` — which is exactly why the drift is invisible: the doc asserts a resolution path the code does not take, so a later change to `search_in` (the scoping a search is resolved by) silently leaves the token replay on its own copy, and a reviewer reading `search_for_token` is told the change already reached it.

## Evidence

The doc and the body that contradicts it — `services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs:633-647`:
```rust
    /// What the `clientToken` of a repeated start names in `region`: the search that
    /// token started, with its identifier — the only search a replay can be answered
    /// from.
    ///
    /// Scoped the way every other resolution in this crate is: the entry is held under
    /// the Region the request addressed ([`super::idempotency_key`]) and the search it
    /// names is resolved through [`Self::search_in`], so a token first carried by
    /// another Region's endpoint resolves to nothing. ...
    pub fn search_for_token(&self, region: &str, token: &str) -> Option<(&String, &StoredSearch)> {
        let id = self.search_tokens.get(&super::idempotency_key(region, token))?;
        let (id, stored) = self.searches.get_key_value(id)?;
        (stored.region == region).then_some((id, stored))
    }
```
(`search_in` appears nowhere in the body.)

The resolution it says it goes through — same file, lines 616-620:
```rust
    pub fn search_in(&self, region: &str, identifier: &str) -> Option<&StoredSearch> {
        self.searches
            .get(identifier)
            .filter(|stored| stored.region == region)
    }
```

The sibling that DOES do what this doc describes — `services/service-com-amazonaws-interconnect-interconnect/src/state.rs:542-552`:
```rust
    pub fn idempotent_create_in(
        &self,
        region: &str,
        token: &str,
    ) -> Option<(&IdempotentCreate, &StoredConnection)> {
        let created = self.idempotency_tokens.get(&idempotency_key(region, token))?;
        let stored = self
            .connection_in(region, &created.connection_id)
            .filter(|stored| !is_deleted_or_deleting(&stored.connection.state))?;
        Some((created, stored))
    }
```

The rule both are measured against — `src/state.rs:306-315`:
```rust
/// Whether `stored` is a connection a request signed for `region` can see.
///
/// ... ONE predicate, so every
/// resolution path below scopes the store the same way.
pub fn visible_in(stored: &StoredConnection, region: &str) -> bool {
    stored.region == region
}
```

...which the search record's own doc claims to follow — `src/state/partner_availability.rs:234-237`:
```rust
    /// The Region this search belongs to: this service's endpoints are regional, so a
    /// search is resolved only for requests signed for the Region it was started in,
    /// exactly as a connection is ([`super::visible_in`]).
    pub region: String,
```
while the three search paths each restate the comparison: `search_in` (line 619), `searches_in` (line 630) and `search_for_token` (line 646).

The handler that depends on it — `src/ops/start_partner_availability_search.rs:193-201`:
```rust
        if let Some(token) = input.client_token.as_deref() {
            let replay = store.search_for_token(&region, token).map(|(id, stored)| {
```

Test coverage that must stay unchanged: `tests/all/partner_availability_search.rs:776` (`a_repeated_start_under_one_client_token_starts_one_search`) and lines 746-769 (a cursor/replay offered to another regional endpoint), plus `tests/all/state_roundtrip.rs`.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-interconnect-interconnect/src/state/partner_availability.rs` at lines 633-642 and read the doc on `search_for_token`: "the search it names is resolved through `Self::search_in`".
2. Read the body at lines 643-647: it calls `self.searches.get_key_value(id)` and then re-states `stored.region == region` itself; `search_in` is not called anywhere in the function.
3. Run `rg -n 'search_in\(' services/service-com-amazonaws-interconnect-interconnect/src` and observe that only `GetPartnerAvailabilitySearch` reaches `search_in`; the token replay does not.
4. Compare the connection sibling at `src/state.rs:542-552`: `idempotent_create_in` resolves what its token names through `self.connection_in(region, …)`, which is the single place `visible_in` is applied.
5. Read `src/state.rs:306-315` (`visible_in`: "ONE predicate, so every resolution path below scopes the store the same way") and `src/state/partner_availability.rs:234-237` (`StoredSearch::region`: scoped "exactly as a connection is (`super::visible_in`)") — then observe the three hand-written `stored.region == region` comparisons at partner_availability.rs lines 619, 630 and 646.
6. Run `cargo test -p service-com-amazonaws-interconnect-interconnect`: every suite passes, because the inline copy answers identically today — the defect is that the doc names a resolution path the code does not take, so the two can drift.
