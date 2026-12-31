Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: ab46399146ea6f80dac60eacdd8201ec3aeed084

# The seeded-record id derivation is written twice: benefit_id and allocation_id are the same computation with a different prefix

_Filed: 2026-12-31T03:09:28Z_
_Operation: GetBenefit | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ab46399146ea6f80dac60eacdd8201ec3aeed084`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::benefit_id` and `crate::state::allocation_id` implement one rule — "the id of the seeded record named `name` in `catalog` is `<prefix>` followed by `id_body(fnv1a64(\"{catalog}/{name}\"))`" — as two bodies that differ only in the id-prefix constant. The crate states the rule ONCE in prose (`allocation_id`'s doc: "derived from both exactly as a seeded benefit's is (see [`benefit_id`])") and then writes the computation a second time underneath that sentence, so the two copies can drift: changing what the seed is taken over, or how the body is produced, in one of them silently gives the two record kinds different derivations while the doc still claims they are the same.

The fix is to state the derivation once — one `seeded_id(prefix, catalog, name)` the two callers reach with their own prefix, exactly as the crate already does for the gates (`status_change_refusal`), the lengths (`length_clause`), the page/cursor lookahead (`page_with_cursor`) and the expiry boundary (`term_closed`). Every byte of every response and every existing test stays unchanged: the seed string, the hash and the body are identical today, so the ids the store holds are identical after the extraction.

## Evidence

Copy one — `services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:3312-3317`:
```rust
/// The id of the benefit named `name` in `catalog`: `ben-` + 14 `[0-9a-z]` characters
/// derived from both, so the id is stable across runs and distinct per catalog.
fn benefit_id(catalog: &str, name: &str) -> String {
    let seed = fnv1a64(format!("{catalog}/{name}").as_bytes());
    format!("{BENEFIT_ID_PREFIX}{}", id_body(seed))
}
```
Copy two, immediately below it — `src/state.rs:3319-3326`:
```rust
/// The id of the seeded allocation named `name` in `catalog`, derived from both exactly as
/// a seeded benefit's is (see [`benefit_id`]), so it too is stable across runs and distinct
/// per catalog. A GRANTED allocation's id is minted instead, by
/// [`…::mint_allocation_id`].
fn allocation_id(catalog: &str, name: &str) -> String {
    let seed = fnv1a64(format!("{catalog}/{name}").as_bytes());
    format!("{ALLOCATION_ID_PREFIX}{}", id_body(seed))
}
```
The two bodies are character-identical but for `BENEFIT_ID_PREFIX` / `ALLOCATION_ID_PREFIX`, and the second's own doc declares them one rule ("derived from both exactly as a seeded benefit's is").

That this crate states such a rule once elsewhere, for the same reason — `src/state.rs:4262-4272` (`page_with_cursor`):
```rust
/// The single construction of the lookahead every listing of this service pages with, so
/// the number of records a page reports and the record its cursor resumes at cannot drift
/// between the listings
```
and `src/state.rs:3399-3406` (`term_closed`):
```rust
/// The ONE place the expiry boundary is decided: … so the boundary cannot be stated one way for
/// one of them and another way for the other.
```

Both call sites, in one function — `src/state.rs:1525` (`Catalog::seeded`, `let id = benefit_id(catalog, seed.name);`) and `src/state.rs:1560` (`let id = allocation_id(catalog, seed.name);`).

Tests that cover both copies and must stay green unchanged: `tests/all/get_benefit.rs::every_stored_benefit_is_reported_member_for_member_under_either_identifier_form` (`:192`) and `::the_bare_id_and_the_benefit_arn_are_answered_identically` (`:321`) for the benefit ids; `tests/all/get_benefit_allocation.rs::reports_the_stored_allocation_member_for_member_in_every_catalog` (`:426`) and `::either_identifier_form_names_the_same_allocation` (`:473`) for the allocation ids; `tests/all/pagination_cursor_issuance.rs:46-47` for the `^ben-[0-9a-z]{14}$` / `^benalloc-[0-9a-z]{14}$` shapes both produce.

## Steps to Reproduce

1. Open `src/state.rs:3312-3326` and read the two functions side by side: the bodies differ only in the prefix constant.
2. Read `allocation_id`'s own doc at `:3319-3320` — "derived from both exactly as a seeded benefit's is (see [`benefit_id`])" — i.e. the crate declares one rule for the two copies.
3. Compare with the single-construction helpers the crate uses for every other shared rule (`src/state.rs:4262-4272`, `:3399-3406`, `:3661` `status_change_refusal`, `:4061` `length_clause`).
4. Change the seed string in `benefit_id` alone (e.g. to `format!("{catalog}/benefit/{name}")`): the crate still compiles, `allocation_id` keeps the old derivation, and the doc sentence claiming the two are identical is now simply wrong with nothing to catch it.
