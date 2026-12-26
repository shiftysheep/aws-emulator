Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.billing#AWSBilling
Issue-Commit: e9a6c46251608ecb50de8470f56c7f22d214c6f9

# The "(stored start, stored end) -> modelled Interval" projection is written out three times instead of once beside the crate's other stored-value projections

_Filed: 2026-12-26T10:03:54Z_
_Operation: GetContractInformation | Class: maintainability_

> _Note: this issue was identified against the code base at commit `e9a6c46251608ecb50de8470f56c7f22d214c6f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate deliberately keeps each "stored value -> modelled shape" projection in exactly one place so two reads cannot render one record two ways: `state/money.rs::modeled_amount` for `(currency code, minor units) -> Amount`, `state/list_projection.rs::optional_list` for an unrecorded list, and `state/health.rs::health_status` for a derived health. The `Interval` projection has no such home: the rule "a stored (start, end) pair becomes `Interval { start_date_inclusive, end_date_inclusive }` through `crate::state::timestamp`" is written out three times in handler code, twice over the very same pair (`contract.term_start` / `contract.term_end`). GetContractInformation's own comment acknowledges that its copy is "the same reading of the record's term `ListContracts` reports" — i.e. one rule in two places, which can drift. A shared `crate::state` helper (`interval(start, end)`) called from the three sites leaves every response byte-identical and every existing test unchanged.

## Evidence

Copy 1 — `services/service-com-amazonaws-billing-awsbilling/src/ops/get_contract_information.rs:151-157`:
```
        // "The contract term period of the contract, expressed as an interval
        // with an inclusive start date and an inclusive end date" — the same
        // reading of the record's term `ListContracts` reports.
        contract_term: Interval {
            start_date_inclusive: crate::state::timestamp(contract.term_start),
            end_date_inclusive: crate::state::timestamp(contract.term_end),
        },
```

Copy 2 — `src/ops/list_contracts.rs:188-193`, the same two stored fields, verbatim:
```
        // "The contract term period of the contract, expressed as an interval
        // with an inclusive start date and an inclusive end date."
        contract_term: Interval {
            start_date_inclusive: crate::state::timestamp(contract.term_start),
            end_date_inclusive: crate::state::timestamp(contract.term_end),
        },
```

Copy 3 — `src/ops/list_contractual_investments.rs:310` (same projection, other stored pair):
```
                    start_date_inclusive: crate::state::timestamp(terms.attestation_window_start),
```

The convention the crate states for exactly this species of projection — `src/state/money.rs:12-16`:
```
//! How a stored amount reaches the wire is the same one computation: which
//! members a read reports an amount on stays beside that read, next to the
//! modeled member they are reported on, but pairing the rendering of a stored
//! scale with the currency the record is denominated in is [`modeled_amount`],
//! so no two reads can report one stored amount two ways.
```
and `src/state/list_projection.rs:16-19`:
```
//! Which members a read projects this way stays beside that read, next to the
//! modelled member they are reported on; what an empty stored list projects to
//! is this one computation, so no two reads can report an unrecorded list two
//! ways.
```

Existing tests that pin the rendered values and must stay green: `tests/all/contract_information.rs`, `tests/all/private_pricing_contracts.rs` (ListContracts' `contractTerm`), and `tests/all/contractual_investments.rs` (the attestation window interval).

## Steps to Reproduce

1. Open src/ops/get_contract_information.rs:151-157 and src/ops/list_contracts.rs:188-193 — the identical four-line `Interval` construction over `contract.term_start` / `contract.term_end`.
2. Open src/ops/list_contractual_investments.rs:310 — the third construction of the same projection.
3. grep the crate for an `interval(` helper under src/state/: none exists, unlike `modeled_amount` (src/state/money.rs:54), `optional_list` (src/state/list_projection.rs:23) and `health_status` (src/state/health.rs:338).
4. Change the rendering in one copy only (e.g. drop the `timestamp` call in list_contracts.rs) and observe that GetContractInformation keeps reporting the old form for the same stored contract — the drift the single-site rule exists to prevent.
