Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: b9ff771aea950db31d33d4c997ab84681314ecca

# The maxResults case comment points at rejection_fidelity for the 0..1000 page-size bound, a suite that asserts no page-size rule at all

_Filed: 2026-12-28T03:52:51Z_
_Operation: ListEnrollmentStatuses | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b9ff771aea950db31d33d4c997ab84681314ecca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `ListEnrollmentStatuses` page-size cases in `validation_exception_fields.rs` carry a comment splitting the page-size rule across suites: the 0..100 bound is asserted here, and "the three operations whose member widens it to 0..1000 are asserted in `crate::rejection_fidelity`". `rejection_fidelity.rs` asserts two rules, neither of which is a page-size bound — the string `maxResults` does not occur in that file at all. The 0..1000 bound is actually owned by `max_results_bounds.rs`. A maintainer following the pointer to check or extend the wider bound lands in a suite that carries nothing about it, and a reviewer reading the comment is told coverage exists where it does not.

## Evidence

The stale pointer, `services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/tests/all/validation_exception_fields.rs:178-183`:

    // `MaxResults` is `@range(min: 0, max: 100)`, so each published bound
    // is accepted (see `every_request_inside_its_constraints_is_served`)
    // and one past it is refused. This operation's own `maxResults`
    // member declares the same bound, so the shape's is the one applied;
    // the three operations whose member widens it to 0..1000 are
    // asserted in `crate::rejection_fidelity`.

What `rejection_fidelity.rs` actually owns, `tests/all/rejection_fidelity.rs:3-19`:

    //! Two rules about what this service accepts and how it reports what it does
    //! not hold ...
    //! 1. **An enum member is judged against the value set the SERVICE accepts.**
    //!    `UpdateEnrollmentStatus.status` admits the wire set ...
    //! 2. **A resource the caller holds none of is identified by `resourceId`, not
    //!    by prose.** `GetRecommendation`'s 404 `ResourceNotFoundException` echoes
    //!    the requested id in the required `resourceId` member ...

and `grep -n 'maxResults|1000' tests/all/rejection_fidelity.rs` returns "No matches."

Where the 0..1000 bound is really asserted — `tests/all/max_results_bounds.rs:7-14`:

    //! The rule under test: a member is bounded by the `@range` the MEMBER
    //! declares, which overrides the range of the shape it targets — so every
    //! paginated operation enforces its own `maxResults` bound, and two operations
    //! sharing the `MaxResults` shape can have different ones
    //! ... gives `maxResults` `range` 0..1000 for three of them and 0..100 for
    //! `ListEnrollmentStatuses` ...

The sibling cross-reference in the SAME file is correct and shows the convention the stale one breaks — `validation_exception_fields.rs:41` ("`crate::rejection_fidelity` owns that rule" for the enrollment wire set, which rejection_fidelity really does own) and `:467` ("`efficiency_metrics_compute_optimizer_gate` owns it").

Test coverage: the bound is covered (by `max_results_bounds.rs`); only the pointer is wrong, so nothing fails.

## Steps to Reproduce

1. Read `tests/all/validation_exception_fields.rs:178-183` — it directs the reader to `crate::rejection_fidelity` for the 0..1000 page-size bound.
2. Read `tests/all/rejection_fidelity.rs:3-19` — that suite's header declares two rules, the enrollment wire value set and the `GetRecommendation` 404 `resourceId` echo; neither is a page-size bound.
3. Grep `maxResults` in `tests/all/rejection_fidelity.rs` — no matches.
4. Grep `maxResults` in `tests/all/max_results_bounds.rs` — the 0..1000 bound is asserted there (`:49-90`, `:128-174`, `:181-210`), which is the suite the comment should name.
