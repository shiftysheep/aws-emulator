Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.computeoptimizer#ComputeOptimizerService
Issue-Commit: 391ba1ddbbfabc50272664b4e0b0810790f7dbcc

# The paged-reader census counts twelve rows and ten default-paging readers over a table that holds eleven rows, nine of them default-paging

_Filed: 2026-12-27T05:26:27Z_
_Operation: GetEnrollmentStatusesForOrganization | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `391ba1ddbbfabc50272664b4e0b0810790f7dbcc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/shared_paging_rules.rs` is this crate's census of "every reader of this service whose page the request sizes", and every table-driven assertion in the file iterates `readers()`. Two statements in that file count the table, and both are wrong by one against the table they introduce:

* the module doc says the rules are asserted over "a TABLE of every reader of this service whose page the request sizes, each with its own default and ceiling (the twelve rows below)" — `readers()` returns ELEVEN rows;
* the `readers()` doc says "ten of them page at the service's own default under the model's 0..1000 ceiling, while `GetIdleRecommendations` and `GetEnrollmentStatusesForOrganization` are bounded lower by what their own members document" — NINE of the eleven rows carry `default_page: DEFAULT_PAGE_SIZE`.

The twelve/ten pair is self-consistent only for a twelve-row table, and the same module doc rules the only candidate twelfth row out six lines later ("`GetRecommendationSummaries` is NOT one of those rows"). The counts are the only thing that says the census is complete — a reader dropped from `readers()` silently drops it from every assertion in the file — so a census whose own arithmetic does not match its table cannot be used to tell a complete table from an incomplete one.

## Evidence

The claims, services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/shared_paging_rules.rs:39-42:
```
//! Both are asserted over a TABLE of every reader of this service whose page the request
//! sizes, each with its own default and ceiling (the twelve rows below), crossed with the
//! page sizes the rule generalises over: ...
```
and :98-102:
```
/// Every reader of this service whose page a request sizes, each with the default and the
/// ceiling it applies the shared page-size rule with: ten of them page at the service's own
/// default under the model's 0..1000 ceiling, while `GetIdleRecommendations` and
/// `GetEnrollmentStatusesForOrganization` are bounded lower by what their own members
/// document.
fn readers() -> Vec<PagedReader> {
```
The table itself, same file, one `PagedReader { operation: ... }` at each of lines 105, 113, 121, 129, 137, 145, 153, 161, 169, 177, 185 — ELEVEN rows: DescribeRecommendationExportJobs, GetAutoScalingGroupRecommendations, GetEBSVolumeRecommendations, GetEC2InstanceRecommendations, GetECSServiceRecommendations, GetEnrollmentStatusesForOrganization, GetIdleRecommendations, GetLambdaFunctionRecommendations, GetLicenseRecommendations, GetRDSDatabaseRecommendations, GetRecommendationPreferences. Of those, the two named exceptions carry `default_page: ENROLLMENT_STATUSES_MAX_PAGE_SIZE` (:150) and `default_page: IDLE_MAX_PAGE_SIZE` (:158), leaving NINE — not ten — at `default_page: DEFAULT_PAGE_SIZE`.

And the twelfth row the count would need is explicitly excluded by the same doc, :46-48: "`GetRecommendationSummaries` is NOT one of those rows: the resource types a summary answer reports are the GROUPS of one account's roll-up rather than a sequence a page size walks ...".

The census is what the assertions run over: `readers()` is iterated by `the_page_size_rule_is_the_same_for_every_paginated_reader` (:213), `a_paged_walk_reports_the_unpaged_sequence_exactly_once` (:308), `a_next_token_resumes_only_the_walk_that_minted_it` (:366), `token_reading_surfaces` (:502-506) and `a_next_token_resumes_only_the_regional_endpoint_that_minted_it` (:1337).

## Steps to Reproduce

1. Open services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/shared_paging_rules.rs and read the module doc at lines 39-42 ("the twelve rows below") and the `readers()` doc at lines 98-102 ("ten of them page at the service's own default").
2. Count the `PagedReader {` entries in `readers()` (lines 103-194): eleven.
3. Count the rows whose `default_page` is `DEFAULT_PAGE_SIZE`: nine (the GetEnrollmentStatusesForOrganization row at :150 and the GetIdleRecommendations row at :158 use their own lower bounds).
4. Read lines 46-48 of the same file: the only other operation the model gives a `maxResults`, GetRecommendationSummaries, is stated to be no row of this table — so no twelfth row exists for the count to be about.
