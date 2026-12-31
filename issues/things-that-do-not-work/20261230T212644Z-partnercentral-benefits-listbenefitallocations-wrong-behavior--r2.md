Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 3aedf383b5cd24640b1d2742e363886d480eace0

# The stored fulfillment type claims a single source (`Benefit::offered_fulfillment_type`) that the catalog-seed path neither uses nor could use

_Filed: 2026-12-30T21:26:44Z_
_Operation: ListBenefitAllocations | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3aedf383b5cd24640b1d2742e363886d480eace0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BenefitAllocation::fulfillment_type` is the field both allocation reports read through `BenefitAllocation::fulfillment_types()` (`GetBenefitAllocation$FulfillmentType`, `BenefitAllocationSummary$FulfillmentTypes`, and the `FulfillmentTypes` filter of `ListBenefitAllocations`). Its doc states that EVERY path that records an allocation takes the value from one accessor, `Benefit::offered_fulfillment_type`, and that accessor's own doc calls itself "The one place that answers this" and defines the answer as "the FIRST type it offers".

One of the two recording paths does neither. `Catalog::seeded` stores the seed row's own `fulfillment_type` and validates it with a SECOND, different rule — `Benefit::offers(seed.fulfillment_type)`, i.e. any type the benefit offers — and never calls `offered_fulfillment_type`. It must not: the fourth seeded row is deliberately fulfilled with the SECOND of its benefit's two offered types, and its own comment says so ("the type is the allocation's own choice rather than the benefit's first"). Only `grant_allocation` takes the first offered type, and its test pins exactly that.

So the invariant that actually holds is the weaker one the test suite words correctly ("one of its benefit's offered types"), while two docs in `state.rs` assert the narrower single-accessor rule. The contradiction is live, not cosmetic: the crate's rule-of-one-construction is what a maintainer acts on, and routing the seed path through the accessor the field's doc names — the obvious way to "restore" the documented single source — would silently flip that seeded allocation from `CREDITS` to `CASH`, change which `FulfillmentDetails` union member `GetBenefitAllocation` reports for it (`CreditDetails` -> `DisbursementDetails`), and break the filter test that depends on one benefit holding two differently-fulfilled allocations. The two checks of one rule are also free to drift: a seed row whose type is not the benefit's first is accepted by `offers` and would be rejected by the accessor the doc says governs it.

## Evidence

The field's doc claims one source for every recording path — services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:1061-1069:
    /// The one `FulfillmentType` this allocation is fulfilled with, which is always one of
    /// the types its benefit offers: a benefit may offer two, and the allocation is
    /// fulfilled with one of them. ... Every path that records an allocation — the catalog
    /// seeds and
    /// [`ComAmazonawsPartnercentralbenefitsPartnercentralbenefitsserviceState::grant_allocation`]
    /// — takes it from [`Benefit::offered_fulfillment_type`] or records no allocation at
    /// all, and every report reads it through [`Self::fulfillment_types`].

That accessor claims to be the only answer — src/state.rs:842-849:
    /// The fulfillment type an allocation of this benefit is granted with: the FIRST type it
    /// offers — a benefit offering two is fulfilled with one of them and nothing picks which
    /// — and `None` for a benefit that offers none, which can be fulfilled with nothing at
    /// all. The one place that answers this, so no record is written with a type its benefit
    /// does not offer.
    pub fn offered_fulfillment_type(&self) -> Option<&str> {
        self.fulfillment_types.first().map(String::as_str)
    }

The seed path answers it with a different rule and never calls that accessor — src/state.rs:1550-1556 and :1572:
            .filter_map(|seed| {
                let benefit = benefits
                    .values()
                    .find(|benefit| benefit.name == seed.benefit_name)?;
                if !benefit.is_offered() || !benefit.offers(seed.fulfillment_type) {
                    return None;
                }
...
                    fulfillment_type: seed.fulfillment_type.to_string(),

and the seed row states why it cannot — src/state.rs:753-767:
    SeededAllocation {
        benefit_name: "Migration Acceleration Funding",
        ...
        // The benefit offers `CASH` and `CREDITS`; this allocation is fulfilled with the
        // second of them, so the type is the allocation's own choice rather than the
        // benefit's first.
        fulfillment_type: FULFILLMENT_TYPE_CREDITS,
(the benefit it names offers `fulfillment_types: &["CASH", "CREDITS"]` — src/state.rs:648-653 — so `offered_fulfillment_type()` would answer `CASH`).

Only the grant path matches the doc — src/state.rs:2190-2196:
        // An allocation carries the fulfillment it GOT, which is one of the types its
        // benefit offers ([`Benefit::offered_fulfillment_type`]) ...
        let fulfillment_type = benefit.offered_fulfillment_type()?.to_string();

The reports this field feeds — src/ops/list_benefit_allocations.rs:260-266:
                // `FulfillmentTypes` filters on the fulfillment the ALLOCATION was granted
                // with (`BenefitAllocation::fulfillment_types`), not on the wider list of
                // types its benefit offers ...
                crate::state::matches_any(
                    input.fulfillment_types.as_ref(),
                    allocation.fulfillment_types(),
                )
and src/ops/get_benefit_allocation.rs:309: `fulfillment_type: allocation.fulfillment_types().first().cloned(),`.

Test coverage states the WEAKER, true rule and depends on the seed row the doc's rule would change:
- tests/all/allocation_fulfillment_type_recorded.rs:50-51: "Every path that records an allocation records one of its benefit's offered types or no allocation at all" (not "the first"), and :288-303 pins the GRANT path to `first_offered`.
- tests/all/allocation_fulfillment_types.rs:160-163: "A benefit that offers two fulfillment types, and a second allocation of it: AWS grants one fulfilled with the first type it offers, while the catalog already holds one fulfilled with another. Two allocations of ONE benefit, fulfilled differently, is what tells the allocation's own fulfillment apart from its benefit's offer list." — that test's premise is exactly the seeded row the field's doc says must have come from `offered_fulfillment_type`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:1065-1069: every path that records an allocation "takes it from [`Benefit::offered_fulfillment_type`] or records no allocation at all", and src/state.rs:845-846: "The one place that answers this".
2. Read `Benefit::offered_fulfillment_type` (src/state.rs:847-849): it answers `self.fulfillment_types.first()`.
3. Read the seed path (src/state.rs:1550-1556, :1572): it guards with `benefit.offers(seed.fulfillment_type)` and stores `seed.fulfillment_type` — `offered_fulfillment_type` is never called there (`rg 'offered_fulfillment_type' src/` matches only its definition and src/state.rs:2196 in `grant_allocation`).
4. Read the fourth seeded row (src/state.rs:753-767) and the benefit it names (src/state.rs:648-653): the benefit offers `["CASH", "CREDITS"]` and the row records `CREDITS`, which is not what `offered_fulfillment_type()` answers for it.
5. Boot the emulator, grant the partner entitlement, and call ListBenefitAllocations / GetBenefitAllocation for that seeded allocation: it reports `FulfillmentTypes: ["CREDITS"]` / `FulfillmentType: "CREDITS"` with a `CreditDetails` fulfillment detail — a value the accessor the field's doc names as its only source cannot produce.
6. Confirm the cost of "restoring" the documented single source: tests/all/allocation_fulfillment_types.rs:160-163 requires that seeded allocation to be fulfilled with a type other than its benefit's first, so routing the seed path through `offered_fulfillment_type` would change that response and fail the test.
