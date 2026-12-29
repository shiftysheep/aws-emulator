Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: d0e4b7203c3250db636b9b4343a73067b542f581

# MAX_PAGE_SIZE's doc calls its class "either list operation" although three listings page through it, unlike the sibling cursor docs that state the class as three

_Filed: 2026-12-28T23:59:37Z_
_Operation: ListBenefits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d0e4b7203c3250db636b9b4343a73067b542f581`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`MAX_PAGE_SIZE` is the single page bound every `@paginated` listing of this service uses: `page_size` clamps a request's `MaxResults` to it and stands in for it when the request names none, and all THREE listings call `page_size` — `ListBenefits`, `ListBenefitApplications` and `ListBenefitAllocations`. Its doc states the class it serves as "either list operation", i.e. two, while the other docs of the same pagination rule in the same file state it correctly as three (`foreign_page_token_refusal`: "the three listings cannot word it three ways"; `page_with_cursor`: "every listing of this service").

The defect is the census: a maintainer changing the page bound, or reasoning about which operations a `MaxResults` change affects, reads that it governs two listings when it governs three — and the three are exactly the operations whose page size and `NextToken` issuance must not drift from one another, which is the whole reason the bound and the lookahead are written once.

## Evidence

The under-claiming census — services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:330-334:
    /// The largest page either list operation builds, and the size applied when the request
    /// names no `MaxResults`. It is the maximum of the modelled `MaxResults` range
    /// (`range {min: 1, max: 100}`), which the centralized walk already refuses values
    /// outside of.
    pub const MAX_PAGE_SIZE: i32 = 100;

The single consumer it bounds — src/state.rs:4128-4131:
    pub fn page_size(max_results: Option<i32>) -> usize {
        let requested = max_results.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE);

and its THREE callers, one per modelled listing (`rg 'page_size\(input.max_results\)' src/ops`):
* src/ops/list_benefits.rs:191: `let page_size = crate::state::page_size(input.max_results);`
* src/ops/list_benefit_applications.rs:200: the same line
* src/ops/list_benefit_allocations.rs:198: the same line

The sibling docs of the same rule, in the same file, state the class as three — src/state.rs:4195-4196:
    /// construction of this refusal, so the three listings cannot word it three ways.
and src/state.rs:4262-4263:
    /// The single construction of the lookahead every listing of this service pages with, so
    /// the number of records a page reports and the record its cursor resumes at cannot drift

The model confirms all three operations bind the member the constant bounds: `smithy_query(query="operation",operation="ListBenefits,ListBenefitApplications,ListBenefitAllocations")` reports `MaxResults` `range {min: 1, max: 100}` and `@paginated(pageSize=MaxResults)` on each of the three.

Test coverage of the bound, also spanning three listings: tests/all/benefit_application_lifecycle.rs:1525-1526, :1629, :1649 (applications), tests/all/benefit_allocations.rs:208, :691-726 (allocations), tests/all/benefit_catalog_record/allocation_benefit_offered.rs:79 (benefits).

## Steps to Reproduce

1. Open services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/state.rs:330 and read "The largest page either list operation builds" — a class of two.
2. Run `rg 'crate::state::page_size\(' services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/ops`: three call sites — list_benefits.rs:191, list_benefit_applications.rs:200, list_benefit_allocations.rs:198.
3. Open src/state.rs:4196 and src/state.rs:4262 in the same file and read the same rule's other two docs: "the three listings" and "every listing of this service".
4. Confirm the model binds `MaxResults` on all three: `smithy_query(query="operation",operation="ListBenefits,ListBenefitApplications,ListBenefitAllocations")` shows `MaxResults` `range {min: 1, max: 100}` and `paginated.pageSize = MaxResults` on each.
