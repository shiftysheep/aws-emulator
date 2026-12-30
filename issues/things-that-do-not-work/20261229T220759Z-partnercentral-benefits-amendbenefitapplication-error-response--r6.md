Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 94e541ec5516c7ef14a2b501ba0508d26e53d75a

# The amend handler's documented answer order places the model-enforced AmendmentReason/ClientToken bounds after the catalog and entitlement gates, although the walk refuses them before the handler runs

_Filed: 2026-12-29T22:07:59Z_
_Operation: AmendBenefitApplication | Class: error-response_

> _Note: this issue was identified against the code base at commit `94e541ec5516c7ef14a2b501ba0508d26e53d75a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/amend_benefit_application.rs` opens with an explicitly NUMBERED answer order ("The operation answers in this order, which is the order its sibling write paths answer in"). Step 1 of that list is the centralized constraint walk, step 2 is the `Catalog` lookup followed by the partner-entitlement gate, and step 3 is "the two strings the record keeps, whose bounds the model itself states" — i.e. `AmendmentReason` (`@length(max: 1000)`) and `ClientToken` (`@length(min: 1, max: 64)`).

Step 3 is not a step this handler takes at all, and its position contradicts the rest of the same file. The handler body contains NO check of either string (the file's own header says so: the centralized walk "is their one enforcement point ... and this handler restates neither"), so both bounds are refused by the walk at step 1 — before the handler runs and therefore before the step-2 catalog lookup and entitlement gate, not after them. A request carrying a 1001-character `AmendmentReason` and a `Catalog` this service does not hold is answered 400 `ValidationException`, while the documented order (step 2 before step 3) states it is answered with the catalog's 404 `ResourceNotFoundException`.

The sibling write path the list claims to match does not carry this step: `UpdateBenefitApplication`'s header folds every modelled constraint into step 1 only and numbers its remaining steps 2..7 with no separate entry for its own `@length`-bounded `ClientToken`. The crate's own write-gate test states the precedence the handler actually implements. The effect is a header that tells a reader (and the next fixer) that one of this operation's refusals is ordered after the resource and authorization gates when it is ordered before them — the same class of documented-order defect already fixed for this handler's entitlement step, for the update handler and for the recall handler.

## Evidence

The numbered order and the misplaced step — `src/ops/amend_benefit_application.rs:8-22`:
```
//! The operation answers in this order, which is the order its sibling write paths answer
//! in (`crate::ops::update_benefit_application`, and the resource writes beside it):
//!
//! 1. request-shape validation — the centralized walk, before this handler runs;
//! 2. the `Catalog` the request names, and then the partner-entitlement gate — one
//!    construction of that order for every writing operation
//!    ([`crate::state::write_request_refusal`]): a catalog this service does not hold has
...
//! 3. the two strings the record keeps, whose bounds the model itself states, so the
//!    centralized walk refuses a longer one first and this is the enforcement the store
//!    relies on;
```

The same file, stating that those two bounds are enforced only by the walk and never by this handler — `src/ops/amend_benefit_application.rs:94-99`:
```
//! The two caller-chosen strings this operation PERSISTS — `AmendmentReason` and
//! `ClientToken` — are not among them: the model states a `@length` on each
//! (`smithy_query(query="operation",operation="AmendBenefitApplication")`), so the
//! centralized walk over the generated input schema is their one enforcement point, as it
//! is for every other modelled constraint on this input, and this handler restates
//! neither.
```
The model confirms both bounds are modelled: `smithy_query(query="operation",operation="AmendBenefitApplication")` -> `"ClientToken": {"target": "String", "length": {"min": 1, "max": 64}, ...}`, `"AmendmentReason": {"target": "String", "length": {"max": 1000}, "required": true}`.

The handler body: the first thing `handle` does is the step-2 gate, `src/ops/amend_benefit_application.rs:849`:
```rust
        match crate::state::write_request_refusal(&*self.engine, &input.catalog) {
```
and a grep of the file for a length check on either string matches nothing — `crate::state::length_clause` is reached only for `FieldPath` (`:504-505`) and `count_length_clause` only for the amendment count (`:594-599`).

The sibling the list cites, which numbers no such step — `src/ops/update_benefit_application.rs:15-21`:
```
//! The operation answers in this order, which is the order its sibling write paths answer
//! in (`crate::ops::amend_benefit_application`, and the resource writes beside it):
//!
//! 1. request-shape validation against the MODELLED constraints — the centralized walk,
//!    before this handler runs, so a malformed request is a `ValidationException` whatever
//!    the store holds;
//! 2. the `Catalog` the request names, and then the partner-entitlement gate ...
```
(its steps continue `3.` the `ClientToken` replay check, `4.` the application, `5.` the status, `6.` the revision, `7.` the content bounds — `src/ops/update_benefit_application.rs:27-40`.)

The precedence the crate's own test states — `tests/all/write_gate_order.rs:15-17`:
```
//! it is answered only after every refusal the modelled service owns for that request —
//! the modelled constraints (the centralized walk) first, then the catalog lookup and the
//! entitlement gate above.
```

Test coverage of the behaviour a fix must leave untouched: `tests/all/write_gate_order.rs` (WRITING_OPERATIONS includes `AmendBenefitApplication`, `:98-107`), `tests/all/unknown_catalog_lookup.rs`, and `tests/all/amend_benefit_application.rs:796-845`, which pins that an `AmendmentReason` one character past its bound and a `ClientToken` past its length are refused by the walk.

## Steps to Reproduce

1. Read `src/ops/amend_benefit_application.rs:8-22`: the header declares a numbered answer order whose step 2 is the `Catalog` lookup plus the entitlement gate and whose step 3 is the modelled `AmendmentReason` / `ClientToken` length bounds.
2. Read `src/ops/amend_benefit_application.rs:94-99`: the same header states the centralized walk is "their one enforcement point" and "this handler restates neither".
3. Grep the handler for a check of either string (`length_clause`, `count_length_clause`): the only hits are `FieldPath` (`:504`) and the amendment count (`:595`) — nothing refuses `AmendmentReason` or `ClientToken`, so step 3 is step 1.
4. Send `AmendBenefitApplication` with `Catalog: "NoSuchCatalog"` and an `AmendmentReason` of 1001 characters: the answer is 400 `ValidationException` from the walk, not the 404 `ResourceNotFoundException` the documented step 2-before-3 order predicts.
5. Compare with `src/ops/update_benefit_application.rs:15-21`, the sibling list the header claims to match: it carries no separate step for its own modelled `ClientToken` bound, folding every modelled constraint into step 1.
